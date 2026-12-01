//! The Usage page over a real `hermes_core::Core` on a temporary data folder (`hermes_testdir`; the
//! user's own folder is never touched): model calls written through the store's own usage API and
//! requests through the ledger's own API, read back through `SettingsApi::usage`.

use std::path::PathBuf;
use std::sync::Arc;

use hermes_core::Core;
use hermes_llm::conversation::token_usage::{ProviderUsage, Usage};
use hermes_llm::observer::Purpose;
use hermes_runtime::RuntimeConfig;

use super::super::api::SettingsApi;
use super::super::backend::CoreSettings;

struct World {
    core: Arc<Core>,
    api: CoreSettings,
    dir: PathBuf,
    // Drop order: the core, then the runtime that ran it, then the folder.
    _runtime: tokio::runtime::Runtime,
    _data: hermes_testdir::TestDir,
}

fn world() -> World {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = hermes_testdir::tempdir().unwrap();
    let dir = data.path().to_path_buf();
    let config = RuntimeConfig {
        data_dir: dir.clone(),
        ..RuntimeConfig::for_current_user().unwrap()
    };
    let core = runtime
        .block_on(async { Core::new(config, tokio::runtime::Handle::current()) })
        .unwrap();
    core.start(false);
    World {
        api: CoreSettings::new(core.clone()),
        core,
        dir,
        _runtime: runtime,
        _data: data,
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[test]
fn calls_and_requests_written_through_the_core_read_back_on_the_page() {
    let w = world();
    let (record, _) = w
        .core
        .create_session(hermes_core::NewSession {
            provider: hermes_runtime::ProviderConfig {
                id: "mock".into(),
                base_url: "http://127.0.0.1:9/v1".into(),
                api_key: None,
            },
            model: "m1".into(),
            cwd: w.dir.clone(),
            title: Some("Usage".into()),
            seeded: vec![],
            parent: None,
        })
        .unwrap();
    let runtime = w.core.runtime();
    let call = |model: &str, input: i32, cost: Option<f64>| {
        let mut usage = ProviderUsage::new(model.into(), Usage::new(Some(input), Some(10), None));
        usage.cost = cost;
        usage
    };
    let long = "local/a-very-long-model-name-that-goes-on-and-on";
    // Two priced calls on m1 and one unpriced call on a long model name.
    for usage in [
        call("m1", 1_000, Some(0.25)),
        call("m1", 2_000, Some(0.5)),
        call(long, 3_000, None),
    ] {
        runtime.store().record_usage(&record.id, &usage).unwrap();
    }

    // Requests: two main and one review today, one main forty days ago (outside the window).
    let now = now_secs();
    let ledger = runtime.ledger();
    ledger.record_at("mock", Purpose::Main, now);
    ledger.record_at("mock", Purpose::Main, now - 60);
    ledger.record_at("mock", Purpose::Review, now - 120);
    ledger.record_at("mock", Purpose::Main, now - 40 * 86_400);
    ledger.set_limit("mock", Some(5));
    ledger.flush_blocking();

    let report = w.api.usage().unwrap();
    assert_eq!(report.totals.calls, 3);
    assert_eq!(report.totals.input_tokens, 6_000);
    assert_eq!(report.totals.priced, 2);
    assert_eq!(report.totals.cost, Some(0.75), "the sum of the two prices");
    // Most calls first: m1 (two calls, priced), then the long name (one call, no price).
    assert_eq!(report.per_model[0].model, "m1");
    assert_eq!(report.per_model[0].bucket.calls, 2);
    let unpriced = &report.per_model[1];
    assert_eq!(unpriced.model, long);
    assert_eq!((unpriced.bucket.calls, unpriced.bucket.cost), (1, None));
    let purposes: Vec<(&str, u64)> = report
        .per_purpose
        .iter()
        .map(|p| (p.purpose.as_str(), p.requests))
        .collect();
    assert_eq!(purposes, [("main", 2), ("review", 1)]);
    let quota = report.quotas.iter().find(|q| q.provider == "mock").unwrap();
    assert_eq!((quota.used, quota.limit), (3, 5));
    assert!(quota.resets_at > now, "the count starts over at the next midnight");
}

#[test]
fn an_empty_store_reads_as_an_empty_report() {
    let w = world();
    let report = w.api.usage().unwrap();
    assert_eq!(report.totals.calls, 0);
    assert_eq!(report.totals.cost, None, "unknown, not 0");
    assert!(report.per_day.is_empty() && report.per_model.is_empty());
    assert!(report.per_purpose.is_empty() && report.quotas.is_empty());
    assert_eq!(report.days, hermes_core::usage::REPORT_DAYS);
}

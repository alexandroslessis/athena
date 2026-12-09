//! The gateway's budget and config tests (they ran as `gateway::budget_tests`), and `/sandbox`.

use serde_json::json;

use super::*;

/// A gateway on a temporary data folder, nothing configured.
fn gateway(dir: &std::path::Path) -> Arc<Gateway> {
    let config = athena_runtime::RuntimeConfig {
        data_dir: dir.to_path_buf(),
        ..athena_runtime::RuntimeConfig::for_current_user().unwrap()
    };
    let core = athena_core::Core::new(config, tokio::runtime::Handle::current()).unwrap();
    Arc::new(Gateway::new_for_acp(core))
}

async fn call(gateway: &Arc<Gateway>, method: &str, params: Value) -> RpcResult {
    let (outbox, _events) = tokio::sync::mpsc::unbounded_channel();
    gateway.clone().call(method, params, &outbox).await
}

#[tokio::test]
async fn a_data_folder_without_the_key_runs_requests() {
    use athena_runtime::budget::{BudgetProfile, for_profile};
    let dir = athena_testdir::tempdir().unwrap();
    // An existing config that has never heard of budget profiles.
    std::fs::write(
        dir.path().join("desktop-config.json"),
        r#"{"display": {"show_reasoning": false}}"#,
    )
    .unwrap();
    let gateway = gateway(dir.path());
    assert_eq!(
        gateway.runtime.budget(),
        for_profile(BudgetProfile::Requests)
    );
    assert_eq!(gateway.core.config().value("budget.profile"), "requests");
}

#[tokio::test]
async fn config_set_switches_the_profile_and_refuses_bad_values() {
    use athena_runtime::budget::{BudgetKnobs, BudgetProfile, for_profile};
    let dir = athena_testdir::tempdir().unwrap();
    let gateway = gateway(dir.path());
    let set = |key: &str, value: Value| {
        let gateway = gateway.clone();
        let params = json!({"key": key, "value": value});
        async move { call(&gateway, "config.set", params).await }
    };
    set("budget.profile", json!("balanced")).await.unwrap();
    assert_eq!(gateway.runtime.budget(), BudgetKnobs::BALANCED);
    set("budget.profile", json!("requests")).await.unwrap();
    assert_eq!(
        gateway.runtime.budget(),
        for_profile(BudgetProfile::Requests)
    );
    set("budget.profile", json!("tokens")).await.unwrap();
    assert_eq!(gateway.runtime.budget(), for_profile(BudgetProfile::Tokens));
    // Per-knob overrides sit on top.
    set("budget.max_iterations", json!(42)).await.unwrap();
    assert_eq!(gateway.runtime.budget().max_iterations, 42);
    assert_eq!(gateway.runtime.budget().profile, BudgetProfile::Tokens);
    // Refused: an unknown profile, and 0 for the caps that would break a turn.
    for (key, value) in [
        ("budget.profile", json!("fast")),
        ("budget.result_size_pct", json!(0)),
        ("budget.length_continuations", json!(0)),
        ("budget.invalid_tool_retries", json!(0)),
        ("budget.nonsense", json!(1)),
    ] {
        let error = set(key, value).await.unwrap_err();
        assert_eq!(error.0, INVALID_PARAMS, "{key}");
    }
    assert_eq!(gateway.runtime.budget().max_iterations, 42);
    assert_eq!(gateway.runtime.budget().result_size_pct, 50);
    // Saved to the config record, so the next start reads it back.
    let saved = std::fs::read_to_string(dir.path().join("desktop-config.json")).unwrap();
    assert!(saved.contains("\"tokens\""), "{saved}");
}

/// `/sandbox` (Phase 15): the level and the labelled folders; `/sandbox remove-labels` with
/// nothing recorded removes nothing. (The labelling itself is tested in `athena_tools`. The
/// level and the grants are process-wide and every gateway made by a test beside this one sets
/// them from its own config, so the grants are checked on their parser.)
#[tokio::test]
async fn the_sandbox_command_reports_and_removes_labels() {
    let dir = athena_testdir::tempdir().unwrap();
    let gateway = gateway(dir.path());
    let status = call(&gateway, "slash.exec", json!({"command": "sandbox"}))
        .await
        .unwrap();
    let text = status["output"].as_str().unwrap();
    assert!(text.contains("terminal.sandbox: off"), "{text}");
    assert!(text.contains("Granted folders"), "{text}");
    assert!(text.contains("No folder is labelled Low"), "{text}");
    let removed = call(
        &gateway,
        "slash.exec",
        json!({"command": "/sandbox remove-labels"}),
    )
    .await
    .unwrap();
    let text = removed["output"].as_str().unwrap();
    assert!(text.contains("0 folder(s) put back"), "{text}");
    let unknown = call(&gateway, "slash.exec", json!({"command": "/sandbox nope"}))
        .await
        .unwrap();
    assert!(
        unknown["output"]
            .as_str()
            .unwrap()
            .contains("remove-labels"),
        "{unknown:?}"
    );
}

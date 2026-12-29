//! What the model was asked and what it cost: a session's token totals and how full its context
//! is (the status bar), the generation speed, the request ledger's numbers for a provider
//! (`requests.status`), and the activity summary (`insights.get`). 
//!
//! Typed.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;

use athena_llm::observer::Purpose;
use athena_runtime::ledger::{Snapshot, Usage as RequestUsage, day_key};
use athena_store::{UsageRow, UsageTotals};

use crate::Core;
use crate::settings::FALLBACK_CONTEXT;

/// The usage page's window: the last this many days, today included.
pub const REPORT_DAYS: i64 = 30;

/// The sums of some model calls (a day, a model, the whole window). `input_tokens` is the whole
/// prompt; the cache counts are parts of it (`athena_llm`'s `Usage`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bucket {
    pub calls: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    /// The sum of the prices the provider gave. `None` when no call in the bucket has one: the
    /// page says "unknown" then, never 0.
    pub cost: Option<f64>,
    /// How many of the calls have a price.
    pub priced: u64,
}

impl Bucket {
    fn add(&mut self, row: &UsageRow) {
        // A negative count or price is a provider's nonsense: counted as 0, priced as unknown.
        let add = |sum: &mut u64, n: i64| *sum = sum.saturating_add(n.max(0) as u64);
        self.calls += 1;
        add(&mut self.input_tokens, row.input_tokens);
        add(&mut self.output_tokens, row.output_tokens);
        add(&mut self.cache_read_tokens, row.cache_read_tokens);
        add(&mut self.cache_write_tokens, row.cache_write_tokens);
        if let Some(cost) = row.cost.filter(|c| c.is_finite() && *c >= 0.0) {
            self.cost = Some(self.cost.unwrap_or(0.0) + cost);
            self.priced += 1;
        }
    }
}

/// One day's calls (`day` is `YYYY-MM-DD` in the machine's zone).
#[derive(Debug, Clone, PartialEq)]
pub struct DayRow {
    pub day: String,
    pub bucket: Bucket,
}

/// One model's calls over the window.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRow {
    pub model: String,
    pub bucket: Bucket,
}

/// The request ledger's requests of one purpose over the window (`Purpose::as_str`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurposeRow {
    pub purpose: String,
    pub requests: u64,
}

/// A provider with a daily request limit: today's requests against it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaRow {
    /// The endpoint's id: what the ledger and every file keep it by.
    pub provider: String,
    /// What a person knows it by: its current name, a removed one's last known, else the id.
    pub name: String,
    /// What tells it from another endpoint of the same name (its host), when there is one.
    pub apart: Option<String>,
    pub used: u64,
    pub limit: u32,
    /// When today's count starts over, unix seconds.
    pub resets_at: i64,
}

/// What the usage page shows: the model calls of the session database and the request ledger's
/// requests, over the last [`REPORT_DAYS`] days.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageReport {
    pub days: i64,
    /// The window's last day (`YYYY-MM-DD`, the machine's zone): the chart counts back from it.
    pub today: String,
    pub totals: Bucket,
    /// Newest day first.
    pub per_day: Vec<DayRow>,
    /// Most calls first, then by name.
    pub per_model: Vec<ModelRow>,
    /// In the order of `Purpose::ALL`; purposes with no request are left out. The ledger keeps
    /// requests, not prices, so there is no cost here.
    pub per_purpose: Vec<PurposeRow>,
    /// Requests the providers answered with HTTP 429 in the window (also counted by purpose).
    pub rate_limited: u64,
    pub quotas: Vec<QuotaRow>,
}

/// The first second of the window of `days` days ending today (midnight at the start of its
/// first day), unix seconds, in a zone that is `offset_at(t)` minutes east of UTC at unix time
/// `t`. The offset is asked for the first day itself, so a daylight saving change inside the
/// window does not move its start. (Where a zone skips midnight, it is an hour off.)
pub fn window_start(now_secs: i64, offset_at: impl Fn(i64) -> i32, days: i64) -> i64 {
    let seconds = |t: i64| i64::from(offset_at(t)) * 60;
    let today = (now_secs + seconds(now_secs)).div_euclid(86_400);
    let midnight = (today - (days - 1)) * 86_400;
    midnight - seconds(midnight - seconds(midnight))
}

/// The machine's zone: minutes east of UTC at unix time `secs` (daylight saving included).
fn local_offset_minutes(secs: i64) -> i32 {
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|t| t.with_timezone(&chrono::Local).offset().local_minus_utc() / 60)
        .unwrap_or(0)
}

/// Each quota's endpoint by name, told apart from a namesake on the page or in `config.json`.
fn name_quotas(quotas: &mut [QuotaRow], names: &crate::endpoints::EndpointNames) {
    let ids: Vec<String> = quotas.iter().map(|q| q.provider.clone()).collect();
    for quota in quotas {
        quota.name = names.name(&quota.provider);
        quota.apart = names.told_apart(&quota.provider, ids.iter().map(String::as_str));
    }
}

/// The usage report from the model calls `rows` (already limited to the window) and the ledger's
/// `history`. Each call's day is its date in the zone `offset_at` describes (the machine's), at
/// the offset that held at the time of the call; the request ledger's days follow each provider's
/// own reset zone, as it keeps them. Quotas are not in here (they need the ledger's live state;
/// see [`Core::usage_report`]).
pub fn summarize(
    rows: &[UsageRow],
    history: &Snapshot,
    offset_at: impl Fn(i64) -> i32,
    now_ms: i64,
    days: i64,
) -> UsageReport {
    let mut report = UsageReport {
        days,
        ..Default::default()
    };
    let mut per_day: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut per_model: BTreeMap<&str, Bucket> = BTreeMap::new();
    for row in rows {
        report.totals.add(row);
        let secs = row.at.div_euclid(1000);
        let day = day_key(secs, offset_at(secs));
        per_day.entry(day).or_default().add(row);
        per_model.entry(row.model.as_str()).or_default().add(row);
    }
    report.per_day = per_day
        .into_iter()
        .rev()
        .map(|(day, bucket)| DayRow { day, bucket })
        .collect();
    let mut models: Vec<ModelRow> = per_model
        .into_iter()
        .map(|(model, bucket)| ModelRow {
            model: model.to_string(),
            bucket,
        })
        .collect();
    models.sort_by(|a, b| {
        b.bucket
            .calls
            .cmp(&a.bucket.calls)
            .then_with(|| a.model.cmp(&b.model))
    });
    report.per_model = models;

    let now_secs = now_ms.div_euclid(1000);
    report.today = day_key(now_secs, offset_at(now_secs));
    let mut by_purpose: BTreeMap<&str, u64> = BTreeMap::new();
    for entry in history.providers.values() {
        let offset = entry.reset_offset_minutes;
        let first = day_key(window_start(now_secs, |_| offset, days), offset);
        for (day, counts) in &entry.days {
            if day.as_str() < first.as_str() {
                continue;
            }
            report.rate_limited += counts.rate_limited;
            for (purpose, n) in &counts.by_purpose {
                *by_purpose.entry(purpose.as_str()).or_insert(0) += n;
            }
        }
    }
    report.per_purpose = Purpose::ALL
        .iter()
        .filter_map(|p| {
            let requests = *by_purpose.get(p.as_str())?;
            (requests > 0).then(|| PurposeRow {
                purpose: p.as_str().to_string(),
                requests,
            })
        })
        .collect();
    report
}

/// Each session's generated tokens and generation seconds (the status bar's tokens per second),
/// in the data folder.
pub const GENERATION_FILE: &str = "generation-stats.json";

/// Output tokens generated and the seconds the model calls took, per session; kept in
/// [`GENERATION_FILE`].
pub(crate) struct Generation(Mutex<HashMap<String, (u64, f64)>>);

impl Generation {
    pub(crate) fn load(data_dir: &Path) -> Self {
        Self(Mutex::new(
            std::fs::read(data_dir.join(GENERATION_FILE))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default(),
        ))
    }
}

/// The prompt size of each session's latest request made by the turn loop itself, in memory.
///
/// The store's `usage` table has one row per model call, but those include the calls of the
/// background review and of subagents, which are recorded under the same session id and whose
/// prompts are not the conversation's. The row written last is therefore not always the main
/// loop's last request; this is what the context meter reads first (the store's last row is the
/// fallback for a session no turn has run in since the app started).
#[derive(Default)]
pub(crate) struct LastContext(Mutex<HashMap<String, usize>>);

impl LastContext {
    fn get(&self, id: &str) -> Option<usize> {
        self.0.lock().ok()?.get(id).copied()
    }
}

/// How full a session's context is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextUse {
    pub used: usize,
    pub max: usize,
}

impl ContextUse {
    /// Percent full, at most 100 (see [`Self::over`] for a prompt past the window).
    pub fn percent(&self) -> usize {
        (self.used * 100 / self.max).min(100)
    }

    /// The last request's prompt is larger than the window the meter knows: either the window
    /// is smaller than the model's real one or compression is late. `used` is never cut to
    /// `max`, so the number shown is the request's own.
    pub fn over(&self) -> bool {
        self.used > self.max
    }
}

/// The status bar's allowance gauge: today's request quota of the session's provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaGauge {
    pub used: u64,
    pub limit: u32,
    /// Basis points (1/100 of a percent) of the quota used, at most 10,000.
    pub used_bp: u64,
    /// When the count starts over, unix milliseconds.
    pub resets_at_ms: i64,
}

/// A session's usage as the status bar shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageSnapshot {
    /// The session's model.
    pub model: Option<String>,
    pub totals: UsageTotals,
    /// Average generation speed, tokens per second.
    pub avg_tps: Option<f64>,
    /// `None` until a call has told how many input tokens the context holds.
    pub context: Option<ContextUse>,
    /// `None` when the provider has no daily limit.
    pub quota: Option<QuotaGauge>,
}

/// Activity over a number of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Insights {
    pub sessions: usize,
    pub messages: usize,
}

impl Core {
    /// Counts one model call's output toward the session's tokens per second.
    pub fn note_generation(&self, id: &str, output_tokens: u64, seconds: f64) {
        if output_tokens == 0 || seconds <= 0.0 {
            return;
        }
        if let Ok(mut generation) = self.generation.0.lock() {
            let entry = generation.entry(id.to_string()).or_insert((0, 0.0));
            entry.0 += output_tokens;
            entry.1 += seconds;
            // Kept across restarts (beside the store, whose schema the GPUI app shares).
            if let Ok(json) = serde_json::to_vec(&*generation) {
                let _ = std::fs::write(self.data_dir.join(GENERATION_FILE), json);
            }
        }
    }

    /// Remembers that the turn loop's latest request for `id` sent `tokens` of prompt: what the
    /// context holds now. Called as each request reports its usage.
    pub fn note_context(&self, id: &str, tokens: usize) {
        if let Ok(mut last) = self.context.0.lock() {
            last.insert(id.to_string(), tokens);
        }
    }

    /// The status bar's usage: the session's token totals, how full the context is (the turn
    /// loop's last request's input tokens, `last_input` or what [`Core::note_context`] kept,
    /// against the model's window; else the store's last row, for a thread no turn has run in
    /// since the app started) and the average generation speed.
    ///
    /// `totals.input_tokens` is *not* the context: it adds up every request's whole prompt, so a
    /// turn of ten requests counts the conversation ten times.
    pub fn usage_snapshot(&self, id: &str, last_input: Option<usize>) -> UsageSnapshot {
        let store = self.runtime.store();
        let totals = store.usage_totals(id).unwrap_or_default();
        let record = store.session(id).ok().flatten();
        let context_max = record
            .as_ref()
            // The window the turns use (the user's setting first; it used to read only what the
            // endpoint listed, so an endpoint's Context window never reached the meter).
            .map(|r| self.known_context(&r.provider, &r.model).unwrap_or(FALLBACK_CONTEXT))
            .unwrap_or(0);
        let used = last_input
            .or_else(|| self.context.get(id))
            .unwrap_or(totals.last_input_tokens.max(0) as usize);
        // Not cut to the window: a prompt above it is the request's own size, and the meter says
        // "over the window" instead of drawing a full bar of a smaller number (CP10.1: a 750k
        // prompt showed as 256k of 256k while the window was a guess).
        let avg_tps = self
            .generation
            .0
            .lock()
            .ok()
            .and_then(|g| g.get(id).copied())
            .filter(|(_, seconds)| *seconds > 0.0)
            .map(|(tokens, seconds)| tokens as f64 / seconds);
        // The allowance gauge carries the day's request quota when there is one.
        let quota = record.as_ref().and_then(|record| {
            let quota = self.runtime.ledger().usage(&record.provider);
            let limit = quota.limit.filter(|limit| *limit > 0)?;
            Some(QuotaGauge {
                used: quota.used,
                limit,
                used_bp: (quota.used.saturating_mul(10_000) / u64::from(limit)).min(10_000),
                resets_at_ms: quota.resets_at * 1000,
            })
        });
        UsageSnapshot {
            model: record.map(|r| r.model),
            totals,
            avg_tps,
            context: (context_max > 0 && used > 0).then_some(ContextUse {
                used,
                max: context_max,
            }),
            quota,
        }
    }

    /// Today's model requests for a provider: used, limit, when the count starts over, and the
    /// split by purpose.
    pub fn requests_status(&self, provider: &str) -> RequestUsage {
        self.runtime.ledger().usage(provider)
    }

    /// The usage page's report at `now_ms` (milliseconds): the model calls of the last
    /// [`REPORT_DAYS`] days from the session database (one row per call, read-only) and the request
    /// ledger's requests, plus today's quota of each provider that has a daily limit. Blocking.
    pub fn usage_report(&self, now_ms: i64) -> Result<UsageReport, String> {
        let now_secs = now_ms.div_euclid(1000);
        let since_ms = window_start(now_secs, local_offset_minutes, REPORT_DAYS) * 1000;
        let rows = self
            .runtime
            .store()
            .usage_rows_since(since_ms)
            .map_err(|error| format!("{error:#}"))?;
        let ledger = self.runtime.ledger();
        let history = ledger.history();
        let mut report = summarize(&rows, &history, local_offset_minutes, now_ms, REPORT_DAYS);
        report.quotas = history
            .providers
            .keys()
            .filter_map(|provider| {
                let today = ledger.usage_at(provider, now_secs);
                Some(QuotaRow {
                    provider: provider.clone(),
                    name: String::new(),
                    apart: None,
                    used: today.used,
                    limit: today.limit.filter(|limit| *limit > 0)?,
                    resets_at: today.resets_at,
                })
            })
            .collect();
        name_quotas(
            &mut report.quotas,
            &crate::endpoints::EndpointNames::load(self.data_dir()),
        );
        Ok(report)
    }

    /// Activity over the last `days`: sessions touched and their messages. Blocking (every
    /// session and its message count).
    pub fn insights(&self, days: i64) -> Insights {
        // (The store keeps milliseconds.)
        let since = chrono::Utc::now().timestamp_millis() - days * 86_400_000;
        let store = self.runtime.store();
        let counts = store.message_counts().unwrap_or_default();
        let recent: Vec<_> = store
            .list_sessions(100_000)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.updated_at >= since)
            .collect();
        let messages: usize = recent.iter().filter_map(|s| counts.get(&s.id)).sum();
        Insights {
            sessions: recent.len(),
            messages,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unix seconds of a UTC date and time.
    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, mo, d)
            .and_then(|date| date.and_hms_opt(h, mi, 0))
            .map(|t| t.and_utc().timestamp())
            .unwrap()
    }

    fn call(at_secs: i64, model: &str, input: i64, cost: Option<f64>) -> UsageRow {
        UsageRow {
            at: at_secs * 1000,
            model: model.into(),
            input_tokens: input,
            output_tokens: 10,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost,
        }
    }

    #[test]
    fn window_starts_at_midnight_of_its_first_day() {
        let now = utc(2026, 11, 30, 12, 0);
        assert_eq!(window_start(now, |_| 0, 30), utc(2026, 11, 1, 0, 0));
        // In a zone 60 minutes east, 23:30 UTC on the 30th is already the 1st: the window
        // starts on the 2nd.
        let late = utc(2026, 11, 30, 23, 30);
        assert_eq!(window_start(late, |_| 60, 30), utc(2026, 11, 1, 23, 0));
        // And west of UTC, 00:30 UTC on the 30th is still the 29th.
        let early = utc(2026, 11, 30, 0, 30);
        assert_eq!(window_start(early, |_| -60, 30), utc(2026, 10, 31, 1, 0));
    }

    /// A zone like Lisbon's in autumn 2026: UTC+1 until 25 October 01:00 UTC, UTC after.
    fn autumn(secs: i64) -> i32 {
        if secs < utc(2026, 10, 25, 1, 0) { 60 } else { 0 }
    }

    #[test]
    fn a_daylight_saving_change_inside_the_window_keeps_each_calls_own_day() {
        let now = utc(2026, 11, 10, 12, 0);
        // The window starts on 12 October, still summer time: its midnight is 23:00 UTC.
        assert_eq!(window_start(now, autumn, 30), utc(2026, 10, 11, 23, 0));
        let rows = [
            // 00:30 local on the 20th (summer time): the 20th, although "now" has offset 0.
            call(utc(2026, 10, 19, 23, 30), "m", 1, None),
            // 23:30 local on the 26th (winter time).
            call(utc(2026, 10, 26, 23, 30), "m", 1, None),
        ];
        let report = summarize(&rows, &Snapshot::default(), autumn, now * 1000, 30);
        let days: Vec<&str> = report.per_day.iter().map(|d| d.day.as_str()).collect();
        assert_eq!(days, ["2026-10-26", "2026-10-20"]);
    }

    #[test]
    fn days_split_at_midnight_in_the_zone() {
        let rows = [
            call(utc(2026, 11, 29, 23, 30), "m", 1, None),
            call(utc(2026, 11, 30, 0, 30), "m", 1, None),
        ];
        let now = utc(2026, 11, 30, 12, 0) * 1000;
        let utc_days = summarize(&rows, &Snapshot::default(), |_| 0, now, 30).per_day;
        let days: Vec<&str> = utc_days.iter().map(|d| d.day.as_str()).collect();
        assert_eq!(days, ["2026-11-30", "2026-11-29"], "newest first");
        // One hour east, both calls are on the 30th.
        let east = summarize(&rows, &Snapshot::default(), |_| 60, now, 30).per_day;
        assert_eq!(east.len(), 1);
        assert_eq!(east[0].bucket.calls, 2);
    }

    #[test]
    fn models_are_sorted_by_calls_and_summed() {
        let rows = [
            call(utc(2026, 11, 30, 1, 0), "small", 5, None),
            call(utc(2026, 11, 30, 2, 0), "big", 100, Some(0.5)),
            call(utc(2026, 11, 30, 3, 0), "big", 200, Some(0.25)),
            call(utc(2026, 11, 30, 4, 0), "big", 300, None),
            call(utc(2026, 11, 30, 5, 0), "alpha", 1, None),
        ];
        let report = summarize(&rows, &Snapshot::default(), |_| 0, utc(2026, 11, 30, 6, 0) * 1000, 30);
        let names: Vec<&str> = report.per_model.iter().map(|m| m.model.as_str()).collect();
        assert_eq!(names, ["big", "alpha", "small"]);
        let big = &report.per_model[0].bucket;
        assert_eq!((big.calls, big.input_tokens, big.priced), (3, 600, 2));
        assert_eq!(big.cost, Some(0.75));
        assert_eq!(report.totals.calls, 5);
    }

    #[test]
    fn purposes_count_only_the_window_and_keep_the_order() {
        use athena_runtime::ledger::{DayCounts, ProviderDays};
        let counts = |main: u64, review: u64, limited: u64| DayCounts {
            by_purpose: [("main".to_string(), main), ("review".to_string(), review)].into(),
            rate_limited: limited,
        };
        let history = Snapshot {
            version: 1,
            providers: [(
                "p".to_string(),
                ProviderDays {
                    days: [
                        ("2026-10-01".to_string(), counts(100, 0, 9)),
                        ("2026-11-01".to_string(), counts(2, 0, 0)),
                        ("2026-11-30".to_string(), counts(3, 1, 1)),
                    ]
                    .into(),
                    ..Default::default()
                },
            )]
            .into(),
        };
        let report = summarize(&[], &history, |_| 0, utc(2026, 11, 30, 12, 0) * 1000, 30);
        let got: Vec<(&str, u64)> = report
            .per_purpose
            .iter()
            .map(|p| (p.purpose.as_str(), p.requests))
            .collect();
        assert_eq!(got, [("main", 5), ("review", 1)]);
        assert_eq!(report.rate_limited, 1, "October's 429 is outside the window");
    }

    #[test]
    fn every_purpose_is_counted_over_providers_each_in_its_own_zone() {
        use athena_runtime::ledger::{DayCounts, ProviderDays};
        let day = |date: &str| {
            let counts = DayCounts {
                by_purpose: Purpose::ALL
                    .iter()
                    .enumerate()
                    .map(|(at, p)| (p.as_str().to_string(), at as u64 + 1))
                    .collect(),
                rate_limited: 0,
            };
            (date.to_string(), counts)
        };
        // 23:30 UTC on 30 November: UTC's window starts on 1 November, the zone one hour east
        // is already on 1 December and its window starts on the 2nd.
        let now = utc(2026, 11, 30, 23, 30) * 1000;
        let provider = |offset: i32| ProviderDays {
            reset_offset_minutes: offset,
            days: [day("2026-11-01")].into(),
            ..Default::default()
        };
        let history = Snapshot {
            version: 1,
            providers: [
                ("utc".to_string(), provider(0)),
                ("east".to_string(), provider(60)),
            ]
            .into(),
        };
        let report = summarize(&[], &history, |_| 0, now, 30);
        let got: Vec<(&str, u64)> = report
            .per_purpose
            .iter()
            .map(|p| (p.purpose.as_str(), p.requests))
            .collect();
        let all: Vec<(&str, u64)> = Purpose::ALL
            .iter()
            .enumerate()
            .map(|(at, p)| (p.as_str(), at as u64 + 1))
            .collect();
        assert_eq!(got, all, "only the UTC provider's day is inside its window");
    }

    #[test]
    fn an_empty_ledger_is_empty_and_its_cost_unknown() {
        let report = summarize(&[], &Snapshot::default(), |_| 0, utc(2026, 11, 30, 12, 0) * 1000, 30);
        assert_eq!(report.totals, Bucket::default());
        assert_eq!(report.totals.cost, None, "unknown, not 0");
        assert!(report.per_day.is_empty() && report.per_model.is_empty());
        assert!(report.per_purpose.is_empty() && report.quotas.is_empty());
    }

    #[test]
    fn unpriced_calls_leave_the_cost_unknown_or_partial() {
        let only_unpriced = [call(utc(2026, 11, 30, 1, 0), "m", 1, None)];
        let none = summarize(&only_unpriced, &Snapshot::default(), |_| 0, 0, 30);
        assert_eq!((none.totals.calls, none.totals.cost), (1, None));
        assert_eq!(none.totals.priced, 0);

        let mixed = [
            call(utc(2026, 11, 30, 1, 0), "m", 1, Some(0.1)),
            call(utc(2026, 11, 30, 2, 0), "m", 1, None),
            call(utc(2026, 11, 30, 3, 0), "m", 1, Some(f64::NAN)),
            call(utc(2026, 11, 30, 4, 0), "m", 1, Some(-2.0)),
        ];
        let partial = summarize(&mixed, &Snapshot::default(), |_| 0, 0, 30);
        assert_eq!(partial.totals.calls, 4);
        assert_eq!(partial.totals.priced, 1, "a NaN or negative price is no price");
        assert_eq!(partial.totals.cost, Some(0.1));
    }

    #[test]
    fn large_token_counts_add_up_without_overflow() {
        let big = 3_000_000_000_000_i64;
        let rows = [
            call(utc(2026, 11, 30, 1, 0), "m", big, None),
            call(utc(2026, 11, 30, 2, 0), "m", big, None),
            call(utc(2026, 11, 30, 3, 0), "m", -5, None),
        ];
        let report = summarize(&rows, &Snapshot::default(), |_| 0, 0, 30);
        assert_eq!(report.totals.input_tokens, 6_000_000_000_000);
    }

    #[test]
    fn context_percent_is_capped() {
        assert_eq!(ContextUse { used: 50, max: 200 }.percent(), 25);
        assert_eq!(
            ContextUse {
                used: 500,
                max: 200
            }
            .percent(),
            100
        );
        // The number is not cut, and the meter can say it is over.
        let over = ContextUse {
            used: 500,
            max: 200,
        };
        assert!(over.over() && over.used == 500);
        assert!(!ContextUse { used: 200, max: 200 }.over());
    }
}

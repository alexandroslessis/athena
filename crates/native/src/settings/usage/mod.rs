//! The Usage page of the settings screen (CP7.3): what the model calls and the request ledger
//! recorded over the last 30 days ([`athena_core::usage::UsageReport`], read through
//! [`super::api::SettingsApi::usage`]). A headline figure and the totals, each provider's daily
//! request quota where it has a limit, the days as bars over a table of them (CP12.13), then
//! tables per model and per purpose (main turn, review, curator, and the side jobs: titles, the
//! approval judge, compression, delegated agents, `/btw`).
//!
//! **The bars** ([`day_chart`]) are one a day for the whole window, a day without calls in its
//! place with no bar; cost or tokens by the user's choice (cost when any call cost something). A day
//! whose calls have no price has a short grey bar under "Cost": unknown, not zero. One series,
//! one hue; each day's figures are in its tooltip and in the table below.
//!
//! It plugs into CP7.1's framework as CP7.2's pages do: [`page`] makes the groups as data from the
//! report ([`super::spec`]), [`Usage`] holds the read, and [`super::SettingsView::load_usage`] reads
//! it on GPUI's background executor each time the page is shown and on the refresh button. Nothing
//! here calls the core.
//!
//! The two sources differ, and the page says so: tokens and costs come from the session database
//! (the agent's turns, delegated agents and reviews; a deleted thread takes its calls with it),
//! requests by purpose from the request ledger (every request, no prices). Days of the first are
//! the machine's, days of the second each provider's. Costs are shown only where a provider gave a
//! price for a call; a figure with none says "unknown", never 0, and one that leaves calls out
//! says it is partial.
//!
//! t3code: `apps/web/src/components/usage/UsagePage.tsx` (the headline figure, the totals grid,
//! the breakdown tables with a bar under each name, the centred muted text for nothing and for a
//! failure, the refresh button) and `packages/shared/src/usageFormat.ts` (compact token counts).
//! The daily bars and the cost/tokens choice after `UsageProviderChart.tsx` (ours are one series:
//! it stacks providers). Not taken: the shares by token type (`UsageShareBar.tsx`), the period
//! toggle (the window is fixed at 30 days, `athena_core::usage::REPORT_DAYS`), the model dialog
//! and price overrides. Gallery story: `usage`.

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;

use gpui_kit::{AppContext as _, Context};
use athena_core::usage::{Bucket, QuotaRow, UsageReport, summarize};
use athena_core::words::plural;
use athena_runtime::ledger::{DayCounts, ProviderDays, Snapshot};
use athena_store::UsageRow;

use super::SettingsView;
use super::spec::{Block, Cell, Chart, ChartBar, GroupSpec, RowSpec, Stat, Table, TableRow};
use crate::model::fixture::NOW_MS;

/// What the daily bars measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Cost,
    Tokens,
}

impl Metric {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Metric::Cost => "cost",
            Metric::Tokens => "tokens",
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        if key == "cost" { Metric::Cost } else { Metric::Tokens }
    }
}

/// What the page holds: the report once it was read (or why it could not be).
#[derive(Debug, Default)]
pub struct Usage {
    report: Option<Result<UsageReport, String>>,
    /// What the daily bars show (`None`: cost when any call cost something).
    pub(crate) metric: Option<Metric>,
    /// The newest read asked for: an older answer is dropped.
    ask: u64,
}

impl Usage {
    /// The report, when it was read.
    pub fn report(&self) -> Option<&Result<UsageReport, String>> {
        self.report.as_ref()
    }

    /// The page's state for the renderer: `None` until it was read, then `Some(failure)`.
    pub fn waiting(&self) -> Option<Option<String>> {
        self.report
            .as_ref()
            .map(|read| read.as_ref().err().cloned())
    }
}

impl SettingsView {
    /// Reads the Usage page's report off the UI thread (each time the page is shown, and on its
    /// refresh button; the report shown before stays until the new one is there).
    pub(crate) fn load_usage(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        self.usage.ask += 1;
        let ask = self.usage.ask;
        cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move { api.usage() }).await;
            let _ = this.update(cx, |this, cx| {
                if this.usage.ask != ask {
                    return;
                }
                this.usage.report = Some(read);
                cx.notify();
            });
        })
        .detach();
    }

    /// Gives the page its report without reading it (stories and tests).
    pub fn show_usage(
        &mut self,
        report: Option<Result<UsageReport, String>>,
        cx: &mut Context<Self>,
    ) {
        self.usage.ask += 1;
        self.usage.report = report;
        cx.notify();
    }
}

/// `1,234,567`.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A count that fits a column: digits in groups below ten million, then `12.3M`, `4.1B`, `6.0T`.
pub fn count(n: u64) -> String {
    if n < 10_000_000 {
        return thousands(n);
    }
    let mut scaled = n as f64 / 1e6;
    let mut unit = "M";
    for next in ["B", "T"] {
        // The unit is chosen after rounding, so 999,999,999 reads 1.0B, not 1000.0M.
        if scaled >= 999.95 {
            scaled /= 1e3;
            unit = next;
        }
    }
    if scaled >= 999.95 {
        return format!("{}{unit}", thousands(scaled.round() as u64));
    }
    format!("{scaled:.1}{unit}")
}

/// `$1,234.56`; below a cent four decimals, so a small price is not shown as $0.00; from ten
/// million dollars `$12.3M`.
pub fn money(value: f64) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    let amount = value.abs();
    if amount >= 1e7 {
        return format!("{sign}${}", count(amount.round() as u64));
    }
    if amount != 0.0 && amount < 0.00005 {
        return format!("{sign}<$0.0001");
    }
    let digits = if amount != 0.0 && amount < 0.01 { 4 } else { 2 };
    let text = format!("{amount:.digits$}");
    let (whole, cents) = text.split_once('.').unwrap_or((text.as_str(), ""));
    format!("{sign}${}.{cents}", thousands(whole.parse().unwrap_or(0)))
}

/// `2026-11-30` as `Mon 30 Nov` (the window is 30 days, so the year says nothing).
pub fn day_label(day: &str) -> String {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map(|date| date.format("%a %-d %b").to_string())
        .unwrap_or_else(|_| day.to_string())
}

/// `42%`; a part that rounds to nothing is `<1%`.
fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return String::new();
    }
    let share = part as f64 * 100.0 / whole as f64;
    if share > 0.0 && share < 0.5 {
        "<1%".to_string()
    } else {
        format!("{share:.0}%")
    }
}

/// The label of a request purpose (`Purpose::as_str`); an unknown one is shown as it is.
pub fn purpose_label(purpose: &str) -> String {
    match purpose {
        "main" => "Main turn",
        "review" => "Review",
        "curator" => "Curator",
        "title" => "Session title",
        "approval" => "Approval judge",
        "compress" => "Compression",
        "delegate" => "Delegated agent",
        "btw" => "Side question (/btw)",
        "adapt" => "Adapting a staged change",
        other => other,
    }
    .to_string()
}

fn reset_text(resets_at: i64, now_ms: i64) -> String {
    let minutes = (resets_at.saturating_mul(1000) - now_ms).max(0) / 60_000;
    format!("Resets in {} h {} min", minutes / 60, minutes % 60)
}

/// The cost of a bucket: the sum of the prices the provider gave (and on how many calls, when
/// not on all), or "unknown".
fn cost_cell(bucket: &Bucket) -> Cell {
    match bucket.cost {
        None => Cell::new("unknown"),
        Some(cost) => Cell {
            text: money(cost),
            note: (bucket.priced < bucket.calls)
                .then(|| format!("{} of {} priced", count(bucket.priced), count(bucket.calls))),
        },
    }
}

/// The page's groups for a read report (none while it is read or when it failed: the renderer
/// says so). `metric`: what the user chose the daily bars to show.
pub fn page(
    report: Option<&Result<UsageReport, String>>,
    now_ms: i64,
    metric: Option<Metric>,
) -> Vec<GroupSpec> {
    let Some(Ok(report)) = report else {
        return Vec::new();
    };
    let title = format!("Last {} days", report.days);
    if report.totals.calls == 0 && report.per_purpose.is_empty() && report.rate_limited == 0 {
        let nothing = RowSpec::new("totals:empty", "").block(Block::Message(vec![
            format!("No model calls in the last {} days.", report.days),
            "Calls appear here after a thread's first turn.".to_string(),
        ]));
        let mut groups = vec![GroupSpec::new("totals", title, vec![nothing])];
        if !report.quotas.is_empty() {
            groups.push(quotas(report, now_ms));
        }
        return groups;
    }
    vec![
        totals(title, report),
        quotas(report, now_ms),
        per_day(report, metric),
        per_model(report),
        per_purpose(report),
    ]
}

/// The headline is the cost when any call has a price, else the tokens: an unknown cost is never
/// a large $0.00.
fn totals(title: String, report: &UsageReport) -> GroupSpec {
    let t = &report.totals;
    let tokens = t.input_tokens.saturating_add(t.output_tokens);
    let (value, caption) = match t.cost {
        Some(cost) if t.priced >= t.calls => (
            money(cost),
            "Cost, as the provider priced every call.".to_string(),
        ),
        Some(cost) => (
            money(cost),
            format!(
                "Partial cost: the provider priced {} of {} calls; the others are unknown and \
                 not counted.",
                thousands(t.priced),
                thousands(t.calls)
            ),
        ),
        None if t.calls == 0 => (
            count(tokens),
            "Tokens. No stored calls in this window.".to_string(),
        ),
        None => (
            count(tokens),
            "Tokens. Cost unknown: no call has a price from its provider.".to_string(),
        ),
    };
    let stat = |label: &str, value: String| Stat {
        label: label.to_string(),
        value,
    };
    let stats = vec![
        stat("Model calls", count(t.calls)),
        stat("Total tokens", count(tokens)),
        stat("Cached input", count(t.cache_read_tokens)),
        stat(
            "Uncached input",
            count(t.input_tokens.saturating_sub(t.cache_read_tokens)),
        ),
        stat("Output", count(t.output_tokens)),
        // Always, also at 0: six figures fill their grid at every width (flaw 60).
        stat("Rate limited (429)", count(report.rate_limited)),
    ];
    let row = RowSpec::new("totals:figures", "")
        .block(Block::Headline { value, caption })
        .block(Block::Stats(stats))
        .block(Block::Note(
            "Counted from the calls stored with the threads: agent turns, delegated agents and \
             reviews. Deleting a thread removes its calls."
                .to_string(),
        ));
    GroupSpec::new("totals", title, vec![row])
}

fn quota_row(quota: &QuotaRow, now_ms: i64) -> RowSpec {
    let mut second = reset_text(quota.resets_at, now_ms);
    if let Some(apart) = &quota.apart {
        second = format!("{apart} · {second}");
    }
    RowSpec::new(format!("quota:{}", quota.provider), quota.name.clone())
        .describe(second)
        .text(
            format!(
                "{} of {} requests",
                thousands(quota.used),
                thousands(u64::from(quota.limit))
            ),
            false,
        )
        .block(Block::Meter {
            used: quota.used as usize,
            limit: quota.limit as usize,
        })
}

fn quotas(report: &UsageReport, now_ms: i64) -> GroupSpec {
    let rows = report
        .quotas
        .iter()
        .map(|quota| quota_row(quota, now_ms))
        .collect();
    GroupSpec::new("quotas", "Daily request quota", rows)
        .empty("No provider has a daily request limit. Set one in Budget and limits.")
}

/// A table of buckets: calls, tokens in and out, cost; each bar compares a row's calls with the
/// largest row's.
fn bucket_table<'a>(
    id: &str,
    name: &str,
    rows: impl Iterator<Item = (String, &'a Bucket)>,
) -> Table {
    let rows: Vec<(String, &Bucket)> = rows.collect();
    let most = rows.iter().map(|(_, b)| b.calls).max().unwrap_or(0);
    Table {
        id: id.to_string(),
        name: name.to_string(),
        columns: [("Calls", 64), ("Input", 72), ("Output", 72), ("Cost", 88)]
            .map(|(label, width)| (label.to_string(), width))
            .to_vec(),
        rows: rows
            .into_iter()
            .map(|(name, b)| TableRow {
                name,
                cells: vec![
                    Cell::new(count(b.calls)),
                    Cell::new(count(b.input_tokens)),
                    Cell::new(count(b.output_tokens)),
                    cost_cell(b),
                ],
                share: Some((b.calls, most)),
            })
            .collect(),
        empty: "No model calls in this window.".to_string(),
    }
}

/// A group that is one table, with an explanation under it.
fn table_group(id: &str, title: &str, table: Table, note: &str) -> GroupSpec {
    let row = RowSpec::new(format!("{id}:table"), "")
        .block(Block::Table(table))
        .block(Block::Note(note.to_string()));
    GroupSpec::new(id, title, vec![row])
}

/// The window's days as bars, oldest first, a day without calls in its place.
pub fn day_chart(report: &UsageReport, metric: Metric) -> Chart {
    let today = chrono::NaiveDate::parse_from_str(&report.today, "%Y-%m-%d").ok();
    let days: Vec<(String, Option<&Bucket>)> = today
        .into_iter()
        .flat_map(|today| {
            (0..report.days.max(0) as u64)
                .rev()
                .filter_map(move |ago| today.checked_sub_days(chrono::Days::new(ago)))
        })
        .map(|date| {
            let day = date.format("%Y-%m-%d").to_string();
            let bucket = report.per_day.iter().find(|d| d.day == day).map(|d| &d.bucket);
            (day_label(&day), bucket)
        })
        .collect();
    let value = |bucket: &Bucket| match metric {
        Metric::Cost => bucket.cost.unwrap_or(0.0),
        Metric::Tokens => bucket.input_tokens.saturating_add(bucket.output_tokens) as f64,
    };
    let most = days
        .iter()
        .filter_map(|(_, bucket)| bucket.map(value))
        .fold(0.0_f64, f64::max);
    let shown = |value: f64| match metric {
        Metric::Cost => money(value),
        Metric::Tokens => format!("{} tokens", count(value.round() as u64)),
    };
    let bars = days
        .iter()
        .map(|(label, bucket)| {
            let Some(bucket) = bucket else {
                return ChartBar {
                    tip: format!("{label}: no calls"),
                    height: 0,
                    unknown: false,
                };
            };
            let calls = plural(bucket.calls, "call", "calls");
            let unknown = metric == Metric::Cost && bucket.cost.is_none();
            let figure = match metric {
                Metric::Cost if unknown => "cost unknown".to_string(),
                Metric::Cost if bucket.priced < bucket.calls => format!(
                    "{} ({} of {} priced)",
                    shown(value(bucket)),
                    count(bucket.priced),
                    count(bucket.calls)
                ),
                _ => shown(value(bucket)),
            };
            // A day with calls is never drawn as one without: beside a much larger day, or free.
            let share = if most > 0.0 { value(bucket) / most } else { 0.0 };
            let height = if unknown { 0 } else { ((share * 1000.0).round() as u16).max(1) };
            ChartBar {
                tip: format!("{label}: {figure}, {calls}"),
                height,
                unknown,
            }
        })
        .collect();
    let what = match metric {
        Metric::Cost => "Cost",
        Metric::Tokens => "Tokens",
    };
    Chart {
        id: "days".to_string(),
        name: format!("{what} by day over the last {} days", report.days),
        top: if most > 0.0 {
            shown(most)
        } else {
            String::new()
        },
        ends: [
            days.first().map_or_else(String::new, |(label, _)| label.clone()),
            "Today".to_string(),
        ],
        bars,
    }
}

fn per_day(report: &UsageReport, metric: Option<Metric>) -> GroupSpec {
    let rows = report
        .per_day
        .iter()
        .map(|d| (day_label(&d.day), &d.bucket));
    let metric = metric.unwrap_or(match report.totals.cost {
        Some(cost) if cost > 0.0 => Metric::Cost,
        _ => Metric::Tokens,
    });
    let chart = day_chart(report, metric);
    let mut note = "Days start at midnight in this computer's time zone; the table leaves out \
                    days without calls."
        .to_string();
    if chart.bars.iter().any(|bar| bar.unknown) {
        note.push_str(" A short grey bar is a day whose calls have no price.");
    }
    let row = RowSpec::new("usage.metric", "Bars show")
        .choice(&[("cost", "Cost"), ("tokens", "Tokens")], metric.key())
        .block(Block::Chart(chart))
        .block(Block::Table(bucket_table("days", "Day", rows)))
        .block(Block::Note(note));
    GroupSpec::new("days", "Per day", vec![row])
}

fn per_model(report: &UsageReport) -> GroupSpec {
    let rows = report.per_model.iter().map(|m| {
        let name = if m.model.trim().is_empty() {
            "(no model name)".to_string()
        } else {
            m.model.clone()
        };
        (name, &m.bucket)
    });
    table_group(
        "models",
        "Per model",
        bucket_table("models", "Model", rows),
        "Input includes cached input.",
    )
}

fn per_purpose(report: &UsageReport) -> GroupSpec {
    let total: u64 = report.per_purpose.iter().map(|p| p.requests).sum();
    let table = Table {
        id: "purposes".to_string(),
        name: "Purpose".to_string(),
        columns: vec![("Requests".to_string(), 80), ("Share".to_string(), 56)],
        rows: report
            .per_purpose
            .iter()
            .map(|p| TableRow {
                name: purpose_label(&p.purpose),
                cells: vec![
                    Cell::new(count(p.requests)),
                    Cell::new(percent(p.requests, total)),
                ],
                share: Some((p.requests, total)),
            })
            .collect(),
        empty: "No requests in this window.".to_string(),
    };
    table_group(
        "purposes",
        "Requests by purpose",
        table,
        "From the request ledger: every request sent, side jobs included, without prices. Each \
         provider's day starts at its own reset time.",
    )
}

/// A fixed sample report for the fixture backend and the gallery: a month of calls from a local
/// model and a priced one (one with a very long name), a provider with a daily limit, and the
/// ledger's requests by purpose. Built with the same code as the real report.
pub fn sample() -> UsageReport {
    const LONG: &str = "openrouter/anthropic/claude-sonnet-4.5-experimental-long-variant-name-2026-11-30";
    // (model, price per 1,000 tokens: None is a call with no price)
    let models: [(&str, Option<f64>); 3] = [
        ("qwen3-coder:30b", None),
        (LONG, Some(0.003)),
        ("openai/gpt-oss-120b", Some(0.0004)),
    ];
    let now_secs = NOW_MS / 1000;
    let mut rows = Vec::new();
    for (days_ago, calls) in [(0_i64, 12_i64), (1, 30), (2, 4), (5, 22), (9, 7)] {
        for i in 0..calls {
            let (model, price) = models[(i % 3) as usize];
            let tokens = 4_000 + i * 150;
            let output = 300 + i * 10;
            let cost = price
                .filter(|_| i % 4 != 0)
                .map(|p| p * (tokens + output) as f64 / 1000.0);
            rows.push(UsageRow {
                at: (now_secs - days_ago * 86_400 - i * 600) * 1000,
                model: model.to_string(),
                input_tokens: tokens,
                output_tokens: output,
                cache_read_tokens: 2_000,
                cache_write_tokens: 0,
                cost,
            });
        }
    }
    let day = |main: u64, review: u64, curator: u64, title: u64, approval: u64, btw: u64, limited: u64| {
        DayCounts {
            by_purpose: [
                ("main".to_string(), main),
                ("review".to_string(), review),
                ("curator".to_string(), curator),
                ("title".to_string(), title),
                ("approval".to_string(), approval),
                ("btw".to_string(), btw),
            ]
            .into(),
            rate_limited: limited,
        }
    };
    let today = athena_runtime::ledger::day_key(now_secs, 0);
    let yesterday = athena_runtime::ledger::day_key(now_secs - 86_400, 0);
    let history = Snapshot {
        version: 1,
        providers: [
            (
                "qwen-local".to_string(),
                ProviderDays {
                    days: [
                        (today.clone(), day(30, 3, 1, 12, 2, 1, 0)),
                        (yesterday.clone(), day(30, 0, 0, 4, 0, 0, 0)),
                    ]
                    .into(),
                    ..Default::default()
                },
            ),
            (
                "openrouter".to_string(),
                ProviderDays {
                    daily_limit: Some(800),
                    days: [(today.clone(), day(380, 20, 6, 2, 3, 0, 2))].into(),
                    ..Default::default()
                },
            ),
        ]
        .into(),
    };
    let mut report = summarize(&rows, &history, |_| 0, NOW_MS, 30);
    report.quotas = vec![QuotaRow {
        provider: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
        apart: None,
        used: 412,
        limit: 800,
        resets_at: now_secs + 5_400,
    }];
    report
}

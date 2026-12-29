//! The Usage page, headless over the fixture: what the figures and tables say, the states
//! (loading, empty, failed), the formatting of counts, prices and days, refreshing, and where
//! things sit at three window sizes with long model names and huge figures. The same page over a
//! real core and a temporary data folder is in `real_tests.rs`.

use athena_core::usage::{Bucket, DayRow, ModelRow, PurposeRow, UsageReport};

use super::super::Section;
use super::super::spec::{Block, GroupSpec, Press, Stat, Table};
use super::super::tests::{LARGE, MEDIUM, Rig, SMALL, rig};
use super::{Metric, count, day_chart, day_label, money, page, purpose_label, sample, thousands};
use crate::model::fixture::NOW_MS;

fn groups(report: UsageReport) -> Vec<GroupSpec> {
    page(Some(&Ok(report)), NOW_MS, None)
}

fn blocks(groups: &[GroupSpec]) -> impl Iterator<Item = &Block> {
    groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .flat_map(|r| r.blocks.iter())
}

fn table(groups: &[GroupSpec], id: &str) -> Table {
    blocks(groups)
        .find_map(|b| match b {
            Block::Table(t) if t.id == id => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no table {id}"))
}

fn headline(groups: &[GroupSpec]) -> (String, String) {
    blocks(groups)
        .find_map(|b| match b {
            Block::Headline { value, caption } => Some((value.clone(), caption.clone())),
            _ => None,
        })
        .expect("a headline")
}

fn stats(groups: &[GroupSpec]) -> Vec<(String, String)> {
    blocks(groups)
        .find_map(|b| match b {
            Block::Stats(stats) => Some(
                stats
                    .iter()
                    .map(|Stat { label, value }| (label.clone(), value.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .expect("the totals")
}

/// (name, cells, the cost's note) of each row.
fn rows(table: &Table) -> Vec<(String, Vec<String>, Option<String>)> {
    table
        .rows
        .iter()
        .map(|r| {
            (
                r.name.clone(),
                r.cells.iter().map(|c| c.text.clone()).collect(),
                r.cells.iter().find_map(|c| c.note.clone()),
            )
        })
        .collect()
}

fn bucket(calls: u64, input: u64, priced: u64, cost: Option<f64>) -> Bucket {
    Bucket {
        calls,
        input_tokens: input,
        output_tokens: input / 10,
        cache_read_tokens: input / 4,
        cache_write_tokens: 0,
        cost,
        priced,
    }
}

/// Three models (priced on all calls, on some, on none) over two days.
fn mixed() -> UsageReport {
    let day = |day: &str, bucket: Bucket| DayRow {
        day: day.into(),
        bucket,
    };
    let model = |model: &str, bucket: Bucket| ModelRow {
        model: model.into(),
        bucket,
    };
    let purpose = |purpose: &str, requests: u64| PurposeRow {
        purpose: purpose.into(),
        requests,
    };
    UsageReport {
        days: 30,
        today: "2026-11-30".into(),
        totals: bucket(10, 4_000, 5, Some(1.5)),
        per_day: vec![
            day("2026-11-30", bucket(8, 3_000, 5, Some(1.5))),
            day("2026-11-29", bucket(2, 1_000, 0, None)),
        ],
        per_model: vec![
            model("all-priced", bucket(3, 2_000, 3, Some(1.0))),
            model("some-priced", bucket(5, 1_500, 2, Some(0.5))),
            model("", bucket(2, 500, 0, None)),
        ],
        per_purpose: vec![purpose("main", 299), purpose("btw", 1)],
        rate_limited: 0,
        quotas: Vec::new(),
    }
}

#[test]
fn counts_prices_and_days_are_readable() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1_000), "1,000");
    assert_eq!(thousands(u64::MAX), "18,446,744,073,709,551,615");
    assert_eq!(count(9_999_999), "9,999,999");
    assert_eq!(count(12_340_000), "12.3M");
    assert_eq!(count(999_999_999), "1.0B", "the unit is chosen after rounding");
    assert_eq!(count(6_000_000_000_000), "6.0T");
    assert_eq!(count(u64::MAX), "18,446,744T");
    assert_eq!(money(0.0), "$0.00");
    assert_eq!(money(1234.5), "$1,234.50");
    assert_eq!(money(0.00123), "$0.0012", "a sub-cent price keeps its digits");
    assert_eq!(money(0.0000001), "<$0.0001", "a price is never shown as zero");
    assert_eq!(money(-3.0), "-$3.00");
    assert_eq!(money(6_000_000_000_000.0), "$6.0T");
    assert_eq!(day_label("2026-11-30"), "Mon 30 Nov");
    assert_eq!(day_label("2026-12-01"), "Tue 1 Dec");
    assert_eq!(day_label("not a day"), "not a day");
}

#[test]
fn every_purpose_has_a_label_and_an_unknown_one_keeps_its_name() {
    assert_eq!(purpose_label("main"), "Main turn");
    assert_eq!(purpose_label("btw"), "Side question (/btw)");
    assert_eq!(purpose_label("future"), "future");
    for purpose in athena_llm::observer::Purpose::ALL {
        let name = purpose.as_str();
        assert_ne!(purpose_label(name), name, "{purpose:?}");
    }
}

#[test]
fn partial_and_unknown_costs_say_so_in_every_table() {
    let groups = groups(mixed());
    let (value, caption) = headline(&groups);
    assert_eq!(value, "$1.50");
    assert!(
        caption.starts_with("Partial cost") && caption.contains("5 of 10"),
        "{caption}"
    );
    let models = rows(&table(&groups, "models"));
    assert_eq!(models[0].0, "all-priced");
    assert_eq!((models[0].1[3].as_str(), models[0].2.as_deref()), ("$1.00", None));
    assert_eq!(
        (models[1].1[3].as_str(), models[1].2.as_deref()),
        ("$0.50", Some("2 of 5 priced"))
    );
    assert_eq!(models[2].0, "(no model name)");
    assert_eq!((models[2].1[3].as_str(), models[2].2.as_deref()), ("unknown", None));
    let days = rows(&table(&groups, "days"));
    assert_eq!(days[0].0, "Mon 30 Nov");
    assert_eq!(days[0].1, ["8", "3,000", "300", "$1.50"]);
    assert_eq!(days[1].1[3], "unknown");
    let purposes = table(&groups, "purposes");
    let shown: Vec<(String, Vec<String>)> =
        rows(&purposes).into_iter().map(|r| (r.0, r.1)).collect();
    assert_eq!(
        shown,
        [
            ("Main turn".to_string(), vec!["299".to_string(), "100%".to_string()]),
            ("Side question (/btw)".to_string(), vec!["1".to_string(), "<1%".to_string()]),
        ]
    );
    assert_eq!(purposes.rows[0].share, Some((299, 300)));
    // The bars compare with the busiest model, which is the second here.
    assert_eq!(table(&groups, "models").rows[0].share, Some((3, 5)));
    let totals = stats(&groups);
    let stat = |label: &str| {
        totals
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(stat("Model calls"), Some("10"));
    assert_eq!(stat("Total tokens"), Some("4,400"));
    assert_eq!(stat("Cached input"), Some("1,000"));
    assert_eq!(stat("Uncached input"), Some("3,000"), "input includes what was cached");
    assert_eq!(stat("Rate limited (429)"), Some("0"));
}

#[test]
fn with_no_price_the_headline_is_the_tokens_and_never_a_zero_cost() {
    let mut report = mixed();
    report.totals = bucket(10, 4_000, 0, None);
    report.rate_limited = 2;
    let unpriced = groups(report);
    let (value, caption) = headline(&unpriced);
    assert_eq!(value, "4,400");
    assert!(caption.contains("Cost unknown"), "{caption}");
    assert!(stats(&unpriced).contains(&("Rate limited (429)".to_string(), "2".to_string())));
    let mut report = mixed();
    report.totals = bucket(10, 4_000, 10, Some(2.0));
    let (value, caption) = headline(&groups(report));
    assert_eq!(value, "$2.00");
    assert!(!caption.contains("Partial"), "{caption}");
}

#[test]
fn an_empty_report_is_one_message_and_requests_without_calls_still_show() {
    let empty = UsageReport {
        days: 30,
        ..Default::default()
    };
    let nothing = groups(empty.clone());
    assert_eq!(nothing.len(), 1);
    assert!(matches!(blocks(&nothing).next(), Some(Block::Message(lines))
        if lines[0] == "No model calls in the last 30 days."));
    // A title or a judge call without a stored call: the ledger's table is there.
    let mut only_requests = empty;
    only_requests.per_purpose = mixed().per_purpose;
    let groups = groups(only_requests);
    assert!(table(&groups, "models").rows.is_empty());
    assert_eq!(table(&groups, "purposes").rows.len(), 2);
}

#[test]
fn a_page_is_nothing_while_it_is_read_or_when_it_failed() {
    assert!(page(None, 0, None).is_empty());
    assert!(page(Some(&Err("locked".into())), 0, None).is_empty());
}

#[test]
fn the_sample_adds_up_and_has_a_quota() {
    let report = sample();
    let by_day: u64 = report.per_day.iter().map(|d| d.bucket.calls).sum();
    let by_model: u64 = report.per_model.iter().map(|m| m.bucket.calls).sum();
    assert_eq!((by_day, by_model), (report.totals.calls, report.totals.calls));
    let groups = groups(report);
    let quota = groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .find(|r| r.id == "quota:openrouter")
        .expect("the quota row");
    assert!(quota.blocks.contains(&Block::Meter {
        used: 412,
        limit: 800
    }));
    assert!(
        quota.description.starts_with("Resets in 1 h 30 min"),
        "{}",
        quota.description
    );
}

/// The sample with figures as large as they get and a model name without a break.
fn huge() -> UsageReport {
    let mut report = sample();
    let big = Bucket {
        calls: 9_999_999,
        input_tokens: u64::MAX / 2,
        output_tokens: 999_000_000_000,
        cache_read_tokens: 9_999_999,
        cache_write_tokens: 0,
        cost: Some(9_999_999.99),
        priced: 9_999_998,
    };
    report.totals = big.clone();
    report.per_model[0].model = "m".repeat(200);
    report.per_model[0].bucket = big.clone();
    report.per_day[0].bucket = big;
    report.per_purpose[0].requests = u64::MAX / 1000;
    report
}

#[test]
fn the_tables_line_up_and_nothing_sticks_out_at_three_widths() {
    for window in [SMALL, MEDIUM, LARGE] {
        for report in [sample(), huge()] {
            let mut rig = rig(window);
            rig.show(Section::Usage);
            let shown = report.clone();
            rig.with(move |v, _, cx| v.show_usage(Some(Ok(shown)), cx));
            let layout = rig.layout();
            let mut check = layout.check();
            check
                .inside("settings-page", "settings")
                .no_overflow("settings");
            let page = layout.bounds("settings-page");
            for (id, rows, columns) in [
                ("days", report.per_day.len(), 4),
                ("models", report.per_model.len(), 4),
                ("purposes", report.per_purpose.len(), 2),
            ] {
                let table = layout.bounds(&format!("table:{id}"));
                assert!(
                    table.left() >= page.left() && table.right() <= page.right(),
                    "{window:?} {id}"
                );
                for row in 0..rows {
                    let name = layout.bounds(&format!("name:{id}:{row}"));
                    assert!(
                        name.size.width.as_f32() >= 100.,
                        "{window:?} {id}: the name has {name:?}"
                    );
                    let first = layout.bounds(&format!("td:{id}:{row}:0"));
                    assert!(name.right() <= first.left(), "{window:?} {id} {row}");
                    for column in 0..columns {
                        let cell = format!("td:{id}:{row}:{column}");
                        let head = layout.bounds(&format!("th:{id}:{column}"));
                        let at = layout.bounds(&cell);
                        assert_eq!(at.right(), head.right(), "{window:?} {cell}");
                        assert!(at.right() <= table.right(), "{window:?} {cell}");
                        // The figure fits its column, on one line.
                        let text = format!("cell:{id}:{row}:{column}");
                        check.inside(&text, &cell);
                        let height = layout.bounds(&text).size.height.as_f32();
                        assert!(height <= 20.5, "{window:?} {text} wraps: {height}");
                    }
                }
            }
            check.assert();
        }
    }
}

#[test]
fn the_chosen_section_is_scrolled_into_the_list() {
    fn in_view(rig: &mut Rig, slug: &str) {
        let layout = rig.layout();
        let list = layout.bounds("settings-sections");
        let row = layout.bounds(&format!("nav:{slug}"));
        assert!(
            row.top() >= list.top() && row.bottom() <= list.bottom(),
            "{slug} at {row:?} is outside {list:?}"
        );
    }
    for window in [SMALL, MEDIUM] {
        let mut rig = rig(window);
        rig.show(Section::Usage);
        in_view(&mut rig, "usage");
        // As the arrow keys do: down wraps to the first, up to the last again.
        rig.with(|v, _, cx| v.step_section(1, cx));
        in_view(&mut rig, "general");
        rig.with(|v, _, cx| v.step_section(-1, cx));
        in_view(&mut rig, "usage");
    }
}

/// A screen opened straight on Usage (a link), not moved there: the story's first frames.
#[test]
fn a_screen_opened_on_usage_shows_its_row_in_the_list() {
    let story = crate::gallery::all()
        .into_iter()
        .find(|s| s.name == "usage")
        .expect("the usage story");
    let mut cx = crate::testing::headless_app();
    let window = crate::gallery::open_story(&mut cx, story, 0, crate::theme::ThemeChoice::T3Light);
    let layout = crate::testing::layout(&mut cx, window);
    let list = layout.bounds("settings-sections");
    let row = layout.bounds("nav:usage");
    assert!(
        row.top() >= list.top() && row.bottom() <= list.bottom(),
        "usage at {row:?} is outside {list:?}"
    );
}

#[test]
fn the_loading_failed_and_empty_states_are_drawn_and_refresh_reads_again() {
    let mut rig = rig(MEDIUM);
    rig.show(Section::Usage);
    rig.with(|v, _, cx| v.show_usage(None, cx));
    assert!(rig.has("loading"), "loading");
    assert!(!rig.has("group:totals"));
    rig.with(|v, _, cx| v.show_usage(Some(Err("the database is locked".into())), cx));
    assert!(rig.has("load-failed"), "failed");
    // The button reads the report from the backend again: the fixture's sample.
    rig.click("usage-refresh");
    assert!(!rig.has("load-failed"));
    assert!(rig.has("table:models"));
    rig.with(|v, _, cx| {
        let empty = UsageReport {
            days: 30,
            ..Default::default()
        };
        v.show_usage(Some(Ok(empty)), cx)
    });
    assert!(rig.has("row:totals:empty") && !rig.has("table:models"), "empty");
    rig.layout().check().no_overflow("settings").assert();
    // No other page has the button.
    rig.show(Section::General);
    assert!(!rig.has("usage-refresh"));
}

/// CP12.13: thirty bars whatever the days had, the empty ones in their place, heights against
/// the largest day of the chosen measure, and a day with no price said as such.
#[core::prelude::v1::test]
fn the_days_are_thirty_bars_of_cost_or_tokens() {
    let report = mixed();
    let cost = day_chart(&report, Metric::Cost);
    assert_eq!(cost.bars.len(), 30);
    assert_eq!(cost.top, money(1.5));
    assert_eq!(cost.ends[1], "Today");
    let (today, before) = (&cost.bars[29], &cost.bars[28]);
    assert_eq!((today.height, today.unknown), (1000, false));
    assert!(today.tip.contains("(5 of 8 priced)"), "{}", today.tip);
    assert_eq!((before.height, before.unknown), (0, true));
    assert!(before.tip.contains("cost unknown, 2 calls"), "{}", before.tip);
    assert!(cost.bars[..28].iter().all(|b| b.height == 0 && !b.unknown));
    assert!(cost.bars[0].tip.ends_with("no calls"), "{}", cost.bars[0].tip);

    let tokens = day_chart(&report, Metric::Tokens);
    assert_eq!(tokens.bars[29].height, 1000);
    assert_eq!(tokens.bars[28].height, 333);
    assert!(tokens.top.ends_with(" tokens"), "{}", tokens.top);
    assert!(tokens.name.starts_with("Tokens by day"), "{}", tokens.name);
}

/// CP12.13: the chart stands over the table, thirty columns in its plot, and the choice redraws
/// it in the other measure.
#[core::prelude::v1::test]
fn the_usage_page_draws_the_days_over_the_table() {
    for window in [SMALL, MEDIUM, LARGE] {
        let mut rig = rig(window);
        rig.show(Section::Usage);
        let layout = rig.layout();
        let mut check = layout.check();
        check
            .inside("chart:days", "group:days")
            .inside("day:days:0", "plot:days")
            .inside("day:days:29", "plot:days");
        check.assert();
        assert!(layout.get("day:days:30").is_err());
        assert!(layout.bounds("chart:days").bottom() <= layout.bounds("table:days").top());
        rig.press("usage.metric", Press::Pick("tokens".into()));
        assert!(
            rig.layout().get("choice:usage.metric:tokens").is_ok(),
            "still there"
        );
    }
}

/// CP12.13: a day with calls always has a bar, beside a day a thousand times larger and when all
/// of it was free; the bars start on tokens when nothing cost anything.
#[core::prelude::v1::test]
fn a_day_with_calls_is_never_drawn_as_an_empty_one() {
    let mut report = mixed();
    report.per_day[0].bucket.input_tokens = 20_000_000;
    report.per_day[1].bucket.input_tokens = 5;
    report.per_day[1].bucket.output_tokens = 0;
    let tokens = day_chart(&report, Metric::Tokens);
    assert_eq!((tokens.bars[29].height, tokens.bars[28].height), (1000, 1));
    assert_eq!(tokens.bars[27].height, 0);
    for day in &mut report.per_day {
        day.bucket.cost = Some(0.0);
    }
    report.totals.cost = Some(0.0);
    let cost = day_chart(&report, Metric::Cost);
    assert_eq!((cost.bars[29].height, cost.bars[28].height, cost.bars[27].height), (1, 1, 0));
    let chart = groups(report)
        .into_iter()
        .flat_map(|g| g.rows)
        .flat_map(|r| r.blocks)
        .find_map(|b| match b {
            Block::Chart(chart) => Some(chart),
            _ => None,
        })
        .unwrap();
    assert!(chart.name.starts_with("Tokens"), "{}", chart.name);
}

//! A failed request that is tried again (CP11.14): the row at the end of the conversation with the
//! error, the countdown, "Attempt 2 of 4", Retry now and Stop, and the same for a subagent as a
//! line under its task. The core decides about the tries (`CoreEvent::Retry`); this only shows the
//! wait. The row is no row of the timeline: it is drawn under the newest one, where the "still
//! producing" dots are otherwise ([`ThreadModel::retry_row`]), so nothing of it stays when the try
//! is answered or the turn ends.
//!
//! t3code: none, it has no such row; the head is laid out as every row's here (`thread/edge.rs`)
//! and the buttons are those of the Retry question (`thread/view.rs`).

use std::time::Duration;

use athena_core::RetryEvent;
use athena_core::request_retry::wait_label;
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, assets::IconName,
    component::Sizable as _, component::Size as KitSize, div, prelude::FluentBuilder as _, px,
};

use super::edge::{ICON_BOX, ICON_GAP};
use super::model::ThreadModel;
use crate::design::{
    Button,
    button::{self, Variant},
    icons::icon,
    motion,
    tokens::text,
};
use crate::design::tooltip::TipExt as _;
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// A request being tried again, as the screen counts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRetry {
    pub error: SharedString,
    pub attempt: usize,
    pub of: usize,
    /// When the wait ends; `None` once the try is on its way.
    pub until_ms: Option<i64>,
}

impl RequestRetry {
    /// What `event` makes of `now`, the retry shown so far: `None` when there is none any more.
    pub fn after(now: Option<Self>, event: &RetryEvent, now_ms: i64) -> Option<Self> {
        match event {
            RetryEvent::Waiting {
                error,
                attempt,
                of,
                wait,
                ..
            } => Some(Self {
                error: error.clone().into(),
                attempt: *attempt,
                of: *of,
                until_ms: Some(now_ms + wait.as_millis() as i64),
            }),
            // The error stays in sight until the try is answered.
            RetryEvent::Trying { attempt, of } => Some(Self {
                error: now.map(|now| now.error).unwrap_or_default(),
                attempt: *attempt,
                of: *of,
                until_ms: None,
            }),
            RetryEvent::Over => None,
        }
    }

    /// A subagent's `subagent.retry` payload as the event it stands for.
    pub fn event_of(payload: &serde_json::Value) -> Option<RetryEvent> {
        let number = |key: &str| payload.get(key).and_then(serde_json::Value::as_u64);
        let (attempt, of) = (
            number("attempt").unwrap_or_default() as usize,
            number("of").unwrap_or_default() as usize,
        );
        match payload.get("state")?.as_str()? {
            "waiting" => Some(RetryEvent::Waiting {
                error: payload.get("error")?.as_str()?.to_string(),
                attempt,
                of,
                wait: Duration::from_millis(number("wait_ms")?),
                dropped_thinking: false,
            }),
            "trying" => Some(RetryEvent::Trying { attempt, of }),
            _ => Some(RetryEvent::Over),
        }
    }

    /// "Trying again in 12 seconds · Attempt 2 of 4".
    pub fn progress(&self, now_ms: i64) -> String {
        let left = self
            .until_ms
            .map(|until| (until - now_ms).max(0) as u64)
            .map(|ms| ms.div_ceil(1000))
            .filter(|seconds| *seconds > 0);
        let when = match left {
            Some(seconds) => format!("Trying again in {}", wait_label(seconds)),
            None => "Trying again".to_string(),
        };
        format!("{when} \u{b7} Attempt {} of {}", self.attempt, self.of)
    }
}

/// The row under the newest one. `key`: that row's.
pub fn retry_row(
    model: &Entity<ThreadModel>,
    key: u64,
    retry: &RequestRetry,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let waits = retry.until_ms.is_some();
    let progress = retry.progress(model.read(cx).now_ms());
    let (now, stop) = (model.clone(), model.clone());
    let tip = retry.error.clone();
    div()
        .id("request-retry")
        .flex()
        .items_center()
        .gap(px(8.))
        .pt(px(8.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .child(
            div()
                .id("request-retry-icon")
                .w(px(ICON_BOX))
                .mr(px(ICON_GAP - 8.))
                .flex_shrink_0()
                .self_start()
                .pt(px(3.))
                .child(if waits {
                    icon(IconName::TriangleAlert)
                        .with_size(KitSize::Size(px(14.)))
                        .text_color(palette.warning_foreground.hsla())
                        .into_any_element()
                } else {
                    motion::spinner(("request-retry-ring", key as usize), 14.).into_any_element()
                })
                .probe(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("request-retry-error")
                        .min_w_0()
                        .truncate()
                        .text_color(palette.foreground.hsla())
                        .child(retry.error.clone())
                        // One line: a longer error is whole in its tip (and in the notice, if
                        // every try fails).
                        .tip(move |window, cx| {
                            crate::design::tooltip::view(tip.clone(), None, window, cx)
                        })
                        .probe(),
                )
                .child(
                    div()
                        .id("request-retry-progress")
                        .min_w_0()
                        .truncate()
                        .text_color(palette.muted_foreground.hsla())
                        .child(progress)
                        .probe(),
                ),
        )
        .when(waits, |d| {
            d.child(
                Button::new("request-retry-now", "Retry now")
                    .variant(Variant::Outline)
                    .size(button::Size::Xs)
                    .on_click(move |_, _, cx| now.update(cx, |m, cx| m.retry_request_now(cx))),
            )
        })
        .child(
            Button::new("request-retry-stop", "Stop")
                .variant(Variant::Outline)
                .size(button::Size::Xs)
                .on_click(move |_, _, cx| stop.update(cx, |m, cx| m.stop_turn(cx))),
        )
        .probe()
        .into_any_element()
}

/// The line under a delegated task whose subagent waits: no buttons (Stop ends the whole turn,
/// and there is one wait per subagent).
pub fn subtask_line(retry: &RequestRetry, now_ms: i64) -> String {
    let error = retry.error.trim_end_matches(['.', ' ']);
    let progress = retry.progress(now_ms);
    if error.is_empty() {
        progress
    } else {
        format!("{error} \u{b7} {progress}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn waiting(attempt: usize, wait: Duration) -> RetryEvent {
        RetryEvent::Waiting {
            error: "Server error (503): busy.".into(),
            attempt,
            of: 4,
            wait,
            dropped_thinking: false,
        }
    }

    #[test]
    fn the_countdown_never_shows_zero_and_the_try_keeps_the_error() {
        let shown = RequestRetry::after(None, &waiting(2, Duration::from_secs(12)), 1_000).unwrap();
        for (now, says) in [
            (1_000, "Trying again in 12 seconds \u{b7} Attempt 2 of 4"),
            (1_001, "Trying again in 12 seconds \u{b7} Attempt 2 of 4"),
            (12_000, "Trying again in 1 second \u{b7} Attempt 2 of 4"),
            (12_999, "Trying again in 1 second \u{b7} Attempt 2 of 4"),
            (13_000, "Trying again \u{b7} Attempt 2 of 4"),
            (99_000, "Trying again \u{b7} Attempt 2 of 4"),
        ] {
            assert_eq!(shown.progress(now), says, "at {now}");
        }
        let trying = RequestRetry::after(
            Some(shown),
            &RetryEvent::Trying { attempt: 2, of: 4 },
            13_000,
        )
        .unwrap();
        assert_eq!(trying.until_ms, None);
        assert_eq!(trying.error, "Server error (503): busy.");
        assert_eq!(
            RequestRetry::after(Some(trying), &RetryEvent::Over, 0),
            None
        );
    }

    #[test]
    fn a_subagents_payload_reads_as_the_event() {
        let payload = json!({
            "state": "waiting", "error": "Server error (503): busy.", "attempt": 1, "of": 4,
            "wait_ms": 5000,
        });
        assert_eq!(
            RequestRetry::event_of(&payload),
            Some(waiting(1, Duration::from_secs(5)))
        );
        assert_eq!(
            RequestRetry::event_of(&json!({"state": "trying", "attempt": 1, "of": 4})),
            Some(RetryEvent::Trying { attempt: 1, of: 4 })
        );
        assert_eq!(
            RequestRetry::event_of(&json!({"state": "over"})),
            Some(RetryEvent::Over)
        );
        assert_eq!(RequestRetry::event_of(&json!({})), None);
        let shown = RequestRetry::after(None, &waiting(1, Duration::from_secs(5)), 0).unwrap();
        assert_eq!(
            subtask_line(&shown, 0),
            "Server error (503): busy \u{b7} Trying again in 5 seconds \u{b7} Attempt 1 of 4"
        );
    }
}

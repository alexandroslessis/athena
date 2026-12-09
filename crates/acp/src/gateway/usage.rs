//! What a turn cost, as `session.usage` and `message.complete` carry it. The numbers are
//! `athena_core::usage`; this file is the JSON.

use athena_core::usage::UsageSnapshot;
use serde_json::{Value, json};

use super::Gateway;

impl Gateway {
    /// The status bar's usage (`session.usage` / `message.complete`'s `usage`): the session's token
    /// totals, how full the context is (the last call's input tokens against the model's window)
    /// and the average generation speed.
    pub(super) fn usage_snapshot(&self, id: &str, last_input: Option<usize>) -> Value {
        usage_json(&self.core.usage_snapshot(id, last_input))
    }
}

fn usage_json(snapshot: &UsageSnapshot) -> Value {
    let totals = &snapshot.totals;
    let mut usage = json!({
        "model": snapshot.model,
        "input": totals.input_tokens,
        "output": totals.output_tokens,
        "total": totals.input_tokens + totals.output_tokens,
        "calls": totals.calls,
        "avg_tps": snapshot.avg_tps,
    });
    if let Some(context) = snapshot.context {
        usage["context_used"] = json!(context.used);
        usage["context_max"] = json!(context.max);
        usage["context_percent"] = json!(context.percent());
        usage["context_source"] = json!("provider_usage");
        usage["context_estimated"] = json!(false);
    }
    // The status bar's allowance gauge (`plan_gauge`, which the page draws as "<label> <n>%"
    // with the reset time in its tooltip) carries the day's request quota when there is one.
    if let Some(quota) = snapshot.quota {
        usage["plan_gauge"] = json!({
            "id": "requests",
            "label": format!("Requests {}/{}", quota.used, quota.limit),
            "used_bp": quota.used_bp,
            "resets_at_ms": quota.resets_at_ms,
        });
    }
    usage
}

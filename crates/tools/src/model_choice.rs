//! Which model and effort a subagent runs on (CP11.23), and the question that lets the user choose
//! them before a `delegate_task` call starts anything. The runtime fills each row in with the
//! agent's choice, else the default ([`ModelsRequest`]); the front end's panel answers with a pick
//! for every row, or that the user does not want them started ([`ModelsOutcome`]).
//!
//! An effort goes by the picker's names here ([`EFFORTS`]: `off` ... `ultra`), which is what the
//! panel, the card and the settings show; [`wire_effort`] is what a request carries.

use serde::{Deserialize, Serialize};

/// The efforts there are, in the picker's order. `none` is accepted for `off`.
pub const EFFORTS: [&str; 8] = [
    "off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

/// `name` as one of [`EFFORTS`]; `None` when it is not one.
pub fn effort_id(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("none") {
        return Some("off");
    }
    EFFORTS
        .into_iter()
        .find(|effort| name.eq_ignore_ascii_case(effort))
}

/// The effort a request carries: `off` is `none` there, and there is no more than `max`.
pub fn wire_effort(id: &str) -> &str {
    match id {
        "off" => "none",
        "ultra" => "max",
        other => other,
    }
}

/// A model of a configured provider, with an effort (`None`: nothing is sent, the provider's own
/// default).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPick {
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl ModelPick {
    /// `provider/model`, as `delegate_task` names it.
    pub fn name(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }

    /// The same model, whatever the effort.
    pub fn same_model(&self, other: &Self) -> bool {
        self.provider == other.provider && self.model == other.model
    }
}

/// One subagent about to start: what it is to do, and what it runs on unless the user says
/// otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelTask {
    /// What the call names it (`asker::given_title`); may be empty.
    pub title: String,
    pub goal: String,
    pub pick: ModelPick,
    /// The agent it runs as (CP11.26), when the call names one.
    pub agent: Option<String>,
}

/// The subagents of one `delegate_task` call, before any of them starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelsRequest {
    pub tasks: Vec<ModelTask>,
}

/// What came of asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelsOutcome {
    /// Start them on these, one for each task, in order.
    Start(Vec<ModelPick>),
    /// The user does not want them started.
    Declined,
    /// The question went away unanswered: the turn was stopped.
    Stopped,
    /// Nobody can be asked here: they start as they were filled in.
    NotAsked,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_effort_has_one_name_here_and_one_on_the_wire() {
        assert_eq!(effort_id("none"), Some("off"));
        assert_eq!(effort_id(" High "), Some("high"));
        assert_eq!(effort_id("turbo"), None);
        assert_eq!(effort_id(""), None);
        assert_eq!(wire_effort("off"), "none");
        assert_eq!(wire_effort("ultra"), "max");
        assert_eq!(wire_effort("low"), "low");
    }
}

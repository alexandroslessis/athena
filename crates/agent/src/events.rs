use athena_llm::conversation::{
    message::{Message, MessageUsage},
    token_usage::ProviderUsage,
    Conversation,
};
use rmcp::model::ServerNotification;

#[derive(Clone, Debug)]
pub enum AgentEvent {
    Message(Message),
    Usage(ProviderUsage),
    MessageUsage {
        message_id: Option<String>,
        usage: MessageUsage,
    },
    McpNotification((String, ServerNotification)),
    HistoryReplaced(Conversation),
    /// Context compression started (the summary request is running).
    Compacting,
    /// Context compression finished; the request is now about `tokens` tokens.
    Compacted {
        tokens: usize,
    },
    /// Context compression was skipped (`None`: nothing to summarize) or failed.
    CompactionFailed(Option<String>),
    /// A `delegate_task` child (`task`) started a tool call (`text`), under the parent's call.
    SubagentProgress {
        tool_call_id: String,
        task: usize,
        text: String,
    },
    /// A `delegate_task` child's activity for the desktop page:
    /// `kind` is `start`, `tool`, `thinking`, `progress` or `complete`; `payload` is the
    /// `SubagentEventPayload`.
    Subagent {
        kind: &'static str,
        payload: serde_json::Value,
    },
    /// A `delegate_task` child's timeline moved on (CP11.21): a batch of changes to its log, about
    /// ten a second while it streams (`subagent_log`).
    SubagentSteps(std::sync::Arc<crate::subagent_log::SubagentSteps>),
    /// A line for the transcript's status row (`status.update`): `kind` is the page's own kind
    /// name, `text` what it shows. Used for "ran after reading untrusted content" (Phase 6).
    Status {
        kind: &'static str,
        text: String,
    },
    /// A failed request is tried again (CP11.14).
    Retry(crate::retry::RetryEvent),
    /// Live progress from inside a running tool call (the terminal's output tail).
    /// Emitted from the tool's own thread, throttled there.
    ToolProgress {
        tool_call_id: String,
        name: String,
        progress: f64,
        message: String,
    },
}

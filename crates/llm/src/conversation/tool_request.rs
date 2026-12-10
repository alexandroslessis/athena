use super::message::{ToolRequest, TOOL_META_PROVIDER_INDEX_KEY};

impl ToolRequest {
    pub fn to_readable_string(&self) -> String {
        match &self.tool_call {
            Ok(tool_call) => {
                format!(
                    "Tool: {}, Args: {}",
                    tool_call.name,
                    serde_json::to_string_pretty(&tool_call.arguments)
                        .unwrap_or_else(|_| "<<invalid json>>".to_string())
                )
            }
            Err(e) => format!("Invalid tool call: {}", e),
        }
    }

    /// Provider-reported index of this tool call within the streamed response.
    /// See [`TOOL_META_PROVIDER_INDEX_KEY`].
    pub fn provider_index(&self) -> Option<i32> {
        self.tool_meta
            .as_ref()
            .and_then(|v| v.get(TOOL_META_PROVIDER_INDEX_KEY))
            .and_then(|v| v.as_i64())
            .map(|index| index as i32)
    }
}

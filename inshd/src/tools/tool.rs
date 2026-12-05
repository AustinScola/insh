//! A tool which the inference engine can use.

use super::tool_context::ToolContext;

use ai_client::ToolDefinition;

use serde_json::Value;

/// A tool which the inference engine can use.
///
/// The tools which only read, and which the engine asks for one after another, are used at once,
/// which is why a tool has to be shareable between threads.
pub trait Tool: Send + Sync {
    /// Return the name which the inference engine asks for the tool by.
    fn name(&self) -> &'static str;

    /// Return what the inference engine is told about the tool.
    fn definition(&self) -> ToolDefinition;

    /// Return what to show while the tool is being used with some input.
    fn activity(&self, input: &Value) -> String;

    /// Return whether the tool only reads, so that using it at the same time as other tools which
    /// only read cannot change what comes of any of them.
    fn reads_only(&self) -> bool {
        false
    }

    /// Return whether the inference engine is only told about the tool once it searches for it,
    /// which keeps a tool which is seldom used from taking up room in every request.
    fn deferred(&self) -> bool {
        false
    }

    /// Use the tool, and return what it said or why it failed.
    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String>;
}

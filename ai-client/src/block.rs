//! A block of a message.

use super::tool::{ServerToolUse, ToolCall, ToolResult};

/// A block of a message.
///
/// A message is a list of these, in the order the engine sent them, which is how it has to be sent
/// back: an engine checks what it is told it thought against what it thought, where it is in the
/// reply included, and refuses the conversation when they are not the same.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Text.
    Text(String),
    /// Thinking which can be read.
    Thinking {
        /// What was thought.
        text: String,
        /// What the engine checks the thinking against.
        signature: String,
    },
    /// Thinking which was encrypted before it was sent.
    Redacted {
        /// The encrypted thinking.
        data: String,
    },
    /// The engine asking to use a tool.
    ToolUse(ToolCall),
    /// What came of a tool the engine asked to use.
    ToolResult(ToolResult),
    /// A tool which the engine used itself, along with what came of it.
    ServerToolUse(ServerToolUse),
}

//! A message in a conversation.

use super::block::Block;
use super::tool::ToolCall;

use serde::Serialize;
use typed_builder::TypedBuilder;

/// Who sent a message.
#[derive(Serialize, Debug, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The person using insh.
    User,
    /// The inference engine.
    Assistant,
}

/// A message in a conversation.
#[derive(TypedBuilder, Debug, Clone, PartialEq)]
pub struct Message {
    /// Who sent the message.
    pub role: Role,
    /// What the message is made of, in the order it was sent.
    #[builder(default)]
    pub blocks: Vec<Block>,
}

impl Message {
    /// Return the text of the message.
    pub fn text(&self) -> String {
        let mut text: String = String::new();
        for block in &self.blocks {
            if let Block::Text(said) = block {
                text.push_str(said);
            }
        }
        return text;
    }

    /// Return the tools the engine asked to use.
    pub fn tool_calls(&self) -> Vec<ToolCall> {
        return self
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::ToolUse(call) => Some(call.clone()),
                _ => None,
            })
            .collect();
    }

    /// Return whether the message is what came of tools.
    pub fn has_tool_results(&self) -> bool {
        return self
            .blocks
            .iter()
            .any(|block| matches!(block, Block::ToolResult(_)));
    }
}

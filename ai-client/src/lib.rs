/*!
Streams replies from an AI inference engine.
*/
#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![allow(clippy::needless_return)]

mod anthropic;
mod api;
mod block;
mod chunk;
mod client;
mod delta;
mod effort;
mod error;
mod message;
mod openai;
mod reply;
mod sse;
mod stream;
mod tool;
mod usage;

pub use api::Api;
pub use block::Block;
pub use chunk::Chunk;
pub use client::{AiClient, ChatOptions};
pub use effort::Effort;
pub use error::ChatError;
pub use message::{Message, Role};
pub use stream::ChatStream;
pub use tool::{ServerToolUse, ToolCall, ToolChoice, ToolDefinition, ToolResult};
pub use usage::Usage;

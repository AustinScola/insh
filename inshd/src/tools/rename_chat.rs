//! Renames the chat of the agent.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use insh_db::{chats, DbConnPool};

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "rename-chat";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Rename this conversation. Only do this when the user asks.";

/// Renames the chat of the agent.
#[derive(TypedBuilder)]
pub struct RenameChat {
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// What to call it.
    title: String,
}

impl ToolInput for Input {}

impl Tool for RenameChat {
    fn deferred(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::builder()
            .name(NAME)
            .description(DESCRIPTION)
            .input_schema(json!({
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "What to call it.",
                    },
                },
                "required": ["title"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("title").and_then(Value::as_str) {
            Some(title) => format!("Renaming the chat to \u{201c}{}\u{201d}", title),
            None => "Renaming the chat".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let title: &str = input.title.trim();
        if title.is_empty() {
            return Err("No title was given.".to_string());
        }

        chats::rename(&self.db_conn_pool, context.chat_id(), title)
            .map_err(|error| format!("Failed to rename the chat: {}", error))?;

        return Ok(format!("Renamed it to \u{201c}{}\u{201d}.", title));
    }
}

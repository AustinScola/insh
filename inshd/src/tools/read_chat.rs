//! Reads a chat.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use insh_db::chats::{self, Chat, Message};
use insh_db::DbConnPool;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "read-chat";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Read a past conversation with the user, or the conversation of a \
     subagent, by its id.";

/// Reads a chat.
#[derive(TypedBuilder)]
pub struct ReadChat {
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The chat.
    id: i64,
}

impl ToolInput for Input {}

impl Tool for ReadChat {
    fn deferred(&self) -> bool {
        true
    }

    fn reads_only(&self) -> bool {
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
                    "id": {
                        "type": "integer",
                        "description": "The id of the conversation.",
                    },
                },
                "required": ["id"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("id").and_then(Value::as_i64) {
            Some(id) => format!("Reading chat {}", id),
            None => "Reading a chat".to_string(),
        }
    }

    fn call(&self, input: &Value, _context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        let chat: Chat = chats::get(&self.db_conn_pool, input.id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?
            .ok_or_else(|| format!("There is no chat {}.", input.id))?;
        let messages: Vec<Message> = chats::messages(&self.db_conn_pool, input.id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?;

        let mut said: Vec<String> = vec![format!(
            "\u{201c}{}\u{201d}, started in {}, last used {}.",
            chat.title,
            chat.dir,
            chat.updated.format("%A, %B %-d, %Y")
        )];
        said.extend(
            messages
                .iter()
                .map(|message| format!("{}: {}", message.role, message.content)),
        );
        return Ok(said.join("\n\n"));
    }
}

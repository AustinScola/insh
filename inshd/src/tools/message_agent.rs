//! Messages another agent.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::agents::AgentsHandle;

use ai_client::ToolDefinition;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "message-agent";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Send a message to another agent in the same tree as you, like the \
     agent which started you or a subagent you started. It arrives as a new turn for it, \
     saying it is from you.";

/// Messages another agent.
#[derive(TypedBuilder)]
pub struct MessageAgent {
    /// Something to ask the agents with.
    agents: AgentsHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The agent.
    id: i64,
    /// What to say.
    text: String,
}

impl ToolInput for Input {}

impl Tool for MessageAgent {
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
                    "id": {
                        "type": "integer",
                        "description": "The id of the agent.",
                    },
                    "text": {
                        "type": "string",
                        "description": "What to say.",
                    },
                },
                "required": ["id", "text"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("id").and_then(Value::as_i64) {
            Some(id) => format!("Messaging agent {}", id),
            None => "Messaging an agent".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        self.agents.tell(context.chat_id(), input.id, input.text)?;

        return Ok(format!("Sent it to agent {}.", input.id));
    }
}

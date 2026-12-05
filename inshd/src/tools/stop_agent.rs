//! Stops an agent.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::agents::AgentsHandle;

use ai_client::ToolDefinition;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "stop-agent";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Stop an agent, along with every subagent it started. A subagent \
     stops itself with its own id once it is done.";

/// Stops an agent.
#[derive(TypedBuilder)]
pub struct StopAgent {
    /// Something to ask the agents with.
    agents: AgentsHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The agent.
    id: i64,
}

impl ToolInput for Input {}

impl Tool for StopAgent {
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
                },
                "required": ["id"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("id").and_then(Value::as_i64) {
            Some(id) => format!("Stopping agent {}", id),
            None => "Stopping an agent".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        self.agents.stop(context.chat_id(), input.id)?;

        return Ok(format!("Stopped agent {}.", input.id));
    }
}

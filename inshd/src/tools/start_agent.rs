//! Starts a subagent.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::agents::AgentsHandle;

use ai_client::ToolDefinition;
use insh_db::chats::Origin;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "start-agent";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Start a subagent, which works in the background in a conversation \
     of its own, with the same tools as you, while you go on. It knows nothing of this \
     conversation, so tell it everything it needs in the prompt, including which agent to \
     report to. It reports back by messaging you, which arrives as a new turn. Use one for work \
     which goes on, like watching what the user edits, or which can be done alongside other \
     work. Returns the id of the subagent.";

/// Starts a subagent.
#[derive(TypedBuilder)]
pub struct StartAgent {
    /// Something to ask the agents with.
    agents: AgentsHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// What the subagent is to do.
    prompt: String,
    /// The model of the subagent.
    model: Option<String>,
    /// Whether the user asked for it.
    user_asked: Option<bool>,
}

impl ToolInput for Input {}

impl Tool for StartAgent {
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
                    "prompt": {
                        "type": "string",
                        "description": "What the subagent is to do.",
                    },
                    "model": {
                        "type": "string",
                        "description": "The model for the subagent to use, like a faster one for work which has to keep up. Defaults to yours.",
                    },
                    "user_asked": {
                        "type": "boolean",
                        "description": "Whether the user asked for a subagent, rather than you deciding to start one.",
                    },
                },
                "required": ["prompt"],
            }))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        "Starting an agent".to_string()
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let origin: Origin = match input.user_asked.unwrap_or(false) {
            true => Origin::User,
            false => Origin::Inshie,
        };

        let agent: i64 = self
            .agents
            .start(context.chat_id(), input.prompt, input.model, origin)?;

        return Ok(format!("Started agent {}.", agent));
    }
}

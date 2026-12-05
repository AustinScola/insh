//! Cancels a subscription.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::editor::EditorHandle;

use ai_client::ToolDefinition;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "cancel-subscription";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Cancel a subscription, by the id its subscribe tool returned.";

/// Cancels a subscription.
#[derive(TypedBuilder)]
pub struct CancelSubscription {
    /// Something to ask the editor with.
    editor: EditorHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The subscription.
    id: Uuid,
}

impl ToolInput for Input {}

impl Tool for CancelSubscription {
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
                        "type": "string",
                        "description": "The id of the subscription.",
                    },
                },
                "required": ["id"],
            }))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        "Cancelling a subscription".to_string()
    }

    fn call(&self, input: &Value, _context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        self.editor.unsubscribe(input.id)?;

        return Ok("Cancelled.".to_string());
    }
}

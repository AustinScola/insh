//! Subscribes to the edits people make.

use std::path::PathBuf;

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
const NAME: &str = "subscribe-file-edits";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Subscribe to every edit the user makes in insh's editor, to some \
     files or to every file, not only when they are written. Your own edits are left out. \
     Edits arrive as new turns, gathered up while you are busy. You decide when the user is \
     done with a change: reply without doing anything to keep watching. Returns the id of the \
     subscription, for cancel-subscription.";

/// Subscribes to the edits people make.
#[derive(TypedBuilder)]
pub struct SubscribeFileEdits {
    /// Something to ask the editor with.
    editor: EditorHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The files.
    paths: Option<Vec<PathBuf>>,
}

impl ToolInput for Input {}

impl Tool for SubscribeFileEdits {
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
                    "paths": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "The files to watch. Leave it out for every file.",
                    },
                },
            }))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        "Subscribing to edits".to_string()
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let edits_tx = context
            .edits_tx()
            .ok_or_else(|| "This agent cannot be told about edits.".to_string())?;
        let paths: Option<Vec<PathBuf>> = input
            .paths
            .map(|paths| paths.iter().map(|path| context.resolve(path)).collect());

        let subscription: Uuid = self.editor.subscribe(paths, edits_tx.clone())?;

        return Ok(format!("Subscribed; the subscription is {}.", subscription));
    }
}

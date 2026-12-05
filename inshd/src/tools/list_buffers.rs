//! Lists the files being edited.

use super::tool::Tool;
use super::tool_context::ToolContext;
use crate::editor::{EditorHandle, Opened};

use ai_client::ToolDefinition;

use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "list-buffers";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "List the files open in insh's editor, with whether each has changes \
     which have not been written, and how many of the cursors in it are the user's and how many \
     are yours.";

/// Lists the files being edited.
#[derive(TypedBuilder)]
pub struct ListBuffers {
    /// Something to ask the editor with.
    editor: EditorHandle,
}

impl Tool for ListBuffers {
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
            .input_schema(json!({"type": "object", "properties": {}}))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        "Looking at the files being edited".to_string()
    }

    fn call(&self, _input: &Value, _context: &ToolContext) -> Result<String, String> {
        let opened: Vec<Opened> = self.editor.list()?;
        if opened.is_empty() {
            return Ok("No files are open.".to_string());
        }

        return Ok(opened
            .iter()
            .map(|opened| {
                let written: &str = match opened.modified {
                    true => "changes not written",
                    false => "all written",
                };
                format!(
                    "{} ({}; {} of the user's cursors, {} of yours)",
                    opened.path.display(),
                    written,
                    opened.users,
                    opened.inshies
                )
            })
            .collect::<Vec<String>>()
            .join("\n"));
    }
}

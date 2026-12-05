//! Reads what is written in a pane.

use super::pane_input::PaneName;
use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::multiplexer::MultiplexerHandle;

use ai_client::ToolDefinition;
use insh_api::Target;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "read-pane";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Read the last lines written in a pane with a program running in it, \
     like a shell, including what has scrolled off the top.";

/// How many lines are read when it is not said.
const DEFAULT_LINES: usize = 100;

/// Reads what is written in a pane.
#[derive(TypedBuilder)]
pub struct ReadPane {
    /// Something to ask the multiplexer with.
    multiplexer: MultiplexerHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The pane.
    pane: PaneName,
    /// How many lines.
    lines: Option<usize>,
}

impl ToolInput for Input {}

impl Tool for ReadPane {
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
                    "pane": PaneName::schema("The pane to read."),
                    "lines": {
                        "type": "integer",
                        "description": "How many of the last lines to read. Defaults to 100.",
                    },
                },
                "required": ["pane"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("pane").and_then(Value::as_str) {
            Some(pane) => format!("Reading pane {}", pane),
            None => "Reading a pane".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        let text: String = self.multiplexer.read(
            context.pane(),
            Target::from(input.pane),
            input.lines.unwrap_or(DEFAULT_LINES),
        )?;

        if text.is_empty() {
            return Ok("(Nothing is written in it.)".to_string());
        }
        return Ok(text);
    }
}

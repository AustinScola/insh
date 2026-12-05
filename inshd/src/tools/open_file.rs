//! Shows the user a file in the editor.

use std::path::PathBuf;

use super::pane_input::PaneName;
use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::multiplexer::{MultiplexerHandle, PaneInfo};

use ai_client::ToolDefinition;
use insh_api::{PaneComponent, Position, Target};

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "open-file";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Show the user a file in insh's editor, at a line, in a pane which \
     is already open. Without a pane, it goes in the editor pane which was focused most \
     recently. To show it in a new pane, use split-vertically or split-horizontally with an edit \
     component instead.";

/// Shows the user a file in the editor.
#[derive(TypedBuilder)]
pub struct OpenFile {
    /// Something to ask the multiplexer with.
    multiplexer: MultiplexerHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The file.
    path: PathBuf,
    /// The line, counting from one.
    line: Option<usize>,
    /// The pane.
    pane: Option<PaneName>,
}

impl ToolInput for Input {}

impl OpenFile {
    /// Return the editor pane which was focused most recently, apart from the one the agent is in.
    fn last_editor(&self, own: Option<Uuid>) -> Result<Target, String> {
        let infos: Vec<PaneInfo> = self.multiplexer.panes()?;

        return infos
            .into_iter()
            .filter(|info| Some(info.pane) != own)
            .filter(|info| matches!(info.component, Some(PaneComponent::Edit { .. })))
            .max_by_key(|info| (info.focused, info.unfocused))
            .map(|info| Target::Id(info.pane))
            .ok_or_else(|| {
                "There is no editor pane open; say which pane, or split one with an edit component."
                    .to_string()
            });
    }
}

impl Tool for OpenFile {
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
                    "path": {
                        "type": "string",
                        "description": "The file to show.",
                    },
                    "line": {
                        "type": "integer",
                        "description": "The line to show, counting from one.",
                    },
                    "pane": PaneName::schema("The pane to show it in."),
                },
                "required": ["path"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("path").and_then(Value::as_str) {
            Some(path) => format!("Showing {}", path),
            None => "Showing a file".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let target: Target = match input.pane {
            Some(pane) => Target::from(pane),
            None => self.last_editor(context.pane())?,
        };
        let component: PaneComponent = PaneComponent::Edit {
            path: context.resolve(&input.path),
            at: input
                .line
                .map(|line| Position::new(line.saturating_sub(1), 0)),
        };

        let pane: Uuid = self.multiplexer.show(context.pane(), target, component)?;

        return Ok(format!("Shown in pane {}.", pane));
    }
}

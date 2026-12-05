//! Lists the panes.

use std::time::SystemTime;

use super::tool::Tool;
use super::tool_context::ToolContext;
use crate::multiplexer::{MultiplexerHandle, PaneInfo};

use ai_client::ToolDefinition;
use insh_api::{PaneComponent, PaneKind};

use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "list-panes";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "List every pane of every session and window: its id, name, what it \
     shows, its directory, where it is and how big it is when its window is being looked at \
     (rows and columns from the top left), which pane is focused, and how long ago each other \
     pane was last focused. The pane this conversation is in is marked. The pane the user was \
     last in before this one is usually the one most recently focused apart from it.";

/// Lists the panes.
#[derive(TypedBuilder)]
pub struct ListPanes {
    /// Something to ask the multiplexer with.
    multiplexer: MultiplexerHandle,
}

impl ListPanes {
    /// Return the pane, the way the inference engine is told it.
    fn described(info: &PaneInfo, own: Option<uuid::Uuid>) -> String {
        let shows: String = match (info.kind, &info.component) {
            (PaneKind::Program, _) => "a program, like a shell".to_string(),
            (PaneKind::Component, None | Some(PaneComponent::Browse)) => {
                "the file browser, or whatever was opened from it".to_string()
            }
            (PaneKind::Component, Some(PaneComponent::Find { .. })) => {
                "the file finder".to_string()
            }
            (PaneKind::Component, Some(PaneComponent::Search { .. })) => {
                "the contents searcher".to_string()
            }
            (PaneKind::Component, Some(PaneComponent::Edit { path, .. })) => {
                format!("the editor, with {}", path.display())
            }
            (PaneKind::Component, Some(PaneComponent::Chat { .. })) => "Inshie".to_string(),
        };

        let mut said: String = format!(
            "- pane \u{201c}{}\u{201d} ({}) in session \u{201c}{}\u{201d}, window \u{201c}{}\u{201d}: {}",
            info.name, info.pane, info.session, info.window, shows
        );
        if let Some(dir) = &info.dir {
            said.push_str(&format!(", in {}", dir.display()));
        }
        if let (Some(at), Some(size)) = (info.at, info.size) {
            said.push_str(&format!(
                ", at row {} column {}, {} rows by {} columns",
                at.row, at.column, size.rows, size.columns
            ));
        }
        if info.focused {
            said.push_str(", focused");
        } else if let Some(unfocused) = info.unfocused {
            let ago: u64 = SystemTime::now()
                .duration_since(unfocused)
                .map_or(0, |ago| ago.as_secs());
            said.push_str(&format!(", last focused {} seconds ago", ago));
        }
        if own == Some(info.pane) {
            said.push_str(" (this conversation)");
        }

        return said;
    }
}

impl Tool for ListPanes {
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
        "Looking at the panes".to_string()
    }

    fn call(&self, _input: &Value, context: &ToolContext) -> Result<String, String> {
        let infos: Vec<PaneInfo> = self.multiplexer.panes()?;
        if infos.is_empty() {
            return Ok("There are no panes.".to_string());
        }

        return Ok(infos
            .iter()
            .map(|info| Self::described(info, context.pane()))
            .collect::<Vec<String>>()
            .join("\n"));
    }
}

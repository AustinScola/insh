//! What tools about panes are given.

use std::path::PathBuf;

use insh_api::{PaneComponent, Position, Target};

use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

/// A pane, by its id or its name.
#[derive(Debug, Clone, Deserialize)]
#[serde(transparent)]
pub struct PaneName(String);

impl From<PaneName> for Target {
    fn from(name: PaneName) -> Self {
        return match Uuid::parse_str(name.0.trim()) {
            Ok(id) => Target::Id(id),
            Err(_) => Target::Named(name.0),
        };
    }
}

impl PaneName {
    /// Return the JSON schema of one.
    pub fn schema(description: &str) -> Value {
        return json!({
            "type": "string",
            "description": format!("{} By its id or its name, from list-panes.", description),
        });
    }
}

/// One of insh's own components for a pane to show.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ComponentInput {
    /// The file browser.
    Browse,
    /// The file finder.
    Find {
        /// The phrase to start with.
        phrase: Option<String>,
    },
    /// The contents searcher.
    Search {
        /// The phrase to start with.
        phrase: Option<String>,
    },
    /// The editor.
    Edit {
        /// The file.
        path: PathBuf,
        /// The line to start on, counting from one.
        line: Option<usize>,
    },
    /// Inshie.
    Chat {
        /// What to say to start with.
        prompt: Option<String>,
    },
    /// A shell.
    Shell,
}

impl ComponentInput {
    /// Return the JSON schema of one.
    pub fn schema() -> Value {
        return json!({
            "type": "object",
            "description": "One of insh's own components for the new pane to show, instead of the file browser.",
            "properties": {
                "kind": {
                    "type": "string",
                    "enum": ["browse", "find", "search", "edit", "chat", "shell"],
                    "description": "browse is the file browser, find finds files by name, search searches the contents of files, edit is the editor, chat is a new conversation with Inshie, and shell is bash, which is what to run commands in with send-keys.",
                },
                "phrase": {
                    "type": "string",
                    "description": "For find and search, what to start with.",
                },
                "path": {
                    "type": "string",
                    "description": "For edit, the file.",
                },
                "line": {
                    "type": "integer",
                    "description": "For edit, the line to start on, counting from one.",
                },
                "prompt": {
                    "type": "string",
                    "description": "For chat, what to say to start with. Put in everything the new conversation needs to know, since it knows nothing of this one.",
                },
            },
            "required": ["kind"],
        });
    }

    /// Return the component, with a relative path taken from the directory, which is nothing for a
    /// shell since a shell is a program rather than one of insh's own components.
    pub fn component(self, dir: &std::path::Path) -> Option<PaneComponent> {
        return match self {
            Self::Browse => Some(PaneComponent::Browse),
            Self::Find { phrase } => Some(PaneComponent::Find { phrase }),
            Self::Search { phrase } => Some(PaneComponent::Search { phrase }),
            Self::Edit { path, line } => Some(PaneComponent::Edit {
                path: dir.join(path),
                at: line.map(|line| Position::new(line.saturating_sub(1), 0)),
            }),
            Self::Chat { prompt } => Some(PaneComponent::Chat { prompt }),
            Self::Shell => None,
        };
    }
}

//! Lists a directory.

use std::fs::{self, DirEntry};
use std::path::PathBuf;

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;

use serde::Deserialize;
use serde_json::{json, Value};

/// The name which the inference engine asks for the tool by.
const NAME: &str = "list-dir";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "List the entries of a directory, sorted by name. Directories end \
     with a slash. Defaults to the working directory.";

/// Lists a directory.
pub struct ListDir;

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The directory.
    dir: Option<PathBuf>,
}

impl ToolInput for Input {}

impl Tool for ListDir {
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
                    "dir": {
                        "type": "string",
                        "description": "The directory to list.",
                    },
                },
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("dir").and_then(Value::as_str) {
            Some(dir) => format!("Listing {}", dir),
            None => "Listing the working directory".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let dir: PathBuf = match input.dir {
            Some(dir) => context.resolve(&dir),
            None => context.dir().to_path_buf(),
        };

        let mut names: Vec<String> = fs::read_dir(&dir)
            .map_err(|error| format!("Failed to list the directory: {}", error))?
            .filter_map(Result::ok)
            .map(|entry: DirEntry| {
                let name: String = entry.file_name().to_string_lossy().to_string();
                match entry.path().is_dir() {
                    true => format!("{}/", name),
                    false => name,
                }
            })
            .collect();
        names.sort();

        if names.is_empty() {
            return Ok("(The directory is empty.)".to_string());
        }
        return Ok(names.join("\n"));
    }
}

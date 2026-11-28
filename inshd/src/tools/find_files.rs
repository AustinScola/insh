//! Finds files by name.

use std::path::{Path, PathBuf};

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use path_finder::{Examined, PathFinder};

use serde::Deserialize;
use serde_json::{json, Value};

/// The name which the inference engine asks for the tool by.
const NAME: &str = "find-files";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Find files whose names match a regex, in a directory and every \
     directory under it, skipping what git ignores. Defaults to the working directory. Returns \
     paths relative to the directory searched.";

/// The most files returned.
const MAX_FILES: usize = 500;

/// Finds files by name.
pub struct FindFiles;

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// What the names of the files match.
    regex: String,
    /// The directory to look in.
    dir: Option<PathBuf>,
}

impl ToolInput for Input {}

impl Tool for FindFiles {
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
                    "regex": {
                        "type": "string",
                        "description": "What the names of the files match.",
                    },
                    "dir": {
                        "type": "string",
                        "description": "The directory to look in.",
                    },
                },
                "required": ["regex"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("regex").and_then(Value::as_str) {
            Some(regex) => format!("Finding files matching \u{201c}{}\u{201d}", regex),
            None => "Finding files".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let dir: PathBuf = match input.dir {
            Some(dir) => context.resolve(&dir),
            None => context.dir().to_path_buf(),
        };

        let finder: PathFinder = PathFinder::new(&dir, &input.regex)
            .map_err(|error| format!("Failed to find files: {}", error))?;
        let mut paths: Vec<String> = finder
            .filter_map(|examined| match examined {
                Examined::Matched(entry) => Some(entry),
                Examined::NotMatched => None,
            })
            .map(|entry| {
                let path: &Path = entry.path();
                path.strip_prefix(&dir)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        paths.sort();

        if paths.is_empty() {
            return Ok("No files were found.".to_string());
        }
        let more: usize = paths.len().saturating_sub(MAX_FILES);
        paths.truncate(MAX_FILES);
        let mut found: String = paths.join("\n");
        if more > 0 {
            found.push_str(&format!("\n(And {} more.)", more));
        }
        return Ok(found);
    }
}

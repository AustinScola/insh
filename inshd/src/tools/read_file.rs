//! Reads a file.

use std::fs;
use std::path::{Path, PathBuf};

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::editor::EditorHandle;

use ai_client::ToolDefinition;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "read-file";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Read a text file. Each line is numbered, starting from one. Read \
     part of a long file with offset and limit. Relative paths are from the working directory. A \
     file open in the editor is read as it is there, changes which have not been written \
     included.";

/// The most lines read when no limit is given.
const DEFAULT_LIMIT: usize = 2000;

/// The most characters of a line kept.
const LINE_LENGTH: usize = 2000;

/// Reads a file.
#[derive(TypedBuilder)]
pub struct ReadFile {
    /// Something to ask the editor with.
    editor: EditorHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The file.
    path: PathBuf,
    /// The line to start from, counting from one.
    offset: Option<usize>,
    /// The most lines to read.
    limit: Option<usize>,
}

impl ToolInput for Input {}

impl ReadFile {
    /// Return the text of the file, as it is in the editor when it is open there.
    fn read(&self, path: &Path) -> Result<String, String> {
        if let Some(lines) = self.editor.read(path.to_path_buf())? {
            return Ok(lines.join("\n"));
        }
        return fs::read_to_string(path)
            .map_err(|error| format!("Failed to read the file: {}", error));
    }

    /// Return the lines of the text, numbered, from the offset up to the limit.
    fn numbered(text: &str, offset: usize, limit: usize) -> String {
        let lines: Vec<&str> = text.lines().collect();
        let first: usize = offset.saturating_sub(1).min(lines.len());
        let last: usize = first.saturating_add(limit).min(lines.len());

        let mut numbered: String = lines[first..last]
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let line: String = line.chars().take(LINE_LENGTH).collect();
                format!("{:>6}\t{}", first + index + 1, line)
            })
            .collect::<Vec<String>>()
            .join("\n");

        if last < lines.len() {
            numbered.push_str(&format!(
                "\n(There are {} more lines; read them with offset {}.)",
                lines.len() - last,
                last + 1
            ));
        }
        if lines.is_empty() {
            numbered.push_str("(The file is empty.)");
        }

        return numbered;
    }
}

impl Tool for ReadFile {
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
                    "path": {
                        "type": "string",
                        "description": "The file to read.",
                    },
                    "offset": {
                        "type": "integer",
                        "description": "The line to start from, counting from one.",
                    },
                    "limit": {
                        "type": "integer",
                        "description": "The most lines to read.",
                    },
                },
                "required": ["path"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("path").and_then(Value::as_str) {
            Some(path) => format!("Reading {}", path),
            None => "Reading a file".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let path: PathBuf = context.resolve(&input.path);

        let text: String = self.read(&path)?;

        return Ok(Self::numbered(
            &text,
            input.offset.unwrap_or(1),
            input.limit.unwrap_or(DEFAULT_LIMIT),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use test_case::test_case;

    #[test_case("a\nb\nc", 1, 10, "     1\ta\n     2\tb\n     3\tc"; "all of it")]
    #[test_case("a\nb\nc", 2, 1, "     2\tb\n(There are 1 more lines; read them with offset 3.)"; "part of it")]
    #[test_case("", 1, 10, "(The file is empty.)"; "an empty file")]
    #[test_case("a", 5, 10, ""; "past the end")]
    fn test_numbered(text: &str, offset: usize, limit: usize, expected: &str) {
        assert_eq!(ReadFile::numbered(text, offset, limit), expected);
    }
}

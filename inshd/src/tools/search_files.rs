//! Searches the contents of files.

use std::path::{Path, PathBuf};

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use phrase_searcher::{FileHit, PhraseSearcher, Searched};

use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};

/// The name which the inference engine asks for the tool by.
const NAME: &str = "search-files";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Search the lines of files for a phrase, exactly as it is written \
     (not a regex), in a directory and every directory under it, skipping what git ignores. \
     Defaults to the working directory. Narrow it to the files whose names match a regex with \
     files. Returns each line with the phrase in it as path:line: text, with paths relative to \
     the directory searched.";

/// The most lines returned.
const MAX_LINES: usize = 300;

/// The most characters of a line kept.
const LINE_LENGTH: usize = 500;

/// Searches the contents of files.
pub struct SearchFiles;

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The phrase.
    phrase: String,
    /// The directory to search in.
    dir: Option<PathBuf>,
    /// What the names of the files to search match.
    files: Option<String>,
}

impl ToolInput for Input {}

impl SearchFiles {
    /// Return the lines of the file with hits, as `path:line: text`.
    fn hits(shown: &Path, file_hit: &FileHit) -> Vec<String> {
        return file_hit
            .line_hits()
            .iter()
            .map(|line_hit| {
                let line: String = line_hit.line().chars().take(LINE_LENGTH).collect();
                format!("{}:{}: {}", shown.display(), line_hit.line_number(), line)
            })
            .collect();
    }
}

impl Tool for SearchFiles {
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
                    "phrase": {
                        "type": "string",
                        "description": "The phrase to search for.",
                    },
                    "dir": {
                        "type": "string",
                        "description": "The directory to search in.",
                    },
                    "files": {
                        "type": "string",
                        "description": "What the names of the files to search match.",
                    },
                },
                "required": ["phrase"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("phrase").and_then(Value::as_str) {
            Some(phrase) => format!("Searching files for \u{201c}{}\u{201d}", phrase),
            None => "Searching files".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let dir: PathBuf = match input.dir {
            Some(dir) => context.resolve(&dir),
            None => context.dir().to_path_buf(),
        };
        if input.phrase.is_empty() {
            return Err("No phrase was given.".to_string());
        }

        let mut searcher: PhraseSearcher = PhraseSearcher::new(&dir, &input.phrase)
            .unignored()
            .unhighlighted();
        if let Some(files) = &input.files {
            let files: Regex = Regex::new(files)
                .map_err(|error| format!("Failed to read the regex of the files: {}", error))?;
            searcher = searcher.only(files);
        }

        // NOTE: The files are searched in order, so the search stops as soon as there is more than
        // can be said rather than going through every file.
        let mut hits: Vec<String> = Vec::new();
        for searched in searcher {
            let file_hit: FileHit = match searched {
                Searched::Hit(file_hit) => file_hit,
                Searched::NoHit => continue,
            };
            let shown: &Path = file_hit
                .path()
                .strip_prefix(&dir)
                .unwrap_or(file_hit.path());
            hits.extend(Self::hits(shown, &file_hit));
            if hits.len() > MAX_LINES {
                break;
            }
        }

        if hits.is_empty() {
            return Ok("Nothing was found.".to_string());
        }
        let more: bool = hits.len() > MAX_LINES;
        hits.truncate(MAX_LINES);
        let mut found: String = hits.join("\n");
        if more {
            found.push_str("\n(There are more lines. Narrow the search to see them.)");
        }
        return Ok(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use phrase_searcher::LineHit;

    /// Each line with a hit is said with where it is.
    #[test]
    fn test_hits() {
        let file_hit: FileHit = FileHit::new(
            Path::new("/dir/a.rs"),
            vec![LineHit::new(2, "fn foo() {}"), LineHit::new(4, "foo();")],
        );
        assert_eq!(
            SearchFiles::hits(Path::new("a.rs"), &file_hit),
            vec!["a.rs:2: fn foo() {}", "a.rs:4: foo();"]
        );
    }
}

//! Replaces text in files with Inshie's cursor in the editor.

use std::path::{Path, PathBuf};

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::editor::{EditorHandle, Hunk, Replaced};

use ai_client::ToolDefinition;
use phrase_searcher::{FileHit, PhraseSearcher, Searched};

use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "replace-text";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Replace every hit of some text with new text, exactly as written (not \
     a regex), in the files of a directory and every directory under it, skipping what git \
     ignores. Defaults to the working directory. Narrow it to the files whose names match a regex \
     with files. The text can go over more than one line, and is matched with all of its \
     indentation. Give enough of the old text to match only the places meant.\n\
     \n\
     Each file is changed with your cursor in insh's editor, so the user can watch, and the \
     change can be undone with u in edit-file. A file is written afterwards, unless it already \
     had changes which were not written.\n\
     \n\
     Prefer this over edit-file for changing more than a few characters, and for anything over \
     more than one line. Returns how many times the text was replaced in each file, and the \
     numbered lines around each replacement (context_lines either side, one by default).";

/// How many lines either side of each replacement are returned when the engine does not say.
const DEFAULT_CONTEXT_LINES: usize = 1;

/// Replaces text in files with Inshie's cursor in the editor.
#[derive(TypedBuilder)]
pub struct ReplaceText {
    /// Something to ask the editor with.
    editor: EditorHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The text to replace.
    old_text: String,
    /// What to replace it with.
    new_text: String,
    /// The directory to replace it in.
    dir: Option<PathBuf>,
    /// What the names of the files to replace it in match.
    files: Option<String>,
    /// How many lines either side of each replacement to return.
    context_lines: Option<usize>,
}

impl ToolInput for Input {}

impl ReplaceText {
    /// Return what came of replacing the text in a file, the way the inference engine is told it.
    fn described(shown: &Path, replaced: &Replaced) -> String {
        let mut said: Vec<String> = vec![match &replaced.message {
            None => format!(
                "Replaced {} times in {}, and wrote it.",
                replaced.count,
                shown.display()
            ),
            Some(message) => format!(
                "Replaced {} times in {}, but did not write it: {}.",
                replaced.count,
                shown.display(),
                message
            ),
        }];

        for (index, hunk) in replaced.hunks.iter().enumerate() {
            if index > 0 {
                said.push("      ...".to_string());
            }
            said.extend(Self::numbered(hunk));
        }

        return said.join("\n");
    }

    /// Return the lines of the hunk, each with its number.
    fn numbered(hunk: &Hunk) -> Vec<String> {
        return hunk
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| format!(" {:>5}\t{}", hunk.top + index + 1, line))
            .collect();
    }
}

impl Tool for ReplaceText {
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
                    "old_text": {
                        "type": "string",
                        "description": "The text to replace.",
                    },
                    "new_text": {
                        "type": "string",
                        "description": "What to replace it with.",
                    },
                    "dir": {
                        "type": "string",
                        "description": "The directory to replace it in.",
                    },
                    "files": {
                        "type": "string",
                        "description": "What the names of the files to replace it in match.",
                    },
                    "context_lines": {
                        "type": "integer",
                        "description": "How many lines either side of each replacement to return. Defaults to 1.",
                    },
                },
                "required": ["old_text", "new_text"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("files").and_then(Value::as_str) {
            Some(files) => format!("Replacing text in {}", files),
            None => "Replacing text".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let dir: PathBuf = match input.dir {
            Some(dir) => context.resolve(&dir),
            None => context.dir().to_path_buf(),
        };
        let around: usize = input.context_lines.unwrap_or(DEFAULT_CONTEXT_LINES);

        // NOTE: The files are searched a line at a time, so the ones which might have the text in
        // them are found by one line of it, and the editor then looks for all of it.
        let phrase: &str = match input.old_text.split('\n').find(|line| !line.is_empty()) {
            Some(phrase) => phrase,
            None => return Err("No old text was given.".to_string()),
        };
        let mut searcher: PhraseSearcher = PhraseSearcher::new(&dir, phrase)
            .unignored()
            .unhighlighted();
        if let Some(files) = &input.files {
            let files: Regex = Regex::new(files)
                .map_err(|error| format!("Failed to read the regex of the files: {}", error))?;
            searcher = searcher.only(files);
        }

        let mut said: Vec<String> = Vec::new();
        for searched in searcher {
            let file_hit: FileHit = match searched {
                Searched::Hit(file_hit) => file_hit,
                Searched::NoHit => continue,
            };
            let shown: &Path = file_hit
                .path()
                .strip_prefix(&dir)
                .unwrap_or(file_hit.path());
            // NOTE: A file which fails is said along with the rest rather than ending it, since the
            // files before it were already changed.
            match self.editor.replace(
                context.chat_id(),
                file_hit.path().to_path_buf(),
                input.old_text.clone(),
                input.new_text.clone(),
                around,
            ) {
                Ok(replaced) if replaced.count == 0 => continue,
                Ok(replaced) => said.push(Self::described(shown, &replaced)),
                Err(error) => said.push(format!(
                    "Failed to replace the text in {}: {}",
                    shown.display(),
                    error
                )),
            }
        }

        if said.is_empty() {
            return Err("The old text was not found.".to_string());
        }
        return Ok(said.join("\n\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each replacement is shown with the lines around it, apart from the others.
    #[test]
    fn test_described() {
        let replaced: Replaced = Replaced::builder()
            .count(2)
            .hunks(vec![
                Hunk::builder()
                    .top(0)
                    .lines(vec!["a".to_string(), "b".to_string()])
                    .build(),
                Hunk::builder().top(9).lines(vec!["c".to_string()]).build(),
            ])
            .build();

        assert_eq!(
            ReplaceText::described(Path::new("a.rs"), &replaced),
            "Replaced 2 times in a.rs, and wrote it.\n     1\ta\n     2\tb\n      ...\n    10\tc"
        );
    }
}

//! Edits a file by pressing keys in the editor.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::editor::{CursorChoice, EditorHandle, Glance};

use ai_client::ToolDefinition;
use insh_api::{EditorKey, KeyNotation};

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "edit-file";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Edit a file by pressing keys in insh's editor, which works like vim, \
     with a cursor of your own which the user can watch. Leave out cursor to go on with the cursor \
     you used last in the file, which is a new one at the start of the file when you have none \
     there. Set new_cursor to put another at the start of the file, and pass a cursor id which \
     came back to use that one. You can have any number of cursors. A file which does not exist is made when it is written. \
     To replace or put in more than a few characters, or anything over more than one line, use \
     replace-text instead.\n\
     \n\
     Keys are typed as they are written. Special keys: <Esc>, <CR> (enter), <Tab> (four spaces), \
     <BS> (backspace), <C-x> (control and a letter), <lt> (a literal <). A newline is <CR>.\n\
     \n\
     The editor has the modes normal, insert, visual, visual line, visual block, command and \
     search. Normal mode has: h j k l w W b B e E 0 $ gg G (a count before G goes to that line), \
     counts, i a A o O, v V <C-v>, x, r, d<movement>, dd, y<movement>, yy, p P, u (undo), <C-r> \
     (redo), / ? (search) n N. Visual modes have: movements, y, x or d, u U (case), r, p. There is \
     no c, no s and no . (repeat). Commands: :w (write), :q, :q!, :wq. There is no :<number>; go \
     to a line with <number>G. A command which is not one stops the keys, and the rest of them are \
     not pressed.\n\
     \n\
     There is no autoindent: text typed in insert mode lands exactly as it is written. Every line \
     after a <CR> starts at the first column, so type the whole indentation of each line with \
     spaces.\n\
     \n\
     Changes are only on disk once written with :w, and are thrown away when the cursor quits \
     without writing them. End the keys of an edit with :w<CR> once it is done. Returns the mode, \
     where the cursor is, any message, and the numbered lines around the cursor (context_lines \
     either side, one by default), with > before the cursor's line. Prefer finding text with / \
     over counting lines and columns.";

/// How many lines either side of the cursor are returned when the engine does not say.
const DEFAULT_CONTEXT_LINES: usize = 1;

/// Edits a file by pressing keys in the editor.
#[derive(TypedBuilder)]
pub struct EditFile {
    /// Something to ask the editor with.
    editor: EditorHandle,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The file.
    path: PathBuf,
    /// The keys.
    keys: String,
    /// The cursor to press them for.
    cursor: Option<Uuid>,
    /// Whether to press them for a new cursor.
    new_cursor: Option<bool>,
    /// How many milliseconds to wait between keys.
    delay_ms: Option<u64>,
    /// How many lines either side of the cursor to return.
    context_lines: Option<usize>,
}

impl ToolInput for Input {}

impl EditFile {
    /// Return what the cursor sees, the way the inference engine is told it.
    fn described(glance: &Glance) -> String {
        let mut said: Vec<String> = vec![format!(
            "Cursor {} in {}.",
            glance.cursor,
            glance.path.display()
        )];
        if glance.closed {
            said.push("The cursor quit and is gone.".to_string());
        }

        let mut state: String = format!(
            "{:?} mode, at line {} column {}",
            glance.mode,
            glance.at.line + 1,
            glance.at.column + 1
        );
        if let Some(anchor) = glance.anchor {
            state.push_str(&format!(
                ", selecting from line {} column {}",
                anchor.line + 1,
                anchor.column + 1
            ));
        }
        state.push('.');
        said.push(state);

        said.push(match glance.modified {
            true => format!("{} lines, with changes not written.", glance.line_count),
            false => format!("{} lines, all written.", glance.line_count),
        });
        if let Some(message) = &glance.message {
            said.push(format!("The editor says: {}", message));
        }
        if let Some(unpressed) = glance.unpressed {
            said.push(format!(
                "Stopped there, leaving the last {} keys unpressed.",
                unpressed
            ));
        }

        for (index, line) in glance.lines.iter().enumerate() {
            let number: usize = glance.top + index;
            let marker: char = match number == glance.at.line {
                true => '>',
                false => ' ',
            };
            said.push(format!("{}{:>5}\t{}", marker, number + 1, line));
        }

        return said.join("\n");
    }
}

impl Tool for EditFile {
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
                        "description": "The file to edit.",
                    },
                    "keys": {
                        "type": "string",
                        "description": "The keys to press.",
                    },
                    "cursor": {
                        "type": "string",
                        "description": "The id of the cursor to press them for. Leave it out for the one you used last in the file.",
                    },
                    "new_cursor": {
                        "type": "boolean",
                        "description": "Whether to press them for a new cursor at the start of the file.",
                    },
                    "delay_ms": {
                        "type": "integer",
                        "description": "How many milliseconds to wait between keys. Only use this when the user asks to watch you edit slowly.",
                    },
                    "context_lines": {
                        "type": "integer",
                        "description": "How many lines either side of the cursor to return. Defaults to 1.",
                    },
                },
                "required": ["path", "keys"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("path").and_then(Value::as_str) {
            Some(path) => format!("Editing {}", path),
            None => "Editing a file".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let path: PathBuf = context.resolve(&input.path);
        let keys: Vec<EditorKey> = KeyNotation::editor_keys(&input.keys);
        let around: usize = input.context_lines.unwrap_or(DEFAULT_CONTEXT_LINES);

        let cursor: CursorChoice = match (input.cursor, input.new_cursor.unwrap_or(false)) {
            (Some(cursor), _) => CursorChoice::Id(cursor),
            (None, true) => CursorChoice::New,
            (None, false) => CursorChoice::Own,
        };

        let glance: Glance = match input.delay_ms.filter(|delay| *delay > 0) {
            // NOTE: The keys are pressed one at a time from here when they are to be watched, so
            // that the editor is never kept waiting for anyone else.
            Some(delay) => {
                let mut glance: Glance = self.editor.press(
                    context.chat_id(),
                    path.clone(),
                    cursor,
                    Vec::new(),
                    around,
                )?;
                let cursor: CursorChoice = CursorChoice::Id(glance.cursor);
                let count: usize = keys.len();
                for (index, key) in keys.into_iter().enumerate() {
                    thread::sleep(Duration::from_millis(delay));
                    glance = self.editor.press(
                        context.chat_id(),
                        path.clone(),
                        cursor,
                        vec![key],
                        around,
                    )?;
                    if glance.unpressed.is_some() {
                        glance.unpressed = Some(count - index - 1);
                        break;
                    }
                    if glance.closed {
                        break;
                    }
                }
                glance
            }
            None => self
                .editor
                .press(context.chat_id(), path, cursor, keys, around)?,
        };

        return Ok(Self::described(&glance));
    }
}

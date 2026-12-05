//! The files being edited, and every cursor in them.

mod buffer;
mod cursor;
mod editor;
mod editor_call;
mod highlighting;
mod history;
mod text;

pub use editor::Editor;
pub use editor_call::{
    CursorChoice, EditorCall, EditorHandle, FileEdit, Glance, Hunk, Opened, Replaced, TextEdit,
};

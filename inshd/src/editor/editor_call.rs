//! What tools ask of the editor.

use std::path::PathBuf;

use insh_api::{EditorKey, EditorMode, Position};

use crossbeam::channel::{self, Receiver, Sender};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Which of an agent's cursors in a file keys are pressed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorChoice {
    /// The one it used last, or a new one when it has none.
    Own,
    /// A new one.
    New,
    /// The one with this id.
    Id(Uuid),
}

/// Something a tool asks of the editor.
pub enum EditorCall {
    /// Press keys for one of Inshie's cursors in a file.
    Press {
        /// The chat of the agent the cursor is for.
        agent: i64,
        /// The file.
        path: PathBuf,
        /// The cursor.
        cursor: CursorChoice,
        /// The keys.
        keys: Vec<EditorKey>,
        /// Where to say what came of it.
        reply_tx: Sender<Result<Glance, String>>,
    },
    /// Read the lines of a file, if it is being edited.
    Read {
        /// The file.
        path: PathBuf,
        /// Where to say what the lines are.
        reply_tx: Sender<Option<Vec<String>>>,
    },
    /// List the files being edited.
    List {
        /// Where to say what they are.
        reply_tx: Sender<Vec<Opened>>,
    },
    /// Be done with every cursor of an agent.
    Release {
        /// The chat of the agent.
        agent: i64,
    },
    /// Say whenever a person edits a file.
    Subscribe {
        /// Which subscription it is.
        subscription: Uuid,
        /// The files, which is every file when it is nothing.
        paths: Option<Vec<PathBuf>>,
        /// Where to say it.
        edits_tx: Sender<FileEdit>,
    },
    /// Stop saying whenever a person edits a file.
    Unsubscribe {
        /// Which subscription it is.
        subscription: Uuid,
    },
}

/// Some edits a person made to a file.
#[derive(Debug, Clone, TypedBuilder)]
pub struct FileEdit {
    /// The file.
    pub path: PathBuf,
    /// The edits, the first made first.
    pub edits: Vec<TextEdit>,
}

/// An edit made to the text of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextEdit {
    /// Some text was put in.
    Inserted {
        /// Where it was put.
        at: Position,
        /// The text.
        text: String,
    },
    /// Some text was taken out.
    Removed {
        /// Where it was.
        at: Position,
        /// The text.
        text: String,
    },
}

/// What one of Inshie's cursors sees after keys are pressed for it.
#[derive(Debug, Clone, TypedBuilder)]
pub struct Glance {
    /// The cursor.
    pub cursor: Uuid,
    /// The file.
    pub path: PathBuf,
    /// Whether the cursor is gone, since a key pressed for it quit.
    #[builder(default)]
    pub closed: bool,
    /// The mode of the cursor.
    pub mode: EditorMode,
    /// Where the cursor is.
    pub at: Position,
    /// Where what the cursor is selecting starts from.
    #[builder(default)]
    pub anchor: Option<Position>,
    /// What the editor said to the cursor.
    #[builder(default)]
    pub message: Option<String>,
    /// Whether there are changes which have not been written.
    pub modified: bool,
    /// Which line the first one of the lines is.
    pub top: usize,
    /// The lines around the cursor.
    pub lines: Vec<String>,
    /// How many lines the file has.
    pub line_count: usize,
}

/// A file being edited.
#[derive(Debug, Clone, TypedBuilder)]
pub struct Opened {
    /// The file.
    pub path: PathBuf,
    /// Whether there are changes which have not been written.
    pub modified: bool,
    /// How many of the cursors in it are people's.
    pub users: usize,
    /// How many of the cursors in it are Inshie's.
    pub inshies: usize,
}

/// Something to ask the editor with.
#[derive(Debug, Clone, TypedBuilder)]
pub struct EditorHandle {
    /// A sender of calls.
    calls_tx: Sender<EditorCall>,
}

impl EditorHandle {
    /// Press keys for one of Inshie's cursors in a file, and return what it sees afterwards.
    pub fn press(
        &self,
        agent: i64,
        path: PathBuf,
        cursor: CursorChoice,
        keys: Vec<EditorKey>,
    ) -> Result<Glance, String> {
        let (reply_tx, reply_rx): (Sender<Result<Glance, String>>, Receiver<_>) =
            channel::bounded(1);
        self.send(EditorCall::Press {
            agent,
            path,
            cursor,
            keys,
            reply_tx,
        })?;
        return reply_rx
            .recv()
            .map_err(|error| format!("Failed to hear back from the editor: {}", error))?;
    }

    /// Return the lines of a file, if it is being edited.
    pub fn read(&self, path: PathBuf) -> Result<Option<Vec<String>>, String> {
        let (reply_tx, reply_rx): (Sender<Option<Vec<String>>>, Receiver<_>) = channel::bounded(1);
        self.send(EditorCall::Read { path, reply_tx })?;
        return reply_rx
            .recv()
            .map_err(|error| format!("Failed to hear back from the editor: {}", error));
    }

    /// Return the files being edited.
    pub fn list(&self) -> Result<Vec<Opened>, String> {
        let (reply_tx, reply_rx): (Sender<Vec<Opened>>, Receiver<_>) = channel::bounded(1);
        self.send(EditorCall::List { reply_tx })?;
        return reply_rx
            .recv()
            .map_err(|error| format!("Failed to hear back from the editor: {}", error));
    }

    /// Be done with every cursor of an agent.
    pub fn release(&self, agent: i64) {
        if let Err(error) = self.send(EditorCall::Release { agent }) {
            log::error!("{}", error);
        }
    }

    /// Say whenever a person edits one of the files, or any file when none are given, and return
    /// which subscription it is.
    pub fn subscribe(
        &self,
        paths: Option<Vec<PathBuf>>,
        edits_tx: Sender<FileEdit>,
    ) -> Result<Uuid, String> {
        let subscription: Uuid = Uuid::new_v4();
        self.send(EditorCall::Subscribe {
            subscription,
            paths,
            edits_tx,
        })?;
        return Ok(subscription);
    }

    /// Stop saying whenever a person edits a file.
    pub fn unsubscribe(&self, subscription: Uuid) -> Result<(), String> {
        return self.send(EditorCall::Unsubscribe { subscription });
    }

    /// Send a call to the editor.
    fn send(&self, call: EditorCall) -> Result<(), String> {
        return self
            .calls_tx
            .send(call)
            .map_err(|error| format!("Failed to reach the editor: {}", error));
    }
}

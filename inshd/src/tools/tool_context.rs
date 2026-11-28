//! What a tool knows about the agent using it.

use std::path::{Path, PathBuf};

use crate::editor::FileEdit;

use crossbeam::channel::Sender;
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// What a tool knows about the agent using it.
#[derive(Debug, Clone, TypedBuilder)]
pub struct ToolContext {
    /// The chat of the agent.
    chat_id: i64,
    /// The working directory of the agent.
    dir: PathBuf,
    /// The pane the agent is in.
    #[builder(default)]
    pane: Option<Uuid>,
    /// A sender of the edits people make to files the agent is subscribed to.
    #[builder(default)]
    edits_tx: Option<Sender<FileEdit>>,
}

impl ToolContext {
    /// Return the chat of the agent.
    pub fn chat_id(&self) -> i64 {
        return self.chat_id;
    }

    /// Return the working directory of the agent.
    pub fn dir(&self) -> &Path {
        return &self.dir;
    }

    /// Return the pane the agent is in.
    pub fn pane(&self) -> Option<Uuid> {
        return self.pane;
    }

    /// Return a sender of the edits people make to files the agent is subscribed to.
    pub fn edits_tx(&self) -> Option<&Sender<FileEdit>> {
        return self.edits_tx.as_ref();
    }

    /// Take note that the agent is now working in another directory, from another pane.
    pub fn moved(&mut self, dir: PathBuf, pane: Option<Uuid>) {
        self.dir = dir;
        self.pane = pane;
    }

    /// Return a path the agent gave, with a relative one taken from the working directory.
    pub fn resolve(&self, path: &Path) -> PathBuf {
        return self.dir.join(path);
    }
}

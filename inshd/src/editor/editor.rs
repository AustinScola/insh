//! Owns every file being edited, and tells the clients moving a cursor in one about it.

use std::collections::HashMap;
use std::fs::canonicalize;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::buffer::{Asked, Buffer, Scroll};
use super::editor_call::{
    CursorChoice, EditorCall, FileEdit, Glance, Hunk, Opened, Replaced, TextEdit,
};
use super::text::Edit;
use crate::contexted_request::ContextedRequest;
use crate::contexted_response::ContextedResponse;
use crate::disconnected_client::DisconnectedClient;
use crate::stop::Stop;

use highlighter::Run;
use insh_api::{
    CursorOwner, EditorClipboardResponseParams, EditorClosedResponseParams, EditorKey, EditorMode,
    EditorSentResponseParams, EditorView, EditorViewResponseParams, Position, RequestParams,
    Response, ResponseParams,
};
use rend::Size;

use crossbeam::channel::{select, Receiver, Sender};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// What the text a cursor is in is kept for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Source {
    /// A file, by where it is.
    File(PathBuf),
    /// A prompt, whose text is only kept in memory, by the cursor typing it.
    Prompt(Uuid),
}

/// Which client is moving a cursor, and what of the file it is shown.
#[derive(Debug, Clone, TypedBuilder)]
struct Viewer {
    /// The client.
    client: Uuid,
    /// The request whose responses tell it about the file.
    request: Uuid,
    /// What the text the cursor is in is kept for.
    source: Source,
    /// How much text it is shown.
    size: Size,
    /// Which line the first one it is shown is.
    #[builder(default)]
    top: usize,
}

/// One of Inshie's cursors.
#[derive(Debug, Clone)]
struct Inshie {
    /// The file it is in.
    path: PathBuf,
    /// The chat of the agent it is for.
    agent: i64,
    /// When keys were last pressed for it.
    used: Instant,
}

/// Where to say whenever a person edits a file.
#[derive(Debug, Clone)]
struct Subscription {
    /// The files, which is every file when it is nothing.
    paths: Option<Vec<PathBuf>>,
    /// Where to say it.
    edits_tx: Sender<FileEdit>,
}

/// Owns every file being edited, and tells the clients moving a cursor in one about it.
///
/// This is where the text of a file is kept rather than in a client, which is what lets more than
/// one cursor be in a file at once and each see what the others do to it. A cursor need not have a
/// client moving it at all; one which does has a viewer, which is what says what it is shown.
#[derive(TypedBuilder)]
pub struct Editor {
    /// A receiver of the requests which are about files being edited.
    requests_rx: Receiver<ContextedRequest>,
    /// A receiver of information about clients disconnecting.
    disconnected_clients_rx: Receiver<DisconnectedClient>,
    /// A sender of responses.
    contexted_responses_tx: Sender<ContextedResponse>,
    /// A receiver of what tools ask.
    calls_rx: Receiver<EditorCall>,
    /// A receiver of a stop sentinel.
    stop_rx: Receiver<Stop>,

    /// The files and prompts being edited, by what each is kept for.
    #[builder(setter(skip), default)]
    buffers: HashMap<Source, Buffer>,
    /// The client moving each cursor which has one, by which cursor it is.
    #[builder(setter(skip), default)]
    viewers: HashMap<Uuid, Viewer>,
    /// Inshie's cursors, by which cursor each is.
    #[builder(setter(skip), default)]
    inshies: HashMap<Uuid, Inshie>,
    /// Where to say whenever a person edits a file, by which subscription each is.
    #[builder(setter(skip), default)]
    subscriptions: HashMap<Uuid, Subscription>,
}

impl Editor {
    /// Run the editor.
    pub fn run(&mut self) {
        log::info!("Editor running.");

        loop {
            select! {
                recv(self.stop_rx) -> _stop => {
                    break;
                }
                recv(self.requests_rx) -> request => {
                    match request {
                        Ok(request) => self.handle_request(request),
                        Err(error) => {
                            log::error!("Error receiving a request: {}", error);
                        }
                    }
                }
                recv(self.calls_rx) -> call => {
                    match call {
                        Ok(call) => self.handle_call(call),
                        Err(error) => {
                            log::error!("Error receiving a call: {}", error);
                        }
                    }
                }
                recv(self.disconnected_clients_rx) -> client => {
                    match client {
                        Ok(client) => self.leave(&client.client_uuid),
                        Err(error) => {
                            log::error!("Error receiving info about a disconnected client: {}", error);
                        }
                    }
                }
            }
        }

        log::info!("Editor stopping.");
    }

    /// Do what the request asks.
    fn handle_request(&mut self, request: ContextedRequest) {
        let client: Uuid = *request.client_uuid();
        let uuid: Uuid = *request.request().uuid();

        match request.request().params() {
            RequestParams::Edit(params) => {
                let at: Position = params.at().unwrap_or_default();
                self.edit(client, uuid, params.path(), params.size(), at);
            }
            RequestParams::EditPrompt(params) => {
                self.edit_prompt(client, uuid, params.text());
            }
            RequestParams::EditorKey(params) => {
                let key: EditorKey = params.key();
                self.act(client, params.cursor(), |buffer, cursor| {
                    buffer.press(cursor, key)
                });
            }
            RequestParams::PasteEditor(params) => {
                self.act(client, params.cursor(), |buffer, cursor| {
                    buffer.paste_in(cursor, params.text());
                    None
                });
            }
            RequestParams::ResizeEditor(params) => {
                let cursor: Uuid = *params.cursor();
                match self.viewers.get_mut(&cursor) {
                    Some(viewer) if viewer.client == client => viewer.size = params.size(),
                    _ => return,
                }
                self.show(&cursor);
            }
            RequestParams::CloseEditor(params) => {
                let cursor: Option<Uuid> = self
                    .viewers
                    .iter()
                    .find(|(_, viewer)| viewer.client == client && viewer.request == *params.edit())
                    .map(|(cursor, _)| *cursor);
                if let Some(cursor) = cursor {
                    self.close(&cursor, None);
                }
            }
            params => {
                log::error!("The editor does not know what to do with {:?}.", params);
            }
        }
    }

    /// Put a new cursor in the file at the position for the client, opening it if it is not open
    /// already.
    fn edit(&mut self, client: Uuid, request: Uuid, path: &Path, size: Size, at: Position) {
        let path: PathBuf = match self.open(path) {
            Ok(path) => path,
            Err(error) => {
                self.refuse(request, error);
                return;
            }
        };

        let cursor: Uuid = Uuid::new_v4();
        let source: Source = Source::File(path);
        let mut line: usize = 0;
        if let Some(buffer) = self.buffers.get_mut(&source) {
            buffer.add(cursor, at, CursorOwner::User);
            line = buffer.cursor(&cursor).map_or(0, |cursor| cursor.at.line);
        }
        // NOTE: A cursor which starts somewhere in particular starts in the middle of what is
        // shown, so that what is around it can be seen.
        let viewer: Viewer = Viewer::builder()
            .client(client)
            .request(request)
            .source(source.clone())
            .size(size)
            .top(line.saturating_sub(size.rows / 2))
            .build();
        self.viewers.insert(cursor, viewer);

        self.show_all(&source);
    }

    /// Put a new prompt with the text typed in it already for the client.
    ///
    /// NOTE: Every prompt is a buffer of its own with the one cursor in it, so it goes along with
    /// that cursor.
    fn edit_prompt(&mut self, client: Uuid, request: Uuid, text: &str) {
        let cursor: Uuid = Uuid::new_v4();
        let source: Source = Source::Prompt(cursor);
        self.buffers
            .insert(source.clone(), Buffer::prompt(cursor, text));
        let viewer: Viewer = Viewer::builder()
            .client(client)
            .request(request)
            .source(source.clone())
            .size(Size::new(0, 0))
            .build();
        self.viewers.insert(cursor, viewer);

        self.show_all(&source);
    }

    /// Return where the file is, the one way it can be reached.
    ///
    /// NOTE: The one file can be reached by more than one path, and every cursor in it has to be in
    /// the one buffer for them to be editing the one text.
    fn locate(path: &Path) -> Result<PathBuf, String> {
        return match canonicalize(path) {
            Ok(path) => Ok(path),
            // NOTE: A file which does not exist yet is made once it is written, so it is the
            // directory it goes in which has to be found.
            Err(error) if error.kind() == ErrorKind::NotFound => {
                match (path.parent().map(canonicalize), path.file_name()) {
                    (Some(Ok(dir)), Some(name)) => Ok(dir.join(name)),
                    (Some(Err(error)), _) if error.kind() == ErrorKind::NotFound => {
                        Err(String::from("Directory does not exist."))
                    }
                    _ => Err(format!("Failed to find the file: {}", error)),
                }
            }
            Err(error) => Err(format!("Failed to find the file: {}", error)),
        };
    }

    /// Open the file to be edited if it is not open already, and return where it is.
    fn open(&mut self, path: &Path) -> Result<PathBuf, String> {
        let path: PathBuf = Self::locate(path)?;
        let source: Source = Source::File(path.clone());

        if !self.buffers.contains_key(&source) {
            log::info!("Opening {:?} to be edited...", path);
            let buffer: Buffer = Buffer::open(&path).map_err(|error| error.to_string())?;
            self.buffers.insert(source, buffer);
        }

        return Ok(path);
    }

    /// Do what a tool asks.
    fn handle_call(&mut self, call: EditorCall) {
        match call {
            EditorCall::Press {
                agent,
                path,
                cursor,
                keys,
                around,
                reply_tx,
            } => {
                let glance: Result<Glance, String> =
                    self.press(agent, &path, cursor, &keys, around);
                let _ = reply_tx.send(glance);
            }
            EditorCall::Replace {
                agent,
                path,
                old,
                new,
                around,
                reply_tx,
            } => {
                let replaced: Result<Replaced, String> =
                    self.replace(agent, &path, &old, &new, around);
                let _ = reply_tx.send(replaced);
            }
            EditorCall::Read { path, reply_tx } => {
                let lines: Option<Vec<String>> = Self::locate(&path)
                    .ok()
                    .and_then(|path| self.buffers.get(&Source::File(path)))
                    .map(|buffer| buffer.text().lines().to_vec());
                let _ = reply_tx.send(lines);
            }
            // NOTE: Prompts are left out, since they are nobody's but the client typing each.
            EditorCall::List { reply_tx } => {
                let mut opened: Vec<Opened> = self
                    .buffers
                    .iter()
                    .filter_map(|(source, buffer)| {
                        let path: &PathBuf = match source {
                            Source::File(path) => path,
                            Source::Prompt(_) => return None,
                        };
                        let inshies: usize = buffer
                            .cursors()
                            .iter()
                            .filter(|cursor| cursor.owner() == CursorOwner::Inshie)
                            .count();
                        Some(
                            Opened::builder()
                                .path(path.clone())
                                .modified(buffer.modified())
                                .users(buffer.cursors().len() - inshies)
                                .inshies(inshies)
                                .build(),
                        )
                    })
                    .collect();
                opened.sort_by(|one, other| one.path.cmp(&other.path));
                let _ = reply_tx.send(opened);
            }
            EditorCall::Release { agent } => {
                let released: Vec<(Uuid, PathBuf)> = self
                    .inshies
                    .iter()
                    .filter(|(_, inshie)| inshie.agent == agent)
                    .map(|(cursor, inshie)| (*cursor, inshie.path.clone()))
                    .collect();
                for (cursor, path) in released {
                    let source: Source = Source::File(path);
                    self.inshies.remove(&cursor);
                    self.release_cursor(&cursor, &source);
                    self.show_all(&source);
                }
            }
            EditorCall::Subscribe {
                subscription,
                paths,
                edits_tx,
            } => {
                let paths: Option<Vec<PathBuf>> = paths.map(|paths| {
                    paths
                        .iter()
                        .map(|path| Self::locate(path).unwrap_or_else(|_| path.clone()))
                        .collect()
                });
                self.subscriptions
                    .insert(subscription, Subscription { paths, edits_tx });
            }
            EditorCall::Unsubscribe { subscription } => {
                self.subscriptions.remove(&subscription);
            }
        }
    }

    /// Press keys for one of Inshie's cursors in the file, putting a new one in it when none is
    /// given, and return what it sees afterwards.
    ///
    /// NOTE: The keys stop being pressed at one which fails, since the ones after it were meant
    /// for a text which is not there.
    fn press(
        &mut self,
        agent: i64,
        path: &Path,
        cursor: CursorChoice,
        keys: &[EditorKey],
        around: usize,
    ) -> Result<Glance, String> {
        let path: PathBuf = self.open(path)?;
        let cursor: Uuid = self.inshie(agent, &path, cursor)?;
        let source: Source = Source::File(path);

        let mut closed: bool = false;
        let mut unpressed: Option<usize> = None;
        for (index, key) in keys.iter().enumerate() {
            let asked: Option<Asked> = match self.buffers.get_mut(&source) {
                Some(buffer) => buffer.press(&cursor, *key),
                None => None,
            };
            // NOTE: Inshie has no clipboard and nothing to scroll, so only quitting and stopping
            // are done.
            match asked {
                Some(Asked::Quit | Asked::Vim(_)) => {
                    closed = true;
                    break;
                }
                Some(Asked::Stop) => {
                    unpressed = Some(keys.len() - index - 1);
                    break;
                }
                _ => {}
            }
        }

        // NOTE: What Inshie edits is never said to anyone subscribed, since what is subscribed to
        // is what people edit, and an agent watching would otherwise be told of its own edits.
        if let Some(buffer) = self.buffers.get_mut(&source) {
            buffer.take_made();
        }
        let glance: Option<Glance> = self
            .buffers
            .get(&source)
            .and_then(|buffer| Self::glance(buffer, &cursor, closed, unpressed, around));
        if closed {
            self.inshies.remove(&cursor);
            self.drop_cursor(&cursor, &source);
        }
        self.show_all(&source);

        return glance.ok_or_else(|| "The cursor is gone.".to_string());
    }

    /// Replace every hit of the old text in the file with the new text for the agent's cursor in
    /// it, and return what came of it along with so many lines either side of each replacement.
    ///
    /// The file is written afterwards, unless it already had changes which were not written, since
    /// they may be someone else's.
    fn replace(
        &mut self,
        agent: i64,
        path: &Path,
        old: &str,
        new: &str,
        around: usize,
    ) -> Result<Replaced, String> {
        let opened: bool =
            Self::locate(path).is_ok_and(|path| self.buffers.contains_key(&Source::File(path)));
        let path: PathBuf = self.open(path)?;
        let source: Source = Source::File(path.clone());

        let found: bool = self
            .buffers
            .get(&source)
            .is_some_and(|buffer| !buffer.text().hits(old).is_empty());
        if !found {
            // NOTE: A file opened only to look for the text in is closed again, so that Inshie is
            // not left with a cursor in a file it did not change.
            if !opened {
                self.buffers.remove(&source);
            }
            return Ok(Replaced::builder().build());
        }

        let cursor: Uuid = self.inshie(agent, &path, CursorChoice::Own)?;
        let buffer: &mut Buffer = match self.buffers.get_mut(&source) {
            Some(buffer) => buffer,
            None => return Err("The file is not open.".to_string()),
        };

        let modified: bool = buffer.modified();
        let lines: Vec<Range<usize>> = buffer.replace_all(&cursor, old, new);
        let message: Option<String> = match modified {
            true => Some(String::from(
                "The file had changes which were not written before, so it was not written",
            )),
            false => buffer.write().err().map(|error| error.to_string()),
        };
        // NOTE: What Inshie edits is never said to anyone subscribed.
        buffer.take_made();

        // NOTE: Replacements close enough together for the lines around them to touch are shown
        // as one.
        let line_count: usize = buffer.text().len();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for range in &lines {
            let top: usize = range.start.saturating_sub(around);
            let bottom: usize = range.end.saturating_add(around).min(line_count);
            match ranges.last_mut() {
                Some(last) if top <= last.end => last.end = last.end.max(bottom),
                _ => ranges.push(top..bottom),
            }
        }
        let hunks: Vec<Hunk> = ranges
            .into_iter()
            .map(|range| {
                Hunk::builder()
                    .top(range.start)
                    .lines(buffer.text().lines()[range].to_vec())
                    .build()
            })
            .collect();

        let replaced: Replaced = Replaced::builder()
            .count(lines.len())
            .hunks(hunks)
            .message(message)
            .build();
        self.show_all(&source);
        return Ok(replaced);
    }

    /// Return which of an agent's cursors in the open file to use, putting a new one in it when
    /// that is what is chosen or the agent has none there.
    fn inshie(&mut self, agent: i64, path: &Path, cursor: CursorChoice) -> Result<Uuid, String> {
        // NOTE: An agent which does not say which of its cursors to use gets the one it used last
        // in the file, so that its cursors do not pile up in it.
        let own: Option<Uuid> = match cursor {
            CursorChoice::Own => self
                .inshies
                .iter()
                .filter(|(_, inshie)| inshie.agent == agent && inshie.path == path)
                .max_by_key(|(_, inshie)| inshie.used)
                .map(|(cursor, _)| *cursor),
            CursorChoice::New => None,
            CursorChoice::Id(cursor) => match self.inshies.get(&cursor) {
                Some(inshie) if inshie.path == path => Some(cursor),
                Some(inshie) => {
                    return Err(format!("The cursor is in {}.", inshie.path.display()));
                }
                None => return Err("There is no cursor by that id.".to_string()),
            },
        };
        let cursor: Uuid = match own {
            Some(cursor) => cursor,
            None => {
                let cursor: Uuid = Uuid::new_v4();
                if let Some(buffer) = self.buffers.get_mut(&Source::File(path.to_path_buf())) {
                    buffer.add(cursor, Position::default(), CursorOwner::Inshie);
                }
                self.inshies.insert(
                    cursor,
                    Inshie {
                        path: path.to_path_buf(),
                        agent,
                        used: Instant::now(),
                    },
                );
                cursor
            }
        };
        if let Some(inshie) = self.inshies.get_mut(&cursor) {
            inshie.used = Instant::now();
        }

        return Ok(cursor);
    }

    /// Say the edits made to the file since they were last said to everyone subscribed to it.
    ///
    /// NOTE: What is typed in a prompt is never said, since it is nobody's but the client typing
    /// it.
    fn notify(&mut self, source: &Source) {
        let made: Vec<(Edit, String)> = match self.buffers.get_mut(source) {
            Some(buffer) => buffer.take_made(),
            None => return,
        };
        let path: &Path = match source {
            Source::File(path) => path,
            Source::Prompt(_) => return,
        };
        if made.is_empty() {
            return;
        }
        let edits: Vec<TextEdit> = made
            .into_iter()
            .map(|(edit, text)| match edit {
                Edit::Inserted { at, .. } => TextEdit::Inserted { at, text },
                Edit::Removed { from, .. } => TextEdit::Removed { at: from, text },
            })
            .collect();

        // NOTE: A subscription whose agent has gone is let go of.
        self.subscriptions.retain(|_, subscribed| {
            let wanted: bool = subscribed
                .paths
                .as_ref()
                .is_none_or(|paths| paths.iter().any(|wanted| wanted == path));
            if !wanted {
                return true;
            }
            let edit: FileEdit = FileEdit::builder()
                .path(path.to_path_buf())
                .edits(edits.clone())
                .build();
            subscribed.edits_tx.send(edit).is_ok()
        });
    }

    /// Return what the cursor sees of the buffer, which is so many lines either side of it.
    fn glance(
        buffer: &Buffer,
        cursor: &Uuid,
        closed: bool,
        unpressed: Option<usize>,
        around: usize,
    ) -> Option<Glance> {
        let own = buffer.cursor(cursor)?;
        let line_count: usize = buffer.text().len();
        let top: usize = own.at.line.saturating_sub(around);
        let bottom: usize = own
            .at
            .line
            .saturating_add(around)
            .saturating_add(1)
            .min(line_count);

        return Some(
            Glance::builder()
                .cursor(*cursor)
                .path(buffer.path().map(Path::to_path_buf).unwrap_or_default())
                .closed(closed)
                .unpressed(unpressed)
                .mode(own.mode)
                .at(own.at)
                .anchor(own.anchor)
                .message(own.message.clone())
                .modified(buffer.modified())
                .top(top)
                .lines(buffer.text().lines()[top..bottom].to_vec())
                .line_count(line_count)
                .build(),
        );
    }

    /// Do what the client asked of its cursor to the file it is in.
    fn act<F>(&mut self, client: Uuid, cursor: &Uuid, act: F)
    where
        F: FnOnce(&mut Buffer, &Uuid) -> Option<Asked>,
    {
        if !self.owns(&client, cursor) {
            return;
        }
        let source: Source = match self.viewers.get(cursor) {
            Some(viewer) => viewer.source.clone(),
            None => return,
        };
        let asked: Option<Asked> = match self.buffers.get_mut(&source) {
            Some(buffer) => act(buffer, cursor),
            None => return,
        };
        self.notify(&source);

        match asked {
            Some(Asked::Clipboard(text)) => {
                if let Some(viewer) = self.viewers.get(cursor) {
                    let params = ResponseParams::EditorClipboard(
                        EditorClipboardResponseParams::builder().text(text).build(),
                    );
                    self.send(viewer.request, params, false);
                }
            }
            Some(Asked::Send(text)) => {
                if let Some(viewer) = self.viewers.get(cursor) {
                    let params = ResponseParams::EditorSent(
                        EditorSentResponseParams::builder().text(text).build(),
                    );
                    self.send(viewer.request, params, false);
                }
            }
            Some(Asked::Quit) => {
                self.close(cursor, None);
                return;
            }
            Some(Asked::Vim(at)) => {
                self.close(cursor, Some(at));
                return;
            }
            Some(Asked::Scroll(scroll)) => self.scroll(cursor, scroll),
            Some(Asked::Stop) | None => {}
        }

        self.show_all(&source);
    }

    /// Scroll what the client moving the cursor is shown, moving the cursor just far enough to
    /// still be shown.
    ///
    /// NOTE: The same as in vim, it scrolls down no further than the last line being the first one
    /// shown.
    fn scroll(&mut self, cursor: &Uuid, scroll: Scroll) {
        let viewer: &mut Viewer = match self.viewers.get_mut(cursor) {
            Some(viewer) => viewer,
            None => return,
        };
        let buffer: &mut Buffer = match self.buffers.get_mut(&viewer.source) {
            Some(buffer) => buffer,
            None => return,
        };

        let last: usize = buffer.text().len() - 1;
        viewer.top = match scroll {
            Scroll::Down(lines) => viewer.top.saturating_add(lines).min(last),
            Scroll::Up(lines) => viewer.top.saturating_sub(lines),
        };
        let rows: usize = viewer.size.rows.max(1);
        buffer.keep(cursor, viewer.top, viewer.top + rows - 1);
    }

    /// Be done with the cursor, and tell the client moving it so, along with where to open the file
    /// in vim when it is done with for that.
    fn close(&mut self, cursor: &Uuid, vim: Option<Position>) {
        let viewer: Viewer = match self.viewers.remove(cursor) {
            Some(viewer) => viewer,
            None => return,
        };

        self.drop_cursor(cursor, &viewer.source);
        let params =
            ResponseParams::EditorClosed(EditorClosedResponseParams::builder().vim(vim).build());
        self.send(viewer.request, params, true);
        self.show_all(&viewer.source);
    }

    /// Be done with every cursor the client was moving, since it has gone away.
    fn leave(&mut self, client: &Uuid) {
        let cursors: Vec<(Uuid, Source)> = self
            .viewers
            .iter()
            .filter(|(_, viewer)| viewer.client == *client)
            .map(|(cursor, viewer)| (*cursor, viewer.source.clone()))
            .collect();

        for (cursor, source) in cursors {
            self.viewers.remove(&cursor);
            self.drop_cursor(&cursor, &source);
            self.show_all(&source);
        }
    }

    /// Take one of Inshie's cursors out of the file it is in, closing the file once there are no
    /// cursors left in it, unless it has changes which have not been written.
    ///
    /// NOTE: Those changes are kept for whoever opens the file next, since an agent which stops
    /// part of the way through has nobody to say that they would be lost to.
    fn release_cursor(&mut self, cursor: &Uuid, source: &Source) {
        let buffer: &mut Buffer = match self.buffers.get_mut(source) {
            Some(buffer) => buffer,
            None => return,
        };

        buffer.remove(cursor);
        if buffer.is_empty() && !buffer.modified() {
            log::info!("Closing {:?}.", source);
            self.buffers.remove(source);
        }
    }

    /// Take a cursor out of the file it is in, closing the file when that was the last cursor in
    /// it.
    ///
    /// NOTE: Changes which have not been written are thrown away along with the file.
    fn drop_cursor(&mut self, cursor: &Uuid, source: &Source) {
        let buffer: &mut Buffer = match self.buffers.get_mut(source) {
            Some(buffer) => buffer,
            None => return,
        };

        buffer.remove(cursor);
        if buffer.is_empty() {
            log::info!("Closing {:?}.", source);
            self.buffers.remove(source);
        }
    }

    /// Return whether the cursor is the client's to move.
    fn owns(&self, client: &Uuid, cursor: &Uuid) -> bool {
        return matches!(self.viewers.get(cursor), Some(viewer) if viewer.client == *client);
    }

    /// Tell the client that the file could not be edited.
    fn refuse(&self, request: Uuid, error: String) {
        log::warn!("Refusing to edit a file: {}", error);
        let params = ResponseParams::EditorClosed(
            EditorClosedResponseParams::builder()
                .error(Some(error))
                .build(),
        );
        self.send(request, params, true);
    }

    /// Show every client moving a cursor in the file what it now looks like.
    fn show_all(&mut self, source: &Source) {
        let cursors: Vec<Uuid> = self
            .viewers
            .iter()
            .filter(|(_, viewer)| viewer.source == *source)
            .map(|(cursor, _)| *cursor)
            .collect();

        for cursor in cursors {
            self.show(&cursor);
        }
    }

    /// Show the client moving the cursor what the file it is in now looks like.
    fn show(&mut self, cursor: &Uuid) {
        let viewer: &mut Viewer = match self.viewers.get_mut(cursor) {
            Some(viewer) => viewer,
            None => return,
        };
        let buffer: &mut Buffer = match self.buffers.get_mut(&viewer.source) {
            Some(buffer) => buffer,
            None => return,
        };
        let at: Position = match buffer.cursor(cursor) {
            Some(own) => own.at,
            None => return,
        };

        // Scroll just far enough for the cursor to be shown.
        //
        // NOTE: The whole of a prompt is shown, since how much of it fits is up to the client,
        // which grows the box it is typed in along with it.
        let line_count: usize = buffer.text().len();
        let rows: usize = match viewer.source {
            Source::File(_) => viewer.size.rows.max(1),
            Source::Prompt(_) => line_count,
        };
        if at.line < viewer.top {
            viewer.top = at.line;
        } else if at.line >= viewer.top + rows {
            viewer.top = at.line + 1 - rows;
        }
        viewer.top = viewer.top.min(line_count.saturating_sub(1));
        let range: Range<usize> = viewer.top..(viewer.top + rows).min(line_count);
        let shown: Vec<String> = buffer.text().lines()[range.clone()].to_vec();
        let runs: Vec<Vec<Run>> = buffer.runs(range);

        let own = match buffer.cursor(cursor) {
            Some(own) => own,
            None => return,
        };
        let view: EditorView = EditorView::builder()
            .path(buffer.path().map(Path::to_path_buf))
            .cursor(*cursor)
            .top(viewer.top)
            .lines(shown)
            .runs(runs)
            .line_count(line_count)
            .cursors(buffer.cursors())
            .command((own.mode == EditorMode::Command).then(|| own.command.clone()))
            .search((own.mode == EditorMode::Search).then(|| own.search.clone()))
            .search_back(own.search_back)
            .message(own.message.clone())
            .modified(buffer.modified())
            .build();

        let request: Uuid = viewer.request;
        let params =
            ResponseParams::EditorView(EditorViewResponseParams::builder().view(view).build());
        self.send(request, params, false);
    }

    /// Send the client which made the request a response to it.
    fn send(&self, request: Uuid, params: ResponseParams, last: bool) {
        let response: Response = Response::builder()
            .uuid(request)
            .last(last)
            .params(params)
            .build();
        let response: ContextedResponse = ContextedResponse::builder()
            .response(response)
            .log(false)
            .build();

        if let Err(error) = self.contexted_responses_tx.send(response) {
            log::error!("Failed to send a response: {}", error);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{remove_file, write};
    use std::path::PathBuf;

    use super::{Buffer, CursorChoice, Editor, EditorCall, FileEdit, Hunk, Replaced, TextEdit};
    use crate::contexted_request::ContextedRequest;
    use crate::contexted_response::ContextedResponse;
    use crate::disconnected_client::DisconnectedClient;
    use crate::stop::Stop;

    use insh_api::{
        CloseEditorRequestParams, CursorOwner, EditPromptRequestParams, EditRequestParams,
        EditorKey, EditorKeyRequestParams, Position, Request, RequestParams, ResponseParams,
    };
    use rend::Size;

    use crossbeam::channel::{unbounded, Receiver, Sender};
    use test_case::test_case;
    use uuid::Uuid;

    /// The client editing the file.
    const CLIENT: Uuid = Uuid::from_u128(1);

    /// Some other client.
    const OTHER: Uuid = Uuid::from_u128(2);

    /// An editor, along with the ends of its channels which have to be kept for it to send on.
    struct Harness {
        /// The editor.
        editor: Editor,
        /// The file being edited, which is removed again once done with.
        path: PathBuf,
        /// The responses the editor sends.
        responses_rx: Receiver<ContextedResponse>,
        /// The other ends of the channels the editor receives on.
        _txs: (
            Sender<ContextedRequest>,
            Sender<DisconnectedClient>,
            Sender<EditorCall>,
            Sender<Stop>,
        ),
    }

    impl Harness {
        /// Return an editor with nothing open in it, and a file for it to open.
        fn new() -> Self {
            let path: PathBuf = std::env::temp_dir().join(format!("inshd-{}", Uuid::new_v4()));
            let lines: String = (0..20).map(|line| format!("{}\n", line)).collect();
            write(&path, lines).unwrap();

            let (requests_tx, requests_rx) = unbounded();
            let (disconnected_tx, disconnected_rx) = unbounded();
            let (responses_tx, responses_rx) = unbounded();
            let (stop_tx, stop_rx) = unbounded();
            let (calls_tx, calls_rx) = unbounded();
            let editor: Editor = Editor::builder()
                .requests_rx(requests_rx)
                .disconnected_clients_rx(disconnected_rx)
                .contexted_responses_tx(responses_tx)
                .calls_rx(calls_rx)
                .stop_rx(stop_rx)
                .build();

            Self {
                editor,
                path,
                responses_rx: responses_rx,
                _txs: (requests_tx, disconnected_tx, calls_tx, stop_tx),
            }
        }

        /// Have the client make the request.
        fn ask(&mut self, client: Uuid, request: Request) {
            self.editor.handle_request(
                ContextedRequest::builder()
                    .client_uuid(client)
                    .request(request)
                    .build(),
            );
        }

        /// Have the client edit the file, and return the request it was edited on.
        fn edit(&mut self, client: Uuid) -> Uuid {
            self.edit_at(client, None)
        }

        /// Have the client edit the file starting at the position, and return the request it was
        /// edited on.
        fn edit_at(&mut self, client: Uuid, at: Option<Position>) -> Uuid {
            let request: Request = Request::builder()
                .params(RequestParams::Edit(
                    EditRequestParams::builder()
                        .path(self.path.clone())
                        .size(Size::new(10, 10))
                        .at(at)
                        .build(),
                ))
                .build();
            let uuid: Uuid = *request.uuid();
            self.ask(client, request);
            uuid
        }

        /// Have the client press the key for the cursor.
        fn press(&mut self, client: Uuid, cursor: Uuid, key: EditorKey) {
            self.ask(
                client,
                Request::builder()
                    .params(RequestParams::EditorKey(
                        EditorKeyRequestParams::builder()
                            .cursor(cursor)
                            .key(key)
                            .build(),
                    ))
                    .build(),
            );
        }

        /// Return the cursor the client is moving, and the first line it is shown.
        fn shown(&self) -> (Position, usize) {
            let (cursor, viewer) = self.editor.viewers.iter().next().unwrap();
            let buffer = self.editor.buffers.get(&viewer.source).unwrap();
            (buffer.cursor(cursor).unwrap().at, viewer.top)
        }

        /// Have the client be done with the cursor made by the edit request.
        fn close(&mut self, client: Uuid, edit: Uuid) {
            self.ask(
                client,
                Request::builder()
                    .params(RequestParams::CloseEditor(
                        CloseEditorRequestParams::builder().edit(edit).build(),
                    ))
                    .build(),
            );
        }

        /// Return why editing was refused, if it was.
        fn refused(&self) -> Option<String> {
            self.responses_rx
                .try_iter()
                .find_map(|response| match response.response().params() {
                    ResponseParams::EditorClosed(params) => params.error().map(String::from),
                    _ => None,
                })
        }

        /// Return how many cursors there are.
        fn cursors(&self) -> usize {
            self.editor
                .buffers
                .values()
                .map(|buffer| buffer.cursors().len())
                .sum()
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = remove_file(&self.path);
        }
    }

    #[test_case(None, Position::new(0, 0), 0; "nowhere in particular")]
    #[test_case(Some(Position::new(15, 0)), Position::new(15, 0), 10; "in the middle of what is shown")]
    #[test_case(Some(Position::new(2, 0)), Position::new(2, 0), 0; "near the top")]
    #[test_case(Some(Position::new(99, 5)), Position::new(19, 1), 14; "past the end")]
    fn test_a_cursor_starts_where_it_is_asked_to(
        at: Option<Position>,
        cursor: Position,
        top: usize,
    ) {
        let mut harness: Harness = Harness::new();

        harness.edit_at(Uuid::new_v4(), at);

        assert_eq!(harness.shown(), (cursor, top));
    }

    #[test]
    fn test_a_file_which_does_not_exist_is_edited() {
        let mut harness: Harness = Harness::new();
        remove_file(&harness.path).unwrap();

        harness.edit(CLIENT);

        assert_eq!(harness.cursors(), 1);
        assert_eq!(harness.refused(), None);
    }

    #[test]
    fn test_a_file_in_a_directory_which_does_not_exist_is_refused() {
        let mut harness: Harness = Harness::new();
        remove_file(&harness.path).unwrap();
        harness.path = harness.path.join("new.txt");

        harness.edit(CLIENT);

        assert_eq!(harness.cursors(), 0);
        assert_eq!(
            harness.refused().as_deref(),
            Some("Directory does not exist.")
        );
    }

    #[test]
    fn test_closing_takes_out_only_the_cursor_edited_on() {
        let mut harness: Harness = Harness::new();
        let first: Uuid = harness.edit(CLIENT);
        harness.edit(CLIENT);

        harness.close(CLIENT, first);

        assert_eq!(harness.cursors(), 1);
        assert_eq!(harness.editor.viewers.len(), 1);
    }

    #[test_case(&[EditorKey::Control('e')], Position::new(1, 0), 1; "scrolling down moves the cursor onto the first line shown")]
    #[test_case(&[EditorKey::Char('3'), EditorKey::Control('e')], Position::new(3, 0), 3; "a count scrolls down more than one line")]
    #[test_case(&[EditorKey::Char('5'), EditorKey::Char('j'), EditorKey::Control('e')], Position::new(5, 0), 1; "scrolling down leaves a cursor which is still shown")]
    #[test_case(&[EditorKey::Char('9'), EditorKey::Char('9'), EditorKey::Control('e')], Position::new(19, 0), 19; "scrolling down stops at the last line")]
    #[test_case(&[EditorKey::Char('G'), EditorKey::Control('y')], Position::new(18, 0), 9; "scrolling up moves the cursor onto the last line shown")]
    #[test_case(&[EditorKey::Char('G'), EditorKey::Char('3'), EditorKey::Control('y')], Position::new(16, 0), 7; "a count scrolls up more than one line")]
    #[test_case(&[EditorKey::Control('y')], Position::new(0, 0), 0; "scrolling up stops at the first line")]
    fn test_scrolling(keys: &[EditorKey], cursor: Position, top: usize) {
        let mut harness: Harness = Harness::new();
        harness.edit(CLIENT);
        let id: Uuid = *harness.editor.viewers.keys().next().unwrap();

        for key in keys {
            harness.press(CLIENT, id, *key);
        }

        assert_eq!(harness.shown(), (cursor, top));
    }

    #[test]
    fn test_a_cursor_is_not_closed_by_another_client() {
        let mut harness: Harness = Harness::new();
        let edit: Uuid = harness.edit(CLIENT);

        harness.close(OTHER, edit);

        assert_eq!(harness.cursors(), 1);
    }

    #[test]
    fn test_the_file_is_closed_with_its_last_cursor_even_with_unwritten_changes() {
        let mut harness: Harness = Harness::new();
        let edit: Uuid = harness.edit(CLIENT);
        let cursor: Uuid = *harness.editor.viewers.keys().next().unwrap();
        harness.ask(
            CLIENT,
            Request::builder()
                .params(RequestParams::EditorKey(
                    EditorKeyRequestParams::builder()
                        .cursor(cursor)
                        .key(EditorKey::Char('x'))
                        .build(),
                ))
                .build(),
        );
        assert!(harness
            .editor
            .buffers
            .values()
            .all(|buffer| buffer.modified()));

        harness.close(CLIENT, edit);

        assert!(harness.editor.buffers.is_empty());
    }

    #[test]
    fn test_a_client_going_away_closes_its_files_even_with_unwritten_changes() {
        let mut harness: Harness = Harness::new();
        harness.edit(CLIENT);
        let cursor: Uuid = *harness.editor.viewers.keys().next().unwrap();
        harness.ask(
            CLIENT,
            Request::builder()
                .params(RequestParams::EditorKey(
                    EditorKeyRequestParams::builder()
                        .cursor(cursor)
                        .key(EditorKey::Char('x'))
                        .build(),
                ))
                .build(),
        );

        harness.editor.leave(&CLIENT);

        assert!(harness.editor.buffers.is_empty());
        assert!(harness.editor.viewers.is_empty());
    }

    /// Keys pressed for Inshie go on from where its cursor was, and are written with `:w`.
    #[test]
    fn test_inshie_presses_keys_and_writes() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();
        let keys = |text: &str| {
            text.chars()
                .map(EditorKey::Char)
                .collect::<Vec<EditorKey>>()
        };

        let glance = harness
            .editor
            .press(1, &path, CursorChoice::Own, &keys("jx"), 1)
            .unwrap();
        assert_eq!(glance.at, Position::new(1, 0));
        assert!(glance.modified);

        let mut written: Vec<EditorKey> = keys(":w");
        written.push(EditorKey::Enter);
        let glance = harness
            .editor
            .press(1, &path, CursorChoice::Id(glance.cursor), &written, 1)
            .unwrap();
        assert!(!glance.modified);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().lines().nth(1),
            Some("")
        );

        remove_file(&path).unwrap();
    }

    /// Inshie's cursor is shown to a client in the same file, as Inshie's.
    #[test]
    fn test_a_client_is_shown_inshies_cursor() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();
        harness.edit(CLIENT);

        let glance = harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('j')], 1)
            .unwrap();

        let shown: bool =
            harness
                .responses_rx
                .try_iter()
                .any(|response| match response.response().params() {
                    ResponseParams::EditorView(params) => {
                        params.view().cursors().iter().any(|cursor| {
                            *cursor.cursor() == glance.cursor
                                && cursor.owner() == CursorOwner::Inshie
                        })
                    }
                    _ => false,
                });
        assert!(shown);

        remove_file(&path).unwrap();
    }

    /// Releasing Inshie's cursor closes a file which nobody else is in.
    #[test]
    fn test_releasing_inshies_cursor_closes_the_file() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();

        let glance = harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('j')], 1)
            .unwrap();
        assert!(harness.editor.inshies.contains_key(&glance.cursor));
        harness.editor.handle_call(EditorCall::Release { agent: 1 });

        assert!(harness.editor.buffers.is_empty());
        assert!(harness.editor.inshies.is_empty());

        remove_file(&path).unwrap();
    }

    /// An agent which does not say which cursor to use gets the one it used last, rather than
    /// another.
    #[test]
    fn test_inshie_keeps_using_its_cursor() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();

        let first = harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('j')], 1)
            .unwrap();
        let again = harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('j')], 1)
            .unwrap();
        assert_eq!(again.cursor, first.cursor);
        assert_eq!(again.at, Position::new(2, 0));

        let new = harness
            .editor
            .press(1, &path, CursorChoice::New, &[], 1)
            .unwrap();
        assert_ne!(new.cursor, first.cursor);
        let last = harness
            .editor
            .press(1, &path, CursorChoice::Own, &[], 1)
            .unwrap();
        assert_eq!(last.cursor, new.cursor);

        remove_file(&path).unwrap();
    }

    /// Releasing Inshie's cursor keeps a file open which has changes not written.
    #[test]
    fn test_releasing_inshies_cursor_keeps_changes() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();

        harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('x')], 1)
            .unwrap();
        harness.editor.handle_call(EditorCall::Release { agent: 1 });

        assert!(harness.editor.inshies.is_empty());
        let buffer: &Buffer = harness.editor.buffers.values().next().unwrap();
        assert!(buffer.modified());

        remove_file(&path).unwrap();
    }

    /// A cursor of Inshie's in one file cannot be used in another.
    #[test]
    fn test_inshies_cursor_stays_in_its_file() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();
        let other: PathBuf = std::env::temp_dir().join(format!("inshd-{}", Uuid::new_v4()));

        let glance = harness
            .editor
            .press(1, &path, CursorChoice::Own, &[], 1)
            .unwrap();

        assert!(harness
            .editor
            .press(1, &other, CursorChoice::Id(glance.cursor), &[], 1)
            .is_err());

        remove_file(&path).unwrap();
    }

    /// Someone subscribed is told what a person typed, and not what Inshie did.
    #[test]
    fn test_people_editing_is_said_to_subscribers() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();
        let (edits_tx, edits_rx) = unbounded();
        harness.editor.handle_call(EditorCall::Subscribe {
            subscription: Uuid::from_u128(3),
            paths: None,
            edits_tx,
        });
        harness.edit(CLIENT);
        let cursor: Uuid = *harness.editor.viewers.keys().next().unwrap();

        harness.press(CLIENT, cursor, EditorKey::Char('x'));
        harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('x')], 1)
            .unwrap();

        let edits: Vec<FileEdit> = edits_rx.try_iter().collect();
        assert_eq!(edits.len(), 1);
        assert_eq!(
            edits[0].edits,
            vec![TextEdit::Removed {
                at: Position::new(0, 0),
                text: String::from("0"),
            }]
        );

        remove_file(&path).unwrap();
    }

    /// Keys pressed for Inshie stop at a command which is not one.
    #[test]
    fn test_inshies_keys_stop_at_an_invalid_command() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();
        let keys: Vec<EditorKey> = vec![
            EditorKey::Char(':'),
            EditorKey::Char('3'),
            EditorKey::Enter,
            EditorKey::Char('x'),
            EditorKey::Char('x'),
        ];

        let glance = harness
            .editor
            .press(1, &path, CursorChoice::Own, &keys, 1)
            .unwrap();

        assert_eq!(glance.unpressed, Some(2));
        assert_eq!(glance.message.as_deref(), Some("Invalid command: 3"));
        assert!(!glance.modified);

        remove_file(&path).unwrap();
    }

    /// Replacing text for Inshie writes the file, and shows the lines around each replacement.
    #[test]
    fn test_inshie_replaces_text_and_writes() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();

        let replaced: Replaced = harness
            .editor
            .replace(1, &path, "3\n4\n", "x\n", 1)
            .unwrap();

        assert_eq!(replaced.count, 1);
        assert_eq!(replaced.message, None);
        assert_eq!(
            replaced.hunks,
            vec![Hunk::builder()
                .top(2)
                .lines(vec!["2".to_string(), "x".to_string(), "5".to_string()])
                .build()]
        );
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .starts_with("0\n1\n2\nx\n5\n"));

        remove_file(&path).unwrap();
    }

    /// Replacing text for Inshie does not write a file with changes which were not written.
    #[test]
    fn test_inshie_replacing_text_does_not_write_changes_not_written() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();
        harness
            .editor
            .press(1, &path, CursorChoice::Own, &[EditorKey::Char('x')], 1)
            .unwrap();

        let replaced: Replaced = harness
            .editor
            .replace(1, &path, "\n5\n", "\nx\n", 1)
            .unwrap();

        assert_eq!(replaced.count, 1);
        assert!(replaced.message.is_some());
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("0\n"));

        remove_file(&path).unwrap();
    }

    /// A file without the text in it is not left open.
    #[test]
    fn test_inshie_replacing_text_not_there_leaves_the_file_closed() {
        let mut harness: Harness = Harness::new();
        let path: PathBuf = harness.path.clone();

        let replaced: Replaced = harness.editor.replace(1, &path, "x", "y", 1).unwrap();

        assert_eq!(replaced.count, 0);
        assert!(harness.editor.buffers.is_empty());
        assert!(harness.editor.inshies.is_empty());

        remove_file(&path).unwrap();
    }

    /// Have the client type a prompt with the text in it already, and return the request it is
    /// typed on along with its cursor.
    fn prompt(harness: &mut Harness, text: &str) -> (Uuid, Uuid) {
        let request: Request = Request::builder()
            .params(RequestParams::EditPrompt(
                EditPromptRequestParams::builder()
                    .text(text.to_string())
                    .build(),
            ))
            .build();
        let uuid: Uuid = *request.uuid();
        harness.ask(CLIENT, request);
        let cursor: Uuid = *harness.editor.viewers.keys().next().unwrap();
        (uuid, cursor)
    }

    /// A prompt is shown whole, however many lines it has.
    #[test]
    fn test_a_prompt_is_shown_whole() {
        let mut harness: Harness = Harness::new();
        let text: String = (0..30).map(|line| line.to_string() + "\n").collect();

        prompt(&mut harness, &text);

        let lines: Option<usize> = harness.responses_rx.try_iter().find_map(|response| {
            match response.response().params() {
                ResponseParams::EditorView(params) => {
                    assert_eq!(params.view().path(), None);
                    Some(params.view().lines().len())
                }
                _ => None,
            }
        });
        assert_eq!(lines, Some(31));
    }

    /// Enter in normal mode sends a prompt, which is said to the client on the request it is
    /// typed on.
    #[test]
    fn test_a_prompt_is_sent() {
        let mut harness: Harness = Harness::new();
        let (request, cursor): (Uuid, Uuid) = prompt(&mut harness, "hi");

        harness.press(CLIENT, cursor, EditorKey::Escape);
        harness.press(CLIENT, cursor, EditorKey::Enter);

        let sent: Option<String> = harness.responses_rx.try_iter().find_map(|response| {
            match response.response().params() {
                ResponseParams::EditorSent(params) if *response.response().uuid() == request => {
                    Some(params.text().to_string())
                }
                _ => None,
            }
        });
        assert_eq!(sent.as_deref(), Some("hi"));
    }

    /// A prompt is nobody's but the client typing it, so it is neither listed, nor read, nor said
    /// to anyone subscribed, and it is gone along with its cursor.
    #[test]
    fn test_a_prompt_is_nobody_elses() {
        let mut harness: Harness = Harness::new();
        let (edits_tx, edits_rx) = unbounded();
        harness.editor.handle_call(EditorCall::Subscribe {
            subscription: Uuid::from_u128(3),
            paths: None,
            edits_tx,
        });
        let (request, cursor): (Uuid, Uuid) = prompt(&mut harness, "");

        harness.press(CLIENT, cursor, EditorKey::Char('x'));
        let (reply_tx, reply_rx) = unbounded();
        harness.editor.handle_call(EditorCall::List { reply_tx });

        assert!(edits_rx.try_iter().next().is_none());
        assert!(reply_rx.try_recv().unwrap().is_empty());

        harness.close(CLIENT, request);

        assert!(harness.editor.buffers.is_empty());
    }
}

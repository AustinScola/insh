/*!
The requests and responses which insh and inshd send each other.
*/
#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![allow(clippy::needless_return)]

use std::fmt::{Display, Error as FmtError, Formatter};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod editor;
mod key_notation;
mod multiplexer;

pub use editor::{
    CloseEditorRequestParams, CursorOwner, EditPromptRequestParams, EditRequestParams,
    EditorClipboardResponseParams, EditorClosedResponseParams, EditorCursor, EditorKey,
    EditorKeyRequestParams, EditorMode, EditorSentResponseParams, EditorView,
    EditorViewResponseParams, PasteEditorRequestParams, Position, ResizeEditorRequestParams,
};

pub use key_notation::KeyNotation;
pub use multiplexer::{
    AttachRequestParams, ChangeDirRequestParams, ChangedDirResponseParams, CopyPaneRequestParams,
    CopyPaneResponseParams, DetachRequestParams, DetachedResponseParams, DirRequestParams,
    DirScope, DragPaneRequestParams, KillPaneRequestParams, KillSessionRequestParams,
    KillWindowRequestParams, Layout, LayoutResponseParams, LineLayout, ListSessionsRequestParams,
    NewSessionRequestParams, NewWindowRequestParams, PaneComponent, PaneExitedResponseParams,
    PaneKind, PaneLayout, PaneRow, PaneScreen, PaneScreenResponseParams, PaneSummary,
    RenamePaneRequestParams, RenameSessionRequestParams, RenameWindowRequestParams,
    ResizeClientRequestParams, RunCommandRequestParams, RunCommandResponseParams,
    RunInPaneRequestParams, ScrollPaneRequestParams, SearchPaneRequestParams,
    SearchPaneResponseParams, SelectPaneRequestParams, SelectWindowRequestParams,
    SendKeysRequestParams, SessionSummary, SessionsResponseParams, SetDirRequestParams,
    ShowResponseParams, Split, SplitPaneRequestParams, SuggestCommandRequestParams,
    SuggestCommandResponseParams, SwapPaneRequestParams, SwapPanesRequestParams,
    SyncPanesRequestParams, Target, Toward, Window, WindowSummary, WritePaneRequestParams,
    ZoomPaneRequestParams, COMMAND_NAMES,
};

use file_info::FileInfo;
use file_type::FileType;
use path_finder::Entry;
use phrase_searcher::FileHit;

use serde::{Deserialize, Serialize};
use strum::IntoStaticStr;
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// A request.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct Request {
    /// The unique identifier of the request.
    #[builder(default = Uuid::new_v4())]
    uuid: Uuid,
    /// The request parameters.
    params: RequestParams,
}

impl Request {
    /// Return the unique identifier of the request.
    pub fn uuid(&self) -> &Uuid {
        &self.uuid
    }

    /// Return the request parameters.
    pub fn params(&self) -> &RequestParams {
        &self.params
    }
}

/// Request parameters.
///
/// The name of the kind of request, in kebab case, is what converting to a `&'static str` gives.
#[derive(Debug, Serialize, Deserialize, IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum RequestParams {
    /// Get the files in a directory.
    GetFiles(GetFilesRequestParams),
    /// Suggest a directory.
    SuggestDir(SuggestDirRequestParams),
    /// Suggest a file in a directory.
    SuggestFile(SuggestFileRequestParams),
    /// Take note that a directory was gone to.
    VisitDir(VisitDirRequestParams),
    /// Get the contents of a file.
    GetFileContents(GetFileContentsRequestParams),
    /// Find files.
    FindFiles(FindFilesRequestParams),
    /// Suggest a find pattern.
    SuggestFindPattern(SuggestFindPatternRequestParams),
    /// Create a file.
    CreateFile(CreateFileRequestParams),
    /// Replace a phrase in some of the lines of some files.
    ReplacePhrase(ReplacePhraseRequestParams),
    /// Search for a phrase.
    SearchPhrase(SearchPhraseRequestParams),
    /// Suggest a search phrase.
    SuggestSearchPhrase(SuggestSearchPhraseRequestParams),
    /// Stream the logs.
    StreamLogs(StreamLogsRequestParams),
    /// Get information about the database.
    DatabaseInfo(DatabaseInfoRequestParams),

    /// Show a session, which goes on being reported on until the client stops showing it.
    Attach(AttachRequestParams),
    /// Stop showing a session.
    Detach(DetachRequestParams),
    /// Send what was typed to a pane.
    WritePane(WritePaneRequestParams),
    /// Split a pane in two.
    SplitPane(SplitPaneRequestParams),
    /// Send what is typed to another pane.
    SelectPane(SelectPaneRequestParams),
    /// Close a pane.
    KillPane(KillPaneRequestParams),
    /// Close a window and every pane in it.
    KillWindow(KillWindowRequestParams),
    /// Close a session and every window in it.
    KillSession(KillSessionRequestParams),
    /// Run a program in a pane.
    RunInPane(RunInPaneRequestParams),
    /// Move the line on the far side of a pane.
    DragPane(DragPaneRequestParams),
    /// Make one pane fill the window, or put it back.
    ZoomPane(ZoomPaneRequestParams),
    /// Send what is typed to every pane of the window at once, or stop.
    SyncPanes(SyncPanesRequestParams),
    /// Call the session a client is showing something else.
    RenameSession(RenameSessionRequestParams),
    /// Call a window something else.
    RenameWindow(RenameWindowRequestParams),
    /// Call a pane something else.
    RenamePane(RenamePaneRequestParams),
    /// Set the default starting directory of a window or a session.
    SetDir(SetDirRequestParams),
    /// Take the browser in every pane of a window or a session to a directory.
    ChangeDir(ChangeDirRequestParams),
    /// Set the default starting directory of a window or a session and take the browser in
    /// every pane of it there, which is setting and changing it at once.
    Dir(DirRequestParams),
    /// Look back through what has scrolled off the top of a pane.
    ScrollPane(ScrollPaneRequestParams),
    /// Take the text written in a pane from one spot to another.
    CopyPane(CopyPaneRequestParams),
    /// Find where a phrase is next written in a pane.
    SearchPane(SearchPaneRequestParams),
    /// Swap a pane with the one before or after it.
    SwapPane(SwapPaneRequestParams),
    /// Swap two panes.
    SwapPanes(SwapPanesRequestParams),
    /// Type keys into a pane.
    SendKeys(SendKeysRequestParams),
    /// Make a new window.
    NewWindow(NewWindowRequestParams),
    /// Look at another window.
    SelectWindow(SelectWindowRequestParams),
    /// Make a new session.
    NewSession(NewSessionRequestParams),
    /// List the sessions there are.
    ListSessions(ListSessionsRequestParams),
    /// Take note that the terminal the client is in has changed size.
    ResizeClient(ResizeClientRequestParams),
    /// Suggest a command for the multiplexer.
    SuggestCommand(SuggestCommandRequestParams),
    /// Take note that a command was run.
    RunCommand(RunCommandRequestParams),
    /// Find out whether an AI inference engine is configured.
    AiStatus(AiStatusRequestParams),
    /// Say something in a chat and get the reply.
    Chat(ChatRequestParams),
    /// List the chats.
    ListChats(ListChatsRequestParams),
    /// Search the chats.
    SearchChats(SearchChatsRequestParams),
    /// Get the messages of a chat.
    GetChat(GetChatRequestParams),
    /// Delete a chat.
    DeleteChat(DeleteChatRequestParams),
    /// Rename a chat.
    RenameChat(RenameChatRequestParams),

    /// Edit a file, which goes on being reported on until the cursor is done with.
    Edit(EditRequestParams),
    /// Type a prompt, which goes on being reported on until the cursor is done with.
    EditPrompt(EditPromptRequestParams),
    /// Press a key for a cursor in a file being edited.
    EditorKey(EditorKeyRequestParams),
    /// Paste text for a cursor in a file being edited.
    PasteEditor(PasteEditorRequestParams),
    /// Take note of how much text is shown for a cursor.
    ResizeEditor(ResizeEditorRequestParams),
    /// Be done with a cursor which is no longer shown.
    CloseEditor(CloseEditorRequestParams),
}

/// Request parameters for getting the files in a directory.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct GetFilesRequestParams {
    /// The directory to get the files in.
    dir: PathBuf,
    /// How the files should be sorted.
    #[builder(default)]
    sort: Option<FileSortOptions>,
    /// Whether the metadata of the files should be included.
    #[builder(default)]
    metadata: bool,
}

impl GetFilesRequestParams {
    /// Return the directory to get the files in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Return how the files should be sorted.
    pub fn sort(&self) -> Option<FileSortOptions> {
        self.sort
    }

    /// Return whether the metadata of the files should be included.
    pub fn metadata(&self) -> bool {
        self.metadata
    }
}

/// Request parameters for suggesting a directory.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestDirRequestParams {
    /// The path so far.
    partial: String,
}

impl SuggestDirRequestParams {
    /// Return the path so far.
    pub fn partial(&self) -> &str {
        &self.partial
    }
}

/// Request parameters for suggesting a file in a directory.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestFileRequestParams {
    /// The directory the path is in.
    dir: PathBuf,
    /// The path so far, from the directory.
    partial: String,
}

impl SuggestFileRequestParams {
    /// Return the directory the path is in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Return the path so far, from the directory.
    pub fn partial(&self) -> &str {
        &self.partial
    }
}

/// Request parameters for taking note that a directory was gone to.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct VisitDirRequestParams {
    /// The directory which was gone to.
    dir: PathBuf,
}

impl VisitDirRequestParams {
    /// Return the directory which was gone to.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// How files should be sorted.
#[derive(Debug, Clone, Copy, TypedBuilder, Serialize, Deserialize)]
pub struct FileSortOptions {
    /// Whether the case of filenames should be ignored.
    #[builder(default)]
    case_insensitive: bool,
    /// How hidden files should be sorted.
    #[builder(default)]
    hidden: HiddenFileSort,
}

impl FileSortOptions {
    /// Return whether the case of filenames should be ignored.
    pub fn case_insensitive(&self) -> bool {
        self.case_insensitive
    }

    /// Return how hidden files should be sorted.
    pub fn hidden(&self) -> HiddenFileSort {
        self.hidden
    }
}

/// How hidden files should be sorted.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub enum HiddenFileSort {
    /// Hidden files should be sorted before all of the other files.
    First,
    /// Hidden files should be sorted after all of the other files.
    #[default]
    Last,
    /// Hidden files should be sorted as if they were not hidden.
    Mixed,
}

/// Request parameters for getting the contents of a file.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct GetFileContentsRequestParams {
    /// The path of the file to get the contents of.
    path: PathBuf,
}

impl GetFileContentsRequestParams {
    /// Return the path of the file to get the contents of.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Request parameters for finding files.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct FindFilesRequestParams {
    /// The directory to look in.
    dir: PathBuf,
    /// The pattern to match file names against.
    pattern: String,
}

impl FindFilesRequestParams {
    /// Return the directory to look in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Return the pattern to match file names against.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }
}

/// Request parameters for suggesting a find pattern.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestFindPatternRequestParams {
    /// The pattern so far.
    partial: String,
}

impl SuggestFindPatternRequestParams {
    /// Return the pattern so far.
    pub fn partial(&self) -> &str {
        &self.partial
    }
}

/// Request parameters for creating a file.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct CreateFileRequestParams {
    /// The path of the file to create.
    path: PathBuf,
    /// The type of file to create.
    file_type: FileType,
}

impl CreateFileRequestParams {
    /// Return the path of the file to create.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Return the type of file to create.
    pub fn file_type(&self) -> FileType {
        self.file_type
    }
}

/// Request parameters for searching for a phrase.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SearchPhraseRequestParams {
    /// The directory to search in.
    dir: PathBuf,
    /// The phrase to search for.
    phrase: String,
    /// The pattern the names of the files to search must match, which is every file when there is
    /// none.
    #[builder(default)]
    files: Option<String>,
}

impl SearchPhraseRequestParams {
    /// Return the pattern the names of the files to search must match.
    pub fn files(&self) -> Option<&str> {
        self.files.as_deref()
    }

    /// Return the directory to search in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Return the phrase to search for.
    pub fn phrase(&self) -> &str {
        &self.phrase
    }
}

/// A line of a file to replace a phrase in.
#[derive(Debug, Clone, PartialEq, Eq, TypedBuilder, Serialize, Deserialize)]
pub struct ReplacedLine {
    /// The file the line is in.
    path: PathBuf,
    /// Which line of the file it is, counted from one.
    line_number: usize,
    /// What the line was when the phrase was found in it, which it has to be still for anything
    /// to be replaced in it.
    line: String,
}

impl ReplacedLine {
    /// Return the file the line is in.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Return which line of the file it is, counted from one.
    pub fn line_number(&self) -> usize {
        self.line_number
    }

    /// Return what the line was when the phrase was found in it.
    pub fn line(&self) -> &str {
        &self.line
    }
}

/// Request parameters for replacing a phrase in some of the lines of some files.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ReplacePhraseRequestParams {
    /// The phrase to replace.
    phrase: String,
    /// What to replace it with.
    replacement: String,
    /// The lines to replace it in, every place it is in each of them.
    lines: Vec<ReplacedLine>,
}

impl ReplacePhraseRequestParams {
    /// Return the phrase to replace.
    pub fn phrase(&self) -> &str {
        &self.phrase
    }

    /// Return what to replace it with.
    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    /// Return the lines to replace it in.
    pub fn lines(&self) -> &[ReplacedLine] {
        &self.lines
    }
}

/// Response parameters for how replacing a phrase went.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ReplacePhraseResponseParams {
    /// How many of the lines it was replaced in.
    replaced: usize,
    /// Why it could not be replaced in the rest of them.
    failures: Vec<String>,
}

impl ReplacePhraseResponseParams {
    /// Return how many of the lines it was replaced in.
    pub fn replaced(&self) -> usize {
        self.replaced
    }

    /// Return why it could not be replaced in the rest of them.
    pub fn failures(&self) -> &[String] {
        &self.failures
    }
}

/// Request parameters for suggesting a search phrase.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestSearchPhraseRequestParams {
    /// The phrase so far.
    partial: String,
}

impl SuggestSearchPhraseRequestParams {
    /// Return the phrase so far.
    pub fn partial(&self) -> &str {
        &self.partial
    }
}

/// Request parameters for streaming logs.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct StreamLogsRequestParams {}

/// A chat.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct Chat {
    /// Which chat it is.
    id: i64,
    /// What the chat is called.
    #[builder(setter(into))]
    title: String,
    /// The directory the chat was started in.
    #[builder(setter(into))]
    dir: PathBuf,
}

impl Chat {
    /// Return which chat it is.
    pub fn id(&self) -> i64 {
        self.id
    }

    /// Return what the chat is called.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Return the directory the chat was started in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// Who sent a message.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum ChatRole {
    /// The person using insh.
    User,
    /// The inference engine.
    Assistant,
}

/// A message of a chat.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Who sent the message.
    role: ChatRole,
    /// What the message says.
    #[builder(setter(into))]
    content: String,
}

impl ChatMessage {
    /// Return who sent the message.
    pub fn role(&self) -> ChatRole {
        self.role
    }

    /// Return what the message says.
    pub fn content(&self) -> &str {
        &self.content
    }
}

/// A message which a search found, along with the chat it is in.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ChatHit {
    /// The chat the message is in.
    chat: Chat,
    /// What the message says.
    #[builder(setter(into))]
    content: String,
}

impl ChatHit {
    /// Return the chat the message is in.
    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    /// Return what the message says.
    pub fn content(&self) -> &str {
        &self.content
    }
}

/// How to search the chats.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum ChatSearchMode {
    /// By the words which were used.
    Keyword,
    /// By what was meant.
    Semantic,
    /// By both.
    #[default]
    Both,
}

/// How many tokens a chat has come to, what they cost, and how long it has spent replying.
#[derive(Debug, Clone, Default, PartialEq, TypedBuilder, Serialize, Deserialize)]
pub struct ChatUsage {
    /// How many tokens the conversation is now, which is what was sent with the last request and
    /// what came back from it.
    #[builder(default)]
    context_tokens: usize,
    /// How many tokens of what was sent were read without the cache.
    #[builder(default)]
    input_tokens: usize,
    /// How many tokens of what was sent were written to the cache.
    #[builder(default)]
    cache_write_tokens: usize,
    /// How many tokens of what was sent were read from the cache.
    #[builder(default)]
    cache_read_tokens: usize,
    /// How many tokens were written, thinking included.
    #[builder(default)]
    output_tokens: usize,
    /// How many of the tokens written were thinking.
    #[builder(default)]
    thinking_tokens: usize,
    /// How many dollars the tokens cost, when the price of the model is known.
    #[builder(default)]
    cost: Option<f64>,
    /// How long the chat has spent replying.
    #[builder(default)]
    duration: Duration,
}

impl ChatUsage {
    /// Return how many tokens the conversation is now.
    pub fn context_tokens(&self) -> usize {
        self.context_tokens
    }

    /// Return how many tokens of what was sent were read without the cache.
    pub fn input_tokens(&self) -> usize {
        self.input_tokens
    }

    /// Return how many tokens of what was sent were written to the cache.
    pub fn cache_write_tokens(&self) -> usize {
        self.cache_write_tokens
    }

    /// Return how many tokens of what was sent were read from the cache.
    pub fn cache_read_tokens(&self) -> usize {
        self.cache_read_tokens
    }

    /// Return how many tokens were written, thinking included.
    pub fn output_tokens(&self) -> usize {
        self.output_tokens
    }

    /// Return how many of the tokens written were thinking.
    pub fn thinking_tokens(&self) -> usize {
        self.thinking_tokens
    }

    /// Return how many dollars the tokens cost, when the price of the model is known.
    pub fn cost(&self) -> Option<f64> {
        self.cost
    }

    /// Return how long the chat has spent replying.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Return how long the chat has spent replying, written out.
    pub fn time(&self) -> String {
        let seconds: f64 = self.duration.as_secs_f64();
        let whole: u64 = seconds as u64;

        match whole {
            0..60 => format!("{:.1}s", seconds),
            60..3600 => format!("{}m {}s", whole / 60, whole % 60),
            _ => format!("{}h {}m", whole / 3600, whole % 3600 / 60),
        }
    }
}

/// Request parameters for finding out whether an AI inference engine is configured.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct AiStatusRequestParams {}

/// Request parameters for saying something in a chat.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ChatRequestParams {
    /// Which chat to say it in, or nothing to start one.
    #[builder(default)]
    chat_id: Option<i64>,
    /// The directory the chat is about.
    dir: PathBuf,
    /// What to say.
    #[builder(setter(into))]
    message: String,
    /// The pane the chat is in.
    #[builder(default)]
    pane: Option<Uuid>,
}

impl ChatRequestParams {
    /// Return which chat to say it in, or nothing to start one.
    pub fn chat_id(&self) -> Option<i64> {
        self.chat_id
    }

    /// Return the directory the chat is about.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Return what to say.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Return the pane the chat is in.
    pub fn pane(&self) -> Option<&Uuid> {
        self.pane.as_ref()
    }
}

/// Request parameters for listing the chats.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ListChatsRequestParams {
    /// The most chats to list.
    limit: usize,
}

impl ListChatsRequestParams {
    /// Return the most chats to list.
    pub fn limit(&self) -> usize {
        self.limit
    }
}

/// Request parameters for searching the chats.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SearchChatsRequestParams {
    /// What to search for.
    #[builder(setter(into))]
    text: String,
    /// How to search.
    #[builder(default)]
    mode: ChatSearchMode,
    /// The most chats to return.
    limit: usize,
}

impl SearchChatsRequestParams {
    /// Return what to search for.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Return how to search.
    pub fn mode(&self) -> ChatSearchMode {
        self.mode
    }

    /// Return the most chats to return.
    pub fn limit(&self) -> usize {
        self.limit
    }
}

/// Request parameters for getting the messages of a chat.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct GetChatRequestParams {
    /// Which chat to get the messages of.
    chat_id: i64,
}

impl GetChatRequestParams {
    /// Return which chat to get the messages of.
    pub fn chat_id(&self) -> i64 {
        self.chat_id
    }
}

/// Request parameters for deleting a chat.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct DeleteChatRequestParams {
    /// Which chat to delete.
    chat_id: i64,
}

impl DeleteChatRequestParams {
    /// Return which chat to delete.
    pub fn chat_id(&self) -> i64 {
        self.chat_id
    }
}

/// Request parameters for renaming a chat.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct RenameChatRequestParams {
    /// Which chat to rename.
    chat_id: i64,
    /// What to call it.
    title: String,
}

impl RenameChatRequestParams {
    /// Return which chat to rename.
    pub fn chat_id(&self) -> i64 {
        self.chat_id
    }

    /// Return what to call it.
    pub fn title(&self) -> &str {
        &self.title
    }
}

/// Request parameters for getting information about the database.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct DatabaseInfoRequestParams {}

/// A response.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct Response {
    /// The unique identifier of the request.
    uuid: Uuid,
    /// Whether this is the last response.
    #[builder(default)]
    last: bool,
    /// The response parameters.
    params: ResponseParams,
}

impl Response {
    /// Return the unique identifier of the request.
    pub fn uuid(&self) -> &Uuid {
        &self.uuid
    }

    /// Return whether this is the last response.
    pub fn last(&self) -> bool {
        self.last
    }

    /// Return the response parameters.
    pub fn params(&self) -> &ResponseParams {
        &self.params
    }
}

/// Response parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ResponseParams {
    /// The files in a directory.
    GetFiles(GetFilesResponseParams),
    /// A suggested directory.
    SuggestDir(SuggestDirResponseParams),
    /// A suggested file.
    SuggestFile(SuggestFileResponseParams),
    /// A directory was taken note of.
    VisitDir(VisitDirResponseParams),
    /// The contents of a file.
    GetFileContents(GetFileContentsResponseParams),
    /// The files found.
    FindFiles(FindFilesResponseParams),
    /// A suggested find pattern.
    SuggestFindPattern(SuggestFindPatternResponseParams),
    /// Whether the file was created.
    CreateFile(CreateFileResponseParams),
    /// How replacing a phrase went.
    ReplacePhrase(ReplacePhraseResponseParams),
    /// The hits found.
    SearchPhrase(SearchPhraseResponseParams),
    /// A suggested search phrase.
    SuggestSearchPhrase(SuggestSearchPhraseResponseParams),
    /// Some log records.
    StreamLogs(StreamLogsResponseParams),
    /// Information about the database.
    DatabaseInfo(DatabaseInfoResponseParams),

    /// Where the panes and windows of the session a client is showing are.
    Layout(LayoutResponseParams),
    /// Part of the screen of a pane has been written on.
    PaneScreen(PaneScreenResponseParams),
    /// The program of a pane has finished.
    PaneExited(PaneExitedResponseParams),
    /// The client is no longer showing a session.
    Detached(DetachedResponseParams),
    /// The browser in some of the panes of the session was taken to another directory.
    ChangedDir(ChangedDirResponseParams),
    /// A pane is to show one of insh's own components.
    Show(ShowResponseParams),
    /// The sessions there are.
    Sessions(SessionsResponseParams),
    /// The text taken from a pane.
    CopyPane(CopyPaneResponseParams),
    /// Where a phrase was found in a pane.
    SearchPane(SearchPaneResponseParams),
    /// A suggested command for the multiplexer.
    SuggestCommand(SuggestCommandResponseParams),
    /// A command was taken note of.
    RunCommand(RunCommandResponseParams),
    /// Whether an AI inference engine is configured.
    AiStatus(AiStatusResponseParams),
    /// A piece of a reply.
    Chat(ChatResponseParams),
    /// The chats.
    ListChats(ListChatsResponseParams),
    /// The chats which were found.
    SearchChats(SearchChatsResponseParams),
    /// The messages of a chat.
    GetChat(GetChatResponseParams),
    /// Whether the chat was deleted.
    DeleteChat(DeleteChatResponseParams),
    /// Whether the chat was renamed.
    RenameChat(RenameChatResponseParams),

    /// What of a file being edited is shown.
    EditorView(EditorViewResponseParams),
    /// Text from a file being edited to put on the clipboard.
    EditorClipboard(EditorClipboardResponseParams),
    /// A prompt was sent.
    EditorSent(EditorSentResponseParams),
    /// A cursor in a file being edited is done with.
    EditorClosed(EditorClosedResponseParams),
}

/// Response parameters and whether they are the last.
#[derive(Debug, TypedBuilder)]
pub struct ResponseParamsAndLast {
    /// The response parameters.
    pub response_params: ResponseParams,
    /// Whether this is the last response.
    pub last: bool,
}

/// Response parameters for getting the files in a directory.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct GetFilesResponseParams {
    /// The result.
    result: GetFilesResult,
}

impl GetFilesResponseParams {
    /// Return the result.
    pub fn result(&self) -> &GetFilesResult {
        &self.result
    }
}

/// A get files result.
pub type GetFilesResult = Result<Vec<FileInfo>, GetFilesError>;

/// A get files error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GetFilesError {
    /// The directory does not exist.
    DirDoesNotExist,
    /// Permission was denied.
    PermissionDenied,
    /// Something else went wrong.
    OtherErrorReading(String),
}

impl Display for GetFilesError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        match self {
            Self::DirDoesNotExist => write!(formatter, "The directory does not exist."),
            Self::PermissionDenied => write!(formatter, "Permission denied."),
            Self::OtherErrorReading(string) => write!(formatter, "{}", string),
        }
    }
}

/// Response parameters for suggesting a directory.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestDirResponseParams {
    /// The suggested path.
    suggestion: Option<String>,
}

impl SuggestDirResponseParams {
    /// Return the suggested path.
    pub fn suggestion(&self) -> &Option<String> {
        &self.suggestion
    }
}

/// Response parameters for suggesting a file in a directory.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestFileResponseParams {
    /// The suggested path, from the directory.
    suggestion: Option<String>,
}

impl SuggestFileResponseParams {
    /// Return the suggested path, from the directory.
    pub fn suggestion(&self) -> &Option<String> {
        &self.suggestion
    }
}

/// Response parameters for taking note that a directory was gone to. There is nothing to say about
/// it, but a response is what says that the request was handled.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct VisitDirResponseParams {}

/// Response parameters for getting the contents of a file.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct GetFileContentsResponseParams {
    /// The contents of the file, or why they could not be read.
    result: GetFileContentsResult,
}

impl GetFileContentsResponseParams {
    /// Return the contents of the file, or why they could not be read.
    pub fn result(&self) -> &GetFileContentsResult {
        &self.result
    }
}

/// The contents of a file, or why they could not be read.
pub type GetFileContentsResult = Result<String, GetFileContentsError>;

/// Why the contents of a file could not be read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GetFileContentsError {
    /// The file does not exist.
    DoesNotExist,
    /// The file could not be read because permission was denied.
    PermissionDenied,
    /// The file is a directory.
    IsADir,
    /// The file is larger than the most which will be read.
    TooBig {
        /// The size of the file in bytes.
        size: u64,
        /// The size in bytes of the largest file which will be read.
        max: u64,
    },
    /// The contents of the file are not valid UTF-8.
    NotUtf8,
    /// The file could not be read for some other reason.
    OtherErrorReading(String),
}

impl Display for GetFileContentsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        match self {
            Self::DoesNotExist => write!(formatter, "the file does not exist"),
            Self::PermissionDenied => write!(formatter, "permission denied"),
            Self::IsADir => write!(formatter, "the file is a directory"),
            Self::TooBig { size, max } => write!(
                formatter,
                "the file is {} bytes which is larger than the maximum of {} bytes",
                size, max
            ),
            Self::NotUtf8 => write!(formatter, "the file is not valid UTF-8"),
            Self::OtherErrorReading(string) => write!(formatter, "{}", string),
        }
    }
}

/// Response parameters for finding files.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct FindFilesResponseParams {
    /// The files found.
    entries: Vec<Entry>,
    /// The number of files which have been searched so far.
    searched: usize,
    /// The duration of the search so far.
    duration: Duration,
}

impl FindFilesResponseParams {
    /// Return the files found.
    pub fn entries(&self) -> &Vec<Entry> {
        &self.entries
    }

    /// Return whether no files were found.
    pub fn is_empty(&self) -> bool {
        return self.entries.is_empty();
    }

    /// Return the number of files which have been searched so far.
    pub fn searched(&self) -> usize {
        self.searched
    }

    /// Return the duration of the search so far.
    pub fn duration(&self) -> Duration {
        self.duration
    }
}

/// Response parameters for suggesting a find pattern.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestFindPatternResponseParams {
    /// The suggested pattern.
    suggestion: Option<String>,
}

impl SuggestFindPatternResponseParams {
    /// Return the suggested pattern.
    pub fn suggestion(&self) -> &Option<String> {
        &self.suggestion
    }
}

/// A file creation result.
pub type CreateFileResult = Result<(), CreateFileError>;

/// Response parameters for creating a file.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct CreateFileResponseParams {
    /// The result.
    result: CreateFileResult,
}

impl CreateFileResponseParams {
    /// Return the result.
    pub fn result(&self) -> &CreateFileResult {
        &self.result
    }
}

/// A file creation error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CreateFileError {
    /// The file already exists.
    AlreadyExists(PathBuf),
    /// Files of that type cannot be created.
    UnsupportedFileType(FileType),
    /// Something else went wrong.
    Other(String),
}

impl Display for CreateFileError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        match self {
            Self::AlreadyExists(filepath) => write!(
                formatter,
                "The file {} already exists.",
                filepath.file_name().unwrap().to_string_lossy()
            ),
            Self::UnsupportedFileType(file_type) => write!(
                formatter,
                "Create a file of the type {:?} is not supported",
                file_type
            ),

            Self::Other(string) => write!(formatter, "{}", string),
        }
    }
}

/// Response parameters for searching for a phrase.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SearchPhraseResponseParams {
    /// The hits found.
    hits: Vec<FileHit>,
    /// The number of files which have been searched so far.
    searched: usize,
    /// The duration of the search so far.
    duration: Duration,
}

impl SearchPhraseResponseParams {
    /// Return the hits found.
    pub fn hits(&self) -> &Vec<FileHit> {
        &self.hits
    }

    /// Return whether no hits were found.
    pub fn is_empty(&self) -> bool {
        return self.hits.is_empty();
    }

    /// Return the number of files which have been searched so far.
    pub fn searched(&self) -> usize {
        self.searched
    }

    /// Return the duration of the search so far.
    pub fn duration(&self) -> Duration {
        self.duration
    }
}

/// Response parameters for suggesting a search phrase.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestSearchPhraseResponseParams {
    /// The suggested phrase.
    suggestion: Option<String>,
}

impl SuggestSearchPhraseResponseParams {
    /// Return the suggested phrase.
    pub fn suggestion(&self) -> &Option<String> {
        &self.suggestion
    }
}

/// Response parameters for streaming logs.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct StreamLogsResponseParams {
    /// The log records.
    records: Vec<LogRecord>,
}

impl StreamLogsResponseParams {
    /// Return the log records.
    pub fn records(&self) -> &Vec<LogRecord> {
        &self.records
    }
}

/// Response parameters for getting information about the database.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct DatabaseInfoResponseParams {
    /// The version of the database server which is running.
    version: String,
}

impl DatabaseInfoResponseParams {
    /// Return the version of the database server which is running.
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// A log record.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct LogRecord {
    /// When the record was emitted.
    timestamp: String,
    /// The severity of the record.
    level: LogLevel,
    /// The module which emitted the record.
    module: String,
    /// The thread which emitted the record.
    thread: String,
    /// The message of the record.
    message: String,
}

impl LogRecord {
    /// Return when the record was emitted.
    pub fn timestamp(&self) -> &str {
        &self.timestamp
    }

    /// Return the severity of the record.
    pub fn level(&self) -> LogLevel {
        self.level
    }

    /// Return the module which emitted the record.
    pub fn module(&self) -> &str {
        &self.module
    }

    /// Return the thread which emitted the record.
    pub fn thread(&self) -> &str {
        &self.thread
    }

    /// Return the message of the record.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Display for LogRecord {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        write!(
            formatter,
            "{} {} [{}] [{}] {}",
            self.timestamp, self.level, self.module, self.thread, self.message
        )
    }
}

/// The severity of a log record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    /// A very serious error.
    Error,
    /// A hazardous situation.
    Warn,
    /// Useful information.
    Info,
    /// Information which is useful for debugging.
    Debug,
    /// Very low priority information.
    Trace,
}

impl Display for LogLevel {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        let string: &str = match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        };
        write!(formatter, "{}", string)
    }
}

/// Response parameters for whether an AI inference engine is configured.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct AiStatusResponseParams {
    /// Whether an AI inference engine is configured.
    configured: bool,
}

impl AiStatusResponseParams {
    /// Return whether an AI inference engine is configured.
    pub fn configured(&self) -> bool {
        self.configured
    }
}

/// Response parameters for a piece of a reply.
///
/// A reply arrives over many of these. Each carries the text which came since the one before it
/// rather than the reply so far, so the pieces are appended as they arrive.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ChatResponseParams {
    /// Which chat the reply is in, once there is one.
    ///
    /// This is how the chat which a request started learns which one it is. It is nothing when
    /// the chat could not be started at all, so that a failure is not taken for a chat.
    #[builder(default)]
    chat_id: Option<i64>,
    /// The text which came since the last piece.
    #[builder(default, setter(into))]
    delta: String,
    /// How many tokens the whole chat has come to so far, this reply included, along with what
    /// they cost and how long the chat has spent replying.
    ///
    /// It is nothing when there is no chat to say it of, or when reading it failed.
    #[builder(default)]
    usage: Option<ChatUsage>,
    /// Whether the inference engine is thinking rather than answering.
    #[builder(default)]
    thinking: bool,
    /// What the inference engine is doing other than thinking or answering, like searching the
    /// web.
    #[builder(default)]
    activity: Option<String>,
    /// How long the reply has been coming.
    #[builder(default)]
    duration: Duration,
    /// What went wrong, if anything did.
    #[builder(default)]
    error: Option<String>,
}

impl ChatResponseParams {
    /// Return which chat the reply is in, once there is one.
    pub fn chat_id(&self) -> Option<i64> {
        self.chat_id
    }

    /// Return the text which came since the last piece.
    pub fn delta(&self) -> &str {
        &self.delta
    }

    /// Return how many tokens the whole chat has come to so far, this reply included.
    pub fn usage(&self) -> Option<&ChatUsage> {
        self.usage.as_ref()
    }

    /// Return whether the inference engine is thinking rather than answering.
    pub fn thinking(&self) -> bool {
        self.thinking
    }

    /// Return what the inference engine is doing other than thinking or answering.
    pub fn activity(&self) -> Option<&String> {
        self.activity.as_ref()
    }

    /// Return how long the reply has been coming.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Return what went wrong, if anything did.
    pub fn error(&self) -> Option<&String> {
        self.error.as_ref()
    }
}

/// Response parameters for the chats.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ListChatsResponseParams {
    /// The chats, the ones used most recently first.
    chats: Vec<Chat>,
}

impl ListChatsResponseParams {
    /// Return the chats.
    pub fn chats(&self) -> &Vec<Chat> {
        &self.chats
    }
}

/// Response parameters for the chats which were found.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SearchChatsResponseParams {
    /// The chats which were found by the words which were used.
    #[builder(default)]
    chats: Vec<Chat>,
    /// The messages which were found by what they meant.
    #[builder(default)]
    hits: Vec<ChatHit>,
}

impl SearchChatsResponseParams {
    /// Return the chats which were found by the words which were used.
    pub fn chats(&self) -> &Vec<Chat> {
        &self.chats
    }

    /// Return the messages which were found by what they meant.
    pub fn hits(&self) -> &Vec<ChatHit> {
        &self.hits
    }
}

/// Response parameters for the messages of a chat.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct GetChatResponseParams {
    /// The messages, the oldest first.
    messages: Vec<ChatMessage>,
    /// How many tokens the chat has come to, what they cost, and how long it has spent replying.
    #[builder(default)]
    usage: Option<ChatUsage>,
    /// What went wrong reading the chat, if anything did.
    ///
    /// A chat which could not be read has no messages, which is the same as one which has nothing
    /// said in it, so this is what tells the two apart.
    #[builder(default)]
    error: Option<String>,
}

impl GetChatResponseParams {
    /// Return the messages.
    pub fn messages(&self) -> &Vec<ChatMessage> {
        &self.messages
    }

    /// Return how many tokens the chat has come to, what they cost, and how long it has spent
    /// replying.
    pub fn usage(&self) -> Option<&ChatUsage> {
        self.usage.as_ref()
    }

    /// Return what went wrong reading the chat, if anything did.
    pub fn error(&self) -> Option<&String> {
        self.error.as_ref()
    }
}

/// Response parameters for whether a chat was deleted.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct DeleteChatResponseParams {
    /// Which chat it was asked to delete.
    chat_id: i64,
    /// Whether the chat was deleted.
    deleted: bool,
}

impl DeleteChatResponseParams {
    /// Return which chat it was asked to delete.
    pub fn chat_id(&self) -> i64 {
        self.chat_id
    }

    /// Return whether the chat was deleted.
    pub fn deleted(&self) -> bool {
        self.deleted
    }
}

/// Response parameters for whether a chat was renamed.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct RenameChatResponseParams {
    /// Which chat it was asked to rename.
    chat_id: i64,
    /// What it was asked to call it.
    title: String,
    /// Whether the chat was renamed.
    renamed: bool,
}

impl RenameChatResponseParams {
    /// Return which chat it was asked to rename.
    pub fn chat_id(&self) -> i64 {
        self.chat_id
    }

    /// Return what it was asked to call it.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Return whether the chat was renamed.
    pub fn renamed(&self) -> bool {
        self.renamed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use test_case::test_case;

    #[test_case(Duration::from_millis(1234), "1.2s"; "seconds")]
    #[test_case(Duration::from_secs(63), "1m 3s"; "minutes")]
    #[test_case(Duration::from_secs(3720), "1h 2m"; "hours")]
    fn test_chat_usage_time(duration: Duration, expected: &str) {
        let usage: ChatUsage = ChatUsage::builder().duration(duration).build();

        assert_eq!(usage.time(), expected);
    }
}

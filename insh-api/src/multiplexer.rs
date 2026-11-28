/*!
The requests and responses which carry the panes, windows and sessions a client is showing.

A client does not own any of this. The daemon runs the programs, keeps the screens they write on
and works out where every pane goes; a client says what was typed and draws what it is sent. That
is what lets a client go away and come back to find its programs still running, and what lets more
than one of them show the one session at once.
*/
use std::path::PathBuf;

use crate::editor::Position;

use rend::{Location, Size};
use terminal_emulator::{Line, Modes};

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Which way a pane is split in two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Split {
    /// The new pane goes alongside it, so the two of them are side by side.
    Beside,
    /// The new pane goes under it, so one of them is above the other.
    Below,
}

/// What a default starting directory is set for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DirScope {
    /// The window being looked at.
    Window,
    /// The session a client is showing.
    Session,
}

/// Which way along the screen to go from one pane to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    /// To the pane on the left.
    Left,
    /// To the pane below.
    Down,
    /// To the pane above.
    Up,
    /// To the pane on the right.
    Right,
}

/// Which session, window or pane a request is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// The one being looked at.
    Current,
    /// The one with the given id, in whichever session it is in.
    Id(Uuid),
    /// The one with the given name, out of the ones in the session or window being looked at.
    Named(String),
}

/// What a pane holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaneKind {
    /// One of insh's own components, which the client draws for itself.
    ///
    /// The daemon keeps one of these only so that it has somewhere to be in the window. There is
    /// no program running in it and no screen to send, because there is nothing in it which the
    /// daemon knows anything about.
    Component,
    /// A program running on a pseudoterminal, whose screen the daemon keeps.
    Program,
}

/// Which of insh's own components a pane shows, and what it shows of it.
///
/// These are the same as the commands insh is started with, which is what they are typed as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaneComponent {
    /// Browsing a directory.
    Browse,
    /// Finding files by name, starting with a phrase.
    Find {
        /// The phrase.
        phrase: Option<String>,
    },
    /// Searching the contents of files, starting with a phrase.
    Search {
        /// The phrase.
        phrase: Option<String>,
    },
    /// Editing a file, starting at a position.
    Edit {
        /// The file.
        path: PathBuf,
        /// The position.
        at: Option<Position>,
    },
    /// Chatting with Inshie, starting by saying something.
    Chat {
        /// What to say.
        prompt: Option<String>,
    },
}

/// Where a pane is in the window it is in, and how big it is.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct PaneLayout {
    /// Which pane it is.
    pane: Uuid,
    /// Where its top left corner is in the window.
    at: Location,
    /// How big it is.
    size: Size,
    /// What it holds.
    #[builder(default = PaneKind::Component)]
    kind: PaneKind,
    /// The directory the program it holds, or held last, was started in, or the one it was
    /// changed to since, which is nothing at all when none was said.
    #[builder(default)]
    dir: Option<PathBuf>,
    /// What it is called.
    #[builder(default, setter(into))]
    name: String,
    /// The component it was made to show, which is the browser when it is nothing.
    #[builder(default)]
    component: Option<PaneComponent>,
}

impl PaneLayout {
    /// Return which pane it is.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return where its top left corner is in the window.
    pub fn at(&self) -> Location {
        return self.at;
    }

    /// Return how big it is.
    pub fn size(&self) -> Size {
        return self.size;
    }

    /// Return what it holds.
    pub fn kind(&self) -> PaneKind {
        return self.kind;
    }

    /// Return the directory the program it holds, or held last, was started in, or the one it
    /// was changed to since.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return the component it was made to show.
    pub fn component(&self) -> Option<&PaneComponent> {
        return self.component.as_ref();
    }
}

/// One of the lines between two parts of the arrangement of a window.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct LineLayout {
    /// Which way the parts it is between are split, where beside is a line down the window and
    /// below is one across it.
    split: Split,
    /// Which column a line down the window is in, or which row a line across it is in.
    at: usize,
    /// The first row a line down the window is drawn in, or the first column of one across it.
    from: usize,
    /// The row or column after the last one it is drawn in.
    to: usize,
    /// The panes whose far side, when it is dragged, is this line.
    panes: Vec<Uuid>,
}

impl LineLayout {
    /// Return which way the parts it is between are split.
    pub fn split(&self) -> Split {
        return self.split;
    }

    /// Return which column or row it is in.
    pub fn at(&self) -> usize {
        return self.at;
    }

    /// Return the first row or column it is drawn in.
    pub fn from(&self) -> usize {
        return self.from;
    }

    /// Return the row or column after the last one it is drawn in.
    pub fn to(&self) -> usize {
        return self.to;
    }

    /// Return the panes whose far side, when it is dragged, is this line.
    pub fn panes(&self) -> &[Uuid] {
        return &self.panes;
    }
}

/// One of the windows of a session.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct Window {
    /// Which window it is.
    window: Uuid,
    /// What it is called.
    #[builder(setter(into))]
    name: String,
}

impl Window {
    /// Return which window it is.
    pub fn window(&self) -> &Uuid {
        return &self.window;
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }
}

/// Everything a client needs in order to know what to draw where.
///
/// Only the panes of the window which is being looked at are here, since those are the only ones
/// which are drawn. The rest of the windows are only named, which is all the footer shows of them.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct Layout {
    /// Which session it is.
    session: Uuid,
    /// What the session is called.
    #[builder(setter(into))]
    name: String,
    /// The windows of it, in the order they are shown in.
    windows: Vec<Window>,
    /// Which window is being looked at.
    window: Uuid,
    /// Where each pane of that window is.
    panes: Vec<PaneLayout>,
    /// Where the lines between the panes of that window are, which is none at all while one of
    /// them fills it.
    #[builder(default)]
    lines: Vec<LineLayout>,
    /// Which pane what is typed goes to.
    pane: Uuid,
    /// Whether one pane has been made to fill the window.
    #[builder(default)]
    zoomed: bool,
    /// Whether what is typed goes to every pane of the window at once.
    #[builder(default)]
    synchronized: bool,
    /// The directory a new pane of that window starts in, when one has been set.
    #[builder(default)]
    dir: Option<PathBuf>,
}

impl Layout {
    /// Return which session it is.
    pub fn session(&self) -> &Uuid {
        return &self.session;
    }

    /// Return what the session is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return the windows of it, in the order they are shown in.
    pub fn windows(&self) -> &[Window] {
        return &self.windows;
    }

    /// Return which window is being looked at.
    pub fn window(&self) -> &Uuid {
        return &self.window;
    }

    /// Return where each pane of that window is.
    pub fn panes(&self) -> &[PaneLayout] {
        return &self.panes;
    }

    /// Return where the lines between the panes of that window are.
    pub fn lines(&self) -> &[LineLayout] {
        return &self.lines;
    }

    /// Return which pane what is typed goes to.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return whether one pane has been made to fill the window.
    pub fn zoomed(&self) -> bool {
        return self.zoomed;
    }

    /// Return whether what is typed goes to every pane of the window at once.
    pub fn synchronized(&self) -> bool {
        return self.synchronized;
    }

    /// Return the directory a new pane of that window starts in, when one has been set.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }

    /// Return the pane which is the given way from the one what is typed goes to.
    ///
    /// Of the panes which are wholly that way, the nearest is taken, and of those the one
    /// which lines up with this pane the most. Lining up matters more than being near, since
    /// a pane which is alongside is the one meant even when a nearer one only clips a corner.
    pub fn pane_toward(&self, toward: Toward) -> Option<Uuid> {
        let from: &PaneLayout = self.panes.iter().find(|pane| *pane.pane() == self.pane)?;

        let (at, size) = (from.at(), from.size());
        let (near, far): (usize, usize) = match toward {
            Toward::Left | Toward::Right => (at.row, at.row + size.rows),
            Toward::Up | Toward::Down => (at.column, at.column + size.columns),
        };

        self.panes
            .iter()
            .filter(|pane| *pane.pane() != self.pane)
            .filter_map(|pane| {
                let (corner, other) = (pane.at(), pane.size());

                let gap: usize = match toward {
                    Toward::Left => at.column.checked_sub(corner.column + other.columns)?,
                    Toward::Right => corner.column.checked_sub(at.column + size.columns)?,
                    Toward::Up => at.row.checked_sub(corner.row + other.rows)?,
                    Toward::Down => corner.row.checked_sub(at.row + size.rows)?,
                };

                let (start, end): (usize, usize) = match toward {
                    Toward::Left | Toward::Right => (corner.row, corner.row + other.rows),
                    Toward::Up | Toward::Down => (corner.column, corner.column + other.columns),
                };
                let overlap: usize = end.min(far).saturating_sub(start.max(near));

                Some((pane, gap, overlap))
            })
            .max_by_key(|(_, gap, overlap)| (*overlap, usize::MAX - *gap))
            .map(|(pane, _, _)| *pane.pane())
    }
}

/// One row of the screen of a pane.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct PaneRow {
    /// Which row of the pane it is.
    row: usize,
    /// What is written in it.
    line: Line,
}

impl PaneRow {
    /// Return which row of the pane it is.
    pub fn row(&self) -> usize {
        return self.row;
    }

    /// Return what is written in it.
    pub fn line(&self) -> &Line {
        return &self.line;
    }
}

/// What has changed about the screen of a pane.
///
/// Only the rows which have been written on are here, so that a program writing one character does
/// not have its whole screen sent again.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct PaneScreen {
    /// Which pane it is.
    pane: Uuid,
    /// The rows which have been written on.
    rows: Vec<PaneRow>,
    /// Where the cursor is, which is nowhere at all when it is not shown.
    #[builder(default)]
    cursor: Option<Location>,
    /// The ways the screen has been asked to behave, which is what says how what is typed is sent
    /// to the program.
    modes: Modes,
    /// What the program has asked the title to be.
    #[builder(default)]
    title: Option<String>,
    /// How many times the bell has rung since the last of these.
    #[builder(default)]
    bells: usize,
    /// How many rows back through what has scrolled off the top is being looked.
    #[builder(default)]
    looking_back: usize,
    /// Which row the top one of the screen is, counted from the first row the program ever wrote
    /// on, which is how a row is told apart however much has scrolled off since.
    #[builder(default)]
    first_shown_row: usize,
}

impl PaneScreen {
    /// Return which pane it is.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return the rows which have been written on.
    pub fn rows(&self) -> &[PaneRow] {
        return &self.rows;
    }

    /// Return where the cursor is, which is nowhere at all when it is not shown.
    pub fn cursor(&self) -> Option<Location> {
        return self.cursor;
    }

    /// Return the ways the screen has been asked to behave.
    pub fn modes(&self) -> Modes {
        return self.modes;
    }

    /// Return what the program has asked the title to be.
    pub fn title(&self) -> Option<&str> {
        return self.title.as_deref();
    }

    /// Return how many times the bell has rung since the last of these.
    pub fn bells(&self) -> usize {
        return self.bells;
    }

    /// Return how many rows back through what has scrolled off the top is being looked.
    pub fn looking_back(&self) -> usize {
        return self.looking_back;
    }

    /// Return which row the top one of the screen is, counted from the first row the program ever
    /// wrote on.
    pub fn first_shown_row(&self) -> usize {
        return self.first_shown_row;
    }
}

/// One of the sessions there are.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SessionSummary {
    /// Which session it is.
    session: Uuid,
    /// What it is called.
    #[builder(setter(into))]
    name: String,
    /// The windows of it, in the order they are shown in.
    windows: Vec<WindowSummary>,
    /// How many clients are showing it.
    clients: usize,
    /// Whether the client which asked is the one showing it.
    #[builder(default)]
    showing: bool,
}

/// One of the windows of a session which is being listed.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct WindowSummary {
    /// Which window it is.
    window: Uuid,
    /// What it is called.
    #[builder(setter(into))]
    name: String,
    /// The panes of it, in the order they are shown in.
    panes: Vec<PaneSummary>,
    /// Whether it is the one being looked at in its session.
    #[builder(default)]
    active: bool,
}

impl WindowSummary {
    /// Return which window it is.
    pub fn window(&self) -> &Uuid {
        return &self.window;
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return the panes of it, in the order they are shown in.
    pub fn panes(&self) -> &[PaneSummary] {
        return &self.panes;
    }

    /// Return whether it is the one being looked at in its session.
    pub fn active(&self) -> bool {
        return self.active;
    }
}

/// One of the panes of a window which is being listed.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct PaneSummary {
    /// Which pane it is.
    pane: Uuid,
    /// What it is called.
    #[builder(default, setter(into))]
    name: String,
    /// Whether what is typed in its window goes to it.
    #[builder(default)]
    active: bool,
}

impl PaneSummary {
    /// Return which pane it is.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return whether what is typed in its window goes to it.
    pub fn active(&self) -> bool {
        return self.active;
    }
}

impl SessionSummary {
    /// Return which session it is.
    pub fn session(&self) -> &Uuid {
        return &self.session;
    }

    /// Return what it is called.
    pub fn name(&self) -> &str {
        return &self.name;
    }

    /// Return the windows of it, in the order they are shown in.
    pub fn windows(&self) -> &[WindowSummary] {
        return &self.windows;
    }

    /// Return how many clients are showing it.
    pub fn clients(&self) -> usize {
        return self.clients;
    }

    /// Return whether the client which asked is the one showing it.
    pub fn showing(&self) -> bool {
        return self.showing;
    }
}

/// Request parameters for showing a session.
///
/// The responses to this go on for as long as the client is showing it rather than ending, the way
/// the ones carrying log records do: everything which happens to the session is sent as another
/// response to this one request.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct AttachRequestParams {
    /// Which session to show, or the one which was last used when there is none.
    #[builder(default)]
    session: Option<Uuid>,
    /// How big the terminal the client is in is.
    size: Size,
}

impl AttachRequestParams {
    /// Return which session to show, or the one which was last used when there is none.
    pub fn session(&self) -> Option<&Uuid> {
        return self.session.as_ref();
    }

    /// Return how big the terminal the client is in is.
    pub fn size(&self) -> Size {
        return self.size;
    }
}

/// Request parameters for no longer showing a session.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct DetachRequestParams {}

/// Request parameters for sending what was typed to a pane.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct WritePaneRequestParams {
    /// Which pane to send it to.
    pane: Uuid,
    /// The bytes to send.
    bytes: Vec<u8>,
}

impl WritePaneRequestParams {
    /// Return which pane to send it to.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return the bytes to send.
    pub fn bytes(&self) -> &[u8] {
        return &self.bytes;
    }
}

/// Request parameters for splitting a pane in two.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SplitPaneRequestParams {
    /// Which pane to split.
    ///
    /// NOTE: The one what is typed goes to is worked out by the daemon when the request arrives
    /// rather than by the client when it is sent, since splitting a pane makes the new one the one
    /// what is typed goes to, and that is the pane a split straight after it is of.
    pane: Target,
    /// Which way to split it.
    split: Split,
    /// The directory to run the program of the new pane in.
    #[builder(default)]
    dir: Option<PathBuf>,
    /// The component for the new pane to show, which is the browser when it is nothing.
    #[builder(default)]
    component: Option<PaneComponent>,
}

impl SplitPaneRequestParams {
    /// Return which pane to split.
    pub fn pane(&self) -> &Target {
        return &self.pane;
    }

    /// Return which way to split it.
    pub fn split(&self) -> Split {
        return self.split;
    }

    /// Return the directory to run the program of the new pane in.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }

    /// Return the component for the new pane to show.
    pub fn component(&self) -> Option<&PaneComponent> {
        return self.component.as_ref();
    }
}

/// Request parameters for swapping two panes.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SwapPanesRequestParams {
    /// One of the panes.
    one: Target,
    /// The other pane.
    other: Target,
}

impl SwapPanesRequestParams {
    /// Return one of the panes.
    pub fn one(&self) -> &Target {
        return &self.one;
    }

    /// Return the other pane.
    pub fn other(&self) -> &Target {
        return &self.other;
    }
}

/// Request parameters for typing keys into a pane.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SendKeysRequestParams {
    /// The pane.
    pane: Target,
    /// The bytes the keys send.
    bytes: Vec<u8>,
}

impl SendKeysRequestParams {
    /// Return the pane.
    pub fn pane(&self) -> &Target {
        return &self.pane;
    }

    /// Return the bytes the keys send.
    pub fn bytes(&self) -> &[u8] {
        return &self.bytes;
    }
}

/// Response parameters for a pane being asked to show one of insh's own components.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ShowResponseParams {
    /// The pane.
    pane: Uuid,
    /// The component.
    component: PaneComponent,
}

impl ShowResponseParams {
    /// Return the pane.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return the component.
    pub fn component(&self) -> &PaneComponent {
        return &self.component;
    }
}

/// Request parameters for running a program in a pane.
///
/// The pane goes from being one which a client draws for itself to being one with a program in it,
/// and goes back to being the first sort when the program has finished.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct RunInPaneRequestParams {
    /// Which pane to run it in.
    pane: Uuid,
    /// The program to run.
    #[builder(setter(into))]
    program: String,
    /// The arguments to give it.
    #[builder(default)]
    args: Vec<String>,
    /// The directory to run it in.
    #[builder(default)]
    dir: Option<PathBuf>,
}

impl RunInPaneRequestParams {
    /// Return which pane to run it in.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return the program to run.
    pub fn program(&self) -> &str {
        return &self.program;
    }

    /// Return the arguments to give it.
    pub fn args(&self) -> &[String] {
        return &self.args;
    }

    /// Return the directory to run it in.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }
}

/// Request parameters for making one pane fill the window, or putting it back.
///
/// The panes of the window are left arranged the way they were, so putting it back shows them
/// where they were before.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ZoomPaneRequestParams {
    /// The pane to make fill the window.
    pane: Uuid,
}

impl ZoomPaneRequestParams {
    /// Return the pane to make fill the window.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }
}

/// Request parameters for swapping a pane with the one before or after it.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SwapPaneRequestParams {
    /// Which pane to swap.
    pane: Uuid,
    /// Whether to swap it with the one after it rather than the one before it.
    after: bool,
}

impl SwapPaneRequestParams {
    /// Return which pane to swap.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return whether to swap it with the one after it.
    pub fn after(&self) -> bool {
        return self.after;
    }
}

/// Request parameters for looking back through what has scrolled off the top of a pane.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ScrollPaneRequestParams {
    /// Which pane to look back through.
    pane: Uuid,
    /// How many rows further back to look, or fewer rows back when it is negative.
    rows: isize,
    /// Whether what is being looked at is held where it is while the program goes on writing.
    hold: bool,
}

impl ScrollPaneRequestParams {
    /// Return which pane to look back through.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return how many rows further back to look.
    pub fn rows(&self) -> isize {
        return self.rows;
    }

    /// Return whether what is being looked at is held where it is.
    pub fn hold(&self) -> bool {
        return self.hold;
    }
}

/// Request parameters for taking the text written in a pane from one spot to another.
///
/// The rows are counted from the first row the program in the pane ever wrote on, which is what
/// lets the text be taken from rows which have scrolled off the top or are not being looked at.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct CopyPaneRequestParams {
    /// Which pane to take it from.
    pane: Uuid,
    /// The spot to take it from.
    from: Location,
    /// The spot to take it up to, which is taken as well.
    to: Location,
}

impl CopyPaneRequestParams {
    /// Return which pane to take it from.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return the spot to take it from.
    pub fn from(&self) -> Location {
        return self.from;
    }

    /// Return the spot to take it up to.
    pub fn to(&self) -> Location {
        return self.to;
    }
}

/// Request parameters for finding where a phrase is next written in a pane.
///
/// The rows are counted from the first row the program in the pane ever wrote on, the way they are
/// for taking text from it.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SearchPaneRequestParams {
    /// Which pane to look in.
    pane: Uuid,
    /// What to look for.
    phrase: String,
    /// The spot to look from, which is the last place looked.
    from: Location,
    /// Whether to look down from the spot rather than up.
    down: bool,
}

impl SearchPaneRequestParams {
    /// Return which pane to look in.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }

    /// Return what to look for.
    pub fn phrase(&self) -> &str {
        return &self.phrase;
    }

    /// Return the spot to look from.
    pub fn from(&self) -> Location {
        return self.from;
    }

    /// Return whether to look down from the spot rather than up.
    pub fn down(&self) -> bool {
        return self.down;
    }
}

/// Request parameters for calling a session something else.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct RenameSessionRequestParams {
    /// Which session to rename, or the one the client is showing when there is none.
    #[builder(default)]
    session: Option<Uuid>,
    /// What to call it.
    #[builder(setter(into))]
    name: String,
}

impl RenameSessionRequestParams {
    /// Return which session to rename.
    pub fn session(&self) -> Option<&Uuid> {
        return self.session.as_ref();
    }

    /// Return what to call it.
    pub fn name(&self) -> &str {
        return &self.name;
    }
}

/// Request parameters for calling a window something else.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct RenameWindowRequestParams {
    /// Which window to rename, or the one being looked at when there is none.
    #[builder(default)]
    window: Option<Uuid>,
    /// What to call it.
    #[builder(setter(into))]
    name: String,
}

impl RenameWindowRequestParams {
    /// Return which window to rename.
    pub fn window(&self) -> Option<&Uuid> {
        return self.window.as_ref();
    }

    /// Return what to call it.
    pub fn name(&self) -> &str {
        return &self.name;
    }
}

/// Request parameters for calling a pane something else.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct RenamePaneRequestParams {
    /// Which pane to rename, or the one what is typed goes to when there is none.
    #[builder(default)]
    pane: Option<Uuid>,
    /// What to call it, which is its number again when it is nothing at all.
    #[builder(setter(into))]
    name: String,
}

impl RenamePaneRequestParams {
    /// Return which pane to rename.
    pub fn pane(&self) -> Option<&Uuid> {
        return self.pane.as_ref();
    }

    /// Return what to call it.
    pub fn name(&self) -> &str {
        return &self.name;
    }
}

/// Request parameters for setting the default starting directory.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SetDirRequestParams {
    /// What to set it for.
    scope: DirScope,
    /// The directory.
    dir: PathBuf,
}

impl SetDirRequestParams {
    /// Return what to set it for.
    pub fn scope(&self) -> DirScope {
        return self.scope;
    }

    /// Return the directory.
    pub fn dir(&self) -> &PathBuf {
        return &self.dir;
    }
}

/// Request parameters for taking the browser in every pane of a window or session to a directory.
///
/// A pane with a program running in it is left alone, since there is no telling the program to go
/// anywhere.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ChangeDirRequestParams {
    /// Which panes to take there.
    scope: DirScope,
    /// The directory.
    dir: PathBuf,
}

impl ChangeDirRequestParams {
    /// Return which panes to take there.
    pub fn scope(&self) -> DirScope {
        return self.scope;
    }

    /// Return the directory.
    pub fn dir(&self) -> &PathBuf {
        return &self.dir;
    }
}
/// Request parameters for setting the default starting directory for a window or session and
/// taking the browser in every pane of it there, which is setting and changing it at once.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct DirRequestParams {
    /// What to set it for, and which panes to take there.
    scope: DirScope,
    /// The directory.
    dir: PathBuf,
}

impl DirRequestParams {
    /// Return what to set it for, and which panes to take there.
    pub fn scope(&self) -> DirScope {
        return self.scope;
    }

    /// Return the directory.
    pub fn dir(&self) -> &PathBuf {
        return &self.dir;
    }
}

/// Request parameters for sending what is typed to every pane of the window at once, or stopping.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SyncPanesRequestParams {}

/// Request parameters for moving the line on the far side of a pane.
///
/// What the pane gains the one on the other side of the line loses, so the rest of the window
/// stays where it is.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct DragPaneRequestParams {
    /// The panes whose far side the line is on, which is more than one when several lines meet
    /// end to end at the spot which was taken hold of.
    panes: Vec<Uuid>,
    /// Which of their sides, where beside is the one on the right and below is the one underneath.
    split: Split,
    /// How many rows or columns to move it, which is up or left when it is negative.
    by: isize,
}

impl DragPaneRequestParams {
    /// Return the panes whose far side the line is on.
    pub fn panes(&self) -> &[Uuid] {
        return &self.panes;
    }

    /// Return which of their sides the line is on.
    pub fn split(&self) -> Split {
        return self.split;
    }

    /// Return how many rows or columns to move it.
    pub fn by(&self) -> isize {
        return self.by;
    }
}

/// Request parameters for sending what is typed to another pane.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SelectPaneRequestParams {
    /// Which pane to send it to.
    pane: Uuid,
}

impl SelectPaneRequestParams {
    /// Return which pane to send it to.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }
}

/// Request parameters for closing a pane.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct KillPaneRequestParams {
    /// Which pane to close, where one named is one of the window being looked at.
    pane: Target,
}

impl KillPaneRequestParams {
    /// Return which pane to close.
    pub fn pane(&self) -> &Target {
        return &self.pane;
    }
}

/// Request parameters for closing a window and every pane in it.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct KillWindowRequestParams {
    /// Which window to close, where one named is one of the session being shown.
    window: Target,
}

impl KillWindowRequestParams {
    /// Return which window to close.
    pub fn window(&self) -> &Target {
        return &self.window;
    }
}

/// Request parameters for closing a session and every window in it.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct KillSessionRequestParams {
    /// Which session to close.
    session: Target,
}

impl KillSessionRequestParams {
    /// Return which session to close.
    pub fn session(&self) -> &Target {
        return &self.session;
    }
}

/// Request parameters for making a new window.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct NewWindowRequestParams {
    /// What to call it, or a name made up from the ones already taken when there is none.
    #[builder(default)]
    name: Option<String>,
    /// The directory to run the program of its first pane in.
    #[builder(default)]
    dir: Option<PathBuf>,
}

impl NewWindowRequestParams {
    /// Return what to call it.
    pub fn name(&self) -> Option<&str> {
        return self.name.as_deref();
    }

    /// Return the directory to run the program of its first pane in.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }
}

/// Request parameters for looking at another window.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SelectWindowRequestParams {
    /// Which window to look at.
    window: Uuid,
}

impl SelectWindowRequestParams {
    /// Return which window to look at.
    pub fn window(&self) -> &Uuid {
        return &self.window;
    }
}

/// Request parameters for making a new session.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct NewSessionRequestParams {
    /// What to call it, or a name made up from the ones already taken when there is none.
    #[builder(default)]
    name: Option<String>,
    /// The directory to run the program of its first pane in.
    #[builder(default)]
    dir: Option<PathBuf>,
    /// Whether the client should show it rather than the one it is showing.
    #[builder(default = true)]
    attach: bool,
}

impl NewSessionRequestParams {
    /// Return what to call it.
    pub fn name(&self) -> Option<&str> {
        return self.name.as_deref();
    }

    /// Return the directory to run the program of its first pane in.
    pub fn dir(&self) -> Option<&PathBuf> {
        return self.dir.as_ref();
    }

    /// Return whether the client should show it rather than the one it is showing.
    pub fn attach(&self) -> bool {
        return self.attach;
    }
}

/// Request parameters for listing the sessions there are.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ListSessionsRequestParams {}

/// Request parameters for the terminal a client is in having changed size.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct ResizeClientRequestParams {
    /// How big it is now.
    size: Size,
}

impl ResizeClientRequestParams {
    /// Return how big it is now.
    pub fn size(&self) -> Size {
        return self.size;
    }
}

/// What the commands which can be typed for the multiplexer are called.
///
/// These are shared so that the daemon, which is what suggests a command, and the client, which is
/// what works out which one was typed, never disagree about which there are.
pub const COMMAND_NAMES: [&str; 31] = [
    "change-dir",
    "change-mode",
    "detach",
    "dir",
    "focus-down",
    "focus-left",
    "focus-right",
    "focus-up",
    "kill-pane",
    "kill-session",
    "kill-window",
    "list-sessions",
    "new-session",
    "new-window",
    "rename-pane",
    "rename-session",
    "rename-window",
    "resize-pane-down",
    "resize-pane-left",
    "resize-pane-right",
    "resize-pane-up",
    "send-keys",
    "set-dir",
    "split-horizontally",
    "split-quad",
    "split-vertically",
    "switch-pane-next",
    "switch-pane-previous",
    "swap-pane",
    "synchronize-panes",
    "toggle-zoom",
];

/// Request parameters for suggesting a command.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestCommandRequestParams {
    /// The command so far.
    partial: String,
}

impl SuggestCommandRequestParams {
    /// Return the command so far.
    pub fn partial(&self) -> &str {
        &self.partial
    }
}

/// Request parameters for taking note that a command was run.
#[derive(Debug, TypedBuilder, Serialize, Deserialize)]
pub struct RunCommandRequestParams {
    /// The command which was run.
    command: String,
}

impl RunCommandRequestParams {
    /// Return the command which was run.
    pub fn command(&self) -> &str {
        &self.command
    }
}

/// Response parameters for suggesting a command.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SuggestCommandResponseParams {
    /// The suggested command.
    suggestion: Option<String>,
}

impl SuggestCommandResponseParams {
    /// Return the suggested command.
    pub fn suggestion(&self) -> &Option<String> {
        &self.suggestion
    }
}

/// Response parameters for taking note that a command was run. There is nothing to say about it,
/// but a response is what says that the request was handled.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct RunCommandResponseParams {}

/// Response parameters for where the panes and windows are.
///
/// This is sent whenever anything about them changes: a pane being split or closed, another window
/// being looked at, or the terminal the client is in changing size.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct LayoutResponseParams {
    /// Where everything is.
    layout: Layout,
    /// The whole of the screen of every pane, which is sent when a client starts showing a session
    /// and when a pane changes size, and is nothing at all otherwise.
    #[builder(default)]
    screens: Vec<PaneScreen>,
}

impl LayoutResponseParams {
    /// Return where everything is.
    pub fn layout(&self) -> &Layout {
        return &self.layout;
    }

    /// Return the screens which came with it.
    pub fn screens(&self) -> &[PaneScreen] {
        return &self.screens;
    }
}

/// Response parameters for part of the screen of a pane having been written on.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct PaneScreenResponseParams {
    /// What has changed about it.
    screen: PaneScreen,
}

impl PaneScreenResponseParams {
    /// Return what has changed about it.
    pub fn screen(&self) -> &PaneScreen {
        return &self.screen;
    }
}

/// Response parameters for the program of a pane having finished.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct PaneExitedResponseParams {
    /// Which pane it was.
    pane: Uuid,
}

impl PaneExitedResponseParams {
    /// Return which pane it was.
    pub fn pane(&self) -> &Uuid {
        return &self.pane;
    }
}

/// Response parameters for the browser in some of the panes of a session having been taken to
/// another directory.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct ChangedDirResponseParams {
    /// Which panes were.
    panes: Vec<Uuid>,
    /// The directory.
    dir: PathBuf,
}

impl ChangedDirResponseParams {
    /// Return which panes were.
    pub fn panes(&self) -> &[Uuid] {
        return &self.panes;
    }

    /// Return the directory.
    pub fn dir(&self) -> &PathBuf {
        return &self.dir;
    }
}

/// Response parameters for a client no longer showing a session.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct DetachedResponseParams {}

/// Response parameters for the text taken from a pane.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct CopyPaneResponseParams {
    /// The text.
    text: String,
}

impl CopyPaneResponseParams {
    /// Return the text.
    pub fn text(&self) -> &str {
        return &self.text;
    }
}

/// Response parameters for where a phrase was found in a pane.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SearchPaneResponseParams {
    /// Where it was found, counted from the first row the program in the pane ever wrote on,
    /// which is nowhere at all when it is not written in it.
    found: Option<Location>,
}

impl SearchPaneResponseParams {
    /// Return where it was found.
    pub fn found(&self) -> Option<Location> {
        return self.found;
    }
}

/// Response parameters for the sessions there are.
#[derive(Debug, Clone, TypedBuilder, Serialize, Deserialize)]
pub struct SessionsResponseParams {
    /// The sessions.
    sessions: Vec<SessionSummary>,
}

impl SessionsResponseParams {
    /// Return the sessions.
    pub fn sessions(&self) -> &[SessionSummary] {
        return &self.sessions;
    }
}

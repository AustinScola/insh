//! Runs one of the multiplexer's commands.

use std::fmt::{Display, Error as FmtError, Formatter};
use std::path::PathBuf;

use super::pane_input::{ComponentInput, PaneName};
use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;
use crate::multiplexer::MultiplexerHandle;

use ai_client::ToolDefinition;
use insh_api::{
    ChangeDirRequestParams, DirScope, DragPaneRequestParams, KeyNotation, KillPaneRequestParams,
    KillSessionRequestParams, KillWindowRequestParams, Layout, NewSessionRequestParams,
    NewWindowRequestParams, RenamePaneRequestParams, RenameSessionRequestParams,
    RenameWindowRequestParams, RequestParams, RunInPaneRequestParams, SelectPaneRequestParams,
    SendKeysRequestParams, SetDirRequestParams, Split, SplitPaneRequestParams,
    SwapPaneRequestParams, SwapPanesRequestParams, SyncPanesRequestParams, Target, Toward,
    ZoomPaneRequestParams,
};

use serde::Deserialize;
use serde_json::{json, Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// One of the multiplexer's commands.
///
/// NOTE: These are the commands which can be typed at the prompt, named the same, apart from
/// changing the mode and detaching, which are about what the client shows and not about the panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Split a pane side by side.
    SplitVertically,
    /// Split a pane one above the other.
    SplitHorizontally,
    /// Split the focused pane into a grid of four.
    SplitQuad,
    /// Close a pane.
    KillPane,
    /// Close a window.
    KillWindow,
    /// Close a session.
    KillSession,
    /// Focus the pane below.
    FocusDown,
    /// Focus the pane above.
    FocusUp,
    /// Focus the pane on the left.
    FocusLeft,
    /// Focus the pane on the right.
    FocusRight,
    /// Move the line below the focused pane down.
    ResizePaneDown,
    /// Move the line below the focused pane up.
    ResizePaneUp,
    /// Move the line beside the focused pane left.
    ResizePaneLeft,
    /// Move the line beside the focused pane right.
    ResizePaneRight,
    /// Type in every pane of the window at once, or stop.
    SynchronizePanes,
    /// Make the focused pane fill the window, or put the window back.
    ToggleZoom,
    /// Swap the focused pane with the one before it.
    SwitchPanePrevious,
    /// Swap the focused pane with the one after it.
    SwitchPaneNext,
    /// Swap two panes.
    SwapPane,
    /// Type keys into a pane.
    SendKeys,
    /// Rename the session.
    RenameSession,
    /// Rename the window.
    RenameWindow,
    /// Rename a pane.
    RenamePane,
    /// Set the directory new panes start in.
    SetDir,
    /// Take the browser of every pane to a directory.
    ChangeDir,
    /// Make a new session.
    NewSession,
    /// Make a new window.
    NewWindow,
    /// List the sessions.
    ListSessions,
}

/// What a command is given.
#[derive(Deserialize)]
struct Input {
    /// The pane.
    pane: Option<PaneName>,
    /// The other pane.
    other: Option<PaneName>,
    /// What to call something.
    name: Option<String>,
    /// A directory.
    dir: Option<PathBuf>,
    /// Whether it is for the whole session.
    session: Option<bool>,
    /// The component for a new pane to show.
    component: Option<ComponentInput>,
    /// The keys to type.
    keys: Option<String>,
    /// How many rows or columns.
    by: Option<usize>,
}

impl ToolInput for Input {}

impl Command {
    /// Every command.
    pub const ALL: [Self; 28] = [
        Self::SplitVertically,
        Self::SplitHorizontally,
        Self::SplitQuad,
        Self::KillPane,
        Self::KillWindow,
        Self::KillSession,
        Self::FocusDown,
        Self::FocusUp,
        Self::FocusLeft,
        Self::FocusRight,
        Self::ResizePaneDown,
        Self::ResizePaneUp,
        Self::ResizePaneLeft,
        Self::ResizePaneRight,
        Self::SynchronizePanes,
        Self::ToggleZoom,
        Self::SwitchPanePrevious,
        Self::SwitchPaneNext,
        Self::SwapPane,
        Self::SendKeys,
        Self::RenameSession,
        Self::RenameWindow,
        Self::RenamePane,
        Self::SetDir,
        Self::ChangeDir,
        Self::NewSession,
        Self::NewWindow,
        Self::ListSessions,
    ];

    /// Return what the command is called.
    pub fn name(&self) -> &'static str {
        return match self {
            Self::SplitVertically => "split-vertically",
            Self::SplitHorizontally => "split-horizontally",
            Self::SplitQuad => "split-quad",
            Self::KillPane => "kill-pane",
            Self::KillWindow => "kill-window",
            Self::KillSession => "kill-session",
            Self::FocusDown => "focus-down",
            Self::FocusUp => "focus-up",
            Self::FocusLeft => "focus-left",
            Self::FocusRight => "focus-right",
            Self::ResizePaneDown => "resize-pane-down",
            Self::ResizePaneUp => "resize-pane-up",
            Self::ResizePaneLeft => "resize-pane-left",
            Self::ResizePaneRight => "resize-pane-right",
            Self::SynchronizePanes => "synchronize-panes",
            Self::ToggleZoom => "toggle-zoom",
            Self::SwitchPanePrevious => "switch-pane-previous",
            Self::SwitchPaneNext => "switch-pane-next",
            Self::SwapPane => "swap-pane",
            Self::SendKeys => "send-keys",
            Self::RenameSession => "rename-session",
            Self::RenameWindow => "rename-window",
            Self::RenamePane => "rename-pane",
            Self::SetDir => "set-dir",
            Self::ChangeDir => "change-dir",
            Self::NewSession => "new-session",
            Self::NewWindow => "new-window",
            Self::ListSessions => "list-sessions",
        };
    }

    /// Return what the inference engine is told about the command.
    fn description(&self) -> &'static str {
        return match self {
            Self::SplitVertically => "Split a pane side by side, the new pane on the right, and focus the new pane. Splits the focused pane unless another is given. The new pane shows the file browser unless a component is given.",
            Self::SplitHorizontally => "Split a pane one above the other, the new pane below, and focus the new pane. Splits the focused pane unless another is given. The new pane shows the file browser unless a component is given.",
            Self::SplitQuad => "Split the focused pane into a grid of four.",
            Self::KillPane => "Close a pane, the focused one unless another is given. Only do this when the user asks.",
            Self::KillWindow => "Close a window and every pane in it, the one being looked at unless another is named. Only do this when the user asks.",
            Self::KillSession => "Close a session and every window in it, the one being shown unless another is named. Only do this when the user asks.",
            Self::FocusDown => "Focus the pane below the focused pane.",
            Self::FocusUp => "Focus the pane above the focused pane.",
            Self::FocusLeft => "Focus the pane on the left of the focused pane.",
            Self::FocusRight => "Focus the pane on the right of the focused pane.",
            Self::ResizePaneDown => "Move the line below the focused pane down.",
            Self::ResizePaneUp => "Move the line below the focused pane up.",
            Self::ResizePaneLeft => "Move the line beside the focused pane left.",
            Self::ResizePaneRight => "Move the line beside the focused pane right.",
            Self::SynchronizePanes => "Send what the user types to every pane of the window at once, or stop.",
            Self::ToggleZoom => "Make the focused pane fill the window, or put the window back.",
            Self::SwitchPanePrevious => "Swap the focused pane with the one before it.",
            Self::SwitchPaneNext => "Swap the focused pane with the one after it.",
            Self::SwapPane => "Swap two panes, each going where the other was. Use this to move a pane somewhere else, like the top right.",
            Self::SendKeys => "Type keys into a pane with a program running in it, like a shell, the way the user would. Only do this when the user asks you to run something. Special keys: <CR> (enter), <Esc>, <Tab>, <BS>, <Up>, <Down>, <Left>, <Right>, <C-x> (control and a letter), <lt> (a literal <). End a command with <CR> to run it.",
            Self::RenameSession => "Rename the session being shown.",
            Self::RenameWindow => "Rename the window being looked at.",
            Self::RenamePane => "Rename a pane, the focused one unless another is given.",
            Self::SetDir => "Set the directory new panes start in, for the window, or for the session with session.",
            Self::ChangeDir => "Take the file browser of every pane of the window, or of the session with session, to a directory.",
            Self::NewSession => "Make a new session, without showing it.",
            Self::NewWindow => "Make a new window and look at it.",
            Self::ListSessions => "List the sessions, with the windows and panes of each.",
        };
    }

    /// Return the properties the command is given, and which of them it has to be.
    fn properties(&self) -> (Map<String, Value>, Vec<&'static str>) {
        let mut properties: Map<String, Value> = Map::new();
        let mut required: Vec<&'static str> = Vec::new();

        match self {
            Self::SplitVertically | Self::SplitHorizontally => {
                properties.insert("pane".into(), PaneName::schema("The pane to split."));
                properties.insert(
                    "dir".into(),
                    json!({"type": "string", "description": "The directory the new pane starts in."}),
                );
                properties.insert("component".into(), ComponentInput::schema());
            }
            Self::KillPane => {
                properties.insert("pane".into(), PaneName::schema("The pane to close."));
            }
            Self::KillWindow | Self::KillSession => {
                properties.insert(
                    "name".into(),
                    json!({"type": "string", "description": "What it is called."}),
                );
            }
            Self::ResizePaneDown
            | Self::ResizePaneUp
            | Self::ResizePaneLeft
            | Self::ResizePaneRight => {
                properties.insert(
                    "by".into(),
                    json!({"type": "integer", "description": "How many rows or columns to move it. Defaults to one."}),
                );
            }
            Self::SwapPane => {
                properties.insert("pane".into(), PaneName::schema("One of the panes."));
                properties.insert("other".into(), PaneName::schema("The other pane."));
                required.extend(["pane", "other"]);
            }
            Self::SendKeys => {
                properties.insert("pane".into(), PaneName::schema("The pane to type into."));
                properties.insert(
                    "keys".into(),
                    json!({"type": "string", "description": "The keys to type."}),
                );
                required.extend(["pane", "keys"]);
            }
            Self::RenameSession | Self::RenameWindow | Self::NewSession | Self::NewWindow => {
                properties.insert(
                    "name".into(),
                    json!({"type": "string", "description": "What to call it."}),
                );
                if matches!(self, Self::RenameSession | Self::RenameWindow) {
                    required.push("name");
                }
            }
            Self::RenamePane => {
                properties.insert("pane".into(), PaneName::schema("The pane to rename."));
                properties.insert(
                    "name".into(),
                    json!({"type": "string", "description": "What to call it."}),
                );
                required.push("name");
            }
            Self::SetDir | Self::ChangeDir => {
                properties.insert(
                    "dir".into(),
                    json!({"type": "string", "description": "The directory."}),
                );
                properties.insert(
                    "session".into(),
                    json!({"type": "boolean", "description": "Whether it is for the whole session rather than the window."}),
                );
                required.push("dir");
            }
            Self::SplitQuad
            | Self::FocusDown
            | Self::FocusUp
            | Self::FocusLeft
            | Self::FocusRight
            | Self::SynchronizePanes
            | Self::ToggleZoom
            | Self::SwitchPanePrevious
            | Self::SwitchPaneNext
            | Self::ListSessions => {}
        }

        return (properties, required);
    }

    /// Return what the command asks of the multiplexer, for a session arranged the way the layout
    /// says.
    fn requests(
        &self,
        input: Input,
        layout: &Layout,
        context: &ToolContext,
    ) -> Result<Vec<RequestParams>, String> {
        let focused: Uuid = *layout.pane();
        let pane: Target = input.pane.map_or(Target::Current, Target::from);
        let named = |name: Option<String>| name.map_or(Target::Current, Target::Named);
        let scope: DirScope = match input.session.unwrap_or(false) {
            true => DirScope::Session,
            false => DirScope::Window,
        };
        let by: isize = input.by.unwrap_or(1).max(1) as isize;
        let dir: Option<PathBuf> = input.dir.map(|dir| context.resolve(&dir));

        let params: RequestParams = match self {
            Self::SplitVertically | Self::SplitHorizontally => {
                let split: Split = match self {
                    Self::SplitVertically => Split::Beside,
                    _ => Split::Below,
                };
                RequestParams::SplitPane(
                    SplitPaneRequestParams::builder()
                        .pane(pane)
                        .split(split)
                        .dir(dir)
                        .component(
                            input
                                .component
                                .and_then(|component| component.component(context.dir())),
                        )
                        .build(),
                )
            }
            Self::SplitQuad => {
                let of = |pane: Target| {
                    RequestParams::SplitPane(
                        SplitPaneRequestParams::builder()
                            .pane(pane)
                            .split(Split::Below)
                            .build(),
                    )
                };
                return Ok(vec![
                    RequestParams::SplitPane(
                        SplitPaneRequestParams::builder()
                            .pane(Target::Current)
                            .split(Split::Beside)
                            .build(),
                    ),
                    of(Target::Current),
                    of(Target::Id(focused)),
                    Self::focus(focused),
                ]);
            }
            Self::KillPane => {
                RequestParams::KillPane(KillPaneRequestParams::builder().pane(pane).build())
            }
            Self::KillWindow => RequestParams::KillWindow(
                KillWindowRequestParams::builder()
                    .window(named(input.name))
                    .build(),
            ),
            Self::KillSession => RequestParams::KillSession(
                KillSessionRequestParams::builder()
                    .session(named(input.name))
                    .build(),
            ),
            Self::FocusDown | Self::FocusUp | Self::FocusLeft | Self::FocusRight => {
                let toward: Toward = match self {
                    Self::FocusDown => Toward::Down,
                    Self::FocusUp => Toward::Up,
                    Self::FocusLeft => Toward::Left,
                    _ => Toward::Right,
                };
                let to: Uuid = layout
                    .pane_toward(toward)
                    .ok_or_else(|| "There is no pane that way.".to_string())?;
                Self::focus(to)
            }
            Self::ResizePaneDown
            | Self::ResizePaneUp
            | Self::ResizePaneLeft
            | Self::ResizePaneRight => {
                let (split, by): (Split, isize) = match self {
                    Self::ResizePaneDown => (Split::Below, by),
                    Self::ResizePaneUp => (Split::Below, -by),
                    Self::ResizePaneLeft => (Split::Beside, -by),
                    _ => (Split::Beside, by),
                };
                RequestParams::DragPane(
                    DragPaneRequestParams::builder()
                        .panes(vec![focused])
                        .split(split)
                        .by(by)
                        .build(),
                )
            }
            Self::SynchronizePanes => {
                RequestParams::SyncPanes(SyncPanesRequestParams::builder().build())
            }
            Self::ToggleZoom => {
                RequestParams::ZoomPane(ZoomPaneRequestParams::builder().pane(focused).build())
            }
            Self::SwitchPanePrevious | Self::SwitchPaneNext => RequestParams::SwapPane(
                SwapPaneRequestParams::builder()
                    .pane(focused)
                    .after(*self == Self::SwitchPaneNext)
                    .build(),
            ),
            Self::SwapPane => RequestParams::SwapPanes(
                SwapPanesRequestParams::builder()
                    .one(pane)
                    .other(
                        input
                            .other
                            .map(Target::from)
                            .ok_or_else(|| "No other pane was given.".to_string())?,
                    )
                    .build(),
            ),
            Self::SendKeys => RequestParams::SendKeys(
                SendKeysRequestParams::builder()
                    .pane(pane)
                    .bytes(KeyNotation::terminal_bytes(
                        &input
                            .keys
                            .ok_or_else(|| "No keys were given.".to_string())?,
                    ))
                    .build(),
            ),
            Self::RenameSession => RequestParams::RenameSession(
                RenameSessionRequestParams::builder()
                    .name(Self::named(input.name)?)
                    .build(),
            ),
            Self::RenameWindow => RequestParams::RenameWindow(
                RenameWindowRequestParams::builder()
                    .name(Self::named(input.name)?)
                    .build(),
            ),
            Self::RenamePane => {
                let pane: Option<Uuid> = match pane {
                    Target::Current => None,
                    Target::Id(pane) => Some(pane),
                    Target::Named(name) => Some(
                        layout
                            .panes()
                            .iter()
                            .find(|pane| pane.name() == name)
                            .map(|pane| *pane.pane())
                            .ok_or_else(|| "There is no such pane.".to_string())?,
                    ),
                };
                RequestParams::RenamePane(
                    RenamePaneRequestParams::builder()
                        .pane(pane)
                        .name(Self::named(input.name)?)
                        .build(),
                )
            }
            Self::SetDir | Self::ChangeDir => {
                let dir: PathBuf = dir.ok_or_else(|| "No directory was given.".to_string())?;
                if !dir.is_dir() {
                    return Err(format!("Not a directory: {}", dir.display()));
                }
                match self {
                    Self::SetDir => RequestParams::SetDir(
                        SetDirRequestParams::builder().scope(scope).dir(dir).build(),
                    ),
                    _ => RequestParams::ChangeDir(
                        ChangeDirRequestParams::builder()
                            .scope(scope)
                            .dir(dir)
                            .build(),
                    ),
                }
            }
            Self::NewSession => RequestParams::NewSession(
                NewSessionRequestParams::builder()
                    .name(input.name)
                    .dir(dir)
                    .attach(false)
                    .build(),
            ),
            Self::NewWindow => RequestParams::NewWindow(
                NewWindowRequestParams::builder()
                    .name(input.name)
                    .dir(dir)
                    .build(),
            ),
            Self::ListSessions => return Ok(Vec::new()),
        };

        return Ok(vec![params]);
    }

    /// Return what asking for what is typed to go to the pane asks for.
    fn focus(pane: Uuid) -> RequestParams {
        return RequestParams::SelectPane(SelectPaneRequestParams::builder().pane(pane).build());
    }

    /// Return the name which was given.
    fn named(name: Option<String>) -> Result<String, String> {
        return name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| "No name was given.".to_string());
    }
}

/// Runs one of the multiplexer's commands.
#[derive(TypedBuilder)]
pub struct MultiplexerCommand {
    /// The command.
    command: Command,
    /// Something to ask the multiplexer with.
    multiplexer: MultiplexerHandle,
}

impl MultiplexerCommand {
    /// The program a shell is.
    const SHELL: &'static str = "bash";
}

impl Tool for MultiplexerCommand {
    fn deferred(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        self.command.name()
    }

    fn definition(&self) -> ToolDefinition {
        let (properties, required): (Map<String, Value>, Vec<&'static str>) =
            self.command.properties();
        ToolDefinition::builder()
            .name(self.command.name())
            .description(self.command.description())
            .input_schema(json!({
                "type": "object",
                "properties": properties,
                "required": required,
            }))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        format!("Running {}", self.command.name())
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        if self.command == Command::ListSessions {
            return super::list_panes::ListPanes::builder()
                .multiplexer(self.multiplexer.clone())
                .build()
                .call(&json!({}), context);
        }

        // NOTE: Asking for nothing is what says how the session is arranged before the command,
        // which the commands about the focused pane go by.
        let before: Layout = self.multiplexer.ask(context.pane(), Vec::new())?;
        let shell: Option<PathBuf> = match input.component {
            Some(ComponentInput::Shell) => Some(
                input
                    .dir
                    .as_ref()
                    .map_or_else(|| context.dir().to_path_buf(), |dir| context.resolve(dir)),
            ),
            _ => None,
        };
        let requests: Vec<RequestParams> = self.command.requests(input, &before, context)?;
        let mut after: Layout = self.multiplexer.ask(context.pane(), requests)?;

        // NOTE: The shell only goes in a pane the split made, since running it in one which was
        // already there would end whatever is running in that one.
        if let Some(dir) = shell {
            let new: Uuid = after
                .panes()
                .iter()
                .map(|pane| *pane.pane())
                .find(|pane| !before.panes().iter().any(|old| old.pane() == pane))
                .ok_or_else(|| "The pane was not split.".to_string())?;
            after = self.multiplexer.ask(
                context.pane(),
                vec![RequestParams::RunInPane(
                    RunInPaneRequestParams::builder()
                        .pane(new)
                        .program(Self::SHELL)
                        .dir(Some(dir))
                        .build(),
                )],
            )?;
        }

        return Ok(format!("Done.\n{}", Arrangement(&after)));
    }
}

/// How the window being looked at is arranged, the way the inference engine is told it.
struct Arrangement<'a>(&'a Layout);

impl Display for Arrangement<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        let layout: &Layout = self.0;
        writeln!(
            formatter,
            "The panes of the window being looked at, in session \u{201c}{}\u{201d}:",
            layout.name()
        )?;
        for pane in layout.panes() {
            let focused: &str = match pane.pane() == layout.pane() {
                true => ", focused",
                false => "",
            };
            writeln!(
                formatter,
                "- pane \u{201c}{}\u{201d} ({}): row {}, column {}, {} rows by {} columns{}",
                pane.name(),
                pane.pane(),
                pane.at().row,
                pane.at().column,
                pane.size().rows,
                pane.size().columns,
                focused
            )?;
        }
        return Ok(());
    }
}

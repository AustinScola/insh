//! What tools ask of the multiplexer.

use std::path::PathBuf;
use std::time::SystemTime;

use insh_api::{Layout, PaneComponent, PaneKind, RequestParams, Target};
use rend::{Location, Size};

use crossbeam::channel::{self, Receiver, Sender};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Something a tool asks of the multiplexer.
pub enum MultiplexerCall {
    /// Do what requests ask, as though a client showing the session a pane is in made them.
    Ask {
        /// The pane, which is the session shown last when it is nothing.
        pane: Option<Uuid>,
        /// The requests.
        requests: Vec<RequestParams>,
        /// Where to say how the session is arranged afterwards.
        reply_tx: Sender<Result<Layout, String>>,
    },
    /// Describe every pane of every session.
    Panes {
        /// Where to say what they are.
        reply_tx: Sender<Vec<PaneInfo>>,
    },
    /// Read the last lines of a pane.
    Read {
        /// The pane the tool is used from, which a target is looked for in the session of.
        from: Option<Uuid>,
        /// The pane to read.
        pane: Target,
        /// How many lines.
        lines: usize,
        /// Where to say what they are.
        reply_tx: Sender<Result<String, String>>,
    },
    /// Show one of insh's own components in a pane.
    Show {
        /// The pane the tool is used from, which a target is looked for in the session of.
        from: Option<Uuid>,
        /// The pane to show it in.
        pane: Target,
        /// The component.
        component: PaneComponent,
        /// Where to say whether it was shown.
        reply_tx: Sender<Result<Uuid, String>>,
    },
}

/// A pane, the way a tool is told about it.
#[derive(Debug, Clone, TypedBuilder)]
pub struct PaneInfo {
    /// Which pane it is.
    pub pane: Uuid,
    /// What it is called.
    pub name: String,
    /// The session it is in.
    pub session: String,
    /// The window it is in.
    pub window: String,
    /// What it holds.
    pub kind: PaneKind,
    /// The component it was made to show.
    #[builder(default)]
    pub component: Option<PaneComponent>,
    /// The directory it is in.
    #[builder(default)]
    pub dir: Option<PathBuf>,
    /// Where it is in its window, when its window is being looked at.
    #[builder(default)]
    pub at: Option<Location>,
    /// How big it is, when its window is being looked at.
    #[builder(default)]
    pub size: Option<Size>,
    /// Whether what is typed goes to it.
    pub focused: bool,
    /// When what is typed last stopped going to it.
    #[builder(default)]
    pub unfocused: Option<SystemTime>,
}

/// Something to ask the multiplexer with.
#[derive(Debug, Clone, TypedBuilder)]
pub struct MultiplexerHandle {
    /// A sender of calls.
    calls_tx: Sender<MultiplexerCall>,
}

impl MultiplexerHandle {
    /// Do what requests ask, as though a client showing the session the pane is in made them, and
    /// return how the session is arranged afterwards.
    pub fn ask(&self, pane: Option<Uuid>, requests: Vec<RequestParams>) -> Result<Layout, String> {
        let (reply_tx, reply_rx): (Sender<Result<Layout, String>>, Receiver<_>) =
            channel::bounded(1);
        self.send(MultiplexerCall::Ask {
            pane,
            requests,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Return every pane of every session.
    pub fn panes(&self) -> Result<Vec<PaneInfo>, String> {
        let (reply_tx, reply_rx): (Sender<Vec<PaneInfo>>, Receiver<_>) = channel::bounded(1);
        self.send(MultiplexerCall::Panes { reply_tx })?;
        return Self::hear(reply_rx);
    }

    /// Return the last lines of a pane.
    pub fn read(&self, from: Option<Uuid>, pane: Target, lines: usize) -> Result<String, String> {
        let (reply_tx, reply_rx): (Sender<Result<String, String>>, Receiver<_>) =
            channel::bounded(1);
        self.send(MultiplexerCall::Read {
            from,
            pane,
            lines,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Show one of insh's own components in a pane, and return which pane it is.
    pub fn show(
        &self,
        from: Option<Uuid>,
        pane: Target,
        component: PaneComponent,
    ) -> Result<Uuid, String> {
        let (reply_tx, reply_rx): (Sender<Result<Uuid, String>>, Receiver<_>) = channel::bounded(1);
        self.send(MultiplexerCall::Show {
            from,
            pane,
            component,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Send a call to the multiplexer.
    fn send(&self, call: MultiplexerCall) -> Result<(), String> {
        return self
            .calls_tx
            .send(call)
            .map_err(|error| format!("Failed to reach the multiplexer: {}", error));
    }

    /// Return what the multiplexer said back.
    fn hear<T>(reply_rx: Receiver<T>) -> Result<T, String> {
        return reply_rx
            .recv()
            .map_err(|error| format!("Failed to hear back from the multiplexer: {}", error));
    }
}

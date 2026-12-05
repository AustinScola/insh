//! What is asked of the agents.

use std::path::PathBuf;

use crate::ai_streamer::Streamed;

use ai_client::Effort;
use insh_db::chats::Origin;

use crossbeam::channel::{self, Receiver, Sender};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Something asked of the agents.
pub enum AgentsCall {
    /// Say something to the agent of a chat, starting the chat when there is none.
    Say {
        /// The chat, which is a new one when it is nothing.
        chat_id: Option<i64>,
        /// The directory the chat is about.
        dir: PathBuf,
        /// The pane the chat is in.
        pane: Option<Uuid>,
        /// What to say.
        message: String,
        /// Where to say how to hear the reply.
        reply_tx: Sender<Result<Listening, String>>,
    },
    /// Start a subagent of an agent.
    Start {
        /// The chat of the agent.
        parent: i64,
        /// What the subagent is to do.
        prompt: String,
        /// The model of the subagent, which is the agent's when it is nothing.
        model: Option<String>,
        /// Who decided to start it.
        origin: Origin,
        /// Where to say the chat of the subagent.
        reply_tx: Sender<Result<i64, String>>,
    },
    /// Stop an agent along with its subagents.
    Stop {
        /// The chat of the agent asking.
        asker: i64,
        /// The chat of the agent to stop.
        agent: i64,
        /// Where to say whether it was stopped.
        reply_tx: Sender<Result<(), String>>,
    },
    /// List the agents of the tree an agent is in.
    List {
        /// The chat of the agent asking.
        asker: i64,
        /// Where to say what they are.
        reply_tx: Sender<Vec<AgentSummary>>,
    },
    /// Tell an agent something from another.
    Tell {
        /// The chat of the agent telling.
        from: i64,
        /// The chat of the agent being told.
        to: i64,
        /// What to tell it.
        text: String,
        /// Where to say whether it was told.
        reply_tx: Sender<Result<(), String>>,
    },
    /// Take note that an agent has stopped.
    Stopped {
        /// The chat of the agent.
        agent: i64,
    },
    /// Remember how hard the inference engine is to think in the next chat started in a pane.
    SetPendingEffort {
        /// The pane.
        pane: Uuid,
        /// How hard.
        effort: Effort,
    },
    /// Say how hard the inference engine is to think in the next chat started in a pane.
    PendingEffort {
        /// The pane.
        pane: Uuid,
        /// Where to say it.
        reply_tx: Sender<Option<Effort>>,
    },
}

/// How to hear a reply.
pub struct Listening {
    /// The chat the reply is in.
    pub chat_id: i64,
    /// Whether the chat was started by what was said.
    pub new: bool,
    /// A receiver of the pieces of the reply.
    pub streamed_rx: Receiver<Streamed>,
}

/// What an agent is doing.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    /// Waiting for something to do.
    #[default]
    Waiting,
    /// Working on a reply.
    Working,
}

/// An agent, the way a tool is told about it.
#[derive(Debug, Clone, TypedBuilder)]
pub struct AgentSummary {
    /// The chat of the agent.
    pub chat_id: i64,
    /// What the chat is called.
    pub title: String,
    /// The chat of the agent which started it.
    #[builder(default)]
    pub parent: Option<i64>,
    /// Who decided to start it.
    #[builder(default)]
    pub origin: Option<Origin>,
    /// What it is doing.
    pub status: AgentStatus,
}

/// Something to ask the agents with.
#[derive(Debug, Clone, TypedBuilder)]
pub struct AgentsHandle {
    /// A sender of calls.
    calls_tx: Sender<AgentsCall>,
}

impl AgentsHandle {
    /// Say something to the agent of a chat, starting the chat when there is none, and return how
    /// to hear the reply.
    pub fn say(
        &self,
        chat_id: Option<i64>,
        dir: PathBuf,
        pane: Option<Uuid>,
        message: String,
    ) -> Result<Listening, String> {
        let (reply_tx, reply_rx): (Sender<Result<Listening, String>>, Receiver<_>) =
            channel::bounded(1);
        self.send(AgentsCall::Say {
            chat_id,
            dir,
            pane,
            message,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Start a subagent of an agent, and return its chat.
    pub fn start(
        &self,
        parent: i64,
        prompt: String,
        model: Option<String>,
        origin: Origin,
    ) -> Result<i64, String> {
        let (reply_tx, reply_rx): (Sender<Result<i64, String>>, Receiver<_>) = channel::bounded(1);
        self.send(AgentsCall::Start {
            parent,
            prompt,
            model,
            origin,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Stop an agent along with its subagents.
    pub fn stop(&self, asker: i64, agent: i64) -> Result<(), String> {
        let (reply_tx, reply_rx): (Sender<Result<(), String>>, Receiver<_>) = channel::bounded(1);
        self.send(AgentsCall::Stop {
            asker,
            agent,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Return the agents of the tree an agent is in.
    pub fn list(&self, asker: i64) -> Result<Vec<AgentSummary>, String> {
        let (reply_tx, reply_rx): (Sender<Vec<AgentSummary>>, Receiver<_>) = channel::bounded(1);
        self.send(AgentsCall::List { asker, reply_tx })?;
        return Self::hear(reply_rx);
    }

    /// Tell an agent something from another.
    pub fn tell(&self, from: i64, to: i64, text: String) -> Result<(), String> {
        let (reply_tx, reply_rx): (Sender<Result<(), String>>, Receiver<_>) = channel::bounded(1);
        self.send(AgentsCall::Tell {
            from,
            to,
            text,
            reply_tx,
        })?;
        return Self::hear(reply_rx)?;
    }

    /// Take note that an agent has stopped.
    pub fn stopped(&self, agent: i64) {
        if let Err(error) = self.send(AgentsCall::Stopped { agent }) {
            log::error!("{}", error);
        }
    }

    /// Remember how hard the inference engine is to think in the next chat started in a pane.
    ///
    /// NOTE: Effort belongs to a chat, and a pane which has not said anything yet has no chat to
    /// set it on, so it is kept until the chat is started.
    pub fn set_pending_effort(&self, pane: Uuid, effort: Effort) -> Result<(), String> {
        return self.send(AgentsCall::SetPendingEffort { pane, effort });
    }

    /// Return how hard the inference engine is to think in the next chat started in a pane, when
    /// it has been set.
    pub fn pending_effort(&self, pane: Uuid) -> Result<Option<Effort>, String> {
        let (reply_tx, reply_rx): (Sender<Option<Effort>>, Receiver<_>) = channel::bounded(1);
        self.send(AgentsCall::PendingEffort { pane, reply_tx })?;
        return Self::hear(reply_rx);
    }

    /// Send a call to the agents.
    fn send(&self, call: AgentsCall) -> Result<(), String> {
        return self
            .calls_tx
            .send(call)
            .map_err(|error| format!("Failed to reach the agents: {}", error));
    }

    /// Return what the agents said back.
    fn hear<T>(reply_rx: Receiver<T>) -> Result<T, String> {
        return reply_rx
            .recv()
            .map_err(|error| format!("Failed to hear back from the agents: {}", error));
    }
}

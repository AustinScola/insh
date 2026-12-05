//! Owns every agent, which is what lets one go on working with nobody waiting for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use super::agent::{Agent, Inbound, Moved};
use super::agents_call::{AgentStatus, AgentSummary, AgentsCall, AgentsHandle, Listening};
use super::chat_history::ChatHistory;
use crate::ai_streamer::Streamed;
use crate::config::Config;
use crate::editor::{EditorHandle, FileEdit};
use crate::multiplexer::MultiplexerHandle;
use crate::stop::Stop;
use crate::tools::{ToolContext, Toolbox};

use ai_client::{AiClient, Api, Effort, Message};
use embedder::Embedder;
use insh_db::chats::{self, Origin};
use insh_db::DbConnPool;

use chrono::Local;
use crossbeam::channel::{self, select, Receiver, Sender};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The most characters of the first message to name a chat after.
const TITLE_LENGTH: usize = 60;

/// An agent which is running.
struct Running {
    /// A sender of what it is told.
    inbox_tx: Sender<Inbound>,
    /// What it is doing.
    status: Arc<Mutex<AgentStatus>>,
    /// Whether it has been stopped.
    stopped: Arc<AtomicBool>,
    /// The chat of the agent which started it.
    parent: Option<i64>,
    /// Who decided to start it.
    origin: Option<Origin>,
    /// The directory it is about.
    dir: PathBuf,
    /// The pane it is in.
    pane: Option<Uuid>,
    /// The model it uses.
    model: String,
}

/// What a new agent is.
struct Starting {
    /// The chat of the agent.
    chat_id: i64,
    /// What it has been told and replied so far.
    messages: Vec<Message>,
    /// The chat of the agent which started it.
    parent: Option<i64>,
    /// Who decided to start it.
    origin: Option<Origin>,
    /// The directory it is about.
    dir: PathBuf,
    /// The pane it is in.
    pane: Option<Uuid>,
    /// The model it uses.
    model: String,
}

/// Owns every agent, which is what lets one go on working with nobody waiting for it.
///
/// NOTE: An agent is the chat it replies in. The agent of a chat a person started is started the
/// first time something is said in it, and runs until inshd stops, so that it can go on with
/// what it was doing whether or not anyone is waiting for it.
#[derive(TypedBuilder)]
pub struct Agents {
    /// A receiver of what is asked of the agents.
    calls_rx: Receiver<AgentsCall>,
    /// Something to ask the agents with, which the agents' tools are given.
    handle: AgentsHandle,
    /// A receiver of a stop sentinel.
    stop_rx: Receiver<Stop>,
    /// The configuration for inshd.
    config: Config,
    /// Something to ask the editor with.
    editor: EditorHandle,
    /// Something to ask the multiplexer with.
    multiplexer: MultiplexerHandle,
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// Turns text into vectors.
    embedder: Arc<Embedder>,

    /// The agents which are running, by their chats.
    #[builder(setter(skip), default)]
    running: HashMap<i64, Running>,
    /// How hard the inference engine is to think in the next chat started in each pane.
    #[builder(setter(skip), default)]
    pending_efforts: HashMap<Uuid, Effort>,
}

impl Agents {
    /// Run the agents.
    pub fn run(&mut self) {
        log::info!("Agents running.");

        loop {
            select! {
                recv(self.stop_rx) -> _stop => {
                    break;
                }
                recv(self.calls_rx) -> call => {
                    match call {
                        Ok(call) => self.handle_call(call),
                        Err(error) => {
                            log::error!("Error receiving a call: {}", error);
                        }
                    }
                }
            }
        }

        for running in self.running.values() {
            running.stopped.store(true, Ordering::Relaxed);
            let _ = running.inbox_tx.send(Inbound::Stop);
        }
        log::info!("Agents stopping.");
    }

    /// Do what is asked.
    fn handle_call(&mut self, call: AgentsCall) {
        match call {
            AgentsCall::Say {
                chat_id,
                dir,
                pane,
                message,
                reply_tx,
            } => {
                let listening: Result<Listening, String> = self.say(chat_id, dir, pane, message);
                let _ = reply_tx.send(listening);
            }
            AgentsCall::Start {
                parent,
                prompt,
                model,
                origin,
                reply_tx,
            } => {
                let started: Result<i64, String> = self.start_sub(parent, prompt, model, origin);
                let _ = reply_tx.send(started);
            }
            AgentsCall::Stop {
                asker,
                agent,
                reply_tx,
            } => {
                let stopped: Result<(), String> = self.stop(asker, agent);
                let _ = reply_tx.send(stopped);
            }
            AgentsCall::List { asker, reply_tx } => {
                let _ = reply_tx.send(self.list(asker));
            }
            AgentsCall::Tell {
                from,
                to,
                text,
                reply_tx,
            } => {
                let told: Result<(), String> = self.tell(from, to, text);
                let _ = reply_tx.send(told);
            }
            AgentsCall::SetPendingEffort { pane, effort } => {
                self.pending_efforts.insert(pane, effort);
            }
            AgentsCall::PendingEffort { pane, reply_tx } => {
                let _ = reply_tx.send(self.pending_efforts.get(&pane).copied());
            }
            AgentsCall::Stopped { agent } => {
                // NOTE: An agent which was stopped was already let go of, and another may have been
                // started for the same chat since, which is not the one which stopped.
                if self
                    .running
                    .get(&agent)
                    .is_some_and(|running| running.stopped.load(Ordering::Relaxed))
                {
                    self.running.remove(&agent);
                }
            }
        }
    }

    /// Say something to the agent of a chat, starting the chat when there is none, and return how
    /// to hear the reply.
    fn say(
        &mut self,
        chat_id: Option<i64>,
        dir: PathBuf,
        pane: Option<Uuid>,
        message: String,
    ) -> Result<Listening, String> {
        // NOTE: A chat is started by the first thing said in it. It is named after that to begin
        // with so that it always has a name.
        let new: bool = chat_id.is_none();
        let chat_id: i64 = match chat_id {
            Some(chat_id) => chat_id,
            None => chats::create(
                &self.db_conn_pool,
                &Self::title_of(&message),
                &dir.to_string_lossy(),
            )
            .map_err(|error| format!("Failed to start the chat: {}", error))?,
        };
        // NOTE: An effort set for the next chat in a pane is only for that one, so it is let go of
        // when the pane carries on a chat which was already going instead.
        let pending: Option<Effort> = pane.and_then(|pane| self.pending_efforts.remove(&pane));
        if let (true, Some(effort)) = (new, pending) {
            if let Err(error) = chats::set_effort(&self.db_conn_pool, chat_id, Some(effort.name()))
            {
                log::error!("Failed to set the effort of the chat: {}", error);
            }
        }

        // NOTE: A chat can be carried on in another pane than it was started in, and the agent
        // which is already running for it is told so, since "this pane" means the one it is in.
        let mut moved: Option<Moved> = None;
        if let Some(running) = self.running.get(&chat_id) {
            if running.dir != dir || running.pane != pane {
                moved = Some(Moved {
                    instructions: self.instructions(chat_id, &dir, pane, running.parent),
                    dir: dir.clone(),
                    pane,
                });
            }
        }
        if let (Some(running), Some(moved)) = (self.running.get_mut(&chat_id), &moved) {
            running.dir = moved.dir.clone();
            running.pane = moved.pane;
        }

        if !self.running.contains_key(&chat_id) {
            let messages: Vec<Message> = ChatHistory::builder()
                .db_conn_pool(self.db_conn_pool.clone())
                .build()
                .messages(chat_id)?;
            self.start(
                Starting {
                    chat_id,
                    messages,
                    parent: None,
                    origin: None,
                    dir,
                    pane,
                    model: self.config.ai().model().to_string(),
                },
                Vec::new(),
            )?;
        }

        let (streamed_tx, streamed_rx): (Sender<Streamed>, Receiver<Streamed>) =
            channel::unbounded();
        self.send(
            chat_id,
            Inbound::Said {
                text: message,
                listener: streamed_tx,
                moved,
            },
        )?;

        return Ok(Listening {
            chat_id,
            new,
            streamed_rx,
        });
    }

    /// Start a subagent of an agent, and return its chat.
    fn start_sub(
        &mut self,
        parent: i64,
        prompt: String,
        model: Option<String>,
        origin: Origin,
    ) -> Result<i64, String> {
        let (dir, pane, parent_model): (PathBuf, Option<Uuid>, String) =
            match self.running.get(&parent) {
                Some(running) => (running.dir.clone(), running.pane, running.model.clone()),
                None => return Err(format!("Agent {} is not running.", parent)),
            };

        let chat_id: i64 = chats::create_sub(
            &self.db_conn_pool,
            parent,
            &Self::title_of(&prompt),
            &dir.to_string_lossy(),
            origin,
        )
        .map_err(|error| format!("Failed to start the chat of the subagent: {}", error))?;

        self.start(
            Starting {
                chat_id,
                messages: Vec::new(),
                parent: Some(parent),
                origin: Some(origin),
                dir,
                pane,
                model: model.unwrap_or(parent_model),
            },
            vec![Inbound::Told {
                from: parent,
                text: prompt,
            }],
        )?;

        return Ok(chat_id);
    }

    /// Start an agent, telling it the things to start with.
    fn start(&mut self, starting: Starting, told: Vec<Inbound>) -> Result<(), String> {
        let (inbox_tx, inbox_rx): (Sender<Inbound>, Receiver<Inbound>) = channel::unbounded();
        let (edits_tx, edits_rx): (Sender<FileEdit>, Receiver<FileEdit>) = channel::unbounded();
        let status: Arc<Mutex<AgentStatus>> = Arc::new(Mutex::new(AgentStatus::Waiting));
        let stopped: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));

        let context: ToolContext = ToolContext::builder()
            .chat_id(starting.chat_id)
            .dir(starting.dir.clone())
            .pane(starting.pane)
            .edits_tx(Some(edits_tx))
            .build();
        let toolbox: Toolbox = Toolbox::from_config(
            &self.config,
            self.editor.clone(),
            self.multiplexer.clone(),
            self.handle.clone(),
            self.db_conn_pool.clone(),
            self.embedder.clone(),
        );
        let client: AiClient = AiClient::builder()
            .base_url(self.config.ai().base_url().cloned().unwrap_or_default())
            .api_key(self.config.ai().api_key().cloned().unwrap_or_default())
            .model(starting.model.clone())
            .api(self.config.ai().api_type())
            .build();

        let instructions: Option<String> = self.instructions(
            starting.chat_id,
            &starting.dir,
            starting.pane,
            starting.parent,
        );
        let mut agent: Agent = Agent::builder()
            .chat_id(starting.chat_id)
            .model(starting.model.clone())
            .messages(starting.messages)
            .client(client)
            .instructions(instructions)
            .effort(self.config.ai().effort())
            .toolbox(Arc::new(toolbox))
            .context(context)
            .inbox_rx(inbox_rx)
            .edits_rx(edits_rx)
            .status(status.clone())
            .stopped(stopped.clone())
            .editor(self.editor.clone())
            .agents(self.handle.clone())
            .db_conn_pool(self.db_conn_pool.clone())
            .embedder(self.embedder.clone())
            .build();
        thread::Builder::new()
            .name(format!("agent-{}", starting.chat_id))
            .spawn(move || agent.run())
            .map_err(|error| format!("Failed to start the agent: {}", error))?;

        for inbound in told {
            let _ = inbox_tx.send(inbound);
        }
        self.running.insert(
            starting.chat_id,
            Running {
                inbox_tx,
                status,
                stopped,
                parent: starting.parent,
                origin: starting.origin,
                dir: starting.dir,
                pane: starting.pane,
                model: starting.model,
            },
        );

        return Ok(());
    }

    /// Stop an agent along with its subagents, as long as it is in the tree of the one asking.
    fn stop(&mut self, asker: i64, agent: i64) -> Result<(), String> {
        if !self.running.contains_key(&agent) || self.root(agent) != self.root(asker) {
            return Err(format!("There is no agent {} to stop.", agent));
        }

        // NOTE: The agents are let go of as soon as they are told to stop, so that whatever is
        // said to one of their chats after this starts a new agent rather than going to one which
        // is stopping and never replies.
        let mut stopping: Vec<i64> = vec![agent];
        let mut stopped: Vec<i64> = Vec::new();
        while let Some(agent) = stopping.pop() {
            if let Some(running) = self.running.get(&agent) {
                running.stopped.store(true, Ordering::Relaxed);
                let _ = running.inbox_tx.send(Inbound::Stop);
            }
            stopping.extend(
                self.running
                    .iter()
                    .filter(|(_, running)| running.parent == Some(agent))
                    .map(|(child, _)| *child),
            );
            stopped.push(agent);
        }
        for agent in stopped {
            self.running.remove(&agent);
        }

        return Ok(());
    }

    /// Return the agents of the tree the agent asking is in.
    fn list(&self, asker: i64) -> Vec<AgentSummary> {
        let root: i64 = self.root(asker);

        let mut summaries: Vec<AgentSummary> = self
            .running
            .iter()
            .filter(|(agent, _)| self.root(**agent) == root)
            .map(|(agent, running)| {
                let title: String = chats::get(&self.db_conn_pool, *agent)
                    .ok()
                    .flatten()
                    .map(|chat| chat.title)
                    .unwrap_or_default();
                let status: AgentStatus = running
                    .status
                    .lock()
                    .map(|status| *status)
                    .unwrap_or_default();
                AgentSummary::builder()
                    .chat_id(*agent)
                    .title(title)
                    .parent(running.parent)
                    .origin(running.origin)
                    .status(status)
                    .build()
            })
            .collect();
        summaries.sort_by_key(|summary| summary.chat_id);

        return summaries;
    }

    /// Tell an agent something from another in the same tree.
    fn tell(&mut self, from: i64, to: i64, text: String) -> Result<(), String> {
        if !self.running.contains_key(&to) || self.root(to) != self.root(from) {
            return Err(format!("There is no agent {} to tell.", to));
        }
        return self.send(to, Inbound::Told { from, text });
    }

    /// Return the agent at the top of the tree the agent is in.
    fn root(&self, mut agent: i64) -> i64 {
        while let Some(parent) = self.running.get(&agent).and_then(|running| running.parent) {
            agent = parent;
        }
        return agent;
    }

    /// Send something to an agent.
    fn send(&self, agent: i64, inbound: Inbound) -> Result<(), String> {
        let running: &Running = self
            .running
            .get(&agent)
            .ok_or_else(|| format!("Agent {} is not running.", agent))?;
        return running
            .inbox_tx
            .send(inbound)
            .map_err(|error| format!("Failed to reach agent {}: {}", agent, error));
    }

    /// Return what the inference engine is told about how to answer, for the agent.
    ///
    /// The date is said after the instructions, since the engine has no other way of knowing it
    /// and needs it to tell what is recent. Instructions which were overridden with nothing say
    /// nothing at all, the date included, since that is what overriding them with nothing is for.
    fn instructions(
        &self,
        chat_id: i64,
        dir: &Path,
        pane: Option<Uuid>,
        parent: Option<i64>,
    ) -> Option<String> {
        let instructions: String = self.config.ai().instructions()?;
        let date: String = format!("Today's date is {}.", Local::now().format("%A, %B %-d, %Y"));

        let mut about: String = format!(
            "You are agent {}, working in {}. Stay in it unless you are told otherwise.",
            chat_id,
            dir.display()
        );
        if let Some(pane) = pane {
            about.push_str(&format!(" The pane this conversation is in is {}.", pane));
        }
        // NOTE: Only Anthropic searches for the tools which were deferred. Any other engine, or one
        // configured not to defer them, is told about every tool from the start.
        if self.config.ai().api_type() == Api::Anthropic && self.config.ai().tools().defer() {
            about.push_str(
                " More tools are found by searching for them: ones for the panes, windows and \
                 sessions of the multiplexer, for other agents, for the web, for other chats, and \
                 for following edits to files.",
            );
        }
        if let Some(parent) = parent {
            about.push_str(&format!(
                " You are a subagent: agent {} started you to do what it tells you. Nobody else \
                 reads what you reply, so tell agent {} what it needs to know with \
                 message-agent, and stop once you are done.",
                parent, parent
            ));
        }

        return Some(format!("{}\n\n{}\n\n{}", instructions, about, date));
    }

    /// Return what to call a chat which starts with a message.
    fn title_of(message: &str) -> String {
        let line: &str = message.lines().next().unwrap_or_default().trim();

        if line.is_empty() {
            return "New chat".to_string();
        }

        // Counting characters rather than bytes keeps this from splitting one in half.
        return line.chars().take(TITLE_LENGTH).collect();
    }
}

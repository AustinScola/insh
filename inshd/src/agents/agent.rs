//! One agent, which replies to whatever it is told for as long as it is running.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use super::agents_call::{AgentStatus, AgentsHandle};
use super::turn_recorder::TurnRecorder;
use crate::ai_streamer::{AiStreamer, Record, Streamed};
use crate::editor::{EditorHandle, FileEdit, TextEdit};
use crate::tools::{ToolContext, Toolbox};

use ai_client::{AiClient, Effort, Message, Role, Thought, ToolDefinition};
use embedder::{Embedder, MODEL_ID};
use insh_db::{chats, turns, DbConnPool};

use crossbeam::channel::{self, select, Receiver, Sender};
use serde_json::{json, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// The role recorded for what the person using insh, or another agent, says.
const USER: &str = "user";

/// The role recorded for what the inference engine says.
const ASSISTANT: &str = "assistant";

/// The most characters an agent keeps of what has been said, which is well within what an
/// inference engine can be told at once.
///
/// NOTE: An agent which goes on for long enough, like one watching edits, would otherwise come to
/// have more than the engine takes, after which every reply would fail.
const MAX_CHARACTERS: usize = 400_000;

/// Where an agent is working, once it is somewhere else than it was.
pub struct Moved {
    /// The working directory.
    pub dir: PathBuf,
    /// The pane.
    pub pane: Option<Uuid>,
    /// What the inference engine is told about how to answer, which says where the agent is.
    pub instructions: Option<String>,
}

/// Something an agent is told.
pub enum Inbound {
    /// A person said something.
    Said {
        /// What was said.
        text: String,
        /// Where to send the pieces of the reply to it.
        listener: Sender<Streamed>,
        /// Where the agent is working now, when it is somewhere else than it was.
        moved: Option<Moved>,
    },
    /// Another agent said something.
    Told {
        /// The chat of the other agent.
        from: i64,
        /// What it said.
        text: String,
    },
    /// Stop.
    Stop,
}

/// What an agent is to reply to next.
#[derive(Default)]
struct Turn {
    /// What it was told, in the order it was told it.
    said: Vec<String>,
    /// The edits people made, in the order they made them.
    edits: Vec<FileEdit>,
    /// Where to send the pieces of the reply.
    listeners: Vec<Sender<Streamed>>,
    /// Where the agent is working now, when it is somewhere else than it was.
    moved: Option<Moved>,
    /// Whether to stop.
    stop: bool,
}

impl Turn {
    /// Return what the agent is told, the way the inference engine is told it.
    fn text(&self) -> String {
        let mut parts: Vec<String> = self.said.clone();

        if !self.edits.is_empty() {
            let mut edited: String = String::from("The user edited:");
            for edit in &self.edits {
                for made in &edit.edits {
                    let (verb, at, text) = match made {
                        TextEdit::Inserted { at, text } => ("put in", at, text),
                        TextEdit::Removed { at, text } => ("took out", at, text),
                    };
                    edited.push_str(&format!(
                        "\n- {}: {} {:?} at line {} column {}",
                        edit.path.display(),
                        verb,
                        text,
                        at.line + 1,
                        at.column + 1
                    ));
                }
            }
            parts.push(edited);
        }

        return parts.join("\n\n");
    }
}

/// One agent, which replies to whatever it is told for as long as it is running.
#[derive(TypedBuilder)]
pub struct Agent {
    /// The chat of the agent.
    chat_id: i64,
    /// What the agent has been told and replied so far.
    messages: Vec<Message>,
    /// The model of the agent.
    model: String,
    /// A client for the inference engine.
    client: AiClient,
    /// What the inference engine is told about how to answer.
    instructions: Option<String>,
    /// How hard the inference engine thinks when the chat does not say, or nothing to leave it up
    /// to the engine.
    #[builder(default)]
    effort: Option<Effort>,
    /// The tools the agent can use.
    toolbox: Arc<Toolbox>,
    /// What the tools know about the agent.
    context: ToolContext,
    /// A receiver of what the agent is told.
    inbox_rx: Receiver<Inbound>,
    /// A receiver of the edits people make to files the agent is subscribed to.
    edits_rx: Receiver<FileEdit>,
    /// What the agent is doing.
    status: Arc<Mutex<AgentStatus>>,
    /// Whether the agent has been stopped.
    stopped: Arc<AtomicBool>,
    /// Something to ask the editor with.
    editor: EditorHandle,
    /// Something to ask the agents with.
    agents: AgentsHandle,
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// Turns text into vectors.
    embedder: Arc<Embedder>,
}

impl Agent {
    /// Run the agent until it is stopped.
    pub fn run(&mut self) {
        log::info!("Agent {} running.", self.chat_id);

        loop {
            let mut turn: Turn = self.wait();
            if turn.stop || self.stopped.load(Ordering::Relaxed) {
                break;
            }
            if let Some(moved) = turn.moved.take() {
                self.context.moved(moved.dir, moved.pane);
                self.instructions = moved.instructions;
            }
            self.reply(turn);
        }

        self.editor.release(self.chat_id);
        self.agents.stopped(self.chat_id);
        log::info!("Agent {} stopped.", self.chat_id);
    }

    /// Wait for something to reply to, and return everything there is to reply to.
    ///
    /// NOTE: Whatever comes in while the agent is replying piles up, and is all replied to in the
    /// one turn after, which is what lets an agent watching edits take them as they come rather
    /// than one at a time.
    fn wait(&mut self) -> Turn {
        let mut turn: Turn = Turn::default();

        select! {
            recv(self.inbox_rx) -> inbound => match inbound {
                Ok(inbound) => Self::take(&mut turn, inbound),
                Err(_) => turn.stop = true,
            },
            recv(self.edits_rx) -> edit => match edit {
                Ok(edit) => turn.edits.push(edit),
                Err(_) => turn.stop = true,
            },
        }

        for inbound in self.inbox_rx.try_iter() {
            Self::take(&mut turn, inbound);
        }
        turn.edits.extend(self.edits_rx.try_iter());

        return turn;
    }

    /// Take what the agent was told as part of the turn.
    fn take(turn: &mut Turn, inbound: Inbound) {
        match inbound {
            Inbound::Said {
                text,
                listener,
                moved,
            } => {
                turn.said.push(text);
                turn.listeners.push(listener);
                if moved.is_some() {
                    turn.moved = moved;
                }
            }
            Inbound::Told { from, text } => {
                turn.said.push(format!("Agent {} says:\n{}", from, text));
            }
            Inbound::Stop => turn.stop = true,
        }
    }

    /// Reply to the turn.
    fn reply(&mut self, turn: Turn) {
        let text: String = turn.text();
        if text.is_empty() {
            return;
        }
        self.set_status(AgentStatus::Working);

        // NOTE: What was said is recorded before the reply is asked for, so that it is not lost if
        // the inference engine never answers.
        let said: Option<i64> =
            match chats::add_message(&self.db_conn_pool, self.chat_id, USER, &text) {
                Ok(id) => {
                    self.embed(id, &text);
                    Some(id)
                }
                Err(error) => {
                    log::error!("Failed to record what was said: {}", error);
                    None
                }
            };
        self.messages
            .push(Message::builder().role(Role::User).content(text).build());
        Self::forget(&mut self.messages, MAX_CHARACTERS);

        let (results_tx, results_rx): (Sender<Streamed>, Receiver<Streamed>) = channel::unbounded();
        let recorder: Option<Box<dyn Record>> = said
            .and_then(|said| self.recorder(said))
            .map(|recorder| Box::new(recorder) as Box<dyn Record>);
        let mut streamer: AiStreamer = AiStreamer::builder()
            .results_tx(results_tx)
            .toolbox(self.toolbox.clone())
            .context(self.context.clone())
            .stopped(self.stopped.clone())
            .recorder(recorder)
            .effort(self.effort())
            .build();
        let client: AiClient = self.client.clone();
        let messages: Vec<Message> = self.messages.clone();
        let instructions: Option<String> = self.instructions.clone();
        let handle: JoinHandle<Vec<Message>> = thread::Builder::new()
            .name(format!("ai-streamer-{}", self.chat_id))
            .spawn(move || streamer.run(client, messages, instructions))
            .unwrap();

        // NOTE: Whoever is listening may go away, and the reply goes on all the same.
        let mut reply: String = String::new();
        for streamed in results_rx.iter() {
            reply.push_str(&streamed.delta);
            for listener in &turn.listeners {
                let _ = listener.send(streamed.clone());
            }
        }

        match handle.join() {
            Ok(messages) => self.messages = messages,
            Err(_) => log::error!("The reply of agent {} panicked.", self.chat_id),
        }

        if !reply.is_empty() {
            match chats::add_message(&self.db_conn_pool, self.chat_id, ASSISTANT, &reply) {
                Ok(id) => self.embed(id, &reply),
                Err(error) => log::error!("Failed to record the reply: {}", error),
            }
        }
        self.set_status(AgentStatus::Waiting);
    }

    /// Return how hard the inference engine thinks, which is what the chat says, or what the agent
    /// was configured with when it says nothing.
    ///
    /// NOTE: It is read for every turn, since it can be changed between them.
    fn effort(&self) -> Option<Effort> {
        let chat: Option<Effort> = match chats::effort(&self.db_conn_pool, self.chat_id) {
            Ok(effort) => effort.as_deref().and_then(Effort::of_name),
            Err(error) => {
                log::error!("Failed to read the effort of the chat: {}", error);
                None
            }
        };
        return chat.or(self.effort);
    }

    /// Return what takes note of each request the reply to what was said takes, once the turn has
    /// been started.
    fn recorder(&self, said: i64) -> Option<TurnRecorder> {
        let tools: Value = Value::Array(
            self.toolbox
                .definitions()
                .into_iter()
                .map(|definition: ToolDefinition| {
                    json!({
                        "name": definition.name,
                        "description": definition.description,
                        "input_schema": definition.input_schema,
                    })
                })
                .collect(),
        );

        let turn_id: i64 = match turns::start(
            &self.db_conn_pool,
            self.chat_id,
            said,
            &self.model,
            self.instructions.as_deref(),
            &tools,
        ) {
            Ok(turn_id) => turn_id,
            Err(error) => {
                log::error!("Failed to record the turn: {}", error);
                return None;
            }
        };

        return Some(
            TurnRecorder::builder()
                .turn_id(turn_id)
                .db_conn_pool(self.db_conn_pool.clone())
                .build(),
        );
    }

    /// Forget the oldest of what has been said until what is left has at most so many characters.
    ///
    /// What is forgotten always ends just before something which was said rather than what came
    /// of a tool, since an engine refuses what came of a tool it is not told it asked for. The last
    /// thing said is always kept.
    fn forget(messages: &mut Vec<Message>, limit: usize) {
        let sizes: Vec<usize> = messages.iter().map(Self::size).collect();
        let mut total: usize = sizes.iter().sum();

        let mut start: usize = 0;
        while total > limit {
            let next: Option<usize> = (start + 1..messages.len()).find(|index| {
                let message: &Message = &messages[*index];
                message.role == Role::User && message.tool_results.is_empty()
            });
            match next {
                Some(next) => {
                    total -= sizes[start..next].iter().sum::<usize>();
                    start = next;
                }
                None => break,
            }
        }

        messages.drain(..start);
    }

    /// Return about how many characters a message comes to.
    fn size(message: &Message) -> usize {
        let thoughts: usize = message
            .thoughts
            .iter()
            .map(|thought| match thought {
                Thought::Thinking { text, signature } => text.len() + signature.len(),
                Thought::Redacted { data } => data.len(),
            })
            .sum();
        let calls: usize = message
            .tool_calls
            .iter()
            .map(|call| call.name.len() + call.input.to_string().len())
            .sum();
        let used: usize = message
            .server_tool_uses
            .iter()
            .map(|used| used.input.to_string().len() + used.result.to_string().len())
            .sum();
        let results: usize = message
            .tool_results
            .iter()
            .map(|result| result.content.len())
            .sum();
        return message.content.len() + thoughts + used + calls + results;
    }

    /// Take note of what the agent is doing.
    fn set_status(&self, status: AgentStatus) {
        if let Ok(mut set) = self.status.lock() {
            *set = status;
        }
    }

    /// Record the vector of a message.
    ///
    /// Failing to do this only costs the message being findable by meaning, so it is logged rather
    /// than passed on.
    fn embed(&self, message_id: i64, content: &str) {
        let embedding: Vec<f32> = self.embedder.embed_one(content);

        if let Err(error) =
            chats::set_embedding(&self.db_conn_pool, message_id, &embedding, MODEL_ID)
        {
            log::error!("Failed to record the vector of a message: {}", error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use insh_api::Position;

    /// The oldest of what was said is forgotten, never leaving what came of a tool without the
    /// call to it, and never forgetting the last thing said.
    #[test]
    fn test_forget() {
        let said = |text: &str| Message::builder().role(Role::User).content(text).build();
        let replied = |text: &str| {
            Message::builder()
                .role(Role::Assistant)
                .content(text)
                .build()
        };
        let result = |text: &str| {
            Message::builder()
                .role(Role::User)
                .tool_results(vec![ai_client::ToolResult::builder()
                    .id("1")
                    .content(text)
                    .build()])
                .build()
        };
        let mut messages: Vec<Message> = vec![
            said("aaaa"),
            replied("bbbb"),
            result("cccc"),
            replied("dddd"),
            said("eeee"),
            replied("ffff"),
            said("gggg"),
        ];

        Agent::forget(&mut messages, 12);
        assert_eq!(
            messages
                .iter()
                .map(|message| Agent::size(message))
                .sum::<usize>(),
            12
        );
        assert_eq!(messages[0].content, "eeee");

        Agent::forget(&mut messages, 0);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, "gggg");
    }

    /// What a turn is told puts what was said first and the edits after.
    #[test]
    fn test_turn_text() {
        let turn: Turn = Turn {
            said: vec![String::from("Agent 1 says:\nwatch")],
            edits: vec![FileEdit::builder()
                .path(PathBuf::from("/a.rs"))
                .edits(vec![
                    TextEdit::Inserted {
                        at: Position::new(0, 3),
                        text: String::from("x"),
                    },
                    TextEdit::Removed {
                        at: Position::new(1, 0),
                        text: String::from("y"),
                    },
                ])
                .build()],
            listeners: Vec::new(),
            moved: None,
            stop: false,
        };

        assert_eq!(
            turn.text(),
            "Agent 1 says:\nwatch\n\nThe user edited:\n- /a.rs: put in \"x\" at line 1 column 4\n- /a.rs: took out \"y\" at line 2 column 1"
        );
    }
}

//! Handles requests to say something in a chat.
use std::time::Duration;

use crate::agents::{AgentsHandle, Listening};
use crate::ai_streamer::Streamed;
use crate::chat_command::{ChatCommand, Doing};
use crate::chat_usage::ChatTally;
use crate::config::Config;

use ai_client::{AiClient, Block, ChatOptions, Message, Role};
use insh_api::{
    ChatRequestParams, ChatResponseParams, ChatUsage, ResponseParams, ResponseParamsAndLast,
};
use insh_db::{chats, DbConnPool};

use crossbeam::channel::Receiver;

/// The role recorded for what the inference engine says.
const ASSISTANT: &str = "assistant";

/// The most tokens a name is allowed to be.
///
/// A name is a handful of words, and a cap this low keeps a model which would rather explain
/// itself from writing a paragraph.
const NAME_MAX_TOKENS: usize = 24;

/// The most characters of a name to keep.
const NAME_LENGTH: usize = 60;

/// What the inference engine is told when it is asked to name a chat.
const NAME_INSTRUCTIONS: &str = "You name conversations. Reply with a short title of at most six \
     words for the conversation so far. Reply with the title and nothing else: no quotes, no \
     punctuation at the end, and no explanation.";

/// What the inference engine is asked in order to name a chat.
const NAME_REQUEST: &str = "Give this conversation a title.";

/// Handles a request to say something in a chat.
///
/// NOTE: What is said goes to the agent of the chat, which is what replies. This only passes the
/// reply on, so the agent goes on with it even once nothing is waiting for it.
pub struct Chat {
    /// Which chat the reply is in, once there is one.
    ///
    /// A chat which could not be started has none, and saying so is what keeps a failure from
    /// being taken for a chat which the next thing said could go in.
    chat_id: Option<i64>,
    /// A receiver for the pieces of the reply.
    results_rx: Option<Receiver<Streamed>>,
    /// What went wrong before the reply could be asked for, if anything did.
    failure: Option<String>,
    /// What to say in answer to a command, when what was typed was one.
    answer: Option<String>,
    /// If the reply is over.
    done: bool,
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// A client to ask for a name with, once there is a whole exchange to name.
    ///
    /// This is only set for a chat which was started by this request, since one which was already
    /// going has a name.
    namer: Option<AiClient>,
    /// What the chat came to before this reply, once it is known.
    tally: Option<ChatTally>,
    /// The model which replies.
    model: String,
}

impl Chat {
    /// Say something in a chat and start streaming the reply.
    pub fn run(
        params: &ChatRequestParams,
        config: Config,
        db_conn_pool: &DbConnPool,
        agents: AgentsHandle,
    ) -> Self {
        let mut chat = Self {
            chat_id: params.chat_id(),
            results_rx: None,
            failure: None,
            answer: None,
            done: false,
            db_conn_pool: db_conn_pool.clone(),
            namer: None,
            tally: None,
            model: config.ai().model().to_string(),
        };

        if let Err(failure) = chat.start(params, config, agents) {
            chat.failure = Some(failure);
        }

        return chat;
    }

    /// Say what was said to the agent of the chat.
    fn start(
        &mut self,
        params: &ChatRequestParams,
        config: Config,
        agents: AgentsHandle,
    ) -> Result<(), String> {
        if !config.ai().configured() {
            return Err("No AI inference engine is configured.".to_string());
        }

        // NOTE: What the chat came to is read before anything is said, so that none of this reply
        // is in it yet. Failing to read it only costs saying what the chat came to.
        if let Some(chat_id) = params.chat_id() {
            match ChatTally::read(&self.db_conn_pool, chat_id) {
                Ok(tally) => self.tally = Some(tally),
                Err(error) => log::error!("{}", error),
            }
        }

        // NOTE: A command is done here and answered straight away. Neither it nor the answer is
        // said to the agent or kept with the chat.
        if let Some(command) = ChatCommand::parse(params.message()) {
            let doing: Doing = Doing::builder()
                .chat_id(params.chat_id())
                .tally(self.tally.as_ref())
                .pane(params.pane().copied())
                .configured(config.ai().effort())
                .db_conn_pool(&self.db_conn_pool)
                .agents(&agents)
                .build();
            self.answer = Some(match command {
                Ok(command) => command.run(&doing),
                Err(usage) => usage,
            });
            return Ok(());
        }

        let listening: Listening = agents.say(
            params.chat_id(),
            params.dir().to_path_buf(),
            params.pane().copied(),
            params.message().to_string(),
        )?;

        self.chat_id = Some(listening.chat_id);
        // A chat which this started has come to nothing before this reply.
        if self.tally.is_none() && listening.new {
            self.tally = Some(ChatTally::default());
        }
        self.results_rx = Some(listening.streamed_rx);
        if listening.new {
            self.namer = Some(
                AiClient::builder()
                    .base_url(config.ai().base_url().cloned().unwrap_or_default())
                    .api_key(config.ai().api_key().cloned().unwrap_or_default())
                    .model(config.ai().model())
                    .api(config.ai().api_type())
                    .build()
                    .with_max_tokens(NAME_MAX_TOKENS),
            );
        }

        return Ok(());
    }

    /// Return the conversation so far, for the inference engine to name.
    fn messages(&self) -> Result<Vec<Message>, String> {
        let chat_id: i64 = self
            .chat_id
            .ok_or_else(|| "There is no chat to read.".to_string())?;

        let messages = chats::messages(&self.db_conn_pool, chat_id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?;

        return Ok(messages
            .into_iter()
            .map(|message| {
                let role: Role = match message.role.as_str() {
                    ASSISTANT => Role::Assistant,
                    _ => Role::User,
                };
                Message::builder()
                    .role(role)
                    .blocks(vec![Block::Text(message.content)])
                    .build()
            })
            .collect());
    }

    /// Ask the inference engine what the chat should be called, and record what it says.
    ///
    /// This happens after the reply has been sent on, so it costs the person nothing but the
    /// tokens. Failing only leaves the chat named after the first thing said in it, which is what
    /// it was called already, so it is logged rather than passed on.
    fn name_chat(&mut self) {
        let namer: AiClient = match self.namer.take() {
            Some(namer) => namer,
            None => return,
        };
        let chat_id: i64 = match self.chat_id {
            Some(chat_id) => chat_id,
            None => return,
        };

        let mut messages: Vec<Message> = match self.messages() {
            Ok(messages) => messages,
            Err(error) => {
                log::error!("Failed to read the chat to name it: {}", error);
                return;
            }
        };
        messages.push(
            Message::builder()
                .role(Role::User)
                .blocks(vec![Block::Text(NAME_REQUEST.to_string())])
                .build(),
        );

        let options: ChatOptions = ChatOptions::builder()
            .messages(messages)
            .instructions(Some(NAME_INSTRUCTIONS.to_string()))
            .build();

        let name: String = match namer.complete(options) {
            Ok(name) => name,
            Err(error) => {
                log::error!("Failed to ask for a name for the chat: {}", error);
                return;
            }
        };

        // A model which was asked for a title and wrote a sentence anyway is not allowed to make
        // the list of chats unreadable.
        let name: String = name.trim().trim_matches('"').trim().to_string();
        let name: String = match name.lines().next() {
            Some(line) if !line.is_empty() => line.chars().take(NAME_LENGTH).collect(),
            _ => return,
        };

        if let Err(error) = chats::rename(&self.db_conn_pool, chat_id, &name) {
            log::error!("Failed to name the chat: {}", error);
        }
    }

    /// Return the parameters of a response carrying a piece of the reply.
    fn response_params(&self, streamed: Streamed) -> ResponseParams {
        let usage: Option<ChatUsage> = self.tally.as_ref().map(|tally| {
            tally.with(
                &self.model,
                &streamed.usage,
                streamed.context,
                streamed.duration,
            )
        });

        return ResponseParams::Chat(
            ChatResponseParams::builder()
                .chat_id(self.chat_id)
                .delta(streamed.delta)
                .usage(usage)
                .thinking(streamed.thinking)
                .activity(streamed.activity)
                .duration(streamed.duration)
                .error(streamed.error)
                .build(),
        );
    }
}

impl Iterator for Chat {
    type Item = ResponseParamsAndLast;

    fn next(&mut self) -> Option<ResponseParamsAndLast> {
        if self.done {
            // Asking what the chat should be called is a request of its own and waiting on it
            // holds up whatever is waiting on this. It is left until here, which is after the
            // last piece of the reply has gone out, so that it costs the person nothing but the
            // tokens.
            self.name_chat();
            return None;
        }

        // Nothing was ever asked for, so the only thing to say is why.
        if let Some(failure) = self.failure.take() {
            self.done = true;
            return Some(
                ResponseParamsAndLast::builder()
                    .response_params(
                        self.response_params(
                            Streamed::builder()
                                .duration(Duration::ZERO)
                                .error(Some(failure))
                                .build(),
                        ),
                    )
                    .last(true)
                    .build(),
            );
        }

        if let Some(answer) = self.answer.take() {
            self.done = true;
            return Some(
                ResponseParamsAndLast::builder()
                    .response_params(
                        self.response_params(
                            Streamed::builder()
                                .delta(answer)
                                .duration(Duration::ZERO)
                                .build(),
                        ),
                    )
                    .last(true)
                    .build(),
            );
        }

        let results_rx: &Receiver<Streamed> = self.results_rx.as_ref()?;

        let streamed: Streamed = match results_rx.recv() {
            Ok(streamed) => streamed,
            Err(error) => {
                log::error!("Failed to receive a piece of the reply: {}", error);
                self.done = true;
                return Some(
                    ResponseParamsAndLast::builder()
                        .response_params(
                            self.response_params(
                                Streamed::builder()
                                    .duration(Duration::ZERO)
                                    .error(Some(error.to_string()))
                                    .build(),
                            ),
                        )
                        .last(true)
                        .build(),
                );
            }
        };

        if streamed.done {
            self.done = true;
        }

        return Some(
            ResponseParamsAndLast::builder()
                .last(streamed.done)
                .response_params(self.response_params(streamed))
                .build(),
        );
    }
}

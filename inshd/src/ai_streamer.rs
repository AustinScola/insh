//! Streams a reply from an AI inference engine.

use std::cell::Cell;
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::tools::{Called, ToolContext, Toolbox};

use ai_client::{
    AiClient, Block, ChatOptions, ChatStream, Chunk, Effort, Message, Role, ToolCall, ToolChoice,
    ToolDefinition, ToolResult, Usage,
};

use crossbeam::channel::Sender;
use typed_builder::TypedBuilder;

/// How often the text which has arrived is passed on.
///
/// A reply arrives a few characters at a time, which is far more often than the screen can be
/// drawn, so the pieces are gathered up and sent on at a rate which is worth waking the client for.
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

/// The most times the engine is allowed to use tools in one reply.
///
/// An engine which keeps asking for tools would otherwise never answer. Once it has used this
/// many it is asked again without being allowed any more, so that it answers with what it has.
const MAX_TOOL_ROUNDS: usize = 100;

/// What goes between the text the engine wrote before using a tool and the text it wrote after.
const ROUND_SEPARATOR: &str = "\n\n";

/// A piece of a reply.
#[derive(Clone, TypedBuilder)]
pub struct Streamed {
    /// The text which arrived since the last piece.
    #[builder(default)]
    pub delta: String,
    /// How many tokens the reply has come to, as far as the engine has said.
    #[builder(default)]
    pub usage: Usage,
    /// How many tokens the conversation is now, once the engine has said.
    #[builder(default)]
    pub context: Option<usize>,
    /// How long the reply has been coming.
    pub duration: Duration,
    /// Whether the engine is thinking rather than answering.
    #[builder(default)]
    pub thinking: bool,
    /// What the engine is doing other than thinking or answering, like searching the web.
    #[builder(default)]
    pub activity: Option<String>,
    /// Whether the reply is over.
    #[builder(default)]
    pub done: bool,
    /// What went wrong, if anything did.
    #[builder(default)]
    pub error: Option<String>,
}

/// Takes note of each request a reply takes as it is made, so that everything about a reply is
/// kept.
pub trait Record: Send {
    /// Take note of the reply to a request, along with how many tokens it came to and how long it
    /// took.
    fn round(&self, reply: &Message, usage: &Usage, duration: Duration);

    /// Take note of what came of the tools the last request asked for.
    fn results(&self, called: &[Called]);

    /// Take note that the reply failed.
    fn failed(&self, error: &str);
}

/// How a reply which can take several requests to the engine is going.
struct Progress {
    /// When the reply was asked for.
    started: Instant,
    /// How many tokens the requests which are over came to.
    usage: Usage,
    /// How many tokens the conversation is now, which is what was sent with the latest request
    /// and what has come back from it, once the engine has said.
    context: Option<usize>,
    /// Whether any of the answer has been passed on yet.
    said: bool,
}

impl Progress {
    /// Return how many tokens the reply has come to, counting the request which is going.
    fn usage(&self, going: &Usage) -> Usage {
        let mut usage: Usage = self.usage;
        usage.add(going);
        return usage;
    }
}

/// Streams a reply from an AI inference engine.
#[derive(TypedBuilder)]
pub struct AiStreamer {
    /// A sender for the pieces of the reply.
    results_tx: Sender<Streamed>,
    /// The tools which the engine can use.
    #[builder(default)]
    toolbox: Arc<Toolbox>,
    /// What the tools know about the agent using them.
    context: ToolContext,
    /// How hard the engine thinks, or nothing to leave it up to the engine.
    #[builder(default)]
    effort: Option<Effort>,
    /// Whether the agent the reply is for has been stopped.
    #[builder(default)]
    stopped: Arc<AtomicBool>,
    /// What takes note of each request the reply takes.
    #[builder(default)]
    recorder: Option<Box<dyn Record>>,
    /// Whether nothing is waiting for the reply any more.
    ///
    /// A reply which uses tools can take several requests to the engine and the tools, all of
    /// which cost something, so none of them are made once nobody is going to see what comes of
    /// them.
    #[builder(default, setter(skip))]
    abandoned: Cell<bool>,
}

impl AiStreamer {
    /// Stream a reply to a conversation, and return the conversation with the reply in it.
    ///
    /// When the engine asks to use tools, they are used and it is asked again with what came of
    /// them, until it answers without asking for any. The text of every one of those requests is
    /// the reply.
    pub fn run(
        &mut self,
        client: AiClient,
        mut messages: Vec<Message>,
        instructions: Option<String>,
    ) -> Vec<Message> {
        let mut progress: Progress = Progress {
            started: Instant::now(),
            usage: Usage::default(),
            context: None,
            said: false,
        };
        let tools: Vec<ToolDefinition> = self.toolbox.definitions();

        for round in 0..=MAX_TOOL_ROUNDS {
            if self.gone() {
                return messages;
            }

            let tool_choice: ToolChoice = match round < MAX_TOOL_ROUNDS {
                true => ToolChoice::Auto,
                false => ToolChoice::None,
            };
            let options: ChatOptions = ChatOptions::builder()
                .messages(messages.clone())
                .instructions(instructions.clone())
                .tools(tools.clone())
                .tool_choice(tool_choice)
                .effort(self.effort)
                .build();

            let asked: Instant = Instant::now();
            let (reply, usage): (Message, Usage) =
                match self.stream(&client, options, &mut progress) {
                    Some(streamed) => streamed,
                    None => return messages,
                };
            if let Some(recorder) = &self.recorder {
                recorder.round(&reply, &usage, asked.elapsed());
            }

            let calls: Vec<ToolCall> = reply.tool_calls();
            if calls.is_empty() {
                messages.push(reply);
                break;
            }

            self.send(
                Streamed::builder()
                    .usage(progress.usage)
                    .context(progress.context)
                    .duration(progress.started.elapsed())
                    .activity(self.toolbox.activity(&calls))
                    .build(),
            );
            if self.gone() {
                return messages;
            }
            let called: Vec<Called> = self.toolbox.call_all(&calls, &self.context);
            if let Some(recorder) = &self.recorder {
                recorder.results(&called);
            }
            let results: Vec<ToolResult> = called.into_iter().map(|called| called.result).collect();

            messages.push(reply);
            messages.push(
                Message::builder()
                    .role(Role::User)
                    .blocks(results.into_iter().map(Block::ToolResult).collect())
                    .build(),
            );
        }

        self.send(
            Streamed::builder()
                .usage(progress.usage)
                .context(progress.context)
                .duration(progress.started.elapsed())
                .done(true)
                .build(),
        );
        return messages;
    }

    /// Return whether nothing is waiting for the reply any more, or the agent has been stopped.
    fn gone(&self) -> bool {
        return self.abandoned.get() || self.stopped.load(Ordering::Relaxed);
    }

    /// Stream one request's worth of the reply, and return all of it once it is over, along with
    /// how many tokens it came to.
    ///
    /// When it fails, the failure is passed on as the end of the reply and nothing is returned.
    fn stream(
        &self,
        client: &AiClient,
        options: ChatOptions,
        progress: &mut Progress,
    ) -> Option<(Message, Usage)> {
        let mut stream: ChatStream = match client.chat(options) {
            Ok(stream) => stream,
            Err(error) => {
                log::error!("Failed to ask for a reply: {}", error);
                self.fail(&error.to_string());
                self.send(
                    Streamed::builder()
                        .usage(progress.usage)
                        .context(progress.context)
                        .duration(progress.started.elapsed())
                        .done(true)
                        .error(Some(error.to_string()))
                        .build(),
                );
                return None;
            }
        };

        let mut usage: Usage = Usage::default();
        let mut delta: String = String::new();
        let mut sent_at: Instant = Instant::now();
        let mut said: bool = false;

        for chunk in stream.by_ref() {
            // Dropping the stream hangs up on the engine, which stops it writing the rest.
            if self.gone() {
                return None;
            }

            match chunk {
                Ok(Chunk::Text(text)) => {
                    // Text which comes after a tool was used is kept apart from the text which
                    // came before it.
                    if !said && progress.said {
                        delta.push_str(ROUND_SEPARATOR);
                    }
                    said = true;

                    // The engine has stopped thinking, since this is the answer.
                    delta.push_str(&text);
                    if sent_at.elapsed() >= UPDATE_INTERVAL {
                        self.send(
                            Streamed::builder()
                                .delta(mem::take(&mut delta))
                                .usage(progress.usage(&usage))
                                .context(progress.context)
                                .duration(progress.started.elapsed())
                                .build(),
                        );
                        sent_at = Instant::now();
                    }
                }
                Ok(Chunk::Thinking(_)) => {
                    // Nothing of the thinking is shown, but how long it has been going is, so a
                    // reply which is all thinking still ticks along rather than sitting still.
                    if sent_at.elapsed() >= UPDATE_INTERVAL {
                        self.send(
                            Streamed::builder()
                                .delta(mem::take(&mut delta))
                                .usage(progress.usage(&usage))
                                .context(progress.context)
                                .duration(progress.started.elapsed())
                                .thinking(true)
                                .build(),
                        );
                        sent_at = Instant::now();
                    }
                }
                Ok(Chunk::Usage(said)) => {
                    usage = said;
                    // The engine says what was sent before it writes anything, so this is how big
                    // the conversation is from the start of each request.
                    if let Some(input) = said.input {
                        progress.context = Some(
                            input
                                + said.cache_write.unwrap_or(0)
                                + said.cache_read.unwrap_or(0)
                                + said.output.unwrap_or(0),
                        );
                    }
                }
                Ok(Chunk::Done) => break,
                Err(error) => {
                    // Whatever arrived before the error is still worth keeping, so it is sent
                    // along with it rather than thrown away.
                    log::error!("Failed to stream a reply: {}", error);
                    self.fail(&error.to_string());
                    self.send(
                        Streamed::builder()
                            .delta(delta)
                            .usage(progress.usage(&usage))
                            .context(progress.context)
                            .duration(progress.started.elapsed())
                            .done(true)
                            .error(Some(error.to_string()))
                            .build(),
                    );
                    return None;
                }
            }
        }

        progress.usage = progress.usage(&usage);
        progress.said |= said;

        if !delta.is_empty() {
            self.send(
                Streamed::builder()
                    .delta(delta)
                    .usage(progress.usage)
                    .context(progress.context)
                    .duration(progress.started.elapsed())
                    .build(),
            );
        }

        return Some((stream.into_reply(), usage));
    }

    /// Take note that the reply failed.
    fn fail(&self, error: &str) {
        if let Some(recorder) = &self.recorder {
            recorder.failed(error);
        }
    }

    /// Pass a piece of the reply on, taking note when nothing is waiting for it any more.
    fn send(&self, streamed: Streamed) {
        if self.abandoned.get() {
            return;
        }

        if self.results_tx.send(streamed).is_err() {
            log::info!("Stopped a reply since nothing is waiting for it any more.");
            self.abandoned.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crossbeam::channel::{self, Receiver};

    /// Once nothing is waiting for the reply, the streamer takes note so that it stops.
    #[test]
    fn test_a_reply_nobody_is_waiting_for_is_abandoned() {
        let (results_tx, results_rx): (Sender<Streamed>, Receiver<Streamed>) = channel::unbounded();
        let streamer: AiStreamer = AiStreamer::builder()
            .results_tx(results_tx)
            .context(
                ToolContext::builder()
                    .chat_id(1)
                    .dir(std::path::PathBuf::from("/"))
                    .build(),
            )
            .build();

        streamer.send(Streamed::builder().duration(Duration::ZERO).build());
        assert!(!streamer.abandoned.get());

        drop(results_rx);
        streamer.send(Streamed::builder().duration(Duration::ZERO).build());
        assert!(streamer.abandoned.get());
    }
}

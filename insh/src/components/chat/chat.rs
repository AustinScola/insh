//! Contains the [`Chat`] component.

/// The words for a model which is thinking before it answers.
///
/// Which one a reply gets is picked from the request it is to, so it is the same word for the whole
/// of that reply and a different one for the next.
const THINKING_WORDS: [&str; 12] = [
    "Cogitating",
    "Pondering",
    "Ruminating",
    "Musing",
    "Deliberating",
    "Percolating",
    "Mulling",
    "Noodling",
    "Puzzling",
    "Chewing",
    "Brooding",
    "Reckoning",
];

/// Contains the [`Props`] struct.
mod props {
    use std::path::PathBuf;

    use rend::Size;
    use typed_builder::TypedBuilder;
    use uuid::Uuid;

    /// The properties of the chat.
    #[derive(TypedBuilder)]
    pub struct Props {
        /// The directory the chat is about.
        pub dir: PathBuf,
        /// The size of the chat.
        pub size: Size,
        /// What to say to start with.
        #[builder(default)]
        pub prompt: Option<String>,
        /// Whether to say what to start with once there is an inference engine to say it to,
        /// rather than waiting for enter to be pressed.
        #[builder(default)]
        pub send: bool,
        /// The pane the chat is in.
        #[builder(default)]
        pub pane: Option<Uuid>,
    }
}
pub use props::Props;

/// Contains the [`Chat`] component.
mod chat {
    use std::ops::Range;

    use super::super::{
        Input, InputEffect, InputEvent, InputProps, Transcript, TranscriptEffect, TranscriptEvent,
    };
    use super::{Action, Effect, Props, State};
    use crate::color::Color;
    use crate::components::common::{
        Footer, FooterInfo, FooterProps, Hover, PaneContentsEvent as Event,
    };
    use crate::stateful::Stateful;

    use insh_api::{
        AiStatusRequestParams, ChatRequestParams, ChatRole, GetChatRequestParams, Request,
        RequestParams, Response, ResponseParams,
    };
    use rend::{Fabric, Location, Size, Yarn};
    use term::{Key, KeyEvent, KeyMods, TermEvent};
    use til::Component;

    /// The most of the room which what is being typed is allowed to take.
    ///
    /// The box grows as a long message wraps, but what has been said is the reason to be here, so
    /// it never gives up more than this much of the screen to it.
    const MAX_INPUT_SHARE: usize = 2;

    /// What is shown when there is nothing to talk to.
    const NOT_CONFIGURED: &str = "Inshie has no inference engine configured.";

    /// A chat with an AI inference engine.
    pub struct Chat {
        /// The state of the chat.
        state: State,
        /// What has been said.
        transcript: Transcript,
        /// The box which what to say is typed into.
        input: Input,
    }

    impl Component<Props, Event, Effect> for Chat {
        fn new(props: Props) -> Self {
            let size: Size = props.size;
            // NOTE: A chat which was started with a prompt it is not to say straight away has it
            // typed in already.
            let text: String = match props.send {
                true => String::new(),
                false => props.prompt.clone().unwrap_or_default(),
            };
            let input = Input::new(InputProps::builder().text(text).build());

            let mut transcript = Transcript::new(());
            // How far back the reading can go depends on how much of it fits, which only the size
            // says, so the transcript is told it up front and again whenever it changes.
            transcript.handle(TranscriptEvent::Resize {
                size: Self::transcript_size(size, input.rows(size.columns)),
            });

            Self {
                state: State::from(props),
                transcript,
                input,
            }
        }

        fn name(&self) -> String {
            String::from("inshie")
        }

        fn handle(&mut self, event: Event) -> Option<Effect> {
            match event {
                Event::SetFocus { focused } => {
                    self.input.handle(InputEvent::SetPaneFocus { focused });
                    None
                }
                Event::Response(response) => self.handle_response(response),
                Event::TermEvent(TermEvent::Resize(size)) => {
                    let input_rows: usize = self.input.rows(size.columns);
                    self.transcript.handle(TranscriptEvent::Resize {
                        size: Self::transcript_size(size, input_rows),
                    });
                    self.state.perform(Action::Resize { size })
                }
                Event::TermEvent(term_event) => self.handle_term_event(term_event),
            }
        }

        fn render(&self, size: Size) -> Fabric {
            if size.rows == 0 || size.columns == 0 {
                return Fabric::new(size);
            }

            // Until the daemon says, it is not known whether there is anything to talk to, and
            // showing nothing is better than showing the wrong thing.
            if self.state.configured() == Some(false) {
                return Fabric::center(NOT_CONFIGURED, size);
            }

            if size.rows == 1 {
                return self.footer(size);
            }

            let input: Range<usize> = self.input_rows(size);

            let transcript: Size = Self::transcript_size(size, self.input.rows(size.columns));
            let mut fabric: Fabric = self.transcript.render(transcript);
            // NOTE: A line keeps what is being typed apart from what has been said.
            if input.start > transcript.rows {
                let mut line: Yarn = Yarn::from("-".repeat(size.columns));
                line.color(Color::Border.into());
                fabric = fabric.quilt_bottom(Fabric::from(vec![line]));
            }
            fabric = fabric.quilt_bottom(self.input.render(Size::new(input.len(), size.columns)));
            fabric.quilt_bottom(self.footer(Size::new(1, size.columns)))
        }
    }

    /// What the footer of the chat says, which is what the chat has come to.
    struct FooterShown<'a> {
        /// The state of the chat.
        state: &'a State,
    }

    impl FooterInfo for FooterShown<'_> {
        fn in_progress(&self) -> bool {
            self.state.in_progress()
        }

        fn position(&self) -> String {
            self.state.position()
        }
    }

    impl Chat {
        /// Return where in it looking back through it starts, which is where what is being typed
        /// ends.
        pub fn copy_start(&self) -> Option<Location> {
            let size: Size = self.state.size();
            if self.state.configured() == Some(false) || size.rows <= 1 {
                return None;
            }

            let input: Range<usize> = self.input_rows(size);
            let end: Location = self.input.end(Size::new(input.len(), size.columns))?;

            Some(
                Location::builder()
                    .row(input.start + end.row)
                    .column(end.column)
                    .build(),
            )
        }

        /// Return how the row is shown as being under the mouse when it is.
        ///
        /// No row is, not even the box which what to say is typed into, since it is a box to type
        /// into rather than something to press.
        pub fn hovers(&self, _row: usize) -> Option<Hover> {
            None
        }

        /// Return which row the line between what has been said and what is being typed is on,
        /// which is none when there is no room for one.
        pub fn divider_row(&self) -> Option<usize> {
            let size: Size = self.state.size();
            if self.state.configured() == Some(false) || size.rows <= 1 || size.columns == 0 {
                return None;
            }

            let input: Range<usize> = self.input_rows(size);
            let transcript: Size = Self::transcript_size(size, self.input.rows(size.columns));
            (input.start > transcript.rows).then_some(transcript.rows)
        }

        /// Return which rows the box which what to say is typed into takes in a chat of a size.
        ///
        /// What has been said takes the rows above it and the footer takes the one below it.
        fn input_rows(&self, size: Size) -> Range<usize> {
            let footer: usize = size.rows.saturating_sub(1);
            let rows: usize = Self::input_height(size, self.input.rows(size.columns));
            footer - rows..footer
        }

        /// Return how many rows the box which what to say is typed into gets in a chat of a size,
        /// when what is typed in it needs the given number.
        fn input_height(size: Size, input_rows: usize) -> usize {
            if size.rows <= 1 {
                return 0;
            }

            let body_rows: usize = size.rows - 1;
            let most: usize = (body_rows / MAX_INPUT_SHARE).max(1);
            input_rows.clamp(1, most.min(body_rows))
        }

        /// Return how much room what has been said gets, out of the whole of the chat.
        ///
        /// This is everything the footer, the box which what to say is typed into, and the line
        /// between it and what has been said do not take. The line is left out when there is not
        /// room for both it and something above it.
        fn transcript_size(size: Size, input_rows: usize) -> Size {
            if size.rows <= 1 {
                return Size::new(0, size.columns);
            }

            let rest: usize = size.rows - 1 - Self::input_height(size, input_rows);
            let rows: usize = match rest >= 2 {
                true => rest - 1,
                false => rest,
            };

            Size::new(rows, size.columns)
        }

        /// Return the request to make when a chat is opened.
        ///
        /// A component only gets to return one effect at a time and nothing calls `on_created`, so
        /// whoever opens the chat makes this request.
        pub fn initial_request() -> Request {
            Request::builder()
                .params(RequestParams::AiStatus(
                    AiStatusRequestParams::builder().build(),
                ))
                .build()
        }

        /// Show a chat from the history, and return the request for what was said in it.
        pub fn open(&mut self, chat_id: i64) -> Request {
            let request = Request::builder()
                .params(RequestParams::GetChat(
                    GetChatRequestParams::builder().chat_id(chat_id).build(),
                ))
                .build();
            self.state.perform(Action::Opened {
                chat_id,
                uuid: *request.uuid(),
            });

            request
        }

        /// Start a new chat, and return what has to be asked of the daemon for it.
        pub fn start_new(&mut self) -> Vec<Request> {
            self.transcript.handle(TranscriptEvent::Show {
                messages: vec![],
                error: None,
            });
            self.state.perform(Action::New);
            // A new chat starts with nothing said and nothing typed, so a half written message
            // does not follow along into it.
            match self.input.handle(InputEvent::Clear) {
                Some(InputEffect::Request(request)) => vec![request],
                Some(InputEffect::Requests(requests)) => requests,
                _ => Vec::new(),
            }
        }

        /// Return the request which is done with the prompt what to say is typed in, which has to
        /// be asked once the chat is gone.
        pub fn close(&self) -> Option<Request> {
            self.input.close()
        }

        /// Return the bar which is shown along the bottom.
        fn footer(&self, size: Size) -> Fabric {
            let info = FooterShown { state: &self.state };
            let props = FooterProps::builder().name(self.name()).info(&info).build();
            Footer::new(props).render(size)
        }

        /// Return the effect which asks the daemon for each of the requests.
        fn ask(mut requests: Vec<Request>) -> Option<Effect> {
            match requests.len() {
                0 => None,
                1 => requests.pop().map(Effect::Request),
                _ => Some(Effect::Requests(requests)),
            }
        }

        /// Say the message, and return the request for the reply.
        fn say(&mut self, message: String) -> Request {
            let request = Request::builder()
                .params(RequestParams::Chat(
                    ChatRequestParams::builder()
                        .chat_id(self.state.chat_id())
                        .dir(self.state.dir().to_path_buf())
                        .message(message.clone())
                        .pane(self.state.pane())
                        .build(),
                ))
                .build();
            let uuid = *request.uuid();

            self.transcript.handle(TranscriptEvent::Said { message });
            self.transcript.handle(TranscriptEvent::Expect { uuid });
            self.state.perform(Action::Sent { uuid });

            request
        }

        /// Handle something which was typed.
        fn handle_term_event(&mut self, term_event: TermEvent) -> Option<Effect> {
            // Going to the past chats and moving between what has been said and what is being
            // typed work from anywhere, so they are looked for before whatever has focus gets a
            // chance at them.
            if let TermEvent::KeyEvent(KeyEvent {
                key: Key::Char(character),
                mods: KeyMods::CONTROL,
            }) = &term_event
            {
                match character {
                    'h' => return Some(Effect::OpenHistory),
                    'n' => {
                        let requests: Vec<Request> = self.start_new();
                        return Self::ask(requests);
                    }
                    // Reading back through what was said does not take the cursor out of the box
                    // which what to say is typed into, so anything else typed goes straight there
                    // rather than being swallowed by the reading.
                    'y' => return self.scroll(TranscriptEvent::ScrollUp),
                    'e' => return self.scroll(TranscriptEvent::ScrollDown),
                    _ => {}
                }
            }

            let effect = self.input.handle(InputEvent::TermEvent(term_event));
            self.handle_input_effect(effect)
        }

        /// Read back through what was said.
        fn scroll(&mut self, event: TranscriptEvent) -> Option<Effect> {
            // How far back the reading can go depends on how much of it is on the screen, and the
            // box which what to say is typed into has been taking rows from it as it was typed in.
            let size: Size = self.state.size();
            self.transcript.handle(TranscriptEvent::Resize {
                size: Self::transcript_size(size, self.input.rows(size.columns)),
            });

            self.transcript
                .handle(event)
                .map(|TranscriptEffect::Bell| Effect::Bell)
        }

        /// Handle what the box which what to say is typed into wants.
        fn handle_input_effect(&mut self, effect: Option<InputEffect>) -> Option<Effect> {
            match effect {
                Some(InputEffect::Send { message }) => Some(Effect::Request(self.say(message))),
                Some(InputEffect::Request(request)) => Some(Effect::Request(request)),
                Some(InputEffect::Requests(requests)) => Some(Effect::Requests(requests)),
                Some(InputEffect::Unfocus) => Some(Effect::Quit),
                None => None,
            }
        }

        /// Handle a response from the daemon.
        fn handle_response(&mut self, response: Response) -> Option<Effect> {
            let uuid = *response.uuid();
            let last: bool = response.last();

            // NOTE: What is said about the prompt what to say is typed in is the input's.
            if matches!(
                response.params(),
                ResponseParams::EditorView(_)
                    | ResponseParams::EditorSent(_)
                    | ResponseParams::EditorClipboard(_)
                    | ResponseParams::EditorClosed(_)
            ) {
                let effect = self.input.handle(InputEvent::Response(response));
                return self.handle_input_effect(effect);
            }

            match response.params() {
                ResponseParams::AiStatus(params) => {
                    self.state.perform(Action::Configured {
                        configured: params.configured(),
                    });
                    // NOTE: There is only somewhere to type what to say once it is known that
                    // there is something to say it to.
                    if !params.configured() {
                        return None;
                    }
                    let mut requests: Vec<Request> = Vec::new();
                    if let Some(InputEffect::Request(open)) = self.input.handle(InputEvent::Open) {
                        requests.push(open);
                    }
                    // NOTE: A chat which was opened to say something says it as soon as there is
                    // something to say it to.
                    if let Some(prompt) = self.state.take_send() {
                        requests.push(self.say(prompt));
                    }
                    Self::ask(requests)
                }
                // The next thing said starts a new chat rather than going to one which is not
                // there any more. What is being typed is left alone, since it is not part of
                // what was deleted.
                ResponseParams::DeleteChat(params) => {
                    if params.deleted() && self.state.chat_id() == Some(params.chat_id()) {
                        self.transcript.handle(TranscriptEvent::Show {
                            messages: vec![],
                            error: None,
                        });
                        self.state.perform(Action::New);
                    }
                    None
                }
                ResponseParams::GetChat(params) => {
                    // NOTE: Every pane is told about every response, and a past chat is only
                    // wanted by whichever chat asked for it.
                    if self.state.opening() != Some(uuid) {
                        return None;
                    }

                    let messages: Vec<(bool, String)> = params
                        .messages()
                        .iter()
                        .map(|message| {
                            (
                                matches!(message.role(), ChatRole::User),
                                message.content().to_string(),
                            )
                        })
                        .collect();
                    self.transcript.handle(TranscriptEvent::Show {
                        messages,
                        error: params.error().cloned(),
                    });
                    self.state.perform(Action::Shown {
                        usage: params.usage().cloned(),
                    })
                }
                ResponseParams::Chat(params) => {
                    self.transcript.handle(TranscriptEvent::Delta {
                        uuid,
                        text: params.delta().to_string(),
                        error: params.error().cloned(),
                    });
                    self.state.perform(Action::Replying {
                        uuid,
                        usage: params.usage().cloned(),
                    });
                    self.transcript.handle(TranscriptEvent::Thinking {
                        uuid,
                        // Using a tool says what it is doing, which says more than a word for it
                        // thinking would.
                        word: match (params.activity(), params.thinking()) {
                            (Some(activity), _) => Some(activity.clone()),
                            (None, true) => Some(self.state.thinking_word().to_string()),
                            (None, false) => None,
                        },
                    });

                    if last {
                        self.transcript.handle(TranscriptEvent::Ended { uuid });
                        // The chat which this started is the one the next message goes in.
                        return self.state.perform(Action::Replied {
                            uuid,
                            chat_id: params.chat_id(),
                        });
                    }

                    None
                }
                _ => {
                    #[cfg(feature = "logging")]
                    log::error!("Unexpected response parameters.");
                    None
                }
            }
        }
    }
}
pub use chat::Chat;

/// Contains the [`Effect`] enum.
mod effect {
    use insh_api::Request;

    /// A chat effect.
    pub enum Effect {
        /// Make a request.
        Request(Request),
        /// Make more than one request, in the order they are in.
        Requests(Vec<Request>),
        /// Show the past chats.
        OpenHistory,
        /// Leave the chat.
        Quit,
        /// Ring the bell.
        Bell,
    }
}
pub use effect::Effect;

/// Contains the [`Action`] enum.
mod action {
    use insh_api::ChatUsage;
    use rend::Size;
    use uuid::Uuid;

    /// A chat action.
    pub enum Action {
        /// The chat was resized.
        Resize {
            /// The new size.
            size: Size,
        },
        /// Whether there is an inference engine to talk to was learned.
        Configured {
            /// Whether there is an inference engine to talk to.
            configured: bool,
        },
        /// Something was said.
        Sent {
            /// The unique identifier of the request it was said with.
            uuid: Uuid,
        },
        /// A piece of a reply arrived.
        Replying {
            /// The unique identifier of the request the reply is to.
            uuid: Uuid,
            /// How many tokens the whole chat has come to so far, when the daemon could say.
            usage: Option<ChatUsage>,
        },
        /// A reply finished.
        Replied {
            /// The unique identifier of the request the reply was to.
            uuid: Uuid,
            /// Which chat the reply was in, if it was in one at all.
            chat_id: Option<i64>,
        },
        /// A past chat was opened.
        Opened {
            /// Which chat was opened.
            chat_id: i64,
            /// The request for what was said in it.
            uuid: Uuid,
        },
        /// What was said in a past chat which was opened arrived.
        Shown {
            /// How many tokens the chat came to, when the daemon could say.
            usage: Option<ChatUsage>,
        },
        /// A new chat was started.
        New,
    }
}
use action::Action;

/// Contains the [`State`] struct.
mod state {
    use std::path::{Path, PathBuf};

    use super::super::UsageSummary;
    use super::THINKING_WORDS;

    use super::{Action, Effect, Props};
    use crate::components::common::FooterInfo;
    use crate::stateful::Stateful;

    use insh_api::ChatUsage;
    use rend::Size;
    use uuid::Uuid;

    /// The state of the chat.
    pub struct State {
        /// The directory the chat is about.
        dir: PathBuf,
        /// The size of the chat.
        size: Size,
        /// The pane the chat is in.
        pane: Option<Uuid>,
        /// What to say to start with once there is an inference engine to say it to.
        send: Option<String>,
        /// Whether there is an inference engine to talk to, once it is known.
        configured: Option<bool>,
        /// Which chat is being had, once there is one.
        chat_id: Option<i64>,
        /// The request for what was said in the past chat which was last opened.
        opening: Option<Uuid>,
        /// The request whose reply is being waited for.
        pending_request: Option<Uuid>,
        /// How many tokens the chat has come to, what they cost, and how long it has spent
        /// replying, once the daemon has said.
        usage: Option<ChatUsage>,
        /// Which word is used for the thinking of the reply being waited for.
        thinking_word: &'static str,
    }

    impl From<Props> for State {
        fn from(props: Props) -> Self {
            Self {
                dir: props.dir,
                size: props.size,
                pane: props.pane,
                send: props
                    .prompt
                    .map(|prompt| prompt.trim().to_string())
                    .filter(|prompt| props.send && !prompt.is_empty()),
                configured: None,
                chat_id: None,
                opening: None,
                pending_request: None,
                usage: None,
                thinking_word: THINKING_WORDS[0],
            }
        }
    }

    impl State {
        /// Return the directory the chat is about.
        pub fn dir(&self) -> &Path {
            &self.dir
        }

        /// Return the pane the chat is in.
        pub fn pane(&self) -> Option<Uuid> {
            self.pane
        }

        /// Return what to say to start with, taking it as said.
        pub fn take_send(&mut self) -> Option<String> {
            self.send.take()
        }

        /// Return the size of the chat.
        pub fn size(&self) -> Size {
            self.size
        }

        /// Return what the thinking of the reply being waited for is called.
        pub fn thinking_word(&self) -> &'static str {
            self.thinking_word
        }

        /// Return whether there is an inference engine to talk to, once it is known.
        pub fn configured(&self) -> Option<bool> {
            self.configured
        }

        /// Return which chat is being had, once there is one.
        pub fn chat_id(&self) -> Option<i64> {
            self.chat_id
        }

        /// Return the request for what was said in the past chat which was last opened.
        pub fn opening(&self) -> Option<Uuid> {
            self.opening
        }
    }

    impl FooterInfo for State {
        fn in_progress(&self) -> bool {
            self.pending_request.is_some()
        }

        /// Return how many tokens the whole chat has come to, what they cost, and how long it has
        /// spent replying.
        fn position(&self) -> String {
            match &self.usage {
                Some(usage) => UsageSummary::builder().usage(usage).build().footer(),
                None => String::new(),
            }
        }
    }

    impl Stateful<Action, Effect> for State {
        fn perform(&mut self, action: Action) -> Option<Effect> {
            match action {
                Action::Resize { size } => {
                    self.size = size;
                    None
                }
                Action::Configured { configured } => {
                    self.configured = Some(configured);
                    None
                }
                Action::Sent { uuid } => {
                    self.pending_request = Some(uuid);
                    // Which word this reply thinks in comes from the request, so that it stays put
                    // for the whole of it rather than changing with every piece which arrives.
                    self.thinking_word =
                        THINKING_WORDS[(uuid.as_u128() % THINKING_WORDS.len() as u128) as usize];
                    None
                }
                Action::Replying { uuid, usage } => {
                    // A reply to a request which was replaced says nothing about this one.
                    if self.pending_request != Some(uuid) {
                        return None;
                    }

                    if usage.is_some() {
                        self.usage = usage;
                    }
                    None
                }
                Action::Replied { uuid, chat_id } => {
                    if self.pending_request == Some(uuid) {
                        self.pending_request = None;
                        // A reply which never got as far as a chat leaves this alone, so that the
                        // next thing said starts one rather than going to a chat which is not
                        // there.
                        if let Some(chat_id) = chat_id {
                            self.chat_id = Some(chat_id);
                        }
                    }
                    None
                }
                Action::Opened { chat_id, uuid } => {
                    self.chat_id = Some(chat_id);
                    self.opening = Some(uuid);
                    self.pending_request = None;
                    // What the footer says is about the chat it is under, so it waits for what
                    // the one which was opened came to rather than saying the last one's.
                    self.usage = None;
                    None
                }
                Action::Shown { usage } => {
                    self.usage = usage;
                    None
                }
                Action::New => {
                    self.chat_id = None;
                    self.opening = None;
                    self.pending_request = None;
                    self.usage = None;
                    None
                }
            }
        }
    }
}
use state::State;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::{Chat, Effect, Props};
    use crate::components::common::PaneContentsEvent as Event;

    use insh_api::{
        AiStatusResponseParams, ChatResponseParams, ChatUsage, EditorCursor, EditorMode,
        EditorSentResponseParams, EditorView, EditorViewResponseParams, Position, Request,
        RequestParams, Response, ResponseParams,
    };
    use rend::{Fabric, Size};
    use term::{Key, KeyEvent, KeyMods, TermEvent};
    use til::Component;

    use test_case::test_case;
    use uuid::Uuid;

    /// The cursor the daemon gives the prompt.
    const CURSOR: Uuid = Uuid::from_u128(1);

    /// Return a chat which has just been opened.
    fn chat(size: Size) -> Chat {
        Chat::new(
            Props::builder()
                .dir(PathBuf::from("/tmp"))
                .size(size)
                .build(),
        )
    }

    /// Return a chat which has just been opened to say something.
    fn chat_with_prompt(size: Size, prompt: &str) -> Chat {
        Chat::new(
            Props::builder()
                .dir(PathBuf::from("/tmp"))
                .size(size)
                .prompt(Some(prompt.to_string()))
                .send(true)
                .build(),
        )
    }

    /// Return the event for pressing a key.
    fn press(key: Key, mods: KeyMods) -> Event {
        Event::TermEvent(TermEvent::KeyEvent(KeyEvent { key, mods }))
    }

    /// Return the requests which the effect asks for.
    fn requests(effect: Option<Effect>) -> Vec<Request> {
        match effect {
            Some(Effect::Request(request)) => vec![request],
            Some(Effect::Requests(requests)) => requests,
            _ => Vec::new(),
        }
    }

    /// Return the request for a prompt among the requests.
    fn prompt_in(requests: Vec<Request>) -> Option<Request> {
        requests
            .into_iter()
            .find(|request| matches!(request.params(), RequestParams::EditPrompt(_)))
    }

    /// Tell the chat that there is something to chat with, and return what it asks for.
    fn configure(chat: &mut Chat) -> Vec<Request> {
        requests(
            chat.handle(Event::Response(
                Response::builder()
                    .uuid(Uuid::new_v4())
                    .params(ResponseParams::AiStatus(
                        AiStatusResponseParams::builder().configured(true).build(),
                    ))
                    .build(),
            )),
        )
    }

    /// Return a chat which has been told that there is something to chat with, along with the
    /// request for its prompt.
    fn configured(size: Size) -> (Chat, Request) {
        let mut chat: Chat = chat(size);
        let prompt: Request = prompt_in(configure(&mut chat)).expect("Expected a prompt.");
        (chat, prompt)
    }

    /// Show the chat that the text is typed in its prompt, with the cursor in insert mode at the
    /// end of it.
    fn typed(chat: &mut Chat, prompt: &Request, text: &str) {
        let lines: Vec<String> = text.split('\n').map(String::from).collect();
        let last: usize = lines.len() - 1;
        let at: Position = Position::new(last, lines[last].chars().count());
        chat.handle(Event::Response(
            Response::builder()
                .uuid(*prompt.uuid())
                .params(ResponseParams::EditorView(
                    EditorViewResponseParams::builder()
                        .view(
                            EditorView::builder()
                                .cursor(CURSOR)
                                .top(0)
                                .line_count(lines.len())
                                .lines(lines)
                                .cursors(vec![EditorCursor::builder()
                                    .cursor(CURSOR)
                                    .at(at)
                                    .mode(EditorMode::Insert)
                                    .build()])
                                .build(),
                        )
                        .build(),
                ))
                .build(),
        ));
    }

    /// Have the daemon say that what was typed in the prompt was sent, and return the request
    /// which the chat makes for the reply, if it makes one.
    fn say(chat: &mut Chat, prompt: &Request, text: &str) -> Option<Request> {
        let effect: Option<Effect> = chat.handle(Event::Response(
            Response::builder()
                .uuid(*prompt.uuid())
                .params(ResponseParams::EditorSent(
                    EditorSentResponseParams::builder()
                        .text(text.to_string())
                        .build(),
                ))
                .build(),
        ));
        match effect {
            Some(Effect::Request(request)) => Some(request),
            _ => None,
        }
    }

    /// No row of a chat is grayed under the mouse, not even the box which what to say is typed
    /// into while another pane is focused.
    #[test]
    fn test_nothing_is_hovered() {
        // Ten rows are what has been said, one is the box, and one is the footer.
        let mut chat = chat(Size::new(12, 20));
        assert_eq!(chat.hovers(10), None);

        chat.handle(Event::SetFocus { focused: false });

        for row in 0..12 {
            assert_eq!(chat.hovers(row), None);
        }
    }

    /// Whatever it is asked for, the chat has to give back a fabric of exactly that size.
    ///
    /// Anything smaller leaves the rows it did not reach showing whatever was on the screen
    /// before, because the renderer only paints what it is given.
    #[test_case(24, 80; "a normal terminal")]
    #[test_case(24, 100; "a wide terminal")]
    #[test_case(24, 40; "a narrow terminal")]
    #[test_case(5, 80; "room for the transcript and what is being typed")]
    #[test_case(4, 80; "only room for what is being typed")]
    #[test_case(3, 80; "not quite room for what is being typed")]
    #[test_case(2, 80; "two rows")]
    #[test_case(1, 80; "one row")]
    #[test_case(0, 80; "no rows")]
    #[test_case(24, 0; "no columns")]
    fn test_render_fills_the_size_it_is_given(rows: usize, columns: usize) {
        let size: Size = Size::new(rows, columns);
        let (mut chat, prompt): (Chat, Request) = configured(size);
        typed(&mut chat, &prompt, "a\nb\nc");

        let fabric: Fabric = chat.render(size);

        assert_eq!(fabric.size(), size);
    }

    /// There is only somewhere to type once it is known that there is something to talk to.
    #[test]
    fn test_the_prompt_is_only_asked_for_once_there_is_something_to_talk_to() {
        let mut chat: Chat = chat(Size::new(24, 80));

        let effect: Option<Effect> = chat.handle(Event::Response(
            Response::builder()
                .uuid(Uuid::new_v4())
                .params(ResponseParams::AiStatus(
                    AiStatusResponseParams::builder().configured(false).build(),
                ))
                .build(),
        ));
        assert!(effect.is_none());

        assert!(prompt_in(configure(&mut chat)).is_some());
        // NOTE: Every chat is told whenever any of them is told, and it only needs the one.
        assert!(prompt_in(configure(&mut chat)).is_none());
    }

    /// Starting a new conversation leaves the chat looking like one which was just opened.
    #[test]
    fn test_a_new_conversation_puts_back_an_empty_chat() {
        let size: Size = Size::new(24, 80);
        let (mut chat, prompt): (Chat, Request) = configured(size);
        typed(&mut chat, &prompt, "");
        let empty: Fabric = chat.render(size);

        say(&mut chat, &prompt, "hi");
        assert_ne!(
            chat.render(size),
            empty,
            "What was said was never shown in the first place."
        );

        let asked: Vec<Request> = requests(chat.handle(press(Key::Char('n'), KeyMods::CONTROL)));
        let prompt: Request = prompt_in(asked).expect("Expected a new prompt.");
        typed(&mut chat, &prompt, "");

        assert_eq!(chat.render(size), empty);
    }

    /// A reply which fails before a chat is started does not leave one behind to talk into.
    ///
    /// The daemon says which chat a reply is in, and it used to say `0` for one which never got
    /// as far as being started. Taking that for a chat sent every later message to a row which is
    /// not there, which the database refuses, wedging the chat until a new one was started.
    #[test]
    fn test_a_reply_which_never_started_a_chat_leaves_no_chat_behind() {
        let (mut chat, prompt): (Chat, Request) = configured(Size::new(24, 80));

        let request: Request =
            say(&mut chat, &prompt, "h").expect("Saying something has to ask for a reply.");

        chat.handle(Event::Response(
            Response::builder()
                .uuid(*request.uuid())
                .last(true)
                .params(ResponseParams::Chat(
                    ChatResponseParams::builder()
                        .error(Some("No AI inference engine is configured.".to_string()))
                        .build(),
                ))
                .build(),
        ));

        // The next thing said starts a chat rather than going into one which is not there.
        let next: Request = say(&mut chat, &prompt, "h").expect("Saying it again has to ask.");
        match next.params() {
            RequestParams::Chat(params) => assert_eq!(params.chat_id(), None),
            _ => panic!("The request has to be one for a reply."),
        }
    }

    /// A chat which was started to say a prompt says it once there is something to say it to,
    /// and leaves the box empty.
    #[test]
    fn test_a_prompt_is_said_as_it_was_passed() {
        let mut chat: Chat = chat_with_prompt(Size::new(24, 80), " hi ");

        let asked: Vec<Request> = configure(&mut chat);

        match asked.iter().map(Request::params).collect::<Vec<_>>()[..] {
            [RequestParams::EditPrompt(open), RequestParams::Chat(said)] => {
                assert_eq!(open.text(), "");
                assert_eq!(said.message(), "hi");
            }
            _ => panic!("Expected a prompt and then a reply to be asked for."),
        }
    }

    /// A chat which was started with a prompt it is not to say has it typed in already.
    #[test]
    fn test_a_prompt_which_is_not_said_is_typed_in_already() {
        let mut chat: Chat = Chat::new(
            Props::builder()
                .dir(PathBuf::from("/tmp"))
                .size(Size::new(24, 80))
                .prompt(Some("hi".to_string()))
                .build(),
        );

        let asked: Vec<Request> = configure(&mut chat);

        match asked.iter().map(Request::params).collect::<Vec<_>>()[..] {
            [RequestParams::EditPrompt(open)] => assert_eq!(open.text(), "hi"),
            _ => panic!("Expected only a prompt to be asked for."),
        }
    }

    /// A message which was being written is not carried into a new conversation, since the
    /// prompt it is in is done with and a new one asked for.
    #[test]
    fn test_a_new_conversation_throws_away_what_was_being_typed() {
        let (mut chat, prompt): (Chat, Request) = configured(Size::new(24, 80));
        typed(&mut chat, &prompt, "hi");

        let asked: Vec<Request> = requests(chat.handle(press(Key::Char('n'), KeyMods::CONTROL)));

        match asked.iter().map(Request::params).collect::<Vec<_>>()[..] {
            [RequestParams::CloseEditor(close), RequestParams::EditPrompt(open)] => {
                assert_eq!(close.edit(), prompt.uuid());
                assert_eq!(open.text(), "");
            }
            _ => panic!("Expected the prompt to be done with and a new one asked for."),
        }
        // NOTE: What the old prompt is said to look like is no longer of any interest.
        typed(&mut chat, &prompt, "hi");
        assert!(!chat.render(Size::new(24, 80)).text(22, 0..2).contains("hi"));
    }

    /// A key is sent to the daemon for the cursor of the prompt.
    #[test]
    fn test_a_key_is_sent_for_the_cursor_of_the_prompt() {
        let (mut chat, prompt): (Chat, Request) = configured(Size::new(24, 80));
        typed(&mut chat, &prompt, "");

        let asked: Vec<Request> = requests(chat.handle(press(Key::Escape, KeyMods::NONE)));

        match asked.iter().map(Request::params).collect::<Vec<_>>()[..] {
            [RequestParams::EditorKey(params)] => assert_eq!(*params.cursor(), CURSOR),
            _ => panic!("Expected the key to be sent."),
        }
    }

    /// A command is said to the daemon like anything else, since the daemon is what does it.
    #[test]
    fn test_a_command_goes_to_the_daemon() {
        let (mut chat, prompt): (Chat, Request) = configured(Size::new(24, 80));

        let request: Request = say(&mut chat, &prompt, "/usage").expect("It has to be sent.");

        match request.params() {
            RequestParams::Chat(params) => assert_eq!(params.message(), "/usage"),
            _ => panic!("The request has to be one for a reply."),
        }
    }

    /// The footer says what the whole chat has come to once the daemon says.
    #[test]
    fn test_the_footer_says_what_the_chat_came_to() {
        let size: Size = Size::new(24, 80);
        let (mut chat, prompt): (Chat, Request) = configured(size);
        typed(&mut chat, &prompt, "");
        let request: Request = say(&mut chat, &prompt, "hi").expect("Saying it has to ask.");

        chat.handle(Event::Response(
            Response::builder()
                .uuid(*request.uuid())
                .last(true)
                .params(ResponseParams::Chat(
                    ChatResponseParams::builder()
                        .chat_id(Some(1))
                        .usage(Some(
                            ChatUsage::builder()
                                .context_tokens(12_345)
                                .cost(Some(1.5))
                                .duration(Duration::from_secs(2))
                                .build(),
                        ))
                        .build(),
                ))
                .build(),
        ));

        let fabric: Fabric = chat.render(size);
        let footer: String = fabric.cells()[size.rows - 1]
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(
            footer.ends_with("12.3k  $1.50  2.0s  inshie"),
            "The footer was {:?}.",
            footer
        );
    }
}

//! Contains the [`Rename`] struct.

/// Contains the [`Rename`] struct.
mod rename {
    use super::super::Chats;
    use super::Renaming;
    use crate::components::common::{Phrase, PhraseEffect, PhraseEvent, PhraseProps};

    use insh_api::{RenameChatRequestParams, RenameChatResponseParams, Request, RequestParams};
    use rend::{Fabric, Size};
    use term::{Key, KeyEvent, MouseEvent, MouseEventKind, TermEvent};
    use til::Component;

    use typed_builder::TypedBuilder;
    use uuid::Uuid;

    /// What is written before the new name, which says what is being typed in.
    const LABEL: &str = "Rename:";

    /// Renaming the chats of a list, whose new names are typed into the bar along the bottom.
    #[derive(TypedBuilder)]
    pub struct Rename {
        /// The chat which is being renamed, while one is.
        #[builder(default, setter(skip))]
        editing: Option<Editing>,
        /// The request to rename a chat which was made last.
        ///
        /// NOTE: Every pane is told about every response, and this is the only rename wanted here.
        #[builder(default, setter(skip))]
        request: Option<Uuid>,
        /// Whether what is typed goes to the pane the list is in.
        #[builder(default = true)]
        pane_focused: bool,
    }

    /// A chat which is being renamed.
    struct Editing {
        /// Which chat it is.
        chat_id: i64,
        /// The box which the new name is typed into.
        phrase: Phrase,
    }

    impl Default for Rename {
        fn default() -> Self {
            Self::builder().build()
        }
    }

    impl Rename {
        /// Return whether a chat is being renamed.
        pub fn is_active(&self) -> bool {
            self.editing.is_some()
        }

        /// Start renaming a chat, with nothing typed in yet.
        ///
        /// What it is called now is not typed in to start with, since a chat is renamed to say
        /// something else rather than to say more of the same.
        pub fn start(&mut self, chat_id: i64) {
            let mut phrase = Phrase::new(PhraseProps::builder().label(String::from(LABEL)).build());
            phrase.handle(PhraseEvent::Focus);
            phrase.handle(PhraseEvent::SetPaneFocus {
                focused: self.pane_focused,
            });

            self.editing = Some(Editing { chat_id, phrase });
        }

        /// Take note of whether what is typed goes to the pane the list is in.
        pub fn set_pane_focus(&mut self, focused: bool) {
            self.pane_focused = focused;
            if let Some(editing) = self.editing.as_mut() {
                editing.phrase.handle(PhraseEvent::SetPaneFocus { focused });
            }
        }

        /// Return the column which the new name ends at, while a chat is being renamed.
        pub fn end(&self) -> Option<usize> {
            Some(self.editing.as_ref()?.phrase.end())
        }

        /// Return the bar which the new name is typed into, while a chat is being renamed.
        pub fn render(&self, size: Size) -> Option<Fabric> {
            Some(self.editing.as_ref()?.phrase.render(size))
        }

        /// Handle something which was typed, and say what came of it.
        pub fn handle(&mut self, term_event: TermEvent) -> Renaming {
            let editing: &mut Editing = match self.editing.as_mut() {
                Some(editing) => editing,
                None => return Renaming::Nothing,
            };

            // NOTE: Escape calls the renaming off, and what is typed in is thrown away with it.
            if let TermEvent::KeyEvent(KeyEvent {
                key: Key::Escape, ..
            }) = term_event
            {
                self.editing = None;
                return Renaming::Cancelled;
            }

            match editing.phrase.handle(PhraseEvent::TermEvent(term_event)) {
                Some(PhraseEffect::Enter { phrase }) => {
                    let title: &str = phrase.trim();
                    // A chat renamed to nothing at all would be left with nothing to find it by,
                    // so the name goes on being typed rather than being taken as it is.
                    if title.is_empty() {
                        editing.phrase.handle(PhraseEvent::Focus);
                        return Renaming::Bell;
                    }

                    let request: Request = Request::builder()
                        .params(RequestParams::RenameChat(
                            RenameChatRequestParams::builder()
                                .chat_id(editing.chat_id)
                                .title(title.to_string())
                                .build(),
                        ))
                        .build();
                    self.editing = None;
                    self.request = Some(*request.uuid());
                    Renaming::Renamed(request)
                }
                // Leaving the box which the new name is typed into calls the renaming off rather
                // than going back to the chat, the same as escape does.
                Some(PhraseEffect::Quit) => {
                    self.editing = None;
                    Renaming::Cancelled
                }
                Some(PhraseEffect::Bell) => Renaming::Bell,
                _ => Renaming::Nothing,
            }
        }

        /// Handle something done with the mouse, and return whether it was the renaming's to
        /// handle, which it is while a chat is being renamed.
        ///
        /// Pressing anywhere calls the renaming off, and nothing else comes of it, since what was
        /// being typed is not for whatever was pressed on.
        pub fn handle_mouse(&mut self, mouse_event: &MouseEvent) -> bool {
            if self.editing.is_none() {
                return false;
            }

            if matches!(mouse_event.kind, MouseEventKind::Press(_)) {
                self.editing = None;
            }
            true
        }

        /// Handle the response to a request to rename a chat, telling the list what the chat is
        /// called now, and say what came of it, or nothing when the request was not this one's.
        ///
        /// The chats are not asked for again when one is renamed, so the list is told what it is
        /// called now rather than being put together again from the daemon.
        pub fn handle_response(
            &self,
            uuid: Option<Uuid>,
            params: &RenameChatResponseParams,
            chats: &mut Chats,
        ) -> Option<Renaming> {
            if uuid != self.request {
                return None;
            }

            if !params.renamed() {
                return Some(Renaming::Bell);
            }

            chats.rename(params.chat_id(), params.title().to_string());
            Some(Renaming::Nothing)
        }
    }
}
pub use rename::Rename;

/// Contains the [`Renaming`] enum.
mod renaming {
    use insh_api::Request;

    /// What typing something while a chat is being renamed came to.
    pub enum Renaming {
        /// Nothing came of it, and the name goes on being typed.
        Nothing,
        /// The renaming was called off.
        Cancelled,
        /// The chat is to be renamed.
        Renamed(Request),
        /// Ring the bell, and go on typing the name.
        Bell,
    }
}
pub use renaming::Renaming;

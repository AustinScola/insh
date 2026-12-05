//! Contains the [`History`] component.

/// Contains the [`Entry`] struct.
mod entry {
    /// A chat in the history.
    #[derive(Clone)]
    pub struct Entry {
        /// Which chat it is.
        pub id: i64,
        /// What the chat is called.
        pub title: String,
    }
}
pub use entry::Entry;

/// Contains the [`Chats`] struct.
mod chats {
    use super::Entry;
    use crate::color::Color;
    use crate::components::common::FooterInfo;

    use rend::{Fabric, Size, Yarn};
    use term::{Key, KeyEvent, KeyMods};

    /// A list of chats which can be looked through.
    ///
    /// Both the history and the searcher of it show one of these, so what it takes to move around a
    /// list of chats is written once.
    #[derive(Default)]
    pub struct Chats {
        /// The chats which are shown.
        entries: Vec<Entry>,
        /// Which chat is selected.
        selected: Option<usize>,
        /// The first chat which is shown.
        offset: usize,
        /// How many rows the list has.
        rows: usize,
    }

    /// What moving around a list of chats did.
    pub enum Movement {
        /// The list moved.
        Moved,
        /// There was nowhere to move to.
        Stuck,
        /// The key was not one the list responds to.
        Ignored,
    }

    impl Chats {
        /// How many rows one turn of the mouse wheel scrolls by.
        const WHEELED_ROWS: usize = 3;

        /// Show some chats, starting again from the first.
        pub fn show(&mut self, entries: Vec<Entry>) {
            self.selected = match entries.is_empty() {
                true => None,
                false => Some(0),
            };
            self.entries = entries;
            self.offset = 0;
        }

        /// Show some chats in place of the ones which are shown, keeping where in the list it is.
        ///
        /// The chats are asked for again when one is deleted, and the selection stays on the same
        /// row rather than going back to the top, so the chat after the deleted one is selected.
        pub fn replace(&mut self, entries: Vec<Entry>) {
            self.selected = match entries.is_empty() {
                true => None,
                false => Some(self.selected.unwrap_or(0).min(entries.len() - 1)),
            };
            // The list is kept filling the screen when the chats near the end of it are deleted.
            self.offset = self.offset.min(entries.len().saturating_sub(self.rows));
            self.entries = entries;
            self.scroll_to_selected();
        }

        /// Change what a chat in the list is called.
        ///
        /// The chats are not asked for again when one is renamed, so this is what keeps the list
        /// saying what the chat is called now.
        pub fn rename(&mut self, chat_id: i64, title: String) {
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == chat_id) {
                entry.title = title;
            }
        }

        /// Take note of how many rows the list has.
        pub fn resize(&mut self, rows: usize) {
            self.rows = rows;
            self.scroll_to_selected();
        }

        /// Return which of the shown rows is selected, if one is.
        pub fn selected_row(&self) -> Option<usize> {
            Some(self.selected?.saturating_sub(self.offset))
        }

        /// Return how many rows the list has.
        pub fn rows(&self) -> usize {
            self.rows
        }

        /// Return which chat is selected, if one is.
        pub fn selected(&self) -> Option<&Entry> {
            self.entries.get(self.selected?)
        }

        /// Move around the list, and say whether anything came of it.
        pub fn handle(&mut self, key_event: &KeyEvent) -> Movement {
            match (&key_event.key, &key_event.mods) {
                (Key::Char('j'), &KeyMods::NONE) | (Key::Down, &KeyMods::NONE) => self.down(),
                (Key::Char('k'), &KeyMods::NONE) | (Key::Up, &KeyMods::NONE) => self.up(),
                (Key::Char('J'), &KeyMods::SHIFT) | (Key::End, &KeyMods::NONE) => {
                    self.really_down()
                }
                (Key::Char('K'), &KeyMods::SHIFT) | (Key::Home, &KeyMods::NONE) => self.really_up(),
                (Key::Char('e'), &KeyMods::CONTROL) => self.scroll_down(),
                (Key::Char('y'), &KeyMods::CONTROL) => self.scroll_up(),
                _ => Movement::Ignored,
            }
        }

        /// Return whether a chat is shown in a row of the list.
        pub fn shows(&self, row: usize) -> bool {
            row < self.rows && self.offset + row < self.entries.len()
        }

        /// Return whether a row of the list is grayed under the mouse.
        ///
        /// The selected chat keeps its color while the list has focus, the same as a file in the
        /// browser, so that which one is selected can still be seen.
        pub fn hovers(&self, row: usize, focused: bool) -> bool {
            self.shows(row) && !(focused && self.selected == Some(self.offset + row))
        }

        /// Select the chat in a row of the list, and return it if it was already selected.
        ///
        /// Pressing on the selected chat again opens it, the same as the finder, but only while
        /// the list has focus, so that the press which gives it focus does not also open a chat.
        pub fn press(&mut self, row: usize, focused: bool) -> Option<&Entry> {
            if !self.shows(row) {
                return None;
            }
            let index: usize = self.offset + row;

            if focused && self.selected == Some(index) {
                return self.entries.get(index);
            }

            self.selected = Some(index);
            None
        }

        /// Show the chats a turn of the mouse wheel up from the ones which are shown, or down.
        pub fn wheel(&mut self, up: bool) {
            for _ in 0..Self::WHEELED_ROWS {
                match up {
                    true => self.scroll_up(),
                    false => self.scroll_down(),
                };
            }
        }

        /// Select the chat after the selected one.
        fn down(&mut self) -> Movement {
            let selected: usize = match self.selected {
                Some(selected) => selected,
                None => return Movement::Stuck,
            };
            if selected + 1 >= self.entries.len() {
                return Movement::Stuck;
            }

            self.selected = Some(selected + 1);
            self.scroll_to_selected();
            Movement::Moved
        }

        /// Select the chat before the selected one.
        fn up(&mut self) -> Movement {
            let selected: usize = match self.selected {
                Some(selected) => selected,
                None => return Movement::Stuck,
            };
            if selected == 0 {
                return Movement::Stuck;
            }

            self.selected = Some(selected - 1);
            self.scroll_to_selected();
            Movement::Moved
        }

        /// Select the last chat, bringing it into view.
        fn really_down(&mut self) -> Movement {
            if self.entries.is_empty() {
                return Movement::Stuck;
            }
            if self.selected == Some(self.entries.len() - 1) {
                return Movement::Stuck;
            }

            self.selected = Some(self.entries.len() - 1);
            self.scroll_to_selected();
            Movement::Moved
        }

        /// Select the first chat, bringing it into view.
        fn really_up(&mut self) -> Movement {
            if self.entries.is_empty() || self.selected == Some(0) {
                return Movement::Stuck;
            }

            self.selected = Some(0);
            self.scroll_to_selected();
            Movement::Moved
        }

        /// Show the chats after the ones which are shown.
        fn scroll_down(&mut self) -> Movement {
            if self.rows == 0 || self.offset + self.rows >= self.entries.len() {
                return Movement::Stuck;
            }

            self.offset += 1;
            // What is selected goes with the view rather than out of it.
            if let Some(selected) = self.selected {
                if selected < self.offset {
                    self.selected = Some(self.offset);
                }
            }
            Movement::Moved
        }

        /// Show the chats before the ones which are shown.
        fn scroll_up(&mut self) -> Movement {
            if self.offset == 0 || self.rows == 0 {
                return Movement::Stuck;
            }

            self.offset -= 1;
            if let Some(selected) = self.selected {
                if selected >= self.offset + self.rows {
                    self.selected = Some(self.offset + self.rows - 1);
                }
            }
            Movement::Moved
        }

        /// Bring the selected chat into view.
        fn scroll_to_selected(&mut self) {
            let selected: usize = match self.selected {
                Some(selected) => selected,
                None => return,
            };

            if selected < self.offset {
                self.offset = selected;
            } else if self.rows > 0 && selected >= self.offset + self.rows {
                self.offset = selected + 1 - self.rows;
            }
        }

        /// Return the chats, as they are shown.
        ///
        /// The selected one is only picked out in the color for what has focus while the list is
        /// what has it, since that is what the color says.
        pub fn render(&self, size: Size, focused: bool) -> Fabric {
            // Nothing is said when there are no chats. An empty list says that by itself.

            let mut yarns: Vec<Yarn> = Vec::with_capacity(size.rows);
            for (index, entry) in self
                .entries
                .iter()
                .enumerate()
                .skip(self.offset)
                .take(size.rows)
            {
                // Only the title is picked out, so the selected chat is colored before the row is
                // filled out to the width, the same as a file in the browser.
                let mut yarn: Yarn = Yarn::from(entry.title.as_str());
                if self.selected == Some(index) {
                    yarn.color(Color::InvertedText.into());
                    yarn.background(Color::row_highlight(focused).into());
                }
                yarn.resize(size.columns);

                yarns.push(yarn);
            }

            let mut fabric: Fabric = Fabric::from(yarns);
            fabric.pad_bottom(size.rows);
            fabric
        }
    }

    impl FooterInfo for Chats {
        fn position(&self) -> String {
            if self.entries.is_empty() {
                return String::from("-/0");
            }

            let selected: String = match self.selected {
                Some(selected) => (selected + 1).to_string(),
                None => String::from("-"),
            };
            format!("{}/{}", selected, self.entries.len())
        }
    }
}
pub use chats::{Chats, Movement};

/// Contains the [`History`] component.
mod history {
    use super::super::{Rename, Renaming};
    use super::{Chats, Effect, Entry, Movement};
    use crate::components::common::{Footer, FooterProps, Hover, PaneContentsEvent as Event};

    use insh_api::{
        DeleteChatRequestParams, ListChatsRequestParams, Request, RequestParams, Response,
        ResponseParams,
    };
    use rend::{Fabric, Location, Size};
    use term::{Key, KeyEvent, KeyMods, MouseButton, MouseEvent, MouseEventKind, TermEvent};
    use til::Component;

    use uuid::Uuid;

    /// The most chats to ask for at a time.
    const CHAT_LIMIT: usize = 100;

    /// The rows which the footer takes.
    const FOOTER_ROWS: usize = 1;

    /// The past chats.
    #[derive(Default)]
    pub struct History {
        /// The chats.
        chats: Chats,
        /// Whether a `d` has been pressed and is waiting for the second one which deletes a chat.
        deleting: bool,
        /// Renaming the chats.
        rename: Rename,
        /// The request for the chats which was made last.
        ///
        /// NOTE: Every pane is told about every response, and these are the only chats wanted here.
        listing: Option<Uuid>,
        /// Whether the chats which were asked for last replace the ones shown rather than being
        /// shown from the top.
        relisting: bool,
        /// The request to delete a chat which was made last.
        deletion: Option<Uuid>,
        /// Whether what is typed goes to some pane other than the one this is in.
        pane_unfocused: bool,
    }

    impl Component<Size, Event, Effect> for History {
        fn new(size: Size) -> Self {
            let mut history = Self::default();
            // How much of the list is on the screen is what keeps the selected chat in view, and
            // it is only ever told that again when the terminal changes size.
            history.chats.resize(size.rows.saturating_sub(FOOTER_ROWS));
            history
        }

        fn name(&self) -> String {
            String::from("inshie history")
        }

        fn handle(&mut self, event: Event) -> Option<Effect> {
            match event {
                Event::SetFocus { focused } => {
                    self.pane_unfocused = !focused;
                    self.rename.set_pane_focus(focused);
                    None
                }
                Event::Response(response) => self.handle_response(response),
                Event::TermEvent(TermEvent::Resize(size)) => {
                    self.chats.resize(size.rows.saturating_sub(FOOTER_ROWS));
                    None
                }
                Event::TermEvent(TermEvent::Mouse(mouse_event)) => self.handle_mouse(mouse_event),
                // What is typed while a chat is being renamed goes into the new name rather
                // than to the list, so it is looked for before the keys the list responds to.
                Event::TermEvent(term_event) if self.rename.is_active() => {
                    self.handle_rename(term_event)
                }
                Event::TermEvent(TermEvent::KeyEvent(key_event)) => self.handle_key(key_event),
                Event::TermEvent(_) => None,
            }
        }

        fn render(&self, size: Size) -> Fabric {
            if size.rows == 0 || size.columns == 0 {
                return Fabric::new(size);
            }

            // The bar along the bottom is what the new name for a chat is typed into, so while one
            // is being renamed it says that rather than where you are in the list.
            let bottom: Fabric = match self.rename.render(Size::new(1, size.columns)) {
                Some(bar) => bar,
                None => {
                    let footer_props = FooterProps::builder()
                        .name(self.name())
                        .info(&self.chats)
                        .build();
                    Footer::new(footer_props).render(Size::new(1, size.columns))
                }
            };

            if size.rows == FOOTER_ROWS {
                return bottom;
            }

            // What is typed goes into the new name while a chat is being renamed, so the list is
            // left the color of what does not have it.
            let list: Fabric = self.chats.render(
                Size::new(size.rows - FOOTER_ROWS, size.columns),
                !self.pane_unfocused && !self.rename.is_active(),
            );
            list.quilt_bottom(bottom)
        }
    }

    impl History {
        /// Return where in it looking back through it starts, which is the end of the new name
        /// for a chat while one is being renamed, and otherwise the start of the selected chat.
        pub fn copy_start(&self) -> Option<Location> {
            if let Some(end) = self.rename.end() {
                // The new name is typed into the bar along the bottom, which is below the list.
                return Some(
                    Location::builder()
                        .row(self.chats.rows())
                        .column(end)
                        .build(),
                );
            }

            let row: usize = self.chats.selected_row()?;
            Some(Location::builder().row(row).column(0).build())
        }

        /// Return how the row is shown as being under the mouse when it is.
        ///
        /// Only a row with a chat in it is, since pressing on any other does nothing, and none of
        /// them is while a chat is being renamed, since pressing on one only calls that off.
        pub fn hovers(&self, row: usize) -> Option<Hover> {
            if self.rename.is_active() {
                return None;
            }

            self.chats
                .hovers(row, !self.pane_unfocused)
                .then_some(Hover::Text)
        }

        /// Return the request for the chats, which is made when the history is opened.
        pub fn list(&mut self) -> Request {
            let request: Request = Request::builder()
                .params(RequestParams::ListChats(
                    ListChatsRequestParams::builder().limit(CHAT_LIMIT).build(),
                ))
                .build();
            self.listing = Some(*request.uuid());
            self.relisting = false;

            request
        }

        /// Handle something which was typed.
        fn handle_key(&mut self, key_event: KeyEvent) -> Option<Effect> {
            // Deleting takes two presses of `d`, and anything else in between calls it off.
            let deleting: bool = std::mem::take(&mut self.deleting);
            if let (Key::Char('d'), &KeyMods::NONE) = (&key_event.key, &key_event.mods) {
                if !deleting {
                    self.deleting = true;
                    return None;
                }

                let entry: &Entry = match self.chats.selected() {
                    Some(entry) => entry,
                    None => return Some(Effect::Bell),
                };

                let request: Request = Request::builder()
                    .params(RequestParams::DeleteChat(
                        DeleteChatRequestParams::builder().chat_id(entry.id).build(),
                    ))
                    .build();
                self.deletion = Some(*request.uuid());

                return Some(Effect::Request(request));
            }

            match self.chats.handle(&key_event) {
                Movement::Moved => return None,
                Movement::Stuck => return Some(Effect::Bell),
                Movement::Ignored => {}
            }

            match (key_event.key, key_event.mods) {
                (Key::Char('q'), KeyMods::CONTROL) => Some(Effect::Quit),
                (Key::Char('n'), KeyMods::NONE) => Some(Effect::New),
                (Key::Char('/'), KeyMods::NONE) => Some(Effect::Search),
                (Key::Char('r'), KeyMods::NONE) => self.rename(),
                (Key::CarriageReturn, _) | (Key::Char('l'), KeyMods::NONE) => {
                    let entry: &Entry = self.chats.selected()?;
                    Some(Effect::Open { id: entry.id })
                }
                _ => None,
            }
        }

        /// Start renaming the selected chat.
        fn rename(&mut self) -> Option<Effect> {
            let entry: &Entry = match self.chats.selected() {
                Some(entry) => entry,
                None => return Some(Effect::Bell),
            };

            self.rename.start(entry.id);

            None
        }

        /// Handle something typed into the box which the new name for a chat goes in.
        fn handle_rename(&mut self, term_event: TermEvent) -> Option<Effect> {
            match self.rename.handle(term_event) {
                Renaming::Nothing | Renaming::Cancelled => None,
                Renaming::Renamed(request) => Some(Effect::Request(request)),
                Renaming::Bell => Some(Effect::Bell),
            }
        }

        /// Handle something done with the mouse.
        fn handle_mouse(&mut self, mouse_event: MouseEvent) -> Option<Effect> {
            if self.rename.handle_mouse(&mouse_event) {
                return None;
            }

            // Pressing or scrolling calls off a delete, the same as typing anything does, since
            // either can change which chat is selected.
            if matches!(
                mouse_event.kind,
                MouseEventKind::Press(_) | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
            ) {
                self.deleting = false;
            }

            match mouse_event.kind {
                MouseEventKind::Press(MouseButton::Left) => {
                    let entry: &Entry = self.chats.press(mouse_event.row, !self.pane_unfocused)?;
                    Some(Effect::Open { id: entry.id })
                }
                MouseEventKind::ScrollUp => {
                    self.chats.wheel(true);
                    None
                }
                MouseEventKind::ScrollDown => {
                    self.chats.wheel(false);
                    None
                }
                _ => None,
            }
        }

        /// Handle a response from the daemon.
        fn handle_response(&mut self, response: Response) -> Option<Effect> {
            let uuid: Option<Uuid> = Some(*response.uuid());
            let params = match response.params() {
                ResponseParams::ListChats(_) if uuid != self.listing => return None,
                ResponseParams::DeleteChat(_) if uuid != self.deletion => return None,
                ResponseParams::ListChats(params) => params,
                // A chat which was deleted is still in the list until it is asked for again.
                ResponseParams::DeleteChat(params) => {
                    if !params.deleted() {
                        return Some(Effect::Bell);
                    }

                    let request: Request = self.list();
                    self.relisting = true;
                    return Some(Effect::Request(request));
                }
                ResponseParams::RenameChat(params) => {
                    return match self.rename.handle_response(uuid, params, &mut self.chats) {
                        Some(Renaming::Bell) => Some(Effect::Bell),
                        _ => None,
                    };
                }
                _ => {
                    #[cfg(feature = "logging")]
                    log::error!("Unexpected response parameters.");
                    return None;
                }
            };

            let entries: Vec<Entry> = params
                .chats()
                .iter()
                .map(|chat| Entry {
                    id: chat.id(),
                    title: chat.title().to_string(),
                })
                .collect();
            match self.relisting {
                true => self.chats.replace(entries),
                false => self.chats.show(entries),
            }

            None
        }
    }
}
pub use history::History;

/// Contains the [`Effect`] enum.
mod effect {
    use insh_api::Request;

    /// A history effect.
    pub enum Effect {
        /// Open a chat.
        Open {
            /// Which chat to open.
            id: i64,
        },
        /// Make a request.
        Request(Request),
        /// Start a new chat.
        New,
        /// Search the past chats.
        Search,
        /// Go back to the chat.
        Quit,
        /// Ring the bell.
        Bell,
    }
}
pub use effect::Effect;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::History;
    use super::{Chats, Effect, Entry, Movement};
    use crate::color::Color;
    use crate::components::common::{Hover, PaneContentsEvent as Event};

    use ansi::Color as AnsiColor;
    use insh_api::{
        Chat, DeleteChatResponseParams, ListChatsResponseParams, RenameChatResponseParams, Request,
        RequestParams, Response, ResponseParams,
    };
    use rend::{Fabric, Size};
    use term::{Key, KeyEvent, KeyMods, MouseButton, MouseEvent, MouseEventKind, TermEvent};
    use til::Component;

    use test_case::test_case;
    use uuid::Uuid;

    /// Return a list of the given number of chats, with the given number of rows to show them in.
    fn chats(count: usize, rows: usize) -> Chats {
        let mut chats = Chats::default();
        chats.resize(rows);
        chats.show(
            (0..count)
                .map(|number| Entry {
                    id: number as i64,
                    title: number.to_string(),
                })
                .collect(),
        );
        chats
    }

    /// Return the given number of chats, without the one with the given id.
    fn entries_without(count: usize, deleted: i64) -> Vec<Entry> {
        (0..count)
            .map(|number| Entry {
                id: number as i64,
                title: number.to_string(),
            })
            .filter(|entry| entry.id != deleted)
            .collect()
    }

    /// The selection stays where it was when a chat is deleted, landing on the chat after it.
    #[test]
    fn test_deleting_a_chat_keeps_the_selection() {
        let mut chats = chats(20, 5);
        down(&mut chats, 7);

        chats.replace(entries_without(20, 7));

        assert_eq!(chats.selected().map(|entry| entry.id), Some(8));
        assert_eq!(chats.selected_row(), Some(4));
    }

    /// Deleting the last chat selects the one which is last now.
    #[test]
    fn test_deleting_the_last_chat_selects_the_one_before_it() {
        let mut chats = chats(20, 5);
        down(&mut chats, 19);

        chats.replace(entries_without(20, 19));

        assert_eq!(chats.selected().map(|entry| entry.id), Some(18));
        assert_eq!(chats.selected_row(), Some(4));
    }

    /// Deleting the only chat leaves nothing selected.
    #[test]
    fn test_deleting_the_only_chat_selects_nothing() {
        let mut chats = chats(1, 5);

        chats.replace(Vec::new());

        assert!(chats.selected().is_none());
    }

    /// Move down the list the given number of times.
    fn down(chats: &mut Chats, times: usize) {
        let key_event = KeyEvent {
            key: Key::Char('j'),
            mods: KeyMods::NONE,
        };

        for _ in 0..times {
            if matches!(chats.handle(&key_event), Movement::Stuck) {
                break;
            }
        }
    }

    /// Return whether the effect is a request to delete a chat.
    fn deletes(effect: Option<Effect>) -> bool {
        matches!(effect, Some(Effect::Request(request))
            if matches!(request.params(), RequestParams::DeleteChat(_)))
    }

    /// Return a history showing one chat.
    fn history() -> History {
        let mut history = History::new(Size::new(10, 20));
        let uuid: Uuid = *history.list().uuid();
        history.handle(chats_response(uuid, "one"));
        history
    }

    /// Return the response to a request for the chats, with one chat of the given title.
    fn chats_response(uuid: Uuid, title: &str) -> Event {
        Event::Response(
            Response::builder()
                .uuid(uuid)
                .params(ResponseParams::ListChats(
                    ListChatsResponseParams::builder()
                        .chats(vec![Chat::builder()
                            .id(7)
                            .title(title)
                            .dir(PathBuf::from("/tmp"))
                            .build()])
                        .build(),
                ))
                .build(),
        )
    }

    /// Return the response to a request to delete a chat.
    fn deleted_response(uuid: Uuid) -> Event {
        Event::Response(
            Response::builder()
                .uuid(uuid)
                .params(ResponseParams::DeleteChat(
                    DeleteChatResponseParams::builder()
                        .chat_id(7)
                        .deleted(true)
                        .build(),
                ))
                .build(),
        )
    }

    #[test]
    fn test_chats_which_another_pane_asked_for_are_not_shown() {
        let mut history = history();

        history.handle(chats_response(Uuid::new_v4(), "not for here"));

        let fabric: Fabric = history.render(Size::new(10, 20));
        assert!(fabric.text(0, 0..20).starts_with("one"));
    }

    #[test]
    fn test_a_delete_which_another_pane_asked_for_asks_for_nothing() {
        let mut history = history();

        assert!(history.handle(deleted_response(Uuid::new_v4())).is_none());
    }

    #[test]
    fn test_the_chats_are_asked_for_again_after_a_delete_from_here() {
        let mut history = history();

        press(&mut history, Key::Char('d'));
        let uuid: Uuid = match press(&mut history, Key::Char('d')) {
            Some(Effect::Request(request)) => *request.uuid(),
            _ => panic!("Expected the chat to be deleted."),
        };

        assert!(matches!(
            history.handle(deleted_response(uuid)),
            Some(Effect::Request(request))
                if matches!(request.params(), RequestParams::ListChats(_))
        ));
    }

    /// Return the effect of typing a key.
    fn press(history: &mut History, key: Key) -> Option<Effect> {
        history.handle(Event::TermEvent(TermEvent::KeyEvent(KeyEvent {
            key,
            mods: KeyMods::NONE,
        })))
    }

    /// One `d` does nothing on its own, and the second one deletes the selected chat.
    #[test]
    fn test_two_ds_delete_a_chat() {
        let mut history = history();

        assert!(!deletes(press(&mut history, Key::Char('d'))));
        assert!(deletes(press(&mut history, Key::Char('d'))));
    }

    /// Anything typed between the two calls the deleting off.
    #[test]
    fn test_a_key_in_between_calls_the_delete_off() {
        let mut history = history();

        press(&mut history, Key::Char('d'));
        press(&mut history, Key::Char('k'));

        assert!(!deletes(press(&mut history, Key::Char('d'))));
    }

    /// Shift and j goes to the last chat, and shift and k back to the first, the same as the
    /// browser.
    #[test]
    fn test_shift_jumps_to_the_ends_of_the_list() {
        let rows: usize = 5;
        let mut chats = chats(20, rows);

        let jump = |key: char| KeyEvent {
            key: Key::Char(key),
            mods: KeyMods::SHIFT,
        };

        assert!(matches!(chats.handle(&jump('J')), Movement::Moved));
        assert_eq!(chats.selected().map(|entry| entry.id), Some(19));
        // There is nowhere further to go once it is there.
        assert!(matches!(chats.handle(&jump('J')), Movement::Stuck));

        assert!(matches!(chats.handle(&jump('K')), Movement::Moved));
        assert_eq!(chats.selected().map(|entry| entry.id), Some(0));
        assert!(matches!(chats.handle(&jump('K')), Movement::Stuck));
    }

    /// The selected chat stays on the screen however far down the list it is moved.
    ///
    /// Which rows are on the screen was only ever told to the list when the terminal changed size,
    /// so until that happened it thought it had none and let the selection run off the bottom.
    #[test]
    fn test_moving_down_keeps_the_selected_chat_in_view() {
        let rows: usize = 5;
        let mut chats = chats(20, rows);

        down(&mut chats, 19);

        let shown: Fabric = chats.render(Size::new(rows, 20), true);
        let last: String = shown.cells()[rows - 1]
            .iter()
            .map(ToString::to_string)
            .collect();

        // The last chat is the one selected, and it is on the last row of the screen.
        assert_eq!(last.trim(), "19");
    }

    /// Return the effect of doing something with the mouse on a row.
    fn mouse(history: &mut History, kind: MouseEventKind, row: usize) -> Option<Effect> {
        history.handle(Event::TermEvent(TermEvent::Mouse(MouseEvent {
            kind,
            row,
            column: 0,
            mods: KeyMods::NONE,
        })))
    }

    /// Pressing on a chat selects it, and pressing on it again opens it.
    #[test]
    fn test_pressing_twice_opens_a_chat() {
        let mut history = history();
        let press = MouseEventKind::Press(MouseButton::Left);

        // The history only has one chat, so it starts out selected and is opened straight away.
        assert!(matches!(
            mouse(&mut history, press, 0),
            Some(Effect::Open { id: 7 })
        ));
        // There is no chat below it to press on.
        assert!(mouse(&mut history, press, 1).is_none());
    }

    /// Scrolling between the two `d`s calls the delete off, since it can move the selection.
    #[test]
    fn test_scrolling_in_between_calls_the_delete_off() {
        let mut history = history();

        press(&mut history, Key::Char('d'));
        mouse(&mut history, MouseEventKind::ScrollDown, 0);

        assert!(!deletes(press(&mut history, Key::Char('d'))));
    }

    /// The press which gives the pane focus only selects, so that it does not also open a chat.
    #[test]
    fn test_pressing_an_unfocused_history_only_selects() {
        let mut history = history();
        history.handle(Event::SetFocus { focused: false });

        assert!(mouse(&mut history, MouseEventKind::Press(MouseButton::Left), 0).is_none());
    }

    #[test]
    fn test_pressing_selects_the_chat_pressed_on() {
        let mut chats = chats(20, 5);

        assert!(chats.press(3, true).is_none());
        assert_eq!(chats.selected().map(|entry| entry.id), Some(3));
        assert_eq!(chats.press(3, true).map(|entry| entry.id), Some(3));
        // Rows past the end of the list are not chats.
        assert!(chats.press(5, true).is_none());
        assert_eq!(chats.selected().map(|entry| entry.id), Some(3));
    }

    /// The wheel scrolls the list, taking the selection along when it would go out of view.
    #[test]
    fn test_the_wheel_scrolls() {
        let mut chats = chats(20, 5);

        chats.wheel(false);
        assert!(chats.press(0, false).is_none());
        assert_eq!(chats.selected().map(|entry| entry.id), Some(3));

        chats.wheel(true);
        assert!(chats.press(0, false).is_none());
        assert_eq!(chats.selected().map(|entry| entry.id), Some(0));
    }

    /// Only a row with a chat in it is grayed under the mouse, so the empty rows below the
    /// chats are left alone.
    #[test]
    fn test_only_rows_with_a_chat_are_hovered() {
        let mut history = history();
        history.handle(Event::SetFocus { focused: false });

        assert_eq!(history.hovers(0), Some(Hover::Text));
        assert_eq!(history.hovers(1), None);
    }

    /// The selected chat keeps its color under the mouse while the history has focus.
    #[test]
    fn test_the_selected_chat_is_not_hovered_while_focused() {
        let mut history = history();
        history.handle(Event::SetFocus { focused: true });

        assert_eq!(history.hovers(0), None);
    }

    /// Only the title of the selected chat is picked out, not the rest of the row.
    #[test]
    fn test_only_the_title_is_highlighted() {
        let history = history();

        let fabric: Fabric = history.render(Size::new(10, 20));

        // The title is "one", and the rest of the row is left alone.
        assert!(fabric.spot(0, 2).style().background().is_some());
        assert!(fabric.spot(0, 3).style().background().is_none());
    }

    /// Whatever it is asked for, the history has to give back a fabric of exactly that size.
    #[test_case(24, 80; "a normal terminal")]
    #[test_case(24, 40; "a narrow terminal")]
    #[test_case(2, 80; "room for one chat")]
    #[test_case(1, 80; "only room for the footer")]
    #[test_case(0, 80; "no rows")]
    #[test_case(24, 0; "no columns")]
    fn test_render_fills_the_size_it_is_given(rows: usize, columns: usize) {
        let size: Size = Size::new(rows, columns);

        let fabric: Fabric = History::new(size).render(size);

        assert_eq!(fabric.size(), size);
    }

    /// Return the response to a request to rename a chat.
    fn renamed_response(uuid: Uuid, title: &str) -> Event {
        Event::Response(
            Response::builder()
                .uuid(uuid)
                .params(ResponseParams::RenameChat(
                    RenameChatResponseParams::builder()
                        .chat_id(7)
                        .title(title.to_string())
                        .renamed(true)
                        .build(),
                ))
                .build(),
        )
    }

    /// A new name for a chat is typed into the bar along the bottom, which says what it is for in
    /// the darker yellow of what is written before what is typed rather than typed in.
    #[test]
    fn test_a_new_name_is_typed_into_the_bar_along_the_bottom() {
        let mut history = history();

        press(&mut history, Key::Char('r'));

        let fabric: Fabric = history.render(Size::new(10, 20));
        assert!(fabric.text(9, 0..20).starts_with("Rename:"));
        assert_eq!(
            fabric.spot(9, 0).style().background(),
            Some(AnsiColor::from(Color::LabelHighlight))
        );
    }

    /// What is typed in is what the chat is asked to be renamed to.
    #[test]
    fn test_entering_a_new_name_renames_the_chat() {
        let mut history = history();

        press(&mut history, Key::Char('r'));
        press(&mut history, Key::Char('h'));
        press(&mut history, Key::Char('i'));
        let request: Request = match press(&mut history, Key::CarriageReturn) {
            Some(Effect::Request(request)) => request,
            _ => panic!("Expected the chat to be renamed."),
        };

        match request.params() {
            RequestParams::RenameChat(params) => {
                assert_eq!(params.chat_id(), 7);
                assert_eq!(params.title(), "hi");
            }
            _ => panic!("The request has to be one to rename a chat."),
        }
    }

    /// Escape calls the renaming off, leaving the chat called what it was called.
    #[test]
    fn test_escape_calls_the_renaming_off() {
        let size: Size = Size::new(10, 20);
        let mut history = history();
        let before: Fabric = history.render(size);

        press(&mut history, Key::Char('r'));
        press(&mut history, Key::Char('h'));
        assert_ne!(
            history.render(size),
            before,
            "The new name was never being typed in the first place."
        );

        press(&mut history, Key::Escape);

        assert_eq!(history.render(size), before);
    }

    /// A chat is not renamed to nothing at all, which would leave it with nothing to find it by.
    #[test]
    fn test_an_empty_name_is_not_taken() {
        let mut history = history();

        press(&mut history, Key::Char('r'));

        assert!(matches!(
            press(&mut history, Key::CarriageReturn),
            Some(Effect::Bell)
        ));
        // The name goes on being typed rather than the renaming being called off.
        let fabric: Fabric = history.render(Size::new(10, 20));
        assert!(fabric.text(9, 0..20).starts_with("Rename:"));
    }

    /// The chats are not asked for again when one is renamed, so the list itself is told what it
    /// is called now.
    #[test]
    fn test_the_list_says_what_a_renamed_chat_is_called_now() {
        let mut history = history();

        press(&mut history, Key::Char('r'));
        press(&mut history, Key::Char('t'));
        let uuid: Uuid = match press(&mut history, Key::CarriageReturn) {
            Some(Effect::Request(request)) => *request.uuid(),
            _ => panic!("Expected the chat to be renamed."),
        };

        // A rename which another pane asked for is no business of this list.
        history.handle(renamed_response(Uuid::new_v4(), "elsewhere"));
        let fabric: Fabric = history.render(Size::new(10, 20));
        assert!(fabric.text(0, 0..20).starts_with("one"));

        history.handle(renamed_response(uuid, "t"));
        let fabric: Fabric = history.render(Size::new(10, 20));
        assert!(fabric.text(0, 0..20).starts_with("t"));
    }
}

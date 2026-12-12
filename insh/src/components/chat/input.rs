//! Contains the [`Input`] component.
//!
//! What to say is typed into a prompt kept by the daemon, the same as a file in the editor, so
//! that it is typed with all of the editor's keys. Enter in normal mode sends it.

/// Contains the [`Props`] struct.
mod props {
    use typed_builder::TypedBuilder;

    /// The properties of the input.
    #[derive(TypedBuilder)]
    pub struct Props {
        /// What is typed to start with.
        #[builder(default)]
        pub text: String,
    }
}
pub use props::Props;

/// Contains the [`Input`] component.
mod input {
    use super::{Action, Effect, Event, Layout, Props, State};
    use crate::color::Color;
    use crate::components::editor::Editor;
    use crate::stateful::Stateful;

    use insh_api::{EditorCursor, EditorMode, EditorView, Position};
    use rend::{Fabric, Location, Size, Yarn};
    use term::{Key, KeyEvent, KeyMods, TermEvent};
    use til::Component;

    /// The box which what to say is typed into.
    pub struct Input {
        /// The state of the input.
        state: State,
    }

    impl Component<Props, Event, Effect> for Input {
        fn new(props: Props) -> Self {
            Self {
                state: State::from(props),
            }
        }

        fn handle(&mut self, event: Event) -> Option<Effect> {
            let action: Action = match event {
                Event::Open => Action::Open,
                Event::Clear => Action::Clear,
                Event::SetPaneFocus { focused } => Action::SetPaneFocus { focused },
                Event::Response(response) => Action::Respond(Box::new(response)),
                Event::TermEvent(TermEvent::Paste(text)) => Action::Paste(text),
                Event::TermEvent(TermEvent::KeyEvent(KeyEvent {
                    key: Key::Char('q'),
                    mods: KeyMods::CONTROL,
                })) => Action::Leave,
                Event::TermEvent(TermEvent::KeyEvent(key_event)) => {
                    Action::Press(Editor::key(key_event)?)
                }
                Event::TermEvent(_) => return None,
            };

            self.state.perform(action)
        }

        fn render(&self, size: Size) -> Fabric {
            if size.rows == 0 || size.columns == 0 {
                return Fabric::new(size);
            }

            let focused: bool = !self.state.pane_unfocused();

            let shown: Shown = Shown::of(self.state.view(), size);
            let mut yarns: Vec<Yarn> = Vec::with_capacity(size.rows);
            // NOTE: The box keeps its shape when there is less in it than there is room for, so
            // the rows which are not typed in yet are part of it rather than the transcript above.
            for _ in 0..shown.padding {
                yarns.push(Yarn::blank(size.columns));
            }
            for row in &shown.layout.rows[shown.top..shown.bottom] {
                let mut yarn: Yarn = Yarn::from(row.text.as_str());
                yarn.resize(size.columns);
                yarns.push(yarn);
            }
            let mut fabric: Fabric = Fabric::from(yarns);

            let view: &EditorView = match self.state.view() {
                Some(view) => view,
                None => return fabric,
            };
            let own: &EditorCursor = match view.own() {
                Some(own) => own,
                None => return fabric,
            };

            if own.mode().selects() {
                let anchor: Position = own.anchor().unwrap_or(own.at());
                for (index, row) in shown.layout.rows[shown.top..shown.bottom]
                    .iter()
                    .enumerate()
                {
                    for (offset, column) in row.columns.iter().enumerate() {
                        let at: Position = Position::new(row.line, row.start + offset);
                        if Self::selected(own.mode(), anchor, own.at(), at) {
                            let row: usize = shown.padding + index;
                            Self::mark(&mut fabric, row, *column, Color::Highlight);
                        }
                    }
                }
            }

            // NOTE: The cursor is drawn the same as the editor's, yellow, gray while a command
            // or search is being typed, and white while what is typed goes to another pane.
            if let Some(at) = self.end(size) {
                let background: Color = match (focused, own.mode()) {
                    (false, _) => Color::InvertedBackground,
                    (true, EditorMode::Command | EditorMode::Search) => Color::UnfocusedHighlight,
                    (true, _) => Color::Highlight,
                };
                Self::mark(&mut fabric, at.row, at.column, background);
            }

            fabric
        }
    }

    impl Input {
        /// Color the cell in the background color, with the text in it inverted.
        fn mark(fabric: &mut Fabric, row: usize, column: usize, background: Color) {
            if row >= fabric.size().rows || column >= fabric.size().columns {
                return;
            }
            fabric.set_background(Some(background.into()), row, column..column + 1);
            fabric.set_color(Some(Color::InvertedText.into()), row, column..column + 1);
        }

        /// Return the request which is done with the prompt, which is nothing when there is none.
        pub fn close(&self) -> Option<insh_api::Request> {
            self.state.close()
        }

        /// Return where the cursor is in a box of the given size, which is where looking back
        /// through the chat starts, or the start of the last row before the daemon has said.
        pub fn end(&self, size: Size) -> Option<Location> {
            if size.rows == 0 || size.columns == 0 {
                return None;
            }
            let shown: Shown = Shown::of(self.state.view(), size);
            let (row, column): (usize, usize) = match shown.layout.cursor {
                Some((row, column)) if row >= shown.top && row < shown.bottom => (row, column),
                _ => return Some(Location::builder().row(size.rows - 1).column(0).build()),
            };

            Some(
                Location::builder()
                    .row(shown.padding + row - shown.top)
                    .column(column)
                    .build(),
            )
        }

        /// Return how many rows what is being typed needs at the given width.
        ///
        /// This is one to start with and grows as what is typed wraps, so the box is only as big
        /// as it has to be and the rest of the room goes to what has been said.
        pub fn rows(&self, columns: usize) -> usize {
            Layout::of(self.state.view(), columns).rows.len().max(1)
        }

        /// Return whether the position is selected by a cursor in the mode, which is anchored at
        /// the one position and at the other.
        fn selected(mode: EditorMode, anchor: Position, at: Position, position: Position) -> bool {
            let (first, last): (Position, Position) = (anchor.min(at), anchor.max(at));
            match mode {
                EditorMode::VisualLine => (first.line..=last.line).contains(&position.line),
                EditorMode::VisualBlock => {
                    let from: usize = anchor.column.min(at.column);
                    let to: usize = anchor.column.max(at.column);
                    (first.line..=last.line).contains(&position.line)
                        && (from..=to).contains(&position.column)
                }
                _ => (first..=last).contains(&position),
            }
        }
    }

    /// Which of the rows of what is typed fit in a box, and where they go in it.
    struct Shown {
        /// What is typed broken into rows.
        layout: Layout,
        /// How many blank rows go above it, when it does not fill the box.
        padding: usize,
        /// The first of its rows which is shown.
        top: usize,
        /// The row after the last of its rows which is shown.
        bottom: usize,
    }

    impl Shown {
        /// Return which rows of what is typed are shown in a box of the size.
        ///
        /// The end is what is being looked at most of the time, so that is what stays in view
        /// when there is more than there is room for, unless the cursor is further up.
        fn of(view: Option<&EditorView>, size: Size) -> Self {
            let layout: Layout = Layout::of(view, size.columns);
            let count: usize = layout.rows.len();
            let mut top: usize = count.saturating_sub(size.rows);
            if let Some((row, _)) = layout.cursor {
                top = top.min(row);
            }
            let bottom: usize = (top + size.rows).min(count);

            Self {
                padding: size.rows - (bottom - top),
                layout,
                top,
                bottom,
            }
        }
    }
}
pub use input::Input;

/// Contains the [`Layout`] struct.
mod layout {
    use insh_api::{EditorView, Position};
    use rend::Cell;

    /// A row of what is typed as it is drawn, which is a piece of one of its lines.
    pub struct Row {
        /// Which line it is a piece of.
        pub line: usize,
        /// Which character of the line it starts at.
        pub start: usize,
        /// What is drawn in it.
        pub text: String,
        /// The column each of its characters starts in.
        pub columns: Vec<usize>,
        /// How many columns it takes.
        pub width: usize,
    }

    impl Row {
        /// Return an empty row starting at the character of the line.
        fn new(line: usize, start: usize) -> Self {
            Self {
                line,
                start,
                text: String::new(),
                columns: Vec::new(),
                width: 0,
            }
        }
    }

    /// What is typed broken into rows which fit in a width.
    pub struct Layout {
        /// The rows.
        pub rows: Vec<Row>,
        /// Which row and column the cursor is in, once the daemon has said.
        pub cursor: Option<(usize, usize)>,
    }

    impl Layout {
        /// Return what is typed broken into rows which fit in the width.
        ///
        /// A line which is exactly as long as the width does not get an empty row after it, so the
        /// box only grows once there is something on the next row to show, unless the cursor is
        /// after the end of it.
        pub fn of(view: Option<&EditorView>, columns: usize) -> Self {
            let view: &EditorView = match view {
                Some(view) if columns > 0 => view,
                _ => {
                    return Self {
                        rows: Vec::new(),
                        cursor: None,
                    }
                }
            };

            let mut rows: Vec<Row> = Vec::new();
            for (index, line) in view.lines().iter().enumerate() {
                let number: usize = view.top() + index;
                let mut row: Row = Row::new(number, 0);
                for (offset, character) in line.chars().enumerate() {
                    // NOTE: A tab is drawn as a space, so that each character takes a column.
                    let character: char = match character {
                        '\t' => ' ',
                        character => character,
                    };
                    let width: usize = Cell::columns(character.encode_utf8(&mut [0; 4]));
                    if row.width + width > columns && !row.columns.is_empty() {
                        rows.push(std::mem::replace(&mut row, Row::new(number, offset)));
                    }
                    row.columns.push(row.width);
                    row.width += width;
                    row.text.push(character);
                }
                rows.push(row);
            }

            let mut layout: Self = Self { rows, cursor: None };
            if let Some(own) = view.own() {
                layout.cursor = layout.place(own.at(), columns);
            }
            layout
        }

        /// Return which row and column the position is drawn in, putting in an empty row after a
        /// full one for the cursor to be in when it is after the end of it.
        fn place(&mut self, at: Position, columns: usize) -> Option<(usize, usize)> {
            let last: usize = self.rows.iter().rposition(|row| row.line == at.line)?;
            let first: usize = self.rows.iter().position(|row| row.line == at.line)?;

            for index in first..=last {
                let row: &Row = &self.rows[index];
                if at.column >= row.start && at.column < row.start + row.columns.len() {
                    return Some((index, row.columns[at.column - row.start]));
                }
            }

            let row: &Row = &self.rows[last];
            let column: usize = row.width + at.column.saturating_sub(row.start + row.columns.len());
            if column < columns {
                return Some((last, column));
            }
            let start: usize = row.start + row.columns.len();
            self.rows.insert(last + 1, Row::new(at.line, start));
            Some((last + 1, 0))
        }
    }
}
use layout::Layout;

/// Contains the [`Event`] enum.
mod event {
    use insh_api::Response;
    use term::TermEvent;

    /// An input event.
    pub enum Event {
        /// A terminal event.
        TermEvent(TermEvent),
        /// Something the daemon said.
        Response(Response),
        /// Ask the daemon for the prompt to type in, unless it has been asked for already.
        Open,
        /// Throw away what is being typed.
        Clear,
        /// Whether what is typed goes to the pane the input is in has changed.
        SetPaneFocus {
            /// Whether it does.
            focused: bool,
        },
    }
}
pub use event::Event;

/// Contains the [`Effect`] enum.
mod effect {
    use insh_api::Request;

    /// An input effect.
    pub enum Effect {
        /// What was typed should be said.
        Send {
            /// What was typed.
            message: String,
        },
        /// Ask the daemon for something.
        Request(Request),
        /// Ask the daemon for more than one thing, in the order they are in.
        Requests(Vec<Request>),
        /// The input is no longer being typed in.
        Unfocus,
    }
}
pub use effect::Effect;

/// Contains the [`Action`] enum.
mod action {
    use insh_api::{EditorKey, Response};

    /// An input action.
    pub enum Action {
        /// Leave the chat.
        Leave,
        /// Ask the daemon for the prompt to type in.
        Open,
        /// Press a key.
        Press(EditorKey),
        /// Paste some text.
        Paste(String),
        /// Take note of what the daemon said.
        Respond(Box<Response>),
        /// Throw away what is being typed.
        Clear,
        /// Take note of whether what is typed goes to the pane the input is in.
        SetPaneFocus {
            /// Whether it does.
            focused: bool,
        },
    }
}
use action::Action;

/// Contains the [`State`] struct.
mod state {
    use super::{Action, Effect, Props};
    use crate::clipboard::Clipboard;
    use crate::stateful::Stateful;

    use insh_api::{
        CloseEditorRequestParams, EditPromptRequestParams, EditorKeyRequestParams, EditorView,
        PasteEditorRequestParams, Request, RequestParams, Response, ResponseParams,
    };
    use uuid::Uuid;

    /// The state of the input.
    pub struct State {
        /// What is typed to start with, which is taken once the prompt is asked for.
        text: String,
        /// The request which the prompt is told about on, once it has been asked for.
        request: Option<Uuid>,
        /// What the daemon last said is shown, which is nothing until it has said.
        view: Option<EditorView>,
        /// Whether what is typed goes to some pane other than the one the input is in.
        pane_unfocused: bool,
    }

    impl From<Props> for State {
        fn from(props: Props) -> Self {
            Self {
                text: props.text,
                request: None,
                view: None,
                pane_unfocused: false,
            }
        }
    }

    impl State {
        /// Return whether what is typed goes to some pane other than the one the input is in.
        pub fn pane_unfocused(&self) -> bool {
            self.pane_unfocused
        }

        /// Return what the daemon last said is shown.
        pub fn view(&self) -> Option<&EditorView> {
            self.view.as_ref()
        }

        /// Return the request which is done with the prompt, which is nothing when there is none.
        pub fn close(&self) -> Option<Request> {
            let request: Uuid = self.request?;
            Some(
                Request::builder()
                    .params(RequestParams::CloseEditor(
                        CloseEditorRequestParams::builder().edit(request).build(),
                    ))
                    .build(),
            )
        }

        /// Return the request which asks for a new prompt with what is to be typed to start with.
        fn open(&mut self) -> Request {
            let request: Request = Request::builder()
                .params(RequestParams::EditPrompt(
                    EditPromptRequestParams::builder()
                        .text(std::mem::take(&mut self.text))
                        .build(),
                ))
                .build();
            self.request = Some(*request.uuid());
            self.view = None;
            request
        }

        /// Return the cursor, which is nothing until the daemon has said.
        fn cursor(&self) -> Option<Uuid> {
            Some(*self.view.as_ref()?.cursor())
        }

        /// Take note of what the daemon said.
        fn respond(&mut self, response: Response) -> Option<Effect> {
            // NOTE: Every pane is told about every response, and these are the only ones wanted.
            if self.request != Some(*response.uuid()) {
                return None;
            }

            match response.params() {
                ResponseParams::EditorView(params) => {
                    self.view = Some(params.view().clone());
                    None
                }
                ResponseParams::EditorSent(params) => Some(Effect::Send {
                    message: params.text().to_string(),
                }),
                ResponseParams::EditorClipboard(params) => {
                    Clipboard::new().copy(params.text().to_string());
                    None
                }
                // NOTE: A prompt which was done with some other way than being thrown away is
                // put back, since there is always somewhere to type what to say.
                ResponseParams::EditorClosed(params) => {
                    self.request = None;
                    self.view = None;
                    match params.error() {
                        Some(_) => None,
                        None => Some(Effect::Request(self.open())),
                    }
                }
                _ => None,
            }
        }
    }

    impl Stateful<Action, Effect> for State {
        fn perform(&mut self, action: Action) -> Option<Effect> {
            match action {
                Action::Leave => Some(Effect::Unfocus),
                Action::Open => match self.request {
                    Some(_) => None,
                    None => Some(Effect::Request(self.open())),
                },
                Action::Press(key) => Some(Effect::Request(
                    Request::builder()
                        .params(RequestParams::EditorKey(
                            EditorKeyRequestParams::builder()
                                .cursor(self.cursor()?)
                                .key(key)
                                .build(),
                        ))
                        .build(),
                )),
                Action::Paste(text) => Some(Effect::Request(
                    Request::builder()
                        .params(RequestParams::PasteEditor(
                            PasteEditorRequestParams::builder()
                                .cursor(self.cursor()?)
                                .text(text)
                                .build(),
                        ))
                        .build(),
                )),
                Action::Respond(response) => self.respond(*response),
                // NOTE: The prompt is thrown away and a new one asked for, rather than its text
                // being taken out, so that nothing typed in the old one can be undone in the new.
                Action::Clear => {
                    self.text.clear();
                    let close: Request = self.close()?;
                    Some(Effect::Requests(vec![close, self.open()]))
                }
                Action::SetPaneFocus { focused } => {
                    self.pane_unfocused = !focused;
                    None
                }
            }
        }
    }
}
use state::State;

#[cfg(test)]
mod tests {
    use super::{Effect, Event, Input, Props};

    use insh_api::{
        EditorCursor, EditorMode, EditorView, EditorViewResponseParams, Position, Request,
        RequestParams, Response, ResponseParams,
    };
    use rend::{Location, Size};
    use til::Component;

    use test_case::test_case;
    use uuid::Uuid;

    /// The cursor the daemon gives the prompt.
    const CURSOR: Uuid = Uuid::from_u128(1);

    /// Return an input whose prompt has been asked for, along with the request for it.
    fn opened() -> (Input, Request) {
        let mut input: Input = Input::new(Props::builder().build());
        match input.handle(Event::Open) {
            Some(Effect::Request(request)) => (input, request),
            _ => panic!("Expected the prompt to be asked for."),
        }
    }

    /// Show the input the lines with its cursor at the position in the mode.
    fn show(input: &mut Input, open: &Request, lines: &[&str], at: Position, mode: EditorMode) {
        let view: EditorView = EditorView::builder()
            .cursor(CURSOR)
            .top(0)
            .lines(lines.iter().map(|line| line.to_string()).collect())
            .line_count(lines.len())
            .cursors(vec![EditorCursor::builder()
                .cursor(CURSOR)
                .at(at)
                .mode(mode)
                .build()])
            .build();
        input.handle(Event::Response(
            Response::builder()
                .uuid(*open.uuid())
                .params(ResponseParams::EditorView(
                    EditorViewResponseParams::builder().view(view).build(),
                ))
                .build(),
        ));
    }

    #[test_case(&[""], Position::new(0, 0), 1; "nothing typed is still one row")]
    #[test_case(&["abc"], Position::new(0, 2), 1; "a short message is one row")]
    #[test_case(&["abcdefghij"], Position::new(0, 9), 1; "exactly filling the width does not grow")]
    #[test_case(&["abcdefghij"], Position::new(0, 10), 2; "a cursor after a full row grows it")]
    #[test_case(&["abcdefghijk"], Position::new(0, 0), 2; "a message which is one over wraps")]
    #[test_case(&["abcdefghijabcdefghijk"], Position::new(0, 0), 3; "a longer one wraps again")]
    #[test_case(&["a", "b", "c"], Position::new(0, 0), 3; "each line is a row")]
    fn test_rows_grow_with_what_is_typed(lines: &[&str], at: Position, expected: usize) {
        let (mut input, open): (Input, Request) = opened();

        show(&mut input, &open, lines, at, EditorMode::Insert);

        assert_eq!(input.rows(10), expected);
    }

    #[test_case(Position::new(0, 3), 0, 3; "on the first row")]
    #[test_case(Position::new(0, 12), 1, 2; "on a wrapped row")]
    #[test_case(Position::new(0, 15), 1, 5; "after the end of a wrapped row")]
    #[test_case(Position::new(1, 0), 2, 0; "on the next line")]
    fn test_the_cursor_is_where_it_is_wrapped_to(at: Position, row: usize, column: usize) {
        let (mut input, open): (Input, Request) = opened();
        show(
            &mut input,
            &open,
            &["abcdefghijklmno", "x"],
            at,
            EditorMode::Insert,
        );

        let size: Size = Size::new(3, 10);

        assert_eq!(
            input.end(size),
            Some(Location::builder().row(row).column(column).build())
        );
    }

    /// The end is shown when there is more than fits, unless the cursor is further up.
    #[test_case(Position::new(3, 0), 1, "c"; "the cursor at the end")]
    #[test_case(Position::new(0, 0), 0, "a"; "the cursor at the start")]
    fn test_the_cursor_stays_shown(at: Position, row: usize, first: &str) {
        let (mut input, open): (Input, Request) = opened();
        show(
            &mut input,
            &open,
            &["a", "b", "c", "d"],
            at,
            EditorMode::Normal,
        );
        let size: Size = Size::new(2, 10);

        let fabric = input.render(size);

        assert_eq!(fabric.text(0, 0..1), first);
        assert_eq!(input.end(size).map(|at| at.row), Some(row));
    }

    #[test]
    fn test_the_prompt_is_only_asked_for_once() {
        let (mut input, _): (Input, Request) = opened();

        assert!(input.handle(Event::Open).is_none());
    }

    #[test]
    fn test_what_is_typed_to_start_with_is_asked_for_along_with_the_prompt() {
        let mut input: Input = Input::new(Props::builder().text(String::from("hi")).build());

        match input.handle(Event::Open) {
            Some(Effect::Request(request)) => match request.params() {
                RequestParams::EditPrompt(params) => assert_eq!(params.text(), "hi"),
                _ => panic!("Expected the prompt to be asked for."),
            },
            _ => panic!("Expected a request."),
        }
    }

    #[test]
    fn test_nothing_is_pressed_before_the_daemon_has_said() {
        let (mut input, _): (Input, Request) = opened();

        let effect: Option<Effect> = input.handle(Event::TermEvent(term::TermEvent::KeyEvent(
            term::KeyEvent {
                key: term::Key::Char('x'),
                mods: term::KeyMods::NONE,
            },
        )));

        assert!(effect.is_none());
    }
}

//! Contains the [`Insh`] component.

use std::path::PathBuf;

use crate::components::browser::{Browser, BrowserEffect, BrowserEvent, BrowserProps};
use crate::components::chat::{Chat, ChatEffect, ChatProps};
use crate::components::common::PaneContentsEvent;
use crate::components::editor::{Editor, EditorEffect, EditorProps};
use crate::components::file_creator::{
    FileCreator, FileCreatorEffect, FileCreatorEvent, FileCreatorProps, FileCreatorPurpose,
};
use crate::components::finder::{Finder, FinderEffect, FinderProps};
use crate::components::history::{History, HistoryEffect, HistorySearcher, HistorySearcherEffect};
use crate::components::searcher::{Searcher, SearcherEffect, SearcherProps};
use crate::components::session::{
    Effect as SessionEffect, Event as SessionEvent, Props as SessionProps, Session,
};
use crate::config::Config;
use crate::current_dir;
use crate::programs::{Bash, Vim, VimArgs};
use crate::stateful::Stateful;

use insh_api::{
    FileSortOptions, GetFilesRequestParams, Position, Request, RequestParams, Response,
    ResponseParams, VisitDirRequestParams,
};
use rend::{Fabric, Size};
use term::{Key, KeyEvent, KeyMods, Term, TermEvent};
use til::{Component, Event, SystemEffect};

/// Contains the [`Props`] struct.
mod props {
    use std::path::PathBuf;

    use crate::args::Command;
    use crate::config::Config;

    use typed_builder::TypedBuilder;
    use uuid::Uuid;

    /// The properties of insh.
    #[derive(TypedBuilder)]
    pub struct Props {
        /// What to start in.
        start: Start,
        /// The directory to start in.
        dir: Option<PathBuf>,
        /// The pending request for the files.
        #[builder(default)]
        pending_browser_request: Option<Uuid>,
        /// The pending request for the hits.
        #[builder(default)]
        pending_search_request: Option<Uuid>,
        /// The request which the session is reported on.
        #[builder(default)]
        pending_session_request: Option<Uuid>,
        /// The configuration.
        config: Config,
    }

    impl Props {
        /// Return what to start in.
        pub fn start(&self) -> &Start {
            &self.start
        }

        /// Return the directory to start in.
        pub fn dir(&self) -> &Option<PathBuf> {
            &self.dir
        }

        /// Return the pending request for the files.
        pub fn pending_browser_request(&self) -> &Option<Uuid> {
            &self.pending_browser_request
        }

        /// Return the pending request for the hits.
        pub fn pending_search_request(&self) -> &Option<Uuid> {
            &self.pending_search_request
        }

        /// Return the request which the session is reported on.
        pub fn pending_session_request(&self) -> &Option<Uuid> {
            &self.pending_session_request
        }

        /// Return the configuration.
        pub fn config(&self) -> &Config {
            &self.config
        }
    }

    /// What insh starts in.
    pub enum Start {
        /// The panes of a session.
        Session,
        /// The browser.
        Browser,
        /// The finder.
        Finder {
            /// The pattern to start with.
            phrase: Option<String>,
        },
        /// The searcher.
        Searcher {
            /// The phrase to start with.
            phrase: Option<String>,
        },
        /// The chat.
        Chat {
            /// What to say to start with.
            prompt: Option<String>,
        },
        /// Nothing, because a program is being run instead.
        Nothing,
    }

    impl From<Option<Command>> for Start {
        fn from(command: Option<Command>) -> Self {
            match command {
                // NOTE: Running insh without saying what to do shows a session, the way running
                // tmux does, so that whatever is running in it is always there to come back to.
                // Whoever starts insh is what says so, since being configured not to multiplex
                // means there is no session to show.
                Some(Command::Browse) | None => Start::Browser,
                Some(Command::Search { phrase }) => Start::Searcher { phrase },
                Some(Command::Find { phrase }) => Start::Finder { phrase },
                Some(Command::Chat { prompt }) => Start::Chat { prompt },
                Some(Command::Edit { browse, .. }) => match browse {
                    true => Start::Browser,
                    false => Start::Nothing,
                },
            }
        }
    }
}
pub use props::{Props, Start};

/// The root component.
pub struct Insh {
    /// The state of insh.
    state: State,
}

impl Component<Props, Event<Response>, SystemEffect<Request>> for Insh {
    fn new(props: Props) -> Self {
        Self {
            state: State::from(props),
        }
    }

    fn handle(&mut self, event: Event<Response>) -> Option<SystemEffect<Request>> {
        if let Event::TermEvent(TermEvent::KeyEvent(KeyEvent {
            key: Key::Char('x'),
            mods: KeyMods::CONTROL,
        })) = event
        {
            return Some(SystemEffect::Exit);
        }

        // There is nothing for a mode to do with the response to a note that a directory was gone
        // to, so it is dropped here rather than in every one of them.
        if let Event::Response(response) = &event {
            if matches!(response.params(), ResponseParams::VisitDir(_)) {
                return None;
            }
        }

        // The chat which was left to look through the past ones may be the one which was deleted.
        if let Event::Response(response) = &event {
            if matches!(response.params(), ResponseParams::DeleteChat(_)) {
                if let Some(chat) = self.state.chat.as_mut() {
                    chat.handle(Event::Response(response.clone()).into());
                }
            }
        }

        // A reply goes on arriving while the past chats are being looked through, and it belongs
        // to the chat rather than to whatever is being looked at. Without this the mode which is
        // showing would drop it, leaving the reply short of whatever came while it was away and,
        // if the last piece came then, never told that it was over at all.
        //
        // NOTE: A session is not one of those modes. A chat in a session is in one of its panes,
        // so the session is what the reply goes to.
        let replying: bool = match &event {
            Event::Response(response) => matches!(response.params(), ResponseParams::Chat(_)),
            Event::TermEvent(_) => false,
        };
        if replying && !matches!(self.state.mode, Mode::Chat | Mode::Session) {
            let chat = self.state.chat.as_mut()?;

            return match chat.handle(event.into()) {
                Some(ChatEffect::Request(request)) => Some(SystemEffect::Request(request)),
                Some(ChatEffect::Requests(requests)) => Some(SystemEffect::Requests(requests)),
                Some(ChatEffect::Bell) => self.state.bell(),
                // Where the chat goes next is for whoever is looking at it to say, and they are
                // not looking at it.
                Some(ChatEffect::OpenHistory) | Some(ChatEffect::Quit) | None => None,
            };
        }

        let mut action: Option<Action> = None;

        match self.state.mode {
            Mode::Session => {
                let session_event: SessionEvent = match event {
                    Event::TermEvent(term_event) => SessionEvent::TermEvent(term_event),
                    Event::Response(response) => SessionEvent::Response(response),
                };

                let session = self.state.session.as_mut().unwrap();
                match session.handle(session_event) {
                    Some(SessionEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(SessionEffect::Requests(requests)) => {
                        return Some(SystemEffect::Requests(requests));
                    }
                    Some(SessionEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(SessionEffect::Quit) => {
                        return Some(SystemEffect::Exit);
                    }
                    None => {}
                }
            }
            Mode::Browse => {
                let event: BrowserEvent = match event {
                    Event::TermEvent(term_event) => BrowserEvent::TermEvent(term_event),
                    Event::Response(response) => BrowserEvent::Response(response),
                };

                let browser = self.state.browser.as_mut().unwrap();
                let browser_effect: Option<BrowserEffect> = browser.handle(event);
                match browser_effect {
                    Some(BrowserEffect::OpenFileCreator { dir, purpose }) => {
                        action = Some(Action::CreateFile { dir, purpose });
                    }
                    Some(BrowserEffect::OpenFinder { dir }) => {
                        action = Some(Action::Find { dir });
                    }
                    Some(BrowserEffect::OpenChat { dir }) => {
                        action = Some(Action::Chat { dir });
                    }
                    Some(BrowserEffect::OpenSearcher { dir, replacing }) => {
                        action = Some(Action::Search { dir, replacing });
                    }
                    Some(BrowserEffect::OpenEditor { path }) => {
                        action = Some(Action::Edit { path, at: None });
                    }
                    Some(BrowserEffect::OpenVim(vim_args)) => {
                        let program = Box::new(Vim::new(vim_args));
                        return Some(SystemEffect::RunProgram { program });
                    }
                    Some(BrowserEffect::RunBash { dir }) => {
                        let program = Box::new(Bash::new(dir));
                        return Some(SystemEffect::RunProgram { program });
                    }
                    Some(BrowserEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(BrowserEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(BrowserEffect::Requests(requests)) => {
                        return Some(SystemEffect::Requests(requests));
                    }
                    None => {}
                }
            }
            Mode::FileCreator => {
                let file_creator_event: FileCreatorEvent = match event {
                    Event::TermEvent(term_event) => FileCreatorEvent::TermEvent(term_event),
                    Event::Response(response) => FileCreatorEvent::Response(response),
                };

                let file_creator = self.state.file_creator.as_mut().unwrap();
                let file_creator_effect: Option<FileCreatorEffect> =
                    file_creator.handle(file_creator_event);
                match file_creator_effect {
                    Some(FileCreatorEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(FileCreatorEffect::Browse { dir, file }) => {
                        action = Some(Action::Browse { dir, file });
                    }
                    Some(FileCreatorEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(FileCreatorEffect::OpenEditor { path, at }) => {
                        // NOTE: The file creator is left first so that quitting the editor goes
                        // back to the browser rather than to it.
                        self.state.perform(Action::QuitFileCreator);
                        action = Some(Action::Edit { path, at });
                    }
                    Some(FileCreatorEffect::Quit) => {
                        action = Some(Action::QuitFileCreator);
                    }
                    None => {}
                }
            }
            Mode::Finder => {
                let finder = self.state.finder.as_mut().unwrap();
                let finder_effect: Option<FinderEffect> = finder.handle(event.into());
                match finder_effect {
                    Some(FinderEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(FinderEffect::Browse { dir, file }) => {
                        action = Some(Action::Browse { dir, file });
                    }
                    Some(FinderEffect::OpenEditor { path }) => {
                        action = Some(Action::Edit { path, at: None });
                    }
                    Some(FinderEffect::OpenVim(vim_args)) => {
                        let program = Box::new(Vim::new(vim_args));
                        return Some(SystemEffect::RunProgram { program });
                    }
                    Some(FinderEffect::Quit { dir }) => {
                        action = Some(Action::QuitFinder { dir });
                    }
                    Some(FinderEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    None => {}
                }
            }
            Mode::Searcher => {
                let searcher = self.state.searcher.as_mut().unwrap();
                let searcher_effect: Option<SearcherEffect> = searcher.handle(event.into());
                match searcher_effect {
                    Some(SearcherEffect::Goto { dir, file }) => {
                        action = Some(Action::Browse { dir, file });
                    }
                    Some(SearcherEffect::OpenEditor { path, at }) => {
                        action = Some(Action::Edit { path, at });
                    }
                    Some(SearcherEffect::OpenVim(vim_args)) => {
                        let program = Box::new(Vim::new(vim_args));
                        return Some(SystemEffect::RunProgram { program });
                    }
                    Some(SearcherEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(SearcherEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(SearcherEffect::Quit { dir }) => {
                        action = Some(Action::QuitSearcher { dir });
                    }
                    None => {}
                }
            }
            Mode::Chat => {
                let chat = self.state.chat.as_mut().unwrap();
                match chat.handle(event.into()) {
                    Some(ChatEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(ChatEffect::Requests(requests)) => {
                        return Some(SystemEffect::Requests(requests));
                    }
                    Some(ChatEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(ChatEffect::OpenHistory) => {
                        action = Some(Action::History);
                    }
                    Some(ChatEffect::Quit) => {
                        action = Some(Action::QuitChat);
                    }
                    None => {}
                }
            }
            Mode::History => {
                let history = self.state.history.as_mut().unwrap();
                match history.handle(event.into()) {
                    Some(HistoryEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(HistoryEffect::Open { id }) => {
                        action = Some(Action::OpenChat { id });
                    }
                    Some(HistoryEffect::New) => {
                        action = Some(Action::NewChat);
                    }
                    Some(HistoryEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(HistoryEffect::Search) => {
                        action = Some(Action::SearchHistory);
                    }
                    Some(HistoryEffect::Quit) => {
                        action = Some(Action::QuitHistory);
                    }
                    None => {}
                }
            }
            Mode::HistorySearcher => {
                let searcher = self.state.history_searcher.as_mut().unwrap();
                match searcher.handle(event.into()) {
                    Some(HistorySearcherEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(HistorySearcherEffect::Open { id }) => {
                        action = Some(Action::OpenChat { id });
                    }
                    Some(HistorySearcherEffect::Bell) => {
                        action = Some(Action::Bell);
                    }
                    Some(HistorySearcherEffect::Quit) => {
                        action = Some(Action::History);
                    }
                    None => {}
                }
            }
            Mode::Editor => {
                // NOTE: The finder which the file is being edited from goes on hearing about what it
                // asked for, so that what it was still finding is there once it is shown again.
                if let (Mode::Finder, Event::Response(response)) = (&self.state.edited_from, &event)
                {
                    let finder = self.state.finder.as_mut().unwrap();
                    finder.handle(PaneContentsEvent::Response(response.clone()));
                }

                let editor = self.state.editor.as_mut().unwrap();
                match editor.handle(PaneContentsEvent::from(event)) {
                    Some(EditorEffect::Request(request)) => {
                        return Some(SystemEffect::Request(request));
                    }
                    Some(EditorEffect::Quit) => {
                        action = Some(Action::QuitEditor);
                    }
                    Some(EditorEffect::OpenVim(vim_args)) => {
                        action = Some(Action::QuitEditorForVim(vim_args));
                    }
                    None => {}
                }
            }
            Mode::Nothing => {
                return Some(SystemEffect::Exit);
            }
        }

        if let Some(action) = action {
            let effect = self.state.perform(action);
            return effect;
        }

        None
    }

    fn render(&self, size: Size) -> Fabric {
        match self.state.mode {
            Mode::Session => self.state.session.as_ref().unwrap().render(size),
            Mode::Browse => self.state.browser.as_ref().unwrap().render(size),
            Mode::FileCreator => self.state.file_creator.as_ref().unwrap().render(size),
            Mode::Finder => self.state.finder.as_ref().unwrap().render(size),
            Mode::Searcher => self.state.searcher.as_ref().unwrap().render(size),
            Mode::Chat => self.state.chat.as_ref().unwrap().render(size),
            Mode::History => self.state.history.as_ref().unwrap().render(size),
            Mode::HistorySearcher => self.state.history_searcher.as_ref().unwrap().render(size),
            Mode::Editor => self.state.editor.as_ref().unwrap().render(size),
            Mode::Nothing => Fabric::new(size),
        }
    }
}

/// The state of insh.
struct State {
    /// Which mode insh is in.
    mode: Mode,
    /// The browser.
    browser: Option<Browser>,
    /// The file creator.
    file_creator: Option<FileCreator>,
    /// The finder.
    finder: Option<Finder>,
    /// The searcher.
    searcher: Option<Searcher>,
    /// The panes of a session.
    session: Option<Session>,
    /// The chat.
    chat: Option<Chat>,
    /// The past chats.
    history: Option<History>,
    /// The search of the past chats.
    history_searcher: Option<HistorySearcher>,
    /// The editor.
    editor: Option<Editor>,
    /// The mode the file being edited was edited from, which is gone back to once done.
    edited_from: Mode,
    /// The configuration.
    config: Config,
}

impl From<Props> for State {
    fn from(props: Props) -> Self {
        let dir: PathBuf = props.dir().clone().unwrap_or_else(current_dir::current_dir);
        let size: Size = Term::size().unwrap();

        let browser_props = BrowserProps::builder()
            .config(props.config().clone())
            .dir(dir.clone())
            .size(size)
            .pending_request(*props.pending_browser_request())
            .build();
        let browser = Some(Browser::new(browser_props));
        match props.start() {
            Start::Session => {
                let session_props = SessionProps::builder()
                    .request(props.pending_session_request().unwrap_or_default())
                    .size(size)
                    .dir(dir.clone())
                    .config(props.config().clone())
                    .build();
                Self {
                    mode: Mode::Session,
                    browser: None,
                    file_creator: None,
                    finder: None,
                    searcher: None,
                    session: Some(Session::new(session_props)),
                    chat: None,
                    history: None,
                    history_searcher: None,
                    editor: None,
                    edited_from: Mode::Browse,
                    config: props.config().clone(),
                }
            }
            Start::Browser => Self {
                mode: Mode::Browse,
                browser,
                file_creator: None,
                finder: None,
                searcher: None,
                session: None,
                chat: None,
                history: None,
                history_searcher: None,
                editor: None,
                edited_from: Mode::Browse,
                config: props.config().clone(),
            },
            Start::Finder { phrase } => {
                let finder_props = FinderProps::builder()
                    .dir(dir)
                    .size(size)
                    .phrase(phrase.clone())
                    .build();
                let finder = Some(Finder::new(finder_props));
                Self {
                    mode: Mode::Finder,
                    browser,
                    file_creator: None,
                    finder,
                    searcher: None,
                    session: None,
                    chat: None,
                    history: None,
                    history_searcher: None,
                    editor: None,
                    edited_from: Mode::Browse,
                    config: props.config().clone(),
                }
            }
            Start::Searcher { phrase } => {
                let searcher_props = SearcherProps::new(
                    props.config().clone(),
                    dir,
                    size,
                    phrase.clone(),
                    *props.pending_search_request(),
                );
                let searcher = Some(Searcher::new(searcher_props));
                Self {
                    mode: Mode::Searcher,
                    browser,
                    file_creator: None,
                    finder: None,
                    searcher,
                    session: None,
                    chat: None,
                    history: None,
                    history_searcher: None,
                    editor: None,
                    edited_from: Mode::Browse,
                    config: props.config().clone(),
                }
            }
            Start::Chat { prompt } => {
                let chat_props = ChatProps::builder()
                    .dir(dir)
                    .size(size)
                    .prompt(prompt.clone())
                    .send(prompt.is_some())
                    .build();
                let chat = Some(Chat::new(chat_props));
                Self {
                    mode: Mode::Chat,
                    browser,
                    file_creator: None,
                    finder: None,
                    searcher: None,
                    session: None,
                    chat,
                    history: None,
                    history_searcher: None,
                    editor: None,
                    edited_from: Mode::Browse,
                    config: props.config().clone(),
                }
            }
            Start::Nothing => Self {
                mode: Mode::Nothing,
                browser: None,
                file_creator: None,
                finder: None,
                searcher: None,
                session: None,
                chat: None,
                history: None,
                history_searcher: None,
                editor: None,
                edited_from: Mode::Browse,
                config: props.config().clone(),
            },
        }
    }
}

impl State {
    /// Browse a directory.
    fn browse(&mut self, dir: PathBuf, file: Option<PathBuf>) -> Option<SystemEffect<Request>> {
        // Create a request for getting the files in the dir.
        let request = Request::builder()
            .params(RequestParams::GetFiles(
                GetFilesRequestParams::builder()
                    .dir(dir.clone())
                    .sort(self.config.browser().sort().map(FileSortOptions::from))
                    .metadata(self.config.browser().metadata())
                    .build(),
            ))
            .build();
        let visit_request = Request::builder()
            .params(RequestParams::VisitDir(
                VisitDirRequestParams::builder().dir(dir.clone()).build(),
            ))
            .build();

        self.mode = Mode::Browse;
        let size: Size = Term::size().unwrap();
        let browser_props = BrowserProps::builder()
            .config(self.config.clone())
            .dir(dir)
            .size(size)
            .file(file)
            .pending_request(Some(*request.uuid()))
            .build();
        self.browser = Some(Browser::new(browser_props));

        Some(SystemEffect::Requests(vec![visit_request, request]))
    }

    /// Make a new file, or name one to edit.
    fn create_file(
        &mut self,
        dir: PathBuf,
        purpose: FileCreatorPurpose,
    ) -> Option<SystemEffect<Request>> {
        self.mode = Mode::FileCreator;
        let file_creator_props = FileCreatorProps::builder()
            .dir(dir)
            .purpose(purpose)
            .build();
        self.file_creator = Some(FileCreator::new(file_creator_props));
        None
    }

    /// Find files by name.
    fn find(&mut self, dir: PathBuf) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Finder;
        let size: Size = Term::size().unwrap();
        let phrase = None;
        let finder_props = FinderProps::builder()
            .dir(dir)
            .size(size)
            .phrase(phrase)
            .build();
        self.finder = Some(Finder::new(finder_props));
        None
    }

    /// Search files for a phrase.
    fn search(&mut self, dir: PathBuf, replacing: bool) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Searcher;
        let size: Size = Term::size().unwrap();
        let phrase = None;
        let mut searcher_props = SearcherProps::new(self.config.clone(), dir, size, phrase, None);
        if replacing {
            searcher_props = searcher_props.replacing();
        }
        self.searcher = Some(Searcher::new(searcher_props));
        None
    }

    /// Chat about a directory.
    fn chat(&mut self, dir: PathBuf) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Chat;
        let size: Size = Term::size().unwrap();
        let chat_props = ChatProps::builder().dir(dir).size(size).build();
        // NOTE: The chat which was left goes on being told about its reply until another is
        // started, which is when the prompt what to say was typed in is done with.
        let mut requests: Vec<Request> = Vec::new();
        if let Some(was) = self.chat.replace(Chat::new(chat_props)) {
            requests.extend(was.close());
        }
        requests.push(Chat::initial_request());
        Some(SystemEffect::Requests(requests))
    }

    /// Edit a file, starting at the position.
    fn edit(&mut self, path: PathBuf, at: Option<Position>) -> Option<SystemEffect<Request>> {
        self.edited_from = std::mem::replace(&mut self.mode, Mode::Editor);
        let size: Size = Term::size().unwrap();
        let editor: Editor =
            Editor::new(EditorProps::builder().path(path).size(size).at(at).build());
        let request: Request = editor.open();
        self.editor = Some(editor);
        Some(SystemEffect::Request(request))
    }

    /// Go back from the editor to what the file was edited from.
    fn quit_editor(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = std::mem::take(&mut self.edited_from);
        self.editor = None;
        None
    }

    /// Go back from the editor to what the file was edited from, and open the file in vim.
    fn quit_editor_for_vim(&mut self, vim_args: VimArgs) -> Option<SystemEffect<Request>> {
        self.quit_editor();
        let program = Box::new(Vim::new(vim_args));
        Some(SystemEffect::RunProgram { program })
    }

    /// Go back to the browser from the file creator.
    fn quit_file_creator(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Browse;
        None
    }

    /// Go back to the browser from the finder.
    fn quit_finder(&mut self, dir: PathBuf) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Browse;
        self.show_dir(dir)
    }

    /// Go back to the browser from the searcher.
    fn quit_searcher(&mut self, dir: PathBuf) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Browse;
        self.show_dir(dir)
    }

    /// Tell the browser to show a directory.
    ///
    /// The directory bar in the finder or the searcher goes somewhere without the browser knowing
    /// about it, so the browser is shown where the finder or the searcher was left rather than
    /// where it was itself when it was left. It stays as it was if the directory is the same one.
    fn show_dir(&mut self, dir: PathBuf) -> Option<SystemEffect<Request>> {
        let browser = self.browser.as_mut()?;
        match browser.handle(BrowserEvent::SetDir { dir }) {
            Some(BrowserEffect::Request(request)) => Some(SystemEffect::Request(request)),
            // Showing a directory only asks for the files in it.
            _ => None,
        }
    }

    /// Go back to the browser from the chat.
    fn quit_chat(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Browse;
        None
    }

    /// Look through the past chats.
    fn history(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = Mode::History;
        let mut history: History = History::new(Term::size().unwrap());
        let request: Request = history.list();
        self.history = Some(history);
        Some(SystemEffect::Request(request))
    }

    /// Search the past chats.
    fn search_history(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = Mode::HistorySearcher;
        self.history_searcher = Some(HistorySearcher::new(Term::size().unwrap()));
        None
    }

    /// Go back to the chat from the past chats.
    fn quit_history(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Chat;
        self.resize_chat();
        None
    }

    /// Tell the chat how big the terminal is now.
    ///
    /// Only the mode which is showing is told when the terminal changes size, so a chat which was
    /// left to look through the past ones has to be told again on the way back. How far back what
    /// was said can be read depends on how much of it fits, so a chat which was told the wrong
    /// size scrolls by the wrong amount.
    fn resize_chat(&mut self) {
        let size: Size = match Term::size() {
            Ok(size) => size,
            Err(_) => return,
        };

        if let Some(chat) = self.chat.as_mut() {
            chat.handle(Event::TermEvent(TermEvent::Resize(size)).into());
        }
    }

    /// Open a chat from the past chats.
    fn open_chat(&mut self, id: i64) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Chat;
        self.resize_chat();
        let request = self.chat.as_mut()?.open(id);
        Some(SystemEffect::Request(request))
    }

    /// Start a new chat from the past chats.
    fn new_chat(&mut self) -> Option<SystemEffect<Request>> {
        self.mode = Mode::Chat;
        self.resize_chat();
        let requests: Vec<Request> = self.chat.as_mut()?.start_new();
        Some(SystemEffect::Requests(requests))
    }

    /// If the bell sound is configured to be made, then return the effect for making the bell
    /// sound.
    fn bell(&self) -> Option<SystemEffect<Request>> {
        match self.config.general().bell() {
            true => Some(SystemEffect::Bell),
            false => None,
        }
    }
}

impl Stateful<Action, SystemEffect<Request>> for State {
    fn perform(&mut self, action: Action) -> Option<SystemEffect<Request>> {
        match action {
            Action::Browse { dir, file } => self.browse(dir, file),
            Action::CreateFile { dir, purpose } => self.create_file(dir, purpose),
            Action::Find { dir } => self.find(dir),
            Action::Search { dir, replacing } => self.search(dir, replacing),
            Action::Chat { dir } => self.chat(dir),
            Action::QuitChat => self.quit_chat(),
            Action::History => self.history(),
            Action::SearchHistory => self.search_history(),
            Action::QuitHistory => self.quit_history(),
            Action::OpenChat { id } => self.open_chat(id),
            Action::NewChat => self.new_chat(),
            Action::Edit { path, at } => self.edit(path, at),
            Action::QuitEditor => self.quit_editor(),
            Action::QuitEditorForVim(vim_args) => self.quit_editor_for_vim(vim_args),
            Action::QuitFileCreator => self.quit_file_creator(),
            Action::QuitFinder { dir } => self.quit_finder(dir),
            Action::QuitSearcher { dir } => self.quit_searcher(dir),
            Action::Bell => self.bell(),
        }
    }
}

/// Which mode insh is in.
#[derive(Default)]
enum Mode {
    /// The panes of a session.
    Session,
    /// Browsing the files in a directory.
    #[default]
    Browse,
    /// Making a new file.
    FileCreator,
    /// Finding files by name.
    Finder,
    /// Searching files for a phrase.
    Searcher,
    /// Chatting with an AI inference engine.
    Chat,
    /// Looking through the past chats.
    History,
    /// Searching the past chats.
    HistorySearcher,
    /// Editing a file.
    Editor,
    /// Nothing, so insh exits when anything happens.
    Nothing,
}

/// An insh action.
enum Action {
    /// Browse a directory.
    Browse {
        /// The directory to browse.
        dir: PathBuf,
        /// The file to select.
        file: Option<PathBuf>,
    },
    /// Make a new file, or name one to edit.
    CreateFile {
        /// The directory the file is in.
        dir: PathBuf,
        /// What the file is named for.
        purpose: FileCreatorPurpose,
    },
    /// Find files by name.
    Find {
        /// The directory to look in.
        dir: PathBuf,
    },
    /// Search files for a phrase, or replace one in them.
    Search {
        /// The directory to search in.
        dir: PathBuf,
        /// Whether the phrase is being replaced rather than only looked for.
        replacing: bool,
    },
    /// Chat about a directory.
    Chat {
        /// The directory to chat about.
        dir: PathBuf,
    },
    /// Edit a file.
    Edit {
        /// The file.
        path: PathBuf,
        /// Where the cursor starts, which is the start of the file when it is nowhere in
        /// particular.
        at: Option<Position>,
    },
    /// Go back from the editor to what the file was edited from.
    QuitEditor,
    /// Go back from the editor to what the file was edited from, and open the file in vim.
    QuitEditorForVim(VimArgs),
    /// Ring the bell.
    Bell,
    /// Go back to the browser from the file creator.
    QuitFileCreator,
    /// Go back to the browser from the finder.
    QuitFinder {
        /// The directory which was being looked in.
        dir: PathBuf,
    },
    /// Go back to the browser from the searcher.
    QuitSearcher {
        /// The directory which was being searched in.
        dir: PathBuf,
    },
    /// Go back to the browser from the chat.
    QuitChat,
    /// Look through the past chats.
    History,
    /// Search the past chats.
    SearchHistory,
    /// Go back to the chat from the past chats.
    QuitHistory,
    /// Open a chat from the past chats.
    OpenChat {
        /// Which chat to open.
        id: i64,
    },
    /// Start a new chat from the past chats.
    NewChat,
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Insh, Mode, State};
    use crate::components::session::{Props as SessionProps, Session};
    use crate::config::Config;

    use insh_api::{
        AiStatusResponseParams, ChatResponseParams, EditorSentResponseParams,
        GetFilesResponseParams, Layout, LayoutResponseParams, PaneKind, PaneLayout, Request,
        Response, ResponseParams, Window,
    };
    use rend::{Fabric, Location, Size};
    use term::{Key, KeyEvent, KeyMods, TermEvent};
    use til::{Component, Event, SystemEffect};

    use uuid::Uuid;

    /// The request the session is reported on.
    const REQUEST: Uuid = Uuid::from_u128(100);

    /// How big the terminal is.
    const SIZE: Size = Size {
        rows: 24,
        columns: 80,
    };

    /// Return what the key asks for.
    fn press(insh: &mut Insh, key: Key) -> Option<SystemEffect<Request>> {
        insh.handle(Event::TermEvent(TermEvent::KeyEvent(KeyEvent {
            key,
            mods: KeyMods::NONE,
        })))
    }

    /// Return insh showing a session with one pane in it.
    fn in_a_session() -> (Insh, Vec<Request>) {
        let session: Session = Session::new(
            SessionProps::builder()
                .request(REQUEST)
                .size(SIZE)
                .dir(PathBuf::from("/tmp"))
                .config(Config::default())
                .build(),
        );
        let mut insh = Insh {
            state: State {
                mode: Mode::Session,
                browser: None,
                file_creator: None,
                finder: None,
                searcher: None,
                session: Some(session),
                chat: None,
                history: None,
                history_searcher: None,
                editor: None,
                edited_from: Mode::Browse,
                config: Config::default(),
            },
        };

        let pane: Uuid = Uuid::from_u128(1);
        let window: Uuid = Uuid::from_u128(200);
        let layout: Layout = Layout::builder()
            .session(Uuid::from_u128(201))
            .name("0")
            .windows(vec![Window::builder().window(window).name("0").build()])
            .window(window)
            .panes(vec![PaneLayout::builder()
                .pane(pane)
                .at(Location::default())
                .size(Size::new(23, 80))
                .kind(PaneKind::Component)
                .build()])
            .pane(pane)
            .build();
        let effect = insh.handle(Event::Response(
            Response::builder()
                .uuid(REQUEST)
                .params(ResponseParams::Layout(
                    LayoutResponseParams::builder().layout(layout).build(),
                ))
                .build(),
        ));
        let requests: Vec<Request> = match effect {
            Some(SystemEffect::Requests(requests)) => requests,
            _ => panic!("Expected the pane to ask for its files."),
        };

        (insh, requests)
    }

    #[test]
    fn test_a_reply_reaches_a_chat_in_a_pane_of_a_session() {
        let (mut insh, requests): (Insh, Vec<Request>) = in_a_session();
        for request in requests
            .iter()
            .filter(|request| matches!(request.params(), insh_api::RequestParams::GetFiles(_)))
        {
            insh.handle(Event::Response(
                Response::builder()
                    .uuid(*request.uuid())
                    .params(ResponseParams::GetFiles(
                        GetFilesResponseParams::builder()
                            .result(Ok(Vec::new()))
                            .build(),
                    ))
                    .build(),
            ));
        }

        let asked: Vec<Request> = match press(&mut insh, Key::Char('a')) {
            Some(SystemEffect::Requests(asked)) => asked,
            _ => panic!("Expected the chat to ask whether there is anything to chat with."),
        };
        let prompt: Request = match insh.handle(Event::Response(
            Response::builder()
                .uuid(*asked[0].uuid())
                .params(ResponseParams::AiStatus(
                    AiStatusResponseParams::builder().configured(true).build(),
                ))
                .build(),
        )) {
            Some(SystemEffect::Requests(mut requests)) => requests.remove(0),
            Some(SystemEffect::Request(request)) => request,
            _ => panic!("Expected a prompt to be asked for."),
        };

        // NOTE: What to say is typed in the prompt, which the daemon says was sent.
        let request: Request = match insh.handle(Event::Response(
            Response::builder()
                .uuid(*prompt.uuid())
                .params(ResponseParams::EditorSent(
                    EditorSentResponseParams::builder()
                        .text(String::from("h"))
                        .build(),
                ))
                .build(),
        )) {
            Some(SystemEffect::Requests(mut requests)) => requests.remove(0),
            Some(SystemEffect::Request(request)) => request,
            _ => panic!("Expected a reply to be asked for."),
        };
        insh.handle(Event::Response(
            Response::builder()
                .uuid(*request.uuid())
                .params(ResponseParams::Chat(
                    ChatResponseParams::builder()
                        .chat_id(Some(1))
                        .delta("the reply")
                        .build(),
                ))
                .last(true)
                .build(),
        ));

        let fabric: Fabric = insh.render(SIZE);
        let drawn: String = (0..fabric.size().rows)
            .map(|row| fabric.text(row, 0..fabric.size().columns))
            .collect::<Vec<String>>()
            .join("\n");

        assert!(drawn.contains("the reply"));
    }
}

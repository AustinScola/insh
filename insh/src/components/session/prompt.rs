//! Contains the [`Prompt`] component, which is where a command for the multiplexer is typed.

/// Contains the [`Asking`] enum.
mod asking {
    /// What the prompt is asking for.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Asking {
        /// A command for the multiplexer.
        Command,
        /// What to call the session.
        SessionName,
        /// What to call the window.
        WindowName,
        /// What to call the pane.
        PaneName,
        /// What to look for going down through the pane being looked back through.
        SearchDown,
        /// What to look for going up through the pane being looked back through.
        SearchUp,
    }

    impl Asking {
        /// Return what is shown before what has been typed.
        pub fn marker(&self) -> &'static str {
            return match self {
                Self::Command => ":",
                Self::SessionName => "Rename session:",
                Self::WindowName => "Rename window:",
                Self::PaneName => "Rename pane:",
                Self::SearchDown => "Search down:",
                Self::SearchUp => "Search up:",
            };
        }
    }
}
pub use asking::Asking;

/// Contains the [`Complaint`] struct.
mod complaint {
    /// What is said about what was typed when it could not be done.
    #[derive(Debug, PartialEq, Eq)]
    pub struct Complaint {
        /// What to say about it.
        pub message: String,
    }

    impl Complaint {
        /// Return a complaint which says the given thing.
        pub fn saying(message: impl Into<String>) -> Self {
            return Self {
                message: message.into(),
            };
        }
    }
}
pub use complaint::Complaint;

/// Contains the [`Words`] struct.
mod words {
    use super::Complaint;

    /// The words of a line typed at the prompt.
    ///
    /// A line is split the way a shell splits one rather than on whitespace alone, so that a name
    /// with a space in it can be given as one word by quoting it.
    #[derive(Debug, PartialEq, Eq)]
    pub struct Words {
        /// The words themselves.
        words: Vec<String>,
    }

    impl Words {
        /// Return the words of the line, which is nothing to complain about when it has none.
        pub fn of(line: &str) -> Result<Self, Complaint> {
            let mut words: Vec<String> = Vec::new();
            let mut word = String::new();
            // Whether a word has been begun, which quotes do without putting anything in it.
            let mut begun: bool = false;
            // Which quote the word is inside of, when it is inside one.
            let mut quote: Option<char> = None;
            // Whether the last character was the one which takes away what the next one means.
            let mut escaped: bool = false;

            for character in line.chars() {
                if escaped {
                    word.push(character);
                    escaped = false;
                    continue;
                }

                match (quote, character) {
                    // NOTE: A single quote takes nothing as meaning anything else, which is what
                    // makes it the one to quote something with a backslash in it with.
                    (Some('\''), '\\') => word.push('\\'),
                    (None | Some('"'), '\\') => {
                        escaped = true;
                        begun = true;
                    }
                    (None, '\'' | '"') => {
                        quote = Some(character);
                        begun = true;
                    }
                    (Some(open), character) if character == open => quote = None,
                    (None, character) if character.is_whitespace() => {
                        if begun {
                            words.push(std::mem::take(&mut word));
                            begun = false;
                        }
                    }
                    (_, character) => {
                        word.push(character);
                        begun = true;
                    }
                }
            }

            if escaped {
                return Err(Complaint::saying("Nothing follows the backslash"));
            }
            if let Some(open) = quote {
                return Err(Complaint::saying(format!("Unmatched {}", open)));
            }
            if begun {
                words.push(word);
            }

            return Ok(Self { words });
        }

        /// Return the words themselves.
        pub fn words(&self) -> &[String] {
            &self.words
        }

        /// Return whether the line had no words in it at all.
        pub fn is_empty(&self) -> bool {
            self.words.is_empty()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        use test_case::test_case;

        #[test_case("one two", Ok(vec!["one", "two"]); "words apart")]
        #[test_case("  one   two  ", Ok(vec!["one", "two"]); "words apart with spaces around them")]
        #[test_case("'one two'", Ok(vec!["one two"]); "a word in single quotes")]
        #[test_case("\"one two\"", Ok(vec!["one two"]); "a word in double quotes")]
        #[test_case("one' 'two", Ok(vec!["one two"]); "quotes partway through a word")]
        #[test_case("one\\ two", Ok(vec!["one two"]); "a space taken as part of a word")]
        #[test_case("'\\'", Ok(vec!["\\"]); "a backslash in single quotes, which means only itself")]
        #[test_case("''", Ok(vec![""]); "nothing in quotes, which is a word all the same")]
        #[test_case("", Ok(vec![]); "nothing at all")]
        #[test_case("'one", Err(Complaint::saying("Unmatched '")); "a quote which is never closed")]
        #[test_case("one\\", Err(Complaint::saying("Nothing follows the backslash")); "a backslash with nothing after it")]
        fn test_of(line: &str, expected: Result<Vec<&str>, Complaint>) {
            let result = Words::of(line).map(|words| words.words().to_vec());

            assert_eq!(
                result,
                expected.map(|words| words
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<String>>())
            );
        }
    }
}
pub use words::Words;

/// Contains the [`Command`] enum.
mod command {
    use super::{Complaint, Words};
    use crate::args::Command as InshCommand;
    use crate::string::CapitalizeFirstLetterExt;

    use clap::error::{ContextKind, ContextValue, ErrorKind};
    use clap::{Error as ClapError, Parser, Subcommand, ValueEnum};

    /// What was typed at the prompt, which is a command along with whatever was given to it.
    ///
    /// NOTE: This is what clap is given the words to fill in. The prompt is not a command line, so
    /// nothing about it is laid out for a terminal: there is no help, since there is nowhere in a
    /// one row prompt to put it, and what is complained about is cut down to the one line there is
    /// room for.
    #[derive(Parser, Debug)]
    #[command(
        no_binary_name = true,
        disable_help_flag = true,
        disable_help_subcommand = true,
        disable_version_flag = true
    )]
    struct Line {
        /// The command which was typed.
        #[command(subcommand)]
        command: Command,
    }

    /// What a pane shows other than the panes themselves.
    #[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Mode {
        /// Looking back through a pane and taking from it.
        Copy,
        /// Typing a command for the multiplexer.
        Prompt,
    }

    /// A command for the multiplexer.
    ///
    /// Every key the multiplexer takes does one of these, so that there is nothing which can be
    /// done with a key which cannot be typed at the prompt, and nothing at the prompt which has to
    /// be written twice to be bound to a key as well.
    #[derive(Subcommand, Clone, Debug, PartialEq, Eq)]
    pub enum Command {
        /// Split the pane what is typed goes to, side by side.
        SplitVertically {
            /// What the new pane shows, the same way insh is started, which is the browser when it
            /// is not said.
            #[command(subcommand)]
            component: Option<InshCommand>,
        },
        /// Split the pane what is typed goes to, one above the other.
        SplitHorizontally {
            /// What the new pane shows, the same way insh is started, which is the browser when it
            /// is not said.
            #[command(subcommand)]
            component: Option<InshCommand>,
        },
        /// Split the pane what is typed goes to side by side, and then each of those one above the
        /// other, into a grid of four.
        SplitQuad,
        /// Close a pane.
        KillPane {
            /// The pane of the window to close, which is the one what is typed goes to when it is
            /// not given.
            name: Option<String>,
        },
        /// Close a window and every pane in it.
        KillWindow {
            /// The window of the session to close, which is the one being looked at when it is not
            /// given.
            name: Option<String>,
        },
        /// Close a session and every window in it.
        KillSession {
            /// The session to close, which is the one being shown when it is not given.
            name: Option<String>,
        },
        /// Send what is typed to the pane below.
        FocusDown,
        /// Send what is typed to the pane above.
        FocusUp,
        /// Send what is typed to the pane on the left.
        FocusLeft,
        /// Send what is typed to the pane on the right.
        FocusRight,
        /// Move the line below the pane what is typed goes to, a row down.
        ResizePaneDown,
        /// Move the line below the pane what is typed goes to, a row up.
        ResizePaneUp,
        /// Move the line beside the pane what is typed goes to, a column left.
        ResizePaneLeft,
        /// Move the line beside the pane what is typed goes to, a column right.
        ResizePaneRight,
        /// Send what is typed to every pane of the window at once, or stop.
        SynchronizePanes,
        /// Make the pane what is typed goes to fill the window, or put the window back.
        ToggleZoom,
        /// Swap the pane what is typed goes to with the one before it.
        SwitchPanePrevious,
        /// Swap the pane what is typed goes to with the one after it.
        SwitchPaneNext,
        /// Swap two panes, each going where the other was.
        SwapPane {
            /// One of the panes.
            one: String,
            /// The other pane.
            other: String,
        },
        /// Type keys into a pane, written the way vim writes them.
        SendKeys {
            /// The pane.
            pane: String,
            /// The keys.
            keys: String,
        },
        /// Say what the session is called.
        RenameSession {
            /// What to call it, which is asked for when it is not given.
            name: Option<String>,
        },
        /// Say what the window is called.
        RenameWindow {
            /// What to call it, which is asked for when it is not given.
            name: Option<String>,
        },
        /// Say what the pane what is typed goes to is called.
        RenamePane {
            /// What to call it, which is asked for when it is not given.
            name: Option<String>,
        },
        /// Say which directory a new pane starts in.
        SetDir {
            /// Set it for the window, which is what is done when nothing is said.
            #[arg(short, long, conflicts_with = "session")]
            window: bool,
            /// Set it for the session, which goes for every window with none of its own.
            #[arg(short, long)]
            session: bool,
            /// The directory, which is from the directory of the pane when it is a relative one.
            dir: String,
        },
        /// Take the browser in every pane of the window or session to a directory.
        ChangeDir {
            /// Change it for the window, which is what is done when nothing is said.
            #[arg(short, long, conflicts_with = "session")]
            window: bool,
            /// Change it for every window of the session.
            #[arg(short, long)]
            session: bool,
            /// The directory, which is from the directory of the pane when it is a relative one.
            dir: String,
        },
        /// Say which directory a new pane starts in and take the browser in every pane
        /// of the window or session to it, which is `set-dir` and `change-dir` together.
        Dir {
            /// Do it for the window, which is what is done when nothing is said.
            #[arg(short, long, conflicts_with = "session")]
            window: bool,
            /// Do it for the session, which goes for every window of it.
            #[arg(short, long)]
            session: bool,
            /// The directory, which is from the directory of the pane when it is a relative one.
            dir: String,
        },
        /// Make a new session.
        NewSession {
            /// What to call it, which is a name made up from the ones already taken when there is
            /// none.
            name: Option<String>,
        },
        /// Make a new window.
        NewWindow {
            /// What to call it, which is a name made up from the ones already taken when there is
            /// none.
            name: Option<String>,
        },
        /// Show something other than the panes.
        ChangeMode {
            /// What to show.
            mode: Mode,
        },
        /// List the sessions and the windows in them.
        #[command(alias = "ls")]
        ListSessions,
        /// Stop showing the session.
        Detach,
    }

    impl Command {
        /// Return the command which the text is, which is nothing at all when nothing was typed.
        pub fn of(text: &str) -> Result<Option<Self>, Complaint> {
            let words: Words = Words::of(text)?;
            // Nothing was typed at all, which is not something to complain about.
            if words.is_empty() {
                return Ok(None);
            }

            return match Line::try_parse_from(words.words()) {
                Ok(line) => Ok(Some(line.command)),
                Err(error) => Err(Self::complaint(&error)),
            };
        }

        /// Return what to say about what clap could not take.
        ///
        /// What clap says is written for a terminal, so it runs to several lines and ends by
        /// saying to ask for help. The first line of it is the one which says what was wrong, and
        /// the ones it words poorly for a prompt are worded again here.
        fn complaint(error: &ClapError) -> Complaint {
            let typed: Option<&str> = match error.get(ContextKind::InvalidSubcommand) {
                Some(ContextValue::String(typed)) => Some(typed.as_str()),
                _ => None,
            };

            return match (error.kind(), typed) {
                (ErrorKind::InvalidSubcommand, Some(typed)) => {
                    Complaint::saying(format!("Unknown command: {}", typed))
                }
                (ErrorKind::InvalidSubcommand | ErrorKind::MissingSubcommand, None) => {
                    Complaint::saying("Unknown command")
                }
                _ => Complaint::saying(Self::first_line(error)),
            };
        }

        /// Return the first line of what clap said, without the word it puts before it.
        ///
        /// It is capitalized because clap does not capitalize what it says and everything else
        /// which is complained about here is.
        fn first_line(error: &ClapError) -> String {
            let said: String = error.render().to_string();
            let line: &str = said.lines().next().unwrap_or_default();

            return line
                .trim_start_matches("error: ")
                .to_string()
                .capitalize_first_letter();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        use test_case::test_case;

        #[test_case("split-vertically", Ok(Some(Command::SplitVertically { component: None })); "splitting side by side")]
        #[test_case("split-horizontally", Ok(Some(Command::SplitHorizontally { component: None })); "splitting one above the other")]
        #[test_case("split-vertically c -p 'about this'", Ok(Some(Command::SplitVertically { component: Some(InshCommand::Chat { prompt: Some(String::from("about this")) }) })); "splitting side by side for a chat")]
        #[test_case("split-horizontally e src/main.rs:42", Ok(Some(Command::SplitHorizontally { component: Some(InshCommand::Edit { browse: false, file_line_column: Some("src/main.rs:42".parse().unwrap()) }) })); "splitting one above the other to edit a file")]
        #[test_case("split-vertically f", Ok(Some(Command::SplitVertically { component: Some(InshCommand::Find { phrase: None }) })); "splitting side by side to find files")]
        #[test_case("swap-pane 0 2", Ok(Some(Command::SwapPane { one: String::from("0"), other: String::from("2") })); "swapping two panes")]
        #[test_case("send-keys 1 'ls<CR>'", Ok(Some(Command::SendKeys { pane: String::from("1"), keys: String::from("ls<CR>") })); "typing into a pane")]
        #[test_case("split-quad", Ok(Some(Command::SplitQuad)); "splitting into a grid")]
        #[test_case("kill-pane", Ok(Some(Command::KillPane { name: None })); "closing a pane")]
        #[test_case("kill-pane 2", Ok(Some(Command::KillPane { name: Some(String::from("2")) })); "closing a pane by its name")]
        #[test_case("kill-window", Ok(Some(Command::KillWindow { name: None })); "closing a window")]
        #[test_case("kill-window notes", Ok(Some(Command::KillWindow { name: Some(String::from("notes")) })); "closing a window by its name")]
        #[test_case("kill-session", Ok(Some(Command::KillSession { name: None })); "closing a session")]
        #[test_case("kill-session work", Ok(Some(Command::KillSession { name: Some(String::from("work")) })); "closing a session by its name")]
        #[test_case("rename-pane", Ok(Some(Command::RenamePane { name: None })); "asking what to call the pane")]
        #[test_case("rename-pane logs", Ok(Some(Command::RenamePane { name: Some(String::from("logs")) })); "saying what to call the pane")]
        #[test_case("change-dir /tmp", Ok(Some(Command::ChangeDir { window: false, session: false, dir: String::from("/tmp") })); "changing the directory, of the window by default")]
        #[test_case("change-dir -s /tmp", Ok(Some(Command::ChangeDir { window: false, session: true, dir: String::from("/tmp") })); "changing the directory of the session")]
        #[test_case("focus-down", Ok(Some(Command::FocusDown)); "the pane below")]
        #[test_case("focus-up", Ok(Some(Command::FocusUp)); "the pane above")]
        #[test_case("focus-left", Ok(Some(Command::FocusLeft)); "the pane on the left")]
        #[test_case("focus-right", Ok(Some(Command::FocusRight)); "the pane on the right")]
        #[test_case("resize-pane-down", Ok(Some(Command::ResizePaneDown)); "the line below, down")]
        #[test_case("resize-pane-up", Ok(Some(Command::ResizePaneUp)); "the line below, up")]
        #[test_case("resize-pane-left", Ok(Some(Command::ResizePaneLeft)); "the line beside, left")]
        #[test_case("resize-pane-right", Ok(Some(Command::ResizePaneRight)); "the line beside, right")]
        #[test_case("synchronize-panes", Ok(Some(Command::SynchronizePanes)); "typing in every pane at once")]
        #[test_case("toggle-zoom", Ok(Some(Command::ToggleZoom)); "filling the window with a pane")]
        #[test_case("switch-pane-previous", Ok(Some(Command::SwitchPanePrevious)); "swapping with the pane before")]
        #[test_case("switch-pane-next", Ok(Some(Command::SwitchPaneNext)); "swapping with the pane after")]
        #[test_case("rename-session", Ok(Some(Command::RenameSession { name: None })); "asking what to call the session")]
        #[test_case("rename-session work", Ok(Some(Command::RenameSession { name: Some(String::from("work")) })); "saying what to call the session")]
        #[test_case("rename-window", Ok(Some(Command::RenameWindow { name: None })); "asking what to call the window")]
        #[test_case("rename-window notes", Ok(Some(Command::RenameWindow { name: Some(String::from("notes")) })); "saying what to call the window")]
        #[test_case("set-dir /tmp", Ok(Some(Command::SetDir { window: false, session: false, dir: String::from("/tmp") })); "a directory, for the window by default")]
        #[test_case("set-dir --window /tmp", Ok(Some(Command::SetDir { window: true, session: false, dir: String::from("/tmp") })); "a directory for the window")]
        #[test_case("set-dir -w /tmp", Ok(Some(Command::SetDir { window: true, session: false, dir: String::from("/tmp") })); "a directory for the window, said the short way")]
        #[test_case("set-dir --session /tmp", Ok(Some(Command::SetDir { window: false, session: true, dir: String::from("/tmp") })); "a directory for the session")]
        #[test_case("set-dir -s '/tmp/the dir'", Ok(Some(Command::SetDir { window: false, session: true, dir: String::from("/tmp/the dir") })); "a directory for the session, said the short way with a space in it")]
        #[test_case("set-dir", Err(Complaint::saying("The following required arguments were not provided:")); "a directory is asked for but not given")]
        #[test_case("set-dir -w -s /tmp", Err(Complaint::saying("The argument '--window' cannot be used with '--session'")); "both a window and a session")]
        #[test_case("dir /tmp", Ok(Some(Command::Dir { window: false, session: false, dir: String::from("/tmp") })); "a directory for the window by default, both set and changed")]
        #[test_case("dir -s /tmp", Ok(Some(Command::Dir { window: false, session: true, dir: String::from("/tmp") })); "a directory for the session, both set and changed")]
        #[test_case("new-session", Ok(Some(Command::NewSession { name: None })); "a session")]
        #[test_case("new-session work", Ok(Some(Command::NewSession { name: Some(String::from("work")) })); "a session with a name")]
        #[test_case("new-session 'the work one'", Ok(Some(Command::NewSession { name: Some(String::from("the work one")) })); "a session with a name with a space in it")]
        #[test_case("new-window", Ok(Some(Command::NewWindow { name: None })); "a window")]
        #[test_case("new-window notes", Ok(Some(Command::NewWindow { name: Some(String::from("notes")) })); "a window with a name")]
        #[test_case("change-mode copy", Ok(Some(Command::ChangeMode { mode: Mode::Copy })); "looking back through a pane")]
        #[test_case("change-mode prompt", Ok(Some(Command::ChangeMode { mode: Mode::Prompt })); "typing a command")]
        #[test_case("list-sessions", Ok(Some(Command::ListSessions)); "the sessions")]
        #[test_case("ls", Ok(Some(Command::ListSessions)); "the sessions, said the short way")]
        #[test_case("detach", Ok(Some(Command::Detach)); "detaching")]
        #[test_case("   new-window  ", Ok(Some(Command::NewWindow { name: None })); "with spaces around it")]
        #[test_case("", Ok(None); "nothing at all")]
        #[test_case("   ", Ok(None); "nothing but spaces")]
        #[test_case("wibble", Err(Complaint::saying("Unknown command: wibble")); "a word which is not a command")]
        #[test_case("change-mode", Err(Complaint::saying("The following required arguments were not provided:")); "a mode is asked for but not given")]
        #[test_case("change-mode wibble", Err(Complaint::saying("Invalid value 'wibble' for '<MODE>'")); "a mode which there is none of")]
        #[test_case("toggle-zoom wibble", Err(Complaint::saying("Unexpected argument 'wibble' found")); "a word which the command has no use for")]
        #[test_case("new-session 'work", Err(Complaint::saying("Unmatched '")); "a quote which is never closed")]
        fn test_of(typed: &str, expected: Result<Option<Command>, Complaint>) {
            assert_eq!(Command::of(typed), expected);
        }
    }
}
pub use command::{Command, Mode};

/// Contains the [`Prompt`] component.
mod prompt {
    use std::path::MAIN_SEPARATOR as PATH_SEPARATOR;

    use super::{Asking, Command, Complaint, Words};
    use crate::color::Color;
    use crate::completion::Completion;
    use crate::typed_path::TypedPath;

    use insh_api::{
        Request, RequestParams, Response, ResponseParams, SuggestCommandRequestParams,
        SuggestDirRequestParams,
    };
    use rend::{Cell, Fabric, Size, Yarn};
    use term::{Key, KeyEvent, KeyMods, TermEvent};

    use typed_builder::TypedBuilder;
    use uuid::Uuid;

    /// What the prompt has been asked to do.
    pub enum Effect {
        /// Ask the daemon for something.
        Request(Request),
        /// Do the command which was typed, and take note that it was run.
        Run {
            /// The command itself.
            command: Command,
            /// What was typed to run it, which is what is taken note of.
            typed: String,
        },
        /// Call what was being named what was typed.
        Name {
            /// What was being named.
            what: Asking,
            /// What to call it.
            name: String,
        },
        /// Stop showing the prompt.
        Close,
    }

    /// Where a command for the multiplexer, or what to call something, is typed.
    #[derive(TypedBuilder)]
    pub struct Prompt {
        /// What it is asking for.
        asking: Asking,
        /// What has been typed so far.
        #[builder(default)]
        typed: String,
        /// What a directory typed at it means.
        paths: TypedPath,
        /// What was said about the last thing which was typed, when it was not a command.
        #[builder(setter(skip), default)]
        complaint: Option<String>,
        /// What the daemon suggested the rest of what has been typed is.
        #[builder(setter(skip), default)]
        suggestion: Option<String>,
        /// The request which the suggestion being shown is for.
        ///
        /// NOTE: A suggestion is asked for on every key, so the one which is shown is the one the
        /// last request was answered with and whatever answers an older one is let go of.
        #[builder(setter(skip), default)]
        suggesting: Option<Uuid>,
        /// The directory which was asked to be suggested the rest of, when what is being typed is
        /// a directory rather than a command.
        #[builder(setter(skip), default)]
        suggesting_dir: Option<String>,
        /// What the directory which was asked for goes after, when it is not what has been typed.
        ///
        /// NOTE: This is the command which takes a directory while its name is still being typed,
        /// since the directory gone to last is a better guess at what comes after it than the one
        /// it was last run with.
        #[builder(setter(skip), default)]
        before_dir: Option<String>,
    }

    impl Prompt {
        /// The commands which a directory is typed after.
        const DIR_COMMANDS: [&'static str; 3] = ["set-dir", "change-dir", "dir"];

        /// Return whether the response is the answer to the suggestion which was asked for last.
        pub fn is_suggestion(&self, uuid: &Uuid) -> bool {
            return self.suggesting == Some(*uuid);
        }

        /// Take note of what the daemon suggested, which is ignored unless it was asked for last,
        /// and return whatever else there is to ask for.
        pub fn handle_response(&mut self, response: &Response) -> Option<Effect> {
            if Some(*response.uuid()) != self.suggesting {
                return None;
            }

            match response.params() {
                ResponseParams::SuggestCommand(params) => {
                    self.suggestion = params.suggestion().clone();
                    return self.suggest_dir_after_command();
                }
                ResponseParams::SuggestDir(params) => {
                    let suggestion: Option<String> = params
                        .suggestion()
                        .as_deref()
                        .and_then(|suggestion| self.dir_suggestion(suggestion));
                    // NOTE: The command which was suggested is kept when there is no directory to
                    // put after it instead.
                    if suggestion.is_some() || self.before_dir.is_none() {
                        self.suggestion = suggestion;
                    }
                }
                _ => {}
            }

            None
        }

        /// Return what asking for the directory gone to last asks for, when the command which was
        /// suggested takes a directory and only its name is being typed, so that what is suggested
        /// after it is where you are rather than where it was run last.
        fn suggest_dir_after_command(&mut self) -> Option<Effect> {
            if self.typed.trim().contains(char::is_whitespace) {
                return None;
            }

            let suggestion: &String = self.suggestion.as_ref()?;
            let words: Words = Words::of(suggestion).ok()?;
            let command: &String = words.words().first()?;
            if !Self::DIR_COMMANDS.contains(&command.as_str()) {
                return None;
            }

            self.before_dir = Some(format!("{} ", command));
            self.suggesting_dir = Some(String::new());
            let request = Request::builder()
                .params(RequestParams::SuggestDir(
                    SuggestDirRequestParams::builder()
                        .partial(String::new())
                        .build(),
                ))
                .build();
            self.suggesting = Some(*request.uuid());

            return Some(Effect::Request(request));
        }

        /// Return the whole of what has been typed with the rest of the directory which was
        /// suggested on the end of it.
        ///
        /// The directory comes back as an absolute path, but it is shown the way it is being typed,
        /// so only what comes after what was asked about goes on the end of what was typed. That
        /// is the same however the start of it was typed, whether from the home directory, from
        /// the directory of the pane, or from the root.
        fn dir_suggestion(&self, suggestion: &str) -> Option<String> {
            let asked: &str = self.suggesting_dir.as_deref()?;

            // NOTE: A directory suggested before any of it was typed is shown from the home
            // directory when it is in it, since that is the way it would most likely be typed.
            let from_home: String;
            let rest: &str = match asked.is_empty() {
                true => {
                    from_home = self.paths.as_typed_from_home(suggestion);
                    &from_home
                }
                false => suggestion.strip_prefix(asked)?,
            };

            // NOTE: What is typed is split into words the way a shell splits it, so anything in the
            // rest which would split it or be taken for a quote is said with a backslash before it.
            let mut suggested: String = match &self.before_dir {
                Some(before) => before.clone(),
                None => self.typed.trim_start().to_string(),
            };
            for character in rest.chars() {
                if character.is_whitespace() || matches!(character, '\\' | '\'' | '"') {
                    suggested.push('\\');
                }
                suggested.push(character);
            }

            return Some(suggested);
        }

        /// Do what the key says.
        pub fn handle(&mut self, term_event: TermEvent) -> Option<Effect> {
            let key_event: KeyEvent = match term_event {
                TermEvent::KeyEvent(key_event) => key_event,
                _ => return None,
            };

            match (key_event.key, key_event.mods) {
                (Key::Escape, _) => return Some(Effect::Close),
                (Key::Char('c'), KeyMods::CONTROL) => return Some(Effect::Close),
                (Key::CarriageReturn, _) => return self.run(),
                (Key::Char('u'), KeyMods::CONTROL) => {
                    self.typed.clear();
                    self.complaint = None;
                }
                (Key::Char('w'), KeyMods::CONTROL) => {
                    self.rub_out_word();
                    self.complaint = None;
                }
                (Key::Backspace | Key::Delete, _) => {
                    // NOTE: Rubbing out what is not there does nothing at all rather than giving
                    // up on the prompt, so that holding the key down is safe. Escape is what
                    // gives up on it.
                    self.typed.pop();
                    self.complaint = None;
                }
                // NOTE: Tab takes the next part of what is suggested, which is the next word or the
                // next part of a directory, and shift and tab take all of it, the way they do in a
                // directory bar. The rest is still the suggestion once a part has been taken, so it
                // is kept rather than asked for again.
                (Key::HorizontalTab, _) => {
                    if let Some(next) = self.next_part() {
                        self.typed = next;
                        if self.completion().is_some() {
                            return None;
                        }
                    }
                }
                (Key::BackTab, _) => {
                    if let Some(completion) = self.completion() {
                        self.typed = completion;
                    }
                }
                // NOTE: A character is only typed when nothing but shift is held with it, since
                // shift is what a character like `%` is typed with. A chord which means nothing
                // here does nothing rather than putting the letter of it in what was typed.
                (Key::Char(character), mods)
                    if !mods.intersects(KeyMods::CONTROL | KeyMods::ALT | KeyMods::SUPER) =>
                {
                    self.typed.push(character);
                    self.complaint = None;
                }
                _ => return None,
            }

            self.suggest()
        }

        /// Return what asking the daemon what the rest of what has been typed is asks for.
        ///
        /// Nothing is asked for a prompt which is asking what to call something, since what to
        /// call something is not something there is any suggesting.
        fn suggest(&mut self) -> Option<Effect> {
            if self.asking != Asking::Command {
                return None;
            }

            // The suggestion which is up is for less than has been typed now, so it is let go of
            // rather than left showing until the daemon answers.
            self.suggestion = None;
            self.before_dir = None;

            // NOTE: A directory which is being typed is suggested the way one typed in a directory
            // bar is, from the directories which have been gone to and then from the ones which
            // are there, rather than from the commands which have been run.
            // NOTE: Nothing of the directory having been typed yet asks for the one which was gone to
            // last, which is most likely the one which is wanted, rather than for the command
            // which was run last.
            self.suggesting_dir = self.dir_being_typed().map(|dir| match dir.is_empty() {
                true => String::new(),
                false => self.paths.resolve(&dir).to_string_lossy().into_owned(),
            });

            let params: RequestParams = match &self.suggesting_dir {
                Some(dir) => RequestParams::SuggestDir(
                    SuggestDirRequestParams::builder()
                        .partial(dir.clone())
                        .build(),
                ),
                None => RequestParams::SuggestCommand(
                    SuggestCommandRequestParams::builder()
                        .partial(self.typed.clone())
                        .build(),
                ),
            };
            let request = Request::builder().params(params).build();
            self.suggesting = Some(*request.uuid());

            return Some(Effect::Request(request));
        }

        /// Return the directory which is being typed after one of the commands which takes one,
        /// which is empty when none of it has been typed yet and nothing at all when it is
        /// something else being typed.
        ///
        /// Nothing is suggested for a directory which ends with a separator, the way nothing is in
        /// a directory bar, since there is no part of the next one typed to go on yet.
        fn dir_being_typed(&self) -> Option<String> {
            let words: Words = Words::of(&self.typed).ok()?;
            let (command, rest): (&String, &[String]) = words.words().split_first()?;
            if !Self::DIR_COMMANDS.contains(&command.as_str()) {
                return None;
            }

            if self.typed.ends_with(char::is_whitespace) {
                return match rest.iter().all(|word| word.starts_with('-')) {
                    true => Some(String::new()),
                    false => None,
                };
            }

            let dir: &String = rest.last()?;
            let typing_dir: bool =
                !dir.is_empty() && !dir.starts_with('-') && !dir.ends_with(PATH_SEPARATOR);

            return match typing_dir {
                true => Some(dir.clone()),
                false => None,
            };
        }

        /// Return what has been typed so far.
        #[cfg(test)]
        pub fn typed(&self) -> &str {
            &self.typed
        }

        /// Rub out the last word of what was typed, along with the spaces before it.
        fn rub_out_word(&mut self) {
            let kept: usize = self
                .typed
                .trim_end()
                .rfind(char::is_whitespace)
                .map_or(0, |at| at + 1);
            self.typed.truncate(kept);
        }

        /// Return the whole of what the daemon suggested what has been typed is the start of, which
        /// is nothing at all when it suggested nothing or when all of it has been typed already.
        fn completion(&self) -> Option<String> {
            let suggestion: &String = self.suggestion.as_ref()?;
            if suggestion.len() <= self.typed.trim_start().len() {
                return None;
            }

            return Some(suggestion.clone());
        }

        /// Return what has been typed with the next part of what was suggested on the end of it.
        ///
        /// A part is a word, or a part of a directory, so that the command which is being typed is
        /// taken before anything which was typed after it the last time it was run.
        fn next_part(&self) -> Option<String> {
            let suggestion: String = self.completion()?;
            return Completion::builder()
                .typed(self.typed.trim_start())
                .suggested(&suggestion)
                .separators(&[' ', PATH_SEPARATOR])
                .escapable(true)
                .build()
                .next_part();
        }

        /// Return what doing what was typed asks for.
        fn run(&mut self) -> Option<Effect> {
            if self.asking != Asking::Command {
                // Nothing is called nothing at all, so an empty name only closes the prompt. What
                // is looked for is left as it was typed, since the spaces in it are part of it.
                let name: String = match self.asking {
                    Asking::SearchDown | Asking::SearchUp => self.typed.clone(),
                    _ => self.typed.trim().to_string(),
                };
                return match name.is_empty() {
                    true => Some(Effect::Close),
                    false => Some(Effect::Name {
                        what: self.asking,
                        name,
                    }),
                };
            }

            match Command::of(&self.typed) {
                Ok(Some(command)) => Some(Effect::Run {
                    command,
                    typed: self.typed.trim().to_string(),
                }),
                // Nothing was typed, so there is nothing to do but stop.
                Ok(None) => Some(Effect::Close),
                Err(Complaint { message }) => {
                    self.complain(message);
                    None
                }
            }
        }

        /// Say what was wrong with what was typed, and start again from nothing.
        pub fn complain(&mut self, message: String) {
            self.complaint = Some(message);
            self.typed.clear();
            self.suggestion = None;
            self.suggesting = None;
            self.suggesting_dir = None;
            self.before_dir = None;
        }

        /// Draw the prompt, which is one row along the bottom where the footer usually is.
        ///
        /// It is written on the color which everything which stands out is written on rather than
        /// the one the footer is, so that it is plain that what is typed is going to the prompt
        /// and not to a pane.
        pub fn render(&self, size: Size) -> Fabric {
            if let Some(complaint) = &self.complaint {
                let mut yarn = Yarn::from(complaint.clone());
                yarn.resize(size.columns);
                yarn.color(Color::InvertedText.into());
                yarn.background(Color::Highlight.into());

                return Fabric::from(yarn);
            }

            let mut yarn = Yarn::from(format!("{}{}", self.asking.marker(), self.typed));
            yarn.color(Color::InvertedText.into());

            // The rest of the command which has been started is shown greyed ahead of what has
            // been typed, which tab takes. It is the only one it could be, so there is never more
            // than one of them to choose between. Tab only takes the next part of it, so that part
            // is shown darker than the rest, which shift and tab take as well.
            if let Some(completion) = self.completion() {
                let typed: &str = self.typed.trim_start();
                let next: usize = self.next_part().map_or(0, |next| next.len() - typed.len());

                if let Some(rest) = completion.strip_prefix(typed) {
                    let (next, rest): (&str, &str) = rest.split_at(next.min(rest.len()));

                    let mut next_yarn = Yarn::from(next);
                    next_yarn.color(Color::InvertedLightGrayedText.into());
                    let mut rest_yarn = Yarn::from(rest);
                    rest_yarn.color(Color::InvertedGrayedText.into());
                    yarn = yarn.concat(next_yarn).concat(rest_yarn);
                }
            }

            yarn.resize(size.columns);
            yarn.background(Color::Highlight.into());
            // NOTE: What is shown before what has been typed is drawn the way the label of a bar
            // in the finder or the searcher is.
            yarn.background_before(
                Color::LabelHighlight.into(),
                Cell::columns(self.asking.marker()),
            );

            return Fabric::from(yarn);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        use std::path::PathBuf;

        use insh_api::{SuggestCommandResponseParams, SuggestDirResponseParams};

        use test_case::test_case;

        /// Return a prompt for a command with the given thing typed at it already, in a pane whose
        /// directory is the home one.
        fn prompt(typed: &str) -> Prompt {
            Prompt::builder()
                .asking(Asking::Command)
                .typed(typed.to_string())
                .paths(
                    TypedPath::builder()
                        .home(Some(PathBuf::from("/home/pat")))
                        .from(PathBuf::from("/home/pat/work"))
                        .build(),
                )
                .build()
        }

        /// Type the character at the prompt, and return what it asks the daemon.
        fn type_character(prompt: &mut Prompt, character: char) -> Option<Request> {
            match prompt.handle(TermEvent::KeyEvent(KeyEvent {
                key: Key::Char(character),
                mods: KeyMods::NONE,
            })) {
                Some(Effect::Request(request)) => Some(request),
                _ => None,
            }
        }

        #[test_case("set-dir ~/fo", Some("/home/pat/fo"); "from the home directory")]
        #[test_case("set-dir /tm", Some("/tm"); "from the root")]
        #[test_case("set-dir -s fo", Some("/home/pat/work/fo"); "from the directory of the pane")]
        #[test_case("set-dir ../fo", Some("/home/pat/fo"); "from the directory above it")]
        #[test_case("set-dir ~/foo/", None; "ending with a separator, which has nothing to go on")]
        #[test_case("set-dir -", None; "an option")]
        #[test_case("set-dir ", Some(""); "none of it yet, which asks for the one gone to last")]
        #[test_case("set-dir -s ", Some(""); "none of it yet after an option")]
        #[test_case("change-dir ~/fo", Some("/home/pat/fo"); "for changing the directory")]
        #[test_case("change-dir ", Some(""); "none of it yet for changing the directory")]
        #[test_case("set-dir /tmp ", None; "after the directory")]
        #[test_case("new-session fo", None; "after another command")]
        fn test_a_directory_being_typed_is_suggested_the_way_a_directory_bar_suggests_one(
            typed: &str,
            expected: Option<&str>,
        ) {
            // All but the last character is typed already, and the last is typed now.
            let (before, last): (&str, &str) = typed.split_at(typed.len() - 1);
            let mut prompt = prompt(before);

            let request: Request =
                type_character(&mut prompt, last.chars().next().unwrap()).unwrap();

            let asked: Option<&str> = match request.params() {
                RequestParams::SuggestDir(params) => Some(params.partial()),
                _ => None,
            };
            assert_eq!(asked, expected);
        }

        #[test_case("set-dir ~/fo", "/home/pat/foo bar/", Some("set-dir ~/foo\\ bar/"); "the rest of it, shown the way it is being typed")]
        #[test_case("set-dir ../fo", "/home/pat/foo/", Some("set-dir ../foo/"); "from the directory above")]
        #[test_case("set-dir ~/fo", "/elsewhere/", None; "one which is not the rest of what was typed")]
        #[test_case("set-dir ", "/home/pat/foo bar/", Some("set-dir ~/foo\\ bar/"); "none of it typed, from the home directory")]
        #[test_case("set-dir ", "/elsewhere/", Some("set-dir /elsewhere/"); "none of it typed, outside the home directory")]
        fn test_the_directory_suggested_goes_on_the_end_of_what_was_typed(
            typed: &str,
            suggested: &str,
            expected: Option<&str>,
        ) {
            let (before, last): (&str, &str) = typed.split_at(typed.len() - 1);
            let mut prompt = prompt(before);
            let request: Request =
                type_character(&mut prompt, last.chars().next().unwrap()).unwrap();

            prompt.handle_response(
                &Response::builder()
                    .uuid(*request.uuid())
                    .params(ResponseParams::SuggestDir(
                        SuggestDirResponseParams::builder()
                            .suggestion(Some(suggested.to_string()))
                            .build(),
                    ))
                    .build(),
            );

            assert_eq!(prompt.completion().as_deref(), expected);
        }

        /// Return a prompt with the directory typed at it, which the daemon has suggested the rest
        /// of.
        fn suggested(typed: &str, suggested: &str) -> Prompt {
            let (before, last): (&str, &str) = typed.split_at(typed.len() - 1);
            let mut prompt = prompt(before);
            let request: Request =
                type_character(&mut prompt, last.chars().next().unwrap()).unwrap();
            prompt.handle_response(
                &Response::builder()
                    .uuid(*request.uuid())
                    .params(ResponseParams::SuggestDir(
                        SuggestDirResponseParams::builder()
                            .suggestion(Some(suggested.to_string()))
                            .build(),
                    ))
                    .build(),
            );
            prompt
        }

        /// Answer the request the prompt asked with the response parameters, and return what it
        /// asks for next.
        fn answer(
            prompt: &mut Prompt,
            request: &Request,
            params: ResponseParams,
        ) -> Option<Request> {
            let response: Response = Response::builder()
                .uuid(*request.uuid())
                .params(params)
                .build();
            match prompt.handle_response(&response) {
                Some(Effect::Request(request)) => Some(request),
                _ => None,
            }
        }

        #[test]
        fn test_the_directory_gone_to_last_is_suggested_while_the_command_is_being_typed() {
            let mut prompt = prompt("set-d");
            let request: Request = type_character(&mut prompt, 'i').unwrap();

            // The command was last run with another directory, so the one gone to last is asked
            // for to go after it instead.
            let asked: Request = answer(
                &mut prompt,
                &request,
                ResponseParams::SuggestCommand(
                    SuggestCommandResponseParams::builder()
                        .suggestion(Some(String::from("set-dir ~/old/")))
                        .build(),
                ),
            )
            .unwrap();
            assert!(matches!(
                asked.params(),
                RequestParams::SuggestDir(params) if params.partial().is_empty()
            ));

            answer(
                &mut prompt,
                &asked,
                ResponseParams::SuggestDir(
                    SuggestDirResponseParams::builder()
                        .suggestion(Some(String::from("/home/pat/new/")))
                        .build(),
                ),
            );
            assert_eq!(prompt.completion().as_deref(), Some("set-dir ~/new/"));
        }

        #[test]
        fn test_a_command_which_takes_no_directory_is_suggested_as_it_was_run() {
            let mut prompt = prompt("new-s");
            let request: Request = type_character(&mut prompt, 'e').unwrap();

            let asked: Option<Request> = answer(
                &mut prompt,
                &request,
                ResponseParams::SuggestCommand(
                    SuggestCommandResponseParams::builder()
                        .suggestion(Some(String::from("new-session work")))
                        .build(),
                ),
            );

            assert!(asked.is_none());
            assert_eq!(prompt.completion().as_deref(), Some("new-session work"));
        }

        #[test]
        fn test_tab_takes_the_next_part_of_a_directory_at_a_time() {
            let mut prompt = suggested("set-dir ~/fo", "/home/pat/foo/bar/");
            let tab = TermEvent::KeyEvent(KeyEvent {
                key: Key::HorizontalTab,
                mods: KeyMods::NONE,
            });

            assert!(prompt.handle(tab.clone()).is_none());
            assert_eq!(prompt.typed(), "set-dir ~/foo/");

            prompt.handle(tab);
            assert_eq!(prompt.typed(), "set-dir ~/foo/bar/");
        }

        #[test]
        fn test_tab_takes_the_command_before_the_directory_run_with_it_last_time() {
            let mut prompt = prompt("set-d");
            prompt.suggestion = Some(String::from("set-dir ~/foo/"));
            let tab = TermEvent::KeyEvent(KeyEvent {
                key: Key::HorizontalTab,
                mods: KeyMods::NONE,
            });

            prompt.handle(tab.clone());
            assert_eq!(prompt.typed(), "set-dir ");

            prompt.handle(tab);
            assert_eq!(prompt.typed(), "set-dir ~/");
        }

        #[test]
        fn test_shift_and_tab_takes_all_of_a_directory() {
            let mut prompt = suggested("set-dir ~/fo", "/home/pat/foo/bar/");

            prompt.handle(TermEvent::KeyEvent(KeyEvent {
                key: Key::BackTab,
                mods: KeyMods::SHIFT,
            }));

            assert_eq!(prompt.typed(), "set-dir ~/foo/bar/");
        }

        #[test_case(Key::Char('u'), KeyMods::CONTROL, ""; "clearing the line")]
        #[test_case(Key::Char('w'), KeyMods::CONTROL, "new-session "; "rubbing out the last word, which leaves the space before it")]
        #[test_case(Key::Backspace, KeyMods::NONE, "new-session wor"; "rubbing out a character")]
        #[test_case(Key::Char('%'), KeyMods::SHIFT, "new-session work%"; "a character typed with shift")]
        #[test_case(Key::Char('a'), KeyMods::CONTROL, "new-session work"; "a chord which means nothing here")]
        #[test_case(Key::Char('a'), KeyMods::ALT, "new-session work"; "a chord held with alt")]
        fn test_handle(key: Key, mods: KeyMods, expected: &str) {
            let mut prompt = prompt("new-session work");

            prompt.handle(TermEvent::KeyEvent(KeyEvent { key, mods }));

            assert_eq!(prompt.typed(), expected);
        }

        #[test_case(0, Color::LabelHighlight; "the label")]
        #[test_case(15, Color::Highlight; "what is typed")]
        fn test_renaming_is_drawn_the_way_a_bar_is(column: usize, expected: Color) {
            let prompt = Prompt::builder()
                .asking(Asking::WindowName)
                .typed(String::from("notes"))
                .paths(
                    TypedPath::builder()
                        .home(None)
                        .from(PathBuf::from("/"))
                        .build(),
                )
                .build();

            let fabric: Fabric = prompt.render(Size::new(1, 30));

            assert_eq!(
                fabric.spot(0, column).style().background(),
                Some(expected.into())
            );
        }

        #[test_case(Key::Escape, KeyMods::NONE; "escape")]
        #[test_case(Key::Char('c'), KeyMods::CONTROL; "control and c")]
        fn test_handle_closes(key: Key, mods: KeyMods) {
            let mut prompt = prompt("new-session work");

            let effect = prompt.handle(TermEvent::KeyEvent(KeyEvent { key, mods }));

            assert!(matches!(effect, Some(Effect::Close)));
        }
    }
}
pub use prompt::{Effect, Prompt};

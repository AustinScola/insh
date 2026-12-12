//! The tools which the inference engine can use in a reply.

use std::sync::Arc;
use std::thread::{self, ScopedJoinHandle};
use std::time::{Duration, Instant};

use super::cancel_subscription::CancelSubscription;
use super::edit_file::EditFile;
use super::fetch_web::FetchWeb;
use super::find_files::FindFiles;
use super::list_agents::ListAgents;
use super::list_buffers::ListBuffers;
use super::list_dir::ListDir;
use super::list_panes::ListPanes;
use super::message_agent::MessageAgent;
use super::multiplexer_command::{Command, MultiplexerCommand};
use super::open_file::OpenFile;
use super::query_database::QueryDatabase;
use super::read_chat::ReadChat;
use super::read_file::ReadFile;
use super::read_pane::ReadPane;
use super::rename_chat::RenameChat;
use super::replace_text::ReplaceText;
use super::run_bash::RunBash;
use super::search_chats::SearchChats;
use super::search_files::SearchFiles;
use super::search_web::SearchWeb;
use super::start_agent::StartAgent;
use super::stop_agent::StopAgent;
use super::subscribe_file_edits::SubscribeFileEdits;
use super::tool::Tool;
use super::tool_context::ToolContext;
use crate::agents::AgentsHandle;
use crate::config::Config;
use crate::editor::EditorHandle;
use crate::multiplexer::MultiplexerHandle;

use ai_client::{ToolCall, ToolDefinition, ToolResult};
use embedder::Embedder;
use insh_db::DbConnPool;
use web_client::WebClient;

/// What came of using a tool, and how long it took.
#[derive(Debug, Clone)]
pub struct Called {
    /// What came of it.
    pub result: ToolResult,
    /// How long it took.
    pub duration: Duration,
}

/// The tools which the inference engine can use in a reply.
#[derive(Default)]
pub struct Toolbox {
    /// The tools.
    tools: Vec<Box<dyn Tool>>,
    /// Whether the tools which can be are deferred until the engine searches for them.
    defer: bool,
}

impl Toolbox {
    /// Return the tools which are configured.
    pub fn from_config(
        config: &Config,
        editor: EditorHandle,
        multiplexer: MultiplexerHandle,
        agents: AgentsHandle,
        db_conn_pool: DbConnPool,
        embedder: Arc<Embedder>,
    ) -> Self {
        let mut tools: Vec<Box<dyn Tool>> = vec![
            Box::new(ReadFile::builder().editor(editor.clone()).build()),
            Box::new(EditFile::builder().editor(editor.clone()).build()),
            Box::new(ReplaceText::builder().editor(editor.clone()).build()),
            Box::new(ListBuffers::builder().editor(editor.clone()).build()),
            Box::new(SubscribeFileEdits::builder().editor(editor.clone()).build()),
            Box::new(CancelSubscription::builder().editor(editor).build()),
            Box::new(StartAgent::builder().agents(agents.clone()).build()),
            Box::new(StopAgent::builder().agents(agents.clone()).build()),
            Box::new(ListAgents::builder().agents(agents.clone()).build()),
            Box::new(MessageAgent::builder().agents(agents).build()),
            Box::new(ListDir),
            Box::new(FindFiles),
            Box::new(SearchFiles),
            Box::new(RunBash),
            Box::new(
                RenameChat::builder()
                    .db_conn_pool(db_conn_pool.clone())
                    .build(),
            ),
            Box::new(
                SearchChats::builder()
                    .db_conn_pool(db_conn_pool.clone())
                    .embedder(embedder)
                    .max_distance(config.ai().search().threshold())
                    .build(),
            ),
            Box::new(
                ReadChat::builder()
                    .db_conn_pool(db_conn_pool.clone())
                    .build(),
            ),
            Box::new(QueryDatabase::builder().db_conn_pool(db_conn_pool).build()),
            Box::new(
                ListPanes::builder()
                    .multiplexer(multiplexer.clone())
                    .build(),
            ),
            Box::new(ReadPane::builder().multiplexer(multiplexer.clone()).build()),
            Box::new(OpenFile::builder().multiplexer(multiplexer.clone()).build()),
        ];
        for command in Command::ALL {
            tools.push(Box::new(
                MultiplexerCommand::builder()
                    .command(command)
                    .multiplexer(multiplexer.clone())
                    .build(),
            ));
        }

        // Searching and reading go through the same provider, so the web is one thing to
        // configure and two tools to use.
        if let Some(web) = config.ai().tools().web() {
            let client: WebClient = WebClient::builder()
                .provider(web.provider())
                .api_key(web.api_key())
                .base_url(web.base_url().cloned())
                .num_results(web.search().num_results())
                .highlight_characters(web.search().highlight_characters())
                .max_characters(web.fetch().max_characters())
                .build();
            tools.push(Box::new(
                SearchWeb::builder().client(client.clone()).build(),
            ));
            tools.push(Box::new(FetchWeb::builder().client(client).build()));
        }

        return Self {
            tools,
            defer: config.ai().tools().defer(),
        };
    }

    /// Return what the inference engine is told about the tools.
    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools
            .iter()
            .map(|tool| {
                let mut definition: ToolDefinition = tool.definition();
                definition.deferred = self.defer && tool.deferred();
                definition
            })
            .collect()
    }

    /// Return the tool which a call asks for, if there is one by that name.
    fn tool(&self, call: &ToolCall) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .find(|tool| tool.name() == call.name)
            .map(|tool| tool.as_ref())
    }

    /// Return what to show while some calls are being made.
    ///
    /// Only the first is said, with how many others there are, so that it fits on a line.
    pub fn activity(&self, calls: &[ToolCall]) -> Option<String> {
        let first: &ToolCall = calls.first()?;
        let activity: String = match self.tool(first) {
            Some(tool) => tool.activity(&first.input),
            None => format!("Using {}", first.name),
        };

        return Some(match calls.len() {
            1 => activity,
            count => format!("{} and {} more", activity, count - 1),
        });
    }

    /// Make some calls, and return what came of each in the order they were asked for.
    ///
    /// Each call is a request of its own which can take seconds, so the ones which only read and
    /// come one after another are made at once. Every other call is made on its own, in the order
    /// it was asked for, since the engine can ask for one which depends on another, like splitting
    /// a pane and then typing into the new one.
    pub fn call_all(&self, calls: &[ToolCall], context: &ToolContext) -> Vec<Called> {
        let mut called: Vec<Called> = Vec::with_capacity(calls.len());
        let mut rest: &[ToolCall] = calls;
        while let Some(first) = rest.first() {
            let together: usize = match self.reads_only(first) {
                true => rest.iter().take_while(|call| self.reads_only(call)).count(),
                false => 1,
            };
            let (now, later): (&[ToolCall], &[ToolCall]) = rest.split_at(together);
            called.extend(self.call_at_once(now, context));
            rest = later;
        }
        return called;
    }

    /// Return whether a call is to a tool which only reads.
    fn reads_only(&self, call: &ToolCall) -> bool {
        return self.tool(call).is_some_and(|tool| tool.reads_only());
    }

    /// Make some calls at once, and return what came of each in the order they were asked for.
    fn call_at_once(&self, calls: &[ToolCall], context: &ToolContext) -> Vec<Called> {
        if let [call] = calls {
            return vec![self.call(call, context)];
        }

        return thread::scope(|scope| {
            let handles: Vec<ScopedJoinHandle<Called>> = calls
                .iter()
                .map(|call| scope.spawn(move || self.call(call, context)))
                .collect();

            handles
                .into_iter()
                .zip(calls)
                .map(|(handle, call)| {
                    handle.join().unwrap_or_else(|_| {
                        log::error!("The tool {:?} panicked.", call.name);
                        Called {
                            result: ToolResult::builder()
                                .id(call.id.clone())
                                .content("The tool failed unexpectedly.")
                                .is_error(true)
                                .build(),
                            duration: Duration::ZERO,
                        }
                    })
                })
                .collect()
        });
    }

    /// Make a call and return what came of it.
    ///
    /// A tool failing is something the inference engine is told about rather than the end of the
    /// reply, since it can often do something about it, like search for something else.
    fn call(&self, call: &ToolCall, context: &ToolContext) -> Called {
        let started: Instant = Instant::now();
        let result: Result<String, String> = match (self.tool(call), &call.malformed) {
            (None, _) => Err(format!("There is no tool named {:?}.", call.name)),
            (Some(_), Some(malformed)) => Err(malformed.clone()),
            (Some(tool), None) => tool.call(&call.input, context),
        };

        let (content, is_error): (String, bool) = match result {
            Ok(content) => (content, false),
            Err(error) => {
                log::error!("Failed to use the tool {:?}: {}", call.name, error);
                (error, true)
            }
        };

        return Called {
            result: ToolResult::builder()
                .id(call.id.clone())
                .content(content)
                .is_error(is_error)
                .build(),
            duration: started.elapsed(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;
    use std::time::Duration;

    use serde_json::{json, Value};

    /// A tool which says back what it is given, after waiting for as long as it is told to.
    struct Echo;

    impl Tool for Echo {
        fn name(&self) -> &'static str {
            "echo"
        }

        fn definition(&self) -> ToolDefinition {
            ToolDefinition::builder()
                .name(self.name())
                .description("Say it back.")
                .input_schema(json!({"type": "object"}))
                .build()
        }

        fn activity(&self, input: &Value) -> String {
            format!("Echoing {}", input["text"])
        }

        fn call(&self, input: &Value, _context: &ToolContext) -> Result<String, String> {
            std::thread::sleep(Duration::from_millis(input["wait"].as_u64().unwrap_or(0)));
            Ok(input["text"].as_str().unwrap_or_default().to_string())
        }
    }

    /// A tool which writes down that it was used, after waiting for as long as it is told to.
    struct Note {
        /// What was written down, in the order it was.
        noted: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        /// Whether it only reads.
        reads_only: bool,
    }

    impl Tool for Note {
        fn name(&self) -> &'static str {
            match self.reads_only {
                true => "read",
                false => "write",
            }
        }

        fn reads_only(&self) -> bool {
            self.reads_only
        }

        fn definition(&self) -> ToolDefinition {
            ToolDefinition::builder()
                .name(self.name())
                .description("Write it down.")
                .input_schema(json!({"type": "object"}))
                .build()
        }

        fn activity(&self, _input: &Value) -> String {
            String::from("Noting")
        }

        fn call(&self, input: &Value, _context: &ToolContext) -> Result<String, String> {
            std::thread::sleep(Duration::from_millis(input["wait"].as_u64().unwrap_or(0)));
            let text: String = input["text"].as_str().unwrap_or_default().to_string();
            self.noted.lock().unwrap().push(text.clone());
            Ok(text)
        }
    }

    /// Return a toolbox with only the echo in it.
    fn toolbox() -> Toolbox {
        Toolbox {
            tools: vec![Box::new(Echo)],
            defer: true,
        }
    }

    /// Calls to tools which write are made in the order asked for, and the calls which only read
    /// between them are made at once.
    #[test]
    fn test_writes_are_made_in_order() {
        let noted: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let toolbox: Toolbox = Toolbox {
            tools: vec![
                Box::new(Note {
                    noted: noted.clone(),
                    reads_only: false,
                }),
                Box::new(Note {
                    noted: noted.clone(),
                    reads_only: true,
                }),
            ],
            defer: true,
        };
        let calls: Vec<ToolCall> = vec![
            call("1", "write", json!({"text": "split", "wait": 50})),
            call("2", "write", json!({"text": "type"})),
            call("3", "read", json!({"text": "slow read", "wait": 50})),
            call("4", "read", json!({"text": "fast read"})),
            call("5", "write", json!({"text": "save"})),
        ];

        let called: Vec<Called> = toolbox.call_all(&calls, &context());

        assert_eq!(called.len(), 5);
        assert_eq!(
            *noted.lock().unwrap(),
            vec!["split", "type", "fast read", "slow read", "save"]
        );
    }

    /// Return the context of an agent.
    fn context() -> ToolContext {
        ToolContext::builder()
            .chat_id(1)
            .dir(PathBuf::from("/"))
            .build()
    }

    /// Return a call to a tool.
    fn call(id: &str, name: &str, input: Value) -> ToolCall {
        ToolCall::builder().id(id).name(name).input(input).build()
    }

    /// What comes of each call is in the order the calls were asked for, whichever finished first.
    #[test]
    fn test_results_are_in_the_order_asked_for() {
        let calls: Vec<ToolCall> = vec![
            call("1", "echo", json!({"text": "slow", "wait": 50})),
            call("2", "echo", json!({"text": "fast"})),
            call("3", "missing", json!({})),
        ];

        let results: Vec<ToolResult> = toolbox()
            .call_all(&calls, &context())
            .into_iter()
            .map(|called| called.result)
            .collect();

        assert_eq!(
            results
                .iter()
                .map(|result| (result.id.as_str(), result.is_error))
                .collect::<Vec<_>>(),
            vec![("1", false), ("2", false), ("3", true)]
        );
        assert_eq!(results[0].content, "slow");
        assert_eq!(results[1].content, "fast");
    }

    /// Input which could not be used is reported to the engine rather than given to the tool.
    #[test]
    fn test_malformed_input_is_reported() {
        let mut malformed: ToolCall = call("1", "echo", json!({}));
        malformed.malformed = Some("The input is not valid JSON.".to_string());

        let results: Vec<ToolResult> = toolbox()
            .call_all(&[malformed], &context())
            .into_iter()
            .map(|called| called.result)
            .collect();

        assert!(results[0].is_error);
        assert_eq!(results[0].content, "The input is not valid JSON.");
    }

    /// Only the first of several calls is said, with how many others there are.
    #[test]
    fn test_activity_of_several_calls() {
        let one: ToolCall = call("1", "echo", json!({"text": "a"}));
        let two: ToolCall = call("2", "echo", json!({"text": "b"}));

        assert_eq!(toolbox().activity(&[]), None);
        assert_eq!(
            toolbox().activity(std::slice::from_ref(&one)),
            Some(r#"Echoing "a""#.to_string())
        );
        assert_eq!(
            toolbox().activity(&[one, two]),
            Some(r#"Echoing "a" and 1 more"#.to_string())
        );
    }
}

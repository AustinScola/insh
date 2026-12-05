//! The inshd server.
use std::backtrace::Backtrace;
use std::fs::{remove_file, set_permissions, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::panic;
use std::panic::PanicHookInfo;
use std::sync::Arc;
use std::thread;
use std::thread::JoinHandle;

use crate::agents::{Agents, AgentsCall, AgentsHandle};
use crate::client::Client;
use crate::client_handler_handle::ClientHandlerHandle;
use crate::client_handler_monitor::ClientHandlerMonitor;
use crate::client_request::ClientRequest;
use crate::conn_handler::ConnHandler;
use crate::contexted_request::ContextedRequest;
use crate::contexted_response::ContextedResponse;
use crate::disconnected_client::DisconnectedClient;
use crate::editor::{Editor, EditorCall, EditorHandle};
use crate::log_forwarder::LogForwarder;
use crate::log_subscription::LogSubscription;
use crate::multiplexer::{Multiplexer, MultiplexerCall, MultiplexerHandle, Output};
use crate::paths::INSHD_PID_FILE;
use crate::request_handler_died::RequestHandlerDied;
use crate::request_handler_manager::RequestHandlerManager;
use crate::response_handler::ResponseHandler;
use crate::scheduler::Scheduler;
use crate::signal_handler::SignalHandler;
use crate::stop::Stop;

use common::paths::{INSHD_SOCKET, INSH_FILES_PERMS};
use embedder::Embedder;
use insh_db::Database;

use crossbeam::channel::{self, Receiver, Sender};
use crossbeam::sync::{Parker, Unparker};

/// The inshd server.
pub struct Server {}

impl Server {
    /// Return a new server.
    pub fn new() -> Self {
        Self {}
    }

    /// Run the server.
    // NOTE: We do a lot of extra cloning of channels in here in order to ensure that they do not
    // get dropped.
    #[allow(clippy::redundant_clone)]
    pub fn run(&self, options: RunOptions) -> Result<(), RunError> {
        log::info!("Running...");
        let RunOptions {
            config,
            log_records_rx,
        } = options;
        let num_request_handlers: usize = config.server().request_handlers().num();

        let (died_tx, died_rx): (Sender<RequestHandlerDied>, Receiver<RequestHandlerDied>) =
            channel::unbounded();

        // Set up a panic hook.
        Server::set_panic_hook(died_tx.clone());

        // Start the database before the socket is created so that clients cannot connect until
        // the daemon is able to serve them.
        let database: Database = match Database::start(config.db_conn_pool_size()) {
            Ok(database) => database,
            Err(error) => {
                log::error!("Failed to start the database.");
                return Err(RunError::StartDatabase(error));
            }
        };
        let db_conn_pool = database.conn_pool();
        let db_version: String = database.version().to_string();

        // The model is embedded in the executable, so this only fails if the executable is
        // damaged. It is loaded once and shared, since it is tens of megabytes.
        log::info!("Loading the embedding model...");
        let embedder: Arc<Embedder> = match Embedder::load() {
            Ok(embedder) => Arc::new(embedder),
            Err(error) => {
                log::error!("Failed to load the embedding model.");
                // The database was started above and nothing else stops it, so giving up here
                // would leave the server running with no daemon in front of it.
                database.stop();
                return Err(RunError::LoadEmbedder(error));
            }
        };
        log::info!("Loaded the embedding model.");

        // Create a unix socket for clients to connect to.
        log::debug!("Creating a unix socket {:?}...", *INSHD_SOCKET);
        let listener = match UnixListener::bind(&*INSHD_SOCKET) {
            Ok(listener) => listener,
            Err(error) => {
                log::error!("Failed to create the unix domain socket.");
                database.stop();
                return Err(RunError::CreateSocket(error));
            }
        };
        log::debug!("Created the unix socket.");

        // The socket is created with the permissions of the process, which let the group in.
        if let Err(error) =
            set_permissions(&*INSHD_SOCKET, Permissions::from_mode(INSH_FILES_PERMS))
        {
            log::warn!("Failed to set the permissions of the socket: {}", error);
        }

        // Create and spawn a thread for handling termination signals.
        let main_parker: Parker = Parker::new();
        let main_unparker: Unparker = main_parker.unparker().clone();
        let mut signal_handler = SignalHandler::builder()
            .main_unparker(main_unparker)
            .build();
        let signal_handler_handle: JoinHandle<_> = thread::Builder::new()
            .name("term-singals-handler".to_string())
            .spawn(move || signal_handler.run())
            .unwrap();

        // Crate and spawn a response handler thread.
        let (contexted_responses_tx, contexted_responses_rx): (
            Sender<ContextedResponse>,
            Receiver<ContextedResponse>,
        ) = channel::unbounded();
        let (new_clients_tx, new_clients_rx): (Sender<Client>, Receiver<Client>) =
            channel::unbounded();
        let (client_requests_tx, client_requests_rx): (
            Sender<ClientRequest>,
            Receiver<ClientRequest>,
        ) = channel::unbounded();
        let (disconnected_clients_tx, disconnected_clients_rx): (
            Sender<DisconnectedClient>,
            Receiver<DisconnectedClient>,
        ) = channel::unbounded();
        let mut disconnected_clients_txs: Vec<Sender<DisconnectedClient>> =
            vec![disconnected_clients_tx.clone()];
        let (response_handler_stop_tx, response_handler_stop_rx): (Sender<Stop>, Receiver<Stop>) =
            channel::unbounded();
        let mut response_handler = ResponseHandler::builder()
            .contexted_responses_rx(contexted_responses_rx)
            .new_clients_rx(new_clients_rx)
            .client_requests_rx(client_requests_rx)
            .disconnected_clients_rx(disconnected_clients_rx.clone())
            .stop_rx(response_handler_stop_rx)
            .build();
        let response_handler_handle: JoinHandle<()> = thread::Builder::new()
            .name("response-handler".to_string())
            .spawn(move || response_handler.run())
            .unwrap();

        // Create and spawn a log forwarder thread. The log forwarder sends log records to the
        // clients which have subscribed to them.
        let (log_subscriptions_tx, log_subscriptions_rx): (
            Sender<LogSubscription>,
            Receiver<LogSubscription>,
        ) = channel::unbounded();
        let (log_forwarder_disconnected_clients_tx, log_forwarder_disconnected_clients_rx): (
            Sender<DisconnectedClient>,
            Receiver<DisconnectedClient>,
        ) = channel::unbounded();
        disconnected_clients_txs.push(log_forwarder_disconnected_clients_tx.clone());
        let (log_forwarder_stop_tx, log_forwarder_stop_rx): (Sender<Stop>, Receiver<Stop>) =
            channel::unbounded();
        let mut log_forwarder = LogForwarder::builder()
            .records_rx(log_records_rx)
            .subscriptions_rx(log_subscriptions_rx)
            .disconnected_clients_rx(log_forwarder_disconnected_clients_rx)
            .contexted_responses_tx(contexted_responses_tx.clone())
            .stop_rx(log_forwarder_stop_rx)
            .build();
        let log_forwarder_handle: JoinHandle<()> = thread::Builder::new()
            .name("log-forwarder".to_string())
            .spawn(move || log_forwarder.run())
            .unwrap();

        // Create and spawn a multiplexer thread. The multiplexer owns every session, runs the
        // programs in their panes, and tells the clients showing one about whatever happens to it.
        let (multiplexer_requests_tx, multiplexer_requests_rx): (
            Sender<ContextedRequest>,
            Receiver<ContextedRequest>,
        ) = channel::unbounded();
        let (pane_output_tx, pane_output_rx): (Sender<Output>, Receiver<Output>) =
            channel::unbounded();
        let (multiplexer_disconnected_clients_tx, multiplexer_disconnected_clients_rx): (
            Sender<DisconnectedClient>,
            Receiver<DisconnectedClient>,
        ) = channel::unbounded();
        disconnected_clients_txs.push(multiplexer_disconnected_clients_tx.clone());
        let (multiplexer_stop_tx, multiplexer_stop_rx): (Sender<Stop>, Receiver<Stop>) =
            channel::unbounded();
        let (multiplexer_calls_tx, multiplexer_calls_rx): (
            Sender<MultiplexerCall>,
            Receiver<MultiplexerCall>,
        ) = channel::unbounded();
        let multiplexer_handle_for_tools: MultiplexerHandle = MultiplexerHandle::builder()
            .calls_tx(multiplexer_calls_tx)
            .build();
        let mut multiplexer = Multiplexer::builder()
            .requests_rx(multiplexer_requests_rx)
            .output_rx(pane_output_rx)
            .output_tx(pane_output_tx)
            .disconnected_clients_rx(multiplexer_disconnected_clients_rx)
            .contexted_responses_tx(contexted_responses_tx.clone())
            .calls_rx(multiplexer_calls_rx)
            .stop_rx(multiplexer_stop_rx)
            .buffer_size(config.multiplexing().pane().buffer_size())
            .build();
        let multiplexer_handle: JoinHandle<()> = thread::Builder::new()
            .name("multiplexer".to_string())
            .spawn(move || multiplexer.run())
            .unwrap();

        // Create and spawn an editor thread. The editor owns every file being edited and every
        // cursor in them, and tells the clients moving one about whatever happens to the file.
        let (editor_requests_tx, editor_requests_rx): (
            Sender<ContextedRequest>,
            Receiver<ContextedRequest>,
        ) = channel::unbounded();
        let (editor_disconnected_clients_tx, editor_disconnected_clients_rx): (
            Sender<DisconnectedClient>,
            Receiver<DisconnectedClient>,
        ) = channel::unbounded();
        disconnected_clients_txs.push(editor_disconnected_clients_tx.clone());
        let (editor_calls_tx, editor_calls_rx): (Sender<EditorCall>, Receiver<EditorCall>) =
            channel::unbounded();
        let editor_handle_for_tools: EditorHandle =
            EditorHandle::builder().calls_tx(editor_calls_tx).build();
        let (editor_stop_tx, editor_stop_rx): (Sender<Stop>, Receiver<Stop>) = channel::unbounded();
        let mut editor = Editor::builder()
            .requests_rx(editor_requests_rx)
            .disconnected_clients_rx(editor_disconnected_clients_rx)
            .contexted_responses_tx(contexted_responses_tx.clone())
            .calls_rx(editor_calls_rx)
            .stop_rx(editor_stop_rx)
            .build();
        let editor_handle: JoinHandle<()> = thread::Builder::new()
            .name("editor".to_string())
            .spawn(move || editor.run())
            .unwrap();

        // Create and spawn an agents thread. The agents thread owns every agent, each of which
        // replies in a chat of its own for as long as inshd is running.
        let (agents_calls_tx, agents_calls_rx): (Sender<AgentsCall>, Receiver<AgentsCall>) =
            channel::unbounded();
        let agents_handle: AgentsHandle = AgentsHandle::builder().calls_tx(agents_calls_tx).build();
        let (agents_stop_tx, agents_stop_rx): (Sender<Stop>, Receiver<Stop>) = channel::unbounded();
        let mut agents: Agents = Agents::builder()
            .calls_rx(agents_calls_rx)
            .handle(agents_handle.clone())
            .stop_rx(agents_stop_rx)
            .config(config.clone())
            .editor(editor_handle_for_tools)
            .multiplexer(multiplexer_handle_for_tools)
            .db_conn_pool(db_conn_pool.clone())
            .embedder(embedder.clone())
            .build();
        let agents_thread_handle: JoinHandle<()> = thread::Builder::new()
            .name("agents".to_string())
            .spawn(move || agents.run())
            .unwrap();

        // Create and spawn a request handler manager thread. The request handler manager starts
        // the request handler threads, restarts them if they die, and stops when it is time.
        let mut contexted_requests_rxs: Vec<Receiver<ContextedRequest>> =
            Vec::with_capacity(num_request_handlers);
        let mut contexted_requests_txs: Vec<Sender<ContextedRequest>> =
            Vec::with_capacity(num_request_handlers);
        for _ in 0..num_request_handlers {
            // Create the channels.
            let (contexted_requests_tx, contexted_requests_rx): (
                Sender<ContextedRequest>,
                Receiver<ContextedRequest>,
            ) = channel::unbounded();
            contexted_requests_rxs.push(contexted_requests_rx.clone());
            contexted_requests_txs.push(contexted_requests_tx);
        }
        let (request_handler_manager_stop_tx, request_handler_manager_stop_rx): (
            Sender<Stop>,
            Receiver<Stop>,
        ) = channel::unbounded();
        let mut request_handler_manager = RequestHandlerManager::builder()
            .num_request_handlers(num_request_handlers)
            .died_rx(died_rx)
            .contexted_requests_rxs(contexted_requests_rxs)
            .contexted_responses_tx(contexted_responses_tx.clone())
            .log_subscriptions_tx(log_subscriptions_tx.clone())
            .stop_rx(request_handler_manager_stop_rx)
            .config(config)
            .db_conn_pool(db_conn_pool)
            .db_version(db_version)
            .embedder(embedder)
            .agents(agents_handle)
            .build();
        let request_handler_manager_handle: JoinHandle<()> = thread::Builder::new()
            .name("request-handler-monitor".to_string())
            .spawn(move || request_handler_manager.run())
            .unwrap();

        // Create and spawn a scheduler to schedule the execution of requests with request handlers.
        let (contexted_requests_tx, contexted_requests_rx): (
            Sender<ContextedRequest>,
            Receiver<ContextedRequest>,
        ) = channel::unbounded();
        let (scheduler_stop_tx, scheduler_stop_rx): (Sender<Stop>, Receiver<Stop>) =
            channel::unbounded();
        let mut scheduler: Scheduler = Scheduler::builder()
            .num_request_handlers(num_request_handlers)
            .contexted_requests_txs(contexted_requests_txs.clone())
            .contexted_requests_rx(contexted_requests_rx)
            .multiplexer_requests_tx(multiplexer_requests_tx.clone())
            .editor_requests_tx(editor_requests_tx.clone())
            .stop(scheduler_stop_rx)
            .build();
        let scheduler_handle: JoinHandle<_> = thread::Builder::new()
            .name("scheduler".to_string())
            .spawn(move || scheduler.run())
            .unwrap();

        // Create and spawn a thread to handle the client handlers. Specifically, this enables
        // joining the client handlers on termination.
        let (disconnected_clients_tx, disconnected_clients_rx): (
            Sender<DisconnectedClient>,
            Receiver<DisconnectedClient>,
        ) = channel::unbounded();
        disconnected_clients_txs.push(disconnected_clients_tx.clone());
        let (client_handler_handles_tx, client_handler_handles_rx): (
            Sender<ClientHandlerHandle>,
            Receiver<ClientHandlerHandle>,
        ) = channel::unbounded();
        let (client_handler_monitor_stop_tx, client_handler_monitor_stop_rx): (
            Sender<Stop>,
            Receiver<Stop>,
        ) = channel::unbounded();
        let mut client_handler_monitor: ClientHandlerMonitor = ClientHandlerMonitor::builder()
            .disconnected_clients_rx(disconnected_clients_rx)
            .client_handler_handles_rx(client_handler_handles_rx)
            .stop_rx(client_handler_monitor_stop_rx)
            .build();
        let client_handler_monitor_handle: JoinHandle<_> = thread::Builder::new()
            .name("client-handler-monitor".to_string())
            .spawn(move || client_handler_monitor.run())
            .unwrap();

        // Create and spawn a thread to handle clients connecting to the socket.
        let (conn_handler_stop_rx, mut conn_handler_stop_tx) = os_pipe::pipe().unwrap();
        let mut conn_handler: ConnHandler = ConnHandler::builder()
            .listener(listener)
            .new_clients_tx(new_clients_tx.clone())
            .contexted_requests_tx(contexted_requests_tx.clone())
            .client_requests_tx(client_requests_tx.clone())
            .disconnected_clients_txs(disconnected_clients_txs)
            .client_handler_handles_tx(client_handler_handles_tx.clone())
            .stop_rx(conn_handler_stop_rx)
            .build();
        let conn_handler_handle: JoinHandle<_> = thread::Builder::new()
            .name("conn-handler".to_string())
            .spawn(move || conn_handler.run())
            .unwrap();

        // Wait until signaled to stop.
        main_parker.park();
        log::info!("Stopping...");

        log::info!("Stopping all threads...");

        let _ = conn_handler_stop_tx.write(&[1; 1]).unwrap();
        let _ = conn_handler_handle.join();
        log::info!("Connection handler stopped.");

        client_handler_monitor_stop_tx.send(Stop::new()).unwrap();
        let _ = client_handler_monitor_handle.join();
        log::info!("Client handler monitor stopped.");

        scheduler_stop_tx.send(Stop::new()).unwrap();
        let _ = scheduler_handle.join();
        log::info!("Scheduler stopped.");

        // NOTE: The agents are stopped before the request handlers, since a request handler passing
        // on a reply waits for the agent to finish it, and would otherwise never stop.
        log::info!("Stopping the agents...");
        agents_stop_tx.send(Stop::new()).unwrap();
        let _ = agents_thread_handle.join();
        log::info!("Agents stopped.");

        request_handler_manager_stop_tx.send(Stop::new()).unwrap();
        let _ = request_handler_manager_handle.join();
        log::info!("Request handler manager stopped.");

        log_forwarder_stop_tx.send(Stop::new()).unwrap();
        let _ = log_forwarder_handle.join();

        log::info!("Stopping the multiplexer...");
        multiplexer_stop_tx.send(Stop::new()).unwrap();
        let _ = multiplexer_handle.join();
        log::info!("Multiplexer stopped.");

        editor_stop_tx.send(Stop::new()).unwrap();
        let _ = editor_handle.join();
        log::info!("Editor stopped.");
        log::info!("Log forwarder stopped.");

        let _ = signal_handler_handle.join();
        log::info!("Signal handler stopped.");

        response_handler_stop_tx.send(Stop::new()).unwrap();
        let _ = response_handler_handle.join();
        log::info!("Response handler stopped.");

        log::info!("All threads stopped.");

        // Stop the database.
        database.stop();

        Server::cleanup();
        Ok(())
    }

    /// Set the panic hook.
    fn set_panic_hook(died_tx: Sender<RequestHandlerDied>) {
        panic::set_hook(Box::new(move |panic_info: &PanicHookInfo| {
            let thread_handle = thread::current();
            // NOTE: Only the thread which panicked dies, so a thread which is not ours (one which a
            // dependency spawned) is logged and left at that rather than taking inshd down with it.
            let thread_name: &str = thread_handle.name().unwrap_or("<unnamed>");
            let backtrace: Backtrace = Backtrace::force_capture();

            log::error!(
                "Thread {} panicked: {}\n{}",
                thread_name,
                panic_info,
                backtrace
            );

            if let Some(rest) = thread_name.strip_prefix("request-handler-") {
                if let Ok(number) = rest.parse::<usize>() {
                    let request_handler_died = RequestHandlerDied::builder().number(number).build();
                    died_tx.send(request_handler_died).unwrap();
                }
            }
        }));
    }

    /// Perform cleanup.
    pub fn cleanup() {
        // Try to remove the socket file.
        log::debug!("Removing the socket...");
        match remove_file(&*INSHD_SOCKET) {
            Ok(_) => {
                log::debug!("Removed the socket...");
            }
            Err(error) => {
                log::warn!("Failed to removed the socket: {}", error);
            }
        }

        // Try to remove the pid file.
        log::debug!("Removing the pid file...");
        match remove_file(&*INSHD_PID_FILE) {
            Ok(_) => {
                log::debug!("Removed the pid file.");
            }
            Err(error) => {
                log::warn!("Failed to removed the pid file: {}", error);
            }
        }
    }
}

mod run_options {
    //! Options for running inshd.

    use crate::config::Config;

    use insh_api::LogRecord;

    use crossbeam::channel::Receiver;
    use typed_builder::TypedBuilder;

    /// Options for running inshd.
    #[derive(TypedBuilder)]
    pub struct RunOptions {
        /// The configuration for inshd.
        pub config: Config,
        /// A receiver of the log records which have been emitted.
        pub log_records_rx: Receiver<LogRecord>,
    }
}
pub use run_options::RunOptions;

mod run_error {
    //! An error running inshd.

    use std::fmt::{Display, Error as FmtError, Formatter};
    use std::io::Error as IOError;

    use embedder::LoadError as EmbedderLoadError;
    use insh_db::StartError as DatabaseStartError;

    /// An error running inshd.
    pub enum RunError {
        /// An error starting the database.
        StartDatabase(DatabaseStartError),
        /// An error creating the unix socket.
        CreateSocket(IOError),
        /// An error loading the embedding model.
        LoadEmbedder(EmbedderLoadError),
    }

    impl Display for RunError {
        fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
            match self {
                Self::StartDatabase(error) => {
                    write!(formatter, "Failed to start the database: {}.", error)
                }
                Self::CreateSocket(error) => {
                    write!(formatter, "Failed to create the unix socket: {}.", error)
                }
                Self::LoadEmbedder(error) => {
                    write!(formatter, "Failed to load the embedding model: {}.", error)
                }
            }
        }
    }
}
pub use run_error::RunError;

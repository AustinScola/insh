//! Handles requests from clients.
use std::sync::Arc;
use std::time::Instant;

use crate::agents::AgentsHandle;
use crate::config::Config;
use crate::contexted_request::ContextedRequest;
use crate::contexted_response::ContextedResponse;
use crate::log_subscription::LogSubscription;
use crate::request_handlers::{
    AiStatus, Chat, CreateFile, DatabaseInfo, DeleteChat, FindFiles, GetChat, GetFileContents,
    GetFiles, ListChats, RenameChat, ReplacePhrase, RunCommand, SearchChats, SearchPhrase,
    StreamLogs, SuggestCommand, SuggestDir, SuggestFile, SuggestFindPattern, SuggestSearchPhrase,
    VisitDir,
};
use crate::stop::Stop;

use embedder::Embedder;
use human_friendly::Elapsed;
use insh_api::{Request, RequestParams, Response, ResponseParamsAndLast};
use insh_db::DbConnPool;

use crossbeam::channel::{select, Receiver, Sender};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// Handles requests from clients.
#[derive(TypedBuilder)]
pub struct RequestHandler {
    /// The request handler number.
    #[allow(dead_code)]
    number: usize,
    /// A receiver for requests.
    contexted_requests_rx: Receiver<ContextedRequest>,
    /// A sender for responses.
    contexted_responses_tx: Sender<ContextedResponse>,
    /// A sender of log streaming subscriptions.
    log_subscriptions_tx: Sender<LogSubscription>,
    /// A receiver for a stop sentinel.
    stop_rx: Receiver<Stop>,
    /// The configuration for inshd.
    config: Config,
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// The version of the database.
    db_version: String,
    /// Turns text into vectors.
    embedder: Arc<Embedder>,
    /// Something to ask the agents with.
    agents: AgentsHandle,
}

impl RequestHandler {
    /// Run the request handler.
    pub fn run(&mut self) {
        log::info!("Request handler running.");

        loop {
            select! {
                recv(self.stop_rx) -> _stop => {
                    break;
                }
                recv(self.contexted_requests_rx) -> contexted_request => {
                    let contexted_request: ContextedRequest = contexted_request.unwrap();
                    let client_uuid: Uuid = *contexted_request.client_uuid();
                    let request: &Request = contexted_request.request();
                    let started: Instant = Instant::now();
                    let kind: &'static str = request.params().into();
                    log::info!("Handling {} request {}...", kind, request.uuid());

                    let response_params_and_last_iter: Box<dyn Iterator<Item = ResponseParamsAndLast>> = match request.params() {
                        RequestParams::GetFiles(params) => Box::new(GetFiles::new(params)),
                        RequestParams::VisitDir(params) => {
                            Box::new(VisitDir::builder()
                                .dir(params.dir().to_path_buf())
                                .config(self.config.clone())
                                .db_conn_pool(self.db_conn_pool.clone())
                                .build())
                        }
                        RequestParams::SuggestDir(params) => {
                            Box::new(SuggestDir::builder()
                                .partial(params.partial())
                                .db_conn_pool(self.db_conn_pool.clone())
                                .build())
                        }
                        RequestParams::SuggestFile(params) => {
                            Box::new(SuggestFile::builder()
                                .dir(params.dir().to_path_buf())
                                .partial(params.partial())
                                .build())
                        }
                        RequestParams::SuggestCommand(params) => {
                            Box::new(SuggestCommand::builder()
                                .partial(params.partial())
                                .db_conn_pool(self.db_conn_pool.clone())
                                .build())
                        }
                        RequestParams::RunCommand(params) => {
                            Box::new(RunCommand::builder()
                                .command(params.command())
                                .config(self.config.clone())
                                .db_conn_pool(self.db_conn_pool.clone())
                                .build())
                        }
                        RequestParams::GetFileContents(params) => Box::new(GetFileContents::new(params)),
                        RequestParams::FindFiles(params) => {
                            Box::new(FindFiles::run(params, self.config.clone(), &self.db_conn_pool))
                        }
                        RequestParams::SuggestFindPattern(params) => {
                            Box::new(SuggestFindPattern::new(params, self.db_conn_pool.clone()))
                        }
                        RequestParams::CreateFile(params) => Box::new(CreateFile::new(params)),
                        RequestParams::ReplacePhrase(params) => {
                            Box::new(ReplacePhrase::new(params))
                        }
                        RequestParams::SearchPhrase(params) => {
                            Box::new(SearchPhrase::run(params, self.config.clone(), &self.db_conn_pool))
                        }
                        RequestParams::SuggestSearchPhrase(params) => {
                            Box::new(SuggestSearchPhrase::new(params, self.db_conn_pool.clone()))
                        }
                        RequestParams::StreamLogs(params) => {
                            Box::new(StreamLogs::run(params, client_uuid, *request.uuid(), &self.log_subscriptions_tx))
                        }
                        RequestParams::DatabaseInfo(_params) => {
                            Box::new(DatabaseInfo::builder().version(self.db_version.clone()).build())
                        }
                        RequestParams::AiStatus(_params) => {
                            Box::new(AiStatus::builder().configured(self.config.ai().configured()).build())
                        }
                        RequestParams::Chat(params) => {
                            Box::new(Chat::run(params, self.config.clone(), &self.db_conn_pool, self.agents.clone()))
                        }
                        RequestParams::ListChats(params) => {
                            Box::new(ListChats::new(params, self.db_conn_pool.clone()))
                        }
                        RequestParams::SearchChats(params) => {
                            Box::new(SearchChats::new(params, self.db_conn_pool.clone(), self.embedder.clone(), self.config.ai().search().threshold()))
                        }
                        RequestParams::GetChat(params) => {
                            Box::new(GetChat::new(params, self.db_conn_pool.clone()))
                        }
                        RequestParams::DeleteChat(params) => {
                            Box::new(DeleteChat::new(params, self.db_conn_pool.clone()))
                        }
                        RequestParams::RenameChat(params) => {
                            Box::new(RenameChat::new(params, self.db_conn_pool.clone()))
                        }
                        // NOTE: Everything about panes, windows and sessions is routed to the
                        // multiplexer by the scheduler and never reaches a request handler, so
                        // getting here means one was added without the scheduler being told about
                        // it. Saying so is what keeps that from going unnoticed.
                        params => {
                            log::error!("No request handler knows what to do with {:?}.", params);
                            Box::new(std::iter::empty())
                        }
                    };

                    // Whether the responses for the request are dispatched or not.
                    let dispatches: bool = matches!(request.params(), RequestParams::StreamLogs(_));

                    let mut sent_last: bool = false;
                    let mut send_error: bool = false;
                    for response_params_and_last in response_params_and_last_iter {
                        let response = Response::builder()
                            .uuid(*request.uuid())
                            .last(response_params_and_last.last)
                            .params(response_params_and_last.response_params)
                            .build();
                        let response = ContextedResponse::builder().response(response).build();

                        if response_params_and_last.last {
                            if sent_last {
                                log::error!("Multiple last responses.");
                                break;
                            }
                            sent_last = true;
                        }

                        if let Err(error) = self.contexted_responses_tx.send(response) {
                            log::error!("Error sending response: {}", error);
                            send_error = true;
                            break;
                        }
                    }
                    if !dispatches && !sent_last && !send_error {
                        log::warn!("Never received last response.");
                    }

                    log::info!(
                        "Handled {} request {} ({}).",
                        kind,
                        request.uuid(),
                        Elapsed(started.elapsed())
                    );
                }
            }
        }

        log::info!("Request handler stopping...");
    }
}

/// Context for a request.
#[derive(TypedBuilder)]
pub struct Context {}

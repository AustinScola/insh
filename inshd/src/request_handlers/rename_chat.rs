//! Handles requests to rename a chat.
use insh_api::{
    RenameChatRequestParams, RenameChatResponseParams, ResponseParams, ResponseParamsAndLast,
};
use insh_db::{chats, DbConnPool};

/// Handles a request to rename a chat.
pub struct RenameChat {
    /// Which chat to rename.
    chat_id: i64,
    /// What to call it.
    title: String,
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// If renaming the chat is done.
    done: bool,
}

impl RenameChat {
    /// Return a new handler for renaming a chat.
    pub fn new(params: &RenameChatRequestParams, db_conn_pool: DbConnPool) -> Self {
        Self {
            chat_id: params.chat_id(),
            title: params.title().to_string(),
            db_conn_pool,
            done: false,
        }
    }
}

impl Iterator for RenameChat {
    type Item = ResponseParamsAndLast;

    fn next(&mut self) -> Option<ResponseParamsAndLast> {
        if self.done {
            return None;
        }
        self.done = true;

        let renamed: bool = match chats::rename(&self.db_conn_pool, self.chat_id, &self.title) {
            Ok(()) => true,
            Err(error) => {
                log::error!("Failed to rename a chat: {}", error);
                false
            }
        };

        return Some(
            ResponseParamsAndLast::builder()
                .response_params(ResponseParams::RenameChat(
                    RenameChatResponseParams::builder()
                        .chat_id(self.chat_id)
                        .title(self.title.clone())
                        .renamed(renamed)
                        .build(),
                ))
                .last(true)
                .build(),
        );
    }
}

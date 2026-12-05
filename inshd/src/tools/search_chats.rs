//! Searches the past chats.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use embedder::{Embedder, MODEL_ID};
use insh_db::chats::{self, Chat, Hit};
use insh_db::DbConnPool;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "search-chats";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Search the past conversations with the user, by the words used and \
     by what was meant. Returns the id, title and the date each conversation was last used, \
     the most recent first, along with the passages which matched by meaning. Read one with \
     read-chat.";

/// The most chats found each way.
const LIMIT: i64 = 20;

/// The most characters of a passage kept.
const PASSAGE_LENGTH: usize = 300;

/// Searches the past chats.
#[derive(TypedBuilder)]
pub struct SearchChats {
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// Turns text into vectors.
    embedder: Arc<Embedder>,
    /// How far apart the vectors of two texts can be before they stop being a match.
    max_distance: f64,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// What to search for.
    query: String,
}

impl ToolInput for Input {}

impl Tool for SearchChats {
    fn deferred(&self) -> bool {
        true
    }

    fn reads_only(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::builder()
            .name(NAME)
            .description(DESCRIPTION)
            .input_schema(json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "What to search for.",
                    },
                },
                "required": ["query"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("query").and_then(Value::as_str) {
            Some(query) => format!("Searching past chats for \u{201c}{}\u{201d}", query),
            None => "Searching past chats".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        let by_keyword: Vec<Chat> = chats::search_keyword(&self.db_conn_pool, &input.query, LIMIT)
            .map_err(|error| format!("Failed to search the chats: {}", error))?;
        let embedding: Vec<f32> = self.embedder.embed_one(&input.query);
        let by_meaning: Vec<Hit> = chats::search_semantic(
            &self.db_conn_pool,
            &embedding,
            MODEL_ID,
            self.max_distance,
            LIMIT,
        )
        .map_err(|error| format!("Failed to search the chats by meaning: {}", error))?;

        // NOTE: The chat the agent is in is left out, since it is not a past one.
        let mut found: BTreeMap<i64, (Chat, Vec<String>)> = BTreeMap::new();
        for chat in by_keyword {
            found.entry(chat.id).or_insert((chat, Vec::new()));
        }
        for hit in by_meaning {
            let passage: String = hit.content.chars().take(PASSAGE_LENGTH).collect();
            found
                .entry(hit.chat.id)
                .or_insert((hit.chat, Vec::new()))
                .1
                .push(passage);
        }
        found.remove(&context.chat_id());

        if found.is_empty() {
            return Ok("Nothing was found.".to_string());
        }

        let mut found: Vec<(Chat, Vec<String>)> = found.into_values().collect();
        found.sort_by_key(|(chat, _)| Reverse(chat.updated));
        return Ok(found
            .iter()
            .map(|(chat, passages)| {
                let mut said: String = format!(
                    "Chat {}: \u{201c}{}\u{201d}, last used {}.",
                    chat.id,
                    chat.title,
                    chat.updated.format("%A, %B %-d, %Y")
                );
                for passage in passages {
                    said.push_str(&format!("\n    \u{2026}{}\u{2026}", passage));
                }
                said
            })
            .collect::<Vec<String>>()
            .join("\n"));
    }
}

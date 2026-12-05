//! What has been said in a chat, the way the inference engine was told it.

use ai_client::{Message, Role, ServerToolUse, Thought, ToolCall, ToolResult};
use insh_db::chats;
use insh_db::turns::{self, Round, Turn};
use insh_db::DbConnPool;

use typed_builder::TypedBuilder;

/// What is said to the engine in place of what came of a tool which never finished.
///
/// NOTE: An engine refuses a conversation in which a tool was asked for and nothing came of it,
/// which is how a reply which was stopped part of the way through is left.
const UNFINISHED: &str = "The tool was stopped before it finished.";

/// What has been said in a chat, the way the inference engine was told it.
#[derive(TypedBuilder)]
pub struct ChatHistory {
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
}

impl ChatHistory {
    /// Return the messages of the chat, with every request each reply took, the tools used in it
    /// included.
    ///
    /// NOTE: A reply which was made before its requests were recorded is only its text.
    pub fn messages(&self, chat_id: i64) -> Result<Vec<Message>, String> {
        let said = chats::messages(&self.db_conn_pool, chat_id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?;
        let turns: Vec<Turn> = turns::of_chat(&self.db_conn_pool, chat_id)
            .map_err(|error| format!("Failed to read the replies of the chat: {}", error))?;

        let mut messages: Vec<Message> = Vec::new();
        let mut replied: bool = false;
        for message in said {
            match message.role.as_str() {
                "assistant" if replied => replied = false,
                "assistant" => messages.push(
                    Message::builder()
                        .role(Role::Assistant)
                        .content(message.content)
                        .build(),
                ),
                _ => {
                    messages.push(
                        Message::builder()
                            .role(Role::User)
                            .content(message.content)
                            .build(),
                    );
                    let turn: Option<&Turn> = turns
                        .iter()
                        .find(|turn| turn.said_id == message.id && !turn.rounds.is_empty());
                    replied = turn.is_some();
                    if let Some(turn) = turn {
                        for round in &turn.rounds {
                            messages.extend(Self::round(round));
                        }
                    }
                }
            }
        }

        return Ok(messages);
    }

    /// Return the messages of a round: what the engine said, and what came of the tools it asked
    /// for, when it asked for any.
    fn round(round: &Round) -> Vec<Message> {
        let reply: Message = Message::builder()
            .role(Role::Assistant)
            .content(round.content.clone())
            .thoughts(
                round
                    .thoughts
                    .iter()
                    .map(|thought| match thought {
                        turns::Thought::Thinking { text, signature } => Thought::Thinking {
                            text: text.clone(),
                            signature: signature.clone(),
                        },
                        turns::Thought::Redacted { data } => {
                            Thought::Redacted { data: data.clone() }
                        }
                    })
                    .collect(),
            )
            .server_tool_uses(
                round
                    .server_tool_uses
                    .iter()
                    .map(|used| {
                        ServerToolUse::builder()
                            .id(used.call_id.clone())
                            .name(used.name.clone())
                            .input(used.input.clone())
                            .result(used.result.clone())
                            .build()
                    })
                    .collect(),
            )
            .tool_calls(
                round
                    .tool_calls
                    .iter()
                    .map(|call| {
                        ToolCall::builder()
                            .id(call.call_id.clone())
                            .name(call.name.clone())
                            .input(call.input.clone())
                            .malformed(call.malformed.clone())
                            .build()
                    })
                    .collect(),
            )
            .build();

        if round.tool_calls.is_empty() {
            return vec![reply];
        }

        let results: Vec<ToolResult> = round
            .tool_calls
            .iter()
            .map(|call| match &call.result {
                Some(result) => ToolResult::builder()
                    .id(call.call_id.clone())
                    .content(result.content.clone())
                    .is_error(result.is_error)
                    .build(),
                None => ToolResult::builder()
                    .id(call.call_id.clone())
                    .content(UNFINISHED)
                    .is_error(true)
                    .build(),
            })
            .collect();

        return vec![
            reply,
            Message::builder()
                .role(Role::User)
                .tool_results(results)
                .build(),
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use insh_db::turns::{ToolCall as StoredToolCall, ToolResult as StoredToolResult};

    use serde_json::json;

    /// A round which used a tool is what the engine said and then what came of it, and a tool which
    /// never finished is said to have failed.
    #[test]
    fn test_a_round_with_tools() {
        let round: Round = Round::builder()
            .content("Looking.")
            .duration_ms(10)
            .tool_calls(vec![
                StoredToolCall::builder()
                    .call_id("1")
                    .name("read-file")
                    .input(json!({"path": "a"}))
                    .result(Some(
                        StoredToolResult::builder()
                            .call_id("1")
                            .content("text")
                            .is_error(false)
                            .duration_ms(3)
                            .build(),
                    ))
                    .build(),
                StoredToolCall::builder()
                    .call_id("2")
                    .name("run-bash")
                    .input(json!({"command": "sleep 9"}))
                    .build(),
            ])
            .build();

        let messages: Vec<Message> = ChatHistory::round(&round);

        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content, "Looking.");
        assert_eq!(messages[0].tool_calls.len(), 2);
        assert_eq!(messages[1].tool_results[0].content, "text");
        assert!(messages[1].tool_results[1].is_error);
        assert_eq!(messages[1].tool_results[1].content, UNFINISHED);
    }
}

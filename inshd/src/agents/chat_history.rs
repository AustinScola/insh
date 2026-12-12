//! What has been said in a chat, the way the inference engine was told it.

use ai_client::{Block, Message, Role, ServerToolUse, ToolCall, ToolResult};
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
                        .blocks(vec![Block::Text(message.content)])
                        .build(),
                ),
                _ => {
                    messages.push(
                        Message::builder()
                            .role(Role::User)
                            .blocks(vec![Block::Text(message.content)])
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

    /// Return the messages of a round: what the engine said, in the blocks it said it in, and what
    /// came of the tools it asked for, when it asked for any.
    fn round(round: &Round) -> Vec<Message> {
        let mut blocks: Vec<Block> = Vec::with_capacity(round.blocks.len());
        let mut results: Vec<Block> = Vec::new();

        for block in &round.blocks {
            match block {
                turns::Block::Text(text) => blocks.push(Block::Text(text.clone())),
                turns::Block::Thinking { text, signature } => blocks.push(Block::Thinking {
                    text: text.clone(),
                    signature: signature.clone(),
                }),
                turns::Block::Redacted { data } => {
                    blocks.push(Block::Redacted { data: data.clone() })
                }
                turns::Block::ToolUse(call) => {
                    blocks.push(Block::ToolUse(
                        ToolCall::builder()
                            .id(call.call_id.clone())
                            .name(call.name.clone())
                            .input(call.input.clone())
                            .malformed(call.malformed.clone())
                            .build(),
                    ));
                    let result: ToolResult = match &call.result {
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
                    };
                    results.push(Block::ToolResult(result));
                }
                turns::Block::ServerToolUse(used) => blocks.push(Block::ServerToolUse(
                    ServerToolUse::builder()
                        .id(used.call_id.clone())
                        .name(used.name.clone())
                        .input(used.input.clone())
                        .result(used.result.clone())
                        .build(),
                )),
            }
        }

        let reply: Message = Message::builder()
            .role(Role::Assistant)
            .blocks(blocks)
            .build();

        if results.is_empty() {
            return vec![reply];
        }

        return vec![
            reply,
            Message::builder().role(Role::User).blocks(results).build(),
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use insh_db::turns::{ToolCall as StoredToolCall, ToolResult as StoredToolResult};

    use serde_json::json;

    /// A round which used a tool is what the engine said and then what came of it, in the blocks
    /// the engine said it in, and a tool which never finished is said to have failed.
    #[test]
    fn test_a_round_with_tools() {
        let round: Round = Round::builder()
            .duration_ms(10)
            .blocks(vec![
                turns::Block::Text("Looking.".to_string()),
                turns::Block::ToolUse(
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
                ),
                turns::Block::ToolUse(
                    StoredToolCall::builder()
                        .call_id("2")
                        .name("run-bash")
                        .input(json!({"command": "sleep 9"}))
                        .build(),
                ),
            ])
            .build();

        let messages: Vec<Message> = ChatHistory::round(&round);

        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].blocks[0], Block::Text("Looking.".to_string()));
        assert_eq!(messages[0].tool_calls().len(), 2);
        assert_eq!(
            messages[1].blocks,
            vec![
                Block::ToolResult(
                    ToolResult::builder()
                        .id("1")
                        .content("text")
                        .is_error(false)
                        .build()
                ),
                Block::ToolResult(
                    ToolResult::builder()
                        .id("2")
                        .content(UNFINISHED)
                        .is_error(true)
                        .build()
                ),
            ]
        );
    }
}

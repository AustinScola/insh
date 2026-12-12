//! Reads a chat.

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use insh_db::chats::{self, Chat, Message};
use insh_db::turns::{self, Block, Turn};
use insh_db::DbConnPool;

use chrono::{Local, TimeZone};

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "read-chat";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Read a past conversation with the user, or the conversation of a \
     subagent, by its id. Each message has the time it was sent, and each reply is preceded by \
     the steps it took: each request to the inference engine and each tool it used, with how \
     long each took.";

/// Reads a chat.
#[derive(TypedBuilder)]
pub struct ReadChat {
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The chat.
    id: i64,
}

impl ToolInput for Input {}

impl Tool for ReadChat {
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
                    "id": {
                        "type": "integer",
                        "description": "The id of the conversation.",
                    },
                },
                "required": ["id"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("id").and_then(Value::as_i64) {
            Some(id) => format!("Reading chat {}", id),
            None => "Reading a chat".to_string(),
        }
    }

    fn call(&self, input: &Value, _context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        let chat: Chat = chats::get(&self.db_conn_pool, input.id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?
            .ok_or_else(|| format!("There is no chat {}.", input.id))?;
        let messages: Vec<Message> = chats::messages(&self.db_conn_pool, input.id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?;
        let turns: Vec<Turn> = turns::of_chat(&self.db_conn_pool, input.id)
            .map_err(|error| format!("Failed to read the chat: {}", error))?;

        let mut said: Vec<String> = vec![format!(
            "\u{201c}{}\u{201d}, started in {}, last used {}.",
            chat.title,
            chat.dir,
            chat.updated.with_timezone(&Local).format("%A, %B %-d, %Y")
        )];
        said.extend(transcript(&messages, &turns, &Local));
        return Ok(said.join("\n\n"));
    }
}

/// Return the parts of a chat in order, each message with the time it was sent in a zone, and the
/// steps of each reply after what it replied to.
fn transcript<Z: TimeZone>(messages: &[Message], turns: &[Turn], zone: &Z) -> Vec<String>
where
    Z::Offset: std::fmt::Display,
{
    let mut parts: Vec<String> = Vec::new();
    for message in messages {
        parts.push(format!(
            "[{}] {}: {}",
            message.created.with_timezone(zone).format("%H:%M:%S"),
            message.role,
            message.content
        ));

        let steps: Vec<String> = turns
            .iter()
            .filter(|turn| turn.said_id == message.id)
            .flat_map(|turn| turn.rounds.iter())
            .flat_map(|round| {
                let mut steps: Vec<String> =
                    vec![format!("  inference {}", duration(round.duration_ms))];
                for block in &round.blocks {
                    match block {
                        Block::ToolUse(call) => steps.push(match &call.result {
                            Some(result) => {
                                format!("  {} {}", call.name, duration(result.duration_ms))
                            }
                            None => format!("  {} (unfinished)", call.name),
                        }),
                        Block::ServerToolUse(used) => steps.push(format!("  {}", used.name)),
                        _ => {}
                    }
                }
                steps
            })
            .collect();
        if !steps.is_empty() {
            parts.push(steps.join("\n"));
        }
    }
    return parts;
}

/// Return how long something took, in milliseconds under a second and in seconds otherwise.
fn duration(ms: i64) -> String {
    if ms < 1000 {
        return format!("{}ms", ms);
    }
    return format!("{:.1}s", ms as f64 / 1000.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    use chrono::Utc;
    use insh_db::turns::{Round, ToolCall, ToolResult};
    use serde_json::json;

    fn message(id: i64, role: &str, content: &str, second: u32) -> Message {
        return Message {
            id,
            role: role.to_string(),
            content: content.to_string(),
            created: Utc.with_ymd_and_hms(2026, 12, 12, 14, 2, second).unwrap(),
        };
    }

    fn call(name: &str, duration_ms: Option<i64>) -> Block {
        return Block::ToolUse(
            ToolCall::builder()
                .call_id(name)
                .name(name)
                .input(json!({}))
                .result(duration_ms.map(|duration_ms| {
                    ToolResult::builder()
                        .call_id(name)
                        .content("")
                        .is_error(false)
                        .duration_ms(duration_ms)
                        .build()
                }))
                .build(),
        );
    }

    #[test]
    fn transcript_times_messages_and_steps() {
        let messages: Vec<Message> = vec![
            message(1, "user", "hi", 31),
            message(2, "assistant", "hello", 40),
        ];
        let turns: Vec<Turn> = vec![Turn {
            said_id: 1,
            rounds: vec![
                Round::builder()
                    .duration_ms(2310)
                    .blocks(vec![
                        Block::Text("Looking.".to_string()),
                        call("read-file", Some(120)),
                        call("run-bash", None),
                    ])
                    .build(),
                Round::builder().duration_ms(900).build(),
            ],
        }];

        assert_eq!(
            transcript(&messages, &turns, &Utc),
            vec![
                "[14:02:31] user: hi".to_string(),
                "  inference 2.3s\n  read-file 120ms\n  run-bash (unfinished)\n  inference 900ms"
                    .to_string(),
                "[14:02:40] assistant: hello".to_string(),
            ]
        );
    }

    #[test]
    fn transcript_without_turns_has_only_messages() {
        let messages: Vec<Message> = vec![message(1, "user", "hi", 0)];
        assert_eq!(
            transcript(&messages, &[], &Utc),
            vec!["[14:02:00] user: hi".to_string()]
        );
    }
}

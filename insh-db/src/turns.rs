//! Everything which went into and came out of each reply in a chat.

use std::error::Error;

use crate::schema::{
    chat_rounds, chat_server_tool_uses, chat_thoughts, chat_tool_calls, chat_turns,
};
use crate::DbConnPool;

use diesel::dsl::sql;
use diesel::prelude::*;
use diesel::result::Error as DieselError;
use diesel::sql_types::BigInt;
use serde_json::Value;
use typed_builder::TypedBuilder;

/// One reply, along with every request to the inference engine it took.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// What was said which it is the reply to.
    pub said_id: i64,
    /// The requests, the first made first.
    pub rounds: Vec<Round>,
}

/// One request to the inference engine, and what came of it.
#[derive(Debug, Clone, PartialEq, TypedBuilder)]
pub struct Round {
    /// The text the engine wrote.
    #[builder(setter(into))]
    pub content: String,
    /// How many tokens of what was sent were read without the cache.
    #[builder(default)]
    pub input_tokens: Option<i64>,
    /// How many tokens of what was sent were written to the cache.
    #[builder(default)]
    pub cache_write_tokens: Option<i64>,
    /// How many tokens of what was sent were read from the cache.
    #[builder(default)]
    pub cache_read_tokens: Option<i64>,
    /// How many tokens were written.
    #[builder(default)]
    pub tokens: Option<i64>,
    /// How many of them were the engine thinking.
    #[builder(default)]
    pub thinking_tokens: Option<i64>,
    /// How many milliseconds it took.
    pub duration_ms: i64,
    /// What the engine thought before it wrote.
    #[builder(default)]
    pub thoughts: Vec<Thought>,
    /// The tools the engine used itself.
    #[builder(default)]
    pub server_tool_uses: Vec<ServerToolUse>,
    /// The tools the engine asked to use.
    #[builder(default)]
    pub tool_calls: Vec<ToolCall>,
}

/// What the inference engine thought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Thought {
    /// Thinking which can be read.
    Thinking {
        /// What was thought.
        text: String,
        /// What the engine checks the thinking against.
        signature: String,
    },
    /// Thinking which was encrypted.
    Redacted {
        /// The encrypted thinking.
        data: String,
    },
}

/// A tool the inference engine used itself, along with what came of it.
#[derive(Debug, Clone, PartialEq, TypedBuilder)]
pub struct ServerToolUse {
    /// What the engine calls this use of the tool.
    #[builder(setter(into))]
    pub call_id: String,
    /// The name of the tool.
    #[builder(setter(into))]
    pub name: String,
    /// What the tool was given.
    pub input: Value,
    /// The block which came of it, exactly as the engine sent it.
    pub result: Value,
}

/// A tool the inference engine asked to use, and what came of it once it has been used.
#[derive(Debug, Clone, PartialEq, TypedBuilder)]
pub struct ToolCall {
    /// What the engine calls this use of the tool.
    #[builder(setter(into))]
    pub call_id: String,
    /// The name of the tool.
    #[builder(setter(into))]
    pub name: String,
    /// What the tool is given.
    pub input: Value,
    /// Why what the engine gave the tool could not be used, when it could not.
    #[builder(default)]
    pub malformed: Option<String>,
    /// What came of it, once it has been used.
    #[builder(default)]
    pub result: Option<ToolResult>,
}

/// What came of using a tool.
#[derive(Debug, Clone, PartialEq, Eq, TypedBuilder)]
pub struct ToolResult {
    /// What the engine calls the use of the tool which this is what came of.
    #[builder(setter(into))]
    pub call_id: String,
    /// What the tool said.
    #[builder(setter(into))]
    pub content: String,
    /// Whether the tool failed.
    pub is_error: bool,
    /// How many milliseconds it took.
    pub duration_ms: i64,
}

/// How many tokens the rounds of a chat which were made with one model came to, and how long they
/// took.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    /// The model.
    pub model: String,
    /// How many tokens of what was sent were read without the cache.
    pub input_tokens: i64,
    /// How many tokens of what was sent were written to the cache.
    pub cache_write_tokens: i64,
    /// How many tokens of what was sent were read from the cache.
    pub cache_read_tokens: i64,
    /// How many tokens were written.
    pub tokens: i64,
    /// How many of the tokens written were thinking.
    pub thinking_tokens: i64,
    /// How many milliseconds the requests and the tools took.
    pub duration_ms: i64,
}

/// A row of a round: which round it is, the text, how many tokens of what was sent were read
/// without the cache, written to it, and read from it, how many tokens were written, how many of
/// them were thinking, and how long it took.
type RoundRow = (
    i64,
    String,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    i64,
);

/// A row of the size of a round: how many tokens of what was sent were read without the cache,
/// written to it, and read from it, and how many tokens were written.
type ContextRow = (Option<i64>, Option<i64>, Option<i64>, Option<i64>);

/// A row of the usage of the rounds made with a model: the model, how many tokens of what was
/// sent were read without the cache, written to it, and read from it, how many tokens were
/// written, how many of them were thinking, and how long they took.
type UsageRow = (String, i64, i64, i64, i64, i64, i64);

/// A row of a thought: which round it is in, what was thought, what it is checked against, and
/// what was encrypted.
type ThoughtRow = (i64, Option<String>, Option<String>, Option<String>);

/// A row of a tool the engine used itself: which round it is in, what the engine calls it, the
/// name of the tool, what it was given, and what came of it.
type ServerToolUseRow = (i64, String, String, Value, Value);

/// A row of a tool call: which round it is in, what the engine calls it, the name of the tool,
/// what it was given, why that could not be used, what came of it, whether it failed, and how
/// long it took.
type ToolCallRow = (
    i64,
    String,
    String,
    Value,
    Option<String>,
    Option<String>,
    Option<bool>,
    Option<i64>,
);

/// Start a turn of a chat, replying to what was said, and return which turn it is.
pub fn start(
    db_conn_pool: &DbConnPool,
    chat_id: i64,
    said_id: i64,
    model: &str,
    instructions: Option<&str>,
    tools: &Value,
) -> Result<i64, Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    let id: i64 = diesel::insert_into(chat_turns::table)
        .values((
            chat_turns::chat_id.eq(chat_id),
            chat_turns::said_id.eq(said_id),
            chat_turns::model.eq(model),
            chat_turns::instructions.eq(instructions),
            chat_turns::tools.eq(tools),
        ))
        .returning(chat_turns::id)
        .get_result(&mut connection)?;

    return Ok(id);
}

/// Record what went wrong with a turn.
pub fn fail(
    db_conn_pool: &DbConnPool,
    turn_id: i64,
    error: &str,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    diesel::update(chat_turns::table.filter(chat_turns::id.eq(turn_id)))
        .set(chat_turns::error.eq(Some(error)))
        .execute(&mut connection)?;

    return Ok(());
}

/// Record a request of a turn and return which round it is.
///
/// What came of the tools is recorded separately with [`add_results`], once they have been used.
pub fn add_round(
    db_conn_pool: &DbConnPool,
    turn_id: i64,
    round: &Round,
) -> Result<i64, Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    let id: i64 = connection.transaction(|connection| {
        let id: i64 = diesel::insert_into(chat_rounds::table)
            .values((
                chat_rounds::turn_id.eq(turn_id),
                chat_rounds::content.eq(&round.content),
                chat_rounds::input_tokens.eq(round.input_tokens),
                chat_rounds::cache_write_tokens.eq(round.cache_write_tokens),
                chat_rounds::cache_read_tokens.eq(round.cache_read_tokens),
                chat_rounds::tokens.eq(round.tokens),
                chat_rounds::thinking_tokens.eq(round.thinking_tokens),
                chat_rounds::duration_ms.eq(round.duration_ms),
            ))
            .returning(chat_rounds::id)
            .get_result(connection)?;

        for thought in &round.thoughts {
            let (thinking, signature, redacted): (Option<String>, Option<String>, Option<String>) =
                match thought {
                    Thought::Thinking { text, signature } => {
                        (Some(text.clone()), Some(signature.clone()), None)
                    }
                    Thought::Redacted { data } => (None, None, Some(data.clone())),
                };
            diesel::insert_into(chat_thoughts::table)
                .values((
                    chat_thoughts::round_id.eq(id),
                    chat_thoughts::thinking.eq(thinking),
                    chat_thoughts::signature.eq(signature),
                    chat_thoughts::redacted.eq(redacted),
                ))
                .execute(connection)?;
        }

        for used in &round.server_tool_uses {
            diesel::insert_into(chat_server_tool_uses::table)
                .values((
                    chat_server_tool_uses::round_id.eq(id),
                    chat_server_tool_uses::call_id.eq(&used.call_id),
                    chat_server_tool_uses::name.eq(&used.name),
                    chat_server_tool_uses::input.eq(&used.input),
                    chat_server_tool_uses::result.eq(&used.result),
                ))
                .execute(connection)?;
        }

        for call in &round.tool_calls {
            diesel::insert_into(chat_tool_calls::table)
                .values((
                    chat_tool_calls::round_id.eq(id),
                    chat_tool_calls::call_id.eq(&call.call_id),
                    chat_tool_calls::name.eq(&call.name),
                    chat_tool_calls::input.eq(&call.input),
                    chat_tool_calls::malformed.eq(&call.malformed),
                ))
                .execute(connection)?;
        }

        return Ok::<i64, DieselError>(id);
    })?;

    return Ok(id);
}

/// Record what came of the tools asked for in a round.
pub fn add_results(
    db_conn_pool: &DbConnPool,
    round_id: i64,
    results: &[ToolResult],
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    connection.transaction(|connection| {
        for result in results {
            diesel::update(
                chat_tool_calls::table
                    .filter(chat_tool_calls::round_id.eq(round_id))
                    .filter(chat_tool_calls::call_id.eq(&result.call_id)),
            )
            .set((
                chat_tool_calls::result.eq(Some(&result.content)),
                chat_tool_calls::is_error.eq(Some(result.is_error)),
                chat_tool_calls::duration_ms.eq(Some(result.duration_ms)),
            ))
            .execute(connection)?;
        }
        return Ok::<(), DieselError>(());
    })?;

    return Ok(());
}

/// Return the turns of a chat, the first first.
pub fn of_chat(
    db_conn_pool: &DbConnPool,
    chat_id: i64,
) -> Result<Vec<Turn>, Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    let turns: Vec<(i64, i64)> = chat_turns::table
        .select((chat_turns::id, chat_turns::said_id))
        .filter(chat_turns::chat_id.eq(chat_id))
        .order(chat_turns::id.asc())
        .load(&mut connection)?;

    let mut found: Vec<Turn> = Vec::new();
    for (turn_id, said_id) in turns {
        let rounds: Vec<RoundRow> = chat_rounds::table
            .select((
                chat_rounds::id,
                chat_rounds::content,
                chat_rounds::input_tokens,
                chat_rounds::cache_write_tokens,
                chat_rounds::cache_read_tokens,
                chat_rounds::tokens,
                chat_rounds::thinking_tokens,
                chat_rounds::duration_ms,
            ))
            .filter(chat_rounds::turn_id.eq(turn_id))
            .order(chat_rounds::id.asc())
            .load(&mut connection)?;
        let ids: Vec<i64> = rounds.iter().map(|round| round.0).collect();

        let thoughts: Vec<ThoughtRow> = chat_thoughts::table
            .select((
                chat_thoughts::round_id,
                chat_thoughts::thinking,
                chat_thoughts::signature,
                chat_thoughts::redacted,
            ))
            .filter(chat_thoughts::round_id.eq_any(&ids))
            .order(chat_thoughts::id.asc())
            .load(&mut connection)?;
        let server_tool_uses: Vec<ServerToolUseRow> = chat_server_tool_uses::table
            .select((
                chat_server_tool_uses::round_id,
                chat_server_tool_uses::call_id,
                chat_server_tool_uses::name,
                chat_server_tool_uses::input,
                chat_server_tool_uses::result,
            ))
            .filter(chat_server_tool_uses::round_id.eq_any(&ids))
            .order(chat_server_tool_uses::id.asc())
            .load(&mut connection)?;
        let calls: Vec<ToolCallRow> = chat_tool_calls::table
            .select((
                chat_tool_calls::round_id,
                chat_tool_calls::call_id,
                chat_tool_calls::name,
                chat_tool_calls::input,
                chat_tool_calls::malformed,
                chat_tool_calls::result,
                chat_tool_calls::is_error,
                chat_tool_calls::duration_ms,
            ))
            .filter(chat_tool_calls::round_id.eq_any(&ids))
            .order(chat_tool_calls::id.asc())
            .load(&mut connection)?;

        let rounds: Vec<Round> = rounds
            .into_iter()
            .map(
                |(
                    id,
                    content,
                    input_tokens,
                    cache_write_tokens,
                    cache_read_tokens,
                    tokens,
                    thinking_tokens,
                    duration_ms,
                )| {
                    let thoughts: Vec<Thought> = thoughts
                        .iter()
                        .filter(|thought| thought.0 == id)
                        .map(|(_, thinking, signature, redacted)| match redacted {
                            Some(data) => Thought::Redacted { data: data.clone() },
                            None => Thought::Thinking {
                                text: thinking.clone().unwrap_or_default(),
                                signature: signature.clone().unwrap_or_default(),
                            },
                        })
                        .collect();
                    let server_tool_uses: Vec<ServerToolUse> = server_tool_uses
                        .iter()
                        .filter(|used| used.0 == id)
                        .map(|(_, call_id, name, input, result)| {
                            ServerToolUse::builder()
                                .call_id(call_id.clone())
                                .name(name.clone())
                                .input(input.clone())
                                .result(result.clone())
                                .build()
                        })
                        .collect();
                    let tool_calls: Vec<ToolCall> = calls
                        .iter()
                        .filter(|call| call.0 == id)
                        .map(
                            |(
                                _,
                                call_id,
                                name,
                                input,
                                malformed,
                                result,
                                is_error,
                                duration_ms,
                            )| {
                                ToolCall::builder()
                                    .call_id(call_id.clone())
                                    .name(name.clone())
                                    .input(input.clone())
                                    .malformed(malformed.clone())
                                    .result(result.as_ref().map(|content| {
                                        ToolResult::builder()
                                            .call_id(call_id.clone())
                                            .content(content.clone())
                                            .is_error(is_error.unwrap_or(false))
                                            .duration_ms(duration_ms.unwrap_or(0))
                                            .build()
                                    }))
                                    .build()
                            },
                        )
                        .collect();
                    Round::builder()
                        .content(content)
                        .input_tokens(input_tokens)
                        .cache_write_tokens(cache_write_tokens)
                        .cache_read_tokens(cache_read_tokens)
                        .tokens(tokens)
                        .thinking_tokens(thinking_tokens)
                        .duration_ms(duration_ms)
                        .thoughts(thoughts)
                        .server_tool_uses(server_tool_uses)
                        .tool_calls(tool_calls)
                        .build()
                },
            )
            .collect();

        found.push(Turn { said_id, rounds });
    }

    return Ok(found);
}

/// Return how many tokens the rounds of a chat came to and how long they took, one for each model
/// they were made with, the first used first.
///
/// How long is the requests along with the tools they asked for, which is all the time the chat
/// spent replying.
pub fn usage(
    db_conn_pool: &DbConnPool,
    chat_id: i64,
) -> Result<Vec<Usage>, Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    // NOTE: Postgres sums a BIGINT to a NUMERIC, which is cast back so that no decimal type is
    // needed to read it.
    let total = |column: &str| sql::<BigInt>(&format!("COALESCE(SUM({}), 0)::BIGINT", column));
    let rounds: Vec<UsageRow> = chat_rounds::table
        .inner_join(chat_turns::table)
        .filter(chat_turns::chat_id.eq(chat_id))
        .group_by(chat_turns::model)
        .select((
            chat_turns::model,
            total("chat_rounds.input_tokens"),
            total("chat_rounds.cache_write_tokens"),
            total("chat_rounds.cache_read_tokens"),
            total("chat_rounds.tokens"),
            total("chat_rounds.thinking_tokens"),
            total("chat_rounds.duration_ms"),
        ))
        .order(sql::<BigInt>("MIN(chat_rounds.id)"))
        .load(&mut connection)?;
    let calls: Vec<(String, i64)> = chat_tool_calls::table
        .inner_join(chat_rounds::table.inner_join(chat_turns::table))
        .filter(chat_turns::chat_id.eq(chat_id))
        .group_by(chat_turns::model)
        .select((chat_turns::model, total("chat_tool_calls.duration_ms")))
        .load(&mut connection)?;

    let mut found: Vec<Usage> = rounds
        .into_iter()
        .map(
            |(model, input, cache_write, cache_read, tokens, thinking, duration_ms)| Usage {
                model,
                input_tokens: input,
                cache_write_tokens: cache_write,
                cache_read_tokens: cache_read,
                tokens,
                thinking_tokens: thinking,
                duration_ms,
            },
        )
        .collect();
    for (model, duration_ms) in calls {
        Usage::of_model(&mut found, model).duration_ms += duration_ms;
    }

    return Ok(found);
}

impl Usage {
    /// Return the usage of a model, adding it when there is none yet.
    fn of_model(usages: &mut Vec<Usage>, model: String) -> &mut Usage {
        let index: usize = match usages.iter().position(|usage| usage.model == model) {
            Some(index) => index,
            None => {
                usages.push(Usage {
                    model,
                    ..Usage::default()
                });
                usages.len() - 1
            }
        };
        return &mut usages[index];
    }
}

/// Return how many tokens a chat is now, which is what was sent with its last request and what
/// came back from it, once a request has said.
pub fn context(
    db_conn_pool: &DbConnPool,
    chat_id: i64,
) -> Result<Option<i64>, Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    let last: Option<ContextRow> = chat_rounds::table
        .inner_join(chat_turns::table)
        .select((
            chat_rounds::input_tokens,
            chat_rounds::cache_write_tokens,
            chat_rounds::cache_read_tokens,
            chat_rounds::tokens,
        ))
        .filter(chat_turns::chat_id.eq(chat_id))
        .filter(chat_rounds::input_tokens.is_not_null())
        .order(chat_rounds::id.desc())
        .first(&mut connection)
        .optional()?;

    return Ok(last.map(|(input, cache_write, cache_read, output)| {
        input.unwrap_or(0)
            + cache_write.unwrap_or(0)
            + cache_read.unwrap_or(0)
            + output.unwrap_or(0)
    }));
}

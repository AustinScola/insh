//! Runs a query which only reads against the database of inshd.

use std::time::Duration;

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;
use insh_db::query::{self, Rows};
use insh_db::DbConnPool;

use serde::Deserialize;
use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "query-database";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Run a PostgreSQL query which only reads against the database of \
     inshd, such as to look over past conversations: how long replies, requests and tools took, \
     how many tokens were used, and which tools were used how. Anything which would change the \
     database fails. Returns at most 200 rows, as a table with the columns separated by \" | \". \
     The tables of conversations are chats (id, title, dir, created, updated, parent, origin), \
     chat_messages (id, chat_id, role, content, created), chat_turns (id, chat_id, said_id, \
     which is the message replied to, model, error, started), chat_rounds (id, turn_id, the \
     tokens, duration_ms, created), which are the requests to the inference engine, \
     chat_tool_calls (id, round_id, name, input, result, is_error, duration_ms), chat_texts and \
     chat_thoughts. Leave out chat_messages.embedding, which is long. Look up the rest with \
     information_schema.columns.";

/// The most rows returned.
const MAX_ROWS: usize = 200;

/// The most characters of a value kept.
const MAX_VALUE_LENGTH: usize = 1000;

/// How long a query can take before it is given up on.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Runs a query which only reads against the database of inshd.
#[derive(TypedBuilder)]
pub struct QueryDatabase {
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The query.
    sql: String,
}

impl ToolInput for Input {}

impl Tool for QueryDatabase {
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
                    "sql": {
                        "type": "string",
                        "description": "The query, which is one statement.",
                    },
                },
                "required": ["sql"],
            }))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        "Querying the database".to_string()
    }

    fn call(&self, input: &Value, _context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;

        let rows: Rows = query::read(&self.db_conn_pool, &input.sql, MAX_ROWS, TIMEOUT)
            .map_err(|error| format!("Failed to run the query: {}", error))?;
        return Ok(table(&rows));
    }
}

/// Return rows as a table, the names of the columns first, with each value on one line.
fn table(rows: &Rows) -> String {
    if rows.rows.is_empty() {
        return "No rows.".to_string();
    }

    let mut lines: Vec<String> = vec![rows.columns.join(" | ")];
    lines.extend(
        rows.rows
            .iter()
            .map(|row| row.iter().map(cell).collect::<Vec<String>>().join(" | ")),
    );
    lines.push(match rows.more {
        true => format!("The first {} rows; there are more.", rows.rows.len()),
        false => format!("{} rows.", rows.rows.len()),
    });
    return lines.join("\n");
}

/// Return a value as it is shown in a table, on one line and cut short when it is long.
fn cell(value: &Value) -> String {
    let text: String = match value {
        Value::String(string) => string.clone(),
        value => value.to_string(),
    };
    let text: String = text.replace('\n', "\\n");
    if text.chars().count() <= MAX_VALUE_LENGTH {
        return text;
    }
    let kept: String = text.chars().take(MAX_VALUE_LENGTH).collect();
    return format!("{}…", kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_shows_columns_rows_and_count() {
        let rows: Rows = Rows {
            columns: vec!["name".to_string(), "ms".to_string(), "error".to_string()],
            rows: vec![
                vec![json!("run-bash"), json!(4122), Value::Null],
                vec![json!("two\nlines"), json!(1.5), json!(true)],
            ],
            more: false,
        };
        assert_eq!(
            table(&rows),
            "name | ms | error\nrun-bash | 4122 | null\ntwo\\nlines | 1.5 | true\n2 rows."
        );
    }

    #[test]
    fn table_says_when_there_are_more_rows() {
        let rows: Rows = Rows {
            columns: vec!["n".to_string()],
            rows: vec![vec![json!(1)]],
            more: true,
        };
        assert_eq!(table(&rows), "n\n1\nThe first 1 rows; there are more.");
    }

    #[test]
    fn table_without_rows_says_so() {
        assert_eq!(table(&Rows::default()), "No rows.");
    }

    #[test]
    fn cell_cuts_long_values_short() {
        let long: String = "a".repeat(MAX_VALUE_LENGTH + 5);
        assert_eq!(
            cell(&json!(long)),
            format!("{}…", "a".repeat(MAX_VALUE_LENGTH))
        );
    }
}

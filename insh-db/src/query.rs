//! Runs queries which only read against the database.

use std::error::Error;
use std::time::Duration;

use crate::DbConnPool;

use diesel::prelude::*;
use diesel::sql_query;
use diesel::sql_types::Text;
use serde_json::Value;

/// What a query found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rows {
    /// The names of the columns, which are only known once a row is found.
    pub columns: Vec<String>,
    /// The rows, each with a value for every column, in the order of the columns.
    pub rows: Vec<Vec<Value>>,
    /// Whether there were more rows than were kept.
    pub more: bool,
}

/// A row as it comes from the database: the names of its columns and its values, each a JSON
/// array in the order of the columns.
#[derive(QueryableByName)]
struct Row {
    /// The names of the columns.
    #[diesel(sql_type = Text)]
    columns: String,
    /// The values.
    #[diesel(sql_type = Text)]
    values: String,
}

/// Run a query which only reads and return at most some rows of what it found, giving up on it
/// once it takes longer than a timeout.
///
/// The query is run in a transaction which only reads, so anything which would change the
/// database fails.
pub fn read(
    db_conn_pool: &DbConnPool,
    query: &str,
    max_rows: usize,
    timeout: Duration,
) -> Result<Rows, Box<dyn Error + Send + Sync>> {
    let mut connection = db_conn_pool.get()?;

    // NOTE: The query is wrapped so that each row comes back as JSON whatever its columns are.
    // JSON rather than JSONB keeps the columns in order. A query can't be more than one
    // statement, since it is sent as a prepared statement.
    let query: &str = query.trim().trim_end_matches(';').trim_end();
    let wrapped: String = format!(
        "SELECT \
             (SELECT json_agg(e.key) FROM json_each(row_to_json(q)) e)::text AS columns, \
             (SELECT json_agg(e.value) FROM json_each(row_to_json(q)) e)::text AS values \
         FROM ({}\n) q LIMIT {}",
        query,
        max_rows + 1
    );

    let found: Vec<Row> = connection
        .build_transaction()
        .read_only()
        .run(|connection| {
            sql_query(format!(
                "SET LOCAL statement_timeout = {}",
                timeout.as_millis()
            ))
            .execute(connection)?;
            return sql_query(&wrapped).load::<Row>(connection);
        })?;

    let mut rows: Rows = Rows::default();
    for row in found {
        if rows.rows.len() == max_rows {
            rows.more = true;
            break;
        }
        if rows.columns.is_empty() {
            rows.columns =
                serde_json::from_str::<Option<Vec<String>>>(&row.columns)?.unwrap_or_default();
        }
        rows.rows
            .push(serde_json::from_str::<Option<Vec<Value>>>(&row.values)?.unwrap_or_default());
    }
    return Ok(rows);
}

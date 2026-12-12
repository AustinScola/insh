/*!
The database that inshd stores data in.

The database is an embedded PostgreSQL server which the caller starts and stops. The PostgreSQL
binaries are embedded in the executable, so PostgreSQL does not have to be installed separately.
*/
#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![allow(clippy::needless_return)]

pub mod chats;
pub mod command_history;
mod database;
mod db_conn_pool_events;
pub mod dir_history;
pub mod find_history;
mod helpers;
mod psql;
pub mod query;
mod schema;
pub mod search_history;
pub mod turns;

pub use database::{Database, DbConnPool, StartError};
pub use psql::{Psql, RunError as PsqlRunError};

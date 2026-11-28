//! Takes note of each request a reply takes in the database.

use std::cell::Cell;
use std::time::Duration;

use crate::ai_streamer::Record;
use crate::tools::Called;

use ai_client::{Message, Thought};
use insh_db::turns::{self, Round, ToolCall, ToolResult};
use insh_db::DbConnPool;

use typed_builder::TypedBuilder;

/// Takes note of each request a reply takes in the database.
///
/// NOTE: Failing to record only costs being able to look back at the reply, so it is logged rather
/// than getting in the way of the reply.
#[derive(TypedBuilder)]
pub struct TurnRecorder {
    /// The turn.
    turn_id: i64,
    /// A pool of connections to the database.
    db_conn_pool: DbConnPool,
    /// The round recorded last, which what came of the tools goes with.
    #[builder(setter(skip), default)]
    round_id: Cell<Option<i64>>,
}

impl Record for TurnRecorder {
    fn round(&self, reply: &Message, tokens: Option<(usize, usize)>, duration: Duration) {
        let round: Round = Round::builder()
            .content(reply.content.clone())
            .tokens(tokens.map(|(total, _)| total as i64))
            .thinking_tokens(tokens.map(|(_, thought)| thought as i64))
            .duration_ms(duration.as_millis() as i64)
            .thoughts(
                reply
                    .thoughts
                    .iter()
                    .map(|thought| match thought {
                        Thought::Thinking { text, signature } => turns::Thought::Thinking {
                            text: text.clone(),
                            signature: signature.clone(),
                        },
                        Thought::Redacted { data } => {
                            turns::Thought::Redacted { data: data.clone() }
                        }
                    })
                    .collect(),
            )
            .tool_calls(
                reply
                    .tool_calls
                    .iter()
                    .map(|call| {
                        ToolCall::builder()
                            .call_id(call.id.clone())
                            .name(call.name.clone())
                            .input(call.input.clone())
                            .malformed(call.malformed.clone())
                            .build()
                    })
                    .collect(),
            )
            .build();

        match turns::add_round(&self.db_conn_pool, self.turn_id, &round) {
            Ok(id) => self.round_id.set(Some(id)),
            Err(error) => {
                // NOTE: What comes of the tools of a round which was not recorded is not recorded
                // either, rather than going with the round before it.
                self.round_id.set(None);
                log::error!("Failed to record a round of a reply: {}", error);
            }
        }
    }

    fn results(&self, called: &[Called]) {
        let round_id: i64 = match self.round_id.get() {
            Some(round_id) => round_id,
            None => return,
        };
        let results: Vec<ToolResult> = called
            .iter()
            .map(|called| {
                ToolResult::builder()
                    .call_id(called.result.id.clone())
                    .content(called.result.content.clone())
                    .is_error(called.result.is_error)
                    .duration_ms(called.duration.as_millis() as i64)
                    .build()
            })
            .collect();

        if let Err(error) = turns::add_results(&self.db_conn_pool, round_id, &results) {
            log::error!("Failed to record what came of the tools: {}", error);
        }
    }

    fn failed(&self, error: &str) {
        if let Err(failure) = turns::fail(&self.db_conn_pool, self.turn_id, error) {
            log::error!("Failed to record that a reply failed: {}", failure);
        }
    }
}

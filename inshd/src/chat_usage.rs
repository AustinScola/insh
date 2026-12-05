//! Adds up how many tokens a chat has come to.

use std::time::Duration;

use crate::pricing::Pricing;

use ai_client::Usage;
use insh_api::ChatUsage;
use insh_db::turns::{self, Usage as ModelUsage};
use insh_db::DbConnPool;

use typed_builder::TypedBuilder;

/// Adds up how many tokens a chat has come to.
///
/// What the chat came to before is read once, and the reply which is coming is added to it as it
/// goes, so that the whole chat is said without reading it all again for every piece.
#[derive(TypedBuilder, Debug, Clone, Default)]
pub struct ChatTally {
    /// What the chat came to with each model it was replied in.
    #[builder(default)]
    usages: Vec<ModelUsage>,
    /// How many tokens the chat was after its last request, once a request has said.
    #[builder(default)]
    context: Option<usize>,
}

impl ChatTally {
    /// Return what a chat has come to so far.
    pub fn read(db_conn_pool: &DbConnPool, chat_id: i64) -> Result<Self, String> {
        let usages: Vec<ModelUsage> = turns::usage(db_conn_pool, chat_id)
            .map_err(|error| format!("Failed to read the usage of the chat: {}", error))?;
        let context: Option<i64> = turns::context(db_conn_pool, chat_id)
            .map_err(|error| format!("Failed to read the context of the chat: {}", error))?;
        return Ok(Self::builder()
            .usages(usages)
            .context(context.map(|context| context.max(0) as usize))
            .build());
    }

    /// Return what the chat has come to, along with a reply which is coming in a model, is so
    /// many tokens once the engine has said, and has taken so long.
    pub fn with(
        &self,
        model: &str,
        usage: &Usage,
        context: Option<usize>,
        duration: Duration,
    ) -> ChatUsage {
        let mut usages: Vec<ModelUsage> = self.usages.clone();
        usages.push(ModelUsage {
            model: model.to_string(),
            input_tokens: usage.input.unwrap_or(0) as i64,
            cache_write_tokens: usage.cache_write.unwrap_or(0) as i64,
            cache_read_tokens: usage.cache_read.unwrap_or(0) as i64,
            tokens: usage.output.unwrap_or(0) as i64,
            thinking_tokens: usage.thinking.unwrap_or(0) as i64,
            duration_ms: duration.as_millis() as i64,
        });
        return Self::total(&usages, context.or(self.context));
    }

    /// Return what the chat has come to.
    pub fn usage(&self) -> ChatUsage {
        return Self::total(&self.usages, self.context);
    }

    /// Return what usages come to all together, along with how many tokens the chat is.
    ///
    /// The cost is only known when the price of every model which was used is.
    fn total(usages: &[ModelUsage], context: Option<usize>) -> ChatUsage {
        let count = |each: fn(&ModelUsage) -> i64| -> usize {
            usages.iter().map(each).sum::<i64>().max(0) as usize
        };

        let cost: Option<f64> = usages
            .iter()
            .map(|usage| {
                Pricing::of(&usage.model).map(|pricing| {
                    pricing.cost(
                        usage.input_tokens as usize,
                        usage.cache_write_tokens as usize,
                        usage.cache_read_tokens as usize,
                        usage.tokens as usize,
                    )
                })
            })
            .sum();

        return ChatUsage::builder()
            .context_tokens(context.unwrap_or(0))
            .input_tokens(count(|usage| usage.input_tokens))
            .cache_write_tokens(count(|usage| usage.cache_write_tokens))
            .cache_read_tokens(count(|usage| usage.cache_read_tokens))
            .output_tokens(count(|usage| usage.tokens))
            .thinking_tokens(count(|usage| usage.thinking_tokens))
            .cost(cost)
            .duration(Duration::from_millis(
                count(|usage| usage.duration_ms) as u64
            ))
            .build();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_reply_which_is_coming_is_added_to_what_came_before() {
        let tally: ChatTally = ChatTally::builder()
            .usages(vec![ModelUsage {
                model: "claude-opus-5".to_string(),
                input_tokens: 1_000_000,
                duration_ms: 1000,
                ..ModelUsage::default()
            }])
            .build();
        let coming = Usage {
            output: Some(1_000_000),
            ..Usage::default()
        };

        let usage: ChatUsage =
            tally.with("claude-opus-5", &coming, Some(42), Duration::from_secs(2));

        assert_eq!(usage.context_tokens(), 42);
        assert_eq!(usage.input_tokens(), 1_000_000);
        assert_eq!(usage.output_tokens(), 1_000_000);
        assert_eq!(usage.duration(), Duration::from_secs(3));
        assert!((usage.cost().unwrap() - 30.0).abs() < 1e-9);
    }

    #[test]
    fn test_a_model_without_a_price_leaves_the_cost_unknown() {
        let tally: ChatTally = ChatTally::builder()
            .usages(vec![ModelUsage {
                model: "llama3".to_string(),
                input_tokens: 10,
                ..ModelUsage::default()
            }])
            .build();

        assert_eq!(tally.usage().cost(), None);
    }
}

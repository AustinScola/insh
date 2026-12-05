//! Contains the [`UsageSummary`] struct.

use insh_api::ChatUsage;

use typed_builder::TypedBuilder;

/// How big a chat is, what it has cost, and how long it has taken, written out for the footer.
#[derive(TypedBuilder)]
pub struct UsageSummary<'a> {
    /// What the chat has come to.
    usage: &'a ChatUsage,
}

impl UsageSummary<'_> {
    /// Return how many tokens the conversation is now, shortened.
    pub fn tokens(&self) -> String {
        return Self::count(self.usage.context_tokens());
    }

    /// Return what the tokens cost, when it is known.
    pub fn cost(&self) -> Option<String> {
        return self.usage.cost().map(|cost| format!("${:.2}", cost));
    }

    /// Return what goes in the footer: the tokens, the cost when it is known, and the time.
    pub fn footer(&self) -> String {
        return [Some(self.tokens()), self.cost(), Some(self.usage.time())]
            .into_iter()
            .flatten()
            .collect::<Vec<String>>()
            .join("  ");
    }

    /// Return a count of tokens, shortened with `k` for thousands and `M` for millions.
    fn count(count: usize) -> String {
        return match count {
            0..1000 => count.to_string(),
            1000..999_950 => format!("{:.1}k", count as f64 / 1000.0),
            _ => format!("{:.1}M", count as f64 / 1_000_000.0),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::Duration;

    use test_case::test_case;

    #[test_case(0, "0"; "none")]
    #[test_case(999, "999"; "under a thousand")]
    #[test_case(1000, "1.0k"; "a thousand")]
    #[test_case(12345, "12.3k"; "thousands")]
    #[test_case(999_949, "999.9k"; "just under a million")]
    #[test_case(999_950, "1.0M"; "what would round up to a million")]
    #[test_case(9_100_000, "9.1M"; "millions")]
    fn test_count(count: usize, expected: &str) {
        assert_eq!(UsageSummary::count(count), expected);
    }

    #[test]
    fn test_footer() {
        let usage: ChatUsage = ChatUsage::builder()
            .context_tokens(12_345)
            .cost(Some(0.4231))
            .duration(Duration::from_secs(63))
            .build();

        assert_eq!(
            UsageSummary::builder().usage(&usage).build().footer(),
            "12.3k  $0.42  1m 3s"
        );
    }

    #[test]
    fn test_footer_without_a_cost() {
        let usage: ChatUsage = ChatUsage::builder()
            .context_tokens(5)
            .duration(Duration::from_millis(500))
            .build();

        assert_eq!(
            UsageSummary::builder().usage(&usage).build().footer(),
            "5  0.5s"
        );
    }
}

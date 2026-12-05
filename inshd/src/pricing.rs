//! What the models cost.

/// What a model costs, in dollars for each million tokens.
///
/// NOTE: These are Anthropic's list prices. A model which is not here has no cost shown rather
/// than a wrong one, which includes every model which is not Anthropic's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pricing {
    /// What sending a million tokens which are not cached costs.
    input: f64,
    /// What writing a million tokens to the cache costs, for the five minutes it is kept.
    cache_write: f64,
    /// What reading a million tokens from the cache costs.
    cache_read: f64,
    /// What a million tokens written costs.
    output: f64,
}

impl Pricing {
    /// The models and what they cost.
    const MODELS: [(&'static str, Pricing); 12] = [
        (
            "claude-fable-5-1",
            Pricing::of_rates(10.0, 12.5, 0.25, 50.0),
        ),
        (
            "claude-mythos-5-1",
            Pricing::of_rates(10.0, 12.5, 0.25, 50.0),
        ),
        ("claude-fable-5", Pricing::of_rates(10.0, 12.5, 1.0, 50.0)),
        ("claude-opus-5-5", Pricing::of_rates(4.0, 5.0, 0.2, 20.0)),
        ("claude-opus-5", Pricing::of_rates(5.0, 6.25, 0.5, 25.0)),
        ("claude-opus-4-8", Pricing::of_rates(5.0, 6.25, 0.5, 25.0)),
        ("claude-opus-4-7", Pricing::of_rates(5.0, 6.25, 0.5, 25.0)),
        ("claude-sonnet-5-5", Pricing::of_rates(2.0, 2.5, 0.2, 10.0)),
        ("claude-sonnet-5", Pricing::of_rates(2.0, 2.5, 0.2, 10.0)),
        ("claude-sonnet-4-6", Pricing::of_rates(3.0, 3.75, 0.3, 15.0)),
        ("claude-haiku-5-5", Pricing::of_rates(0.1, 0.125, 0.01, 0.5)),
        ("claude-haiku-4-5", Pricing::of_rates(1.0, 1.25, 0.1, 5.0)),
    ];

    /// The number of tokens prices are given for.
    const PER: f64 = 1_000_000.0;

    /// Return a price from what each kind of token costs.
    const fn of_rates(input: f64, cache_write: f64, cache_read: f64, output: f64) -> Self {
        Self {
            input,
            cache_write,
            cache_read,
            output,
        }
    }

    /// Return what a model costs, when it is known.
    pub fn of(model: &str) -> Option<Self> {
        return Self::MODELS
            .iter()
            .find(|(name, _)| *name == model)
            .map(|(_, pricing)| *pricing);
    }

    /// Return how many dollars tokens cost.
    pub fn cost(&self, input: usize, cache_write: usize, cache_read: usize, output: usize) -> f64 {
        return (input as f64 * self.input
            + cache_write as f64 * self.cache_write
            + cache_read as f64 * self.cache_read
            + output as f64 * self.output)
            / Self::PER;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cost() {
        let pricing: Pricing = Pricing::of("claude-opus-5").unwrap();

        let cost: f64 = pricing.cost(1_000_000, 1_000_000, 1_000_000, 1_000_000);

        assert!((cost - 36.75).abs() < 1e-9);
    }

    #[test]
    fn test_an_unknown_model_has_no_price() {
        assert_eq!(Pricing::of("llama3"), None);
    }
}

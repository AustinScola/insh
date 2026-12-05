//! How many tokens a reply came to.

/// How many tokens a reply came to.
///
/// Each count is nothing until the engine has said it. Engines say different counts at different
/// points of a reply, so what has been said is put together as it arrives.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Usage {
    /// How many tokens of what was sent were read without the cache.
    pub input: Option<usize>,
    /// How many tokens of what was sent were written to the cache.
    pub cache_write: Option<usize>,
    /// How many tokens of what was sent were read from the cache.
    pub cache_read: Option<usize>,
    /// How many tokens were written, thinking included.
    pub output: Option<usize>,
    /// How many of the tokens written were thinking.
    pub thinking: Option<usize>,
}

impl Usage {
    /// Take on whatever counts another says, keeping the ones it does not say.
    pub fn merge(&mut self, other: &Usage) {
        self.input = other.input.or(self.input);
        self.cache_write = other.cache_write.or(self.cache_write);
        self.cache_read = other.cache_read.or(self.cache_read);
        self.output = other.output.or(self.output);
        self.thinking = other.thinking.or(self.thinking);
    }

    /// Add the counts of another, which is how the requests a reply takes are added up.
    pub fn add(&mut self, other: &Usage) {
        let sum = |mine: Option<usize>, theirs: Option<usize>| -> Option<usize> {
            match (mine, theirs) {
                (None, None) => None,
                (mine, theirs) => Some(mine.unwrap_or(0) + theirs.unwrap_or(0)),
            }
        };

        self.input = sum(self.input, other.input);
        self.cache_write = sum(self.cache_write, other.cache_write);
        self.cache_read = sum(self.cache_read, other.cache_read);
        self.output = sum(self.output, other.output);
        self.thinking = sum(self.thinking, other.thinking);
    }

    /// Return whether the engine has said any of it.
    pub fn is_empty(&self) -> bool {
        return *self == Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_keeps_what_is_not_said_again() {
        let mut usage = Usage {
            input: Some(10),
            cache_read: Some(100),
            output: Some(1),
            ..Usage::default()
        };

        usage.merge(&Usage {
            output: Some(42),
            ..Usage::default()
        });

        assert_eq!(
            usage,
            Usage {
                input: Some(10),
                cache_read: Some(100),
                output: Some(42),
                ..Usage::default()
            }
        );
    }
}

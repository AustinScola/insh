//! A piece of a reply.

use super::usage::Usage;

/// A piece of a reply.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Chunk {
    /// Text to append to the reply.
    Text(String),
    /// Text to append to what the engine is thinking before it answers.
    Thinking(String),
    /// How many tokens the reply has come to, as far as the engine has said.
    ///
    /// Engines say what was sent at the start of a reply and what was written near the end of it,
    /// so this can come more than once, each time with everything said so far.
    Usage(Usage),
    /// The end of the reply.
    Done,
}

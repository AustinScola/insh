//! How hard an inference engine thinks before it answers.

use serde::Deserialize;

/// How hard an inference engine thinks before it answers.
///
/// Less effort is fewer tokens and fewer tools used, which is cheaper and quicker, at the cost of
/// answers to hard questions being worse.
#[derive(Deserialize, Debug, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    /// The least.
    Low,
    /// In between.
    Medium,
    /// The most.
    High,
}

impl Effort {
    /// Return the effort a name is of, when it is one.
    pub fn of_name(name: &str) -> Option<Self> {
        return [Self::Low, Self::Medium, Self::High]
            .into_iter()
            .find(|effort| effort.name() == name);
    }

    /// Return the name the inference engines know it by.
    pub fn name(&self) -> &'static str {
        return match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        };
    }
}

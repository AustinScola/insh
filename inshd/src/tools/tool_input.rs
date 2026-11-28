//! What a tool is given.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// What a tool is given.
pub trait ToolInput: DeserializeOwned {
    /// Return the input which the inference engine gave, or why it could not be used.
    fn of(input: &Value) -> Result<Self, String> {
        return serde_json::from_value(input.clone())
            .map_err(|error| format!("Failed to read the input: {}", error));
    }
}

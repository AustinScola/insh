//! An error streaming a reply.

use std::fmt::{Display, Error as FmtError, Formatter};
use std::io::Error as IoError;

use serde_json::Value;

/// An error streaming a reply.
#[derive(Debug)]
pub enum ChatError {
    /// The request to the inference engine could not be made.
    RequestFailed {
        /// The error which was encountered.
        error: String,
    },
    /// The inference engine responded with an error status.
    Status {
        /// The status code which was responded with.
        code: u16,
        /// The body which was responded with.
        body: String,
    },
    /// The body of the response could not be read.
    ReadFailed {
        /// The error which was encountered.
        error: IoError,
    },
    /// An event of the response could not be understood.
    ParseFailed {
        /// The error which was encountered.
        error: String,
    },
    /// The inference engine reported an error part way through the reply.
    Reported {
        /// What the inference engine said.
        message: String,
    },
}

impl ChatError {
    /// Return what the inference engine said went wrong in the body of a response with an error
    /// status, when it said in the way the engines do.
    fn said(body: &str) -> Option<String> {
        let value: Value = serde_json::from_str(body).ok()?;
        return value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string);
    }
}

impl Display for ChatError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result<(), FmtError> {
        match self {
            Self::RequestFailed { error } => {
                write!(formatter, "Failed to request a reply: {}", error)
            }
            Self::Status { code, body } => match Self::said(body) {
                Some(message) => write!(formatter, "{}", message),
                None => write!(
                    formatter,
                    "The inference engine responded with {}: {}",
                    code, body
                ),
            },
            Self::ReadFailed { error } => {
                write!(formatter, "Failed to read the reply: {}", error)
            }
            Self::ParseFailed { error } => {
                write!(formatter, "Failed to parse the reply: {}", error)
            }
            Self::Reported { message } => {
                write!(formatter, "The inference engine reported: {}", message)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use test_case::test_case;

    #[test_case(
        r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low."},"request_id":"req_1"}"#,
        "Your credit balance is too low.";
        "what the engine said"
    )]
    #[test_case(
        "Bad Gateway",
        "The inference engine responded with 502: Bad Gateway";
        "a body which is not json"
    )]
    #[test_case(
        r#"{"detail":"Not found"}"#,
        r#"The inference engine responded with 502: {"detail":"Not found"}"#;
        "json without a message"
    )]
    fn test_status(body: &str, expected: &str) {
        let error: ChatError = ChatError::Status {
            code: 502,
            body: body.to_string(),
        };

        assert_eq!(error.to_string(), expected);
    }
}

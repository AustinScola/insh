//! Commands which are typed into a chat and done by inshd rather than said to the agent.

use crate::agents::AgentsHandle;
use crate::chat_usage::ChatTally;

use ai_client::Effort;
use insh_api::ChatUsage;
use insh_db::{chats, DbConnPool};

use typed_builder::TypedBuilder;
use uuid::Uuid;

/// A command which is typed into a chat and done by inshd rather than said to the agent.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ChatCommand {
    /// Say how big the chat is, what it has cost, and how long it has taken.
    Usage,
    /// Set how hard the inference engine thinks in the chat, or say it when nothing is given.
    Effort(Option<Effort>),
}

/// What a command is done to.
#[derive(TypedBuilder)]
pub struct Doing<'a> {
    /// The chat, once there is one.
    chat_id: Option<i64>,
    /// What the chat has come to, when it was read.
    tally: Option<&'a ChatTally>,
    /// The pane the chat is in.
    pane: Option<Uuid>,
    /// How hard the inference engine thinks when the chat does not say.
    configured: Option<Effort>,
    /// A pool of connections to the database.
    db_conn_pool: &'a DbConnPool,
    /// Something to ask the agents with.
    agents: &'a AgentsHandle,
}

impl ChatCommand {
    /// The name of the usage command.
    const USAGE: &'static str = "/usage";

    /// The name of the effort command.
    const EFFORT: &'static str = "/effort";

    /// Return the command which was typed, or nothing when what was typed is to be said.
    ///
    /// Only the names of commands are commands. Anything else which starts with a slash, like a
    /// path, is said like anything else. A command which is given something it does not take is
    /// how it is used.
    pub fn parse(typed: &str) -> Option<Result<Self, String>> {
        let mut words = typed.split_whitespace();
        let name: &str = words.next()?;
        let arguments: Vec<&str> = words.collect();

        return match (name, arguments.as_slice()) {
            (Self::USAGE, []) => Some(Ok(Self::Usage)),
            (Self::USAGE, _) => Some(Err(format!("Usage: {}", Self::USAGE))),
            (Self::EFFORT, []) => Some(Ok(Self::Effort(None))),
            (Self::EFFORT, [name]) => Some(
                Effort::of_name(name)
                    .map(|effort| Self::Effort(Some(effort)))
                    .ok_or_else(Self::effort_usage),
            ),
            (Self::EFFORT, _) => Some(Err(Self::effort_usage())),
            _ => None,
        };
    }

    /// Do the command, and return what to say about it.
    pub fn run(&self, doing: &Doing) -> String {
        let result: Result<String, String> = match self {
            Self::Usage => Self::usage(doing),
            Self::Effort(None) => {
                Self::effort(doing).map(|effort| format!("Effort is {}.", Self::name(effort)))
            }
            Self::Effort(Some(effort)) => Self::set_effort(doing, *effort)
                .map(|()| format!("Effort set to {}.", effort.name())),
        };

        return result.unwrap_or_else(|error| error);
    }

    /// Return how the effort command is used.
    fn effort_usage() -> String {
        return format!("Usage: {} high|medium|low", Self::EFFORT);
    }

    /// Return what to say about how big the chat is, what it has cost, and how long it has taken.
    fn usage(doing: &Doing) -> Result<String, String> {
        let usage: ChatUsage = match (doing.chat_id, doing.tally) {
            (_, Some(tally)) => tally.usage(),
            (Some(_), None) => return Err("Failed to read the usage of the chat.".to_string()),
            (None, None) => ChatUsage::default(),
        };
        let effort: Option<Effort> = Self::effort(doing)?;

        let thinking: String = match usage.thinking_tokens() {
            0 => String::new(),
            thinking => format!(" ({} thinking)", Self::count(thinking)),
        };
        let cost: String = match usage.cost() {
            Some(cost) => format!("${:.2}", cost),
            None => "unknown".to_string(),
        };

        return Ok([
            format!("- Context: {}", Self::count(usage.context_tokens())),
            format!("- Input: {}", Self::count(usage.input_tokens())),
            format!(
                "- Cache writes: {}",
                Self::count(usage.cache_write_tokens())
            ),
            format!("- Cache reads: {}", Self::count(usage.cache_read_tokens())),
            format!(
                "- Output: {}{}",
                Self::count(usage.output_tokens()),
                thinking
            ),
            format!("- Cost: {}", cost),
            format!("- Time: {}", usage.time()),
            format!("- Effort: {}", Self::name(effort)),
        ]
        .join("\n"));
    }

    /// Return how hard the inference engine thinks in the chat, or in the next one started in the
    /// pane when there is none yet, or nothing when it is up to the engine.
    fn effort(doing: &Doing) -> Result<Option<Effort>, String> {
        let set: Option<Effort> = match doing.chat_id {
            Some(chat_id) => chats::effort(doing.db_conn_pool, chat_id)
                .map_err(|error| format!("Failed to read the effort of the chat: {}", error))?
                .as_deref()
                .and_then(Effort::of_name),
            None => match doing.pane {
                Some(pane) => doing.agents.pending_effort(pane)?,
                None => None,
            },
        };
        return Ok(set.or(doing.configured));
    }

    /// Set how hard the inference engine thinks in the chat, or in the next one started in the
    /// pane when there is none yet.
    fn set_effort(doing: &Doing, effort: Effort) -> Result<(), String> {
        return match doing.chat_id {
            Some(chat_id) => chats::set_effort(doing.db_conn_pool, chat_id, Some(effort.name()))
                .map_err(|error| format!("Failed to set the effort of the chat: {}", error)),
            None => match doing.pane {
                Some(pane) => doing.agents.set_pending_effort(pane, effort),
                None => Err("There is no chat to set the effort of yet.".to_string()),
            },
        };
    }

    /// Return what an effort is called, which is the default when there is none.
    fn name(effort: Option<Effort>) -> &'static str {
        return effort.map(|effort| effort.name()).unwrap_or("default");
    }

    /// Return a count, with commas between the thousands.
    fn count(count: usize) -> String {
        let digits: String = count.to_string();
        let mut counted: String = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                counted.push(',');
            }
            counted.push(digit);
        }
        return counted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use test_case::test_case;

    #[test_case("/usage", Some(Ok(ChatCommand::Usage)); "usage")]
    #[test_case("  /usage  ", Some(Ok(ChatCommand::Usage)); "usage with space around it")]
    #[test_case("/usage now", Some(Err("Usage: /usage".to_string())); "usage given something")]
    #[test_case("/effort", Some(Ok(ChatCommand::Effort(None))); "effort on its own")]
    #[test_case("/effort high", Some(Ok(ChatCommand::Effort(Some(Effort::High)))); "high effort")]
    #[test_case("/effort medium", Some(Ok(ChatCommand::Effort(Some(Effort::Medium)))); "medium effort")]
    #[test_case("/effort low", Some(Ok(ChatCommand::Effort(Some(Effort::Low)))); "low effort")]
    #[test_case(
        "/effort max",
        Some(Err("Usage: /effort high|medium|low".to_string()));
        "an effort which is not one"
    )]
    #[test_case(
        "/effort low high",
        Some(Err("Usage: /effort high|medium|low".to_string()));
        "too many efforts"
    )]
    #[test_case("/home/me/notes.txt is empty", None; "a path")]
    #[test_case("what does /usage do?", None; "a command in a sentence")]
    #[test_case("", None; "nothing")]
    fn test_parse(typed: &str, expected: Option<Result<ChatCommand, String>>) {
        assert_eq!(ChatCommand::parse(typed), expected);
    }

    #[test_case(0, "0"; "none")]
    #[test_case(999, "999"; "under a thousand")]
    #[test_case(1000, "1,000"; "a thousand")]
    #[test_case(1_234_567, "1,234,567"; "millions")]
    fn test_count(count: usize, expected: &str) {
        assert_eq!(ChatCommand::count(count), expected);
    }
}

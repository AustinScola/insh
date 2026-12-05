//! Lists the agents.

use super::tool::Tool;
use super::tool_context::ToolContext;
use crate::agents::{AgentStatus, AgentSummary, AgentsHandle};

use ai_client::ToolDefinition;
use insh_db::chats::Origin;

use serde_json::{json, Value};
use typed_builder::TypedBuilder;

/// The name which the inference engine asks for the tool by.
const NAME: &str = "list-agents";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "List the agents running in the same tree as you, which is you, the \
     agent which started you, and every subagent: each one's id, title, which agent started \
     it, whether the user asked for it, and whether it is working or waiting.";

/// Lists the agents.
#[derive(TypedBuilder)]
pub struct ListAgents {
    /// Something to ask the agents with.
    agents: AgentsHandle,
}

impl ListAgents {
    /// Return the agent, the way the inference engine is told it.
    fn described(summary: &AgentSummary, own: i64) -> String {
        let mut said: String = format!(
            "- agent {}: \u{201c}{}\u{201d}",
            summary.chat_id, summary.title
        );
        if let Some(parent) = summary.parent {
            said.push_str(&format!(", started by agent {}", parent));
            if summary.origin == Some(Origin::User) {
                said.push_str(" because the user asked");
            }
        }
        said.push_str(match summary.status {
            AgentStatus::Working => ", working",
            AgentStatus::Waiting => ", waiting",
        });
        if summary.chat_id == own {
            said.push_str(" (you)");
        }
        return said;
    }
}

impl Tool for ListAgents {
    fn deferred(&self) -> bool {
        true
    }

    fn reads_only(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::builder()
            .name(NAME)
            .description(DESCRIPTION)
            .input_schema(json!({"type": "object", "properties": {}}))
            .build()
    }

    fn activity(&self, _input: &Value) -> String {
        "Looking at the agents".to_string()
    }

    fn call(&self, _input: &Value, context: &ToolContext) -> Result<String, String> {
        let summaries: Vec<AgentSummary> = self.agents.list(context.chat_id())?;

        return Ok(summaries
            .iter()
            .map(|summary| Self::described(summary, context.chat_id()))
            .collect::<Vec<String>>()
            .join("\n"));
    }
}

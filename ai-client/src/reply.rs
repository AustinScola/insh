//! A reply put back together from its pieces.

use std::collections::BTreeMap;

use super::block::Block;
use super::delta::Delta;
use super::message::{Message, Role};
use super::tool::{ServerToolUse, ToolCall};

use serde_json::{Map, Value};

/// A reply put back together from its pieces.
///
/// The blocks are kept in the order the engine started them, which is the order they have to be
/// sent back in, and each piece says which of them it belongs to.
#[derive(Debug, Default)]
pub struct Reply {
    /// The blocks of the reply, in the order they started.
    blocks: Vec<PartialBlock>,
    /// Which block the pieces with each index belong to.
    blocks_by_index: BTreeMap<usize, usize>,
}

/// A block of a reply which is still arriving.
#[derive(Debug)]
enum PartialBlock {
    /// Text.
    Text {
        /// The text so far.
        text: String,
    },
    /// Thinking which can be read.
    Thinking {
        /// What has been thought so far.
        text: String,
        /// What the engine checks the thinking against, once it has said.
        signature: String,
    },
    /// Thinking which was encrypted before it was sent.
    Redacted {
        /// The encrypted thinking.
        data: String,
    },
    /// The engine asking to use a tool.
    ToolCall {
        /// What the engine calls this use of the tool.
        id: String,
        /// The name of the tool.
        name: String,
        /// The JSON of what the tool is given, so far.
        input: String,
    },
    /// A tool which the engine used itself.
    ServerToolUse {
        /// What the engine calls this use of the tool.
        id: String,
        /// The name of the tool.
        name: String,
        /// The JSON of what the tool was given, so far.
        input: String,
        /// The block which came of it, once it has arrived.
        result: Option<Value>,
    },
}

impl Reply {
    /// Add a piece of the reply.
    pub fn add(&mut self, delta: &Delta) {
        match delta {
            Delta::Text {
                index: Some(index),
                text,
            } => {
                if let PartialBlock::Text { text: so_far } =
                    self.block(*index, || PartialBlock::Text {
                        text: String::new(),
                    })
                {
                    so_far.push_str(text);
                }
            }
            // NOTE: An engine which does not say which block text is in says it all in one.
            Delta::Text { index: None, text } => match self.blocks.last_mut() {
                Some(PartialBlock::Text { text: so_far }) => so_far.push_str(text),
                _ => self.blocks.push(PartialBlock::Text {
                    text: text.to_string(),
                }),
            },
            Delta::Thinking {
                index: Some(index),
                text,
            } => {
                if let PartialBlock::Thinking { text: so_far, .. } = self.thinking(*index) {
                    so_far.push_str(text);
                }
            }
            Delta::Signature { index, signature } => {
                if let PartialBlock::Thinking {
                    signature: so_far, ..
                } = self.thinking(*index)
                {
                    so_far.push_str(signature);
                }
            }
            Delta::Redacted { index, data } => {
                self.block(*index, || PartialBlock::Redacted {
                    data: data.to_string(),
                });
            }
            Delta::ServerToolUse { index, id, name } => {
                self.block(*index, || PartialBlock::ServerToolUse {
                    id: id.to_string(),
                    name: name.to_string(),
                    input: String::new(),
                    result: None,
                });
            }
            Delta::ServerToolResult { id, block } => {
                let used: Option<&mut PartialBlock> =
                    self.blocks.iter_mut().find(|candidate| match candidate {
                        PartialBlock::ServerToolUse { id: called, .. } => called == id,
                        _ => false,
                    });
                if let Some(PartialBlock::ServerToolUse { result, .. }) = used {
                    *result = Some(block.clone());
                }
            }
            Delta::ToolCall {
                index,
                id,
                name,
                input,
            } => match self.tool_call(*index, id.as_deref()) {
                // NOTE: What a tool the engine used itself was given comes in pieces the same as
                // a tool call's, and is told apart by its block.
                PartialBlock::ServerToolUse { input: so_far, .. } => so_far.push_str(input),
                PartialBlock::ToolCall {
                    id: called,
                    name: called_name,
                    input: so_far,
                } => {
                    if let Some(id) = id {
                        called.push_str(id);
                    }
                    if let Some(name) = name {
                        called_name.push_str(name);
                    }
                    so_far.push_str(input);
                }
                _ => {}
            },
            Delta::Thinking { index: None, .. } | Delta::Usage(_) | Delta::Done => {}
        }
    }

    /// Return the block which the pieces with an index belong to, starting it if this is the first
    /// of them.
    fn block(&mut self, index: usize, start: impl FnOnce() -> PartialBlock) -> &mut PartialBlock {
        let position: usize = match self.blocks_by_index.get(&index) {
            Some(position) => *position,
            None => self.start(index, start()),
        };

        return &mut self.blocks[position];
    }

    /// Start a block which the pieces with an index belong to, and return which block it is.
    fn start(&mut self, index: usize, block: PartialBlock) -> usize {
        self.blocks.push(block);
        let position: usize = self.blocks.len() - 1;
        self.blocks_by_index.insert(index, position);
        return position;
    }

    /// Return the thinking in a block, starting it if this is the first of it.
    fn thinking(&mut self, index: usize) -> &mut PartialBlock {
        return self.block(index, || PartialBlock::Thinking {
            text: String::new(),
            signature: String::new(),
        });
    }

    /// Return the tool call which a piece with an index belongs to, starting one if it is the
    /// first.
    ///
    /// Most engines give each call of a reply an index of its own. Some send each call whole in
    /// an event of its own and give every one the same index, so a piece which says what the call
    /// is called when the call at its index is called something else starts another one.
    fn tool_call(&mut self, index: usize, id: Option<&str>) -> &mut PartialBlock {
        let started: Option<usize> = match self.blocks_by_index.get(&index).copied() {
            Some(position) => match (&self.blocks[position], id) {
                (PartialBlock::ToolCall { id: called, .. }, Some(id))
                    if !called.is_empty() && called != id =>
                {
                    None
                }
                _ => Some(position),
            },
            None => None,
        };

        let position: usize = match started {
            Some(position) => position,
            None => self.start(
                index,
                PartialBlock::ToolCall {
                    id: String::new(),
                    name: String::new(),
                    input: String::new(),
                },
            ),
        };

        return &mut self.blocks[position];
    }

    /// Return the reply as a message to send back as part of the conversation.
    pub fn into_message(self) -> Message {
        let blocks: Vec<Block> = self
            .blocks
            .into_iter()
            .filter_map(|block| match block {
                PartialBlock::Text { text } => Some(Block::Text(text)),
                PartialBlock::Thinking { text, signature } => {
                    Some(Block::Thinking { text, signature })
                }
                PartialBlock::Redacted { data } => Some(Block::Redacted { data }),
                PartialBlock::ToolCall { id, name, input } => {
                    // A tool which takes nothing gets no input at all rather than an empty object.
                    let (input, malformed): (Value, Option<String>) = match input.trim() {
                        "" => (Value::Object(Map::new()), None),
                        text => match serde_json::from_str(text) {
                            Ok(input @ Value::Object(_)) => (input, None),
                            Ok(_) => (
                                Value::Object(Map::new()),
                                Some("The input is not a JSON object.".to_string()),
                            ),
                            Err(error) => (
                                Value::Object(Map::new()),
                                Some(format!("The input is not valid JSON: {}", error)),
                            ),
                        },
                    };
                    Some(Block::ToolUse(
                        ToolCall::builder()
                            .id(id)
                            .name(name)
                            .input(input)
                            .malformed(malformed)
                            .build(),
                    ))
                }
                // NOTE: A tool the engine used itself which nothing came of is left out, since the
                // engine refuses one sent back without what came of it.
                PartialBlock::ServerToolUse {
                    id,
                    name,
                    input,
                    result,
                } => {
                    let result: Value = result?;
                    let input: Value =
                        serde_json::from_str(input.trim()).unwrap_or(Value::Object(Map::new()));
                    Some(Block::ServerToolUse(
                        ServerToolUse::builder()
                            .id(id)
                            .name(name)
                            .input(input)
                            .result(result)
                            .build(),
                    ))
                }
            })
            .collect();

        return Message::builder()
            .role(Role::Assistant)
            .blocks(blocks)
            .build();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    #[test]
    fn test_a_tool_call_arriving_in_pieces() {
        let mut reply: Reply = Reply::default();
        for delta in [
            Delta::Text {
                index: Some(0),
                text: "Let me look.".to_string(),
            },
            Delta::ToolCall {
                index: 1,
                id: Some("call_1".to_string()),
                name: Some("web_search".to_string()),
                input: String::new(),
            },
            Delta::ToolCall {
                index: 1,
                id: None,
                name: None,
                input: r#"{"query": "#.to_string(),
            },
            Delta::ToolCall {
                index: 1,
                id: None,
                name: None,
                input: r#""rust"}"#.to_string(),
            },
        ] {
            reply.add(&delta);
        }

        let message: Message = reply.into_message();

        assert_eq!(
            message.blocks,
            vec![
                Block::Text("Let me look.".to_string()),
                Block::ToolUse(
                    ToolCall::builder()
                        .id("call_1")
                        .name("web_search")
                        .input(json!({"query": "rust"}))
                        .build()
                ),
            ]
        );
    }

    /// Blocks are sent back in the order they came, which is not the order of their kinds: an
    /// engine which says what it is doing between the tools it asks for thinks more than once in
    /// a reply.
    #[test]
    fn test_blocks_are_kept_in_the_order_they_came() {
        let mut reply: Reply = Reply::default();
        for delta in [
            Delta::Thinking {
                index: Some(0),
                text: "First.".to_string(),
            },
            Delta::ToolCall {
                index: 1,
                id: Some("call_1".to_string()),
                name: Some("read-file".to_string()),
                input: r#"{"path": "a"}"#.to_string(),
            },
            Delta::Thinking {
                index: Some(2),
                text: "Then.".to_string(),
            },
            Delta::ToolCall {
                index: 3,
                id: Some("call_2".to_string()),
                name: Some("read-file".to_string()),
                input: r#"{"path": "b"}"#.to_string(),
            },
        ] {
            reply.add(&delta);
        }

        let blocks: Vec<Block> = reply.into_message().blocks;

        assert!(matches!(blocks[0], Block::Thinking { .. }));
        assert!(matches!(blocks[1], Block::ToolUse(_)));
        assert!(matches!(blocks[2], Block::Thinking { .. }));
        assert!(matches!(blocks[3], Block::ToolUse(_)));
    }

    /// Calls which each arrive whole with the same index are kept apart rather than run together.
    #[test]
    fn test_calls_sent_whole_with_the_same_index() {
        let mut reply: Reply = Reply::default();
        for (id, query) in [("call_1", "one"), ("call_2", "two")] {
            reply.add(&Delta::ToolCall {
                index: 0,
                id: Some(id.to_string()),
                name: Some("web_search".to_string()),
                input: format!(r#"{{"query": "{}"}}"#, query),
            });
        }

        let calls: Vec<ToolCall> = reply.into_message().tool_calls();

        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].id, "call_1");
        assert_eq!(calls[0].input, json!({"query": "one"}));
        assert_eq!(calls[1].id, "call_2");
        assert_eq!(calls[1].input, json!({"query": "two"}));
    }

    #[test]
    fn test_a_tool_call_with_no_input() {
        let mut reply: Reply = Reply::default();
        reply.add(&Delta::ToolCall {
            index: 0,
            id: Some("call_1".to_string()),
            name: Some("now".to_string()),
            input: String::new(),
        });

        let call: ToolCall = reply.into_message().tool_calls().remove(0);
        assert_eq!(call.input, json!({}));
        assert_eq!(call.malformed, None);
    }

    /// Input which is not JSON is sent back as nothing, and why is kept to tell the engine.
    #[test]
    fn test_a_tool_call_with_malformed_input() {
        let mut reply: Reply = Reply::default();
        reply.add(&Delta::ToolCall {
            index: 0,
            id: Some("call_1".to_string()),
            name: Some("web_search".to_string()),
            input: r#"{"query": "cut off"#.to_string(),
        });

        let call: ToolCall = reply.into_message().tool_calls().remove(0);
        assert_eq!(call.input, json!({}));
        assert!(call.malformed.is_some());
    }

    #[test]
    fn test_thinking_is_kept_with_its_signature() {
        let mut reply: Reply = Reply::default();
        for delta in [
            Delta::Thinking {
                index: Some(0),
                text: "Hm".to_string(),
            },
            Delta::Thinking {
                index: Some(0),
                text: "m.".to_string(),
            },
            Delta::Signature {
                index: 0,
                signature: "abc".to_string(),
            },
            Delta::Redacted {
                index: 1,
                data: "xyz".to_string(),
            },
            // Thinking which is not kept to be sent back is not kept.
            Delta::Thinking {
                index: None,
                text: "Ignored.".to_string(),
            },
        ] {
            reply.add(&delta);
        }

        assert_eq!(
            reply.into_message().blocks,
            vec![
                Block::Thinking {
                    text: "Hmm.".to_string(),
                    signature: "abc".to_string(),
                },
                Block::Redacted {
                    data: "xyz".to_string(),
                },
            ]
        );
    }

    #[test]
    fn test_a_tool_the_engine_used_itself() {
        let result: Value = json!({"type": "tool_search_tool_result", "tool_use_id": "srvtoolu_1"});
        let mut reply: Reply = Reply::default();
        for delta in [
            Delta::ServerToolUse {
                index: 0,
                id: "srvtoolu_1".to_string(),
                name: "tool_search_tool_regex".to_string(),
            },
            Delta::ToolCall {
                index: 0,
                id: None,
                name: None,
                input: r#"{"pattern":"pane"}"#.to_string(),
            },
            Delta::ServerToolResult {
                id: "srvtoolu_1".to_string(),
                block: result.clone(),
            },
            Delta::ServerToolUse {
                index: 2,
                id: "srvtoolu_2".to_string(),
                name: "tool_search_tool_regex".to_string(),
            },
        ] {
            reply.add(&delta);
        }

        let message: Message = reply.into_message();

        assert_eq!(
            message.blocks,
            vec![Block::ServerToolUse(
                ServerToolUse::builder()
                    .id("srvtoolu_1")
                    .name("tool_search_tool_regex")
                    .input(json!({"pattern": "pane"}))
                    .result(result)
                    .build()
            )]
        );
    }
}

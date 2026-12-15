use std::collections::VecDeque;
use std::sync::Mutex;

use homedeck_ai::chat::{Block, ChatProvider, ChatRequest, ChatResponse, Delta, StopReason, Usage};
use homedeck_ai::error::AiError;
use homedeck_ai::tools::{SourceRef, ToolBox, ToolContext, ToolOutput, ToolSpec};
use homedeck_core::CancellationToken;
use serde_json::{Value, json};

pub(crate) enum Step {
    Reply(ChatResponse),
    Fail(AiError),
    StreamThenCancel(String),
}

pub(crate) fn text(text: &str) -> Step {
    Step::Reply(ChatResponse {
        blocks: vec![Block::text(text)],
        stop: StopReason::EndTurn,
        usage: Usage {
            input_tokens: Some(10),
            output_tokens: Some(5),
        },
        model: "fake".to_string(),
    })
}

pub(crate) fn call(id: &str, name: &str, arguments: Value) -> Step {
    Step::Reply(ChatResponse {
        blocks: vec![Block::ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            arguments,
        }],
        stop: StopReason::ToolUse,
        usage: Usage {
            input_tokens: Some(10),
            output_tokens: Some(5),
        },
        model: "fake".to_string(),
    })
}

#[derive(Default)]
pub(crate) struct FakeProvider {
    script: Mutex<VecDeque<Step>>,
    pub requests: Mutex<Vec<ChatRequest>>,
    pub keys: Mutex<Vec<Option<String>>>,
}

impl FakeProvider {
    pub(crate) fn with(steps: Vec<Step>) -> Self {
        Self {
            script: Mutex::new(steps.into()),
            ..Self::default()
        }
    }

    pub(crate) fn calls(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    pub(crate) fn request(&self, index: usize) -> ChatRequest {
        self.requests.lock().unwrap()[index].clone()
    }
}

impl ChatProvider for FakeProvider {
    fn id(&self) -> &str {
        "fake"
    }

    fn chat(
        &self,
        key: Option<&str>,
        request: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut dyn FnMut(Delta<'_>),
    ) -> Result<ChatResponse, AiError> {
        self.requests.lock().unwrap().push(request.clone());
        self.keys.lock().unwrap().push(key.map(str::to_string));
        let step = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .expect("the script ran out: the loop asked more often than expected");
        match step {
            Step::Reply(response) => {
                for block in &response.blocks {
                    if let Block::Text { text } = block {
                        on_delta(Delta::Text(text));
                    }
                }
                Ok(response)
            }
            Step::Fail(error) => Err(error),
            Step::StreamThenCancel(text) => {
                on_delta(Delta::Text(&text));
                cancel.cancel();
                Err(AiError::Cancelled)
            }
        }
    }
}

type Reply = Box<dyn Fn(&str, &Value) -> ToolOutput + Send + Sync>;

pub(crate) struct FakeToolBox {
    pub calls: Mutex<Vec<(String, Value)>>,
    pub contexts: Mutex<Vec<Option<String>>>,
    pub reply: Reply,
}

pub(crate) fn hits(chat_id: i64, ids: &[i64]) -> ToolOutput {
    let mut text = String::from("period: 2026-12-04 – 2026-12-11 (UTC)\n");
    for id in ids {
        text.push_str(&format!(
            "[c:{chat_id}:{id}] 2026-12-05 10:00 · Chat · u1\n  message {id}\n"
        ));
    }
    ToolOutput {
        text,
        structured: None,
        is_error: false,
        citations: ids
            .iter()
            .map(|id| SourceRef {
                chat_id,
                msg_id: *id,
            })
            .collect(),
    }
}

impl FakeToolBox {
    pub(crate) fn answering(
        reply: impl Fn(&str, &Value) -> ToolOutput + Send + Sync + 'static,
    ) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            contexts: Mutex::new(Vec::new()),
            reply: Box::new(reply),
        }
    }

    pub(crate) fn finding() -> Self {
        Self::answering(|_, _| hits(-100, &[1, 2]))
    }

    pub(crate) fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

impl ToolBox for FakeToolBox {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "search_messages".to_string(),
                description: "Search.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "maxLength": 100 },
                        "period": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }),
            },
            ToolSpec {
                name: "resolve_period".to_string(),
                description: "Resolve.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"],
                    "additionalProperties": false
                }),
            },
        ]
    }

    fn call(&self, name: &str, arguments: &Value, context: &mut ToolContext) -> ToolOutput {
        self.calls
            .lock()
            .unwrap()
            .push((name.to_string(), arguments.clone()));
        self.contexts
            .lock()
            .unwrap()
            .push(context.pinned_period.clone());
        context.aliases.alias(500);
        (self.reply)(name, arguments)
    }

    fn sources_summary(&self) -> String {
        "1 chat, 40 messages: Chat".to_string()
    }
}

pub(crate) fn calls(list: &[(&str, &str, Value)]) -> Step {
    Step::Reply(ChatResponse {
        blocks: list
            .iter()
            .map(|(id, name, arguments)| Block::ToolCall {
                id: (*id).to_string(),
                name: (*name).to_string(),
                arguments: arguments.clone(),
            })
            .collect(),
        stop: StopReason::ToolUse,
        usage: Usage::default(),
        model: "fake".to_string(),
    })
}

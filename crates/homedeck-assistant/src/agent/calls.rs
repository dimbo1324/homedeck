//! One tool call: checked against the tool's schema, answered from the cache when the same call
//! was already made, run, cut to its budget, and remembered as a source of citations.

use std::collections::HashMap;

use homedeck_ai::chat::Block;
use homedeck_ai::tools::{SourceRef, ToolBox, ToolContext, ToolOutput, ToolSpec};
use serde_json::Value;

use super::types::{Event, ToolStep, describe, outcome_of};
use crate::compact::tokens_of_text;
use crate::validate::validate;

pub(crate) struct CallRunner<'a> {
    pub toolbox: &'a dyn ToolBox,
    pub specs: Vec<ToolSpec>,
    pub cache: HashMap<String, ToolOutput>,
    pub output_tokens: u64,
}

pub(crate) struct Executed {
    pub block: Block,
    pub citations: Vec<SourceRef>,
    pub step: ToolStep,
    pub period_required: bool,
    pub tokens: u64,
}

fn cut(text: &str, tokens: u64) -> String {
    if tokens_of_text(text) <= tokens {
        return text.to_string();
    }
    let keep: String = text
        .chars()
        .take(usize::try_from(tokens * 4).unwrap_or(usize::MAX))
        .collect();
    format!("{keep}\n[output cut to fit the budget; ask for a narrower search or use offset]")
}

impl CallRunner<'_> {
    pub(crate) fn run(
        &mut self,
        id: &str,
        name: &str,
        arguments: &Value,
        context: &mut ToolContext,
        on_event: &mut dyn FnMut(Event),
    ) -> Executed {
        let refused = self.refusal(name, arguments);
        let key = format!("{name}\u{0}{arguments}");
        let cached = refused.is_none() && self.cache.contains_key(&key);
        let mut output = match refused {
            Some(reason) => ToolOutput::error(reason),
            None => match self.cache.get(&key) {
                Some(output) => output.clone(),
                None => {
                    on_event(Event::ToolStarted {
                        name: name.to_string(),
                    });
                    let mut output = self.toolbox.call(name, arguments, context);
                    output.text = cut(&output.text, self.output_tokens);
                    self.cache.insert(key, output.clone());
                    output
                }
            },
        };
        if cached {
            output.text = format!(
                "(the same call was made before; same result)\n{}",
                output.text
            );
        }
        let period_required = output.is_error && output.text.starts_with("period_required");
        let step = ToolStep {
            name: name.to_string(),
            arguments: arguments.clone(),
            summary: describe(name, arguments),
            outcome: outcome_of(&output),
            is_error: output.is_error,
            hits: output.citations.len(),
        };
        Executed {
            tokens: tokens_of_text(&output.text),
            block: Block::ToolResult {
                call_id: id.to_string(),
                content: output.text,
                is_error: output.is_error,
            },
            citations: output.citations,
            step,
            period_required,
        }
    }

    fn refusal(&self, name: &str, arguments: &Value) -> Option<String> {
        let Some(spec) = self.specs.iter().find(|spec| spec.name == name) else {
            let known: Vec<&str> = self.specs.iter().map(|spec| spec.name.as_str()).collect();
            return Some(format!(
                "unknown tool {name:?}; the tools are: {}",
                known.join(", ")
            ));
        };
        if !arguments.is_object() {
            return Some(
                "the arguments are not JSON; send one JSON object that follows the tool's schema"
                    .to_string(),
            );
        }
        validate(&spec.input_schema, arguments)
            .err()
            .map(|reason| format!("invalid arguments: {reason}"))
    }
}

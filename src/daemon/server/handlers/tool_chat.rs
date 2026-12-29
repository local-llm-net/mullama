//! Chat requests with `tools`: rendered with the model's own Jinja template
//! (which describes the tools to the model in its native format) and parsed
//! back into OpenAI `tool_calls` with llama.cpp's per-model chat parsers.

use crate::chat_template::{ChatRender, ChatTemplates};
use crate::daemon::protocol::{
    generate_completion_id, unix_timestamp_secs, ChatChoice, ChatCompletionParams,
    ChatCompletionResponse, ChatMessage, FinishReason, FunctionCall, Response, Timings, Tool,
    ToolCall, ToolChoice, Usage,
};
use crate::{Model, MullamaError};

/// Whether this request needs the tool-aware template path.
pub(super) fn wants_tools(params: &ChatCompletionParams) -> bool {
    let has_tools = params.tools.as_ref().is_some_and(|t| !t.is_empty());
    let disabled = matches!(&params.tool_choice, Some(ToolChoice::Mode(m)) if m == "none");
    has_tools && !disabled
}

/// The parts of the request the tool template needs (taken before
/// `params.messages` is moved out).
pub(super) struct ToolRequest {
    pub tools: Option<Vec<Tool>>,
    pub tool_choice: Option<ToolChoice>,
}

impl ToolRequest {
    pub(super) fn from_params(params: &ChatCompletionParams) -> Option<Self> {
        wants_tools(params).then(|| Self {
            tools: params.tools.clone(),
            tool_choice: params.tool_choice.clone(),
        })
    }
}

/// Render `messages` + the request's tools with the model's chat template.
pub(super) fn render(
    model: &Model,
    messages: &[ChatMessage],
    req: &ToolRequest,
) -> Result<ChatRender, MullamaError> {
    let templates = ChatTemplates::new(model)?;
    let request = serde_json::json!({
        "messages": messages,
        "tools": req.tools,
        "tool_choice": req.tool_choice.clone().unwrap_or(ToolChoice::Mode("auto".into())),
        "parallel_tool_calls": true,
    });
    templates.render(&request)
}

/// The parsed assistant reply.
pub(super) struct ParsedReply {
    pub content: String,
    pub reasoning: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

/// Parse generated text; on a parser error, fall back to the raw text.
pub(super) fn parse(render: &mut ChatRender, text: &str) -> ParsedReply {
    let msg = match render.finish(text) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("tool-call parse failed, returning raw text: {}", e);
            return ParsedReply {
                content: text.to_string(),
                reasoning: None,
                tool_calls: Vec::new(),
            };
        }
    };
    let content = msg
        .get("content")
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .to_string();
    let reasoning = msg
        .get("reasoning_content")
        .and_then(|c| c.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let tool_calls = msg
        .get("tool_calls")
        .and_then(|t| t.as_array())
        .map(|calls| {
            calls
                .iter()
                .filter_map(|c| {
                    let f = c.get("function")?;
                    let name = f.get("name")?.as_str()?.to_string();
                    let arguments = match f.get("arguments") {
                        Some(serde_json::Value::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                        None => "{}".to_string(),
                    };
                    let id = c
                        .get("id")
                        .and_then(|i| i.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("call_{}", &generate_completion_id()[5..]));
                    Some(ToolCall {
                        id,
                        call_type: "function".to_string(),
                        function: FunctionCall { name, arguments },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    ParsedReply {
        content,
        reasoning,
        tool_calls,
    }
}

/// OpenAI chat completion response for a parsed reply.
pub(super) fn response(
    model_alias: &str,
    reply: ParsedReply,
    prompt_tokens: u32,
    completion_tokens: u32,
    timings: Option<Timings>,
    finish_reason: FinishReason,
) -> Response {
    let finish = if finish_reason == FinishReason::Length {
        "length"
    } else if reply.tool_calls.is_empty() {
        "stop"
    } else {
        "tool_calls"
    };
    Response::ChatCompletion(ChatCompletionResponse {
        id: generate_completion_id(),
        object: "chat.completion".to_string(),
        created: unix_timestamp_secs(),
        model: model_alias.to_string(),
        choices: vec![ChatChoice {
            index: 0,
            message: ChatMessage {
                role: "assistant".to_string(),
                content: reply.content.into(),
                name: None,
                tool_calls: if reply.tool_calls.is_empty() {
                    None
                } else {
                    Some(reply.tool_calls)
                },
                tool_call_id: None,
            },
            finish_reason: Some(finish.to_string()),
        }],
        usage: Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
        },
        timings,
        thinking: reply
            .reasoning
            .map(|content| crate::daemon::protocol::ThinkingContent { content, tokens: 0 }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_takes_precedence_over_parsed_calls() {
        for (reason, has_calls, expected) in [
            (FinishReason::Stop, false, "stop"),
            (FinishReason::Stop, true, "tool_calls"),
            (FinishReason::Length, false, "length"),
            (FinishReason::Length, true, "length"),
        ] {
            let reply = ParsedReply {
                content: "Hi".into(),
                reasoning: None,
                tool_calls: if has_calls {
                    vec![ToolCall {
                        id: "call_1".into(),
                        call_type: "function".into(),
                        function: FunctionCall {
                            name: "f".into(),
                            arguments: "{}".into(),
                        },
                    }]
                } else {
                    vec![]
                },
            };
            let Response::ChatCompletion(resp) = response("m", reply, 3, 2, None, reason) else {
                panic!("chat response expected")
            };
            assert_eq!(resp.choices[0].finish_reason.as_deref(), Some(expected));
            assert_eq!(resp.choices[0].message.tool_calls.is_some(), has_calls);
        }
    }
}

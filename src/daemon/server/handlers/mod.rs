mod embeddings;
mod management;
mod text;
mod tool_chat;

#[cfg(feature = "multimodal")]
mod vision;

use crate::daemon::protocol::{
    generate_completion_id, unix_timestamp_secs, ChatChoice, ChatCompletionResponse, ChatMessage,
    CompletionChoice, CompletionResponse, FinishReason, Response, Timings, Usage,
};

/// Build a chat completion response from generation output.
///
/// Shared by text and vision chat completion handlers.
fn build_chat_completion_response(
    model_alias: &str,
    text: String,
    prompt_tokens: u32,
    completion_tokens: u32,
    timings: Option<Timings>,
    finish_reason: FinishReason,
) -> Response {
    Response::ChatCompletion(ChatCompletionResponse {
        id: generate_completion_id(),
        object: "chat.completion".to_string(),
        created: unix_timestamp_secs(),
        model: model_alias.to_string(),
        choices: vec![ChatChoice {
            index: 0,
            message: ChatMessage {
                role: "assistant".to_string(),
                content: text.into(),
                name: None,
                tool_calls: None,
                tool_call_id: None,
            },
            finish_reason: Some(finish_reason.as_str().to_string()),
        }],
        usage: Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
        },
        timings,
        thinking: None,
    })
}

/// Build a text completion response from generation output.
///
/// Shared by text completion handlers.
fn build_completion_response(
    model_alias: &str,
    text: String,
    prompt_tokens: u32,
    completion_tokens: u32,
    timings: Option<Timings>,
    finish_reason: FinishReason,
) -> Response {
    Response::Completion(CompletionResponse {
        id: generate_completion_id(),
        object: "text_completion".to_string(),
        created: unix_timestamp_secs(),
        model: model_alias.to_string(),
        choices: vec![CompletionChoice {
            index: 0,
            text,
            finish_reason: Some(finish_reason.as_str().to_string()),
        }],
        usage: Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
        },
        timings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffered_completions_report_the_generation_reason() {
        for (reason, expected) in [
            (FinishReason::Stop, "stop"),
            (FinishReason::Length, "length"),
        ] {
            let chat = build_chat_completion_response("m", "Hi".into(), 3, 2, None, reason);
            let Response::ChatCompletion(chat) = chat else {
                panic!("chat response expected")
            };
            let chat =
                serde_json::to_value(crate::daemon::openai::ChatCompletionResponse::from(chat))
                    .unwrap();
            assert_eq!(chat["choices"][0]["finish_reason"], expected);
            assert_eq!(chat["choices"][0]["message"]["content"], "Hi");
            let text = build_completion_response("m", "Hi".into(), 3, 2, None, reason);
            let Response::Completion(text) = text else {
                panic!("text response expected")
            };
            let text = serde_json::to_value(crate::daemon::openai::CompletionResponse::from(text))
                .unwrap();
            assert_eq!(text["choices"][0]["finish_reason"], expected);
            assert_eq!(text["choices"][0]["text"], "Hi");
        }
    }
}

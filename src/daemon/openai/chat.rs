use axum::{
    extract::{Json, State},
    response::{sse::Event, IntoResponse, Response},
};

use super::error::ApiError;
use super::helpers::{protocol_err_to_api, sse_response};
use super::types::{
    validate_n_parameter, ChatChoiceDelta, ChatCompletionChunk, ChatCompletionRequest,
    ChatCompletionResponse, DeltaContent,
};
use super::AppState;

/// POST /v1/chat/completions
pub(super) async fn chat_completions(
    State(daemon): State<AppState>,
    Json(req): Json<ChatCompletionRequest>,
) -> Result<Response, ApiError> {
    validate_n_parameter(req.n, "chat completions")?;

    let has_images = req.messages.iter().any(|m| m.content.has_images());

    if req.stream {
        if has_images {
            #[cfg(feature = "multimodal")]
            return chat_completions_vision_stream(daemon, req).await;
            #[cfg(not(feature = "multimodal"))]
            return Err(ApiError::new("Vision support requires multimodal feature"));
        }
        return chat_completions_stream(daemon, req).await;
    }

    if has_images {
        #[cfg(feature = "multimodal")]
        {
            let params = crate::daemon::protocol::ChatCompletionParams::from(req);
            match daemon.handle_vision_chat_completion(params).await {
                crate::daemon::protocol::Response::ChatCompletion(resp) => {
                    return Ok(Json(ChatCompletionResponse::from(resp)).into_response());
                }
                crate::daemon::protocol::Response::Error { code, message, .. } => {
                    return Err(ApiError::from_protocol_error(code, message));
                }
                _ => return Err(ApiError::new("Unexpected response")),
            }
        }
        #[cfg(not(feature = "multimodal"))]
        return Err(ApiError::new("Vision support requires multimodal feature"));
    }

    let params = crate::daemon::protocol::ChatCompletionParams::from(req);
    let request = crate::daemon::protocol::Request::ChatCompletion(params);

    match daemon.handle_request(request).await {
        crate::daemon::protocol::Response::ChatCompletion(resp) => {
            Ok(Json(ChatCompletionResponse::from(resp)).into_response())
        }
        crate::daemon::protocol::Response::Error { code, message, .. } => {
            Err(ApiError::from_protocol_error(code, message))
        }
        _ => Err(ApiError::new("Unexpected response")),
    }
}

/// Build an SSE response from a streaming chat completion receiver.
///
/// Shared by both text and vision chat completion streaming paths.
fn chat_stream_to_sse(
    rx: tokio::sync::mpsc::Receiver<crate::daemon::protocol::StreamItem>,
    request_id: String,
    model_alias: String,
) -> Response {
    let created = crate::daemon::protocol::unix_timestamp_secs();
    let event = move |delta: DeltaContent, finish_reason: Option<String>| {
        let chunk = ChatCompletionChunk {
            id: request_id.clone(),
            object: "chat.completion.chunk".to_string(),
            created,
            model: model_alias.clone(),
            // One choice per request: the choice index is always 0
            // (`StreamChunk::index` counts chunks).
            choices: vec![ChatChoiceDelta {
                index: 0,
                delta,
                finish_reason,
            }],
        };
        Event::default().data(serde_json::to_string(&chunk).unwrap_or_default())
    };
    let final_event = event.clone();

    let saw_tool_calls = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_tool_calls_final = saw_tool_calls.clone();

    sse_response(
        rx,
        move |chunk| {
            let has_tools = chunk.tool_calls.is_some();
            if has_tools {
                saw_tool_calls.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            event(
                DeltaContent {
                    role: (chunk.index == 0).then(|| "assistant".to_string()),
                    content: (!has_tools || !chunk.delta.is_empty()).then_some(chunk.delta),
                    tool_calls: chunk.tool_calls,
                },
                None,
            )
        },
        move |reason| {
            let finish = if reason == crate::daemon::protocol::FinishReason::Length {
                "length"
            } else if saw_tool_calls_final.load(std::sync::atomic::Ordering::Relaxed) {
                "tool_calls"
            } else {
                "stop"
            };
            final_event(
                DeltaContent {
                    role: None,
                    content: None,
                    tool_calls: None,
                },
                Some(finish.to_string()),
            )
        },
    )
}

async fn chat_completions_stream(
    daemon: AppState,
    req: ChatCompletionRequest,
) -> Result<Response, ApiError> {
    let params = crate::daemon::protocol::ChatCompletionParams::from(req);
    let (rx, _prompt_tokens, request_id, model_alias) = daemon
        .handle_chat_completion_streaming(params)
        .await
        .map_err(protocol_err_to_api)?;

    Ok(chat_stream_to_sse(rx, request_id, model_alias))
}

#[cfg(feature = "multimodal")]
async fn chat_completions_vision_stream(
    daemon: AppState,
    req: ChatCompletionRequest,
) -> Result<Response, ApiError> {
    let params = crate::daemon::protocol::ChatCompletionParams::from(req);
    let (rx, _prompt_tokens, request_id, model_alias) = daemon
        .handle_vision_chat_completion_streaming(params)
        .await
        .map_err(protocol_err_to_api)?;

    Ok(chat_stream_to_sse(rx, request_id, model_alias))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::protocol::{StreamChunk, StreamItem};

    async fn body(items: Vec<StreamItem>) -> String {
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        for item in items {
            tx.send(item).await.unwrap();
        }
        drop(tx);
        let response = chat_stream_to_sse(rx, "id".into(), "m".into());
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn chunk(delta: &str) -> StreamItem {
        Ok(StreamChunk {
            request_id: std::sync::Arc::from("id"),
            index: 0,
            delta: delta.into(),
            token_id: 0,
            thinking: None,
            tool_calls: None,
            finish_reason: None,
            completion_tokens: None,
        })
    }

    #[tokio::test]
    async fn a_failed_generation_ends_with_an_error_and_not_as_a_finished_reply() {
        let body = body(vec![chunk("Half"), Err("decode failed".into())]).await;
        assert!(body.contains(r#""content":"Half""#), "{body}");
        assert!(
            body.contains(r#"data: {"error":{"message":"decode failed","type":"api_error""#),
            "{body}"
        );
        assert!(!body.contains(r#""finish_reason":"stop""#), "{body}");
        assert!(!body.contains("[DONE]"), "{body}");
    }

    #[tokio::test]
    async fn a_complete_generation_ends_with_a_finish_reason_and_done() {
        let body = body(vec![chunk("Hi")]).await;
        assert!(body.contains(r#""finish_reason":"stop""#), "{body}");
        assert!(body.trim_end().ends_with("data: [DONE]"), "{body}");
        assert!(!body.contains(r#""error""#), "{body}");
    }

    #[tokio::test]
    async fn final_reason_covers_text_tools_and_empty_replies() {
        use crate::daemon::protocol::{FinishReason, FunctionCallDelta, ToolCallDelta};
        for (reason, has_calls, expected) in [
            (FinishReason::Stop, false, "stop"),
            (FinishReason::Stop, true, "tool_calls"),
            (FinishReason::Length, false, "length"),
            (FinishReason::Length, true, "length"),
        ] {
            let mut first = chunk("Hi").unwrap();
            if has_calls {
                first.tool_calls = Some(vec![ToolCallDelta {
                    index: 0,
                    id: Some("call_1".into()),
                    call_type: Some("function".into()),
                    function: Some(FunctionCallDelta {
                        name: Some("f".into()),
                        arguments: Some("{}".into()),
                    }),
                }]);
            }
            let body = body(vec![
                Ok(first),
                Ok(StreamChunk::finished("id".into(), reason, 7)),
            ])
            .await;
            let chunks: Vec<serde_json::Value> = body
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .filter(|line| *line != "[DONE]")
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(chunks.len(), 2, "{body}");
            assert_eq!(chunks[0]["choices"][0]["delta"]["content"], "Hi");
            assert!(chunks[0]["choices"][0]["finish_reason"].is_null());
            assert_eq!(chunks[1]["choices"][0]["finish_reason"], expected);
            assert!(body.trim_end().ends_with("data: [DONE]"), "{body}");
        }
        let body = body(vec![Ok(StreamChunk::finished(
            "id".into(),
            FinishReason::Length,
            0,
        ))])
        .await;
        assert!(body.contains(r#""finish_reason":"length""#), "{body}");
    }
}

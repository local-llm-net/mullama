use axum::{
    extract::{Json, State},
    response::{sse::Event, IntoResponse, Response},
};

use super::error::ApiError;
use super::helpers::{protocol_err_to_api, sse_response};
use super::types::{
    validate_n_parameter, CompletionChunk, CompletionChunkChoice, CompletionRequest,
    CompletionResponse,
};
use super::AppState;

/// POST /v1/completions
pub(super) async fn completions(
    State(daemon): State<AppState>,
    Json(req): Json<CompletionRequest>,
) -> Result<Response, ApiError> {
    validate_n_parameter(req.n, "text completions")?;

    if req.stream {
        return completions_stream(daemon, req).await;
    }

    let params = crate::daemon::protocol::CompletionParams::from(req);
    let request = crate::daemon::protocol::Request::Completion(params);

    match daemon.handle_request(request).await {
        crate::daemon::protocol::Response::Completion(resp) => {
            Ok(Json(CompletionResponse::from(resp)).into_response())
        }
        crate::daemon::protocol::Response::Error { code, message, .. } => {
            Err(ApiError::from_protocol_error(code, message))
        }
        _ => Err(ApiError::new("Unexpected response")),
    }
}

async fn completions_stream(
    daemon: AppState,
    req: CompletionRequest,
) -> Result<Response, ApiError> {
    let params = crate::daemon::protocol::CompletionParams::from(req);
    let (rx, _prompt_tokens, request_id, model_alias) = daemon
        .handle_completion_streaming(params)
        .await
        .map_err(protocol_err_to_api)?;

    Ok(completion_stream_to_sse(rx, request_id, model_alias))
}

fn completion_stream_to_sse(
    rx: tokio::sync::mpsc::Receiver<crate::daemon::protocol::StreamItem>,
    request_id: String,
    model_alias: String,
) -> Response {
    let created = crate::daemon::protocol::unix_timestamp_secs();
    let event = move |index: u32, text: String, finish_reason: Option<String>| {
        let chunk = CompletionChunk {
            id: request_id.clone(),
            object: "text_completion".to_string(),
            created,
            model: model_alias.clone(),
            choices: vec![CompletionChunkChoice {
                index,
                text,
                finish_reason,
            }],
        };
        Event::default().data(serde_json::to_string(&chunk).unwrap_or_default())
    };
    let final_event = event.clone();

    sse_response(
        rx,
        move |chunk| event(chunk.index, chunk.delta, None),
        move |reason| final_event(0, String::new(), Some(reason.as_str().to_string())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::protocol::{FinishReason, StreamChunk};

    #[tokio::test]
    async fn streamed_completions_report_the_generation_reason() {
        for (reason, expected) in [
            (FinishReason::Stop, "stop"),
            (FinishReason::Length, "length"),
        ] {
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            tx.send(Ok(StreamChunk {
                request_id: "id".into(),
                index: 0,
                delta: "Hi".into(),
                token_id: 1,
                thinking: None,
                tool_calls: None,
                finish_reason: None,
                completion_tokens: None,
            }))
            .await
            .unwrap();
            tx.send(Ok(StreamChunk::finished("id".into(), reason, 7)))
                .await
                .unwrap();
            drop(tx);
            let response = completion_stream_to_sse(rx, "id".into(), "m".into());
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body = String::from_utf8(bytes.to_vec()).unwrap();
            let chunks: Vec<serde_json::Value> = body
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .filter(|line| *line != "[DONE]")
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(chunks.len(), 2, "{body}");
            assert_eq!(chunks[0]["choices"][0]["text"], "Hi");
            assert!(chunks[0]["choices"][0]["finish_reason"].is_null());
            assert_eq!(chunks[1]["choices"][0]["finish_reason"], expected);
            assert!(body.trim_end().ends_with("data: [DONE]"), "{body}");
        }
    }
}

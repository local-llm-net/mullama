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
    let created = crate::daemon::protocol::unix_timestamp_secs();

    let params = crate::daemon::protocol::CompletionParams::from(req);
    let (rx, _prompt_tokens, request_id, model_alias) = daemon
        .handle_completion_streaming(params)
        .await
        .map_err(protocol_err_to_api)?;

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

    Ok(sse_response(
        rx,
        move |chunk| event(chunk.index, chunk.delta, None),
        move || final_event(0, String::new(), Some("stop".to_string())),
    ))
}

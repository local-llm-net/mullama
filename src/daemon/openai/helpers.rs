use std::convert::Infallible;
use std::time::Duration;

use axum::response::{sse::Event, IntoResponse, Response, Sse};
use futures::stream::{self, StreamExt as _};
use tokio::sync::mpsc::Receiver;

use super::types::{ErrorDetail, ErrorResponse};
use crate::daemon::protocol::{FinishReason, StreamChunk, StreamItem};

/// Build an SSE response from a generation: one event per chunk, then the final
/// chunk and the `[DONE]` sentinel. If the generation fails, the stream ends
/// with an error event instead of those two.
///
/// Configures keep-alive. Shared by chat completion, vision chat completion,
/// and text completion streaming.
pub(super) fn sse_response(
    rx: Receiver<StreamItem>,
    on_chunk: impl FnMut(StreamChunk) -> Event + Send + 'static,
    final_chunk: impl FnOnce(FinishReason) -> Event + Send + 'static,
) -> Response {
    enum Next {
        Chunk,
        Done,
        End,
    }
    let sse_stream = stream::unfold(
        (rx, on_chunk, Some(final_chunk), Next::Chunk),
        |(mut rx, mut on_chunk, mut final_chunk, next)| async move {
            let (event, next) = match next {
                Next::Chunk => match rx.recv().await {
                    Some(Ok(chunk)) => match chunk.finish_reason {
                        Some(reason) => ((final_chunk.take()?)(reason), Next::Done),
                        None => (on_chunk(chunk), Next::Chunk),
                    },
                    Some(Err(message)) => (error_event(message), Next::End),
                    None => ((final_chunk.take()?)(FinishReason::Stop), Next::Done),
                },
                Next::Done => (Event::default().data("[DONE]"), Next::End),
                Next::End => return None,
            };
            Some((event, (rx, on_chunk, final_chunk, next)))
        },
    )
    .map(Ok::<_, Infallible>);

    Sse::new(sse_stream)
        .keep_alive(
            axum::response::sse::KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response()
}

/// The error body of a failed request, as an SSE event.
fn error_event(message: String) -> Event {
    let body = ErrorResponse {
        error: ErrorDetail {
            message,
            error_type: "api_error".to_string(),
            code: None,
        },
    };
    Event::default().data(serde_json::to_string(&body).unwrap_or_default())
}

/// Convert a protocol `Response::Error` into an `ApiError`.
///
/// Shared by all streaming endpoints that call `handle_*_streaming` methods
/// which return `Result<_, Response>`.
pub(super) fn protocol_err_to_api(
    resp: crate::daemon::protocol::Response,
) -> super::error::ApiError {
    if let crate::daemon::protocol::Response::Error { message, .. } = resp {
        super::error::ApiError::new(message)
    } else {
        super::error::ApiError::new("Failed to start streaming")
    }
}

pub(super) use crate::daemon::protocol::format_size;

pub(super) fn model_config_from_modelfile(
    modelfile: &crate::modelfile::Modelfile,
) -> crate::daemon::models::ModelConfig {
    let mut stop_sequences = modelfile.stop_sequences.clone();
    if stop_sequences.is_empty() {
        if let Some(stop) = modelfile.stop() {
            stop_sequences = stop;
        }
    }

    crate::daemon::models::ModelConfig {
        stop_sequences,
        system_prompt: modelfile.system.clone(),
        temperature: modelfile.temperature().map(|v| v as f32),
        top_p: modelfile.top_p().map(|v| v as f32),
        top_k: modelfile.top_k().and_then(|v| i32::try_from(v).ok()),
        context_size: modelfile.num_ctx().and_then(|v| u32::try_from(v).ok()),
    }
}

//! Ollama-compatible REST API endpoints
//!
//! Provides Ollama-native endpoints that use NDJSON streaming
//! (newline-delimited JSON) instead of SSE, matching Ollama's API format.

use axum::{
    async_trait,
    body::{Body, Bytes},
    extract::{FromRequest, Json, Request, State},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Router,
};
use futures::stream::StreamExt as _;
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use tokio_stream::wrappers::ReceiverStream;

use super::openai::AppState;
use super::server::Daemon;

// ============================================================================
// Request/Response types
// ============================================================================

#[derive(Debug, Deserialize)]
pub struct OllamaGenerateRequest {
    pub model: String,
    pub prompt: String,
    #[serde(default)]
    pub stream: Option<bool>,
    #[serde(default)]
    pub options: Option<OllamaOptions>,
}

#[derive(Debug, Deserialize)]
pub struct OllamaChatRequest {
    pub model: String,
    pub messages: Vec<OllamaChatMessage>,
    #[serde(default)]
    pub stream: Option<bool>,
    #[serde(default)]
    pub options: Option<OllamaOptions>,
    /// `"json"` for any JSON object, or a JSON schema the reply must match.
    #[serde(default)]
    pub format: Option<serde_json::Value>,
    /// Tools the model may call (same shape as OpenAI's `tools`).
    #[serde(default)]
    pub tools: Option<Vec<crate::daemon::protocol::Tool>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OllamaChatMessage {
    pub role: String,
    /// Optional on input: an assistant message with `tool_calls` may have none.
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<OllamaToolCall>>,
    /// Name of the tool a `role: "tool"` message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

/// A tool call in Ollama's shape: `arguments` is a JSON object, not a string.
#[derive(Debug, Serialize, Deserialize)]
pub struct OllamaToolCall {
    pub function: OllamaFunctionCall,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OllamaFunctionCall {
    pub name: String,
    #[serde(default)]
    pub arguments: serde_json::Value,
}

#[derive(Debug, Deserialize, Default)]
pub struct OllamaOptions {
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_k: Option<i32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub num_predict: Option<i32>,
    #[serde(default)]
    pub seed: Option<u32>,
    #[serde(default)]
    pub repeat_penalty: Option<f32>,
}

#[derive(Debug, Serialize)]
pub struct OllamaGenerateResponse {
    pub model: String,
    pub response: String,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_duration: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_duration: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_eval_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eval_count: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct OllamaChatResponse {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<OllamaChatMessage>,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_duration: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_eval_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eval_count: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct OllamaTagsResponse {
    pub models: Vec<OllamaModelInfo>,
}

#[derive(Debug, Serialize)]
pub struct OllamaModelInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OllamaShowResponse {
    pub modelfile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OllamaShowRequest {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct OllamaCopyRequest {
    pub source: String,
    pub destination: String,
}

#[derive(Debug, Deserialize)]
pub struct OllamaDeleteRequest {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct OllamaEmbeddingsRequest {
    pub model: String,
    pub prompt: String,
}

#[derive(Debug, Serialize)]
pub struct OllamaEmbeddingsResponse {
    pub embedding: Vec<f32>,
}

#[derive(Debug, Serialize)]
pub struct OllamaPsResponse {
    pub models: Vec<OllamaRunningModel>,
}

#[derive(Debug, Serialize)]
pub struct OllamaRunningModel {
    pub name: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OllamaVersionResponse {
    pub version: String,
}

// ============================================================================
// Request body extractor
// ============================================================================

/// JSON request body, read whatever the `Content-Type` header says.
///
/// Ollama parses the body as JSON without looking at `Content-Type`, and
/// clients rely on that: `curl -d '{...}'` sends
/// `application/x-www-form-urlencoded`, and some SDKs send no header at all.
/// axum's `Json` extractor refuses both with 415, so the Ollama routes use
/// this instead. Invalid JSON gets a 400 with Ollama's `{"error": ...}` body.
pub struct OllamaJson<T>(pub T);

#[async_trait]
impl<T, S> FromRequest<S> for OllamaJson<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(IntoResponse::into_response)?;
        serde_json::from_slice(&bytes).map(OllamaJson).map_err(|e| {
            let resp = serde_json::json!({ "error": format!("invalid request body: {}", e) });
            (axum::http::StatusCode::BAD_REQUEST, Json(resp)).into_response()
        })
    }
}

// ============================================================================
// Router
// ============================================================================

/// Create the Ollama-compatible API router
pub fn create_ollama_router(daemon: Arc<Daemon>) -> Router {
    let mut router = Router::new()
        .route("/api/generate", post(ollama_generate))
        .route("/api/chat", post(ollama_chat))
        .route("/api/tags", get(ollama_tags))
        .route("/api/show", post(ollama_show))
        .route("/api/copy", post(ollama_copy))
        .route("/api/delete", delete(ollama_delete))
        .route("/api/embeddings", post(ollama_embeddings))
        .route("/api/ps", get(ollama_ps))
        .route("/api/version", get(ollama_version))
        .with_state(daemon.clone());

    if daemon.config.http.enforce_api_key {
        if let Some(api_key) = daemon.config.http.api_key.as_deref() {
            let auth = crate::daemon::openai::middleware::HttpAuthState {
                api_key: Arc::<str>::from(api_key),
            };
            router = router.layer(axum::middleware::from_fn_with_state(
                auth,
                crate::daemon::openai::middleware::require_api_key,
            ));
        }
    }

    if daemon.config.http.max_requests_per_second > 0 {
        let rate_limit_state = crate::daemon::openai::middleware::HttpRateLimitState {
            limit: daemon.config.http.max_requests_per_second,
            second: Arc::new(AtomicU64::new(
                crate::daemon::openai::types::unix_timestamp_secs(),
            )),
            count: Arc::new(AtomicU64::new(0)),
        };
        router = router.layer(axum::middleware::from_fn_with_state(
            rate_limit_state,
            crate::daemon::openai::middleware::enforce_rate_limit,
        ));
    }

    router
}

// ============================================================================
// Handlers
// ============================================================================

async fn ollama_generate(
    State(daemon): State<AppState>,
    OllamaJson(req): OllamaJson<OllamaGenerateRequest>,
) -> Response {
    let model_alias = req.model.clone();
    let max_tokens = req
        .options
        .as_ref()
        .and_then(|o| o.num_predict)
        .unwrap_or(128) as u32;

    let should_stream = req.stream.unwrap_or(false);

    let loaded = match daemon.models.get(Some(&model_alias)).await {
        Ok(m) => m,
        Err(_) => {
            let resp = serde_json::json!({
                "error": format!("model '{}' not found", req.model)
            });
            return (axum::http::StatusCode::NOT_FOUND, Json(resp)).into_response();
        }
    };

    let sampler_params = options_to_sampler_params(&req.options);
    let stop_sequences = loaded.config.stop_sequences.clone();

    if should_stream {
        let params = crate::daemon::protocol::CompletionParams {
            model: Some(model_alias.clone()),
            prompt: req.prompt,
            max_tokens,
            temperature: Some(sampler_params.temperature),
            top_p: Some(sampler_params.top_p),
            top_k: Some(sampler_params.top_k),
            frequency_penalty: Some(sampler_params.penalty_freq),
            presence_penalty: Some(sampler_params.penalty_present),
            stream: false,
            stop: stop_sequences,
        };

        match daemon.handle_completion_streaming(params).await {
            Ok((rx, prompt_tokens, _request_id, model_name)) => {
                let model_name = Arc::new(model_name);
                let model_alias = Arc::new(model_alias);
                let ndjson_body = futures::stream::unfold(
                    (
                        ReceiverStream::new(rx),
                        false,
                        model_name,
                        model_alias,
                        prompt_tokens,
                        0u32,
                    ),
                    |(
                        mut stream,
                        finished,
                        model_name,
                        model_alias,
                        prompt_tokens,
                        mut token_count,
                    )| async move {
                        if finished {
                            return None;
                        }
                        if let Some(chunk) = stream.next().await {
                            token_count += 1;
                            let resp = OllamaGenerateResponse {
                                model: model_name.to_string(),
                                response: chunk.delta,
                                done: false,
                                total_duration: None,
                                load_duration: None,
                                prompt_eval_count: Some(prompt_tokens),
                                eval_count: None,
                            };
                            Some((
                                format!("{}\n", serde_json::to_string(&resp).unwrap_or_default()),
                                (
                                    stream,
                                    false,
                                    model_name,
                                    model_alias,
                                    prompt_tokens,
                                    token_count,
                                ),
                            ))
                        } else {
                            let final_resp = OllamaGenerateResponse {
                                model: model_alias.to_string(),
                                response: String::new(),
                                done: true,
                                total_duration: None,
                                load_duration: None,
                                prompt_eval_count: Some(prompt_tokens),
                                eval_count: Some(token_count),
                            };
                            Some((
                                format!(
                                    "{}\n",
                                    serde_json::to_string(&final_resp).unwrap_or_default()
                                ),
                                (
                                    stream,
                                    true,
                                    model_name,
                                    model_alias,
                                    prompt_tokens,
                                    token_count,
                                ),
                            ))
                        }
                    },
                )
                .map(Ok::<_, std::convert::Infallible>);

                return Response::builder()
                    .header("content-type", "application/x-ndjson")
                    .body(Body::from_stream(ndjson_body))
                    .unwrap()
                    .into_response();
            }
            Err(e) => {
                let error_msg =
                    if let crate::daemon::protocol::Response::Error { message, .. } = e {
                        message
                    } else {
                        "unknown error".to_string()
                    };
                let resp = serde_json::json!({"error": format!("streaming error: {}", error_msg)});
                return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
            }
        }
    }

    // Non-streaming path: use daemon.generate_text() for accurate token counts
    let start = std::time::Instant::now();

    let result = match daemon
        .generate_text(
            &loaded,
            &req.prompt,
            max_tokens,
            sampler_params,
            &stop_sequences,
            None,
            false,
            None,
        )
        .await
    {
        Ok((text, prompt_tokens, completion_tokens, _timings, _new_cached, _seq_state)) => {
            let elapsed = start.elapsed();
            OllamaGenerateResponse {
                model: model_alias,
                response: text,
                done: true,
                total_duration: Some(elapsed.as_nanos() as u64),
                load_duration: Some(0),
                prompt_eval_count: Some(prompt_tokens),
                eval_count: Some(completion_tokens),
            }
        }
        Err(e) => {
            let resp = serde_json::json!({"error": format!("generation error: {}", e)});
            return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
        }
    };

    Json(result).into_response()
}

async fn ollama_chat(
    State(daemon): State<AppState>,
    OllamaJson(req): OllamaJson<OllamaChatRequest>,
) -> Response {
    let model_alias = req.model.clone();
    let max_tokens = req
        .options
        .as_ref()
        .and_then(|o| o.num_predict)
        .unwrap_or(128) as u32;

    let should_stream = req.stream.unwrap_or(false);

    let loaded = match daemon.models.get(Some(&model_alias)).await {
        Ok(m) => m,
        Err(_) => {
            let resp = serde_json::json!({
                "error": format!("model '{}' not found", req.model)
            });
            return (axum::http::StatusCode::NOT_FOUND, Json(resp)).into_response();
        }
    };

    // `tools` and `format` go through the same path as the OpenAI route:
    // the model's own chat template (which describes the tools), a grammar
    // for `format`, and llama.cpp's per-model tool-call parser.
    let has_tools = req.tools.as_ref().is_some_and(|t| !t.is_empty());
    let response_format = match ollama_format_to_response_format(req.format.as_ref()) {
        Ok(f) => f,
        Err(msg) => {
            let resp = serde_json::json!({ "error": msg });
            return (axum::http::StatusCode::BAD_REQUEST, Json(resp)).into_response();
        }
    };
    if has_tools || response_format.is_some() {
        return ollama_chat_structured(daemon, req, response_format, max_tokens, should_stream)
            .await;
    }

    let sampler_params = options_to_sampler_params(&req.options);
    let stop_sequences = loaded.config.stop_sequences.clone();

    // Format messages as prompt using chat template
    let model = loaded.model.clone();
    let msg_tuples: Vec<(&str, &str)> = req
        .messages
        .iter()
        .map(|m| (m.role.as_str(), m.content.as_str()))
        .collect();

    let prompt = match model.apply_chat_template(None, &msg_tuples, true) {
        Ok(p) => p,
        Err(_) => {
            req.messages
                .iter()
                .map(|m| format!("{}: {}", m.role, m.content))
                .collect::<Vec<_>>()
                .join("\n")
                + "\nassistant: "
        }
    };

    if should_stream {
        let params = crate::daemon::protocol::CompletionParams {
            model: Some(model_alias.clone()),
            prompt,
            max_tokens,
            temperature: Some(sampler_params.temperature),
            top_p: Some(sampler_params.top_p),
            top_k: Some(sampler_params.top_k),
            frequency_penalty: Some(sampler_params.penalty_freq),
            presence_penalty: Some(sampler_params.penalty_present),
            stream: false,
            stop: stop_sequences,
        };

        match daemon.handle_completion_streaming(params).await {
            Ok((rx, prompt_tokens, _request_id, model_name)) => {
                let model_name = Arc::new(model_name);
                let model_alias = Arc::new(model_alias);
                let ndjson_body = futures::stream::unfold(
                    (
                        ReceiverStream::new(rx),
                        false,
                        model_name,
                        model_alias,
                        prompt_tokens,
                        0u32,
                    ),
                    |(
                        mut stream,
                        finished,
                        model_name,
                        model_alias,
                        prompt_tokens,
                        mut token_count,
                    )| async move {
                        if finished {
                            return None;
                        }
                        if let Some(chunk) = stream.next().await {
                            token_count += 1;
                            let resp = OllamaChatResponse {
                                model: model_name.to_string(),
                                message: Some(OllamaChatMessage {
                                    role: "assistant".to_string(),
                                    content: chunk.delta,
                                    tool_calls: None,
                                    tool_name: None,
                                }),
                                done: false,
                                total_duration: None,
                                prompt_eval_count: Some(prompt_tokens),
                                eval_count: None,
                            };
                            Some((
                                format!("{}\n", serde_json::to_string(&resp).unwrap_or_default()),
                                (
                                    stream,
                                    false,
                                    model_name,
                                    model_alias,
                                    prompt_tokens,
                                    token_count,
                                ),
                            ))
                        } else {
                            let final_resp = OllamaChatResponse {
                                model: model_alias.to_string(),
                                message: Some(OllamaChatMessage {
                                    role: "assistant".to_string(),
                                    content: String::new(),
                                    tool_calls: None,
                                    tool_name: None,
                                }),
                                done: true,
                                total_duration: None,
                                prompt_eval_count: Some(prompt_tokens),
                                eval_count: Some(token_count),
                            };
                            Some((
                                format!(
                                    "{}\n",
                                    serde_json::to_string(&final_resp).unwrap_or_default()
                                ),
                                (
                                    stream,
                                    true,
                                    model_name,
                                    model_alias,
                                    prompt_tokens,
                                    token_count,
                                ),
                            ))
                        }
                    },
                )
                .map(Ok::<_, std::convert::Infallible>);

                return Response::builder()
                    .header("content-type", "application/x-ndjson")
                    .body(Body::from_stream(ndjson_body))
                    .unwrap()
                    .into_response();
            }
            Err(e) => {
                let error_msg =
                    if let crate::daemon::protocol::Response::Error { message, .. } = e {
                        message
                    } else {
                        "unknown error".to_string()
                    };
                let resp = serde_json::json!({"error": format!("streaming error: {}", error_msg)});
                return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
            }
        }
    }

    // Non-streaming path: use daemon.generate_text() for accurate token counts
    let start = std::time::Instant::now();

    let result = match daemon
        .generate_text(
            &loaded,
            &prompt,
            max_tokens,
            sampler_params,
            &stop_sequences,
            None,
            false,
            None,
        )
        .await
    {
        Ok((text, prompt_tokens, completion_tokens, _timings, _new_cached, _seq_state)) => {
            let elapsed = start.elapsed();
            OllamaChatResponse {
                model: model_alias,
                message: Some(OllamaChatMessage {
                    role: "assistant".to_string(),
                    content: text,
                    tool_calls: None,
                    tool_name: None,
                }),
                done: true,
                total_duration: Some(elapsed.as_nanos() as u64),
                prompt_eval_count: Some(prompt_tokens),
                eval_count: Some(completion_tokens),
            }
        }
        Err(e) => {
            let resp = serde_json::json!({"error": format!("generation error: {}", e)});
            return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
        }
    };

    Json(result).into_response()
}

/// Ollama's `format`: `"json"` (any JSON object) or a JSON schema.
fn ollama_format_to_response_format(
    format: Option<&serde_json::Value>,
) -> Result<Option<crate::daemon::protocol::ResponseFormat>, String> {
    use crate::daemon::protocol::{JsonSchemaSpec, ResponseFormat};
    match format {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) if s.is_empty() => Ok(None),
        Some(serde_json::Value::String(s)) if s == "json" => Ok(Some(ResponseFormat::JsonObject)),
        Some(schema @ serde_json::Value::Object(_)) => Ok(Some(ResponseFormat::JsonSchema {
            json_schema: JsonSchemaSpec {
                name: "format".to_string(),
                schema: schema.clone(),
                strict: true,
            },
        })),
        Some(other) => Err(format!(
            "invalid format {}: expected \"json\" or a JSON schema object",
            other
        )),
    }
}

/// Ollama chat messages to OpenAI-style messages for the chat pipeline.
fn ollama_messages_to_chat(
    messages: Vec<OllamaChatMessage>,
) -> Vec<crate::daemon::protocol::ChatMessage> {
    use crate::daemon::protocol::{ChatMessage, FunctionCall, MessageContent, ToolCall};
    messages
        .into_iter()
        .map(|m| ChatMessage {
            role: m.role,
            content: MessageContent::Text(m.content),
            name: m.tool_name,
            tool_calls: m.tool_calls.map(|calls| {
                calls
                    .into_iter()
                    .enumerate()
                    .map(|(i, c)| ToolCall {
                        id: format!("call_{}", i),
                        call_type: "function".to_string(),
                        function: FunctionCall {
                            name: c.function.name,
                            arguments: match c.function.arguments {
                                serde_json::Value::String(s) => s,
                                serde_json::Value::Null => "{}".to_string(),
                                v => v.to_string(),
                            },
                        },
                    })
                    .collect()
            }),
            tool_call_id: None,
        })
        .collect()
}

/// OpenAI-style tool calls to Ollama's shape (`arguments` as an object).
fn chat_tool_calls_to_ollama(
    calls: Option<Vec<crate::daemon::protocol::ToolCall>>,
) -> Option<Vec<OllamaToolCall>> {
    let calls: Vec<OllamaToolCall> = calls?
        .into_iter()
        .map(|c| OllamaToolCall {
            function: OllamaFunctionCall {
                arguments: serde_json::from_str(&c.function.arguments)
                    .unwrap_or(serde_json::Value::String(c.function.arguments)),
                name: c.function.name,
            },
        })
        .collect();
    (!calls.is_empty()).then_some(calls)
}

/// `/api/chat` with `tools` and/or `format`. The reply is generated in full
/// (tool calls can only be parsed from the complete text); with streaming on,
/// it is sent as one message chunk followed by the final `done` chunk.
async fn ollama_chat_structured(
    daemon: AppState,
    req: OllamaChatRequest,
    response_format: Option<crate::daemon::protocol::ResponseFormat>,
    max_tokens: u32,
    should_stream: bool,
) -> Response {
    let opts = req.options.as_ref();
    let params = crate::daemon::protocol::ChatCompletionParams {
        model: Some(req.model.clone()),
        messages: ollama_messages_to_chat(req.messages),
        max_tokens,
        temperature: opts.and_then(|o| o.temperature),
        top_p: opts.and_then(|o| o.top_p),
        top_k: opts.and_then(|o| o.top_k),
        frequency_penalty: None,
        presence_penalty: None,
        stream: false,
        stop: Vec::new(),
        response_format,
        tools: req.tools,
        tool_choice: None,
        thinking: None,
        session: None,
        session_keep_turns: None,
    };

    let start = std::time::Instant::now();
    let resp = match daemon.handle_chat_completion(params).await {
        crate::daemon::protocol::Response::ChatCompletion(resp) => resp,
        crate::daemon::protocol::Response::Error { message, .. } => {
            let resp = serde_json::json!({ "error": message });
            return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
        }
        _ => {
            let resp = serde_json::json!({ "error": "unexpected response" });
            return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
        }
    };
    let elapsed = start.elapsed();

    let Some(choice) = resp.choices.into_iter().next() else {
        let resp = serde_json::json!({ "error": "no reply generated" });
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response();
    };
    let message = OllamaChatMessage {
        role: "assistant".to_string(),
        content: choice.message.content.text(),
        tool_calls: chat_tool_calls_to_ollama(choice.message.tool_calls),
        tool_name: None,
    };

    if !should_stream {
        return Json(OllamaChatResponse {
            model: req.model,
            message: Some(message),
            done: true,
            total_duration: Some(elapsed.as_nanos() as u64),
            prompt_eval_count: Some(resp.usage.prompt_tokens),
            eval_count: Some(resp.usage.completion_tokens),
        })
        .into_response();
    }

    let chunk = OllamaChatResponse {
        model: req.model.clone(),
        message: Some(message),
        done: false,
        total_duration: None,
        prompt_eval_count: None,
        eval_count: None,
    };
    let last = OllamaChatResponse {
        model: req.model,
        message: Some(OllamaChatMessage {
            role: "assistant".to_string(),
            content: String::new(),
            tool_calls: None,
            tool_name: None,
        }),
        done: true,
        total_duration: Some(elapsed.as_nanos() as u64),
        prompt_eval_count: Some(resp.usage.prompt_tokens),
        eval_count: Some(resp.usage.completion_tokens),
    };
    let body = format!(
        "{}\n{}\n",
        serde_json::to_string(&chunk).unwrap_or_default(),
        serde_json::to_string(&last).unwrap_or_default()
    );
    Response::builder()
        .header("content-type", "application/x-ndjson")
        .body(Body::from(body))
        .unwrap()
        .into_response()
}

async fn ollama_tags(State(daemon): State<AppState>) -> impl IntoResponse {
    let models_info = daemon.models.list();
    let models: Vec<OllamaModelInfo> = tokio::task::spawn_blocking(move || {
        models_info
            .into_iter()
            .map(|(alias, info, _, _)| {
                let file_size = std::fs::metadata(&info.path)
                    .map(|m| m.len())
                    .unwrap_or(info.parameters);
                OllamaModelInfo {
                    name: alias,
                    size: Some(file_size),
                    digest: None,
                    modified_at: None,
                }
            })
            .collect()
    })
    .await
    .unwrap_or_default();

    Json(OllamaTagsResponse { models })
}

async fn ollama_show(
    State(daemon): State<AppState>,
    OllamaJson(req): OllamaJson<OllamaShowRequest>,
) -> impl IntoResponse {
    match daemon.models.get(Some(&req.name)).await {
        Ok(loaded) => {
            let desc = loaded.model.desc();
            Json(OllamaShowResponse {
                modelfile: format!("# Modelfile for {}\nFROM {}", req.name, desc),
                parameters: Some(desc),
                template: None,
            })
            .into_response()
        }
        Err(_) => {
            let resp = serde_json::json!({"error": format!("model '{}' not found", req.name)});
            (axum::http::StatusCode::NOT_FOUND, Json(resp)).into_response()
        }
    }
}

async fn ollama_copy(
    State(daemon): State<AppState>,
    OllamaJson(req): OllamaJson<OllamaCopyRequest>,
) -> impl IntoResponse {
    let source_model = match daemon.models.get(Some(&req.source)).await {
        Ok(m) => m,
        Err(_) => {
            let resp = serde_json::json!({
                "error": format!("model '{}' not found", req.source)
            });
            return (axum::http::StatusCode::NOT_FOUND, Json(resp)).into_response();
        }
    };

    let source_info = &source_model.info;
    let source_path = source_info.path.clone();
    let source_config = source_model.config.clone();

    let mut load_config =
        crate::daemon::models::ModelLoadConfig::new(&req.destination, source_path);
    load_config.gpu_layers = source_info.gpu_layers;
    load_config.context_size = source_info.context_size;
    load_config.model_config = Some(source_config);

    match daemon.models.load(load_config).await {
        Ok(_) => {
            let resp = serde_json::json!({
                "status": format!("copied {} to {}", req.source, req.destination)
            });
            Json(resp).into_response()
        }
        Err(e) => {
            let resp = serde_json::json!({
                "error": format!("failed to copy model: {}", e)
            });
            (axum::http::StatusCode::INTERNAL_SERVER_ERROR, Json(resp)).into_response()
        }
    }
}

async fn ollama_delete(
    State(daemon): State<AppState>,
    OllamaJson(req): OllamaJson<OllamaDeleteRequest>,
) -> Response {
    // Unload from memory first (not found is acceptable)
    let model_alias = req.name.clone();
    match daemon.models.unload(&model_alias).await {
        Ok(_) => {
            let resp = serde_json::json!({
                "status": format!("deleted {}", req.name)
            });
            Json(resp).into_response()
        }
        Err(e) => {
            let resp = serde_json::json!({
                "error": format!("failed to delete model: {}", e)
            });
            (axum::http::StatusCode::NOT_FOUND, Json(resp)).into_response()
        }
    }
}

async fn ollama_embeddings(
    State(daemon): State<AppState>,
    OllamaJson(req): OllamaJson<OllamaEmbeddingsRequest>,
) -> impl IntoResponse {
    match daemon.models.get(Some(&req.model)).await {
        Ok(loaded) => {
            let model = loaded.model.clone();
            let mut ctx = loaded.acquire_context().await;

            let result =
                tokio::task::block_in_place(|| -> Result<Vec<f32>, crate::MullamaError> {
                    let tokens = model.tokenize(&req.prompt, true, false)?;
                    ctx.decode(&tokens)?;
                    ctx.get_embeddings().map(|emb| emb.to_vec()).ok_or_else(|| {
                        crate::MullamaError::OperationFailed(
                            "embeddings not available for this model".to_string(),
                        )
                    })
                });

            match result {
                Ok(embedding) => Json(OllamaEmbeddingsResponse { embedding }).into_response(),
                Err(e) => {
                    let resp = serde_json::json!({"error": e.to_string()});
                    (axum::http::StatusCode::BAD_REQUEST, Json(resp)).into_response()
                }
            }
        }
        Err(_) => {
            let resp = serde_json::json!({"error": format!("model '{}' not found", req.model)});
            (axum::http::StatusCode::NOT_FOUND, Json(resp)).into_response()
        }
    }
}

async fn ollama_ps(State(daemon): State<AppState>) -> impl IntoResponse {
    let models_info = daemon.models.list();
    let models: Vec<OllamaRunningModel> = tokio::task::spawn_blocking(move || {
        models_info
            .into_iter()
            .map(|(alias, info, _, _)| {
                let vram_size = std::fs::metadata(&info.path)
                    .map(|m| m.len())
                    .unwrap_or(info.parameters);
                OllamaRunningModel {
                    name: alias,
                    size: vram_size,
                    digest: None,
                    expires_at: None,
                }
            })
            .collect()
    })
    .await
    .unwrap_or_default();

    Json(OllamaPsResponse { models })
}

async fn ollama_version() -> impl IntoResponse {
    Json(OllamaVersionResponse {
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

// ============================================================================
// Helpers
// ============================================================================

fn options_to_sampler_params(options: &Option<OllamaOptions>) -> crate::SamplerParams {
    let mut params = crate::SamplerParams::default();
    if let Some(opts) = options {
        if let Some(temp) = opts.temperature {
            params.temperature = temp;
        }
        if let Some(top_k) = opts.top_k {
            params.top_k = top_k;
        }
        if let Some(top_p) = opts.top_p {
            params.top_p = top_p;
        }
        if let Some(seed) = opts.seed {
            params.seed = seed;
        }
        if let Some(repeat_penalty) = opts.repeat_penalty {
            params.penalty_repeat = repeat_penalty;
        }
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{header, Request as HttpRequest, StatusCode};

    /// Run the extractor on a request and return the parsed name, or the
    /// rejection's status and body.
    async fn send(content_type: Option<&str>, body: &str) -> (StatusCode, String) {
        let mut builder = HttpRequest::builder().method("POST").uri("/api/show");
        if let Some(ct) = content_type {
            builder = builder.header(header::CONTENT_TYPE, ct);
        }
        let req = builder.body(Body::from(body.to_string())).unwrap();
        match OllamaJson::<OllamaShowRequest>::from_request(req, &()).await {
            Ok(OllamaJson(r)) => (StatusCode::OK, r.name),
            Err(resp) => {
                let status = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    }

    #[test]
    fn format_maps_to_response_format() {
        use crate::daemon::protocol::ResponseFormat;
        assert!(ollama_format_to_response_format(None).unwrap().is_none());
        assert!(
            ollama_format_to_response_format(Some(&serde_json::json!("")))
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            ollama_format_to_response_format(Some(&serde_json::json!("json"))).unwrap(),
            Some(ResponseFormat::JsonObject)
        ));
        let schema = serde_json::json!({"type": "object", "properties": {"a": {"type": "string"}}});
        match ollama_format_to_response_format(Some(&schema)).unwrap() {
            Some(ResponseFormat::JsonSchema { json_schema }) => {
                assert_eq!(json_schema.schema, schema)
            }
            other => panic!("unexpected {:?}", other),
        }
        assert!(ollama_format_to_response_format(Some(&serde_json::json!("xml"))).is_err());
        assert!(ollama_format_to_response_format(Some(&serde_json::json!(3))).is_err());
    }

    #[test]
    fn chat_request_accepts_tools_and_tool_messages() {
        let req: OllamaChatRequest = serde_json::from_value(serde_json::json!({
            "model": "m",
            "messages": [
                {"role": "user", "content": "weather in Paris?"},
                {"role": "assistant", "tool_calls": [
                    {"function": {"name": "get_weather", "arguments": {"city": "Paris"}}}
                ]},
                {"role": "tool", "content": "18C", "tool_name": "get_weather"}
            ],
            "tools": [{"type": "function", "function": {
                "name": "get_weather",
                "description": "Weather for a city",
                "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}
            }}],
            "format": "json"
        }))
        .unwrap();
        assert_eq!(req.tools.as_ref().unwrap().len(), 1);
        let msgs = ollama_messages_to_chat(req.messages);
        assert_eq!(msgs[1].content.text(), "");
        let call = &msgs[1].tool_calls.as_ref().unwrap()[0];
        assert_eq!(call.function.name, "get_weather");
        let args: serde_json::Value = serde_json::from_str(&call.function.arguments).unwrap();
        assert_eq!(args, serde_json::json!({"city": "Paris"}));
        assert_eq!(msgs[2].role, "tool");
        assert_eq!(msgs[2].name.as_deref(), Some("get_weather"));
    }

    #[test]
    fn tool_calls_go_back_with_object_arguments() {
        use crate::daemon::protocol::{FunctionCall, ToolCall};
        let calls = chat_tool_calls_to_ollama(Some(vec![ToolCall {
            id: "call_1".to_string(),
            call_type: "function".to_string(),
            function: FunctionCall {
                name: "get_weather".to_string(),
                arguments: r#"{"city":"Paris"}"#.to_string(),
            },
        }]))
        .unwrap();
        let v = serde_json::to_value(&calls).unwrap();
        assert_eq!(
            v,
            serde_json::json!([{"function": {"name": "get_weather", "arguments": {"city": "Paris"}}}])
        );
        assert!(chat_tool_calls_to_ollama(Some(Vec::new())).is_none());
        assert!(chat_tool_calls_to_ollama(None).is_none());
    }

    #[tokio::test]
    async fn body_is_parsed_whatever_the_content_type() {
        let body = r#"{"name":"llama3.2:1b"}"#;
        for ct in [
            Some("application/json"),
            Some("application/x-www-form-urlencoded"), // curl -d
            Some("text/plain"),
            None,
        ] {
            let (status, text) = send(ct, body).await;
            assert_eq!(status, StatusCode::OK, "content-type {:?}: {}", ct, text);
            assert_eq!(text, "llama3.2:1b");
        }
    }

    #[tokio::test]
    async fn invalid_json_is_a_400_with_an_error_field() {
        let (status, text) = send(None, "not json").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(v["error"]
            .as_str()
            .unwrap()
            .contains("invalid request body"));

        let (status, _) = send(Some("application/json"), r#"{"other":1}"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}

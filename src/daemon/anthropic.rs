//! Anthropic-compatible API
//!
//! Provides REST endpoints compatible with the Anthropic Claude API specification.
//! This allows applications built for Claude to work with local models via Mullama.
//!
//! ## Endpoint
//!
//! ```text
//! POST /v1/messages
//! ```
//!
//! ## Example Request
//!
//! ```json
//! {
//!   "model": "llama3.2:1b",
//!   "max_tokens": 1024,
//!   "messages": [
//!     {"role": "user", "content": "Hello, Claude!"}
//!   ],
//!   "stream": false
//! }
//! ```
//!
//! ## Example Response
//!
//! ```json
//! {
//!   "id": "msg_01XFDUDYJgAACzvnptvVoYEL",
//!   "type": "message",
//!   "role": "assistant",
//!   "content": [
//!     {"type": "text", "text": "Hello! How can I help you today?"}
//!   ],
//!   "model": "llama3.2:1b",
//!   "stop_reason": "end_turn",
//!   "usage": {
//!     "input_tokens": 10,
//!     "output_tokens": 25
//!   }
//! }
//! ```

use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::{sse::Event, IntoResponse, Response, Sse},
};
use futures::stream::{self, Stream};
use futures::StreamExt as _;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::Receiver;

use super::models::RequestGuard;
use super::protocol::{
    ChatCompletionParams, ChatMessage, ErrorCode, FinishReason, FunctionCall, FunctionDefinition,
    Response as DaemonResponse, StreamChunk, StreamItem, Tool, ToolCall, ToolChoice,
    ToolChoiceFunction,
};
use super::server::Daemon;

/// Shared state for the HTTP server
pub type AppState = Arc<Daemon>;

use super::server::resolve_chat_stop_sequences;

fn apply_default_system_prompt(
    messages: Vec<ChatMessage>,
    system_prompt: Option<&str>,
) -> Vec<ChatMessage> {
    let Some(system_prompt) = system_prompt else {
        return messages;
    };
    if system_prompt.trim().is_empty() {
        return messages;
    }
    if messages
        .iter()
        .any(|m| m.role.eq_ignore_ascii_case("system"))
    {
        return messages;
    }

    let mut with_system = Vec::with_capacity(messages.len() + 1);
    with_system.push(ChatMessage {
        role: "system".to_string(),
        content: system_prompt.to_string().into(),
        name: None,
        tool_calls: None,
        tool_call_id: None,
    });
    with_system.extend(messages);
    with_system
}

// ==================== Request Types ====================

/// Anthropic Messages API request
#[derive(Debug, Deserialize)]
pub struct MessagesRequest {
    /// Model to use
    pub model: Option<String>,

    /// Maximum tokens to generate
    pub max_tokens: u32,

    /// Messages in the conversation
    pub messages: Vec<AnthropicMessage>,

    /// System prompt: a string or an array of text blocks (Claude Code sends
    /// blocks; fields such as `cache_control` are accepted and ignored)
    #[serde(default)]
    pub system: Option<SystemPrompt>,

    /// Whether to stream the response
    #[serde(default)]
    pub stream: bool,

    /// Temperature for sampling (0.0 to 1.0)
    #[serde(default)]
    pub temperature: Option<f32>,

    /// Top-p sampling
    #[serde(default)]
    pub top_p: Option<f32>,

    /// Top-k sampling
    #[serde(default)]
    pub top_k: Option<i32>,

    /// Stop sequences
    #[serde(default)]
    pub stop_sequences: Option<Vec<String>>,

    /// Metadata (ignored but accepted for compatibility)
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,

    /// Tools the model may call
    #[serde(default)]
    pub tools: Option<Vec<AnthropicTool>>,

    /// How the model should use the tools
    #[serde(default)]
    pub tool_choice: Option<AnthropicToolChoice>,
}

/// `system` as sent by Anthropic clients: a plain string or text blocks
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum SystemPrompt {
    Text(String),
    Blocks(Vec<SystemBlock>),
}

/// One block of an array `system` prompt (only the text is used)
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SystemBlock {
    pub text: String,
}

impl SystemPrompt {
    /// The prompt text; blocks are joined with a blank line
    pub fn text(&self) -> String {
        match self {
            SystemPrompt::Text(s) => s.clone(),
            SystemPrompt::Blocks(blocks) => blocks
                .iter()
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
        }
    }
}

/// A client tool definition (`name`, `description`, `input_schema`)
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnthropicTool {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub input_schema: Option<serde_json::Value>,
}

/// `tool_choice`: `auto`, `any`, `tool` (with a name) or `none`.
/// `disable_parallel_tool_use` is accepted and ignored.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnthropicToolChoice {
    Auto {
        #[serde(default)]
        disable_parallel_tool_use: Option<bool>,
    },
    Any {
        #[serde(default)]
        disable_parallel_tool_use: Option<bool>,
    },
    Tool {
        name: String,
        #[serde(default)]
        disable_parallel_tool_use: Option<bool>,
    },
    None,
}

impl AnthropicTool {
    fn to_tool(&self) -> Tool {
        Tool {
            tool_type: "function".to_string(),
            function: FunctionDefinition {
                name: self.name.clone(),
                description: self.description.clone(),
                parameters: self.input_schema.clone(),
                strict: false,
            },
        }
    }
}

impl AnthropicToolChoice {
    /// The equivalent OpenAI-side choice (`any` → `required`, a named tool →
    /// a function choice)
    fn to_tool_choice(&self) -> ToolChoice {
        match self {
            AnthropicToolChoice::Auto { .. } => ToolChoice::Mode("auto".to_string()),
            AnthropicToolChoice::Any { .. } => ToolChoice::Mode("required".to_string()),
            AnthropicToolChoice::Tool { name, .. } => ToolChoice::Specific {
                choice_type: "function".to_string(),
                function: ToolChoiceFunction { name: name.clone() },
            },
            AnthropicToolChoice::None => ToolChoice::Mode("none".to_string()),
        }
    }
}

/// A message in the Anthropic format
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnthropicMessage {
    /// Role: "user" or "assistant"
    pub role: String,

    /// Content - can be string or array of content blocks
    pub content: MessageContent,
}

/// Message content - either a simple string or array of content blocks
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum MessageContent {
    /// Simple text string
    Text(String),

    /// Array of content blocks (for multimodal)
    Blocks(Vec<ContentBlock>),
}

impl MessageContent {
    /// Get the text content as a string
    pub fn as_text(&self) -> String {
        match self {
            MessageContent::Text(s) => s.clone(),
            MessageContent::Blocks(blocks) => blocks
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

/// A content block in a message
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ContentBlock {
    /// Text content
    #[serde(rename = "text")]
    Text { text: String },

    /// Image content (base64 encoded)
    #[serde(rename = "image")]
    Image { source: ImageSource },

    /// Tool use block (for function calling)
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    /// Tool result block
    #[serde(rename = "tool_result")]
    ToolResult {
        tool_use_id: String,
        /// A string or an array of content blocks (may be omitted)
        #[serde(default)]
        content: Option<ToolResultContent>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_error: Option<bool>,
    },
}

/// `tool_result.content`: a string or an array of content blocks
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ToolResultContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

impl ToolResultContent {
    /// The text the model sees (text blocks joined; other blocks dropped)
    pub fn text(&self) -> String {
        match self {
            ToolResultContent::Text(s) => s.clone(),
            ToolResultContent::Blocks(blocks) => blocks
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

/// Image source for multimodal messages
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ImageSource {
    #[serde(rename = "type")]
    pub source_type: String, // "base64"
    pub media_type: String, // "image/jpeg", "image/png", etc.
    pub data: String,       // base64-encoded image data
}

// ==================== Response Types ====================

/// Anthropic Messages API response
#[derive(Debug, Serialize)]
pub struct MessagesResponse {
    /// Unique message ID
    pub id: String,

    /// Object type (always "message")
    #[serde(rename = "type")]
    pub object_type: String,

    /// Role (always "assistant")
    pub role: String,

    /// Content blocks
    pub content: Vec<ResponseContentBlock>,

    /// Model used
    pub model: String,

    /// Stop reason
    pub stop_reason: Option<String>,

    /// Stop sequence that triggered stop (if any)
    pub stop_sequence: Option<String>,

    /// Token usage
    pub usage: AnthropicUsage,
}

/// Response content block
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum ResponseContentBlock {
    /// Text content
    #[serde(rename = "text")]
    Text { text: String },

    /// A tool call
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
}

/// Token usage in Anthropic format
#[derive(Debug, Clone, Serialize)]
pub struct AnthropicUsage {
    pub input_tokens: u32,
    pub output_tokens: u32,
}

/// Error response in Anthropic format
#[derive(Debug, Serialize)]
pub struct AnthropicError {
    #[serde(rename = "type")]
    pub error_type: String,
    pub error: AnthropicErrorDetail,
}

#[derive(Debug, Serialize)]
pub struct AnthropicErrorDetail {
    #[serde(rename = "type")]
    pub error_type: String,
    pub message: String,
}

// ==================== Streaming Types ====================

/// Streaming event types for Anthropic SSE
#[allow(dead_code)]
#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum StreamEvent {
    #[serde(rename = "message_start")]
    MessageStart { message: MessageStartData },

    #[serde(rename = "content_block_start")]
    ContentBlockStart {
        index: usize,
        content_block: ContentBlockStartData,
    },

    #[serde(rename = "content_block_delta")]
    ContentBlockDelta {
        index: usize,
        delta: ContentBlockDelta,
    },

    #[serde(rename = "content_block_stop")]
    ContentBlockStop { index: usize },

    #[serde(rename = "message_delta")]
    MessageDelta {
        delta: MessageDeltaData,
        usage: MessageDeltaUsage,
    },

    #[serde(rename = "message_stop")]
    MessageStop,

    #[serde(rename = "ping")]
    Ping,

    #[serde(rename = "error")]
    Error { error: AnthropicErrorDetail },
}

#[derive(Debug, Serialize)]
pub struct MessageStartData {
    pub id: String,
    #[serde(rename = "type")]
    pub object_type: String,
    pub role: String,
    pub content: Vec<serde_json::Value>,
    pub model: String,
    pub stop_reason: Option<String>,
    pub stop_sequence: Option<String>,
    pub usage: AnthropicUsage,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum ContentBlockStartData {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum ContentBlockDelta {
    #[serde(rename = "text_delta")]
    TextDelta { text: String },
    #[serde(rename = "input_json_delta")]
    InputJsonDelta { partial_json: String },
}

/// Usage in `message_delta`: only the output count, so clients keep the
/// `input_tokens` sent in `message_start`
#[derive(Debug, Serialize)]
pub struct MessageDeltaUsage {
    pub output_tokens: u32,
}

#[derive(Debug, Serialize)]
pub struct MessageDeltaData {
    pub stop_reason: Option<String>,
    pub stop_sequence: Option<String>,
}

// ==================== Handlers ====================

/// Handle POST /v1/messages
pub async fn messages_handler(
    State(daemon): State<AppState>,
    Json(request): Json<MessagesRequest>,
) -> Response {
    if wants_tools(&request) {
        return if request.stream {
            match handle_tool_messages_streaming(daemon, request).await {
                Ok(stream) => stream.into_response(),
                Err(e) => e.into_response(),
            }
        } else {
            match handle_tool_messages(daemon, request).await {
                Ok(response) => (StatusCode::OK, Json(response)).into_response(),
                Err(e) => e.into_response(),
            }
        };
    }
    if request.stream {
        match handle_messages_streaming(daemon, request).await {
            Ok(stream) => stream.into_response(),
            Err(e) => e.into_response(),
        }
    } else {
        match handle_messages(daemon, request).await {
            Ok(response) => (StatusCode::OK, Json(response)).into_response(),
            Err(e) => e.into_response(),
        }
    }
}

/// Handle non-streaming messages request
async fn handle_messages(
    daemon: Arc<Daemon>,
    request: MessagesRequest,
) -> Result<MessagesResponse, ApiError> {
    // Convert Anthropic messages to internal format
    let mut messages = convert_messages(&request)?;

    // Get stop sequences
    let stop = request.stop_sequences.unwrap_or_default();

    // Call the daemon
    let loaded = daemon
        .models
        .get(request.model.as_deref())
        .await
        .map_err(|e| ApiError::model_not_found(e.to_string()))?;
    let _guard = RequestGuard::new(loaded.clone());
    daemon.active_requests.fetch_add(1, Ordering::Relaxed);
    messages = apply_default_system_prompt(messages, loaded.config.system_prompt.as_deref());

    let model_alias = loaded.alias.clone();

    // Build prompt
    let prompt = daemon.build_chat_prompt(&loaded.model, &messages);

    let all_stops = resolve_chat_stop_sequences(&loaded, stop);
    let mut sampler_params = crate::SamplerParams::default();
    sampler_params.temperature = request
        .temperature
        .or(loaded.config.temperature)
        .unwrap_or(1.0);
    sampler_params.top_p = request
        .top_p
        .or(loaded.config.top_p)
        .unwrap_or(sampler_params.top_p);
    sampler_params.top_k = request
        .top_k
        .or(loaded.config.top_k)
        .unwrap_or(sampler_params.top_k);

    // Generate
    let result = daemon
        .generate_text(
            &loaded,
            &prompt,
            request.max_tokens,
            sampler_params,
            &all_stops,
            None, // Anthropic API doesn't support response_format yet
            false,
            None,
        )
        .await;
    daemon.active_requests.fetch_sub(1, Ordering::Relaxed);

    let result = result.map_err(|e| ApiError::generation_failed(e.to_string()))?;

    let (text, prompt_tokens, completion_tokens, _timings, _new_cached, _seq_state, finish_reason) =
        result;

    Ok(text_message_response(
        model_alias,
        text,
        prompt_tokens,
        completion_tokens,
        finish_reason,
    ))
}

fn text_message_response(
    model_alias: String,
    text: String,
    prompt_tokens: u32,
    completion_tokens: u32,
    finish_reason: FinishReason,
) -> MessagesResponse {
    MessagesResponse {
        id: generate_message_id(),
        object_type: "message".to_string(),
        role: "assistant".to_string(),
        content: vec![ResponseContentBlock::Text { text }],
        model: model_alias,
        stop_reason: Some(stop_reason(finish_reason == FinishReason::Length, false)),
        stop_sequence: None,
        usage: AnthropicUsage {
            input_tokens: prompt_tokens,
            output_tokens: completion_tokens,
        },
    }
}

/// Handle streaming messages request
async fn handle_messages_streaming(
    daemon: Arc<Daemon>,
    request: MessagesRequest,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {
    // Convert Anthropic messages to internal format
    let mut messages = convert_messages(&request)?;

    // Get stop sequences
    let stop = request.stop_sequences.unwrap_or_default();

    // Get model
    let loaded = daemon
        .models
        .get(request.model.as_deref())
        .await
        .map_err(|e| ApiError::model_not_found(e.to_string()))?;
    messages = apply_default_system_prompt(messages, loaded.config.system_prompt.as_deref());

    let model_alias = loaded.alias.clone();
    let message_id = generate_message_id();

    // Build prompt
    let prompt = daemon.build_chat_prompt(&loaded.model, &messages);

    let all_stops = resolve_chat_stop_sequences(&loaded, stop);
    let mut sampler_params = crate::SamplerParams::default();
    sampler_params.temperature = request
        .temperature
        .or(loaded.config.temperature)
        .unwrap_or(1.0);
    sampler_params.top_p = request
        .top_p
        .or(loaded.config.top_p)
        .unwrap_or(sampler_params.top_p);
    sampler_params.top_k = request
        .top_k
        .or(loaded.config.top_k)
        .unwrap_or(sampler_params.top_k);

    // Start streaming generation
    let (rx, prompt_tokens, _request_id) = daemon
        .generate_text_streaming(
            loaded,
            prompt,
            request.max_tokens,
            sampler_params,
            all_stops,
            None,
            false,
        )
        .await
        .map_err(|e| ApiError::generation_failed(e.to_string()))?;

    // Create the initial events
    let message_start = StreamEvent::MessageStart {
        message: MessageStartData {
            id: message_id.clone(),
            object_type: "message".to_string(),
            role: "assistant".to_string(),
            content: vec![],
            model: model_alias,
            stop_reason: None,
            stop_sequence: None,
            usage: AnthropicUsage {
                input_tokens: prompt_tokens,
                output_tokens: 0,
            },
        },
    };

    let content_block_start = StreamEvent::ContentBlockStart {
        index: 0,
        content_block: ContentBlockStartData::Text {
            text: String::new(),
        },
    };

    // Create the stream
    let initial_events = vec![
        Ok(Event::default().event("message_start").data(
            serde_json::to_string(&message_start)
                .unwrap_or_else(|e| format!(r#"{{"error":"{}"}}"#, e)),
        )),
        Ok(Event::default().event("content_block_start").data(
            serde_json::to_string(&content_block_start)
                .unwrap_or_else(|e| format!(r#"{{"error":"{}"}}"#, e)),
        )),
    ];

    let initial_stream = stream::iter(initial_events);

    let combined = initial_stream.chain(token_events(rx));

    Ok(Sse::new(combined).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("ping"),
    ))
}

// ==================== Helpers ====================

/// Convert Anthropic messages to internal ChatMessage format
fn convert_messages(request: &MessagesRequest) -> Result<Vec<ChatMessage>, ApiError> {
    let mut messages = Vec::new();

    // Add system message if provided
    if let Some(ref system) = request.system {
        messages.push(ChatMessage {
            role: "system".to_string(),
            content: system.text().into(),
            name: None,
            tool_calls: None,
            tool_call_id: None,
        });
    }

    // Convert each message
    for msg in &request.messages {
        messages.push(ChatMessage {
            role: msg.role.clone(),
            content: msg.content.as_text().into(),
            name: None,
            tool_calls: None,
            tool_call_id: None,
        });
    }

    Ok(messages)
}

// ==================== Tool use ====================

/// Whether the request goes through the tool-aware chat path: it has tools and
/// `tool_choice` is not `none`. Requests without tools keep the plain path.
fn wants_tools(request: &MessagesRequest) -> bool {
    let has_tools = request.tools.as_ref().is_some_and(|t| !t.is_empty());
    let disabled = matches!(request.tool_choice, Some(AnthropicToolChoice::None));
    has_tools && !disabled
}

/// Convert Anthropic messages to chat messages that keep tool calls:
/// assistant `tool_use` blocks become `tool_calls`, and user `tool_result`
/// blocks become `tool` messages (placed before the user's text, which is the
/// order chat templates expect).
fn convert_tool_messages(request: &MessagesRequest) -> Vec<ChatMessage> {
    let mut messages = Vec::new();
    if let Some(ref system) = request.system {
        messages.push(chat_message("system", system.text()));
    }
    for msg in &request.messages {
        let blocks = match &msg.content {
            MessageContent::Text(text) => {
                messages.push(chat_message(&msg.role, text.clone()));
                continue;
            }
            MessageContent::Blocks(blocks) => blocks,
        };
        let mut text = Vec::new();
        let mut tool_calls = Vec::new();
        let mut tool_results = Vec::new();
        for block in blocks {
            match block {
                ContentBlock::Text { text: t } => text.push(t.clone()),
                ContentBlock::ToolUse { id, name, input } => tool_calls.push(ToolCall {
                    id: id.clone(),
                    call_type: "function".to_string(),
                    function: FunctionCall {
                        name: name.clone(),
                        arguments: input.to_string(),
                    },
                }),
                ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                } => {
                    let mut body = content.as_ref().map(|c| c.text()).unwrap_or_default();
                    if *is_error == Some(true) {
                        body = format!("Error: {}", body);
                    }
                    let mut m = chat_message("tool", body);
                    m.tool_call_id = Some(tool_use_id.clone());
                    tool_results.push(m);
                }
                ContentBlock::Image { .. } => {}
            }
        }
        messages.extend(tool_results);
        if !tool_calls.is_empty() {
            let mut m = chat_message(&msg.role, text.join("\n"));
            m.tool_calls = Some(tool_calls);
            messages.push(m);
        } else if !text.is_empty() {
            messages.push(chat_message(&msg.role, text.join("\n")));
        }
    }
    messages
}

fn chat_message(role: &str, content: String) -> ChatMessage {
    ChatMessage {
        role: role.to_string(),
        content: content.into(),
        name: None,
        tool_calls: None,
        tool_call_id: None,
    }
}

/// The chat-completion request the tool path hands to the daemon.
/// `max_tokens` is capped at the server limit: the chat path rejects larger
/// values, while Anthropic clients (Claude Code sends 32000 or more) expect
/// generation to stop with `stop_reason: "max_tokens"`.
fn to_chat_params(
    request: &MessagesRequest,
    stream: bool,
    max_tokens_limit: u32,
) -> ChatCompletionParams {
    ChatCompletionParams {
        model: request.model.clone(),
        messages: convert_tool_messages(request),
        max_tokens: request.max_tokens.min(max_tokens_limit),
        temperature: request.temperature,
        top_p: request.top_p,
        top_k: request.top_k,
        frequency_penalty: None,
        presence_penalty: None,
        stream,
        stop: request.stop_sequences.clone().unwrap_or_default(),
        response_format: None,
        tools: request
            .tools
            .as_ref()
            .map(|tools| tools.iter().map(AnthropicTool::to_tool).collect()),
        tool_choice: request.tool_choice.as_ref().map(|c| c.to_tool_choice()),
        thinking: None,
        session: None,
        session_keep_turns: None,
    }
}

/// Tool arguments as a JSON value for `tool_use.input`. Anthropic requires an
/// object; anything else is wrapped so the client still gets valid JSON.
fn arguments_to_input(arguments: &str) -> serde_json::Value {
    match serde_json::from_str::<serde_json::Value>(arguments) {
        Ok(v @ serde_json::Value::Object(_)) => v,
        Ok(serde_json::Value::Null) if arguments.trim() == "null" => serde_json::json!({}),
        _ if arguments.trim().is_empty() => serde_json::json!({}),
        Ok(other) => serde_json::json!({ "value": other }),
        Err(_) => serde_json::json!({ "raw": arguments }),
    }
}

fn stop_reason(truncated: bool, has_tool_calls: bool) -> String {
    if truncated {
        "max_tokens"
    } else if has_tool_calls {
        "tool_use"
    } else {
        "end_turn"
    }
    .to_string()
}

/// Build the Anthropic response from the daemon's chat completion.
fn to_messages_response(
    resp: super::protocol::ChatCompletionResponse,
) -> Result<MessagesResponse, ApiError> {
    let choice = resp
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::generation_failed("no choice in the reply".to_string()))?;
    let mut content = Vec::new();
    let text = choice.message.content.text();
    if !text.is_empty() {
        content.push(ResponseContentBlock::Text { text });
    }
    let calls = choice.message.tool_calls.unwrap_or_default();
    let has_calls = !calls.is_empty();
    for call in calls {
        content.push(ResponseContentBlock::ToolUse {
            id: anthropic_tool_id(&call.id),
            name: call.function.name,
            input: arguments_to_input(&call.function.arguments),
        });
    }
    Ok(MessagesResponse {
        id: generate_message_id(),
        object_type: "message".to_string(),
        role: "assistant".to_string(),
        content,
        model: resp.model,
        stop_reason: Some(stop_reason(
            choice.finish_reason.as_deref() == Some("length"),
            has_calls,
        )),
        stop_sequence: None,
        usage: AnthropicUsage {
            input_tokens: resp.usage.prompt_tokens,
            output_tokens: resp.usage.completion_tokens,
        },
    })
}

/// Tool-use ids in Anthropic's `toolu_` shape (ids from the model or the
/// parser are kept when they already have it)
fn anthropic_tool_id(id: &str) -> String {
    if id.starts_with("toolu_") {
        id.to_string()
    } else {
        let tail: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let tail = tail.trim_start_matches("call");
        if tail.is_empty() {
            // No usable id from the parser: make one
            format!("toolu_{}", &generate_message_id()[4..])
        } else {
            format!("toolu_{}", tail)
        }
    }
}

/// Handle a non-streaming request with tools
async fn handle_tool_messages(
    daemon: Arc<Daemon>,
    request: MessagesRequest,
) -> Result<MessagesResponse, ApiError> {
    let params = to_chat_params(
        &request,
        false,
        daemon.config.resources.max_tokens_per_request,
    );
    match daemon.handle_chat_completion(params).await {
        DaemonResponse::ChatCompletion(resp) => to_messages_response(resp),
        DaemonResponse::Error { code, message, .. } => Err(ApiError::from_daemon(&code, message)),
        _ => Err(ApiError::generation_failed(
            "unexpected daemon response".to_string(),
        )),
    }
}

fn sse_event(name: &str, event: &StreamEvent) -> Event {
    Event::default()
        .event(name)
        .data(serde_json::to_string(event).unwrap_or_else(|e| format!(r#"{{"error":"{}"}}"#, e)))
}

/// The SSE events of a text reply after its opening ones: a delta per chunk,
/// then the closing events. If the generation fails, the stream ends with an
/// `error` event instead of the closing ones.
fn token_events(
    rx: Receiver<StreamItem>,
) -> impl Stream<Item = Result<Event, std::convert::Infallible>> {
    stream::unfold(Some((rx, 0u32)), |state| async move {
        let (mut rx, mut count) = state?;
        let (events, rx) = match rx.recv().await {
            Some(Ok(chunk)) if chunk.finish_reason.is_none() => {
                count += 1;
                let delta = StreamEvent::ContentBlockDelta {
                    index: 0,
                    delta: ContentBlockDelta::TextDelta { text: chunk.delta },
                };
                (
                    vec![sse_event("content_block_delta", &delta)],
                    Some((rx, count)),
                )
            }
            Some(Err(message)) => {
                let error = StreamEvent::Error {
                    error: AnthropicErrorDetail {
                        error_type: "api_error".to_string(),
                        message,
                    },
                };
                (vec![sse_event("error", &error)], None)
            }
            terminal => {
                let chunk = terminal.and_then(Result::ok);
                let reason = chunk
                    .as_ref()
                    .and_then(|c| c.finish_reason)
                    .unwrap_or(FinishReason::Stop);
                let output_tokens = chunk.and_then(|c| c.completion_tokens).unwrap_or(count);
                (
                    vec![
                        sse_event(
                            "content_block_stop",
                            &StreamEvent::ContentBlockStop { index: 0 },
                        ),
                        sse_event(
                            "message_delta",
                            &StreamEvent::MessageDelta {
                                delta: MessageDeltaData {
                                    stop_reason: Some(stop_reason(
                                        reason == FinishReason::Length,
                                        false,
                                    )),
                                    stop_sequence: None,
                                },
                                usage: MessageDeltaUsage { output_tokens },
                            },
                        ),
                        sse_event("message_stop", &StreamEvent::MessageStop),
                    ],
                    None,
                )
            }
        };
        Some((stream::iter(events.into_iter().map(Ok)), rx))
    })
    .flatten()
}

/// The SSE events for a tool-path reply. The tool path generates the whole
/// reply before streaming it, so each tool call's arguments are sent as a
/// single `input_json_delta` (clients concatenate `partial_json`).
fn tool_stream_events(chunks: Vec<StreamChunk>) -> Vec<(&'static str, StreamEvent)> {
    let mut events = Vec::new();
    let mut index = 0usize;
    let mut text_open = false;
    let mut has_calls = false;
    let mut finish_reason = FinishReason::Stop;
    let mut output_tokens = 0;
    for chunk in chunks {
        if let Some(reason) = chunk.finish_reason {
            finish_reason = reason;
            output_tokens = chunk.completion_tokens.unwrap_or(0);
            continue;
        }
        if !chunk.delta.is_empty() {
            if !text_open {
                events.push((
                    "content_block_start",
                    StreamEvent::ContentBlockStart {
                        index,
                        content_block: ContentBlockStartData::Text {
                            text: String::new(),
                        },
                    },
                ));
                text_open = true;
            }
            events.push((
                "content_block_delta",
                StreamEvent::ContentBlockDelta {
                    index,
                    delta: ContentBlockDelta::TextDelta { text: chunk.delta },
                },
            ));
        }
        for call in chunk.tool_calls.unwrap_or_default() {
            if text_open {
                events.push((
                    "content_block_stop",
                    StreamEvent::ContentBlockStop { index },
                ));
                text_open = false;
                index += 1;
            }
            let function = call.function.unwrap_or(super::protocol::FunctionCallDelta {
                name: None,
                arguments: None,
            });
            let arguments = function.arguments.unwrap_or_default();
            let input = arguments_to_input(&arguments);
            events.push((
                "content_block_start",
                StreamEvent::ContentBlockStart {
                    index,
                    content_block: ContentBlockStartData::ToolUse {
                        id: anthropic_tool_id(&call.id.unwrap_or_default()),
                        name: function.name.unwrap_or_default(),
                        input: serde_json::json!({}),
                    },
                },
            ));
            events.push((
                "content_block_delta",
                StreamEvent::ContentBlockDelta {
                    index,
                    delta: ContentBlockDelta::InputJsonDelta {
                        partial_json: input.to_string(),
                    },
                },
            ));
            events.push((
                "content_block_stop",
                StreamEvent::ContentBlockStop { index },
            ));
            index += 1;
            has_calls = true;
        }
    }
    if text_open {
        events.push((
            "content_block_stop",
            StreamEvent::ContentBlockStop { index },
        ));
    }
    events.push((
        "message_delta",
        StreamEvent::MessageDelta {
            delta: MessageDeltaData {
                stop_reason: Some(stop_reason(
                    finish_reason == FinishReason::Length,
                    has_calls,
                )),
                stop_sequence: None,
            },
            usage: MessageDeltaUsage { output_tokens },
        },
    ));
    events.push(("message_stop", StreamEvent::MessageStop));
    events
}

/// Handle a streaming request with tools
async fn handle_tool_messages_streaming(
    daemon: Arc<Daemon>,
    request: MessagesRequest,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {
    let (mut rx, prompt_tokens, _request_id, model_alias) = daemon
        .handle_chat_completion_streaming(to_chat_params(
            &request,
            true,
            daemon.config.resources.max_tokens_per_request,
        ))
        .await
        .map_err(|resp| match resp {
            DaemonResponse::Error { code, message, .. } => ApiError::from_daemon(&code, message),
            _ => ApiError::generation_failed("unexpected daemon response".to_string()),
        })?;
    // The tool path has already generated the full reply; collect its chunks.
    let mut chunks = Vec::new();
    while let Some(item) = rx.recv().await {
        chunks.push(item.map_err(ApiError::generation_failed)?);
    }
    let message_start = StreamEvent::MessageStart {
        message: MessageStartData {
            id: generate_message_id(),
            object_type: "message".to_string(),
            role: "assistant".to_string(),
            content: vec![],
            model: model_alias,
            stop_reason: None,
            stop_sequence: None,
            usage: AnthropicUsage {
                input_tokens: prompt_tokens,
                output_tokens: 0,
            },
        },
    };
    let mut events = vec![("message_start", message_start)];
    events.extend(tool_stream_events(chunks));
    let events: Vec<Result<Event, std::convert::Infallible>> = events
        .into_iter()
        .map(|(name, event)| {
            Ok(Event::default().event(name).data(
                serde_json::to_string(&event).unwrap_or_else(|e| format!(r#"{{"error":"{}"}}"#, e)),
            ))
        })
        .collect();
    Ok(Sse::new(stream::iter(events)).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("ping"),
    ))
}

/// Generate a unique message ID in Anthropic format
fn generate_message_id() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let chars: String = (0..24)
        .map(|_| {
            let idx = rng.gen_range(0..36);
            if idx < 10 {
                (b'0' + idx) as char
            } else {
                (b'a' + idx - 10) as char
            }
        })
        .collect();
    format!("msg_{}", chars)
}

// ==================== Error Handling ====================

pub struct ApiError {
    status: StatusCode,
    error_type: String,
    message: String,
}

impl ApiError {
    fn model_not_found(message: String) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            error_type: "not_found_error".to_string(),
            message,
        }
    }

    fn invalid_request(message: String) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            error_type: "invalid_request_error".to_string(),
            message,
        }
    }

    /// Map a daemon error response to the Anthropic error shape
    fn from_daemon(code: &ErrorCode, message: String) -> Self {
        match code {
            ErrorCode::ModelNotFound | ErrorCode::NoDefaultModel => Self::model_not_found(message),
            ErrorCode::InvalidRequest => Self::invalid_request(message),
            ErrorCode::RateLimited => Self {
                status: StatusCode::TOO_MANY_REQUESTS,
                error_type: "rate_limit_error".to_string(),
                message,
            },
            _ => Self::generation_failed(message),
        }
    }

    fn generation_failed(message: String) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            error_type: "api_error".to_string(),
            message,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = AnthropicError {
            error_type: "error".to_string(),
            error: AnthropicErrorDetail {
                error_type: self.error_type,
                message: self.message,
            },
        };

        (self.status, Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::protocol::{
        ChatChoice, ChatCompletionResponse, FunctionCallDelta, ToolCallDelta, Usage,
    };

    fn parse(v: serde_json::Value) -> MessagesRequest {
        serde_json::from_value(v).expect("request parses")
    }

    #[test]
    fn system_accepts_string_and_blocks() {
        let r = parse(serde_json::json!({
            "max_tokens": 16, "messages": [], "system": "be brief"
        }));
        assert_eq!(r.system.unwrap().text(), "be brief");

        let r = parse(serde_json::json!({
            "max_tokens": 16, "messages": [],
            "system": [
                {"type": "text", "text": "first", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "second"}
            ]
        }));
        assert_eq!(r.system.unwrap().text(), "first\n\nsecond");
    }

    #[test]
    fn tools_and_tool_choice_map_to_the_chat_side() {
        let r = parse(serde_json::json!({
            "max_tokens": 16, "messages": [{"role": "user", "content": "hi"}],
            "tools": [{"name": "get_weather", "description": "Weather",
                       "input_schema": {"type": "object", "properties": {"city": {"type": "string"}}}}],
            "tool_choice": {"type": "tool", "name": "get_weather", "disable_parallel_tool_use": true}
        }));
        assert!(wants_tools(&r));
        let p = to_chat_params(&r, false, 4096);
        let tools = p.tools.unwrap();
        assert_eq!(tools[0].tool_type, "function");
        assert_eq!(tools[0].function.name, "get_weather");
        assert_eq!(
            tools[0].function.parameters.as_ref().unwrap()["properties"]["city"]["type"],
            "string"
        );
        match p.tool_choice.unwrap() {
            ToolChoice::Specific {
                choice_type,
                function,
            } => {
                assert_eq!(choice_type, "function");
                assert_eq!(function.name, "get_weather");
            }
            other => panic!("unexpected {:?}", other),
        }

        let mode = |choice: serde_json::Value| {
            let c: AnthropicToolChoice = serde_json::from_value(choice).unwrap();
            match c.to_tool_choice() {
                ToolChoice::Mode(m) => m,
                other => panic!("unexpected {:?}", other),
            }
        };
        assert_eq!(mode(serde_json::json!({"type": "auto"})), "auto");
        assert_eq!(mode(serde_json::json!({"type": "any"})), "required");
        assert_eq!(mode(serde_json::json!({"type": "none"})), "none");
    }

    #[test]
    fn tool_choice_none_and_missing_tools_keep_the_plain_path() {
        let r = parse(serde_json::json!({
            "max_tokens": 16, "messages": [],
            "tools": [{"name": "t", "input_schema": {"type": "object"}}],
            "tool_choice": {"type": "none"}
        }));
        assert!(!wants_tools(&r));
        let r = parse(serde_json::json!({"max_tokens": 16, "messages": [], "tools": []}));
        assert!(!wants_tools(&r));
    }

    #[test]
    fn tool_result_accepts_string_array_and_missing_content() {
        let r = parse(serde_json::json!({
            "max_tokens": 16,
            "messages": [
                {"role": "user", "content": "weather in Paris?"},
                {"role": "assistant", "content": [
                    {"type": "text", "text": "Checking."},
                    {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {"city": "Paris"}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_1",
                     "content": [{"type": "text", "text": "18C"}, {"type": "text", "text": "sunny"}]},
                    {"type": "tool_result", "tool_use_id": "toolu_2", "content": "plain", "is_error": true},
                    {"type": "tool_result", "tool_use_id": "toolu_3"},
                    {"type": "text", "text": "thanks"}
                ]}
            ],
            "tools": [{"name": "get_weather", "input_schema": {"type": "object"}}]
        }));
        let m = convert_tool_messages(&r);
        let roles: Vec<&str> = m.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool", "tool", "tool", "user"]);

        let calls = m[1].tool_calls.as_ref().unwrap();
        assert_eq!(m[1].content.text(), "Checking.");
        assert_eq!(calls[0].id, "toolu_1");
        assert_eq!(calls[0].function.name, "get_weather");
        let args: serde_json::Value = serde_json::from_str(&calls[0].function.arguments).unwrap();
        assert_eq!(args["city"], "Paris");

        assert_eq!(m[2].tool_call_id.as_deref(), Some("toolu_1"));
        assert_eq!(m[2].content.text(), "18C\nsunny");
        assert_eq!(m[3].content.text(), "Error: plain");
        assert_eq!(m[4].content.text(), "");
        assert_eq!(m[5].content.text(), "thanks");
    }

    fn completion(content: &str, calls: Vec<ToolCall>, finish: &str) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "chatcmpl-x".into(),
            object: "chat.completion".into(),
            created: 0,
            model: "m".into(),
            choices: vec![ChatChoice {
                index: 0,
                message: ChatMessage {
                    role: "assistant".into(),
                    content: content.to_string().into(),
                    name: None,
                    tool_calls: if calls.is_empty() { None } else { Some(calls) },
                    tool_call_id: None,
                },
                finish_reason: Some(finish.into()),
            }],
            usage: Usage {
                prompt_tokens: 11,
                completion_tokens: 7,
                total_tokens: 18,
            },
            timings: None,
            thinking: None,
        }
    }

    fn convert(c: ChatCompletionResponse) -> MessagesResponse {
        to_messages_response(c).ok().expect("reply converts")
    }

    fn call(id: &str, name: &str, args: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            call_type: "function".into(),
            function: FunctionCall {
                name: name.into(),
                arguments: args.into(),
            },
        }
    }

    #[test]
    fn reply_with_tool_calls_becomes_tool_use_blocks() {
        let resp = convert(completion(
            "",
            vec![call("call_abc", "get_weather", r#"{"city":"Paris"}"#)],
            "tool_calls",
        ));
        let v = serde_json::to_value(&resp).unwrap();
        assert_eq!(v["stop_reason"], "tool_use");
        assert_eq!(v["content"].as_array().unwrap().len(), 1);
        assert_eq!(v["content"][0]["type"], "tool_use");
        assert_eq!(v["content"][0]["name"], "get_weather");
        assert_eq!(v["content"][0]["input"]["city"], "Paris");
        assert!(v["content"][0]["id"]
            .as_str()
            .unwrap()
            .starts_with("toolu_"));
        assert_eq!(v["usage"]["input_tokens"], 11);
        assert_eq!(v["usage"]["output_tokens"], 7);
    }

    #[test]
    fn plain_and_truncated_replies_keep_their_stop_reason() {
        let v = serde_json::to_value(convert(completion("hi", vec![], "stop"))).unwrap();
        assert_eq!(v["stop_reason"], "end_turn");
        assert_eq!(
            v["content"][0],
            serde_json::json!({"type": "text", "text": "hi"})
        );
        // The explicit reason also covers context exhaustion below max_tokens.
        let cut = to_messages_response(completion("hi", vec![], "length"))
            .ok()
            .unwrap();
        assert_eq!(cut.stop_reason.as_deref(), Some("max_tokens"));
        let calls = vec![call("call_1", "f", "{}")];
        let with_call = to_messages_response(completion("", calls, "tool_calls"))
            .ok()
            .unwrap();
        assert_eq!(with_call.stop_reason.as_deref(), Some("tool_use"));
    }

    #[test]
    fn max_tokens_is_capped_at_the_server_limit() {
        let r = parse(serde_json::json!({
            "max_tokens": 32000, "messages": [{"role": "user", "content": "hi"}],
            "tools": [{"name": "f", "input_schema": {"type": "object"}}]
        }));
        assert_eq!(to_chat_params(&r, false, 4096).max_tokens, 4096);
        assert_eq!(to_chat_params(&r, true, 64000).max_tokens, 32000);
    }

    #[test]
    fn arguments_always_become_an_object() {
        assert_eq!(
            arguments_to_input(r#"{"a":1}"#),
            serde_json::json!({"a": 1})
        );
        assert_eq!(arguments_to_input(""), serde_json::json!({}));
        assert_eq!(arguments_to_input("null"), serde_json::json!({}));
        assert_eq!(arguments_to_input("[1]"), serde_json::json!({"value": [1]}));
        assert_eq!(
            arguments_to_input("{bad"),
            serde_json::json!({"raw": "{bad"})
        );
    }

    #[test]
    fn tool_ids_get_the_toolu_prefix() {
        assert_eq!(anthropic_tool_id("toolu_01abc"), "toolu_01abc");
        assert_eq!(anthropic_tool_id("call_1a2b"), "toolu_1a2b");
        let made = anthropic_tool_id("");
        assert!(made.starts_with("toolu_") && made.len() > "toolu_".len());
    }

    fn chunk(delta: &str, calls: Option<Vec<ToolCallDelta>>) -> StreamChunk {
        StreamChunk {
            request_id: std::sync::Arc::from("r"),
            index: 0,
            delta: delta.into(),
            token_id: 0,
            thinking: None,
            tool_calls: calls,
            finish_reason: None,
            completion_tokens: None,
        }
    }

    #[tokio::test]
    async fn a_failed_generation_ends_with_an_error_event_and_not_as_a_finished_message() {
        for (last, ends, absent) in [
            (Some("decode failed"), "event: error", "message_stop"),
            (None, "event: message_stop", "event: error"),
        ] {
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            tx.send(Ok(chunk("Half", None))).await.unwrap();
            if let Some(message) = last {
                tx.send(Err(message.to_string())).await.unwrap();
            }
            drop(tx);
            let response = Sse::new(token_events(rx)).into_response();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body = String::from_utf8(bytes.to_vec()).unwrap();
            assert!(body.contains(r#""text":"Half""#), "{body}");
            assert!(body.contains(ends), "{body}");
            assert!(!body.contains(absent), "{body}");
        }
    }

    #[test]
    fn streamed_tool_call_follows_the_anthropic_event_order() {
        let events = tool_stream_events(vec![
            chunk("Let me check.", None),
            chunk(
                "",
                Some(vec![ToolCallDelta {
                    index: 0,
                    id: Some("call_1".into()),
                    call_type: Some("function".into()),
                    function: Some(FunctionCallDelta {
                        name: Some("get_weather".into()),
                        arguments: Some(r#"{"city":"Paris"}"#.into()),
                    }),
                }]),
            ),
        ]);
        let names: Vec<&str> = events.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop",
            ]
        );
        let json: Vec<serde_json::Value> = events
            .iter()
            .map(|(_, e)| serde_json::to_value(e).unwrap())
            .collect();
        assert_eq!(json[0]["content_block"]["type"], "text");
        assert_eq!(json[3]["index"], 1);
        assert_eq!(json[3]["content_block"]["type"], "tool_use");
        assert_eq!(json[3]["content_block"]["name"], "get_weather");
        assert_eq!(json[3]["content_block"]["input"], serde_json::json!({}));
        assert_eq!(json[4]["delta"]["type"], "input_json_delta");
        let partial: serde_json::Value =
            serde_json::from_str(json[4]["delta"]["partial_json"].as_str().unwrap()).unwrap();
        assert_eq!(partial["city"], "Paris");
        assert_eq!(json[6]["delta"]["stop_reason"], "tool_use");
    }

    #[test]
    fn streamed_text_only_reply_ends_with_end_turn() {
        let events = tool_stream_events(vec![chunk("hello", None)]);
        let names: Vec<&str> = events.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop",
            ]
        );
        let delta = serde_json::to_value(&events[3].1).unwrap();
        assert_eq!(delta["delta"]["stop_reason"], "end_turn");
        // input_tokens stays with message_start: a 0 here would overwrite it
        assert!(delta["usage"].get("input_tokens").is_none());
    }

    #[test]
    fn buffered_text_and_tool_replies_use_the_explicit_reason() {
        for (reason, expected) in [
            (FinishReason::Stop, "end_turn"),
            (FinishReason::Length, "max_tokens"),
        ] {
            let response = text_message_response("m".into(), "Hi".into(), 3, 8, reason);
            let json = serde_json::to_value(response).unwrap();
            assert_eq!(json["stop_reason"], expected);
            assert_eq!(json["usage"]["output_tokens"], 8);
            for calls in [vec![], vec![call("call_1", "f", "{}")]] {
                let has_calls = !calls.is_empty();
                let response = convert(completion("Hi", calls, reason.as_str()));
                assert_eq!(
                    response.stop_reason.as_deref(),
                    Some(if has_calls && reason == FinishReason::Stop {
                        "tool_use"
                    } else {
                        expected
                    })
                );
            }
        }
    }

    #[tokio::test]
    async fn streamed_text_reports_reason_and_actual_usage_before_message_stop() {
        for (reason, expected) in [
            (FinishReason::Stop, "end_turn"),
            (FinishReason::Length, "max_tokens"),
        ] {
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            tx.send(Ok(chunk("Hi", None))).await.unwrap();
            tx.send(Ok(StreamChunk::finished("r".into(), reason, 8)))
                .await
                .unwrap();
            drop(tx);
            let response = Sse::new(token_events(rx)).into_response();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body = String::from_utf8(bytes.to_vec()).unwrap();
            let events: Vec<serde_json::Value> = body
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(
                events
                    .iter()
                    .map(|e| e["type"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                [
                    "content_block_delta",
                    "content_block_stop",
                    "message_delta",
                    "message_stop"
                ]
            );
            assert_eq!(events[0]["delta"]["text"], "Hi");
            assert_eq!(events[2]["delta"]["stop_reason"], expected);
            assert_eq!(events[2]["usage"]["output_tokens"], 8);
            assert!(events[2]["usage"].get("input_tokens").is_none());
        }
    }

    #[test]
    fn streamed_tool_replies_use_the_real_reason_and_usage() {
        for reason in [FinishReason::Stop, FinishReason::Length] {
            for has_calls in [false, true] {
                let calls = has_calls.then(|| {
                    vec![ToolCallDelta {
                        index: 0,
                        id: Some("call_1".into()),
                        call_type: Some("function".into()),
                        function: Some(FunctionCallDelta {
                            name: Some("f".into()),
                            arguments: Some("{}".into()),
                        }),
                    }]
                });
                let events = tool_stream_events(vec![
                    chunk("Hi", calls),
                    StreamChunk::finished("r".into(), reason, 8),
                ]);
                let (name, delta) = &events[events.len() - 2];
                assert_eq!(*name, "message_delta");
                assert_eq!(events.last().unwrap().0, "message_stop");
                let json = serde_json::to_value(delta).unwrap();
                let expected = match (reason, has_calls) {
                    (FinishReason::Length, _) => "max_tokens",
                    (FinishReason::Stop, true) => "tool_use",
                    (FinishReason::Stop, false) => "end_turn",
                };
                assert_eq!(json["delta"]["stop_reason"], expected);
                assert_eq!(json["usage"]["output_tokens"], 8);
            }
        }
    }
}

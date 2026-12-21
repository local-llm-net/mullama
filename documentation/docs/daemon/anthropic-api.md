---
title: Anthropic API Compatibility
description: Anthropic Claude Messages API compatibility layer
---

# Anthropic API Compatibility

The Mullama daemon provides an Anthropic Claude-compatible Messages API endpoint, allowing applications built for the Anthropic API to work with local models.

## Endpoint

```
POST /v1/messages
```

This single endpoint handles both streaming and non-streaming message generation, matching the Anthropic Messages API specification.

---

## Request Format

**Request Body:**

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `model` | string | No | daemon default | Model to use |
| `max_tokens` | integer | Yes | -- | Maximum tokens to generate |
| `messages` | array | Yes | -- | Conversation messages |
| `system` | string or array | No | -- | System prompt: a string, or an array of `{"type": "text", "text": ...}` blocks (other block fields such as `cache_control` are accepted and ignored) |
| `stream` | boolean | No | `false` | Enable streaming |
| `temperature` | float | No | `1.0` | Sampling temperature (0-1) |
| `top_p` | float | No | -- | Nucleus sampling threshold |
| `top_k` | integer | No | -- | Top-k sampling |
| `stop_sequences` | array | No | -- | Stop sequences |
| `metadata` | object | No | -- | Metadata (accepted but ignored) |
| `tools` | array | No | -- | Tools the model may call: `name`, `description`, `input_schema` (see [Tool Use](#tool-use)) |
| `tool_choice` | object | No | `auto` | `{"type": "auto"}`, `{"type": "any"}`, `{"type": "tool", "name": ...}` or `{"type": "none"}`; `disable_parallel_tool_use` is accepted and ignored |

### Message Format

Messages use the Anthropic role/content format:

```json
{
  "role": "user",
  "content": "Hello!"
}
```

Content can also be an array of content blocks for multimodal input:

```json
{
  "role": "user",
  "content": [
    {"type": "text", "text": "What's in this image?"},
    {
      "type": "image",
      "source": {
        "type": "base64",
        "media_type": "image/jpeg",
        "data": "/9j/4AAQ..."
      }
    }
  ]
}
```

**Supported Content Block Types:**

| Type | Description |
|------|-------------|
| `text` | Text content |
| `image` | Base64-encoded image |
| `tool_use` | Tool/function call |
| `tool_result` | Tool execution result |

---

## Non-Streaming Response

**Example Request:**

```bash
curl http://localhost:8080/v1/messages \
  -H "Content-Type: application/json" \
  -d '{
    "model": "llama3.2:1b",
    "max_tokens": 1024,
    "messages": [
      {"role": "user", "content": "What is the capital of Japan?"}
    ]
  }'
```

**Response:**

```json
{
  "id": "msg_01XFDUDYJgAACzvnptvVoYEL",
  "type": "message",
  "role": "assistant",
  "content": [
    {
      "type": "text",
      "text": "The capital of Japan is Tokyo."
    }
  ],
  "model": "llama3.2:1b",
  "stop_reason": "end_turn",
  "stop_sequence": null,
  "usage": {
    "input_tokens": 14,
    "output_tokens": 9
  }
}
```

---

## Streaming Response

When `stream: true` is set, the response uses Server-Sent Events (SSE) with Anthropic's streaming protocol.

**Example Request:**

```bash
curl http://localhost:8080/v1/messages \
  -H "Content-Type: application/json" \
  -d '{
    "model": "llama3.2:1b",
    "max_tokens": 1024,
    "messages": [{"role": "user", "content": "Tell me a story"}],
    "stream": true
  }'
```

**Response (SSE Events):**

```
event: message_start
data: {"type":"message_start","message":{"id":"msg_01abc","type":"message","role":"assistant","content":[],"model":"llama3.2:1b","stop_reason":null,"usage":{"input_tokens":10,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: ping
data: {"type":"ping"}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Once"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" upon"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" a"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" time"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"input_tokens":10,"output_tokens":45}}

event: message_stop
data: {"type":"message_stop"}
```

### Stream Event Types

| Event | Description |
|-------|-------------|
| `message_start` | Initial message metadata |
| `content_block_start` | Start of a content block |
| `content_block_delta` | Token-by-token content |
| `content_block_stop` | End of a content block |
| `message_delta` | Final message metadata (stop reason, usage) |
| `message_stop` | Stream complete |
| `ping` | Keep-alive ping |
| `error` | Error occurred |

---

## System Prompt

The system prompt can be specified either as a top-level field or as the first message with role "system":

=== "Top-level system field"

    ```json
    {
      "model": "llama3.2:1b",
      "max_tokens": 1024,
      "system": "You are a helpful coding assistant.",
      "messages": [
        {"role": "user", "content": "Write a Python function to sort a list"}
      ]
    }
    ```

=== "System message"

    ```json
    {
      "model": "llama3.2:1b",
      "max_tokens": 1024,
      "messages": [
        {"role": "user", "content": "Write a Python function to sort a list"}
      ]
    }
    ```

---

## Multi-Turn Conversations

```bash
curl http://localhost:8080/v1/messages \
  -H "Content-Type: application/json" \
  -d '{
    "model": "llama3.2:1b",
    "max_tokens": 1024,
    "system": "You are a math tutor.",
    "messages": [
      {"role": "user", "content": "What is 15 * 23?"},
      {"role": "assistant", "content": "15 * 23 = 345"},
      {"role": "user", "content": "Now divide that by 5"}
    ]
  }'
```

---

## Tool Use

When a request has `tools` (and `tool_choice` is not `none`), `/v1/messages` renders the conversation and the tools with the model's own chat template, the same path as tool calls on `/v1/chat/completions`, and returns the calls as `tool_use` blocks. Requests without tools are unchanged.

```bash
curl http://localhost:8080/v1/messages \
  -H "Content-Type: application/json" \
  -d '{
    "max_tokens": 256,
    "tools": [{
      "name": "get_weather",
      "description": "Current weather for a city.",
      "input_schema": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}
    }],
    "tool_choice": {"type": "tool", "name": "get_weather"},
    "messages": [{"role": "user", "content": "What is the weather in Paris?"}]
  }'
```

```json
{
  "type": "message",
  "role": "assistant",
  "content": [
    {"type": "tool_use", "id": "toolu_...", "name": "get_weather", "input": {"city": "Paris"}}
  ],
  "stop_reason": "tool_use",
  ...
}
```

Send the result back as a `tool_result` block in the next user message. Its `content` can be a string or an array of text blocks:

```json
{"role": "user", "content": [
  {"type": "tool_result", "tool_use_id": "toolu_...", "content": [{"type": "text", "text": "18°C, sunny"}]}
]}
```

`tool_choice` maps to the chat side as `auto` → `auto`, `any` → `required` and `tool` → that function, and is passed to the chat template. Whether a call is then forced depends on the grammar llama.cpp derives from the template: with Qwen2.5-1.5B-Instruct, neither `any` nor a named tool forced a call for a prompt that needs no tool, on this endpoint or on `/v1/chat/completions`. With `none`, the tools are not offered and the plain path is used.

**Streaming.** A tool call is sent as `content_block_start` (a `tool_use` block with an empty `input`), one `content_block_delta` of type `input_json_delta` carrying the full arguments, and `content_block_stop`, followed by `message_delta` with `stop_reason: "tool_use"` and `message_stop`. The reply is generated in full before these events are sent, so the arguments arrive in one delta (clients concatenate `partial_json`, so this is valid), and the text of a tool-path reply arrives in one delta too.

**Not supported on the tool path:** `cache_control` (accepted and ignored), thinking blocks, images inside `tool_result`, server tools (only client tools with an `input_schema`), and `disable_parallel_tool_use` (accepted and ignored). `output_tokens` in the streamed `message_delta` is reported as `0` (the input count is in `message_start`). A `tool_result` with `is_error: true` reaches the model prefixed with `Error:`.

On the tool path, a `max_tokens` above the server limit (`--max-tokens-limit`, 4096 by default) is capped to that limit. A non-streaming reply cut off by the limit has `stop_reason: "max_tokens"`; in streaming it is reported as `end_turn`.

An end-to-end check with the `anthropic` Python SDK is in `tests/scripts/anthropic_tool_roundtrip.py` (run by the ignored test `anthropic_sdk_tool_roundtrip`).

---

## Extended Thinking Support

For models configured with thinking tokens (e.g., DeepSeek-R1), the response can include separate thinking content. This is controlled by the model's Modelfile configuration with `THINKING` directives.

When a model has thinking enabled, streaming responses may include thinking content in the delta:

```json
{
  "type": "content_block_delta",
  "index": 0,
  "delta": {
    "type": "thinking_delta",
    "thinking": "Let me work through this step by step..."
  }
}
```

---

## Using with SDKs

### Python (anthropic package)

```python
from anthropic import Anthropic

client = Anthropic(
    base_url="http://localhost:8080",
    api_key="unused"  # Required by SDK but not validated
)

# Non-streaming
message = client.messages.create(
    model="llama3.2:1b",
    max_tokens=1024,
    messages=[
        {"role": "user", "content": "Hello! How are you?"}
    ]
)
print(message.content[0].text)

# Streaming
with client.messages.stream(
    model="llama3.2:1b",
    max_tokens=1024,
    messages=[{"role": "user", "content": "Tell me a story"}]
) as stream:
    for text in stream.text_stream:
        print(text, end="")
```

### Node.js (anthropic package)

```javascript
import Anthropic from '@anthropic-ai/sdk';

const client = new Anthropic({
  baseURL: 'http://localhost:8080',
  apiKey: 'unused'
});

// Non-streaming
const message = await client.messages.create({
  model: 'llama3.2:1b',
  max_tokens: 1024,
  messages: [
    { role: 'user', content: 'Hello!' }
  ]
});
console.log(message.content[0].text);

// Streaming
const stream = client.messages.stream({
  model: 'llama3.2:1b',
  max_tokens: 1024,
  messages: [{ role: 'user', content: 'Tell me a story' }]
});
for await (const event of stream) {
  if (event.type === 'content_block_delta') {
    process.stdout.write(event.delta.text);
  }
}
```

### Python (requests)

```python
import requests
import json

# Non-streaming
response = requests.post(
    "http://localhost:8080/v1/messages",
    json={
        "model": "llama3.2:1b",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello!"}]
    }
)
data = response.json()
print(data["content"][0]["text"])

# Streaming
response = requests.post(
    "http://localhost:8080/v1/messages",
    json={
        "model": "llama3.2:1b",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Tell me a story"}],
        "stream": True
    },
    stream=True
)
for line in response.iter_lines():
    if line:
        line = line.decode("utf-8")
        if line.startswith("data: "):
            event_data = json.loads(line[6:])
            if event_data["type"] == "content_block_delta":
                print(event_data["delta"]["text"], end="")
```

---

## Error Responses

Errors follow the Anthropic error format:

```json
{
  "type": "error",
  "error": {
    "type": "not_found_error",
    "message": "Model 'unknown-model' not found"
  }
}
```

**Error Types:**

| Type | HTTP Code | Description |
|------|-----------|-------------|
| `invalid_request_error` | 400 | Malformed request |
| `not_found_error` | 404 | Model not found |
| `overloaded_error` | 529 | Server overloaded |
| `api_error` | 500 | Internal error |

---

## Differences from Anthropic API

- **Authentication**: No API key validation. Headers like `x-api-key` and `anthropic-version` are accepted but not checked.
- **Model names**: Use local model aliases instead of Anthropic model names (e.g., `llama3.2:1b` instead of `claude-3-opus`).
- **Rate limiting**: No built-in rate limiting.
- **Tool use**: Client tools (`tools`, `tool_choice`, `tool_use` and `tool_result` blocks), rendered with the model's chat template; see [Tool Use](#tool-use) for what is not supported.
- **Vision**: Supported when the model has multimodal capabilities.
- **Metadata**: The `metadata` field is accepted for compatibility but ignored.
- **Max tokens**: The `max_tokens` field is required (matching Anthropic's spec).

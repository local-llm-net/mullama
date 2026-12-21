#!/usr/bin/env python3
"""Tool use round trip through mullama's /v1/messages with the official `anthropic` SDK.

Run against a running server (any tool-capable model, e.g. qwen2.5:1.5b):

    pip install anthropic
    mullama serve --model qwen2.5:1.5b --port 8080
    MULLAMA_ANTHROPIC_BASE_URL=http://127.0.0.1:8080 MULLAMA_TEST_MODEL=qwen2.5-1.5b-instruct \
        python3 tests/scripts/anthropic_tool_roundtrip.py

Exits 0 when every check passes. Driven by the ignored test in tests/anthropic_tools_sdk.rs.
"""
import os
import sys

import anthropic

BASE_URL = os.environ.get("MULLAMA_ANTHROPIC_BASE_URL", "http://127.0.0.1:8080")
MODEL = os.environ.get("MULLAMA_TEST_MODEL", "qwen2.5-1.5b-instruct")

client = anthropic.Anthropic(base_url=BASE_URL, api_key="unused")

WEATHER = {
    "name": "get_weather",
    "description": "Current weather for a city.",
    "input_schema": {
        "type": "object",
        "properties": {"city": {"type": "string", "description": "City name"}},
        "required": ["city"],
    },
}
# Claude Code sends `system` as an array of text blocks with cache_control.
SYSTEM = [
    {"type": "text", "text": "You are a helpful assistant.", "cache_control": {"type": "ephemeral"}},
    {"type": "text", "text": "Use the tools when they help."},
]
QUESTION = {"role": "user", "content": "What is the weather in Paris right now?"}
# A named tool; the question also asks for it, since whether tool_choice forces a call
# depends on the grammar the chat template yields for the model.
FORCED = {"type": "tool", "name": "get_weather", "disable_parallel_tool_use": True}

failures = []


def check(cond, label):
    print(("PASS " if cond else "FAIL ") + label)
    if not cond:
        failures.append(label)


def tool_uses(message):
    return [b for b in message.content if b.type == "tool_use"]


# 1. Non-streaming, forced tool, array system.
first = client.messages.create(
    model=MODEL, max_tokens=256, system=SYSTEM, tools=[WEATHER], tool_choice=FORCED, messages=[QUESTION]
)
calls = tool_uses(first)
check(first.stop_reason == "tool_use", f"non-stream stop_reason is tool_use (got {first.stop_reason!r})")
check(len(calls) >= 1 and calls[0].name == "get_weather", "non-stream returns a get_weather tool_use block")
check(len(calls) >= 1 and isinstance(calls[0].input, dict), "tool_use.input is an object")
check(len(calls) >= 1 and calls[0].id.startswith("toolu_"), "tool_use.id has the toolu_ prefix")

# 2. Feed the result back (array content), the model answers in text.
if calls:
    second = client.messages.create(
        model=MODEL,
        max_tokens=128,
        system=SYSTEM,
        tools=[WEATHER],
        messages=[
            QUESTION,
            {"role": "assistant", "content": [b.model_dump() for b in first.content]},
            {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": calls[0].id,
                        "content": [{"type": "text", "text": "18 degrees Celsius and sunny"}],
                    }
                ],
            },
        ],
    )
    text = "".join(b.text for b in second.content if b.type == "text")
    check(second.stop_reason in ("end_turn", "max_tokens", "tool_use"), f"round trip accepted (stop_reason {second.stop_reason!r})")
    check(bool(text.strip()) or bool(tool_uses(second)), "round trip produces a reply")
    print("   reply:", text.strip()[:120])

# 3. Streaming, forced tool: the SDK assembles the tool_use from the events.
with client.messages.stream(
    model=MODEL, max_tokens=256, system=SYSTEM, tools=[WEATHER], tool_choice=FORCED, messages=[QUESTION]
) as stream:
    event_types = [event.type for event in stream]
    final = stream.get_final_message()
scalls = tool_uses(final)
check(final.stop_reason == "tool_use", f"stream stop_reason is tool_use (got {final.stop_reason!r})")
check(len(scalls) >= 1 and scalls[0].name == "get_weather", "stream assembles a get_weather tool_use block")
check(len(scalls) >= 1 and isinstance(scalls[0].input, dict) and "city" in scalls[0].input, "streamed input parsed from input_json_delta")
check(event_types[-1] == "message_stop", "stream ends with message_stop")
check(final.usage.input_tokens > 0, f"stream keeps input_tokens from message_start (got {final.usage.input_tokens})")

# 4. tool_choice none keeps the plain text path.
plain = client.messages.create(
    model=MODEL, max_tokens=32, tools=[WEATHER], tool_choice={"type": "none"},
    messages=[{"role": "user", "content": "Say hello."}],
)
check(not tool_uses(plain) and any(b.type == "text" for b in plain.content), "tool_choice none returns text only")

print(f"\n{len(failures)} failure(s)")
sys.exit(1 if failures else 0)

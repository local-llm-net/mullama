//! `response_format` on `/v1/chat/completions` against a real server and model.
//!
//! Needs `MULLAMA_TEST_MODEL` (see `scripts/fetch-test-model.sh`); skips
//! otherwise. Run with:
//!
//! ```bash
//! export MULLAMA_TEST_MODEL="$(scripts/fetch-test-model.sh)"
//! cargo test --features daemon --test structured_output_server_tests
//! ```

#![cfg(feature = "daemon")]

mod support;

use serde_json::{json, Value};
use support::{test_model, TestServer, MODEL};

/// Send a chat request with `response_format` and return the parsed
/// JSON content of the reply.
fn chat_json(server: &TestServer, prompt: &str, response_format: Value) -> Value {
    let body = json!({
        "model": MODEL,
        "messages": [{"role": "user", "content": prompt}],
        "response_format": response_format,
        "temperature": 0,
        "max_tokens": 200,
    });
    let resp = support::client()
        .post(server.url("/v1/chat/completions"))
        .json(&body)
        .send()
        .expect("request");
    let status = resp.status();
    let text = resp.text().expect("body");
    assert!(status.is_success(), "HTTP {}: {}", status, text);
    let reply: Value = serde_json::from_str(&text).expect("response JSON");
    let content = reply["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_else(|| panic!("no content in {}", reply));
    serde_json::from_str(content)
        .unwrap_or_else(|e| panic!("content is not JSON ({}): {:?}", e, content))
}

fn schema_format(schema: Value) -> Value {
    json!({"type": "json_schema", "json_schema": {"name": "answer", "schema": schema}})
}

#[test]
fn response_format_constrains_output() {
    let Some(model) = test_model() else {
        eprintln!("Skipping: MULLAMA_TEST_MODEL not set or file not found");
        return;
    };
    let server = TestServer::start(&model);

    // Any object.
    let v = chat_json(
        &server,
        "Describe a cat as JSON.",
        schema_format(json!({"type": "object"})),
    );
    assert!(v.is_object(), "{}", v);

    // json_object mode.
    let v = chat_json(
        &server,
        "Describe a cat as JSON.",
        json!({"type": "json_object"}),
    );
    assert!(v.is_object(), "{}", v);

    // Object with required properties.
    let v = chat_json(
        &server,
        "Give a person's name and age.",
        schema_format(json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "maxLength": 20},
                "age": {"type": "integer"}
            },
            "required": ["name", "age"],
            "additionalProperties": false
        })),
    );
    assert!(v["name"].is_string(), "{}", v);
    assert!(v["age"].is_i64() || v["age"].is_u64(), "{}", v);
    assert_eq!(v.as_object().unwrap().len(), 2, "{}", v);

    // Array of integers with a length range.
    let v = chat_json(
        &server,
        "List some small numbers.",
        schema_format(json!({
            "type": "array",
            "items": {"type": "integer"},
            "minItems": 1,
            "maxItems": 4
        })),
    );
    let items = v
        .as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v));
    assert!((1..=4).contains(&items.len()), "{}", v);
    assert!(items.iter().all(|i| i.is_i64() || i.is_u64()), "{}", v);

    // Enum.
    let v = chat_json(
        &server,
        "What colour is the sky?",
        schema_format(json!({"type": "string", "enum": ["red", "green", "blue"]})),
    );
    assert!(
        ["red", "green", "blue"].contains(&v.as_str().unwrap_or("")),
        "{}",
        v
    );

    // Nested object.
    let v = chat_json(
        &server,
        "Describe a person with tags.",
        schema_format(json!({
            "type": "object",
            "properties": {
                "person": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "maxLength": 20},
                        "tags": {
                            "type": "array",
                            "items": {"type": "string", "maxLength": 10},
                            "maxItems": 3
                        }
                    },
                    "required": ["name", "tags"]
                }
            },
            "required": ["person"]
        })),
    );
    assert!(v["person"]["name"].is_string(), "{}", v);
    assert!(v["person"]["tags"].is_array(), "{}", v);

    // Bare string and number.
    let v = chat_json(
        &server,
        "Name a fruit.",
        schema_format(json!({"type": "string", "maxLength": 20})),
    );
    assert!(v.is_string(), "{}", v);
    let v = chat_json(
        &server,
        "Give a number.",
        schema_format(json!({"type": "number"})),
    );
    assert!(v.is_number(), "{}", v);
}

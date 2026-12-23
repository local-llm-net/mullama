//! Batched and unbatched generation must agree when a reply reaches
//! `max_tokens` (#111).
//!
//! Needs `MULLAMA_TEST_MODEL` (see `scripts/fetch-test-model.sh`); skips
//! otherwise. Run with:
//!
//! ```bash
//! export MULLAMA_TEST_MODEL="$(scripts/fetch-test-model.sh)"
//! cargo test --features daemon --test batched_max_tokens_tests
//! ```

#![cfg(feature = "daemon")]

mod support;

use serde_json::{json, Value};
use support::{test_model, TestServer, MODEL};

fn request(server: &TestServer, max_tokens: u32, stream: bool) -> String {
    let body = json!({
        "model": MODEL,
        "messages": [{"role": "user", "content": "Count from one to twenty in words."}],
        "temperature": 0,
        "max_tokens": max_tokens,
        "stream": stream,
    });
    let resp = support::client()
        .post(server.url("/v1/chat/completions"))
        .json(&body)
        .send()
        .expect("request");
    let status = resp.status();
    let text = resp.text().expect("body");
    assert!(status.is_success(), "HTTP {}: {}", status, text);
    text
}

/// Text and `completion_tokens` of a non-streaming reply.
fn buffered(server: &TestServer, max_tokens: u32) -> (String, u64) {
    let reply: Value =
        serde_json::from_str(&request(server, max_tokens, false)).expect("response JSON");
    let text = reply["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let tokens = reply["usage"]["completion_tokens"]
        .as_u64()
        .unwrap_or_else(|| panic!("no completion_tokens in {}", reply));
    (text, tokens)
}

/// The text of a streaming reply, put back together from its chunks.
fn streamed(server: &TestServer, max_tokens: u32) -> String {
    request(server, max_tokens, true)
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter(|data| *data != "[DONE]")
        .filter_map(|data| {
            let chunk: Value = serde_json::from_str(data).expect("chunk JSON");
            chunk["choices"][0]["delta"]["content"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn batched_and_unbatched_agree_at_the_limit() {
    let Some(model) = test_model() else {
        eprintln!("Skipping: MULLAMA_TEST_MODEL not set or file not found");
        return;
    };
    let batched = TestServer::start_with_env(&model, &[("MULLAMA_BATCHED", "1")]);
    let unbatched = TestServer::start_with_env(&model, &[("MULLAMA_BATCHED", "0")]);

    for max_tokens in [1, 2, 5] {
        let expected = buffered(&unbatched, max_tokens);
        assert!(!expected.0.is_empty(), "max_tokens {}", max_tokens);
        assert_eq!(expected.1, u64::from(max_tokens));
        assert_eq!(
            buffered(&batched, max_tokens),
            expected,
            "max_tokens {}",
            max_tokens
        );
        assert_eq!(
            streamed(&batched, max_tokens),
            expected.0,
            "streaming, max_tokens {}",
            max_tokens
        );
    }
}

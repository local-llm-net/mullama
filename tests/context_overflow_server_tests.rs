//! A prompt longer than the context window must fail with an HTTP error, with
//! and without streaming (#112).
//!
//! Needs `MULLAMA_TEST_MODEL` (see `scripts/fetch-test-model.sh`); skips
//! otherwise. Run with:
//!
//! ```bash
//! export MULLAMA_TEST_MODEL="$(scripts/fetch-test-model.sh)"
//! cargo test --features daemon --test context_overflow_server_tests
//! ```

#![cfg(feature = "daemon")]

mod support;

use serde_json::json;
use support::{test_model, TestServer, MODEL};

/// Send a chat request and return the status and the body.
fn chat(server: &TestServer, path: &str, prompt: &str, stream: bool) -> (u16, String) {
    let body = json!({
        "model": MODEL,
        "messages": [{"role": "user", "content": prompt}],
        "stream": stream,
        "temperature": 0,
        "max_tokens": 8,
        "options": {"num_predict": 8},
    });
    let resp = support::client()
        .post(server.url(path))
        .json(&body)
        .send()
        .expect("request");
    (resp.status().as_u16(), resp.text().expect("body"))
}

fn check_overflow(server: &TestServer) {
    // About 4000 tokens. The test server has a context of 2048 tokens; when
    // batched, each slot gets only a share of the context.
    let too_long = "one two three four ".repeat(1000);
    for path in ["/v1/chat/completions", "/api/chat"] {
        let (buffered, buffered_body) = chat(server, path, &too_long, false);
        let (streamed, streamed_body) = chat(server, path, &too_long, true);
        assert_eq!(buffered, 500, "{}: {}", path, buffered_body);
        assert_eq!(streamed, buffered, "{}: {}", path, streamed_body);
        for body in [&buffered_body, &streamed_body] {
            assert!(
                body.contains("exceeds context window"),
                "{}: {}",
                path,
                body
            );
        }

        // The server still streams a prompt that fits.
        let (status, body) = chat(server, path, "Say hello.", true);
        assert_eq!(status, 200, "{}: {}", path, body);
    }
    let (_, buffered) = chat(server, "/v1/chat/completions", &too_long, false);
    let (_, streamed) = chat(server, "/v1/chat/completions", &too_long, true);
    assert_eq!(streamed, buffered);
}

#[test]
fn prompt_longer_than_the_context_is_an_http_error() {
    let Some(model) = test_model() else {
        eprintln!("Skipping: MULLAMA_TEST_MODEL not set or file not found");
        return;
    };
    check_overflow(&TestServer::start(&model));
}

#[test]
fn prompt_longer_than_the_context_is_an_http_error_when_batched() {
    let Some(model) = test_model() else {
        eprintln!("Skipping: MULLAMA_TEST_MODEL not set or file not found");
        return;
    };
    let env = [("MULLAMA_BATCHED", "1")];
    check_overflow(&TestServer::start_with_env(&model, &env));
}

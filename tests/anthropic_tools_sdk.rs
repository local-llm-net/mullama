//! Tool use round trip through `/v1/messages` with the official `anthropic`
//! Python SDK, against a running `mullama serve` (ignored by default).
//!
//! ```text
//! pip install anthropic
//! mullama serve --model qwen2.5:1.5b --port 8080
//! MULLAMA_ANTHROPIC_BASE_URL=http://127.0.0.1:8080 MULLAMA_TEST_MODEL=qwen2.5-1.5b-instruct \
//!     cargo test --test anthropic_tools_sdk -- --ignored
//! ```

use std::process::Command;

#[test]
#[ignore = "needs a running `mullama serve` with a tool-capable model and the `anthropic` Python package"]
fn anthropic_sdk_tool_roundtrip() {
    let python = std::env::var("PYTHON").unwrap_or_else(|_| "python3".to_string());
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/scripts/anthropic_tool_roundtrip.py"
    );
    let status = Command::new(python)
        .arg(script)
        .status()
        .expect("python runs");
    assert!(status.success(), "anthropic SDK tool round trip failed");
}

#![cfg(feature = "daemon")]

mod support;

use serde_json::{json, Value};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn acp_streams_real_model() {
    let Some(model) = support::test_model() else {
        return;
    };
    let server = tokio::task::spawn_blocking(move || support::TestServer::start(&model))
        .await
        .unwrap();
    exercise(server.base_url.rsplit(':').next().unwrap(), false).await;
}

#[tokio::test]
async fn acp_cancel_while_waiting_for_http() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    exercise(&listener.local_addr().unwrap().port().to_string(), true).await;
}

async fn exercise(port: &str, cancel: bool) {
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_mullama"))
        .args(["acp", "--port", port, "--model", support::MODEL])
        .env_remove("MULLAMA_API_KEY")
        .env("RUST_LOG", "debug")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    macro_rules! send {
        ($msg:expr) => {
            input
                .write_all(format!("{}\n", $msg).as_bytes())
                .await
                .unwrap()
        };
    }
    macro_rules! read {
        () => {{
            let line = tokio::time::timeout(Duration::from_secs(60), output.next_line())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        }};
    }
    send!("malformed");
    assert_eq!(read!()["error"]["code"], -32700);
    send!(json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":1}}));
    assert_eq!(read!()["result"]["protocolVersion"], 1);
    send!(
        json!({"jsonrpc":"2.0","id":1,"method":"session/new","params":{"cwd":std::env::current_dir().unwrap(),"mcpServers":[]}})
    );
    let sid = read!()["result"]["sessionId"].as_str().unwrap().to_owned();
    let prompt = |id: &str| {
        json!({"jsonrpc":"2.0","id":id,"method":"session/prompt","params":{
        "sessionId":sid,"prompt":[{"type":"text","text":"Say hello in one word."}]}})
    };
    if cancel {
        send!(prompt("pending"));
        send!(prompt("overlap"));
        let busy = read!();
        assert_eq!(busy["id"], "overlap");
        assert!(busy["error"].is_object());
        send!(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":sid}}));
        let reply = read!();
        assert_eq!(reply["id"], "pending");
        assert_eq!(reply["result"]["stopReason"], "cancelled");
    } else {
        send!(prompt("first"));
        let mut text = String::new();
        loop {
            let reply = read!();
            if reply.get("id").is_some() {
                assert_eq!(reply["id"], "first");
                assert_eq!(reply["result"]["stopReason"], "end_turn", "{reply}");
                break;
            }
            assert_eq!(reply["method"], "session/update");
            assert_eq!(reply["params"]["sessionId"], sid);
            text.push_str(
                reply["params"]["update"]["content"]["text"]
                    .as_str()
                    .unwrap(),
            );
        }
        assert!(!text.is_empty());
    }
    drop(input);
    assert!(tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .unwrap()
        .unwrap()
        .success());
}

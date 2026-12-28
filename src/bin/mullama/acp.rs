//! Agent Client Protocol v1. One stdio connection owns all of its sessions.
use futures::{stream, stream::BoxStream, StreamExt, TryStreamExt};
use serde_json::{json, Value};
use std::{collections::HashMap, io};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio_stream::StreamMap;
use tokio_util::{
    codec::{FramedRead, LinesCodec},
    io::StreamReader,
};

const MAX_LINE: usize = 8 * 1024 * 1024;
type Events = BoxStream<'static, Result<String, String>>;

#[derive(Default)]
struct Session {
    history: Vec<Value>,
    pending: Option<Turn>,
}

struct Turn {
    id: Value,
    user: Value,
    answer: String,
    stop: &'static str,
}

struct Agent {
    initialized: bool,
    server: reqwest::Client,
    port: u16,
    model: Option<String>,
    sessions: HashMap<String, Session>,
    // Removing an entry drops the HTTP request, including during connection setup.
    streams: StreamMap<String, Events>,
}

fn success(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "result":result})
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code,"message":message}})
}

fn prompt(blocks: &Value) -> Option<String> {
    let mut text = String::new();
    for block in blocks.as_array()? {
        match block["type"].as_str()? {
            "text" => text.push_str(block["text"].as_str()?),
            "resource_link" => text.push_str(&format!("\n<{}>\n", block["uri"].as_str()?)),
            "resource" => {
                let resource = &block["resource"];
                text.push_str(&format!(
                    "\n{}:\n{}\n",
                    resource["uri"].as_str()?,
                    resource["text"].as_str()?
                ));
            }
            _ => return None,
        }
    }
    (!text.trim().is_empty()).then_some(text)
}

// Mullama emits one JSON data line per SSE event. Frame bytes before decoding
// UTF-8: TCP chunks can split a character or contain several complete events.
fn completion(request: reqwest::RequestBuilder) -> Events {
    stream::once(async move {
        let response = request.send().await.map_err(|e| {
            format!("Cannot reach Mullama; start `mullama serve --model <model>`: {e}")
        })?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.json::<Value>().await.unwrap_or_default();
            let message = body["error"]["message"]
                .as_str()
                .unwrap_or("Chat request failed");
            return Err(format!("Mullama {status}: {message}"));
        }
        let bytes = StreamReader::new(response.bytes_stream().map_err(io::Error::other));
        Ok(
            FramedRead::new(bytes, LinesCodec::new_with_max_length(MAX_LINE))
                .map_err(|e| e.to_string()),
        )
    })
    .try_flatten()
    .chain(stream::once(async {
        Err("Incomplete Mullama response".into())
    }))
    .boxed()
}

impl Agent {
    fn receive(&mut self, line: &str) -> Option<Value> {
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            return Some(error(&Value::Null, -32700, "Parse error"));
        };
        let id = &msg["id"];
        if msg["jsonrpc"] != "2.0"
            || !msg["method"].is_string()
            || !(id.is_null() || id.is_string() || id.is_number())
        {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        let params = &msg["params"];
        let sid = params["sessionId"].as_str().unwrap_or_default();
        if msg.get("id").is_none() {
            if msg["method"] == "session/cancel" {
                self.streams.remove(sid);
                let turn = self.sessions.get_mut(sid)?.pending.take()?;
                return Some(success(&turn.id, json!({"stopReason":"cancelled"})));
            }
            return None;
        }
        Some(match msg["method"].as_str()? {
            "initialize" if self.initialized => error(id, -32600, "Already initialized"),
            "initialize" if !params["protocolVersion"].is_u64() => {
                error(id, -32602, "Expected protocolVersion")
            }
            "initialize" => {
                self.initialized = true;
                success(
                    id,
                    json!({
                        "protocolVersion":1,
                        "agentInfo":{"name":"mullama","version":env!("CARGO_PKG_VERSION")},
                        "authMethods":[],
                        "agentCapabilities":{"promptCapabilities":{"embeddedContext":true}}
                    }),
                )
            }
            _ if !self.initialized => error(id, -32002, "Initialize first"),
            "session/new" => {
                let sid = format!("mullama-{:032x}", rand::random::<u128>());
                self.sessions.insert(sid.clone(), Session::default());
                success(id, json!({"sessionId":sid}))
            }
            "session/prompt" => {
                let Some(session) = self.sessions.get_mut(sid) else {
                    return Some(error(id, -32602, "Unknown session"));
                };
                if session.pending.is_some() {
                    return Some(error(id, -32000, "Prompt already in progress"));
                }
                let Some(text) = prompt(&params["prompt"]) else {
                    return Some(error(
                        id,
                        -32602,
                        "Expected text, resource links or embedded text",
                    ));
                };
                let user = json!({"role":"user","content":text});
                let messages: Vec<_> = session.history.iter().chain([&user]).collect();
                let mut request = self
                    .server
                    .post(format!(
                        "http://127.0.0.1:{}/v1/chat/completions",
                        self.port
                    ))
                    .json(&json!({"model":self.model,"stream":true,"messages":messages}));
                if let Ok(key) = std::env::var("MULLAMA_API_KEY") {
                    request = request.bearer_auth(key);
                }
                self.streams.insert(sid.to_owned(), completion(request));
                session.pending = Some(Turn {
                    id: id.clone(),
                    user,
                    answer: String::new(),
                    stop: "end_turn",
                });
                return None;
            }
            _ => error(id, -32601, "Method not found"),
        })
    }

    fn event(&mut self, sid: &str, line: Result<String, String>) -> Option<Value> {
        let session = self.sessions.get_mut(sid)?;
        let turn = session.pending.as_mut()?;
        let result = match line {
            Err(message) => error(&turn.id, -32603, &message),
            Ok(line) => {
                let data = line.strip_prefix("data:")?.trim();
                if data == "[DONE]" {
                    session.history.push(turn.user.take());
                    session
                        .history
                        .push(json!({"role":"assistant","content":turn.answer}));
                    success(&turn.id, json!({"stopReason":turn.stop}))
                } else {
                    let chunk = serde_json::from_str::<Value>(data).unwrap_or_default();
                    let choice = &chunk["choices"][0];
                    if choice.is_object() {
                        if choice["finish_reason"] == "length" {
                            turn.stop = "max_tokens";
                        }
                        let text = choice["delta"]["content"]
                            .as_str()
                            .filter(|s| !s.is_empty())?;
                        turn.answer.push_str(text);
                        return Some(json!({"jsonrpc":"2.0","method":"session/update","params":{
                            "sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk",
                            "content":{"type":"text","text":text}}
                        }}));
                    }
                    error(&turn.id, -32603, "Invalid Mullama stream event")
                }
            }
        };
        session.pending = None;
        self.streams.remove(sid);
        Some(result)
    }
}

pub(super) async fn run(
    model: Option<String>,
    port: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut agent = Agent {
        initialized: false,
        model,
        port,
        server: reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        sessions: HashMap::new(),
        streams: StreamMap::new(),
    };
    let mut input = FramedRead::new(
        BufReader::new(tokio::io::stdin()),
        LinesCodec::new_with_max_length(MAX_LINE),
    );
    let mut output = tokio::io::stdout();
    loop {
        let response = tokio::select! {
            line = input.next() => match line {
                Some(line) => agent.receive(&line?),
                None => break,
            },
            Some((sid,event)) = agent.streams.next(), if !agent.streams.is_empty() => agent.event(&sid,event),
        };
        if let Some(response) = response {
            let mut bytes = serde_json::to_vec(&response)?;
            bytes.push(b'\n');
            output.write_all(&bytes).await?;
            output.flush().await?;
        }
    }
    Ok(())
}

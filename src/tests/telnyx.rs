//! A loopback stand-in for api.telnyx.com/v2.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::support::assistant_json;
use crate::config::{ApiKey, KeySource};
use crate::json::Object;
use crate::telnyx::Telnyx;

pub const KEY: &str = "KEY-test-1234567890";
pub const CALL: &str = "v3:call";

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub body: Value,
    pub authorization: Option<String>,
}

pub struct Reply {
    pub status: u16,
    pub body: Value,
}

pub fn ok(body: Value) -> Option<Reply> {
    Some(Reply { status: 200, body })
}

pub fn data(value: Value) -> Option<Reply> {
    ok(json!({ "data": value }))
}

pub fn fail(status: u16, title: &str) -> Option<Reply> {
    Some(Reply {
        status,
        body: json!({ "errors": [{ "title": title }] }),
    })
}

type Override = Box<dyn FnMut(&Request) -> Option<Reply> + Send>;

/// One Telnyx account with one call on it. A test moves the call along by changing the fields.
pub struct World {
    pub assistants: Vec<Value>,
    pub numbers: Vec<Value>,
    pub app: Value,
    pub number_voice: Value,
    pub voices: Vec<Value>,
    pub models: Vec<Value>,
    pub keys: Vec<String>,
    pub shared_tools: Vec<Value>,
    pub recordings: Vec<Value>,
    /// What people said on the call.
    pub messages: Vec<Value>,
    /// Someone picked up, so there is a conversation.
    pub answered: bool,
    pub ended: bool,
    /// Whether the end of the call has a quality record.
    pub quality: bool,
    /// Answers before the rest, for failures.
    pub first: Option<Override>,
    pub requests: Vec<Request>,
}

impl Default for World {
    fn default() -> Self {
        Self {
            assistants: vec![assistant_json()],
            numbers: vec![
                json!({ "id": "n1", "phone_number": "+13125550100", "connection_id": "c-ivr", "connection_name": "Main IVR" }),
                json!({ "id": "n2", "phone_number": "+13125550101" }),
            ],
            app: json!({ "friendly_name": "ai-app", "voice_url": "https://api.telnyx.com/x", "inbound": { "sip_subdomain": "ada", "channel_limit": null } }),
            number_voice: json!({ "inbound_call_screening": "disabled" }),
            voices: Vec::new(),
            models: Vec::new(),
            keys: Vec::new(),
            shared_tools: Vec::new(),
            recordings: Vec::new(),
            messages: Vec::new(),
            answered: true,
            ended: false,
            quality: true,
            first: None,
            requests: Vec::new(),
        }
    }
}

const ENDED_AT: &str = "2026-12-27T10:01:05Z";

impl World {
    pub fn says(&mut self, role: &str, text: &str) {
        let at = format!("2026-12-27T10:00:{:02}Z", self.messages.len());
        self.messages
            .push(json!({ "role": role, "text": text, "sent_at": at }));
    }

    /// The voice agent asks pi something.
    pub fn asks(&mut self, id: &str, question: &str) {
        let at = format!("2026-12-27T10:00:{:02}Z", self.messages.len());
        let arguments = json!({ "question_for_pi": question }).to_string();
        let call = json!({ "id": id, "type": "function", "function": { "name": "ask_pi", "arguments": arguments } });
        self.messages.push(
            json!({ "role": "assistant", "text": null, "tool_calls": [call], "sent_at": at }),
        );
    }

    /// The bodies sent to paths that end like this, in order.
    pub fn sent(&self, method: &str, path_end: &str) -> Vec<Value> {
        self.requests
            .iter()
            .filter(|request| request.method == method && request.path.ends_with(path_end))
            .map(|request| request.body.clone())
            .collect()
    }

    /// Every request that changes something, as `METHOD path`.
    pub fn changes(&self) -> Vec<String> {
        self.requests
            .iter()
            .filter(|request| request.method != "GET")
            .map(|request| format!("{} {}", request.method, request.path))
            .collect()
    }

    fn answer(&mut self, request: &Request) -> Option<Reply> {
        if let Some(first) = &mut self.first
            && let Some(reply) = first(request)
        {
            return Some(reply);
        }
        let steps: Vec<&str> = request.path.trim_matches('/').split('/').collect();
        let get = request.method == "GET";
        match steps.as_slice() {
            ["ai", "assistants"] if get => data(json!(self.assistants)),
            ["ai", "assistants"] => {
                let mut created = assistant_json();
                merge(&mut created, &request.body);
                created["id"] = json!("assistant-new");
                created["telephony_settings"]["default_texml_app_id"] = json!("app-1");
                self.assistants.push(created.clone());
                ok(created)
            }
            ["ai", "assistants", id] => {
                let assistant = self.assistants.iter_mut().find(|item| item["id"] == *id)?;
                merge(assistant, &request.body);
                ok(assistant.clone())
            }
            ["ai", "assistants", id, "tools", _] => {
                let assistant = self.assistants.iter_mut().find(|item| item["id"] == *id)?;
                assistant["tools"] = if request.method == "PUT" {
                    json!([{ "type": "update_dynamic_variables", "update_dynamic_variables": { "name": "ask_pi" } }])
                } else {
                    json!([])
                };
                ok(json!({}))
            }
            ["ai", "tools"] if get => data(json!(self.shared_tools)),
            ["ai", "tools"] => ok(json!({ "id": "tool-1" })),
            ["ai", "openai", "models"] => data(json!(self.models)),
            ["ai", "openai", "chat", "completions"] => ok(json!({})),
            ["ai", "conversations", "quality"] => data(json!([
                { "assistant_version_id": "version-1", "response_latency_p50_ms": 1100, "response_latency_p95_ms": 1900 }
            ])),
            ["ai", "conversations"] if !self.answered => data(json!([])),
            ["ai", "conversations"] => {
                data(json!([{ "id": "conv-1", "metadata": { "call_control_id": CALL } }]))
            }
            ["ai", "conversations", _, "messages"] => data(json!(self.messages)),
            ["ai", "conversations", _, "quality"] if self.ended && self.quality => data(
                json!({ "ended_at": ENDED_AT, "end_reason": "assistant_hangup", "duration_ms": 42_000 }),
            ),
            ["texml", "ai_calls", _] => ok(json!({ "call_sid": CALL })),
            ["texml_applications", _] => {
                merge(&mut self.app, &request.body);
                data(self.app.clone())
            }
            ["calls", _, "actions", _] => data(json!({ "result": "ok" })),
            ["calls", _] if self.ended => {
                data(json!({ "is_alive": false, "end_time": ENDED_AT, "call_duration": 66 }))
            }
            ["calls", _] => data(json!({ "is_alive": true })),
            ["phone_numbers"] => {
                let part = request.query.get("filter[phone_number]");
                let matches = |number: &&Value| {
                    part.is_none_or(|part| number["phone_number"].to_string().contains(part))
                };
                let found: Vec<&Value> = self.numbers.iter().filter(matches).collect();
                data(json!(found))
            }
            ["phone_numbers", _, "voice"] => {
                merge(&mut self.number_voice, &request.body);
                data(self.number_voice.clone())
            }
            ["phone_numbers", id] => {
                let number = self.numbers.iter_mut().find(|item| item["id"] == *id)?;
                merge(number, &request.body);
                data(number.clone())
            }
            ["integration_secrets"] if get => {
                let keys = self.keys.iter().map(|key| json!({ "identifier": key }));
                data(keys.collect())
            }
            ["integration_secrets"] => {
                self.keys
                    .push(request.body["identifier"].as_str()?.to_owned());
                data(json!({ "id": "s1" }))
            }
            ["text-to-speech", "voices"] => ok(json!({ "voices": self.voices })),
            ["text-to-speech", "speech"] => ok(json!({ "base64_audio": "SUQz" })),
            ["recordings"] => data(json!(self.recordings)),
            ["recordings", _] => {
                self.recordings.clear();
                ok(json!({}))
            }
            ["files", _] => ok(json!("audio")),
            ["pricing", "products", product] => data(prices(product)),
            _ => None,
        }
    }
}

/// Entries copied from the public catalog on 2026-12-26.
fn prices(product: &str) -> Value {
    match product {
        "voice-ai" => json!([
            { "name": "Call Control Features S2S Voice AI Assistant - per minute", "rate": 0.005 },
            { "name": "Call Control Features Voice AI Assistant - per minute", "rate": 0.05 },
        ]),
        "voice-api" => json!([
            { "name": "Call Control Termination Usage Cost - amount is per minute", "rate": 0.002 },
            { "name": "Call Control Termination AI Usage Cost - amount is per minute", "rate": 0.002 },
            { "name": "Call Control Features AiCoustics Noise Suppression - charge is per minute.", "rate": 0.003 },
            { "name": "Cost associated with recording audio during an termination call - amount is per minute", "rate": 0.002 },
            { "name": "Call Control Features Premium AMD", "rate": 0.0065 },
            { "name": "Call Control Features Minimax Text-To-Speech - per character", "rate": 0.00004 },
            { "name": "Call Control Features Generative Text-To-Speech - per character", "rate": 0.000045 },
            { "name": "Call Control Features Neural Text-To-Speech - per character", "rate": 0.000024 },
            { "name": "Call Control Features Minimax Text-To-Speech AI - per character", "rate": 0.00003 },
        ]),
        "elastic-sip-outbound" => json!([
            { "description": "Trunking Outbound Minute - United States - Alaska (Zone 3)", "rate": "0.07" },
            { "description": "Trunking Outbound Minute - United States 48 (Zone 1)", "rate": "0.005" },
        ]),
        _ => json!([]),
    }
}

fn merge(target: &mut Value, change: &Value) {
    if let (Some(target), Some(change)) = (target.as_object_mut(), change.as_object()) {
        let change: Object = change.clone();
        target.extend(change);
    }
}

/// Telnyx as a server on this machine. It stops when it is dropped.
pub struct MockTelnyx {
    pub base_url: String,
    world: Arc<Mutex<World>>,
    server: JoinHandle<()>,
}

impl Drop for MockTelnyx {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl MockTelnyx {
    pub async fn start(world: World) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v2", listener.local_addr().unwrap());
        let world = Arc::new(Mutex::new(world));
        let shared = world.clone();
        let server = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, shared.clone()));
            }
        });
        Self {
            base_url,
            world,
            server,
        }
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    pub fn client(&self) -> Telnyx {
        let key = ApiKey::new(KEY, KeySource::File);
        Telnyx::new(reqwest::Client::new(), &key, &self.base_url)
    }
}

async fn serve(stream: TcpStream, world: Arc<Mutex<World>>) {
    let mut stream = BufReader::new(stream);
    while let Some(request) = read_request(&mut stream).await {
        let reply = {
            let mut world = world.lock().unwrap();
            world.requests.push(request.clone());
            world.answer(&request)
        };
        let reply = reply.unwrap_or_else(|| Reply {
            status: 404,
            body: json!({ "errors": [{ "code": "10005", "title": "Resource not found", "detail": format!("{} {}", request.method, request.path) }] }),
        });
        let body = reply.body.to_string();
        let answer = format!(
            "HTTP/1.1 {} Answer\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            reply.status,
            body.len()
        );
        if stream.write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn read_request(stream: &mut BufReader<TcpStream>) -> Option<Request> {
    let mut line = String::new();
    stream.read_line(&mut line).await.ok().filter(|n| *n > 0)?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
    let (mut length, mut authorization) = (0, None);
    loop {
        let mut header = String::new();
        stream.read_line(&mut header).await.ok()?;
        let Some((name, value)) = header.trim().split_once(':') else {
            break;
        };
        match name.to_lowercase().as_str() {
            "content-length" => length = value.trim().parse().ok()?,
            "authorization" => authorization = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.ok()?;
    let url = reqwest::Url::parse(&format!("http://mock{target}")).ok()?;
    let query = url.query_pairs();
    Some(Request {
        method,
        path: url.path().trim_start_matches("/v2").to_owned(),
        query: query
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect(),
        body: serde_json::from_slice(&body).unwrap_or_default(),
        authorization,
    })
}

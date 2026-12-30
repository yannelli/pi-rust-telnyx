//! A scripted pi around the SDK's test host.

use std::collections::VecDeque;
use std::time::Duration;

use pi_ext_sdk::style::visible_width;
use pi_ext_sdk::test_util::TestHost;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{Instant, timeout, timeout_at};

use super::support::{key_data, plain};
use super::telnyx::{KEY, MockTelnyx, World};
use crate::app::Environment;
use crate::config::{ApiKey, CallConfig, KeySource, Paths};
use crate::extension;
use crate::phone::Owner;

/// The SDK's host gives up after 5 seconds without a message.
const QUIET: Duration = Duration::from_secs(4);

/// A pi session with the extension loaded and Telnyx next to it.
pub struct Pi {
    host: TestHost,
    pub telnyx: MockTelnyx,
    pub paths: Paths,
    mode: &'static str,
    next_id: u64,
    /// The open panel: its surface and the request that waits for it to close.
    panel: Option<(String, Value)>,
    lines: Vec<String>,
    /// Requests and notifications from the extension, except for panel updates.
    pub seen: Vec<(String, Value)>,
    /// Answers to dialogs and `exec`, in order.
    pub answers: VecDeque<Value>,
    /// Leaves `exec` without an answer.
    pub hold_exec: bool,
    pub active_tools: Vec<String>,
    results: Vec<(u64, Value)>,
    _dir: TempDir,
}

/// A finished setup that belongs to Ada, with Grace as a contact.
pub fn configured() -> CallConfig {
    let mut config = CallConfig {
        assistant_id: Some("assistant-1".into()),
        texml_app_id: Some("app-1".into()),
        from: Some("+13125550100".into()),
        owner: Owner {
            name: Some("Ada".into()),
            number: Some("+15551230000".into()),
        },
        ..CallConfig::default()
    };
    config.contacts.set("Grace", "+15559870000");
    config
}

impl Pi {
    /// Starts a session in the TUI with a finished setup.
    pub async fn tui(world: World) -> Self {
        Self::start("tui", world, Some(configured())).await
    }

    /// Starts a session. Without a config, the extension is new here.
    pub async fn start(mode: &'static str, world: World, config: Option<CallConfig>) -> Self {
        let telnyx = MockTelnyx::start(world).await;
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let config = config.map(|config| CallConfig {
            base_url: telnyx.base_url.clone(),
            ..config
        });
        if let Some(config) = config {
            config.save(&paths).unwrap();
            ApiKey::new(KEY, KeySource::File).save(&paths).unwrap();
        }
        Self::open(mode, telnyx, dir, Environment::default()).await
    }

    pub async fn open(
        mode: &'static str,
        telnyx: MockTelnyx,
        dir: TempDir,
        environment: Environment,
    ) -> Self {
        let mut pi = Self {
            host: TestHost::start(extension(environment)),
            telnyx,
            paths: Paths::new(dir.path()),
            mode,
            next_id: 1,
            panel: None,
            lines: Vec::new(),
            seen: Vec::new(),
            answers: VecDeque::new(),
            hold_exec: false,
            active_tools: vec!["phone_call".into()],
            results: Vec::new(),
            _dir: dir,
        };
        let agent_dir = pi._dir.path().to_string_lossy().into_owned();
        let params = json!({
            "protocolVersion": 1, "piVersion": "1.4.4", "cwd": "/work", "agentDir": agent_dir,
            "mode": mode, "hasUI": pi.has_ui(), "flags": {}, "features": ["ui.getTheme", "theme_changed"],
        });
        let id = pi.request("initialize", params).await;
        pi.result(id).await;
        pi.host.notify("initialized", json!({})).await;
        pi.event("session_start", json!({})).await;
        pi
    }

    fn has_ui(&self) -> bool {
        matches!(self.mode, "tui" | "rpc")
    }

    fn ctx(&self) -> Value {
        json!({ "cwd": "/work", "mode": self.mode, "hasUI": self.has_ui(), "terminalWidth": 92, "flags": {} })
    }

    pub async fn request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.host.request(id, method, params).await;
        id
    }

    pub async fn event(&mut self, name: &str, event: Value) {
        let params = json!({ "name": name, "event": event, "ctx": self.ctx() });
        let id = self.request("event", params).await;
        self.result(id).await;
    }

    /// Starts a tool call.
    pub async fn call_tool(&mut self, name: &str, params: Value) -> u64 {
        let params =
            json!({ "name": name, "toolCallId": "t1", "params": params, "ctx": self.ctx() });
        self.request("tool.execute", params).await
    }

    /// Runs a tool to its end. A failure is its message.
    pub async fn tool(&mut self, name: &str, params: Value) -> Result<Value, String> {
        let id = self.call_tool(name, params).await;
        self.tool_result(id).await
    }

    pub async fn tool_result(&mut self, id: u64) -> Result<Value, String> {
        let answer = self.result(id).await;
        match answer.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap().to_owned()),
            None => Ok(answer["result"].clone()),
        }
    }

    pub async fn cancel(&mut self, id: u64) {
        self.host
            .notify("$/cancelRequest", json!({ "id": id }))
            .await;
    }

    /// Starts `/telnyx <args>`.
    pub async fn command(&mut self, args: &str) -> u64 {
        let params = json!({ "name": "telnyx", "args": args, "ctx": self.ctx() });
        self.request("command.run", params).await
    }

    /// The answer to a request of ours. The extension goes on meanwhile.
    pub async fn result(&mut self, id: u64) -> Value {
        loop {
            if let Some(at) = self.results.iter().position(|(other, _)| *other == id) {
                return self.results.remove(at).1;
            }
            self.pump().await;
        }
    }

    /// The parameters of the next message with this method.
    pub async fn wait_for(&mut self, method: &str) -> Value {
        loop {
            if let Some(at) = self.seen.iter().position(|(name, _)| name == method) {
                return self.seen.remove(at).1;
            }
            self.pump().await;
        }
    }

    /// The next notification to the user.
    pub async fn notice(&mut self) -> String {
        let params = self.wait_for("ui.notify").await;
        params["message"].as_str().unwrap().to_owned()
    }

    pub fn has_seen(&self, method: &str) -> bool {
        self.seen.iter().any(|(name, _)| name == method)
    }

    /// Handles messages until Telnyx got what the test waits for.
    pub async fn until(&mut self, done: impl Fn(&World) -> bool) {
        while !done(&self.telnyx.world()) {
            self.pump().await;
        }
    }

    /// Handles the messages that come within `time`.
    pub async fn run_for(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            let _ = timeout_at(end.min(Instant::now() + QUIET), self.pump()).await;
        }
    }

    /// Presses named keys, or types what is not the name of a key.
    pub async fn press(&mut self, keys: &[&str]) {
        for name in keys {
            let named = !name.chars().count().eq(&1) && NAMED_KEYS.contains(name);
            let (data, id) = if named {
                (key_data(name), json!(name))
            } else {
                (*name, Value::Null)
            };
            let (surface, _) = self.panel.as_ref().expect("a panel is open");
            let params = json!({ "surface": surface, "data": data, "key": id });
            self.host.notify("ui.key", params).await;
        }
    }

    pub async fn resize(&mut self, width: usize) {
        let (surface, _) = self.panel.as_ref().expect("a panel is open");
        let params = json!({ "surface": surface, "width": width });
        self.host.notify("ui.resize", params).await;
    }

    /// The panel once it shows `text`.
    pub async fn screen(&mut self, text: &str) -> String {
        loop {
            let screen = plain(&self.lines);
            if self.panel.is_some() && screen.contains(text) {
                return screen;
            }
            if timeout(QUIET, self.pump()).await.is_err() {
                panic!("no {text:?} on the screen:\n{screen}");
            }
        }
    }

    /// The panel once it no longer shows `text`.
    pub async fn screen_without(&mut self, text: &str) -> String {
        loop {
            let screen = plain(&self.lines);
            if !screen.contains(text) {
                return screen;
            }
            if timeout(QUIET, self.pump()).await.is_err() {
                panic!("still {text:?} on the screen:\n{screen}");
            }
        }
    }

    /// Moves the cursor down to the row with this label.
    pub async fn move_to(&mut self, label: &str) {
        let wanted = format!("▸ {label}");
        while !plain(&self.lines).contains(&wanted) {
            let before = self.lines.clone();
            self.press(&["down"]).await;
            while self.lines == before {
                self.pump().await;
            }
        }
    }

    /// The columns of the widest line on the panel.
    pub fn widest(&self) -> usize {
        let widths = self.lines.iter().map(|line| visible_width(line));
        widths.max().unwrap_or_default()
    }

    pub fn panel_is_open(&self) -> bool {
        self.panel.is_some()
    }

    /// pi closes the panel, for example at the end of the session.
    pub async fn close_panel(&mut self) {
        let (surface, request) = self.panel.take().expect("a panel is open");
        let params = json!({ "surface": surface });
        self.host.notify("ui.closed", params).await;
        self.host.answer(&request, json!({ "result": null })).await;
    }

    /// Handles one message of the extension as pi does.
    async fn pump(&mut self) {
        let message = self.host.recv().await;
        let text = message.to_string();
        assert!(!text.contains(KEY), "the key left the extension: {text}");
        let Some(method) = message["method"].as_str() else {
            let id = message["id"].as_u64().unwrap();
            self.results.push((id, message));
            return;
        };
        let params = message["params"].clone();
        match method {
            "ui.custom" => {
                let surface = params["surface"].as_str().unwrap().to_owned();
                self.panel = Some((surface, message["id"].clone()));
                self.lines = lines(&params);
                return;
            }
            "ui.update" => {
                let panel = self.panel.as_ref().map(|(surface, _)| surface.as_str());
                if params["surface"].as_str() == panel {
                    self.lines = lines(&params);
                    return;
                }
            }
            "ui.close" => {
                if let Some((_, request)) = self.panel.take() {
                    self.host.answer(&request, json!({ "result": null })).await;
                }
                return;
            }
            _ => {}
        }
        self.seen.push((method.to_owned(), params.clone()));
        if self.hold_exec && method == "exec" {
            return;
        }
        if let Some(id) = message.get("id") {
            let answer = self.answer(method, &params);
            self.host.answer(id, answer).await;
        }
    }

    fn answer(&mut self, method: &str, params: &Value) -> Value {
        match method {
            "ui.getTheme" => json!({ "fg": {}, "dim": [] }),
            "keybindings.get" => {
                json!({ "tui.select.cancel": "escape/ctrl+c", "app.tools.expand": "ctrl+o" })
            }
            "register.tool" => {
                self.active_tools
                    .push(params["name"].as_str().unwrap().to_owned());
                Value::Null
            }
            "tools.getActive" => json!(self.active_tools),
            "tools.setActive" => {
                self.active_tools = serde_json::from_value(params["names"].clone()).unwrap();
                Value::Null
            }
            "ui.select" | "ui.input" | "ui.confirm" | "exec" => {
                let answer = self.answers.pop_front();
                answer.unwrap_or_else(|| panic!("no answer for {method} {params}"))
            }
            _ => Value::Null,
        }
    }
}

const NAMED_KEYS: [&str; 11] = [
    "up",
    "down",
    "left",
    "right",
    "enter",
    "escape",
    "tab",
    "shift+tab",
    "ctrl+c",
    "ctrl+f",
    "ctrl+u",
];

fn lines(params: &Value) -> Vec<String> {
    serde_json::from_value(params["lines"].clone()).unwrap()
}

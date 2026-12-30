use std::error::Error as _;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde_json::Value;

use crate::config::ApiKey;
use crate::error::{Error, Result};
use crate::json::{number, text};

/// The largest page that every Telnyx list accepts.
const PAGE_SIZE: u32 = 100;
const TIMEOUT: Duration = Duration::from_secs(20);
const RAW_DETAIL_CHARS: usize = 200;

/// The API with one key. Clones share the connection pool.
#[derive(Debug, Clone)]
pub struct Telnyx {
    client: reqwest::Client,
    key: ApiKey,
    base_url: Arc<str>,
    timeout: Duration,
}

impl Telnyx {
    pub fn new(client: reqwest::Client, key: &ApiKey, base_url: &str) -> Self {
        Self {
            client,
            key: key.clone(),
            base_url: base_url.trim_end_matches('/').into(),
            timeout: TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub(crate) async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.request(Method::GET, path, query, None).await
    }

    pub(crate) async fn post(&self, path: &str, body: &Value) -> Result<Value> {
        self.request(Method::POST, path, &[], Some(body)).await
    }

    pub(crate) async fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        self.request(Method::PATCH, path, &[], Some(body)).await
    }

    pub(crate) async fn put(&self, path: &str) -> Result<Value> {
        self.request(Method::PUT, path, &[], None).await
    }

    pub(crate) async fn delete(&self, path: &str) -> Result<Value> {
        self.request(Method::DELETE, path, &[], None).await
    }

    /// The items of every page of a list.
    pub(crate) async fn get_all(&self, path: &str, filter: &[(&str, &str)]) -> Result<Vec<Value>> {
        let size = PAGE_SIZE.to_string();
        let mut items = Vec::new();
        for page in 1.. {
            let page_text = page.to_string();
            let mut query = filter.to_vec();
            query.extend([("page[size]", size.as_str()), ("page[number]", &page_text)]);
            let body = self.get(path, &query).await?;
            let last = page >= total_pages(&body);
            items.extend(into_list(body));
            if last {
                break;
            }
        }
        Ok(items)
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        #[cfg(test)]
        let _clock = crate::tests::support::hold_clock();
        let mut request = self
            .client
            .request(method.clone(), format!("{}{path}", self.base_url))
            .query(query)
            .bearer_auth(self.key.secret())
            .header("Accept", "application/json")
            .timeout(self.timeout);
        if let Some(body) = body {
            request = request.json(body);
        }
        let answer = async {
            let response = request.send().await?;
            let status = response.status();
            Ok::<_, reqwest::Error>((status, response.text().await?))
        };
        let (status, raw) = answer.await.map_err(|error| {
            let reason = describe_transport_error(error, self.timeout);
            Error::unreachable(format!(
                "Could not reach Telnyx ({method} {path}): {reason}"
            ))
        })?;

        let body: Value = serde_json::from_str(&raw).unwrap_or_else(|_| Value::String(raw.clone()));
        if status.is_success() {
            return Ok(body);
        }
        let status = status.as_u16();
        let detail = describe_error(&body, &raw);
        let message = format!("Telnyx {status} on {method} {path}: {detail}");
        Err(Error::status(message, status).hiding(self.key.secret()))
    }
}

/// The reason at the root, without the URL.
pub fn describe_transport_error(error: reqwest::Error, timeout: Duration) -> String {
    if error.is_timeout() {
        return format!("no answer within {}s", timeout.as_secs());
    }
    let error = error.without_url();
    let mut reason = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        reason = inner.to_string();
        source = inner.source();
    }
    reason
}

fn describe_error(body: &Value, raw: &str) -> String {
    let join = |parts: [Option<String>; 2], fallback: &str| {
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        if parts.is_empty() {
            fallback.to_owned()
        } else {
            parts.join(": ")
        }
    };
    if let Some(first) = body.pointer("/errors/0") {
        return join(
            [text(first, "title"), text(first, "detail")],
            "request failed",
        );
    }
    if let Some(first) = body.pointer("/detail/0") {
        let place = first.get("loc").and_then(Value::as_array).map(|steps| {
            let steps: Vec<String> = steps
                .iter()
                .map(|step| {
                    step.as_str()
                        .map_or_else(|| step.to_string(), str::to_owned)
                })
                .collect();
            steps.join(".")
        });
        let place = place.filter(|place| !place.is_empty());
        return join([place, text(first, "msg")], "validation failed");
    }
    if let Some(detail) = text(body, "detail") {
        return detail;
    }
    let raw: String = raw.chars().take(RAW_DETAIL_CHARS).collect();
    if raw.is_empty() {
        "request failed".into()
    } else {
        raw
    }
}

/// Most answers wrap the object in `data`. Assistants come without it.
pub(super) fn unwrap_data(mut body: Value) -> Value {
    match body.get_mut("data") {
        Some(data) if data.is_object() => data.take(),
        _ => body,
    }
}

pub(super) fn into_list(mut body: Value) -> Vec<Value> {
    match body.get_mut("data").map(Value::take) {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

pub(super) fn total_pages(body: &Value) -> u32 {
    number(body.pointer("/meta/total_pages")).map_or(1, |pages| pages as u32)
}

/// One path segment. The ":" of call ids such as `v3:abc` stays readable, as in the Telnyx docs.
pub(super) fn segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'():".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

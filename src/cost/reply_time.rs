use serde_json::{Value, json};
use tokio::time::Instant;

use crate::error::Result;
use crate::json::text;
use crate::telnyx::Telnyx;

/// What Telnyx measured on one call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CallSpeed {
    pub version_id: Option<String>,
    /// From the end of the person's sentence to the start of the reply.
    pub median_ms: f64,
    pub slow_ms: Option<f64>,
}

impl CallSpeed {
    pub(super) async fn load(telnyx: &Telnyx, assistant_id: &str) -> Result<Vec<Self>> {
        let calls = telnyx.reply_times(assistant_id).await?;
        let read = |call: &Value| {
            let ms = |key: &str| call.get(key).and_then(Value::as_f64);
            Some(Self {
                version_id: text(call, "assistant_version_id"),
                median_ms: ms("response_latency_p50_ms")?,
                slow_ms: ms("response_latency_p95_ms"),
            })
        };
        Ok(calls.iter().filter_map(read).collect())
    }
}

/// How long the voice agent takes to reply, from calls with the current settings when there are any.
pub fn describe_reply_time(speeds: &[CallSpeed], version_id: Option<&str>) -> String {
    if speeds.is_empty() {
        return "Reply time: Telnyx measures it on each call. No calls yet.".into();
    }
    let is_current = |speed: &&CallSpeed| {
        speed.version_id.is_some() && speed.version_id.as_deref() == version_id
    };
    let current: Vec<&CallSpeed> = speeds.iter().filter(is_current).collect();
    let is_measured = !current.is_empty();
    let used = if is_measured {
        current
    } else {
        speeds.iter().collect()
    };
    let calls = match used.len() {
        1 => "1 call".to_owned(),
        count => format!("{count} calls"),
    };
    let which = if is_measured {
        format!("{calls} with these settings")
    } else {
        format!("your last {calls}, before the latest change")
    };
    let slow = median(used.iter().filter_map(|speed| speed.slow_ms))
        .map(|ms| format!(", {} at the slow end", seconds(ms)))
        .unwrap_or_default();
    let typical = median(used.iter().map(|speed| speed.median_ms)).unwrap_or_default();
    format!("Replies in about {}{slow} ({which})", seconds(typical))
}

/// How long the model and the voice each take to answer a tiny request from this computer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedTest {
    pub model_ms: f64,
    pub voice_ms: f64,
}

impl SpeedTest {
    /// One request at a time, so the two do not slow each other down.
    pub async fn run(telnyx: &Telnyx, model: &str, voice: &str) -> Result<Self> {
        let time = async |path: &str, body: Value| {
            let started = Instant::now();
            telnyx.post(path, &body).await?;
            Ok::<f64, crate::error::Error>(started.elapsed().as_secs_f64() * 1000.0)
        };
        let question = json!([{ "role": "user", "content": "Say OK." }]);
        let chat = json!({ "model": model, "messages": question, "max_tokens": 1 });
        let speech = json!({ "voice": voice, "text": "OK.", "output_type": "base64_output" });
        Ok(Self {
            model_ms: time("/ai/openai/chat/completions", chat).await?,
            voice_ms: time("/text-to-speech/speech", speech).await?,
        })
    }
}

/// `1.1 s`
pub fn seconds(ms: f64) -> String {
    format!("{:.1} s", ms / 1000.0)
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut sorted: Vec<f64> = values.collect();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    let upper = *sorted.get(middle)?;
    if sorted.len() % 2 == 1 {
        return Some(upper);
    }
    Some((sorted[middle - 1] + upper) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_calls_made_with_the_current_settings() {
        let speed = |version: &str, median_ms, slow_ms| CallSpeed {
            version_id: Some(version.into()),
            median_ms,
            slow_ms,
        };
        let speeds = [speed("v2", 900.0, Some(1500.0)), speed("v1", 3000.0, None)];
        assert_eq!(
            describe_reply_time(&speeds, Some("v2")),
            "Replies in about 0.9 s, 1.5 s at the slow end (1 call with these settings)"
        );
        let before = describe_reply_time(&speeds, Some("v3"));
        assert!(before.contains("about 1.9 s"), "{before}");
        assert!(before.contains("your last 2 calls, before the latest change"));
        assert!(describe_reply_time(&[], Some("v3")).contains("No calls yet"));
    }
}

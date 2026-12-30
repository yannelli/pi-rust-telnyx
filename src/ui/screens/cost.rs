use std::sync::Arc;

use pi_ext_sdk::KeyInput;

use crate::account::Account;
use crate::cost::{
    CostData, CostEstimate, CostInput, Per, SpeedTest, describe_reply_time, money, seconds,
    whole_minutes,
};
use crate::error::Result;
use crate::models::{ModelChoice, read_models};
use crate::telnyx::{Assistant, AssistantSettings};
use crate::ui::card::Hint;
use crate::ui::keys::pressed;
use crate::ui::paint::{Paint, Tone};
use crate::ui::screen::{Cx, Load, Screen, Step};
use crate::ui::text::{pad, wrap};

const PRICES_URL: &str = "telnyx.com/pricing/voice-ai-agents";
/// Assumed until there are calls to measure.
const USUAL_MINUTES: f64 = 5.0;
const LABEL_WIDTH: usize = 18;

/// The usual length of a finished call.
fn usual_minutes(cx: &Cx) -> f64 {
    let lengths: Vec<u64> = cx
        .calls
        .iter()
        .filter_map(|call| call.record.duration_secs)
        .filter(|secs| *secs > 0)
        .collect();
    if lengths.is_empty() {
        return USUAL_MINUTES;
    }
    lengths.iter().sum::<u64>() as f64 / lengths.len() as f64 / 60.0
}

fn estimate(
    cx: &Cx,
    data: &CostData,
    settings: &AssistantSettings,
    model: Option<&ModelChoice>,
) -> CostEstimate {
    CostEstimate::new(&CostInput {
        settings,
        model,
        token_prices: model.and_then(|model| data.token_prices(model)),
        prices: &data.prices,
        detects_voicemail: cx.config.voicemail,
        to: cx.config.owner.number.as_deref(),
    })
}

/// The estimate under the voice and model settings. It follows the draft.
#[derive(Default)]
pub struct CostSummary(Option<Arc<CostData>>);

impl CostSummary {
    /// Loads prices into `slot` of the current screen. The settings work without them, and Cost and
    /// speed shows why they failed.
    pub fn load<S: Screen>(cx: &Cx, account: &Account, slot: fn(&mut S) -> &mut Self) {
        let account = account.clone();
        let work = async move { account.costs().await };
        cx.run(work, move |screen: &mut S, _, costs| {
            if let Ok(costs) = costs {
                slot(screen).0 = Some(costs);
            }
            Step::Stay
        });
    }

    pub fn draw(
        &self,
        cx: &Cx,
        settings: &AssistantSettings,
        model: Option<&ModelChoice>,
        width: usize,
    ) -> Vec<String> {
        let Some(data) = &self.0 else {
            return Vec::new();
        };
        let text = estimate(cx, data, settings, model).describe(usual_minutes(cx));
        let mut lines = vec![String::new()];
        lines.extend(cx.paint.paragraph(Tone::Accent, &text, width));
        lines
    }
}

enum Test {
    Running,
    Done(SpeedTest),
    Failed(String),
}

/// What a call costs and how fast the voice agent replies with the saved settings.
pub struct CostScreen {
    account: Account,
    state: Load<(Assistant, Arc<CostData>)>,
    test: Option<Test>,
}

impl CostScreen {
    pub fn new(account: Account) -> Self {
        Self {
            account,
            state: Load::Loading,
            test: None,
        }
    }

    fn load(&self, cx: &Cx) {
        let account = self.account.clone();
        let work = async move { tokio::try_join!(account.assistant(), account.costs()) };
        cx.run(work, |screen: &mut Self, _, loaded| {
            screen.state = loaded.into();
            Step::Stay
        });
    }

    fn run_test(&mut self, cx: &Cx) {
        let Some((assistant, _)) = self.state.ready() else {
            return;
        };
        let voice = assistant.settings.voice_id().to_owned();
        let model = read_models(&assistant.models).main;
        let model = model.filter(|model| model.base_url.is_none() && !voice.is_empty());
        let Some(model) = model else {
            let why = "The test works with a model on Telnyx and a chosen voice. Telnyx holds other providers' keys.";
            self.test = Some(Test::Failed(why.into()));
            return;
        };
        self.test = Some(Test::Running);
        let telnyx = self.account.telnyx.clone();
        let work = async move { SpeedTest::run(&telnyx, &model.id, &voice).await };
        cx.run(work, |screen: &mut Self, _, result: Result<SpeedTest>| {
            screen.test = Some(match result {
                Ok(test) => Test::Done(test),
                Err(error) => Test::Failed(error.to_string()),
            });
            Step::Stay
        });
    }

    fn test_lines(&self, paint: &Paint, width: usize) -> Vec<String> {
        match &self.test {
            None => Vec::new(),
            Some(Test::Running) => vec![paint.accent("Testing the model and the voice…")],
            Some(Test::Failed(error)) => paint.paragraph(Tone::Error, error, width),
            Some(Test::Done(test)) => {
                let text = format!(
                    "Test from this computer: model {} + voice {}. A call adds the wait for the end of their sentence.",
                    seconds(test.model_ms),
                    seconds(test.voice_ms)
                );
                wrap(&text, width)
            }
        }
    }
}

fn breakdown(paint: &Paint, estimate: &CostEstimate) -> Vec<String> {
    let line = |line: &crate::cost::CostLine| {
        let amount = match (line.amount, line.per) {
            (None, _) => "—".to_owned(),
            (Some(amount), Per::Minute) => money(amount),
            (Some(amount), Per::Call) => format!("{} a call", money(amount)),
        };
        let label = pad(&paint.muted(line.label), LABEL_WIDTH);
        if line.note.is_empty() {
            format!("{label} {amount}")
        } else {
            format!("{label} {} {}", pad(&amount, 14), paint.dim(&line.note))
        }
    };
    estimate.lines.iter().map(line).collect()
}

impl Screen for CostScreen {
    fn title(&self) -> String {
        "Cost and speed".into()
    }

    fn start(&mut self, cx: &mut Cx) {
        self.load(cx);
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let paint = &cx.paint;
        let loading = "Getting prices and call times from Telnyx…";
        if let Some(lines) = self.state.placeholder(cx, loading, width) {
            return lines;
        }
        let Some((assistant, data)) = self.state.ready() else {
            return Vec::new();
        };
        let model = read_models(&assistant.models).main;
        let estimate = estimate(cx, data, &assistant.settings, model.as_ref());
        let minutes = whole_minutes(usual_minutes(cx));
        let total = |label: &str, amount: f64| {
            let amount = paint.accent(&format!("about {}", money(amount)));
            format!(
                "{} {}",
                pad(&paint.bold(label), LABEL_WIDTH),
                paint.bold(&amount)
            )
        };
        let mut lines = breakdown(paint, &estimate);
        lines.push(String::new());
        lines.push(total("A minute", estimate.per_minute));
        lines.push(total(
            &format!("A {minutes}-minute call"),
            estimate.call(minutes),
        ));
        lines.push(String::new());
        let reply = describe_reply_time(&data.speeds, assistant.version_id.as_deref());
        lines.extend(wrap(&reply, width));
        lines.extend(self.test_lines(paint, width));
        lines.push(String::new());
        let note = format!(
            "An estimate from Telnyx's public prices, with whole minutes billed. Volume discounts and taxes are not in it. {PRICES_URL}"
        );
        lines.extend(paint.paragraph(Tone::Muted, &note, width));
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        let ready = || vec![("t", "test speed"), ("esc", "back")];
        self.state.placeholder_hints().unwrap_or_else(ready)
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if matches!(self.state, Load::Failed(_)) && cx.keys.is_confirm(input) {
            self.state = Load::Loading;
            self.load(cx);
        } else if pressed(input, "t") && !matches!(self.test, Some(Test::Running)) {
            self.run_test(cx);
        }
        Step::Stay
    }
}

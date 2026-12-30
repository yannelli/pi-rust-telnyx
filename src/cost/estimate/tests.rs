use serde_json::json;

use super::*;
use crate::tests::support::assistant;
use crate::tests::telnyx::{MockTelnyx, World};

const GLM: TokenPrices = TokenPrices {
    prompt: 1.35,
    cached: 0.27,
    completion: 4.5,
};

async fn prices() -> PriceList {
    let mock = MockTelnyx::start(World::default()).await;
    PriceList::load(&mock.client()).await.unwrap()
}

struct Case {
    settings: AssistantSettings,
    model: ModelChoice,
    token_prices: Option<TokenPrices>,
    to: &'static str,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            settings: assistant().settings,
            model: ModelChoice {
                id: "zai-org/GLM-5.3-Flash".into(),
                ..ModelChoice::default()
            },
            token_prices: Some(GLM),
            to: "+15551230000",
        }
    }
}

impl Case {
    fn estimate(&self, prices: &PriceList) -> CostEstimate {
        CostEstimate::new(&CostInput {
            settings: &self.settings,
            model: Some(&self.model),
            token_prices: self.token_prices,
            prices,
            detects_voicemail: true,
            to: Some(self.to),
        })
    }

    fn amount(&self, prices: &PriceList, label: &str) -> Option<f64> {
        let estimate = self.estimate(prices);
        let mut lines = estimate.lines.iter();
        lines.find(|line| line.label == label)?.amount
    }
}

#[tokio::test]
async fn adds_up_telnyxs_prices_and_matches_its_own_model_estimate() {
    let prices = prices().await;
    let case = Case::default();
    let estimate = case.estimate(&prices);
    let model = case.amount(&prices, "Model").unwrap();
    // Telnyx's pricing page shows $0.0064 a minute for GLM 5.3 Flash.
    assert!((model - 0.0064).abs() < 0.0003, "{model}");
    let expected = 0.05 + model + 0.002 + 0.005 + 0.003;
    assert!((estimate.per_minute - expected).abs() < 1e-9);
    assert_eq!(estimate.per_call, 0.0065);
    assert_eq!(
        estimate.describe(4.2),
        "About $0.07 a minute · $0.34 for 5 minutes"
    );
    // A short call is billed as a whole minute.
    assert_eq!(estimate.call(0.2), estimate.per_call + estimate.per_minute);
}

#[tokio::test]
async fn names_what_the_total_leaves_out() {
    let case = Case {
        model: ModelChoice {
            id: "gpt".into(),
            base_url: Some("https://api.openai.com/v1".into()),
            ..ModelChoice::default()
        },
        token_prices: None,
        to: "+4915112345678",
        ..Case::default()
    };
    let estimate = case.estimate(&prices().await);
    let text = estimate.describe(5.0);
    assert!(
        text.ends_with(", plus the model and phone network"),
        "{text}"
    );
    assert_eq!(
        estimate.lines[1].note,
        "OpenAI bills it and does not list prices"
    );
}

#[tokio::test]
async fn adds_recording_and_voices_of_other_providers() {
    let prices = prices().await;
    let voice = |id: &str| {
        let mut case = Case::default();
        case.settings.voice.insert("voice".into(), json!(id));
        let amount = case.amount(&prices, "Voice");
        amount.map(|amount| format!("{amount:.4}"))
    };
    // The price for assistants wins over the general one.
    let minimax = voice("minimax.speech-2.8-turbo.Goldie");
    assert_eq!(minimax.as_deref(), Some("0.0150"));
    let generative = voice("aws.Polly.Generative.Lucia");
    assert_eq!(generative.as_deref(), Some("0.0225"));
    assert_eq!(voice("aws.Polly.Joanna-Neural").as_deref(), Some("0.0120"));
    assert_eq!(voice("aws.Polly.Joanna"), None);
    assert_eq!(voice("ElevenLabs.x.y"), None);

    let mut recorded = Case::default();
    recorded.settings.telephony.remove("recording_settings");
    assert_eq!(recorded.amount(&prices, "Recording"), Some(0.002));
}

#[test]
fn small_amounts_are_not_rounded_to_nothing() {
    assert_eq!(
        [0.0, 0.0032, 0.0641, 1.5].map(money),
        ["$0", "$0.0032", "$0.06", "$1.50"]
    );
}

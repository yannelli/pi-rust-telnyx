//! What calls cost and how fast the voice agent replies.

mod estimate;
mod prices;
mod reply_time;

pub use estimate::{CostEstimate, CostInput, CostLine, Per, money, two_digits, whole_minutes};
pub use prices::PriceList;
pub use reply_time::{CallSpeed, SpeedTest, describe_reply_time, seconds};

use crate::error::Result;
use crate::models::{Model, ModelChoice, Provider, TokenPrices, provider_models, telnyx_models};
use crate::telnyx::Telnyx;

/// Prices and measurements for the Cost and speed screen and the estimates under other screens.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CostData {
    pub prices: PriceList,
    pub speeds: Vec<CallSpeed>,
    telnyx_models: Vec<Model>,
    openrouter_models: Vec<Model>,
}

impl CostData {
    pub async fn load(
        telnyx: &Telnyx,
        client: &reqwest::Client,
        assistant_id: &str,
    ) -> Result<Self> {
        // OpenRouter's price list is public, and only its own users need it.
        let openrouter_models = async {
            let assistant = telnyx.assistant(assistant_id).await?;
            let external = assistant.and_then(|assistant| assistant.models.external_llm);
            let url = Provider::OpenRouter.base_url();
            let in_use = external
                .as_ref()
                .and_then(|external| external.get("base_url")?.as_str());
            match url {
                Some(url) if in_use == Some(url) => provider_models(client, url, None).await,
                _ => Ok(Vec::new()),
            }
        };
        let (prices, speeds, telnyx_models, openrouter_models) = tokio::try_join!(
            PriceList::load(telnyx),
            CallSpeed::load(telnyx, assistant_id),
            telnyx_models(telnyx),
            openrouter_models,
        )?;
        Ok(Self {
            prices,
            speeds,
            telnyx_models,
            openrouter_models,
        })
    }

    pub fn token_prices(&self, choice: &ModelChoice) -> Option<TokenPrices> {
        let models = match choice.base_url.as_deref().map(Provider::at) {
            None => &self.telnyx_models,
            Some(Some(Provider::OpenRouter)) => &self.openrouter_models,
            Some(_) => return choice.prices,
        };
        choice.prices.or_else(|| {
            let model = models.iter().find(|model| model.id == choice.id)?;
            model.prices
        })
    }
}

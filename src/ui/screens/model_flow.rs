//! Choosing a model: from Telnyx's list, or a provider's URL, then its key, then its model.

use std::sync::Arc;

use super::pick::Pick;
use super::text_form::TextForm;
use crate::account::Account;
use crate::cost::two_digits;
use crate::models::{
    Model, ModelChoice, ModelKey, NewKey, Provider, provider_models, provider_name,
    public_url_error,
};
use crate::ui::field::TextField;
use crate::ui::list::Row;
use crate::ui::paint::Tone;
use crate::ui::screen::Step;

const MIN_KEY_LENGTH: usize = 8;

/// What the screens of one choice share.
struct Flow {
    account: Account,
    /// The model the slot has now.
    current: Option<ModelChoice>,
    done: Box<dyn Fn(ModelChoice) -> Step + Send + Sync>,
}

impl Flow {
    fn current_url(&self) -> Option<&str> {
        self.current.as_ref()?.base_url.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Provider(Provider),
    Model(Model),
}

/// Telnyx's models, with a way to another provider at the top. `done` gets the choice.
pub fn model_picker(
    title: &str,
    account: Account,
    current: Option<ModelChoice>,
    done: impl Fn(ModelChoice) -> Step + Send + Sync + 'static,
) -> Pick<Item> {
    let flow = Arc::new(Flow {
        account: account.clone(),
        current: current.clone(),
        done: Box::new(done),
    });
    let on_telnyx = current.filter(|current| current.base_url.is_none());
    Pick::new(title, "a model or company", move |item, _| match item {
        Item::Provider(provider) => Step::push(url_form(&flow, provider)),
        Item::Model(model) => pick_telnyx_model(&flow, model),
    })
    .load("Getting the models from Telnyx…", move || {
        let account = account.clone();
        async move { Ok(rows(&account.models().await?)) }
    })
    .current(move |item| match (item, &on_telnyx) {
        (Item::Model(model), Some(current)) => model.id == current.id,
        _ => false,
    })
    .help("Telnyx recommends the marked models for calls. It does not check the others on live calls.")
}

fn rows(models: &[Model]) -> Vec<Row<Item>> {
    let providers = Provider::ALL
        .into_iter()
        .enumerate()
        .map(|(index, provider)| {
            let url = provider.base_url().unwrap_or("any OpenAI-compatible URL");
            Row::new(Item::Provider(provider), provider.name())
                .detail(url)
                .heading((index == 0).then_some("With your own key"))
        });
    let models = models.iter().enumerate().map(|(index, model)| {
        model_row(model, Item::Model(model.clone())).heading((index == 0).then_some("On Telnyx"))
    });
    providers.chain(models).collect()
}

fn pick_telnyx_model(flow: &Arc<Flow>, model: Model) -> Step {
    let own = model.runs_on_telnyx();
    let choice = ModelChoice {
        id: model.id,
        prices: model.prices,
        ..ModelChoice::default()
    };
    if own {
        return (flow.done)(choice);
    }
    let next = flow.clone();
    Step::push(key_picker(flow, &model.owner, move |key| {
        (next.done)(ModelChoice {
            key,
            ..choice.clone()
        })
    }))
}

fn url_form(flow: &Arc<Flow>, provider: Provider) -> TextForm {
    let own_url = flow.current_url().filter(|url| Provider::at(url).is_none());
    let url = provider.base_url().or(own_url).unwrap_or_default();
    let field = TextField::new("Base URL")
        .value(url)
        .placeholder("https://api.example.com/v1")
        .validate(|url| public_url_error(url).map(str::to_owned));
    let flow = flow.clone();
    TextForm::new(provider.name(), field, move |url, _| {
        let url = url.trim_end_matches('/').to_owned();
        let next = flow.clone();
        Step::push(key_picker(&flow, &provider_name(&url), move |key| {
            Step::push(provider_model_picker(&next, url.clone(), key))
        }))
    })
    .help(
        "Telnyx calls this address during the call. It must speak the OpenAI chat completions API.",
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyItem {
    Paste,
    NoKey,
    Stored(String),
}

/// The provider keys stored on Telnyx, or a new one.
fn key_picker(
    flow: &Arc<Flow>,
    owner: &str,
    next: impl Fn(ModelKey) -> Step + Send + Sync + 'static,
) -> Pick<KeyItem> {
    let next = Arc::new(next);
    let title = format!("{owner} key");
    let form_title = title.clone();
    let telnyx = flow.account.telnyx.clone();
    let stored = flow.current.as_ref().map(|current| current.key.clone());
    Pick::new(title, "a key's name", move |item, _| match item {
        KeyItem::Paste => Step::push(key_form(&form_title, next.clone())),
        KeyItem::NoKey => next(ModelKey::None),
        KeyItem::Stored(name) => next(ModelKey::Stored(name)),
    })
    .load("Getting your stored keys from Telnyx…", move || {
        let telnyx = telnyx.clone();
        async move {
            let mut rows = vec![
                Row::new(KeyItem::Paste, "Paste a new key")
                    .detail("stored in Telnyx when you save"),
                Row::new(KeyItem::NoKey, "No key"),
            ];
            let names = telnyx.stored_keys().await?.into_iter().enumerate();
            rows.extend(names.map(|(index, name)| {
                Row::new(KeyItem::Stored(name.clone()), name)
                    .heading((index == 0).then_some("Stored in Telnyx"))
            }));
            Ok(rows)
        }
    })
    .current(move |item| match (item, &stored) {
        (KeyItem::Stored(name), Some(ModelKey::Stored(current))) => name == current,
        _ => false,
    })
    .help("Telnyx keeps provider keys as integration secrets and never shows them again.")
}

fn key_form(title: &str, next: Arc<impl Fn(ModelKey) -> Step + Send + Sync + 'static>) -> TextForm {
    let field = TextField::new("API key").secret().validate(|key| {
        let partial = key.chars().count() < MIN_KEY_LENGTH || key.contains(char::is_whitespace);
        partial.then(|| "Paste the whole key.".into())
    });
    TextForm::new(title, field, move |key, _| {
        next(ModelKey::New(NewKey::new(key)))
    })
    .help("pi sends it to Telnyx when you save and does not keep a copy.")
}

/// The provider's own models. An id that is not listed can be typed.
fn provider_model_picker(flow: &Arc<Flow>, base_url: String, key: ModelKey) -> Pick<Model> {
    let owner = provider_name(&base_url);
    let current = flow
        .current
        .clone()
        .filter(|current| current.base_url.as_ref() == Some(&base_url));
    let new_key = match &key {
        ModelKey::New(key) => Some(key.clone()),
        _ => None,
    };
    let is_stored = matches!(key, ModelKey::Stored(_));
    let client = flow.account.client.clone();
    let (flow, url) = (flow.clone(), base_url.clone());
    let typed_owner = owner.clone();
    Pick::new(
        format!("{owner} model"),
        "a model, or type its id",
        move |model: Model, _| {
            (flow.done)(ModelChoice {
                id: model.id,
                base_url: Some(url.clone()),
                key: key.clone(),
                prices: model.prices,
            })
        },
    )
    .load(format!("Getting the models from {owner}…"), move || {
        let (client, url, key) = (client.clone(), base_url.clone(), new_key.clone());
        async move {
            let models = provider_models(&client, &url, key.as_ref()).await?;
            let row = |model: Model| model_row(&model, model.clone());
            Ok(models.into_iter().map(row).collect())
        }
    })
    .current(move |model| {
        current
            .as_ref()
            .is_some_and(|current| current.id == model.id)
    })
    .typed(
        move |id| {
            let model = Model {
                id: id.to_owned(),
                owner: typed_owner.clone(),
                recommended: false,
                prices: None,
            };
            Row::new(model, format!("Use \"{id}\"")).detail("as typed")
        },
        move |error| {
            if is_stored {
                "Telnyx holds this key, so pi cannot list the models. Type the model's id.".into()
            } else {
                format!("{} You can still type the model's id.", error.sentence())
            }
        },
    )
}

fn model_row<T>(model: &Model, key: T) -> Row<T> {
    let detail = match &model.prices {
        Some(prices) => format!(
            "${} in · ${} out per 1M tokens",
            amount(prices.prompt),
            amount(prices.completion)
        ),
        None => model.owner.clone(),
    };
    let row = Row::new(key, model.id.clone()).detail(detail);
    if model.recommended {
        row.tag("recommended", Tone::Success)
    } else {
        row
    }
}

fn amount(value: f64) -> String {
    if value >= 0.1 {
        format!("{value:.2}")
    } else {
        two_digits(value).to_string()
    }
}

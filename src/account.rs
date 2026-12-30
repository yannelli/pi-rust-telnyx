//! The voice agent on Telnyx, with the lists that several screens read.

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::OnceCell;

use crate::cost::CostData;
use crate::error::Result;
use crate::models::{Model, telnyx_models};
use crate::telnyx::{Assistant, Telnyx, Voice};

/// Clones share the lists. A list that failed to load is asked for again.
#[derive(Clone)]
pub struct Account {
    pub telnyx: Telnyx,
    pub client: reqwest::Client,
    pub assistant_id: String,
    voices: Arc<OnceCell<Arc<Vec<Voice>>>>,
    models: Arc<OnceCell<Arc<Vec<Model>>>>,
    costs: Arc<Mutex<CostCell>>,
}

type CostCell = Arc<OnceCell<Arc<CostData>>>;

impl Account {
    pub fn new(telnyx: Telnyx, client: reqwest::Client, assistant_id: String) -> Self {
        Self {
            telnyx,
            client,
            assistant_id,
            voices: Arc::default(),
            models: Arc::default(),
            costs: Arc::default(),
        }
    }

    pub async fn assistant(&self) -> Result<Assistant> {
        self.telnyx.existing_assistant(&self.assistant_id).await
    }

    pub async fn voices(&self) -> Result<Arc<Vec<Voice>>> {
        let load = || async { self.telnyx.voices().await.map(Arc::new) };
        self.voices.get_or_try_init(load).await.cloned()
    }

    pub async fn models(&self) -> Result<Arc<Vec<Model>>> {
        let load = || async { telnyx_models(&self.telnyx).await.map(Arc::new) };
        self.models.get_or_try_init(load).await.cloned()
    }

    pub async fn costs(&self) -> Result<Arc<CostData>> {
        let cell = self.cost_cell().clone();
        let load = || async {
            let data = CostData::load(&self.telnyx, &self.client, &self.assistant_id).await?;
            Ok(Arc::new(data))
        };
        cell.get_or_try_init(load).await.cloned()
    }

    /// The price lists depend on the saved model, so the next load reads them again.
    pub fn forget_costs(&self) {
        *self.cost_cell() = CostCell::default();
    }

    fn cost_cell(&self) -> std::sync::MutexGuard<'_, CostCell> {
        self.costs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

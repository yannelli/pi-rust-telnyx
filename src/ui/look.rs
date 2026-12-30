//! pi's theme and the user's keys, asked for once and only when something is drawn.

use pi_ext_sdk::{Host, Theme};
use tokio::sync::{OnceCell, watch};

use super::keys::SelectKeys;
use super::paint::Paint;

const EXPAND: &str = "app.tools.expand";

#[derive(Debug, Default)]
pub struct Look {
    loaded: OnceCell<Loaded>,
    paint: watch::Sender<Paint>,
}

#[derive(Debug, Default)]
struct Loaded {
    keys: SelectKeys,
    /// The key that expands tool output, such as `ctrl+o`.
    expand: Option<String>,
}

impl Look {
    async fn load(&self, host: &Host) -> &Loaded {
        self.loaded
            .get_or_init(|| async {
                let mut ids = SelectKeys::IDS.to_vec();
                ids.push(EXPAND);
                let (theme, bindings) = tokio::join!(theme(host), host.keybindings(&ids));
                if let Some(theme) = theme {
                    self.set_theme(theme);
                }
                let bindings = bindings.unwrap_or_default();
                let expand = bindings.get(EXPAND).filter(|key| !key.is_empty());
                Loaded {
                    keys: SelectKeys::from_bindings(&bindings),
                    expand: expand.cloned(),
                }
            })
            .await
    }

    pub fn set_theme(&self, theme: Theme) {
        self.paint.send_replace(Paint::new(theme));
    }

    pub async fn paint(&self, host: &Host) -> Paint {
        self.load(host).await;
        self.paint.borrow().clone()
    }

    /// The theme now and each later one.
    pub async fn paints(&self, host: &Host) -> watch::Receiver<Paint> {
        self.load(host).await;
        self.paint.subscribe()
    }

    pub async fn keys(&self, host: &Host) -> SelectKeys {
        self.load(host).await.keys.clone()
    }

    pub async fn expand_key(&self, host: &Host) -> Option<String> {
        self.load(host).await.expand.clone()
    }
}

async fn theme(host: &Host) -> Option<Theme> {
    let supported = host
        .init()
        .is_some_and(|init| init.has_feature("ui.getTheme"));
    if supported {
        host.theme().await.ok()
    } else {
        None
    }
}

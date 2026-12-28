pub mod donations;
pub mod image_preview;
pub mod image_uploader;
pub mod notifications;
pub mod obs_remote;
pub mod overlay_server;
#[cfg(feature = "plugins-js")]
pub mod plugin_js;
#[cfg(not(feature = "plugins-js"))]
pub mod plugin_js {
    use std::path::{Path, PathBuf};

    use tokio::sync::mpsc;

    use super::plugins::PluginError;

    pub struct EmbeddedJsHandle;

    impl EmbeddedJsHandle {
        pub fn force_stop(&mut self) {}

        pub fn is_finished(&self) -> bool {
            true
        }
    }

    pub fn transpile_ts_module(_path: &Path, _source: &str) -> Result<String, String> {
        Err(
            "embedded JS/TS plugin runtime is disabled in this lite dev build (rebuild with --features plugins-js)"
                .to_string(),
        )
    }

    pub fn spawn_embedded_js_plugin(
        _plugin_id: String,
        _package_dir: PathBuf,
        _entry_rel: String,
        _app_version: String,
        _inbound_rx: mpsc::UnboundedReceiver<String>,
        _outbound_tx: mpsc::UnboundedSender<String>,
    ) -> Result<EmbeddedJsHandle, PluginError> {
        Err(PluginError::Spawn(
            "embedded JS/TS plugin runtime is disabled in this lite dev build (rebuild with --features plugins-js)"
                .to_string(),
        ))
    }
}
pub mod plugin_packages;
pub mod plugins;
pub mod single_instance;
pub mod system;
pub mod translation;
pub mod tray;

pub use donations::*;
pub use image_preview::*;
pub use image_uploader::*;
pub use notifications::*;
pub use obs_remote::*;
pub use overlay_server::*;
pub use plugin_js::*;
pub use plugin_packages::*;
pub use plugins::*;
pub use single_instance::*;
pub use system::*;
pub use translation::*;
pub use tray::*;

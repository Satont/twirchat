pub(crate) use twirchat_core::{assets, config, domain, i18n, model, theme};
pub(crate) use twirchat_cosmetics::cosmetics;
pub(crate) use twirchat_integrations::integrations;
pub(crate) use twirchat_net::updater;
pub(crate) use twirchat_runtime::runtime;
pub(crate) use twirchat_store::store;

pub mod ui {
    pub mod obs_remote_view;
    pub mod platforms_view;
    pub mod settings;
    pub mod state {
        pub use crate::model::{ActiveMainView, ModalKind};
    }
    pub mod widgets;
}

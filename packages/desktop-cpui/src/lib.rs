pub mod alloc;
pub mod assets;
pub mod config;
pub mod cosmetics;
pub mod domain;
pub mod i18n;
pub mod integrations;
pub mod model;
pub mod net;
pub mod platforms;
pub mod runtime;
pub mod store;
pub mod theme;
pub mod ui;
pub mod updater;

/// Installs the `ring` [`rustls::crypto::CryptoProvider`] as the process-wide default once.
///
/// Both `ring` (via `reqwest`) and `aws-lc-rs` (via `velopack` -> `ureq`) can be unified on
/// `rustls 0.23`, which causes `rustls::ClientConfig::builder()` to panic unless an explicit
/// default provider is installed before TLS initialization.
pub fn ensure_rustls_crypto_provider() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        #[expect(
            deprecated,
            reason = "explicitly select the ring CryptoProvider to resolve ring/aws-lc-rs feature unification"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
    });
}

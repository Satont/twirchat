use std::collections::HashMap;
use std::sync::{Arc, RwLock as StdRwLock};
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use tokio::sync::{RwLock, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::debug;

use crate::model::{Platform, StreamStatus};
use crate::net::backend_ws::{BackendClient, ChannelStatusQuery};
use crate::platforms::events::PlatformRuntimeEvent;
use crate::platforms::kick::KickChannelResolver;
use crate::platforms::twitch::{TwitchHelixClient, TwitchHelixCredentials};
use crate::store::AccountStore;

pub const DEFAULT_STATUS_POLL_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct StatusPollerDeps {
    pub backend: Option<BackendClient>,
    pub helix: TwitchHelixClient,
    pub kick_resolver: KickChannelResolver,
    pub accounts: AccountStore,
    pub twitch_client_id: Arc<StdRwLock<Option<String>>>,
}

pub struct StatusPoller {
    targets: Arc<RwLock<Vec<ChannelStatusQuery>>>,
    deps: StatusPollerDeps,
    shutdown_tx: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl StatusPoller {
    pub fn new(deps: StatusPollerDeps) -> Self {
        let (shutdown_tx, _) = watch::channel(false);
        Self {
            targets: Arc::new(RwLock::new(Vec::new())),
            deps,
            shutdown_tx,
            task: None,
        }
    }

    pub async fn set_targets(&self, targets: Vec<ChannelStatusQuery>) {
        *self.targets.write().await = targets;
    }

    pub fn start(&mut self, interval: Duration, event_tx: mpsc::Sender<PlatformRuntimeEvent>) {
        if self.task.is_some() {
            return;
        }
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        self.shutdown_tx = shutdown_tx;
        let targets = self.targets.clone();
        let deps = self.deps.clone();
        let poll_interval = if interval.is_zero() {
            DEFAULT_STATUS_POLL_INTERVAL
        } else {
            interval
        };

        self.task = Some(tokio::spawn(async move {
            let mut ticker = tokio::time::interval(poll_interval);
            let mut last_statuses: HashMap<(Platform, String), StreamStatus> = HashMap::new();
            loop {
                tokio::select! {
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        let list = targets.read().await.clone();
                        if list.is_empty() {
                            continue;
                        }
                        let statuses = poll_statuses_once(&deps, &list).await;
                        if statuses.is_empty() {
                            continue;
                        }
                        let mut changed_statuses = Vec::new();
                        for status in statuses {
                            let key = (
                                status.platform,
                                status.platform.normalize_channel_id(&status.channel_id),
                            );
                            if last_statuses.get(&key) != Some(&status) {
                                last_statuses.insert(key, status.clone());
                                changed_statuses.push(status);
                            }
                        }
                        if !changed_statuses.is_empty() {
                            let _ = event_tx
                                .send(PlatformRuntimeEvent::StreamStatuses(changed_statuses))
                                .await;
                        }
                    }
                }
            }
        }));
    }

    pub async fn poll_once(&self, queries: &[ChannelStatusQuery]) -> Vec<StreamStatus> {
        poll_statuses_once(&self.deps, queries).await
    }

    pub async fn stop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.task.take() {
            let _ = handle.await;
        }
    }
}

impl Drop for StatusPoller {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

pub async fn poll_statuses_once(
    deps: &StatusPollerDeps,
    queries: &[ChannelStatusQuery],
) -> Vec<StreamStatus> {
    if queries.is_empty() {
        return Vec::new();
    }

    // 1. Try TwirChat backend bulk endpoint first.
    if let Some(backend) = &deps.backend {
        match backend.fetch_channels_status(queries).await {
            Ok(statuses) => return statuses,
            Err(err) => {
                debug!(error = %err, "backend /api/channels-status unavailable; falling back to direct Helix/Kick v2");
            }
        }
    }

    // 2. Direct upstream fallback: Twitch Helix + Kick v2 in parallel.
    let twitch_logins: Vec<String> = queries
        .iter()
        .filter(|q| q.platform == Platform::Twitch)
        .map(|q| Platform::Twitch.normalize_channel_id(&q.channel_login))
        .collect();
    let kick_slugs: Vec<String> = queries
        .iter()
        .filter(|q| q.platform == Platform::Kick)
        .map(|q| Platform::Kick.normalize_channel_id(&q.channel_login))
        .collect();

    let twitch_fut = async {
        if twitch_logins.is_empty() {
            return Vec::new();
        }
        let Some(client_id) = deps
            .twitch_client_id
            .read()
            .ok()
            .and_then(|guard| guard.clone())
        else {
            return Vec::new();
        };
        let Ok(Some(account)) = deps.accounts.find_by_platform(Platform::Twitch) else {
            return Vec::new();
        };
        let Ok(Some(tokens)) = deps.accounts.get_tokens(&account.id) else {
            return Vec::new();
        };
        let creds = TwitchHelixCredentials {
            access_token: tokens.access_token,
            client_id,
            user_id: account.platform_user_id,
        };
        deps.helix
            .get_bulk_stream_statuses(&creds, &twitch_logins)
            .await
            .unwrap_or_default()
    };

    let kick_fut = async {
        if kick_slugs.is_empty() {
            return Vec::new();
        }
        let resolver = deps.kick_resolver.clone();
        stream::iter(kick_slugs)
            .map(move |slug| {
                let res = resolver.clone();
                async move {
                    res.fetch_v2_direct(&slug)
                        .await
                        .ok()
                        .and_then(|c| c.stream_status)
                }
            })
            .buffer_unordered(5)
            .filter_map(|opt| async move { opt })
            .collect::<Vec<_>>()
            .await
    };

    let (mut twitch_statuses, kick_statuses) = tokio::join!(twitch_fut, kick_fut);
    twitch_statuses.extend(kick_statuses);
    twitch_statuses
}

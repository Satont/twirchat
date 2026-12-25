use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use super::channel::{KickChannelResolver, KickResolvedChannel};
use super::normalize::{
    KickChatMessagePayload, KickFollowPayload, KickSubscriptionPayload,
    normalize_kick_chat_message, normalize_kick_follow, normalize_kick_subscription,
    parse_kick_pinned_message_event,
};
use super::realtime::run_kick_centrifugo_session;
use crate::model::{ConnectionMode, Platform, PlatformConnectionState, PlatformStatus};
use crate::platforms::events::PlatformRuntimeEvent;

#[derive(Debug, Clone)]
pub struct KickAdapterConfig {
    pub owner_id: String,
    pub channel_slug: String,
    pub realtime_url: String,
    pub authenticated: bool,
}

pub struct KickAdapter {
    shutdown_tx: watch::Sender<bool>,
    resolved: Arc<Mutex<Option<KickResolvedChannel>>>,
    task: Option<JoinHandle<()>>,
}

impl KickAdapter {
    pub fn spawn(
        config: KickAdapterConfig,
        resolver: KickChannelResolver,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Self {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let resolved = Arc::new(Mutex::new(None));
        let task = tokio::spawn(run_kick_adapter(
            config,
            resolver,
            resolved.clone(),
            event_tx,
            shutdown_rx,
        ));
        Self {
            shutdown_tx,
            resolved,
            task: Some(task),
        }
    }

    pub async fn broadcaster_user_id(&self) -> Option<u64> {
        self.resolved
            .lock()
            .await
            .as_ref()
            .map(|r| r.broadcaster_user_id)
    }

    pub async fn disconnect(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }

    pub fn stop_now(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

impl Drop for KickAdapter {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn run_kick_adapter(
    config: KickAdapterConfig,
    resolver: KickChannelResolver,
    resolved_slot: Arc<Mutex<Option<KickResolvedChannel>>>,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let slug = Platform::Kick.normalize_channel_id(&config.channel_slug);
    let mode = if config.authenticated {
        ConnectionMode::Authenticated
    } else {
        ConnectionMode::Anonymous
    };
    let mut failures: u32 = 0;

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        emit_kick_status(
            &event_tx,
            &config.owner_id,
            &slug,
            None,
            PlatformStatus::Connecting,
            mode,
            None,
        )
        .await;

        match resolver.resolve(&slug).await {
            Ok(channel_info) => {
                *resolved_slot.lock().await = Some(channel_info.clone());
                let broadcaster_id = channel_info.broadcaster_user_id;
                let sub_badges = channel_info.subscriber_badges.clone();
                if let Some(status) = channel_info.stream_status.clone() {
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::StreamStatuses(vec![status]))
                        .await;
                }

                let tx_connected = event_tx.clone();
                let owner_conn = config.owner_id.clone();
                let slug_conn = slug.clone();

                let tx_events = event_tx.clone();
                let slug_events = slug.clone();
                let session_res = run_kick_centrifugo_session(
                    &config.realtime_url,
                    channel_info.chatroom_id,
                    shutdown_rx.clone(),
                    move || {
                        let _ = tx_connected.try_send(PlatformRuntimeEvent::ConnectionState {
                            owner_id: owner_conn.clone(),
                            platform: Platform::Kick,
                            channel_slug: slug_conn.clone(),
                            state: PlatformConnectionState {
                                platform: Platform::Kick,
                                status: PlatformStatus::Connected,
                                error: None,
                                mode,
                                channel_login: Some(slug_conn.clone()),
                                channel_id: Some(broadcaster_id.to_string()),
                            },
                        });
                    },
                    move |ev| match ev.event.as_str() {
                        r"App\Events\ChatMessageEvent" => {
                            if let Ok(parsed) =
                                serde_json::from_value::<KickChatMessagePayload>(ev.data)
                            {
                                let msg = normalize_kick_chat_message(
                                    &parsed,
                                    Some(&slug_events),
                                    Some(broadcaster_id),
                                    &sub_badges,
                                );
                                let _ = tx_events
                                    .try_send(PlatformRuntimeEvent::ChatMessage(Box::new(msg)));
                            }
                        }
                        r"App\Events\FollowersUpdated" => {
                            if let Ok(parsed) = serde_json::from_value::<KickFollowPayload>(ev.data)
                            {
                                let norm = normalize_kick_follow(&parsed, Some(&slug_events));
                                let _ = tx_events
                                    .try_send(PlatformRuntimeEvent::ChatEvent(Box::new(norm)));
                            }
                        }
                        r"App\Events\SubscriptionEvent" => {
                            if let Ok(parsed) =
                                serde_json::from_value::<KickSubscriptionPayload>(ev.data)
                            {
                                let norm = normalize_kick_subscription(&parsed, Some(&slug_events));
                                let _ = tx_events
                                    .try_send(PlatformRuntimeEvent::ChatEvent(Box::new(norm)));
                            }
                        }
                        r"App\Events\PinnedMessageCreatedEvent" => {
                            if let Some(pinned) = parse_kick_pinned_message_event(&ev.data) {
                                let _ = tx_events.try_send(PlatformRuntimeEvent::PinnedMessage {
                                    platform: Platform::Kick,
                                    channel_id: slug_events.clone(),
                                    pinned: Some(pinned),
                                });
                            }
                        }
                        r"App\Events\PinnedMessageDeletedEvent" => {
                            let _ = tx_events.try_send(PlatformRuntimeEvent::PinnedMessage {
                                platform: Platform::Kick,
                                channel_id: slug_events.clone(),
                                pinned: None,
                            });
                        }
                        r"App\Events\MessageDeletedEvent" => {
                            let msg_id = ev
                                .data
                                .pointer("/message/id")
                                .or_else(|| ev.data.get("id"))
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            if let Some(mid) = msg_id {
                                let _ = tx_events.try_send(PlatformRuntimeEvent::Moderation(
                                    crate::model::ModerationOutcome {
                                        platform: Platform::Kick,
                                        channel_id: slug_events.clone(),
                                        action: crate::model::ModerationAction::DeleteMessage,
                                        message_id: Some(mid),
                                        target_user_id: None,
                                        duration_seconds: None,
                                    },
                                ));
                            }
                        }
                        r"App\Events\UserBannedEvent" => {
                            let uid = ev.data.pointer("/user/id").and_then(|v| {
                                v.as_u64()
                                    .map(|n| n.to_string())
                                    .or_else(|| v.as_str().map(str::to_string))
                            });
                            let permanent = ev
                                .data
                                .get("permanent")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(true);
                            let action = if permanent {
                                crate::model::ModerationAction::Ban
                            } else {
                                crate::model::ModerationAction::Timeout
                            };
                            if let Some(target_user_id) = uid {
                                let _ = tx_events.try_send(PlatformRuntimeEvent::Moderation(
                                    crate::model::ModerationOutcome {
                                        platform: Platform::Kick,
                                        channel_id: slug_events.clone(),
                                        action,
                                        message_id: None,
                                        target_user_id: Some(target_user_id),
                                        duration_seconds: None,
                                    },
                                ));
                            }
                        }
                        r"App\Events\UserUnbannedEvent" => {
                            let uname = ev
                                .data
                                .pointer("/user/username")
                                .and_then(|v| v.as_str())
                                .unwrap_or("User");
                            let by = ev
                                .data
                                .pointer("/unbanned_by/username")
                                .and_then(|v| v.as_str());
                            let text = match by {
                                Some(m) => format!("{uname} was unbanned by {m}"),
                                None => format!("{uname} was unbanned"),
                            };
                            let notice = crate::model::NormalizedChatMessage {
                                id: format!("kick-unban-{}", crate::net::http::now_unix_ms()),
                                local_twitch_echo_id: None,
                                platform: Platform::Kick,
                                channel_id: slug_events.clone(),
                                author: crate::model::ChatAuthor {
                                    id: "system".to_string(),
                                    username: Some("system".to_string()),
                                    display_name: "Kick".to_string(),
                                    color: None,
                                    avatar_url: None,
                                    badges: Vec::new(),
                                },
                                text,
                                emotes: Vec::new(),
                                timestamp_ms: crate::net::http::now_unix_ms(),
                                kind: crate::model::MessageKind::System,
                                metadata: None,
                                reply: None,
                                delivery: None,
                            };
                            let _ =
                                tx_events.try_send(PlatformRuntimeEvent::Notice(Box::new(notice)));
                        }
                        r"App\Events\ChatroomClearEvent" => {
                            let notice = crate::model::NormalizedChatMessage {
                                id: format!("kick-clear-{}", crate::net::http::now_unix_ms()),
                                local_twitch_echo_id: None,
                                platform: Platform::Kick,
                                channel_id: slug_events.clone(),
                                author: crate::model::ChatAuthor {
                                    id: "system".to_string(),
                                    username: Some("system".to_string()),
                                    display_name: "Kick".to_string(),
                                    color: None,
                                    avatar_url: None,
                                    badges: Vec::new(),
                                },
                                text: "Chat was cleared by a moderator".to_string(),
                                emotes: Vec::new(),
                                timestamp_ms: crate::net::http::now_unix_ms(),
                                kind: crate::model::MessageKind::System,
                                metadata: None,
                                reply: None,
                                delivery: None,
                            };
                            let _ =
                                tx_events.try_send(PlatformRuntimeEvent::Notice(Box::new(notice)));
                        }
                        _ => {}
                    },
                )
                .await;

                if *shutdown_rx.borrow() {
                    break;
                }
                match session_res {
                    Ok(()) => {
                        failures = 0;
                    }
                    Err(err) => {
                        failures = (failures + 1).min(5);
                        warn!(slug = %slug, error = %err, "Kick Centrifugo session ended");
                        emit_kick_status(
                            &event_tx,
                            &config.owner_id,
                            &slug,
                            Some(broadcaster_id.to_string()),
                            PlatformStatus::Error,
                            mode,
                            Some(err.to_string()),
                        )
                        .await;
                    }
                }
            }
            Err(err) => {
                failures = (failures + 1).min(5);
                debug!(slug = %slug, error = %err, "Kick channel resolution failed");
                emit_kick_status(
                    &event_tx,
                    &config.owner_id,
                    &slug,
                    None,
                    PlatformStatus::Error,
                    mode,
                    Some(err.to_string()),
                )
                .await;
            }
        }

        let backoff = Duration::from_secs(2u64.saturating_mul(1u64 << failures.saturating_sub(1)))
            .min(Duration::from_secs(30));
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(backoff) => {}
        }
    }

    emit_kick_status(
        &event_tx,
        &config.owner_id,
        &slug,
        None,
        PlatformStatus::Disconnected,
        mode,
        None,
    )
    .await;
}

async fn emit_kick_status(
    tx: &mpsc::Sender<PlatformRuntimeEvent>,
    owner_id: &str,
    slug: &str,
    channel_id: Option<String>,
    status: PlatformStatus,
    mode: ConnectionMode,
    error: Option<String>,
) {
    let _ = tx
        .send(PlatformRuntimeEvent::ConnectionState {
            owner_id: owner_id.to_string(),
            platform: Platform::Kick,
            channel_slug: slug.to_string(),
            state: PlatformConnectionState {
                platform: Platform::Kick,
                status,
                error,
                mode,
                channel_login: Some(slug.to_string()),
                channel_id,
            },
        })
        .await;
}

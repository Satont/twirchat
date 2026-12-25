use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info, warn};

use super::normalize::{
    MembershipBatcher, apply_roomstate, build_system_notice, normalize_clearchat,
    normalize_clearmsg, normalize_privmsg, normalize_usernotice,
};
use super::tags::{TwitchBadgeCatalog, parse_irc_line};
use crate::model::{
    ConnectionMode, NoticeKind, Platform, PlatformConnectionState, PlatformStatus, RoomState,
};
use crate::net::http::now_unix_ms;
use crate::platforms::events::PlatformRuntimeEvent;

const MEMBERSHIP_WINDOW: Duration = Duration::from_secs(1);
const MEMBERSHIP_BATCH_SIZE: usize = 20;
const CLIENT_PING_INTERVAL: Duration = Duration::from_secs(60);
const RECONNECT_DELAY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct TwitchIrcAuth {
    pub login: String,
    pub access_token: String,
}

#[derive(Debug, Clone)]
pub struct TwitchIrcReaderConfig {
    pub owner_id: String,
    pub channel_slug: String,
    pub ws_url: String,
    pub auth: Option<TwitchIrcAuth>,
    pub request_membership: bool,
    pub reconnect_delay: Duration,
}

pub struct TwitchIrcReader {
    shutdown_tx: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl TwitchIrcReader {
    pub fn spawn(
        config: TwitchIrcReaderConfig,
        badges: TwitchBadgeCatalog,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Self {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(run_irc_reader(config, badges, event_tx, shutdown_rx));
        Self {
            shutdown_tx,
            task: Some(task),
        }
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

impl Drop for TwitchIrcReader {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn run_irc_reader(
    config: TwitchIrcReaderConfig,
    badges: TwitchBadgeCatalog,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let channel = Platform::Twitch.normalize_channel_id(&config.channel_slug);
    let mode = if config.auth.is_some() {
        ConnectionMode::Authenticated
    } else {
        ConnectionMode::Anonymous
    };
    let reconnect_delay = if config.reconnect_delay.is_zero() {
        RECONNECT_DELAY
    } else {
        config.reconnect_delay
    };

    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        emit_connection_state(
            &event_tx,
            &config.owner_id,
            &channel,
            PlatformStatus::Connecting,
            mode,
            None,
        )
        .await;

        match connect_async(&config.ws_url).await {
            Ok((ws_stream, _)) => {
                info!(channel = %channel, url = %config.ws_url, "Twitch IRC WebSocket connected");
                let (mut writer, mut reader) = ws_stream.split();

                let caps = if config.request_membership {
                    "CAP REQ :twitch.tv/tags twitch.tv/commands twitch.tv/membership\r\n"
                } else {
                    "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n"
                };
                let (pass_line, nick_line) = match &config.auth {
                    Some(auth) => (
                        format!("PASS oauth:{}\r\n", auth.access_token),
                        format!("NICK {}\r\n", auth.login.to_lowercase()),
                    ),
                    None => {
                        let suffix: u32 = rand::thread_rng().gen_range(10_000..=99_999);
                        (
                            "PASS SCHMOOPIIE\r\n".to_string(),
                            format!("NICK justinfan{suffix}\r\n"),
                        )
                    }
                };
                let join_line = format!("JOIN #{channel}\r\n");

                let handshake_ok = writer.send(WsMessage::Text(caps.into())).await.is_ok()
                    && writer.send(WsMessage::Text(pass_line.into())).await.is_ok()
                    && writer.send(WsMessage::Text(nick_line.into())).await.is_ok()
                    && writer.send(WsMessage::Text(join_line.into())).await.is_ok();

                if !handshake_ok {
                    warn!(channel = %channel, "failed sending Twitch IRC handshake");
                } else {
                    emit_connection_state(
                        &event_tx,
                        &config.owner_id,
                        &channel,
                        PlatformStatus::Connected,
                        mode,
                        None,
                    )
                    .await;

                    let mut room_state = RoomState::default();
                    let mut membership =
                        MembershipBatcher::new(MEMBERSHIP_WINDOW, MEMBERSHIP_BATCH_SIZE);
                    let mut ping_interval = tokio::time::interval(CLIENT_PING_INTERVAL);
                    ping_interval.tick().await;
                    let mut flush_interval = tokio::time::interval(Duration::from_millis(250));
                    flush_interval.tick().await;

                    loop {
                        tokio::select! {
                            changed = shutdown_rx.changed() => {
                                if changed.is_err() || *shutdown_rx.borrow() {
                                    let _ = writer.send(WsMessage::Text(format!("PART #{channel}\r\n").into())).await;
                                    let _ = writer.close().await;
                                    emit_connection_state(
                                        &event_tx,
                                        &config.owner_id,
                                        &channel,
                                        PlatformStatus::Disconnected,
                                        mode,
                                        None,
                                    ).await;
                                    return;
                                }
                            }
                            _ = ping_interval.tick() => {
                                if writer.send(WsMessage::Text("PING :tmi.twitch.tv\r\n".into())).await.is_err() {
                                    break;
                                }
                            }
                            _ = flush_interval.tick() => {
                                for notice in membership.flush_expired(&channel, Instant::now()) {
                                    let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(notice))).await;
                                }
                            }
                            frame = reader.next() => {
                                match frame {
                                    Some(Ok(WsMessage::Text(payload))) => {
                                        for raw_line in payload.split("\r\n") {
                                            let trimmed = raw_line.trim_end_matches('\n');
                                            if trimmed.is_empty() {
                                                continue;
                                            }
                                            let Some(parsed) = parse_irc_line(trimmed) else {
                                                continue;
                                            };
                                            match parsed.command.as_str() {
                                                "PING" => {
                                                    let token = parsed.params.first().map(String::as_str).unwrap_or("tmi.twitch.tv");
                                                    let pong = format!("PONG :{token}\r\n");
                                                    if writer.send(WsMessage::Text(pong.into())).await.is_err() {
                                                        break;
                                                    }
                                                }
                                                "RECONNECT" => {
                                                    info!(channel = %channel, "received Twitch IRC RECONNECT");
                                                    break;
                                                }
                                                "PRIVMSG" => {
                                                    if let Some(norm) = normalize_privmsg(&parsed, &badges) {
                                                        let _ = event_tx.send(PlatformRuntimeEvent::ChatMessage(Box::new(norm.message))).await;
                                                        if let Some(ev) = norm.bits_event {
                                                            let _ = event_tx.send(PlatformRuntimeEvent::ChatEvent(Box::new(ev))).await;
                                                        }
                                                    }
                                                }
                                                "USERNOTICE" => {
                                                    if let Some(norm) = normalize_usernotice(&parsed, &badges) {
                                                        if let Some(msg) = norm.message {
                                                            let _ = event_tx.send(PlatformRuntimeEvent::ChatMessage(Box::new(msg))).await;
                                                        }
                                                        if let Some(notice) = norm.notice {
                                                            let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(notice))).await;
                                                        }
                                                        if let Some(ev) = norm.event {
                                                            let _ = event_tx.send(PlatformRuntimeEvent::ChatEvent(Box::new(ev))).await;
                                                        }
                                                    }
                                                }
                                                "CLEARCHAT" => {
                                                    if let Some(cc) = normalize_clearchat(&parsed) {
                                                        if let Some(mod_outcome) = cc.moderation {
                                                            let _ = event_tx.send(PlatformRuntimeEvent::Moderation(mod_outcome)).await;
                                                        }
                                                        let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(cc.notice))).await;
                                                    }
                                                }
                                                "CLEARMSG" => {
                                                    if let Some(cm) = normalize_clearmsg(&parsed) {
                                                        let _ = event_tx.send(PlatformRuntimeEvent::Moderation(cm.moderation)).await;
                                                        let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(cm.notice))).await;
                                                    }
                                                }
                                                "ROOMSTATE" => {
                                                    if let Some(notices) = apply_roomstate(&parsed, &mut room_state) {
                                                        let _ = event_tx.send(PlatformRuntimeEvent::RoomState {
                                                            platform: Platform::Twitch,
                                                            channel_id: channel.clone(),
                                                            state: room_state.clone(),
                                                        }).await;
                                                        for text in notices {
                                                            let notice = build_system_notice(
                                                                &channel,
                                                                NoticeKind::Moderation,
                                                                text,
                                                                None,
                                                                now_unix_ms(),
                                                            );
                                                            let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(notice))).await;
                                                        }
                                                    }
                                                }
                                                "JOIN" => {
                                                    if let Some(nick) = parsed.prefix_nick()
                                                        && !nick.starts_with("justinfan")
                                                        && let Some(notice) = membership.push_join(&channel, nick.to_string(), Instant::now())
                                                    {
                                                        let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(notice))).await;
                                                    }
                                                }
                                                "PART" => {
                                                    if let Some(nick) = parsed.prefix_nick()
                                                        && !nick.starts_with("justinfan")
                                                        && let Some(notice) = membership.push_part(&channel, nick.to_string(), Instant::now())
                                                    {
                                                        let _ = event_tx.send(PlatformRuntimeEvent::Notice(Box::new(notice))).await;
                                                    }
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                    Some(Ok(WsMessage::Ping(p))) => {
                                        let _ = writer.send(WsMessage::Pong(p)).await;
                                    }
                                    Some(Ok(WsMessage::Close(_))) | None => break,
                                    Some(Err(err)) => {
                                        warn!(channel = %channel, error = %err, "Twitch IRC WebSocket error");
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            Err(err) => {
                debug!(channel = %channel, error = %err, "Twitch IRC connect failed");
                emit_connection_state(
                    &event_tx,
                    &config.owner_id,
                    &channel,
                    PlatformStatus::Error,
                    mode,
                    Some(err.to_string()),
                )
                .await;
            }
        }

        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(reconnect_delay) => {}
        }
    }

    emit_connection_state(
        &event_tx,
        &config.owner_id,
        &channel,
        PlatformStatus::Disconnected,
        mode,
        None,
    )
    .await;
}

async fn emit_connection_state(
    tx: &mpsc::Sender<PlatformRuntimeEvent>,
    owner_id: &str,
    channel: &str,
    status: PlatformStatus,
    mode: ConnectionMode,
    error: Option<String>,
) {
    let _ = tx
        .send(PlatformRuntimeEvent::ConnectionState {
            owner_id: owner_id.to_string(),
            platform: Platform::Twitch,
            channel_slug: channel.to_string(),
            state: PlatformConnectionState {
                platform: Platform::Twitch,
                status,
                error,
                mode,
                channel_login: Some(channel.to_string()),
                channel_id: None,
            },
        })
        .await;
}

use reqwest::Client;
use serde::Deserialize;

use crate::model::{Platform, StreamStatus};
use crate::net::error::NetError;
use crate::net::http::build_http_client;

pub const DEFAULT_YOUTUBE_DATA_API_BASE: &str = "https://www.googleapis.com/youtube/v3";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubeLiveBroadcast {
    pub channel_id: String,
    pub video_id: String,
    pub live_chat_id: String,
    pub title: String,
    pub concurrent_viewers: Option<u64>,
}

impl YouTubeLiveBroadcast {
    pub fn stream_status(&self) -> StreamStatus {
        StreamStatus {
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            is_live: true,
            title: self.title.clone(),
            category_id: None,
            category_name: None,
            viewer_count: self.concurrent_viewers,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ChannelsResponse {
    #[serde(default)]
    items: Vec<ChannelIdItem>,
}

#[derive(Debug, Deserialize)]
struct ChannelIdItem {
    id: String,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    items: Vec<SearchItem>,
}

#[derive(Debug, Deserialize)]
struct SearchItem {
    id: SearchVideoId,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchVideoId {
    #[serde(default)]
    video_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VideosResponse {
    #[serde(default)]
    items: Vec<VideoItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoItem {
    #[serde(default)]
    snippet: Option<VideoSnippet>,
    #[serde(default)]
    live_streaming_details: Option<LiveStreamingDetails>,
}

#[derive(Debug, Deserialize)]
struct VideoSnippet {
    #[serde(default)]
    title: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveStreamingDetails {
    #[serde(default)]
    active_live_chat_id: Option<String>,
    #[serde(default)]
    concurrent_viewers: Option<String>,
}

#[derive(Clone)]
pub struct YouTubeDiscovery {
    api_base: String,
    http: Client,
}

impl YouTubeDiscovery {
    pub fn new(api_base: Option<String>) -> Result<Self, NetError> {
        Ok(Self {
            api_base: api_base
                .unwrap_or_else(|| DEFAULT_YOUTUBE_DATA_API_BASE.to_string())
                .trim_end_matches('/')
                .to_string(),
            http: build_http_client()?,
        })
    }

    /// Resolves a handle (`@name`) or `UC...` channel ID (NEVER lowercasing `UC...` IDs!)
    /// to an active `YouTubeLiveBroadcast` (`activeLiveChatId`).
    pub async fn discover_live_chat(
        &self,
        channel_input: &str,
        access_token: &str,
    ) -> Result<YouTubeLiveBroadcast, NetError> {
        let trimmed = channel_input.trim();
        if trimmed.is_empty() {
            return Err(NetError::InvalidArgument(
                "YouTube channel ID or handle cannot be empty".to_string(),
            ));
        }

        // Preserve case-sensitive `UC...` channel IDs verbatim!
        let channel_id = if trimmed.starts_with("UC") && !trimmed.contains('/') {
            trimmed.to_string()
        } else {
            let handle = trimmed.trim_start_matches('@');
            let url = format!(
                "{}/channels?part=id&forHandle={}",
                self.api_base,
                urlencoding::encode(handle)
            );
            let resp: ChannelsResponse = self.authed_get(&url, access_token).await?;
            resp.items.into_iter().next().map(|i| i.id).ok_or_else(|| {
                NetError::NotFound(format!("YouTube channel '{trimmed}' not found"))
            })?
        };

        let search_url = format!(
            "{}/search?part=id&channelId={}&eventType=live&type=video&maxResults=1",
            self.api_base,
            urlencoding::encode(&channel_id)
        );
        let search: SearchResponse = self.authed_get(&search_url, access_token).await?;
        let video_id = search
            .items
            .into_iter()
            .find_map(|i| i.id.video_id)
            .ok_or_else(|| {
                NetError::NotFound(format!("no active live broadcast for {channel_id}"))
            })?;

        self.fetch_video_live_chat(&channel_id, &video_id, access_token)
            .await
    }

    /// Resolves `activeLiveChatId` for a known `video_id` using only `videos.list`
    /// (1 YouTube Data API v3 quota unit instead of 100 for `search.list`).
    pub async fn resolve_live_chat_id_for_video(
        &self,
        video_id: &str,
        access_token: &str,
    ) -> Result<String, NetError> {
        let broadcast = self
            .fetch_video_live_chat("", video_id, access_token)
            .await?;
        Ok(broadcast.live_chat_id)
    }

    async fn fetch_video_live_chat(
        &self,
        channel_id: &str,
        video_id: &str,
        access_token: &str,
    ) -> Result<YouTubeLiveBroadcast, NetError> {
        let videos_url = format!(
            "{}/videos?part=liveStreamingDetails,snippet&id={}",
            self.api_base,
            urlencoding::encode(video_id)
        );
        let videos: VideosResponse = self.authed_get(&videos_url, access_token).await?;
        let video = videos
            .items
            .into_iter()
            .next()
            .ok_or_else(|| NetError::NotFound(format!("YouTube video {video_id} not found")))?;
        let details = video.live_streaming_details.ok_or_else(|| {
            NetError::NotFound("broadcast has no liveStreamingDetails".to_string())
        })?;
        let live_chat_id = details
            .active_live_chat_id
            .filter(|s| !s.is_empty())
            .ok_or_else(|| NetError::NotFound("broadcast has no active live chat".to_string()))?;

        let title = video.snippet.map(|s| s.title).unwrap_or_default();
        let concurrent_viewers = details
            .concurrent_viewers
            .and_then(|v| v.parse::<u64>().ok());

        Ok(YouTubeLiveBroadcast {
            channel_id: channel_id.to_string(),
            video_id: video_id.to_string(),
            live_chat_id,
            title,
            concurrent_viewers,
        })
    }

    async fn authed_get<T: for<'de> Deserialize<'de>>(
        &self,
        url: &str,
        access_token: &str,
    ) -> Result<T, NetError> {
        let resp = self
            .http
            .get(url)
            .header("Authorization", format!("Bearer {access_token}"))
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(
                "YouTube OAuth token expired or rejected".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        serde_json::from_str(&body).map_err(NetError::from)
    }
}

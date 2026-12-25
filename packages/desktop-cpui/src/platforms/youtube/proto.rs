use serde::{Deserialize, Serialize};

use crate::net::error::NetError;

pub const YOUTUBE_STREAM_LIST_PATH: &str =
    "/youtube.api.v3.V3DataLiveChatMessageService/StreamList";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessageListRequest {
    pub live_chat_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_image_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_token: Option<String>,
    #[serde(default)]
    pub part: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessageListResponse {
    #[serde(default)]
    pub offline_at: Option<String>,
    #[serde(default)]
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub polling_interval_millis: Option<u64>,
    #[serde(default)]
    pub items: Vec<LiveChatMessage>,
    #[serde(default)]
    pub active_poll_item: Option<LiveChatMessage>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessage {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub snippet: Option<LiveChatMessageSnippet>,
    #[serde(default)]
    pub author_details: Option<LiveChatMessageAuthorDetails>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessageAuthorDetails {
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub channel_url: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub profile_image_url: Option<String>,
    #[serde(default)]
    pub is_verified: bool,
    #[serde(default)]
    pub is_chat_owner: bool,
    #[serde(default)]
    pub is_chat_sponsor: bool,
    #[serde(default)]
    pub is_chat_moderator: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessageSnippet {
    #[serde(
        rename = "type",
        default,
        deserialize_with = "deserialize_snippet_type"
    )]
    pub snippet_type: u32,
    #[serde(default)]
    pub live_chat_id: Option<String>,
    #[serde(default)]
    pub author_channel_id: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub display_message: Option<String>,
    #[serde(default)]
    pub text_message_details: Option<LiveChatTextMessageDetails>,
    #[serde(default)]
    pub message_deleted_details: Option<LiveChatMessageDeletedDetails>,
    #[serde(default)]
    pub message_retracted_details: Option<LiveChatMessageRetractedDetails>,
    #[serde(default)]
    pub user_banned_details: Option<LiveChatUserBannedDetails>,
    #[serde(default)]
    pub super_chat_details: Option<LiveChatSuperChatDetails>,
    #[serde(default)]
    pub super_sticker_details: Option<LiveChatSuperStickerDetails>,
    #[serde(default)]
    pub new_sponsor_details: Option<LiveChatNewSponsorDetails>,
    #[serde(default)]
    pub member_milestone_chat_details: Option<LiveChatMemberMilestoneDetails>,
    #[serde(default)]
    pub membership_gifting_details: Option<LiveChatMembershipGiftingDetails>,
    #[serde(default)]
    pub gift_membership_received_details: Option<LiveChatGiftMembershipReceivedDetails>,
    #[serde(default)]
    pub poll_details: Option<LiveChatPollDetails>,
    #[serde(default)]
    pub gift_details: Option<LiveChatGiftDetails>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatTextMessageDetails {
    #[serde(default)]
    pub message_text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessageDeletedDetails {
    #[serde(default)]
    pub deleted_message_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMessageRetractedDetails {
    #[serde(default)]
    pub retracted_message_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatUserBannedDetails {
    #[serde(default)]
    pub banned_user_details: Option<ChannelProfileDetails>,
    #[serde(default, deserialize_with = "deserialize_ban_type")]
    pub ban_type: u32,
    #[serde(default)]
    pub ban_duration_seconds: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelProfileDetails {
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub profile_image_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatSuperChatDetails {
    #[serde(default)]
    pub amount_micros: u64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub amount_display_string: String,
    #[serde(default)]
    pub user_comment: Option<String>,
    #[serde(default)]
    pub tier: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatSuperStickerDetails {
    #[serde(default)]
    pub amount_micros: u64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub amount_display_string: String,
    #[serde(default)]
    pub tier: u32,
    #[serde(default)]
    pub super_sticker_metadata: Option<SuperStickerMetadata>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuperStickerMetadata {
    #[serde(default)]
    pub sticker_id: String,
    #[serde(default)]
    pub alt_text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatNewSponsorDetails {
    #[serde(default)]
    pub member_level_name: Option<String>,
    #[serde(default)]
    pub is_upgrade: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMemberMilestoneDetails {
    #[serde(default)]
    pub member_level_name: Option<String>,
    #[serde(default)]
    pub member_month: Option<u32>,
    #[serde(default)]
    pub user_comment: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatMembershipGiftingDetails {
    #[serde(default)]
    pub gift_memberships_count: i32,
    #[serde(default)]
    pub gift_memberships_level_name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatGiftMembershipReceivedDetails {
    #[serde(default)]
    pub member_level_name: Option<String>,
    #[serde(default)]
    pub gifter_channel_id: Option<String>,
    #[serde(default)]
    pub associated_membership_gifting_message_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatPollDetails {
    #[serde(default)]
    pub metadata: Option<LiveChatPollMetadata>,
    #[serde(default)]
    pub status: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatPollMetadata {
    #[serde(default)]
    pub question_text: String,
    #[serde(default)]
    pub options: Vec<LiveChatPollOption>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatPollOption {
    #[serde(default)]
    pub option_text: String,
    #[serde(default)]
    pub tally: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChatGiftDetails {
    #[serde(default)]
    pub gift_name: Option<String>,
    #[serde(default)]
    pub jewels_amount: Option<i32>,
    #[serde(default)]
    pub gift_url: Option<String>,
    #[serde(default)]
    pub alt_text: Option<String>,
    #[serde(default)]
    pub combo_count: Option<i32>,
}

fn deserialize_snippet_type<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawType {
        Num(u32),
        Str(String),
    }
    match RawType::deserialize(deserializer)? {
        RawType::Num(n) => Ok(n),
        RawType::Str(s) => Ok(match s.as_str() {
            "textMessageEvent" | "TEXT_MESSAGE_EVENT" => 1,
            "tombstone" | "TOMBSTONE" => 2,
            "fanFundingEvent" | "FAN_FUNDING_EVENT" => 3,
            "chatEndedEvent" | "CHAT_ENDED_EVENT" => 4,
            "sponsorOnlyModeStartedEvent" | "SPONSOR_ONLY_MODE_STARTED_EVENT" => 5,
            "sponsorOnlyModeEndedEvent" | "SPONSOR_ONLY_MODE_ENDED_EVENT" => 6,
            "newSponsorEvent" | "NEW_SPONSOR_EVENT" => 7,
            "messageDeletedEvent" | "MESSAGE_DELETED_EVENT" => 8,
            "messageRetractedEvent" | "MESSAGE_RETRACTED_EVENT" => 9,
            "userBannedEvent" | "USER_BANNED_EVENT" => 10,
            "superChatEvent" | "SUPER_CHAT_EVENT" => 15,
            "superStickerEvent" | "SUPER_STICKER_EVENT" => 16,
            "memberMilestoneChatEvent" | "MEMBER_MILESTONE_CHAT_EVENT" => 17,
            "membershipGiftingEvent" | "MEMBERSHIP_GIFTING_EVENT" => 18,
            "giftMembershipReceivedEvent" | "GIFT_MEMBERSHIP_RECEIVED_EVENT" => 19,
            "pollEvent" | "POLL_EVENT" => 20,
            "giftEvent" | "GIFT_EVENT" => 21,
            _ => 0,
        }),
    }
}

fn deserialize_ban_type<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawBan {
        Num(u32),
        Str(String),
    }
    match RawBan::deserialize(deserializer)? {
        RawBan::Num(n) => Ok(n),
        RawBan::Str(s) => Ok(match s.to_ascii_lowercase().as_str() {
            "temporary" => 2,
            _ => 1,
        }),
    }
}

// ============================================================
// Pure-Rust Protobuf Wire Codec + gRPC Length-Prefixed Framing
// ============================================================

pub fn encode_grpc_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(0u8); // uncompressed
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Extracts complete gRPC frames from `buf`, leaving any trailing partial frame in `buf`.
pub fn drain_grpc_frames(buf: &mut Vec<u8>) -> Result<Vec<Vec<u8>>, NetError> {
    let mut frames = Vec::new();
    let mut offset = 0usize;
    while buf.len().saturating_sub(offset) >= 5 {
        let compressed = buf[offset];
        if compressed != 0 {
            return Err(NetError::Protocol(
                "compressed gRPC frames are not supported".to_string(),
            ));
        }
        let len = u32::from_be_bytes([
            buf[offset + 1],
            buf[offset + 2],
            buf[offset + 3],
            buf[offset + 4],
        ]) as usize;
        if buf.len().saturating_sub(offset + 5) < len {
            break;
        }
        frames.push(buf[offset + 5..offset + 5 + len].to_vec());
        offset += 5 + len;
    }
    if offset > 0 {
        buf.drain(..offset);
    }
    Ok(frames)
}

pub fn encode_stream_list_request(req: &LiveChatMessageListRequest) -> Vec<u8> {
    let mut buf = Vec::new();
    if !req.live_chat_id.is_empty() {
        write_string_field(&mut buf, 1, &req.live_chat_id);
    }
    if let Some(hl) = &req.hl {
        write_string_field(&mut buf, 2, hl);
    }
    if let Some(size) = req.profile_image_size {
        write_varint_field(&mut buf, 3, u64::from(size));
    }
    if let Some(pt) = &req.page_token {
        write_string_field(&mut buf, 99, pt);
    }
    for part in &req.part {
        write_string_field(&mut buf, 100, part);
    }
    buf
}

pub fn decode_stream_list_response(data: &[u8]) -> Result<LiveChatMessageListResponse, NetError> {
    let mut resp = LiveChatMessageListResponse::default();
    let mut cursor = ProtoReader::new(data);
    while let Some((field, wire)) = cursor.next_tag()? {
        match (field, wire) {
            (2, 2) => resp.offline_at = Some(cursor.read_string()?),
            (100602, 2) => resp.next_page_token = Some(cursor.read_string()?),
            (1007, 2) => {
                let bytes = cursor.read_bytes()?;
                resp.items.push(decode_live_chat_message(bytes)?);
            }
            (1008, 2) => {
                let bytes = cursor.read_bytes()?;
                resp.active_poll_item = Some(decode_live_chat_message(bytes)?);
            }
            _ => cursor.skip(wire)?,
        }
    }
    Ok(resp)
}

fn decode_live_chat_message(data: &[u8]) -> Result<LiveChatMessage, NetError> {
    let mut msg = LiveChatMessage::default();
    let mut cursor = ProtoReader::new(data);
    while let Some((field, wire)) = cursor.next_tag()? {
        match (field, wire) {
            (101, 2) => msg.id = cursor.read_string()?,
            (2, 2) => msg.snippet = Some(decode_snippet(cursor.read_bytes()?)?),
            (3, 2) => msg.author_details = Some(decode_author_details(cursor.read_bytes()?)?),
            _ => cursor.skip(wire)?,
        }
    }
    Ok(msg)
}

fn decode_author_details(data: &[u8]) -> Result<LiveChatMessageAuthorDetails, NetError> {
    let mut d = LiveChatMessageAuthorDetails::default();
    let mut cursor = ProtoReader::new(data);
    while let Some((field, wire)) = cursor.next_tag()? {
        match (field, wire) {
            (10101, 2) => d.channel_id = cursor.read_string()?,
            (102, 2) => d.channel_url = cursor.read_string()?,
            (103, 2) => d.display_name = cursor.read_string()?,
            (104, 2) => d.profile_image_url = Some(cursor.read_string()?),
            (4, 0) => d.is_verified = cursor.read_varint()? != 0,
            (5, 0) => d.is_chat_owner = cursor.read_varint()? != 0,
            (6, 0) => d.is_chat_sponsor = cursor.read_varint()? != 0,
            (7, 0) => d.is_chat_moderator = cursor.read_varint()? != 0,
            _ => cursor.skip(wire)?,
        }
    }
    Ok(d)
}

fn decode_snippet(data: &[u8]) -> Result<LiveChatMessageSnippet, NetError> {
    let mut s = LiveChatMessageSnippet::default();
    let mut cursor = ProtoReader::new(data);
    while let Some((field, wire)) = cursor.next_tag()? {
        match (field, wire) {
            (1, 0) => s.snippet_type = cursor.read_varint()? as u32,
            (201, 2) => s.live_chat_id = Some(cursor.read_string()?),
            (301, 2) => s.author_channel_id = Some(cursor.read_string()?),
            (4, 2) => s.published_at = Some(cursor.read_string()?),
            (16, 2) => s.display_message = Some(cursor.read_string()?),
            (19, 2) => s.text_message_details = Some(decode_text_details(cursor.read_bytes()?)?),
            (20, 2) => {
                s.message_deleted_details = Some(decode_deleted_details(cursor.read_bytes()?)?)
            }
            (21, 2) => {
                s.message_retracted_details = Some(decode_retracted_details(cursor.read_bytes()?)?)
            }
            (22, 2) => s.user_banned_details = Some(decode_banned_details(cursor.read_bytes()?)?),
            (27, 2) => s.super_chat_details = Some(decode_super_chat(cursor.read_bytes()?)?),
            (28, 2) => s.super_sticker_details = Some(decode_super_sticker(cursor.read_bytes()?)?),
            (29, 2) => s.new_sponsor_details = Some(decode_new_sponsor(cursor.read_bytes()?)?),
            (30, 2) => {
                s.member_milestone_chat_details =
                    Some(decode_member_milestone(cursor.read_bytes()?)?)
            }
            (31, 2) => {
                s.membership_gifting_details =
                    Some(decode_membership_gifting(cursor.read_bytes()?)?)
            }
            (32, 2) => {
                s.gift_membership_received_details =
                    Some(decode_gift_membership_received(cursor.read_bytes()?)?)
            }
            (33, 2) => s.poll_details = Some(decode_poll_details(cursor.read_bytes()?)?),
            (34, 2) => s.gift_details = Some(decode_gift_details(cursor.read_bytes()?)?),
            _ => cursor.skip(wire)?,
        }
    }
    Ok(s)
}

fn decode_text_details(data: &[u8]) -> Result<LiveChatTextMessageDetails, NetError> {
    let mut out = LiveChatTextMessageDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.message_text = c.read_string()?,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_deleted_details(data: &[u8]) -> Result<LiveChatMessageDeletedDetails, NetError> {
    let mut out = LiveChatMessageDeletedDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (101, 2) => out.deleted_message_id = c.read_string()?,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_retracted_details(data: &[u8]) -> Result<LiveChatMessageRetractedDetails, NetError> {
    let mut out = LiveChatMessageRetractedDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (201, 2) => out.retracted_message_id = c.read_string()?,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_banned_details(data: &[u8]) -> Result<LiveChatUserBannedDetails, NetError> {
    let mut out = LiveChatUserBannedDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.banned_user_details = Some(decode_channel_profile(c.read_bytes()?)?),
            (2, 0) => out.ban_type = c.read_varint()? as u32,
            (4, 0) => out.ban_duration_seconds = Some(c.read_varint()?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_channel_profile(data: &[u8]) -> Result<ChannelProfileDetails, NetError> {
    let mut out = ChannelProfileDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (101, 2) => out.channel_id = c.read_string()?,
            (3, 2) => out.display_name = c.read_string()?,
            (4, 2) => out.profile_image_url = Some(c.read_string()?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_super_chat(data: &[u8]) -> Result<LiveChatSuperChatDetails, NetError> {
    let mut out = LiveChatSuperChatDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 0) => out.amount_micros = c.read_varint()?,
            (2, 2) => out.currency = c.read_string()?,
            (3, 2) => out.amount_display_string = c.read_string()?,
            (4, 2) => out.user_comment = Some(c.read_string()?),
            (5, 0) => out.tier = c.read_varint()? as u32,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_super_sticker(data: &[u8]) -> Result<LiveChatSuperStickerDetails, NetError> {
    let mut out = LiveChatSuperStickerDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 0) => out.amount_micros = c.read_varint()?,
            (2, 2) => out.currency = c.read_string()?,
            (3, 2) => out.amount_display_string = c.read_string()?,
            (4, 0) => out.tier = c.read_varint()? as u32,
            (5, 2) => out.super_sticker_metadata = Some(decode_sticker_meta(c.read_bytes()?)?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_sticker_meta(data: &[u8]) -> Result<SuperStickerMetadata, NetError> {
    let mut out = SuperStickerMetadata::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.sticker_id = c.read_string()?,
            (2, 2) => out.alt_text = c.read_string()?,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_new_sponsor(data: &[u8]) -> Result<LiveChatNewSponsorDetails, NetError> {
    let mut out = LiveChatNewSponsorDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.member_level_name = Some(c.read_string()?),
            (2, 0) => out.is_upgrade = c.read_varint()? != 0,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_member_milestone(data: &[u8]) -> Result<LiveChatMemberMilestoneDetails, NetError> {
    let mut out = LiveChatMemberMilestoneDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.member_level_name = Some(c.read_string()?),
            (2, 0) => out.member_month = Some(c.read_varint()? as u32),
            (3, 2) => out.user_comment = Some(c.read_string()?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_membership_gifting(data: &[u8]) -> Result<LiveChatMembershipGiftingDetails, NetError> {
    let mut out = LiveChatMembershipGiftingDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 0) => out.gift_memberships_count = c.read_varint()? as i32,
            (2, 2) => out.gift_memberships_level_name = Some(c.read_string()?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_gift_membership_received(
    data: &[u8],
) -> Result<LiveChatGiftMembershipReceivedDetails, NetError> {
    let mut out = LiveChatGiftMembershipReceivedDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.member_level_name = Some(c.read_string()?),
            (2, 2) => out.gifter_channel_id = Some(c.read_string()?),
            (3, 2) => out.associated_membership_gifting_message_id = Some(c.read_string()?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_poll_details(data: &[u8]) -> Result<LiveChatPollDetails, NetError> {
    let mut out = LiveChatPollDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.metadata = Some(decode_poll_meta(c.read_bytes()?)?),
            (2, 0) => out.status = c.read_varint()? as u32,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_poll_meta(data: &[u8]) -> Result<LiveChatPollMetadata, NetError> {
    let mut out = LiveChatPollMetadata::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.question_text = c.read_string()?,
            (2, 2) => out.options.push(decode_poll_option(c.read_bytes()?)?),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_poll_option(data: &[u8]) -> Result<LiveChatPollOption, NetError> {
    let mut out = LiveChatPollOption::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.option_text = c.read_string()?,
            (2, 0) => out.tally = c.read_varint()? as i64,
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn decode_gift_details(data: &[u8]) -> Result<LiveChatGiftDetails, NetError> {
    let mut out = LiveChatGiftDetails::default();
    let mut c = ProtoReader::new(data);
    while let Some((f, w)) = c.next_tag()? {
        match (f, w) {
            (1, 2) => out.gift_name = Some(c.read_string()?),
            (3, 0) => out.jewels_amount = Some(c.read_varint()? as i32),
            (4, 2) => out.gift_url = Some(c.read_string()?),
            (5, 2) => out.alt_text = Some(c.read_string()?),
            (8, 0) => out.combo_count = Some(c.read_varint()? as i32),
            _ => c.skip(w)?,
        }
    }
    Ok(out)
}

fn write_varint(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn write_tag(buf: &mut Vec<u8>, field: u32, wire: u8) {
    write_varint(buf, (u64::from(field) << 3) | u64::from(wire));
}

fn write_varint_field(buf: &mut Vec<u8>, field: u32, val: u64) {
    write_tag(buf, field, 0);
    write_varint(buf, val);
}

fn write_string_field(buf: &mut Vec<u8>, field: u32, value: &str) {
    write_tag(buf, field, 2);
    write_varint(buf, value.len() as u64);
    buf.extend_from_slice(value.as_bytes());
}

struct ProtoReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ProtoReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn next_tag(&mut self) -> Result<Option<(u32, u8)>, NetError> {
        if self.pos >= self.data.len() {
            return Ok(None);
        }
        let tag = self.read_varint()?;
        let field = (tag >> 3) as u32;
        let wire = (tag & 0x07) as u8;
        Ok(Some((field, wire)))
    }

    fn read_varint(&mut self) -> Result<u64, NetError> {
        let mut result = 0u64;
        let mut shift = 0u32;
        while self.pos < self.data.len() && shift < 64 {
            let byte = self.data[self.pos];
            self.pos += 1;
            result |= u64::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                return Ok(result);
            }
            shift += 7;
        }
        Err(NetError::Protocol("truncated protobuf varint".to_string()))
    }

    fn read_bytes(&mut self) -> Result<&'a [u8], NetError> {
        let len = self.read_varint()? as usize;
        if self.pos + len > self.data.len() {
            return Err(NetError::Protocol(
                "truncated protobuf length-delimited field".to_string(),
            ));
        }
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    fn read_string(&mut self) -> Result<String, NetError> {
        let bytes = self.read_bytes()?;
        String::from_utf8(bytes.to_vec())
            .map_err(|e| NetError::Protocol(format!("invalid utf8 in protobuf string: {e}")))
    }

    fn skip(&mut self, wire: u8) -> Result<(), NetError> {
        match wire {
            0 => {
                let _ = self.read_varint()?;
                Ok(())
            }
            1 => {
                if self.pos + 8 > self.data.len() {
                    return Err(NetError::Protocol("truncated fixed64".to_string()));
                }
                self.pos += 8;
                Ok(())
            }
            2 => {
                let _ = self.read_bytes()?;
                Ok(())
            }
            5 => {
                if self.pos + 4 > self.data.len() {
                    return Err(NetError::Protocol("truncated fixed32".to_string()));
                }
                self.pos += 4;
                Ok(())
            }
            other => Err(NetError::Protocol(format!(
                "unsupported protobuf wire type {other}"
            ))),
        }
    }
}

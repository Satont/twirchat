use reqwest::Client;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::sanitize_display_text;
use crate::net::auth::{TWITCH_TV_CLIENT_ID, TWITCH_WEB_CLIENT_ID, TwitchWebSession};
use crate::net::error::NetError;
use crate::net::http::build_http_client;
use crate::platforms::events::PinnedChatMessage;

const TWITCH_GQL_CLIENT_VERSION: &str = "ef928475-9403-42f2-8a34-55784bd08e16";
const TWITCH_TV_ORIGIN: &str = "https://android.tv.twitch.tv";
const TWITCH_TV_REFERER: &str = "https://android.tv.twitch.tv/";
const GET_PINNED_CHAT_HASH: &str =
    "2d099d4c9b6af80a07d8440140c4f3dbb04d516b35c401aab7ce8f60765308d5";

const POLL_CONTEXT_QUERY: &str = "query ChannelPollContext($login:String!){user(login:$login){viewablePoll{id title status remainingDurationMilliseconds startedAt endedAt settings{communityPointsVotes{isEnabled cost}} choices{id title totalVoters votes{total base communityPoints}}}} currentUser{id}}";
const VOTE_IN_POLL_MUTATION: &str = "mutation VoteInPoll($input:VoteInPollInput!){voteInPoll(input:$input){poll{id title status choices{id title votes{total base communityPoints}}} error{code}}}";
const PREDICTION_CONTEXT_QUERY: &str = "query ChannelPointsPredictionContext($channelLogin:String!){channel(name:$channelLogin){id activePredictionEvents{id title status predictionWindowSeconds createdAt lockedAt outcomes{id title totalUsers totalPoints color}} lockedPredictionEvents{id title status predictionWindowSeconds createdAt lockedAt outcomes{id title totalUsers totalPoints color}}}}";
const MAKE_PREDICTION_MUTATION: &str = "mutation MakePrediction($input:MakePredictionInput!){makePrediction(input:$input){prediction{id points outcome{id title}} error{code}}}";
const REDEEM_CUSTOM_REWARD_MUTATION: &str = "mutation RedeemCustomReward($input:RedeemCommunityPointsCustomRewardInput!){redeemCommunityPointsCustomReward(input:$input){redemption{id} error{code}}}";
const SEND_HIGHLIGHTED_MESSAGE_MUTATION: &str = "mutation SendHighlightedChatMessage($input:SendHighlightedChatMessageInput!){sendHighlightedChatMessage(input:$input){balance error{code}}}";
const SEND_SUBS_ONLY_MESSAGE_MUTATION: &str = "mutation SendSubsOnlyMessage($input:SendChatMessageThroughSubscriberModeInput!){sendChatMessageThroughSubscriberMode(input:$input){balance error{code}}}";
const UNLOCK_RANDOM_SUB_EMOTE_MUTATION: &str = "mutation UnlockRandomSubscriberEmote($input:UnlockRandomSubscriberEmoteInput!){unlockRandomSubscriberEmote(input:$input){balance emote{id token} error{code}}}";
const UNLOCK_CHOSEN_SUB_EMOTE_MUTATION: &str = "mutation UnlockChosenSubscriberEmote($input:UnlockChosenSubscriberEmoteInput!){unlockChosenSubscriberEmote(input:$input){balance error{code}}}";
const UNLOCK_MODIFIED_SUB_EMOTE_MUTATION: &str = "mutation UnlockChosenModifiedSubscriberEmote($input:UnlockChosenModifiedSubscriberEmoteInput!){unlockChosenModifiedSubscriberEmote(input:$input){balance error{code}}}";
const FOLLOW_USER_MUTATION: &str = "mutation FollowUser($input:FollowUserInput!){followUser(input:$input){follow{disableNotifications} error{code}}}";
const UNFOLLOW_USER_MUTATION: &str = "mutation UnfollowUser($input:UnfollowUserInput!){unfollowUser(input:$input){follow{user{id}} error{code}}}";
const PIN_MESSAGE_MUTATION: &str = "mutation PinChatMessage($input:PinChatMessageInput!){pinChatMessage(input:$input){pinnedChatMessage{id} error{code}}}";
const UNPIN_MESSAGE_MUTATION: &str = "mutation UnpinChatMessage($input:UnpinChatMessageInput!){unpinChatMessage(input:$input){unpinnedChatMessageID error{code}}}";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlPoll {
    pub id: String,
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub choices: Vec<GqlPollChoice>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlPollChoice {
    pub id: String,
    pub title: String,
    pub total_votes: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlPrediction {
    pub id: String,
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub outcomes: Vec<GqlPredictionOutcome>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlPredictionOutcome {
    pub id: String,
    pub title: String,
    pub total_users: u64,
    pub total_points: u64,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlEmoteModification {
    pub id: String,
    pub token: String,
    pub modifier_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlUnlockableEmote {
    pub id: String,
    pub token: String,
    pub is_unlockable: bool,
    #[serde(default)]
    pub modifications: Vec<GqlEmoteModification>,
}

#[derive(Debug, Clone, Default)]
pub struct GqlChannelPointsContext {
    pub broadcaster_id: Option<String>,
    pub rewards: Vec<crate::platforms::twitch::helix::HelixCustomReward>,
    pub unlockable_emotes: Vec<GqlUnlockableEmote>,
    pub points_balance: Option<u64>,
    pub points_name: Option<String>,
    pub points_image_url: Option<String>,
    pub viewer_is_subscriber: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct RedeemAutomaticRewardInput<'a> {
    pub channel_id: &'a str,
    pub automatic_type: &'a str,
    pub cost: u64,
    pub text_input: Option<&'a str>,
    pub emote_id: Option<&'a str>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedeemAutomaticRewardResult {
    pub unlocked_emote_id: Option<String>,
    pub unlocked_emote_token: Option<String>,
    pub balance: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
pub struct RedeemCustomRewardInput<'a> {
    pub channel_id: &'a str,
    pub reward_id: &'a str,
    pub title: &'a str,
    pub cost: u64,
    pub prompt: Option<&'a str>,
    pub text_input: Option<&'a str>,
}

const CHANNEL_POINTS_CONTEXT_HASH: &str =
    "7fe050e3761eb2cf258d70ee1a21cbd76fa8cf3d7e7b12fc437e7029d446b5e3";

#[derive(Clone)]
pub struct TwitchGqlClient {
    endpoint: String,
    http: Client,
    device_id: String,
    session_id: String,
}

impl TwitchGqlClient {
    pub fn new(endpoint: String) -> Result<Self, NetError> {
        Ok(Self {
            endpoint,
            http: build_http_client()?,
            device_id: Uuid::new_v4().simple().to_string(),
            session_id: Uuid::new_v4().simple().to_string(),
        })
    }

    fn apply_gql_headers(
        &self,
        req: reqwest::RequestBuilder,
        session: Option<&TwitchWebSession>,
    ) -> reqwest::RequestBuilder {
        let mut req = req
            .header("X-Device-Id", &self.device_id)
            .header("Client-Session-Id", &self.session_id)
            .header("Client-Version", TWITCH_GQL_CLIENT_VERSION);
        if let Some(sess) = session {
            req = req
                .header("Client-Id", &sess.client_id)
                .header("Authorization", format!("OAuth {}", sess.token));
            if sess.client_id == TWITCH_TV_CLIENT_ID {
                req = req
                    .header("Origin", TWITCH_TV_ORIGIN)
                    .header("Referer", TWITCH_TV_REFERER);
            }
        } else {
            req = req.header("Client-Id", TWITCH_WEB_CLIENT_ID);
        }
        req
    }

    async fn execute(
        &self,
        session: &TwitchWebSession,
        operation_name: &str,
        query: &str,
        variables: serde_json::Value,
    ) -> Result<serde_json::Value, NetError> {
        let payload = serde_json::json!({
            "operationName": operation_name,
            "query": query,
            "variables": variables,
        });
        let resp = self
            .apply_gql_headers(self.http.post(&self.endpoint), Some(session))
            .json(&payload)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(
                "Twitch GQL web/points session rejected".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        let parsed: serde_json::Value = serde_json::from_str(&text)?;
        if let Some(errors) = parsed.get("errors").and_then(|e| e.as_array())
            && !errors.is_empty()
        {
            let msg = errors[0]
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("Twitch GQL error");
            return Err(NetError::Protocol(msg.to_string()));
        }
        Ok(parsed)
    }

    pub async fn fetch_poll_context(
        &self,
        session: &TwitchWebSession,
        channel_login: &str,
    ) -> Result<Option<GqlPoll>, NetError> {
        let resp = self
            .execute(
                session,
                "ChannelPollContext",
                POLL_CONTEXT_QUERY,
                serde_json::json!({ "login": channel_login.to_lowercase() }),
            )
            .await?;
        let Some(poll) = resp.pointer("/data/user/viewablePoll") else {
            return Ok(None);
        };
        if poll.is_null() {
            return Ok(None);
        }
        let choices = poll
            .get("choices")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|c| GqlPollChoice {
                        id: c
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        title: c
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        total_votes: c
                            .pointer("/votes/total")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(Some(GqlPoll {
            id: poll
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            title: poll
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            status: poll
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            choices,
        }))
    }

    pub async fn vote_in_poll(
        &self,
        session: &TwitchWebSession,
        poll_id: &str,
        choice_id: &str,
    ) -> Result<(), NetError> {
        let resp = self
            .execute(
                session,
                "VoteInPoll",
                VOTE_IN_POLL_MUTATION,
                serde_json::json!({
                    "input": {
                        "pollID": poll_id,
                        "choiceID": choice_id,
                    }
                }),
            )
            .await?;
        check_mutation_error(&resp, "/data/voteInPoll/error/code")
    }

    pub async fn fetch_prediction_context(
        &self,
        session: &TwitchWebSession,
        channel_login: &str,
    ) -> Result<Vec<GqlPrediction>, NetError> {
        let resp = self
            .execute(
                session,
                "ChannelPointsPredictionContext",
                PREDICTION_CONTEXT_QUERY,
                serde_json::json!({ "channelLogin": channel_login.to_lowercase() }),
            )
            .await?;
        let mut out = Vec::new();
        for ptr in [
            "/data/channel/activePredictionEvents",
            "/data/channel/lockedPredictionEvents",
        ] {
            if let Some(arr) = resp.pointer(ptr).and_then(|v| v.as_array()) {
                for ev in arr {
                    let outcomes = ev
                        .get("outcomes")
                        .and_then(|v| v.as_array())
                        .map(|list| {
                            list.iter()
                                .map(|o| GqlPredictionOutcome {
                                    id: o
                                        .get("id")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    title: o
                                        .get("title")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    total_users: o
                                        .get("totalUsers")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0),
                                    total_points: o
                                        .get("totalPoints")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0),
                                    color: o
                                        .get("color")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(GqlPrediction {
                        id: ev
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        title: ev
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        status: ev
                            .get("status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        outcomes,
                    });
                }
            }
        }
        Ok(out)
    }

    pub async fn make_prediction(
        &self,
        session: &TwitchWebSession,
        event_id: &str,
        outcome_id: &str,
        points: u64,
    ) -> Result<(), NetError> {
        let resp = self
            .execute(
                session,
                "MakePrediction",
                MAKE_PREDICTION_MUTATION,
                serde_json::json!({
                    "input": {
                        "eventID": event_id,
                        "outcomeID": outcome_id,
                        "points": points,
                        "transactionID": Uuid::new_v4().to_string(),
                    }
                }),
            )
            .await?;
        check_mutation_error(&resp, "/data/makePrediction/error/code")
    }

    pub async fn fetch_channel_points_context(
        &self,
        session: Option<&TwitchWebSession>,
        channel_login: &str,
    ) -> Result<GqlChannelPointsContext, NetError> {
        let login = channel_login
            .trim()
            .trim_start_matches('#')
            .to_ascii_lowercase();
        let body = serde_json::json!({
            "operationName": "ChannelPointsContext",
            "variables": {
                "channelLogin": login,
                "includeGoalTypes": ["CREATOR", "BOOST"],
            },
            "extensions": {
                "persistedQuery": {
                    "version": 1,
                    "sha256Hash": CHANNEL_POINTS_CONTEXT_HASH,
                }
            }
        });
        let resp = self
            .apply_gql_headers(self.http.post(&self.endpoint), session)
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(
                "Twitch GQL web/points session rejected".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: format!("Twitch GQL ChannelPointsContext HTTP {status}"),
            });
        }
        let json: serde_json::Value = serde_json::from_str(&text)?;
        parse_channel_points_context_response(&json)
    }

    pub async fn redeem_automatic_reward(
        &self,
        session: &TwitchWebSession,
        params: RedeemAutomaticRewardInput<'_>,
    ) -> Result<RedeemAutomaticRewardResult, NetError> {
        let tx_id = Uuid::new_v4().simple().to_string();
        match params.automatic_type {
            "SEND_HIGHLIGHTED_MESSAGE" => {
                let message = params.text_input.map(str::trim).unwrap_or("");
                let resp = self
                    .execute(
                        session,
                        "SendHighlightedChatMessage",
                        SEND_HIGHLIGHTED_MESSAGE_MUTATION,
                        serde_json::json!({
                            "input": {
                                "channelID": params.channel_id,
                                "cost": params.cost,
                                "message": message,
                                "transactionID": tx_id,
                            }
                        }),
                    )
                    .await?;
                check_mutation_error(&resp, "/data/sendHighlightedChatMessage/error/code")?;
                Ok(RedeemAutomaticRewardResult {
                    balance: resp
                        .pointer("/data/sendHighlightedChatMessage/balance")
                        .and_then(|v| v.as_u64()),
                    ..RedeemAutomaticRewardResult::default()
                })
            }
            "SINGLE_MESSAGE_BYPASS_SUB_MODE" => {
                let message = params.text_input.map(str::trim).unwrap_or("");
                let resp = self
                    .execute(
                        session,
                        "SendSubsOnlyMessage",
                        SEND_SUBS_ONLY_MESSAGE_MUTATION,
                        serde_json::json!({
                            "input": {
                                "channelID": params.channel_id,
                                "cost": params.cost,
                                "message": message,
                                "transactionID": tx_id,
                            }
                        }),
                    )
                    .await?;
                check_mutation_error(
                    &resp,
                    "/data/sendChatMessageThroughSubscriberMode/error/code",
                )?;
                Ok(RedeemAutomaticRewardResult {
                    balance: resp
                        .pointer("/data/sendChatMessageThroughSubscriberMode/balance")
                        .and_then(|v| v.as_u64()),
                    ..RedeemAutomaticRewardResult::default()
                })
            }
            "RANDOM_SUB_EMOTE_UNLOCK" => {
                let resp = self
                    .execute(
                        session,
                        "UnlockRandomSubscriberEmote",
                        UNLOCK_RANDOM_SUB_EMOTE_MUTATION,
                        serde_json::json!({
                            "input": {
                                "channelID": params.channel_id,
                                "cost": params.cost,
                                "transactionID": tx_id,
                            }
                        }),
                    )
                    .await?;
                check_mutation_error(&resp, "/data/unlockRandomSubscriberEmote/error/code")?;
                let unlocked_emote_id = resp
                    .pointer("/data/unlockRandomSubscriberEmote/emote/id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let unlocked_emote_token = resp
                    .pointer("/data/unlockRandomSubscriberEmote/emote/token")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                Ok(RedeemAutomaticRewardResult {
                    unlocked_emote_id,
                    unlocked_emote_token,
                    balance: resp
                        .pointer("/data/unlockRandomSubscriberEmote/balance")
                        .and_then(|v| v.as_u64()),
                })
            }
            "CHOSEN_SUB_EMOTE_UNLOCK" => {
                let emote_id = params
                    .emote_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| NetError::Protocol("Select an emote to unlock.".to_string()))?;
                let resp = self
                    .execute(
                        session,
                        "UnlockChosenSubscriberEmote",
                        UNLOCK_CHOSEN_SUB_EMOTE_MUTATION,
                        serde_json::json!({
                            "input": {
                                "channelID": params.channel_id,
                                "emoteID": emote_id,
                                "cost": params.cost,
                                "transactionID": tx_id,
                            }
                        }),
                    )
                    .await?;
                check_mutation_error(&resp, "/data/unlockChosenSubscriberEmote/error/code")?;
                Ok(RedeemAutomaticRewardResult {
                    unlocked_emote_id: Some(emote_id.to_string()),
                    unlocked_emote_token: None,
                    balance: resp
                        .pointer("/data/unlockChosenSubscriberEmote/balance")
                        .and_then(|v| v.as_u64()),
                })
            }
            "CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK" => {
                let emote_id = params
                    .emote_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        NetError::Protocol("Select an emote modification to unlock.".to_string())
                    })?;
                let resp = self
                    .execute(
                        session,
                        "UnlockChosenModifiedSubscriberEmote",
                        UNLOCK_MODIFIED_SUB_EMOTE_MUTATION,
                        serde_json::json!({
                            "input": {
                                "channelID": params.channel_id,
                                "emoteID": emote_id,
                                "cost": params.cost,
                                "transactionID": tx_id,
                            }
                        }),
                    )
                    .await?;
                check_mutation_error(
                    &resp,
                    "/data/unlockChosenModifiedSubscriberEmote/error/code",
                )?;
                Ok(RedeemAutomaticRewardResult {
                    unlocked_emote_id: Some(emote_id.to_string()),
                    unlocked_emote_token: None,
                    balance: resp
                        .pointer("/data/unlockChosenModifiedSubscriberEmote/balance")
                        .and_then(|v| v.as_u64()),
                })
            }
            other => Err(NetError::Protocol(format!(
                "Unsupported automatic reward '{other}'"
            ))),
        }
    }

    pub async fn redeem_custom_reward(
        &self,
        session: &TwitchWebSession,
        params: RedeemCustomRewardInput<'_>,
    ) -> Result<String, NetError> {
        let prompt_value = params
            .prompt
            .filter(|p| !p.trim().is_empty())
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null);
        let mut input = serde_json::json!({
            "channelID": params.channel_id,
            "rewardID": params.reward_id,
            "title": params.title,
            "cost": params.cost,
            "pricingType": "POINTS",
            "prompt": prompt_value,
            "transactionID": Uuid::new_v4().simple().to_string(),
        });
        if let Some(txt) = params.text_input.filter(|s| !s.is_empty()) {
            input["textInput"] = serde_json::json!(txt);
        }
        let resp = self
            .execute(
                session,
                "RedeemCustomReward",
                REDEEM_CUSTOM_REWARD_MUTATION,
                serde_json::json!({ "input": input }),
            )
            .await?;
        check_mutation_error(&resp, "/data/redeemCommunityPointsCustomReward/error/code")?;
        Ok(resp
            .pointer("/data/redeemCommunityPointsCustomReward/redemption/id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string())
    }

    pub async fn follow_channel(
        &self,
        session: &TwitchWebSession,
        target_channel_id: &str,
        disable_notifications: bool,
    ) -> Result<(), NetError> {
        let resp = self
            .execute(
                session,
                "FollowUser",
                FOLLOW_USER_MUTATION,
                serde_json::json!({
                    "input": {
                        "targetID": target_channel_id,
                        "disableNotifications": disable_notifications,
                    }
                }),
            )
            .await?;
        check_mutation_error(&resp, "/data/followUser/error/code")
    }

    pub async fn unfollow_channel(
        &self,
        session: &TwitchWebSession,
        target_channel_id: &str,
    ) -> Result<(), NetError> {
        let resp = self
            .execute(
                session,
                "UnfollowUser",
                UNFOLLOW_USER_MUTATION,
                serde_json::json!({
                    "input": {
                        "targetID": target_channel_id,
                    }
                }),
            )
            .await?;
        check_mutation_error(&resp, "/data/unfollowUser/error/code")
    }

    pub async fn pin_chat_message(
        &self,
        session: &TwitchWebSession,
        channel_id: &str,
        message_id: &str,
    ) -> Result<(), NetError> {
        self.pin_chat_message_with_duration(session, channel_id, message_id, None)
            .await
    }

    pub async fn pin_chat_message_with_duration(
        &self,
        session: &TwitchWebSession,
        channel_id: &str,
        message_id: &str,
        duration_secs: Option<u32>,
    ) -> Result<(), NetError> {
        let mut input = serde_json::json!({
            "channelID": channel_id,
            "messageID": message_id,
        });
        if let Some(secs) = duration_secs.filter(|&s| s > 0)
            && let Some(obj) = input.as_object_mut()
        {
            obj.insert("duration".to_string(), serde_json::json!(secs));
        }
        let resp = self
            .execute(
                session,
                "PinChatMessage",
                PIN_MESSAGE_MUTATION,
                serde_json::json!({ "input": input }),
            )
            .await?;
        check_mutation_error(&resp, "/data/pinChatMessage/error/code")
    }

    pub async fn unpin_chat_message(
        &self,
        session: &TwitchWebSession,
        channel_id: &str,
        pinned_message_id: &str,
    ) -> Result<(), NetError> {
        let resp = self
            .execute(
                session,
                "UnpinChatMessage",
                UNPIN_MESSAGE_MUTATION,
                serde_json::json!({
                    "input": {
                        "channelID": channel_id,
                        "pinnedChatMessageID": pinned_message_id,
                    }
                }),
            )
            .await?;
        check_mutation_error(&resp, "/data/unpinChatMessage/error/code")
    }

    /// Fetches the active pinned chat message for a Twitch channel using Twitch's public
    /// persisted `GetPinnedChat` GQL query (matches GPUIX `twitch-activities.ts`, requires no
    /// web session cookie).
    pub async fn fetch_pinned_chat_message(
        &self,
        broadcaster_id: &str,
    ) -> Result<Option<PinnedChatMessage>, NetError> {
        let bid = broadcaster_id.trim();
        if bid.is_empty() {
            return Ok(None);
        }
        let payload = serde_json::json!([
            {
                "operationName": "GetPinnedChat",
                "extensions": {
                    "persistedQuery": {
                        "version": 1,
                        "sha256Hash": GET_PINNED_CHAT_HASH,
                    }
                },
                "variables": {
                    "channelID": bid,
                    "count": 1,
                }
            }
        ]);
        let resp = self
            .http
            .post(&self.endpoint)
            .header("Client-Id", TWITCH_WEB_CLIENT_ID)
            .header("X-Device-Id", &self.device_id)
            .header("Client-Session-Id", &self.session_id)
            .header("Client-Version", TWITCH_GQL_CLIENT_VERSION)
            .json(&payload)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        let parsed: serde_json::Value = serde_json::from_str(&text)?;
        parse_gql_pinned_chat_response(&parsed)
    }
}

/// Parses a Twitch `GetPinnedChat` GQL response (either batched `[ { ... } ]` or single `{ ... }`).
pub fn parse_gql_pinned_chat_response(
    payload: &serde_json::Value,
) -> Result<Option<PinnedChatMessage>, NetError> {
    let result = payload
        .as_array()
        .and_then(|arr| arr.first())
        .unwrap_or(payload);
    if let Some(errors) = result.get("errors").and_then(|e| e.as_array())
        && !errors.is_empty()
    {
        let msg = errors[0]
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Twitch GQL error");
        return Err(NetError::Protocol(msg.to_string()));
    }
    let Some(channel) = result.pointer("/data/channel") else {
        return Ok(None);
    };
    if channel.is_null() {
        return Ok(None);
    }
    let Some(node) = channel
        .pointer("/pinnedChatMessages/edges")
        .and_then(|v| v.as_array())
        .and_then(|edges| edges.first())
        .and_then(|edge| edge.get("node"))
    else {
        return Ok(None);
    };
    let id = node.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
    if id.is_empty() {
        return Ok(None);
    }
    let message = node.get("pinnedMessage");
    let message_id = message
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let raw_text = message
        .and_then(|m| m.pointer("/content/text"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let text = sanitize_display_text(raw_text).trim().to_string();
    if text.is_empty() {
        return Ok(None);
    }
    let sender = message.and_then(|m| m.get("sender"));
    let raw_author = sender
        .and_then(|s| s.get("displayName"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            sender
                .and_then(|s| s.get("login"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");
    let author_name = sanitize_display_text(raw_author).trim().to_string();
    let pinned_at = node
        .get("updatedAt")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let expires_at = node
        .get("endsAt")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(Some(PinnedChatMessage {
        id: id.to_string(),
        message_id,
        author_name,
        text,
        pinned_at,
        expires_at,
    }))
}

fn check_mutation_error(resp: &serde_json::Value, error_ptr: &str) -> Result<(), NetError> {
    if let Some(code) = resp.pointer(error_ptr).and_then(|v| v.as_str())
        && !code.is_empty()
    {
        return Err(NetError::Protocol(format!("Twitch GQL error: {code}")));
    }
    Ok(())
}

fn automatic_reward_order(rtype: &str) -> u8 {
    match rtype {
        "SEND_HIGHLIGHTED_MESSAGE" => 0,
        "RANDOM_SUB_EMOTE_UNLOCK" => 1,
        "SINGLE_MESSAGE_BYPASS_SUB_MODE" => 2,
        "CHOSEN_SUB_EMOTE_UNLOCK" => 3,
        "CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK" => 4,
        _ => 99,
    }
}

fn extract_gql_image_url(val: &serde_json::Value, pointers: &[&str]) -> Option<String> {
    pointers
        .iter()
        .find_map(|p| val.pointer(p).and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_hex_color(val: &serde_json::Value) -> Option<String> {
    let raw = val
        .get("backgroundColor")
        .and_then(|v| v.as_str())
        .or_else(|| val.get("defaultBackgroundColor").and_then(|v| v.as_str()))
        .map(str::trim)?;
    if raw.len() == 7 && raw.starts_with('#') && raw[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(raw.to_string())
    } else {
        None
    }
}

fn parse_unlockable_emote(val: &serde_json::Value) -> Option<GqlUnlockableEmote> {
    let emote = val.get("emote");
    let id = emote
        .and_then(|e| e.get("id"))
        .and_then(|v| v.as_str())
        .or_else(|| val.get("id").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let token = emote
        .and_then(|e| e.get("token"))
        .and_then(|v| v.as_str())
        .or_else(|| val.get("token").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_string();
    let is_unlockable = val
        .get("isUnlockable")
        .and_then(|v| v.as_bool())
        .or_else(|| val.get("unlockable").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    let modifications = val
        .get("modifications")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|entry| {
                    let mod_emote = entry.get("emote");
                    let mod_id = mod_emote
                        .and_then(|e| e.get("id"))
                        .and_then(|v| v.as_str())
                        .or_else(|| entry.get("id").and_then(|v| v.as_str()))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?
                        .to_string();
                    let mod_token = mod_emote
                        .and_then(|e| e.get("token"))
                        .and_then(|v| v.as_str())
                        .or_else(|| entry.get("token").and_then(|v| v.as_str()))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&mod_id)
                        .to_string();
                    let modifier = entry.get("modifier");
                    let modifier_id = modifier
                        .and_then(|m| m.get("id"))
                        .and_then(|v| v.as_str())
                        .or_else(|| entry.pointer("/modifier/id").and_then(|v| v.as_str()))
                        .or_else(|| entry.get("modifierId").and_then(|v| v.as_str()))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("UNKNOWN")
                        .to_string();
                    Some(GqlEmoteModification {
                        id: mod_id,
                        token: mod_token,
                        modifier_id,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(GqlUnlockableEmote {
        id,
        token,
        is_unlockable,
        modifications,
    })
}

/// Parses a Twitch `ChannelPointsContext` GQL response (either single `{ ... }` or batched `[ { ... } ]`).
pub fn parse_channel_points_context_response(
    payload: &serde_json::Value,
) -> Result<GqlChannelPointsContext, NetError> {
    let json = payload
        .as_array()
        .and_then(|arr| arr.first())
        .unwrap_or(payload);
    if let Some(errors) = json.get("errors").and_then(|e| e.as_array())
        && !errors.is_empty()
    {
        let msg = errors[0]
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("Twitch GQL error");
        return Err(NetError::Protocol(msg.to_string()));
    }

    let mut ctx = GqlChannelPointsContext {
        broadcaster_id: json
            .pointer("/data/community/id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        viewer_is_subscriber: json
            .pointer("/data/community/self/subscriptionBenefit")
            .and_then(|v| v.as_object())
            .is_some_and(|obj| !obj.is_empty()),
        ..GqlChannelPointsContext::default()
    };

    let Some(channel) = json.pointer("/data/community/channel") else {
        return Ok(ctx);
    };
    let Some(settings) = channel.get("communityPointsSettings") else {
        return Ok(ctx);
    };
    if settings.get("isEnabled").and_then(|v| v.as_bool()) == Some(false) {
        return Ok(ctx);
    }
    ctx.points_name = settings
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    ctx.points_image_url = extract_gql_image_url(
        settings,
        &[
            "/image/url2x",
            "/image/url",
            "/image/url4x",
            "/defaultImage/url2x",
            "/defaultImage/url",
            "/defaultImage/url4x",
        ],
    );
    ctx.points_balance = channel
        .pointer("/self/communityPoints/balance")
        .and_then(|v| v.as_u64());

    let mut auto_rewards = Vec::new();
    if let Some(autos) = settings.get("automaticRewards").and_then(|v| v.as_array()) {
        for r in autos {
            if r.get("pricingType")
                .and_then(|v| v.as_str())
                .is_some_and(|p| p != "POINTS")
            {
                continue;
            }
            let id = r
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let rtype = r.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let title = match rtype {
                "SEND_HIGHLIGHTED_MESSAGE" => "Highlight My Message",
                "SINGLE_MESSAGE_BYPASS_SUB_MODE" => "Send a Message in Sub-Only Mode",
                "RANDOM_SUB_EMOTE_UNLOCK" => "Unlock a Random Sub Emote",
                "CHOSEN_SUB_EMOTE_UNLOCK" => "Choose an Emote to Unlock",
                "CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK" => "Modify a Single Emote",
                _ => continue,
            };
            // Twitch omits or sets `cost: null` for uncustomized automatic rewards and provides `defaultCost`.
            let cost = r
                .get("cost")
                .and_then(|v| v.as_u64())
                .or_else(|| r.get("defaultCost").and_then(|v| v.as_u64()))
                .unwrap_or(0);
            let is_enabled = r.get("isEnabled").and_then(|v| v.as_bool()).unwrap_or(true);
            if id.is_empty() || cost == 0 || !is_enabled {
                continue;
            }
            let image_url = extract_gql_image_url(
                r,
                &[
                    "/image/url2x",
                    "/image/url4x",
                    "/image/url",
                    "/defaultImage/url2x",
                    "/defaultImage/url4x",
                    "/defaultImage/url",
                ],
            );
            let cooldown_expires_at = r
                .get("cooldownExpiresAt")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            auto_rewards.push((
                automatic_reward_order(rtype),
                crate::platforms::twitch::helix::HelixCustomReward {
                    id,
                    title: title.to_string(),
                    prompt: String::new(),
                    cost,
                    is_enabled,
                    is_paused: false,
                    is_user_input_required: matches!(
                        rtype,
                        "SEND_HIGHLIGHTED_MESSAGE" | "SINGLE_MESSAGE_BYPASS_SUB_MODE"
                    ),
                    is_in_stock: r.get("isInStock").and_then(|v| v.as_bool()).unwrap_or(true),
                    background_color: extract_hex_color(r),
                    image: None,
                    default_image: None,
                    image_url,
                    automatic_type: Some(rtype.to_string()),
                    is_hidden_for_subs: r
                        .get("isHiddenForSubs")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    cooldown_expires_at,
                },
            ));
        }
    }
    auto_rewards.sort_by_key(|(order, _)| *order);
    ctx.rewards
        .extend(auto_rewards.into_iter().map(|(_, reward)| reward));

    if let Some(customs) = settings.get("customRewards").and_then(|v| v.as_array()) {
        for r in customs {
            if r.get("pricingType")
                .and_then(|v| v.as_str())
                .is_some_and(|p| p != "POINTS")
            {
                continue;
            }
            let id = r
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let title = r
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let cost = r
                .get("cost")
                .and_then(|v| v.as_u64())
                .or_else(|| r.get("defaultCost").and_then(|v| v.as_u64()))
                .unwrap_or(0);
            if id.is_empty() || title.is_empty() || cost == 0 {
                continue;
            }
            let image_url = extract_gql_image_url(
                r,
                &[
                    "/image/url2x",
                    "/image/url4x",
                    "/image/url",
                    "/defaultImage/url2x",
                    "/defaultImage/url4x",
                    "/defaultImage/url",
                ],
            );
            let cooldown_expires_at = r
                .get("cooldownExpiresAt")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            ctx.rewards
                .push(crate::platforms::twitch::helix::HelixCustomReward {
                    id,
                    title,
                    prompt: r
                        .get("prompt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    cost,
                    is_enabled: r.get("isEnabled").and_then(|v| v.as_bool()).unwrap_or(true),
                    is_paused: r.get("isPaused").and_then(|v| v.as_bool()).unwrap_or(false),
                    is_user_input_required: r
                        .get("isUserInputRequired")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    is_in_stock: r.get("isInStock").and_then(|v| v.as_bool()).unwrap_or(true),
                    background_color: extract_hex_color(r),
                    image: None,
                    default_image: None,
                    image_url,
                    automatic_type: None,
                    is_hidden_for_subs: false,
                    cooldown_expires_at,
                });
        }
    }

    if let Some(variants) = settings.get("emoteVariants").and_then(|v| v.as_array()) {
        ctx.unlockable_emotes = variants.iter().filter_map(parse_unlockable_emote).collect();
    }

    Ok(ctx)
}

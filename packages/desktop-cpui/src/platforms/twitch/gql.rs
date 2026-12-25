use reqwest::Client;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::net::auth::TwitchWebSession;
use crate::net::error::NetError;
use crate::net::http::build_http_client;

const POLL_CONTEXT_QUERY: &str = "query ChannelPollContext($login:String!){user(login:$login){viewablePoll{id title status remainingDurationMilliseconds startedAt endedAt settings{communityPointsVotes{isEnabled cost}} choices{id title totalVoters votes{total base communityPoints}}}} currentUser{id}}";
const VOTE_IN_POLL_MUTATION: &str = "mutation VoteInPoll($input:VoteInPollInput!){voteInPoll(input:$input){poll{id title status choices{id title votes{total base communityPoints}}} error{code}}}";
const PREDICTION_CONTEXT_QUERY: &str = "query ChannelPointsPredictionContext($channelLogin:String!){channel(name:$channelLogin){id activePredictionEvents{id title status predictionWindowSeconds createdAt lockedAt outcomes{id title totalUsers totalPoints color}} lockedPredictionEvents{id title status predictionWindowSeconds createdAt lockedAt outcomes{id title totalUsers totalPoints color}}}}";
const MAKE_PREDICTION_MUTATION: &str = "mutation MakePrediction($input:MakePredictionInput!){makePrediction(input:$input){prediction{id points outcome{id title}} error{code}}}";
const REDEEM_CUSTOM_REWARD_MUTATION: &str = "mutation RedeemCustomReward($input:RedeemCommunityPointsCustomRewardInput!){redeemCommunityPointsCustomReward(input:$input){redemption{id} error{code}}}";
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
            .http
            .post(&self.endpoint)
            .header("Client-Id", &session.client_id)
            .header("Authorization", format!("OAuth {}", session.token))
            .header("X-Device-Id", &self.device_id)
            .header("Client-Session-Id", &self.session_id)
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

    pub async fn redeem_custom_reward(
        &self,
        session: &TwitchWebSession,
        channel_id: &str,
        reward_id: &str,
        title: &str,
        cost: u64,
        text_input: Option<&str>,
    ) -> Result<String, NetError> {
        let mut input = serde_json::json!({
            "channelID": channel_id,
            "rewardID": reward_id,
            "title": title,
            "cost": cost,
            "transactionID": Uuid::new_v4().to_string(),
        });
        if let Some(txt) = text_input.filter(|s| !s.is_empty()) {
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
        let resp = self
            .execute(
                session,
                "PinChatMessage",
                PIN_MESSAGE_MUTATION,
                serde_json::json!({
                    "input": {
                        "channelID": channel_id,
                        "messageID": message_id,
                    }
                }),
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
}

fn check_mutation_error(resp: &serde_json::Value, error_ptr: &str) -> Result<(), NetError> {
    if let Some(code) = resp.pointer(error_ptr).and_then(|v| v.as_str())
        && !code.is_empty()
    {
        return Err(NetError::Protocol(format!("Twitch GQL error: {code}")));
    }
    Ok(())
}

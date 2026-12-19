import type { TwitchUserCredentials } from '../../twitch-users'

export interface ChatToolsInput extends TwitchUserCredentials {
  channelSlug: string
  platformUserId: string
  scopes: readonly string[]
}

export interface ChatToolsDependencies {
  fetch(input: string, init?: RequestInit): Promise<Response>
  resolveTwitchUserId(
    identifier: string,
    credentials: TwitchUserCredentials,
  ): Promise<string | null>
}

export interface HelixRoomSettings {
  slow_mode: boolean
  slow_mode_wait_time: number | null
  follower_mode: boolean
  follower_mode_duration: number | null
  subscriber_mode: boolean
  emote_mode: boolean
  unique_chat_mode: boolean
}

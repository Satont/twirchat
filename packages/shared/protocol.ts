import type { DonationEvent, DonationShareChannel, DonationShareIdentity } from './donations'
import type { Platform } from './types'
import type { YouTubeChatRelayEvent } from './youtube-chat'

/**
 * Протокол WebSocket между backend и desktop-приложением.
 *
 * Desktop подключается к backend с заголовком:
 *   X-Client-Secret: <uuid>
 *
 * Backend пушит сообщения в desktop в виде JSON-объектов BackendToDesktopMessage.
 * Desktop отправляет команды в виде DesktopToBackendMessage.
 *
 * NOTE: chat_message / chat_event / platform_status are no longer forwarded
 * through the backend — platform adapters run directly in the Bun process.
 * channel_join / channel_leave / send_message are handled locally by adapters.
 */

export const DESKTOP_CLIENT_SECRET_HEADER = 'X-Client-Secret'
export const DESKTOP_WEBSOCKET_PATH = '/ws'

export interface SevenTVEmote {
  id: string
  alias: string
  name: string
  animated: boolean
  zeroWidth: boolean
  aspectRatio: number
  imageUrl: string
}

export type EmoteSource =
  | 'channel'
  | 'seventv'
  | 'collectibles'
  | 'global'
  | 'bttv'
  | 'ffz'
  | 'personal'

export interface EmoteCatalogEntry {
  id: string
  alias: string
  name: string
  imageUrl: string
  animated: boolean
  zeroWidth: boolean
  aspectRatio: number
  source: EmoteSource
  provider?: 'twitch' | 'seventv' | 'bttv' | 'ffz'
  modifier?: boolean
  /**
   * The active Twitch account cannot use this channel emote yet (for example,
   * a subscriber emote without a matching subscription tier).
   */
  locked?: boolean
  /**
   * Subscription tier for Twitch subscriber emotes (1, 2, or 3).
   * Only present when source is 'channel' and emote_type is 'subscriptions'.
   */
  tier?: 1 | 2 | 3
  /** ID of the channel/user that owns this emote, when it comes from another channel. */
  ownerId?: string
  /** Display name/login of the owning channel, when known. */
  ownerName?: string
  /** Avatar URL of the owning channel, when known. */
  ownerAvatarUrl?: string
  /** Twitch Helix emote type, when available. */
  twitchEmoteType?: string
}

// ============================================================
// Backend → Desktop
// ============================================================

export type BackendToDesktopMessage =
  | { type: 'youtube_chat_event'; event: YouTubeChatRelayEvent }
  | { type: 'shared_donation'; channel: DonationShareChannel; donation: DonationEvent }
  | { type: 'auth_url'; platform: Platform; url: string }
  | { type: 'auth_success'; platform: Platform; username: string; displayName: string }
  | { type: 'auth_error'; platform: Platform; error: string }
  | { type: 'error'; message: string }
  | { type: 'pong' }
  | { type: 'chat_message'; data: unknown }
  | { type: 'chat_event'; data: unknown }
  | {
      type: 'platform_status'
      platform: Platform
      status: 'connected' | 'disconnected' | 'error'
      error?: string
    }
  // 7TV events
  | { type: 'seventv_emote_set'; platform: Platform; channelId: string; emotes: SevenTVEmote[] }
  | { type: 'seventv_emote_added'; platform: Platform; channelId: string; emote: SevenTVEmote }
  | { type: 'seventv_emote_removed'; platform: Platform; channelId: string; emoteId: string }
  | {
      type: 'seventv_emote_updated'
      platform: Platform
      channelId: string
      emoteId: string
      alias: string
    }
  // 7TV system notification
  | {
      type: 'seventv_system_message'
      platform: Platform
      channelId: string
      action: 'added' | 'removed' | 'updated'
      emote: SevenTVEmote
      oldAlias?: string
      actorName?: string
    }
  | {
      type: 'seventv_system_message'
      platform: Platform
      channelId: string
      action: 'set_changed'
      setName: string
    }
  | {
      type: 'seventv_system_message'
      platform: Platform
      channelId: string
      action: 'set_renamed'
      oldName: string
      newName: string
    }
  | {
      type: 'seventv_system_message'
      platform: Platform
      channelId: string
      action: 'set_deleted'
      setName: string
    }

// ============================================================
// Desktop → Backend
// ============================================================

export type DesktopToBackendMessage =
  | {
      type: 'youtube_chat_subscribe'
      subscriptionId: string
      channelId: string
      videoId?: string
      pageToken?: string
    }
  | { type: 'youtube_chat_unsubscribe'; subscriptionId: string }
  | { type: 'ping' }
  /** Proves which chats this streamer owns; an empty list stops sharing. */
  | { type: 'donation_share_identities'; identities: DonationShareIdentity[] }
  | { type: 'donation_share'; donation: DonationEvent }
  /** Replaces the chats whose shared donations this client receives. */
  | { type: 'donation_watch'; channels: DonationShareChannel[] }
  | { type: 'auth_start'; platform: Exclude<Platform, 'twitch' | 'vkplay'> }
  | { type: 'auth_logout'; platform: Platform }
  | { type: 'send_message'; platform: Platform; channel: string; message: string }
  | { type: 'channel_join'; platform: Platform; channel: string }
  | { type: 'channel_leave'; platform: Platform; channel: string }
  // 7TV commands
  | { type: 'seventv_subscribe'; platform: Platform; channelId: string; platformUserId?: string }
  | { type: 'seventv_unsubscribe'; platform: Platform; channelId: string }
  // Client reconnect - send list of subscribed channels
  | {
      type: 'seventv_resubscribe'
      subscriptions: { platform: Platform; channelId: string; platformUserId?: string }[]
    }

// ============================================================
// HTTP API — запросы от desktop к backend
// ============================================================

export const KICK_AUTH_HTTP = Object.freeze({
  start: '/api/auth/kick/start',
  exchange: '/api/auth/kick/exchange',
  refresh: '/api/auth/kick/refresh',
})

/** Legacy hosted Kick OAuth start request. */
export interface AuthStartRequest {
  clientSecret: string
}

export interface AuthStartResponse {
  url: string
}

/**
 * POST /api/auth/kick/start
 * Desktop отправляет PKCE codeChallenge + state, backend формирует authUrl
 */
export interface KickBuildUrlRequest {
  codeChallenge: string
  state: string
  redirectUri: string
}

export interface KickBuildUrlResponse {
  url: string
}

/**
 * POST /api/auth/kick/exchange
 * Desktop получил code из callback, просит backend обменять на токены
 */
export interface KickExchangeRequest {
  code: string
  codeVerifier: string
  redirectUri: string
}

export interface KickExchangeResponse {
  accessToken: string
  refreshToken?: string
  expiresIn?: number
  scope?: string[]
}

/**
 * POST /api/auth/kick/refresh
 * Desktop просит backend обновить Kick токен
 */
export interface KickRefreshRequest {
  refreshToken: string
}

export interface KickRefreshResponse {
  accessToken: string
  refreshToken?: string
  expiresIn?: number
}

// ============================================================
// HTTP API — stream status, update stream, search categories
// ============================================================

/** GET /api/stream-status?platform=twitch|kick&channelId=... */
export interface StreamStatusResponse {
  isLive: boolean
  title: string
  categoryId?: string
  categoryName?: string
  viewerCount?: number
}

/**
 * POST /api/channels-status
 * Bulk stream status for all active channels, fetched in parallel.
 *
 * Request body (JSON): { channels: ChannelStatusRequest[] }
 */
export interface ChannelStatusRequest {
  platform: 'twitch' | 'kick'
  /** For Twitch: the channel login (e.g. "ninja"). For Kick: the channel slug. */
  channelLogin: string
  /**
   * Platform user ID (broadcaster_id for Twitch).
   * When provided for Twitch, the /helix/users login→id resolution step is skipped,
   * saving one API round-trip.
   */
  channelId?: string
}

export interface ChannelStatus {
  platform: 'twitch' | 'kick'
  channelLogin: string
  isLive: boolean
  title: string
  categoryName?: string
  viewerCount?: number
}

export interface ChannelsStatusResponse {
  channels: ChannelStatus[]
}

/** POST /api/update-stream */
export interface UpdateStreamRequest {
  platform: 'kick'
  channelId: string
  /** User access token from the desktop's SQLite */
  userAccessToken: string
  title?: string
  categoryId?: string
}

export interface UpdateStreamResponse {
  ok: boolean
}

/** GET /api/search-categories?platform=twitch|kick&query=... */
export interface CategorySearchResult {
  id: string
  name: string
  thumbnailUrl?: string
}

export interface SearchCategoriesResponse {
  categories: CategorySearchResult[]
}

export type UserCardMetadataPlatform = Extract<Platform, 'twitch' | 'kick'>

export type UserCardFieldStatus = 'available' | 'unavailable' | 'unsupported' | 'missing_permission'

export interface UserCardMetadataRequest {
  platform: UserCardMetadataPlatform
  platformUserId: string
  username?: string
  /**
   * Chat channel context from the selected message.
   * Twitch messages currently carry the channel login here.
   * Kick messages currently carry the broadcaster user id here.
   */
  channelId?: string
  channelSlug?: string
}

export interface UserCardAccountAgeField {
  status: UserCardFieldStatus
  createdAt: string | null
  message?: string
}

export interface UserCardFollowAgeField {
  status: UserCardFieldStatus
  followedAt: string | null
  message?: string
}

export interface UserCardSubscriptionDurationField {
  status: UserCardFieldStatus
  currentlySubscribed: boolean | null
  tier?: string
  isGift?: boolean
  gifterDisplayName?: string
  message?: string
}

export interface UserCardSubAgeField {
  status: UserCardFieldStatus
  months: number | null
  message?: string
}

export interface UserCardMetadataResponse {
  platform: UserCardMetadataPlatform
  platformUserId: string
  fetchedAt: number
  accountAge: UserCardAccountAgeField
  followAge: UserCardFollowAgeField
  subscriptionDuration: UserCardSubscriptionDurationField
  subAge: UserCardSubAgeField
}

// ============================================================

/** GET /api/accounts — список аккаунтов */
export interface AccountsResponse {
  accounts: {
    platform: Platform
    username: string
    displayName: string
    avatarUrl?: string
    connectedAt: number
  }[]
}

/** GET /api/accounts/saved — identities owned by this desktop client, without credentials. */
export interface SavedAccountView {
  id: string
  platform: Platform
  platformUserId: string
  username: string
  displayName: string
  avatarUrl?: string
  scopes: string[]
  connectedAt: number
  active: boolean
}
export interface SavedAccountsResponse {
  accounts: SavedAccountView[]
}

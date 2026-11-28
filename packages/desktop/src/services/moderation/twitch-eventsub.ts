import {
  TWITCH_CHAT_MESSAGE_READ_SCOPES,
  TWITCH_MANAGE_BANNED_USERS_SCOPE,
  TWITCH_READ_BANNED_USERS_SCOPE,
} from './twitch-scopes'
const channelModerationScopeGroups = [
  ['moderator:read:blocked_terms', 'moderator:manage:blocked_terms'],
  ['moderator:read:chat_settings', 'moderator:manage:chat_settings'],
  ['moderator:read:unban_requests', 'moderator:manage:unban_requests'],
  [TWITCH_READ_BANNED_USERS_SCOPE, TWITCH_MANAGE_BANNED_USERS_SCOPE],
  TWITCH_CHAT_MESSAGE_READ_SCOPES,
  ['moderator:read:warnings', 'moderator:manage:warnings'],
  ['moderator:read:moderators'],
  ['moderator:read:vips'],
]

export function hasChannelModerationScopes(scopes: readonly string[]): boolean {
  return channelModerationScopeGroups.every((group) =>
    group.some((scope) => scopes.includes(scope)),
  )
}

export const TWITCH_MANAGE_CHAT_MESSAGES_SCOPE = 'moderator:manage:chat_messages'
export const TWITCH_MANAGE_BANNED_USERS_SCOPE = 'moderator:manage:banned_users'
export const TWITCH_READ_CHAT_MESSAGES_SCOPE = 'moderator:read:chat_messages'
export const TWITCH_READ_BANNED_USERS_SCOPE = 'moderator:read:banned_users'

export const TWITCH_CHAT_MESSAGE_READ_SCOPES: readonly string[] = [
  TWITCH_READ_CHAT_MESSAGES_SCOPE,
  TWITCH_MANAGE_CHAT_MESSAGES_SCOPE,
]

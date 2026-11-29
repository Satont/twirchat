export const TWITCH_LOGIN_PATTERN = /^[a-z0-9_]{1,25}$/

export const TWITCH_USER_ID_PATTERN = /^\d+$/

type TwitchUserId = string & { readonly __brand: 'TwitchUserId' }

export function isTwitchUserId(id: string | undefined | null): id is TwitchUserId {
  return typeof id === 'string' && TWITCH_USER_ID_PATTERN.test(id)
}

export function normalizeTwitchChannel(channel: string): string {
  return channel.trim().replace(/^#/u, '').toLowerCase()
}

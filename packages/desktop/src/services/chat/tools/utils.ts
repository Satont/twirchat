import { ChatToolsError, type RoomState } from '@twirchat/shared/channel-tools'

import type { ChatToolsInput, HelixRoomSettings } from './types'

export function requireScope(input: ChatToolsInput, scopes: readonly string[]): void {
  if (scopes.length && !scopes.some((scope) => input.scopes.includes(scope))) {
    throw new ChatToolsError(`Reconnect Twitch to grant ${scopes.join(' or ')}.`, 403)
  }
}

export function requireArguments(
  args: string[],
  minimum: 2,
  maximum: number,
  usage: string,
): asserts args is [string, string, ...string[]]
export function requireArguments(
  args: string[],
  minimum: 1,
  maximum: number,
  usage: string,
): asserts args is [string, ...string[]]
export function requireArguments(
  args: string[],
  minimum: number,
  maximum: number,
  usage: string,
): void
export function requireArguments(
  args: string[],
  minimum: number,
  maximum: number,
  usage: string,
): void {
  if (args.length < minimum || args.length > maximum) throw new ChatToolsError(`Usage: ${usage}`)
}

export function boundedText(text: string, maximum: number, label: string): string {
  if (!text || Array.from(text).length > maximum)
    throw new ChatToolsError(`${label} must contain 1–${maximum} characters.`)
  return text
}

export function assertInput(input: ChatToolsInput): void {
  if (!input.accessToken || !input.platformUserId || !input.channelSlug)
    throw new ChatToolsError('An authenticated account and channel are required.', 401)
  if (!Array.isArray(input.scopes) || !input.scopes.every((scope) => typeof scope === 'string'))
    throw new ChatToolsError('Account scopes are required.')
}

export function normalizeHelixRoomState(channelId: string, state: HelixRoomSettings): RoomState {
  return {
    platform: 'twitch',
    channelId: channelId.replace(/^#/, '').toLowerCase(),
    slowSeconds: state.slow_mode ? (state.slow_mode_wait_time ?? 30) : 0,
    followersOnlyMinutes: state.follower_mode ? (state.follower_mode_duration ?? 0) : null,
    subscribersOnly: state.subscriber_mode,
    emoteOnly: state.emote_mode,
    uniqueChat: state.unique_chat_mode,
  }
}

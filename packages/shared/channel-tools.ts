import type { Platform } from './types'

export interface RoomState {
  platform: Platform
  channelId: string
  slowSeconds?: number
  /** null disables followers-only mode; zero permits all followers. */
  followersOnlyMinutes?: number | null
  subscribersOnly?: boolean
  emoteOnly?: boolean
  uniqueChat?: boolean
}

export interface ChatClear {
  platform: Platform
  channelId: string
}

function defineCommandNames<const Names extends readonly string[]>(names: Names): Names {
  return names
}

export const PLATFORM_COMMAND_NAMES = defineCommandNames([
  'ban',
  'timeout',
  'unban',
  'untimeout',
  'delete',
  'clear',
  'slow',
  'slowoff',
  'followers',
  'followersoff',
  'subscribers',
  'subscribersoff',
  'emoteonly',
  'emoteonlyoff',
  'uniquechat',
  'uniquechatoff',
  'announce',
  'announceblue',
  'announcegreen',
  'announceorange',
  'announcepurple',
  'color',
  'commercial',
  'raid',
  'unraid',
  'shoutout',
  'mod',
  'unmod',
  'vip',
  'unvip',
  'mods',
  'vips',
  'block',
  'unblock',
  'w',
  'whisper',
  'warn',
  'shield',
  'shieldoff',
  'blockedterms',
  'blockterm',
  'unblockterm',
  'automodallow',
  'automoddeny',
  'restrict',
  'monitor',
  'unrestrict',
  'unmonitor',
  'clip',
  'marker',
  'title',
  'category',
  'uptime',
  'usercolor',
])

export type PlatformCommandName = (typeof PLATFORM_COMMAND_NAMES)[number]

export function isPlatformCommandName(name: string): name is PlatformCommandName {
  return PLATFORM_COMMAND_NAMES.some((command) => command === name)
}

export function parseSlashCommand(text: string): { name: string; argument: string } | null {
  const match = text.trim().match(/^\/([a-z]+)(?:\s+([\s\S]*))?$/i)
  const name = match?.[1]?.toLowerCase()
  return name ? { name, argument: match?.[2]?.trim() ?? '' } : null
}

export function splitCommandArguments(argument: string): string[] {
  return argument ? argument.split(/\s+/) : []
}

export interface PlatformCommandResult {
  message?: string
}

export class ChatToolsError extends Error {
  constructor(
    message: string,
    readonly status = 400,
  ) {
    super(message)
  }
}

export function parseCommandInteger(
  value: string,
  label: string,
  maximum: number,
  minimum = 1,
): number {
  if (!/^\d+$/.test(value)) throw new ChatToolsError(`${label} must be an integer.`)
  const number = Number(value)
  if (!Number.isSafeInteger(number) || number < minimum || number > maximum) {
    throw new ChatToolsError(`${label} must be between ${minimum} and ${maximum}.`)
  }
  return number
}

export function parseCommandDuration(
  value: string,
  label: string,
  maximum: number,
  minimum = 1,
): number {
  if (/^\d+$/.test(value)) return parseCommandInteger(value, label, maximum, minimum)
  if (!/^(?:\d+[smhdw])+$/i.test(value))
    throw new ChatToolsError(`Invalid ${label}. Use seconds or 10m / 1h.`)
  let seconds = 0
  const units: Record<string, number> = { s: 1, m: 60, h: 3600, d: 86400, w: 604800 }
  for (const part of value.matchAll(/(\d+)([smhdw])/gi))
    seconds += Number(part[1]) * (units[(part[2] ?? '').toLowerCase()] ?? 0)
  return parseCommandInteger(String(seconds), label, maximum, minimum)
}

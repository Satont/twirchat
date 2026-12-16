import {
  createModerationButton,
  formatModerationDuration,
  MAX_MODERATION_BUTTON_LABEL_LENGTH,
  MAX_MODERATION_BUTTON_REASON_LENGTH,
  MAX_MODERATION_BUTTONS,
  type ModerationButtonConfig,
} from '@twirchat/shared/moderation-buttons'
import { TWITCH_TIMEOUT } from '@twirchat/shared/moderation-timeout'
import { DEFAULT_MODERATION_SETTINGS, type ModerationSettings } from '@twirchat/shared/user-profile'

import type { ImportedCommandItem, ImportedModerationData } from './types'

const DURATION_UNIT_SECONDS: Record<string, number> = {
  s: 1,
  m: 60,
  h: 3600,
  d: 86_400,
  w: 604_800,
}

const USER_PLACEHOLDERS = new Set([
  '{user}',
  '{user.name}',
  '{user.login}',
  '{user.id}',
  '{author.name}',
])
const MESSAGE_PLACEHOLDERS = new Set(['{msg-id}', '{msg.id}', '{message.id}'])

/**
 * Parses Chatterino duration syntax (`600`, `10m`, `1h`, `2d`, `1w`, `1h30m`, etc.) into seconds.
 * Clamps or rejects values outside Twitch's valid timeout bounds (`1s`–`2w`).
 */
export function parseChatterinoDurationSeconds(raw: string): number | null {
  const trimmed = raw.trim().toLowerCase()
  if (!trimmed) return null
  if (/^\d+$/u.test(trimmed)) {
    const value = Number.parseInt(trimmed, 10)
    return isValidTimeoutSeconds(value) ? value : null
  }
  const compound = /^(\d+[smhdw])+$/u
  if (!compound.test(trimmed)) return null
  let total = 0
  for (const match of trimmed.matchAll(/(\d+)([smhdw])/gu)) {
    const amount = Number.parseInt(match[1] ?? '', 10)
    const unit = DURATION_UNIT_SECONDS[match[2] ?? '']
    if (!Number.isFinite(amount) || !unit) return null
    total += amount * unit
  }
  return isValidTimeoutSeconds(total) ? total : null
}

function isValidTimeoutSeconds(seconds: number): boolean {
  return (
    Number.isSafeInteger(seconds) &&
    seconds >= TWITCH_TIMEOUT.minSeconds &&
    seconds <= TWITCH_TIMEOUT.maxSeconds
  )
}

function sanitizeReason(parts: string[]): string | undefined {
  const text = parts.join(' ').trim()
  if (!text) return undefined
  return text.slice(0, MAX_MODERATION_BUTTON_REASON_LENGTH)
}

function clampLabel(label: string): string {
  return label.trim().slice(0, MAX_MODERATION_BUTTON_LABEL_LENGTH)
}

function nextUniqueId(base: string, used: Set<string>): string {
  if (!used.has(base)) {
    used.add(base)
    return base
  }
  let suffix = 2
  while (used.has(`${base}-${suffix}`)) suffix++
  const id = `${base}-${suffix}`
  used.add(id)
  return id
}

function makeCustomCommandName(action: string, index: number, used: Set<string>): string {
  const firstToken = action.trim().split(/\s+/u)[0] ?? ''
  const cleaned = firstToken
    .replace(/^[/.!]+/u, '')
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/gu, '-')
    .replace(/^-+|-+$/gu, '')
  const base = cleaned && /^[a-z]/u.test(cleaned) ? `mod-${cleaned}` : `mod-action-${index + 1}`
  const trimmed = base.slice(0, 58)
  if (!used.has(trimmed)) {
    used.add(trimmed)
    return trimmed
  }
  let suffix = 2
  while (used.has(`${trimmed}-${suffix}`)) suffix++
  const unique = `${trimmed}-${suffix}`
  used.add(unique)
  return unique
}

export interface ModerationParseOutput {
  data?: ImportedModerationData
  warnings: string[]
  details: string[]
  itemCount: number
}

/**
 * Parses Chatterino/Leafyrino/Moltorino inline moderation actions (`/moderation/actions`)
 * and user-card timeout buttons (`/timeouts/timeoutButtons`, `/timeouts/timeoutButtonReasons`,
 * `/timeouts/banReason`).
 */
export function parseChatterinoModeration(input: {
  actions: unknown
  timeoutButtons: unknown
  timeoutButtonReasons: unknown
  banReason: unknown
}): ModerationParseOutput {
  const warnings: string[] = []
  const details: string[] = []
  const buttons: ModerationButtonConfig[] = []
  const customCommandButtons: ImportedCommandItem[] = []
  const usedButtonIds = new Set<string>()
  const usedCommandNames = new Set<string>()
  let truncatedButtons = 0

  if (Array.isArray(input.actions)) {
    for (let index = 0; index < input.actions.length; index++) {
      const entry: unknown = input.actions[index]
      if (!entry || typeof entry !== 'object' || Array.isArray(entry)) continue
      const patternValue = Reflect.get(entry, 'pattern')
      if (typeof patternValue !== 'string') continue
      const pattern = patternValue.trim()
      if (!pattern) continue

      const parsed = parseModerationActionPattern(pattern, usedButtonIds)
      if (parsed.kind === 'button') {
        if (buttons.length >= MAX_MODERATION_BUTTONS) {
          truncatedButtons++
          continue
        }
        buttons.push(parsed.button)
      } else {
        const commandName = makeCustomCommandName(pattern, index, usedCommandNames)
        customCommandButtons.push({
          id: `chatterino-mod-${commandName}`,
          name: commandName,
          template: pattern,
          showInMessageMenu: true,
        })
      }
    }
  }

  if (truncatedButtons > 0) {
    warnings.push(
      `Skipped ${truncatedButtons} inline moderation button(s) beyond TwirChat's limit of ${MAX_MODERATION_BUTTONS}.`,
    )
  }
  if (customCommandButtons.length > 0) {
    warnings.push(
      `Converted ${customCommandButtons.length} custom moderation action(s) (e.g. ${customCommandButtons
        .slice(0, 2)
        .map((item) => item.template.split(/\s+/u)[0] ?? item.name)
        .join(', ')}) into message menu custom commands.`,
    )
  }

  const userCardSettings = parseUserCardTimeoutSettings({
    timeoutButtons: input.timeoutButtons,
    timeoutButtonReasons: input.timeoutButtonReasons,
    banReason: input.banReason,
    warnings,
  })

  if (buttons.length > 0) {
    details.push(`${buttons.length} inline button(s)`)
  }
  if (userCardSettings?.timeouts) {
    details.push(`${userCardSettings.timeouts.length} user card timeout preset(s)`)
  }
  if (userCardSettings?.reasons && userCardSettings.reasons.length > 0) {
    details.push(`${userCardSettings.reasons.length} quick reason(s)`)
  }
  if (userCardSettings?.defaultReason) {
    details.push('default ban reason')
  }

  const itemCount =
    buttons.length +
    (userCardSettings?.timeouts ? userCardSettings.timeouts.length : 0) +
    (userCardSettings?.reasons?.length ?? 0) +
    (userCardSettings?.defaultReason ? 1 : 0)

  if (itemCount === 0 && customCommandButtons.length === 0) {
    return { warnings, details, itemCount: 0 }
  }

  return {
    data: {
      ...(buttons.length > 0 ? { inlineButtons: buttons, showInlineButtons: true } : {}),
      ...(userCardSettings ? { userCardSettings } : {}),
      customCommandButtons,
    },
    warnings,
    details,
    itemCount: itemCount + customCommandButtons.length,
  }
}

type ParsedAction = { kind: 'button'; button: ModerationButtonConfig } | { kind: 'custom' }

function parseModerationActionPattern(pattern: string, usedIds: Set<string>): ParsedAction {
  const tokens = pattern.split(/\s+/u).filter(Boolean)
  const rawCommand = tokens[0] ?? ''
  if (!rawCommand.startsWith('/') && !rawCommand.startsWith('.')) {
    return { kind: 'custom' }
  }
  const command = rawCommand.slice(1).toLowerCase()
  const args = tokens.slice(1)

  if (command === 'ban') {
    const rest = args[0] && USER_PLACEHOLDERS.has(args[0].toLowerCase()) ? args.slice(1) : args
    const reason = sanitizeReason(rest)
    return {
      kind: 'button',
      button: createModerationButton('ban', {
        id: nextUniqueId('chatterino-ban', usedIds),
        enabled: true,
        ...(reason ? { reason } : {}),
      }),
    }
  }

  if (command === 'unban' || command === 'untimeout') {
    return {
      kind: 'button',
      button: createModerationButton('unban', {
        id: nextUniqueId('chatterino-unban', usedIds),
        enabled: true,
      }),
    }
  }

  if (command === 'delete') {
    const target = args[0]?.toLowerCase()
    if (args.length === 0 || (target && MESSAGE_PLACEHOLDERS.has(target))) {
      return {
        kind: 'button',
        button: createModerationButton('delete_message', {
          id: nextUniqueId('chatterino-delete', usedIds),
          enabled: true,
        }),
      }
    }
    return { kind: 'custom' }
  }

  if (command === 'warn') {
    const rest = args[0] && USER_PLACEHOLDERS.has(args[0].toLowerCase()) ? args.slice(1) : args
    const reason = sanitizeReason(rest)
    return {
      kind: 'button',
      button: createModerationButton('warn', {
        id: nextUniqueId('chatterino-warn', usedIds),
        enabled: true,
        ...(reason ? { reason } : {}),
      }),
    }
  }

  if (command === 'timeout') {
    const rest = args[0] && USER_PLACEHOLDERS.has(args[0].toLowerCase()) ? args.slice(1) : args
    const durationToken = rest[0]
    const parsedDuration = durationToken ? parseChatterinoDurationSeconds(durationToken) : 600
    const durationSeconds = parsedDuration ?? 600
    const reasonTokens = parsedDuration !== null && durationToken ? rest.slice(1) : rest
    const reason = sanitizeReason(reasonTokens)
    const label = clampLabel(formatModerationDuration(durationSeconds))
    return {
      kind: 'button',
      button: createModerationButton('timeout', {
        id: nextUniqueId(`chatterino-timeout-${label}`, usedIds),
        enabled: true,
        durationSeconds,
        label,
        ...(reason ? { reason } : {}),
      }),
    }
  }

  return { kind: 'custom' }
}

function parseUserCardTimeoutSettings(input: {
  timeoutButtons: unknown
  timeoutButtonReasons: unknown
  banReason: unknown
  warnings: string[]
}): Partial<ModerationSettings> | undefined {
  const result: Partial<ModerationSettings> = {}

  if (Array.isArray(input.timeoutButtons) && input.timeoutButtons.length > 0) {
    const parsed: { label: string; seconds: number }[] = []
    for (const item of input.timeoutButtons) {
      if (!Array.isArray(item) || item.length !== 2) continue
      const unitRaw = item[0]
      const countRaw = item[1]
      if (typeof unitRaw !== 'string' || typeof countRaw !== 'number') continue
      const unitKey = unitRaw.trim().toLowerCase()
      const multiplier = DURATION_UNIT_SECONDS[unitKey]
      const count = Math.trunc(countRaw)
      if (!multiplier || !Number.isFinite(count) || count <= 0) continue
      const seconds = count * multiplier
      if (!isValidTimeoutSeconds(seconds)) continue
      parsed.push({
        label: `${count}${unitKey}`.slice(0, 24),
        seconds,
      })
    }
    if (parsed.length > 0) {
      const padded = parsed.slice(0, 8)
      while (padded.length < 8) {
        const fallback = DEFAULT_MODERATION_SETTINGS.timeouts[padded.length]
        if (!fallback) break
        padded.push({ ...fallback })
      }
      result.timeouts = padded
    }
  }

  if (Array.isArray(input.timeoutButtonReasons)) {
    const uniqueReasons: string[] = []
    const seen = new Set<string>()
    for (const reason of input.timeoutButtonReasons) {
      if (typeof reason !== 'string') continue
      const trimmed = reason.trim().slice(0, MAX_MODERATION_BUTTON_REASON_LENGTH)
      if (!trimmed || seen.has(trimmed.toLowerCase())) continue
      seen.add(trimmed.toLowerCase())
      uniqueReasons.push(trimmed)
      if (uniqueReasons.length >= 30) break
    }
    if (uniqueReasons.length > 0) {
      result.reasons = uniqueReasons
    }
  }

  if (typeof input.banReason === 'string' && input.banReason.trim()) {
    result.defaultReason = input.banReason.trim().slice(0, MAX_MODERATION_BUTTON_REASON_LENGTH)
  }

  return Object.keys(result).length > 0 ? result : undefined
}

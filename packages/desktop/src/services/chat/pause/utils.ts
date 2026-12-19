import { z } from 'zod'

import { PAUSE_MODIFIER_KEYS } from './consts'
import type { ChatPausePreferences, PauseModifierKey } from './types'

export function normalizePauseModifier(value: string): string {
  const normalized = value.trim().toLowerCase()
  if (normalized === 'none') return 'none'
  const keys = normalized.split('+').map((key) => key.trim())
  if (
    !keys.length ||
    new Set(keys).size !== keys.length ||
    keys.some((key) => !PAUSE_MODIFIER_KEYS.some((candidate) => candidate === key))
  )
    throw new Error('Choose none or a combination of Ctrl, Alt, Shift and Cmd.')
  return PAUSE_MODIFIER_KEYS.filter((key) => keys.includes(key)).join('+')
}

export function validateChatPausePreferences(value: unknown): ChatPausePreferences {
  if (!value || typeof value !== 'object') throw new Error('Invalid chat pause settings.')
  const input = z
    .object({ hoverSeconds: z.number(), modifier: z.string(), doubleClickLinks: z.boolean() })
    .parse(value)
  if (
    typeof input.hoverSeconds !== 'number' ||
    !Number.isFinite(input.hoverSeconds) ||
    (input.hoverSeconds !== -1 && (input.hoverSeconds < 0 || input.hoverSeconds > 300))
  )
    throw new Error('Hover pause must be -1, or between 0 and 300 seconds.')
  if (typeof input.modifier !== 'string' || typeof input.doubleClickLinks !== 'boolean')
    throw new Error('Invalid chat pause settings.')
  return {
    hoverSeconds: input.hoverSeconds,
    modifier: normalizePauseModifier(input.modifier),
    doubleClickLinks: input.doubleClickLinks,
  }
}

export function matchesPauseModifier(
  setting: string,
  held: Partial<Record<PauseModifierKey, boolean>> = {},
): boolean {
  let normalized: string
  try {
    normalized = normalizePauseModifier(setting)
  } catch {
    return false
  }
  if (normalized === 'none') return false
  const expected = normalized.split('+')
  return PAUSE_MODIFIER_KEYS.every((key) => !!held[key] === expected.includes(key))
}

export function hoverPauseDurationMs(seconds: number): number | null {
  return seconds === -1 ? null : seconds * 1000
}

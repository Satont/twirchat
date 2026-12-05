import { KICK_TIMEOUT, TWITCH_TIMEOUT } from './moderation-timeout'

export const MAX_MODERATION_BUTTONS = 16
export const MAX_MODERATION_BUTTON_LABEL_LENGTH = 16
export const MAX_MODERATION_BUTTON_REASON_LENGTH = 500
export const DEFAULT_WARN_REASON = 'Please follow channel rules'

export type ModerationButtonAction = 'ban' | 'timeout' | 'warn' | 'delete_message' | 'unban'

export const MODERATION_BUTTON_ACTIONS: readonly [
  ModerationButtonAction,
  ...ModerationButtonAction[],
] = ['ban', 'timeout', 'warn', 'delete_message', 'unban']

interface ModerationButtonBase {
  id: string
  enabled: boolean
  /** Optional short inline text shown on the button (e.g. "5m", "10m"). Omit to show only the icon. */
  label?: string
}

export type ModerationButtonConfig =
  | {
      id: string
      enabled: boolean
      label?: string
      action: 'ban'
      reason?: string
    }
  | {
      id: string
      enabled: boolean
      label?: string
      action: 'timeout'
      durationSeconds: number
      reason?: string
    }
  | {
      id: string
      enabled: boolean
      label?: string
      action: 'warn'
      reason: string
    }
  | {
      id: string
      enabled: boolean
      label?: string
      action: 'delete_message'
    }
  | {
      id: string
      enabled: boolean
      label?: string
      action: 'unban'
    }

export interface ModerationTimeoutPreset {
  readonly label: string
  readonly seconds: number
}

export const MODERATION_TIMEOUT_PRESETS: readonly ModerationTimeoutPreset[] = [
  { label: '30s', seconds: 30 },
  { label: '1m', seconds: 60 },
  { label: '5m', seconds: 300 },
  { label: '10m', seconds: 600 },
  { label: '30m', seconds: 1800 },
  { label: '1h', seconds: 3600 },
  { label: '1d', seconds: 86_400 },
]

export const DEFAULT_MODERATION_BUTTONS: readonly ModerationButtonConfig[] = [
  {
    id: 'ban',
    action: 'ban',
    enabled: true,
  },
  {
    id: 'timeout-5m',
    action: 'timeout',
    durationSeconds: 300,
    label: '5m',
    enabled: true,
  },
  {
    id: 'timeout-10m',
    action: 'timeout',
    durationSeconds: 600,
    label: '10m',
    enabled: true,
  },
  {
    id: 'warn',
    action: 'warn',
    reason: DEFAULT_WARN_REASON,
    enabled: true,
  },
  {
    id: 'delete',
    action: 'delete_message',
    enabled: true,
  },
]

export function cloneModerationButtons(
  buttons: readonly ModerationButtonConfig[],
): ModerationButtonConfig[] {
  return buttons.map((button) => {
    const label = button.label?.trim()
    const base: ModerationButtonBase = {
      id: button.id.trim(),
      enabled: button.enabled,
      ...(label ? { label } : {}),
    }
    switch (button.action) {
      case 'ban': {
        const reason = button.reason?.trim()
        return { ...base, action: 'ban', ...(reason ? { reason } : {}) }
      }
      case 'timeout': {
        const reason = button.reason?.trim()
        return {
          ...base,
          action: 'timeout',
          durationSeconds: button.durationSeconds,
          ...(reason ? { reason } : {}),
        }
      }
      case 'warn':
        return { ...base, action: 'warn', reason: button.reason.trim() }
      case 'delete_message':
        return { ...base, action: 'delete_message' }
      case 'unban':
        return { ...base, action: 'unban' }
      default: {
        const exhaustive: never = button
        return exhaustive
      }
    }
  })
}

export function formatModerationDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '0s'
  const whole = Math.floor(seconds)
  if (whole % 604_800 === 0) return `${whole / 604_800}w`
  if (whole % 86_400 === 0) return `${whole / 86_400}d`
  if (whole % 3600 === 0) return `${whole / 3600}h`
  if (whole % 60 === 0) return `${whole / 60}m`
  if (whole < 60) return `${whole}s`
  const minutes = Math.floor(whole / 60)
  const remainder = whole % 60
  return `${minutes}m ${remainder}s`
}

export function isModerationButtonSupportedOnPlatform(
  button: ModerationButtonConfig,
  platform: 'twitch' | 'kick',
): boolean {
  switch (button.action) {
    case 'warn':
      return platform === 'twitch'
    case 'timeout': {
      const range = platform === 'kick' ? KICK_TIMEOUT : TWITCH_TIMEOUT
      return (
        button.durationSeconds >= range.minSeconds && button.durationSeconds <= range.maxSeconds
      )
    }
    case 'ban':
    case 'delete_message':
    case 'unban':
      return true
    default: {
      const exhaustive: never = button
      return exhaustive
    }
  }
}

export function createModerationButton(
  action: ModerationButtonAction,
  options: {
    id: string
    enabled?: boolean
    label?: string
    durationSeconds?: number
    reason?: string
  },
): ModerationButtonConfig {
  const base: ModerationButtonBase = {
    id: options.id,
    enabled: options.enabled ?? true,
    ...(options.label?.trim() ? { label: options.label.trim() } : {}),
  }
  switch (action) {
    case 'ban':
      return {
        ...base,
        action: 'ban',
        ...(options.reason?.trim() ? { reason: options.reason.trim() } : {}),
      }
    case 'timeout': {
      const durationSeconds = options.durationSeconds ?? 600
      return {
        ...base,
        action: 'timeout',
        durationSeconds,
        ...(options.reason?.trim() ? { reason: options.reason.trim() } : {}),
      }
    }
    case 'warn':
      return {
        ...base,
        action: 'warn',
        reason: options.reason?.trim() || DEFAULT_WARN_REASON,
      }
    case 'delete_message':
      return { ...base, action: 'delete_message' }
    case 'unban':
      return { ...base, action: 'unban' }
    default: {
      const exhaustive: never = action
      return exhaustive
    }
  }
}

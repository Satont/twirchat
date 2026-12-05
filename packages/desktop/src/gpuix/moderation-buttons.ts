import {
  formatModerationDuration,
  type ModerationButtonAction,
  type ModerationButtonConfig,
} from '@twirchat/shared/moderation-buttons'

import { t } from '../i18n'
import type { IconName } from './icons'

export type ChatModerationAction =
  | { action: 'delete_message'; label: string }
  | { action: 'timeout'; durationSeconds: number; label: string; reason?: string }
  | { action: 'ban'; label: string; reason?: string }
  | { action: 'unban'; label: string }
  | { action: 'warn'; label: string; reason: string }

export function moderationButtonIcon(action: ModerationButtonAction): IconName {
  switch (action) {
    case 'ban':
      return 'ban'
    case 'timeout':
      return 'clock'
    case 'warn':
      return 'alert'
    case 'delete_message':
      return 'trash'
    case 'unban':
      return 'check'
    default: {
      const exhaustive: never = action
      return exhaustive
    }
  }
}

export function moderationButtonAccentColor(action: ModerationButtonAction): string {
  switch (action) {
    case 'ban':
      return '#dc2626'
    case 'timeout':
      return '#ef4444'
    case 'warn':
      return '#eab308'
    case 'delete_message':
      return '#f59e0b'
    case 'unban':
      return '#22c55e'
    default: {
      const exhaustive: never = action
      return exhaustive
    }
  }
}

export function moderationButtonTooltip(button: ModerationButtonConfig): string {
  switch (button.action) {
    case 'ban': {
      const base = t('commands.moderation.ban')
      return button.reason ? `${base} — ${button.reason}` : base
    }
    case 'timeout': {
      const base = t('commands.moderation.timeout', {
        duration: formatModerationDuration(button.durationSeconds),
      })
      return button.reason ? `${base} — ${button.reason}` : base
    }
    case 'warn':
      return `${t('userCard.actions.warn')}: ${button.reason}`
    case 'delete_message':
      return t('commands.moderation.delete')
    case 'unban':
      return t('commands.moderation.unban')
    default: {
      const exhaustive: never = button
      return exhaustive
    }
  }
}

export function toChatModerationAction(button: ModerationButtonConfig): ChatModerationAction {
  switch (button.action) {
    case 'ban':
      return {
        action: 'ban',
        label: t('commands.moderation.ban'),
        ...(button.reason ? { reason: button.reason } : {}),
      }
    case 'timeout':
      return {
        action: 'timeout',
        durationSeconds: button.durationSeconds,
        label: t('commands.moderation.timeout', {
          duration: formatModerationDuration(button.durationSeconds),
        }),
        ...(button.reason ? { reason: button.reason } : {}),
      }
    case 'warn':
      return {
        action: 'warn',
        label: t('userCard.feedback.warningIssued'),
        reason: button.reason,
      }
    case 'delete_message':
      return {
        action: 'delete_message',
        label: t('commands.moderation.delete'),
      }
    case 'unban':
      return {
        action: 'unban',
        label: t('commands.moderation.unban'),
      }
    default: {
      const exhaustive: never = button
      return exhaustive
    }
  }
}

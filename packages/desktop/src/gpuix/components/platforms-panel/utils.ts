import type { Platform, PlatformStatusInfo } from '@twirchat/shared/types'

import type { MessageKey } from '../../../i18n'

export const PLATFORM_ORDER: readonly Platform[] = ['twitch', 'youtube', 'vkplay', 'kick']

export function statusLabel(
  status: PlatformStatusInfo | undefined,
  t: (key: MessageKey) => string,
): string {
  if (!status) return t('app.platforms.status.notConnected')
  switch (status.status) {
    case 'connected':
      return status.mode === 'authenticated'
        ? t('app.platforms.status.connected')
        : t('app.platforms.status.connectedAnonymous')
    case 'connecting':
      return t('app.platforms.status.connecting')
    case 'error':
      return status.error ?? t('app.platforms.status.error')
    default:
      return t('app.platforms.status.disconnected')
  }
}

export function statusDotColor(status?: PlatformStatusInfo): string {
  if (!status) return '#4b5563'
  switch (status.status) {
    case 'connected':
      return '#22c55e'
    case 'connecting':
      return '#f59e0b'
    case 'error':
      return '#ef4444'
    default:
      return '#4b5563'
  }
}

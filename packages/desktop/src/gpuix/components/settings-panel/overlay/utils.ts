import { OVERLAY_SERVER_PORT } from '@twirchat/shared/constants'

import type { EditableSettings } from '../types'

export function buildOverlayUrl(overlay: EditableSettings['overlay']): string {
  const params: [string, string][] = [
    ['animation', overlay.animation],
    ['bg', overlay.background],
    ['color', overlay.textColor],
    ['fontSize', String(overlay.fontSize)],
    ['maxMessages', String(overlay.maxMessages)],
    ['position', overlay.position],
  ]
  const query = params.map(([key, value]) => `${key}=${encodeURIComponent(value)}`).join('&')
  return `http://localhost:${OVERLAY_SERVER_PORT}/?${query}`
}

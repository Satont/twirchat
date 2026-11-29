import { DESKTOP_WEBSOCKET_PATH } from '@twirchat/shared/protocol'

export const DEFAULT_BACKEND_URL = 'http://127.0.0.1:3000'

export function backendWebSocketUrl(backendUrl: string, override?: string): string {
  if (override) return override
  const url = new URL(backendUrl)
  if (url.protocol !== 'https:' && url.protocol !== 'http:')
    throw new Error('Backend URL must use HTTP or HTTPS.')
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
  url.pathname = `${url.pathname.replace(/\/$/u, '')}${DESKTOP_WEBSOCKET_PATH}`
  url.search = ''
  url.hash = ''
  return url.toString()
}

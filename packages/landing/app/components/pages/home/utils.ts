import type { OsId } from '@/data/landing'

export function detectClientOs(): OsId | null {
  if (typeof navigator === 'undefined') return null
  return resolveOsId(navigator.userAgent.toLowerCase(), navigator.platform.toLowerCase())
}

function resolveOsId(ua: string, platform: string): OsId | null {
  if (isMac(platform, ua)) return 'macos'
  if (isWindows(platform, ua)) return 'windows'
  return isLinux(platform, ua) ? 'linux' : null
}

function isMac(platform: string, ua: string): boolean {
  return platform.includes('mac') || ua.includes('mac os') || ua.includes('macintosh')
}

function isWindows(platform: string, ua: string): boolean {
  return platform.includes('win') || ua.includes('windows')
}

function isLinux(platform: string, ua: string): boolean {
  return platform.includes('linux') || ua.includes('linux')
}

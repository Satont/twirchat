import { DOWNLOAD_URLS, RELEASES_URL } from '@/data/landing'
import type { OsId } from '@/data/landing'

export const HERO_DOWNLOAD_LABEL: Record<OsId, string> = {
  linux: 'Download for Linux (AppImage)',
  windows: 'Download for Windows (.exe)',
  macos: 'Download for macOS (.pkg)',
}

export const HERO_DOWNLOAD_HREF: Record<OsId, string> = {
  linux: DOWNLOAD_URLS.linux,
  windows: DOWNLOAD_URLS.windows,
  macos: DOWNLOAD_URLS.macosArm64,
}

export const DEFAULT_DOWNLOAD_HREF = RELEASES_URL
export const DEFAULT_DOWNLOAD_LABEL = 'Download TwirChat'

export const OS_OPTIONS: { id: OsId; label: string }[] = [
  { id: 'linux', label: 'Linux' },
  { id: 'windows', label: 'Windows' },
  { id: 'macos', label: 'macOS' },
]

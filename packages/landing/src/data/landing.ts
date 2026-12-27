export type PlatformId = 'twitch' | 'kick' | 'vkplay' | 'youtube'
export type OsId = 'linux' | 'windows' | 'macos'
export type LinuxPackageId = 'appimage' | 'arch' | 'portable'
export type AurHelperId = 'yay' | 'paru'

export interface DesignTokenItem {
  name: string
  token: string
  hex: string
  role: string
  swatchClass: string
}

export interface PlatformItem {
  id: PlatformId
  label: string
  short: string
  dotClass: string
}

export interface SpecMetric {
  value: string
  label: string
  detail: string
}

export interface MockMessage {
  id: string
  platform: PlatformId
  time: string
  author: string
  authorColor: string
  role?: 'MOD' | 'VIP' | 'SUB'
  text: string
  emote?: string
  highlighted?: boolean
}

export interface ThemePreset {
  id: string
  name: string
  subtitle: string
  isLight: boolean
  navBg: string
  border: string
  divider: string
  colors: {
    bg: string
    surface: string
    text: string
    muted: string
    accent: string
  }
}

export interface DownloadPackageOption {
  id: LinuxPackageId
  label: string
  packageName: string
  ctaLabel: string
  href: string
}

export interface DownloadTarget {
  id: OsId
  os: string
  packageName: string
  requirements: string[]
  ctaLabel: string
  href: string
  packageOptionsLabel?: string
  packageOptions?: DownloadPackageOption[]
}

export interface BotIntegrationItem {
  id: string
  name: string
  prefix: string
  description: string
  accentClass: string
}

export const RELEASES_URL = '#download'
export const TWIR_APP_URL = 'https://twir.app'
export const AUR_PACKAGE_NAME = 'twirchat-bin'
export const AUR_PACKAGE_URL = 'https://aur.archlinux.org/pkgbase/twirchat-bin'
export const ARCH_GUIDE_URL = 'https://github.com/Satont/twirchat/blob/main/docs/arch-linux.md'

export const AUR_HELPER_IDS: AurHelperId[] = ['yay', 'paru']

export const AUR_HELPER_COMMANDS: Record<AurHelperId, string> = {
  yay: `yay -S ${AUR_PACKAGE_NAME}`,
  paru: `paru -S ${AUR_PACKAGE_NAME}`,
}

export const DOWNLOAD_URLS = {
  linux:
    'https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-linux-x64.AppImage',
  linuxArch:
    'https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-linux-x64.pkg.tar.zst',
  linuxPortable:
    'https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-linux-x64-Portable.tar.gz',
  windows:
    'https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-win-x64-Setup.exe',
  macosArm64:
    'https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-osx-arm64-Setup.pkg',
}

export const BOT_INTEGRATIONS: BotIntegrationItem[] = [
  {
    id: 'twir',
    name: 'Twir',
    prefix: '!cmd',
    description: 'Channel commands, timers & live reload',
    accentClass: 'bg-brand',
  },
  {
    id: 'jeetbot',
    name: 'JeetBot',
    prefix: '!cmd',
    description: 'Channel command suggestions & reload',
    accentClass: 'bg-brand-blue',
  },
  {
    id: 'fossabot',
    name: 'Fossabot',
    prefix: '!cmd',
    description: 'Custom commands & aliases autocomplete',
    accentClass: 'bg-twitch',
  },
  {
    id: 'nightbot',
    name: 'Nightbot',
    prefix: '!cmd',
    description: 'Instant channel command completions',
    accentClass: 'bg-[#38bdf8]',
  },
  {
    id: 'potat',
    name: 'PotatBotat',
    prefix: '#cmd',
    description: 'Utility & chat commands right in composer',
    accentClass: 'bg-warning',
  },
  {
    id: 'supibot',
    name: 'Supibot',
    prefix: '$cmd',
    description: 'Built-in command suggestions per channel',
    accentClass: 'bg-success',
  },
]

export const DESIGN_TOKENS: DesignTokenItem[] = [
  {
    name: 'Canvas',
    token: '--color-canvas',
    hex: '#09090B',
    role: 'Primary page backdrop',
    swatchClass: 'bg-canvas',
  },
  {
    name: 'Surface',
    token: '--color-surface',
    hex: '#111116',
    role: 'Cards, panes, modals',
    swatchClass: 'bg-surface',
  },
  {
    name: 'Surface Elevated',
    token: '--color-surface-elevated',
    hex: '#181820',
    role: 'Pills, secondary buttons, inputs',
    swatchClass: 'bg-surface-elevated',
  },
  {
    name: 'Twir Brand',
    token: '--color-brand',
    hex: '#5D58F5',
    role: 'Primary CTA, focus rings, active state',
    swatchClass: 'bg-brand',
  },
  {
    name: 'Brand Soft',
    token: '--color-brand-soft',
    hex: '#B0ADFF',
    role: 'Eyebrows, badges, subtle links',
    swatchClass: 'bg-brand-soft',
  },
  {
    name: 'Logo Blue',
    token: '--color-brand-blue',
    hex: '#1F84FC',
    role: 'Twir mark gradient start',
    swatchClass: 'bg-brand-blue',
  },
  {
    name: 'Ink Secondary',
    token: '--color-ink-secondary',
    hex: '#E3E6ED',
    role: 'Chat text, high-contrast labels',
    swatchClass: 'bg-ink-secondary',
  },
  {
    name: 'Ink Muted',
    token: '--color-ink-muted',
    hex: '#ADB0B8',
    role: 'Body copy, descriptions',
    swatchClass: 'bg-ink-muted',
  },
  {
    name: 'Success',
    token: '--color-success',
    hex: '#00D66B',
    role: 'Live status, OBS connected',
    swatchClass: 'bg-success',
  },
  {
    name: 'Warning',
    token: '--color-warning',
    hex: '#FFB000',
    role: 'DonationAlerts & DonatePay',
    swatchClass: 'bg-warning',
  },
  {
    name: 'Danger',
    token: '--color-danger',
    hex: '#FF2357',
    role: 'AutoMod holds, timeouts, bans',
    swatchClass: 'bg-danger',
  },
]

export const PLATFORMS: PlatformItem[] = [
  { id: 'twitch', label: 'Twitch', short: 'TW', dotClass: 'bg-twitch' },
  { id: 'kick', label: 'Kick', short: 'KK', dotClass: 'bg-kick' },
  { id: 'vkplay', label: 'VK Video Live', short: 'VK', dotClass: 'bg-vkplay' },
  { id: 'youtube', label: 'YouTube', short: 'YT', dotClass: 'bg-youtube' },
]

export const SPEC_METRICS: SpecMetric[] = [
  {
    value: '5,000 msg/s',
    label: 'Sustained chat throughput',
    detail: 'Tested across 50 channels & 4 split panes',
  },
  {
    value: 'Native UI',
    label: 'GPU-accelerated desktop app',
    detail: 'Fast, lightweight native client — no browser bloat',
  },
  {
    value: '4 platforms',
    label: 'Unified & split feeds',
    detail: 'Twitch, Kick, VK Video Live, and YouTube',
  },
  {
    value: '7TV · BTTV · FFZ',
    label: 'Full emote ecosystem',
    detail: 'Native emote picker, favorites & 7TV name paints',
  },
]

export const INITIAL_DEMO_MESSAGES: MockMessage[] = [
  {
    id: 'm-1',
    platform: 'twitch',
    time: '19:42',
    author: 'pixelharbor',
    authorColor: '#B0ADFF',
    role: 'MOD',
    text: 'All 4 stream chats synced in one native window — zero dropped frames.',
    emote: 'PagMan',
  },
  {
    id: 'm-2',
    platform: 'kick',
    time: '19:42',
    author: 'velvet_gg',
    authorColor: '#53FC18',
    role: 'VIP',
    text: 'Switching OBS scenes straight from the sidebar is actually clean',
    emote: 'KEKW',
  },
  {
    id: 'm-3',
    platform: 'youtube',
    time: '19:43',
    author: 'kaito_live',
    authorColor: '#FF738A',
    role: 'SUB',
    text: '@pixelharbor can I send from a mod account in one pane and main in another?',
    highlighted: true,
  },
  {
    id: 'm-4',
    platform: 'vkplay',
    time: '19:43',
    author: 'misha_dev',
    authorColor: '#6EB4FF',
    text: 'Yes! Click the account icon next to the composer to switch sender per pane.',
    emote: 'FeelsGoodMan',
  },
]

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: 'default-dark',
    name: 'Default Dark',
    subtitle: 'Signature TwirChat obsidian & violet',
    isLight: false,
    navBg: '#121116',
    border: '#2f2d39',
    divider: 'rgba(255, 255, 255, 0.05)',
    colors: {
      bg: '#17161C',
      surface: '#1C1B22',
      text: '#ECEBF1',
      muted: '#9896A8',
      accent: '#A78BFA',
    },
  },
  {
    id: 'dusk',
    name: 'Dusk',
    subtitle: 'Warm plum & amber glow',
    isLight: false,
    navBg: '#1E1520',
    border: '#49354B',
    divider: 'rgba(251, 233, 219, 0.07)',
    colors: {
      bg: '#271C29',
      surface: '#38283A',
      text: '#FBE9DB',
      muted: '#C0A8B5',
      accent: '#FFC576',
    },
  },
  {
    id: 'catppuccin',
    name: 'Catppuccin',
    subtitle: 'Deep indigo night & soft lavender',
    isLight: false,
    navBg: '#0B0B16',
    border: '#272740',
    divider: 'rgba(205, 214, 245, 0.06)',
    colors: {
      bg: '#0F0F1D',
      surface: '#161625',
      text: '#CDD6F5',
      muted: '#ABB3CE',
      accent: '#C9D0FE',
    },
  },
  {
    id: 'everforest',
    name: 'Everforest',
    subtitle: 'Calm forest slate & sage green',
    isLight: false,
    navBg: '#12181D',
    border: '#2D373D',
    divider: 'rgba(218, 204, 175, 0.07)',
    colors: {
      bg: '#181F25',
      surface: '#1F252A',
      text: '#DACCAF',
      muted: '#8D988A',
      accent: '#BCE575',
    },
  },
  {
    id: 'gruvbox',
    name: 'Gruvbox',
    subtitle: 'Warm charcoal & mint-cream contrast',
    isLight: false,
    navBg: '#121211',
    border: '#32302F',
    divider: 'rgba(236, 219, 176, 0.07)',
    colors: {
      bg: '#181818',
      surface: '#201F1E',
      text: '#ECDBB0',
      muted: '#C7B892',
      accent: '#A7E3CD',
    },
  },
  {
    id: 'daybreak',
    name: 'Daybreak',
    subtitle: 'Crisp light paper & ocean teal',
    isLight: true,
    navBg: '#E4EDF2',
    border: '#CFDCE4',
    divider: 'rgba(24, 43, 56, 0.07)',
    colors: {
      bg: '#EEF4F7',
      surface: '#FBFDFF',
      text: '#182B38',
      muted: '#516675',
      accent: '#1D677D',
    },
  },
]

export const DOWNLOAD_TARGETS: DownloadTarget[] = [
  {
    id: 'linux',
    os: 'Linux',
    packageName: 'AppImage · x64',
    requirements: [
      'glibc 2.35 or newer',
      'CPU-rendered (no GPU required)',
      'AppImage, Arch (AUR / .pkg.tar.zst) & .tar.gz',
    ],
    ctaLabel: 'Download AppImage',
    href: DOWNLOAD_URLS.linux,
    packageOptionsLabel: 'Linux package format',
    packageOptions: [
      {
        id: 'appimage',
        label: 'AppImage',
        packageName: 'AppImage · x64',
        ctaLabel: 'Download AppImage',
        href: DOWNLOAD_URLS.linux,
      },
      {
        id: 'arch',
        label: 'Arch',
        packageName: 'Arch (.pkg.tar.zst) · x86_64',
        ctaLabel: 'Download .pkg.tar.zst',
        href: DOWNLOAD_URLS.linuxArch,
      },
      {
        id: 'portable',
        label: '.tar.gz',
        packageName: 'Portable (.tar.gz) · x64',
        ctaLabel: 'Download .tar.gz',
        href: DOWNLOAD_URLS.linuxPortable,
      },
    ],
  },
  {
    id: 'windows',
    os: 'Windows',
    packageName: 'Setup .exe · x64',
    requirements: ['Windows 10 / 11 (64-bit)', 'Built-in auto-updates', 'Signed installer'],
    ctaLabel: 'Download Setup .exe',
    href: DOWNLOAD_URLS.windows,
  },
  {
    id: 'macos',
    os: 'macOS',
    packageName: 'Apple Silicon (arm64)',
    requirements: ['macOS 13 Ventura or newer', 'Apple Silicon (arm64)', 'Built-in auto-updates'],
    ctaLabel: 'Download .pkg (Apple Silicon)',
    href: DOWNLOAD_URLS.macosArm64,
  },
]

export type ChatDensityMode = 'standard' | 'compact'

export type DensityPlatform = 'twitch' | 'kick' | 'youtube' | 'vkplay'

export interface DensityMessage {
  uid: number
  platform: DensityPlatform
  time: string
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  badge?: 'MOD' | 'VIP' | 'SUB'
  text: string
  emote?: string
}

export interface DensityModeOption {
  id: ChatDensityMode
  label: string
  tagline: string
  description: string
  meta: string
}

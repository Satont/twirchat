import type { ChatRoleBadgeKind } from '@/components/app/chat-role-badge'

export type HeaderActionId =
  | 'history'
  | 'activities'
  | 'whispers'
  | 'filters'
  | 'search'
  | 'chatters'

export type DisplayToggleId = 'colorStripe' | 'avatars' | 'badges' | 'timestamp' | 'borders'

export type AppearanceLayoutMode = 'modern' | 'compact'

export type DemoTargetKey =
  | 'font-16'
  | 'font-14'
  | 'toggle-colorStripe'
  | 'toggle-avatars'
  | 'toggle-badges'
  | 'toggle-timestamp'
  | 'toggle-borders'
  | 'btn-filters'
  | 'btn-search'
  | 'layout-compact'
  | 'layout-modern'

export interface HeaderActionChip {
  id: HeaderActionId
  label: string
}

export interface DisplayToggleItem {
  id: DisplayToggleId
  label: string
}

export interface PreviewSampleMessage {
  id: string
  author: string
  authorColor: string
  stripeColor: string
  time: string
  role: ChatRoleBadgeKind
  text: string
}

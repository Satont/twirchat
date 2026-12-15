import type { Account, Platform } from '@twirchat/shared/types'

export interface SavedPlatformRowProps {
  platform: Platform
  activeAccount?: Account
  accounts: Account[]
  busy: boolean
  onUseAnonymously: () => void
  onActivate: (accountId: string) => void
  onForget: (accountId: string) => void
}

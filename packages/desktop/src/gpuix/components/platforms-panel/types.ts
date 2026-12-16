import type { Account, Platform, PlatformStatusInfo } from '@twirchat/shared/types'

export interface PlatformCardProps {
  platform: Platform
  account?: Account
  savedAccounts: Account[]
  status?: PlatformStatusInfo
  authLoading: boolean
  onStartAuth: () => void
  onCopyAuthLink: () => void
  onLogout: () => void
  onActivateAccount: (accountId: string) => void
}

export type AuthLoadingState = Partial<Record<Platform, boolean>>

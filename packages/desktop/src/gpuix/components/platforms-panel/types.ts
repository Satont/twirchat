import type { Account, Platform, PlatformStatusInfo } from '@twirchat/shared/types'

export interface PlatformCardProps {
  platform: Platform
  account?: Account
  status?: PlatformStatusInfo
  authLoading: boolean
  onStartAuth: () => void
  onLogout: () => void
}

export type AuthLoadingState = Partial<Record<Platform, boolean>>

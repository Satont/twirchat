import type { TwitchReward, TwitchUnlockableEmote } from '@twirchat/shared/twitch-activities'

export interface ChannelPointsControlProps {
  accountId: string
  channelSlug: string
  isBroadcaster?: boolean
  open: boolean
  onOpen: () => void
  onClose: () => void
}

export interface EmoteSelection {
  id: string
  token: string
}

export type Redemption =
  | { kind: 'idle' }
  | { kind: 'pending' }
  | { kind: 'error'; message: string }
  | { kind: 'success'; reward: string; unlockedEmote?: EmoteSelection }

export interface RewardsPopupProps {
  channelSlug: string
  balance: number
  isBroadcaster?: boolean
  pointsName?: string
  pointsImageUrl?: string
  rewards: TwitchReward[]
  unlockableEmotes: readonly TwitchUnlockableEmote[]
  subscribersOnly?: boolean
  redemption: Redemption
  onRedeem: (reward: TwitchReward, input: string, emoteSelection?: EmoteSelection) => Promise<void>
  onClearFeedback: () => void
  onClose: () => void
  onOutside: () => void
}

export interface RewardInputProps {
  value: string
  inputTooLong: boolean
  onChange: (value: string) => void
  onClose: () => void
}

export interface RewardEmotePickerProps {
  emotes: readonly TwitchUnlockableEmote[]
  modifyMode: boolean
  search: string
  selectedEmote?: TwitchUnlockableEmote
  selectedModId: string | null
  onSearchChange: (value: string) => void
  onSelectEmote: (emoteId: string) => void
  onSelectMod: (modId: string) => void
  onClose: () => void
}

export interface RewardTileProps {
  reward: TwitchReward
  width: number
  unavailable: boolean
  pointsName?: string
  pointsImageUrl?: string
  onClick: () => void
}

export interface RewardArtProps {
  reward: TwitchReward
  size: number
  wide?: boolean
  unavailable?: boolean
}

export interface PopupIconButtonProps {
  icon: 'chevronLeft' | 'close'
  label: string
  testId: string
  onClick: () => void
}

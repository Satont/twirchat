import type { Platform } from '@twirchat/shared/types'

import type { MessageKey } from '../i18n'

export enum PlatformId {
  Twitch = 'twitch',
  Kick = 'kick',
  YouTube = 'youtube',
  VkPlay = 'vkplay',
}

export interface PlatformInfo {
  readonly label: string
  readonly placeholderKey: MessageKey
}

export const PLATFORM_INFO: Record<Platform, PlatformInfo> = {
  [PlatformId.Twitch]: {
    label: 'Twitch',
    placeholderKey: 'app.addChannel.twitchPlaceholder',
  },
  [PlatformId.Kick]: {
    label: 'Kick',
    placeholderKey: 'app.addChannel.kickPlaceholder',
  },
  [PlatformId.YouTube]: {
    label: 'YouTube',
    placeholderKey: 'app.addChannel.youtubePlaceholder',
  },
  [PlatformId.VkPlay]: {
    label: 'VK Play Live',
    placeholderKey: 'app.addChannel.vkplayPlaceholder',
  },
}

export const PLATFORM_ORDER: readonly PlatformId[] = [
  PlatformId.Twitch,
  PlatformId.Kick,
  PlatformId.YouTube,
  PlatformId.VkPlay,
]

export function platformLabel(platform: Platform): string {
  return PLATFORM_INFO[platform].label
}

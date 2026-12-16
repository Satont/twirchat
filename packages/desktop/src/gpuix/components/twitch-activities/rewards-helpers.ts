import type {
  TwitchAutomaticRewardType,
  TwitchReward,
  TwitchUnlockableEmote,
} from '@twirchat/shared/twitch-activities'

import type { MessageKey, t as translate } from '../../../i18n'

const AUTOMATIC_TITLE_KEYS: Record<TwitchAutomaticRewardType, MessageKey> = {
  SEND_HIGHLIGHTED_MESSAGE: 'composer.rewards.auto.SEND_HIGHLIGHTED_MESSAGE',
  SINGLE_MESSAGE_BYPASS_SUB_MODE: 'composer.rewards.auto.SINGLE_MESSAGE_BYPASS_SUB_MODE',
  RANDOM_SUB_EMOTE_UNLOCK: 'composer.rewards.auto.RANDOM_SUB_EMOTE_UNLOCK',
  CHOSEN_SUB_EMOTE_UNLOCK: 'composer.rewards.auto.CHOSEN_SUB_EMOTE_UNLOCK',
  CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK: 'composer.rewards.auto.CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
}

const AUTOMATIC_PROMPT_KEYS: Record<TwitchAutomaticRewardType, MessageKey> = {
  SEND_HIGHLIGHTED_MESSAGE: 'composer.rewards.autoPrompt.SEND_HIGHLIGHTED_MESSAGE',
  SINGLE_MESSAGE_BYPASS_SUB_MODE: 'composer.rewards.autoPrompt.SINGLE_MESSAGE_BYPASS_SUB_MODE',
  RANDOM_SUB_EMOTE_UNLOCK: 'composer.rewards.autoPrompt.RANDOM_SUB_EMOTE_UNLOCK',
  CHOSEN_SUB_EMOTE_UNLOCK: 'composer.rewards.autoPrompt.CHOSEN_SUB_EMOTE_UNLOCK',
  CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK: 'composer.rewards.autoPrompt.CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
}

const MODIFIER_LABEL_KEYS: Readonly<Record<string, MessageKey>> = {
  MOD_BW: 'composer.rewards.modifier.MOD_BW',
  MOD_HF: 'composer.rewards.modifier.MOD_HF',
  MOD_SG: 'composer.rewards.modifier.MOD_SG',
  MOD_SQ: 'composer.rewards.modifier.MOD_SQ',
  MOD_TK: 'composer.rewards.modifier.MOD_TK',
}

export interface RewardAvailabilityContext {
  balance: number
  subscribersOnly?: boolean
  unlockableEmotes: readonly TwitchUnlockableEmote[]
  now?: number
}

export function rewardDisplayTitle(reward: TwitchReward, t: typeof translate): string {
  return reward.automaticType ? t(AUTOMATIC_TITLE_KEYS[reward.automaticType]) : reward.title
}

export function rewardDisplayPrompt(reward: TwitchReward, t: typeof translate): string | undefined {
  if (reward.prompt?.trim()) return reward.prompt
  return reward.automaticType ? t(AUTOMATIC_PROMPT_KEYS[reward.automaticType]) : undefined
}

export function modifierLabel(modifierId: string, t: typeof translate): string {
  const key = MODIFIER_LABEL_KEYS[modifierId]
  return key ? t(key) : modifierId.replace(/^MOD_/u, '')
}

export function twitchEmoteImageUrl(emoteId: string): string {
  return `https://static-cdn.jtvnw.net/emoticons/v2/${encodeURIComponent(emoteId)}/default/dark/2.0`
}

export function isEmotePickerReward(reward: TwitchReward): boolean {
  return (
    reward.automaticType === 'CHOSEN_SUB_EMOTE_UNLOCK' ||
    reward.automaticType === 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK'
  )
}

export function isChatMessageReward(reward: TwitchReward): boolean {
  return (
    reward.automaticType === 'SEND_HIGHLIGHTED_MESSAGE' ||
    reward.automaticType === 'SINGLE_MESSAGE_BYPASS_SUB_MODE'
  )
}

export function eligibleEmotesForReward(
  reward: TwitchReward,
  unlockableEmotes: readonly TwitchUnlockableEmote[],
): TwitchUnlockableEmote[] {
  if (reward.automaticType === 'CHOSEN_SUB_EMOTE_UNLOCK')
    return unlockableEmotes.filter((emote) => emote.isUnlockable)
  if (reward.automaticType === 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK')
    return unlockableEmotes.filter((emote) => emote.isUnlockable && emote.modifications.length > 0)
  return []
}

export function isRewardVisibleToViewer(
  reward: TwitchReward,
  viewerIsSubscriber?: boolean,
): boolean {
  if (!reward.isEnabled) return false
  if (reward.isHiddenForSubs && viewerIsSubscriber === true) return false
  return true
}

export function rewardUnavailableReason(
  reward: TwitchReward,
  ctx: RewardAvailabilityContext,
  t: typeof translate,
): string | undefined {
  if (reward.isPaused) return t('composer.rewards.paused')
  if (reward.isInStock === false) return t('composer.rewards.outOfStock')
  if (reward.cooldownExpiresAt) {
    const expiresAt = Date.parse(reward.cooldownExpiresAt)
    if (Number.isFinite(expiresAt) && expiresAt > (ctx.now ?? Date.now()))
      return t('composer.rewards.cooldown')
  }
  if (reward.automaticType === 'SINGLE_MESSAGE_BYPASS_SUB_MODE' && ctx.subscribersOnly !== true)
    return t('composer.rewards.subscribersOnlyRequired')
  if (
    isEmotePickerReward(reward) &&
    eligibleEmotesForReward(reward, ctx.unlockableEmotes).length === 0
  )
    return t('composer.rewards.noEmotes')
  return ctx.balance < reward.cost ? t('composer.rewards.insufficient') : undefined
}

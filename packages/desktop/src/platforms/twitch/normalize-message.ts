import type { Badge, NormalizedChatMessage } from '@twirchat/shared/types'
import type { ChatMessage } from '@twurple/chat'

import { codePointRangeToUtf16 } from '../../views/shared/utils/display-text'
import type { TwitchBadgeResolver } from './badge-data'

export function twitchAuthorAppearance(
  tags: ReadonlyMap<string, string>,
  badgeLookup: TwitchBadgeResolver,
): Pick<NormalizedChatMessage['author'], 'badges' | 'color'> {
  const badges: Badge[] = []
  for (const badge of (tags.get('badges') ?? '').split(',')) {
    const [type, version = '1'] = badge.split('/')
    if (!type) continue
    const id = `${type}/${version}`
    badges.push(badgeLookup.get(id) ?? { id, type, text: type })
  }
  return { badges, color: tags.get('color') || undefined }
}

export function twitchMessageMetadata(
  msg: Pick<ChatMessage, 'isFirst' | 'isReturningChatter' | 'isHighlight' | 'rewardId' | 'bits'> & {
    tags: ReadonlyMap<string, string>
    userInfo: { badgeInfo: ReadonlyMap<string, string> }
  },
): NonNullable<NormalizedChatMessage['metadata']> {
  const { tags } = msg
  const months = Number(
    msg.userInfo.badgeInfo.get('subscriber') ?? msg.userInfo.badgeInfo.get('founder'),
  )
  return {
    firstMessage: msg.isFirst,
    returningChatter: msg.isReturningChatter,
    highlighted: msg.isHighlight,
    ...(msg.rewardId ? { rewardId: msg.rewardId } : {}),
    ...(msg.bits > 0 ? { bits: msg.bits } : {}),
    ...(Number.isSafeInteger(months) && months > 0 ? { subscriptionMonths: months } : {}),
    ...(tags.get('source-room-id')
      ? {
          sharedChat: {
            sourceChannelId: tags.get('source-room-id') ?? '',
            sourceMessageId: tags.get('source-id'),
          },
        }
      : {}),
  }
}

interface TwitchMessageOptions {
  avatarUrl?: string
  text?: string
  isAction?: boolean
}

interface TwitchReplyParentAuthor {
  username: string
  displayName: string
}

const TWITCH_REPLY_MENTION_PREFIX = /^@(\S+)\s+/

/**
 * Twitch IRC prepends `@<parent> ` to reply bodies for legacy clients.
 * Returns the UTF-16 prefix length to drop when the remainder is non-empty.
 */
function twitchReplyMentionPrefixLength(
  text: string,
  parentAuthor: TwitchReplyParentAuthor,
): number {
  if (!text.startsWith('@')) return 0
  const match = TWITCH_REPLY_MENTION_PREFIX.exec(text)
  if (!match) return 0
  const [prefix, mentioned] = match
  if (!prefix || !mentioned || prefix.length >= text.length) return 0
  const target = mentioned.toLowerCase()
  const username = parentAuthor.username.trim().toLowerCase()
  const displayName = parentAuthor.displayName.trim().toLowerCase()
  return (username && target === username) || (displayName && target === displayName)
    ? prefix.length
    : 0
}

export function normalizeTwitchChatMessage(
  msg: ChatMessage,
  badgeLookup: TwitchBadgeResolver,
  options: TwitchMessageOptions = {},
): NormalizedChatMessage {
  const channel = msg.target
  const rawText = options.text ?? msg.text
  const { tags } = msg

  const userId = tags.get('user-id') ?? ''
  const displayName = tags.get('display-name') ?? msg.userInfo.userName
  const msgId = tags.get('id') ?? `${Date.now()}`
  const timestamp = msg.date
  const avatarUrl = options.avatarUrl

  const replyParentMsgId = tags.get('reply-parent-msg-id')
  const replyParentMsgBody = tags.get('reply-parent-msg-body')
  const replyParentUserLogin = tags.get('reply-parent-user-login')
  const replyParentDisplayName = tags.get('reply-parent-display-name') ?? replyParentUserLogin
  const replyParentUserId = tags.get('reply-parent-user-id')

  const reply: NormalizedChatMessage['reply'] =
    replyParentMsgId && replyParentMsgBody && replyParentUserId
      ? {
          parentAuthor: {
            displayName: replyParentDisplayName ?? replyParentUserLogin ?? '',
            id: replyParentUserId,
            username: replyParentUserLogin ?? '',
          },
          parentMessageId: replyParentMsgId,
          parentMessageText: replyParentMsgBody,
          threadRootMessageId: msg.threadMessageId || undefined,
        }
      : undefined

  const strippedPrefixLength = reply
    ? twitchReplyMentionPrefixLength(rawText, reply.parentAuthor)
    : 0
  const text = strippedPrefixLength > 0 ? rawText.slice(strippedPrefixLength) : rawText

  // Parse emotes from the parsed message
  const emotes: NormalizedChatMessage['emotes'] = []
  if (msg.emoteOffsets) {
    for (const [emoteId, offsets] of msg.emoteOffsets) {
      const positions: Array<{ start: number; end: number }> = []
      let emoteName = ''
      for (const offset of offsets) {
        const [start, end] = offset.split('-').map(Number)
        const range = codePointRangeToUtf16(rawText, start ?? 0, end ?? 0)
        if (range.start < strippedPrefixLength) continue
        const shifted = {
          start: range.start - strippedPrefixLength,
          end: range.end - strippedPrefixLength,
        }
        if (!emoteName) emoteName = text.slice(shifted.start, shifted.end + 1)
        positions.push(shifted)
      }
      if (positions.length === 0) continue

      emotes.push({
        id: emoteId,
        imageUrl: `https://static-cdn.jtvnw.net/emoticons/v2/${emoteId}/default/dark/1.0`,
        name: emoteName,
        positions,
      })
    }
  }

  const normalized: NormalizedChatMessage = {
    author: {
      ...twitchAuthorAppearance(tags, badgeLookup),
      avatarUrl,
      displayName,
      id: userId,
      username: msg.userInfo.userName,
    },
    channelId: channel.replace(/^#/, '').toLowerCase(),
    emotes,
    id: msgId,
    platform: 'twitch',
    text,
    timestamp,
    type: options.isAction ? 'action' : 'message',
    metadata: twitchMessageMetadata(msg),
    ...(reply ? { reply } : {}),
  }

  return normalized
}

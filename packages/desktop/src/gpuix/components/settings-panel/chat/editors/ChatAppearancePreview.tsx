/**
 * Compact sample chat inside the appearance popover. It is deliberately local
 * and static: every visual option in the popover (font size, layout, stripe,
 * platform icon, avatars, badges, timestamp) changes these rows immediately.
 */

import type { AppSettings, MentionAvatarStyle, Platform } from '@twirchat/shared/types'
import { useMemo } from 'react'

import { type MessageKey } from '../../../../../i18n'
import { initialsOf } from '../../../../../views/shared/utils/display-text'
import { useT } from '../../../../hooks/use-translation'
import { inlineMentionAvatarSize, resolveMentionAvatarStyle } from '../../../../mention-avatar'
import { platformColor, readableOn } from '../../../../theme'
import { ChatFontContext, resolveChatFont, useTheme } from '../../../../theme-context'
import { formatMessageTime, timestampColumnWidth } from '../../../../timestamp-format'
import { formatChatAuthorName, PREVIEW_LOCALIZED_AUTHOR } from '../../../../username-display'
import { PlatformIcon } from '../../../ui/Icon'
import { ChatText } from '../../../ui/Text'

interface PreviewBadge {
  text: string
}

interface PreviewAuthor {
  displayName: string
  username?: string
  color: string
}

interface PreviewMessage {
  id: string
  platform: Platform
  author: PreviewAuthor
  badges: readonly PreviewBadge[]
  time: Date
  textKey: MessageKey
  highlighted?: boolean
}

interface PreviewToken {
  kind: 'text' | 'mention' | 'link'
  text: string
  offset: number
}

function previewTime(hour: number, minute: number, second: number, millisecond = 0): Date {
  return new Date(2026, 0, 1, hour, minute, second, millisecond)
}

const PREVIEW_MESSAGES: readonly PreviewMessage[] = [
  {
    id: 'welcome',
    platform: 'twitch',
    author: { displayName: 'nightbot', username: 'nightbot', color: '#7dd3fc' },
    badges: [{ text: 'MOD' }],
    time: previewTime(21, 41, 2),
    textKey: 'chat.preview.welcome',
  },
  {
    id: 'layout',
    platform: 'kick',
    author: { displayName: 'pixelpanda', username: 'pixelpanda', color: '#53fc18' },
    badges: [{ text: 'SUB' }],
    time: previewTime(21, 41, 18),
    textKey: 'chat.preview.layout',
  },
  {
    id: 'mention',
    platform: 'youtube',
    author: { displayName: 'mod_maya', color: '#fca5a5' },
    badges: [{ text: 'MOD' }],
    time: previewTime(21, 42, 3),
    textKey: 'chat.preview.mention',
  },
  {
    id: 'self-ping',
    platform: 'twitch',
    author: { displayName: 'StreamerName', username: 'streamername', color: '#a78bfa' },
    badges: [],
    time: previewTime(21, 42, 11),
    textKey: 'chat.preview.selfPing',
    highlighted: true,
  },
  {
    id: 'guide',
    platform: 'kick',
    author: { displayName: 'pixelpanda', username: 'pixelpanda', color: '#53fc18' },
    badges: [{ text: 'SUB' }],
    time: previewTime(21, 42, 24),
    textKey: 'chat.preview.guide',
  },
  {
    id: 'viewer',
    platform: 'twitch',
    author: { ...PREVIEW_LOCALIZED_AUTHOR, color: '#fcd34d' },
    badges: [],
    time: previewTime(21, 42, 31),
    textKey: 'chat.preview.viewer',
  },
]

const TOKEN_PATTERN = /(@[a-zA-Z0-9_]+|https?:\/\/[^\s]+)/g

function tokenize(text: string): PreviewToken[] {
  const tokens: PreviewToken[] = []
  let cursor = 0
  for (const match of text.matchAll(TOKEN_PATTERN)) {
    const index = match.index
    if (index === undefined) continue
    if (index > cursor) {
      tokens.push({ kind: 'text', text: text.slice(cursor, index), offset: cursor })
    }
    const value = match[0]
    const kind: PreviewToken['kind'] = value.startsWith('@') ? 'mention' : 'link'
    tokens.push({ kind, text: value, offset: index })
    cursor = index + value.length
  }
  if (cursor < text.length) {
    tokens.push({ kind: 'text', text: text.slice(cursor), offset: cursor })
  }
  return tokens
}

function badgeSize(fontSize: number): number {
  return Math.max(11, Math.round(fontSize * 1.15))
}

function timestampSize(fontSize: number): number {
  return Math.max(9, Math.round(fontSize * 0.78))
}

function platformIconSize(fontSize: number): number {
  return Math.max(8, Math.round(fontSize * 0.85))
}

function modernAvatarSize(fontSize: number): number {
  return Math.max(14, Math.round(fontSize * 2))
}

function compactAvatarSize(fontSize: number): number {
  return Math.max(12, Math.round(fontSize * 1.3))
}

function PreviewAvatar({ name, color, size }: { name: string; color: string; size: number }) {
  return (
    <div
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        backgroundColor: color,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        flexShrink: 0,
      }}
    >
      <ChatText
        style={{
          fontSize: size >= 24 ? 10 : 7,
          fontWeight: 700,
          color: 'rgba(255, 255, 255, 0.9)',
        }}
      >
        {initialsOf(name)}
      </ChatText>
    </div>
  )
}

function PreviewBadges({
  badges,
  fontSize,
}: {
  badges: readonly PreviewBadge[]
  fontSize: number
}) {
  const theme = useTheme()
  const size = badgeSize(fontSize)
  if (badges.length === 0) return null
  return (
    <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 2 }}>
      {badges.map((badge) => (
        <div
          key={badge.text}
          style={{
            minHeight: size,
            paddingLeft: Math.round(size * 0.3),
            paddingRight: Math.round(size * 0.3),
            paddingTop: 1,
            backgroundColor: theme.fillHover,
            borderRadius: 3,
            display: 'flex',
            alignItems: 'center',
          }}
        >
          <ChatText style={{ fontSize: size - 4, color: theme.text, lineHeight: size - 2 }}>
            {badge.text}
          </ChatText>
        </div>
      ))}
    </div>
  )
}

function PreviewTokens({
  tokens,
  fontSize,
  mentionAvatarStyle,
}: {
  tokens: readonly PreviewToken[]
  fontSize: number
  mentionAvatarStyle: MentionAvatarStyle
}) {
  const theme = useTheme()
  const lineHeight = Math.round(fontSize * 1.45)
  const avatarSize = inlineMentionAvatarSize(fontSize)
  return (
    <>
      {tokens.map((token) => {
        if (
          token.kind === 'mention' &&
          (mentionAvatarStyle === 'pill' || mentionAvatarStyle === 'inline')
        ) {
          const mentionName = token.text.slice(1)
          if (mentionAvatarStyle === 'pill') {
            return (
              <div
                key={`${token.kind}:${token.offset}`}
                testId={`appearance-preview-mention-pill-${token.offset}`}
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  gap: 4,
                  paddingLeft: 3,
                  paddingRight: 6,
                  paddingTop: 1,
                  paddingBottom: 1,
                  borderRadius: 999,
                  backgroundColor: theme.fill,
                  borderWidth: 1,
                  borderColor: theme.hairline,
                  flexShrink: 0,
                }}
              >
                <PreviewAvatar name={mentionName} color={theme.accent.primary} size={avatarSize} />
                <ChatText
                  style={{
                    color: theme.accent.primary,
                    fontWeight: 600,
                    fontSize,
                    lineHeight: Math.max(avatarSize, Math.round(fontSize * 1.15)),
                  }}
                >
                  {token.text}
                </ChatText>
              </div>
            )
          }
          return (
            <div
              key={`${token.kind}:${token.offset}`}
              testId={`appearance-preview-mention-inline-${token.offset}`}
              style={{
                display: 'flex',
                flexDirection: 'row',
                alignItems: 'center',
                gap: 4,
                flexShrink: 0,
              }}
            >
              <PreviewAvatar name={mentionName} color={theme.accent.primary} size={avatarSize} />
              <ChatText
                style={{
                  color: theme.accent.primary,
                  fontSize,
                  lineHeight,
                }}
              >
                {token.text}
              </ChatText>
            </div>
          )
        }
        return (
          <ChatText
            key={`${token.kind}:${token.offset}`}
            style={{
              color:
                token.kind === 'mention'
                  ? theme.accent.primary
                  : token.kind === 'link'
                    ? theme.link
                    : theme.text,
              fontSize,
              lineHeight,
            }}
          >
            {token.text}
          </ChatText>
        )
      })}
    </>
  )
}

function PreviewRow({ message, settings }: { message: PreviewMessage; settings: AppSettings }) {
  const theme = useTheme()
  const { t } = useT()
  const text = t(message.textKey)
  const tokens = useMemo(() => tokenize(text), [text])
  const fontSize = settings.fontSize
  const borderBottomWidth = settings.showMessageBorders !== false ? 1 : 0
  const time = formatMessageTime(message.time, settings.timestampFormat)
  const authorName = formatChatAuthorName(message.author, settings.usernameDisplayMode)
  const authorColor = readableOn(message.author.color, theme.bg)
  const showStripe = settings.showPlatformColorStripe
  const highlighted = message.highlighted === true && settings.selfPing?.enabled === true
  const rowBackground = highlighted ? settings.selfPing?.color : undefined
  const mentionAvatarStyle = resolveMentionAvatarStyle(
    settings.mentionAvatarStyle,
    settings.showMentionAvatar,
  )
  const firstMention =
    mentionAvatarStyle === 'chip' ? tokens.find((token) => token.kind === 'mention') : undefined
  const mentionChip = firstMention ? (
    <div
      testId={`appearance-preview-mention-chip-${message.id}`}
      style={{ display: 'flex', flexShrink: 0, marginLeft: 3, marginRight: 4 }}
    >
      <PreviewAvatar
        name={firstMention.text.slice(1)}
        color={theme.accent.primary}
        size={compactAvatarSize(fontSize)}
      />
    </div>
  ) : null

  const stripe = showStripe ? (
    <div
      style={{
        position: 'absolute',
        left: 0,
        top: 0,
        bottom: 0,
        width: 2,
        opacity: 0.55,
        backgroundColor: platformColor(message.platform),
      }}
    />
  ) : null

  if (settings.chatTheme === 'compact') {
    const tsSize = timestampSize(fontSize)
    return (
      <div
        testId={`appearance-preview-message-${message.id}`}
        style={{
          position: 'relative',
          display: 'flex',
          flexDirection: 'row',
          flexWrap: 'wrap',
          alignItems: 'center',
          rowGap: 1,
          paddingTop: 3,
          paddingBottom: 3,
          paddingLeft: 9,
          paddingRight: 9,
          backgroundColor: rowBackground,
          borderBottomWidth,
          borderColor: theme.divider,
        }}
      >
        {stripe}
        {settings.showTimestamp ? (
          <ChatText
            style={{
              fontSize: tsSize,
              color: theme.text2,
              whiteSpace: 'nowrap',
              width: timestampColumnWidth(fontSize, settings.timestampFormat),
              textAlign: 'right',
              flexShrink: 0,
              marginRight: 5,
            }}
          >
            {time}
          </ChatText>
        ) : null}
        {settings.showAvatars ? (
          <div style={{ marginRight: 4, flexShrink: 0, display: 'flex' }}>
            <PreviewAvatar
              name={authorName}
              color={message.author.color}
              size={compactAvatarSize(fontSize)}
            />
          </div>
        ) : null}
        {settings.showPlatformIcon ? (
          <div style={{ marginRight: 4, flexShrink: 0, display: 'flex' }}>
            <PlatformIcon platform={message.platform} size={platformIconSize(fontSize)} />
          </div>
        ) : null}
        {settings.showBadges ? (
          <div style={{ marginRight: 4, flexShrink: 0, display: 'flex' }}>
            <PreviewBadges badges={message.badges} fontSize={fontSize} />
          </div>
        ) : null}
        <ChatText
          testId={`appearance-preview-author-${message.id}`}
          style={{ fontSize, fontWeight: 600, color: authorColor, flexShrink: 0 }}
        >
          {authorName}
        </ChatText>
        <ChatText style={{ fontSize, color: theme.text }}>: </ChatText>
        {mentionChip}
        <PreviewTokens
          tokens={tokens}
          fontSize={fontSize}
          mentionAvatarStyle={mentionAvatarStyle}
        />
      </div>
    )
  }

  const leading = settings.showPlatformIcon || settings.showAvatars
  return (
    <div
      testId={`appearance-preview-message-${message.id}`}
      style={{
        position: 'relative',
        display: 'flex',
        flexDirection: 'row',
        gap: 8,
        paddingTop: 5,
        paddingBottom: 5,
        paddingLeft: 10,
        paddingRight: 10,
        backgroundColor: rowBackground,
        borderBottomWidth,
        borderColor: theme.divider,
      }}
    >
      {stripe}
      {leading ? (
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'flex-start',
            gap: 6,
            flexShrink: 0,
          }}
        >
          {settings.showPlatformIcon ? (
            <div style={{ marginTop: 5, display: 'flex', opacity: 0.85 }}>
              <PlatformIcon platform={message.platform} size={platformIconSize(fontSize)} />
            </div>
          ) : null}
          {settings.showAvatars ? (
            <div style={{ marginTop: 1 }}>
              <PreviewAvatar
                name={authorName}
                color={message.author.color}
                size={modernAvatarSize(fontSize)}
              />
            </div>
          ) : null}
        </div>
      ) : null}
      <div
        style={{
          flexGrow: 1,
          minWidth: 0,
          display: 'flex',
          flexDirection: 'column',
          gap: 1,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            flexWrap: 'wrap',
            gap: 4,
          }}
        >
          {settings.showBadges ? (
            <PreviewBadges badges={message.badges} fontSize={fontSize} />
          ) : null}
          <ChatText
            testId={`appearance-preview-author-${message.id}`}
            style={{ fontSize, fontWeight: 600, color: authorColor }}
          >
            {authorName}
          </ChatText>
          {mentionChip}
          {settings.showTimestamp ? (
            <ChatText style={{ fontSize: timestampSize(fontSize), color: theme.text2 }}>
              {time}
            </ChatText>
          ) : null}
        </div>
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            flexWrap: 'wrap',
            alignItems: 'center',
            rowGap: 1,
            minWidth: 0,
          }}
        >
          <PreviewTokens
            tokens={tokens}
            fontSize={fontSize}
            mentionAvatarStyle={mentionAvatarStyle}
          />
        </div>
      </div>
    </div>
  )
}

export function ChatAppearancePreview({
  settings,
  height = 160,
}: {
  settings: AppSettings
  height?: number
}) {
  const theme = useTheme()
  const chatFont = resolveChatFont(settings)
  return (
    <ChatFontContext.Provider value={chatFont}>
      <div
        testId="appearance-chat-preview"
        style={{
          height,
          backgroundColor: theme.bg,
          borderWidth: 1,
          borderColor: theme.border,
          borderRadius: 10,
          overflow: 'hidden',
          display: 'flex',
          flexDirection: 'column',
          justifyContent: 'flex-end',
        }}
      >
        {PREVIEW_MESSAGES.map((message) => (
          <PreviewRow key={message.id} message={message} settings={settings} />
        ))}
      </div>
    </ChatFontContext.Provider>
  )
}

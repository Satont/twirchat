import { useGpuix } from '@gpuix/react'
import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'
/**
 * Renders a chat message's text as tokens (words / mentions / links / emotes).
 *
 * `MessageTokens` returns the bare element list so it can be inlined into an
 * existing wrapping flex row (compact layout), while `MessageText` wraps it
 * into its own flex-wrap container (modern layout). Replaces the Vue app's
 * v-html="processText(...)" inline rendering.
 */
import type { MentionAvatarStyle, NormalizedChatMessage } from '@twirchat/shared/types'
import { memo, useContext, useMemo, useSyncExternalStore } from 'react'

import { authorEmoteCatalog, enrichProviderEmotes } from '../../services/provider-emotes'
import type { UserCardTarget } from '../../views/main/utils/chatCommands'
import { sanitizeDisplayText } from '../../views/shared/utils/display-text'
import { useBackend } from '../backend-context'
import { runUiTask } from '../hooks/run-ui-task'
import { claimMessageRowClick } from '../message-row-click'
import { buildMessageTokens, mergePlainText, type EmoteModifier } from '../message-tokens'
import { accountsStore } from '../state/accounts'
import { authorEmoteStore, emoteKey, emoteStore } from '../state/app'
import { chatPauseStore } from '../state/chat-pause'
import { emotePreferencesStore } from '../state/emote-preferences'
import { useStoreSelector } from '../state/use-store'
import { useChatFont, useTheme } from '../theme/context'
import { ChatPaneRenderContext } from './chat-render-context'
import { MessageMention } from './MessageMention'
import { EmoteArtwork } from './ui/Emotes/EmoteArtwork'
import { EmoteTooltip } from './ui/Emotes/EmoteTooltip'

const EMPTY_CATALOG: EmoteCatalogEntry[] = []
const NO_MODIFIERS: readonly EmoteModifier[] = []
const NOOP_SUBSCRIBE = () => () => {}

// Emote height scales with the chat font (2x = 28px at the 14px default —
// Twitch's native 1x size, so emote rows stay close to text rows). Wide
// emotes cap at 3x their height.
const EMOTE_SCALE = 2
const SYSTEM_EMOTE_SCALE = 1.5
const EMOTE_MAX_RATIO = 3

export const MessageTokens = memo(function MessageTokens({
  message,
  fontSize,
  deleted,
  isSystem,
  actionColor,
  channelSlug,
  onOpenUserCard,
  mentionAvatarStyle,
  standalone,
}: {
  message: NormalizedChatMessage
  fontSize: number
  deleted?: boolean
  isAction?: boolean
  isSystem?: boolean
  /** `/me` messages render in the author's color (no italics in GPUIX). */
  actionColor?: string
  channelSlug?: string
  onOpenUserCard?: (target: UserCardTarget) => void
  mentionAvatarStyle?: MentionAvatarStyle
  /** The tokens own their row, so plain text does not have to flow after an author name. */
  standalone?: boolean
}) {
  const theme = useTheme()
  const font = useChatFont()
  const backend = useBackend()
  const { renderer } = useGpuix()
  const pane = useContext(ChatPaneRenderContext)
  const doubleClickLinks = useSyncExternalStore(
    pane ? NOOP_SUBSCRIBE : chatPauseStore.subscribe,
    () => pane?.doubleClickLinks ?? chatPauseStore.get().value.doubleClickLinks,
    () => pane?.doubleClickLinks ?? chatPauseStore.get().value.doubleClickLinks,
  )
  const catalogKey = emoteKey(message.platform, message.channelId)
  const catalog = useSyncExternalStore(
    pane ? NOOP_SUBSCRIBE : emoteStore.subscribe,
    () => (pane ? pane.emoteCatalogs : emoteStore.get()).get(catalogKey) ?? EMPTY_CATALOG,
    () => (pane ? pane.emoteCatalogs : emoteStore.get()).get(catalogKey) ?? EMPTY_CATALOG,
  )
  const renderPreferences = useSyncExternalStore(
    pane ? NOOP_SUBSCRIBE : emotePreferencesStore.subscribe,
    () => pane?.emotePreferences ?? emotePreferencesStore.get().value,
    () => pane?.emotePreferences ?? emotePreferencesStore.get().value,
  )
  const ownUserId = useSyncExternalStore(
    pane ? NOOP_SUBSCRIBE : accountsStore.subscribe,
    () =>
      pane
        ? pane.ownUserIdByPlatform.get(message.platform)
        : accountsStore.get().find((account) => account.platform === message.platform)
            ?.platformUserId,
    () =>
      pane
        ? pane.ownUserIdByPlatform.get(message.platform)
        : accountsStore.get().find((account) => account.platform === message.platform)
            ?.platformUserId,
  )
  const personal = useStoreSelector(
    authorEmoteStore,
    (catalogs) => catalogs.get(`${message.platform}:${message.author.id}`) ?? EMPTY_CATALOG,
  )
  const authorCatalog = useMemo(
    () => authorEmoteCatalog(catalog, personal, message.author.id === ownUserId),
    [personal, catalog, ownUserId, message.author.id],
  )
  const tokens = useMemo(
    () => {
      const preferences = renderPreferences
      return buildMessageTokens(enrichProviderEmotes(message, authorCatalog, preferences), {
        zeroWidth: preferences.zeroWidth,
        modifiers: preferences.modifiers,
      })
    },
    // Message objects are immutable in our buffers; identity is enough.
    [message, authorCatalog, renderPreferences],
  )

  const baseColor = isSystem ? (theme.systemText ?? theme.text2) : (actionColor ?? theme.text)
  const textOpacity = deleted ? 0.5 : 1
  const emoteSize = Math.round(fontSize * (isSystem ? SYSTEM_EMOTE_SCALE : EMOTE_SCALE))
  const lineHeight = Math.round(fontSize * 1.45)

  const visibleTokens = standalone ? mergePlainText(tokens) : tokens
  // One element no longer wraps by moving words between lines, so it must take the width.
  const merged = standalone && visibleTokens.length === 1 && visibleTokens[0]?.kind === 'text'
  const plainTextStyle = {
    ...(merged ? { width: '100%' } : {}),
    color: baseColor,
    fontSize,
    fontFamily: font,
    lineHeight,
    opacity: textOpacity,
  }

  return visibleTokens.map((token, index) => {
    if (token.kind === 'emote') {
      const ratio =
        token.emote.aspectRatio && token.emote.aspectRatio > 0 ? token.emote.aspectRatio : 1
      const wide = token.modifiers?.includes('wide') ? 4 : 1
      const width =
        Math.min(Math.round(emoteSize * EMOTE_MAX_RATIO), Math.round(emoteSize * ratio)) * wide
      const baseName = (token.alias ? sanitizeDisplayText(token.alias) : token.emote.name).trim()
      const copyNames = token.overlays?.length
        ? [baseName, ...token.overlays.map((overlay) => overlay.name.trim())].join(' ')
        : baseName
      const nextToken = visibleTokens[index + 1]
      const nextStartsWithSpace =
        nextToken !== undefined && nextToken.kind !== 'emote' && /^\s/.test(nextToken.text)
      const trailingSpace =
        nextToken !== undefined && !nextStartsWithSpace && !token.modifiers?.includes('zero-space')
          ? ' '
          : ''
      const emoteCopyText = `${copyNames}${trailingSpace}`
      const fallback = (
        <text
          style={{
            color: theme.text2,
            fontSize,
            fontFamily: font,
            lineHeight,
            opacity: textOpacity,
          }}
        >
          {emoteCopyText}
        </text>
      )
      return (
        <EmoteTooltip
          key={index}
          emote={token.emote}
          alias={token.alias}
          catalog={authorCatalog}
          chatModifiers={
            renderPreferences.modifiers ? (token.modifiers ?? NO_MODIFIERS) : undefined
          }
          theme={theme}
        >
          <div
            style={{
              position: 'relative',
              width,
              height: emoteSize,
              flexShrink: 0,
              marginRight: token.modifiers?.includes('zero-space') ? 0 : 4,
              cursor: 'pointer',
            }}
          >
            <EmoteArtwork
              url={token.emote.imageUrl}
              width={width}
              height={emoteSize}
              modifiers={token.modifiers}
              opacity={textOpacity}
              fallback={fallback}
              provider={token.emote.provider}
              alt={emoteCopyText}
            />
            {token.overlays?.map((overlay, overlayIndex) => {
              const overlayWidth = Math.min(
                emoteSize * EMOTE_MAX_RATIO,
                Math.round(emoteSize * (overlay.aspectRatio ?? 1)),
              )
              return (
                <div
                  key={`${overlay.provider}:${overlay.id}:${overlayIndex}`}
                  style={{
                    position: 'absolute',
                    left: (width - overlayWidth) / 2,
                    bottom: 0,
                    width: overlayWidth,
                    height: emoteSize,
                    pointerEvents: 'none',
                  }}
                >
                  <EmoteArtwork
                    url={overlay.imageUrl}
                    width={overlayWidth}
                    height={emoteSize}
                    opacity={textOpacity}
                    provider={overlay.provider}
                  />
                </div>
              )
            })}
          </div>
        </EmoteTooltip>
      )
    }
    if (token.kind === 'link') {
      return (
        <text
          key={index}
          tabIndex={0}
          onClick={(event) => {
            if (
              !claimMessageRowClick(event, { hasSelection: Boolean(renderer?.getSelectedText?.()) })
            )
              return
            if (
              event.button === 2 ||
              event.isRightClick ||
              (doubleClickLinks && event.button !== 1 && (event.clickCount ?? 1) < 2)
            )
              return
            runUiTask(backend.api.openExternalUrl({ url: token.url }))
          }}
          onKeyDown={(event) => {
            if (event.key === 'enter') {
              event.preventDefault()
              runUiTask(backend.api.openExternalUrl({ url: token.url }))
            }
          }}
          style={{
            color: theme.link,
            fontSize,
            fontFamily: font,
            cursor: 'pointer',
            lineHeight,
            opacity: textOpacity,
          }}
        >
          {token.text}
        </text>
      )
    }
    if (token.kind === 'mention') {
      return (
        <MessageMention
          key={index}
          token={token}
          message={message}
          channelSlug={channelSlug}
          onOpenUserCard={onOpenUserCard}
          fontSize={fontSize}
          baseColor={baseColor}
          opacity={textOpacity}
          mentionAvatarStyle={deleted ? 'off' : mentionAvatarStyle}
        />
      )
    }
    return (
      <text key={index} style={plainTextStyle}>
        {token.text}
      </text>
    )
  })
})

export const MessageText = memo(function MessageText(props: {
  message: NormalizedChatMessage
  fontSize: number
  deleted?: boolean
  isAction?: boolean
  isSystem?: boolean
  actionColor?: string
  channelSlug?: string
  onOpenUserCard?: (target: UserCardTarget) => void
  mentionAvatarStyle?: MentionAvatarStyle
}) {
  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'row',
        flexWrap: 'wrap',
        alignItems: 'center',
        columnGap: 0,
        rowGap: 2,
        minWidth: 0,
      }}
    >
      <MessageTokens {...props} standalone />
    </div>
  )
})

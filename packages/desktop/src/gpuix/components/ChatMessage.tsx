/**
 * One chat message row — port of ChatMessage.vue with its three layouts
 * (modern / compact / system) plus hover actions,
 * moderation outcomes and the self-ping highlight.
 *
 * GPUIX deltas: no italics (action messages use opacity only), no
 * strikethrough (tombstones dim instead), hover actions are JS-state driven
 * because parent `hover` styles do not reach children.
 */

import { Tooltip, TooltipContent, TooltipTrigger, useGpuix, type EventPayload } from '@gpuix/react'
import type { ModerationButtonConfig } from '@twirchat/shared/moderation-buttons'
import type {
  Account,
  FeedSourceIndicator,
  MentionAvatarStyle,
  NormalizedChatMessage,
  Platform,
  SevenTvSystemAction,
  TimestampFormat,
  UsernameDisplayMode,
  WatchedChannel,
} from '@twirchat/shared/types'
import { memo, useCallback, useEffect, useMemo, useRef, useState, type ReactElement } from 'react'

import { t, tPlural } from '../../i18n'
import { deleteOldestEntry } from '../../services/bounded-cache'
import { isTwitchMembershipNoticeKind } from '../../services/twitch-system-message'
import { resolveBadgeImage } from '../../views/main/utils/badge-image'
import type { UserCardTarget } from '../../views/main/utils/chatCommands'
import {
  initialsOf,
  sanitizeDisplayText,
  truncateGraphemes,
} from '../../views/shared/utils/display-text'
import { useBackend } from '../backend-context'
import { createMentionMatcher } from '../chat-tools'
import { useLanguage } from '../hooks/use-translation'
import { icons } from '../icons'
import { resolveMentionAvatarStyle } from '../mention-avatar'
import { createMessageHoverTracker, type MessageHoverSource } from '../message-hover'
import {
  claimMessageRowClick,
  isMessageRowContextMenu,
  isMessageRowDoubleClick,
} from '../message-row-click'
import { buildMessageTokens } from '../message-tokens'
import type { ChatModerationAction } from '../moderation-buttons'
import type { ResolvedModerationOutcome } from '../state/app'
import { avatarRevisionStore, avatarUrlFor, ensureAvatar } from '../state/caches'
import { useStoreSelector } from '../state/use-store'
import { semantic, platformColor, readableOn } from '../theme'
import { useTheme } from '../theme/context'
import { formatMessageTime, timestampSize } from '../timestamp-format'
import { formatChatAuthorName } from '../username-display'
import { ChatAnnouncement } from './ChatAnnouncement'
import { ChatImagePreviews } from './ChatImagePreview'
import { CosmeticAuthorName, CosmeticBadges, useAuthorCosmetics } from './CosmeticAuthor'
import { MentionAvatar, useMentionAvatar } from './MentionAvatar'
import { MessageActionsMenu } from './MessageActionsMenu'
import { MessageModerationButtons } from './MessageModerationButtons'
import { MessageModerationRail } from './MessageModerationRail'
import { MessageText, MessageTokens } from './MessageText'
import { MessageTranslation } from './MessageTranslation'
import { TwitchChatNotice } from './TwitchChatNotice'
import { TwitchRewardNotice } from './TwitchRewardNotice'
import { Badge as BadgeComponent } from './ui/Badges/Badge'
import { BadgeTooltip } from './ui/Badges/BadgeTooltip'
import { Icon, PlatformIcon } from './ui/Icons/Icon'
import { ImageLoadingContext, RemoteImage } from './ui/Images/RemoteImage'
import { EventTimestamp } from './ui/Texts/EventTimestamp'
import { ChatText, Text } from './ui/Texts/Text'
import { hexMix } from './user-card/format'

const DEFAULT_FONT_SIZE = 14

function badgeSize(fontSize: number): number {
  return Math.max(12, Math.round(fontSize * 1.15))
}

function platformIconSize(fontSize: number): number {
  return Math.max(9, Math.round(fontSize * 0.85))
}

// Avatars scale with the chat font size (28/18px at the 14px default).
function modernAvatarSize(fontSize: number): number {
  return Math.max(14, Math.round(fontSize * 2))
}

const MODERN_PADDING_X = 14
const MODERN_PADDING_Y = 7
const MODERN_GAP = 10

interface LeadingBox {
  left: number
  top: number
  size: number
}
interface ModernLeading {
  icon?: LeadingBox
  avatar?: LeadingBox
  contentLeft: number
  minHeight: number
}

/** Absolute placement of the modern row's icon and avatar, matching a gapped flex row. */
function modernLeading(fontSize: number, showIcon: boolean, showAvatar: boolean): ModernLeading {
  let left = MODERN_PADDING_X
  let minHeight = 0
  let icon: LeadingBox | undefined
  let avatar: LeadingBox | undefined
  if (showIcon) {
    icon = { left, top: MODERN_PADDING_Y + 6, size: platformIconSize(fontSize) }
    left += icon.size + MODERN_GAP
    minHeight = Math.max(minHeight, 6 + icon.size)
  }
  if (showAvatar) {
    avatar = { left, top: MODERN_PADDING_Y + 1, size: modernAvatarSize(fontSize) }
    left += avatar.size + MODERN_GAP
    minHeight = Math.max(minHeight, 1 + avatar.size)
  }
  return { icon, avatar, contentLeft: left, minHeight }
}

function compactAvatarSize(fontSize: number): number {
  return Math.max(12, Math.round(fontSize * 1.3))
}

/** Mounted only when mention chips are enabled and the message mentions someone. */
function ChatMessageMentionChip({
  messageId,
  platform,
  username,
  size,
}: {
  messageId: string
  platform: Platform
  username: string
  size: number
}) {
  const user = useMentionAvatar(platform, username, true)
  if (!user) return null
  return (
    <div
      testId={`mention-avatar-${messageId}`}
      style={{
        display: 'flex',
        flexShrink: 0,
        marginLeft: 3,
        marginRight: 6,
      }}
    >
      <MentionAvatar username={user.username} avatarUrl={user.avatarUrl} size={size} />
    </div>
  )
}

// ── Avatar (fallback circle with the image layered on top once decoded) ─────

export function Avatar({
  message,
  size,
  visible = true,
  label,
}: {
  message: NormalizedChatMessage
  size: number
  visible?: boolean
  label?: string
}) {
  const url = useStoreSelector(avatarRevisionStore, () => avatarUrlFor(message))
  useEffect(() => {
    if (visible) ensureAvatar(message)
  }, [message, visible])

  return (
    <div
      testId={`chat-avatar-${message.id}`}
      style={{ position: 'relative', width: size, height: size, flexShrink: 0, userSelect: 'none' }}
    >
      <div
        style={{
          position: 'absolute',
          top: 0,
          left: 0,
          width: size,
          height: size,
          borderRadius: size / 2,
          backgroundColor: message.author.color ?? '#444444',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <Text
          style={{
            fontSize: size >= 24 ? 11 : 8,
            fontWeight: 700,
            color: 'rgba(255, 255, 255, 0.9)',
          }}
        >
          {initialsOf(label ?? message.author.displayName)}
        </Text>
      </div>
      {url ? (
        <RemoteImage
          url={url}
          thumbnailSize={size}
          objectFit="cover"
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: size,
            height: size,
            borderRadius: size / 2,
          }}
        />
      ) : null}
    </div>
  )
}

// ── Badges ──────────────────────────────────────────────────────────────────

const badgeDataUrls = new Map<string, string>()

function badgeDataUrl(svg: string): string {
  const cached = badgeDataUrls.get(svg)
  if (cached) return cached
  const url = `data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}`
  if (badgeDataUrls.size >= 64) deleteOldestEntry(badgeDataUrls)
  badgeDataUrls.set(svg, url)
  return url
}

function Badge({ imageUrl, text, size }: { imageUrl?: string; text: string; size: number }) {
  const theme = useTheme()
  const resolved = resolveBadgeImage(imageUrl)
  if (resolved?.startsWith('<svg')) {
    // Embedded Kick badge SVG: render full-colour through <img> (the <svg>
    // element is monochrome and would lose the brand colors).
    return (
      <img
        src={badgeDataUrl(resolved)}
        objectFit="contain"
        style={{ width: size, height: size, flexShrink: 0, pointerEvents: 'none' }}
      />
    )
  }
  if (resolved) {
    // Square tight box: Vue uses width:auto so the box hugs the image. Twitch
    // badges are square; `contain` keeps wider images undistorted.
    return (
      <RemoteImage
        url={resolved}
        objectFit="contain"
        style={{ height: size, width: size, flexShrink: 0, pointerEvents: 'none' }}
      />
    )
  }
  return (
    <div
      style={{
        minHeight: size,
        pointerEvents: 'none',
        paddingLeft: Math.round(size * 0.35),
        paddingRight: Math.round(size * 0.35),
        paddingTop: 1,
        backgroundColor: theme.fillHover,
        borderRadius: 3,
        display: 'flex',
        alignItems: 'center',
      }}
    >
      <Text
        style={{
          fontSize: size - 4,
          color: theme.text,
          lineHeight: size - 2,
          pointerEvents: 'none',
          userSelect: 'none',
        }}
      >
        {text}
      </Text>
    </div>
  )
}

export function BadgeList({
  badges,
  size,
  platform,
}: {
  badges: NormalizedChatMessage['author']['badges']
  size: number
  platform?: Platform
}) {
  if (badges.length === 0) return null
  return (
    <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 3 }}>
      {badges.map((badge) => (
        <BadgeTooltip key={badge.id} badge={badge} platform={platform}>
          <Badge imageUrl={badge.imageUrl} text={badge.text} size={size} />
        </BadgeTooltip>
      ))}
    </div>
  )
}

// ── Reply preview ───────────────────────────────────────────────────────────

function ReplyPreview({
  message,
  fontSize,
  usernameDisplayMode,
  onOpenThread,
}: {
  message: NormalizedChatMessage
  fontSize: number
  usernameDisplayMode?: UsernameDisplayMode
  onOpenThread?: ChatMessageProps['onOpenThread']
}) {
  const theme = useTheme()
  const { renderer } = useGpuix()
  useLanguage()
  const reply = message.reply
  if (!reply) return null
  const open = message.platform === 'twitch' && onOpenThread
  const text = truncateGraphemes(sanitizeDisplayText(reply.parentMessageText), 80)
  return (
    <div
      testId={open ? `chat-thread-open-${message.id}` : undefined}
      role={open ? 'button' : undefined}
      aria-label={open ? t('chat.thread.open') : undefined}
      tabIndex={open ? 0 : undefined}
      onClick={
        open
          ? (event) => {
              if (
                !claimMessageRowClick(event, {
                  hasSelection: Boolean(renderer?.getSelectedText?.()),
                })
              )
                return
              open(message)
            }
          : undefined
      }
      onKeyDown={
        open
          ? (event) => {
              if (event.key === 'enter' || event.key === 'space') {
                event.preventDefault()
                open(message)
              }
            }
          : undefined
      }
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 4,
        overflow: 'hidden',
        ...(open
          ? {
              cursor: 'pointer',
              hover: { backgroundColor: theme.fillHover },
              focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
            }
          : {}),
      }}
    >
      <Icon name="reply" size={Math.round(fontSize * 0.85)} color={theme.text2} />
      <ChatText
        style={{
          fontSize: Math.round(fontSize * 0.8),
          color: theme.text,
          fontWeight: 600,
          whiteSpace: 'nowrap',
        }}
      >
        {formatChatAuthorName(reply.parentAuthor, usernameDisplayMode)}
      </ChatText>
      <ChatText
        style={{ fontSize: Math.round(fontSize * 0.8), color: theme.text2, whiteSpace: 'nowrap' }}
      >
        :
      </ChatText>
      <ChatText
        style={{
          fontSize: Math.round(fontSize * 0.8),
          color: theme.text2,
          whiteSpace: 'nowrap',
          textOverflow: 'ellipsis',
          overflow: 'hidden',
          flexShrink: 1,
          minWidth: 0,
        }}
      >
        {text}
      </ChatText>
    </div>
  )
}

function ActionButton({
  visible,
  onHoverChange,
  onClick,
  testId,
  icon,
  color,
  bg,
  title,
}: {
  visible: boolean
  onHoverChange: (hovered: boolean) => void
  onClick: () => void
  testId: string
  icon: string
  color: string
  bg?: string
  title?: string
}) {
  const theme = useTheme()
  const button = (
    <div
      testId={testId}
      onMouseEnter={() => onHoverChange(true)}
      onMouseLeave={() => onHoverChange(false)}
      onClick={(event) => {
        if (!claimMessageRowClick(event)) return
        onClick()
      }}
      style={{
        borderRadius: 4,
        padding: 3,
        cursor: 'pointer',
        display: 'flex',
        backgroundColor: visible ? (bg ?? theme.fill) : 'transparent',
        hover: { backgroundColor: theme.fillHover },
      }}
    >
      <svg
        source={icon}
        style={{
          width: 13,
          height: 13,
          flexShrink: 0,
          color: visible ? color : 'transparent',
        }}
      />
    </div>
  )
  return title ? (
    <Tooltip delayDuration={250} disableHoverableContent>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent
        side="top"
        sideOffset={4}
        style={{
          backgroundColor: theme.popover,
          color: theme.text,
          padding: 7,
          borderRadius: 5,
          pointerEvents: 'none',
        }}
      >
        <Text style={{ fontSize: 12, color: theme.text }}>{title}</Text>
      </TooltipContent>
    </Tooltip>
  ) : (
    button
  )
}

type MessageMenuState =
  | { open: false }
  | { open: true; position: { x: number; y: number } | null; selectedText: string }

const CLOSED_MENU_STATE: MessageMenuState = { open: false }

function HoverActions({
  rowHovered,
  onSourceHoverChange,
  onReply,
  onCopy,
  copySuccess,
  message,
  channelSlug,
  onOpenUserCard,
  onSearch,
  menuOpen,
  menuPosition,
  menuSelectedText,
  onMenuClose,
  onMenuToggle,
  moreTitle,
}: {
  rowHovered: boolean
  onSourceHoverChange: (source: MessageHoverSource, hovered: boolean) => void
  onReply: () => void
  onCopy: () => void
  copySuccess: boolean
  message: NormalizedChatMessage
  channelSlug?: string
  onOpenUserCard: () => void
  onSearch?: (query: string) => void
  menuOpen: boolean
  menuPosition?: { x: number; y: number } | null
  menuSelectedText?: string
  onMenuClose: () => void
  onMenuToggle: () => void
  moreTitle?: string
}) {
  const theme = useTheme()
  const visible = rowHovered || menuOpen

  return (
    <div
      onMouseEnter={() => onSourceHoverChange('actions', true)}
      onMouseLeave={() => onSourceHoverChange('actions', false)}
      style={{
        position: 'absolute',
        right: 8,
        top: 0,
        bottom: 0,
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 2,
        userSelect: 'none',
      }}
    >
      <ActionButton
        visible={visible}
        onHoverChange={(active) => onSourceHoverChange('reply', active)}
        onClick={onReply}
        testId="msg-reply"
        icon={icons.reply}
        color={theme.text2}
        title={t('chatMessages.actions.reply')}
      />

      <ActionButton
        visible={visible}
        onHoverChange={(active) => onSourceHoverChange('copy', active)}
        onClick={onCopy}
        testId="msg-copy"
        title={t('chatMessages.actions.copyMessage')}
        icon={copySuccess ? icons.check : icons.copy}
        color={copySuccess ? semantic.successSoft : theme.text2}
        bg={copySuccess ? 'rgba(74, 222, 128, 0.2)' : undefined}
      />

      <MessageActionsMenu
        message={message}
        channelSlug={channelSlug}
        visible={visible}
        open={menuOpen}
        onClose={onMenuClose}
        onToggle={onMenuToggle}
        onReply={onReply}
        onOpenUserCard={onOpenUserCard}
        onSearch={onSearch}
        position={menuPosition}
        selectedText={menuSelectedText}
        title={moreTitle}
        onHoverChange={(active) => onSourceHoverChange('more', active)}
      />
    </div>
  )
}

// ── Main component ──────────────────────────────────────────────────────────

export interface ChatMessageProps {
  message: NormalizedChatMessage
  channelSlug?: string
  feedSource?: WatchedChannel
  feedSourceIndicator?: FeedSourceIndicator
  showPlatformColorStripe?: boolean
  showImagePreviews?: boolean
  showPlatformIcon?: boolean
  showTimestamp?: boolean
  showMessageBorders?: boolean
  timestampFormat?: TimestampFormat
  usernameDisplayMode?: UsernameDisplayMode
  showAvatar?: boolean
  showBadges?: boolean
  mentionAvatarStyle?: MentionAvatarStyle
  /** @deprecated Use `mentionAvatarStyle`; still respected when `mentionAvatarStyle` is omitted. */
  showMentionAvatar?: boolean
  visible?: boolean
  fontSize?: number
  chatTheme?: 'modern' | 'compact'
  accounts?: Account[]
  selfPingEnabled?: boolean
  selfPingColor?: string
  highlighted?: boolean
  hiddenLabel?: string
  alias?: string
  moderationOutcome?: ResolvedModerationOutcome
  canModerate?: boolean
  moderationButtons?: readonly ModerationButtonConfig[]
  moderationPending?: boolean
  onModerate?: (message: NormalizedChatMessage, action: ChatModerationAction) => void
  /** Moderation drag rail over the row's left edge; gets the row hover. */
  renderModerationRail?: (rowHovered: boolean) => import('react').ReactNode
  onOpenUserCard?: (target: UserCardTarget) => void
  onReply?: (message: NormalizedChatMessage) => void
  /** A secondary press on the author name types the author's mention into the composer. */
  onMentionAuthor?: (message: NormalizedChatMessage) => void
  /** A primary double-click on the row calls `onReply`. */
  replyOnDoubleClick?: boolean
  onOpenThread?: (message: NormalizedChatMessage) => void
  hideReplyPreview?: boolean
  onSearch?: (query: string) => void
}

/** Rare row labels subscribe to the UI language themselves, so ordinary rows hold no subscription. */
function FirstMessageLabel() {
  useLanguage()
  return t('chatMessages.firstMessage')
}

function CheerNotice({
  id,
  fontSize,
  bits,
  children,
}: {
  id: string
  fontSize: number
  bits: number
  children: ReactElement
}) {
  useLanguage()
  return (
    <TwitchChatNotice
      id={id}
      kind="cheer"
      fontSize={fontSize}
      summary={tPlural('chatMessages.bits', bits, { count: bits.toLocaleString() })}
    >
      {children}
    </TwitchChatNotice>
  )
}

/** History saved before 7TV rows carried their action is English text. */
function legacySystemAction(text: string): SevenTvSystemAction {
  if (text.includes(' added ')) return 'added'
  if (text.includes(' removed ')) return 'removed'
  return 'changed'
}

function wrapTwitchMessage(
  content: ReactElement,
  props: ChatMessageProps,
  fontSize: number,
  announcement: string | undefined,
  bits: number | undefined,
  rewardId: string | undefined,
): ReactElement {
  if (announcement)
    return (
      <ChatAnnouncement id={props.message.id} color={announcement} fontSize={fontSize}>
        {content}
      </ChatAnnouncement>
    )
  if (bits)
    return (
      <CheerNotice id={props.message.id} fontSize={fontSize} bits={bits}>
        {content}
      </CheerNotice>
    )
  if (rewardId)
    return (
      <TwitchRewardNotice
        message={props.message}
        rewardId={rewardId}
        channelSlug={props.channelSlug}
        fontSize={fontSize}
      >
        {content}
      </TwitchRewardNotice>
    )
  return content
}

const ChatMessageContent = memo(function ChatMessageContent(props: ChatMessageProps) {
  const { message } = props
  const theme = useTheme()
  const backend = useBackend()
  const { renderer } = useGpuix()
  const [hovered, setHovered] = useState(false)
  const hoverTracker = useMemo(() => createMessageHoverTracker(setHovered), [])
  useEffect(() => () => hoverTracker.dispose(), [hoverTracker])
  const pendingMenuSelectionRef = useRef('')
  const setHoverSource = useCallback(
    (source: MessageHoverSource, active: boolean) => {
      if (source === 'more') {
        pendingMenuSelectionRef.current = active ? (renderer?.getSelectedText?.() ?? '') : ''
      }
      hoverTracker.setSource(source, active)
    },
    [hoverTracker, renderer],
  )
  const [copySuccess, setCopySuccess] = useState(false)
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(
    () => () => {
      if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current)
    },
    [],
  )
  const [ignoredRevealed, setIgnoredRevealed] = useState(false)
  const [menuState, setMenuState] = useState<MessageMenuState>(CLOSED_MENU_STATE)
  const closeMenu = useCallback(() => setMenuState(CLOSED_MENU_STATE), [])
  const toggleMenuFromButton = useCallback(() => {
    setMenuState((current) => {
      if (current.open) return CLOSED_MENU_STATE
      const selectedText = renderer?.getSelectedText?.() || pendingMenuSelectionRef.current
      pendingMenuSelectionRef.current = ''
      return { open: true, position: null, selectedText }
    })
  }, [renderer])
  const openMenuAtCursor = useCallback(
    (event: EventPayload) => {
      if (event.button === 2 && isMessageRowContextMenu(event)) {
        setMenuState({
          open: true,
          position: { x: event.x ?? 0, y: event.y ?? 0 },
          selectedText: renderer?.getSelectedText?.() ?? '',
        })
      }
    },
    [renderer],
  )
  const isTombstone = props.moderationOutcome?.isTombstone === true
  useEffect(() => {
    if (props.visible === false || isTombstone) {
      hoverTracker.reset()
      if (menuState.open) setMenuState(CLOSED_MENU_STATE)
    }
  }, [props.visible, isTombstone, menuState.open, hoverTracker])
  const mentionAvatarStyle = resolveMentionAvatarStyle(
    props.mentionAvatarStyle,
    props.showMentionAvatar,
  )
  const chipEnabled = mentionAvatarStyle === 'chip' && props.visible !== false && !isTombstone
  const chipMentionUsername = useMemo(() => {
    if (!chipEnabled) return undefined
    return buildMessageTokens(message).find((token) => token.kind === 'mention')?.username
  }, [chipEnabled, message])
  const inlineMentionAvatarStyle: MentionAvatarStyle = isTombstone ? 'off' : mentionAvatarStyle
  const cosmetics = useAuthorCosmetics(
    message,
    props.visible !== false && (!props.hiddenLabel || ignoredRevealed),
  )

  const fontSize = props.fontSize ?? DEFAULT_FONT_SIZE
  const borderBottomWidth = props.showMessageBorders !== false ? 1 : 0
  const source = props.feedSource
  const indicator = props.feedSourceIndicator ?? 'channel'
  const sourceLabel =
    source && indicator !== 'hidden' ? (
      indicator === 'platform' ? (
        <Tooltip delayDuration={350}>
          <TooltipTrigger asChild>
            <div
              testId={`chat-feed-platform-${message.id}`}
              aria-label={sanitizeDisplayText(source.displayName)}
              style={{
                display: 'flex',
                flexShrink: 0,
                marginRight: props.chatTheme === 'compact' ? 6 : 0,
              }}
            >
              <PlatformIcon platform={source.platform} size={platformIconSize(fontSize)} />
            </div>
          </TooltipTrigger>
          <TooltipContent
            side="top"
            style={{ backgroundColor: theme.popover, padding: 6, borderRadius: 4 }}
          >
            <Text style={{ color: theme.text, fontSize: 12 }}>
              {sanitizeDisplayText(source.displayName)}
            </Text>
          </TooltipContent>
        </Tooltip>
      ) : (
        <div
          testId={`chat-feed-source-${message.id}`}
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 4,
            maxWidth: 124,
            minWidth: 0,
            marginRight: props.chatTheme === 'compact' ? 6 : 0,
            paddingLeft: 4,
            paddingRight: 5,
            borderRadius: 4,
            backgroundColor: theme.fill,
          }}
        >
          <PlatformIcon platform={source.platform} size={platformIconSize(fontSize)} />
          <ChatText
            style={{
              fontSize: timestampSize(fontSize),
              color: theme.text2,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {sanitizeDisplayText(source.displayName)}
          </ChatText>
        </div>
      )
    ) : null
  const isSystem = message.type === 'system'
  const isAction = message.type === 'action'
  const twitchMetadata = message.platform === 'twitch' ? message.metadata : undefined
  const rewardId = isTombstone && !isSystem ? undefined : twitchMetadata?.rewardId
  const mentionMatcher = useMemo(() => createMentionMatcher(props.accounts ?? []), [props.accounts])
  const isSelfPing =
    props.highlighted ?? (props.selfPingEnabled === true && mentionMatcher(message))
  const { onModerate } = props
  const handleModeration = useCallback(
    (action: ChatModerationAction) => {
      onModerate?.(message, action)
    },
    [message, onModerate],
  )
  // Sanctioned rows keep the rail: a left drag unbans, a right drag changes the sanction.
  const canModerateMessage =
    Boolean(props.onModerate) &&
    (message.platform === 'twitch' || message.platform === 'kick') &&
    !isSystem &&
    Boolean(message.id) &&
    Boolean(message.author.id)
  const moderationRail =
    props.canModerate &&
    canModerateMessage &&
    (message.platform === 'twitch' || message.platform === 'kick') ? (
      <MessageModerationRail
        disabled={props.moderationPending}
        platform={message.platform}
        messageDeleted={isTombstone}
        rowHovered={hovered}
        onModerate={handleModeration}
      />
    ) : (
      props.renderModerationRail?.(hovered)
    )
  const moderationButtons =
    props.moderationButtons?.length &&
    canModerateMessage &&
    (message.platform === 'twitch' || message.platform === 'kick') ? (
      <MessageModerationButtons
        buttons={props.moderationButtons}
        platform={message.platform}
        fontSize={fontSize}
        messageId={message.id}
        messageDeleted={isTombstone}
        disabled={props.moderationPending}
        marginRight={props.chatTheme === 'compact' ? 5 : 0}
        onModerate={handleModeration}
      />
    ) : null

  const copyMessage = () => {
    void backend.api
      .copyText({ text: message.text })
      .then(() => {
        setCopySuccess(true)
        if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current)
        copyTimerRef.current = setTimeout(() => {
          copyTimerRef.current = null
          setCopySuccess(false)
        }, 1500)
      })
      .catch(() => undefined)
  }

  const openUserCard = () => {
    props.onOpenUserCard?.({
      platform: message.platform,
      platformUserId: message.author.id,
      messageId: message.id,
      channelId: message.channelId,
      channelSlug: props.channelSlug,
      displayName: message.author.displayName,
      username: message.author.username,
      avatarUrl: avatarUrlFor(message),
      color: message.author.color,
      currentAlias: props.alias,
      badges: message.author.badges,
    })
  }

  const onReply = props.onReply
  const replyOnRowDoubleClick =
    props.replyOnDoubleClick && onReply && !isTombstone
      ? (event: EventPayload) => {
          if (isMessageRowDoubleClick(event)) onReply(message)
        }
      : undefined
  const onMentionAuthor = props.onMentionAuthor
  const mentionAuthor = onMentionAuthor ? () => onMentionAuthor(message) : undefined

  // Platform name colors are user-picked — lift them to 4.5:1 on our bg.
  const authorColor = message.author.color ? readableOn(message.author.color, theme.bg) : theme.text
  const authorName = formatChatAuthorName(message.author, props.usernameDisplayMode, props.alias)
  const mentionChip =
    chipEnabled && chipMentionUsername ? (
      <ChatMessageMentionChip
        messageId={message.id}
        platform={message.platform}
        username={chipMentionUsername}
        size={compactAvatarSize(fontSize)}
      />
    ) : null

  if (props.hiddenLabel && !ignoredRevealed)
    return (
      <div
        testId="ignored-message"
        onClick={() => setIgnoredRevealed(true)}
        style={{
          paddingTop: 5,
          paddingBottom: 5,
          paddingLeft: 14,
          paddingRight: 14,
          cursor: 'pointer',
          backgroundColor: theme.fill,
          borderBottomWidth,
          borderColor: theme.divider,
        }}
      >
        <ChatText style={{ fontSize: Math.round(fontSize * 0.85), color: theme.text2 }}>
          {props.hiddenLabel}
        </ChatText>
      </div>
    )

  // ── System message ────────────────────────────────────────────────────────
  if (isSystem) {
    if (rewardId)
      return (
        <TwitchRewardNotice
          message={message}
          rewardId={rewardId}
          channelSlug={props.channelSlug}
          fontSize={fontSize}
          authorName={authorName}
          sourceLabel={sourceLabel}
          time={
            props.showTimestamp
              ? formatMessageTime(message.timestamp, props.timestampFormat)
              : undefined
          }
        />
      )

    const notice = message.metadata?.twitchNotice
    if (message.platform === 'twitch' && notice) {
      // Membership notices are single-line events: the feed chip belongs in the
      // row, not on a line of its own above it.
      const inlineSource = isTwitchMembershipNoticeKind(notice.kind) ? sourceLabel : null
      const row = (
        <TwitchChatNotice
          id={message.id}
          kind={notice.kind}
          fontSize={fontSize}
          summary={message.text}
          detail={notice.detail}
          sourceLabel={inlineSource}
          time={
            props.showTimestamp
              ? formatMessageTime(message.timestamp, props.timestampFormat)
              : undefined
          }
        />
      )
      return sourceLabel && !inlineSource ? (
        <div>
          <div style={{ paddingTop: 4, paddingLeft: 12 }}>{sourceLabel}</div>
          {row}
        </div>
      ) : (
        row
      )
    }

    const action = message.metadata?.sevenTvAction ?? legacySystemAction(message.text)
    const palette =
      action === 'added'
        ? {
            bg: 'rgba(74, 222, 128, 0.04)',
            iconBg: 'rgba(74, 222, 128, 0.15)',
            iconColor: '#4ade80',
            glyph: '+',
          }
        : action === 'removed'
          ? {
              bg: 'rgba(255, 80, 80, 0.05)',
              iconBg: 'rgba(255, 80, 80, 0.18)',
              iconColor: '#ff6060',
              glyph: '−',
            }
          : {
              bg: 'rgba(129, 140, 248, 0.06)',
              iconBg: 'rgba(129, 140, 248, 0.18)',
              iconColor: '#818cf8',
              glyph: '~',
            }

    return (
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          paddingTop: 3,
          paddingBottom: 3,
          paddingLeft: props.chatTheme === 'compact' ? 12 : 14,
          paddingRight: 14,
          backgroundColor: palette.bg,
          borderBottomWidth,
          borderColor: theme.divider,
          position: 'relative',
        }}
      >
        {props.showTimestamp ? (
          <EventTimestamp
            time={formatMessageTime(message.timestamp, props.timestampFormat)}
            fontSize={fontSize}
            testId={`chat-timestamp-${message.id}`}
          />
        ) : null}
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            flexGrow: 1,
            minWidth: 0,
          }}
        >
          {sourceLabel}
          <div
            style={{
              width: 17,
              height: 17,
              borderRadius: 9,
              backgroundColor: palette.iconBg,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              flexShrink: 0,
              userSelect: 'none',
            }}
          >
            <Text
              style={{ fontSize: 12, fontWeight: 800, color: palette.iconColor, lineHeight: 12 }}
            >
              {palette.glyph}
            </Text>
          </div>
          <div style={{ flexGrow: 1, minWidth: 0 }}>
            <MessageText
              message={message}
              fontSize={Math.round(fontSize * 0.88)}
              isSystem
              channelSlug={props.channelSlug}
              onOpenUserCard={props.onOpenUserCard}
            />
          </div>
        </div>
      </div>
    )
  }

  const FIRST_MESSAGE_BACKGROUND_OPACITY = 0.15

  const SELF_PING_BACKGROUND_FALLBACK = 'rgba(167, 139, 250, 0.15)'

  const isFirstMessage = message.metadata?.firstMessage === true

  let rowBackground: string | undefined

  if (isFirstMessage) {
    rowBackground = hexMix(semantic.firstMessageSofter, theme.bg, FIRST_MESSAGE_BACKGROUND_OPACITY)
  } else if (isSelfPing) {
    rowBackground = props.selfPingColor ?? SELF_PING_BACKGROUND_FALLBACK
  } else if (hovered) {
    rowBackground = theme.rowHover
  }

  const rowOpacity = props.moderationOutcome ? 0.48 : 1
  const announcement = twitchMetadata?.announcement
  const bits = isTombstone ? undefined : twitchMetadata?.bits
  const previews =
    props.showImagePreviews && !isTombstone ? <ChatImagePreviews message={message} /> : null

  // Platform stripe: one continuous hairline down the list (rows are flush),
  // so a run of same-platform messages reads as a single column.
  const platformStripe =
    props.showPlatformColorStripe !== false ? (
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

  // ── Compact (single wrapping line, Chatterino-like) ──────────────────────
  if (props.chatTheme === 'compact') {
    const tsSize = timestampSize(fontSize)
    const content = (
      <div
        onMouseDown={openMenuAtCursor}
        onClick={replyOnRowDoubleClick}
        onMouseEnter={() => setHoverSource('row', true)}
        onMouseLeave={() => setHoverSource('row', false)}
        style={{
          display: 'flex',
          flexDirection: 'column',
          paddingTop: 4,
          paddingBottom: 4,
          paddingLeft: 12,
          paddingRight: 12,
          position: 'relative',
          gap: 2,
          opacity: rowOpacity,
          backgroundColor: rowBackground,
          borderBottomWidth,
          borderColor: theme.divider,
        }}
      >
        {platformStripe}

        {message.reply && !isTombstone && !props.hideReplyPreview ? (
          <ReplyPreview
            message={message}
            fontSize={fontSize}
            usernameDisplayMode={props.usernameDisplayMode}
            onOpenThread={props.onOpenThread}
          />
        ) : null}

        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            flexWrap: 'wrap',
            alignItems: 'center',
            // No columnGap: word tokens carry their own trailing spaces, and
            // structural elements use explicit margins (same as the Vue CSS).
            rowGap: 2,
          }}
        >
          {props.showTimestamp ? (
            <ChatText
              testId={`chat-timestamp-${message.id}`}
              style={{
                fontSize: tsSize,
                color: theme.text2,
                whiteSpace: 'nowrap',
                flexShrink: 0,
                marginRight: 3,
              }}
            >
              {`${formatMessageTime(message.timestamp, props.timestampFormat)} `}
            </ChatText>
          ) : null}
          {sourceLabel}
          {moderationButtons}
          {props.showAvatar !== false ? (
            <div style={{ marginRight: 5, flexShrink: 0, display: 'flex' }}>
              <Avatar
                message={message}
                size={compactAvatarSize(fontSize)}
                visible={props.visible}
                label={authorName}
              />
            </div>
          ) : null}
          {props.showPlatformIcon ? (
            <div style={{ marginRight: 5, flexShrink: 0, display: 'flex' }}>
              <PlatformIcon platform={message.platform} size={platformIconSize(fontSize)} />
            </div>
          ) : null}
          {props.showBadges !== false && (message.author.badges?.length ?? 0) > 0 ? (
            <div style={{ marginRight: 5, flexShrink: 0, display: 'flex' }}>
              <BadgeList
                badges={message.author.badges ?? []}
                size={badgeSize(fontSize)}
                platform={message.platform}
              />
            </div>
          ) : null}
          {props.showBadges !== false && cosmetics?.badges.length ? (
            <CosmeticBadges badges={cosmetics.badges} size={badgeSize(fontSize)} marginRight={5} />
          ) : null}
          <CosmeticAuthorName
            name={authorName}
            paint={cosmetics?.paint}
            fontSize={fontSize}
            color={authorColor}
            onClick={openUserCard}
            onMention={mentionAuthor}
            testId={`chat-author-${message.platform}-${message.id}`}
          />
          {isFirstMessage ? (
            <BadgeComponent
              variant="warning"
              size="sm"
              style={{
                marginLeft: 4,
                fontSize: Math.round(fontSize * 0.7),
                textTransform: 'uppercase',
                letterSpacing: '0.4px',
                userSelect: 'none',
              }}
            >
              <FirstMessageLabel />
            </BadgeComponent>
          ) : null}
          <ChatText
            style={{
              color: theme.text,
              fontSize,
              lineHeight: Math.round(fontSize * 1.45),
            }}
          >
            {isAction ? ' ' : ': '}
          </ChatText>
          {mentionChip}
          <MessageTokens
            message={message}
            channelSlug={props.channelSlug}
            onOpenUserCard={props.onOpenUserCard}
            fontSize={fontSize}
            deleted={isTombstone}
            isAction={isAction}
            actionColor={isAction ? authorColor : undefined}
            mentionAvatarStyle={inlineMentionAvatarStyle}
          />
          {props.moderationOutcome ? (
            <ChatText
              style={{
                fontSize: Math.round(fontSize * 0.82),
                color: theme.text2,
                userSelect: 'none',
              }}
            >
              {props.moderationOutcome.label}
            </ChatText>
          ) : null}
          {!isTombstone && (hovered || menuState.open) ? (
            <HoverActions
              message={message}
              channelSlug={props.channelSlug}
              onOpenUserCard={openUserCard}
              onSearch={props.onSearch}
              menuOpen={menuState.open}
              menuPosition={menuState.open ? menuState.position : null}
              menuSelectedText={menuState.open ? menuState.selectedText : ''}
              onMenuClose={closeMenu}
              onMenuToggle={toggleMenuFromButton}
              rowHovered={hovered}
              onSourceHoverChange={setHoverSource}
              onReply={() => props.onReply?.(message)}
              onCopy={copyMessage}
              copySuccess={copySuccess}
              moreTitle={t('chatMessages.actions.moreActions')}
            />
          ) : null}
        </div>

        {/* Paint order = document order: the rail sits last so its fill and
            preview draw above the row content. */}
        {previews}
        {!isTombstone ? (
          <MessageTranslation message={message} channelId={props.channelSlug} fontSize={fontSize} />
        ) : null}
        {moderationRail}
      </div>
    )
    return wrapTwitchMessage(content, props, fontSize, announcement, bits, rewardId)
  }

  // ── Modern (default) ──────────────────────────────────────────────────────
  // The row is a column and the leading icon/avatar are absolute: the native
  // renderer reuses message bodies only under column ancestry, so a hover redraw
  // does not lay out every visible message again.
  const leading = modernLeading(
    fontSize,
    props.showPlatformIcon === true,
    props.showAvatar !== false,
  )
  const content = (
    <div
      onMouseDown={openMenuAtCursor}
      onClick={replyOnRowDoubleClick}
      onMouseEnter={() => setHoverSource('row', true)}
      onMouseLeave={() => setHoverSource('row', false)}
      style={{
        display: 'flex',
        flexDirection: 'column',
        paddingTop: MODERN_PADDING_Y,
        paddingBottom: MODERN_PADDING_Y,
        paddingLeft: leading.contentLeft,
        paddingRight: MODERN_PADDING_X,
        position: 'relative',
        opacity: rowOpacity,
        backgroundColor: rowBackground,
        borderBottomWidth,
        borderColor: theme.divider,
      }}
    >
      {platformStripe}

      {leading.icon ? (
        <div
          style={{
            position: 'absolute',
            left: leading.icon.left,
            top: leading.icon.top,
            opacity: 0.85,
            display: 'flex',
          }}
        >
          <PlatformIcon platform={message.platform} size={leading.icon.size} />
        </div>
      ) : null}

      {leading.avatar ? (
        <div style={{ position: 'absolute', left: leading.avatar.left, top: leading.avatar.top }}>
          <Avatar
            message={message}
            size={leading.avatar.size}
            visible={props.visible}
            label={authorName}
          />
        </div>
      ) : null}

      <div
        style={{
          minWidth: 0,
          minHeight: leading.minHeight,
          display: 'flex',
          flexDirection: 'column',
          gap: 2,
        }}
      >
        {message.reply && !isTombstone && !props.hideReplyPreview ? (
          <ReplyPreview
            message={message}
            fontSize={fontSize}
            usernameDisplayMode={props.usernameDisplayMode}
            onOpenThread={props.onOpenThread}
          />
        ) : null}

        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 5,
            flexWrap: 'wrap',
          }}
        >
          {sourceLabel}
          {moderationButtons}
          {props.showBadges !== false ? (
            <BadgeList
              badges={message.author.badges ?? []}
              size={badgeSize(fontSize)}
              platform={message.platform}
            />
          ) : null}
          {props.showBadges !== false && cosmetics?.badges.length ? (
            <CosmeticBadges badges={cosmetics.badges} size={badgeSize(fontSize)} />
          ) : null}
          <CosmeticAuthorName
            name={authorName}
            paint={cosmetics?.paint}
            fontSize={fontSize}
            color={authorColor}
            onClick={openUserCard}
            onMention={mentionAuthor}
            testId={`chat-author-${message.platform}-${message.id}`}
          />
          {mentionChip}
          {isFirstMessage ? (
            <BadgeComponent
              variant="warning"
              size="sm"
              style={{
                marginLeft: 4,
                fontSize: Math.round(fontSize * 0.7),
                textTransform: 'uppercase',
                letterSpacing: '0.4px',
                userSelect: 'none',
              }}
            >
              <FirstMessageLabel />
            </BadgeComponent>
          ) : null}
          {props.showTimestamp ? (
            <ChatText
              style={{
                fontSize: timestampSize(fontSize),
                color: theme.text2,
                marginLeft: 2,
              }}
            >
              {` ${formatMessageTime(message.timestamp, props.timestampFormat)}`}
            </ChatText>
          ) : null}
          {!isTombstone && (hovered || menuState.open) ? (
            <HoverActions
              message={message}
              channelSlug={props.channelSlug}
              onOpenUserCard={openUserCard}
              onSearch={props.onSearch}
              menuOpen={menuState.open}
              menuPosition={menuState.open ? menuState.position : null}
              menuSelectedText={menuState.open ? menuState.selectedText : ''}
              onMenuClose={closeMenu}
              onMenuToggle={toggleMenuFromButton}
              rowHovered={hovered}
              onSourceHoverChange={setHoverSource}
              onReply={() => props.onReply?.(message)}
              onCopy={copyMessage}
              copySuccess={copySuccess}
              moreTitle={t('chatMessages.actions.moreActions')}
            />
          ) : null}
        </div>

        <MessageText
          message={message}
          channelSlug={props.channelSlug}
          onOpenUserCard={props.onOpenUserCard}
          fontSize={fontSize}
          deleted={isTombstone}
          isAction={isAction}
          actionColor={isAction ? authorColor : undefined}
          mentionAvatarStyle={inlineMentionAvatarStyle}
        />
        {previews}
        {!isTombstone ? (
          <MessageTranslation message={message} channelId={props.channelSlug} fontSize={fontSize} />
        ) : null}

        {props.moderationOutcome ? (
          <ChatText
            style={{
              fontSize: Math.round(fontSize * 0.82),
              color: theme.text2,
              marginLeft: 4,
              userSelect: 'none',
            }}
          >
            {props.moderationOutcome.label}
          </ChatText>
        ) : null}
      </div>

      {/* Paint order = document order: the rail sits last so its fill and
          preview draw above the row content. */}
      {moderationRail}
    </div>
  )
  return wrapTwitchMessage(content, props, fontSize, announcement, bits, rewardId)
})

export const ChatMessage = memo(function ChatMessage(props: ChatMessageProps) {
  return (
    <ImageLoadingContext.Provider value={props.visible !== false}>
      <ChatMessageContent {...props} />
    </ImageLoadingContext.Provider>
  )
})

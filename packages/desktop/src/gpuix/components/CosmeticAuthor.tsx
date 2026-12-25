import { useGpuix } from '@gpuix/react'
import type { NormalizedChatMessage } from '@twirchat/shared/types'
import { useContext, useSyncExternalStore } from 'react'

import { t } from '../../i18n'
import type { CosmeticPaint } from '../../services/cosmetic-paint'
import type { UserCosmetics } from '../../services/cosmetics'
import {
  PAINT_GLYPH_HORIZONTAL_PADDING,
  PAINT_GLYPH_VERTICAL_PADDING,
} from '../../services/paint-renderer'
import type { EmotePreferences } from '../../services/provider-emotes'
import { usePaintImage, useUserCosmetics } from '../hooks/use-cosmetics'
import { claimMessageRowClick, claimMessageRowContextMenu } from '../message-row-click'
import { emotePreferencesStore } from '../state/emote-preferences'
import { useChatFont } from '../theme/context'
import { ChatPaneRenderContext } from './chat-render-context'
import { BadgeTooltip } from './ui/Badges/BadgeTooltip'
import { RemoteImage } from './ui/Images/RemoteImage'
import { ChatText } from './ui/Texts/Text'

const NOOP_SUBSCRIBE = () => () => {}

function useEmotePreferencesFromPane(): EmotePreferences {
  const pane = useContext(ChatPaneRenderContext)
  return useSyncExternalStore(
    pane ? NOOP_SUBSCRIBE : emotePreferencesStore.subscribe,
    () => pane?.emotePreferences ?? emotePreferencesStore.get().value,
    () => pane?.emotePreferences ?? emotePreferencesStore.get().value,
  )
}

export function useAuthorCosmetics(message: NormalizedChatMessage, visible = true) {
  const preferences = useEmotePreferencesFromPane()
  const configured =
    preferences.badges ||
    preferences.paints ||
    (preferences.personal && preferences.enabled.seventv)
  return useUserCosmetics(
    message.platform,
    message.author.id,
    message.author.username,
    visible && configured && message.type !== 'system',
    preferences,
  )
}

export interface PaintedTextImageProps {
  image: { path: string; width: number; height: number }
  alt?: string
  opacity?: number
  /**
   * Optional tighter layout height (e.g. compact mention pill). Trims top and
   * bottom margins symmetrically so the cap-height stays vertically centered.
   */
  targetHeight?: number
}

/**
 * Renders a pre-rasterized 7TV paint image while pulling its transparent shadow
 * padding out of layout flow so adjacent badges and punctuation sit tight.
 */
export function PaintedTextImage({ image, alt, opacity, targetHeight }: PaintedTextImageProps) {
  const contentHeight = Math.max(0, image.height - 2 * PAINT_GLYPH_VERTICAL_PADDING)
  const extraTrim =
    targetHeight !== undefined && contentHeight > targetHeight
      ? Math.round(contentHeight - targetHeight)
      : 0
  const trimTop = Math.floor(extraTrim / 2)
  const trimBottom = extraTrim - trimTop
  return (
    <img
      alt={alt}
      src={image.path}
      style={{
        width: image.width,
        height: image.height,
        marginLeft: -PAINT_GLYPH_HORIZONTAL_PADDING,
        marginRight: -PAINT_GLYPH_HORIZONTAL_PADDING,
        marginTop: -(PAINT_GLYPH_VERTICAL_PADDING + trimTop),
        marginBottom: -(PAINT_GLYPH_VERTICAL_PADDING + trimBottom),
        pointerEvents: 'none',
        ...(opacity !== undefined ? { opacity } : {}),
      }}
    />
  )
}

export function CosmeticAuthorName({
  name,
  paint,
  fontSize,
  color,
  onClick,
  onMention,
  testId,
}: {
  name: string
  paint?: CosmeticPaint
  fontSize: number
  color: string
  onClick: () => void
  /** A secondary press types the author's mention into the pane composer. */
  onMention?: () => void
  testId?: string
}) {
  const font = useChatFont()
  const { renderer } = useGpuix()
  const enabled = useEmotePreferencesFromPane().paints
  const image = usePaintImage(name, enabled ? paint : undefined, fontSize, font)
  return (
    <div
      role="button"
      aria-label={t('misc.userCard.openFor', { name })}
      tabIndex={0}
      testId={testId}
      onMouseDown={(event) => {
        if (event.button !== 2 || !onMention) return
        claimMessageRowContextMenu(event)
        onMention()
      }}
      onClick={(event) => {
        if ((event.button ?? 0) !== 0 || event.isRightClick) return
        if (!claimMessageRowClick(event, { hasSelection: Boolean(renderer?.getSelectedText?.()) }))
          return
        onClick()
      }}
      onKeyDown={(event) => {
        if (event.key === 'enter' || event.key === 'space') {
          event.preventDefault()
          onClick()
        }
      }}
      style={{ display: 'flex', alignItems: 'center', cursor: 'pointer', flexShrink: 0 }}
    >
      {image ? (
        <PaintedTextImage alt={name} image={image} />
      ) : (
        <ChatText
          style={{
            fontSize,
            fontWeight: 700,
            color,
            cursor: 'pointer',
            lineHeight: Math.round(fontSize * 1.45),
          }}
        >
          {name}
        </ChatText>
      )}
    </div>
  )
}

export function CosmeticBadges({
  badges,
  size,
  marginRight,
}: {
  badges: UserCosmetics['badges']
  size: number
  marginRight?: number
}) {
  const enabled = useEmotePreferencesFromPane().badges
  if (!enabled || !badges.some((badge) => badge.imageUrl)) return null
  return (
    <div
      style={{ display: 'flex', flexDirection: 'row', gap: 3, alignItems: 'center', marginRight }}
    >
      {badges.map((badge) =>
        badge.imageUrl ? (
          <BadgeTooltip key={badge.id} badge={badge}>
            <RemoteImage
              url={badge.imageUrl}
              thumbnailSize={badge.type === 'twir' ? size : undefined}
              style={{ width: size, height: size, flexShrink: 0, pointerEvents: 'none' }}
            />
          </BadgeTooltip>
        ) : null,
      )}
    </div>
  )
}

import { Tooltip, TooltipContent, TooltipTrigger } from '@gpuix/react'
import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'
/**
 * Emote hover tooltip — port of EmoteTooltip.vue onto the GPUIX Tooltip
 * primitive: 64px preview, name, "View on 7TV" link.
 */
import type { Emote } from '@twirchat/shared/types'
import { useCallback, useEffect, useId, useState, type ReactNode } from 'react'

import { emoteProvider } from '../../../services/provider-emotes'
import { sanitizeDisplayText } from '../../../views/shared/utils/display-text'
import { useBackend } from '../../backend-context'
import { runUiTask } from '../../hooks/run-ui-task'
import { useT } from '../../hooks/use-translation'
import { PREFIX_MODIFIERS, SUFFIX_MODIFIERS, type EmoteModifier } from '../../message-tokens'
import { showNotice } from '../../state/app'
import {
  emotePreferencesStore,
  favoriteEntry,
  favoriteEmoteKey,
  loadEmotePreferences,
  toggleFavoriteEmote,
} from '../../state/emote-preferences'
import type { EmotePreviewGroup } from '../../state/emote-preview-group'
import { useStoreSelector } from '../../state/use-store'
import type { Theme } from '../../theme'
import { useFont } from '../../theme-context'
import { Icon } from './Icon'
import { RemoteImage } from './RemoteImage'

interface EmoteTooltipDetails {
  emote: Omit<Emote, 'positions'>
  alias?: string
  catalog: readonly EmoteCatalogEntry[]
  chatModifiers?: readonly EmoteModifier[]
  theme: Theme
}

export function EmoteTooltip({
  emote,
  alias,
  catalog,
  chatModifiers,
  children,
  theme,
}: EmoteTooltipDetails & { children: ReactNode }) {
  return (
    <Tooltip delayDuration={300}>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      {renderEmoteTooltipContent({ emote, alias, catalog, chatModifiers, theme })}
    </Tooltip>
  )
}

/** Picker previews coordinate through one group so rapid hover leaves one open. */
export function GroupedEmoteTooltip({
  previewGroup,
  children,
  ...details
}: EmoteTooltipDetails & { children: ReactNode; previewGroup: EmotePreviewGroup }) {
  const previewId = useId()
  const [open, setOpen] = useState(false)
  const close = useCallback(() => setOpen(false), [])
  useEffect(() => previewGroup.register(previewId, close), [close, previewGroup, previewId])
  const handleOpenChange = useCallback(
    (nextOpen: boolean) => {
      if (nextOpen) previewGroup.claim(previewId)
      else previewGroup.release(previewId)
      setOpen(nextOpen)
    },
    [previewGroup, previewId],
  )

  return (
    <Tooltip open={open} onOpenChange={handleOpenChange} delayDuration={300}>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      {renderEmoteTooltipContent(details)}
    </Tooltip>
  )
}

/** Shared surface, called directly so every chat emote does not add another fiber. */
function renderEmoteTooltipContent({
  emote,
  alias,
  catalog,
  chatModifiers,
  theme,
}: EmoteTooltipDetails) {
  return (
    <TooltipContent
      testId={`emote-tooltip-${alias ?? emote.name}`}
      role="tooltip"
      side="top"
      sideOffset={8}
      style={{
        backgroundColor: theme.popover,
        borderWidth: 1,
        borderColor: theme.dialogBorder,
        borderRadius: 10,
        padding: 12,
        minWidth: 140,
        boxShadow: {
          offsetX: 0,
          offsetY: 8,
          blurRadius: 32,
          spreadRadius: 0,
          color: '#00000080',
        },
      }}
    >
      <EmoteTooltipBody
        emote={emote}
        alias={alias}
        catalog={catalog}
        chatModifiers={chatModifiers}
        theme={theme}
      />
    </TooltipContent>
  )
}

/** Mounted only while the tooltip is open, so chat rows hold no per-emote subscriptions. */
function EmoteTooltipBody({
  emote,
  alias = emote.name,
  catalog,
  chatModifiers,
  theme,
}: EmoteTooltipDetails) {
  const backend = useBackend()
  const font = useFont()
  const { t } = useT()
  const entry = favoriteEntry(emote, alias, catalog)
  const provider = emoteProvider(entry)
  const url =
    provider === 'seventv'
      ? `https://7tv.app/emotes/${encodeURIComponent(emote.id)}`
      : provider === 'bttv'
        ? `https://betterttv.com/emotes/${encodeURIComponent(emote.id)}`
        : provider === 'ffz'
          ? `https://www.frankerfacez.com/emoticon/${encodeURIComponent(emote.id)}-${encodeURIComponent(entry.name)}`
          : emote.imageUrl
  const label = provider === 'seventv' ? '7TV' : provider === 'bttv' ? 'BetterTTV' : 'FrankerFaceZ'
  const favorite = useStoreSelector(emotePreferencesStore, (state) =>
    state.value.favorites.some((item) => favoriteEmoteKey(item) === favoriteEmoteKey(entry)),
  )
  useEffect(() => {
    runUiTask(loadEmotePreferences(backend.api))
  }, [backend])

  return (
    <div style={{ display: 'flex', flexDirection: 'row', gap: 10, alignItems: 'center' }}>
      <div
        style={{
          width: 64,
          height: 64,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          backgroundColor: theme.fill,
          borderRadius: 8,
          flexShrink: 0,
        }}
      >
        <RemoteImage url={emote.imageUrl} objectFit="contain" style={{ width: 56, height: 56 }} />
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
          <text style={{ fontSize: 13, fontWeight: 600, color: theme.text, fontFamily: font }}>
            {sanitizeDisplayText(entry.alias)}
          </text>
          {entry.alias !== entry.name ? (
            <text style={{ fontSize: 11, color: theme.text2, fontFamily: font }}>
              {t('misc.emote.originalName', { name: sanitizeDisplayText(entry.name) })}
            </text>
          ) : null}
        </div>
        {chatModifiers ? <EmoteModifierDetails modifiers={chatModifiers} theme={theme} /> : null}
        <div
          onClick={() => {
            if (/^https?:\/\//i.test(url)) runUiTask(backend.api.openExternalUrl({ url }))
          }}
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 4,
            cursor: 'pointer',
          }}
        >
          <Icon name="externalLink" size={12} color={theme.link} />
          <text style={{ fontSize: 12, color: theme.link, fontFamily: font }}>
            {provider === 'twitch'
              ? t('misc.emote.openImage')
              : t('misc.emote.viewOn', { provider: label })}
          </text>
        </div>
        <div
          tabIndex={0}
          onClick={() => {
            void toggleFavoriteEmote(backend.api, entry).catch((error: unknown) =>
              showNotice('error', error instanceof Error ? error.message : String(error)),
            )
          }}
          onKeyDown={(event) => {
            if (event.key === 'enter' || event.key === 'space') {
              event.preventDefault()
              void toggleFavoriteEmote(backend.api, entry).catch((error: unknown) =>
                showNotice('error', error instanceof Error ? error.message : String(error)),
              )
            }
          }}
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 4,
            cursor: 'pointer',
            paddingTop: 4,
          }}
        >
          <Icon name="star" size={12} color={favorite ? theme.warningText : theme.link} />
          <text style={{ fontSize: 12, color: theme.link, fontFamily: font }}>
            {favorite ? t('misc.emote.removeFavorite') : t('misc.emote.addFavorite')}
          </text>
        </div>
      </div>
    </div>
  )
}

function EmoteModifierDetails({
  modifiers,
  theme,
}: {
  modifiers: readonly EmoteModifier[]
  theme: Theme
}) {
  const font = useFont()
  const { t } = useT()
  const style = { fontSize: 11, color: theme.text2, fontFamily: font, maxWidth: 245 }
  const effects = [...new Set(modifiers)].map((modifier) => t(`misc.emote.effect.${modifier}`))

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
      {effects.length ? (
        <text style={style}>
          {t('misc.emote.appliedModifiers', { effects: effects.join(', ') })}
        </text>
      ) : null}
      <text style={style}>
        {t('misc.emote.prefixModifiers', { codes: Object.keys(PREFIX_MODIFIERS).join(' ') })}
      </text>
      <text style={style}>
        {t('misc.emote.suffixModifiers', { codes: Object.keys(SUFFIX_MODIFIERS).join(' ') })}
      </text>
    </div>
  )
}

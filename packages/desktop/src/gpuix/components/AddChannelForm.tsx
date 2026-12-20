/**
 * Add-channel form — port of AddChannelForm.vue (platform selector + slug
 * input + confirm/cancel). Used inside empty panels and the add modal.
 */

import type { PublicInstance } from '@gpuix/react'
import type { Platform } from '@twirchat/shared/types'
import { useRef, useState, type Ref } from 'react'

import type { PluginTransportInfo } from '../../plugins/api'
import { parseChannelUrl, resolveChannelInputChange } from '../../services/channel-url'
import { sanitizeDisplayText } from '../../views/shared/utils/display-text'
import {
  isPluginPlatform,
  type PluginPlatform,
  type WatchedPlatform,
} from '../../watched-channels/plugin-channel-types'
import { useBackend, useBackendEvent } from '../backend-context'
import { usePopupHotkeys } from '../hooks/use-popup-hotkeys'
import { useT } from '../hooks/use-translation'
import { platformIconNames } from '../icons'
import { PLATFORM_INFO, PLATFORM_ORDER, PlatformId } from '../platforms'
import { useTextInputFocusTracking } from '../state/focus'
import { platformColor, withAlpha } from '../theme'
import { useTheme } from '../theme/context'
import { Icon } from './ui/Icons/Icon'
import { Text } from './ui/Texts/Text'

const noPluginTransports: readonly PluginTransportInfo[] = []
const PLATFORM_IDS: Record<Platform, PlatformId> = {
  twitch: PlatformId.Twitch,
  kick: PlatformId.Kick,
  youtube: PlatformId.YouTube,
  vkplay: PlatformId.VkPlay,
}

export function AddChannelForm({
  cancelable,
  autoFocus = true,
  popup = false,
  popupContextId,
  confirmLabel,
  inputRef,
  onFocus,
  onConfirm,
  onCancel,
}: {
  cancelable?: boolean
  autoFocus?: boolean
  popup?: boolean
  popupContextId?: string
  confirmLabel?: string
  inputRef?: Ref<PublicInstance>
  onFocus?: () => void
  onConfirm: (platform: WatchedPlatform, channelSlug: string) => void
  onCancel?: () => void
}) {
  const theme = useTheme()
  const { t } = useT()
  const { api, plugins } = useBackend()
  const readTransports = () => (plugins ? api.getPluginTransports() : noPluginTransports)
  const [transports, setTransports] = useState(readTransports)
  useBackendEvent('plugins_changed', () => setTransports(readTransports()))
  const [platform, setPlatform] = useState<PlatformId | PluginPlatform>(PlatformId.Twitch)
  const transport = transports.find((item) => item.platform === platform)
  const unavailable = isPluginPlatform(platform) && !transport
  const [slug, setSlug] = useState('')
  const lastInputRef = useRef('')
  const [inputFocused, setInputFocused] = useState(false)
  const inputFocus = useTextInputFocusTracking(setInputFocused)

  const canConfirm = !unavailable && Boolean(slug.trim())
  const placeholder = transport
    ? t('app.addChannel.pluginPlaceholder', { name: sanitizeDisplayText(transport.name) })
    : isPluginPlatform(platform)
      ? t('app.addChannel.selectPlatform')
      : t(PLATFORM_INFO[platform].placeholderKey)

  const handleSlugChange = (nextValue: string) => {
    const resolved = resolveChannelInputChange(lastInputRef.current, nextValue)
    lastInputRef.current = resolved.value
    if (resolved.platform) setPlatform(PLATFORM_IDS[resolved.platform])
    setSlug(resolved.value)
  }

  const confirm = () => {
    if (!canConfirm) return
    const parsed = parseChannelUrl(slug)
    const targetPlatform = parsed ? PLATFORM_IDS[parsed.platform] : platform
    const trimmed = parsed
      ? parsed.channelSlug
      : targetPlatform === PlatformId.YouTube || isPluginPlatform(targetPlatform)
        ? slug.trim()
        : slug.trim().toLowerCase()
    onConfirm(targetPlatform, trimmed)
    lastInputRef.current = ''
    setSlug('')
  }

  usePopupHotkeys(
    'add-channel',
    { accept: canConfirm ? confirm : null, reject: onCancel ?? null },
    popup,
    popupContextId,
  )

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14, width: '100%' }}>
      <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
        {PLATFORM_ORDER.map((p) => {
          const active = platform === p
          const color = platformColor(p)
          return (
            <div
              key={p}
              testId={`add-platform-${p}`}
              tabIndex={0}
              role="radio"
              aria-checked={active}
              onClick={() => setPlatform(p)}
              onKeyDown={(event) => {
                if (event.key === 'enter' || event.key === 'space') {
                  event.preventDefault()
                  event.stopPropagation()
                  setPlatform(p)
                }
              }}
              style={{
                flexGrow: 1,
                display: 'flex',
                flexDirection: 'row',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 6,
                paddingTop: 7,
                paddingBottom: 7,
                paddingLeft: 12,
                paddingRight: 12,
                borderRadius: 8,
                borderWidth: 1,
                borderColor: active ? withAlpha(color, 0.45) : theme.hairline,
                backgroundColor: active ? withAlpha(color, 0.15) : theme.fill,
                cursor: 'pointer',
                userSelect: 'none',
                hover: active ? undefined : { backgroundColor: theme.fillHover },
                focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
              }}
            >
              <div
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  width: 20,
                  height: 30,
                }}
              >
                <Icon
                  name={platformIconNames[p]!}
                  size={20}
                  color={color ?? platformColor(platform)}
                />
              </div>
            </div>
          )
        })}
      </div>
      {transports.length > 0 ? (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <Text style={{ fontSize: 11, color: theme.text2 }}>
            {t('app.addChannel.pluginPlatforms')}
          </Text>
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: 3,
              maxHeight: 100,
              overflowY: 'scroll',
            }}
          >
            {transports.map((item) => {
              const active = platform === item.platform
              return (
                <div
                  key={item.platform}
                  testId={`add-platform-${item.platform}`}
                  tabIndex={0}
                  aria-label={t('app.addChannel.usePlugin', {
                    name: sanitizeDisplayText(item.name),
                  })}
                  onClick={() => setPlatform(item.platform)}
                  onKeyDown={(event) => {
                    if (event.key === 'enter' || event.key === 'space') {
                      event.preventDefault()
                      event.stopPropagation()
                      setPlatform(item.platform)
                    }
                  }}
                  style={{
                    padding: 5,
                    borderRadius: 5,
                    backgroundColor: active ? theme.fillHover : theme.fill,
                    cursor: 'pointer',
                    hover: { backgroundColor: theme.fillHover },
                    focusVisible: { outlineWidth: 1, outlineColor: theme.link },
                  }}
                >
                  <Text style={{ fontSize: 12, color: active ? theme.link : theme.text }}>
                    {sanitizeDisplayText(item.name)}
                  </Text>
                </div>
              )
            })}
          </div>
        </div>
      ) : null}

      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'stretch',
          gap: 8,
          backgroundColor: theme.surface2,
          borderWidth: 1,
          borderColor: inputFocused ? withAlpha(theme.accent.primary, 0.5) : theme.border,
          borderRadius: 8,
          overflow: 'hidden',
          paddingLeft: 12,
        }}
      >
        <input
          ref={inputRef}
          testId="add-channel-input"
          autoFocus={autoFocus}
          value={slug}
          placeholder={placeholder}
          onChange={(event) => handleSlugChange(event.value ?? '')}
          onSubmit={confirm}
          {...inputFocus}
          onFocus={() => {
            inputFocus.onFocus()
            onFocus?.()
          }}
          onKeyDown={(event) => {
            if (event.key === 'escape') onCancel?.()
          }}
          theme={{ caret: theme.accent.primary }}
          style={{ flexGrow: 1, minWidth: 0, fontSize: 13, color: theme.text, alignSelf: 'center' }}
        />
        <div
          testId="add-channel-confirm"
          tabIndex={canConfirm ? 0 : undefined}
          onClick={confirm}
          onKeyDown={(event) => {
            if (event.key === 'enter' || event.key === 'space') {
              event.preventDefault()
              event.stopPropagation()
              confirm()
            }
          }}
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            paddingTop: 8,
            paddingBottom: 8,
            paddingLeft: 16,
            paddingRight: 16,
            borderTopRightRadius: 7,
            borderBottomRightRadius: 7,
            backgroundColor: theme.accent.deep,
            cursor: canConfirm ? 'pointer' : 'default',
            opacity: canConfirm ? 1 : 0.4,
            hover: { backgroundColor: canConfirm ? theme.accent.deepHover : theme.accent.deep },
            focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
          }}
        >
          <Text style={{ fontSize: 13, fontWeight: 600, color: theme.accent.onDeep }}>
            {confirmLabel ?? t('common.add')}
          </Text>
        </div>
      </div>

      {platform === PlatformId.YouTube ? (
        <Text
          style={{
            fontSize: 12,
            paddingLeft: 4,
            color: theme.text2,
          }}
        >
          {t('app.addChannel.youtubeHint')}
        </Text>
      ) : null}
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          gap: 8,
          justifyContent: 'flex-end',
        }}
      >
        {cancelable ? (
          <div
            tabIndex={0}
            onClick={onCancel}
            onKeyDown={(event) => {
              if (event.key === 'enter' || event.key === 'space') {
                event.preventDefault()
                event.stopPropagation()
                onCancel?.()
              }
            }}
            style={{
              paddingTop: 7,
              paddingBottom: 7,
              paddingLeft: 14,
              paddingRight: 14,
              borderRadius: 8,
              borderWidth: 1,
              borderColor: theme.hairline,
              cursor: 'pointer',
              hover: { backgroundColor: theme.fillHover },
              focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
            }}
          >
            <Text style={{ fontSize: 13, fontWeight: 500, color: theme.text2 }}>
              {t('common.cancel')}
            </Text>
          </div>
        ) : null}
      </div>
    </div>
  )
}

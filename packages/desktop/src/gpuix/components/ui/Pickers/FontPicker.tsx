import { useGpuixRequired, useWindowSize, type PublicInstance } from '@gpuix/react'
import { CHAT_FONT_INHERIT } from '@twirchat/shared/types'
import { useEffect, useMemo, useRef, useState } from 'react'

import { type MessageKey } from '../../../../i18n'
import { useBackend } from '../../../backend-context'
import {
  buildFontOptions,
  dedupeSystemFonts,
  fontSettingKind,
  fontSettingLabel,
  isSameFontSetting,
  type FontOption,
  type FontOptionKind,
  type FontPickerFilter,
  type FontPickerMode,
} from '../../../font-picker'
import { runUiTask } from '../../../hooks/run-ui-task'
import { usePopupHotkeys } from '../../../hooks/use-popup-hotkeys'
import { useT } from '../../../hooks/use-translation'
import { useTextInputFocusTracking } from '../../../state/focus'
import { loadSystemFonts, systemFontsStore } from '../../../state/system-fonts'
import { useStore } from '../../../state/use-store'
import { chatFontFamily, fontFamily, scaleUiFontSize, withAlpha } from '../../../theme'
import { useAppFontSize, useTheme } from '../../../theme/context'
import { Icon } from '../Icons/Icon'
import { Modal } from '../Modals/Modal'
import { Text } from '../Texts/Text'

export interface FontPickerProps {
  readonly mode: FontPickerMode
  readonly value: string
  readonly appFontValue?: string
  readonly onChange: (value: string) => void
  readonly testId?: string
  readonly fullWidth?: boolean
  readonly showResetButton?: boolean
  /** Override modal open behavior when rendering FontPickerModal as a sibling of a parent Modal. */
  readonly onOpenRequest?: () => void
}

const FONT_TAG_KEY = {
  inherit: 'settings.appearance.font.tag.inherit',
  bundled: 'settings.appearance.font.tag.bundled',
  default: 'settings.appearance.font.tag.default',
  custom: 'settings.appearance.font.tag.custom',
  system: 'settings.appearance.font.tag.system',
} satisfies Record<FontOptionKind, MessageKey>

function FontKindTag({ kind, active = false }: { kind: FontOptionKind; active?: boolean }) {
  const theme = useTheme()
  const { t } = useT()
  const label = t(FONT_TAG_KEY[kind])
  const highlighted = active || kind === 'bundled' || kind === 'inherit'
  return (
    <div
      style={{
        paddingTop: 2,
        paddingBottom: 2,
        paddingLeft: 6,
        paddingRight: 6,
        borderRadius: 999,
        backgroundColor: highlighted ? theme.accent.tint12 : theme.fill,
        borderWidth: 1,
        borderColor: highlighted ? withAlpha(theme.accent.primary, 0.3) : theme.hairline,
        flexShrink: 0,
        pointerEvents: 'none',
        userSelect: 'none',
      }}
    >
      <Text
        style={{
          fontSize: 10,
          fontWeight: 600,
          color: highlighted ? theme.accent.primary : theme.text2,
          whiteSpace: 'nowrap',
          pointerEvents: 'none',
          userSelect: 'none',
        }}
      >
        {label}
      </Text>
    </div>
  )
}

function FontPreviewSpecimen({
  mode,
  option,
}: {
  mode: FontPickerMode
  option: FontOption | undefined
}) {
  const theme = useTheme()
  const appFontSize = useAppFontSize()
  const { t } = useT()
  const previewFamily = option?.previewFamily
  const fontStyle = previewFamily ? { fontFamily: previewFamily } : {}

  return (
    <div
      testId="font-picker-preview"
      style={{
        paddingTop: 10,
        paddingBottom: 10,
        paddingLeft: 12,
        paddingRight: 12,
        borderRadius: 10,
        backgroundColor: theme.surface,
        borderWidth: 1,
        borderColor: theme.border,
        display: 'flex',
        flexDirection: 'column',
        gap: 6,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
        }}
      >
        <Text style={{ fontSize: 10, fontWeight: 700, color: theme.text2 }}>
          {t('settings.appearance.font.picker.previewLabel').toUpperCase()}
        </Text>
        {option ? (
          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 6 }}>
            <Text style={{ fontSize: 11, fontWeight: 600, color: theme.text }}>{option.label}</Text>
            <FontKindTag kind={option.kind} />
          </div>
        ) : null}
      </div>

      {mode === 'chat' ? (
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            flexWrap: 'wrap',
            alignItems: 'center',
            gap: 4,
            paddingTop: 6,
            paddingBottom: 6,
            paddingLeft: 8,
            paddingRight: 8,
            borderRadius: 7,
            backgroundColor: theme.bg,
            borderWidth: 1,
            borderColor: theme.divider,
          }}
        >
          <text style={{ ...fontStyle, fontSize: 11, color: theme.text2 }}>21:42</text>
          <div
            style={{
              paddingLeft: 4,
              paddingRight: 4,
              paddingTop: 1,
              paddingBottom: 1,
              borderRadius: 3,
              backgroundColor: theme.fillHover,
            }}
          >
            <text style={{ ...fontStyle, fontSize: 10, fontWeight: 700, color: theme.text }}>
              MOD
            </text>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center' }}>
            <text style={{ ...fontStyle, fontSize: 13, fontWeight: 700, color: '#53fc18' }}>
              pixelpanda
            </text>
            <text style={{ ...fontStyle, fontSize: 13, color: theme.text }}>:</text>
          </div>
          <text style={{ ...fontStyle, fontSize: 13, color: theme.text, flexShrink: 1 }}>
            {t('settings.appearance.font.picker.previewChatMessage')}
          </text>
        </div>
      ) : (
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 2,
            paddingTop: 6,
            paddingBottom: 6,
            paddingLeft: 8,
            paddingRight: 8,
            borderRadius: 7,
            backgroundColor: theme.bg,
            borderWidth: 1,
            borderColor: theme.divider,
          }}
        >
          <text
            style={{
              ...fontStyle,
              fontSize: scaleUiFontSize(14, appFontSize),
              fontWeight: 700,
              color: theme.text,
            }}
          >
            {t('settings.appearance.font.picker.previewAppTitle')}
          </text>
          <text
            style={{
              ...fontStyle,
              fontSize: scaleUiFontSize(12, appFontSize),
              color: theme.text2,
            }}
          >
            {t('settings.appearance.font.picker.previewAppBody')}
          </text>
        </div>
      )}
    </div>
  )
}

export function FontPickerModal({
  mode,
  value,
  appFontValue,
  onSelect,
  onClose,
}: {
  mode: FontPickerMode
  value: string
  appFontValue?: string
  onSelect: (value: string) => void
  onClose: () => void
}) {
  const theme = useTheme()
  const backend = useBackend()
  const renderer = useGpuixRequired()
  const windowSize = useWindowSize()
  const { t } = useT()
  const systemState = useStore(systemFontsStore)
  const listHeight = Math.max(120, Math.min(264, windowSize.height - 320))
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<FontPickerFilter>('all')
  const [highlightedIndex, setHighlightedIndex] = useState<number | null>(null)
  const listRef = useRef<PublicInstance | null>(null)
  const searchFocus = useTextInputFocusTracking()

  useEffect(() => {
    runUiTask(loadSystemFonts(backend.api))
  }, [backend])

  const labels = useMemo(
    () => ({
      inter: t('settings.appearance.font.inter'),
      manrope: t('settings.appearance.font.manrope'),
      systemDefault: t('settings.appearance.font.systemDefault'),
      sameAsApp: t('settings.appearance.font.sameAsApp'),
      sameAsAppDetail: (font: string) => t('settings.appearance.font.sameAsAppDetail', { font }),
    }),
    [t],
  )

  const systemCount = useMemo(
    () => dedupeSystemFonts(systemState.fonts).length,
    [systemState.fonts],
  )

  const options = useMemo(
    () =>
      buildFontOptions({
        mode,
        value,
        appFontValue,
        systemFonts: systemState.fonts,
        filter,
        query,
        labels,
      }),
    [mode, value, appFontValue, systemState.fonts, filter, query, labels],
  )

  const selectedOptionIndex = useMemo(
    () => options.findIndex((option) => isSameFontSetting(option.value, value)),
    [options, value],
  )

  const initializedScrollRef = useRef(false)
  useEffect(() => {
    if (initializedScrollRef.current || selectedOptionIndex < 0) return undefined
    initializedScrollRef.current = true
    const timer = setTimeout(() => {
      if (listRef.current && selectedOptionIndex > 0) {
        renderer.scrollToItem?.(listRef.current.id, Math.max(0, selectedOptionIndex - 2))
      }
    }, 0)
    return () => clearTimeout(timer)
  }, [renderer, selectedOptionIndex])

  const fallbackIndex = selectedOptionIndex >= 0 ? selectedOptionIndex : 0
  const activeIndex = Math.min(highlightedIndex ?? fallbackIndex, Math.max(0, options.length - 1))
  const previewOption = options[activeIndex] ?? options[0]

  const pick = (option: FontOption | undefined) => {
    if (!option) return
    onSelect(option.value)
    onClose()
  }

  const moveHighlight = (delta: number) => {
    if (options.length === 0) return
    const next = Math.max(0, Math.min(options.length - 1, activeIndex + delta))
    setHighlightedIndex(next)
    if (listRef.current) renderer.scrollToItem?.(listRef.current.id, next)
  }

  const popupContextId = usePopupHotkeys(`font-picker-${mode}`, {
    accept: options[activeIndex] ? () => pick(options[activeIndex]) : null,
    reject: onClose,
  })

  const filterOptions: ReadonlyArray<{
    readonly id: FontPickerFilter
    readonly label: string
  }> = [
    { id: 'all', label: t('settings.appearance.font.picker.filterAll') },
    { id: 'bundled', label: t('settings.appearance.font.picker.filterBundled') },
    {
      id: 'system',
      label:
        systemCount > 0
          ? `${t('settings.appearance.font.picker.filterSystem')} (${systemCount})`
          : t('settings.appearance.font.picker.filterSystem'),
    },
  ]

  return (
    <Modal hotkeyContextId={popupContextId} width={480} onClose={onClose}>
      <div
        testId={`font-picker-modal-${mode}`}
        style={{
          display: 'flex',
          flexDirection: 'column',
          maxHeight: Math.max(320, Math.min(580, Math.round(windowSize.height * 0.85))),
          minHeight: 0,
        }}
      >
        {/* Header */}
        <div
          style={{
            paddingTop: 14,
            paddingBottom: 12,
            paddingLeft: 16,
            paddingRight: 16,
            borderBottomWidth: 1,
            borderColor: theme.border,
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 10,
            flexShrink: 0,
          }}
        >
          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 10 }}>
            <div
              style={{
                width: 30,
                height: 30,
                borderRadius: 8,
                backgroundColor: theme.accent.tint12,
                borderWidth: 1,
                borderColor: withAlpha(theme.accent.primary, 0.3),
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                flexShrink: 0,
              }}
            >
              <Icon name="type" size={15} color={theme.accent.primary} />
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
              <Text style={{ fontSize: 15, fontWeight: 700, color: theme.text }}>
                {mode === 'chat'
                  ? t('settings.appearance.font.picker.chatTitle')
                  : t('settings.appearance.font.picker.appTitle')}
              </Text>
              <Text style={{ fontSize: 11, color: theme.text2 }}>
                {t('settings.appearance.font.picker.subtitle')}
              </Text>
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 4 }}>
            <div
              testId="font-picker-refresh"
              role="button"
              aria-label={t('settings.appearance.font.picker.refresh')}
              tabIndex={0}
              onClick={() => runUiTask(loadSystemFonts(backend.api, { refresh: true }))}
              onKeyDown={(event) => {
                if (event.key === 'enter' || event.key === 'space') {
                  event.preventDefault()
                  runUiTask(loadSystemFonts(backend.api, { refresh: true }))
                }
              }}
              style={{
                width: 28,
                height: 28,
                borderRadius: 7,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                cursor: 'pointer',
                hover: { backgroundColor: theme.fillHover },
              }}
            >
              <Icon name="refresh" size={14} color={theme.text2} />
            </div>
            <div
              testId="font-picker-close"
              role="button"
              aria-label={t('settings.appearance.font.picker.close')}
              tabIndex={0}
              onClick={onClose}
              onKeyDown={(event) => {
                if (event.key === 'enter' || event.key === 'space') {
                  event.preventDefault()
                  onClose()
                }
              }}
              style={{
                width: 28,
                height: 28,
                borderRadius: 7,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                cursor: 'pointer',
                hover: { backgroundColor: theme.fillHover },
              }}
            >
              <Icon name="close" size={16} color={theme.text2} />
            </div>
          </div>
        </div>

        {/* Search + filters + preview */}
        <div
          style={{
            paddingTop: 12,
            paddingBottom: 10,
            paddingLeft: 16,
            paddingRight: 16,
            display: 'flex',
            flexDirection: 'column',
            gap: 10,
            borderBottomWidth: 1,
            borderColor: theme.border,
            flexShrink: 0,
          }}
        >
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 8,
              paddingTop: 7,
              paddingBottom: 7,
              paddingLeft: 10,
              paddingRight: 10,
              borderRadius: 8,
              backgroundColor: theme.surface2,
              borderWidth: 1,
              borderColor: theme.border,
            }}
          >
            <Icon name="search" size={14} color={theme.text2} />
            <input
              autoFocus
              testId="font-picker-search"
              value={query}
              placeholder={t('settings.appearance.font.picker.searchPlaceholder')}
              onChange={(event) => {
                setQuery(event.value ?? '')
                setHighlightedIndex(0)
                if (listRef.current) renderer.scrollToItem?.(listRef.current.id, 0)
              }}
              {...searchFocus}
              onKeyDown={(event) => {
                if (event.key === 'down') {
                  event.preventDefault()
                  event.stopPropagation()
                  moveHighlight(1)
                } else if (event.key === 'up') {
                  event.preventDefault()
                  event.stopPropagation()
                  moveHighlight(-1)
                } else if (event.key === 'escape') {
                  event.preventDefault()
                  event.stopPropagation()
                  onClose()
                }
              }}
              onSubmit={() => pick(options[activeIndex])}
              theme={{ caret: theme.accent.primary }}
              style={{ flexGrow: 1, minWidth: 0, fontSize: 13, color: theme.text }}
            />
            {query ? (
              <div
                testId="font-picker-search-clear"
                role="button"
                tabIndex={0}
                onClick={() => {
                  setQuery('')
                  setHighlightedIndex(0)
                }}
                style={{
                  width: 18,
                  height: 18,
                  borderRadius: 9,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  cursor: 'pointer',
                  hover: { backgroundColor: theme.fillHover },
                }}
              >
                <Icon name="close" size={12} color={theme.text2} />
              </div>
            ) : null}
          </div>

          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
            }}
          >
            <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 6 }}>
              {filterOptions.map((item) => {
                const active = filter === item.id
                return (
                  <div
                    key={item.id}
                    testId={`font-picker-filter-${item.id}`}
                    role="button"
                    aria-pressed={active}
                    tabIndex={0}
                    onClick={() => {
                      setFilter(item.id)
                      setHighlightedIndex(0)
                      if (listRef.current) renderer.scrollToItem?.(listRef.current.id, 0)
                    }}
                    onKeyDown={(event) => {
                      if (event.key === 'enter' || event.key === 'space') {
                        event.preventDefault()
                        setFilter(item.id)
                        setHighlightedIndex(0)
                      }
                    }}
                    style={{
                      paddingTop: 4,
                      paddingBottom: 4,
                      paddingLeft: 10,
                      paddingRight: 10,
                      borderRadius: 14,
                      borderWidth: 1,
                      borderColor: active ? theme.accent.primary : theme.hairline,
                      backgroundColor: active ? theme.accent.tint15 : theme.fill,
                      cursor: 'pointer',
                      hover: {
                        backgroundColor: active ? theme.accent.tint20 : theme.fillHover,
                      },
                    }}
                  >
                    <Text
                      style={{
                        fontSize: 11,
                        fontWeight: active ? 600 : 500,
                        color: active ? theme.accent.primary : theme.text2,
                        pointerEvents: 'none',
                        userSelect: 'none',
                      }}
                    >
                      {item.label}
                    </Text>
                  </div>
                )
              })}
            </div>
            <Text style={{ fontSize: 11, color: theme.text2 }}>
              {systemState.status === 'loading'
                ? t('settings.appearance.font.picker.loading')
                : `${options.length}`}
            </Text>
          </div>

          <FontPreviewSpecimen mode={mode} option={previewOption} />
        </div>

        {/* Font list */}
        <div
          style={{
            paddingTop: 6,
            paddingBottom: 8,
            paddingLeft: 10,
            paddingRight: 10,
            display: 'flex',
            flexDirection: 'column',
            minHeight: 0,
          }}
        >
          {systemState.status === 'error' && systemCount === 0 ? (
            <div style={{ paddingLeft: 6, paddingRight: 6, paddingBottom: 6 }}>
              <Text style={{ fontSize: 11, color: theme.warningText }}>
                {t('settings.appearance.font.picker.systemUnavailable')}
              </Text>
            </div>
          ) : null}

          {options.length > 0 ? (
            <virtual-list
              testId="font-picker-list"
              ref={listRef}
              estimatedItemHeight={42}
              style={{
                height: listHeight,
                scrollbarColor: theme.scrollbar,
                scrollbarWidth: 4,
              }}
            >
              {options.map((option, index) => {
                const selected = isSameFontSetting(option.value, value)
                const highlighted = index === activeIndex
                const sampleStyle = option.previewFamily ? { fontFamily: option.previewFamily } : {}
                return (
                  <div
                    key={`${option.kind}:${option.value}`}
                    testId={`font-option-${option.value}`}
                    role="option"
                    aria-selected={selected}
                    onClick={() => pick(option)}
                    onMouseEnter={() => setHighlightedIndex(index)}
                    style={{
                      width: '100%',
                      paddingTop: 7,
                      paddingBottom: 7,
                      paddingLeft: 10,
                      paddingRight: 10,
                      borderRadius: 8,
                      cursor: 'pointer',
                      display: 'flex',
                      flexDirection: 'row',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 10,
                      backgroundColor: highlighted
                        ? theme.accent.tint15
                        : selected
                          ? theme.fill
                          : 'transparent',
                    }}
                  >
                    <div
                      style={{
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 1,
                        minWidth: 0,
                        flexGrow: 1,
                        pointerEvents: 'none',
                        userSelect: 'none',
                      }}
                    >
                      <text
                        style={{
                          ...sampleStyle,
                          fontSize: 14,
                          fontWeight: selected ? 600 : 400,
                          color: selected ? theme.accent.primary : theme.text,
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                          pointerEvents: 'none',
                          userSelect: 'none',
                        }}
                      >
                        {option.label}
                      </text>
                      {option.detail ? (
                        <Text
                          style={{
                            fontSize: 11,
                            color: theme.text2,
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            whiteSpace: 'nowrap',
                            pointerEvents: 'none',
                            userSelect: 'none',
                          }}
                        >
                          {option.detail}
                        </Text>
                      ) : null}
                    </div>
                    <div
                      style={{
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'center',
                        gap: 6,
                        flexShrink: 0,
                        pointerEvents: 'none',
                        userSelect: 'none',
                      }}
                    >
                      <FontKindTag kind={option.kind} active={selected} />
                      <div
                        style={{
                          width: 14,
                          height: 14,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                        }}
                      >
                        {selected ? (
                          <Icon name="check" size={14} color={theme.accent.primary} />
                        ) : null}
                      </div>
                    </div>
                  </div>
                )
              })}
            </virtual-list>
          ) : (
            <div
              style={{
                height: 160,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
              }}
            >
              <Text style={{ fontSize: 13, color: theme.text2 }}>
                {systemState.status === 'loading'
                  ? t('settings.appearance.font.picker.loading')
                  : t('settings.appearance.font.picker.empty')}
              </Text>
            </div>
          )}
        </div>
      </div>
    </Modal>
  )
}

export function FontPicker({
  mode,
  value,
  appFontValue,
  onChange,
  testId,
  fullWidth = false,
  showResetButton = true,
  onOpenRequest,
}: FontPickerProps) {
  const theme = useTheme()
  const appFontSize = useAppFontSize()
  const { t } = useT()
  const systemState = useStore(systemFontsStore)
  const [open, setOpen] = useState(false)
  const openPicker = () => {
    if (onOpenRequest) onOpenRequest()
    else setOpen(true)
  }

  const labels = useMemo(
    () => ({
      inter: t('settings.appearance.font.inter'),
      manrope: t('settings.appearance.font.manrope'),
      systemDefault: t('settings.appearance.font.systemDefault'),
      sameAsApp: t('settings.appearance.font.sameAsApp'),
      sameAsAppDetail: (font: string) => t('settings.appearance.font.sameAsAppDetail', { font }),
    }),
    [t],
  )

  const label = fontSettingLabel(value, labels, mode)
  const kind = fontSettingKind(value, mode, systemState.fonts)
  const resolved =
    mode === 'chat' ? chatFontFamily(value, appFontValue ?? 'inter') : fontFamily(value)
  const isCustomChatFont =
    mode === 'chat' && Boolean(value.trim()) && value.trim() !== CHAT_FONT_INHERIT
  const appLabel = fontSettingLabel(appFontValue ?? 'inter', labels, 'app')

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        flexWrap: 'wrap',
        gap: 6,
        width: fullWidth ? '100%' : undefined,
        maxWidth: '100%',
        minWidth: 0,
      }}
    >
      <div
        testId={testId}
        role="button"
        aria-label={label}
        tabIndex={0}
        onClick={openPicker}
        onKeyDown={(event) => {
          if (event.key === 'enter' || event.key === 'space') {
            event.preventDefault()
            openPicker()
          }
        }}
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          width: fullWidth ? '100%' : 248,
          minWidth: 0,
          flexGrow: fullWidth ? 1 : 0,
          paddingTop: 6,
          paddingBottom: 6,
          paddingLeft: 10,
          paddingRight: 10,
          borderRadius: 8,
          borderWidth: 1,
          borderColor: open ? theme.accent.primary : theme.border,
          backgroundColor: theme.fill,
          cursor: 'pointer',
          userSelect: 'none',
          hover: { backgroundColor: theme.fillHover },
          focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            minWidth: 0,
            flexGrow: 1,
            pointerEvents: 'none',
            userSelect: 'none',
          }}
        >
          <text
            style={{
              ...(resolved ? { fontFamily: resolved } : {}),
              fontSize: scaleUiFontSize(13, appFontSize),
              fontWeight: 500,
              color: theme.text,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              minWidth: 0,
              flexShrink: 1,
              pointerEvents: 'none',
              userSelect: 'none',
            }}
          >
            {kind === 'inherit' ? appLabel : label}
          </text>
          <FontKindTag kind={kind} />
        </div>
        <Icon name="chevronDown" size={14} color={theme.text2} />
      </div>

      {showResetButton && isCustomChatFont ? (
        <div
          testId={testId ? `${testId}-reset` : undefined}
          role="button"
          aria-label={t('settings.appearance.font.resetToApp')}
          tabIndex={0}
          onClick={() => onChange(CHAT_FONT_INHERIT)}
          onKeyDown={(event) => {
            if (event.key === 'enter' || event.key === 'space') {
              event.preventDefault()
              onChange(CHAT_FONT_INHERIT)
            }
          }}
          style={{
            paddingTop: 6,
            paddingBottom: 6,
            paddingLeft: 8,
            paddingRight: 8,
            borderRadius: 8,
            borderWidth: 1,
            borderColor: theme.border,
            backgroundColor: theme.fill,
            cursor: 'pointer',
            flexShrink: 0,
            hover: { backgroundColor: theme.fillHover },
            focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
          }}
        >
          <Text
            style={{
              fontSize: 11,
              fontWeight: 500,
              color: theme.text2,
              whiteSpace: 'nowrap',
              pointerEvents: 'none',
              userSelect: 'none',
            }}
          >
            {t('settings.appearance.font.resetToApp')}
          </Text>
        </div>
      ) : null}

      {!onOpenRequest && open ? (
        <FontPickerModal
          mode={mode}
          value={value}
          appFontValue={appFontValue}
          onSelect={onChange}
          onClose={() => setOpen(false)}
        />
      ) : null}
    </div>
  )
}

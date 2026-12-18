import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
  useGpuixRequired,
  useWindowSize,
  type PublicInstance,
} from '@gpuix/react'
import type { EmoteCatalogEntry, EmoteSource } from '@twirchat/shared/protocol'
import type { Platform } from '@twirchat/shared/types'
import { useEffect, useMemo, useRef, useState } from 'react'

import { inlineEmoteImageSource } from '../../services/emote-image-source'
import {
  filterEmoteEntries,
  groupEmoteCatalog,
  applyLiveEmoteLocks,
  isChannelPointsEmote,
} from '../../views/main/utils/emote-catalog'
import { useBackend } from '../backend-context'
import { runUiTask } from '../hooks/run-ui-task'
import {
  focusPopupSearch,
  popupTabIndex,
  scrollPopupPage,
  usePopupHotkeys,
} from '../hooks/use-popup-hotkeys'
import { useT } from '../hooks/use-translation'
import { icons } from '../icons'
import { nativeWindow } from '../native-window'
import { emoteKey, emoteStore, loadEmotes, showNotice } from '../state/app'
import { emotePreferencesStore, loadEmotePreferences } from '../state/emote-preferences'
import { useTextInputFocusTracking } from '../state/focus'
import { useOverlayClose } from '../state/overlays'
import { useStore } from '../state/use-store'
import { useTheme } from '../theme/context'
import { EmoteProviderIcon, type EmoteProviderIconSource } from './ui/Emotes/EmoteProviderIcon'
import { EmoteTooltip } from './ui/Emotes/EmoteTooltip'
import { ActionButton } from './ui/Forms/Form'
import { Icon } from './ui/Icons/Icon'
import { RemoteImage } from './ui/Images/RemoteImage'
import { Text } from './ui/Texts/Text'

type PickerTabId = string
type PickerGroup = {
  id: PickerTabId
  source: EmoteSource | 'favorites'
  label: string
  entries: EmoteCatalogEntry[]
  subGroups?: { label: string; entries: EmoteCatalogEntry[] }[]
  ownerName?: string
  ownerAvatarUrl?: string
}

function isEmoteProvider(source: EmoteSource | 'favorites'): source is EmoteProviderIconSource {
  return source === 'seventv' || source === 'bttv' || source === 'ffz'
}

const POPUP_WIDTH = 300

function tabIcon(source: EmoteSource | 'favorites'): keyof typeof icons {
  switch (source) {
    case 'favorites':
      return 'star'
    case 'channel':
      return 'users'
    case 'global':
      return 'globe'
    case 'collectibles':
      return 'gift'
    case 'personal':
      return 'smile'
    case 'seventv':
    case 'bttv':
    case 'ffz':
      return 'smile'
    default:
      return 'smile'
  }
}

const POPUP_MARGIN = 8
const POPUP_BORDER = 1
const COMPOSER_CLEARANCE = 48
const CELL_WIDTH = 38
const GRID_PADDING = 6
const GRID_GAP = 8
const SCROLLBAR_WIDTH = 4
const TAB_ICON_SIZE = 20
const TABS_WIDTH = 58
const LIST_HEIGHT = 340
const POPUP_RADIUS = 12
const ROW_HEIGHT = CELL_WIDTH + 4

type PickerRow =
  | { kind: 'heading'; id: PickerTabId; source: EmoteSource | 'favorites'; label: string }
  | { kind: 'subHeading'; id: PickerTabId; label: string }
  | { kind: 'emotes'; id: PickerTabId; entries: EmoteCatalogEntry[] }

const EMPTY_EMOTES: EmoteCatalogEntry[] = []

type Translate = ReturnType<typeof useT>['t']

function emoteGroupLabel(group: PickerGroup, t: Translate): string {
  switch (group.source) {
    case 'favorites':
      return t('composer.emotes.favorites')
    case 'channel':
      return t('composer.emotes.channel')
    case 'global':
      return t('composer.emotes.global')
    case 'collectibles':
      return group.ownerName ?? t('composer.emotes.collectibles')
    case 'personal':
      return t('composer.emotes.personal')
    default:
      return group.label
  }
}

function otherChannelTabLabel(name: string): string {
  const trimmed = name.trim()
  if (!trimmed) return '?'
  return (trimmed[0] ?? '?').toUpperCase()
}

export function EmotePicker({
  platform,
  channelId,
  useSessionCache,
  onSelect,
  onClose,
}: {
  platform: Platform
  channelId: string
  useSessionCache: boolean
  onSelect: (alias: string) => void
  onClose: () => void
}) {
  const theme = useTheme()
  const { t } = useT()
  const backend = useBackend()
  const emotes = useStore(emoteStore)
  const preferences = useStore(emotePreferencesStore)
  const renderer = useGpuixRequired()
  const windowSize = useWindowSize()
  const searchRef = useRef<PublicInstance | null>(null)
  const listRef = useRef<PublicInstance | null>(null)
  const [selectedId, setSelectedId] = useState<PickerTabId | null>(null)
  const [searchQuery, setSearchQuery] = useState('')
  const searchFocus = useTextInputFocusTracking()

  const cacheKey = emoteKey(platform, channelId)
  const allEmotes = emotes.get(cacheKey) ?? EMPTY_EMOTES
  const isLoading = allEmotes.length === 0 && !emotes.has(cacheKey)
  const popupWidth = Math.max(1, Math.min(POPUP_WIDTH, windowSize.width - 2 * POPUP_MARGIN))
  const gridWidth = popupWidth - 2 * POPUP_BORDER - TABS_WIDTH - 2 * GRID_PADDING - SCROLLBAR_WIDTH
  const itemsPerRow = Math.max(1, Math.floor((gridWidth + GRID_GAP) / (CELL_WIDTH + GRID_GAP)))
  const query = searchQuery.trim()

  useEffect(() => {
    runUiTask(loadEmotes(backend, platform, channelId, useSessionCache))
    runUiTask(loadEmotePreferences(backend.api))
  }, [backend, platform, channelId, useSessionCache])

  const groups = useMemo(() => {
    const grouped: PickerGroup[] = []
    for (const group of groupEmoteCatalog(allEmotes)) {
      if (group.source !== 'collectibles') {
        grouped.push({
          id: group.source,
          source: group.source,
          label: group.label,
          entries: group.entries,
          subGroups: group.subGroups,
        })
        continue
      }

      const byOwner = new Map<
        string,
        { ownerName?: string; ownerAvatarUrl?: string; entries: EmoteCatalogEntry[] }
      >()
      const remaining: EmoteCatalogEntry[] = []
      for (const entry of group.entries) {
        if (!entry.ownerId) {
          remaining.push(entry)
          continue
        }
        const existing = byOwner.get(entry.ownerId)
        if (existing) {
          existing.entries.push(entry)
          if (!existing.ownerName && entry.ownerName) existing.ownerName = entry.ownerName
          if (!existing.ownerAvatarUrl && entry.ownerAvatarUrl)
            existing.ownerAvatarUrl = entry.ownerAvatarUrl
        } else {
          byOwner.set(entry.ownerId, {
            ownerName: entry.ownerName,
            ownerAvatarUrl: entry.ownerAvatarUrl,
            entries: [entry],
          })
        }
      }

      const owners = [...byOwner.entries()].toSorted((a, b) => {
        const nameA = (a[1].ownerName ?? a[0]).toLowerCase()
        const nameB = (b[1].ownerName ?? b[0]).toLowerCase()
        return nameA.localeCompare(nameB)
      })

      for (const [ownerId, owner] of owners) {
        const label = owner.ownerName ?? t('composer.emotes.collectibles')
        grouped.push({
          id: `collectibles:${ownerId}`,
          source: 'collectibles',
          label,
          entries: owner.entries,
          ownerName: owner.ownerName,
          ownerAvatarUrl: owner.ownerAvatarUrl,
        })
      }

      if (remaining.length > 0) {
        grouped.push({
          id: 'collectibles',
          source: 'collectibles',
          label: group.label,
          entries: remaining,
        })
      }
    }

    const favorites = applyLiveEmoteLocks(preferences.value.favorites, allEmotes)
    if (favorites.length) {
      grouped.unshift({ id: 'favorites', source: 'favorites', label: '', entries: favorites })
    }
    return grouped
  }, [allEmotes, preferences.value.favorites, t])
  const results = useMemo(
    () =>
      query
        ? groups.map((group) => ({
            ...group,
            entries: filterEmoteEntries(group.entries, query),
            subGroups: group.subGroups?.map((sg) => ({
              ...sg,
              entries: filterEmoteEntries(sg.entries, query),
            })),
          }))
        : groups,
    [groups, query],
  )
  const activeGroup = results.find((group) => group.id === selectedId) ?? results[0]
  const activeId = activeGroup?.id
  const activeIndex = results.findIndex((group) => group === activeGroup)
  const pickerRows = useMemo((): PickerRow[] => {
    const visibleGroups = query ? results : [activeGroup]
    const rows: PickerRow[] = []
    for (const group of visibleGroups) {
      if (!group?.entries.length) continue
      rows.push({
        kind: 'heading',
        id: group.id,
        source: group.source,
        label: emoteGroupLabel(group, t),
      })
      if (group.subGroups && group.subGroups.length > 0) {
        for (const subGroup of group.subGroups) {
          if (!subGroup.entries.length) continue
          rows.push({ kind: 'subHeading', id: group.id, label: subGroup.label })
          for (let index = 0; index < subGroup.entries.length; index += itemsPerRow) {
            rows.push({
              kind: 'emotes',
              id: group.id,
              entries: subGroup.entries.slice(index, index + itemsPerRow),
            })
          }
        }
      } else {
        for (let index = 0; index < group.entries.length; index += itemsPerRow) {
          rows.push({
            kind: 'emotes',
            id: group.id,
            entries: group.entries.slice(index, index + itemsPerRow),
          })
        }
      }
    }
    return rows
  }, [results, query, activeGroup, itemsPerRow, t])
  useEffect(() => {
    if (listRef.current) renderer.scrollToItem?.(listRef.current.id, 0)
  }, [renderer, activeId, query, itemsPerRow])
  const popupContextId = usePopupHotkeys('emotes', {
    delete: onClose,
    search: () => focusPopupSearch(nativeWindow(renderer), searchRef),
    openTab: ([target]) => {
      if (target === undefined) return
      const index = popupTabIndex(activeIndex, target, groups.length)
      const group = index === null ? undefined : groups[index]
      if (group) setSelectedId(group.id)
    },
    scrollPage: pickerRows.length
      ? ([direction]) => {
          if (direction !== undefined) scrollPopupPage(renderer, listRef, direction)
        }
      : null,
  })

  useOverlayClose(true, onClose, popupContextId)

  return (
    <anchored
      deferred
      side="top"
      align="end"
      gap={POPUP_MARGIN}
      fit="snap"
      snapMargin={POPUP_MARGIN}
      style={{ borderRadius: POPUP_RADIUS }}
    >
      <div
        testId="emote-popup"
        onMouseDownOutside={onClose}
        style={{
          width: popupWidth,
          maxHeight: Math.max(1, windowSize.height - COMPOSER_CLEARANCE),
          overflow: 'hidden',
          backgroundColor: theme.surface2,
          borderWidth: POPUP_BORDER,
          borderColor: theme.border,
          borderRadius: POPUP_RADIUS,
          display: 'flex',
          flexDirection: 'column',
          boxShadow: {
            offsetX: 0,
            offsetY: 8,
            blurRadius: 32,
            spreadRadius: 0,
            color: '#00000066',
          },
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            flexShrink: 0,
            alignItems: 'center',
            gap: 8,
            paddingTop: 10,
            paddingBottom: 10,
            paddingLeft: 12,
            paddingRight: 12,
            borderBottomWidth: 1,
            borderColor: theme.border,
          }}
        >
          <Icon name="search" size={13} color={theme.text2} />
          <input
            ref={searchRef}
            testId="emote-popup-search"
            autoFocus
            value={searchQuery}
            placeholder={t('composer.emotes.search')}
            onChange={(event) => setSearchQuery(event.value ?? '')}
            {...searchFocus}
            onKeyDown={(event) => {
              if (event.key === 'escape') onClose()
            }}
            theme={{ caret: theme.accent.primary }}
            style={{ flexGrow: 1, minWidth: 0, fontSize: 13, color: theme.text }}
          />
        </div>

        <div style={{ display: 'flex', flexDirection: 'row', flexGrow: 1, minHeight: 0 }}>
          <div
            testId="emote-popup-tabs"
            style={{
              display: 'flex',
              flexDirection: 'column',
              flexShrink: 0,
              minHeight: 0,
              overflowY: 'scroll',
              borderRightWidth: 1,
              borderColor: theme.border,
              width: TABS_WIDTH,
              gap: 2,
              padding: 8,
            }}
          >
            {groups.map((group) => {
              const active = group.id === activeId
              const otherChannel =
                group.source === 'collectibles' && group.id.startsWith('collectibles:')
              const label = emoteGroupLabel(group, t)
              return (
                <Tooltip key={group.id} delayDuration={150} disableHoverableContent>
                  <TooltipTrigger>
                    <ActionButton
                      testId={`emote-popup-tab-${group.id}`}
                      primary={active}
                      onClick={() => setSelectedId(group.id)}
                      style={{
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'center',
                        justifyContent: 'center',
                        width: 34,
                        marginTop: 4,
                        borderRadius: 6,
                        backgroundColor: active ? theme.accent.tint15 : 'transparent',
                        hover: {
                          backgroundColor: active ? theme.accent.tint15 : theme.fillHover,
                        },
                      }}
                    >
                      {isEmoteProvider(group.source) ? (
                        <EmoteProviderIcon provider={group.source} size={TAB_ICON_SIZE} />
                      ) : otherChannel ? (
                        group.ownerAvatarUrl ? (
                          <RemoteImage
                            url={group.ownerAvatarUrl}
                            style={{
                              width: TAB_ICON_SIZE,
                              height: TAB_ICON_SIZE,
                              borderRadius: TAB_ICON_SIZE / 2,
                              opacity: active ? 1 : 0.85,
                            }}
                          />
                        ) : (
                          <Text
                            style={{
                              fontSize: 12,
                              fontWeight: 700,
                              color: active ? theme.accent.primary : theme.text2,
                            }}
                          >
                            {otherChannelTabLabel(group.ownerName ?? group.label)}
                          </Text>
                        )
                      ) : (
                        <Icon
                          name={tabIcon(group.source)}
                          size={TAB_ICON_SIZE}
                          color={active ? theme.accent.primary : theme.text2}
                        />
                      )}
                    </ActionButton>
                  </TooltipTrigger>
                  <TooltipContent
                    side="right"
                    style={{
                      backgroundColor: theme.popover,
                      borderWidth: 1,
                      borderColor: theme.dialogBorder,
                      borderRadius: 8,
                      paddingTop: 6,
                      paddingBottom: 6,
                      paddingLeft: 10,
                      paddingRight: 10,
                      boxShadow: {
                        offsetX: 0,
                        offsetY: 4,
                        blurRadius: 16,
                        spreadRadius: 0,
                        color: '#00000066',
                      },
                    }}
                  >
                    <Text style={{ fontSize: 12, color: theme.text }}>{label}</Text>
                  </TooltipContent>
                </Tooltip>
              )
            })}
          </div>
          <div
            style={{
              display: 'flex',
              flexGrow: 1,
              flexShrink: 1,
              height: LIST_HEIGHT,
              minWidth: 0,
              minHeight: 0,
            }}
          >
            {isLoading ? (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  width: '100%',
                  padding: 12,
                }}
              >
                <Text style={{ fontSize: 13, color: theme.text2 }}>{t('common.loading')}</Text>
              </div>
            ) : pickerRows.length === 0 ? (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  width: '100%',
                  padding: 12,
                }}
              >
                <Text style={{ fontSize: 13, color: theme.text2 }}>
                  {query ? t('composer.emotes.notFound') : t('composer.emotes.emptyTab')}
                </Text>
              </div>
            ) : (
              <virtual-list
                ref={listRef}
                testId="emote-popup-list"
                estimatedItemHeight={ROW_HEIGHT}
                style={{
                  width: '100%',
                  height: LIST_HEIGHT,
                  flexShrink: 1,
                  minHeight: 0,
                  scrollbarColor: theme.scrollbar,
                  scrollbarWidth: SCROLLBAR_WIDTH,
                }}
              >
                {pickerRows.map((row, index) =>
                  row.kind === 'heading' ? (
                    <div
                      key={`h-${row.id}-${index}`}
                      style={{
                        paddingTop: 10,
                        paddingBottom: 8,
                        paddingLeft: 10,
                        paddingRight: 10,
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'center',
                        gap: 8,
                      }}
                    >
                      <Text
                        style={{
                          fontSize: 11,
                          fontWeight: 700,
                          color: theme.text2,
                        }}
                      >
                        {row.label.toUpperCase()}
                      </Text>
                    </div>
                  ) : row.kind === 'subHeading' ? (
                    <div
                      key={`sh-${row.id}-${index}`}
                      style={{
                        paddingTop: 6,
                        paddingBottom: 4,
                        paddingLeft: 10,
                        paddingRight: 10,
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'center',
                        gap: 8,
                      }}
                    >
                      <Text
                        style={{
                          fontSize: 10,
                          fontWeight: 600,
                          color: theme.text2,
                        }}
                      >
                        {row.label.toUpperCase()}
                      </Text>
                    </div>
                  ) : (
                    <div
                      key={`r-${row.id}-${index}`}
                      style={{
                        display: 'flex',
                        flexDirection: 'row',
                        paddingLeft: GRID_PADDING,
                        paddingRight: GRID_PADDING,
                        paddingTop: 2,
                        paddingBottom: 2,
                        gap: GRID_GAP,
                      }}
                    >
                      {row.entries.map((emote) => {
                        const locked = emote.locked === true
                        const unlockedWithPoints = !locked && isChannelPointsEmote(emote)
                        return (
                          <div
                            key={`${emote.source}:${emote.id}:${emote.alias}`}
                            style={{
                              width: CELL_WIDTH,
                              height: CELL_WIDTH,
                              flexShrink: 0,
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'center',
                              cursor: locked ? 'default' : 'pointer',
                              borderRadius: 6,
                              ...(locked ? {} : { hover: { backgroundColor: theme.rowHover } }),
                            }}
                          >
                            <EmoteTooltip
                              theme={theme}
                              emote={emote}
                              alias={emote.alias}
                              catalog={allEmotes}
                            >
                              <div
                                testId={`emote-popup-item-${emote.alias}`}
                                onClick={() => {
                                  if (locked) {
                                    showNotice('info', t('composer.emotes.locked'), 4000)
                                    return
                                  }
                                  onSelect(emote.alias)
                                }}
                                style={{
                                  position: 'relative',
                                  width: CELL_WIDTH,
                                  height: CELL_WIDTH,
                                  display: 'flex',
                                  alignItems: 'center',
                                  justifyContent: 'center',
                                  borderRadius: 6,
                                  backgroundColor: theme.accent.tint06,
                                  hover: {
                                    backgroundColor: theme.accent.tint10,
                                    cursor: 'pointer',
                                  },
                                }}
                              >
                                {emote.provider === 'ffz' ? (
                                  <img
                                    src={emote.imageUrl}
                                    objectFit="contain"
                                    style={{
                                      width: 32,
                                      height: 32,
                                      pointerEvents: 'none',
                                      opacity: locked ? 0.45 : 1,
                                    }}
                                  />
                                ) : (
                                  <RemoteImage
                                    url={inlineEmoteImageSource(emote.imageUrl, {
                                      height: 32,
                                      scale: 2,
                                    })}
                                    objectFit="contain"
                                    style={{
                                      width: 32,
                                      height: 32,
                                      pointerEvents: 'none',
                                      opacity: locked ? 0.45 : 1,
                                    }}
                                  />
                                )}
                                {locked ? (
                                  <div
                                    testId={`emote-popup-locked-${emote.alias}`}
                                    style={{
                                      position: 'absolute',
                                      right: -1,
                                      bottom: -1,
                                      width: 14,
                                      height: 14,
                                      borderRadius: 7,
                                      display: 'flex',
                                      alignItems: 'center',
                                      justifyContent: 'center',
                                      backgroundColor: theme.surface2,
                                      borderWidth: 1,
                                      borderColor: theme.border,
                                    }}
                                  >
                                    <Icon name="lock" size={8} color={theme.text2} />
                                  </div>
                                ) : unlockedWithPoints ? (
                                  <div
                                    testId={`emote-popup-unlocked-${emote.alias}`}
                                    style={{
                                      position: 'absolute',
                                      right: -1,
                                      bottom: -1,
                                      width: 14,
                                      height: 14,
                                      borderRadius: 7,
                                      display: 'flex',
                                      alignItems: 'center',
                                      justifyContent: 'center',
                                      backgroundColor: theme.surface2,
                                      borderWidth: 1,
                                      borderColor: theme.link,
                                    }}
                                  >
                                    <Icon name="channelPoints" size={8} color={theme.link} />
                                  </div>
                                ) : null}
                              </div>
                            </EmoteTooltip>
                          </div>
                        )
                      })}
                    </div>
                  ),
                )}
              </virtual-list>
            )}
          </div>
        </div>
      </div>
    </anchored>
  )
}

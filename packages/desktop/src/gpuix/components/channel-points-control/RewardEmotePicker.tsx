import { useMemo, useState } from 'react'

import { useT } from '../../hooks/use-translation'
import { useTextInputFocusTracking } from '../../state/focus'
import { useTheme } from '../../theme-context'
import { modifierLabel, twitchEmoteImageUrl } from '../twitch-activities/rewards-helpers'
import { FormField } from '../ui/Forms/Form'
import { Icon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import { Text } from '../ui/Texts/Text'
import { EMOTE_SEARCH_THRESHOLD } from './consts'
import type { RewardEmotePickerProps } from './types'

export function RewardEmotePicker({
  emotes,
  modifyMode,
  search,
  selectedEmote,
  selectedModId,
  onSearchChange,
  onSelectEmote,
  onSelectMod,
  onClose,
}: RewardEmotePickerProps) {
  const theme = useTheme()
  const { t } = useT()
  const [searchFocused, setSearchFocused] = useState(false)
  const searchFocus = useTextInputFocusTracking(setSearchFocused)
  const query = search.trim().toLowerCase()
  const visibleEmotes = useMemo(
    () => (query ? emotes.filter((entry) => entry.token.toLowerCase().includes(query)) : emotes),
    [emotes, query],
  )

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <FormField label={t('composer.rewards.chooseEmote')}>
        {emotes.length > EMOTE_SEARCH_THRESHOLD ? (
          <input
            testId="channel-points-emote-search"
            value={search}
            placeholder={t('composer.rewards.searchEmotes')}
            {...searchFocus}
            onChange={(event) => onSearchChange(event.value ?? '')}
            onKeyDown={(event) => {
              if (event.key !== 'escape') return
              event.preventDefault()
              event.stopPropagation()
              onClose()
            }}
            theme={{ caret: theme.accent.primary }}
            style={{
              minWidth: 0,
              padding: 6,
              borderWidth: 1,
              borderRadius: 5,
              borderColor: searchFocused ? theme.link : theme.border,
              backgroundColor: theme.surface,
              color: theme.text,
              fontSize: 12,
            }}
          />
        ) : null}
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            flexWrap: 'wrap',
            gap: 6,
            maxHeight: 132,
            overflowY: 'scroll',
            scrollbarWidth: 4,
            scrollbarColor: theme.scrollbar,
            paddingTop: 2,
            paddingBottom: 2,
          }}
        >
          {visibleEmotes.map((emote) => {
            const active = emote.id === selectedEmote?.id
            return (
              <div
                key={emote.id}
                testId={`channel-points-emote-${emote.id}`}
                role="button"
                tabIndex={0}
                aria-label={emote.token}
                aria-pressed={active}
                onClick={() => onSelectEmote(emote.id)}
                onKeyDown={(event) => {
                  if (event.key !== 'enter' && event.key !== 'space') return
                  event.preventDefault()
                  event.stopPropagation()
                  onSelectEmote(emote.id)
                }}
                style={{
                  width: 38,
                  height: 38,
                  overflow: 'hidden',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  borderRadius: 6,
                  borderWidth: 1,
                  borderColor: active ? theme.link : theme.border,
                  backgroundColor: active ? theme.accent.tint15 : theme.surface,
                  cursor: 'pointer',
                  hover: { backgroundColor: theme.fillHover },
                  focusVisible: { outlineWidth: 1, outlineColor: theme.link },
                }}
              >
                <RemoteImage
                  url={twitchEmoteImageUrl(emote.id)}
                  style={{ width: 28, height: 28 }}
                  fallback={<Icon name="smile" size={16} color={theme.text2} />}
                />
              </div>
            )
          })}
        </div>
        {selectedEmote ? (
          <Text style={{ fontSize: 11, color: theme.text2 }}>{selectedEmote.token}</Text>
        ) : null}
      </FormField>
      {modifyMode && selectedEmote ? (
        <FormField label={t('composer.rewards.chooseModifier')}>
          <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
            {selectedEmote.modifications.map((mod) => {
              const active = mod.id === selectedModId
              const label = modifierLabel(mod.modifierId, t)
              return (
                <div
                  key={mod.id}
                  testId={`channel-points-mod-${mod.id}`}
                  role="button"
                  tabIndex={0}
                  aria-label={`${label} · ${mod.token}`}
                  aria-pressed={active}
                  onClick={() => onSelectMod(mod.id)}
                  onKeyDown={(event) => {
                    if (event.key !== 'enter' && event.key !== 'space') return
                    event.preventDefault()
                    event.stopPropagation()
                    onSelectMod(mod.id)
                  }}
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    gap: 5,
                    padding: 5,
                    borderRadius: 6,
                    borderWidth: 1,
                    borderColor: active ? theme.link : theme.border,
                    backgroundColor: active ? theme.accent.tint15 : theme.surface,
                    cursor: 'pointer',
                    hover: { backgroundColor: theme.fillHover },
                    focusVisible: { outlineWidth: 1, outlineColor: theme.link },
                  }}
                >
                  <RemoteImage
                    url={twitchEmoteImageUrl(mod.id)}
                    style={{ width: 24, height: 24 }}
                    fallback={<Icon name="smile" size={14} color={theme.text2} />}
                  />
                  <Text style={{ fontSize: 11, color: theme.text }}>{label}</Text>
                </div>
              )
            })}
          </div>
        </FormField>
      ) : null}
    </div>
  )
}

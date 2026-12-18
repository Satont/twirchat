import type { PublicInstance } from '@gpuix/react'
import type { RefObject } from 'react'

import { useT } from '../../hooks/use-translation'
import { useTextInputFocusTracking } from '../../state/focus'
import { useTheme } from '../../theme/context'
import { ActionButton } from '../ui/Forms/Form'
import { Icon } from '../ui/Icons/Icon'
import { Text } from '../ui/Texts/Text'

interface SettingsPanelHeaderProps {
  narrow: boolean
  query: string
  dirtyCount: number
  globalSaving: boolean
  baselineLoaded: boolean
  invalidPalette: boolean
  invalidModerationButtons: boolean
  saveError: string
  actionError: string
  searchRef: RefObject<PublicInstance | null>
  onQueryChange: (value: string) => void
  onClearQuery: () => void
  canSubmitSearch: boolean
  onSearchSubmit: () => void
  onDiscard: () => void
  onSave: () => void
}

export function SettingsPanelHeader({
  narrow,
  query,
  dirtyCount,
  globalSaving,
  baselineLoaded,
  invalidPalette,
  invalidModerationButtons,
  saveError,
  actionError,
  searchRef,
  onQueryChange,
  onClearQuery,
  canSubmitSearch,
  onSearchSubmit,
  onDiscard,
  onSave,
}: SettingsPanelHeaderProps) {
  const theme = useTheme()
  const { t, tPlural } = useT()
  const searchFocus = useTextInputFocusTracking()

  return (
    <div
      style={{
        flexShrink: 0,
        padding: narrow ? 16 : 24,
        paddingBottom: 16,
        borderBottomWidth: 1,
        borderColor: theme.border,
        display: 'flex',
        flexDirection: 'column',
        gap: 12,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'flex-start',
          justifyContent: 'space-between',
          gap: 12,
          flexWrap: 'wrap',
        }}
      >
        <div
          style={{ display: 'flex', flexDirection: 'column', gap: 3, flexGrow: 1, minWidth: 160 }}
        >
          <Text style={{ fontSize: 20, fontWeight: 700, color: theme.text }}>
            {t('settings.title')}
          </Text>
          <Text style={{ fontSize: 12, color: theme.text2 }}>{t('settings.subtitle')}</Text>
        </div>
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            flexShrink: 0,
          }}
        >
          {dirtyCount > 0 ? (
            <ActionButton disabled={globalSaving} onClick={onDiscard}>
              {t('common.discard')}
            </ActionButton>
          ) : null}
          <ActionButton
            testId="settings-save"
            primary
            disabled={
              !baselineLoaded ||
              dirtyCount === 0 ||
              globalSaving ||
              invalidPalette ||
              invalidModerationButtons
            }
            onClick={onSave}
          >
            {globalSaving
              ? t('common.saving')
              : saveError
                ? t('common.retrySave')
                : t('common.saveChanges')}
          </ActionButton>
        </div>
      </div>
      <Text style={{ fontSize: 11, color: dirtyCount > 0 ? theme.accent.primary : theme.text2 }}>
        {invalidPalette
          ? t('settings.status.invalidPalette')
          : invalidModerationButtons
            ? t('settings.status.invalidModerationButtons')
            : dirtyCount > 0
              ? tPlural('settings.status.unsaved', dirtyCount)
              : t('settings.status.saved')}
      </Text>
      {saveError ? (
        <Text testId="settings-save-error" style={{ color: theme.dangerText, fontSize: 12 }}>
          {saveError}
        </Text>
      ) : null}
      {actionError ? (
        <Text style={{ color: theme.dangerText, fontSize: 12 }}>{actionError}</Text>
      ) : null}
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          gap: 8,
          backgroundColor: theme.surface2,
          paddingLeft: 12,
          paddingRight: 14,
          borderRadius: 18,
          borderWidth: 1,
          borderColor: theme.border,
        }}
      >
        <Icon name="search" size={15} color={theme.text2} />
        <input
          ref={searchRef}
          testId="settings-search"
          value={query}
          placeholder={t('settings.search.placeholder')}
          {...searchFocus}
          onChange={(event) => onQueryChange(event.value ?? '')}
          onKeyDown={(event) => {
            if (event.key === 'escape' && query) {
              event.preventDefault()
              onClearQuery()
            }
            if ((event.key === 'down' || event.key === 'enter') && canSubmitSearch) {
              event.preventDefault()
              onSearchSubmit()
            }
          }}
          theme={{ caret: theme.accent.primary }}
          style={{ flexGrow: 1, minWidth: 0, padding: 8, color: theme.text, fontSize: 13 }}
        />
        {query ? (
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              cursor: 'pointer',
              padding: 4,
              borderRadius: 8,
              hover: { backgroundColor: theme.accent.tint06 },
            }}
            onClick={onClearQuery}
          >
            <Icon name="close" size={14} color={theme.text} />
          </div>
        ) : null}
      </div>
    </div>
  )
}

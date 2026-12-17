import type { RefObject } from 'react'

import {
  settingsCategoryDescription,
  settingsCategoryLabel,
  stepSettingsCategory,
  type SettingsCategoryId,
  type SettingsSectionId,
} from '../../settings-search'
import type { SettingsSearchResult } from '../../settings-search'
import { useTheme } from '../../theme-context'
import { Text } from '../ui/Texts/Text'

interface SettingsCategoryNavProps {
  narrow: boolean
  search: SettingsSearchResult
  selectedCategory: SettingsCategoryId | null
  dirtySections: ReadonlySet<SettingsSectionId>
  query: string
  navRefs: RefObject<Map<SettingsCategoryId, number>>
  onSelect: (id: SettingsCategoryId) => void
}

export function SettingsCategoryNav({
  narrow,
  search,
  selectedCategory,
  dirtySections,
  query,
  navRefs,
  onSelect,
}: SettingsCategoryNavProps) {
  const theme = useTheme()

  return (
    <div
      testId="settings-categories"
      style={{
        width: narrow ? '100%' : 190,
        flexShrink: 0,
        minHeight: 0,
        display: 'flex',
        flexDirection: narrow ? 'row' : 'column',
        flexWrap: narrow ? 'wrap' : 'nowrap',
        gap: 4,
        padding: narrow ? 10 : 16,
        overflowY: narrow ? 'visible' : 'scroll',
        borderBottomWidth: narrow ? 1 : 0,
        borderRightWidth: narrow ? 0 : 1,
        borderColor: theme.border,
      }}
    >
      {search.categories.map((item) => {
        const active = item.id === selectedCategory
        const count = search.sections.filter((section) => section.category === item.id).length
        const categoryDirty = search.sections.some(
          (section) => section.category === item.id && dirtySections.has(section.id),
        )
        return (
          <div
            key={item.id}
            ref={(element) => {
              if (element) navRefs.current.set(item.id, element.id)
              else navRefs.current.delete(item.id)
            }}
            testId={`settings-category-${item.id}`}
            tabIndex={0}
            onClick={() => onSelect(item.id)}
            onKeyDown={(event) => {
              if (event.key === 'enter' || event.key === 'space') {
                event.preventDefault()
                onSelect(item.id)
              } else if (['up', 'left', 'down', 'right'].includes(event.key ?? '')) {
                event.preventDefault()
                const next = stepSettingsCategory(
                  search.categories.map((entry) => entry.id),
                  item.id,
                  event.key === 'up' || event.key === 'left' ? -1 : 1,
                )
                if (next) onSelect(next)
              } else if (event.key === 'home' || event.key === 'end') {
                event.preventDefault()
                const next = event.key === 'home' ? search.categories[0] : search.categories.at(-1)
                if (next) onSelect(next.id)
              }
            }}
            style={{
              padding: narrow ? 8 : 10,
              borderRadius: 7,
              cursor: 'pointer',
              backgroundColor: active ? theme.accent.tint12 : undefined,
              borderWidth: 1,
              borderColor: active ? theme.accent.tint25 : 'transparent',
              display: 'flex',
              flexDirection: 'column',
              gap: 3,
              hover: { backgroundColor: active ? theme.accent.tint12 : theme.fillHover },
            }}
          >
            <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 6 }}>
              <Text
                style={{
                  color: active ? theme.accent.primary : theme.text,
                  fontSize: 12,
                  fontWeight: active ? 700 : 500,
                }}
              >
                {`${settingsCategoryLabel(item.id)}${query ? ` (${count})` : ''}`}
              </Text>
              {categoryDirty ? (
                <div
                  style={{
                    width: 6,
                    height: 6,
                    borderRadius: 3,
                    backgroundColor: theme.accent.primary,
                    flexShrink: 0,
                  }}
                />
              ) : null}
            </div>
            {!narrow ? (
              <Text style={{ color: theme.text2, fontSize: 10 }}>
                {settingsCategoryDescription(item.id)}
              </Text>
            ) : null}
          </div>
        )
      })}
    </div>
  )
}

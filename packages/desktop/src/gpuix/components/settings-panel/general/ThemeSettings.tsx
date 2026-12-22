import type { AppSettings, CustomPalette, ThemeMode } from '@twirchat/shared/types'
import { useState } from 'react'

import { type MessageKey } from '../../../../i18n'
import { useT } from '../../../hooks/use-translation'
import { useTextInputFocusTracking } from '../../../state/focus'
import { THEME_PRESETS } from '../../../theme'
import { useTheme } from '../../../theme/context'
import { ActionButton, FormField } from '../../ui/Forms/Form'
import { ToggleGroup, type ToggleGroupOption } from '../../ui/Forms/ToggleGroup'
import { Icon } from '../../ui/Icons/Icon'
import { Text } from '../../ui/Texts/Text'

const PALETTE_FIELDS: readonly { key: keyof CustomPalette; labelKey: MessageKey }[] = [
  { key: 'background', labelKey: 'themeSettings.palette.background' },
  { key: 'surface', labelKey: 'themeSettings.palette.surface' },
  { key: 'text', labelKey: 'themeSettings.palette.text' },
  { key: 'muted', labelKey: 'themeSettings.palette.muted' },
  { key: 'accent', labelKey: 'themeSettings.palette.accent' },
]

const OPTIONAL_PALETTE_FIELDS: typeof PALETTE_FIELDS = [
  { key: 'link', labelKey: 'themeSettings.palette.link' },
  { key: 'systemText', labelKey: 'themeSettings.palette.systemText' },
  { key: 'tabBackground', labelKey: 'themeSettings.palette.tabBackground' },
  { key: 'activeTabBackground', labelKey: 'themeSettings.palette.activeTabBackground' },
  { key: 'chatHeaderBackground', labelKey: 'themeSettings.palette.chatHeaderBackground' },
  { key: 'chatInputBackground', labelKey: 'themeSettings.palette.chatInputBackground' },
]

const PRESET_LABELS: Partial<Record<string, MessageKey>> = {
  dark: 'themeSettings.mode.dark',
  light: 'themeSettings.mode.light',
  midnight: 'themeSettings.preset.midnight',
  ocean: 'themeSettings.preset.ocean',
  forest: 'themeSettings.preset.forest',
  ember: 'themeSettings.preset.ember',
  rose: 'themeSettings.preset.rose',
  paper: 'themeSettings.preset.paper',
  'new-year': 'themeSettings.preset.newYear',
}

const SEASONAL_PRESETS: Partial<Record<string, (date: Date) => boolean>> = {
  'new-year': (date) => {
    const month = date.getMonth()
    return month === 11 || month === 0
  },
}

function isPresetVisible(id: string, selectedId: string, date = new Date()): boolean {
  if (id === selectedId) return true
  const isSeason = SEASONAL_PRESETS[id]
  return isSeason ? isSeason(date) : true
}

interface PaletteInput {
  value: string
  invalid: boolean
}

export type PaletteInputs = Partial<Record<keyof CustomPalette, PaletteInput>>

interface ThemeChoiceOption {
  id: AppSettings['theme']
  label: string
  palette: CustomPalette
  badge?: string
}

interface ThemeSettingsProps {
  value: AppSettings['theme']
  mode: ThemeMode
  palette: CustomPalette
  inputs: PaletteInputs
  invalid: boolean
  onSelect: (value: AppSettings['theme']) => void
  onModeChange: (mode: ThemeMode) => void
  onEdit: (key: keyof CustomPalette, input: string) => void
  onReset: () => void
}

export function ThemeSettings({
  value,
  mode,
  palette,
  inputs,
  invalid,
  onSelect,
  onModeChange,
  onEdit,
  onReset,
}: ThemeSettingsProps) {
  const theme = useTheme()
  const { t } = useT()
  const selectedPreset = THEME_PRESETS.find((preset) => preset.id === value)
  const modeOptions: ToggleGroupOption<ThemeMode>[] = [
    { value: 'dark', label: t('themeSettings.mode.dark'), testId: 'theme-mode-dark' },
    { value: 'light', label: t('themeSettings.mode.light'), testId: 'theme-mode-light' },
  ]
  const options: readonly ThemeChoiceOption[] = [
    ...THEME_PRESETS.filter((preset) => isPresetVisible(preset.id, value)).map((preset) => {
      const labelKey = PRESET_LABELS[preset.id]
      const seasonal = Boolean(SEASONAL_PRESETS[preset.id])
      return {
        id: preset.id,
        label: labelKey ? t(labelKey) : preset.label,
        palette: mode === 'light' ? (preset.lightPalette ?? preset.palette) : preset.palette,
        ...(seasonal ? { badge: t('themeSettings.seasonal') } : {}),
      }
    }),
    { id: 'custom', label: t('themeSettings.custom'), palette },
  ]
  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        flexGrow: 1,
        flexShrink: 1,
        minWidth: 0,
        gap: 10,
      }}
    >
      {selectedPreset?.lightPalette ? (
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'flex-end',
            flexWrap: 'wrap',
            gap: 16,
          }}
        >
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 8,
            }}
          >
            <Text style={{ fontSize: 12, color: theme.text2 }}>{t('themeSettings.colorMode')}</Text>
            <ToggleGroup
              label={t('themeSettings.colorMode')}
              options={modeOptions}
              value={mode}
              onChange={onModeChange}
            />
          </div>
        </div>
      ) : null}
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          flexWrap: 'wrap',
          justifyContent: 'flex-start',
          gap: 8,
          width: '100%',
        }}
      >
        {options.map((option) => (
          <ThemeChoice
            key={option.id}
            {...option}
            selected={value === option.id}
            onSelect={onSelect}
          />
        ))}
      </div>
      {value === 'custom' ? (
        <div
          testId="theme-palette-editor"
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 10,
            padding: 10,
            backgroundColor: theme.fill,
            borderWidth: 1,
            borderColor: theme.border,
            borderRadius: 8,
          }}
        >
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              flexWrap: 'wrap',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
            }}
          >
            <Text style={{ fontSize: 12, color: theme.text2, flexShrink: 1, minWidth: 0 }}>
              {t('themeSettings.colorsPreviewHint')}
            </Text>
            <ActionButton testId="theme-palette-reset" onClick={onReset}>
              {t('themeSettings.resetToDark')}
            </ActionButton>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
            {[...PALETTE_FIELDS, ...OPTIONAL_PALETTE_FIELDS].map(({ key, labelKey }) => (
              <PaletteField
                key={key}
                name={key}
                label={t(labelKey)}
                color={palette[key] ?? ''}
                input={inputs[key]}
                onEdit={onEdit}
              />
            ))}
          </div>
          <Text style={{ fontSize: 11, color: theme.text2 }}>
            {t('themeSettings.transparencyHint')}
          </Text>
          {invalid ? (
            <Text testId="theme-palette-error" style={{ fontSize: 12, color: theme.dangerText }}>
              {t('themeSettings.invalidColor')}
            </Text>
          ) : null}
        </div>
      ) : null}
    </div>
  )
}

function ThemeChoice({
  id,
  label,
  palette,
  badge,
  selected,
  onSelect,
}: ThemeChoiceOption & {
  selected: boolean
  onSelect: ThemeSettingsProps['onSelect']
}) {
  const theme = useTheme()
  const { t } = useT()
  return (
    <div
      testId={`theme-preset-${id}`}
      role="button"
      aria-label={label}
      aria-description={selected ? t('themeSettings.selectedTheme') : undefined}
      tabIndex={0}
      onClick={() => onSelect(id)}
      onKeyDown={(event) => {
        if (event.key === 'enter' || event.key === 'space') {
          event.preventDefault()
          onSelect(id)
        }
      }}
      style={{
        flexGrow: 1,
        flexBasis: 120,
        minWidth: 0,
        maxWidth: '100%',
        display: 'flex',
        flexDirection: 'column',
        gap: 5,
        padding: 10,
        borderWidth: 1,
        borderColor: selected ? theme.link : theme.border,
        borderRadius: 7,
        backgroundColor: selected ? theme.accent.tint12 : theme.fill,
        cursor: 'pointer',
        position: 'relative',
        overflow: 'hidden',
        hover: { backgroundColor: selected ? theme.accent.tint20 : theme.fillHover },
        focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: 2 },
      }}
    >
      <div style={{ position: 'relative' }}>
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            height: 13,
            borderRadius: 3,
            borderWidth: 1,
            borderColor: theme.hairline,
            overflow: 'hidden',
          }}
        >
          {PALETTE_FIELDS.map(({ key }, index) => (
            <div
              key={key}
              style={{
                flexGrow: 1,
                flexBasis: 0,
                backgroundColor: palette[key],
                ...(index === 0 ? { borderTopLeftRadius: 2, borderBottomLeftRadius: 2 } : {}),
                ...(index === PALETTE_FIELDS.length - 1
                  ? { borderTopRightRadius: 2, borderBottomRightRadius: 2 }
                  : {}),
              }}
            />
          ))}
        </div>
      </div>
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          justifyContent: 'center',
          alignItems: 'center',
          gap: 8,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            gap: 2,
            minWidth: 0,
          }}
        >
          <Text
            style={{
              display: 'flex',
              justifyContent: 'center',
              fontSize: 12,
              fontWeight: selected ? 700 : 500,
              color: theme.text,
              flexShrink: 1,
              minWidth: 0,
            }}
          >
            {label}
          </Text>
        </div>
        {selected ? (
          <div
            style={{
              marginTop: 2,
            }}
          >
            <Icon name="check" size={12} color={theme.link} />
          </div>
        ) : null}
      </div>
      {badge ? (
        <div
          style={{
            position: 'absolute',
            top: 0,
            right: 0,
            width: 20,
            height: 20,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            borderTopRightRadius: 7,
            borderBottomLeftRadius: 8,
            backgroundColor: 'rgba(216, 75, 75, 0.25)',
            borderWidth: 1,
            borderColor: 'rgba(216, 75, 75, 0.6)',
          }}
        >
          <Icon name="alert" size={12} color="#f0c36a" />
        </div>
      ) : null}
    </div>
  )
}

function PaletteField({
  name,
  label,
  color,
  input,
  onEdit,
}: {
  name: keyof CustomPalette
  label: string
  color: string
  input?: PaletteInput
  onEdit: ThemeSettingsProps['onEdit']
}) {
  const theme = useTheme()
  const { t } = useT()
  const [focused, setFocused] = useState(false)
  const focus = useTextInputFocusTracking(setFocused)
  return (
    <div style={{ width: 138, maxWidth: '100%' }}>
      <FormField label={label}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 5 }}>
          <div
            style={{
              width: 16,
              height: 16,
              flexShrink: 0,
              borderWidth: 1,
              borderColor: theme.hairline,
              borderRadius: 4,
              backgroundColor: color,
            }}
          />
          <input
            {...focus}
            testId={`theme-color-${name}`}
            role="textbox"
            aria-label={t('themeSettings.palette.color', { label })}
            aria-description={input?.invalid ? t('themeSettings.palette.invalidHint') : undefined}
            tabIndex={0}
            value={input?.value ?? color}
            placeholder={t('themeSettings.palette.inherited')}
            onChange={(event) => onEdit(name, event.value ?? '')}
            theme={{ caret: theme.accent.primary }}
            style={{
              flexGrow: 1,
              flexShrink: 1,
              minWidth: 0,
              fontSize: 12,
              color: theme.text,
              backgroundColor: theme.surface2,
              borderWidth: 1,
              borderColor: input?.invalid ? theme.dangerText : focused ? theme.link : theme.border,
              borderRadius: 5,
              padding: 6,
            }}
          />
        </div>
      </FormField>
    </div>
  )
}

import { CHAT_FONT_INHERIT } from '@twirchat/shared/types'

import { fontFamily } from './theme'

export type FontPickerMode = 'app' | 'chat'
export type FontPickerFilter = 'all' | 'bundled' | 'system'
export type FontOptionKind = 'inherit' | 'default' | 'bundled' | 'system' | 'custom'

export interface FontOption {
  readonly value: string
  readonly label: string
  readonly detail?: string
  readonly kind: FontOptionKind
  readonly previewFamily: string | undefined
}

export interface FontPickerLabels {
  readonly inter: string
  readonly manrope: string
  readonly systemDefault: string
  readonly sameAsApp: string
  readonly sameAsAppDetail: (appFontLabel: string) => string
}

const BUNDLED_FAMILY_NAMES = new Set(['inter', 'manrope'])

export function isSameFontSetting(left: string | undefined, right: string | undefined): boolean {
  const a = (left ?? '').trim()
  const b = (right ?? '').trim()
  if (a === b) return true
  const aLower = a.toLowerCase()
  const bLower = b.toLowerCase()
  if (BUNDLED_FAMILY_NAMES.has(aLower) && aLower === bLower) return true
  return false
}

export function fontSettingLabel(
  value: string | undefined,
  labels: FontPickerLabels,
  mode: FontPickerMode = 'app',
): string {
  const trimmed = value?.trim()
  if (mode === 'chat' && (!trimmed || trimmed === CHAT_FONT_INHERIT)) return labels.sameAsApp
  if (!trimmed || trimmed === 'system') return labels.systemDefault
  const lower = trimmed.toLowerCase()
  if (lower === 'inter') return labels.inter
  if (lower === 'manrope') return labels.manrope
  return trimmed
}

export function fontSettingKind(
  value: string | undefined,
  mode: FontPickerMode,
  systemFonts: readonly string[] = [],
): FontOptionKind {
  const trimmed = value?.trim()
  if (mode === 'chat' && (!trimmed || trimmed === CHAT_FONT_INHERIT)) return 'inherit'
  if (!trimmed || trimmed === 'system') return 'default'
  const lower = trimmed.toLowerCase()
  if (lower === 'inter' || lower === 'manrope') return 'bundled'
  if (systemFonts.length === 0 || systemFonts.some((family) => family.toLowerCase() === lower)) {
    return 'system'
  }
  return 'custom'
}

export function dedupeSystemFonts(systemFonts: readonly string[]): string[] {
  const seen = new Set<string>(BUNDLED_FAMILY_NAMES)
  const result: string[] = []
  for (const family of systemFonts) {
    const trimmed = family.trim()
    if (!trimmed) continue
    const key = trimmed.toLowerCase()
    if (seen.has(key)) continue
    seen.add(key)
    result.push(trimmed)
  }
  return result
}

function matchScore(option: FontOption, queryLower: string): number {
  const labelLower = option.label.toLowerCase()
  const detailLower = option.detail?.toLowerCase() ?? ''
  if (labelLower === queryLower) return 0
  if (labelLower.startsWith(queryLower)) return 1
  if (labelLower.includes(queryLower)) return 2
  if (detailLower.includes(queryLower)) return 3
  return -1
}

export function buildFontOptions(params: {
  mode: FontPickerMode
  value: string
  appFontValue?: string
  systemFonts: readonly string[]
  filter: FontPickerFilter
  query: string
  labels: FontPickerLabels
}): FontOption[] {
  const { mode, value, appFontValue, systemFonts, filter, query, labels } = params
  const filteredSystem = dedupeSystemFonts(systemFonts)
  const appLabel = fontSettingLabel(appFontValue ?? 'inter', labels, 'app')
  const appPreview = fontFamily(appFontValue ?? 'inter')

  const presets: FontOption[] = []
  if (mode === 'chat') {
    presets.push({
      value: CHAT_FONT_INHERIT,
      label: labels.sameAsApp,
      detail: labels.sameAsAppDetail(appLabel),
      kind: 'inherit',
      previewFamily: appPreview,
    })
  }
  presets.push(
    {
      value: 'inter',
      label: labels.inter,
      kind: 'bundled',
      previewFamily: 'Inter',
    },
    {
      value: 'manrope',
      label: labels.manrope,
      kind: 'bundled',
      previewFamily: 'Manrope',
    },
    {
      value: 'system',
      label: labels.systemDefault,
      kind: 'default',
      previewFamily: undefined,
    },
  )

  const systemOptions: FontOption[] = filteredSystem.map((family) => ({
    value: family,
    label: family,
    kind: 'system',
    previewFamily: family,
  }))

  const trimmedValue = value.trim()
  const hasSelectedOption =
    presets.some((option) => isSameFontSetting(option.value, trimmedValue)) ||
    systemOptions.some((option) => isSameFontSetting(option.value, trimmedValue))

  const customOption: FontOption | null =
    trimmedValue && !hasSelectedOption
      ? {
          value: trimmedValue,
          label: trimmedValue,
          kind: 'custom',
          previewFamily: fontFamily(trimmedValue),
        }
      : null

  let candidates: FontOption[]
  if (filter === 'bundled') {
    candidates = presets
  } else if (filter === 'system') {
    candidates = customOption ? [customOption, ...systemOptions] : systemOptions
  } else {
    candidates = customOption
      ? [...presets, customOption, ...systemOptions]
      : [...presets, ...systemOptions]
  }

  const queryLower = query.trim().toLowerCase()
  if (!queryLower) return candidates

  const scored: Array<{ option: FontOption; score: number; index: number }> = []
  for (let index = 0; index < candidates.length; index++) {
    const option = candidates[index]
    if (!option) continue
    const score = matchScore(option, queryLower)
    if (score >= 0) scored.push({ option, score, index })
  }
  scored.sort((left, right) => left.score - right.score || left.index - right.index)
  return scored.map((entry) => entry.option)
}

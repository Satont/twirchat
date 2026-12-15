import { describe, expect, test } from 'bun:test'

import { CHAT_FONT_INHERIT, DEFAULT_SETTINGS } from '@twirchat/shared/types'

import { appSectionDirty, makeLocal } from '../src/gpuix/components/settings-panel/utils'
import {
  buildFontOptions,
  dedupeSystemFonts,
  fontSettingKind,
  fontSettingLabel,
  type FontPickerLabels,
} from '../src/gpuix/font-picker'
import { chatFontFamily, fontFamily } from '../src/gpuix/theme'
import { resolveChatFont, resolveFont } from '../src/gpuix/theme-context'
import { appSettingsSchema, partialAppSettingsSchema } from '../src/services/persisted-schemas'

const LABELS: FontPickerLabels = {
  inter: 'Inter',
  manrope: 'Manrope',
  systemDefault: 'System default',
  sameAsApp: 'Same as app font',
  sameAsAppDetail: (font) => `Uses ${font}`,
}

describe('font resolution', () => {
  test('resolves built-in presets and arbitrary system font families', () => {
    expect(fontFamily('inter')).toBe('Inter')
    expect(fontFamily('manrope')).toBe('Manrope')
    expect(fontFamily('system')).toBeUndefined()
    expect(fontFamily('')).toBeUndefined()
    expect(fontFamily('JetBrains Mono')).toBe('JetBrains Mono')
    expect(fontFamily('  Georgia  ')).toBe('Georgia')
  })

  test('resolves chat font independently or inherits from app font', () => {
    expect(chatFontFamily(CHAT_FONT_INHERIT, 'inter')).toBe('Inter')
    expect(chatFontFamily(undefined, 'Georgia')).toBe('Georgia')
    expect(chatFontFamily(CHAT_FONT_INHERIT, 'system')).toBeUndefined()
    expect(chatFontFamily('JetBrains Mono', 'inter')).toBe('JetBrains Mono')
    expect(chatFontFamily('system', 'inter')).toBeUndefined()
    expect(chatFontFamily('manrope', 'JetBrains Mono')).toBe('Manrope')
  })

  test('resolves settings objects for app and chat contexts', () => {
    expect(resolveFont(null)).toBe('Inter')
    expect(resolveChatFont(null)).toBe('Inter')

    const custom = {
      ...DEFAULT_SETTINGS,
      fontFamily: 'Noto Sans',
      chatFontFamily: 'JetBrains Mono',
    }
    expect(resolveFont(custom)).toBe('Noto Sans')
    expect(resolveChatFont(custom)).toBe('JetBrains Mono')

    const inherited = {
      ...DEFAULT_SETTINGS,
      fontFamily: 'Georgia',
      chatFontFamily: CHAT_FONT_INHERIT,
    }
    expect(resolveFont(inherited)).toBe('Georgia')
    expect(resolveChatFont(inherited)).toBe('Georgia')
  })
})

describe('font picker catalog', () => {
  test('deduplicates bundled fonts from system font list', () => {
    expect(dedupeSystemFonts(['Arial', 'Inter', 'manrope', 'JetBrains Mono', 'arial'])).toEqual([
      'Arial',
      'JetBrains Mono',
    ])
  })

  test('builds options for app and chat modes with filters and search ranking', () => {
    const appOptions = buildFontOptions({
      mode: 'app',
      value: 'inter',
      systemFonts: ['Arial', 'Inter', 'JetBrains Mono', 'Noto Sans'],
      filter: 'all',
      query: '',
      labels: LABELS,
    })
    expect(appOptions.map((item) => item.value)).toEqual([
      'inter',
      'manrope',
      'system',
      'Arial',
      'JetBrains Mono',
      'Noto Sans',
    ])

    const chatOptions = buildFontOptions({
      mode: 'chat',
      value: CHAT_FONT_INHERIT,
      appFontValue: 'Noto Sans',
      systemFonts: ['Arial', 'JetBrains Mono', 'Noto Sans'],
      filter: 'all',
      query: '',
      labels: LABELS,
    })
    expect(chatOptions[0]).toEqual({
      value: CHAT_FONT_INHERIT,
      label: 'Same as app font',
      detail: 'Uses Noto Sans',
      kind: 'inherit',
      previewFamily: 'Noto Sans',
    })

    const searchResults = buildFontOptions({
      mode: 'chat',
      value: CHAT_FONT_INHERIT,
      appFontValue: 'inter',
      systemFonts: ['DejaVu Sans Mono', 'JetBrains Mono', 'Mono Display'],
      filter: 'system',
      query: 'mono',
      labels: LABELS,
    })
    expect(searchResults.map((item) => item.value)).toEqual([
      'Mono Display',
      'DejaVu Sans Mono',
      'JetBrains Mono',
    ])
  })

  test('keeps a saved font visible even when not present in discovered system fonts', () => {
    const options = buildFontOptions({
      mode: 'chat',
      value: 'Custom Synced Font',
      appFontValue: 'inter',
      systemFonts: ['Arial'],
      filter: 'all',
      query: '',
      labels: LABELS,
    })
    const saved = options.find((item) => item.value === 'Custom Synced Font')
    expect(saved?.kind).toBe('custom')
    expect(fontSettingKind('Custom Synced Font', 'chat', ['Arial'])).toBe('custom')
    expect(fontSettingLabel('Custom Synced Font', LABELS, 'chat')).toBe('Custom Synced Font')
  })
})

describe('persisted settings schema and dirty tracking', () => {
  test('validates system fonts and optional chatFontFamily', () => {
    const valid = appSettingsSchema.parse({
      ...DEFAULT_SETTINGS,
      fontFamily: 'Noto Sans',
      chatFontFamily: 'JetBrains Mono',
    })
    expect(valid.fontFamily).toBe('Noto Sans')
    expect(valid.chatFontFamily).toBe('JetBrains Mono')

    const legacy = partialAppSettingsSchema.parse({
      fontFamily: 'manrope',
    })
    expect(legacy.fontFamily).toBe('manrope')
    expect(legacy.chatFontFamily).toBeUndefined()

    expect(() =>
      appSettingsSchema.parse({
        ...DEFAULT_SETTINGS,
        fontFamily: '   ',
      }),
    ).toThrow()

    expect(() =>
      appSettingsSchema.parse({
        ...DEFAULT_SETTINGS,
        chatFontFamily: 'Bad\u0000Font',
      }),
    ).toThrow()
  })

  test('marks appearance section dirty when chatFontFamily changes', () => {
    const persisted = makeLocal(DEFAULT_SETTINGS)
    const draft = makeLocal({ ...DEFAULT_SETTINGS, chatFontFamily: 'JetBrains Mono' })
    expect(appSectionDirty('appearance', draft, persisted)).toBe(true)
    expect(appSectionDirty('appearance', persisted, persisted)).toBe(false)
  })
})

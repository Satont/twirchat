import { expect, test } from 'bun:test'

import { initDb } from '../src/store/db'
import { createDesktopApiFixture } from './desktop-api-fixture'

test('the flat desktop API exposes translation settings, credentials and local translation', async () => {
  const database = initDb(':memory:')
  try {
    const api = createDesktopApiFixture('translation-test')
    const initial = await api.getTranslationSettings()
    expect(initial.credentials).toEqual([])
    expect(initial.settings.targetLanguage).toBe('en')
    const settings = { ...initial.settings, targetLanguage: 'morse' }
    expect(await api.saveTranslationSettings(settings)).toEqual({ settings, credentials: [] })
    const stored = database.query<{ value: string }, [string]>(
      'SELECT value FROM settings WHERE key = ?',
    )
    expect(stored.get('translation_settings_v1')?.value).toBe(JSON.stringify(settings))
    expect(await api.setTranslationCredential({ provider: 'deepl', key: 'fixture-key' })).toEqual({
      settings,
      credentials: ['deepl'],
    })
    expect(await api.removeTranslationCredential({ provider: 'deepl' })).toEqual({
      settings,
      credentials: [],
    })
    expect(await api.translateText({ text: 'SOS', sourceLanguage: 'en' })).toMatchObject({
      text: '... --- ...',
      targetLanguage: 'morse',
    })
    expect(await api.getTranslationLanguages()).toContainEqual({ code: 'morse', name: 'Morse' })

    const update = database.query('UPDATE settings SET value = ? WHERE key = ?')
    update.run('', 'translation_settings_v1')
    expect(await api.getTranslationSettings()).toEqual(initial)
    update.run('{', 'translation_settings_v1')
    await expect(api.getTranslationSettings()).rejects.toBeInstanceOf(SyntaxError)
  } finally {
    database.close()
  }
})

test('translation credential updates return settings from the database they started with', async () => {
  const original = initDb(':memory:')
  try {
    const api = createDesktopApiFixture('translation-database-test')
    const initial = await api.getTranslationSettings()
    const settings = { ...initial.settings, targetLanguage: 'morse' }
    await api.saveTranslationSettings(settings)
    const pending = api.setTranslationCredential({ provider: 'deepl', key: 'fixture-key' })
    const replacement = initDb(':memory:')
    try {
      expect(await pending).toEqual({ settings, credentials: ['deepl'] })
      expect(await api.getTranslationSettings()).toEqual(initial)
    } finally {
      replacement.close()
    }
  } finally {
    original.close()
  }
})

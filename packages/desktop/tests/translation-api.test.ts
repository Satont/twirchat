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
  } finally {
    database.close()
  }
})

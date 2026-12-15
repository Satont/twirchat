import { describe, expect, test } from 'bun:test'

import {
  createSystemFontLoader,
  parseSystemFontFamilies,
  systemFontListCommands,
} from '../src/services/system-fonts'

describe('system font discovery', () => {
  test('parses, cleans, deduplicates, and sorts font families', () => {
    const raw = [
      '',
      '  Noto Sans  ',
      '.AppleSystemUIFont',
      '.SF NS',
      'Arial',
      'arial',
      'JetBrains Mono',
      `Bad\u0007Font`,
      'A'.repeat(121),
      'Georgia',
    ].join('\n')

    expect(parseSystemFontFamilies(raw)).toEqual([
      'Arial',
      'Georgia',
      'JetBrains Mono',
      'Noto Sans',
    ])
  })

  test('selects platform-specific font listing commands', () => {
    expect(systemFontListCommands('linux')[0]?.[0]).toBe('fc-list')
    expect(systemFontListCommands('darwin')[0]?.[0]).toBe('osascript')
    expect(systemFontListCommands('win32')[0]?.[0]).toBe('powershell')
  })

  test('caches results, coalesces concurrent calls, and supports refresh', async () => {
    let calls = 0
    const loader = createSystemFontLoader({
      platform: 'linux',
      async run() {
        calls++
        await Bun.sleep(10)
        return {
          code: 0,
          output: calls === 1 ? 'Arial\nJetBrains Mono\n' : 'Arial\nGeorgia\nJetBrains Mono\n',
        }
      },
    })

    const [first, second] = await Promise.all([loader.list(), loader.list()])
    expect(calls).toBe(1)
    expect(first).toEqual(['Arial', 'JetBrains Mono'])
    expect(second).toEqual(['Arial', 'JetBrains Mono'])

    const cached = await loader.list()
    expect(calls).toBe(1)
    expect(cached).toEqual(['Arial', 'JetBrains Mono'])

    const refreshed = await loader.list({ refresh: true })
    expect(calls).toBe(2)
    expect(refreshed).toEqual(['Arial', 'Georgia', 'JetBrains Mono'])
  })

  test('returns empty list on command failure and allows retrying', async () => {
    let shouldFail = true
    const loader = createSystemFontLoader({
      platform: 'linux',
      async run() {
        if (shouldFail) return { code: 1, output: '' }
        return { code: 0, output: 'Noto Sans\n' }
      },
    })

    expect(await loader.list()).toEqual([])
    shouldFail = false
    expect(await loader.list()).toEqual(['Noto Sans'])
  })
})

import { expect, test } from 'bun:test'

import {
  resolveWindowChromeStyle,
  usesTransparentNativeTitlebar,
} from '../src/services/window-chrome'

test('uses custom Windows chrome only on win32 by default', () => {
  expect(resolveWindowChromeStyle({ platform: 'win32' })).toBe('windows')
  expect(resolveWindowChromeStyle({ platform: 'linux' })).toBe('native')
  expect(resolveWindowChromeStyle({ platform: 'darwin' })).toBe('native')
})

test('supports explicit QA chrome preview overrides without changing native titlebar transparency off win32', () => {
  expect(resolveWindowChromeStyle({ platform: 'linux', override: 'windows' })).toBe('windows')
  expect(usesTransparentNativeTitlebar({ platform: 'linux', override: 'windows' })).toBe(false)
  expect(usesTransparentNativeTitlebar({ platform: 'darwin', override: 'windows' })).toBe(false)
  expect(usesTransparentNativeTitlebar({ platform: 'win32' })).toBe(true)
  expect(usesTransparentNativeTitlebar({ platform: 'win32', override: 'native' })).toBe(false)
  expect(resolveWindowChromeStyle({ platform: 'win32', override: 'native' })).toBe('native')
})

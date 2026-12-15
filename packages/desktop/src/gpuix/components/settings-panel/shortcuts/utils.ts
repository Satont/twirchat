import type { HotkeyConfig } from '../types'

export const HOTKEYS_CONFIG: HotkeyConfig[] = [
  {
    action: 'newTab',
    labelKey: 'settings.shortcuts.newTab',
    descriptionKey: 'settings.shortcuts.newTabDesc',
  },
  {
    action: 'nextTab',
    labelKey: 'settings.shortcuts.nextTab',
    descriptionKey: 'settings.shortcuts.nextTabDesc',
  },
  {
    action: 'prevTab',
    labelKey: 'settings.shortcuts.prevTab',
    descriptionKey: 'settings.shortcuts.prevTabDesc',
  },
  {
    action: 'tabSelector',
    labelKey: 'settings.shortcuts.tabSelector',
    descriptionKey: 'settings.shortcuts.tabSelectorDesc',
  },
]

/** Modifier-only presses are skipped while recording (wait for the real key). */
export const MODIFIER_ONLY_KEYS = new Set([
  'control',
  'ctrl',
  'shift',
  'alt',
  'meta',
  'cmd',
  'super',
  'fn',
  'capslock',
])

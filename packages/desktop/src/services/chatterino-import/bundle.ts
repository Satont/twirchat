import type { ChatterinoClientKind, ChatterinoSourceFiles } from './types'

const FORBIDDEN_PATH_SEGMENTS = new Set(['__proto__', 'constructor', 'prototype'])
const MAX_JSON_INPUT_BYTES = 32 * 1024 * 1024

export interface UnpackedChatterinoJson {
  settingsJson?: unknown
  commandsJson?: unknown
  windowLayoutJson?: unknown
  customThemeJson?: unknown
  files: ChatterinoSourceFiles
  bundleFormat?: string
  hintClientKind?: ChatterinoClientKind
  warnings: string[]
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value)
}

function setNestedValue(target: Record<string, unknown>, rawPath: string, value: unknown): void {
  const segments = rawPath.split('/').filter(Boolean)
  if (segments.length === 0) return
  if (segments.some((segment) => FORBIDDEN_PATH_SEGMENTS.has(segment))) return

  let cursor: Record<string, unknown> = target
  for (let index = 0; index < segments.length - 1; index++) {
    const segment = segments[index]
    if (!segment) return
    const existing = cursor[segment]
    if (isRecord(existing)) {
      cursor = existing
    } else {
      const next: Record<string, unknown> = {}
      cursor[segment] = next
      cursor = next
    }
  }
  const leaf = segments[segments.length - 1]
  if (leaf) {
    cursor[leaf] = value
  }
}

function extractEmbeddedTheme(
  themesObj: unknown,
  settingsJson: unknown,
): Record<string, unknown> | undefined {
  if (!isRecord(themesObj)) return undefined
  const entries = Object.entries(themesObj).filter(([, value]) => isRecord(value))
  if (entries.length === 0) return undefined

  let themeName = ''
  if (isRecord(settingsJson) && isRecord(settingsJson.appearance)) {
    const theme = settingsJson.appearance.theme
    if (isRecord(theme) && typeof theme.name === 'string') {
      themeName = theme.name.trim().toLowerCase()
    }
  }

  if (themeName) {
    const matched = entries.find(([fileName]) => {
      const base = fileName.replace(/\.json$/iu, '').toLowerCase()
      return base === themeName || fileName.toLowerCase() === themeName
    })
    if (matched && isRecord(matched[1])) return matched[1]
  }

  if (entries.length === 1 && entries[0] && isRecord(entries[0][1])) {
    return entries[0][1]
  }
  return undefined
}

function hintKindFromFormat(format: string): ChatterinoClientKind | undefined {
  const lower = format.toLowerCase()
  if (lower.startsWith('moltorino')) return 'moltorino'
  if (lower.startsWith('leafyrino')) return 'leafyrino'
  if (lower.startsWith('jilchat')) return 'jilchat'
  if (lower.startsWith('sloperino')) return 'sloperino'
  if (lower.startsWith('dankerino')) return 'dankerino'
  if (lower.startsWith('technorino')) return 'technorino'
  if (lower.startsWith('chatterino')) return 'chatterino'
  return undefined
}

function isModernTransferBundle(root: Record<string, unknown>): boolean {
  const format = typeof root.format === 'string' ? root.format.trim().toLowerCase() : ''
  if (
    format === 'leafyrino-settings' ||
    format === 'moltorino-settings' ||
    (format.endsWith('-settings') && (isRecord(root.settings) || isRecord(root.files)))
  ) {
    return true
  }
  return false
}

function isLegacyTransferBundle(root: Record<string, unknown>): boolean {
  const format = typeof root.format === 'string' ? root.format.trim().toLowerCase() : ''
  return format === 'leafyrino-settings-export' && isRecord(root.files)
}

function looksLikeThemeJson(root: Record<string, unknown>): boolean {
  return isRecord(root.colors) && (isRecord(root.colors.messages) || isRecord(root.colors.splits))
}

function looksLikeCommandsJson(root: Record<string, unknown>): boolean {
  return Array.isArray(root.commands) && !('appearance' in root) && !('settings' in root)
}

function looksLikeWindowLayoutJson(root: Record<string, unknown>): boolean {
  return Array.isArray(root.windows) && !('appearance' in root) && !('settings' in root)
}

export function isChatterinoTransferBundle(value: unknown): boolean {
  if (!isRecord(value)) return false
  return isModernTransferBundle(value) || isLegacyTransferBundle(value)
}

/**
 * Unpacks a single JSON document exported from Chatterino-family clients:
 * - Modern Leafyrino / Moltorino / Jilchat transfer bundles (`format: "leafyrino-settings" | "moltorino-settings"`)
 * - Legacy Leafyrino / Jilchat full-file bundles (`format: "leafyrino-settings-export"`)
 * - Standalone `settings.json`, `commands.json`, `window-layout.json`, or Chatterino custom theme JSON.
 */
export function unpackChatterinoJsonValue(value: unknown): UnpackedChatterinoJson | null {
  if (!isRecord(value)) return null
  const warnings: string[] = []

  // 1. Legacy full-file export bundle (`format: "leafyrino-settings-export"`).
  if (isLegacyTransferBundle(value)) {
    const filesObj = isRecord(value.files) ? value.files : {}
    const settingsJson = isRecord(filesObj['settings.json']) ? filesObj['settings.json'] : undefined
    const commandsJson = isRecord(filesObj['commands.json']) ? filesObj['commands.json'] : undefined
    const windowLayoutJson = isRecord(filesObj['window-layout.json'])
      ? filesObj['window-layout.json']
      : undefined
    const customThemeJson = extractEmbeddedTheme(value.themes, settingsJson)

    return {
      ...(settingsJson ? { settingsJson } : {}),
      ...(commandsJson ? { commandsJson } : {}),
      ...(windowLayoutJson ? { windowLayoutJson } : {}),
      ...(customThemeJson ? { customThemeJson } : {}),
      files: {
        settings: settingsJson !== undefined,
        commands: commandsJson !== undefined,
        windowLayout: windowLayoutJson !== undefined,
      },
      bundleFormat: typeof value.format === 'string' ? value.format : 'leafyrino-settings-export',
      hintClientKind: 'leafyrino',
      warnings,
    }
  }

  // 2. Modern grouped-path export bundle (`format: "leafyrino-settings" | "moltorino-settings"`).
  if (isModernTransferBundle(value)) {
    const format = typeof value.format === 'string' ? value.format : ''
    if (typeof value.version === 'number' && value.version > 1) {
      warnings.push(
        `Export bundle uses schema version ${value.version}; imported all recognized keys.`,
      )
    }
    const settingsRoot: Record<string, unknown> = {}
    let settingEntries = 0

    if (isRecord(value.settings)) {
      for (const groupValue of Object.values(value.settings)) {
        if (!isRecord(groupValue)) continue
        for (const [settingPath, settingValue] of Object.entries(groupValue)) {
          setNestedValue(settingsRoot, settingPath, settingValue)
          settingEntries++
        }
      }
    }

    let commandsJson: unknown
    let windowLayoutJson: unknown
    if (isRecord(value.files)) {
      for (const [key, entry] of Object.entries(value.files)) {
        if (!isRecord(entry)) continue
        const target =
          typeof entry.target === 'string' ? entry.target.trim().toLowerCase() : key.toLowerCase()
        const payload = 'data' in entry ? entry.data : entry
        if (target === 'commands.json' || target === 'commands') {
          commandsJson = payload
        } else if (
          target === 'window-layout.json' ||
          target === 'layout' ||
          target === 'windowlayout'
        ) {
          windowLayoutJson = payload
        }
      }
    }

    const settingsJson = settingEntries > 0 ? settingsRoot : undefined
    const customThemeJson = extractEmbeddedTheme(value.themes, settingsJson)

    return {
      ...(settingsJson ? { settingsJson } : {}),
      ...(commandsJson !== undefined ? { commandsJson } : {}),
      ...(windowLayoutJson !== undefined ? { windowLayoutJson } : {}),
      ...(customThemeJson ? { customThemeJson } : {}),
      files: {
        settings: settingsJson !== undefined,
        commands: commandsJson !== undefined,
        windowLayout: windowLayoutJson !== undefined,
      },
      bundleFormat: format,
      hintClientKind: hintKindFromFormat(format),
      warnings,
    }
  }

  // 3. Standalone commands.json
  if (looksLikeCommandsJson(value)) {
    return {
      commandsJson: value,
      files: { settings: false, commands: true, windowLayout: false },
      warnings,
    }
  }

  // 4. Standalone window-layout.json
  if (looksLikeWindowLayoutJson(value)) {
    return {
      windowLayoutJson: value,
      files: { settings: false, commands: false, windowLayout: true },
      warnings,
    }
  }

  // 5. Standalone Chatterino theme JSON
  if (looksLikeThemeJson(value)) {
    return {
      customThemeJson: value,
      files: { settings: true, commands: false, windowLayout: false },
      warnings,
    }
  }

  // 6. Standalone settings.json (nested Chatterino settings document)
  return {
    settingsJson: value,
    files: { settings: true, commands: false, windowLayout: false },
    warnings,
  }
}

export function parseChatterinoJsonText(rawJson: string): UnpackedChatterinoJson {
  if (Buffer.byteLength(rawJson, 'utf8') > MAX_JSON_INPUT_BYTES) {
    throw new Error('Export JSON is too large (maximum 32 MiB).')
  }
  let parsed: unknown
  try {
    parsed = JSON.parse(rawJson.replace(/^\uFEFF/u, ''))
  } catch {
    throw new Error('Invalid JSON syntax.')
  }
  const unpacked = unpackChatterinoJsonValue(parsed)
  if (!unpacked) {
    throw new Error(
      'Expected a JSON object exported from Chatterino, Leafyrino, Moltorino, or a compatible fork.',
    )
  }
  return unpacked
}

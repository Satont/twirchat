import { open, readdir, realpath, stat } from 'node:fs/promises'
import { homedir } from 'node:os'
import { basename, dirname, extname, isAbsolute, join, resolve } from 'node:path'

import { isChatterinoTransferBundle, unpackChatterinoJsonValue } from './bundle'
import type { ChatterinoClientKind, ChatterinoSourceFiles } from './types'

const MAX_CONFIG_FILE_BYTES = 32 * 1024 * 1024

export interface ResolvedChatterinoPaths {
  sourcePath: string
  settingsDir: string
  rootDir: string
  exportFile?: string
  files: ChatterinoSourceFiles
  settingsFile: string | null
  commandsFile: string | null
  windowLayoutFile: string | null
  modifiedAt: number | null
}

export interface LoadedChatterinoFiles {
  paths: ResolvedChatterinoPaths
  sourceKind: 'directory' | 'bundle'
  bundleFormat?: string
  hintClientKind?: ChatterinoClientKind
  settingsJson: unknown
  commandsJson: unknown
  windowLayoutJson: unknown
  customThemeJson: unknown
  warnings: string[]
}

function expandHome(rawPath: string): string {
  const trimmed = rawPath.trim()
  if (trimmed === '~') return homedir()
  if (trimmed.startsWith('~/') || trimmed.startsWith('~\\')) {
    return join(homedir(), trimmed.slice(2))
  }
  return trimmed
}

async function statRegularFile(
  filePath: string,
): Promise<{ size: number; mtimeMs: number } | null> {
  try {
    const info = await stat(filePath)
    if (!info.isFile()) return null
    return { size: info.size, mtimeMs: info.mtimeMs }
  } catch {
    return null
  }
}

async function isDirectory(dirPath: string): Promise<boolean> {
  try {
    const info = await stat(dirPath)
    return info.isDirectory()
  } catch {
    return false
  }
}

async function inspectSettingsDirectory(
  sourcePath: string,
  settingsDir: string,
  rootDir: string,
): Promise<ResolvedChatterinoPaths | null> {
  const settingsPath = join(settingsDir, 'settings.json')
  const commandsPath = join(settingsDir, 'commands.json')
  const layoutPath = join(settingsDir, 'window-layout.json')

  const [settingsStat, commandsStat, layoutStat] = await Promise.all([
    statRegularFile(settingsPath),
    statRegularFile(commandsPath),
    statRegularFile(layoutPath),
  ])

  if (!settingsStat && !commandsStat && !layoutStat) {
    return null
  }

  const mtimes = [settingsStat?.mtimeMs, commandsStat?.mtimeMs, layoutStat?.mtimeMs].filter(
    (value): value is number => typeof value === 'number' && Number.isFinite(value),
  )

  return {
    sourcePath,
    settingsDir,
    rootDir,
    files: {
      settings: settingsStat !== null,
      commands: commandsStat !== null,
      windowLayout: layoutStat !== null,
    },
    settingsFile: settingsStat ? settingsPath : null,
    commandsFile: commandsStat ? commandsPath : null,
    windowLayoutFile: layoutStat ? layoutPath : null,
    modifiedAt: mtimes.length > 0 ? Math.max(...mtimes) : null,
  }
}

/**
 * Resolves a user-supplied path to a Chatterino-compatible settings directory.
 * Accepts the root profile folder (containing `Settings/`), the `Settings/` folder itself,
 * or a direct path to `settings.json`, `commands.json`, or `window-layout.json`.
 */
export async function resolveChatterinoPaths(
  rawPath: string,
): Promise<ResolvedChatterinoPaths | null> {
  const expanded = expandHome(rawPath)
  if (!expanded) return null
  const normalized = resolve(expanded)

  const fileStat = await statRegularFile(normalized)
  if (fileStat) {
    const fileName = basename(normalized).toLowerCase()
    if (
      fileName === 'settings.json' ||
      fileName === 'commands.json' ||
      fileName === 'window-layout.json'
    ) {
      const settingsDir = dirname(normalized)
      const rootDir =
        basename(settingsDir).toLowerCase() === 'settings' ? dirname(settingsDir) : settingsDir
      return inspectSettingsDirectory(rootDir, settingsDir, rootDir)
    }
    if (extname(fileName) === '.json') {
      const parentDir = dirname(normalized)
      return {
        sourcePath: normalized,
        settingsDir: parentDir,
        rootDir: parentDir,
        exportFile: normalized,
        files: { settings: true, commands: false, windowLayout: false },
        settingsFile: null,
        commandsFile: null,
        windowLayoutFile: null,
        modifiedAt: fileStat.mtimeMs,
      }
    }
    return null
  }

  if (!(await isDirectory(normalized))) {
    return null
  }

  // Case 1: User pointed directly at a folder containing settings.json / commands.json / window-layout.json.
  const direct = await inspectSettingsDirectory(
    normalized,
    normalized,
    basename(normalized).toLowerCase() === 'settings' ? dirname(normalized) : normalized,
  )
  if (direct) return direct

  // Case 2: Standard Chatterino root folder containing `Settings/` (or lowercase `settings/`).
  const nestedMatches = await Promise.all(
    ['Settings', 'settings'].map(async (child) => {
      const nested = join(normalized, child)
      return (await isDirectory(nested))
        ? inspectSettingsDirectory(normalized, nested, normalized)
        : null
    }),
  )
  return nestedMatches.find((item) => item !== null) ?? null
}

export interface DefaultCandidateEnv {
  platform?: NodeJS.Platform
  home?: string
  env?: NodeJS.ProcessEnv
}

export function defaultChatterinoCandidatePaths(options: DefaultCandidateEnv = {}): string[] {
  const platform = options.platform ?? process.platform
  const home = options.home ?? homedir()
  const env = options.env ?? process.env
  const candidates: string[] = []

  if (platform === 'win32') {
    const appData = env.APPDATA || join(home, 'AppData', 'Roaming')
    const localAppData = env.LOCALAPPDATA || join(home, 'AppData', 'Local')
    candidates.push(
      join(appData, 'Chatterino2'),
      join(appData, 'chatterino'),
      join(appData, 'Bluzyrino'),
      join(localAppData, 'Chatterino2'),
    )
  } else if (platform === 'darwin') {
    const appSupport = join(home, 'Library', 'Application Support')
    candidates.push(
      join(appSupport, 'chatterino'),
      join(appSupport, 'Chatterino2'),
      join(appSupport, 'Bluzyrino'),
    )
  } else {
    const xdgData =
      env.XDG_DATA_HOME && isAbsolute(env.XDG_DATA_HOME)
        ? env.XDG_DATA_HOME
        : join(home, '.local', 'share')
    const xdgConfig =
      env.XDG_CONFIG_HOME && isAbsolute(env.XDG_CONFIG_HOME)
        ? env.XDG_CONFIG_HOME
        : join(home, '.config')
    candidates.push(
      join(xdgData, 'chatterino'),
      join(home, '.local', 'share', 'chatterino'),
      join(home, '.var', 'app', 'com.chatterino.chatterino', 'data', 'chatterino'),
      join(home, '.var', 'app', 'com.chatterino.chatterino7', 'data', 'chatterino'),
      join(xdgData, 'Bluzyrino'),
      join(xdgData, 'bluzyrino'),
      join(xdgConfig, 'chatterino'),
    )
  }

  return [...new Set(candidates)]
}

export async function discoverChatterinoDirectories(
  options: DefaultCandidateEnv = {},
): Promise<ResolvedChatterinoPaths[]> {
  const candidates = defaultChatterinoCandidatePaths(options)
  const resolvedEntries = await Promise.all(
    candidates.map(async (candidate) => {
      const resolved = await resolveChatterinoPaths(candidate)
      if (!resolved) return null
      const canonical = await realpath(resolved.settingsDir).catch(() => resolved.settingsDir)
      return { resolved, canonical }
    }),
  )

  const found: ResolvedChatterinoPaths[] = []
  const seenRealPaths = new Set<string>()
  for (const entry of resolvedEntries) {
    if (!entry || seenRealPaths.has(entry.canonical)) continue
    seenRealPaths.add(entry.canonical)
    found.push(entry.resolved)
  }

  return found
}

async function readBoundedJsonFile(
  filePath: string,
  label: string,
  warnings: string[],
): Promise<unknown> {
  const handle = await open(filePath, 'r').catch(() => null)
  if (!handle) {
    warnings.push(`Could not open ${label}.`)
    return undefined
  }
  try {
    const info = await handle.stat()
    if (!info.isFile()) return undefined
    if (info.size > MAX_CONFIG_FILE_BYTES) {
      warnings.push(`Skipped ${label} because it exceeds 32 MiB.`)
      return undefined
    }
    const text = await handle.readFile('utf8')
    const cleaned = text.replace(/^\uFEFF/u, '')
    return JSON.parse(cleaned)
  } catch {
    warnings.push(`Could not parse ${label} as JSON.`)
    return undefined
  } finally {
    await handle.close()
  }
}

async function readCustomThemeJson(
  rootDir: string,
  settingsJson: unknown,
  warnings: string[],
): Promise<unknown> {
  if (!settingsJson || typeof settingsJson !== 'object' || Array.isArray(settingsJson)) {
    return undefined
  }
  const appearance = Reflect.get(settingsJson, 'appearance')
  if (!appearance || typeof appearance !== 'object' || Array.isArray(appearance)) {
    return undefined
  }
  const theme = Reflect.get(appearance, 'theme')
  if (!theme || typeof theme !== 'object' || Array.isArray(theme)) {
    return undefined
  }
  const themeName = Reflect.get(theme, 'name')
  if (typeof themeName !== 'string' || !themeName.trim()) {
    return undefined
  }
  // Prevent directory traversal when resolving custom theme names.
  const safeName = themeName.trim()
  if (
    safeName.includes('/') ||
    safeName.includes('\\') ||
    safeName.includes('..') ||
    safeName.length > 128
  ) {
    return undefined
  }

  const target = `${safeName.toLowerCase().replace(/\.json$/u, '')}.json`
  const themeMatches = await Promise.all(
    ['Themes', 'themes'].map(async (dirName) => {
      const themesDir = join(rootDir, dirName)
      if (!(await isDirectory(themesDir))) return null
      const entries = await readdir(themesDir).catch(() => [])
      const match = entries.find((entry) => entry.toLowerCase() === target)
      return match ? { filePath: join(themesDir, match), label: `Themes/${match}` } : null
    }),
  )
  const matchedTheme = themeMatches.find((item) => item !== null)
  if (!matchedTheme) return undefined
  return readBoundedJsonFile(matchedTheme.filePath, matchedTheme.label, warnings)
}

export async function loadChatterinoFiles(
  paths: ResolvedChatterinoPaths,
): Promise<LoadedChatterinoFiles> {
  const warnings: string[] = []
  if (paths.exportFile) {
    const raw = await readBoundedJsonFile(paths.exportFile, basename(paths.exportFile), warnings)
    const unpacked = unpackChatterinoJsonValue(raw)
    if (!unpacked) {
      throw new Error('The selected JSON file is not a valid Chatterino/fork export or config.')
    }
    return {
      paths: {
        ...paths,
        files: unpacked.files,
      },
      sourceKind: 'bundle',
      ...(unpacked.bundleFormat ? { bundleFormat: unpacked.bundleFormat } : {}),
      ...(unpacked.hintClientKind ? { hintClientKind: unpacked.hintClientKind } : {}),
      settingsJson: unpacked.settingsJson,
      commandsJson: unpacked.commandsJson,
      windowLayoutJson: unpacked.windowLayoutJson,
      customThemeJson: unpacked.customThemeJson,
      warnings: [...warnings, ...unpacked.warnings],
    }
  }

  const [settingsJson, commandsJson, windowLayoutJson] = await Promise.all([
    paths.settingsFile
      ? readBoundedJsonFile(paths.settingsFile, 'settings.json', warnings)
      : Promise.resolve(undefined),
    paths.commandsFile
      ? readBoundedJsonFile(paths.commandsFile, 'commands.json', warnings)
      : Promise.resolve(undefined),
    paths.windowLayoutFile
      ? readBoundedJsonFile(paths.windowLayoutFile, 'window-layout.json', warnings)
      : Promise.resolve(undefined),
  ])

  // If the user saved a Leafyrino/Moltorino export bundle as `settings.json`, unpack it automatically.
  if (isChatterinoTransferBundle(settingsJson)) {
    const unpacked = unpackChatterinoJsonValue(settingsJson)
    if (unpacked) {
      return {
        paths: {
          ...paths,
          files: unpacked.files,
        },
        sourceKind: 'bundle',
        ...(unpacked.bundleFormat ? { bundleFormat: unpacked.bundleFormat } : {}),
        ...(unpacked.hintClientKind ? { hintClientKind: unpacked.hintClientKind } : {}),
        settingsJson: unpacked.settingsJson,
        commandsJson: unpacked.commandsJson ?? commandsJson,
        windowLayoutJson: unpacked.windowLayoutJson ?? windowLayoutJson,
        customThemeJson: unpacked.customThemeJson,
        warnings: [...warnings, ...unpacked.warnings],
      }
    }
  }

  const customThemeJson = await readCustomThemeJson(paths.rootDir, settingsJson, warnings)

  return {
    paths,
    sourceKind: 'directory',
    settingsJson,
    commandsJson,
    windowLayoutJson,
    customThemeJson,
    warnings,
  }
}

import { logger } from '@twirchat/shared/logger'

const log = logger('system-fonts')

const COMMAND_TIMEOUT_MS = 5000
const MAX_FONT_NAME_LENGTH = 120

function hasControlChar(value: string): boolean {
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index)
    if (code < 0x20 || code === 0x7f) return true
  }
  return false
}

const MACOS_FONTS_SCRIPT =
  'ObjC.import("AppKit"); $.NSFontManager.sharedFontManager.availableFontFamilies.js.map(function (name) { return name.js }).join("\\n")'

const WINDOWS_FONTS_SCRIPT =
  '[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Add-Type -AssemblyName System.Drawing; (New-Object System.Drawing.Text.InstalledFontCollection).Families | ForEach-Object { $_.Name }'

interface CommandResult {
  code: number
  output: string
}

export interface SystemFontLoaderOptions {
  platform: NodeJS.Platform
  run(command: string[]): Promise<CommandResult>
}

export function systemFontListCommands(platform: NodeJS.Platform): string[][] {
  if (platform === 'darwin') {
    return [['osascript', '-l', 'JavaScript', '-e', MACOS_FONTS_SCRIPT]]
  }
  if (platform === 'win32') {
    return [['powershell', '-NoProfile', '-NonInteractive', '-Command', WINDOWS_FONTS_SCRIPT]]
  }
  return [['fc-list', '--format=%{family[0]}\\n']]
}

export function parseSystemFontFamilies(output: string): string[] {
  const unique = new Map<string, string>()
  for (const rawLine of output.split(/\r?\n/u)) {
    const family = rawLine.trim()
    if (!family || family.length > MAX_FONT_NAME_LENGTH) continue
    // macOS AppKit exposes private dot-prefixed UI fonts (e.g. .SF NS, .AppleSystemUIFont).
    if (family.startsWith('.')) continue
    if (hasControlChar(family)) continue
    const key = family.toLowerCase()
    if (!unique.has(key)) unique.set(key, family)
  }
  return [...unique.values()].toSorted((left, right) =>
    left.localeCompare(right, undefined, { sensitivity: 'base' }),
  )
}

export function createSystemFontLoader(options: SystemFontLoaderOptions) {
  let cached: string[] | null = null
  let inFlight: Promise<string[]> | null = null

  async function query(): Promise<string[]> {
    for (const command of systemFontListCommands(options.platform)) {
      try {
        // Try platform font-listing commands in preference order.
        // eslint-disable-next-line no-await-in-loop
        const result = await options.run(command)
        if (result.code === 0) return parseSystemFontFamilies(result.output)
      } catch (error) {
        log.warn('System font discovery command failed', {
          command: command[0],
          error: String(error),
        })
      }
    }
    return []
  }

  async function list(params?: { refresh?: boolean }): Promise<string[]> {
    const refresh = params?.refresh === true
    if (!refresh && cached !== null) return cached
    if (inFlight) return inFlight

    const promise = query()
      .then((fonts) => {
        if (fonts.length > 0) cached = fonts
        return fonts
      })
      .finally(() => {
        if (inFlight === promise) inFlight = null
      })

    inFlight = promise
    return promise
  }

  return { list }
}

async function runCommandWithTimeout(command: string[]): Promise<CommandResult> {
  const child = Bun.spawn(command, {
    stdin: 'ignore',
    stdout: 'pipe',
    stderr: 'ignore',
    windowsHide: true,
  })
  let timedOut = false
  const timer = setTimeout(() => {
    timedOut = true
    try {
      child.kill()
    } catch {
      /* Process already exited. */
    }
  }, COMMAND_TIMEOUT_MS)
  try {
    const [code, output] = await Promise.all([child.exited, new Response(child.stdout).text()])
    if (timedOut) return { code: -1, output: '' }
    return { code, output }
  } finally {
    clearTimeout(timer)
  }
}

export const systemFonts = createSystemFontLoader({
  platform: process.platform,
  run: runCommandWithTimeout,
})

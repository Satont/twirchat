import { spawn } from 'node:child_process'
import { readFileSync, unlinkSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { Language } from '@twirchat/shared/types'

export interface ChildWindowSettings {
  language: Language
  theme: string
  customPalette: unknown
}

export interface ImageChildWindowRequest {
  kind: 'image'
  src: string
  settings: ChildWindowSettings
}

export type ChildWindowRequest = ImageChildWindowRequest

const KIND_ARG = '--child-window='
const SRC_ARG = '--child-window-src='
const SETTINGS_ARG = '--child-window-settings='
const REQUEST_ARG = '--child-window-request='

function parseLanguage(value: unknown): Language | null {
  if (value === 'en' || value === 'ru') return value
  return null
}

function parseSettings(value: unknown): ChildWindowSettings | null {
  if (typeof value !== 'object' || value === null) return null
  const language = parseLanguage('language' in value ? value.language : undefined)
  const theme = 'theme' in value ? value.theme : undefined
  const customPalette = 'customPalette' in value ? value.customPalette : undefined
  if (!language || typeof theme !== 'string') return null
  return { language, theme, customPalette }
}

function parseRequest(value: unknown): ChildWindowRequest | null {
  if (typeof value !== 'object' || value === null) return null
  const kind = 'kind' in value ? value.kind : undefined
  const src = 'src' in value ? value.src : undefined
  const settings = parseSettings('settings' in value ? value.settings : undefined)
  if (kind === 'image' && typeof src === 'string' && src && settings) {
    return { kind: 'image', src, settings }
  }
  return null
}

function parseRequestFile(path: string): ChildWindowRequest | null {
  try {
    const parsed: unknown = JSON.parse(readFileSync(path, 'utf8'))
    return parseRequest(parsed)
  } catch {
    return null
  } finally {
    try {
      unlinkSync(path)
    } catch {}
  }
}

function parseLegacySettings(value: string): ChildWindowSettings | null {
  try {
    return parseSettings(JSON.parse(value))
  } catch {
    return null
  }
}

export function parseChildWindowArgs(argv: readonly string[]): ChildWindowRequest | null {
  let kind: string | null = null
  let src: string | null = null
  let settings: ChildWindowSettings | null = null
  for (const arg of argv) {
    if (arg.startsWith(REQUEST_ARG)) return parseRequestFile(arg.slice(REQUEST_ARG.length))
    if (arg.startsWith(KIND_ARG)) kind = arg.slice(KIND_ARG.length)
    else if (arg.startsWith(SRC_ARG)) src = arg.slice(SRC_ARG.length)
    else if (arg.startsWith(SETTINGS_ARG))
      settings = parseLegacySettings(arg.slice(SETTINGS_ARG.length))
  }
  if (kind === 'image' && src && settings) return { kind: 'image', src, settings }
  return null
}

function stripChildWindowArgs(argv: readonly string[]): string[] {
  return argv.filter(
    (arg) =>
      !arg.startsWith(KIND_ARG) &&
      !arg.startsWith(SRC_ARG) &&
      !arg.startsWith(SETTINGS_ARG) &&
      !arg.startsWith(REQUEST_ARG),
  )
}

function yieldToEventLoop(): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, 0)
  })
}

export async function spawnChildWindow(request: ChildWindowRequest): Promise<void> {
  await yieldToEventLoop()

  const requestPath = join(
    tmpdir(),
    `twirchat-child-window-${process.pid}-${Date.now()}-${Math.random().toString(16).slice(2)}.json`,
  )
  const payload = JSON.stringify(request)
  await writeFile(requestPath, payload, { encoding: 'utf8', mode: 0o600 })

  const args = [...stripChildWindowArgs(process.argv.slice(1))]
  args.push(`${REQUEST_ARG}${requestPath}`)

  const child = spawn(process.execPath, args, {
    detached: true,
    stdio: 'ignore',
    env: process.env,
  })
  child.unref()
}

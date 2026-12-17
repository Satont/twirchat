import { spawn } from 'node:child_process'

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

function parseLanguage(value: unknown): Language | null {
  if (value === 'en' || value === 'ru') return value
  return null
}

function parseSettings(value: string): ChildWindowSettings | null {
  try {
    const parsed: unknown = JSON.parse(value)
    if (typeof parsed !== 'object' || parsed === null) return null
    const language = parseLanguage('language' in parsed ? parsed.language : undefined)
    const theme = 'theme' in parsed ? parsed.theme : undefined
    const customPalette = 'customPalette' in parsed ? parsed.customPalette : undefined
    if (!language || typeof theme !== 'string') return null
    return { language, theme, customPalette }
  } catch {
    return null
  }
}

export function parseChildWindowArgs(argv: readonly string[]): ChildWindowRequest | null {
  let kind: string | null = null
  let src: string | null = null
  let settings: ChildWindowSettings | null = null
  for (const arg of argv) {
    if (arg.startsWith(KIND_ARG)) kind = arg.slice(KIND_ARG.length)
    else if (arg.startsWith(SRC_ARG)) src = arg.slice(SRC_ARG.length)
    else if (arg.startsWith(SETTINGS_ARG)) settings = parseSettings(arg.slice(SETTINGS_ARG.length))
  }
  if (kind === 'image' && src && settings) return { kind: 'image', src, settings }
  return null
}

function stripChildWindowArgs(argv: readonly string[]): string[] {
  return argv.filter(
    (arg) => !arg.startsWith(KIND_ARG) && !arg.startsWith(SRC_ARG) && !arg.startsWith(SETTINGS_ARG),
  )
}

export function spawnChildWindow(request: ChildWindowRequest): void {
  const args = [...stripChildWindowArgs(process.argv.slice(1))]
  args.push(`${KIND_ARG}${request.kind}`)
  args.push(`${SRC_ARG}${request.src}`)
  args.push(`${SETTINGS_ARG}${JSON.stringify(request.settings)}`)

  const child = spawn(process.execPath, args, {
    detached: true,
    stdio: 'ignore',
    env: process.env,
  })
  child.unref()
}

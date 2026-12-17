import { spawn } from 'node:child_process'

export interface ImageChildWindowRequest {
  kind: 'image'
  src: string
}

export type ChildWindowRequest = ImageChildWindowRequest

const KIND_ARG = '--child-window='
const SRC_ARG = '--child-window-src='

export function parseChildWindowArgs(argv: readonly string[]): ChildWindowRequest | null {
  let kind: string | null = null
  let src: string | null = null
  for (const arg of argv) {
    if (arg.startsWith(KIND_ARG)) kind = arg.slice(KIND_ARG.length)
    else if (arg.startsWith(SRC_ARG)) src = arg.slice(SRC_ARG.length)
  }
  if (kind === 'image' && src) return { kind: 'image', src }
  return null
}

function stripChildWindowArgs(argv: readonly string[]): string[] {
  return argv.filter((arg) => !arg.startsWith(KIND_ARG) && !arg.startsWith(SRC_ARG))
}

export function spawnChildWindow(request: ChildWindowRequest): void {
  const args = [...stripChildWindowArgs(process.argv.slice(1))]
  args.push(`${KIND_ARG}${request.kind}`)
  if (request.kind === 'image') args.push(`${SRC_ARG}${request.src}`)

  const child = spawn(process.execPath, args, {
    detached: true,
    stdio: 'ignore',
    env: process.env,
  })
  child.unref()
}

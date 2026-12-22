import { createConnection } from 'node:net'
import { join, resolve } from 'node:path'

import { logger } from '@twirchat/shared/logger'

const log = logger('dev-postgres')

const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1', '::1'])
const DOCKER_POSTGRES_PORT = 5432
const PORT_PROBE_TIMEOUT_MS = 500
const BACKEND_DIR = resolve(import.meta.dir, '..')

export interface LocalPostgresTarget {
  hostname: string
  port: number
}

export type EnsurePostgresResult =
  | { kind: 'skipped'; reason: 'missing_database_url' | 'non_local_database_url' }
  | { kind: 'already_running'; hostname: string; port: number }
  | { kind: 'started'; hostname: string; port: number }

export interface EnsureDevPostgresOptions {
  databaseUrl?: string
  composeFile?: string
  cwd?: string
  isPortReachable?: (hostname: string, port: number) => Promise<boolean>
  startDockerCompose?: (composeFile: string, cwd: string) => Promise<number>
}

export function parseLocalPostgresTarget(
  databaseUrl: string | undefined,
): LocalPostgresTarget | undefined {
  const trimmed = databaseUrl?.trim()
  if (!trimmed) return undefined
  let parsed: URL
  try {
    parsed = new URL(trimmed)
  } catch {
    return undefined
  }
  if (parsed.protocol !== 'postgres:' && parsed.protocol !== 'postgresql:') return undefined
  const hostname = parsed.hostname.replace(/^\[|\]$/g, '').toLowerCase()
  if (!LOCAL_HOSTS.has(hostname)) return undefined
  const port = parsed.port ? Number(parsed.port) : DOCKER_POSTGRES_PORT
  if (!Number.isInteger(port) || port !== DOCKER_POSTGRES_PORT) return undefined
  return { hostname, port }
}

export function checkPortReachable(
  hostname: string,
  port: number,
  timeoutMs = PORT_PROBE_TIMEOUT_MS,
): Promise<boolean> {
  return new Promise((resolvePromise) => {
    let settled = false
    const socket = createConnection({ host: hostname, port })
    const finish = (reachable: boolean) => {
      if (settled) return
      settled = true
      socket.destroy()
      resolvePromise(reachable)
    }
    socket.setTimeout(timeoutMs)
    socket.once('connect', () => finish(true))
    socket.once('timeout', () => finish(false))
    socket.once('error', () => finish(false))
  })
}

async function runDockerComposeUp(composeFile: string, cwd: string): Promise<number> {
  try {
    const child = Bun.spawn(['docker', 'compose', '-f', composeFile, 'up', '-d', '--wait'], {
      cwd,
      stdout: 'inherit',
      stderr: 'inherit',
    })
    return await child.exited
  } catch (error) {
    throw new Error(
      `Could not run "docker compose" to start PostgreSQL: ${error instanceof Error ? error.message : String(error)}`,
      { cause: error },
    )
  }
}

export async function ensureDevPostgres(
  options: EnsureDevPostgresOptions = {},
): Promise<EnsurePostgresResult> {
  const databaseUrl = options.databaseUrl ?? process.env.DATABASE_URL
  if (!databaseUrl?.trim()) {
    return { kind: 'skipped', reason: 'missing_database_url' }
  }

  const target = parseLocalPostgresTarget(databaseUrl)
  if (!target) {
    return { kind: 'skipped', reason: 'non_local_database_url' }
  }

  const isPortReachable = options.isPortReachable ?? checkPortReachable
  if (await isPortReachable(target.hostname, target.port)) {
    return { kind: 'already_running', hostname: target.hostname, port: target.port }
  }

  const cwd = options.cwd ?? BACKEND_DIR
  const composeFile = options.composeFile ?? join(cwd, 'docker-compose.yml')
  log.info('Local PostgreSQL is not reachable, starting Docker Compose container...', {
    hostname: target.hostname,
    port: target.port,
  })

  const startDockerCompose = options.startDockerCompose ?? runDockerComposeUp
  const exitCode = await startDockerCompose(composeFile, cwd)
  if (exitCode !== 0) {
    throw new Error(
      `Failed to start PostgreSQL with Docker Compose (exit code ${exitCode}). Ensure Docker is running or start PostgreSQL manually.`,
    )
  }

  log.info('PostgreSQL is ready', { hostname: target.hostname, port: target.port })
  return { kind: 'started', hostname: target.hostname, port: target.port }
}

if (import.meta.main) {
  ensureDevPostgres().catch((error: unknown) => {
    log.error('PostgreSQL dev bootstrap failed', {
      err: error instanceof Error ? error.message : String(error),
    })
    process.exit(1)
  })
}

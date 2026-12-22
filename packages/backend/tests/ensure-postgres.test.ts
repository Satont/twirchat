import { describe, expect, test } from 'bun:test'

import {
  checkPortReachable,
  ensureDevPostgres,
  parseLocalPostgresTarget,
} from '../scripts/ensure-postgres'

describe('parseLocalPostgresTarget', () => {
  test('parses local postgres URLs on port 5432', () => {
    expect(
      parseLocalPostgresTarget('postgres://twirchat:twirchat@localhost:5432/twirchat'),
    ).toEqual({
      hostname: 'localhost',
      port: 5432,
    })
    expect(parseLocalPostgresTarget('postgresql://twirchat:twirchat@127.0.0.1/twirchat')).toEqual({
      hostname: '127.0.0.1',
      port: 5432,
    })
    expect(parseLocalPostgresTarget('postgres://twirchat:twirchat@[::1]:5432/twirchat')).toEqual({
      hostname: '::1',
      port: 5432,
    })
  })

  test('ignores remote hosts, custom ports, and invalid URLs', () => {
    expect(parseLocalPostgresTarget('postgres://user:pass@db.example.com:5432/app')).toBeUndefined()
    expect(parseLocalPostgresTarget('postgres://user:pass@localhost:5433/app')).toBeUndefined()
    expect(parseLocalPostgresTarget('http://localhost:5432')).toBeUndefined()
    expect(parseLocalPostgresTarget('not-a-url')).toBeUndefined()
    expect(parseLocalPostgresTarget('')).toBeUndefined()
    expect(parseLocalPostgresTarget(undefined)).toBeUndefined()
  })
})

describe('checkPortReachable', () => {
  test('detects an open and closed local TCP port', async () => {
    const server = Bun.listen({
      hostname: '127.0.0.1',
      port: 0,
      socket: {
        data() {},
      },
    })
    const { port } = server
    try {
      expect(await checkPortReachable('127.0.0.1', port)).toBe(true)
    } finally {
      server.stop(true)
    }
    expect(await checkPortReachable('127.0.0.1', port)).toBe(false)
  })
})

describe('ensureDevPostgres', () => {
  test('skips when DATABASE_URL is missing', async () => {
    let called = false
    const result = await ensureDevPostgres({
      databaseUrl: '',
      startDockerCompose: async () => {
        called = true
        return 0
      },
    })
    expect(result).toEqual({ kind: 'skipped', reason: 'missing_database_url' })
    expect(called).toBe(false)
  })

  test('skips when DATABASE_URL is non-local', async () => {
    let called = false
    const result = await ensureDevPostgres({
      databaseUrl: 'postgres://user:pass@prod.db.internal:5432/twirchat',
      startDockerCompose: async () => {
        called = true
        return 0
      },
    })
    expect(result).toEqual({ kind: 'skipped', reason: 'non_local_database_url' })
    expect(called).toBe(false)
  })

  test('does not invoke Docker Compose when local PostgreSQL is already reachable', async () => {
    let called = false
    const result = await ensureDevPostgres({
      databaseUrl: 'postgres://twirchat:twirchat@localhost:5432/twirchat',
      isPortReachable: async () => true,
      startDockerCompose: async () => {
        called = true
        return 0
      },
    })
    expect(result).toEqual({ kind: 'already_running', hostname: 'localhost', port: 5432 })
    expect(called).toBe(false)
  })

  test('starts Docker Compose when local PostgreSQL is not reachable', async () => {
    const calls: Array<{ composeFile: string; cwd: string }> = []
    const result = await ensureDevPostgres({
      databaseUrl: 'postgres://twirchat:twirchat@localhost:5432/twirchat',
      cwd: '/tmp/backend',
      isPortReachable: async () => false,
      startDockerCompose: async (composeFile, cwd) => {
        calls.push({ composeFile, cwd })
        return 0
      },
    })
    expect(result).toEqual({ kind: 'started', hostname: 'localhost', port: 5432 })
    expect(calls).toEqual([{ composeFile: '/tmp/backend/docker-compose.yml', cwd: '/tmp/backend' }])
  })

  test('throws when Docker Compose exits non-zero', async () => {
    await expect(
      ensureDevPostgres({
        databaseUrl: 'postgres://twirchat:twirchat@localhost:5432/twirchat',
        isPortReachable: async () => false,
        startDockerCompose: async () => 1,
      }),
    ).rejects.toThrow('Failed to start PostgreSQL with Docker Compose (exit code 1)')
  })
})

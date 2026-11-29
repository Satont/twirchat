import type { Database } from 'bun:sqlite'

import { getDb } from './db'

export function readSettingValue(key: string, database: Database = getDb()): string | null {
  return (
    database.query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?').get(key)
      ?.value ?? null
  )
}

export function writeSettingValue({ key, value }: { key: string; value: string }): void {
  getDb().run(
    'INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
    [key, value],
  )
}

import { getDb } from './db'

export function readSettingValue(key: string): string | null {
  return (
    getDb().query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?').get(key)
      ?.value ?? null
  )
}

export function writeSettingValue({ key, value }: { key: string; value: string }): void {
  getDb().run(
    'INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
    [key, value],
  )
}

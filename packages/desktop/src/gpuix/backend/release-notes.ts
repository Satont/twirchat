import { logger } from '@twirchat/shared'
import { z } from 'zod'

import { shouldReuseCachedReleaseNotes } from '../../changelog-config'
import { releaseNotesApiUrl, releasePageUrl } from '../../release-urls'
import { getDb } from '../../store/db'

const log = logger('gpuix-backend')

// Only the most recently fetched version is cached.
const CACHE_KEY = 'gpuix_release_notes_cache'
const LAST_SEEN_VERSION_KEY = 'gpuix_last_seen_version'

const cachedReleaseNotesSchema = z.object({
  version: z.string(),
  releaseNotes: z.string(),
  publishedAt: z.string(),
  htmlUrl: z.string(),
})

type CachedReleaseNotes = z.infer<typeof cachedReleaseNotesSchema>

function readSetting(key: string): string | null {
  const row = getDb()
    .query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?')
    .get(key)
  return row?.value ?? null
}

function writeSetting(key: string, value: string): void {
  getDb().run(
    'INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
    [key, value],
  )
}

function readCachedReleaseNotes(version: string): CachedReleaseNotes | null {
  const value = readSetting(CACHE_KEY)
  if (value === null) return null

  try {
    const parsed = cachedReleaseNotesSchema.safeParse(JSON.parse(value))
    if (!parsed.success || parsed.data.version !== version) return null
    return parsed.data
  } catch {
    return null
  }
}

const githubReleaseSchema = z.object({
  tag_name: z.string().min(1).optional(),
  body: z.string().nullable().optional(),
  published_at: z.string().nullable().optional(),
  html_url: z.string().nullable().optional(),
})

async function getReleaseNotes({
  version,
}: {
  version: string
}): Promise<CachedReleaseNotes | null> {
  const cached = readCachedReleaseNotes(version)
  // Preview remounts must not burn the unauthenticated GitHub API limit.
  if (cached && shouldReuseCachedReleaseNotes()) return cached

  const url = releaseNotesApiUrl(version)
  try {
    const res = await fetch(url, {
      headers: {
        Accept: 'application/vnd.github+json',
        'User-Agent': 'TwirChat',
      },
      signal: AbortSignal.timeout(10_000),
    })
    if (!res.ok) return cached
    const release = githubReleaseSchema.parse(await res.json())
    const notes = {
      version: release.tag_name?.replace(/^v/u, '') ?? version,
      releaseNotes: release.body ?? '',
      publishedAt: release.published_at ?? '',
      htmlUrl: release.html_url ?? releasePageUrl(version),
    }
    if (notes.releaseNotes) writeSetting(CACHE_KEY, JSON.stringify(notes))
    return notes
  } catch (error) {
    log.warn('Could not load release notes', { version, error: String(error) })
    return cached
  }
}

export const releaseNotesApi = {
  getReleaseNotes,
  async getLastSeenVersion(): Promise<string | null> {
    return readSetting(LAST_SEEN_VERSION_KEY)
  },
  async setLastSeenVersion({ version }: { version: string }): Promise<void> {
    writeSetting(LAST_SEEN_VERSION_KEY, version)
  },
}

export type ReleaseNotesApi = typeof releaseNotesApi

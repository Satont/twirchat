import { logger } from '@twirchat/shared'
import { z } from 'zod'

import { getDb } from '../../store/db'

const log = logger('gpuix-backend')

// Only the most recently fetched version is cached.
const CACHE_KEY = 'gpuix_release_notes_cache'

const cachedReleaseNotesSchema = z.object({
  version: z.string(),
  releaseNotes: z.string(),
  publishedAt: z.string(),
  htmlUrl: z.string(),
})

type CachedReleaseNotes = z.infer<typeof cachedReleaseNotesSchema>

function readCachedReleaseNotes(version: string): CachedReleaseNotes | null {
  const row = getDb()
    .query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?')
    .get(CACHE_KEY)
  if (!row) return null

  try {
    const parsed = cachedReleaseNotesSchema.safeParse(JSON.parse(row.value))
    if (!parsed.success || parsed.data.version !== version) return null
    return parsed.data
  } catch {
    return null
  }
}

function writeCachedReleaseNotes(notes: CachedReleaseNotes): void {
  getDb().run(
    'INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
    [CACHE_KEY, JSON.stringify(notes)],
  )
}

const githubReleaseSchema = z.object({
  tag_name: z.string().min(1).optional(),
  body: z.string().nullable().optional(),
  published_at: z.string().nullable().optional(),
  html_url: z.string().nullable().optional(),
})

export async function getReleaseNotes({
  version,
}: {
  version: string
}): Promise<CachedReleaseNotes | null> {
  const cached = readCachedReleaseNotes(version)
  // Preview remounts must not burn the unauthenticated GitHub API limit.
  const preview = process.env.TWIRCHAT_CHANGELOG_PREVIEW === '1'
  if (preview && cached && process.env.TWIRCHAT_RELEASE_NOTES_REFRESH !== '1') return cached

  const url = `https://api.github.com/repos/Satont/twirchat/releases/tags/v${version}`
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
      htmlUrl: release.html_url ?? `https://github.com/Satont/twirchat/releases/tag/v${version}`,
    }
    if (notes.releaseNotes) writeCachedReleaseNotes(notes)
    return notes
  } catch (error) {
    log.warn('Could not load release notes', { version, error: String(error) })
    return cached
  }
}

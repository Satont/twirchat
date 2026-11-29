import { expect, spyOn, test } from 'bun:test'

import { initDb } from '../src/store/db'
import { createDesktopApiFixture } from './desktop-api-fixture'

const version = '1.2.3'
const releaseUrl = 'https://api.github.com/repos/Satont/twirchat/releases/tags/v1.2.3'

test('desktop changelog reads and replaces the raw last seen version', async () => {
  const database = initDb(':memory:')
  try {
    const api = createDesktopApiFixture('changelog-version-test')
    expect(await api.getLastSeenVersion()).toBeNull()
    database.run('INSERT INTO settings (key, value) VALUES (?, ?)', [
      'gpuix_last_seen_version',
      '1.0.0',
    ])
    expect(await api.getLastSeenVersion()).toBe('1.0.0')
    await api.setLastSeenVersion({ version: '2.0.0-rc.1' })
    expect(await api.getLastSeenVersion()).toBe('2.0.0-rc.1')
    expect(
      database
        .query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?')
        .get('gpuix_last_seen_version'),
    ).toEqual({ value: '2.0.0-rc.1' })
    await api.setLastSeenVersion({ version: '' })
    expect(await api.getLastSeenVersion()).toBe('')
  } finally {
    database.close()
  }
})

test('desktop release notes reuse a versioned cache in preview and on fetch failure', async () => {
  const database = initDb(':memory:')
  const preview = process.env.TWIRCHAT_CHANGELOG_PREVIEW
  const refresh = process.env.TWIRCHAT_RELEASE_NOTES_REFRESH
  const nodeEnv = process.env.NODE_ENV
  const { preconnect } = globalThis.fetch
  const fetchMock = spyOn(globalThis, 'fetch').mockImplementation(
    Object.assign(
      async () => {
        throw new Error('Unexpected release notes request.')
      },
      { preconnect },
    ),
  )
  try {
    const api = createDesktopApiFixture('release-notes-test')
    process.env.NODE_ENV = 'production'
    process.env.TWIRCHAT_CHANGELOG_PREVIEW = '1'
    delete process.env.TWIRCHAT_RELEASE_NOTES_REFRESH
    fetchMock.mockResolvedValueOnce(Response.json({ tag_name: `v${version}`, body: 'Changes' }))
    const notes = {
      version,
      releaseNotes: 'Changes',
      publishedAt: '',
      htmlUrl: 'https://github.com/Satont/twirchat/releases/tag/v1.2.3',
    }
    expect(await api.getReleaseNotes({ version })).toEqual(notes)
    expect(fetchMock).toHaveBeenCalledWith(releaseUrl, {
      headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'TwirChat' },
      signal: expect.any(AbortSignal),
    })
    expect(await api.getReleaseNotes({ version })).toEqual(notes)
    expect(fetchMock).toHaveBeenCalledTimes(1)

    process.env.TWIRCHAT_RELEASE_NOTES_REFRESH = '1'
    fetchMock.mockResolvedValueOnce(Response.json({ body: 42 }))
    expect(await api.getReleaseNotes({ version })).toEqual(notes)
    expect(fetchMock).toHaveBeenCalledTimes(2)

    fetchMock.mockResolvedValueOnce(new Response(null, { status: 404 }))
    expect(await api.getReleaseNotes({ version: '1.2.4' })).toBeNull()
    expect(fetchMock).toHaveBeenCalledTimes(3)
  } finally {
    fetchMock.mockRestore()
    if (nodeEnv === undefined) delete process.env.NODE_ENV
    else process.env.NODE_ENV = nodeEnv
    if (preview === undefined) delete process.env.TWIRCHAT_CHANGELOG_PREVIEW
    else process.env.TWIRCHAT_CHANGELOG_PREVIEW = preview
    if (refresh === undefined) delete process.env.TWIRCHAT_RELEASE_NOTES_REFRESH
    else process.env.TWIRCHAT_RELEASE_NOTES_REFRESH = refresh
    database.close()
  }
})

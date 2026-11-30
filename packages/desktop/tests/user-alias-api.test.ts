import { expect, test } from 'bun:test'

import { initDb } from '../src/store/db'
import { createDesktopApiFixture } from './desktop-api-fixture'

const twitchUser = { platform: 'twitch', platformUserId: '42' } satisfies Parameters<
  ReturnType<typeof createDesktopApiFixture>['removeUserAlias']
>[0]

test('desktop aliases round-trip the stored identity and delete on empty input', async () => {
  const database = initDb(':memory:')
  try {
    database.run(
      `INSERT INTO user_aliases (platform, platform_user_id, alias, created_at, updated_at)
       VALUES ('twitch', '42', 'Saved alias', 123, 456)`,
    )
    const api = createDesktopApiFixture('user-alias-test')
    expect(await api.getUserAliases()).toEqual([
      { ...twitchUser, alias: 'Saved alias', createdAt: 123, updatedAt: 456 },
    ])

    await api.setUserAlias({ ...twitchUser, alias: '  New alias  ' })
    expect(await api.getUserAliases()).toMatchObject([
      { ...twitchUser, alias: '  New alias  ', createdAt: 123 },
    ])

    const kickUser = { ...twitchUser, platform: 'kick' } satisfies Parameters<
      typeof api.removeUserAlias
    >[0]
    await api.setUserAlias({ ...kickUser, alias: 'Another alias' })
    await api.setUserAlias({ ...twitchUser, alias: '' })
    expect(await api.getUserAliases()).toMatchObject([{ ...kickUser, alias: 'Another alias' }])
    await api.removeUserAlias(kickUser)
    expect(await api.getUserAliases()).toEqual([])
  } finally {
    database.close()
  }
})

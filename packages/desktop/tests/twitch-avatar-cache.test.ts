import { describe, expect, mock, test } from 'bun:test'

import { createTwitchAvatarResolver } from '../src/platforms/twitch/avatar-cache'

describe('createTwitchAvatarResolver', () => {
  test('fetches avatar from backend twitch user endpoint and caches it', async () => {
    const calls: string[] = []
    const resolver = createTwitchAvatarResolver({
      fetchFn: Object.assign(
        mock(async (input: string | URL | Request) => {
          const url = String(input)
          calls.push(url)

          return Response.json({
            user: {
              profile_image_url: 'https://example.com/avatar.png',
            },
          })
        }),
        { preconnect: fetch.preconnect },
      ),
    })

    const first = await resolver({ authorId: '12345' })
    const second = await resolver({ authorId: '12345' })

    expect(first).toBe('https://example.com/avatar.png')
    expect(second).toBe('https://example.com/avatar.png')
    expect(calls).toHaveLength(1)
    expect(calls[0]).toContain('/api/twitch/user?userId=12345')
  })

  test('bounds cached user entries with LRU eviction', async () => {
    let fetchCount = 0
    const resolver = createTwitchAvatarResolver({
      fetchFn: Object.assign(
        mock(async (input: string | URL | Request) => {
          fetchCount++
          const id = new URL(String(input)).searchParams.get('userId') ?? ''
          return Response.json({
            user: {
              profile_image_url: `https://example.com/${id}.png`,
            },
          })
        }),
        { preconnect: fetch.preconnect },
      ),
    })

    for (let index = 0; index < 2005; index++) {
      // eslint-disable-next-line no-await-in-loop
      await resolver({ authorId: String(index) })
    }
    expect(fetchCount).toBe(2005)

    // Most recent entry is still cached; oldest entries were evicted.
    await resolver({ authorId: '2004' })
    expect(fetchCount).toBe(2005)
    await resolver({ authorId: '0' })
    expect(fetchCount).toBe(2006)
  })
})

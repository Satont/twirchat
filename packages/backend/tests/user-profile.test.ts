import { describe, expect, test } from 'bun:test'

import { createUserProfileService } from '../src/api/user-profile'
import { literal, required } from './literal'

const defaultHistory = [
  { user_login: 'oldname', first_timestamp: '2020-01-01', last_timestamp: '2023-01-01' },
  { user_login: 'viewer', first_timestamp: '2023-01-02', last_timestamp: '2026-11-01' },
]

function fixture(failSection = '', failureStatus = 403, nameHistory: unknown = defaultHistory) {
  const calls: { url: URL; transport: 'helix' | 'public'; init?: RequestInit }[] = []
  async function request(transport: 'helix' | 'public', url: string, init?: RequestInit) {
    const parsed = new URL(url)
    calls.push({ url: parsed, transport, init })
    if (parsed.pathname.includes(failSection) && failSection)
      return new Response('', { status: failureStatus })
    if (parsed.pathname === '/helix/users')
      return Response.json({
        data: [
          {
            id: parsed.searchParams.has('login') ? '100' : '200',
            login: 'viewer',
            display_name: 'Viewer',
            profile_image_url: 'https://example.org/avatar.png',
            description: 'Bio',
            broadcaster_type: 'affiliate',
          },
        ],
      })
    if (parsed.pathname === '/helix/streams')
      return Response.json({
        data: [
          {
            title: 'Live stream',
            game_name: 'Game',
            viewer_count: 10,
            started_at: '2026-11-02T10:00:00Z',
          },
        ],
      })
    if (parsed.pathname === '/helix/videos')
      return Response.json({ data: [{ created_at: '2026-11-01T10:00:00Z' }] })
    if (parsed.pathname === '/helix/chat/color')
      return Response.json({ data: [{ color: '#123456' }] })
    if (parsed.pathname === '/v1/users/viewer')
      return Response.json({ pronoun_id: 'hehim', alt_pronoun_id: 'theythem' })
    if (parsed.pathname === '/v1/pronouns')
      return Response.json({
        hehim: { subject: 'He', object: 'Him' },
        theythem: { subject: 'They', object: 'Them' },
      })
    if (parsed.pathname === '/namehistory/200') return Response.json(nameHistory)
    throw new Error(`Unexpected source ${parsed}`)
  }
  const service = createUserProfileService({
    fetch: (url, init) => request('public', url, init),
    helix: (url, init) => {
      expect(init?.timeoutMs).toBe(12_000)
      return request('helix', url, init)
    },
  })
  return { calls, service }
}
const input = {
  platform: literal('twitch'),
  platformUserId: '200',
  channelSlug: 'creator',
}
describe('user profile sources', () => {
  test('normalizes public live, pronoun, observed name and role sources', async () => {
    const { service, calls } = fixture()
    const result = await service(input)
    expect(result).toMatchObject({
      id: '200',
      login: 'viewer',
      pronouns: 'He/Him / They/Them',
      roles: { broadcaster: false },
      live: { title: 'Live stream', viewers: 10 },
      lastLive: '2026-11-01T10:00:00Z',
    })
    expect(result.errors.map(({ section }) => section).toSorted()).toEqual(['followers', 'roles'])
    expect(result.nameHistory?.map((entry) => entry.login)).toEqual(['viewer', 'oldname'])
    const urlsFor = (transport: 'helix' | 'public') =>
      calls
        .filter((call) => call.transport === transport)
        .map((call) => call.url.href)
        .toSorted()
    expect(urlsFor('helix')).toEqual([
      'https://api.twitch.tv/helix/chat/color?user_id=200',
      'https://api.twitch.tv/helix/streams?user_id=200',
      'https://api.twitch.tv/helix/users?id=200',
      'https://api.twitch.tv/helix/users?login=creator',
      'https://api.twitch.tv/helix/videos?user_id=200&type=archive&first=1',
    ])
    expect(urlsFor('public')).toEqual([
      'https://api.pronouns.alejo.io/v1/pronouns',
      'https://api.pronouns.alejo.io/v1/users/viewer',
      'https://logs.zonian.dev/namehistory/200',
    ])
    for (const { init } of calls) expect(init?.signal).toBeInstanceOf(AbortSignal)
    expect(
      required(calls.find((call) => call.url.hostname === 'logs.zonian.dev')).init?.headers,
    ).toBeUndefined()
    expect(
      required(calls.find((call) => call.url.hostname === 'api.pronouns.alejo.io')).init?.headers,
    ).toBeUndefined()
  })
  test.each([
    ['0042', '?id=0042'],
    ['#0042', '?login=0042'],
  ])('preserves the role lookup parameter for %s', async (channelSlug, query) => {
    const { service, calls } = fixture()
    await service({ ...input, channelSlug })
    expect(calls.map(({ url }) => url.href)).toContain(`https://api.twitch.tv/helix/users${query}`)
  })

  test('partial source failure preserves other data and does not invent an offline state', async () => {
    const { service } = fixture('/helix/streams')
    const result = await service(input)
    expect(result.live).toBeUndefined()
    expect(result.color).toBe('#123456')
    expect(result.errors).toContainEqual({ section: 'live', message: 'Source returned HTTP 403.' })
  })
  test('a missing pronoun profile skips definitions without a section error', async () => {
    const { service, calls } = fixture('/v1/users/viewer', 404)
    const result = await service(input)
    expect(result.pronouns).toBeUndefined()
    expect(result.errors.some(({ section }) => section === 'pronouns')).toBe(false)
    expect(calls.some(({ url }) => url.pathname === '/v1/pronouns')).toBe(false)
  })
  test('a missing name history still reports a section error', async () => {
    const { service } = fixture('/namehistory/200', 404)
    const result = await service(input)
    expect(result.nameHistory).toBeUndefined()
    expect(result.errors).toContainEqual({
      section: 'nameHistory',
      message: 'Source returned HTTP 404.',
    })
    expect(result.login).toBe('viewer')
  })
  test('name history keeps the last 50 valid logins in reverse source order', async () => {
    const history = Array.from({ length: 52 }, (_, index) => ({ user_login: `name${index}` }))
    const { service } = fixture('', 403, [...history, null, { user_login: 123 }])
    const result = await service(input)
    expect(result.nameHistory?.map(({ login }) => login)).toEqual(
      Array.from({ length: 50 }, (_, index) => `name${51 - index}`),
    )
    expect(result.errors.some(({ section }) => section === 'nameHistory')).toBe(false)
  })
  test('name history omits malformed timestamps without dropping valid logins', async () => {
    const { service } = fixture('', 403, [
      { user_login: 'older', first_timestamp: 123, last_timestamp: '2023-01-01' },
      {
        user_login: 'newer',
        first_timestamp: '2024-01-01',
        last_timestamp: { date: '2025-01-01' },
      },
      { user_login: 'latest', first_timestamp: null },
    ])
    const result = await service(input)
    expect(result.nameHistory).toEqual([
      { login: 'latest' },
      { login: 'newer', firstSeen: '2024-01-01' },
      { login: 'older', lastSeen: '2023-01-01' },
    ])
    expect(result.errors.some(({ section }) => section === 'nameHistory')).toBe(false)
  })
  test('a non-array history response fails only that section', async () => {
    const { service } = fixture('', 403, { data: [] })
    const result = await service(input)
    expect(result.nameHistory).toBeUndefined()
    expect(result.errors).toContainEqual({
      section: 'nameHistory',
      message: 'Name history returned an invalid response.',
    })
    expect(result.login).toBe('viewer')
  })
  test('validates numeric IDs before external requests', async () => {
    const { service, calls } = fixture()
    await expect(service({ ...input, platformUserId: '../secret' })).rejects.toThrow('numeric')
    expect(calls).toHaveLength(0)
  })
})

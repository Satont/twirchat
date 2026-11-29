import { afterEach, expect, spyOn, test } from 'bun:test'

import type { Platform } from '@twirchat/shared'

import { exchangeKickCode, handleKickCallback, refreshKickToken } from '../src/auth/kick'
import { config } from '../src/config'
import { KickOAuthSessionStore } from '../src/db/index'
import { authRoutes } from '../src/routes/auth'
import { getEmoteSetById, getUserByConnection } from '../src/seventv/client'
import { sevenTVEventEmoteValueSchema, sevenTVEventSchema } from '../src/seventv/event-schemas'
import { desktopMessageSchema } from '../src/ws/message-schema'

const originalFetch = globalThis.fetch
afterEach(() => {
  globalThis.fetch = originalFetch
})

test('only Kick account authorization is exposed by the backend', () => {
  expect(Object.keys(authRoutes).sort()).toEqual([
    '/api/auth/kick/exchange',
    '/api/auth/kick/legacy-start',
    '/api/auth/kick/refresh',
    '/api/auth/kick/start',
    '/auth/kick/callback',
  ])
  expect(
    desktopMessageSchema.safeParse({
      type: 'auth_start_twitch',
      codeChallenge: 'challenge',
      state: 'state',
    }).success,
  ).toBe(false)
})

test('OAuth request boundaries reject malformed JSON and wrong field types before exchange', async () => {
  let calls = 0
  globalThis.fetch = Object.assign(
    async () => {
      calls++
      throw new Error('Invalid requests must not reach the token endpoint.')
    },
    { preconnect: originalFetch.preconnect },
  )
  const invalidRequests = [
    {
      route: authRoutes['/api/auth/kick/start'],
      body: '{"codeChallenge":"","state":"s","redirectUri":"r"}',
      error: 'codeChallenge, state, and redirectUri are required',
    },
    {
      route: authRoutes['/api/auth/kick/exchange'],
      body: '{"code":42,"codeVerifier":"v","redirectUri":"r"}',
      error: 'code, codeVerifier, and redirectUri are required',
    },
    {
      route: authRoutes['/api/auth/kick/refresh'],
      body: '{"refreshToken":null}',
      error: 'refreshToken is required',
    },
  ]
  await Promise.all(
    invalidRequests.flatMap(({ route, body, error }) =>
      ['{', 'null', body].map(async (value) => {
        const response = await route.POST(
          new Request('http://local', { method: 'POST', body: value }),
        )
        expect(response.status).toBe(400)
        expect(await response.json()).toEqual({ error })
      }),
    ),
  )
  expect(calls).toBe(0)
})

test('OAuth token responses require actual string credentials rather than a claimed type', async () => {
  globalThis.fetch = Object.assign(async () => Response.json({ access_token: 42 }), {
    preconnect: originalFetch.preconnect,
  })
  await expect(exchangeKickCode('code', 'verifier', 'http://local/callback')).rejects.toThrow()
})

test('Kick code exchanges send the same grant form but retain distinct response requirements', async () => {
  const consume = spyOn(KickOAuthSessionStore, 'consume').mockResolvedValue({
    clientSecret: 'fixture-client',
    codeVerifier: 'legacy verifier +',
  })
  const requests: {
    url: unknown
    method: string | undefined
    contentType: string | null
    body: string
  }[] = []
  let rejected = false
  globalThis.fetch = Object.assign(
    async (url: Parameters<typeof fetch>[0], init?: RequestInit) => {
      if (!(init?.body instanceof URLSearchParams)) throw new Error('Expected a Kick form body')
      requests.push({
        url,
        method: init.method,
        contentType: new Headers(init.headers).get('content-type'),
        body: init.body.toString(),
      })
      return rejected
        ? new Response('fixture rejection', { status: 403 })
        : Response.json({ access_token: 'fixture-token' })
    },
    { preconnect: originalFetch.preconnect },
  )
  const desktopRedirect = 'http://localhost:43891/fixture/callback'
  const desktopVerifier = 'desktop verifier +'
  try {
    expect(await exchangeKickCode('code +', desktopVerifier, desktopRedirect)).toEqual({
      accessToken: 'fixture-token',
      expiresIn: undefined,
      refreshToken: undefined,
      scope: [],
    })
    await expect(handleKickCallback('code +', 'state')).rejects.toMatchObject({
      name: 'ZodError',
      issues: ['refresh_token', 'expires_in', 'token_type', 'scope'].map((field) =>
        expect.objectContaining({ code: 'invalid_type', path: [field] }),
      ),
    })
    rejected = true
    await expect(exchangeKickCode('code +', desktopVerifier, desktopRedirect)).rejects.toThrow(
      'Kick token exchange failed: 403 fixture rejection',
    )
    await expect(handleKickCallback('code +', 'state')).rejects.toThrow(
      'Kick token exchange failed: 403 fixture rejection',
    )
    expect(requests).toEqual(
      [
        { redirectUri: desktopRedirect, verifier: desktopVerifier },
        { redirectUri: config.KICK_REDIRECT_URI, verifier: 'legacy verifier +' },
        { redirectUri: desktopRedirect, verifier: desktopVerifier },
        { redirectUri: config.KICK_REDIRECT_URI, verifier: 'legacy verifier +' },
      ].map(({ redirectUri, verifier }) => ({
        url: 'https://id.kick.com/oauth/token',
        method: 'POST',
        contentType: 'application/x-www-form-urlencoded',
        body: new URLSearchParams([
          ['grant_type', 'authorization_code'],
          ['client_id', config.KICK_CLIENT_ID],
          ['client_secret', config.KICK_CLIENT_SECRET],
          ['redirect_uri', redirectUri],
          ['code', 'code +'],
          ['code_verifier', verifier],
        ]).toString(),
      })),
    )
  } finally {
    consume.mockRestore()
  }
})

test('Kick refresh ignores scope while exchange validates it', async () => {
  globalThis.fetch = Object.assign(
    async () => Response.json({ access_token: 'fixture-token', scope: ['chat:write'] }),
    { preconnect: originalFetch.preconnect },
  )
  await expect(refreshKickToken('fixture-refresh')).resolves.toEqual({
    accessToken: 'fixture-token',
    expiresIn: undefined,
    refreshToken: undefined,
  })
  await expect(exchangeKickCode('code', 'verifier', 'http://local/callback')).rejects.toMatchObject(
    {
      issues: [expect.objectContaining({ code: 'invalid_type', path: ['scope'] })],
    },
  )
})

test('7TV events verify nested image files and retain typed event variants', () => {
  const value = {
    id: 'emote',
    name: 'Alias',
    data: {
      animated: false,
      host: { url: '//cdn.7tv.app', files: [{ name: '1x.webp', width: 32 }] },
    },
  }
  expect(sevenTVEventEmoteValueSchema.safeParse(value).success).toBe(true)
  expect(
    sevenTVEventEmoteValueSchema.safeParse({
      ...value,
      data: { ...value.data, host: { ...value.data.host, files: [{ name: 42 }] } },
    }).success,
  ).toBe(false)
  expect(
    sevenTVEventSchema.safeParse({
      type: 'emote_set.update',
      body: { id: 'set', pushed: [{ key: 'emotes', type: 'emote', index: 0, value }] },
    }).success,
  ).toBe(true)
  expect(
    sevenTVEventSchema.safeParse({
      type: 'emote_set.update',
      body: { id: 'set', pushed: [{ key: 'emotes', type: 'emote', index: 0, value: null }] },
    }).success,
  ).toBe(false)
})

test('GraphQL nullable lookups represent a missing user or emote set without inventing data', async () => {
  globalThis.fetch = Object.assign(
    async () =>
      Response.json({ data: { users: { userByConnection: null }, emoteSets: { emoteSet: null } } }),
    { preconnect: originalFetch.preconnect },
  )
  expect(await getUserByConnection('TWITCH', '42')).toBeNull()
  expect(await getEmoteSetById('set')).toBeNull()
})

test('desktop protocol preserves full platform IDs without widening feature subsets', () => {
  const platforms: Platform[] = ['twitch', 'kick', 'youtube', 'vkplay']
  for (const platform of platforms) {
    const logout = desktopMessageSchema.parse({ type: 'auth_logout', platform })
    expect(logout.type).toBe('auth_logout')
    if (logout.type === 'auth_logout') expect(logout.platform).toBe(platform)
    expect(desktopMessageSchema.safeParse({ type: 'auth_start', platform }).success).toBe(
      platform === 'kick' || platform === 'youtube',
    )
    expect(
      desktopMessageSchema.safeParse({
        type: 'donation_watch',
        channels: [{ platform, channel: 'viewer' }],
      }).success,
    ).toBe(platform === 'twitch' || platform === 'kick')
  }
  for (const platform of ['Twitch', 'kick ', 'unknown']) {
    expect(desktopMessageSchema.safeParse({ type: 'auth_logout', platform }).success).toBe(false)
  }
})

test('desktop protocol validates branch-specific fields and permits unknown future fields', () => {
  expect(
    desktopMessageSchema.safeParse({
      type: 'seventv_resubscribe',
      subscriptions: [{ platform: 'twitch', channelId: 42 }],
    }).success,
  ).toBe(false)
  expect(
    desktopMessageSchema.safeParse({
      type: 'youtube_chat_subscribe',
      subscriptionId: 'one',
      channelId: 'channel',
      videoId: 42,
    }).success,
  ).toBe(false)
  expect(desktopMessageSchema.parse({ type: 'ping', futureField: true })).toEqual({ type: 'ping' })
})

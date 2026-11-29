import { expect, mock, spyOn, test } from 'bun:test'

import type { UserProfileRequest } from '@twirchat/shared/user-profile'

import { ClientStore } from '../src/db/index'
import { createUserProfileRoutes } from '../src/routes/user-profile'

const path = 'http://localhost/api/user-profile'
const profile = { platform: 'twitch', platformUserId: '00123', channelSlug: '#Some_Channel' }

function request(body: string, authenticated = true) {
  return new Request(path, {
    method: 'POST',
    headers: authenticated ? { 'X-Client-Secret': 'fixture' } : {},
    body,
  })
}

test('requires a desktop client before reading the profile request body', async () => {
  const service = mock(async () => ({ id: '00123', errors: [] }))
  const route = createUserProfileRoutes(service)['/api/user-profile']
  const req = request('not JSON', false)
  const response = await route.POST(req)
  expect(response.status).toBe(401)
  expect(req.bodyUsed).toBe(false)
  expect(service).not.toHaveBeenCalled()
})

test('validates profile input without changing IDs or route error responses', async () => {
  const upsert = spyOn(ClientStore, 'upsert').mockResolvedValue({
    secret: 'fixture',
    createdAt: new Date(),
    lastSeenAt: new Date(),
  })
  const service = mock(async (input: UserProfileRequest) => ({
    id: input.platformUserId,
    errors: [],
  }))
  const route = createUserProfileRoutes(service)['/api/user-profile']
  try {
    const invalid = await Promise.all(
      [
        { ...profile, platform: 'kick' },
        { ...profile, platformUserId: 123 },
        { ...profile, platformUserId: '@123' },
        { ...profile, platformUserId: ' 123' },
        { ...profile, channelSlug: 'a'.repeat(33) },
        { ...profile, platformUserId: '123\n' },
      ].map(async (input) => {
        const response = await route.POST(request(JSON.stringify(input)))
        return { status: response.status, body: await response.json() }
      }),
    )
    expect(invalid).toEqual(
      Array.from({ length: 6 }, () => ({
        status: 400,
        body: { error: 'Invalid Twitch profile request.' },
      })),
    )
    const body = JSON.stringify({ ...profile, username: 'ignored' }).padEnd(16_384)
    const tooLarge = await route.POST(request(`${body} `))
    expect(tooLarge.status).toBe(413)
    expect(await tooLarge.json()).toEqual({ error: 'Profile request is too large.' })
    const malformed = await route.POST(request('not JSON'))
    expect(malformed.status).toBe(502)
    expect(await malformed.json()).toEqual({ error: 'Unable to load this Twitch profile.' })
    expect(service).not.toHaveBeenCalled()

    const valid = await route.POST(request(body))
    expect(valid.status).toBe(200)
    expect(await valid.json()).toEqual({ id: '00123', errors: [] })
    expect(service).toHaveBeenCalledWith(profile)

    service.mockRejectedValueOnce(new Error('fixture failure'))
    const failed = await route.POST(request(JSON.stringify(profile)))
    expect(failed.status).toBe(502)
    expect(await failed.json()).toEqual({ error: 'Unable to load this Twitch profile.' })
    expect(upsert).toHaveBeenCalledWith('fixture')
  } finally {
    upsert.mockRestore()
  }
})

import { afterEach, beforeEach, expect, test } from 'bun:test'

import { generateCodeChallenge } from '@twirchat/shared/pkce'

import {
  authorizeDonateX,
  DONATEX_REDIRECT_URI,
  refreshDonateX,
  revokeDonateX,
} from '../src/auth/donatex'
import {
  DonationOAuthError,
  DonationOAuthNotEnabled,
  DonationOAuthReconnectRequired,
} from '../src/auth/donations'

const originalClientId = process.env.TWIRCHAT_DONATEX_CLIENT_ID

beforeEach(() => {
  process.env.TWIRCHAT_DONATEX_CLIENT_ID = 'donatex-public-client'
})

afterEach(() => {
  if (originalClientId === undefined) delete process.env.TWIRCHAT_DONATEX_CLIENT_ID
  else process.env.TWIRCHAT_DONATEX_CLIENT_ID = originalClientId
})

function beginSignIn(request?: (url: URL, init: RequestInit) => Promise<Response>) {
  const controller = new AbortController()
  const browser = Promise.withResolvers<URL>()
  const result = authorizeDonateX({
    signal: controller.signal,
    openBrowser: async (url) => browser.resolve(new URL(url)),
    request,
    now: () => 1_700_000_000_000,
  })
  const authorization = Promise.race([
    browser.promise,
    result.then(() => {
      throw new Error('Sign-in finished before opening the browser.')
    }),
  ])
  return {
    result,
    authorization,
    async cancel() {
      controller.abort(new Error('Canceled'))
      await result.catch(() => {})
    },
  }
}

function formBody(body: RequestInit['body']): URLSearchParams {
  if (body instanceof URLSearchParams) return new URLSearchParams(body)
  if (typeof body === 'string') return new URLSearchParams(body)
  throw new Error('Expected URLSearchParams or string form body.')
}

test('DonateX PKCE sign-in verifies state, exchanges code without client_secret, and closes loopback', async () => {
  const tokenCalls: { url: string; body: URLSearchParams }[] = []
  const signIn = beginSignIn(async (url, init) => {
    const body = formBody(init.body)
    tokenCalls.push({ url: url.href, body })
    return Response.json({
      access_token: 'donatex-access',
      refresh_token: 'donatex-refresh',
      expires_in: 3600,
      token_type: 'Bearer',
      scope: 'offline_access donations.subscribe',
    })
  })

  try {
    const authorization = await signIn.authorization
    expect(authorization.origin + authorization.pathname).toBe(
      'https://donatex.gg/api/connect/authorize',
    )
    expect(authorization.searchParams.get('client_id')).toBe('donatex-public-client')
    expect(authorization.searchParams.get('redirect_uri')).toBe(DONATEX_REDIRECT_URI)
    expect(authorization.searchParams.get('response_type')).toBe('code')
    expect(authorization.searchParams.get('scope')).toBe('offline_access donations.subscribe')
    expect(authorization.searchParams.get('code_challenge_method')).toBe('S256')
    expect(authorization.searchParams.has('client_secret')).toBe(false)

    const state = authorization.searchParams.get('state')
    const challenge = authorization.searchParams.get('code_challenge')
    if (!state || !challenge) throw new Error('Expected state and PKCE challenge.')

    const wrongHost = await fetch(DONATEX_REDIRECT_URI.replace('127.0.0.1', 'localhost'))
    expect(wrongHost.status).toBe(404)

    const wrongState = await fetch(`${DONATEX_REDIRECT_URI}?state=wrong&code=abc`)
    expect(wrongState.status).toBe(400)

    const reply = await fetch(`${DONATEX_REDIRECT_URI}?state=${state}&code=auth-code-123`)
    expect(reply.ok).toBe(true)
    expect(reply.headers.get('cache-control')).toBe('no-store')
    expect(reply.headers.get('referrer-policy')).toBe('no-referrer')

    const tokens = await signIn.result
    expect(tokens).toEqual({
      accessToken: 'donatex-access',
      refreshToken: 'donatex-refresh',
      expiresAt: 1_700_003_600_000,
    })

    expect(tokenCalls).toHaveLength(1)
    expect(tokenCalls[0]?.url).toBe('https://donatex.gg/api/connect/token')
    expect(tokenCalls[0]?.body.get('grant_type')).toBe('authorization_code')
    expect(tokenCalls[0]?.body.get('code')).toBe('auth-code-123')
    expect(tokenCalls[0]?.body.get('redirect_uri')).toBe(DONATEX_REDIRECT_URI)
    expect(tokenCalls[0]?.body.get('client_id')).toBe('donatex-public-client')
    expect(tokenCalls[0]?.body.has('client_secret')).toBe(false)

    const verifier = tokenCalls[0]?.body.get('code_verifier')
    if (!verifier) throw new Error('Expected code_verifier.')
    expect(generateCodeChallenge(verifier)).toBe(challenge)

    await expect(fetch(DONATEX_REDIRECT_URI)).rejects.toThrow()
  } finally {
    await signIn.cancel()
  }
})

test('DonateX rejects callback error and missing required scope', async () => {
  const denied = beginSignIn()
  try {
    const state = (await denied.authorization).searchParams.get('state')
    if (!state) throw new Error('Expected OAuth state.')
    const rejected = denied.result.catch((error: unknown) => error)
    const reply = await fetch(`${DONATEX_REDIRECT_URI}?state=${state}&error=access_denied`)
    expect(reply.status).toBe(400)
    expect(await rejected).toBeInstanceOf(DonationOAuthError)
  } finally {
    await denied.cancel()
  }

  const wrongScope = beginSignIn(async () =>
    Response.json({
      access_token: 'donatex-access',
      refresh_token: 'donatex-refresh',
      expires_in: 3600,
      token_type: 'Bearer',
      scope: 'offline_access donations.read',
    }),
  )
  try {
    const state = (await wrongScope.authorization).searchParams.get('state')
    if (!state) throw new Error('Expected OAuth state.')
    const rejected = wrongScope.result.catch((error: unknown) => error)
    await fetch(`${DONATEX_REDIRECT_URI}?state=${state}&code=ok`)
    expect(await rejected).toBeInstanceOf(DonationOAuthError)
  } finally {
    await wrongScope.cancel()
  }
})

test('canceling DonateX releases the fixed loopback port for the next sign-in', async () => {
  const first = beginSignIn()
  await first.authorization
  const canceled = first.result.catch((error: unknown) => error)
  const stopping = first.cancel()
  const next = beginSignIn()
  try {
    await expect(next.authorization).resolves.toBeInstanceOf(URL)
    expect(await canceled).toEqual(new Error('Canceled'))
  } finally {
    await Promise.all([stopping, next.cancel()])
  }
})

test('DonateX refresh rotates tokens, reports reconnect on invalid_grant, and revoke posts token', async () => {
  const rotated = await refreshDonateX({
    refreshToken: 'old-refresh',
    signal: new AbortController().signal,
    now: () => 2_000_000_000_000,
    request: async (url, init) => {
      expect(url.href).toBe('https://donatex.gg/api/connect/token')
      const body = formBody(init.body)
      expect(body.get('grant_type')).toBe('refresh_token')
      expect(body.get('refresh_token')).toBe('old-refresh')
      expect(body.get('client_id')).toBe('donatex-public-client')
      expect(body.has('client_secret')).toBe(false)
      return Response.json({
        access_token: 'new-access',
        refresh_token: 'new-refresh',
        expires_in: 3600,
        token_type: 'Bearer',
      })
    },
  })
  expect(rotated).toEqual({
    accessToken: 'new-access',
    refreshToken: 'new-refresh',
    expiresAt: 2_000_003_600_000,
  })

  await expect(
    refreshDonateX({
      refreshToken: 'expired-refresh',
      signal: new AbortController().signal,
      request: async () => Response.json({ error: 'invalid_grant' }, { status: 400 }),
    }),
  ).rejects.toBeInstanceOf(DonationOAuthReconnectRequired)

  let revokedBody: URLSearchParams | undefined
  await revokeDonateX({
    refreshToken: 'new-refresh',
    request: async (url, init) => {
      expect(url.href).toBe('https://donatex.gg/api/connect/revoke')
      revokedBody = formBody(init.body)
      return new Response(null, { status: 200 })
    },
  })
  expect(revokedBody?.get('token')).toBe('new-refresh')
  expect(revokedBody?.get('client_id')).toBe('donatex-public-client')
  expect(revokedBody?.has('client_secret')).toBe(false)

  delete process.env.TWIRCHAT_DONATEX_CLIENT_ID
  await expect(
    authorizeDonateX({
      signal: new AbortController().signal,
      openBrowser: async () => {},
    }),
  ).rejects.toBeInstanceOf(DonationOAuthNotEnabled)
})

import type { DonationOAuthTokens } from '@twirchat/shared/donations'
import {
  codeChallengeParams,
  generateCodeChallenge,
  generateCodeVerifier,
  generateState,
} from '@twirchat/shared/pkce'
import { z } from 'zod'

import { getDonateXDesktopClientId } from './client-config'
import {
  DonationOAuthError,
  DonationOAuthNotEnabled,
  DonationOAuthReconnectRequired,
} from './donations'

const ORIGIN = 'https://donatex.gg'
const CONNECT_BASE = `${ORIGIN}/api/connect`
const SCOPE = 'offline_access donations.subscribe'
const REQUIRED_SCOPE = 'donations.subscribe'
const PORT = 45827
const HOST = `127.0.0.1:${PORT}`
const CALLBACK_PATH = '/auth/donatex/callback'
export const DONATEX_REDIRECT_URI = `http://${HOST}${CALLBACK_PATH}`

const SIGN_IN_TIMEOUT_MS = 5 * 60_000
const REQUEST_TIMEOUT_MS = 15_000

const bearerToken = z
  .string()
  .min(1)
  .max(8192)
  .regex(/^[A-Za-z0-9._~+/-]+=*$/u)
const refreshTokenSchema = z.string().min(1).max(8192)
const providerCode = z.string().regex(/^[\x20-\x7e]{1,4096}$/u)

export const donateXTokensSchema = z.object({
  accessToken: bearerToken,
  refreshToken: refreshTokenSchema,
  expiresAt: z.number().int().positive(),
})

const tokenResponse = z.object({
  access_token: bearerToken,
  refresh_token: refreshTokenSchema.nullish(),
  expires_in: z.number().int().positive().max(1_000_000_000),
  token_type: z.string().refine((value) => value.toLowerCase() === 'bearer'),
  scope: z
    .string()
    .refine((value) => value.split(/\s+/u).includes(REQUIRED_SCOPE))
    .optional(),
})

const invalidRefreshResponse = z.object({
  error: z.enum(['invalid_grant', 'invalid_token', 'unauthorized_client']),
})

const privateHeaders = {
  'Cache-Control': 'no-store',
  'Referrer-Policy': 'no-referrer',
  'X-Content-Type-Options': 'nosniff',
  Connection: 'close',
}

type TokenFetch = (url: URL, init: RequestInit) => Promise<Response>

interface AuthorizeDonateXOptions {
  signal: AbortSignal
  openBrowser: (url: string) => Promise<void>
  request?: TokenFetch
  now?: () => number
}

interface RefreshDonateXOptions {
  refreshToken: string
  signal: AbortSignal
  request?: TokenFetch
  now?: () => number
}

interface RevokeDonateXOptions {
  refreshToken: string
  request?: TokenFetch
}

type TokenGrant =
  | { kind: 'code'; code: string; codeVerifier: string }
  | { kind: 'refresh'; refreshToken: string }

function requireClientId(): string {
  const clientId = getDonateXDesktopClientId()
  if (!clientId) throw new DonationOAuthNotEnabled('donatex')
  return clientId
}

function reply(message: string, status = 200): Response {
  return new Response(message, { status, headers: privateHeaders })
}

function listen(handler: (request: Request) => Response) {
  try {
    return Bun.serve({
      hostname: '127.0.0.1',
      port: PORT,
      maxRequestBodySize: 16_384,
      idleTimeout: 5,
      fetch: handler,
    })
  } catch {
    throw new DonationOAuthError(
      `Could not open the local DonateX sign-in port ${PORT}. Try again.`,
    )
  }
}

async function requestTokens(
  clientId: string,
  grant: TokenGrant,
  signal: AbortSignal,
  request: TokenFetch = fetch,
  now: () => number = Date.now,
): Promise<DonationOAuthTokens> {
  const body = new URLSearchParams({ client_id: clientId })
  if (grant.kind === 'code') {
    body.set('grant_type', 'authorization_code')
    body.set('code', grant.code)
    body.set('redirect_uri', DONATEX_REDIRECT_URI)
    body.set('code_verifier', grant.codeVerifier)
  } else {
    body.set('grant_type', 'refresh_token')
    body.set('refresh_token', grant.refreshToken)
  }

  const response = await request(new URL(`${CONNECT_BASE}/token`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body,
    redirect: 'manual',
    signal: AbortSignal.any([signal, AbortSignal.timeout(REQUEST_TIMEOUT_MS)]),
  }).catch(() => {
    signal.throwIfAborted()
    throw new DonationOAuthError('Could not reach DonateX. Try again.')
  })

  const value: unknown = await response.json().catch(() => null)
  signal.throwIfAborted()

  if (!response.ok) {
    if (
      grant.kind === 'refresh' &&
      (response.status === 401 || invalidRefreshResponse.safeParse(value).success)
    )
      throw new DonationOAuthReconnectRequired('donatex')
    throw new DonationOAuthError('Could not authorize DonateX. Try again.')
  }

  const parsed = tokenResponse.safeParse(value)
  if (!parsed.success) throw new DonationOAuthError('Invalid DonateX authorization response.')
  const { access_token, refresh_token, expires_in } = parsed.data
  const refreshToken = refresh_token ?? (grant.kind === 'refresh' ? grant.refreshToken : null)
  if (!refreshToken) throw new DonationOAuthError('Invalid DonateX authorization response.')

  return {
    accessToken: access_token,
    refreshToken,
    expiresAt: now() + expires_in * 1000,
  }
}

export async function authorizeDonateX({
  signal,
  openBrowser,
  request = fetch,
  now = Date.now,
}: AuthorizeDonateXOptions): Promise<DonationOAuthTokens> {
  signal.throwIfAborted()
  const clientId = requireClientId()

  const timeout = AbortSignal.timeout(SIGN_IN_TIMEOUT_MS)
  const cancellation = AbortSignal.any([signal, timeout])
  const state = generateState()
  const verifier = generateCodeVerifier()
  const callback = Promise.withResolvers<string>()
  let consumed = false

  const server = listen((req) => {
    const url = new URL(req.url)
    if (req.headers.get('host') !== HOST || req.method !== 'GET' || url.pathname !== CALLBACK_PATH)
      return reply('Not found.', 404)
    if (consumed || cancellation.aborted) return reply('This sign-in has ended.', 410)
    if (url.searchParams.get('state') !== state) return reply('Invalid sign-in state.', 400)

    consumed = true
    const code = providerCode.safeParse(url.searchParams.get('code'))
    if (url.searchParams.has('error') || !code.success) {
      callback.reject(new DonationOAuthError('DonateX sign-in did not complete.'))
      return reply('Sign-in did not complete. Return to TwirChat to try again.', 400)
    }

    callback.resolve(code.data)
    return reply('Sign-in received. You can close this tab and return to TwirChat.')
  })

  const authorize = new URL(`${CONNECT_BASE}/authorize`)
  authorize.search = new URLSearchParams({
    client_id: clientId,
    redirect_uri: DONATEX_REDIRECT_URI,
    response_type: 'code',
    scope: SCOPE,
    state,
    ...codeChallengeParams(generateCodeChallenge(verifier)),
  }).toString()

  let stopping: Promise<void> | undefined
  const cancel = () => {
    callback.reject(cancellation.reason)
    stopping ??= server.stop(true)
    stopping.catch(() => {})
  }
  cancellation.addEventListener('abort', cancel, { once: true })

  try {
    Promise.resolve()
      .then(() => {
        cancellation.throwIfAborted()
        return openBrowser(authorize.href)
      })
      .catch(() => {
        callback.reject(new DonationOAuthError('Could not open your browser. Try again.'))
      })
    const code = await callback.promise
    cancellation.throwIfAborted()
    return await requestTokens(
      clientId,
      { kind: 'code', code, codeVerifier: verifier },
      cancellation,
      request,
      now,
    )
  } catch (error) {
    if (timeout.aborted) throw new DonationOAuthError('DonateX sign-in timed out. Try again.')
    throw error
  } finally {
    cancellation.removeEventListener('abort', cancel)
    await (stopping ?? server.stop())
  }
}

export function refreshDonateX({
  refreshToken,
  signal,
  request = fetch,
  now = Date.now,
}: RefreshDonateXOptions): Promise<DonationOAuthTokens> {
  signal.throwIfAborted()
  const clientId = requireClientId()
  return requestTokens(clientId, { kind: 'refresh', refreshToken }, signal, request, now)
}

export async function revokeDonateX({
  refreshToken,
  request = fetch,
}: RevokeDonateXOptions): Promise<void> {
  const clientId = getDonateXDesktopClientId()
  if (!clientId) return
  const body = new URLSearchParams({
    token: refreshToken,
    client_id: clientId,
  })
  try {
    const response = await request(new URL(`${CONNECT_BASE}/revoke`), {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body,
      redirect: 'manual',
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    })
    await response.body?.cancel().catch(() => {})
  } catch {
    // Local disconnect always succeeds even if remote revocation is unreachable.
  }
}

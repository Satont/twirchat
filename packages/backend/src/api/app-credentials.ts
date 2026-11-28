import {
  KICK_API_BASE,
  KICK_API_V2_BASE,
  KICK_TOKEN_URL,
  TWITCH_TOKEN_URL,
} from '@twirchat/shared/constants'
import { logger } from '@twirchat/shared/logger'
import { z } from 'zod'

import { config } from '../config.ts'

const log = logger('app-credentials')
// Leave time for the API request after a cold grant.
const APP_GRANT_TIMEOUT_MS = 8000
const TWITCH_REQUEST_TIMEOUT_MS = 8000
// Bound the full Kick read, including cold grant acquisition and all batch waves.
const KICK_READ_TIMEOUT_MS = 20_000
const REFRESH_MARGIN_MS = 60_000
const appTokenResponse = z.object({ access_token: z.string(), expires_in: z.number() })

interface AppGrantRequest {
  provider: 'Twitch' | 'Kick'
  endpoint: string
  clientId: string
  clientSecret: string
}

async function requestAppGrant({ provider, endpoint, clientId, clientSecret }: AppGrantRequest) {
  const res = await fetch(endpoint, {
    body: new URLSearchParams({
      client_id: clientId,
      client_secret: clientSecret,
      grant_type: 'client_credentials',
    }),
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    method: 'POST',
    signal: AbortSignal.timeout(APP_GRANT_TIMEOUT_MS),
  })
  if (!res.ok) {
    await res.body?.cancel().catch(() => {})
    log.warn('App grant rejected', { provider, status: res.status })
    throw new Error(`Unable to obtain ${provider} application credentials.`)
  }
  return appTokenResponse.parse(await res.json())
}

interface AppGrant {
  readonly token: string
  readonly expiresAt: number
}

function createAppGrantCache(request: AppGrantRequest) {
  let current: AppGrant | null = null
  let pending: Promise<AppGrant> | null = null

  async function refresh(): Promise<AppGrant> {
    const { access_token, expires_in } = await requestAppGrant(request)
    current = { token: access_token, expiresAt: Date.now() + expires_in * 1000 }
    return current
  }

  return {
    async get(): Promise<AppGrant> {
      if (current?.token && Date.now() < current.expiresAt - REFRESH_MARGIN_MS) return current
      pending ??= refresh().finally(() => {
        pending = null
      })
      return pending
    },
    invalidate(grant: AppGrant): void {
      if (current === grant) current = null
    },
  }
}

const twitchGrants = createAppGrantCache({
  provider: 'Twitch',
  endpoint: TWITCH_TOKEN_URL,
  clientId: config.TWITCH_CLIENT_ID,
  clientSecret: config.TWITCH_CLIENT_SECRET,
})
const kickGrants = createAppGrantCache({
  provider: 'Kick',
  endpoint: KICK_TOKEN_URL,
  clientId: config.KICK_CLIENT_ID,
  clientSecret: config.KICK_CLIENT_SECRET,
})

function getTwitchHelixHeaders(token: string, headers?: RequestInit['headers']): Headers {
  const nextHeaders = new Headers(headers)
  nextHeaders.set('Authorization', `Bearer ${token}`)
  nextHeaders.set('Client-Id', config.TWITCH_CLIENT_ID)

  return nextHeaders
}

async function waitForTwitchAppGrant(signal: AbortSignal | null | undefined): Promise<AppGrant> {
  if (!signal) return twitchGrants.get()
  signal.throwIfAborted()
  const cancelled = Promise.withResolvers<never>()
  const onAbort = () => cancelled.reject(signal.reason)
  signal.addEventListener('abort', onAbort, { once: true })
  try {
    return await Promise.race([twitchGrants.get(), cancelled.promise])
  } finally {
    signal.removeEventListener('abort', onAbort)
  }
}

interface TwitchHelixRequestInit extends RequestInit {
  timeoutMs?: number
}

export async function fetchTwitchHelixWithAppToken(
  input: string | URL,
  { signal, timeoutMs = TWITCH_REQUEST_TIMEOUT_MS, ...init }: TwitchHelixRequestInit = {},
): Promise<Response> {
  const request = (grant: AppGrant) => {
    signal?.throwIfAborted()
    const deadline = AbortSignal.timeout(timeoutMs)
    return fetch(input, {
      ...init,
      headers: getTwitchHelixHeaders(grant.token, init.headers),
      signal: signal ? AbortSignal.any([signal, deadline]) : deadline,
    })
  }
  const grant = await waitForTwitchAppGrant(signal)
  const response = await request(grant)
  if (response.status !== 401) return response

  // A delayed rejection applies only to the grant used by that request.
  twitchGrants.invalidate(grant)
  return request(await waitForTwitchAppGrant(signal))
}

export async function createKickRead(
  version: 'v1' | 'v2' = 'v1',
): Promise<(path: `/${string}`) => Promise<Response>> {
  const base = version === 'v1' ? KICK_API_BASE : KICK_API_V2_BASE
  const signal = AbortSignal.timeout(KICK_READ_TIMEOUT_MS)
  const { token } = await kickGrants.get()
  signal.throwIfAborted()
  const headers = { Authorization: `Bearer ${token}`, 'Client-ID': config.KICK_CLIENT_ID }
  return async (path) => {
    signal.throwIfAborted()
    return fetch(`${base}${path}`, { headers, signal })
  }
}

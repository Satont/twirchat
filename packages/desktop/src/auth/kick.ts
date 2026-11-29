import type { KickBuildUrlRequest, KickExchangeRequest } from '@twirchat/shared'
import { KICK_API_BASE, KICK_REDIRECT_URI } from '@twirchat/shared/constants'
import { logger } from '@twirchat/shared/logger'
import { generateCodeChallenge, generateCodeVerifier, generateState } from '@twirchat/shared/pkce'
import { KICK_AUTH_HTTP } from '@twirchat/shared/protocol'
/**
 * Kick OAuth — desktop side (PKCE flow).
 *
 * Flow:
 *  1. Desktop generates PKCE (codeVerifier, codeChallenge, state) — stored in-memory
 *  2. Desktop sends POST /api/auth/kick/start { codeChallenge, state, redirectUri } to backend
 *  3. Backend builds the Kick authUrl and returns it
 *  4. Desktop opens the URL in the browser
 *  5. Kick redirects to http://localhost:45821/auth/kick/callback?code=...&state=...
 *  6. Desktop validates state, grabs codeVerifier from memory
 *  7. Desktop calls POST /api/auth/kick/exchange on backend → receives tokens
 *  8. Desktop fetches user info from Kick API, saves account to SQLite
 *
 * Refresh:
 *  - Desktop calls POST /api/auth/kick/refresh on backend → receives new tokens
 *  - Desktop updates the account record in SQLite
 */
import type { Platform } from '@twirchat/shared/types'
import { z } from 'zod'

import { backendFetch } from '../runtime-config'
import { AccountStore } from '../store/account-store'
import {
  createKickTokenRefresher,
  requestKickRefresh,
  type KickRefreshContext,
  type KickRefreshEntry,
} from './kick-refresh'
import { kickAuthUrlSchema, kickExchangedTokenSchema } from './response-schemas'
import { tokenExpiresAt } from './token-expiry'

const log = logger('auth-kick')

// ----------------------------------------------------------------
// In-memory PKCE session store (state → { codeVerifier, expiresAt })
// ----------------------------------------------------------------

const pendingSessions = new Map<string, { codeVerifier: string; expiresAt: number }>()

const SESSION_TTL_MS = 10 * 60 * 1000 // 10 minutes

/** Clean up expired sessions periodically */
function cleanupSessions(): void {
  const now = Date.now()
  for (const [state, session] of pendingSessions) {
    if (now > session.expiresAt) {
      pendingSessions.delete(state)
    }
  }
}

// ----------------------------------------------------------------
// Public API
// ----------------------------------------------------------------

/**
 * Generates PKCE params, stores the session in memory, and returns
 * { codeChallenge, state } so the caller can send request to backend
 * to build the Kick auth URL.
 */
export function prepareKickAuth(): { codeChallenge: string; state: string } {
  cleanupSessions()

  const codeVerifier = generateCodeVerifier()
  const codeChallenge = generateCodeChallenge(codeVerifier)
  const state = generateState()

  pendingSessions.set(state, {
    codeVerifier,
    expiresAt: Date.now() + SESSION_TTL_MS,
  })

  return { codeChallenge, state }
}

/**
 * Requests the auth URL from backend by sending PKCE params.
 * Returns the URL to open in browser.
 */
export async function getKickAuthUrl(codeChallenge: string, state: string): Promise<string> {
  const res = await backendFetch(KICK_AUTH_HTTP.start, {
    body: JSON.stringify({
      codeChallenge,
      state,
      redirectUri: KICK_REDIRECT_URI,
    } satisfies KickBuildUrlRequest),
    headers: { 'Content-Type': 'application/json' },
    method: 'POST',
  })

  if (!res.ok) {
    const body = await res.text()
    throw new Error(`Kick auth URL request failed: ${res.status} ${body}`)
  }

  const data = kickAuthUrlSchema.parse(await res.json())
  return data.url
}

/**
 * Handles GET /auth/kick/callback from the local auth server.
 * Validates state, exchanges code for tokens via the backend, fetches
 * user info from Kick API, and persists the account in SQLite.
 */
export async function handleKickCallback(
  url: URL,
  signal?: AbortSignal,
): Promise<{
  user: { platform: 'kick'; username: string; displayName: string }
  channelSlug: string
}> {
  signal?.throwIfAborted()
  const code = url.searchParams.get('code')
  const state = url.searchParams.get('state')
  const error = url.searchParams.get('error')

  if (error) {
    throw new Error(
      `Kick OAuth error: ${error} — ${url.searchParams.get('error_description') ?? ''}`,
    )
  }

  if (!code || !state) {
    throw new Error('Missing code or state in Kick callback')
  }

  const session = pendingSessions.get(state)
  if (!session) {
    throw new Error('Unknown or expired OAuth state')
  }
  if (Date.now() > session.expiresAt) {
    pendingSessions.delete(state)
    throw new Error('OAuth session expired')
  }
  pendingSessions.delete(state)

  // Exchange code for tokens via backend proxy
  const exchangeRes = await backendFetch(KICK_AUTH_HTTP.exchange, {
    body: JSON.stringify({
      code,
      codeVerifier: session.codeVerifier,
      redirectUri: KICK_REDIRECT_URI,
    } satisfies KickExchangeRequest),
    headers: { 'Content-Type': 'application/json' },
    method: 'POST',
    signal,
  })

  if (!exchangeRes.ok) {
    const body = await exchangeRes.text()
    throw new Error(`Kick token exchange failed: ${exchangeRes.status} ${body}`)
  }

  const tokens = kickExchangedTokenSchema.parse(await exchangeRes.json())

  // Fetch user info from Kick API
  const userRes = await fetch(`${KICK_API_BASE}/users`, {
    headers: { Authorization: `Bearer ${tokens.accessToken}` },
    signal,
  })

  if (!userRes.ok) {
    throw new Error(`Kick user info request failed: ${userRes.status}`)
  }

  const userData = z
    .object({
      data: z.array(
        z.object({
          user_id: z.number(),
          name: z.string(),
          email: z.string().optional(),
          profile_picture: z.string().optional(),
        }),
      ),
      message: z.string(),
    })
    .parse(await userRes.json())

  if (!userData.data || userData.data.length === 0) {
    throw new Error('Kick user info response empty')
  }

  const user = userData.data[0]
  if (!user) throw new Error('Kick user response was empty.')

  const expiresAt = tokenExpiresAt(tokens.expiresIn || undefined)

  signal?.throwIfAborted()
  AccountStore.upsert({
    accessToken: tokens.accessToken,
    avatarUrl: user.profile_picture,
    displayName: user.name,
    expiresAt,
    id: `kick:${user.user_id}`,
    platform: 'kick',
    platformUserId: String(user.user_id),
    refreshToken: tokens.refreshToken,
    scopes: tokens.scope,
    username: user.name,
  })

  log.info('Account signed in', { platform: 'kick' })

  return {
    channelSlug: user.name,
    user: {
      displayName: user.name,
      platform: 'kick' satisfies Platform,
      username: user.name,
    },
  }
}

/**
 * Refreshes the Kick access token for the given accountId via the backend proxy.
 * Updates the stored tokens in SQLite and returns the new access token.
 */
declare global {
  var __twirchatKickRefreshStateV1: Map<string, KickRefreshEntry> | undefined
}

const refreshKickTokenSingleFlight = createKickTokenRefresher({
  state: (globalThis.__twirchatKickRefreshStateV1 ??= new Map()),
  now: Date.now,
  read(accountId) {
    if (AccountStore.findByPlatform('kick')?.id !== accountId) return null
    const tokens = AccountStore.getTokens(accountId)
    return tokens?.refreshToken ? { ...tokens, refreshToken: tokens.refreshToken } : null
  },
  request: (stored) => requestKickRefresh(stored, backendFetch, Date.now),
  persist(accountId, tokens) {
    AccountStore.updateTokens(accountId, tokens.accessToken, tokens.refreshToken, tokens.expiresAt)
  },
  failed(_accountId, error, retryAt) {
    log.warn('Kick authentication refresh failed', {
      platform: 'kick',
      reason: error.kind,
      retryAt,
      status: error.status,
    })
  },
})

export async function refreshKickToken(
  accountId: string,
  context?: KickRefreshContext,
): Promise<string> {
  return refreshKickTokenSingleFlight(accountId, context)
}

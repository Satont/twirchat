import { TWITCH_HELIX_BASE } from '@twirchat/shared/constants'
import {
  TWITCH_LOGIN_PATTERN,
  TWITCH_USER_ID_PATTERN,
  isTwitchUserId,
} from '@twirchat/shared/twitch-identity'
import { z } from 'zod'

export interface TwitchUserCredentials {
  accessToken: string
  clientId: string
}

export async function resolveTwitchUserId(
  identifier: string,
  credentials: TwitchUserCredentials,
  signal?: AbortSignal,
): Promise<string | null> {
  if (isTwitchUserId(identifier)) return identifier
  const login = identifier
    .trim()
    .toLowerCase()
    .replace(/^@+/, '')
    .replace(/^https?:\/\/(www\.)?twitch\.tv\//, '')
    .replace(/^twitch\.tv\//, '')
    .replace(/\/+$/, '')
  if (!TWITCH_LOGIN_PATTERN.test(login)) return null

  const response = await fetch(`${TWITCH_HELIX_BASE}/users?login=${encodeURIComponent(login)}`, {
    headers: {
      Authorization: `Bearer ${credentials.accessToken}`,
      'Client-Id': credentials.clientId,
    },
    redirect: 'error',
    signal: signal ?? AbortSignal.timeout(15000),
  })
  if (!response.ok) throw new Error(`Twitch user lookup failed (HTTP ${response.status}).`)

  const result = z
    .object({ data: z.array(z.object({ id: z.string().regex(TWITCH_USER_ID_PATTERN) })) })
    .parse(await response.json())
  return result.data[0]?.id ?? null
}

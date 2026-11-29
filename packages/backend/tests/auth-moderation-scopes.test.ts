import { expect, spyOn, test } from 'bun:test'

import { generateCodeChallenge } from '@twirchat/shared/pkce'

import { buildKickAuthUrl, startKickOAuth } from '../src/auth/kick.ts'
import { config } from '../src/config'
import { KickOAuthSessionStore } from '../src/db/index'

const authorizeEndpoint = 'https://id.kick.com/oauth/authorize'

test('Kick OAuth requests every moderation scope required by the desktop rail', () => {
  const redirectUri = 'http://localhost:43891/auth/callback'
  const kick = new URL(buildKickAuthUrl('challenge +', 'state +', redirectUri).url)

  expect(kick.origin + kick.pathname).toBe(authorizeEndpoint)
  expect([...kick.searchParams]).toEqual([
    ['client_id', config.KICK_CLIENT_ID],
    ['code_challenge', 'challenge +'],
    ['code_challenge_method', 'S256'],
    ['redirect_uri', redirectUri],
    ['response_type', 'code'],
    [
      'scope',
      'user:read channel:read chat:write events:subscribe moderation:chat_message:manage moderation:ban',
    ],
    ['state', 'state +'],
  ])
})

test('legacy Kick OAuth persists the PKCE session and retains the original scope grant', async () => {
  const create = spyOn(KickOAuthSessionStore, 'create').mockResolvedValue(undefined)
  try {
    const kick = new URL(await startKickOAuth('fixture-client'))
    const session = create.mock.calls[0]?.[0]
    if (!session) throw new Error('Expected a persisted PKCE session')
    expect(create).toHaveBeenCalledTimes(1)
    expect(session.clientSecret).toBe('fixture-client')
    expect(session.state).not.toBe('')
    expect(session.codeVerifier).not.toBe('')
    expect(kick.origin + kick.pathname).toBe(authorizeEndpoint)
    expect([...kick.searchParams]).toEqual([
      ['client_id', config.KICK_CLIENT_ID],
      ['code_challenge', generateCodeChallenge(session.codeVerifier)],
      ['code_challenge_method', 'S256'],
      ['redirect_uri', config.KICK_REDIRECT_URI],
      ['response_type', 'code'],
      ['scope', 'user:read channel:read chat:write'],
      ['state', session.state],
    ])
  } finally {
    create.mockRestore()
  }
})

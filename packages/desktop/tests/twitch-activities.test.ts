import { describe, expect, test } from 'bun:test'

import type { TwitchActivityAction } from '@twirchat/shared/twitch-activities'

import {
  createTwitchActivitiesService,
  type TwitchActivitiesCredentials,
  type TwitchActivitiesDependencies,
} from '../src/services/twitch-activities'
import { textBody } from './fixture-values'
import { literal, required } from './fixture-values'

const scopes = [
  'channel:manage:polls',
  'channel:manage:predictions',
  'channel:manage:redemptions',
  'moderator:manage:chat_messages',
  'user:read:follows',
  'user:manage:whispers',
  'moderator:read:followers',
]
const account: TwitchActivitiesCredentials = {
  accessToken: 'oauth-token',
  clientId: 'public-client',
  platformUserId: '100',
  scopes,
  webSession: { token: 'web-secret', userId: '100', username: 'creator', clientId: 'web-client' },
}
function fixture(
  respond: (url: URL, init: RequestInit) => Response = () => Response.json({ data: [] }),
  isModerator?: TwitchActivitiesDependencies['isModerator'],
) {
  const calls: { url: URL; init: RequestInit }[] = []
  const service = createTwitchActivitiesService({
    async fetch(url, init = {}) {
      const parsed = new URL(url)
      calls.push({ url: parsed, init })
      return respond(parsed, init)
    },
    async resolveUser(identifier) {
      return identifier === 'creator' ? '100' : '200'
    },
    isModerator,
  })
  return { service, calls }
}

const cases: {
  action: TwitchActivityAction
  path: string
  method: string
  query?: Record<string, string | string[]>
  body?: unknown
}[] = [
  {
    action: {
      channelSlug: 'creator',
      action: 'create_poll',
      title: 'Question',
      choices: ['A', 'B'],
      duration: 60,
      pointsPerVote: 10,
    },
    path: 'polls',
    method: 'POST',
    body: {
      broadcaster_id: '100',
      title: 'Question',
      choices: [{ title: 'A' }, { title: 'B' }],
      duration: 60,
      channel_points_voting_enabled: true,
      channel_points_per_vote: 10,
    },
  },
  ...literal(['end_poll', 'archive_poll']).map((action) => ({
    action: { channelSlug: 'creator', action, pollId: 'poll' },
    path: 'polls',
    method: 'PATCH',
    body: {
      broadcaster_id: '100',
      id: 'poll',
      status: action === 'end_poll' ? 'TERMINATED' : 'ARCHIVED',
    },
  })),
  {
    action: {
      channelSlug: 'creator',
      action: 'create_prediction',
      title: 'Outcome?',
      outcomes: ['Yes', 'No'],
      duration: 120,
    },
    path: 'predictions',
    method: 'POST',
    body: {
      broadcaster_id: '100',
      title: 'Outcome?',
      outcomes: [{ title: 'Yes' }, { title: 'No' }],
      prediction_window: 120,
    },
  },
  ...literal(['lock_prediction', 'cancel_prediction']).map((action) => ({
    action: { channelSlug: 'creator', action, predictionId: 'prediction' },
    path: 'predictions',
    method: 'PATCH',
    body: {
      broadcaster_id: '100',
      id: 'prediction',
      status: action === 'lock_prediction' ? 'LOCKED' : 'CANCELED',
    },
  })),
  {
    action: {
      channelSlug: 'creator',
      action: 'resolve_prediction',
      predictionId: 'prediction',
      outcomeId: 'winner',
    },
    path: 'predictions',
    method: 'PATCH',
    body: {
      broadcaster_id: '100',
      id: 'prediction',
      status: 'RESOLVED',
      winning_outcome_id: 'winner',
    },
  },
  {
    action: { channelSlug: 'creator', action: 'pin_message', messageId: 'message', duration: 300 },
    path: 'chat/pins',
    method: 'PUT',
    query: {
      broadcaster_id: '100',
      moderator_id: '100',
      message_id: 'message',
      duration_seconds: '300',
    },
  },
  {
    action: { channelSlug: 'creator', action: 'update_pin', messageId: 'message', duration: 600 },
    path: 'chat/pins',
    method: 'PATCH',
    query: {
      broadcaster_id: '100',
      moderator_id: '100',
      message_id: 'message',
      duration_seconds: '600',
    },
  },
  {
    action: { channelSlug: 'creator', action: 'unpin_message', messageId: 'message' },
    path: 'chat/pins',
    method: 'DELETE',
    query: { broadcaster_id: '100', moderator_id: '100', message_id: 'message' },
  },
  {
    action: {
      channelSlug: 'creator',
      action: 'update_reward',
      rewardId: 'reward',
      patch: { isPaused: true, isEnabled: false, title: 'New name', cost: 100 },
    },
    path: 'channel_points/custom_rewards',
    method: 'PATCH',
    query: { broadcaster_id: '100', id: 'reward' },
    body: { title: 'New name', cost: 100, is_enabled: false, is_paused: true },
  },
  {
    action: {
      channelSlug: 'creator',
      action: 'update_redemptions',
      rewardId: 'reward',
      ids: ['one', 'two'],
      status: 'FULFILLED',
    },
    path: 'channel_points/custom_rewards/redemptions',
    method: 'PATCH',
    query: { broadcaster_id: '100', reward_id: 'reward', id: ['one', 'two'] },
    body: { status: 'FULFILLED' },
  },
  {
    action: { channelSlug: 'creator', action: 'send_whisper', username: 'friend', text: 'Hello' },
    path: 'whispers',
    method: 'POST',
    query: { from_user_id: '100', to_user_id: '200' },
    body: { message: 'Hello' },
  },
]

describe('Twitch activities public API', () => {
  for (const item of cases)
    test(item.action.action, async () => {
      const { service, calls } = fixture()
      await service.execute({ ...account, webSession: null }, item.action)
      expect(calls).toHaveLength(1)
      const call = required(calls[0])
      expect(call.url.origin + call.url.pathname).toBe(`https://api.twitch.tv/helix/${item.path}`)
      expect(call.init.method).toBe(item.method)
      for (const [key, value] of Object.entries(item.query ?? {}))
        expect(call.url.searchParams.getAll(key)).toEqual(Array.isArray(value) ? value : [value])
      expect(call.init.body ? JSON.parse(textBody(call.init.body)) : undefined).toEqual(item.body)
      expect(new Headers(call.init.headers).get('authorization')).toBe('Bearer oauth-token')
      expect(new Headers(call.init.headers).get('Client-Id')).toBe('public-client')
    })

  test('returns section errors for missing scope rather than inventing an empty activity snapshot', async () => {
    const { service, calls } = fixture()
    const result = await service.snapshot({ ...account, scopes: [], webSession: null }, 'creator')
    expect(Object.keys(result.errors).sort()).toEqual([
      'pinnedMessage',
      'polls',
      'predictions',
      'rewards',
    ])
    expect(calls).toHaveLength(1)
    expect(required(calls[0]).url.toString()).toBe('https://gql.twitch.tv/gql')
    await expect(
      service.execute({ ...account, scopes: [] }, required(cases[0]).action),
    ).rejects.toThrow('channel:manage:polls')
  })

  test('validates invalid actions before any external writes', async () => {
    const { service, calls } = fixture()
    const invalid: TwitchActivityAction[] = [
      {
        channelSlug: 'creator',
        action: 'create_poll',
        title: 'bad',
        choices: ['one'],
        duration: 60,
      },
      { channelSlug: 'creator', action: 'pin_message', messageId: 'm', duration: 1 },
      {
        channelSlug: 'creator',
        action: 'update_redemptions',
        rewardId: 'r',
        ids: [],
        status: 'CANCELED',
      },
      {
        channelSlug: 'creator',
        action: 'place_bet',
        predictionId: 'p',
        outcomeId: 'o',
        points: -5,
      },
      { channelSlug: 'creator', action: 'vote_poll', pollId: 'p', choiceId: 'c', votes: 2 },
    ]
    for (const action of invalid) await expect(service.execute(account, action)).rejects.toThrow()
    expect(calls).toHaveLength(0)
  })

  test('maps redemption pagination and status fields', async () => {
    const { service, calls } = fixture(() =>
      Response.json({
        data: [
          {
            id: 'one',
            reward: { id: 'reward' },
            user_id: '200',
            user_name: 'Viewer',
            user_input: 'hello',
            status: 'UNFULFILLED',
            redeemed_at: 'now',
          },
        ],
        pagination: { cursor: 'next' },
      }),
    )
    expect(
      await service.redemptions(
        { ...account, webSession: null },
        {
          channelSlug: 'creator',
          rewardId: 'reward',
          cursor: 'previous',
        },
      ),
    ).toEqual({
      redemptions: [
        {
          id: 'one',
          rewardId: 'reward',
          userId: '200',
          userName: 'Viewer',
          input: 'hello',
          status: 'UNFULFILLED',
          redeemedAt: 'now',
        },
      ],
      cursor: 'next',
    })
    expect(required(calls[0]).url.searchParams.get('after')).toBe('previous')
  })

  test('loads followed channels and annotates current live status', async () => {
    const { service, calls } = fixture((url) =>
      url.pathname.endsWith('/channels/followed')
        ? Response.json({
            data: [
              { broadcaster_id: '200', broadcaster_login: 'friend', broadcaster_name: 'Friend' },
            ],
            pagination: { cursor: 'next' },
            total: 20,
          })
        : Response.json({
            data: [{ user_id: '200', title: 'Live now', viewer_count: 123, game_name: 'Game' }],
          }),
    )
    expect(await service.following(account, {})).toEqual({
      channels: [
        {
          id: '200',
          login: 'friend',
          displayName: 'Friend',
          isLive: true,
          title: 'Live now',
          viewerCount: 123,
          categoryName: 'Game',
        },
      ],
      cursor: 'next',
      total: 20,
    })
    expect(required(calls[0]).url.searchParams.get('user_id')).toBe('100')
    expect(required(calls[1]).url.searchParams.get('user_id')).toBe('200')
  })
})

describe('Twitch web session operations from pinned Leafyrino contracts', () => {
  test('refreshes an unauthorized points read without replaying a redemption', async () => {
    const { service, calls } = fixture((_, init) => {
      if (new Headers(init.headers).get('authorization') !== 'OAuth rotated-points')
        return new Response(null, { status: 401 })
      return Response.json([
        {
          data: {
            community: {
              channel: {
                self: { communityPoints: { balance: 1900 } },
                communityPointsSettings: { customRewards: [] },
              },
            },
          },
        },
      ])
    })
    const pointsSession = { ...required(account.webSession), token: 'rejected-points' }
    const credentials = {
      ...account,
      pointsSession,
      refreshPointsSession: async () => ({ ...pointsSession, token: 'rotated-points' }),
    }
    const snapshot = await service.snapshot(credentials, 'other', ['pointsBalance'])
    expect(snapshot.pointsBalance).toBe(1900)
    expect(calls).toHaveLength(2)

    await expect(
      service.execute(credentials, {
        channelSlug: 'other',
        action: 'redeem_reward',
        rewardId: 'reward',
        rewardTitle: 'Reward',
        cost: 100,
      }),
    ).rejects.toThrow('HTTP 401')
    expect(calls).toHaveLength(3)
  })

  test('uses the device session for spending points and the web session for other activities', async () => {
    const { service, calls } = fixture((_, init) => {
      const field =
        new Headers(init.headers).get('authorization') === 'OAuth points-secret'
          ? 'redeemCommunityPointsCustomReward'
          : 'followUser'
      return Response.json([{ data: { [field]: { error: null } } }])
    })
    const credentials = {
      ...account,
      pointsSession: { ...required(account.webSession), token: 'points-secret' },
    }

    await service.execute(credentials, {
      channelSlug: 'creator',
      action: 'redeem_reward',
      rewardId: 'reward',
      rewardTitle: 'Reward',
      cost: 100,
    })
    await service.execute(credentials, { channelSlug: 'creator', action: 'follow' })

    expect(calls.map(({ init }) => new Headers(init.headers).get('authorization'))).toEqual([
      'OAuth points-secret',
      'OAuth web-secret',
    ])
  })

  for (const action of literal(['vote_poll', 'place_bet', 'redeem_reward', 'follow', 'unfollow']))
    test(action, async () => {
      const payload = {
        channelSlug: 'creator',
        action,
        pollId: 'poll',
        choiceId: 'choice',
        predictionId: 'prediction',
        outcomeId: 'outcome',
        points: 100,
        rewardId: 'reward',
        rewardTitle: 'Reward',
        rewardPrompt: 'Tell us what to play',
        cost: 100,
        input: 'Text',
        votes: 3,
        pointsPerVote: 10,
      }
      const field = {
        vote_poll: 'voteInPoll',
        place_bet: 'makePrediction',
        redeem_reward: 'redeemCommunityPointsCustomReward',
        follow: 'followUser',
        unfollow: 'unfollowUser',
      }[action]
      const { service, calls } = fixture(() =>
        Response.json([{ data: { [field]: { error: null } } }]),
      )
      await service.execute(account, payload)
      const call = required(calls[0])
      expect(call.url.toString()).toBe('https://gql.twitch.tv/gql')
      const headers = new Headers(call.init.headers)
      expect(headers.get('authorization')).toBe('OAuth web-secret')
      expect(headers.get('client-id')).toBe(
        action === 'follow' || action === 'unfollow' || action === 'redeem_reward'
          ? 'ue6666qo983tsx6so1t0vnawi233wa'
          : 'kimne78kx3ncx6brgo4mv6wki5h1ko',
      )
      const request = JSON.parse(textBody(call.init.body))[0]
      if (action === 'vote_poll') {
        expect(request.query).toContain('mutation VoteInPoll')
        expect(request.variables.input).toMatchObject({
          pollID: 'poll',
          choiceID: 'choice',
          userID: '100',
          tokens: { channelPoints: 20 },
        })
      } else if (action === 'place_bet') {
        expect(request.operationName).toBe('MakePrediction')
        expect(request.variables.input).toMatchObject({
          eventID: 'prediction',
          outcomeID: 'outcome',
          points: 100,
        })
        expect(request.extensions.persistedQuery.sha256Hash).toBe(
          'b44682ecc88358817009f20e69d75081b1e58825bb40aa53d5dbadcc17c881d8',
        )
      } else if (action === 'redeem_reward')
        expect(request.variables.input).toMatchObject({
          channelID: '100',
          cost: 100,
          pricingType: 'POINTS',
          rewardID: 'reward',
          title: 'Reward',
          textInput: 'Text',
          prompt: 'Tell us what to play',
        })
      else
        expect(request.variables.input).toEqual(
          action === 'follow'
            ? { targetID: '100', disableNotifications: false }
            : { targetID: '100' },
        )
    })

  test('rejects missing/wrong web session identities and GraphQL operation errors', async () => {
    const action: TwitchActivityAction = { channelSlug: 'creator', action: 'follow' }
    const { service, calls } = fixture(() =>
      Response.json([{ data: { followUser: { error: { code: 'FORBIDDEN' } } } }]),
    )
    await expect(service.execute({ ...account, webSession: null }, action)).rejects.toThrow(
      'web session',
    )
    await expect(
      service.execute(
        { ...account, webSession: { ...required(account.webSession), userId: 'other' } },
        action,
      ),
    ).rejects.toThrow('connected Twitch account')
    expect(calls).toHaveLength(0)
    await expect(service.execute(account, action)).rejects.toThrow('FORBIDDEN')
  })

  test('validates a user web session without exposing it in error messages', async () => {
    const { service, calls } = fixture(() =>
      Response.json({ user_id: '100', login: 'creator', client_id: 'web-client' }),
    )
    expect(await service.validateWebSession('oauth:secret')).toEqual({
      token: 'secret',
      userId: '100',
      username: 'creator',
      clientId: 'web-client',
    })
    expect(required(calls[0]).url.toString()).toBe('https://id.twitch.tv/oauth2/validate')
    expect(new Headers(required(calls[0]).init.headers).get('authorization')).toBe('OAuth secret')
  })

  test('loads actual viewer poll/prediction/reward snapshots and points balance', async () => {
    const { service } = fixture((url, init) => {
      if (url.hostname === 'gql.twitch.tv') {
        const request = JSON.parse(textBody(init.body))[0]
        if (request.query?.includes('ChannelPollContext'))
          return Response.json([
            {
              data: {
                user: {
                  viewablePoll: {
                    id: 'p',
                    title: 'Question',
                    status: 'ACTIVE',
                    choices: [{ id: 'c', title: 'Yes', votes: { total: 4, communityPoints: 2 } }],
                  },
                },
              },
            },
          ])
        if (request.query?.includes('ChannelPointsPredictionContext'))
          return Response.json([
            {
              data: {
                channel: {
                  activePredictionEvents: [
                    {
                      id: 'prediction',
                      title: 'Will it work?',
                      status: 'ACTIVE',
                      outcomes: [{ id: 'outcome', title: 'Yes', totalUsers: 5, totalPoints: 100 }],
                    },
                  ],
                  lockedPredictionEvents: [],
                },
              },
            },
          ])
        return Response.json([
          {
            data: {
              community: {
                channel: {
                  self: { communityPoints: { balance: 1234 } },
                  communityPointsSettings: {
                    customRewards: [
                      {
                        id: 'reward',
                        title: 'Hi',
                        cost: 50,
                        isEnabled: true,
                        isPaused: false,
                        isInStock: false,
                        defaultBackgroundColor: '#9147ff',
                        defaultImage: { url: 'https://example.test/reward.png' },
                      },
                      { id: 'bits', title: 'Bits', cost: 10, pricingType: 'BITS' },
                      { id: 'invalid', title: 'Missing cost' },
                    ],
                  },
                },
              },
            },
          },
        ])
      }
      return Response.json({ data: [] })
    })
    const result = await service.snapshot(account, 'creator')
    expect(result.errors).toEqual({})
    expect(required(required(result.polls[0]).choices[0]).votes).toBe(4)
    expect(required(required(result.predictions[0]).outcomes[0]).points).toBe(100)
    expect(result.rewards).toHaveLength(1)
    expect(required(result.rewards[0])).toMatchObject({
      cost: 50,
      isInStock: false,
      backgroundColor: '#9147ff',
      imageUrl: 'https://example.test/reward.png',
    })
    expect(result.pointsBalance).toBe(1234)
  })
})

test('creates authorized EventSub registrations with exact version, conditions and websocket transport', async () => {
  let id = 0
  const { service, calls } = fixture(() => Response.json({ data: [{ id: String(++id) }] }))
  const own = await service.subscribe(account, 'socket-session', 'creator')
  expect(own.errors).toEqual([])
  expect(own.subscriptions.map((sub) => sub.type)).toContain('channel.poll.begin')
  expect(own.subscriptions.map((sub) => sub.type)).toContain('channel.prediction.lock')
  expect(own.subscriptions.map((sub) => sub.type)).toContain('stream.online')
  expect(own.subscriptions.map((sub) => sub.type)).not.toContain('channel.chat.message_pin')
  const follow = required(
    calls.find((call) => JSON.parse(textBody(call.init.body)).type === 'channel.follow'),
  )
  expect(JSON.parse(textBody(follow.init.body))).toEqual({
    type: 'channel.follow',
    version: '2',
    condition: { broadcaster_user_id: '100', moderator_user_id: '100' },
    transport: { method: 'websocket', session_id: 'socket-session' },
  })
  const before = calls.length
  await service.subscribe(account, 'socket-session')
  expect(JSON.parse(textBody(required(calls[before]).init.body))).toEqual({
    type: 'user.whisper.message',
    version: '1',
    condition: { user_id: '100' },
    transport: { method: 'websocket', session_id: 'socket-session' },
  })
  const viewer = await service.subscribe(account, 'socket-session', 'friend')
  expect(viewer.subscriptions.map((sub) => sub.type)).toEqual(['stream.online', 'stream.offline'])
})

test('registers AutoMod v2 for broadcasters and moderators with the proper scope', async () => {
  let id = 0
  let canModerate = true
  const roleChecks: string[][] = []
  const { service, calls } = fixture(
    () => Response.json({ data: [{ id: String(++id) }] }),
    async (token, broadcasterId, userId) => {
      roleChecks.push([token.accessToken, broadcasterId, userId])
      return { platform: 'twitch', userId, isModerator: canModerate }
    },
  )
  const moderator = {
    ...account,
    scopes: [...account.scopes, 'moderator:manage:automod', 'user:read:moderated_channels'],
  }
  const definitions = ['automod.message.hold', 'automod.message.update']
  const own = await service.subscribe(moderator, 'session', 'creator')
  expect(own.errors).toEqual([])
  expect(own.subscriptions.map((subscription) => subscription.type)).toEqual(
    expect.arrayContaining(definitions),
  )
  expect(roleChecks).toEqual([])

  const foreign = await service.subscribe(moderator, 'session', 'friend')
  expect(foreign.errors).toEqual([])
  expect(roleChecks).toEqual([['oauth-token', '200', '100']])
  const registrations = calls
    .map((call) => JSON.parse(textBody(call.init.body)))
    .filter(
      (body) => definitions.includes(body.type) && body.condition.broadcaster_user_id === '200',
    )
  expect(registrations).toEqual(
    definitions.map((type) => ({
      type,
      version: '2',
      condition: { broadcaster_user_id: '200', moderator_user_id: '100' },
      transport: { method: 'websocket', session_id: 'session' },
    })),
  )

  canModerate = false
  const viewer = await service.subscribe(moderator, 'session', 'friend')
  expect(viewer.subscriptions.map((subscription) => subscription.type)).toEqual([
    'stream.online',
    'stream.offline',
  ])
  const oldAccount = await service.subscribe(account, 'session', 'creator')
  expect(
    oldAccount.subscriptions.some((subscription) => definitions.includes(subscription.type)),
  ).toBe(false)
})

test('registers sender-side AutoMod for viewers with the chat EventSub scope', async () => {
  let id = 0
  const { service, calls } = fixture(() => Response.json({ data: [{ id: String(++id) }] }))
  const sender = {
    accessToken: 'sender-token',
    clientId: 'public-client',
    platformUserId: '300',
    scopes: ['chat:read'],
  }
  const withoutScope = await service.subscribe(sender, 'session', 'friend')
  expect(withoutScope.errors).toEqual([])
  expect(withoutScope.subscriptions.map((sub) => sub.type)).toEqual([
    'stream.online',
    'stream.offline',
  ])

  const withScope = await service.subscribe(
    { ...sender, scopes: [...sender.scopes, 'user:read:chat'] },
    'session',
    'friend',
  )
  expect(withScope.errors).toEqual([])
  const types = ['channel.chat.user_message_hold', 'channel.chat.user_message_update']
  expect(withScope.subscriptions.map((sub) => sub.type)).toEqual([
    'stream.online',
    'stream.offline',
    ...types,
  ])
  const registrations = calls.map(({ url, init }) => ({
    path: url.pathname,
    authorization: new Headers(init.headers).get('Authorization'),
    body: JSON.parse(textBody(init.body)),
  }))
  expect(registrations).toEqual(
    expect.arrayContaining(
      types.map((type) => ({
        path: '/helix/eventsub/subscriptions',
        authorization: 'Bearer sender-token',
        body: {
          type,
          version: '1',
          condition: { broadcaster_user_id: '200', user_id: '300' },
          transport: { method: 'websocket', session_id: 'session' },
        },
      })),
    ),
  )
})

test('reports EventSub registration failures without claiming a live subscription', async () => {
  const denied = fixture(() =>
    Response.json({ message: 'Missing authorization scope' }, { status: 403 }),
  )
  const rejected = await denied.service.subscribe(account, 'socket')
  expect(rejected.subscriptions).toEqual([])
  expect(rejected.errors).toEqual(['Missing authorization scope'])
  const invalid = fixture()
  const missing = await invalid.service.subscribe(account, 'socket')
  expect(missing.subscriptions).toEqual([])
  expect(missing.errors[0]).toContain('did not confirm')
})

describe('web-created reward moderation through upstream GQL', () => {
  const mutations: {
    action: TwitchActivityAction
    operationName: string
    hash: string
    field: string
    input: Record<string, unknown>
  }[] = [
    {
      action: {
        channelSlug: 'creator',
        action: 'update_reward',
        rewardId: 'reward',
        patch: { isPaused: true },
      },
      operationName: 'PauseCustomRewardRedemptions',
      hash: '1217cae91b1ebc6eba035ebce8ba308d255b0e7c4524130f739e176213b95b7a',
      field: 'updateCommunityPointsCustomReward',
      input: { channelID: '100', rewardID: 'reward', isPaused: true },
    },
    ...literal(['FULFILLED', 'CANCELED']).map((status) => ({
      action: {
        channelSlug: 'creator',
        action: literal('update_redemptions'),
        rewardId: 'reward',
        ids: ['redemption'],
        status,
      },
      operationName: 'UpdateCoPoCustomRewardStatus',
      hash: 'd940a7ebb2e588c3fc0c69a2fb61c5aeb566833f514cf55b9de728082c90361d',
      field: 'updateCommunityPointsCustomRewardRedemptionStatus',
      input: { channelID: '100', redemptionID: 'redemption', newStatus: status },
    })),
    {
      action: {
        channelSlug: 'creator',
        action: 'update_redemptions',
        rewardId: 'reward',
        ids: ['one', 'two'],
        status: 'CANCELED',
      },
      operationName: 'BulkUpdateRedemptions',
      hash: 'cba9ec6d62b16450c3b6fad790b6c4bc26ff3efb68731bbbb7ecc24c3b9188ce',
      field: 'updateCommunityPointsCustomRewardRedemptionStatusesByRedemptions',
      input: {
        channelID: '100',
        newStatus: 'CANCELED',
        oldStatus: 'UNFULFILLED',
        redemptionIDs: ['one', 'two'],
      },
    },
  ]
  for (const item of mutations)
    test(`${item.operationName} ${item.action.action}`, async () => {
      const { service, calls } = fixture(() =>
        Response.json([{ data: { [item.field]: { error: null } } }]),
      )
      await service.execute({ ...account, scopes: [] }, item.action)
      const request = required(calls[0])
      expect(request.url.toString()).toBe('https://gql.twitch.tv/gql')
      const headers = new Headers(request.init.headers)
      expect(headers.get('authorization')).toBe('OAuth web-secret')
      expect(headers.get('client-id')).toBe('ue6666qo983tsx6so1t0vnawi233wa')
      expect(headers.get('origin')).toBe('https://android.tv.twitch.tv')
      const operation = JSON.parse(textBody(request.init.body))[0]
      expect(operation.operationName).toBe(item.operationName)
      expect(operation.extensions.persistedQuery.sha256Hash).toBe(item.hash)
      expect(operation.variables).toEqual({ input: item.input })
    })

  test('loads the real pending queue across pages, optionally filtered by reward', async () => {
    let page = 0
    const { service, calls } = fixture((url) => {
      if (url.hostname !== 'gql.twitch.tv')
        return Response.json({ data: [{ id: '200', display_name: 'Viewer' }] })
      page++
      return Response.json([
        {
          data: {
            user: {
              channel: {
                communityPointsRedemptionQueue: {
                  pageInfo: { hasNextPage: page === 1 },
                  edges: [
                    {
                      cursor: `cursor-${page}`,
                      node: {
                        id: `redemption-${page}`,
                        reward: { id: 'reward', title: 'Reward' },
                        user: { id: '200' },
                        input: 'Hello',
                        timestamp: '2026-11-02T00:00:00Z',
                      },
                    },
                  ],
                },
              },
            },
          },
        },
      ])
    })
    const first = await service.redemptions({ ...account, scopes: [] }, { channelSlug: 'creator' })
    expect(first.cursor).toBe('cursor-1')
    expect(first.redemptions[0]).toEqual({
      id: 'redemption-1',
      rewardId: 'reward',
      userId: '200',
      userName: 'Viewer',
      input: 'Hello',
      status: 'UNFULFILLED',
      redeemedAt: '2026-11-02T00:00:00Z',
    })
    const second = await service.redemptions(
      { ...account, scopes: [] },
      { channelSlug: 'creator', rewardId: 'reward', cursor: first.cursor },
    )
    expect(second.cursor).toBeUndefined()
    const requests = calls
      .filter((call) => call.url.hostname === 'gql.twitch.tv')
      .map((call) => JSON.parse(textBody(call.init.body))[0])
    expect(requests[0].operationName).toBe('RedemptionsByRewardID_Paginated')
    expect(requests[0].extensions.persistedQuery.sha256Hash).toBe(
      '74740dc72455f428e464fad11770a543c3ac1092b89cb39ed7411ff3a69e6d37',
    )
    expect(requests[0].variables).toEqual({ channelLogin: 'creator', order: 'NEWEST', count: 50 })
    expect(requests[1].variables).toEqual({
      channelLogin: 'creator',
      order: 'NEWEST',
      count: 50,
      id: 'reward',
      cursor: 'cursor-1',
    })
  })

  test('loads queue counts per reward', async () => {
    const { service, calls } = fixture(() =>
      Response.json([
        {
          data: {
            user: {
              channel: {
                communityPointsSettings: {
                  summarizedRewards: [
                    {
                      count: 3,
                      node: {
                        id: 'reward',
                        title: 'Reward',
                        cost: 20,
                        isEnabled: true,
                        isPaused: true,
                      },
                    },
                  ],
                },
              },
            },
          },
        },
      ]),
    )
    const summary = await service.rewardQueueSummary(account, 'creator')
    expect(summary.rewards[0]).toMatchObject({ id: 'reward', pendingCount: 3, isPaused: true })
    const operation = JSON.parse(textBody(required(calls[0]).init.body))[0]
    expect(operation.operationName).toBe('CoPoRewardQueue')
    expect(operation.extensions.persistedQuery.sha256Hash).toBe(
      '3800572d63eefadf648592b20bd46765b6de50fc7e4afdb32a908e1961497a33',
    )
  })
})

test('viewer pin snapshot uses the documented upstream anonymous query and no credentials', async () => {
  const { service, calls } = fixture(() =>
    Response.json([
      {
        data: {
          channel: {
            pinnedChatMessages: {
              edges: [
                {
                  node: {
                    id: 'pin-id',
                    endsAt: 'later',
                    updatedAt: 'now',
                    pinnedMessage: {
                      id: 'message-id',
                      content: { text: 'Pinned' },
                      sender: { displayName: 'Viewer' },
                    },
                  },
                },
              ],
            },
          },
        },
      },
    ]),
  )
  const snapshot = await service.snapshot({ ...account, scopes: [], webSession: null }, 'friend', [
    'pinnedMessage',
  ])
  expect(snapshot.errors).toEqual({})
  expect(snapshot.pinnedMessage).toEqual({
    id: 'pin-id',
    messageId: 'message-id',
    text: 'Pinned',
    authorName: 'Viewer',
    pinnedAt: 'now',
    expiresAt: 'later',
  })
  expect(calls).toHaveLength(1)
  expect(new Headers(required(calls[0]).init.headers).has('authorization')).toBe(false)
  const operation = JSON.parse(textBody(required(calls[0]).init.body))[0]
  expect(operation.operationName).toBe('GetPinnedChat')
  expect(operation.variables).toEqual({ channelID: '200', count: 1 })
})

test('partial snapshots omit unrelated requests and retain rate-limit status for backoff', async () => {
  const { service, calls } = fixture(() =>
    Response.json({ message: 'Too many requests' }, { status: 429 }),
  )
  const result = await service.snapshot({ ...account, webSession: null }, 'creator', ['polls'])
  expect(calls).toHaveLength(1)
  expect(required(calls[0]).url.pathname).toBe('/helix/polls')
  expect(result.errors.polls).toContain('HTTP 429')
  expect(result.errors.predictions).toBeUndefined()
})

describe('web session channel roles from pinned upstream operations', () => {
  test.each(
    literal([
      [
        'add_editor',
        'AddEditorUser',
        'addEditor',
        '3b52bf904ff9ce1b000ac2358080f538fbd1972c1869804f0d0f345d1a56676c',
        { channelID: '100', targetUserLogin: 'viewer' },
      ],
      [
        'remove_editor',
        'RemoveEditorUser',
        'removeEditor',
        '4699d38183050854dba547d07e340e72bf1f04578f1037a38a1189fa1827790f',
        { channelID: '100', targetUserLogin: 'viewer' },
      ],
      [
        'assign_lead_moderator',
        'AssignChannelRole',
        'assignChannelRole',
        '2d373c90d0d0e6d4fe771bc6136febe6a148eb3d5700d2a0575883a043fbd581',
        { channelID: '100', targetUserID: '200', roleID: 'lead_mod' },
      ],
      [
        'unassign_lead_moderator',
        'UnassignChannelRole',
        'unassignChannelRole',
        '5edbf17877acdb91e65243b5148cfd15b98adc6d8f980492dcde9a7f2e8255e2',
        { channelID: '100', targetUserID: '200', roleID: 'lead_mod' },
      ],
    ]),
  )(
    '%s uses the actual TV operation and variables',
    async (action, operationName, field, hash, variables) => {
      const { service, calls } = fixture(() =>
        Response.json([{ data: { [field]: { isAssigned: true, isUnassigned: true } } }]),
      )
      await service.execute(
        account,
        action === 'add_editor' || action === 'remove_editor'
          ? { action, channelSlug: 'creator', username: 'viewer' }
          : { action, channelSlug: 'creator', userId: '200' },
      )
      expect(calls).toHaveLength(1)
      expect(required(calls[0]).url.toString()).toBe('https://gql.twitch.tv/gql')
      expect(required(calls[0]).init.headers).toMatchObject({
        'Client-Id': 'ue6666qo983tsx6so1t0vnawi233wa',
        Authorization: 'OAuth web-secret',
        Origin: 'https://android.tv.twitch.tv',
      })
      expect(JSON.parse(textBody(required(calls[0]).init.body))).toEqual([
        {
          operationName,
          extensions: { persistedQuery: { version: 1, sha256Hash: hash } },
          variables: { input: variables },
        },
      ])
    },
  )
  test('missing session and rejected role flags never report success', async () => {
    const { service, calls } = fixture(() =>
      Response.json([{ data: { assignChannelRole: { isAssigned: false } } }]),
    )
    const action = {
      action: literal('assign_lead_moderator'),
      channelSlug: 'creator',
      userId: '200',
    }
    await expect(service.execute({ ...account, webSession: null }, action)).rejects.toThrow(
      'web session',
    )
    expect(calls).toHaveLength(0)
    await expect(service.execute(account, action)).rejects.toThrow('did not confirm')
  })
  test('editor provider errors propagate, invalid usernames never reach Twitch', async () => {
    const { service, calls } = fixture(() =>
      Response.json([{ data: { addEditor: { error: { code: 'FORBIDDEN' } } } }]),
    )
    await expect(
      service.execute(account, {
        action: 'add_editor',
        channelSlug: 'creator',
        username: 'viewer',
      }),
    ).rejects.toThrow('FORBIDDEN')
    await expect(
      service.execute(account, {
        action: 'add_editor',
        channelSlug: 'creator',
        username: '../invalid',
      }),
    ).rejects.toThrow('Invalid Twitch username')
    expect(calls).toHaveLength(1)
  })
})

test('subscribes to channel.moderate v2 only with the full scope set and moderator role', async () => {
  const moderationScopes = [
    'moderator:manage:blocked_terms',
    'moderator:manage:chat_settings',
    'moderator:read:unban_requests',
    'moderator:manage:banned_users',
    'moderator:read:chat_messages',
    'moderator:manage:warnings',
    'moderator:read:moderators',
    'moderator:read:vips',
    'user:read:moderated_channels',
  ]
  let isModerator = true
  const { service, calls } = fixture(
    () => Response.json({ data: [{ id: 'subscription' }] }),
    async () => ({ platform: 'twitch', userId: account.platformUserId, isModerator }),
  )
  const moderator = { ...account, scopes: moderationScopes }
  const authorized = await service.subscribe(moderator, 'session', 'friend')
  expect(authorized.subscriptions.map(({ type }) => type)).toContain('channel.moderate')
  expect(calls.map(({ init }) => JSON.parse(textBody(required(init.body))))).toContainEqual({
    type: 'channel.moderate',
    version: '2',
    condition: { broadcaster_user_id: '200', moderator_user_id: '100' },
    transport: { method: 'websocket', session_id: 'session' },
  })

  const alternativeScopes = moderationScopes.map((scope) => {
    if (scope === 'moderator:manage:banned_users') return 'moderator:read:banned_users'
    if (scope === 'moderator:read:chat_messages') return 'moderator:manage:chat_messages'
    return scope
  })
  const alternative = await service.subscribe(
    { ...moderator, scopes: alternativeScopes },
    'session',
    'friend',
  )
  expect(alternative.subscriptions.map(({ type }) => type)).toContain('channel.moderate')

  isModerator = false
  const viewer = await service.subscribe(moderator, 'session', 'friend')
  expect(viewer.subscriptions.map(({ type }) => type)).not.toContain('channel.moderate')
  const missingScope = await service.subscribe(
    { ...moderator, scopes: moderationScopes.filter((scope) => scope !== 'moderator:read:vips') },
    'session',
    'creator',
  )
  expect(missingScope.subscriptions.map(({ type }) => type)).not.toContain('channel.moderate')
})

describe('Twitch built-in automatic channel point rewards', () => {
  test('parses automatic rewards, emote variants, and subscriber status from ChannelPointsContext', async () => {
    const { service } = fixture(() =>
      Response.json([
        {
          data: {
            community: {
              self: { subscriptionBenefit: { id: 'sub-1' } },
              channel: {
                self: { communityPoints: { balance: 2500 } },
                communityPointsSettings: {
                  isEnabled: true,
                  automaticRewards: [
                    {
                      id: '100:CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
                      type: 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
                      pricingType: 'POINTS',
                      cost: 2500,
                      defaultCost: 900,
                      isEnabled: true,
                      isInStock: true,
                      isHiddenForSubs: false,
                      defaultBackgroundColor: '#00FA05',
                      defaultImage: {
                        url: 'https://static-cdn.jtvnw.net/automatic-reward-images/modify-emote-1.png',
                        url2x:
                          'https://static-cdn.jtvnw.net/automatic-reward-images/modify-emote-2.png',
                      },
                    },
                    {
                      id: '100:SEND_HIGHLIGHTED_MESSAGE',
                      type: 'SEND_HIGHLIGHTED_MESSAGE',
                      pricingType: 'POINTS',
                      cost: null,
                      defaultCost: 100,
                      isEnabled: true,
                      isInStock: true,
                      isHiddenForSubs: false,
                      defaultBackgroundColor: '#FF6905',
                      defaultImage: {
                        url2x:
                          'https://static-cdn.jtvnw.net/automatic-reward-images/highlight-2.png',
                      },
                    },
                    {
                      id: '100:RANDOM_SUB_EMOTE_UNLOCK',
                      type: 'RANDOM_SUB_EMOTE_UNLOCK',
                      pricingType: 'POINTS',
                      cost: null,
                      defaultCost: 320,
                      isEnabled: false,
                      isInStock: true,
                      isHiddenForSubs: true,
                      defaultBackgroundColor: '#8205B4',
                    },
                    {
                      id: '100:SEND_ANIMATED_MESSAGE',
                      type: 'SEND_ANIMATED_MESSAGE',
                      pricingType: 'BITS',
                      cost: null,
                      defaultCost: 0,
                      isEnabled: true,
                    },
                    {
                      id: '100:SINGLE_MESSAGE_BYPASS_SUB_MODE',
                      type: 'SINGLE_MESSAGE_BYPASS_SUB_MODE',
                      pricingType: 'POINTS',
                      cost: 750,
                      defaultCost: 350,
                      isEnabled: true,
                      isInStock: true,
                      isHiddenForSubs: true,
                      cooldownExpiresAt: '2026-12-17T01:00:00Z',
                      defaultBackgroundColor: '#9146FF',
                    },
                    {
                      id: '100:CHOSEN_SUB_EMOTE_UNLOCK',
                      type: 'CHOSEN_SUB_EMOTE_UNLOCK',
                      pricingType: 'POINTS',
                      cost: null,
                      defaultCost: 480,
                      isEnabled: true,
                      isInStock: true,
                      isHiddenForSubs: true,
                      defaultBackgroundColor: '#00C8AF',
                    },
                  ],
                  customRewards: [
                    {
                      id: 'custom-1',
                      title: 'Hydrate',
                      cost: 50,
                      isEnabled: true,
                      isPaused: false,
                      isInStock: true,
                    },
                  ],
                  emoteVariants: [
                    {
                      id: '1723951',
                      isUnlockable: true,
                      emote: { id: '1723951', token: 'shroud1' },
                      modifications: [
                        {
                          id: '1723951_BW',
                          emote: { id: '1723951_BW', token: 'shroud1_BW' },
                          modifier: { id: 'MOD_BW' },
                        },
                      ],
                    },
                    {
                      id: '9999999',
                      isUnlockable: false,
                      emote: { id: '9999999', token: 'shroudTier2' },
                      modifications: [],
                    },
                  ],
                },
              },
            },
          },
        },
      ]),
    )

    const own = await service.snapshot(account, 'creator', ['rewards'])
    expect(own.errors).toEqual({})
    expect(own.pointsBalance).toBe(2500)
    expect(own.viewerIsSubscriber).toBe(true)
    expect(own.rewards.map((entry) => entry.automaticType ?? entry.id)).toEqual([
      'SEND_HIGHLIGHTED_MESSAGE',
      'RANDOM_SUB_EMOTE_UNLOCK',
      'SINGLE_MESSAGE_BYPASS_SUB_MODE',
      'CHOSEN_SUB_EMOTE_UNLOCK',
      'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
      'custom-1',
    ])
    expect(required(own.rewards[0])).toMatchObject({
      id: '100:SEND_HIGHLIGHTED_MESSAGE',
      cost: 100,
      isEnabled: true,
      isInputRequired: true,
      manageable: true,
      backgroundColor: '#FF6905',
      imageUrl: 'https://static-cdn.jtvnw.net/automatic-reward-images/highlight-2.png',
    })
    expect(required(own.rewards[1])).toMatchObject({
      cost: 320,
      isEnabled: false,
      isHiddenForSubs: true,
      isInputRequired: false,
    })
    expect(required(own.rewards[2])).toMatchObject({
      cost: 750,
      isInputRequired: true,
      cooldownExpiresAt: '2026-12-17T01:00:00Z',
    })
    expect(own.unlockableEmotes).toEqual([
      {
        id: '1723951',
        token: 'shroud1',
        isUnlockable: true,
        modifications: [{ id: '1723951_BW', token: 'shroud1_BW', modifierId: 'MOD_BW' }],
      },
      {
        id: '9999999',
        token: 'shroudTier2',
        isUnlockable: false,
        modifications: [],
      },
    ])

    const foreign = await service.snapshot(account, 'friend', ['rewards'])
    expect(required(foreign.rewards[0]).manageable).toBeUndefined()
  })

  test('returns empty rewards when channel points are disabled on the channel', async () => {
    const { service } = fixture(() =>
      Response.json([
        {
          data: {
            community: {
              channel: {
                self: { communityPoints: { balance: 100 } },
                communityPointsSettings: {
                  isEnabled: false,
                  automaticRewards: [
                    {
                      id: '100:SEND_HIGHLIGHTED_MESSAGE',
                      type: 'SEND_HIGHLIGHTED_MESSAGE',
                      pricingType: 'POINTS',
                      defaultCost: 100,
                      isEnabled: true,
                    },
                  ],
                  customRewards: [
                    { id: 'c1', title: 'Hydrate', cost: 100, isEnabled: true, isPaused: false },
                  ],
                },
              },
            },
          },
        },
      ]),
    )
    const snapshot = await service.snapshot(account, 'creator', ['rewards'])
    expect(snapshot.rewards).toEqual([])
    expect(snapshot.unlockableEmotes).toEqual([])
  })

  test('redeems all five automatic reward types with the exact GQL mutations', async () => {
    const redemptionCases: {
      action: TwitchActivityAction
      operationName: string
      responseField: string
      responseData: Record<string, unknown>
      expectedInput: Record<string, unknown>
      expectedUnlocked?: { id: string; token: string }
    }[] = [
      {
        action: {
          channelSlug: 'creator',
          action: 'redeem_reward',
          rewardId: '100:SEND_HIGHLIGHTED_MESSAGE',
          rewardTitle: 'Highlight My Message',
          cost: 100,
          input: 'Hello chat!',
          automaticType: 'SEND_HIGHLIGHTED_MESSAGE',
        },
        operationName: 'SendHighlightedChatMessage',
        responseField: 'sendHighlightedChatMessage',
        responseData: { balance: 900, error: null },
        expectedInput: { channelID: '100', cost: 100, message: 'Hello chat!' },
      },
      {
        action: {
          channelSlug: 'creator',
          action: 'redeem_reward',
          rewardId: '100:SINGLE_MESSAGE_BYPASS_SUB_MODE',
          rewardTitle: 'Send a Message in Sub-Only Mode',
          cost: 350,
          input: 'Sub-only hello!',
          automaticType: 'SINGLE_MESSAGE_BYPASS_SUB_MODE',
        },
        operationName: 'SendSubsOnlyMessage',
        responseField: 'sendChatMessageThroughSubscriberMode',
        responseData: { balance: 650, error: null },
        expectedInput: { channelID: '100', cost: 350, message: 'Sub-only hello!' },
      },
      {
        action: {
          channelSlug: 'creator',
          action: 'redeem_reward',
          rewardId: '100:RANDOM_SUB_EMOTE_UNLOCK',
          rewardTitle: 'Unlock a Random Sub Emote',
          cost: 320,
          automaticType: 'RANDOM_SUB_EMOTE_UNLOCK',
        },
        operationName: 'UnlockRandomSubscriberEmote',
        responseField: 'unlockRandomSubscriberEmote',
        responseData: { balance: 680, emote: { id: '1723951', token: 'shroud1' }, error: null },
        expectedInput: { channelID: '100', cost: 320 },
        expectedUnlocked: { id: '1723951', token: 'shroud1' },
      },
      {
        action: {
          channelSlug: 'creator',
          action: 'redeem_reward',
          rewardId: '100:CHOSEN_SUB_EMOTE_UNLOCK',
          rewardTitle: 'Choose an Emote to Unlock',
          cost: 480,
          automaticType: 'CHOSEN_SUB_EMOTE_UNLOCK',
          emoteId: '1723951',
          emoteToken: 'shroud1',
        },
        operationName: 'UnlockChosenSubscriberEmote',
        responseField: 'unlockChosenSubscriberEmote',
        responseData: { balance: 520, error: null },
        expectedInput: { channelID: '100', emoteID: '1723951', cost: 480 },
        expectedUnlocked: { id: '1723951', token: 'shroud1' },
      },
      {
        action: {
          channelSlug: 'creator',
          action: 'redeem_reward',
          rewardId: '100:CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
          rewardTitle: 'Modify a Single Emote',
          cost: 900,
          automaticType: 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK',
          emoteId: '1723951_BW',
          emoteToken: 'shroud1_BW',
        },
        operationName: 'UnlockChosenModifiedSubscriberEmote',
        responseField: 'unlockChosenModifiedSubscriberEmote',
        responseData: { balance: 100, error: null },
        expectedInput: { channelID: '100', emoteID: '1723951_BW', cost: 900 },
        expectedUnlocked: { id: '1723951_BW', token: 'shroud1_BW' },
      },
    ]

    await Promise.all(
      redemptionCases.map(async (item) => {
        const { service, calls } = fixture(() =>
          Response.json([{ data: { [item.responseField]: item.responseData } }]),
        )
        const result = await service.execute(account, item.action)
        expect(calls).toHaveLength(1)
        const call = required(calls[0])
        expect(new Headers(call.init.headers).get('client-id')).toBe(
          'ue6666qo983tsx6so1t0vnawi233wa',
        )
        const op = JSON.parse(textBody(call.init.body))[0]
        expect(op.operationName).toBe(item.operationName)
        expect(op.query).toContain(item.responseField)
        expect(op.variables.input).toMatchObject(item.expectedInput)
        expect(typeof op.variables.input.transactionID).toBe('string')
        expect(op.variables.input.transactionID).toHaveLength(32)
        expect(result.unlockedEmote).toEqual(item.expectedUnlocked)
      }),
    )
  })

  test('validates required inputs and maps GQL errors for automatic rewards', async () => {
    const { service, calls } = fixture(() =>
      Response.json([
        { data: { sendHighlightedChatMessage: { error: { code: 'INSUFFICIENT_POINTS' } } } },
      ]),
    )
    await expect(
      service.execute(account, {
        channelSlug: 'creator',
        action: 'redeem_reward',
        rewardId: '100:SEND_HIGHLIGHTED_MESSAGE',
        rewardTitle: 'Highlight My Message',
        cost: 100,
        input: '   ',
        automaticType: 'SEND_HIGHLIGHTED_MESSAGE',
      }),
    ).rejects.toThrow('Reward message')
    await expect(
      service.execute(account, {
        channelSlug: 'creator',
        action: 'redeem_reward',
        rewardId: '100:CHOSEN_SUB_EMOTE_UNLOCK',
        rewardTitle: 'Choose an Emote to Unlock',
        cost: 480,
        automaticType: 'CHOSEN_SUB_EMOTE_UNLOCK',
      }),
    ).rejects.toThrow('Emote ID')
    expect(calls).toHaveLength(0)

    await expect(
      service.execute(account, {
        channelSlug: 'creator',
        action: 'redeem_reward',
        rewardId: '100:SEND_HIGHLIGHTED_MESSAGE',
        rewardTitle: 'Highlight My Message',
        cost: 100,
        input: 'Hello',
        automaticType: 'SEND_HIGHLIGHTED_MESSAGE',
      }),
    ).rejects.toThrow('Not enough channel points.')
  })

  test('toggles automatic reward enabled state via UpdateCommunityPointsAutomaticReward', async () => {
    const { service, calls } = fixture(() =>
      Response.json([
        {
          data: {
            updateCommunityPointsAutomaticReward: {
              reward: { id: '100:SEND_HIGHLIGHTED_MESSAGE', isEnabled: false, cost: 250 },
              error: null,
            },
          },
        },
      ]),
    )
    await service.execute(account, {
      channelSlug: 'creator',
      action: 'update_reward',
      rewardId: '100:SEND_HIGHLIGHTED_MESSAGE',
      automaticType: 'SEND_HIGHLIGHTED_MESSAGE',
      patch: { isEnabled: false, cost: 250 },
    })
    expect(calls).toHaveLength(1)
    const op = JSON.parse(textBody(required(calls[0]).init.body))[0]
    expect(op.operationName).toBe('UpdateCommunityPointsAutomaticReward')
    expect(op.variables).toEqual({
      input: {
        channelID: '100',
        rewardType: 'SEND_HIGHLIGHTED_MESSAGE',
        isEnabled: false,
        cost: 250,
      },
    })

    await expect(
      service.execute(account, {
        channelSlug: 'creator',
        action: 'update_reward',
        rewardId: '100:SEND_HIGHLIGHTED_MESSAGE',
        automaticType: 'SEND_HIGHLIGHTED_MESSAGE',
        patch: { isPaused: true },
      }),
    ).rejects.toThrow('enable and cost')
  })
})

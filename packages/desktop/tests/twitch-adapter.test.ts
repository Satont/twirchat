import { afterEach, describe, expect, test } from 'bun:test'

import {
  TwitchAdapter,
  twitchAuthorAppearance,
  twitchMessageMetadata,
  type TwitchModerationEvents,
} from '@desktop/platforms/twitch/adapter'
import type { Account, NormalizedChatMessage } from '@twirchat/shared/types'
import { ChatClient, ChatMessage, LogLevel, parseTwitchMessage, UserState } from '@twurple/chat'

import { compileChatSearch } from '../src/gpuix/chat-tools'
import { compileMessageRules, DEFAULT_CHAT_RULES } from '../src/gpuix/message-rules'
import { createTwitchBadgeCatalog } from '../src/platforms/twitch/badge-catalog'
import { parseTwitchBadgeCatalog } from '../src/platforms/twitch/badge-data'
import { normalizeTwitchChatMessage } from '../src/platforms/twitch/normalize-message'
import { onTwitchSendRejected } from '../src/platforms/twitch/send-outcomes'
import { createTwitchSenderPool, type TwitchSenderPool } from '../src/platforms/twitch/sender-pool'
import { normalizedChatMessageSchema } from '../src/services/persisted-schemas'
import { compareMessages } from '../src/views/main/utils/chat-message-buffer'

describe('twitchMessageMetadata', () => {
  test('preserves Twitch first/returning/highlight/reward/bits/subscription/shared-chat metadata', () => {
    expect(
      twitchMessageMetadata({
        isFirst: true,
        isReturningChatter: true,
        isHighlight: true,
        rewardId: 'reward-id',
        bits: 100,
        tags: new Map([
          ['source-room-id', 'other-channel'],
          ['source-id', 'other-message'],
        ]),
        userInfo: { badgeInfo: new Map([['subscriber', '24']]) },
      }),
    ).toEqual({
      firstMessage: true,
      returningChatter: true,
      highlighted: true,
      rewardId: 'reward-id',
      bits: 100,
      subscriptionMonths: 24,
      sharedChat: { sourceChannelId: 'other-channel', sourceMessageId: 'other-message' },
    })
    const plain = twitchMessageMetadata({
      isFirst: false,
      isReturningChatter: false,
      isHighlight: false,
      rewardId: null,
      bits: 0,
      tags: new Map(),
      userInfo: { badgeInfo: new Map() },
    })
    expect(plain).toEqual({ firstMessage: false, returningChatter: false, highlighted: false })
  })
})

const clients: ChatClient[] = []
afterEach(() => {
  for (const client of clients.splice(0)) client.quit()
})

function readerFixture(
  login = 'satont',
  channel = 'satont',
  senders?: TwitchSenderPool,
  moderationEvents?: TwitchModerationEvents,
) {
  const client = new ChatClient({ logger: { minLevel: LogLevel.CRITICAL } })
  clients.push(client)
  const adapter = new TwitchAdapter(senders, undefined, moderationEvents)
  Object.assign(adapter, {
    chatClient: client,
    channelName: channel,
    anonymous: false,
    login,
    accountId: 'twitch:123',
    isConnected: true,
    badges: parseTwitchBadgeCatalog({
      badges: {
        'broadcaster/1': 'https://example.com/broadcaster.png',
        'moderator/1': 'https://example.com/moderator.png',
        'subscriber/12': 'https://example.com/subscriber.png',
      },
    }),
  })
  adapter['setupEventHandlers']()
  const messages: NormalizedChatMessage[] = []
  adapter.on('message', (message) => messages.push(message))
  return { adapter, client, messages }
}

function writerFixture(
  write: (client: ChatClient, channel: string, text: string, replyTo?: string) => Promise<void>,
  acquire = async () => {},
) {
  const client = new ChatClient({ logger: { minLevel: LogLevel.CRITICAL } })
  clients.push(client)
  return createTwitchSenderPool({
    refreshToken: async () => 'fixture',
    acquire,
    createClient: () => ({
      connect() {},
      quit: () => client.quit(),
      async join() {},
      part() {},
      say: (channel, text, replyTo) => write(client, channel, text, replyTo),
      onConnect: (handler) => queueMicrotask(handler),
      onDisconnect: (handler) => {
        client.onDisconnect(handler)
      },
      onAuthenticationFailure() {},
      onUserState: (handler) => {
        client.irc.onTypedMessage(UserState, (message) => handler(message.channel, message.tags))
      },
      onRejected: (handler) => onTwitchSendRejected(client, handler),
    }),
  })
}

describe('Twitch system notices', () => {
  test.each([
    { anonymous: false, nick: 'viewer', mode: 'authenticated' },
    { anonymous: true, nick: 'justinfan12345', mode: 'anonymous' },
  ])(
    'groups membership changes in $mode chat without treating them as self joins',
    async ({ anonymous, nick, mode }) => {
      const { adapter, client, messages } = readerFixture('viewer', 'another')
      Object.assign(adapter, { anonymous, isConnected: false })
      const notices: NormalizedChatMessage[] = []
      const statuses: unknown[] = []
      adapter.on('notice', (notice) => notices.push(notice))
      adapter.on('status', (status) => statuses.push(status))

      client.irc.receiveLine(`:tmi.twitch.tv 001 ${nick} :Welcome, GLHF!`)
      const firstJoinAt = Date.now()
      client.irc.receiveLine(':maya!maya@maya.tmi.twitch.tv JOIN #another')
      const firstJoinReceivedAt = Date.now()
      client.irc.receiveLine(':MAYA!maya@maya.tmi.twitch.tv JOIN #another')
      client.irc.receiveLine(':liam!liam@liam.tmi.twitch.tv JOIN #another')
      client.irc.receiveLine(':liam!liam@liam.tmi.twitch.tv JOIN #elsewhere')
      client.irc.receiveLine(':liam!liam@liam.tmi.twitch.tv PART #elsewhere')
      expect(statuses).toEqual([])

      const self = `:${nick.toUpperCase()}!${nick}@${nick}.tmi.twitch.tv`
      client.irc.receiveLine(`${self} JOIN #another`)
      client.irc.receiveLine(`${self} JOIN #another`)
      client.irc.receiveLine(`${self} PART #another`)
      client.irc.receiveLine(':maya!maya@maya.tmi.twitch.tv PART #another')
      expect(statuses).toEqual([
        { platform: 'twitch', channelLogin: 'another', status: 'connected', mode },
      ])
      expect(notices).toEqual([])
      await Bun.sleep(1050)
      expect(messages).toEqual([])
      expect(notices).toMatchObject([
        {
          channelId: 'another',
          text: 'maya, liam',
          type: 'system',
          metadata: { twitchNotice: { kind: 'join' } },
        },
        {
          channelId: 'another',
          text: 'maya',
          type: 'system',
          metadata: { twitchNotice: { kind: 'part' } },
        },
      ])
      expect(notices[0]?.id).not.toBe(notices[1]?.id)
      expect(notices[0]?.timestamp.getTime()).toBeGreaterThanOrEqual(firstJoinAt)
      expect(notices[0]?.timestamp.getTime()).toBeLessThanOrEqual(firstJoinReceivedAt)
      const simultaneous = notices.map((notice) => ({ ...notice, timestamp: new Date(0) }))
      expect(simultaneous.toReversed().toSorted(compareMessages)).toEqual(simultaneous)
      for (const notice of notices)
        expect(normalizedChatMessageSchema.parse(JSON.parse(JSON.stringify(notice)))).toEqual(
          notice,
        )
    },
  )

  test('flushes a full membership row early and discards pending rows on disconnect', async () => {
    const { adapter, client } = readerFixture('viewer', 'another')
    const notices: string[] = []
    adapter.on('notice', ({ text }) => notices.push(text))
    const users = Array.from({ length: 20 }, (_, index) => `viewer${index}`)
    for (const user of [...users, 'overflow']) {
      client.irc.receiveLine(`:${user}!${user}@${user}.tmi.twitch.tv JOIN #another`)
    }
    expect(notices).toEqual([users.join(', ')])

    const stale = readerFixture('viewer', 'another')
    stale.adapter.on('notice', ({ text }) => notices.push(text))
    stale.client.irc.receiveLine(':discarded!discarded@discarded.tmi.twitch.tv JOIN #another')
    await stale.adapter.disconnect()
    stale.client.irc.receiveLine(':late!late@late.tmi.twitch.tv PART #another')

    await Bun.sleep(1050)
    expect(notices).toEqual([users.join(', '), 'overflow'])
  })

  test('shows IRC moderation actions without redisplaying deleted content', () => {
    const { adapter, client, messages } = readerFixture('viewer', 'another')
    const notices: NormalizedChatMessage[] = []
    const sequence: string[] = []
    adapter.on('notice', (notice) => {
      notices.push(notice)
      sequence.push('notice')
    })
    adapter.on('moderation', (event) => sequence.push(event.action))
    adapter.on('chat_clear', () => sequence.push('clear'))
    client.irc.receiveLine(
      '@room-id=420;target-user-id=10;tmi-sent-ts=1780000000000 :tmi.twitch.tv CLEARCHAT #another :maya',
    )
    client.irc.receiveLine(
      '@room-id=420;target-user-id=11;tmi-sent-ts=1780000001000;ban-duration=60 :tmi.twitch.tv CLEARCHAT #another :liam',
    )
    client.irc.receiveLine(
      '@login=liam;target-msg-id=some-message;tmi-sent-ts=1780000002000 :tmi.twitch.tv CLEARMSG #another :Deleted original text',
    )
    client.irc.receiveLine(
      '@room-id=420;tmi-sent-ts=1780000003000 :tmi.twitch.tv CLEARCHAT #another',
    )

    expect(messages).toHaveLength(0)
    expect(sequence).toEqual([
      'ban',
      'notice',
      'timeout',
      'notice',
      'delete_message',
      'notice',
      'clear',
      'notice',
    ])
    expect(notices.map((notice) => notice.text)).toEqual([
      '@maya was banned',
      '@liam was timed out for 60s',
      'Deleted a message from @liam',
      'Chat was cleared',
    ])
    expect(notices.at(-1)).toMatchObject({
      id: 'twitch:notice:clear:another:1780000003000',
      channelId: 'another',
      timestamp: new Date(1780000003000),
      metadata: { twitchNotice: { kind: 'moderation' } },
    })
  })

  test('defers local ban and timeout notices to Channel Moderate on subscribed channels', () => {
    const { adapter, client } = readerFixture('viewer', 'another', undefined, {
      hasModerationEvents: (channel) => channel === 'another',
    })
    const notices: string[] = []
    const actions: string[] = []
    adapter.on('notice', ({ text }) => notices.push(text))
    adapter.on('moderation', ({ action }) => actions.push(action))
    client.irc.receiveLine(
      '@room-id=420;target-user-id=10;tmi-sent-ts=1780000000000 :tmi.twitch.tv CLEARCHAT #another :maya',
    )
    client.irc.receiveLine(
      '@room-id=420;target-user-id=11;tmi-sent-ts=1780000001000;ban-duration=60 :tmi.twitch.tv CLEARCHAT #another :liam',
    )
    expect(actions).toEqual(['ban', 'timeout'])
    expect(notices).toEqual([])
  })

  test('seeds initial room modes silently and deduplicates IRC mode confirmations', () => {
    const { adapter, client } = readerFixture('viewer', 'another')
    const notices: string[] = []
    adapter.on('notice', ({ text }) => notices.push(text))
    client.irc.receiveLine(
      '@emote-only=0;followers-only=-1;r9k=0;room-id=420;slow=0;subs-only=0 :tmi.twitch.tv ROOMSTATE #another',
    )
    expect(adapter.getRoomState()).toMatchObject({ subscribersOnly: false, slowSeconds: 0 })
    expect(notices).toHaveLength(0)
    client.irc.receiveLine('@slow=15 :tmi.twitch.tv ROOMSTATE #another')
    client.irc.receiveLine('@followers-only=0 :tmi.twitch.tv ROOMSTATE #another')
    client.irc.receiveLine('@subs-only=1 :tmi.twitch.tv ROOMSTATE #another')
    client.irc.receiveLine(
      '@msg-id=subs_on :tmi.twitch.tv NOTICE #another :This room is now in subscribers-only mode.',
    )
    client.irc.receiveLine('@emote-only=1 :tmi.twitch.tv ROOMSTATE #another')
    client.irc.receiveLine('@r9k=1 :tmi.twitch.tv ROOMSTATE #another')
    expect(notices).toEqual([
      'Slow mode enabled (15s)',
      'Followers-only mode enabled',
      'Subscribers-only mode enabled',
      'Emote-only mode enabled',
      'Unique chat mode enabled',
    ])
  })

  test('routes IRC notices separately from regular messages and keeps the provider identity', () => {
    const { adapter, client, messages } = readerFixture('viewer', 'another')
    const notices: NormalizedChatMessage[] = []
    const events: string[] = []
    adapter.on('notice', (notice) => notices.push(notice))
    adapter.on('event', (event) => events.push(event.type))
    const send = (id: string, tags: string, detail = '') =>
      client.irc.receiveLine(
        `@id=${id};room-id=420;tmi-sent-ts=1780000000000;${tags} :tmi.twitch.tv USERNOTICE #another${detail}`,
      )

    send('sub', 'msg-id=sub;login=maya;display-name=Maya;user-id=10;msg-param-sub-plan=Prime')
    send(
      'resub',
      'msg-id=resub;login=maya;display-name=Maya;user-id=10;msg-param-cumulative-months=12;system-msg=Maya\\ssubscribed\\sfor\\s12\\smonths!',
      ' :Happy anniversary!',
    )
    send(
      'gift',
      'msg-id=subgift;login=maya;display-name=Maya;user-id=10;msg-param-recipient-id=20;msg-param-recipient-user-name=liam;msg-param-recipient-display-name=Liam',
    )
    send('batch', 'msg-id=submysterygift;login=ananonymousgifter;msg-param-mass-gift-count=5')
    send('raid', 'msg-id=raid;msg-param-displayName=Maya;msg-param-viewerCount=42')
    send(
      'reward',
      'msg-id=rewardgift;login=maya;display-name=Maya;user-id=10;msg-param-trigger-type=CHEER;msg-param-selected-count=3',
    )
    send('unrelated-reward', 'msg-id=rewardgift;msg-param-trigger-type=OTHER')

    expect(messages).toEqual([])
    expect(events).toEqual(['sub', 'resub', 'gift_sub', 'raid'])
    expect(notices.map((notice) => [notice.metadata?.twitchNotice?.kind, notice.text])).toEqual([
      ['sub', 'Maya subscribed with Prime.'],
      ['resub', 'Maya subscribed for 12 months!'],
      ['gift_sub', 'Maya gifted a subscription to Liam.'],
      ['community_gift', 'Anonymous gifted 5 subscriptions to the community.'],
      ['raid', 'Maya raided with 42 viewers.'],
      ['reward_gift', 'Maya shared 3 rewards with a Cheer.'],
    ])
    expect(notices[1]).toMatchObject({
      id: 'twitch:notice:resub',
      type: 'system',
      channelId: 'another',
      timestamp: new Date(1780000000000),
      metadata: { twitchNotice: { detail: 'Happy anniversary!' } },
    })
    expect(notices[2]?.author).toMatchObject({ id: '10', username: 'maya', displayName: 'Maya' })
  })

  test('shows moderator anniversaries and watch streaks from Twitch IRC', async () => {
    const { adapter, client, messages } = readerFixture('viewer', 'another')
    const notices: NormalizedChatMessage[] = []
    adapter.on('notice', (notice) => notices.push(notice))
    const send = (tags: string, detail = '') =>
      client.irc.receiveLine(
        `@room-id=420;tmi-sent-ts=1780000000000;${tags} :tmi.twitch.tv USERNOTICE #another${detail}`,
      )

    send(
      'id=anniversary;msg-id=modiversary;login=maya;display-name=Maya;user-id=10;msg-param-months=108;system-msg=has\\sbeen\\sa\\smoderator\\sfor\\s24\\smonths!',
      ' :Thanks for nine years!',
    )
    send(
      'id=streak;msg-id=viewermilestone;login=liam;display-name=Liam;user-id=11;msg-param-category=watch-streak;msg-param-value=3;msg-param-id=milestone-event',
      ' :Three in a row!',
    )
    send(
      'id=shared;msg-id=sharedchatnotice;source-msg-id=modiversary;source-id=origin;source-room-id=421;login=maya;msg-param-months=1',
    )
    send('id=unrelated;msg-id=viewermilestone;msg-param-category=other;msg-param-value=5')
    send('id=shared-sub;msg-id=sharedchatnotice;source-msg-id=sub;source-room-id=421')

    expect(messages).toEqual([])
    expect(notices).toHaveLength(3)
    expect(notices[0]).toMatchObject({
      id: 'twitch:notice:anniversary',
      channelId: 'another',
      timestamp: new Date(1780000000000),
      type: 'system',
      author: { id: '10', username: 'maya', displayName: 'Maya' },
      text: 'Maya has been a moderator for 108 months!',
      metadata: { twitchNotice: { kind: 'modiversary', detail: 'Thanks for nine years!' } },
    })
    expect(notices[0]?.metadata?.flags).toBeUndefined()
    expect(notices[1]).toMatchObject({
      id: 'twitch:notice:streak',
      text: 'Liam watched 3 streams in a row!',
      metadata: {
        flags: { watch_streak: true },
        twitchNotice: { kind: 'watch_streak', detail: 'Three in a row!' },
      },
    })
    expect(notices[2]).toMatchObject({
      id: 'twitch:notice:shared',
      channelId: 'another',
      text: 'maya has been a moderator for 1 month!',
      metadata: {
        twitchNotice: { kind: 'modiversary' },
        sharedChat: { sourceChannelId: '421', sourceMessageId: 'origin' },
      },
    })
    const watchStreak = await compileChatSearch('is:watch-streak')
    expect(notices.filter((notice) => watchStreak.matches(notice, {})).map(({ id }) => id)).toEqual(
      ['twitch:notice:streak'],
    )
    for (const notice of notices)
      expect(normalizedChatMessageSchema.parse(JSON.parse(JSON.stringify(notice)))).toEqual(notice)
  })

  test('shows milestone notices when Twitch omits a valid count', () => {
    const { adapter, client } = readerFixture('viewer', 'another')
    const notices: string[] = []
    adapter.on('notice', ({ text }) => notices.push(text))
    client.irc.receiveLine(
      '@msg-id=modiversary;display-name=Maya :tmi.twitch.tv USERNOTICE #another',
    )
    client.irc.receiveLine(
      '@msg-id=viewermilestone;display-name=Liam;msg-param-category=watch-streak;msg-param-value=-1 :tmi.twitch.tv USERNOTICE #another',
    )
    expect(notices).toEqual([
      'Maya is celebrating a moderator anniversary!',
      'Liam shared a watch streak!',
    ])
  })
})

describe('Twitch incoming message appearance', () => {
  test('resolves authoritative badges and color without inventing channel roles', () => {
    expect(twitchAuthorAppearance(new Map(), new Map()).badges).toEqual([])
    expect(
      twitchAuthorAppearance(
        new Map([
          ['badges', 'broadcaster/1,subscriber/12'],
          ['color', '#123456'],
        ]),
        parseTwitchBadgeCatalog({ badges: { 'subscriber/12': 'https://example.com/sub.png' } }),
      ),
    ).toEqual({
      badges: [
        { id: 'broadcaster/1', type: 'broadcaster', text: 'broadcaster' },
        {
          id: 'subscriber/12',
          type: 'subscriber',
          text: 'subscriber',
          imageUrl: 'https://example.com/sub.png',
        },
      ],
      color: '#123456',
    })
  })

  test.each(['PRIMARY', 'BLUE', 'GREEN', 'ORANGE', 'PURPLE'])(
    '%s announcements preserve their color separately from sender appearance',
    (color) => {
      const { client, messages } = readerFixture()
      client.irc.receiveLine(
        `@badges=moderator/1;color=#ABCDEF;display-name=Mod;user-id=456;id=announcement-id;msg-id=announcement;msg-param-color=${color} :tmi.twitch.tv USERNOTICE #satont :announcement body`,
      )
      expect(messages.at(-1)?.author.badges?.at(0)?.type).toBe('moderator')
      expect(messages.at(-1)?.author.color).toBe('#ABCDEF')
      expect(messages.at(-1)?.metadata?.announcement).toBe(color.toLowerCase())
      expect(messages.at(-1)?.text).toBe('announcement body')
      expect(messages.at(-1)?.channelId).toBe('satont')
      expect(messages.at(-1)?.id).toBe('announcement-id')
    },
  )

  test('a badge catalog that arrives late applies to the next live message with metadata', async () => {
    const { adapter, client, messages } = readerFixture()
    const response = Promise.withResolvers<Response>()
    const catalog = createTwitchBadgeCatalog({
      fetch: async (path) =>
        path.includes('scope=channel')
          ? response.promise
          : Response.json({ badges: {} }, { status: 404 }),
    })
    try {
      Object.assign(adapter, { badges: catalog.resolver('satont') })
      const ready = catalog.ready('satont', 60_000)
      const line = (id: string) =>
        `@badges=broadcaster/1;id=${id};msg-id=announcement;msg-param-color=PRIMARY :tmi.twitch.tv USERNOTICE #satont :${id}`
      client.irc.receiveLine(line('before-catalog'))
      expect(messages.at(-1)?.author.badges[0]).toEqual({
        id: 'broadcaster/1',
        type: 'broadcaster',
        text: 'broadcaster',
      })
      response.resolve(
        Response.json({
          badges: { 'broadcaster/1': 'https://example.com/broadcaster.png' },
          badgeMetadata: {
            'broadcaster/1': { title: 'Broadcaster', description: 'The channel owner.' },
          },
        }),
      )
      await ready
      client.irc.receiveLine(line('after-catalog'))
      expect(messages.at(-1)?.author.badges[0]).toEqual({
        id: 'broadcaster/1',
        type: 'broadcaster',
        text: 'Broadcaster',
        description: 'The channel owner.',
        imageUrl: 'https://example.com/broadcaster.png',
      })
    } finally {
      catalog.dispose()
    }
  })
})

describe('Twitch writer and reader', () => {
  test('decodes IRC actions before resolving emote positions', async () => {
    const { adapter, client, messages } = readerFixture()
    const received = Promise.withResolvers<void>()
    adapter.on('message', (message) => {
      if (message.id === 'plain') received.resolve()
    })
    client.irc.receiveLine(
      '@id=action;emotes=25:2-6 :maya!maya@maya.tmi.twitch.tv PRIVMSG #satont :\u0001ACTION 🚀 Kappa\u0001',
    )
    client.irc.receiveLine('@id=plain :maya!maya@maya.tmi.twitch.tv PRIVMSG #satont :ACTION 123')
    await received.promise

    expect(messages).toHaveLength(2)
    expect(messages).toMatchObject([
      {
        id: 'action',
        text: '🚀 Kappa',
        type: 'action',
        emotes: [{ id: '25', name: 'Kappa', positions: [{ start: 3, end: 7 }] }],
      },
      { id: 'plain', text: 'ACTION 123', type: 'message' },
    ])
  })

  test('a writer acknowledgment creates no row and the incoming IRC reply supplies its metadata', async () => {
    const written: Array<{ channel: string; text: string; replyTo?: string }> = []
    const senders = writerFixture(async (writer, channel, text, replyTo) => {
      written.push({ channel, text, replyTo })
      writer.irc.receiveLine('@id=real-message :tmi.twitch.tv USERSTATE #satont')
    })
    const { adapter, client, messages } = readerFixture('satont', 'satont', senders)
    try {
      await adapter.sendMessage('satont', 'reply', 'parent')
      expect(written).toEqual([{ channel: 'satont', text: 'reply', replyTo: 'parent' }])
      expect(messages).toEqual([])

      const received = Promise.withResolvers<NormalizedChatMessage>()
      adapter.on('message', received.resolve)
      client.irc.receiveLine(
        '@badges=broadcaster/1;id=real-message;reply-parent-msg-id=parent;reply-parent-msg-body=original;reply-parent-user-id=456;reply-parent-user-login=viewer;reply-parent-display-name=Viewer :satont!satont@satont.tmi.twitch.tv PRIVMSG #satont :@Viewer reply',
      )
      expect(await received.promise).toMatchObject({
        id: 'real-message',
        text: 'reply',
        author: { badges: [{ id: 'broadcaster/1' }] },
        reply: {
          parentMessageId: 'parent',
          parentMessageText: 'original',
          parentAuthor: { id: '456', username: 'viewer', displayName: 'Viewer' },
        },
      })
      expect(messages).toHaveLength(1)
    } finally {
      await adapter.disconnect()
    }
  })

  test('strips the leading Twitch reply ping while shifting emote positions and preserving intentional mentions', async () => {
    const normalize = (line: string): NormalizedChatMessage => {
      const parsed = parseTwitchMessage(line)
      if (!(parsed instanceof ChatMessage)) throw new Error('Expected ChatMessage')
      return normalizeTwitchChatMessage(parsed, new Map())
    }

    const replyTags =
      'id=r1;user-id=10;display-name=LanorEeazy;reply-parent-msg-id=p1;reply-parent-msg-body=@lanoreeazy\\shello;reply-parent-user-id=20;reply-parent-user-login=infybtw;reply-parent-display-name=InfyBtw'

    // Strips leading @login with emote + emoji offset adjustment.
    const withEmote = normalize(
      `@emotes=25:11-15,20-24;${replyTags} :lanoreeazy!lanoreeazy@lanoreeazy.tmi.twitch.tv PRIVMSG #satont :@infybtw 😀 Kappa hi Kappa`,
    )
    expect(withEmote.text).toBe('😀 Kappa hi Kappa')
    expect(withEmote.reply?.parentMessageText).toBe('@lanoreeazy hello')
    expect(withEmote.emotes).toEqual([
      {
        id: '25',
        imageUrl: 'https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0',
        name: 'Kappa',
        positions: [
          { start: 3, end: 7 },
          { start: 12, end: 16 },
        ],
      },
    ])

    // Strips localized display-name ping and only strips one leading ping on double mention.
    const localized = normalize(
      '@id=r2;user-id=10;emotes=25:5-9;reply-parent-msg-id=p1;reply-parent-msg-body=orig;reply-parent-user-id=20;reply-parent-user-login=testuser;reply-parent-display-name=テスト :alice!alice@alice.tmi.twitch.tv PRIVMSG #satont :@テスト Kappa',
    )
    expect(localized.text).toBe('Kappa')
    expect(localized.emotes[0]).toMatchObject({ name: 'Kappa', positions: [{ start: 0, end: 4 }] })

    const doubled = normalize(
      `@${replyTags} :lanoreeazy!lanoreeazy@lanoreeazy.tmi.twitch.tv PRIVMSG #satont :@infybtw @infybtw hello`,
    )
    expect(doubled.text).toBe('@infybtw hello')

    // Leaves non-matching mentions, punctuated mentions, bare pings, and non-replies intact.
    const preserved: Array<[string, string]> = [
      [replyTags, '@other hello'],
      [replyTags, '@infybtw2 hello'],
      [replyTags, '@infybtw, hello'],
      [replyTags, '@infybtw'],
      [replyTags, '@infybtw   '],
      ['id=n1;user-id=10', '@infybtw hello'],
    ]
    for (const [tags, body] of preserved) {
      expect(
        normalize(
          `@${tags} :lanoreeazy!lanoreeazy@lanoreeazy.tmi.twitch.tv PRIVMSG #satont :${body}`,
        ).text,
      ).toBe(body)
    }

    // Highlighting still triggers via reply.parentAuthor when highlightReplies is on,
    // and respects highlightReplies: false once the injected @mention is stripped.
    const account: Account = {
      id: 'twitch:20',
      platform: 'twitch',
      platformUserId: '20',
      username: 'infybtw',
      displayName: 'InfyBtw',
      scopes: [],
      createdAt: 0,
      updatedAt: 0,
    }
    const replyToMe = normalize(
      `@${replyTags} :lanoreeazy!lanoreeazy@lanoreeazy.tmi.twitch.tv PRIVMSG #satont :@infybtw 1) test`,
    )
    expect(replyToMe.text).toBe('1) test')
    expect(
      (await compileMessageRules(DEFAULT_CHAT_RULES, [account])).classify(replyToMe).mention,
    ).toBe(true)
    expect(
      (
        await compileMessageRules({ ...DEFAULT_CHAT_RULES, highlightReplies: false }, [account])
      ).classify(replyToMe).mention,
    ).toBe(false)
  })

  test.each(['msg_automod_held', 'msg_rejected'])(
    'an AutoMod %s notice returns a held receipt without creating a row',
    async (msgId) => {
      const senders = writerFixture(async (writer) => {
        writer.irc.receiveLine('@id=unrelated :tmi.twitch.tv USERSTATE #other')
        writer.irc.receiveLine(':tmi.twitch.tv USERSTATE #another')
        writer.irc.receiveLine(
          `@msg-id=${msgId} :tmi.twitch.tv NOTICE #another :Your message is being checked.`,
        )
      })
      const { adapter, messages } = readerFixture('viewer', 'another', senders)
      try {
        expect(await adapter.sendMessage('another', 'held text')).toEqual({
          channelId: 'another',
          held: true,
        })
        expect(messages).toEqual([])
      } finally {
        await adapter.disconnect()
      }
    },
  )

  test('a mandatory moderation rejection is a send failure', async () => {
    const senders = writerFixture(async (writer) => {
      writer.irc.receiveLine(
        '@msg-id=msg_rejected_mandatory :tmi.twitch.tv NOTICE #another :Your message was blocked.',
      )
    })
    const { adapter, messages } = readerFixture('viewer', 'another', senders)
    try {
      await expect(adapter.sendMessage('another', 'blocked text')).rejects.toThrow(
        'Twitch did not send the message from @viewer: Twitch blocked the message.',
      )
      expect(messages).toEqual([])
    } finally {
      await adapter.disconnect()
    }
  })

  test('preparing opens the writer once and the first message reuses it', async () => {
    const calls: string[] = []
    const joined = Promise.withResolvers<void>()
    const closed = Promise.withResolvers<void>()
    const senders = createTwitchSenderPool({
      refreshToken: async () => 'fixture',
      acquire: async () => {},
      outcomeTimeoutMs: 1,
      createClient: () => ({
        connect() {
          calls.push('connect')
        },
        quit() {
          calls.push('quit')
          closed.resolve()
        },
        async join(channel) {
          calls.push(`join ${channel}`)
          joined.resolve()
        },
        part() {},
        async say(_channel, text) {
          calls.push(`say ${text}`)
        },
        onConnect: (handler) => queueMicrotask(handler),
        onDisconnect() {},
        onAuthenticationFailure() {},
        onUserState() {},
        onRejected() {},
      }),
    })
    const { adapter } = readerFixture('viewer', 'another', senders)
    adapter.prepareSend()
    adapter.prepareSend()
    await joined.promise
    adapter.prepareSend()
    await adapter.sendMessage('another', 'first')
    expect(calls).toEqual(['connect', 'join another', 'say first'])

    await adapter.disconnect()
    await closed.promise
    expect(calls.at(-1)).toBe('quit')
  })

  test('an anonymous reader does not open a writer', async () => {
    let created = 0
    const senders = createTwitchSenderPool({
      refreshToken: async () => 'fixture',
      acquire: async () => {},
      createClient: () => {
        created++
        throw new Error('anonymous readers must not connect a writer')
      },
    })
    const { adapter } = readerFixture('viewer', 'another', senders)
    Object.assign(adapter, { anonymous: true })
    adapter.prepareSend()
    await Bun.sleep(0)
    expect(created).toBe(0)
  })

  test('disconnecting the last reader cancels the wait for a send acknowledgment', async () => {
    const written = Promise.withResolvers<void>()
    const senders = writerFixture(async () => written.resolve())
    const { adapter, messages } = readerFixture('viewer', 'another', senders)
    const sending = adapter.sendMessage('another', 'sending')
    const disconnecting = written.promise.then(() => adapter.disconnect())
    await expect(sending).rejects.toThrow('disconnected before delivery')
    await disconnecting
    expect(messages).toEqual([])
  })

  test('invalidating a writer blocks queued sends and allows a new connection after sign-in', async () => {
    const acquired = Promise.withResolvers<void>()
    const resume = Promise.withResolvers<void>()
    const written: string[] = []
    let sends = 0
    const senders = writerFixture(
      async (writer, _channel, text) => {
        written.push(text)
        writer.irc.receiveLine('@id=acknowledged :tmi.twitch.tv USERSTATE #another')
      },
      async () => {
        if (++sends !== 1) return
        acquired.resolve()
        await resume.promise
      },
    )
    const account = { id: 'twitch:1', username: 'viewer' }
    senders.retain(account.id, 'another')
    try {
      const oldSend = senders
        .send(account, 'another', 'old session')
        .catch((error: unknown) => error)
      await acquired.promise
      senders.invalidate(account.id)
      await senders.send(account, 'another', 'new session')
      resume.resolve()
      expect(await oldSend).toMatchObject({ message: 'The Twitch chat was closed before sending.' })
      expect(written).toEqual(['new session'])
    } finally {
      resume.resolve()
      senders.dispose()
    }
  })
})

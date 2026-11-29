import { expect, test } from 'bun:test'

import type { Account, Platform } from '@twirchat/shared/types'

import { BackendConnection } from '../src/backend-connection'
import { ChatAggregator } from '../src/chat/aggregator'
import { createDesktopApi } from '../src/gpuix/backend/api'
import { createDesktopEvents } from '../src/gpuix/backend/events'
import { t } from '../src/i18n'
import { createAccountSessions } from '../src/services/account-sessions'
import {
  channelPlayerUrl,
  createChannelActions,
  DEFAULT_PLAYER_SETTINGS,
  playerArguments,
  validatePlayerSettings,
} from '../src/services/channel-actions'
import { WatchedChannelManager } from '../src/watched-channels/manager'
import { required } from './fixture-values'

const account = (platform: Platform): Account => ({
  id: platform,
  platform,
  username: 'fixture',
  platformUserId: '1',
  displayName: 'Fixture',
  scopes: ['user:read:emotes'],
  createdAt: 0,
  updatedAt: 0,
})
function fixture() {
  const accounts = [account('twitch'), account('kick'), account('youtube')]
  const own: Platform[] = [],
    watched: string[] = [],
    reloaded: unknown[] = [],
    urls: string[] = [],
    commands: string[][] = []
  let settings = structuredClone(DEFAULT_PLAYER_SETTINGS)
  const dependencies = {
    activeAccounts: () => accounts,
    reconnectOwn: async (platform: Platform) => {
      own.push(platform)
    },
    reconnectWatched: async (id: string) => {
      watched.push(id)
    },
    reloadEmotes: async (...args: unknown[]) => {
      reloaded.push(args)
    },
    readPlayerSettings: () => settings,
    writePlayerSettings: (next: typeof settings) => {
      settings = next
    },
    openBrowser: (url: string) => {
      urls.push(url)
    },
    spawnPlayer: async (argv: string[]) => {
      commands.push(argv)
    },
  }
  return {
    dependencies,
    actions: createChannelActions(dependencies),
    accounts,
    own,
    watched,
    reloaded,
    urls,
    commands,
  }
}

function desktopApi(channelActions?: ReturnType<typeof createChannelActions>) {
  return createDesktopApi({
    aggregator: new ChatAggregator(),
    backendConn: new BackendConnection('channel-actions-test'),
    currentStatuses: new Map(),
    events: createDesktopEvents(),
    watchedChannelManager: new WatchedChannelManager(),
    channelActions,
    openBrowser() {
      throw new Error('This fixture does not open a browser.')
    },
  })
}

test('desktop channel actions retain their flat methods and settings envelope', async () => {
  const f = fixture()
  const api = desktopApi(f.actions)
  await api.reconnectChat({ watchedChannelId: 'watched-id' })
  await api.reloadChatEmotes({ platform: 'kick', channelSlug: 'fixture' })
  await api.openChannelPlayer({ platform: 'kick', channelSlug: 'fixture', mode: 'browser' })
  const settings = await api.getPlayerSettings()
  settings.custom.executable = 'fixture-player'
  await api.savePlayerSettings({ settings })
  expect(await api.getPlayerSettings()).toEqual(settings)
  expect(f.watched).toEqual(['watched-id'])
  expect(f.reloaded).toEqual([['kick', 'fixture', 'channel']])
  expect(f.urls).toEqual(['https://kick.com/fixture'])
})

test('missing desktop channel actions reject with operation-specific messages', async () => {
  const api = desktopApi()
  await expect(api.reconnectChat({})).rejects.toThrow(t('runtime.api.reconnectUnavailable'))
  await expect(api.reloadChatEmotes({ platform: 'kick', channelSlug: 'fixture' })).rejects.toThrow(
    t('runtime.api.emoteReloadUnavailable'),
  )
  await expect(
    api.openChannelPlayer({ platform: 'kick', channelSlug: 'fixture', mode: 'browser' }),
  ).rejects.toThrow(t('runtime.api.channelPlayersUnavailable'))
  await expect(api.getPlayerSettings()).rejects.toThrow(t('runtime.api.playerSettingsUnavailable'))
  await expect(api.savePlayerSettings({ settings: DEFAULT_PLAYER_SETTINGS })).rejects.toThrow(
    t('runtime.api.playerSettingsUnavailable'),
  )
})

test('reconnect targets only exact watched channel or selected active own platforms', async () => {
  const f = fixture()
  await f.actions.reconnectChat({ watchedChannelId: 'watched-id' })
  expect(f.watched).toEqual(['watched-id'])
  expect(f.own).toHaveLength(0)
  await f.actions.reconnectChat({ platform: 'kick' })
  expect(f.own).toEqual(['kick'])
  await f.actions.reconnectChat({})
  expect(f.own).toEqual(['kick', 'twitch', 'kick', 'youtube'])
})
test('own reconnect is bounded by platform count, reports individual failures and keeps other results', async () => {
  const f = fixture()
  let active = 0,
    peak = 0
  f.dependencies.reconnectOwn = async (platform) => {
    active++
    peak = Math.max(peak, active)
    await Bun.sleep(1)
    active--
    if (platform === 'kick') throw new Error('offline')
  }
  await expect(f.actions.reconnectChat({})).rejects.toThrow('kick: Error: offline')
  expect(peak).toBe(3)
  f.accounts.length = 0
  await expect(f.actions.reconnectChat({})).rejects.toThrow('Connect an account')
})
test('emote reload validates subscriber identity and permission before contacting providers', async () => {
  const f = fixture()
  await f.actions.reloadChatEmotes({
    platform: 'twitch',
    channelSlug: 'fixture',
    kind: 'subscriber',
  })
  expect(f.reloaded).toEqual([['twitch', 'fixture', 'subscriber']])
  required(f.accounts[0]).scopes = []
  await expect(
    f.actions.reloadChatEmotes({ platform: 'twitch', channelSlug: 'fixture', kind: 'subscriber' }),
  ).rejects.toThrow('user:read:emotes')
  await expect(
    f.actions.reloadChatEmotes({ platform: 'kick', channelSlug: 'fixture', kind: 'subscriber' }),
  ).rejects.toThrow('Twitch')
  await expect(
    f.actions.reloadChatEmotes({ platform: 'twitch', channelSlug: '../bad' }),
  ).rejects.toThrow('valid channel')
})
test('players use official URLs and argv with spaces preserved, no shell interpolation', async () => {
  const f = fixture()
  await f.actions.openChannelPlayer({ platform: 'twitch', channelSlug: 'fixture', mode: 'browser' })
  expect(f.urls).toEqual(['https://www.twitch.tv/fixture'])
  await expect(
    f.actions.openChannelPlayer({ platform: 'twitch', channelSlug: 'fixture', mode: 'custom' }),
  ).rejects.toThrow('Configure')
  await f.actions.savePlayerSettings({
    ...DEFAULT_PLAYER_SETTINGS,
    custom: {
      executable: '/Applications/My Player',
      arguments: ['--title={channel} live stream', '{url}', '--literal=$(touch never)'],
    },
  })
  await f.actions.openChannelPlayer({ platform: 'twitch', channelSlug: 'fixture', mode: 'custom' })
  expect(f.commands[0]).toEqual([
    '/Applications/My Player',
    '--title=fixture live stream',
    'https://www.twitch.tv/fixture',
    '--literal=$(touch never)',
  ])
  await f.actions.openChannelPlayer({
    platform: 'youtube',
    channelSlug: '@fixture',
    mode: 'streamlink',
  })
  expect(f.commands[1]).toEqual(['streamlink', 'https://www.youtube.com/@fixture/live', 'best'])
  expect(channelPlayerUrl('kick', 'fixture')).toBe('https://kick.com/fixture')
  expect(channelPlayerUrl('vkplay', 'fixture')).toBe('https://live.vkvideo.ru/fixture')
  expect(channelPlayerUrl('youtube', 'UCabcdefghijklmnopqrstuv')).toBe(
    'https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv/live',
  )
  expect(() => channelPlayerUrl('twitch', 'https://evil.test')).toThrow()
  expect(() =>
    playerArguments(DEFAULT_PLAYER_SETTINGS.streamlink, 'twitch', 'fixture', 'javascript:alert(1)'),
  ).toThrow('HTTP')
})
test('invalid player templates fail before save and startup failures give configuration guidance', async () => {
  const f = fixture()
  await expect(
    f.actions.savePlayerSettings({
      ...DEFAULT_PLAYER_SETTINGS,
      custom: { executable: 'mpv', arguments: ['{unknown}'] },
    }),
  ).rejects.toThrow('Unknown player placeholder')
  expect(() =>
    validatePlayerSettings({
      ...DEFAULT_PLAYER_SETTINGS,
      custom: { executable: 'mpv\0', arguments: ['{url}'] },
    }),
  ).toThrow()
  f.dependencies.spawnPlayer = async () => {
    throw new Error('ENOENT')
  }
  await expect(
    f.actions.openChannelPlayer({ platform: 'kick', channelSlug: 'fixture', mode: 'streamlink' }),
  ).rejects.toThrow('Install it or check Player settings')
})
test('cancelled OAuth follow-up cannot select or reconnect after an awaited disconnect', async () => {
  const selected = account('twitch')
  const begun = Promise.withResolvers<void>()
  const release = Promise.withResolvers<void>()
  const cancellation = new AbortController()
  const calls: string[] = []
  const sessions = createAccountSessions({
    find: () => selected,
    active: () => selected,
    select: () => {
      calls.push('select')
      return selected
    },
    remove: () => {},
    disconnect: async () => {
      begun.resolve()
      await release.promise
    },
    refreshIdentity: () => {
      calls.push('refresh')
    },
    connectOwn: async () => {
      calls.push('connect')
    },
    reconnectWatched: async () => {
      calls.push('watched')
    },
    changed: () => calls.push('changed'),
  })
  const result = Promise.allSettled([
    sessions.select('twitch', selected.id, true, cancellation.signal),
  ])
  await begun.promise
  const reason = new Error('OAuth listener stopped')
  cancellation.abort(reason)
  release.resolve()
  expect(await result).toEqual([{ status: 'rejected', reason }])
  expect(calls).toEqual([])
})

test('an account transition retires only its own platform startup continuation', async () => {
  const twitch = account('twitch')
  const kick = account('kick')
  const startup = Promise.withResolvers<void>()
  const disconnecting = Promise.withResolvers<void>()
  const finishDisconnect = Promise.withResolvers<void>()
  const completed: string[] = []
  const sessions = createAccountSessions({
    find: () => twitch,
    active: (platform) => (platform === 'twitch' ? twitch : kick),
    select: () => twitch,
    remove: () => {},
    disconnect: async () => {
      disconnecting.resolve()
      await finishDisconnect.promise
    },
    refreshIdentity: () => {},
    connectOwn: async () => {},
    reconnectWatched: async () => {},
    changed: () => {},
  })
  const starting = sessions.connectAtStartup(twitch, {
    connect: () => startup.promise,
    onConnected: () => completed.push('twitch'),
  })
  const otherStartup = sessions.connectAtStartup(kick, {
    connect: () => startup.promise,
    onConnected: () => completed.push('kick'),
  })
  const switching = sessions.select('twitch', twitch.id, true)
  try {
    await disconnecting.promise
    startup.resolve()
    await Promise.all([starting, otherStartup])
    expect(completed).toEqual(['kick'])
  } finally {
    startup.resolve()
    finishDisconnect.resolve()
    await Promise.all([starting, switching])
  }
})

test('runtime disposal retires pending startup completions and prevents new startup work', async () => {
  const selected = account('twitch')
  const pending = Promise.withResolvers<void>()
  const calls: string[] = []
  const sessions = createAccountSessions({
    find: () => selected,
    active: () => selected,
    select: () => selected,
    remove: () => {},
    disconnect: async () => {},
    refreshIdentity: () => {},
    connectOwn: async () => {},
    reconnectWatched: async () => {},
    changed: () => {},
  })
  const starting = sessions.connectAtStartup(selected, {
    connect: () => pending.promise,
    onConnected: () => calls.push('complete'),
  })
  sessions.stopStartupConnections()
  pending.resolve()
  await starting
  await sessions.connectAtStartup(selected, {
    connect: async () => {
      calls.push('connect')
    },
    onConnected: () => calls.push('complete'),
  })
  expect(calls).toEqual([])
})

test('own disposal joins an in-flight disconnect and skips queued account changes', async () => {
  const selected = account('twitch')
  const entered = Promise.withResolvers<void>()
  const release = Promise.withResolvers<void>()
  const calls: string[] = []
  const sessions = createAccountSessions({
    find: () => selected,
    active: () => selected,
    select: () => {
      calls.push('select')
      return selected
    },
    remove: () => calls.push('remove'),
    disconnect: async (platform) => {
      calls.push(`disconnect:${platform}`)
      if (platform === 'twitch') {
        entered.resolve()
        await release.promise
      }
    },
    refreshIdentity: () => {
      calls.push('refresh')
    },
    connectOwn: async () => {
      calls.push('connect')
    },
    reconnectWatched: async () => {
      calls.push('watched')
    },
    changed: () => calls.push('changed'),
  })
  const switching = sessions.select('twitch', selected.id, true)
  const forgetting = sessions.forget(selected.id)
  try {
    await entered.promise
    const stopped = sessions.dispose(['twitch', 'kick'])
    expect(sessions.dispose(['twitch', 'kick'])).toBe(stopped)
    expect(await Promise.race([stopped.then(() => true), Bun.sleep(0).then(() => false)])).toBe(
      false,
    )
    release.resolve()
    await stopped
    await Promise.all([switching, forgetting, sessions.reconnectOwn('kick')])
    expect(calls).toEqual(['disconnect:twitch', 'disconnect:kick'])
  } finally {
    release.resolve()
    await Promise.allSettled([switching, forgetting, sessions.dispose(['twitch', 'kick'])])
  }
})

test('own disposal aborts connection follow-up without waiting for a pending connect', async () => {
  const selected = account('twitch')
  const entered = Promise.withResolvers<AbortSignal | undefined>()
  const release = Promise.withResolvers<void>()
  const calls: string[] = []
  const sessions = createAccountSessions({
    find: () => selected,
    active: () => selected,
    select: () => selected,
    remove: () => {},
    disconnect: async () => {
      calls.push('disconnect')
    },
    refreshIdentity: () => {},
    connectOwn: async (_platform, _account, signal) => {
      entered.resolve(signal)
      await release.promise
      if (!signal?.aborted) calls.push('connection-follow-up')
    },
    reconnectWatched: async () => {},
    changed: () => calls.push('changed'),
  })
  const switching = sessions.select('twitch', selected.id, true)
  try {
    const signal = await entered.promise
    await sessions.dispose(['twitch'])
    expect(signal?.aborted).toBe(true)
    release.resolve()
    await switching
    expect(calls).toEqual(['disconnect', 'disconnect'])
  } finally {
    release.resolve()
    await Promise.allSettled([switching, sessions.dispose(['twitch'])])
  }
})

test('own reconnect shares account switch serialization and does not reconnect watched adapters', async () => {
  let selected = account('twitch')
  const other = { ...selected, id: 'other', username: 'second' }

  const { promise: gate, resolve: release } = Promise.withResolvers<void>()
  const calls: string[] = []
  let disconnects = 0
  const sessions = createAccountSessions({
    find: (id) => (id === 'other' ? other : selected),
    active: () => selected,
    select: (_platform, id) => {
      selected = id === 'other' ? other : selected
      return selected
    },
    remove: () => {},
    disconnect: async () => {
      calls.push('disconnect')
      if (++disconnects === 1) await gate
    },
    refreshIdentity: () => {},
    connectOwn: async (_platform, current) => {
      calls.push(`connect:${current?.username}`)
    },
    reconnectWatched: async () => {
      calls.push('watched')
    },
    changed: () => {},
  })
  const reconnect = sessions.reconnectOwn('twitch')
  const switching = sessions.select('twitch', 'other')
  await Bun.sleep(1)
  expect(calls).toEqual(['disconnect'])
  release()
  await Promise.all([reconnect, switching])
  expect(calls).toEqual([
    'disconnect',
    'connect:fixture',
    'disconnect',
    'connect:second',
    'watched',
  ])
})

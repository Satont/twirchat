import { afterEach, describe, expect, test } from 'bun:test'

import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'

import {
  applyUnlockedTwitchEmotes,
  clearUnlockedTwitchEmotes,
  getUnlockedTwitchEmotes,
  recordUnlockedTwitchEmote,
} from '../src/services/twitch-unlocked-emotes'

afterEach(() => {
  clearUnlockedTwitchEmotes()
})

function twitchEmote(
  id: string,
  alias: string,
  extra: Partial<EmoteCatalogEntry> = {},
): EmoteCatalogEntry {
  return {
    id,
    alias,
    name: alias,
    imageUrl: `https://static-cdn.jtvnw.net/emoticons/v2/${id}/default/dark/3.0`,
    provider: 'twitch',
    source: 'channel',
    animated: false,
    zeroWidth: false,
    aspectRatio: 1,
    ...extra,
  }
}

describe('twitch unlocked channel-points emotes', () => {
  test('stores, scopes by user and channel, deduplicates, and expires after 24 hours', () => {
    const start = 1_700_000_000_000
    recordUnlockedTwitchEmote({
      userId: 'user-1',
      channelSlug: '#Creator',
      emote: { id: '101', token: 'chanWave' },
      now: start,
    })
    recordUnlockedTwitchEmote({
      userId: 'user-1',
      channelSlug: 'creator',
      emote: { id: '101', token: 'chanWave' },
      now: start + 1000,
    })
    recordUnlockedTwitchEmote({
      userId: 'user-2',
      channelSlug: 'creator',
      emote: { id: '202', token: 'otherWave' },
      now: start,
    })

    expect(getUnlockedTwitchEmotes('user-1', 'creator', start + 2000)).toEqual([
      { id: '101', token: 'chanWave' },
    ])
    expect(getUnlockedTwitchEmotes('user-1', 'otherchannel', start + 2000)).toEqual([])
    expect(getUnlockedTwitchEmotes('user-2', 'creator', start + 2000)).toEqual([
      { id: '202', token: 'otherWave' },
    ])

    const after24Hours = start + 24 * 60 * 60 * 1000 + 2000
    expect(getUnlockedTwitchEmotes('user-1', 'creator', after24Hours)).toEqual([])
  })

  test('unlocks locked subscriber emotes and adds modified emotes to the channel catalog', () => {
    const catalog: EmoteCatalogEntry[] = [
      twitchEmote('101', 'chanWave', {
        locked: true,
        tier: 1,
        twitchEmoteType: 'subscriptions',
      }),
      twitchEmote('102', 'chanLocked', {
        locked: true,
        tier: 1,
        twitchEmoteType: 'subscriptions',
      }),
      {
        id: '7tv-1',
        alias: 'chanWave',
        name: 'chanWave',
        imageUrl: 'https://cdn.7tv.app/emote/1/3x.webp',
        provider: 'seventv',
        source: 'seventv',
        animated: false,
        zeroWidth: false,
        aspectRatio: 1,
      },
    ]

    const result = applyUnlockedTwitchEmotes(catalog, [
      { id: '101', token: 'chanWave' },
      { id: '101_BW', token: 'chanWave_BW' },
    ])

    const modified = result.find((entry) => entry.id === '101_BW')
    const unlocked = result.find((entry) => entry.id === '101')
    const stillLocked = result.find((entry) => entry.id === '102')
    const sevenTv = result.find((entry) => entry.id === '7tv-1')

    expect(modified).toMatchObject({
      id: '101_BW',
      alias: 'chanWave_BW',
      provider: 'twitch',
      source: 'channel',
      twitchEmoteType: 'channel_points',
    })
    expect(modified?.locked).toBeUndefined()

    expect(unlocked).toMatchObject({
      id: '101',
      alias: 'chanWave',
      provider: 'twitch',
      source: 'channel',
      tier: 1,
      twitchEmoteType: 'channel_points',
    })
    expect(unlocked?.locked).toBeUndefined()

    expect(stillLocked?.locked).toBe(true)
    expect(sevenTv?.source).toBe('seventv')
  })
})

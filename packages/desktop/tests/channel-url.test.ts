import { describe, expect, test } from 'bun:test'

import {
  isSingleCharEdit,
  parseChannelUrl,
  resolveChannelInputChange,
} from '../src/services/channel-url'

describe('parseChannelUrl', () => {
  describe('Twitch', () => {
    test.each([
      ['https://www.twitch.tv/mellkam', 'mellkam'],
      ['https://twitch.tv/Mellkam/', 'mellkam'],
      ['http://twitch.tv/mellkam', 'mellkam'],
      ['https://m.twitch.tv/mellkam/about', 'mellkam'],
      ['https://go.twitch.tv/mellkam?referrer=raid#chat', 'mellkam'],
      ['twitch.tv/mellkam', 'mellkam'],
      ['www.twitch.tv/mellkam/videos', 'mellkam'],
      ['//www.twitch.tv/mellkam', 'mellkam'],
      ['  https://www.twitch.tv/mellkam  ', 'mellkam'],
      ['HTTPS://WWW.TWITCH.TV/Mellkam_123', 'mellkam_123'],
      ['https://www.twitch.tv/popout/mellkam/chat?popout=', 'mellkam'],
      ['https://www.twitch.tv/popout/moderator/mellkam/unban-requests', 'mellkam'],
      ['https://www.twitch.tv/moderator/mellkam', 'mellkam'],
      ['https://www.twitch.tv/embed/mellkam/chat?parent=localhost', 'mellkam'],
      ['https://www.twitch.tv/subs/mellkam', 'mellkam'],
      ['https://www.twitch.tv/u/mellkam', 'mellkam'],
      ['https://dashboard.twitch.tv/u/mellkam/stream-manager', 'mellkam'],
      ['https://player.twitch.tv/?channel=Mellkam&parent=localhost', 'mellkam'],
    ])('extracts Twitch channel from %s', (input, expected) => {
      expect(parseChannelUrl(input)).toEqual({ platform: 'twitch', channelSlug: expected })
    })

    test.each([
      'https://www.twitch.tv/',
      'https://www.twitch.tv/directory/category/just-chatting',
      'https://www.twitch.tv/videos/123456789',
      'https://www.twitch.tv/settings/profile',
      'https://www.twitch.tv/popout',
      'https://www.twitch.tv/popout/moderator',
      'https://www.twitch.tv/activate',
      'https://clips.twitch.tv/SomeClipSlug',
      'https://player.twitch.tv/?video=123456',
      'https://dashboard.twitch.tv/settings',
      'https://www.twitch.tv/bad-channel-name',
    ])('ignores non-channel Twitch URL %s', (input) => {
      expect(parseChannelUrl(input)).toBeNull()
    })
  })

  describe('Kick', () => {
    test.each([
      ['https://kick.com/mellkam', 'mellkam'],
      ['https://www.kick.com/Mellkam/', 'mellkam'],
      ['http://kick.com/mellkam-tv', 'mellkam-tv'],
      ['https://m.kick.com/mellkam/about', 'mellkam'],
      ['kick.com/mellkam', 'mellkam'],
      ['www.kick.com/mellkam/videos?page=1', 'mellkam'],
      ['https://kick.com/popout/mellkam/chat', 'mellkam'],
      ['https://player.kick.com/Mellkam', 'mellkam'],
    ])('extracts Kick channel from %s', (input, expected) => {
      expect(parseChannelUrl(input)).toEqual({ platform: 'kick', channelSlug: expected })
    })

    test.each([
      'https://kick.com/',
      'https://kick.com/categories/games',
      'https://kick.com/browse',
      'https://kick.com/dashboard/stream',
      'https://kick.com/popout',
      'https://kick.com/videos/12345',
    ])('ignores non-channel Kick URL %s', (input) => {
      expect(parseChannelUrl(input)).toBeNull()
    })
  })

  describe('YouTube', () => {
    test.each([
      ['https://www.youtube.com/@Mellkam', '@Mellkam'],
      ['https://youtube.com/@Mellkam/live', '@Mellkam'],
      ['https://m.youtube.com/@Mellkam/streams?si=123', '@Mellkam'],
      ['youtube.com/@Mellkam', '@Mellkam'],
      ['www.youtube.com/@Mellkam.Live/featured', '@Mellkam.Live'],
      ['https://www.youtube.com/@%D0%9F%D1%80%D0%B8%D0%B2%D0%B5%D1%82/live', '@Привет'],
      ['https://www.youtube.com/channel/UCX6OQ3DkcsbYNE6H8uQQuVA', 'UCX6OQ3DkcsbYNE6H8uQQuVA'],
      ['https://www.youtube.com/channel/UCX6OQ3DkcsbYNE6H8uQQuVA/live', 'UCX6OQ3DkcsbYNE6H8uQQuVA'],
      [
        'https://studio.youtube.com/channel/UCX6OQ3DkcsbYNE6H8uQQuVA/livestreaming',
        'UCX6OQ3DkcsbYNE6H8uQQuVA',
      ],
    ])('extracts YouTube channel from %s', (input, expected) => {
      expect(parseChannelUrl(input)).toEqual({ platform: 'youtube', channelSlug: expected })
    })

    test.each([
      'https://www.youtube.com/',
      'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
      'https://www.youtube.com/live/dQw4w9WgXcQ',
      'https://www.youtube.com/shorts/abc123',
      'https://www.youtube.com/channel/ucx6oq3dkcsbyne6h8uqquva',
      'https://www.youtube.com/channel/UCshort',
      'https://www.youtube.com/@',
      'https://youtu.be/dQw4w9WgXcQ',
    ])('ignores non-channel YouTube URL %s', (input) => {
      expect(parseChannelUrl(input)).toBeNull()
    })
  })

  describe('VK Play Live', () => {
    test.each([
      ['https://live.vkvideo.ru/mellkam', 'mellkam'],
      ['https://live.vkvideo.ru/Mellkam/chat', 'mellkam'],
      ['https://live.vkplay.ru/mellkam/', 'mellkam'],
      ['https://vkplay.live/Mellkam?foo=bar', 'mellkam'],
      ['https://www.vkplay.live/mellkam', 'mellkam'],
      ['live.vkvideo.ru/mellkam', 'mellkam'],
      ['vkplay.live/mellkam', 'mellkam'],
      ['live.vkplay.ru/mellkam', 'mellkam'],
      ['https://live.vkvideo.ru/app/embed/mellkam', 'mellkam'],
      ['https://vkplay.live/embed/mellkam', 'mellkam'],
    ])('extracts VK Play Live channel from %s', (input, expected) => {
      expect(parseChannelUrl(input)).toEqual({ platform: 'vkplay', channelSlug: expected })
    })

    test.each([
      'https://live.vkvideo.ru/',
      'https://live.vkvideo.ru/app/oauth2/authorize',
      'https://live.vkvideo.ru/categories',
      'https://vkplay.live/directory',
      'https://live.vkplay.ru/settings',
    ])('ignores non-channel VK Play Live URL %s', (input) => {
      expect(parseChannelUrl(input)).toBeNull()
    })
  })

  describe('plain names and invalid/untrusted URLs', () => {
    test.each([
      '',
      '   ',
      'mellkam',
      '@Mellkam',
      'UCX6OQ3DkcsbYNE6H8uQQuVA',
      'https://www.twitch.tv.evil.com/mellkam',
      'https://evil.com/https://www.twitch.tv/mellkam',
      'https://user:pass@twitch.tv/mellkam',
      'ftp://twitch.tv/mellkam',
      'javascript:twitch.tv/mellkam',
      'https://twitch.tv/mellkam%2F..%2Fadmin',
      'https://www.twitch.tv/mellkam extra',
      'https://example.com/mellkam',
    ])('returns null for %s', (input) => {
      expect(parseChannelUrl(input)).toBeNull()
    })
  })
})

describe('isSingleCharEdit', () => {
  test('detects single character insertion and deletion', () => {
    expect(isSingleCharEdit('https://twitch.tv/', 'https://twitch.tv/m')).toBe(true)
    expect(isSingleCharEdit('https://twitch.tv/me', 'https://twitch.tv/m')).toBe(true)
    expect(isSingleCharEdit('ab', 'axb')).toBe(true)
    expect(isSingleCharEdit('axb', 'ab')).toBe(true)
  })

  test('detects pastes and multi-character replacements as non-single-char edits', () => {
    expect(isSingleCharEdit('', 'https://www.twitch.tv/mellkam')).toBe(false)
    expect(isSingleCharEdit('https://kick.com/', 'https://kick.com/mellkam')).toBe(false)
    expect(isSingleCharEdit('old_value_here_12345678901234', 'https://www.twitch.tv/mellkam')).toBe(
      false,
    )
    expect(isSingleCharEdit('abc', 'abc')).toBe(false)
  })
})

describe('resolveChannelInputChange', () => {
  test('extracts platform and slug immediately on pasted URLs', () => {
    expect(resolveChannelInputChange('', 'https://www.twitch.tv/mellkam')).toEqual({
      platform: 'twitch',
      value: 'mellkam',
    })
    expect(resolveChannelInputChange('', 'https://kick.com/Mellkam')).toEqual({
      platform: 'kick',
      value: 'mellkam',
    })
    expect(resolveChannelInputChange('', 'https://www.youtube.com/@Mellkam/live')).toEqual({
      platform: 'youtube',
      value: '@Mellkam',
    })
    expect(resolveChannelInputChange('', 'https://live.vkvideo.ru/mellkam')).toEqual({
      platform: 'vkplay',
      value: 'mellkam',
    })
  })

  test('switches platform without rewriting text during single-character typing', () => {
    expect(resolveChannelInputChange('https://kick.com/', 'https://kick.com/m')).toEqual({
      platform: 'kick',
      value: 'https://kick.com/m',
    })
    expect(
      resolveChannelInputChange('https://twitch.tv/popout/m', 'https://twitch.tv/popout/me'),
    ).toEqual({
      platform: 'twitch',
      value: 'https://twitch.tv/popout/me',
    })
  })

  test('leaves plain channel names untouched', () => {
    expect(resolveChannelInputChange('', 'mellkam')).toEqual({ value: 'mellkam' })
    expect(resolveChannelInputChange('mellka', 'mellkam')).toEqual({ value: 'mellkam' })
  })
})

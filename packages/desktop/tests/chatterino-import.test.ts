import { afterEach, beforeEach, describe, expect, test } from 'bun:test'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { Platform, WatchedChannel } from '@twirchat/shared/types'

import { createChatterinoImportApi } from '../src/gpuix/backend/chatterino-import-api'
import { userPreferencesApi } from '../src/gpuix/backend/user-preferences'
import { validateHotkeyConfiguration } from '../src/gpuix/hotkey-bindings'
import { mergeImportedHotkeys } from '../src/gpuix/state/chatterino-import'
import {
  convertQtColorToCssHex,
  convertQtColorToOpaqueHex,
  convertQtColorToRgba,
  detectChatterinoClientKind,
  loadChatterinoFiles,
  mapChatterinoThemeName,
  parseChatterinoDurationSeconds,
  parseChatterinoJsonText,
  parseChatterinoModeration,
  parseChatterinoProfile,
  parseChatterinoThemeJson,
  resolveChatterinoPaths,
} from '../src/services/chatterino-import'
import { initDb } from '../src/store/db'
import { readSettingValue } from '../src/store/settings-kv'
import { SettingsStore } from '../src/store/settings-store'
import { WatchedChannelsLayoutStore } from '../src/store/watched-channels-layout-store'
import { WatchedChannelStore } from '../src/store/watched-channels-store'

let tempDir = ''

beforeEach(() => {
  tempDir = mkdtempSync(join(tmpdir(), 'twirchat-chatterino-import-'))
})

afterEach(() => {
  rmSync(tempDir, { recursive: true, force: true })
})

describe('Chatterino color and theme conversion', () => {
  test('converts Qt #AARRGGBB to CSS #RRGGBBAA and rgba', () => {
    expect(convertQtColorToCssHex('#80ff0000')).toBe('#ff000080')
    expect(convertQtColorToCssHex('#44247f24')).toBe('#247f2444')
    expect(convertQtColorToCssHex('#123456')).toBe('#123456')
    expect(convertQtColorToCssHex('#abc')).toBe('#aabbcc')
    expect(convertQtColorToCssHex('none', '#7f24247f')).toBe('#7f24247f')
    expect(convertQtColorToRgba('#80ff0000')).toBe('rgba(255, 0, 0, 0.5)')
    expect(convertQtColorToOpaqueHex('#80aabbcc')).toBe('#aabbcc')
  })

  test('maps known theme names and parses custom Chatterino theme JSON', () => {
    expect(mapChatterinoThemeName('Dark')).toEqual({ theme: 'dark', themeMode: 'dark' })
    expect(mapChatterinoThemeName('Black')).toEqual({ theme: 'midnight', themeMode: 'dark' })
    expect(mapChatterinoThemeName('White')).toEqual({ theme: 'paper', themeMode: 'light' })
    expect(mapChatterinoThemeName('Catppuccin-Mocha')).toEqual({
      theme: 'catppuccin',
      themeMode: 'dark',
    })
    expect(mapChatterinoThemeName('System')).toBeNull()

    const parsed = parseChatterinoThemeJson({
      metadata: { iconTheme: 'light' },
      colors: {
        accent: '#00aeef',
        splits: {
          background: '#191919',
          header: { background: '#2e2e2e' },
        },
        messages: {
          textColors: {
            regular: '#ffffff',
            system: '#8c7f7f',
          },
        },
      },
    })
    expect(parsed).toEqual({
      themeMode: 'dark',
      palette: {
        background: '#191919',
        surface: '#2e2e2e',
        text: '#ffffff',
        muted: '#8c7f7f',
        accent: '#00aeef',
        chatHeaderBackground: '#2e2e2e',
      },
    })
  })
})

describe('Chatterino moderation buttons and timeout presets', () => {
  test('parses duration strings with units and compound durations', () => {
    expect(parseChatterinoDurationSeconds('600')).toBe(600)
    expect(parseChatterinoDurationSeconds('10m')).toBe(600)
    expect(parseChatterinoDurationSeconds('2h')).toBe(7200)
    expect(parseChatterinoDurationSeconds('1d')).toBe(86_400)
    expect(parseChatterinoDurationSeconds('2w')).toBe(1_209_600)
    expect(parseChatterinoDurationSeconds('1h30m')).toBe(5400)
    expect(parseChatterinoDurationSeconds('99w')).toBeNull()
    expect(parseChatterinoDurationSeconds('0s')).toBeNull()
  })

  test('parses inline moderation actions, converts custom actions to commands, and parses timeout presets', () => {
    const output = parseChatterinoModeration({
      actions: [
        { pattern: '/ban {user.name} Spam bot', icon: '' },
        { pattern: '.timeout {user} 10m Please chill', icon: '' },
        { pattern: '/timeout {user.name} 1h', icon: '' },
        { pattern: '/delete {msg.id}', icon: '' },
        { pattern: '/warn {user.name} Follow rules', icon: '' },
        { pattern: '/unban {user.name}', icon: '' },
        { pattern: '/pin {msg.id}', icon: '' },
        { pattern: '!permit {user.name}', icon: '' },
      ],
      timeoutButtons: [
        ['s', 1],
        ['s', 30],
        ['m', 5],
        ['m', 10],
        ['h', 1],
        ['d', 1],
        ['w', 1],
        ['w', 2],
      ],
      timeoutButtonReasons: ['Spam', 'Harassment', 'spam', 'Spoilers'],
      banReason: 'Rule violation',
    })

    expect(output.data?.inlineButtons).toHaveLength(6)
    expect(output.data?.inlineButtons?.[0]).toMatchObject({
      action: 'ban',
      reason: 'Spam bot',
    })
    expect(output.data?.inlineButtons?.[1]).toMatchObject({
      action: 'timeout',
      durationSeconds: 600,
      label: '10m',
      reason: 'Please chill',
    })
    expect(output.data?.inlineButtons?.[2]).toMatchObject({
      action: 'timeout',
      durationSeconds: 3600,
      label: '1h',
    })
    expect(output.data?.inlineButtons?.[3]).toMatchObject({ action: 'delete_message' })
    expect(output.data?.inlineButtons?.[4]).toMatchObject({
      action: 'warn',
      reason: 'Follow rules',
    })
    expect(output.data?.inlineButtons?.[5]).toMatchObject({ action: 'unban' })

    expect(output.data?.customCommandButtons).toHaveLength(2)
    expect(output.data?.customCommandButtons[0]).toMatchObject({
      name: 'mod-pin',
      template: '/pin {msg.id}',
      showInMessageMenu: true,
    })
    expect(output.data?.customCommandButtons[1]).toMatchObject({
      name: 'mod-permit',
      template: '!permit {user.name}',
      showInMessageMenu: true,
    })

    expect(output.data?.userCardSettings?.timeouts).toEqual([
      { label: '1s', seconds: 1 },
      { label: '30s', seconds: 30 },
      { label: '5m', seconds: 300 },
      { label: '10m', seconds: 600 },
      { label: '1h', seconds: 3600 },
      { label: '1d', seconds: 86_400 },
      { label: '1w', seconds: 604_800 },
      { label: '2w', seconds: 1_209_600 },
    ])
    expect(output.data?.userCardSettings?.reasons).toEqual(['Spam', 'Harassment', 'Spoilers'])
    expect(output.data?.userCardSettings?.defaultReason).toBe('Rule violation')
  })
})

describe('Chatterino fork fingerprinting', () => {
  test('identifies all major Chatterino forks accurately', () => {
    expect(detectChatterinoClientKind({ appearance: { badges: { jiltv: true } } }).kind).toBe(
      'jilchat',
    )
    expect(detectChatterinoClientKind({ appearance: { badges: { sloperino: true } } }).kind).toBe(
      'sloperino',
    )
    expect(detectChatterinoClientKind({ leafyrino: { includeSupibotCommands: true } }).kind).toBe(
      'leafyrino',
    )
    expect(detectChatterinoClientKind({ moltorino: { includePotatCommands: true } }).kind).toBe(
      'moltorino',
    )
    expect(detectChatterinoClientKind({ behaviour: { rainbow: { enabled: true } } }).kind).toBe(
      'forserino',
    )
    expect(detectChatterinoClientKind({ appearance: { badges: { homies: true } } }).kind).toBe(
      'homies',
    )
    expect(
      detectChatterinoClientKind({ external: { streamlink: { optionsLatency: '--low' } } }).kind,
    ).toBe('featrino')
    expect(detectChatterinoClientKind({ misc: { displaySevenTVPaints: true } }).kind).toBe(
      'technorino',
    )
    expect(detectChatterinoClientKind({ misc: { dankerinoAlwaysAskUpload: true } }).kind).toBe(
      'dankerino',
    )
    expect(detectChatterinoClientKind({ emotes: { seventv: { personal: true } } }).kind).toBe(
      'chatterino7',
    )
    expect(
      detectChatterinoClientKind({ appearance: { messages: { showTimestamps: true } } }).kind,
    ).toBe('chatterino')
  })
})

describe('Full Chatterino / Leafyrino / Moltorino profile parsing', () => {
  test('parses a complete Leafyrino/Moltorino profile with all categories', () => {
    const profile = parseChatterinoProfile({
      sourcePath: '/home/user/.local/share/chatterino',
      settingsDir: '/home/user/.local/share/chatterino/Settings',
      files: { settings: true, commands: true, windowLayout: true },
      settingsJson: {
        leafyrino: { includeSupibotCommands: true },
        moltorino: {
          includePotatCommands: false,
          client: {
            translationProvider: 'deepl',
            messageTranslationTargetLanguage: 'ru',
            outgoingTranslationMode: 'preview',
            translationLibreEndpoint: 'https://libre.example.com',
            translationAzureRegion: 'westeurope',
          },
          translation: {
            autoTranslateChannels: ['#forsen', 'xqc'],
            outgoingChannelSettings: ['forsen\tsend\ten'],
          },
        },
        appearance: {
          theme: { name: 'Black' },
          currentFontFamily: 'JetBrains Mono',
          currentFontSize: 12,
          thumbnailSize: 2,
          messages: {
            showTimestamps: true,
            timestampFormat: 'h:mm:ss a',
            usernameDisplayMode: 2,
            separateMessages: true,
          },
          badges: {
            seventv: true,
            bttv: false,
            ffz: true,
            ffzap: true,
            dankchat: false,
            chatsen: true,
            homies: { custom: true, supporter: false },
          },
        },
        behaviour: {
          showJoins: true,
          showParts: false,
          pauseOnHoverDuration: -1,
          pauseChatModifier: 0x04000000 | 0x02000000, // Ctrl+Shift
          autocompletion: { emoteCompletionWithColon: true },
        },
        links: { doubleClickToOpen: true },
        emotes: {
          seventv: { channel: true, global: true, personal: true, sendActivity: true },
          bttv: { channel: false, global: false },
          ffz: { channel: true, global: true },
          enableZeroWidthEmotes: true,
          enableModifiers: true,
        },
        misc: {
          displaySevenTVPaints: true,
          askOnImageUpload: false,
          twitch: { loadMessageHistoryOnConnect: true },
        },
        highlighting: {
          alwaysPlaySound: true,
          selfHighlight: { nameIsHighlightKeyword: true },
          selfHighlightColor: '#66a78bfa',
          selfMessageHighlight: { enabled: true },
          thread: { nameIsHighlightKeyword: false },
          redeemedHighlight: { highlighted: true },
          highlights: [
            {
              pattern: 'giveaway',
              showInMentions: true,
              alert: true,
              sound: true,
              regex: false,
              case: true,
              color: '#8000ff00',
            },
          ],
          users: [
            {
              pattern: 'satont',
              showInMentions: true,
              alert: false,
              sound: false,
              regex: false,
              case: false,
              color: '#ff112233',
            },
          ],
          badges: [
            {
              name: 'moderator',
              displayName: 'Mods',
              showInMentions: false,
              alert: true,
              sound: false,
              color: '#aa334455',
            },
          ],
          blacklist: [{ pattern: 'nightbot', regex: false }],
        },
        ignore: {
          phrases: [
            {
              pattern: 'badword',
              regex: false,
              isBlock: true,
              replaceWith: '',
              caseSensitive: false,
            },
            {
              pattern: 'spoiler',
              regex: false,
              isBlock: false,
              replaceWith: '[redacted]',
              caseSensitive: true,
            },
          ],
        },
        filtering: {
          excludeUserMessages: true,
          filters: [{ id: 'flt-uuid-1', name: 'Subs only', filter: 'author.subbed' }],
        },
        nicknames: [{ name: 'foo', replace: 'bar', isRegex: false, isCaseSensitive: false }],
        notifications: {
          enablePlaySound: true,
          enableToast: true,
          customPlaySound: true,
          highlightSoundPath: 'file:///home/user/ping.wav',
        },
        pings: { muted: ['#lirik', 'LIRIK', 'sodapoppin'] },
        similarity: {
          similarityEnabled: true,
          hideSimilar: true,
          similarityPercentage: 0.85,
          hideSimilarMaxMessagesToCheck: 5,
          hideSimilarMaxDelay: 12,
          hideSimilarBySameUser: false,
          hideSimilarMyself: true,
          colorSimilarDisabled: false,
          shownSimilarTriggerHighlights: true,
        },
        streamerMode: {
          enabled: 2,
          hideUsercardAvatars: true,
          hideLinkThumbnails: false,
          supressLiveNotifications: true,
        },
        logging: {
          enabled: true,
          path: '/var/tmp/chatterino-logs',
          onlyLogListedChannels: true,
          channels: [{ channelName: 'forsen' }, { channelName: '#xqc' }],
        },
        external: {
          imageUploader: {
            enabled: true,
            url: 'https://upload.example.com/files',
            formField: 'image',
            headers: 'Authorization: Bearer secret',
            link: '{url}',
            deletionLink: '{delete}',
          },
          streamlink: {
            useCustomPath: true,
            customPath: '/usr/bin/streamlink',
            quality: 'Source',
            options: '--twitch-low-latency --player mpv',
          },
        },
        hotkeys: {
          addedDefaults: ['openSettings'],
          'open settings': {
            category: 'Window',
            action: 'openSettings',
            keySequence: 'Ctrl+P',
            arguments: [],
          },
          'next tab': {
            category: 'Window',
            action: 'openTab',
            keySequence: 'Ctrl+Tab',
            arguments: ['next'],
          },
          'prev tab': {
            category: 'Window',
            action: 'openTab',
            keySequence: 'Ctrl+Backtab',
            arguments: ['previous'],
          },
        },
      },
      commandsJson: {
        commands: [
          { name: '/vanish', func: '/timeout {my.name} 1', showInMsgContextMenu: false },
          { name: '/pinguser', func: '@{user.name} {1+}', showInMsgContextMenu: true },
          { name: '/search', func: 'reserved local', showInMsgContextMenu: false },
        ],
      },
      windowLayoutJson: {
        windows: [
          {
            type: 'main',
            tabs: [
              {
                title: 'Main Split',
                tabColor: '#ff12ab34',
                selected: true,
                splits2: {
                  type: 'horizontal',
                  flexh: 1,
                  flexv: 1,
                  items: [
                    {
                      type: 'split',
                      flexh: 2,
                      flexv: 1,
                      filters: ['flt-uuid-1'],
                      data: { type: 'twitch', name: 'forsen' },
                    },
                    {
                      type: 'split',
                      flexh: 1,
                      flexv: 1,
                      data: {
                        type: 'multi',
                        children: [
                          { platform: 'twitch', channel: 'xqc' },
                          { platform: 'kick', channel: 'xqc' },
                        ],
                      },
                    },
                    {
                      type: 'split',
                      flexh: 1,
                      flexv: 1,
                      data: { type: 'mentions' },
                    },
                  ],
                },
              },
            ],
          },
        ],
      },
    })

    expect(profile.clientKind).toBe('leafyrino')
    expect(profile.appearance).toMatchObject({
      theme: 'midnight',
      themeMode: 'dark',
      chatFontFamily: 'JetBrains Mono',
      fontSize: 16,
      showTimestamp: true,
      timestampFormat: 'hh:MM:SS A',
      usernameDisplayMode: 'localized',
      showMessageBorders: true,
      showTwitchJoinPart: true,
      showChatImagePreviews: true,
      potatIntegrationEnabled: false,
      supibotIntegrationEnabled: true,
    })

    expect(profile.rules?.highlights).toHaveLength(3)
    expect(profile.rules?.highlights[0]).toMatchObject({
      target: 'message',
      pattern: 'giveaway',
      caseSensitive: true,
      color: '#00ff0080',
      sound: true,
    })
    expect(profile.rules?.highlights[1]).toMatchObject({
      target: 'user',
      pattern: 'satont',
      color: '#112233ff',
    })
    expect(profile.rules?.highlights[2]).toMatchObject({
      target: 'badge',
      pattern: 'moderator',
      name: 'Mods',
      color: '#334455aa',
    })
    expect(profile.rules?.ignores).toHaveLength(3)
    expect(profile.rules?.ignores[0]).toMatchObject({
      target: 'user',
      pattern: 'nightbot',
      action: 'suppress-highlights',
    })
    expect(profile.rules?.ignores[1]).toMatchObject({
      target: 'message',
      pattern: 'badword',
      action: 'hide',
    })
    expect(profile.rules?.ignores[2]).toMatchObject({
      target: 'message',
      pattern: 'spoiler',
      action: 'replace',
      replacement: '[redacted]',
    })
    expect(profile.rules?.filters).toEqual([
      {
        id: 'chatterino-flt-flt-uuid-1',
        sourceId: 'flt-uuid-1',
        name: 'Subs only',
        expression: 'author.subbed',
      },
    ])
    expect(profile.rules?.filterOwnMessages).toBe(false)
    expect(profile.rules?.selfPing).toEqual({ enabled: true, color: 'rgba(167, 139, 250, 0.4)' })

    expect(profile.commands).toHaveLength(2)
    expect(profile.commands?.[0]).toMatchObject({ name: 'vanish', showInMessageMenu: false })
    expect(profile.commands?.[1]).toMatchObject({ name: 'pinguser', showInMessageMenu: true })

    expect(profile.emotes).toMatchObject({
      enabled: { seventv: true, bttv: false, ffz: true },
      zeroWidth: true,
      modifiers: true,
      personal: true,
      sendPresence: true,
      emojiCompletion: true,
      paints: true,
      badges: true,
      communityBadges: { ffzap: true, dankchat: false, chatsen: true, homies: true },
    })

    expect(profile.notifications).toEqual({
      soundEnabled: true,
      desktopEnabled: true,
      soundPath: '/home/user/ping.wav',
      backgroundOnly: false,
      mutedChannels: ['lirik', 'sodapoppin'],
    })

    expect(profile.similarity).toEqual({
      enabled: true,
      hideSimilar: true,
      threshold: 0.85,
      maxMessages: 5,
      delaySeconds: 12,
      sameUserOnly: false,
      excludeOwn: false,
      graySimilar: false,
      shownSimilarTriggerHighlights: true,
    })

    expect(profile.pause).toEqual({
      hoverSeconds: -1,
      modifier: 'ctrl+shift',
      doubleClickLinks: true,
    })

    expect(profile.streamerMode?.mode).toBe('auto')
    expect(profile.streamerMode?.settings?.suppressLiveNotifications).toBe(true)
    expect(profile.streamerMode?.settings?.hideLinkThumbnails).toBe(false)

    expect(profile.logging).toEqual({
      enabled: true,
      directory: '/var/tmp/chatterino-logs',
      onlyLogListedChannels: true,
      twitchHistoryEnabled: true,
      channels: [
        { platform: 'twitch', channelId: 'forsen' },
        { platform: 'twitch', channelId: 'xqc' },
      ],
    })

    expect(profile.imageUploader).toEqual({
      enabled: true,
      confirm: false,
      requestUrl: 'https://upload.example.com/files',
      formField: 'image',
      headers: 'Authorization: Bearer secret',
      imageLink: '{url}',
      deletionLink: '{delete}',
    })

    expect(profile.streamlink).toEqual({
      executable: '/usr/bin/streamlink',
      arguments: ['--twitch-low-latency', '--player', 'mpv', '{url}', 'best'],
    })

    expect(profile.translation).toEqual({
      provider: 'deepl',
      targetLanguage: 'ru',
      outgoingMode: 'preview',
      libreEndpoint: 'https://libre.example.com',
      azureRegion: 'westeurope',
      channels: [
        {
          platform: 'twitch',
          channelId: 'forsen',
          incoming: true,
          outgoingMode: 'send',
          targetLanguage: 'en',
        },
        { platform: 'twitch', channelId: 'xqc', incoming: true },
      ],
    })

    expect(profile.hotkeys?.bindings).toHaveLength(3)
    expect(profile.hotkeys?.bindings[2]?.keys).toEqual(['ctrl+shift+tab'])
    expect(profile.hotkeys?.legacyHotkeys).toEqual({
      nextTab: 'ctrl+tab',
      prevTab: 'ctrl+shift+tab',
    })

    expect(profile.channels?.channels).toHaveLength(3)
    expect(profile.channels?.tabs).toHaveLength(1)
    expect(profile.channels?.tabs[0]).toMatchObject({
      title: 'Main Split',
      color: '#12ab34',
      selected: true,
    })
  })

  test('parses modern Chatterino2 highlights2 v1 format', () => {
    const profile = parseChatterinoProfile({
      sourcePath: '/tmp/c2',
      settingsDir: '/tmp/c2/Settings',
      files: { settings: true, commands: false, windowLayout: false },
      settingsJson: {
        highlighting: {
          highlights2: [
            {
              id: 'yourusername',
              enabled: true,
              backgroundColor: '#55ff00ff',
            },
            {
              id: 'yourmessages',
              enabled: true,
            },
            {
              id: 'subscribedthread',
              enabled: false,
            },
            {
              id: 'channelpoints',
              enabled: true,
            },
            {
              id: 'msg-1',
              type: 'message',
              name: 'Alert word',
              enabled: true,
              pattern: 'urgent',
              regex: true,
              caseSensitive: true,
              showInMentions: true,
              alert: true,
              sound: 'default',
              backgroundColor: '#7700aaee',
            },
            {
              id: 'usr-1',
              type: 'user',
              username: 'pajlada',
              enabled: true,
              backgroundColor: '#88112233',
            },
            {
              id: 'bdg-1',
              type: 'badge',
              badgeName: 'vip',
              enabled: true,
            },
            {
              id: 'flt-1',
              type: 'filter',
              filterText: 'bits.amount >= 100',
              enabled: true,
            },
          ],
        },
      },
    })

    expect(profile.rules?.selfPing).toEqual({ enabled: true, color: 'rgba(255, 0, 255, 0.33)' })
    expect(profile.rules?.highlightOwnMessages).toBe(true)
    expect(profile.rules?.highlightReplies).toBe(false)
    expect(profile.rules?.providerHighlights).toBe(true)
    expect(profile.rules?.highlights).toHaveLength(4)
    expect(profile.rules?.highlights[0]).toMatchObject({
      target: 'message',
      name: 'Alert word',
      pattern: 'urgent',
      regex: true,
      caseSensitive: true,
      sound: true,
      color: '#00aaee77',
    })
    expect(profile.rules?.highlights[3]).toMatchObject({
      target: 'filter',
      pattern: 'bits.amount >= 100',
    })
  })
})

describe('Filesystem discovery and path resolution', () => {
  test('resolves root dir, Settings dir, direct settings.json, and loads custom theme JSON', async () => {
    const root = join(tempDir, 'portable-leafyrino')
    const settingsDir = join(root, 'Settings')
    const themesDir = join(root, 'Themes')
    mkdirSync(settingsDir, { recursive: true })
    mkdirSync(themesDir, { recursive: true })

    writeFileSync(
      join(settingsDir, 'settings.json'),
      `\uFEFF${JSON.stringify({ appearance: { theme: { name: 'MyCustomTheme.json' } } })}`,
    )
    writeFileSync(
      join(themesDir, 'MyCustomTheme.json'),
      JSON.stringify({
        metadata: { iconTheme: 'light' },
        colors: {
          accent: '#ff6600',
          splits: { background: '#e6111111', header: { background: '#db222222' } },
          messages: { textColors: { regular: '#eeeeee', system: '#888888', link: '#c6b695' } },
        },
      }),
    )

    const fromRoot = await resolveChatterinoPaths(root)
    const fromSettings = await resolveChatterinoPaths(settingsDir)
    const fromFile = await resolveChatterinoPaths(join(settingsDir, 'settings.json'))

    expect(fromRoot?.settingsDir).toBe(settingsDir)
    expect(fromSettings?.settingsDir).toBe(settingsDir)
    expect(fromFile?.settingsDir).toBe(settingsDir)

    expect(fromRoot).not.toBeNull()
    if (!fromRoot) return
    const loaded = await loadChatterinoFiles(fromRoot)
    const parsed = parseChatterinoProfile({
      sourcePath: loaded.paths.sourcePath,
      settingsDir: loaded.paths.settingsDir,
      files: loaded.paths.files,
      settingsJson: loaded.settingsJson,
      customThemeJson: loaded.customThemeJson,
    })

    expect(parsed.appearance?.theme).toBe('custom')
    expect(parsed.appearance?.customPalette).toEqual({
      background: '#111111e6',
      surface: '#222222',
      text: '#eeeeee',
      muted: '#888888',
      accent: '#ff6600',
      link: '#c6b695',
      chatHeaderBackground: '#222222db',
    })
  })
})

test('imports conflicting Leafyrino popup shortcuts disabled while keeping other bindings', () => {
  const warnings: string[] = []
  const data = parseChatterinoProfile({
    sourcePath: 'Clipboard JSON',
    settingsDir: '',
    files: { settings: true, commands: false, windowLayout: false },
    settingsJson: {
      hotkeys: {
        'close popup window': { category: 'popupWindow', action: 'delete', keySequence: 'Esc' },
        'popup reject': { category: 'popupWindow', action: 'reject', keySequence: 'Esc' },
        'popup accept': { category: 'popupWindow', action: 'accept', keySequence: 'Return' },
      },
    },
  }).hotkeys
  expect(data).toBeDefined()
  if (!data) throw new Error('Hotkeys were not parsed')
  const result = mergeImportedHotkeys(
    { bindings: [], legacyNavigation: false },
    data,
    'replace',
    warnings,
  )
  expect(validateHotkeyConfiguration(result).bindings).toMatchObject([
    { name: 'close popup window', enabled: true },
    { name: 'popup reject', enabled: false },
    { name: 'popup accept', enabled: true },
  ])
  expect(warnings).toHaveLength(1)
  expect(warnings[0]).toContain('popup reject')

  const [existing] = result.bindings
  if (!existing) throw new Error('First binding was not imported')
  const mergedWarnings: string[] = []
  const merged = mergeImportedHotkeys(
    { bindings: [existing], legacyNavigation: false },
    data,
    'merge',
    mergedWarnings,
  )
  expect(merged).toEqual(result)
  expect(mergedWarnings).toEqual(warnings)
})

describe('Backend Chatterino import API end-to-end', () => {
  test('previews and applies a Leafyrino profile into SQLite in merge and replace modes', async () => {
    const db = initDb(join(tempDir, 'twirchat.sqlite'))
    try {
      const root = join(tempDir, 'leafyrino-profile')
      const settingsDir = join(root, 'Settings')
      mkdirSync(settingsDir, { recursive: true })
      writeFileSync(
        join(settingsDir, 'settings.json'),
        JSON.stringify({
          leafyrino: { includeSupibotCommands: true },
          appearance: {
            theme: { name: 'Black' },
            messages: {
              showTimestamps: true,
              timestampFormat: 'HH:mm:ss',
              separateMessages: false,
            },
          },
          moderation: {
            actions: [
              { pattern: '/timeout {user.name} 15m Cooldown', icon: '' },
              { pattern: '/ban {user.name} Bot', icon: '' },
              { pattern: '/pin {msg.id}', icon: '' },
            ],
          },
          timeouts: {
            timeoutButtons: [
              ['s', 5],
              ['m', 2],
              ['m', 10],
              ['h', 1],
              ['h', 6],
              ['d', 1],
              ['d', 3],
              ['w', 1],
            ],
            timeoutButtonReasons: ['Links', 'Spam'],
            banReason: 'Bot account',
          },
          emotes: {
            seventv: { channel: true, global: true, personal: true },
            bttv: { channel: false, global: false },
          },
          similarity: {
            similarityEnabled: true,
            similarityPercentage: 0.88,
            hideSimilarMyself: true,
          },
          behaviour: {
            pauseOnHoverDuration: 5,
            pauseChatModifier: 0x08000000, // Alt
          },
        }),
      )
      writeFileSync(
        join(settingsDir, 'window-layout.json'),
        JSON.stringify({
          windows: [
            {
              type: 'main',
              tabs: [
                {
                  title: 'Streams',
                  tabColor: '#ff336699',
                  selected: true,
                  splits2: {
                    type: 'horizontal',
                    flexh: 1,
                    flexv: 1,
                    items: [
                      {
                        type: 'split',
                        flexh: 1,
                        flexv: 1,
                        data: { type: 'twitch', name: 'forsen' },
                      },
                      { type: 'split', flexh: 1, flexv: 1, data: { type: 'kick', name: 'xqc' } },
                    ],
                  },
                },
              ],
            },
          ],
        }),
      )

      const addedChannels: WatchedChannel[] = []
      const api = createChatterinoImportApi({
        watchedChannelManager: {
          getAll: () => addedChannels,
          addChannel: async (platform: Platform, slug: string) => {
            const channel = WatchedChannelStore.upsert(platform, slug, slug)
            addedChannels.push(channel)
            return channel
          },
        },
      })

      const preview = await api.previewChatterinoImport({ source: { kind: 'path', path: root } })
      expect(preview.clientKind).toBe('leafyrino')
      expect(preview.sourceKind).toBe('directory')
      expect(preview.categories.find((cat) => cat.id === 'moderation')?.available).toBe(true)
      expect(preview.categories.find((cat) => cat.id === 'channels')?.itemCount).toBe(2)

      // Merge mode keeps default moderation buttons and appends the new 15m timeout & Bot ban.
      const mergedResult = await api.applyChatterinoImport({
        source: { kind: 'path', path: root },
        categories: ['appearance', 'moderation', 'emotes', 'similarity', 'pause', 'channels'],
        mode: 'merge',
      })
      expect(mergedResult.importedCategories).toEqual([
        'appearance',
        'moderation',
        'emotes',
        'similarity',
        'pause',
        'channels',
      ])
      expect(mergedResult.presentation.commands).toHaveLength(1)
      expect(mergedResult.presentation.tabs).toHaveLength(1)

      const mergedSettings = SettingsStore.get()
      expect(mergedSettings.theme).toBe('midnight')
      expect(mergedSettings.showMessageBorders).toBe(false)
      expect(mergedSettings.supibotIntegrationEnabled).toBe(true)
      expect(
        mergedSettings.moderationButtons?.some(
          (b) => b.action === 'timeout' && b.durationSeconds === 900,
        ),
      ).toBe(true)
      expect((mergedSettings.moderationButtons?.length ?? 0) > 2).toBe(true)

      const modPrefs = await userPreferencesApi.getModerationSettings()
      expect(modPrefs.timeouts[0]).toEqual({ label: '5s', seconds: 5 })
      expect(modPrefs.defaultReason).toBe('Bot account')
      expect(modPrefs.reasons).toContain('Links')

      const emotesRaw = readSettingValue('gpuix_ui_emote_preferences_v1')
      expect(emotesRaw).not.toBeNull()
      expect(JSON.parse(emotesRaw ?? '{}').enabled.bttv).toBe(false)

      const pauseRaw = readSettingValue('gpuix_ui_ui.chatPause')
      expect(JSON.parse(pauseRaw ?? '{}')).toMatchObject({ hoverSeconds: 5, modifier: 'alt' })

      const tabId = mergedResult.presentation.tabs?.[0]?.tabId
      expect(tabId).toBeDefined()
      if (tabId) {
        const layout = WatchedChannelsLayoutStore.get(tabId)
        expect(layout.root.type).toBe('split')
      }

      // Replace mode replaces inline moderation buttons with just the 2 imported ones.
      await api.applyChatterinoImport({
        source: { kind: 'path', path: root },
        categories: ['moderation'],
        mode: 'replace',
      })
      const replacedSettings = SettingsStore.get()
      expect(replacedSettings.moderationButtons).toHaveLength(2)
    } finally {
      db.close()
    }
  })

  test('unpacks and imports modern leafyrino-settings, moltorino-settings, legacy export bundles, and standalone JSON files', async () => {
    // 1. Modern leafyrino-settings bundle with flat slash paths, wrapped files, embedded theme & prototype guard
    const modernLeafyrinoBundle = {
      format: 'leafyrino-settings',
      version: 1,
      createdAt: '2026-01-01T00:00:00Z',
      categories: ['appearance', 'moderation', 'commands', 'layout'],
      settings: {
        appearance: {
          '/appearance/theme/name': 'CustomSolar',
          '/appearance/messages/showTimestamps': true,
          '/appearance/messages/timestampFormat': 'HH:mm:ss',
          '/__proto__/polluted': true,
        },
        moderation: {
          '/moderation/actions': [{ pattern: '/timeout {user.name} 5m Slow down', icon: '' }],
        },
      },
      files: {
        commands: {
          category: 'commands',
          target: 'commands.json',
          data: {
            commands: [{ name: '/hug', func: 'hugs {1}', showInMsgContextMenu: true }],
          },
        },
        windowLayout: {
          category: 'layout',
          target: 'window-layout.json',
          data: {
            windows: [
              {
                type: 'main',
                tabs: [
                  {
                    title: 'Exported Tab',
                    selected: true,
                    splits2: {
                      type: 'split',
                      flexh: 1,
                      flexv: 1,
                      data: { type: 'twitch', name: 'forsen' },
                    },
                  },
                ],
              },
            ],
          },
        },
      },
      themes: {
        'CustomSolar.json': {
          metadata: { iconTheme: 'light' },
          colors: {
            accent: '#d97706',
            splits: { background: '#121318', header: { background: '#1e2028' } },
            messages: { textColors: { regular: '#f4f4f5', system: '#9ca3af' } },
          },
        },
      },
    }

    const unpackedLeafyrino = parseChatterinoJsonText(JSON.stringify(modernLeafyrinoBundle))
    expect(unpackedLeafyrino.bundleFormat).toBe('leafyrino-settings')
    expect(unpackedLeafyrino.hintClientKind).toBe('leafyrino')
    expect(unpackedLeafyrino.files).toEqual({ settings: true, commands: true, windowLayout: true })
    expect(unpackedLeafyrino.customThemeJson).toBeDefined()
    expect('polluted' in Object.prototype).toBe(false)

    // 2. Modern moltorino-settings bundle
    const moltorinoBundle = {
      format: 'moltorino-settings',
      version: 1,
      settings: {
        translation: {
          '/moltorino/client/translationProvider': 'google_free',
          '/moltorino/client/messageTranslationTargetLanguage': 'en',
        },
      },
    }
    const unpackedMoltorino = parseChatterinoJsonText(JSON.stringify(moltorinoBundle))
    expect(unpackedMoltorino.bundleFormat).toBe('moltorino-settings')
    expect(unpackedMoltorino.hintClientKind).toBe('moltorino')
    const parsedMoltorino = parseChatterinoProfile({
      sourcePath: 'Clipboard JSON',
      settingsDir: '',
      sourceKind: 'bundle',
      bundleFormat: unpackedMoltorino.bundleFormat,
      hintClientKind: unpackedMoltorino.hintClientKind,
      files: unpackedMoltorino.files,
      settingsJson: unpackedMoltorino.settingsJson,
    })
    expect(parsedMoltorino.clientKind).toBe('moltorino')
    expect(parsedMoltorino.translation?.provider).toBe('google-free')

    // 3. Legacy leafyrino-settings-export bundle
    const legacyBundle = {
      format: 'leafyrino-settings-export',
      files: {
        'settings.json': {
          appearance: { theme: { name: 'Black' } },
        },
        'commands.json': {
          commands: [{ name: '/gg', func: 'Good game!', showInMsgContextMenu: false }],
        },
      },
    }
    const unpackedLegacy = parseChatterinoJsonText(JSON.stringify(legacyBundle))
    expect(unpackedLegacy.bundleFormat).toBe('leafyrino-settings-export')
    expect(unpackedLegacy.files).toEqual({ settings: true, commands: true, windowLayout: false })

    // 4. Standalone commands.json, window-layout.json, and custom theme JSON
    expect(
      parseChatterinoJsonText(JSON.stringify({ commands: [{ name: '/hi', func: 'hello' }] })).files,
    ).toEqual({ settings: false, commands: true, windowLayout: false })
    expect(parseChatterinoJsonText(JSON.stringify({ windows: [] })).files).toEqual({
      settings: false,
      commands: false,
      windowLayout: true,
    })
    expect(
      parseChatterinoJsonText(
        JSON.stringify({
          colors: {
            accent: '#00ffaa',
            splits: { background: '#101010' },
            messages: { textColors: { regular: '#ffffff' } },
          },
        }),
      ).customThemeJson,
    ).toBeDefined()
    expect(() => parseChatterinoJsonText('{not valid json')).toThrow('Invalid JSON syntax.')
    expect(() => parseChatterinoJsonText('[1, 2, 3]')).toThrow()

    // 5. Loading an arbitrary exported .json file from disk (and one saved as `settings.json`)
    const exportFilePath = join(tempDir, 'my-leafyrino-backup.json')
    writeFileSync(exportFilePath, JSON.stringify(modernLeafyrinoBundle))
    const resolved = await resolveChatterinoPaths(exportFilePath)
    expect(resolved?.exportFile).toBe(exportFilePath)
    expect(resolved).not.toBeNull()
    if (!resolved) return
    const loadedFromFile = await loadChatterinoFiles(resolved)
    expect(loadedFromFile.sourceKind).toBe('bundle')
    expect(loadedFromFile.bundleFormat).toBe('leafyrino-settings')
    expect(loadedFromFile.customThemeJson).toBeDefined()

    const namedSettingsExportDir = join(tempDir, 'downloads')
    mkdirSync(namedSettingsExportDir, { recursive: true })
    const namedSettingsExport = join(namedSettingsExportDir, 'settings.json')
    writeFileSync(namedSettingsExport, JSON.stringify(modernLeafyrinoBundle))
    const resolvedNamed = await resolveChatterinoPaths(namedSettingsExport)
    expect(resolvedNamed).not.toBeNull()
    if (!resolvedNamed) return
    const loadedNamed = await loadChatterinoFiles(resolvedNamed)
    expect(loadedNamed.sourceKind).toBe('bundle')
    expect(loadedNamed.bundleFormat).toBe('leafyrino-settings')

    // 6. End-to-end API preview + apply with `{ kind: 'json' }` directly into SQLite
    const db = initDb(join(tempDir, 'twirchat-bundle.sqlite'))
    try {
      const addedChannels: WatchedChannel[] = []
      const api = createChatterinoImportApi({
        watchedChannelManager: {
          getAll: () => addedChannels,
          addChannel: async (platform: Platform, slug: string) => {
            const channel = WatchedChannelStore.upsert(platform, slug, slug)
            addedChannels.push(channel)
            return channel
          },
        },
      })

      const source = {
        kind: 'json',
        json: JSON.stringify(modernLeafyrinoBundle),
        label: 'Clipboard JSON',
      } satisfies Parameters<typeof api.previewChatterinoImport>[0]['source']

      const preview = await api.previewChatterinoImport({ source })
      expect(preview.sourceKind).toBe('bundle')
      expect(preview.bundleFormat).toBe('leafyrino-settings')
      expect(preview.clientKind).toBe('leafyrino')
      expect(preview.categories.find((cat) => cat.id === 'appearance')?.available).toBe(true)
      expect(preview.categories.find((cat) => cat.id === 'commands')?.itemCount).toBe(1)
      expect(preview.categories.find((cat) => cat.id === 'channels')?.itemCount).toBe(1)

      const applied = await api.applyChatterinoImport({
        source,
        categories: ['appearance', 'moderation', 'commands', 'channels'],
        mode: 'replace',
      })
      expect(applied.clientKind).toBe('leafyrino')
      expect(applied.presentation.commands).toHaveLength(1)
      expect(applied.presentation.tabs).toHaveLength(1)

      const savedSettings = SettingsStore.get()
      expect(savedSettings.theme).toBe('custom')
      expect(savedSettings.customPalette?.accent).toBe('#d97706')
      expect(savedSettings.moderationButtons).toHaveLength(1)
      expect(savedSettings.moderationButtons?.[0]).toMatchObject({
        action: 'timeout',
        durationSeconds: 300,
        reason: 'Slow down',
      })
    } finally {
      db.close()
    }
  })
})

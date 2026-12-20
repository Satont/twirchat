import type { BotChatMessageTemplate, BotCommandItem, DemoScenario } from './types'

export const COMMANDS: BotCommandItem[] = [
  {
    command: '!song',
    description: 'Show currently playing track',
    botName: 'Twir',
    badgeClass: 'border-brand/40 bg-brand/15 text-brand-soft',
    botColor: '#a78bfa',
    botInitial: 'T',
    botBg: '#5d58f5',
    botFg: '#ffffff',
    replyText: 'Now playing: Lofi Harbor — Midnight Lighthouse (2:14 / 3:40)',
  },
  {
    command: '!so',
    description: 'Shoutout another streamer',
    botName: 'JeetBot',
    badgeClass: 'border-brand-blue/35 bg-brand-blue/15 text-[#7cc0ff]',
    botColor: '#60a5fa',
    botInitial: 'J',
    botBg: '#1f84fc',
    botFg: '#ffffff',
    replyText: 'Go check out @nightshift — last seen playing Hades II!',
  },
  {
    command: '!schedule',
    description: 'Upcoming stream times',
    botName: 'Fossabot',
    badgeClass: 'border-twitch/35 bg-twitch/15 text-[#c9a8ff]',
    botColor: '#c084fc',
    botInitial: 'F',
    botBg: '#7c3aed',
    botFg: '#ffffff',
    replyText: 'Next stream: Thursday 19:00 UTC — Harbor Docks Finale!',
  },
  {
    command: '!socials',
    description: 'Discord, YouTube & links',
    botName: 'Nightbot',
    badgeClass: 'border-white/15 bg-white/6 text-ink-secondary',
    botColor: '#94a3b8',
    botInitial: 'N',
    botBg: '#334155',
    botFg: '#f8fafc',
    replyText: 'Discord: discord.gg/pixelharbor · YouTube: @pixelharbor',
  },
  {
    command: '#weather',
    description: 'Check local weather forecast',
    botName: 'PotatBotat',
    badgeClass: 'border-warning/35 bg-warning/15 text-[#fcd34d]',
    botColor: '#fbbf24',
    botInitial: 'P',
    botBg: '#d97706',
    botFg: '#fffbeb',
    replyText: 'Reykjavik: 7°C, clear night sky, light harbor breeze.',
  },
  {
    command: '$ping',
    description: 'Check bot latency & uptime',
    botName: 'Supibot',
    badgeClass: 'border-success/35 bg-success/15 text-[#59f3a6]',
    botColor: '#34d399',
    botInitial: 'S',
    botBg: '#059669',
    botFg: '#ecfdf5',
    replyText: 'Pong! Latency: 18ms · Uptime: 14d 6h 22m.',
  },
]

export const INITIAL_CHAT: BotChatMessageTemplate[] = [
  {
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    time: '20:44:02',
    text: 'Wait, what track is playing right now? Sounds so chill!',
  },
  {
    initial: 'M',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'moss',
    authorColor: '#86efac',
    time: '20:44:10',
    text: 'Try typing !s — TwirChat autocompletes all channel bots.',
  },
  {
    initial: 'R',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'reed',
    authorColor: '#7dd3fc',
    time: '20:44:18',
    text: 'Even # and $ commands from PotatBotat and Supibot show up!',
  },
]

export const DEMO_SCENARIOS: DemoScenario[] = [
  { typedPrefix: '!s', command: '!song' },
  { typedPrefix: '#w', command: '#weather' },
  { typedPrefix: '$p', command: '$ping' },
  { typedPrefix: '!so', command: '!so' },
]

export const MAX_MESSAGES = 8

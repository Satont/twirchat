import type { BotChatMessageTemplate, BotCommandItem, DemoScenario } from './types'

export const COMMANDS: BotCommandItem[] = [
  {
    command: '!song',
    description: 'Show currently playing track',
    botName: 'TwirApp',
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
    botName: 'TwirBot',
    badgeClass: 'border-[#53fc18]/35 bg-[#53fc18]/15 text-[#86efac]',
    botColor: '#53fc18',
    botInitial: 'T',
    botBg: '#16a34a',
    botFg: '#ffffff',
    replyText: 'Go check out @Satont on Kick — live right now!',
  },
  {
    command: '!schedule',
    description: 'Upcoming stream times',
    botName: 'TwirApp',
    badgeClass: 'border-brand/40 bg-brand/15 text-brand-soft',
    botColor: '#a78bfa',
    botInitial: 'T',
    botBg: '#5d58f5',
    botFg: '#ffffff',
    replyText: 'Next stream: Thursday 19:00 UTC — TwirChat release stream!',
  },
  {
    command: '!socials',
    description: 'Discord, YouTube & links',
    botName: 'TwirApp',
    badgeClass: 'border-brand/40 bg-brand/15 text-brand-soft',
    botColor: '#a78bfa',
    botInitial: 'T',
    botBg: '#5d58f5',
    botFg: '#ffffff',
    replyText: 'Discord: discord.gg/twir · Web: twir.app',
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
    replyText: 'Reykjavik: 7°C, clear night sky, light breeze.',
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
    initial: 'A',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'alexue4',
    authorColor: '#c4b5fd',
    time: '20:44:02',
    text: 'Wait, what track is playing right now? Sounds so chill!',
  },
  {
    initial: 'I',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'infybtw',
    authorColor: '#86efac',
    time: '20:44:10',
    text: 'Try typing !s — TwirChat autocompletes TwirApp and TwirBot commands.',
  },
  {
    initial: 'L',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'Lanxre',
    authorColor: '#7dd3fc',
    time: '20:44:18',
    text: 'Even # and $ commands from PotatBotat and Supibot show up!',
  },
]

export const DEMO_SCENARIOS: DemoScenario[] = [
  { typedPrefix: '!s', command: '!song' },
  { typedPrefix: '!so', command: '!so' },
  { typedPrefix: '#w', command: '#weather' },
  { typedPrefix: '$p', command: '$ping' },
]

export const MAX_MESSAGES = 8

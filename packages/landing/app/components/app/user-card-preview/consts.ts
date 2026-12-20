import type { HistoryMessage, PreviewChatMessage, TabItem } from './types'
import { UserCardTab } from './types'

export const TABS: TabItem[] = [
  { id: UserCardTab.Profile, label: 'Profile' },
  { id: UserCardTab.Moderation, label: 'Actions & moderation' },
  { id: UserCardTab.Notes, label: 'Notes' },
  { id: UserCardTab.History, label: 'History' },
]

export const BG_MESSAGES: PreviewChatMessage[] = [
  {
    initial: 'J',
    bg: '#d8b4fe',
    fg: '#3b0764',
    author: 'juniper',
    color: '#c4b5fd',
    text: 'Good evening! The lighthouse is up first tonight.',
  },
  {
    initial: 'M',
    bg: '#86efac',
    fg: '#14532d',
    author: 'moss',
    color: '#86efac',
    text: 'Try a warmer light at the top.',
  },
  {
    initial: 'R',
    bg: '#93c5fd',
    fg: '#1e3a8a',
    author: 'reed',
    color: '#7dd3fc',
    text: 'The reflections in the water look great already.',
  },
  {
    initial: 'L',
    bg: '#fdba74',
    fg: '#7c2d12',
    author: 'luna',
    color: '#fdba74',
    text: 'Could we put a tiny garden by the stairs?',
  },
  {
    initial: 'J',
    bg: '#d8b4fe',
    fg: '#3b0764',
    author: 'juniper',
    color: '#c4b5fd',
    text: 'Yes! Let’s add it before we wrap up.',
  },
  {
    initial: 'M',
    bg: '#86efac',
    fg: '#14532d',
    author: 'moss',
    color: '#86efac',
    text: 'I have the reference pictures ready.',
  },
  {
    initial: 'L',
    bg: '#fdba74',
    fg: '#7c2d12',
    author: 'luna',
    color: '#fdba74',
    text: 'I can share a color palette too.',
  },
]

export const HISTORY_MESSAGES: HistoryMessage[] = [
  { time: '20:42:48', text: 'Thanks, luna! Let’s try the bell and a few planters.' },
  { time: '20:42:00', text: 'We’re finishing the lighthouse tonight. What should go by the door?' },
  { time: '20:40:14', text: 'Good evening! The lighthouse is up first tonight.' },
  { time: '20:36:52', text: 'Uploaded the updated dock palette to Discord!' },
]

export const TIMEOUT_DURATIONS: string[] = ['1m', '10m', '1h', '24h']

export const TAB_CYCLE: UserCardTab[] = [
  UserCardTab.Profile,
  UserCardTab.History,
  UserCardTab.Notes,
  UserCardTab.Moderation,
]

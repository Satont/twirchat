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
    initial: 'A',
    bg: '#d8b4fe',
    fg: '#3b0764',
    author: 'alexue4',
    color: '#c4b5fd',
    text: 'Good evening! Shipping the new GPUIX update tonight.',
  },
  {
    initial: 'I',
    bg: '#86efac',
    fg: '#14532d',
    author: 'infybtw',
    color: '#86efac',
    text: 'Checking the user card layout against desktop now.',
  },
  {
    initial: 'S',
    bg: '#93c5fd',
    fg: '#1e3a8a',
    author: 'Satont',
    color: '#7dd3fc',
    text: 'The profile banner and tabs look super clean.',
  },
  {
    initial: 'L',
    bg: '#fdba74',
    fg: '#7c2d12',
    author: 'Lanxre',
    color: '#fdba74',
    text: 'Private notes and aliases stay local on device.',
  },
  {
    initial: 'T',
    bg: '#c4b5fd',
    fg: '#141319',
    author: 'TwirApp',
    color: '#a78bfa',
    text: 'Chat logs synced for #alexue4.',
  },
]

export const HISTORY_MESSAGES: HistoryMessage[] = [
  { time: '20:42:48', text: 'Checking the user card layout against desktop now.' },
  { time: '20:42:00', text: 'All 4 tabs match the native GPUIX client.' },
  { time: '20:40:14', text: 'Testing Kick + Twitch combined feeds in one pane.' },
  { time: '20:36:52', text: 'Pushed the latest TwirChat build to GitHub releases!' },
]

export const TAB_CYCLE: UserCardTab[] = [
  UserCardTab.Profile,
  UserCardTab.Moderation,
  UserCardTab.Notes,
  UserCardTab.History,
]

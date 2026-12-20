import type { AccountOption, SplitChatMessageTemplate } from './types'
import { PaneSide } from './types'

export const DEFAULT_ACCOUNT: AccountOption = {
  handle: '@infybtw',
  initial: 'I',
  avatarBg: '#c4b5fd',
  avatarText: '#2e1065',
  authorColor: '#c4b5fd',
  subtitle: 'Default account',
}

export const PANE_SIDES: PaneSide[] = [PaneSide.Left, PaneSide.Right]

export const ACCOUNTS: AccountOption[] = [
  DEFAULT_ACCOUNT,
  {
    handle: '@alexue4',
    initial: 'A',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    authorColor: '#5eead4',
    isMod: true,
  },
  {
    handle: '@Satont',
    initial: 'S',
    avatarBg: '#fde68a',
    avatarText: '#78350f',
    authorColor: '#fcd34d',
  },
]

export const LEFT_SCRIPT: SplitChatMessageTemplate[] = [
  {
    initial: 'A',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'alexue4',
    authorColor: '#c4b5fd',
    text: 'Good evening! Shipping the new GPUIX workspace update tonight.',
  },
  {
    initial: 'I',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'infybtw',
    authorColor: '#86efac',
    text: 'Split panes with per-pane accounts feel so clean.',
  },
  {
    initial: 'T',
    avatarBg: '#c4b5fd',
    avatarText: '#141319',
    author: 'TwirApp',
    authorColor: '#a78bfa',
    text: 'Uptime: 2h 14m · Live on Twitch & Kick!',
  },
  {
    initial: 'A',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'alexue4',
    authorColor: '#c4b5fd',
    text: 'Drag any tab to split horizontally or vertically.',
  },
  {
    initial: 'I',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'infybtw',
    authorColor: '#86efac',
    text: 'Testing hotkeys and quick account switching now.',
  },
  {
    initial: 'T',
    avatarBg: '#c4b5fd',
    avatarText: '#141319',
    author: 'TwirApp',
    authorColor: '#a78bfa',
    text: 'Now playing: Lofi Code — Night Shift (1:42 / 3:18)',
  },
]

export const RIGHT_SCRIPT: SplitChatMessageTemplate[] = [
  {
    initial: 'S',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'Satont',
    authorColor: '#7dd3fc',
    text: 'Kick chat is live in the right pane!',
  },
  {
    initial: 'L',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'Lanxre',
    authorColor: '#5eead4',
    text: 'Official Kick role badges look awesome next to Twitch.',
  },
  {
    initial: 'I',
    avatarBg: '#fed7aa',
    avatarText: '#7c2d12',
    author: 'infybtw',
    authorColor: '#fdba74',
    text: 'Replying in Kick without switching browser tabs.',
  },
  {
    initial: 'T',
    avatarBg: '#c4b5fd',
    avatarText: '#141319',
    author: 'TwirBot',
    authorColor: '#a78bfa',
    text: 'Kick alerts & bot commands synced automatically.',
  },
  {
    initial: 'S',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'Satont',
    authorColor: '#7dd3fc',
    text: 'Zero frame drops across both panes.',
  },
  {
    initial: 'L',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'Lanxre',
    authorColor: '#5eead4',
    text: 'Cleanest multi-platform layout by far.',
  },
]

export const LEFT_LINES = [
  'Pushing the new Twitch & Kick layout now!',
  'Switching to the main workspace tab next.',
]

export const RIGHT_LINES = [
  '!pin Kick stream is live — welcome everyone!',
  'GG everyone, see you in the next stream!',
]

export const MAX_VISIBLE = 12

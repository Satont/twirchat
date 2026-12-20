import type { AccountOption, SplitChatMessageTemplate } from './types'
import { PaneSide } from './types'

export const DEFAULT_ACCOUNT: AccountOption = {
  handle: '@pixelharbor',
  initial: 'P',
  avatarBg: '#c4b5fd',
  avatarText: '#2e1065',
  authorColor: '#c4b5fd',
  subtitle: 'Default account',
}

export const PANE_SIDES: PaneSide[] = [PaneSide.Left, PaneSide.Right]

export const ACCOUNTS: AccountOption[] = [
  DEFAULT_ACCOUNT,
  {
    handle: '@harbormod',
    initial: 'H',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    authorColor: '#5eead4',
    isMod: true,
  },
  {
    handle: '@pixelarchive',
    initial: 'A',
    avatarBg: '#fde68a',
    avatarText: '#78350f',
    authorColor: '#fcd34d',
  },
]

export const LEFT_SCRIPT: SplitChatMessageTemplate[] = [
  {
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    text: 'Good evening! The lighthouse is up first tonight.',
  },
  {
    initial: 'M',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'moss',
    authorColor: '#86efac',
    text: 'Try a warmer light at the top.',
  },
  {
    initial: 'R',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'reed',
    authorColor: '#7dd3fc',
    text: 'The reflections in the water look great already.',
  },
  {
    initial: 'L',
    avatarBg: '#fdba74',
    avatarText: '#7c2d12',
    author: 'luna',
    authorColor: '#fdba74',
    text: 'Could we put a tiny garden by the stairs?',
  },
  {
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    text: 'Yes! Let’s add it before we wrap up.',
  },
  {
    initial: 'M',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'moss',
    authorColor: '#86efac',
    text: 'I have the reference pictures ready.',
  },
  {
    initial: 'L',
    avatarBg: '#fdba74',
    avatarText: '#7c2d12',
    author: 'luna',
    authorColor: '#fdba74',
    text: 'I can share a color palette too.',
  },
  {
    initial: 'R',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'reed',
    authorColor: '#7dd3fc',
    text: 'Saving this idea for my next build.',
  },
]

export const RIGHT_SCRIPT: SplitChatMessageTemplate[] = [
  {
    initial: 'L',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'lena',
    authorColor: '#7dd3fc',
    text: 'Welcome in! The co-op run starts in a minute.',
  },
  {
    initial: 'K',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'kite',
    authorColor: '#5eead4',
    text: 'Has anyone found the shortcut yet?',
  },
  {
    initial: 'N',
    avatarBg: '#fed7aa',
    avatarText: '#7c2d12',
    author: 'nova',
    authorColor: '#fdba74',
    text: 'Behind the waterfall, if you have the hook.',
  },
  {
    initial: 'A',
    avatarBg: '#fecaca',
    avatarText: '#7f1d1d',
    author: 'atlas',
    authorColor: '#fca5a5',
    text: 'That explains the ledge!',
  },
  {
    initial: 'K',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'kite',
    authorColor: '#5eead4',
    text: 'First co-op night here. The vibes are great.',
  },
  {
    initial: 'N',
    avatarBg: '#fed7aa',
    avatarText: '#7c2d12',
    author: 'nova',
    authorColor: '#fdba74',
    text: 'Grab the spare lantern before the bridge.',
  },
  {
    initial: 'L',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'lena',
    authorColor: '#7dd3fc',
    text: 'Checkpoint reached. That’s a win in my book.',
  },
  {
    initial: 'A',
    avatarBg: '#fecaca',
    avatarText: '#7f1d1d',
    author: 'atlas',
    authorColor: '#fca5a5',
    text: 'Okay, one more run. We’ve got this.',
  },
]

export const LEFT_LINES = [
  'Adding the tiny garden right by the stairs!',
  'Switching to warm lantern light now.',
]

export const RIGHT_LINES = [
  '!pin Shortcut is behind the waterfall!',
  'GG everyone, queueing the next co-op map!',
]

export const MAX_VISIBLE = 12

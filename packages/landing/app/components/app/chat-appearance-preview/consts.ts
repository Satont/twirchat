import type {
  DemoTargetKey,
  DisplayToggleItem,
  HeaderActionChip,
  PreviewSampleMessage,
} from './types'

export const HEADER_ACTION_CHIPS: HeaderActionChip[] = [
  { id: 'history', label: 'Chat history' },
  { id: 'activities', label: 'Channel activities' },
  { id: 'whispers', label: 'Whispers' },
  { id: 'filters', label: 'Message filters' },
  { id: 'search', label: 'Search messages' },
  { id: 'chatters', label: 'Chatters' },
]

export const DISPLAY_TOGGLES: DisplayToggleItem[] = [
  { id: 'colorStripe', label: 'Color stripe' },
  { id: 'avatars', label: 'Avatars' },
  { id: 'badges', label: 'Badges' },
  { id: 'timestamp', label: 'Timestamp' },
  { id: 'borders', label: 'Message borders' },
]

export const SAMPLE_MESSAGES: PreviewSampleMessage[] = [
  {
    id: 'm1',
    author: 'alexue4',
    authorColor: '#c4b5fd',
    stripeColor: '#a78bfa',
    time: '20:42:04',
    role: 'broadcaster',
    text: 'Preview updates live as you tweak every option.',
  },
  {
    id: 'm2',
    author: 'infybtw',
    authorColor: '#34d399',
    stripeColor: '#34d399',
    time: '20:42:11',
    role: 'mod',
    text: 'Hidden buttons stay tucked neatly in the ⋯ menu!',
  },
]

export const DEMO_SEQUENCE: DemoTargetKey[] = [
  'btn-filters',
  'btn-search',
  'layout-compact',
  'toggle-colorStripe',
  'toggle-avatars',
  'font-16',
  'toggle-avatars',
  'layout-modern',
  'toggle-colorStripe',
  'font-14',
  'btn-search',
  'btn-filters',
]

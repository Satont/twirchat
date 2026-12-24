import type { HighlightItem } from './types'

export const HIGHLIGHTS: HighlightItem[] = [
  {
    id: 'native',
    icon: 'feather',
    title: 'Native app',
    description:
      'Built as a real desktop app without bundling Chromium or Electron, so it stays lightweight on memory.',
  },
  {
    id: 'customization',
    icon: 'sliders',
    title: 'Flexible chat customization',
    description: 'Tune layout, appearance, and behavior to match how you read and moderate chat.',
  },
  {
    id: 'emotes',
    icon: 'smile',
    title: 'Emotes from popular providers',
    description:
      'Supports third-party emotes from providers like 7TV, BTTV, and FFZ so chat feels familiar.',
  },
]

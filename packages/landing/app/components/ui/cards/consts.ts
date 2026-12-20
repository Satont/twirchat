import type { CardPadding, CardVariant } from './types'

export const CARD_VARIANT_CLASSES: Record<CardVariant, string> = {
  default: 'bg-surface border-white/8',
  elevated: 'bg-surface-elevated border-white/11',
  interactive:
    'bg-surface border-white/8 transition-colors duration-150 hover:border-brand/45 hover:bg-surface-elevated/80',
}

export const CARD_PADDING_CLASSES: Record<CardPadding, string> = {
  none: 'p-0',
  sm: 'p-4',
  md: 'p-6',
  lg: 'p-8',
}

export const CARD_BASE_CLASSES = 'rounded-2xl border'

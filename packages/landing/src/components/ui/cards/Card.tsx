import type { ReactNode } from 'react'

type CardVariant = 'default' | 'elevated' | 'interactive'
type CardPadding = 'none' | 'sm' | 'md' | 'lg'

const CARD_VARIANT_CLASSES: Record<CardVariant, string> = {
  default: 'bg-surface border-white/8',
  elevated: 'bg-surface-elevated border-white/11',
  interactive:
    'bg-surface border-white/8 transition-colors duration-150 hover:border-brand/45 hover:bg-surface-elevated/80',
}

const CARD_PADDING_CLASSES: Record<CardPadding, string> = {
  none: 'p-0',
  sm: 'p-4',
  md: 'p-6',
  lg: 'p-8',
}

interface CardProps {
  variant?: CardVariant
  padding?: CardPadding
  className?: string
  children: ReactNode
}

export function Card({ variant = 'default', padding = 'md', className = '', children }: CardProps) {
  return (
    <div
      className={`rounded-2xl border ${CARD_VARIANT_CLASSES[variant]} ${CARD_PADDING_CLASSES[padding]} ${className}`.trim()}
    >
      {children}
    </div>
  )
}

import type { ButtonSize, ButtonVariant } from './types'

export const BUTTON_VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary:
    'bg-brand hover:bg-brand-hover text-white border border-brand-soft/20 shadow-[0_8px_24px_-10px_rgba(93,88,245,0.85)]',
  secondary: 'bg-surface-elevated hover:bg-surface-hover text-ink-secondary border border-white/12',
  ghost:
    'bg-transparent hover:bg-white/6 text-ink-muted hover:text-white border border-transparent',
  danger: 'bg-danger/14 hover:bg-danger/22 text-[#ff8fa8] border border-danger/30',
}

export const BUTTON_SIZE_CLASSES: Record<ButtonSize, string> = {
  sm: 'h-8 px-3 text-xs gap-1.5 rounded-lg',
  md: 'h-10 px-4 text-sm gap-2 rounded-lg',
  lg: 'h-11 px-5 text-sm gap-2 rounded-xl',
}

export const BUTTON_BASE_CLASSES =
  'inline-flex shrink-0 cursor-pointer items-center justify-center font-medium transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand disabled:pointer-events-none disabled:opacity-45'

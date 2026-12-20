import type { BadgeVariant, BadgeVariantClasses } from './types'

export const BADGE_VARIANT_CLASSES: Record<BadgeVariant, BadgeVariantClasses> = {
  brand: {
    wrap: 'bg-brand/14 text-brand-soft border-brand/40',
    dot: 'bg-brand',
  },
  neutral: {
    wrap: 'bg-surface-elevated text-ink-secondary border-white/10',
    dot: 'bg-ink-muted',
  },
  success: {
    wrap: 'bg-success/12 text-[#59f3a6] border-success/30',
    dot: 'bg-success',
  },
  warning: {
    wrap: 'bg-warning/12 text-[#ffd466] border-warning/30',
    dot: 'bg-warning',
  },
  danger: {
    wrap: 'bg-danger/14 text-[#ff8fa8] border-danger/35',
    dot: 'bg-danger',
  },
  twitch: {
    wrap: 'bg-twitch/15 text-[#c9a8ff] border-twitch/35',
    dot: 'bg-twitch',
  },
  kick: {
    wrap: 'bg-kick/12 text-kick border-kick/35',
    dot: 'bg-kick',
  },
  vkplay: {
    wrap: 'bg-vkplay/15 text-[#6eb4ff] border-vkplay/35',
    dot: 'bg-vkplay',
  },
  youtube: {
    wrap: 'bg-youtube/15 text-[#ff738a] border-youtube/35',
    dot: 'bg-youtube',
  },
}

export const BADGE_BASE_CLASSES =
  'inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-medium whitespace-nowrap'

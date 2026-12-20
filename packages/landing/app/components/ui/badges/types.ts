export type BadgeVariant =
  | 'brand'
  | 'neutral'
  | 'success'
  | 'warning'
  | 'danger'
  | 'twitch'
  | 'kick'
  | 'vkplay'
  | 'youtube'

export interface BadgeProps {
  variant?: BadgeVariant
  dot?: boolean
}

export interface BadgeVariantClasses {
  wrap: string
  dot: string
}

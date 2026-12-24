import { withBase } from '@/lib/base-url'

export type ChatRoleBadgeKind = 'mod' | 'vip' | 'sub' | 'broadcaster' | 'bot'
export type ChatRoleBadgePlatform = 'twitch' | 'kick'

const BADGE_META: Record<ChatRoleBadgeKind, { twitch: string; kick: string; label: string }> = {
  mod: { twitch: 'mod.png', kick: 'kick-mod.svg', label: 'Moderator' },
  vip: { twitch: 'vip.png', kick: 'kick-vip.svg', label: 'VIP' },
  broadcaster: { twitch: 'broadcaster.png', kick: 'kick-broadcaster.svg', label: 'Broadcaster' },
  sub: { twitch: 'sub.png', kick: 'kick-sub.svg', label: 'Subscriber' },
  bot: { twitch: 'bot.png', kick: 'kick-bot.svg', label: 'Bot' },
}

interface ChatRoleBadgeProps {
  role: ChatRoleBadgeKind
  platform?: ChatRoleBadgePlatform
  className?: string
}

export function ChatRoleBadge({ role, platform = 'twitch', className = '' }: ChatRoleBadgeProps) {
  const meta = BADGE_META[role]
  const file = platform === 'kick' ? meta.kick : meta.twitch

  return (
    <img
      src={withBase(`images/badges/${file}`)}
      alt={meta.label}
      title={meta.label}
      width={16}
      height={16}
      className={`h-4 w-4 shrink-0 rounded-sm object-contain ${className}`.trim()}
      draggable={false}
    />
  )
}

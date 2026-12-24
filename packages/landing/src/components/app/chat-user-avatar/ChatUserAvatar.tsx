import { withBase } from '@/lib/base-url'
import { initialsOf } from '@/lib/gpuix-web'

const AVATAR_FILES: Record<string, string> = {
  satont: 'satont.webp',
  lanxre: 'lanxre.webp',
  alexue4: 'alexue4.png',
  infybtw: 'infybtw.png',
  twirapp: 'twirapp.png',
  twirbot: 'twirapp.png',
}

interface ChatUserAvatarProps {
  name: string
  sizeClass?: string
  roundedClass?: string
  fallbackBg?: string
  fallbackText?: string
  className?: string
}

export function ChatUserAvatar({
  name,
  sizeClass = 'h-7 w-7',
  roundedClass = 'rounded-full',
  fallbackBg = '#a78bfa',
  fallbackText = '#141319',
  className = '',
}: ChatUserAvatarProps) {
  const cleanName = name.replace(/^@/, '')
  const file = AVATAR_FILES[cleanName.toLowerCase()]
  const avatarSrc = file ? withBase(`images/avatars/${file}`) : null

  if (avatarSrc) {
    return (
      <img
        src={avatarSrc}
        alt={name}
        className={`${sizeClass} ${roundedClass} shrink-0 object-cover ${className}`.trim()}
        draggable={false}
      />
    )
  }

  return (
    <span
      className={`${sizeClass} ${roundedClass} inline-flex shrink-0 items-center justify-center text-[11px] font-bold ${className}`.trim()}
      style={{ backgroundColor: fallbackBg, color: fallbackText }}
    >
      {initialsOf(cleanName).slice(0, 1)}
    </span>
  )
}

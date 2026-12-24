import { icons, platformIconNames, type IconName } from '@desktop-gpuix/icons'
import { platformColor } from '@desktop-gpuix/theme'
import type { CSSProperties } from 'react'

export type { IconName }

interface DesktopIconProps {
  name: IconName
  size?: number
  color?: string
  className?: string
  style?: CSSProperties
}

function tintSvgSource(source: string): string {
  return source
    .replaceAll('stroke="#000"', 'stroke="currentColor"')
    .replaceAll('fill="#000"', 'fill="currentColor"')
}

export function DesktopIcon({ name, size = 16, color, className, style }: DesktopIconProps) {
  const svgHtml = tintSvgSource(icons[name])
  return (
    <span
      aria-hidden="true"
      className={className}
      style={{
        display: 'inline-flex',
        alignItems: 'center',
        justifyContent: 'center',
        width: size,
        height: size,
        flexShrink: 0,
        color,
        ...style,
      }}
      dangerouslySetInnerHTML={{ __html: svgHtml }}
    />
  )
}

interface DesktopPlatformIconProps {
  platform: string
  size?: number
  color?: string
  className?: string
}

export function DesktopPlatformIcon({
  platform,
  size = 12,
  color,
  className,
}: DesktopPlatformIconProps) {
  const name = platformIconNames[platform]
  if (!name) return null
  return (
    <DesktopIcon
      name={name}
      size={size}
      color={color ?? platformColor(platform)}
      className={className}
    />
  )
}

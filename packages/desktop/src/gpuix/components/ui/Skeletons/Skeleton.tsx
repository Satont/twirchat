import { withAlpha } from '../../../theme'
import { useTheme } from '../../../theme/context'

export interface SkeletonProps {
  variant?: 'text' | 'card' | 'avatar' | 'button' | 'stream-status'
  width?: number | string
  height?: number
  lines?: number
}

export function Skeleton({
  variant = 'text',
  width = '100%',
  height = 12,
  lines = 1,
}: SkeletonProps) {
  const theme = useTheme()

  const baseColor = withAlpha(theme.text2, 0.15)

  if (variant === 'avatar') {
    return (
      <div
        style={{
          width: height,
          height,
          borderRadius: height / 2,
          backgroundColor: baseColor,
        }}
      />
    )
  }

  if (variant === 'button') {
    return (
      <div
        style={{
          width: typeof width === 'number' ? width : 120,
          height: height || 36,
          borderRadius: 8,
          backgroundColor: baseColor,
        }}
      />
    )
  }

  if (variant === 'card') {
    return (
      <div
        style={{
          width: typeof width === 'number' ? width : '100%',
          height: height || 120,
          borderRadius: 12,
          backgroundColor: theme.surface,
          borderWidth: 1,
          borderColor: theme.border,
          overflow: 'hidden',
          display: 'flex',
          flexDirection: 'column',
          gap: 12,
          padding: 16,
        }}
      >
        <div style={{ width: '40%', height: 16, borderRadius: 4, backgroundColor: baseColor }} />
        <div style={{ width: '60%', height: 12, borderRadius: 4, backgroundColor: baseColor }} />
        <div style={{ width: '100%', height: 12, borderRadius: 4, backgroundColor: baseColor }} />
      </div>
    )
  }

  if (variant === 'stream-status') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <div style={{ width: 60, height: 20, borderRadius: 4, backgroundColor: baseColor }} />
          <div style={{ width: 80, height: 14, borderRadius: 4, backgroundColor: baseColor }} />
        </div>
        <div style={{ width: '70%', height: 14, borderRadius: 4, backgroundColor: baseColor }} />
        <div style={{ width: '50%', height: 12, borderRadius: 4, backgroundColor: baseColor }} />
      </div>
    )
  }

  // Default text variant
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
      {Array.from({ length: lines }).map((_, i) => (
        <div
          key={i}
          style={{
            width: i === lines - 1 && typeof width === 'string' ? '70%' : width,
            height,
            borderRadius: 4,
            backgroundColor: baseColor,
          }}
        />
      ))}
    </div>
  )
}

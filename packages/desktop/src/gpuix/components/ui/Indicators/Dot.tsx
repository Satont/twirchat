interface DotProps {
  size?: number
  color: string
  style?: Record<string, unknown>
  testId?: string
}

export function Dot({ size = 8, color, style, testId }: DotProps) {
  return (
    <div
      testId={testId}
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        backgroundColor: color,
        flexShrink: 0,
        ...style,
      }}
    />
  )
}

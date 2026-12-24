import type { CSSProperties, ReactNode } from 'react'

export interface GradientStop {
  color: string
  position: number
}

export interface LinearGradientBackground {
  type: 'linear-gradient'
  angle?: number
  stops: GradientStop[]
}

interface MotionTransition {
  duration?: number
  ease?: string
}

interface MotionDivProps {
  children?: ReactNode
  className?: string
  initial?: boolean | Record<string, string | number>
  animate?: Record<string, string | number>
  transition?: MotionTransition
  style?: CSSProperties
  testId?: string
  onClick?: () => void
}

function buildMotionStyle(
  style: CSSProperties | undefined,
  animate: Record<string, string | number> | undefined,
  transition: MotionTransition | undefined,
): CSSProperties {
  const duration = transition?.duration ?? 0.15
  const ease = transition?.ease === 'easeOut' ? 'ease-out' : (transition?.ease ?? 'ease-out')
  return {
    ...style,
    ...animate,
    transition: `all ${duration}s ${ease}`,
  }
}

function MotionDiv({
  children,
  className,
  animate,
  transition,
  style,
  testId,
  onClick,
}: MotionDivProps) {
  return (
    <div
      data-testid={testId}
      className={className}
      onClick={onClick}
      style={buildMotionStyle(style, animate, transition)}
    >
      {children}
    </div>
  )
}

export const motion = {
  div: MotionDiv,
}

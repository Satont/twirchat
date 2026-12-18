import { APP_FONT_SIZE_DEFAULT } from '@twirchat/shared/types'
import type { ReactNode } from 'react'

import { scaleUiFontSize } from '../../../theme'
import { useAppFontSize, useChatFont, useFont } from '../../../theme/context'

type TextStyle = Record<string, unknown>

interface TextProps {
  style?: TextStyle
  children?: ReactNode
  onClick?: () => void
  testId?: string
}

function applyUiFontMetrics(
  style: TextStyle | undefined,
  family: string | undefined,
  appFontSize: number,
): TextStyle | undefined {
  const scaled = appFontSize !== APP_FONT_SIZE_DEFAULT
  if (!family && !scaled) return style
  const next: TextStyle = family ? { fontFamily: family, ...style } : { ...style }
  if (scaled) {
    const rawSize = style?.fontSize
    const baseSize = typeof rawSize === 'number' ? rawSize : APP_FONT_SIZE_DEFAULT
    next.fontSize = scaleUiFontSize(baseSize, appFontSize)
    const rawLineHeight = style?.lineHeight
    if (typeof rawLineHeight === 'number') {
      next.lineHeight = scaleUiFontSize(rawLineHeight, appFontSize)
    }
  }
  return next
}

/**
 * `<text>` with the app's UI font family and proportional UI font size applied automatically.
 * GPUI does not inherit `color`, so callers still pass one explicitly.
 */
export function Text({ style, children, onClick, testId }: TextProps) {
  const family = useFont()
  const appFontSize = useAppFontSize()
  const merged = applyUiFontMetrics(style, family, appFontSize)
  return (
    <text testId={testId} onClick={onClick} style={merged}>
      {children}
    </text>
  )
}

/**
 * `<text>` with the chat font family applied automatically.
 * Subscribes only to `ChatFontContext` so chat font changes do not re-render UI chrome.
 */
export function ChatText({ style, children, onClick, testId }: TextProps) {
  const family = useChatFont()
  const merged = family ? { fontFamily: family, ...style } : style
  return (
    <text testId={testId} onClick={onClick} style={merged}>
      {children}
    </text>
  )
}

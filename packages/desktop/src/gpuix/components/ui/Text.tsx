import type { ReactNode } from 'react'

import { useChatFont, useFont } from '../../theme-context'

type TextStyle = Record<string, unknown>

interface TextProps {
  style?: TextStyle
  children?: ReactNode
  onClick?: () => void
  testId?: string
}

/**
 * `<text>` with the app's UI font family applied automatically.
 * GPUI does not inherit `color`, so callers still pass one explicitly.
 */
export function Text({ style, children, onClick, testId }: TextProps) {
  const family = useFont()
  const merged = family ? { fontFamily: family, ...style } : style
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

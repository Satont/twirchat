import type { AppSettings } from '@twirchat/shared/types'
import { createContext, useContext } from 'react'

import { chatFontFamily, darkTheme, fontFamily, type Theme } from './theme'

export { resolveTheme } from './theme'

export const ThemeContext = createContext<Theme>(darkTheme)
export const FontContext = createContext<string | undefined>('Inter')
export const ChatFontContext = createContext<string | undefined>('Inter')

export function useTheme(): Theme {
  return useContext(ThemeContext)
}

export function useFont(): string | undefined {
  return useContext(FontContext)
}

export function useChatFont(): string | undefined {
  return useContext(ChatFontContext)
}

export function resolveFont(settings: AppSettings | null): string | undefined {
  return fontFamily(settings?.fontFamily ?? 'inter')
}

export function resolveChatFont(settings: AppSettings | null): string | undefined {
  return chatFontFamily(settings?.chatFontFamily, settings?.fontFamily ?? 'inter')
}

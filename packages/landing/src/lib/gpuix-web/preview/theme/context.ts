import { APP_FONT_SIZE_DEFAULT, type AppSettings } from '@twirchat/shared/types'
import { createContext, useContext } from 'react'

import { darkTheme } from './consts'
import type { Theme } from './types'
import { chatFontFamily, clampAppFontSize, fontFamily } from './utils'

export { resolveTheme } from './utils'

export const ThemeContext = createContext<Theme>(darkTheme)
export const FontContext = createContext<string | undefined>('Inter')
export const AppFontSizeContext = createContext<number>(APP_FONT_SIZE_DEFAULT)
export const ChatFontContext = createContext<string | undefined>('Inter')

export function useTheme(): Theme {
  return useContext(ThemeContext)
}

export function useFont(): string | undefined {
  return useContext(FontContext)
}

export function useAppFontSize(): number {
  return useContext(AppFontSizeContext)
}

export function useChatFont(): string | undefined {
  return useContext(ChatFontContext)
}

export function resolveFont(settings: AppSettings | null): string | undefined {
  return fontFamily(settings?.fontFamily ?? 'inter')
}

export function resolveAppFontSize(settings: AppSettings | null): number {
  return clampAppFontSize(settings?.appFontSize)
}

export function resolveChatFont(settings: AppSettings | null): string | undefined {
  return chatFontFamily(settings?.chatFontFamily, settings?.fontFamily ?? 'inter')
}

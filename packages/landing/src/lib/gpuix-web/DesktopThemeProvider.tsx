import { ThemeContext, darkTheme, type Theme } from '@twirchat/desktop/preview'
import type { ReactNode } from 'react'

interface DesktopThemeProviderProps {
  theme?: Theme
  children: ReactNode
}

export function DesktopThemeProvider({ theme = darkTheme, children }: DesktopThemeProviderProps) {
  return <ThemeContext.Provider value={theme}>{children}</ThemeContext.Provider>
}

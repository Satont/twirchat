import type { ReactNode } from 'react'

import { darkTheme, type Theme } from './preview/theme'
import { ThemeContext } from './preview/theme/context'

interface DesktopThemeProviderProps {
  theme?: Theme
  children: ReactNode
}

export function DesktopThemeProvider({ theme = darkTheme, children }: DesktopThemeProviderProps) {
  return <ThemeContext.Provider value={theme}>{children}</ThemeContext.Provider>
}

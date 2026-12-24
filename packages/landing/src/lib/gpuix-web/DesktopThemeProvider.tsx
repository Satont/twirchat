import { darkTheme } from '@desktop-gpuix/theme'
import type { Theme } from '@desktop-gpuix/theme'
import { ThemeContext } from '@desktop-gpuix/theme/context'
import type { ReactNode } from 'react'

interface DesktopThemeProviderProps {
  theme?: Theme
  children: ReactNode
}

export function DesktopThemeProvider({ theme = darkTheme, children }: DesktopThemeProviderProps) {
  return <ThemeContext.Provider value={theme}>{children}</ThemeContext.Provider>
}

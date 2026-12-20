import { useGpuixRequired } from '@gpuix/react'
import { createContext, useContext, useEffect, useState, type ReactNode } from 'react'

import {
  observeWindowMode,
  readWindowMode,
  type WindowBoundsMode,
} from '../../services/window-mode'

const WindowModeContext = createContext<WindowBoundsMode>('windowed')

export function WindowModeProvider({ children }: { children: ReactNode }) {
  const renderer = useGpuixRequired()
  const [mode, setMode] = useState<WindowBoundsMode>(() => readWindowMode(renderer))
  useEffect(() => observeWindowMode(renderer, setMode), [renderer])
  return <WindowModeContext.Provider value={mode}>{children}</WindowModeContext.Provider>
}

export const useWindowMode = (): WindowBoundsMode => useContext(WindowModeContext)

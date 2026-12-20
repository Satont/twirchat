import { TooltipProvider, createRenderer, createRoot, startFrameLoop } from '@gpuix/react'
import { DEFAULT_SETTINGS } from '@twirchat/shared/types'
import type { AppSettings } from '@twirchat/shared/types'

import { t } from '../i18n'
import { setLanguage } from '../i18n/language'
import { usesTransparentNativeTitlebar } from '../services/window-chrome'
import type { DesktopWindowDescriptor } from '../services/window-session'
import type { ChildWindowRequest } from './child-window'
import { ChatImageWindow } from './components/ChatImagePreview'
import { registerBundledFonts } from './fonts'
import { initializeManagedRenderer } from './managed-renderer'
import { nativeWindow } from './native-window'
import type { NativeWindowOptions } from './native-window'
import { settingsStore } from './state/app'
import { DesktopWindowsContext } from './state/desktop-windows'
import type { DesktopWindows } from './state/desktop-windows'
import { WindowModeProvider } from './state/window-mode'

function noopAsync(): Promise<void> {
  return Promise.resolve()
}

function parseTheme(value: string): AppSettings['theme'] | null {
  switch (value) {
    case 'dark':
    case 'light':
    case 'midnight':
    case 'ocean':
    case 'forest':
    case 'ember':
    case 'rose':
    case 'paper':
    case 'new-year':
    case 'aura':
    case 'ayu':
    case 'carbonfox':
    case 'cobalt2':
    case 'cursor':
    case 'dracula':
    case 'everforest':
    case 'flexoki':
    case 'catppuccin':
    case 'catppuccin-frappe':
    case 'catppuccin-macchiato':
    case 'github':
    case 'gruvbox':
    case 'kanagawa':
    case 'material':
    case 'matrix':
    case 'mercury':
    case 'monokai':
    case 'nightowl':
    case 'nord':
    case 'one-dark':
    case 'opencode':
    case 'orng':
    case 'lucent-orng':
    case 'osaka-jade':
    case 'palenight':
    case 'rosepine':
    case 'solarized':
    case 'synthwave84':
    case 'tokyonight':
    case 'vercel':
    case 'vesper':
    case 'zenburn':
    case 'custom':
      return value
    default:
      return null
  }
}

function parseCustomPalette(value: unknown): AppSettings['customPalette'] {
  if (typeof value !== 'object' || value === null) return undefined
  const background = 'background' in value ? value.background : undefined
  const surface = 'surface' in value ? value.surface : undefined
  const text = 'text' in value ? value.text : undefined
  const muted = 'muted' in value ? value.muted : undefined
  const accent = 'accent' in value ? value.accent : undefined
  if (
    typeof background === 'string' &&
    typeof surface === 'string' &&
    typeof text === 'string' &&
    typeof muted === 'string' &&
    typeof accent === 'string'
  ) {
    return { background, surface, text, muted, accent }
  }
  return undefined
}

function applyChildWindowSettings(request: ChildWindowRequest): void {
  setLanguage(request.settings.language)
  const theme = parseTheme(request.settings.theme)
  if (!theme) return
  settingsStore.set({
    ...DEFAULT_SETTINGS,
    language: request.settings.language,
    theme,
    customPalette: parseCustomPalette(request.settings.customPalette),
  })
}

export async function runChildWindow(request: ChildWindowRequest): Promise<void> {
  if (request.kind !== 'image') return

  applyChildWindowSettings(request)

  const renderer = createRenderer()
  const native = nativeWindow(renderer)
  const title = t('chat.imagePreview.title')
  const options: NativeWindowOptions = {
    title,
    appName: 'TwirChat',
    appId:
      process.env.TWIRCHAT_GUI_QA === '1' ? process.env.TWIRCHAT_QA_APP_ID : 'dev.twirchat.app',
    width: 900,
    height: 720,
    minWidth: 320,
    minHeight: 240,
    kind: 'normal',
    titlebarTransparent: usesTransparentNativeTitlebar(),
    focus: process.env.GPUIX_BACKGROUND !== '1',
  }

  initializeManagedRenderer(renderer, options)
  registerBundledFonts(renderer)

  const root = createRoot(renderer, {
    keyboardFocusDim: false,
  })
  const descriptor: DesktopWindowDescriptor = {
    id: `child:${request.kind}:${Date.now()}`,
    kind: 'image',
    title,
    src: request.src,
  }

  const controls: DesktopWindows = {
    descriptor,
    pinned: false,
    setPinned() {},
    openChat: () => Promise.resolve(''),
    openUser: () => Promise.resolve(''),
    openImage: () => Promise.resolve(''),
    close: async () => {
      native.closeWindow()
    },
    quit: async () => {
      native.closeWindow()
    },
    toggleOverlayInertia: noopAsync,
  }

  root.render(
    <DesktopWindowsContext.Provider value={controls}>
      <WindowModeProvider>
        <TooltipProvider>{<ChatImageWindow src={request.src} />}</TooltipProvider>
      </WindowModeProvider>
    </DesktopWindowsContext.Provider>,
  )

  startFrameLoop(renderer, {
    onTerminated: () => {
      try {
        root.unmount()
      } catch {}
      process.exit(0)
    },
  })
}

import { TooltipProvider, createRenderer, createRoot, startFrameLoop } from '@gpuix/react'

import { t } from '../i18n'
import type { ChildWindowRequest } from './child-window'
import { ChatImageWindow } from './components/ChatImagePreview'
import { registerBundledFonts } from './fonts'
import { initializeManagedRenderer } from './managed-renderer'
import { nativeWindow } from './native-window'
import { DesktopWindowsContext, type DesktopWindows } from './state/desktop-windows'

function noopAsync(): Promise<void> {
  return Promise.resolve()
}

export async function runChildWindow(request: ChildWindowRequest): Promise<void> {
  if (request.kind !== 'image') return

  const renderer = createRenderer()
  const native = nativeWindow(renderer)
  const options = {
    title: t('chat.imagePreview.title'),
    appName: 'TwirChat',
    appId:
      process.env.TWIRCHAT_GUI_QA === '1' ? process.env.TWIRCHAT_QA_APP_ID : 'dev.twirchat.app',
    width: 900,
    height: 720,
    minWidth: 320,
    minHeight: 240,
    kind: 'normal' as const,
    focus: process.env.GPUIX_BACKGROUND !== '1',
  }

  initializeManagedRenderer(renderer, options)
  registerBundledFonts(renderer)

  const root = createRoot(renderer, {
    keyboardFocusDim: false,
  })
  const descriptor = {
    id: `child:${request.kind}:${Date.now()}`,
    kind: 'image' as const,
    title: options.title,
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
      <TooltipProvider>{<ChatImageWindow src={request.src} />}</TooltipProvider>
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

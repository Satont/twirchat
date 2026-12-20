import type { NativeRenderer, WindowOptions } from '@gpuix/react'

import { GPUIX_NATIVE_API_VERSION } from '../services/native-runtime'
import type { NativeWindowBounds } from '../services/window-session'
import type { WindowVisibility } from './state/window-visibility'

export type NativePaintedElementBounds = Pick<NativeWindowBounds, 'x' | 'y' | 'width' | 'height'>

export type NativeImagePaste =
  | { mimeType: string; bytes: Uint8Array<ArrayBuffer> }
  | { paths: string[] }
  | { error: string }

export type NativeWindowControlArea = 'drag' | 'min' | 'max' | 'close'

export type NativeTextAction =
  | 'undo'
  | 'redo'
  | 'selectAll'
  | 'selectWord'
  | 'copy'
  | 'cut'
  | 'paste'
  | 'cursorToStart'
  | 'cursorToEnd'
  | 'selectToStart'
  | 'selectToEnd'
export interface NativeWindowControls {
  getTwirNativeApiVersion(): number
  closeWindow(): void
  isWindowOpen(): boolean
  isWindowActive(): boolean
  getWindowVisibility(): WindowVisibility
  configureTray(enabled: boolean, notifications: boolean): Promise<void>
  notifyFromTray(title: string, body: string): Promise<boolean>
  takeTrayEvents(): string[]
  setHotkeyPlan(json: string): void
  getPaintedElementBounds(elementId: number): NativePaintedElementBounds | null
  getWindowBounds(): NativeWindowBounds | null
  getWindowPlacement(): NativeWindowBounds | null
  getWindowCapabilities(): { position: boolean; clickThrough: boolean }
  setWindowBounds(bounds: Partial<NativeWindowBounds>): Promise<void>
  setClickThrough(enabled: boolean): Promise<void>
  runTextInputAction(action: NativeTextAction): Promise<boolean>
  setImagePasteHandler(
    elementId: number,
    callback: ((paste: NativeImagePaste) => void) | null,
  ): void
  setWindowControlArea(elementId: number, area: NativeWindowControlArea | null): void
  insertTextInEditor(elementId: number, text: string): Promise<boolean>
}
export type NativeWindowOptions = WindowOptions & {
  x?: number
  y?: number
  maximized?: boolean
  displayUuid?: string
  kind?: 'normal' | 'floating' | 'popup'
}
const nativeControlMethods: (keyof NativeWindowControls)[] = [
  'getTwirNativeApiVersion',
  'closeWindow',
  'isWindowOpen',
  'isWindowActive',
  'getWindowVisibility',
  'configureTray',
  'notifyFromTray',
  'takeTrayEvents',
  'setHotkeyPlan',
  'getPaintedElementBounds',
  'getWindowBounds',
  'getWindowPlacement',
  'getWindowCapabilities',
  'setWindowBounds',
  'setClickThrough',
  'runTextInputAction',
  'setImagePasteHandler',
  'setWindowControlArea',
  'insertTextInEditor',
]

export function hasNativeControls(renderer: object): renderer is NativeWindowControls {
  if (!nativeControlMethods.every((name) => typeof Reflect.get(renderer, name) === 'function'))
    return false
  const version: unknown = Reflect.get(renderer, 'getTwirNativeApiVersion')
  return (
    typeof version === 'function' &&
    Reflect.apply(version, renderer, []) === GPUIX_NATIVE_API_VERSION
  )
}

export function nativeWindow<T extends NativeRenderer>(renderer: T): T & NativeWindowControls {
  if (!hasNativeControls(renderer))
    throw new Error(
      'The loaded GPUIX runtime does not support TwirChat windows. Rebuild the native runtime.',
    )
  return renderer
}

import { useGpuixRequired, type PublicInstance, type StyleDesc } from '@gpuix/react'
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'

import { resolveWindowChromeStyle } from '../../services/window-chrome'
import { runUiTask } from '../hooks/run-ui-task'
import { useT } from '../hooks/use-translation'
import { hasNativeControls, type NativeWindowControlArea } from '../native-window'
import { useDesktopWindows } from '../state/desktop-windows'
import { useStoreSelector } from '../state/use-store'
import { windowActivityStore } from '../state/window-activity'
import { useWindowMode } from '../state/window-mode'
import { useWindowScope } from '../state/window-scope'
import { useTheme } from '../theme/context'
import { Icon, type IconName } from './ui/Icons/Icon'
import { Text } from './ui/Texts/Text'

export const WINDOWS_CAPTION_BUTTON_WIDTH = 46
export const WINDOWS_HEADER_CONTROL_HEIGHT = 36
export const WINDOWS_TITLEBAR_HEIGHT = 34
export const WINDOWS_CLOSE_HOVER_BG = '#c42b1c'
export const WINDOWS_CLOSE_ACTIVE_BG = '#b32619'

interface WindowCaptionButtonProps {
  testId: string
  area: Exclude<NativeWindowControlArea, 'drag'>
  icon: IconName
  label: string
  height: number
  danger?: boolean
  windowActive: boolean
  onActivate: () => void
}

interface WindowDragRegionProps {
  testId?: string
  style?: StyleDesc
  children?: ReactNode
}

interface WindowTitleBarProps {
  title: string
  testId?: string
}

/** Binds a GPUI native window control hit-test area to a mounted host element. */
export function useWindowControlArea(
  area: NativeWindowControlArea | null,
): (element: PublicInstance | null) => void {
  const renderer = useGpuixRequired()
  const elementId = useRef<number | null>(null)
  const currentArea = useRef<NativeWindowControlArea | null>(area)
  currentArea.current = area

  const applyArea = useCallback(
    (id: number, nextArea: NativeWindowControlArea | null) => {
      if (hasNativeControls(renderer)) renderer.setWindowControlArea(id, nextArea)
    },
    [renderer],
  )

  useEffect(() => {
    const id = elementId.current
    if (id !== null) applyArea(id, area)
  }, [applyArea, area])

  useEffect(
    () => () => {
      const id = elementId.current
      elementId.current = null
      if (id !== null) applyArea(id, null)
    },
    [applyArea],
  )

  return useCallback(
    (element: PublicInstance | null) => {
      const nextId = element?.id ?? null
      const previousId = elementId.current
      if (previousId === nextId) return
      if (previousId !== null) applyArea(previousId, null)
      elementId.current = nextId
      if (nextId !== null && currentArea.current !== null) applyArea(nextId, currentArea.current)
    },
    [applyArea],
  )
}

export function useWindowsCustomChrome(): boolean {
  const mode = useWindowMode()
  return resolveWindowChromeStyle() === 'windows' && mode !== 'fullscreen'
}

export function WindowDragRegion({ testId, style, children }: WindowDragRegionProps) {
  const active = useWindowsCustomChrome()
  const ref = useWindowControlArea(active ? 'drag' : null)
  return (
    <div
      ref={ref}
      testId={testId}
      style={{
        userSelect: 'none',
        ...style,
      }}
    >
      {children}
    </div>
  )
}

function WindowCaptionButton({
  testId,
  area,
  icon,
  label,
  height,
  danger = false,
  windowActive,
  onActivate,
}: WindowCaptionButtonProps) {
  const theme = useTheme()
  const [hovered, setHovered] = useState(false)
  const ref = useWindowControlArea(area)
  const isNativeWindows = process.platform === 'win32'
  const pressedBg = danger
    ? WINDOWS_CLOSE_ACTIVE_BG
    : theme.isLight
      ? 'rgba(0, 0, 0, 0.12)'
      : 'rgba(255, 255, 255, 0.14)'
  const hoverBg = danger ? WINDOWS_CLOSE_HOVER_BG : theme.fillHover
  const iconColor = danger && hovered ? '#ffffff' : hovered ? theme.text : theme.text2

  return (
    <div
      ref={ref}
      testId={testId}
      role="button"
      aria-label={label}
      tabIndex={0}
      onClick={isNativeWindows ? undefined : onActivate}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onKeyDown={(event) => {
        if (event.key === 'enter' || event.key === 'space') {
          event.preventDefault()
          onActivate()
        }
      }}
      style={{
        display: 'flex',
        flexShrink: 0,
        alignItems: 'center',
        justifyContent: 'center',
        width: WINDOWS_CAPTION_BUTTON_WIDTH,
        height,
        cursor: 'default',
        opacity: hovered || windowActive ? 1 : 0.55,
        hover: { backgroundColor: hoverBg },
        active: { backgroundColor: pressedBg },
        focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
      }}
    >
      <Icon name={icon} size={10} color={iconColor} />
    </div>
  )
}

export function WindowsWindowControls({
  height = WINDOWS_HEADER_CONTROL_HEIGHT,
}: {
  height?: number
}) {
  const active = useWindowsCustomChrome()
  const mode = useWindowMode()
  const renderer = useGpuixRequired()
  const windows = useDesktopWindows()
  const scope = useWindowScope()
  const { t } = useT()
  const windowActive = useStoreSelector(
    windowActivityStore,
    (entries) => entries.get(scope)?.active ?? true,
  )

  if (!active) return null

  const maximized = mode === 'maximized'
  const minimize = () => {
    renderer.minimizeWindow?.()
  }
  const toggleMaximize = () => {
    renderer.zoomWindow?.()
  }
  const close = () => {
    if (windows) runUiTask(windows.close())
    else if (hasNativeControls(renderer)) renderer.closeWindow()
  }

  return (
    <div
      testId="windows-window-controls"
      style={{
        display: 'flex',
        flexDirection: 'row',
        flexShrink: 0,
        alignItems: 'stretch',
        height,
        userSelect: 'none',
      }}
    >
      <WindowCaptionButton
        testId="window-control-minimize"
        area="min"
        icon="windowMinimize"
        label={t('app.window.minimize')}
        height={height}
        windowActive={windowActive}
        onActivate={minimize}
      />
      <WindowCaptionButton
        testId={maximized ? 'window-control-restore' : 'window-control-maximize'}
        area="max"
        icon={maximized ? 'windowRestore' : 'windowMaximize'}
        label={maximized ? t('app.window.restore') : t('app.window.maximize')}
        height={height}
        windowActive={windowActive}
        onActivate={toggleMaximize}
      />
      <WindowCaptionButton
        testId="window-control-close"
        area="close"
        icon="windowClose"
        label={t('app.window.close')}
        height={height}
        danger
        windowActive={windowActive}
        onActivate={close}
      />
    </div>
  )
}

/** Sleek themed Windows titlebar for secondary windows (popout chat, user card, image viewer). */
export function WindowTitleBar({ title, testId = 'window-titlebar' }: WindowTitleBarProps) {
  const active = useWindowsCustomChrome()
  const theme = useTheme()
  const scope = useWindowScope()
  const windowActive = useStoreSelector(
    windowActivityStore,
    (entries) => entries.get(scope)?.active ?? true,
  )

  if (!active) return null

  return (
    <div
      testId={testId}
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        flexShrink: 0,
        width: '100%',
        height: WINDOWS_TITLEBAR_HEIGHT,
        backgroundColor: theme.navBg,
        borderBottomWidth: 1,
        borderColor: theme.border,
        userSelect: 'none',
      }}
    >
      <WindowDragRegion
        testId={`${testId}-drag`}
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          flexGrow: 1,
          minWidth: 0,
          height: '100%',
          gap: 8,
          paddingLeft: 10,
          paddingRight: 8,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexShrink: 0,
            alignItems: 'center',
            justifyContent: 'center',
            width: 16,
            height: 16,
            borderRadius: 4,
            backgroundColor: theme.accent.deep,
            opacity: windowActive ? 1 : 0.7,
          }}
        >
          <Text
            style={{
              fontSize: 10,
              fontWeight: 700,
              lineHeight: 12,
              color: theme.accent.onDeep,
            }}
          >
            T
          </Text>
        </div>
        <Text
          testId={`${testId}-title`}
          style={{
            fontSize: 12,
            fontWeight: 600,
            color: windowActive ? theme.text : theme.text2,
            minWidth: 0,
            flexShrink: 1,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {title}
        </Text>
      </WindowDragRegion>
      <WindowsWindowControls height={WINDOWS_TITLEBAR_HEIGHT} />
    </div>
  )
}

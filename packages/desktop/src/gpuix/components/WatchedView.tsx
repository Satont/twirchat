import { useGpuixRequired, type PublicInstance } from '@gpuix/react'
/**
 * Watched channel tab content — recursive split layout (port of
 * WatchedChannelsView.vue + SplitNode.vue + PanelNode.vue).
 *
 * Dividers and pane docking use the last painted native element bounds.
 * Captured pointer events continue outside the original drag handle.
 */
import type { LayoutNode, PanelNode, SplitNode } from '@twirchat/shared/types'
import { createContext, useContext, useEffect, useMemo, useRef, useState } from 'react'

import { layoutChannelNames, panelWatchedSources } from '../../views/main/utils/layout-tree'
import { isPluginWatchedChannel } from '../../watched-channels/plugin-channel-types'
import { useBackend } from '../backend-context'
import { runUiTask } from '../hooks/run-ui-task'
import { useDragCancellation, useDragMotion } from '../hooks/use-drag-motion'
import { useT } from '../hooks/use-translation'
import { parseHotkeyChoice } from '../hotkey-bindings'
import { dockSideAt, resizedPair, type DockSide } from '../layout-operations'
import { nativeWindow, type NativePaintedElementBounds } from '../native-window'
import { useHotkeyContext, useHotkeyRoute } from '../state/action-bindings'
import { setActivePane, activePaneByWindowStore } from '../state/active-pane'
import {
  activeWatchedTabStore,
  showNotice,
  tabChannelNamesStore,
  watchedChannelsStore,
} from '../state/app'
import { chatTabsStore } from '../state/chat-tabs'
import { focusComposerForPane } from '../state/composer-focus'
import { useDesktopWindows } from '../state/desktop-windows'
import { setHomePluginChannel } from '../state/home-plugin-channels'
import {
  assignChannel,
  loadLayout,
  removePanel,
  restoreHomePanel,
  splitPanel,
  updateSplitFlexes,
  dockLayoutPanel,
  registerLayoutPanelFocus,
  rememberLayoutPanelFocus,
  focusLayoutPanel,
  setPanelSources,
} from '../state/layout'
import { allPanels, layoutRevisionStore, layoutStore } from '../state/layout-state'
import { useStore, useStoreSelector } from '../state/use-store'
import { useWindowScope } from '../state/window-scope'
import { useTheme } from '../theme/context'
import { AddChannelForm } from './AddChannelForm'
import { ChatView } from './ChatView'
import { FeedSourcesModal } from './FeedSourcesModal'
import { PluginChatPane } from './PluginChatPane'
import { ActionButton } from './ui/Forms/Form'
import { Icon } from './ui/Icons/Icon'
import { StreamerModeIndicator } from './ui/Indicators/StreamerModeIndicator'
import { Text } from './ui/Texts/Text'

interface DockPreview {
  sourceId: string
  targetId: string
  side: DockSide
  bounds: NativePaintedElementBounds
}
interface PaneDragContextValue {
  elements: Map<string, number>
  preview: DockPreview | null
  move(sourceId: string, x: number, y: number): void
  finish(): void
  cancel(): void
}
const PaneDragContext = createContext<PaneDragContextValue | null>(null)

const PaneControlsContext = createContext<{
  goToPlatforms?: () => void
  editFeed: (panelId: string) => void
} | null>(null)

export function WatchedView({
  tabId,
  onGoToPlatforms,
}: {
  tabId: string
  onGoToPlatforms?: () => void
}) {
  const backend = useBackend()
  const theme = useTheme()
  const { t } = useT()
  const layouts = useStore(layoutStore)
  const layoutRevision = useStore(layoutRevisionStore)
  const watchedChannels = useStore(watchedChannelsStore)
  const renderer = useGpuixRequired()
  const native = nativeWindow(renderer)
  const elements = useMemo(() => new Map<string, number>(), [])
  const [feedEditor, setFeedEditor] = useState<{ tabId: string; panelId: string } | null>(null)
  const controls = useMemo(
    () => ({
      goToPlatforms: onGoToPlatforms,
      editFeed: (panelId: string) => setFeedEditor({ tabId, panelId }),
    }),
    [onGoToPlatforms, tabId],
  )
  const [preview, setPreview] = useState<DockPreview | null>(null)
  const previewRef = useRef<DockPreview | null>(null)
  const dragContext: PaneDragContextValue = {
    elements,
    preview,
    move(sourceId, x, y) {
      let next: DockPreview | null = null
      for (const [targetId, elementId] of elements) {
        if (targetId === sourceId) continue
        const bounds = native.getPaintedElementBounds(elementId)
        if (
          bounds &&
          x >= bounds.x &&
          y >= bounds.y &&
          x < bounds.x + bounds.width &&
          y < bounds.y + bounds.height
        ) {
          next = { sourceId, targetId, side: dockSideAt(bounds, x, y), bounds }
          break
        }
      }
      if (
        next?.targetId === previewRef.current?.targetId &&
        next?.side === previewRef.current?.side &&
        next?.bounds.width === previewRef.current?.bounds.width &&
        next?.bounds.height === previewRef.current?.bounds.height
      )
        return
      previewRef.current = next
      setPreview(next)
    },
    finish() {
      const drop = previewRef.current
      previewRef.current = null
      setPreview(null)
      if (drop)
        void dockLayoutPanel(backend, tabId, drop.sourceId, drop.targetId, drop.side).catch(
          (error) => showNotice('error', String(error)),
        )
    },
    cancel() {
      previewRef.current = null
      setPreview(null)
    },
  }

  const state = layouts.get(tabId)

  useEffect(() => {
    runUiTask(loadLayout(backend, tabId))
  }, [backend, tabId])

  // Publish the tab's channel names for the tab bar label.
  const layout = state?.layout ?? null
  if (feedEditor && feedEditor.tabId !== tabId) setFeedEditor(null)
  useEffect(() => {
    if (!layout) return
    const names = layoutChannelNames(layout, watchedChannels)
    tabChannelNamesStore.modify((current) => {
      const previous = current.get(tabId)
      if (
        previous?.length === names.length &&
        previous.every((name, index) => name === names[index])
      )
        return current
      const next = new Map(current)
      if (names.length) next.set(tabId, names)
      else next.delete(tabId)
      return next
    })
  }, [layout, watchedChannels, tabId])

  if (!state || (state.isLoading && !layout)) {
    return (
      <Centered>
        <Text style={{ color: theme.text2, fontSize: 13 }}>{t('app.watched.loadingLayout')}</Text>
      </Centered>
    )
  }
  if (state.error && !layout) {
    return (
      <Centered>
        <Text style={{ color: '#ef4444', fontSize: 13 }}>
          {t('app.watched.error', { error: state.error })}
        </Text>
      </Centered>
    )
  }
  if (!layout) {
    return (
      <Centered>
        <Text style={{ color: theme.text2, fontSize: 13 }}>{t('app.watched.noLayout')}</Text>
      </Centered>
    )
  }

  const editingPanel = feedEditor
    ? allPanels(layout).find((panel) => panel.id === feedEditor.panelId)
    : undefined
  return (
    <PaneControlsContext.Provider value={controls}>
      <PaneDragContext.Provider value={dragContext}>
        <div
          style={{
            width: '100%',
            height: '100%',
            overflow: 'hidden',
            display: 'flex',
            flexDirection: 'column',
          }}
        >
          {state.error ? (
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                flexDirection: 'row',
                gap: 8,
                padding: 8,
                backgroundColor: theme.surface,
              }}
            >
              <Text style={{ fontSize: 12, color: theme.dangerText, flexGrow: 1 }}>
                {state.error}
              </Text>
              <Text
                onClick={() =>
                  void loadLayout(backend, tabId).catch((error) =>
                    showNotice('error', String(error)),
                  )
                }
                style={{ fontSize: 12, color: theme.link, cursor: 'pointer' }}
              >
                {t('app.watched.retry')}
              </Text>
            </div>
          ) : null}
          {/* Keyed by the layout revision: a full remount of the pane tree after
          split/remove/assign works around GPUI occasionally not painting a
          freshly mounted subtree inside an already painted tree. */}
          <div style={{ flexGrow: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
            <SplitNodeView key={`${tabId}:${layoutRevision}`} node={layout.root} tabId={tabId} />
          </div>
        </div>
      </PaneDragContext.Provider>
      {editingPanel ? (
        <FeedSourcesModal
          key={editingPanel.id}
          initialSources={panelWatchedSources(editingPanel.content)}
          editing={editingPanel.content.type === 'feed'}
          onSave={(sources) => setPanelSources(backend, tabId, editingPanel.id, sources)}
          onClose={() => setFeedEditor(null)}
        />
      ) : null}
    </PaneControlsContext.Provider>
  )
}

function Centered({ children }: { children: React.ReactNode }) {
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        height: '100%',
      }}
    >
      {children}
    </div>
  )
}

// ── Split node (recursive) ───────────────────────────────────────────────────

function SplitNodeView({ node, tabId }: { node: LayoutNode; tabId: string }) {
  if (node.type === 'panel') {
    return <PanelView panel={node} tabId={tabId} />
  }
  return <SplitContainer split={node} tabId={tabId} />
}

function SplitContainer({ split, tabId }: { split: SplitNode; tabId: string }) {
  const backend = useBackend()
  const horizontal = split.direction === 'horizontal' // rows stacked vertically
  const [flexes, setFlexes] = useState<number[]>(() => split.children.map((c) => c.flex))
  const flexesRef = useRef(flexes)
  const renderer = useGpuixRequired()
  const native = nativeWindow(renderer)
  const childElements = useRef(new Map<string, number>())
  const drag = useRef<{ start: number[]; pixels: number } | null>(null)

  // Keep local flexes in sync when the layout reloads (split/assign/etc.).
  useEffect(() => {
    const next = split.children.map((c) => c.flex)
    flexesRef.current = next
    setFlexes((current) =>
      current.length === next.length && current.every((flex, index) => flex === next[index])
        ? current
        : next,
    )
  }, [split.children])

  const persist = (next: number[]) => updateSplitFlexes(backend, tabId, split.id, next)

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: horizontal ? 'column' : 'row',
        width: '100%',
        height: '100%',
        minWidth: 0,
        minHeight: 0,
      }}
    >
      {split.children.flatMap((child, index) => {
        const pieces: React.ReactNode[] = [
          <div
            key={child.id}
            ref={(element) => {
              if (element) childElements.current.set(child.id, element.id)
              else childElements.current.delete(child.id)
            }}
            style={{
              flexGrow: flexes[index] ?? child.flex,
              flexShrink: 1,
              flexBasis: 0,
              minWidth: 0,
              minHeight: 0,
              display: 'flex',
              flexDirection: 'column',
            }}
          >
            <SplitNodeView node={child} tabId={tabId} />
          </div>,
        ]
        if (index < split.children.length - 1) {
          pieces.push(
            <Divider
              key={`divider-${child.id}`}
              id={`${tabId}:${split.id}:${child.id}`}
              horizontal={horizontal}
              onDragStart={() => {
                const firstId = childElements.current.get(child.id)
                const nextChild = split.children[index + 1]
                const secondId = nextChild ? childElements.current.get(nextChild.id) : undefined
                const first = firstId === undefined ? null : native.getPaintedElementBounds(firstId)
                const second =
                  secondId === undefined ? null : native.getPaintedElementBounds(secondId)
                if (!first || !second) return false
                drag.current = {
                  start: [...flexesRef.current],
                  pixels: horizontal ? first.height + second.height : first.width + second.width,
                }
                return true
              }}
              onDrag={(deltaPx) => {
                if (!drag.current) return
                const next = resizedPair(drag.current.start, index, deltaPx, drag.current.pixels)
                if (next.every((flex, flexIndex) => flex === flexesRef.current[flexIndex])) return
                flexesRef.current = next
                setFlexes(next)
              }}
              onDragEnd={() => {
                const current = drag.current
                drag.current = null
                if (
                  current &&
                  current.start.some((flex, flexIndex) => flex !== flexesRef.current[flexIndex])
                )
                  persist(flexesRef.current)
              }}
              onDragCancel={() => {
                if (drag.current) {
                  flexesRef.current = drag.current.start
                  setFlexes(drag.current.start)
                }
                drag.current = null
              }}
            />,
          )
        }
        return pieces
      })}
    </div>
  )
}

function Divider({
  id,
  horizontal,
  onDragStart,
  onDrag,
  onDragEnd,
  onDragCancel,
}: {
  id: string
  /** true = divider between vertically stacked rows (drag moves in Y). */
  horizontal: boolean
  onDragStart: () => boolean
  onDrag: (deltaPx: number) => void
  onDragEnd: () => void
  onDragCancel: () => void
}) {
  const theme = useTheme()
  const renderer = useGpuixRequired()
  const native = nativeWindow(renderer)
  const [active, setActive] = useState(false)
  const dragState = useRef<{ x: number; y: number } | null>(null)
  const motion = useDragMotion(({ x, y }) => {
    const start = dragState.current
    if (!start) return
    onDrag(horizontal ? y - start.y : x - start.x)
  })
  const cancelDrag = () => {
    motion.cancel()
    if (!dragState.current) return
    dragState.current = null
    setActive(false)
    onDragCancel()
  }
  useDragCancellation(active, `divider-drag:${id}`, cancelDrag)
  const hoverColor = theme.accent.primary

  return (
    <div
      testId="pane-divider"
      tabIndex={0}
      onKeyDown={(event) => {
        if (event.key === 'escape' && dragState.current) {
          cancelDrag()
          event.preventDefault()
          return
        }
        const previous = horizontal ? 'up' : 'left'
        const next = horizontal ? 'down' : 'right'
        if (event.key === previous || event.key === next) {
          event.preventDefault()
          cancelDrag()
          if (!onDragStart()) return
          onDrag((event.key === previous ? -1 : 1) * (event.modifiers?.shift ? 1 : 10))
          onDragEnd()
        }
      }}
      onMouseDown={(event) => {
        if (event.button !== 0) return
        cancelDrag()
        if (!onDragStart()) return
        dragState.current = { x: event.x ?? 0, y: event.y ?? 0 }
        setActive(true)
      }}
      onMouseMove={(event) => {
        if (!dragState.current) return
        if (event.pressedButton !== 0) {
          cancelDrag()
          return
        }
        motion.schedule({ x: event.x ?? dragState.current.x, y: event.y ?? dragState.current.y })
      }}
      onMouseUp={(event) => {
        if (event.button !== 0 || !dragState.current) return
        const point = { x: event.x ?? dragState.current.x, y: event.y ?? dragState.current.y }
        const window = native.getWindowBounds()
        if (
          window &&
          (point.x < 0 || point.y < 0 || point.x >= window.width || point.y >= window.height)
        ) {
          cancelDrag()
          return
        }
        motion.schedule(point)
        motion.flush()
        dragState.current = null
        setActive(false)
        onDragEnd()
      }}
      style={{
        width: horizontal ? '100%' : 4,
        height: horizontal ? 4 : '100%',
        flexShrink: 0,
        backgroundColor: active ? hoverColor : theme.border,
        cursor: horizontal ? 'row-resize' : 'col-resize',
        hover: { backgroundColor: hoverColor },
      }}
    />
  )
}

// ── Panel ────────────────────────────────────────────────────────────────────

function PanelView({ panel, tabId }: { panel: PanelNode; tabId: string }) {
  const backend = useBackend()
  const theme = useTheme()
  const { t } = useT()
  const watchedChannels = useStore(watchedChannelsStore)
  const [showAddForm, setShowAddForm] = useState(false)
  const docking = useContext(PaneDragContext)
  const renderer = useGpuixRequired()
  const scope = useWindowScope()
  const controls = useContext(PaneControlsContext)
  const windows = useDesktopWindows()
  const activePane = useStoreSelector(activePaneByWindowStore, (entries) => entries.get(scope))
  const currentLayout = useStoreSelector(layoutStore, (entries) => entries.get(tabId)?.layout)
  const chooserInput = useRef<PublicInstance | null>(null)
  const paneElement = useRef<number | null>(null)
  useEffect(
    () =>
      registerLayoutPanelFocus(
        tabId,
        panel.id,
        () => {
          if (!focusComposerForPane(tabId, panel.id, scope)) {
            const element = chooserInput.current?.id ?? paneElement.current
            if (element !== null) renderer.focusElement?.(element)
          }
          setActivePane({ tabId, paneId: `${tabId}:${panel.id}` }, scope)
        },
        scope,
      ),
    [tabId, panel.id, renderer, scope],
  )
  const dragStart = useRef<{ x: number; y: number } | null>(null)
  const [dragging, setDragging] = useState(false)
  const motion = useDragMotion(({ x, y }) => {
    const start = dragStart.current
    if (start && Math.hypot(x - start.x, y - start.y) >= 5) docking?.move(panel.id, x, y)
  })
  const cancelDrag = () => {
    motion.cancel()
    if (!dragStart.current) return
    dragStart.current = null
    setDragging(false)
    docking?.cancel()
  }
  useDragCancellation(dragging, `pane-drag:${tabId}:${panel.id}`, cancelDrag)
  const registerPane = (element: PublicInstance | null) => {
    paneElement.current = element?.id ?? null
    if (element) docking?.elements.set(panel.id, element.id)
    else docking?.elements.delete(panel.id)
  }
  const dropSide = docking?.preview?.targetId === panel.id ? docking.preview.side : null
  const dropBounds = dropSide ? docking?.preview?.bounds : null

  const isMain = panel.content.type === 'main'
  const isEmpty = panel.content.type === 'empty'
  const channelId = panel.content.type === 'watched' ? panel.content.channelId : null
  const watchedChannel = channelId
    ? (watchedChannels.find((ch) => ch.id === channelId) ?? null)
    : null
  const feedChannels = useMemo(() => {
    if (panel.content.type !== 'feed') return undefined
    const byId = new Map(watchedChannels.map((channel) => [channel.id, channel]))
    return panel.content.sources.flatMap((source) => {
      const channel = byId.get(source.channelId)
      return channel ? [channel] : []
    })
  }, [panel.content, watchedChannels])

  const showForm = isEmpty || showAddForm
  const paneIdentity = `${tabId}:${panel.id}`
  const chooserId = `chooser:${paneIdentity}`
  const activatePane = () => {
    setActivePane({ tabId, paneId: paneIdentity }, scope)
    rememberLayoutPanelFocus(tabId, panel.id, scope)
  }
  const panels = allPanels(currentLayout ?? null)
  const standalone = windows?.descriptor.kind === 'chat' || windows?.descriptor.kind === 'overlay'
  const permanentHome = tabId === 'home' && panels.length === 1 && !standalone
  const closePane = async () => {
    if (
      windows &&
      (windows.descriptor.kind === 'chat' || windows.descriptor.kind === 'overlay') &&
      panels.length === 1
    )
      await windows.close()
    else if (!permanentHome) await removePanel(backend, tabId, panel.id)
  }
  const moveToHome = async (id: string) => {
    if (!standalone && panels.length === 1 && chatTabsStore.get().value.metadata[tabId]?.locked)
      throw new Error(t('app.watched.unlockBeforeMove'))
    if (!layoutStore.get().get('home')?.layout) await loadLayout(backend, 'home')
    const homePanels = allPanels(layoutStore.get().get('home')?.layout ?? null)
    const hasDestination = homePanels.some((candidate) => candidate.content.type === 'main')
    if (!hasDestination && tabId !== 'home') throw new Error(t('app.watched.openCombinedPane'))
    await setHomePluginChannel(backend.api, id, true)
    if (hasDestination) {
      const latest = allPanels(layoutStore.get().get(tabId)?.layout ?? null).find(
        (candidate) => candidate.id === panel.id,
      )
      if (latest?.content.type === 'watched' && latest.content.channelId === id) await closePane()
    } else {
      await restoreHomePanel(backend, panel.id, id)
    }
    if (!standalone) activeWatchedTabStore.set('home')
  }
  const chooserActive =
    showForm && activePane?.tabId === tabId && activePane.paneId === paneIdentity
  const knownActive =
    activePane?.tabId === tabId &&
    panels.some((candidate) => `${tabId}:${candidate.id}` === activePane.paneId)
  const autoFocusChooser = chooserActive || (!knownActive && panels[0]?.id === panel.id)
  useHotkeyContext({
    id: chooserId,
    category: 'split',
    handlers: showForm
      ? {
          delete: permanentHome ? null : closePane,
          changeChannel: () => {
            setShowAddForm(true)
            if (chooserInput.current) renderer.focusElement?.(chooserInput.current.id)
          },
          focus: (args) => {
            focusLayoutPanel(
              backend,
              tabId,
              panel.id,
              parseHotkeyChoice(args[0], ['left', 'right', 'up', 'above', 'down', 'below']),
              scope,
            )
          },
          popupOverlay: windows ? () => windows.openChat(tabId, panel.id, true) : null,
        }
      : {},
  })
  useHotkeyRoute([chooserId, 'window'], chooserActive)

  const canDock = panels.length > 1
  const streamerModeIndicator =
    windows && windows.descriptor.kind !== 'main' && panels[0]?.id === panel.id ? (
      <StreamerModeIndicator />
    ) : null
  const dragGrip = canDock ? (
    <div
      testId={`pane-drag-${panel.id}`}
      tabIndex={0}
      aria-label={t('app.watched.dragPane')}
      onKeyDown={(event) => {
        if (event.key === 'escape') {
          cancelDrag()
          event.preventDefault()
          event.stopPropagation()
        }
      }}
      onMouseDown={(event) => {
        if (event.button !== 0) return
        cancelDrag()
        dragStart.current = { x: event.x ?? 0, y: event.y ?? 0 }
        setDragging(true)
      }}
      onMouseMove={(event) => {
        const start = dragStart.current
        if (!start) return
        if (event.pressedButton !== 0) {
          cancelDrag()
          return
        }
        motion.schedule({ x: event.x ?? start.x, y: event.y ?? start.y })
      }}
      onMouseUp={(event) => {
        if (event.button !== 0 || !dragStart.current) return
        motion.schedule({ x: event.x ?? dragStart.current.x, y: event.y ?? dragStart.current.y })
        motion.flush()
        dragStart.current = null
        setDragging(false)
        docking?.finish()
      }}
      style={{
        height: 24,
        width: 18,
        borderRadius: 4,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        cursor: 'move',
        userSelect: 'none',
        hover: { backgroundColor: theme.fillHover },
        focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: 0 },
      }}
    >
      <Icon name="grip" size={12} color={theme.text2} />
    </div>
  ) : null
  const headerLeading = canDock ? (
    <div
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 2,
        flexShrink: 0,
      }}
    >
      {streamerModeIndicator}
      {dragGrip}
    </div>
  ) : (
    streamerModeIndicator
  )

  return (
    <div
      ref={registerPane}
      testId={`pane-${panel.id}`}
      onMouseDown={() => {
        setActivePane({ tabId, paneId: `${tabId}:${panel.id}` }, scope)
        rememberLayoutPanelFocus(tabId, panel.id, scope)
      }}
      onFocus={() => {
        setActivePane({ tabId, paneId: `${tabId}:${panel.id}` }, scope)
        rememberLayoutPanelFocus(tabId, panel.id, scope)
      }}
      tabIndex={0}
      onKeyDown={(event) => {
        if (!event.modifiers?.ctrl) return
        if (event.key === 'h') {
          runUiTask(
            splitPanel(
              backend,
              tabId,
              panel.id,
              event.modifiers.shift ? 'vertical' : 'horizontal',
              scope,
            ),
          )
        } else if (event.key === 'w' && !isMain) {
          runUiTask(closePane())
        }
      }}
      style={{
        display: 'flex',
        flexDirection: 'column',
        height: '100%',
        width: '100%',
        backgroundColor: theme.windowBackground ? undefined : theme.bg,
        borderWidth: 1,
        borderColor: theme.border,
        overflow: 'hidden',
        position: 'relative',
      }}
    >
      {(showForm || (!isMain && !watchedChannel && !feedChannels)) && headerLeading ? (
        <div style={{ position: 'absolute', top: 6, right: 6 }}>{headerLeading}</div>
      ) : null}
      {/* Absolute content keeps the split layout from measuring the whole chat pane at every
          nesting level; the pane is laid out once at its final size. */}
      <div
        style={{
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          overflow: 'hidden',
          display: 'flex',
          flexDirection: 'column',
        }}
      >
        {showForm ? (
          <div
            style={{
              flexGrow: 1,
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'center',
              padding: 24,
            }}
          >
            <div style={{ maxWidth: 260, width: '100%' }}>
              <AddChannelForm
                inputRef={chooserInput}
                onFocus={activatePane}
                autoFocus={autoFocusChooser}
                cancelable={isEmpty || showAddForm}
                onConfirm={(platform, slug) => {
                  runUiTask(
                    (async () => {
                      try {
                        const existing = watchedChannels.find(
                          (ch) => ch.platform === platform && ch.channelSlug === slug,
                        )
                        const channel =
                          existing ??
                          (await backend.api.addWatchedChannel({ platform, channelSlug: slug }))
                        if (!existing)
                          watchedChannelsStore.set(await backend.api.getWatchedChannels())
                        await assignChannel(backend, tabId, panel.id, channel.id)
                        setShowAddForm(false)
                      } catch (error) {
                        showNotice('error', t('app.watched.assignFailed', { error: String(error) }))
                      }
                    })(),
                  )
                }}
                onCancel={() => {
                  // An empty pane has no channel to fall back to — cancel removes it.
                  if (isEmpty) runUiTask(closePane())
                  else setShowAddForm(false)
                }}
              />
              {isEmpty ? (
                <div style={{ alignSelf: 'flex-start', paddingTop: 12 }}>
                  <ActionButton
                    testId="empty-pane-create-feed"
                    onClick={() => controls?.editFeed(panel.id)}
                    style={{ focusVisible: { outlineWidth: 1, outlineColor: theme.link } }}
                  >
                    {t('app.feed.createTitle')}
                  </ActionButton>
                </div>
              ) : null}
            </div>
          </div>
        ) : isMain ? (
          <ChatView
            headerLeading={headerLeading}
            isMain
            layoutTabId={tabId}
            layoutPanelId={panel.id}
            onChangeChannel={() => setShowAddForm(true)}
            paneId={`${tabId}:${panel.id}`}
            onGoToPlatforms={controls?.goToPlatforms}
            onSplitRight={() => void splitPanel(backend, tabId, panel.id, 'vertical', scope)}
            onClosePanel={() => void closePane()}
          />
        ) : watchedChannel && isPluginWatchedChannel(watchedChannel) ? (
          <PluginChatPane
            key={watchedChannel.id}
            channel={watchedChannel}
            paneId={`${tabId}:${panel.id}`}
            headerLeading={headerLeading}
            onEditFeed={() => controls?.editFeed(panel.id)}
            onSplitRight={() => runUiTask(splitPanel(backend, tabId, panel.id, 'vertical', scope))}
            onChangeChannel={() => setShowAddForm(true)}
            onClosePanel={() => runUiTask(closePane())}
            onMoveToHome={() => moveToHome(watchedChannel.id)}
          />
        ) : watchedChannel || feedChannels ? (
          <ChatView
            headerLeading={headerLeading}
            layoutTabId={tabId}
            layoutPanelId={panel.id}
            paneId={`${tabId}:${panel.id}`}
            watchedChannel={watchedChannel}
            feedChannels={feedChannels}
            onEditFeed={() => controls?.editFeed(panel.id)}
            onSplitRight={() => void splitPanel(backend, tabId, panel.id, 'vertical', scope)}
            onChangeChannel={feedChannels ? undefined : () => setShowAddForm(true)}
            onClosePanel={() => void closePane()}
          />
        ) : null}
      </div>
      {dropSide ? (
        <div
          style={{
            position: 'absolute',
            pointerEvents: 'none',
            borderWidth: 2,
            borderColor: theme.accent.primary,
            backgroundColor: `${theme.accent.primary}30`,
            left: dropSide === 'right' ? (dropBounds?.width ?? 0) / 2 : 0,
            right: dropSide === 'left' ? (dropBounds?.width ?? 0) / 2 : 0,
            top: dropSide === 'bottom' ? (dropBounds?.height ?? 0) / 2 : 0,
            bottom: dropSide === 'top' ? (dropBounds?.height ?? 0) / 2 : 0,
          }}
        />
      ) : null}
    </div>
  )
}

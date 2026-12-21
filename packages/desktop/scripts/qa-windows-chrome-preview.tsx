if (process.env.TWIRCHAT_GUI_QA !== '1') throw new Error('Use the isolated qa:gui launcher.')
const { assertGuiQaEnvironment } = await import('../src/services/gui-qa')
assertGuiQaEnvironment()

import assert from 'node:assert/strict'

import { z } from 'zod'

process.env.TWIRCHAT_WINDOW_CHROME = 'windows'

await import('../src/gpuix/native-bootstrap')
const { DEFAULT_SETTINGS } = await import('@twirchat/shared/types')
const { createRenderer, createRoot, flushSync, startFrameLoop, TooltipProvider } =
  await import('@gpuix/react')
const { captureGuiQaDisplay } = await import('../src/services/gui-qa-screenshot')
const { initializeManagedRenderer } = await import('../src/gpuix/managed-renderer')
const { nativeWindow } = await import('../src/gpuix/native-window')
const { BackendContext } = await import('../src/gpuix/backend-context')
const { DesktopWindowsContext } = await import('../src/gpuix/state/desktop-windows')
const { WindowModeProvider } = await import('../src/gpuix/state/window-mode')
const { WindowScaleProvider } = await import('../src/gpuix/state/window-scale')
const { WindowScopeContext } = await import('../src/gpuix/state/window-scope')
const { App } = await import('../src/gpuix/components/App')
const { WindowTitleBar } = await import('../src/gpuix/components/WindowTitleBar')
const {
  activeTabStore,
  activeWatchedTabStore,
  settingsStore,
  watchedChannelsStore,
  tabChannelIdsStore,
} = await import('../src/gpuix/state/app')
const { darkTheme } = await import('../src/gpuix/theme')
const { ThemeContext } = await import('../src/gpuix/theme/context')
const { getDesktopBackend } = await import('../src/gpuix/backend/server')

interface AutomationNode {
  id: number
  testId?: string
  ariaLabel?: string
  children?: AutomationNode[]
}

const automationNodeSchema: z.ZodType<AutomationNode> = z.lazy(() =>
  z.object({
    id: z.number(),
    testId: z.string().optional(),
    ariaLabel: z.string().optional(),
    children: z.array(automationNodeSchema).optional(),
  }),
)

function findNode(tree: AutomationNode, testId: string): AutomationNode | null {
  if (tree.testId === testId) return tree
  for (const child of tree.children ?? []) {
    const found = findNode(child, testId)
    if (found) return found
  }
  return null
}

async function until(check: () => boolean, label: string) {
  const deadline = performance.now() + 8000
  while (performance.now() < deadline) {
    if (check()) return
    await Bun.sleep(25)
  }
  throw new Error(`Timed out: ${label}`)
}

const backend = getDesktopBackend()
const channels = [
  { id: 'ch-1', slug: 'twirapp', name: 'TwirApp' },
  { id: 'ch-2', slug: 'satont', name: 'Satont' },
  { id: 'ch-3', slug: 'lirik', name: 'LIRIK' },
  { id: 'ch-4', slug: 'forsen', name: 'forsen' },
  { id: 'ch-5', slug: 'xqc', name: 'xQc' },
  { id: 'ch-6', slug: 'caedrel', name: 'Caedrel' },
]
watchedChannelsStore.set(
  channels.map((channel) => ({
    id: channel.id,
    platform: 'twitch',
    channelSlug: channel.slug,
    displayName: channel.name,
    createdAt: Date.now(),
  })),
)
tabChannelIdsStore.set(channels.map((channel) => channel.id))
settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'dark', themeMode: 'dark' })

const renderer = nativeWindow(createRenderer())
initializeManagedRenderer(renderer, {
  title: 'TwirChat — Windows Chrome Preview',
  width: 1120,
  height: 700,
  minWidth: 320,
  minHeight: 240,
  kind: 'normal',
})
const root = createRoot(renderer, { keyboardFocusDim: false })
const loop = startFrameLoop(renderer)

const getTree = () => automationNodeSchema.parse(JSON.parse(renderer.getAutomationTree()))
const boundsOf = (testId: string) => {
  const node = findNode(getTree(), testId)
  assert.ok(node, `Missing testId=${testId}`)
  const bounds = renderer.getElementBounds(node.id)
  assert.ok(bounds, `Missing bounds for testId=${testId}`)
  return { node, bounds }
}

try {
  flushSync(() =>
    root.render(
      <BackendContext.Provider value={backend}>
        <WindowScopeContext.Provider value="main">
          <DesktopWindowsContext.Provider
            value={{
              descriptor: { id: 'main', kind: 'main', title: 'TwirChat' },
              pinned: false,
              setPinned() {},
              openChat: async () => '',
              openUser: async () => '',
              openImage: async () => '',
              close: async () => {
                renderer.closeWindow()
              },
              quit: async () => {
                renderer.closeWindow()
              },
              toggleOverlayInertia: async () => {},
            }}
          >
            <WindowScaleProvider>
              <WindowModeProvider>
                <TooltipProvider delayDuration={300}>
                  <App />
                </TooltipProvider>
              </WindowModeProvider>
            </WindowScaleProvider>
          </DesktopWindowsContext.Provider>
        </WindowScopeContext.Provider>
      </BackendContext.Provider>,
    ),
  )

  await until(
    () =>
      findNode(getTree(), 'window-control-close') !== null &&
      findNode(getTree(), 'window-titlebar-drag') !== null,
    'Windows chrome preview renders',
  )
  await Bun.sleep(250)

  const header = boundsOf('app-header').bounds
  const min = boundsOf('window-control-minimize').bounds
  const max = boundsOf('window-control-maximize').bounds
  const close = boundsOf('window-control-close').bounds
  const drag = boundsOf('window-titlebar-drag').bounds
  const spacer = boundsOf('window-titlebar-drag-spacer').bounds
  const lastTab = boundsOf('tab-ch-6').bounds

  assert.equal(Math.round(min.width), 46)
  assert.equal(Math.round(max.width), 46)
  assert.equal(Math.round(close.width), 46)
  assert.equal(Math.round(close.height), 36)
  assert.equal(Math.round(close.y), 0)
  assert.ok(
    Math.abs(close.x + close.width - header.width) <= 1,
    'Close button sits flush to right edge of app-header',
  )
  assert.ok(lastTab.x + lastTab.width <= spacer.x + 1, 'Tabs stay clear of drag spacer & buttons')
  assert.ok(drag.width >= 48 && drag.height >= 28, 'Trailing drag region has usable hit area')
  assert.ok(spacer.width >= 16 && spacer.height >= 36, 'Guaranteed top-right drag spacer exists')

  const darkShot = await captureGuiQaDisplay('windows-chrome-dark')

  settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'light', themeMode: 'light' })
  await Bun.sleep(250)
  const lightShot = await captureGuiQaDisplay('windows-chrome-light')

  settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'dark', themeMode: 'dark' })
  await renderer.setWindowBounds({ width: 520, height: 640 })
  await until(() => Math.round(boundsOf('app-header').bounds.width) <= 530, 'narrow window resized')
  await Bun.sleep(250)

  const narrowMin = boundsOf('window-control-minimize').bounds
  const narrowClose = boundsOf('window-control-close').bounds
  const narrowHeader = boundsOf('app-header').bounds
  const narrowAdd = boundsOf('tab-add').bounds
  assert.equal(
    Math.round(narrowClose.y),
    0,
    'Caption buttons stay pinned to top-right when tabs wrap',
  )
  assert.ok(narrowHeader.height > 44, 'Tabs wrap cleanly onto multiple rows in narrow window')
  assert.ok(
    narrowHeader.height <= narrowAdd.y + narrowAdd.height + 12,
    'Trailing drag filler must not create a phantom empty row below wrapped tabs',
  )
  for (const channel of channels) {
    const tabBounds = boundsOf(`tab-${channel.id}`).bounds
    const overlapsControls =
      tabBounds.x < narrowClose.x + narrowClose.width &&
      tabBounds.x + tabBounds.width > narrowMin.x &&
      tabBounds.y < narrowMin.y + narrowMin.height &&
      tabBounds.y + tabBounds.height > narrowMin.y
    assert.equal(overlapsControls, false, `Tab ${channel.id} must not overlap caption buttons`)
  }
  const narrowShot = await captureGuiQaDisplay('windows-chrome-narrow-wrapped')

  // Verify minimum-width window (320px) keeps controls clear and avoids phantom rows.
  await renderer.setWindowBounds({ width: 320, height: 540 })
  await until(() => Math.round(boundsOf('app-header').bounds.width) <= 330, 'min-width resized')
  await Bun.sleep(250)
  const minNav = boundsOf('app-navigation').bounds
  const minSpacer = boundsOf('window-titlebar-drag-spacer').bounds
  const minCtrl = boundsOf('window-control-minimize').bounds
  assert.ok(
    minNav.x + minNav.width <= minSpacer.x + 1,
    'Navigation stays clear of drag spacer and caption controls at minimum width',
  )
  assert.ok(
    minCtrl.x - (minNav.x + minNav.width) >= 24,
    'Minimum-width top bar preserves a usable drag gap before caption controls',
  )
  const minWidthShot = await captureGuiQaDisplay('windows-chrome-min-width')

  const minTab2 = boundsOf('tab-ch-2').bounds
  renderer.simulateClick(minTab2.x + minTab2.width / 2, minTab2.y + minTab2.height / 2, 0)
  await until(() => activeWatchedTabStore.get() === 'ch-2', 'narrow tab click still works')

  const minSettingsNav = boundsOf('nav-settings').bounds
  renderer.simulateClick(
    minSettingsNav.x + minSettingsNav.width / 2,
    minSettingsNav.y + minSettingsNav.height / 2,
    0,
  )
  await until(() => activeTabStore.get() === 'settings', 'narrow nav click opens settings')
  await Bun.sleep(200)
  const settingsMinHeader = boundsOf('app-header').bounds
  assert.ok(
    settingsMinHeader.height <= 42,
    `Header without tabs must stay single-row at 320px (got ${settingsMinHeader.height})`,
  )

  const minChatNav = boundsOf('nav-chat').bounds
  renderer.simulateClick(
    minChatNav.x + minChatNav.width / 2,
    minChatNav.y + minChatNav.height / 2,
    0,
  )
  await until(() => activeTabStore.get() === 'chat', 'narrow nav click returns to chat')

  settingsStore.set({
    ...DEFAULT_SETTINGS,
    theme: 'dark',
    themeMode: 'dark',
    showObsRemoteButton: true,
  })
  await until(() => findNode(getTree(), 'nav-obs-remote') !== null, 'OBS nav button rendered')
  await Bun.sleep(200)
  const obsSearch = boundsOf('nav-search-all').bounds
  const obsSpacer = boundsOf('window-titlebar-drag-spacer').bounds
  assert.ok(
    obsSearch.x + obsSearch.width <= obsSpacer.x + 1,
    'Navigation with OBS button wraps cleanly without overlapping drag spacer at 320px',
  )
  settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'dark', themeMode: 'dark' })

  // Render secondary window titlebar preview in the same window.
  await renderer.setWindowBounds({ width: 680, height: 460 })
  flushSync(() =>
    root.render(
      <WindowScopeContext.Provider value="secondary">
        <WindowScaleProvider>
          <WindowModeProvider>
            <ThemeContext.Provider value={darkTheme}>
              <div
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  width: '100%',
                  height: '100%',
                  backgroundColor: darkTheme.bg,
                }}
              >
                <WindowTitleBar title="TwirChat — Satont" />
                <div style={{ flexGrow: 1, padding: 16 }}>
                  <text style={{ color: darkTheme.text }}>Popout window content</text>
                </div>
              </div>
            </ThemeContext.Provider>
          </WindowModeProvider>
        </WindowScaleProvider>
      </WindowScopeContext.Provider>,
    ),
  )
  await until(
    () => findNode(getTree(), 'window-titlebar') !== null,
    'secondary WindowTitleBar renders',
  )
  await Bun.sleep(250)
  const titlebar = boundsOf('window-titlebar').bounds
  assert.equal(Math.round(titlebar.height), 34)
  const secondaryShot = await captureGuiQaDisplay('windows-chrome-secondary')

  console.log(
    JSON.stringify({
      ok: true,
      screenshots: { darkShot, lightShot, narrowShot, minWidthShot, secondaryShot },
    }),
  )
} finally {
  root.unmount()
  if (renderer.isWindowOpen()) renderer.closeWindow()
  loop.stop()
  await backend.dispose().catch(() => undefined)
}
process.exit(0)

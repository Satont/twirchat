if (process.env.TWIRCHAT_GUI_QA !== '1') throw new Error('Use the isolated qa:gui launcher.')
const { assertGuiQaEnvironment } = await import('../src/services/gui-qa')
assertGuiQaEnvironment()

import assert from 'node:assert/strict'
import { join } from 'node:path'

const React = await import('react')
const { useGpuixRequired } = await import('@gpuix/react')
const { DEFAULT_SETTINGS } = await import('@twirchat/shared/types')
const { ChatView } = await import('../src/gpuix/components/ChatView')
const { createDesktopEvents } = await import('../src/gpuix/backend/events')
const accountState = await import('../src/gpuix/state/accounts')
const app = await import('../src/gpuix/state/app')
const { customCommandsStore } = await import('../src/gpuix/state/custom-commands')
const { emotePreferencesStore } = await import('../src/gpuix/state/emote-preferences')
const { layoutStore } = await import('../src/gpuix/state/layout-state')
const { DesktopWindowManager } = await import('../src/gpuix/window-manager')
const { captureGuiQaDisplay } = await import('../src/services/gui-qa-screenshot')
const { DEFAULT_TRANSLATION_SETTINGS } = await import('../src/services/translation')
const { focusNativeQaWindow, getNativeQaWindowGeometry } = await import('./qa-x11')

import type { WatchedChannel } from '@twirchat/shared/types'

const channel: WatchedChannel = {
  id: 'qa',
  platform: 'kick',
  channelSlug: 'qa',
  displayName: 'QA',
  createdAt: 0,
}
const layout = {
  version: 2,
  root: {
    type: 'panel',
    id: 'pane',
    flex: 100,
    content: { type: 'watched', channelId: 'qa' },
  },
} satisfies import('../src/gpuix/state/layout-state').WatchedLayoutState['layout']
const values = new Map<string, unknown>()
const layouts = new Map([['qa-tab', layout]])

const backend = {
  events: createDesktopEvents(),
  api: {
    getUiState: async ({ key }: { key: string }) => values.get(key) ?? null,
    setUiState: async ({ key, value }: { key: string; value: unknown }) => {
      values.set(key, value)
    },
    getWatchedChannelsLayout: async ({ tabId }: { tabId: string }) => layouts.get(tabId) ?? null,
    setWatchedChannelsLayout: async ({
      tabId,
      layout: next,
    }: {
      tabId: string
      layout: typeof layout
    }) => {
      layouts.set(tabId, next)
    },
    removeWatchedChannelsLayout: async ({ tabId }: { tabId: string }) => {
      layouts.delete(tabId)
    },
    getChannelEmotes: async () => [],
    getModerationCapabilities: async () => ({ canModerate: false }),
    getTranslationSettings: async () => ({
      settings: DEFAULT_TRANSLATION_SETTINGS,
      credentials: [],
    }),
    notify: async () => {},
    openExternalUrl: async () => {},
  },
}

app.settingsStore.set({ ...DEFAULT_SETTINGS, showAvatars: false })
accountState.accountsStore.set([
  {
    id: 'qa-own',
    platform: 'kick',
    platformUserId: 'owner',
    username: 'owner',
    displayName: 'Owner',
    scopes: [],
    createdAt: 0,
    updatedAt: 0,
  },
])
app.watchedChannelsStore.set([channel])
app.watchedStatusesStore.set(
  new Map([['qa', { platform: 'kick', status: 'connected', mode: 'authenticated' }]]),
)
layoutStore.set(new Map([['qa-tab', { layout, isLoading: false, error: null }]]))
emotePreferencesStore.update({
  value: {
    ...emotePreferencesStore.get().value,
    badges: false,
    paints: false,
    personal: false,
    enabled: { twitch: false, seventv: false, bttv: false, ffz: false },
  },
})

const stopMessages = app.wireBackendToStores(backend)

type AutomationNode = {
  id: number
  testId?: string
  text?: string
  children?: AutomationNode[]
}

let renderer: ReturnType<typeof useGpuixRequired>

function Content() {
  const currentRenderer = useGpuixRequired()
  React.useEffect(() => {
    renderer = currentRenderer
  }, [currentRenderer])
  return React.createElement(
    'div',
    {
      style: {
        display: 'flex',
        flexDirection: 'column',
        width: '100%',
        height: '100%',
        backgroundColor: '#16161c',
      },
    },
    React.createElement(ChatView, {
      paneId: 'qa-tab:pane',
      layoutTabId: 'qa-tab',
      layoutPanelId: 'pane',
      watchedChannel: channel,
    }),
  )
}

const manager = new DesktopWindowManager(
  backend,
  () => React.createElement(Content),
  () => {},
)

async function until(check: () => boolean, label: string): Promise<void> {
  const end = performance.now() + 5000
  while (performance.now() < end) {
    if (check()) return
    await Bun.sleep(20)
  }
  throw new Error(`Timed out: ${label}`)
}

const painted = (text: string) => renderer.getPaintedText().some((run) => run.includes(text))

function nodes(node: AutomationNode = JSON.parse(renderer.getAutomationTree())): AutomationNode[] {
  return [node, ...(node.children ?? []).flatMap((child) => nodes(child))]
}

function menuCount(): number {
  return nodes().filter((node) => node.testId === 'message-actions-menu').length
}

function boundsByTestId(testId: string) {
  const node = nodes().find((candidate) => candidate.testId === testId)
  assert.ok(node, `node ${testId}`)
  const box = renderer.getElementBounds(node.id)
  assert.ok(box, `bounds ${testId}`)
  return box
}

function isTextInViewport(text: string): boolean {
  const viewport = boundsByTestId('chat-messages')
  const node = nodes().find((candidate) => candidate.text?.includes(text))
  if (!node) return false
  const box = renderer.getElementBounds(node.id)
  if (!box || box.height <= 0) return false
  return box.y >= viewport.y && box.y + box.height <= viewport.y + viewport.height
}
function boundsForMessageText(text: string) {
  const node = nodes().find((candidate) => candidate.text?.includes(text))
  assert.ok(node, `message text node ${text}`)
  const box = renderer.getElementBounds(node.id)
  assert.ok(box, `message text bounds ${text}`)
  return box
}

function xdo(args: string[]) {
  const result = Bun.spawnSync(['/usr/bin/xdotool', ...args], { env: process.env, timeout: 5000 })
  assert.equal(result.exitCode, 0, result.stderr.toString())
}

function rightClickPoint(x: number, y: number) {
  const window = getNativeQaWindowGeometry('TwirChat')
  xdo([
    'mousemove',
    '--sync',
    String(Math.round(window.x + x)),
    String(Math.round(window.y + y)),
    'click',
    '3',
  ])
}

function leftClickPoint(x: number, y: number) {
  const window = getNativeQaWindowGeometry('TwirChat')
  xdo([
    'mousemove',
    '--sync',
    String(Math.round(window.x + x)),
    String(Math.round(window.y + y)),
    'click',
    '1',
  ])
}

function movePointer(x: number, y: number) {
  const window = getNativeQaWindowGeometry('TwirChat')
  xdo(['mousemove', '--sync', String(Math.round(window.x + x)), String(Math.round(window.y + y))])
}

function seedMessages(count: number) {
  for (let i = 1; i <= count; i++) {
    const label = `MSG_${String(i).padStart(2, '0')}`
    backend.events.emit('watched_channel_message', {
      channelId: 'qa',
      message: {
        id: label,
        platform: 'kick',
        channelId: 'qa',
        type: 'message',
        timestamp: new Date(1_700_000_000_000 + i * 1000),
        text: `Sample chat message ${label}`,
        author: {
          id: `viewer-${i}`,
          username: `viewer${i}`,
          displayName: `Viewer${i}`,
          badges: [],
        },
        emotes: [],
      },
    })
  }
}

async function verifyContextMenuFlow(theme: 'modern' | 'compact', takeScreenshots: boolean) {
  const screenshots: Record<string, string> = {}
  app.settingsStore.set({ ...DEFAULT_SETTINGS, chatTheme: theme, showAvatars: false })
  await Bun.sleep(100)
  await until(() => painted('MSG_60'), `${theme}: bottom message visible`)

  // 1. Right-click message near bottom -> menu opens.
  const targetBox = boundsForMessageText('MSG_58')
  rightClickPoint(targetBox.x + targetBox.width / 2, targetBox.y + targetBox.height / 2)
  await until(() => menuCount() === 1, `${theme}: context menu opens on right-click`)
  if (takeScreenshots) {
    screenshots.opened = await captureGuiQaDisplay('01-menu-opened')
  }

  // 2. Scroll up over the chat list (outside the menu) -> menu closes immediately.
  const viewport = boundsByTestId('chat-messages')
  const scrollX = viewport.x + 120
  const scrollY = viewport.y + 120
  for (let attempt = 0; attempt < 12 && !isTextInViewport('MSG_15'); attempt++) {
    renderer.simulateScrollWheel(scrollX, scrollY, 0, 2000)
    await Bun.sleep(60)
  }
  await until(() => isTextInViewport('MSG_15'), `${theme}: scrolled up to MSG_15`)
  assert.equal(menuCount(), 0, `${theme}: menu is closed after scrolling up`)
  if (takeScreenshots) {
    screenshots.scrolledUp = await captureGuiQaDisplay('02-scrolled-up-closed')
  }

  // 3. Return to bottom via wheel scroll -> menu must NOT reappear (even after hovering MSG_58 again).
  for (let attempt = 0; attempt < 15 && !isTextInViewport('MSG_58'); attempt++) {
    renderer.simulateScrollWheel(scrollX, scrollY, 0, -2500)
    await Bun.sleep(60)
  }
  await until(() => isTextInViewport('MSG_58'), `${theme}: returned to MSG_58`)
  await Bun.sleep(100)
  assert.equal(menuCount(), 0, `${theme}: menu does not reappear after returning to position`)

  const returnedBox = boundsForMessageText('MSG_58')
  movePointer(returnedBox.x + returnedBox.width / 2, returnedBox.y + returnedBox.height / 2)
  await Bun.sleep(120)
  assert.equal(menuCount(), 0, `${theme}: hovering returned row does not reopen menu`)
  if (takeScreenshots) {
    screenshots.returned = await captureGuiQaDisplay('03-returned-stays-closed')
  }

  // 4. Opening a second menu on another message replaces the first (never two menus at once).
  rightClickPoint(returnedBox.x + returnedBox.width / 2, returnedBox.y + returnedBox.height / 2)
  await until(() => menuCount() === 1, `${theme}: menu reopens on explicit right-click`)
  const firstMenuBox = boundsByTestId('message-actions-menu')

  const secondBox = boundsForMessageText('MSG_55')
  const secondClickX = viewport.x + viewport.width - 140
  rightClickPoint(secondClickX, secondBox.y + secondBox.height / 2)
  await until(() => {
    if (menuCount() !== 1) return false
    const nextBox = boundsByTestId('message-actions-menu')
    return Math.abs(nextBox.x - firstMenuBox.x) > 100
  }, `${theme}: right-clicking another message moves the single menu to the new row`)
  assert.equal(menuCount(), 1, `${theme}: right-clicking another message keeps only one menu open`)
  if (takeScreenshots) {
    screenshots.switched = await captureGuiQaDisplay('04-single-menu-switched')
  }

  // 5. Escape closes the menu cleanly and re-hovering does not reopen it.
  renderer.simulateKeystrokes('escape')
  await until(() => menuCount() === 0, `${theme}: Escape closes context menu`)
  movePointer(10, 10)
  await Bun.sleep(80)
  movePointer(secondBox.x + secondBox.width / 2, secondBox.y + secondBox.height / 2)
  await Bun.sleep(120)
  assert.equal(menuCount(), 0, `${theme}: re-hovering after Escape does not reopen menu`)

  // 6. Clicking outside closes the menu cleanly.
  rightClickPoint(secondBox.x + secondBox.width / 2, secondBox.y + secondBox.height / 2)
  await until(() => menuCount() === 1, `${theme}: menu opens before outside-click check`)
  const outsideBox = boundsByTestId('chat-input')
  leftClickPoint(outsideBox.x + outsideBox.width / 2, outsideBox.y + outsideBox.height / 2)
  await until(() => menuCount() === 0, `${theme}: clicking outside closes context menu`)
  movePointer(secondBox.x + secondBox.width / 2, secondBox.y + secondBox.height / 2)
  await Bun.sleep(120)
  assert.equal(menuCount(), 0, `${theme}: re-hovering after outside click does not reopen menu`)

  // 7. Tall menu (exceeding 430px maxHeight) scrolls internally without closing.
  const previousCommands = customCommandsStore.get().commands
  customCommandsStore.update({
    loaded: true,
    commands: Array.from({ length: 15 }, (_, index) => ({
      id: `qa-cmd-${index + 1}`,
      name: `qa_cmd_${String(index + 1).padStart(2, '0')}`,
      template: `/copytext qa_cmd_${index + 1}`,
      showInMessageMenu: true,
    })),
  })
  try {
    rightClickPoint(secondBox.x + 120, secondBox.y + secondBox.height / 2)
    await until(() => menuCount() === 1, `${theme}: tall context menu opens`)
    const tallMenuBox = boundsByTestId('message-actions-menu')
    const menuCenterX = tallMenuBox.x + tallMenuBox.width / 2
    const menuCenterY = tallMenuBox.y + tallMenuBox.height / 2
    const lastCommandInMenu = () => {
      const node = nodes().find((candidate) => candidate.text?.includes('/qa_cmd_15'))
      if (!node) return false
      const box = renderer.getElementBounds(node.id)
      if (!box || box.height <= 0) return false
      return box.y >= tallMenuBox.y && box.y + box.height <= tallMenuBox.y + tallMenuBox.height
    }
    for (let attempt = 0; attempt < 12 && !lastCommandInMenu(); attempt++) {
      renderer.simulateScrollWheel(menuCenterX, menuCenterY, 0, -240)
      await Bun.sleep(50)
      assert.equal(menuCount(), 1, `${theme}: scrolling inside tall menu keeps it open`)
    }
    assert.ok(
      lastCommandInMenu(),
      `${theme}: lower custom command becomes reachable via menu scroll`,
    )
    assert.equal(menuCount(), 1, `${theme}: tall menu remains open after scrolling to bottom item`)

    // Scrolling the chat list outside the tall menu still closes it immediately.
    const outsideScrollX =
      tallMenuBox.x > viewport.x + 160 ? viewport.x + 80 : viewport.x + viewport.width - 80
    renderer.simulateScrollWheel(outsideScrollX, viewport.y + 100, 0, 240)
    await until(() => menuCount() === 0, `${theme}: scrolling chat outside tall menu closes it`)
  } finally {
    customCommandsStore.update({ commands: previousCommands })
  }

  return screenshots
}

try {
  await manager.start()
  await until(
    () => Boolean(renderer) && nodes().some((node) => node.testId === 'chat-messages'),
    'chat pane',
  )
  await focusNativeQaWindow('TwirChat')
  seedMessages(60)
  await until(() => painted('MSG_60'), 'seeded messages painted')

  const screenshots = await verifyContextMenuFlow('modern', true)
  await verifyContextMenuFlow('compact', false)

  const sessionDir = process.env.TWIRCHAT_QA_SESSION_DIR
  assert.ok(sessionDir, 'TWIRCHAT_QA_SESSION_DIR')
  await Bun.write(
    join(sessionDir, 'context-menu-result.json'),
    JSON.stringify({ ok: true, screenshots }, null, 2),
  )
  console.log('Native message context menu QA passed.')
} catch (error) {
  await captureGuiQaDisplay('context-menu-failure').catch(() => {})
  console.error(error)
  process.exitCode = 1
} finally {
  stopMessages()
  await manager.quit()
  await Bun.sleep(100)
  process.exit(process.exitCode ?? 0)
}

if (process.env.TWIRCHAT_GUI_QA !== '1') throw new Error('Use the isolated qa:gui launcher.')
const { assertGuiQaEnvironment } = await import('../src/services/gui-qa')
assertGuiQaEnvironment()

import assert from 'node:assert/strict'
import { join } from 'node:path'

import type { WatchedChannel } from '@twirchat/shared/types'
import { z } from 'zod'

const React = await import('react')
const { useGpuixRequired } = await import('@gpuix/react')
const { DEFAULT_SETTINGS } = await import('@twirchat/shared/types')
const { ChatView } = await import('../src/gpuix/components/ChatView')
const { createDesktopEvents } = await import('../src/gpuix/backend/events')
const accountState = await import('../src/gpuix/state/accounts')
const app = await import('../src/gpuix/state/app')
const { emotePreferencesStore } = await import('../src/gpuix/state/emote-preferences')
const { layoutStore } = await import('../src/gpuix/state/layout-state')
const { DesktopWindowManager } = await import('../src/gpuix/window-manager')
const { captureGuiQaDisplay } = await import('../src/services/gui-qa-screenshot')
const { DEFAULT_TRANSLATION_SETTINGS } = await import('../src/services/translation')
const { focusNativeQaWindow, getNativeQaWindowGeometry } = await import('./qa-x11')

interface AutomationNode {
  id: number
  type?: string
  testId?: string
  text?: string
  children?: AutomationNode[]
}

const automationNodeSchema: z.ZodType<AutomationNode> = z.lazy(() =>
  z.object({
    id: z.number(),
    type: z.string().optional(),
    testId: z.string().optional(),
    text: z.string().optional(),
    children: z.array(automationNodeSchema).optional(),
  }),
)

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

const copied: string[] = []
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
    copyText: async ({ text }: { text: string }) => {
      copied.push(text)
    },
  },
}

app.settingsStore.set({ ...DEFAULT_SETTINGS, chatTheme: 'compact', showAvatars: false })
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

let renderer: ReturnType<typeof useGpuixRequired> | undefined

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

function requireRenderer(): ReturnType<typeof useGpuixRequired> {
  assert.ok(renderer, 'renderer must be mounted')
  return renderer
}

async function until(check: () => boolean, label: string): Promise<void> {
  const end = performance.now() + 5000
  while (performance.now() < end) {
    if (check()) return
    await Bun.sleep(20)
  }
  throw new Error(`Timed out: ${label}`)
}

function flatten(node: AutomationNode): AutomationNode[] {
  return [node, ...(node.children ?? []).flatMap(flatten)]
}

function nodes(): AutomationNode[] {
  const parsed = automationNodeSchema.parse(JSON.parse(requireRenderer().getAutomationTree()))
  return flatten(parsed)
}

function findByTestId(testId: string): AutomationNode | undefined {
  return nodes().find((candidate) => candidate.testId === testId)
}

function requireBounds(id: number, label: string) {
  const box = requireRenderer().getElementBounds(id)
  assert.ok(box, `bounds for ${label}`)
  return box
}

function xdo(args: string[]) {
  const result = Bun.spawnSync(['/usr/bin/xdotool', ...args], { env: process.env, timeout: 5000 })
  assert.equal(result.exitCode, 0, result.stderr.toString())
}

function movePointer(x: number, y: number) {
  const win = getNativeQaWindowGeometry('TwirChat')
  xdo(['mousemove', '--sync', String(Math.round(win.x + x)), String(Math.round(win.y + y))])
}

function doubleClickAt(x: number, y: number) {
  const win = getNativeQaWindowGeometry('TwirChat')
  xdo([
    'mousemove',
    '--sync',
    String(Math.round(win.x + x)),
    String(Math.round(win.y + y)),
    'click',
    '--repeat',
    '2',
    '--delay',
    '40',
    '1',
  ])
}

function dragPoints(x1: number, y1: number, x2: number, y2: number) {
  const win = getNativeQaWindowGeometry('TwirChat')
  xdo([
    'mousemove',
    '--sync',
    String(Math.round(win.x + x1)),
    String(Math.round(win.y + y1)),
    'mousedown',
    '1',
    'mousemove',
    '--sync',
    String(Math.round(win.x + x2)),
    String(Math.round(win.y + y2)),
    'mouseup',
    '1',
  ])
}

async function verifyHoverCopyButtons(
  theme: 'compact' | 'modern',
  targetText: string,
  expectedCopied: string,
): Promise<string> {
  const targetNode = nodes().find((node) => node.text?.includes(targetText))
  assert.ok(targetNode, `${theme}: target message node`)
  const rowBox = requireBounds(targetNode.id, `${theme}: target row`)

  // Hover row to reveal action toolbar.
  movePointer(rowBox.x + 30, rowBox.y + rowBox.height / 2)
  await until(() => Boolean(findByTestId('msg-copy')), `${theme}: msg-copy mounts on row hover`)

  const copyNode = findByTestId('msg-copy')
  assert.ok(copyNode, `${theme}: msg-copy node`)
  const initialCopyId = copyNode.id
  const copyBox = requireBounds(copyNode.id, `${theme}: msg-copy`)

  // Park pointer directly over msg-copy and wait past the 250ms tooltip delay without moving.
  movePointer(copyBox.x + copyBox.width / 2, copyBox.y + copyBox.height / 2)
  for (let sample = 0; sample < 12; sample++) {
    await Bun.sleep(35)
    const current = findByTestId('msg-copy')
    assert.ok(current, `${theme}: msg-copy stayed mounted at sample ${sample}`)
    assert.equal(
      current.id,
      initialCopyId,
      `${theme}: msg-copy kept the same element id (no unmount/remount flicker)`,
    )
  }

  const tooltipScreenshot = await captureGuiQaDisplay(`copy-tooltip-${theme}`)

  // Click WITHOUT moving the pointer (instant click).
  const beforeInstant = copied.length
  xdo(['click', '1'])
  await until(() => copied.length === beforeInstant + 1, `${theme}: stationary click copied`)
  assert.equal(copied.at(-1), expectedCopied)

  // Click again with a 60ms hold WITHOUT moving the pointer.
  const beforeHold = copied.length
  xdo(['mousedown', '1'])
  await Bun.sleep(60)
  assert.equal(
    findByTestId('msg-copy')?.id,
    initialCopyId,
    `${theme}: msg-copy stayed mounted during mousedown`,
  )
  xdo(['mouseup', '1'])
  await until(() => copied.length === beforeHold + 1, `${theme}: held click copied`)
  assert.equal(copied.at(-1), expectedCopied)

  // Sweep across msg-more -> msg-reply -> msg-copy and assert toolbar never unmounts.
  const moreNode = findByTestId('msg-more')
  const replyNode = findByTestId('msg-reply')
  assert.ok(moreNode && replyNode, `${theme}: sibling action buttons present`)
  const moreBox = requireBounds(moreNode.id, `${theme}: msg-more`)
  const replyBox = requireBounds(replyNode.id, `${theme}: msg-reply`)

  movePointer(moreBox.x + moreBox.width / 2, moreBox.y + moreBox.height / 2)
  await Bun.sleep(70)
  assert.equal(findByTestId('msg-copy')?.id, initialCopyId, `${theme}: stable over msg-more`)

  movePointer(replyBox.x + replyBox.width / 2, replyBox.y + replyBox.height / 2)
  await Bun.sleep(70)
  assert.equal(findByTestId('msg-copy')?.id, initialCopyId, `${theme}: stable over msg-reply`)

  movePointer(copyBox.x + copyBox.width / 2, copyBox.y + copyBox.height / 2)
  await Bun.sleep(70)
  assert.equal(findByTestId('msg-copy')?.id, initialCopyId, `${theme}: stable back on msg-copy`)

  // Open actions menu via the 3-dots button and click "Copy message" inside the menu.
  movePointer(moreBox.x + moreBox.width / 2, moreBox.y + moreBox.height / 2)
  await Bun.sleep(40)
  xdo(['click', '1'])
  await until(() => Boolean(findByTestId('message-actions-menu')), `${theme}: menu opens`)
  const menuCopyItem = nodes().find((node) => node.text === 'Copy message')
  assert.ok(menuCopyItem, `${theme}: Copy message menu item`)
  const menuCopyBox = requireBounds(menuCopyItem.id, `${theme}: Copy message item`)
  const beforeMenuCopy = copied.length
  movePointer(menuCopyBox.x + menuCopyBox.width / 2, menuCopyBox.y + menuCopyBox.height / 2)
  await Bun.sleep(30)
  xdo(['click', '1'])
  await until(() => copied.length === beforeMenuCopy + 1, `${theme}: menu Copy message copied`)
  assert.equal(copied.at(-1), expectedCopied)

  // Move pointer away from the row and confirm HoverActions cleans up.
  movePointer(20, 20)
  await until(() => !findByTestId('msg-copy'), `${theme}: HoverActions unmounts after leaving row`)
  return tooltipScreenshot
}

try {
  await manager.start()
  await until(
    () => Boolean(renderer) && nodes().some((node) => node.testId === 'chat-messages'),
    'chat pane',
  )
  await focusNativeQaWindow('TwirChat')
  await Bun.sleep(100)

  const arabicMessage =
    '!ت ساي جوارا، فرتام دان كوليت ساي دتاريك د كتت سكيتر مولوت ساي فنچيفتا تاهو كامي—بارغن اكن منمبقن سيكسوال ميكروفون بواغله بركات ايبو تريغت سامسون قد اين مراكم كامي موسكو دري كونسرت ايفون د'
  const mixedMessage = 'hello ساي world copy check'
  const copyTargetMessage = 'Third message with copy test'

  const seeded: ReadonlyArray<readonly [string, string]> = [
    ['m1', 'First regular message hello world'],
    ['m2', arabicMessage],
    ['m3', mixedMessage],
    ['m4', copyTargetMessage],
    ['m5', 'Fifth message near bottom'],
  ]
  for (const [index, [id, text]] of seeded.entries()) {
    backend.events.emit('watched_channel_message', {
      channelId: 'qa',
      message: {
        id,
        platform: 'kick',
        channelId: 'qa',
        type: 'message',
        timestamp: new Date(1_700_000_000_000 + index * 1000),
        text,
        author: {
          id: 'u1',
          username: 'the_eternal_life',
          displayName: 'the_eternal_life',
          badges: [],
        },
        emotes: [],
      },
    })
  }
  await until(
    () =>
      requireRenderer()
        .getPaintedText()
        .some((text) => text.includes('Fifth')),
    'seeded messages painted',
  )
  await Bun.sleep(150)

  // 1. Compact mode Arabic multi-line drag selection + double-click word selection.
  const firstArabicToken = nodes().find((node) => node.text?.includes('!ت'))
  assert.ok(firstArabicToken, 'compact: first Arabic token')
  const firstArabicBox = requireBounds(firstArabicToken.id, 'compact: first Arabic token')
  dragPoints(
    firstArabicBox.x + 2,
    firstArabicBox.y + 8,
    firstArabicBox.x + 620,
    firstArabicBox.y + 30,
  )
  await Bun.sleep(120)
  const compactArabicSelection = requireRenderer().getSelectedText()
  assert.ok(
    compactArabicSelection && compactArabicSelection.includes('ساي جوارا، فرتام'),
    `compact Arabic selection expected words, got: ${JSON.stringify(compactArabicSelection)}`,
  )
  const compactArabicShot = await captureGuiQaDisplay('arabic-selection-compact')

  // Double-click an Arabic word ("جوارا،") and verify the Arabic word itself is selected, not space.
  const jawaraNode = nodes().find((node) => node.text?.includes('جوارا'))
  assert.ok(jawaraNode, 'compact: jawara token')
  const jawaraBox = requireBounds(jawaraNode.id, 'compact: jawara token')
  doubleClickAt(jawaraBox.x + jawaraBox.width * 0.65, jawaraBox.y + jawaraBox.height / 2)
  await Bun.sleep(100)
  assert.equal(
    requireRenderer().getSelectedText(),
    'جوارا',
    'compact: double-clicking an Arabic word selects the word',
  )

  // Clear selection before copy-button checks.
  movePointer(10, 10)
  xdo(['click', '1'])
  await Bun.sleep(100)

  const compactTooltipShot = await verifyHoverCopyButtons('compact', 'Third', copyTargetMessage)

  // 2. Modern mode: BiDi / RTL selection + hover copy buttons.
  app.settingsStore.set({ ...DEFAULT_SETTINGS, chatTheme: 'modern', showAvatars: false })
  await Bun.sleep(150)

  const mixedNode = nodes().find((node) => node.text?.includes('hello ساي world'))
  assert.ok(mixedNode, 'modern: mixed BiDi message node')
  const mixedBox = requireBounds(mixedNode.id, 'modern: mixed BiDi message')
  dragPoints(mixedBox.x + 12, mixedBox.y + 10, mixedBox.x + 115, mixedBox.y + 10)
  await Bun.sleep(120)
  const modernBidiSelection = requireRenderer().getSelectedText()
  assert.ok(
    modernBidiSelection && modernBidiSelection.includes('ساي'),
    `modern BiDi selection expected Arabic word, got: ${JSON.stringify(modernBidiSelection)}`,
  )
  const modernBidiShot = await captureGuiQaDisplay('bidi-selection-modern')

  // Select text, then click msg-more and verify "Copy selection" is present and works.
  const moreOnMixedRow = nodes().find((node) => node.text?.includes('hello ساي world'))
  assert.ok(moreOnMixedRow, 'modern: mixed row present')
  movePointer(mixedBox.x + 30, mixedBox.y + mixedBox.height / 2)
  await until(() => Boolean(findByTestId('msg-more')), 'modern: msg-more mounts on mixed row')
  const mixedMoreNode = findByTestId('msg-more')
  assert.ok(mixedMoreNode, 'modern: msg-more node on mixed row')
  const mixedMoreBox = requireBounds(mixedMoreNode.id, 'modern: msg-more on mixed row')
  movePointer(mixedMoreBox.x + mixedMoreBox.width / 2, mixedMoreBox.y + mixedMoreBox.height / 2)
  await Bun.sleep(40)
  xdo(['click', '1'])
  await until(
    () => Boolean(findByTestId('message-actions-menu')),
    'modern: menu opens with selection',
  )
  const copySelectionItem = nodes().find((node) => node.text === 'Copy selection')
  assert.ok(copySelectionItem, 'modern: Copy selection item present after clicking msg-more')
  const copySelectionBox = requireBounds(copySelectionItem.id, 'modern: Copy selection item')
  const beforeSelectionCopy = copied.length
  movePointer(
    copySelectionBox.x + copySelectionBox.width / 2,
    copySelectionBox.y + copySelectionBox.height / 2,
  )
  await Bun.sleep(30)
  xdo(['click', '1'])
  await until(
    () => copied.length === beforeSelectionCopy + 1,
    'modern: Copy selection menu item copied',
  )
  assert.equal(copied.at(-1), modernBidiSelection)

  movePointer(10, 10)
  xdo(['click', '1'])
  await Bun.sleep(100)

  const modernTooltipShot = await verifyHoverCopyButtons('modern', 'Third', copyTargetMessage)

  const sessionDir = process.env.TWIRCHAT_QA_SESSION_DIR
  assert.ok(sessionDir, 'TWIRCHAT_QA_SESSION_DIR')
  await Bun.write(
    join(sessionDir, 'selection-and-copy-result.json'),
    JSON.stringify(
      {
        ok: true,
        screenshots: {
          compactArabicShot,
          compactTooltipShot,
          modernBidiShot,
          modernTooltipShot,
        },
      },
      null,
      2,
    ),
  )
  console.log('Native RTL/BiDi selection and copy-button QA passed.')
} catch (error) {
  await captureGuiQaDisplay('selection-and-copy-failure').catch(() => {})
  console.error(error)
  process.exitCode = 1
} finally {
  stopMessages()
  await manager.quit()
  await Bun.sleep(100)
  process.exit(process.exitCode ?? 0)
}

if (process.env.TWIRCHAT_GUI_QA !== '1') throw new Error('Use the isolated qa:gui launcher.')
const { assertGuiQaEnvironment } = await import('../src/services/gui-qa')
assertGuiQaEnvironment()

import assert from 'node:assert/strict'
import { join } from 'node:path'

import { z } from 'zod'

const React = await import('react')
const { useGpuixRequired } = await import('@gpuix/react')
const { DesktopWindowManager } = await import('../src/gpuix/window-manager')
const { ChatView } = await import('../src/gpuix/components/ChatView')
const { nativeWindow } = await import('../src/gpuix/native-window')
const { createDesktopEvents } = await import('../src/gpuix/backend/events')
const app = await import('../src/gpuix/state/app')
const accountState = await import('../src/gpuix/state/accounts')
const { layoutStore } = await import('../src/gpuix/state/layout-state')
const { actionBindingsStore } = await import('../src/gpuix/state/action-bindings')
const { emotePreferencesStore } = await import('../src/gpuix/state/emote-preferences')
const { DEFAULT_SETTINGS } = await import('@twirchat/shared/types')
const { DEFAULT_TRANSLATION_SETTINGS } = await import('../src/services/translation')
const { focusNativeQaWindow } = await import('./qa-x11')

const directory = process.env.TWIRCHAT_QA_SESSION_DIR
assert.ok(directory, 'Private QA artifact directory is required.')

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

const channelA = {
  id: 'qa-a',
  platform: 'kick',
  channelSlug: 'qa-a',
  displayName: 'QA A',
  createdAt: 0,
}
const channelB = {
  id: 'qa-b',
  platform: 'kick',
  channelSlug: 'qa-b',
  displayName: 'QA B',
  createdAt: 0,
}
const layout = {
  version: 2,
  root: {
    type: 'panel',
    id: 'pane',
    flex: 100,
    content: { type: 'watched', channelId: 'qa-a' },
  },
}

let setFeedMode: ((value: boolean) => void) | null = null
const values = new Map<string, string>()
const layouts = new Map([['qa-tab', layout]])
const backend = {
  events: createDesktopEvents(),
  api: {
    getUiState: async ({ key }: { key: string }) => values.get(key) ?? null,
    setUiState: async ({ key, value }: { key: string; value: string }) => {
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
app.watchedChannelsStore.set([channelA, channelB])
app.watchedStatusesStore.set(
  new Map([
    ['qa-a', { platform: 'kick', status: 'connected', mode: 'authenticated' }],
    ['qa-b', { platform: 'kick', status: 'connected', mode: 'authenticated' }],
  ]),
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
let renderer: ReturnType<typeof useGpuixRequired> | null = null

function Content() {
  const currentRenderer = useGpuixRequired()
  const [feed, setFeed] = React.useState(false)
  React.useEffect(() => {
    renderer = currentRenderer
  }, [currentRenderer])
  React.useEffect(() => {
    setFeedMode = setFeed
  }, [])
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
      key: feed ? 'feed' : 'single',
      paneId: 'qa-tab:pane',
      layoutTabId: 'qa-tab',
      layoutPanelId: 'pane',
      watchedChannel: feed ? undefined : channelA,
      feedChannels: feed ? [channelA, channelB] : undefined,
    }),
  )
}

const manager = new DesktopWindowManager(
  backend,
  () => React.createElement(Content),
  () => {},
)

function requireRenderer(): ReturnType<typeof useGpuixRequired> {
  assert.ok(renderer, 'renderer mounted')
  return renderer
}

async function until(check: () => boolean, label: string, timeoutMs = 5000): Promise<void> {
  const end = performance.now() + timeoutMs
  while (performance.now() < end) {
    if (check()) return
    // eslint-disable-next-line no-await-in-loop -- Wait for native frame updates.
    await Bun.sleep(20)
  }
  throw new Error(`Timed out: ${label}`)
}

function collectNodes(node: AutomationNode): AutomationNode[] {
  return [node, ...(node.children ?? []).flatMap((child) => collectNodes(child))]
}

function nodes(): AutomationNode[] {
  const parsed = automationNodeSchema.parse(JSON.parse(requireRenderer().getAutomationTree()))
  return collectNodes(parsed)
}

function virtualListNode(): AutomationNode {
  const found = nodes().find((node) => node.type === 'virtual-list')
  assert.ok(found, 'virtual-list node')
  return found
}

function bounds(testId: string) {
  const node = nodes().find((entry) => entry.testId === testId)
  assert.ok(node, `node ${testId}`)
  const box = requireRenderer().getElementBounds(node.id)
  assert.ok(box, `bounds ${testId}`)
  return box
}

function paintedMsgNumbers(): number[] {
  const numbers: number[] = []
  for (const run of requireRenderer().getPaintedText()) {
    const match = /MSG_(\d+)/u.exec(run)
    if (match) numbers.push(Number(match[1]))
  }
  return numbers
}

const logLines: string[] = []
function snapshot(label: string) {
  const list = virtualListNode()
  const top = requireRenderer().getListScrollTop(list.id)
  const msgs = paintedMsgNumbers()
  const childCount = list.children?.length ?? 0
  const min = msgs.length ? Math.min(...msgs) : null
  const max = msgs.length ? Math.max(...msgs) : null
  logLines.push(
    `[${label}] children=${childCount} scrollTop=${JSON.stringify(top)} painted=[${min}..${max}] count=${msgs.length}`,
  )
  return { childCount, top, min, max, msgs }
}

let tsCounter = Date.now() - 1_000_000
let nextId = 0
function incoming(channelId = 'qa-a', num = nextId++) {
  tsCounter += 100
  const message = {
    id: `m-${channelId}-${num}`,
    platform: 'kick',
    channelId,
    type: 'message',
    timestamp: new Date(tsCounter),
    text: `MSG_${String(num).padStart(4, '0')}`,
    author: { id: 'viewer', username: 'viewer', displayName: 'Viewer', badges: [] },
    emotes: [],
  }
  backend.events.emit('watched_channel_message', { channelId, message })
  return message
}

async function runAction(action: string, args: string[] = []): Promise<void> {
  actionBindingsStore.update({
    value: {
      legacyNavigation: false,
      bindings: [
        {
          id: 'qa',
          name: 'QA',
          category: 'split',
          action,
          enabled: true,
          keys: ['ctrl+f12'],
          arguments: args,
        },
      ],
    },
  })
  await Bun.sleep(40)
  requireRenderer().simulateKeystrokes('ctrl-f12')
  await Bun.sleep(150)
}

try {
  await manager.start()
  await until(
    () => Boolean(renderer) && nodes().some((node) => node.testId === 'chat-messages'),
    'chat pane',
  )
  await focusNativeQaWindow('TwirChat')

  for (let i = 0; i < 200; i++) incoming('qa-a')
  await until(() => paintedMsgNumbers().includes(199), 'initial 200 msgs painted')
  await Bun.sleep(100)

  const viewport = bounds('chat-messages')
  const cx = viewport.x + viewport.width / 2
  const cy = viewport.y + viewport.height / 2

  // 1. Pausing from the tail window keeps the exact bottom view when history expands.
  {
    const before = snapshot('1-before-pause')
    await runAction('runCommand', ['/pause'])
    const after = snapshot('1-after-pause')
    assert.equal(after.childCount, 200)
    assert.equal(after.min, before.min, 'pause at bottom keeps visible top row')
    assert.equal(after.max, before.max, 'pause at bottom keeps visible bottom row')
    await runAction('runCommand', ['/resume'])
    await Bun.sleep(150)
  }

  // 2. Pausing while scrolled slightly up inside the tail window keeps the exact anchor.
  {
    requireRenderer().scrollToItem(virtualListNode().id, 1000)
    await Bun.sleep(150)
    requireRenderer().simulateScrollWheel(cx, cy, 0, 15)
    await Bun.sleep(100)
    const before = snapshot('2-before-pause-15px')
    await runAction('runCommand', ['/pause'])
    const after = snapshot('2-after-pause-15px')
    assert.equal(after.childCount, 200)
    assert.equal(after.min, before.min, 'pause while slightly scrolled keeps visible top row')
    await runAction('runCommand', ['/resume'])
    await Bun.sleep(150)
  }

  // 3. Page Up from the tail window moves up one page rather than jumping to the beginning.
  {
    requireRenderer().scrollToItem(virtualListNode().id, 1000)
    await Bun.sleep(150)
    const before = snapshot('3-before-scrollPage-up')
    await runAction('scrollPage', ['up'])
    const after = snapshot('3-after-scrollPage-up')
    assert.equal(after.childCount, 200)
    assert.ok(
      after.min !== null &&
        before.min !== null &&
        after.min < before.min &&
        after.min > before.min - 25,
      `scrollPage up should move ~1 page up (${before.min} -> ${after.min})`,
    )
    await runAction('runCommand', ['/resume'])
    await Bun.sleep(150)
  }

  // 4. Dragging the scrollbar thumb up from the tail window stays near the bottom on expansion.
  {
    requireRenderer().scrollToItem(virtualListNode().id, 1000)
    await Bun.sleep(150)
    const before = snapshot('4-before-scrollbar-drag')
    const sx = viewport.x + viewport.width - 3
    const sy = viewport.y + viewport.height - 15
    requireRenderer().simulateMouseDown(sx, sy, 0)
    await Bun.sleep(40)
    requireRenderer().simulateMouseMove(sx, sy - 40, 0)
    await Bun.sleep(150)
    snapshot('4-mid-scrollbar-drag-1')
    requireRenderer().simulateMouseMove(sx, sy - 50, 0)
    await Bun.sleep(150)
    const mid2 = snapshot('4-mid-scrollbar-drag-2')
    requireRenderer().simulateMouseUp(sx, sy - 50, 0)
    await Bun.sleep(150)
    assert.ok(
      mid2.min !== null && before.min !== null && mid2.min > 150,
      `scrollbar drag should stay near bottom (${before.min} -> ${mid2.min})`,
    )
  }

  // 5. Single channel with an older donation row ahead of evicted messages keeps scroll anchor.
  {
    backend.events.emit('shared_donation', {
      channelKey: 'kick:qa-a',
      donation: {
        id: 'don-1',
        provider: 'donationalerts',
        username: 'Donor',
        amount: '5',
        currency: 'USD',
        message: 'Old donation',
        timestamp: Date.now() - 2_000_000,
      },
    })
    await Bun.sleep(150)
    requireRenderer().scrollToItem(virtualListNode().id, 1000)
    await Bun.sleep(150)
    requireRenderer().simulateScrollWheel(cx, cy, 0, 120)
    await Bun.sleep(150)
    const afterScroll = snapshot('5-donation-after-scroll')
    assert.equal(afterScroll.childCount, 201)
    for (let i = 0; i < 3; i++) {
      incoming('qa-a')
      // eslint-disable-next-line no-await-in-loop -- Observe each live commit.
      await Bun.sleep(120)
    }
    const afterMsgs = snapshot('5-donation-after-3-msgs')
    assert.equal(afterMsgs.min, afterScroll.min, 'donation-prefixed channel keeps scroll anchor')
  }

  // 6. Combined feed with older rows from another channel keeps scroll anchor on live eviction.
  {
    for (let i = 0; i < 30; i++) {
      backend.events.emit('watched_channel_message', {
        channelId: 'qa-b',
        message: {
          id: `m-qa-b-old-${i}`,
          platform: 'kick',
          channelId: 'qa-b',
          type: 'message',
          timestamp: new Date(Date.now() - 2_000_000 + i * 100),
          text: `OLD_B_${i}`,
          author: { id: 'viewer', username: 'viewer', displayName: 'Viewer', badges: [] },
          emotes: [],
        },
      })
    }
    await Bun.sleep(100)
    assert.ok(setFeedMode, 'feed toggle mounted')
    setFeedMode(true)
    await Bun.sleep(200)
    snapshot('6-feed-bottom')
    requireRenderer().simulateScrollWheel(cx, cy, 0, 120)
    await Bun.sleep(150)
    const afterScroll = snapshot('6-feed-after-scroll')
    for (let i = 0; i < 3; i++) {
      incoming('qa-a')
      // eslint-disable-next-line no-await-in-loop -- Observe each live commit.
      await Bun.sleep(120)
    }
    const afterMsgs = snapshot('6-feed-after-3-msgs')
    assert.equal(afterMsgs.min, afterScroll.min, 'combined feed keeps scroll anchor')
  }

  // 7. Small window size keeps scroll anchor on live traffic.
  {
    const native = nativeWindow(requireRenderer())
    await native.setWindowBounds({ width: 520, height: 420 })
    await Bun.sleep(200)
    const smallViewport = bounds('chat-messages')
    const sx = smallViewport.x + smallViewport.width / 2
    const sy = smallViewport.y + smallViewport.height / 2
    requireRenderer().scrollToItem(virtualListNode().id, 1000)
    await Bun.sleep(150)
    requireRenderer().simulateScrollWheel(sx, sy, 0, 90)
    await Bun.sleep(150)
    const afterScroll = snapshot('7-small-after-scroll')
    incoming('qa-a')
    await Bun.sleep(150)
    const afterMsg = snapshot('7-small-after-msg')
    assert.equal(afterMsg.min, afterScroll.min, 'small window keeps scroll anchor')
  }

  await Bun.write(join(directory, 'scroll-jump-result.txt'), `${logLines.join('\n')}\n`)
} finally {
  stopMessages()
  await manager.quit()
  await Bun.sleep(100)
}

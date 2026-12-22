import assert from 'node:assert/strict'
import { join } from 'node:path'

import type { GpuixRenderer } from '@gpuix/native'
import { z } from 'zod'

import type { NativeWindowControls } from '../src/gpuix/native-window'
import { assertGuiQaEnvironment } from '../src/services/gui-qa'
import { focusNativeQaWindow, getNativeQaWindowGeometry } from './qa-x11'

assertGuiQaEnvironment()
await import('../src/gpuix/native-bootstrap')
const React = await import('react')
const { GpuixRenderer: NativeRenderer } = await import('@gpuix/native')
const { useGpuixRequired } = await import('@gpuix/react')
const { getDesktopBackend } = await import('../src/gpuix/backend/server')
const { DesktopWindowManager } = await import('../src/gpuix/window-manager')
const { nativeWindow } = await import('../src/gpuix/native-window')
const { AppNavigation } = await import('../src/gpuix/components/AppNavigation')
const { ChannelTabBar } = await import('../src/gpuix/components/ChannelTabBar')
const { Text } = await import('../src/gpuix/components/ui/Texts/Text')
const { createStore } = await import('../src/state/create-store')
const { useStore } = await import('../src/gpuix/state/use-store')
const { captureGuiQaDisplay } = await import('../src/services/gui-qa-screenshot')

interface AutomationNode {
  id: number
  testId?: string
  children: AutomationNode[]
}

const automationSchema: z.ZodType<AutomationNode> = z.lazy(() =>
  z.object({
    id: z.number(),
    testId: z.string().optional(),
    children: z.array(automationSchema).default([]),
  }),
)

type Renderer = GpuixRenderer & NativeWindowControls
type WatchedChannels = NonNullable<Parameters<typeof ChannelTabBar>[0]['tabs']>['watchedChannels']

function makeChannel(id: string, displayName = id): WatchedChannels[number] {
  return {
    id,
    platform: 'twitch',
    displayName,
    channelSlug: id,
    createdAt: 0,
  }
}

const baseChannels: WatchedChannels = [
  makeChannel('lanoreeazy'),
  makeChannel('combined', 'satont, oceanofapathy'),
  makeChannel('linaryx'),
  makeChannel('dapzer'),
]

const denseChannels: WatchedChannels = [
  makeChannel('linaryx'),
  makeChannel('milanrodd'),
  makeChannel('alexue4'),
  makeChannel('suhodolsky'),
  makeChannel('twirapp_1', 'twirapp 1'),
  makeChannel('mikerime'),
  makeChannel('qbnk'),
  makeChannel('lamiory'),
  makeChannel('etoneloxot', 'etoneloxot, le-xot'),
  makeChannel('hibako'),
  makeChannel('lanoreeazy'),
  makeChannel('recrent'),
  makeChannel('chopperinho'),
  makeChannel('dapzer'),
  makeChannel('satont'),
  makeChannel('oceanofapathy'),
]

const fixtureWidth = createStore(650)
const compactTabs = createStore(false)
const extendWrappedTabs = createStore(false)
const fixtureChannels = createStore<WatchedChannels>(baseChannels)
const liveTick = createStore(0)
const addClicks = createStore(0)
const backend = getDesktopBackend()
const session = process.env.TWIRCHAT_QA_SESSION_DIR
assert(session)
let renderer: Renderer | undefined

function Content() {
  const active = useGpuixRequired()
  const width = useStore(fixtureWidth)
  const channels = useStore(fixtureChannels)
  const compact = useStore(compactTabs)
  const extend = useStore(extendWrappedTabs)
  const tick = useStore(liveTick)
  React.useEffect(() => {
    assert(active instanceof NativeRenderer)
    renderer = nativeWindow(active)
  }, [active])

  const unread = new Map<string, { unread: number; mentions: number }>()
  if (tick > 0 && channels.length > 0) {
    const unreadChannel = channels[tick % channels.length]
    if (unreadChannel) {
      unread.set(unreadChannel.id, { unread: tick, mentions: tick % 3 === 0 ? 1 : 0 })
    }
  }

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        width,
        height: '100%',
        backgroundColor: '#16161c',
      }}
    >
      <ChannelTabBar
        leading={<AppNavigation onSearchAll={() => {}} />}
        tabs={{
          watchedChannels: channels,
          activeTabId: 'home',
          compact,
          extendWrappedTabs: extend,
          watchedLiveStatuses: new Map([
            ['lanoreeazy', { isLive: true, viewerCount: 1200 + tick }],
            ['dapzer', { isLive: tick % 2 === 0, viewerCount: 450 + tick }],
            ['recrent', { isLive: true, viewerCount: 8300 + tick }],
          ]),
          unread,
          onSelectTab: () => {},
          onAddChannel: () => addClicks.modify((count) => count + 1),
          onRemoveChannel: () => {},
        }}
      />
      <div
        style={{
          flexGrow: 1,
          borderTopWidth: 1,
          borderColor: '#262630',
          padding: 16,
        }}
      >
        {tick > 0 ? (
          <Text testId="live-chat-tick" style={{ fontSize: 12, color: '#9ca3af' }}>
            {`live chat msg #${tick}`}
          </Text>
        ) : null}
      </div>
    </div>
  )
}

const manager = new DesktopWindowManager(
  backend,
  () => <Content />,
  () => {},
)

function current(): Renderer {
  assert(renderer)
  return renderer
}

function flatten(node: AutomationNode): AutomationNode[] {
  return [node, ...node.children.flatMap(flatten)]
}

function nodeFor(testId: string) {
  return flatten(automationSchema.parse(JSON.parse(current().getAutomationTree()))).find(
    (node) => node.testId === testId,
  )
}

function idFor(testId: string): number {
  const node = nodeFor(testId)
  assert(node, `Missing ${testId}`)
  return node.id
}

function bounds(testId: string) {
  const rect = current().getPaintedElementBounds(idFor(testId))
  assert(rect, `Unpainted ${testId}`)
  return rect
}

async function until(check: () => boolean, label: string) {
  const deadline = performance.now() + 5000
  while (!check()) {
    assert(performance.now() < deadline, `Timed out: ${label}`)
    await Bun.sleep(20)
  }
}

async function hoverNative(testId: string) {
  const win = getNativeQaWindowGeometry('TwirChat')
  const { x, y, width, height } = bounds(testId)
  const centerX = Math.round(win.x + x + width / 2)
  const centerY = Math.round(win.y + y + height / 2)
  await Bun.$`/usr/bin/xdotool mousemove ${centerX} ${centerY}`.quiet()
}

async function moveAway() {
  const win = getNativeQaWindowGeometry('TwirChat')
  await Bun.$`/usr/bin/xdotool mousemove ${Math.round(win.x + 20)} ${Math.round(win.y + 180)}`.quiet()
}

async function clickNative(testId: string) {
  const win = getNativeQaWindowGeometry('TwirChat')
  const { x, y, width, height } = bounds(testId)
  const centerX = Math.round(win.x + x + width / 2)
  const centerY = Math.round(win.y + y + height / 2)
  await Bun.$`/usr/bin/xdotool mousemove ${centerX} ${centerY} click 1`.quiet()
}

function assertTooltipPlacement(windowWidth: number, windowHeight: number, context: string) {
  const addRect = bounds('tab-add')
  const tooltipNode = nodeFor('tab-add-tooltip')
  const tooltipRect = tooltipNode ? current().getPaintedElementBounds(tooltipNode.id) : null
  assert(tooltipRect, `tooltip bounds painted (${context})`)
  assert(
    tooltipRect.x >= 0 && tooltipRect.x + tooltipRect.width <= windowWidth,
    `tooltip stays within window horizontally (${context})`,
  )
  assert(
    tooltipRect.y >= 0 && tooltipRect.y + tooltipRect.height <= windowHeight,
    `tooltip stays within window vertically (${context})`,
  )
  assert(
    tooltipRect.y >= addRect.y + addRect.height,
    `tooltip sits below tab-add without covering it (${context})`,
  )
  return { addRect, tooltipRect }
}

const screenshots: string[] = []
const measurements: Array<Record<string, unknown>> = []
let liveTimer: ReturnType<typeof setInterval> | undefined

try {
  await manager.start()
  await until(() => !!renderer && !!nodeFor('tab-add'), 'tab bar mounts')
  await current().setWindowBounds({ width: 900, height: 220 })
  fixtureWidth.set(900)
  await Bun.sleep(150)
  await focusNativeQaWindow('TwirChat')

  const initialAdd = bounds('tab-add')
  const rightEdgeWidth = Math.ceil(initialAdd.x + initialAdd.width + 18)

  const cases = [
    { name: 'right-edge', width: rightEdgeWidth },
    { name: 'normal', width: 900 },
    { name: 'wrapped', width: 380 },
  ]

  for (const item of cases) {
    fixtureWidth.set(item.width)
    await current().setWindowBounds({ width: item.width, height: 220 })
    await moveAway()
    await Bun.sleep(250)
    await until(() => !!nodeFor('tab-add'), `tab-add painted at ${item.width}`)
    await hoverNative('tab-add')
    await until(
      () => current().getPaintedText().includes('Add new channel'),
      `tooltip opens at ${item.width}`,
    )
    await Bun.sleep(100)

    const { addRect, tooltipRect } = assertTooltipPlacement(
      item.width,
      220,
      `${item.name} ${item.width}px`,
    )
    const screenshotPath = await captureGuiQaDisplay(`after-${item.name}-${item.width}`)
    screenshots.push(screenshotPath)

    const clicksBefore = addClicks.get()
    await clickNative('tab-add')
    await Bun.sleep(150)
    const clicksAfter = addClicks.get()

    measurements.push({
      name: item.name,
      width: item.width,
      addRect,
      tooltipRect,
      clickDelivered: clicksAfter === clicksBefore + 1,
      screenshotPath,
    })

    assert.equal(
      clicksAfter,
      clicksBefore + 1,
      `clicking tab-add while tooltip is open triggers onAddChannel at ${item.width}`,
    )
  }

  // Dense, live-updating, reflowing tab bar with rapid repeated pointer & keyboard input
  const denseWidth = 540
  const denseHeight = 280
  fixtureChannels.set(denseChannels)
  fixtureWidth.set(denseWidth)
  await current().setWindowBounds({ width: denseWidth, height: denseHeight })
  await moveAway()
  await until(() => !!nodeFor('tab-oceanofapathy'), 'dense tab list mounts')

  const denseRows = new Set(denseChannels.map((channel) => bounds(`tab-${channel.id}`).y))
  assert(denseRows.size >= 3, 'dense tab bar wraps across at least three rows')

  const normalHome = bounds('tab-home')
  screenshots.push(await captureGuiQaDisplay('normal-tabs'))
  compactTabs.set(true)
  await until(() => bounds('tab-home').width < normalHome.width, 'compact tabs are narrower')
  const compactHome = bounds('tab-home')
  const compactLast = bounds('tab-oceanofapathy')
  screenshots.push(await captureGuiQaDisplay('compact-tabs'))

  const instance = current()
  const readPaintedBounds = instance.getPaintedElementBounds.bind(instance)
  const delayedTabId = idFor('tab-oceanofapathy')
  const delayedContainer = flatten(
    automationSchema.parse(JSON.parse(instance.getAutomationTree())),
  ).find((node) => node.children.some((child) => child.id === delayedTabId))
  assert(delayedContainer, 'the last tab has a measurable wrapper')
  let missedReads = 0
  Object.defineProperty(instance, 'getPaintedElementBounds', {
    configurable: true,
    value: (id: number) => {
      if (id === delayedContainer.id && missedReads < 2) {
        missedReads++
        return null
      }
      return readPaintedBounds(id)
    },
  })
  extendWrappedTabs.set(true)
  await until(() => bounds('tab-home').width > compactHome.width, 'wrapped tabs expand')
  assert.equal(missedReads, 2, 'row measurement recovered from a delayed paint snapshot')
  Object.defineProperty(instance, 'getPaintedElementBounds', {
    configurable: true,
    value: readPaintedBounds,
  })
  assert.equal(bounds('tab-oceanofapathy').width, compactLast.width, 'last row keeps its width')
  screenshots.push(await captureGuiQaDisplay('extended-wrapped-tabs'))

  extendWrappedTabs.set(false)
  compactTabs.set(false)
  await until(() => bounds('tab-home').width === normalHome.width, 'normal tab width is restored')

  liveTimer = setInterval(() => {
    liveTick.modify((count) => count + 1)
  }, 40)

  await until(
    () =>
      liveTick.get() >= 3 &&
      current()
        .getPaintedText()
        .some((text) => text.startsWith('live chat msg #')),
    'live chat updates paint',
  )

  await hoverNative('tab-add')
  await until(
    () => current().getPaintedText().includes('Add new channel'),
    'tooltip opens on dense live tab bar',
  )
  await Bun.sleep(100)

  const beforeReflow = assertTooltipPlacement(denseWidth, denseHeight, 'dense before reflow')
  const ticksBeforeReflow = liveTick.get()

  // Trigger a tab bar reflow while the tooltip is open by inserting a channel before tab-add
  fixtureChannels.set([...denseChannels, makeChannel('reflow_channel', 'reflow_channel_live')])
  await until(
    () => !!nodeFor('tab-reflow_channel') && bounds('tab-add').x !== beforeReflow.addRect.x,
    'tab-add reflows after channel insertion',
  )
  await hoverNative('tab-add')
  await until(
    () => current().getPaintedText().includes('Add new channel'),
    'tooltip stays open / reopens after reflow',
  )
  await Bun.sleep(100)

  const afterReflow = assertTooltipPlacement(denseWidth, denseHeight, 'dense after reflow')
  assert(
    liveTick.get() > ticksBeforeReflow,
    'live chat traffic keeps advancing while tooltip is open during reflow',
  )

  // Rapid repeated pointer clicks while live updates continue
  const rapidCount = 5
  const rapidClicksBefore = addClicks.get()
  const ticksBeforeRapid = liveTick.get()
  for (let index = 0; index < rapidCount; index++) {
    await clickNative('tab-add')
    await Bun.sleep(30)
  }
  await until(
    () => addClicks.get() === rapidClicksBefore + rapidCount,
    'all rapid clicks on tab-add are delivered under live traffic',
  )
  assert(
    liveTick.get() > ticksBeforeRapid,
    'live chat traffic does not stall during rapid pointer clicks',
  )

  // Rapid hover/leave cycle + keyboard activation
  for (let index = 0; index < 3; index++) {
    await moveAway()
    await Bun.sleep(30)
    await hoverNative('tab-add')
    await Bun.sleep(30)
  }
  await until(
    () => current().getPaintedText().includes('Add new channel'),
    'tooltip opens cleanly after rapid hover cycles',
  )
  assertTooltipPlacement(denseWidth, denseHeight, 'dense after rapid hover cycles')

  const keyClicksBefore = addClicks.get()
  current().focusElement(idFor('tab-add'))
  current().simulateKeystrokes('enter')
  await until(
    () => addClicks.get() === keyClicksBefore + 1,
    'keyboard Enter activates tab-add while live updates run',
  )

  const denseScreenshot = await captureGuiQaDisplay(`after-dense-live-${denseWidth}`)
  screenshots.push(denseScreenshot)
  measurements.push({
    name: 'dense-live-reflow',
    width: denseWidth,
    rows: denseRows.size,
    beforeReflow,
    afterReflow,
    rapidClicksDelivered: rapidCount,
    liveTicksObserved: liveTick.get(),
    screenshotPath: denseScreenshot,
  })

  await Bun.write(
    join(session, 'add-channel-tooltip-result.json'),
    JSON.stringify({ ok: true, measurements, screenshots }, null, 2),
  )
} catch (error) {
  await captureGuiQaDisplay('add-channel-tooltip-failure')
  await Bun.write(
    join(session, 'add-channel-tooltip-failure.json'),
    JSON.stringify({ error: String(error), text: renderer?.getPaintedText() }, null, 2),
  )
  throw error
} finally {
  if (liveTimer) clearInterval(liveTimer)
  await manager.quit()
  await backend.dispose()
}
process.exit(0)

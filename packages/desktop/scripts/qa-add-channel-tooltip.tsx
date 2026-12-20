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

const fixtureWidth = createStore(650)
const addClicks = createStore(0)
const backend = getDesktopBackend()
const session = process.env.TWIRCHAT_QA_SESSION_DIR
assert(session)
let renderer: Renderer | undefined

const channels: NonNullable<Parameters<typeof ChannelTabBar>[0]['tabs']>['watchedChannels'] = [
  {
    id: 'lanoreeazy',
    platform: 'twitch',
    displayName: 'lanoreeazy',
    channelSlug: 'lanoreeazy',
    createdAt: 0,
  },
  {
    id: 'combined',
    platform: 'twitch',
    displayName: 'satont, oceanofapathy',
    channelSlug: 'satont',
    createdAt: 0,
  },
  {
    id: 'linaryx',
    platform: 'twitch',
    displayName: 'linaryx',
    channelSlug: 'linaryx',
    createdAt: 0,
  },
  { id: 'dapzer', platform: 'twitch', displayName: 'dapzer', channelSlug: 'dapzer', createdAt: 0 },
]

function Content() {
  const active = useGpuixRequired()
  const width = useStore(fixtureWidth)
  React.useEffect(() => {
    assert(active instanceof NativeRenderer)
    renderer = nativeWindow(active)
  }, [active])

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
          watchedLiveStatuses: new Map([
            ['lanoreeazy', { isLive: true }],
            ['dapzer', { isLive: true }],
          ]),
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
      />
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
  await Bun.$`/usr/bin/xdotool mousemove ${Math.round(win.x + 20)} ${Math.round(win.y + 160)}`.quiet()
}

async function clickNative(testId: string) {
  const win = getNativeQaWindowGeometry('TwirChat')
  const { x, y, width, height } = bounds(testId)
  const centerX = Math.round(win.x + x + width / 2)
  const centerY = Math.round(win.y + y + height / 2)
  await Bun.$`/usr/bin/xdotool mousemove ${centerX} ${centerY} click 1`.quiet()
}

const screenshots: string[] = []
const measurements: Array<Record<string, unknown>> = []

try {
  await manager.start()
  await until(() => !!renderer && !!nodeFor('tab-add'), 'tab bar mounts')
  await current().setWindowBounds({ width: 900, height: 220 })
  fixtureWidth.set(900)
  await Bun.sleep(150)
  await focusNativeQaWindow('TwirChat')

  // Compute exact width where tab-add sits near the right edge of the window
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

    const addRect = bounds('tab-add')
    const tooltipNode = nodeFor('tab-add-tooltip')
    const tooltipRect = tooltipNode ? current().getPaintedElementBounds(tooltipNode.id) : null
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

    assert(tooltipRect, `tooltip bounds painted at ${item.width}`)
    assert(
      tooltipRect.x >= 0 && tooltipRect.x + tooltipRect.width <= item.width,
      `tooltip stays within window horizontally at ${item.width}`,
    )
    assert(
      tooltipRect.y >= 0 && tooltipRect.y + tooltipRect.height <= 220,
      `tooltip stays within window vertically at ${item.width}`,
    )
    assert(
      tooltipRect.y >= addRect.y + addRect.height,
      `tooltip sits below tab-add without covering it at ${item.width}`,
    )
    assert.equal(
      clicksAfter,
      clicksBefore + 1,
      `clicking tab-add while tooltip is open triggers onAddChannel at ${item.width}`,
    )
  }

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
  await manager.quit()
  await backend.dispose()
}
process.exit(0)

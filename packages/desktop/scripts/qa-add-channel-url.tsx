if (process.env.TWIRCHAT_GUI_QA !== '1') throw new Error('Use the isolated qa:gui launcher.')
const { assertGuiQaEnvironment } = await import('../src/services/gui-qa')
assertGuiQaEnvironment()
await import('../src/gpuix/native-bootstrap')

import assert from 'node:assert/strict'

import { z } from 'zod'

import type { DesktopBackend } from '../src/gpuix/backend/contract'

const React = await import('react')
const { createRenderer, createRoot, startFrameLoop, TooltipProvider } = await import('@gpuix/react')
const { BackendContext } = await import('../src/gpuix/backend-context')
const { createDesktopEvents } = await import('../src/gpuix/backend/events')
const { actionBindingsStore, observeNativeHotkeyPlan, registerHotkeyContext, setHotkeyRoute } =
  await import('../src/gpuix/state/action-bindings')
const { handleGlobalKeyDown } = await import('../src/gpuix/state/hotkeys')
const { AddChannelModal } = await import('../src/gpuix/components/AddChannelModal')
const { nativeWindow } = await import('../src/gpuix/native-window')
const { focusNativeQaWindow } = await import('./qa-x11')

interface AutomationNode {
  id: number
  testId?: string
  children?: AutomationNode[]
}

const automationNodeSchema: z.ZodType<AutomationNode> = z.lazy(() =>
  z.object({
    id: z.number(),
    testId: z.string().optional(),
    children: z.array(automationNodeSchema).optional(),
  }),
)

actionBindingsStore.update({
  loaded: true,
  value: {
    legacyNavigation: false,
    bindings: [
      {
        id: 'qa-accept',
        name: 'accept',
        enabled: true,
        category: 'popupWindow',
        action: 'accept',
        keys: ['ctrl+y'],
        arguments: [],
      },
      {
        id: 'qa-reject',
        name: 'reject',
        enabled: true,
        category: 'popupWindow',
        action: 'reject',
        keys: ['ctrl+r'],
        arguments: [],
      },
    ],
  },
})

const stopBase = registerHotkeyContext({
  id: 'base',
  windowId: 'main',
  category: 'window',
  handlers: {},
})
const stopRoute = setHotkeyRoute('main', ['base'], 1)
const renderer = createRenderer()
renderer.init({
  title: 'AddChannel URL QA',
  appId: process.env.TWIRCHAT_QA_APP_ID,
  focus: false,
  width: 800,
  height: 600,
})
const stopNativePlan = observeNativeHotkeyPlan('main', (plan) =>
  renderer.setHotkeyPlan(JSON.stringify(plan)),
)
const root = createRoot(renderer, { onKeyDown: (event) => handleGlobalKeyDown(event) })
const loop = startFrameLoop(renderer)

const backend: DesktopBackend = {
  events: createDesktopEvents(),
  api: new Proxy(
    {},
    {
      get(_target, property) {
        if (property === 'getPluginTransports') return () => []
        return () => Promise.resolve(null)
      },
    },
  ),
}

const added: [string, string][] = []
let closed = 0

function flattenNodes(node: AutomationNode): AutomationNode[] {
  return [node, ...(node.children ?? []).flatMap((child) => flattenNodes(child))]
}

try {
  root.render(
    React.createElement(
      BackendContext.Provider,
      { value: backend },
      React.createElement(
        TooltipProvider,
        null,
        React.createElement(AddChannelModal, {
          onConfirm: (platform: string, slug: string) => {
            added.push([platform, slug])
          },
          onCreateFeed: async () => {},
          onCancel: () => {
            closed++
          },
        }),
      ),
    ),
  )

  await Bun.sleep(250)
  await focusNativeQaWindow('AddChannel URL QA')

  const nodes = () =>
    flattenNodes(automationNodeSchema.parse(JSON.parse(renderer.getAutomationTree())))
  const find = (id: string) => {
    const node = nodes().find((item) => item.testId === id)
    assert.ok(node, `Missing ${id}`)
    return node
  }
  const press = async (keys: string) => {
    renderer.simulateKeystrokes(keys)
    await Bun.sleep(150)
  }
  const click = async (id: string) => {
    const bounds = renderer.getElementBounds(find(id).id)
    assert.ok(bounds, `Missing bounds for ${id}`)
    renderer.simulateClick(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2, 0)
    await Bun.sleep(150)
  }
  const typeText = async (text: string) => {
    renderer.focusElement(find('add-channel-input').id)
    await press('ctrl-a')
    await press('backspace')
    await press(text.split('').join(' '))
  }
  const pasteUrl = async (url: string, startPlatform: string) => {
    await typeText(url)
    await press('ctrl-a')
    await press('ctrl-c')
    await click(`add-platform-${startPlatform}`)
    renderer.focusElement(find('add-channel-input').id)
    await press('ctrl-a')
    await press('backspace')
    await press('ctrl-v')
  }

  // Normal window size (800x600): test pasting URLs for all 4 platforms
  await pasteUrl('https://www.twitch.tv/Mellkam', 'kick')
  assert.ok(renderer.getPaintedText().includes('mellkam'))
  assert.ok(!renderer.getPaintedText().includes('twitch.tv'))
  await press('ctrl-y')

  await pasteUrl('https://kick.com/Mellkam', 'twitch')
  assert.ok(renderer.getPaintedText().includes('mellkam'))
  assert.ok(!renderer.getPaintedText().includes('kick.com'))
  await press('ctrl-y')

  await pasteUrl('https://www.youtube.com/@Mellkam/live', 'twitch')
  assert.ok(renderer.getPaintedText().includes('@Mellkam'))
  assert.ok(!renderer.getPaintedText().includes('youtube.com'))
  await press('ctrl-y')

  await pasteUrl('https://live.vkvideo.ru/Mellkam', 'twitch')
  assert.ok(renderer.getPaintedText().includes('mellkam'))
  assert.ok(!renderer.getPaintedText().includes('vkvideo.ru'))
  await press('ctrl-y')

  // Small window size (320x500): test typing a URL and pasting a UC channel ID
  await nativeWindow(renderer).setWindowBounds({ width: 320, height: 500 })
  await Bun.sleep(200)

  await click('add-platform-vkplay')
  await typeText('https://www.twitch.tv/popout/mellkam/chat')
  await press('ctrl-y')

  await pasteUrl('https://www.youtube.com/channel/UCX6OQ3DkcsbYNE6H8uQQuVA/live', 'twitch')
  assert.ok(renderer.getPaintedText().includes('UCX6OQ3DkcsbYNE6H8uQQuVA'))
  assert.ok(!renderer.getPaintedText().includes('youtube.com'))
  await press('ctrl-y')

  assert.deepEqual(added, [
    ['twitch', 'mellkam'],
    ['kick', 'mellkam'],
    ['youtube', '@Mellkam'],
    ['vkplay', 'mellkam'],
    ['twitch', 'mellkam'],
    ['youtube', 'UCX6OQ3DkcsbYNE6H8uQQuVA'],
  ])

  await press('ctrl-r')
  assert.equal(closed, 1)
} finally {
  stopNativePlan()
  stopRoute()
  stopBase()
  root.unmount()
  loop.stop()
}
process.exit(0)

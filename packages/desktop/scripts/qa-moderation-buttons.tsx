import assert from 'node:assert/strict'
import { join } from 'node:path'

import type { GpuixRenderer } from '@gpuix/native'
import { DEFAULT_MODERATION_BUTTONS } from '@twirchat/shared/moderation-buttons'
import { DEFAULT_SETTINGS, type NormalizedChatMessage } from '@twirchat/shared/types'
import { DEFAULT_MODERATION_SETTINGS } from '@twirchat/shared/user-profile'

import { assertGuiQaEnvironment } from '../src/services/gui-qa'

assertGuiQaEnvironment()
await import('../src/gpuix/native-bootstrap')

const React = await import('react')
const { useGpuixRequired } = await import('@gpuix/react')
const { GpuixRenderer: NativeRenderer } = await import('@gpuix/native')
const { createDesktopEvents } = await import('../src/gpuix/backend/events')
const { getDesktopBackend } = await import('../src/gpuix/backend/server')
const { ChatMessage } = await import('../src/gpuix/components/ChatMessage')
const { SettingsPanel } = await import('../src/gpuix/components/SettingsPanel')
const { settingsStore } = await import('../src/gpuix/state/app')
const { useStore } = await import('../src/gpuix/state/use-store')
const { DesktopWindowManager } = await import('../src/gpuix/window-manager')
const { nativeWindow } = await import('../src/gpuix/native-window')
const { setLanguage } = await import('../src/i18n')
const { captureGuiQaDisplay } = await import('../src/services/gui-qa-screenshot')
const { createStore } = await import('../src/state/create-store')
const sharp = (await import('sharp')).default
const { focusNativeQaWindow } = await import('./qa-x11')

import type { ChatModerationAction } from '../src/gpuix/moderation-buttons'

const session = process.env.TWIRCHAT_QA_SESSION_DIR
assert(session)

interface ModerationEvent {
  messageId: string
  action: ChatModerationAction
}

const recordedActions: ModerationEvent[] = []

const viewMode = createStore<'chat-compact' | 'chat-modern' | 'settings'>('chat-compact')

const SAMPLE_MESSAGES: readonly NormalizedChatMessage[] = [
  {
    id: 'msg-1',
    platform: 'twitch',
    channelId: 'qa',
    author: {
      id: '1001',
      username: 'etonelexot',
      displayName: 'EtoNeLexot',
      color: '#ef4444',
      badges: [
        { id: 'vip-1', type: 'twitch', text: 'VIP' },
        { id: 'sub-1', type: 'twitch', text: 'SUB' },
      ],
    },
    text: '!!!! Если не переобуваться, то ноги вонять будут!!',
    emotes: [],
    timestamp: new Date(2026, 11, 5, 16, 2, 14),
    type: 'message',
  },
  {
    id: 'msg-2',
    platform: 'twitch',
    channelId: 'qa',
    author: {
      id: '1002',
      username: 'viewer42',
      displayName: 'Viewer42',
      color: '#60a5fa',
      badges: [{ id: 'sub-2', type: 'twitch', text: '6M' }],
    },
    text: 'GG nice play! Those 5m and 10m timeout buttons right next to ban/warn/delete are super handy.',
    emotes: [],
    timestamp: new Date(2026, 11, 5, 16, 2, 27),
    type: 'message',
  },
  {
    id: 'msg-3',
    platform: 'twitch',
    channelId: 'qa',
    author: {
      id: '1003',
      username: 'spammer99',
      displayName: 'Spammer99',
      color: '#f59e0b',
      badges: [],
    },
    text: 'Deleted spam message (delete button is disabled, ban/timeout stay active)',
    emotes: [],
    timestamp: new Date(2026, 11, 5, 16, 2, 41),
    type: 'message',
  },
  {
    id: 'msg-4',
    platform: 'kick',
    channelId: 'qa',
    author: {
      id: '2001',
      username: 'kickviewer',
      displayName: 'KickViewer',
      color: '#53fc18',
      badges: [{ id: 'kick-sub', type: 'kick', text: 'SUB' }],
    },
    text: 'Kick message — Twitch-only Warn button is automatically hidden here.',
    emotes: [],
    timestamp: new Date(2026, 11, 5, 16, 2, 55),
    type: 'message',
  },
]

const backend = getDesktopBackend()
let durableSettings = structuredClone(DEFAULT_SETTINGS)
backend.api.getSettings = async () => structuredClone(durableSettings)
backend.api.saveSettings = async (next) => {
  durableSettings = structuredClone(next)
  return durableSettings
}
backend.api.getModerationSettings = async () => structuredClone(DEFAULT_MODERATION_SETTINGS)
backend.api.getAppVersion = async () => 'QA isolated'
backend.events = createDesktopEvents()

settingsStore.set(structuredClone(DEFAULT_SETTINGS))
setLanguage('en')

let renderer: GpuixRenderer | undefined

function Content() {
  const active = useGpuixRequired()
  const mode = useStore(viewMode)
  React.useEffect(() => {
    assert(active instanceof NativeRenderer)
    renderer = active
  }, [active])

  if (mode === 'settings') {
    return React.createElement(
      'div',
      {
        style: {
          display: 'flex',
          flexDirection: 'column',
          width: '100%',
          height: '100%',
          backgroundColor: '#121216',
        },
      },
      React.createElement(SettingsPanel),
    )
  }

  const chatTheme = mode === 'chat-compact' ? 'compact' : 'modern'
  return React.createElement(
    'div',
    {
      style: {
        display: 'flex',
        flexDirection: 'column',
        width: '100%',
        height: '100%',
        backgroundColor: '#121216',
        paddingTop: 8,
        paddingBottom: 8,
      },
    },
    ...SAMPLE_MESSAGES.map((row) =>
      React.createElement(ChatMessage, {
        key: row.id,
        message: row,
        fontSize: 14,
        chatTheme,
        showTimestamp: true,
        timestampFormat: 'hh:MM A',
        showAvatar: chatTheme === 'modern',
        showBadges: true,
        showPlatformIcon: true,
        showPlatformColorStripe: true,
        canModerate: true,
        moderationButtons: DEFAULT_MODERATION_BUTTONS,
        moderationOutcome: row.id === 'msg-3' ? { label: 'Deleted', isTombstone: true } : undefined,
        onModerate: (message, action) => {
          recordedActions.push({ messageId: message.id, action })
        },
        visible: true,
      }),
    ),
  )
}

const manager = new DesktopWindowManager(
  backend,
  () => React.createElement(Content),
  () => {},
)

function current(): GpuixRenderer {
  assert(renderer)
  return renderer
}

interface AutomationNode {
  id: number
  testId?: string
  text?: string
  children?: AutomationNode[]
}

function collectNodes(node: AutomationNode): AutomationNode[] {
  return [node, ...(node.children ?? []).flatMap(collectNodes)]
}

function nodes(): AutomationNode[] {
  const tree: AutomationNode = JSON.parse(current().getAutomationTree())
  return collectNodes(tree)
}

async function until(check: () => boolean, label: string): Promise<void> {
  const deadline = performance.now() + 8000
  while (!check()) {
    assert(performance.now() < deadline, `Timed out: ${label}`)
    await Bun.sleep(25)
  }
}

function clickTestId(testId: string): void {
  const node = nodes().find((entry) => entry.testId === testId)
  assert.ok(node, `Missing node ${testId}`)
  const rect = current().getElementBounds(node.id)
  assert.ok(rect, `Missing bounds for ${testId}`)
  const x = rect.x + rect.width / 2
  const y = rect.y + rect.height / 2
  current().simulateMouseMove(x, y)
  current().simulateMouseDown(x, y, 0)
  current().simulateMouseUp(x, y, 0)
}

async function captureCropped(
  name: string,
  crop: { left: number; top: number; width: number; height: number },
): Promise<string> {
  const fullPath = await captureGuiQaDisplay(name)
  const croppedPath = join(session, `${name}-cropped.png`)
  await sharp(fullPath).extract(crop).toFile(croppedPath)
  return croppedPath
}

try {
  await manager.start()
  await until(
    () => !!renderer && nodes().some((node) => node.testId === 'chat-mod-buttons-msg-1'),
    'initial compact chat mount',
  )
  await focusNativeQaWindow('TwirChat')
  const window = nativeWindow(current())
  await window.setWindowBounds({ x: 20, y: 20, width: 780, height: 220 })
  await Bun.sleep(400)

  // Move pointer out of the way so hover highlights don't clutter the capture.
  current().simulateMouseMove(770, 210)
  await Bun.sleep(250)
  const chatCompactShot = await captureCropped('mod-buttons-chat-compact', {
    left: 20,
    top: 20,
    width: 780,
    height: 220,
  })

  // Verify Kick omits Twitch-only Warn button.
  assert.equal(
    nodes().some((node) => node.testId === 'chat-mod-btn-msg-4-warn'),
    false,
    'Kick message should not render Twitch-only warn button',
  )

  // Click real moderation buttons via native pointer events.
  clickTestId('chat-mod-btn-msg-1-timeout-5m')
  clickTestId('chat-mod-btn-msg-1-ban')
  clickTestId('chat-mod-btn-msg-1-warn')
  clickTestId('chat-mod-btn-msg-1-delete')
  // Clicking delete on an already-deleted message must be a no-op.
  clickTestId('chat-mod-btn-msg-3-delete')
  await Bun.sleep(150)

  assert.deepEqual(
    recordedActions.map((entry) => [entry.messageId, entry.action.action]),
    [
      ['msg-1', 'timeout'],
      ['msg-1', 'ban'],
      ['msg-1', 'warn'],
      ['msg-1', 'delete_message'],
    ],
  )
  const firstAction = recordedActions[0]?.action
  assert.ok(firstAction && firstAction.action === 'timeout')
  assert.equal(firstAction.durationSeconds, 300)

  // Modern layout screenshot.
  viewMode.set('chat-modern')
  await Bun.sleep(300)
  await window.setWindowBounds({ x: 20, y: 20, width: 780, height: 310 })
  await Bun.sleep(300)
  current().simulateMouseMove(770, 300)
  await Bun.sleep(250)
  const chatModernShot = await captureCropped('mod-buttons-chat-modern', {
    left: 20,
    top: 20,
    width: 780,
    height: 310,
  })

  // Settings -> Moderation screenshot & interaction check.
  viewMode.set('settings')
  await window.setWindowBounds({ x: 20, y: 20, width: 1120, height: 920 })
  await until(
    () => nodes().some((node) => node.testId === 'settings-category-moderation'),
    'settings panel mount',
  )
  await Bun.sleep(200)
  clickTestId('settings-category-moderation')
  await until(
    () => nodes().some((node) => node.testId === 'moderation-buttons-editor'),
    'moderation settings editor mount',
  )
  await Bun.sleep(300)
  current().simulateMouseMove(1100, 900)
  await Bun.sleep(250)
  const settingsShot = await captureCropped('mod-buttons-settings', {
    left: 20,
    top: 20,
    width: 1120,
    height: 920,
  })

  // Scroll the settings pane down so the lower cards and quick-add buttons are visible.
  for (let step = 0; step < 6; step++) {
    current().simulateScrollWheel(680, 500, 0, -160)
    await Bun.sleep(60)
  }
  await Bun.sleep(250)

  // Toggle Warn off and click +1h to add a new timeout button.
  clickTestId('mod-btn-toggle-warn')
  clickTestId('mod-btn-add-1h')
  await until(
    () => nodes().some((node) => node.testId === 'mod-btn-card-timeout-1h'),
    'added 1h timeout button card',
  )
  await Bun.sleep(250)
  current().simulateMouseMove(1100, 900)
  await Bun.sleep(200)
  const settingsEditedShot = await captureCropped('mod-buttons-settings-bottom', {
    left: 20,
    top: 20,
    width: 1120,
    height: 920,
  })

  await Bun.write(
    join(session, 'qa-moderation-buttons-result.json'),
    JSON.stringify(
      {
        ok: true,
        screenshots: {
          chatCompactShot,
          chatModernShot,
          settingsShot,
          settingsEditedShot,
        },
        recordedActions,
      },
      null,
      2,
    ),
  )
  console.log('Moderation buttons QA passed.', {
    chatCompactShot,
    chatModernShot,
    settingsShot,
    settingsEditedShot,
  })
} finally {
  await manager.quit()
  await Bun.sleep(100)
}
process.exit(0)

import assert from 'node:assert/strict'
import { join } from 'node:path'

import type { GpuixRenderer } from '@gpuix/native'
import type { NormalizedChatMessage } from '@twirchat/shared/types'
import { z } from 'zod'

import { assertGuiQaEnvironment } from '../src/services/gui-qa'
import { captureGuiQaDisplay } from '../src/services/gui-qa-screenshot'
import { focusNativeQaWindow } from './qa-x11'

assertGuiQaEnvironment()
await import('../src/gpuix/native-bootstrap')

const React = await import('react')
const { useGpuixRequired } = await import('@gpuix/react')
const { GpuixRenderer: NativeRenderer } = await import('@gpuix/native')
const { getDesktopBackend } = await import('../src/gpuix/backend/server')
const { DesktopWindowManager } = await import('../src/gpuix/window-manager')
const { nativeWindow } = await import('../src/gpuix/native-window')
const { ChatMessage } = await import('../src/gpuix/components/ChatMessage')
const { NewYearSnow } = await import('../src/gpuix/components/theme-attribute/new-year/NewYearSnow')
const { settingsStore } = await import('../src/gpuix/state/app')
const { registerHotkeyActions } = await import('../src/gpuix/state/hotkeys')
const { clearMessageRowMouseDown, recordMessageRowMouseDown } =
  await import('../src/gpuix/message-row-click')
const { formatMessageTime } = await import('../src/gpuix/timestamp-format')

const session = z.string().min(1).parse(process.env.TWIRCHAT_QA_SESSION_DIR)

const boundsSchema = z.object({
  x: z.number(),
  y: z.number(),
  width: z.number(),
  height: z.number(),
})
interface AutomationNode {
  id: number
  type: string
  testId?: string
  text?: string
  bounds?: z.infer<typeof boundsSchema>
  children: AutomationNode[]
}
const nodeSchema: z.ZodType<AutomationNode> = z.lazy(() =>
  z.object({
    id: z.number(),
    type: z.string(),
    testId: z.string().optional(),
    text: z.string().optional(),
    bounds: boundsSchema.optional(),
    children: z.array(nodeSchema).default([]),
  }),
)

// 1x1 PNG data URL for deterministic offline emote image testing (FFZ direct path).
const TINY_PNG_DATA_URL =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='

const timestamp = new Date('2026-11-14T14:14:30Z')
const formattedTime = formatMessageTime(timestamp, 'HH:MM:SS')

const firstMsg: NormalizedChatMessage = {
  id: 'msg-first',
  platform: 'twitch',
  channelId: 'qa',
  author: { id: 'u1', username: 'viewer42', displayName: 'Viewer42', color: '#7dd3fc', badges: [] },
  text: 'hello Kappa world https://example.invalid/chat',
  emotes: [
    {
      id: 'ffz-kappa',
      name: 'Kappa',
      imageUrl: TINY_PNG_DATA_URL,
      provider: 'ffz',
      positions: [{ start: 6, end: 10 }],
    },
  ],
  timestamp,
  type: 'message',
  metadata: { firstMessage: true },
}

const emoteOnlyMsg: NormalizedChatMessage = {
  id: 'msg-emotes',
  platform: 'twitch',
  channelId: 'qa',
  author: { id: 'u2', username: 'linaryx', displayName: 'Linaryx', color: '#a78bfa', badges: [] },
  text: 'Kappa LULW',
  emotes: [
    {
      id: 'ffz-kappa',
      name: 'Kappa',
      imageUrl: TINY_PNG_DATA_URL,
      provider: 'ffz',
      positions: [{ start: 0, end: 4 }],
    },
    {
      id: 'ffz-lulw',
      name: 'LULW',
      imageUrl: TINY_PNG_DATA_URL,
      provider: 'ffz',
      positions: [{ start: 6, end: 9 }],
    },
  ],
  timestamp,
  type: 'message',
}

const secondMsg: NormalizedChatMessage = {
  id: 'msg-second',
  platform: 'twitch',
  channelId: 'qa',
  author: { id: 'u3', username: 'satont', displayName: 'Satont', color: '#4ade80', badges: [] },
  text: 'second line message',
  emotes: [],
  timestamp,
  type: 'message',
}

const messages = [firstMsg, emoteOnlyMsg, secondMsg]

let renderer: GpuixRenderer | undefined
let userCardClicks = 0

function Fixture() {
  const active = useGpuixRequired()
  React.useEffect(() => {
    assert(active instanceof NativeRenderer)
    renderer = active
  }, [active])
  React.useEffect(
    () =>
      registerHotkeyActions(
        {
          openAddChannel: () => {},
          openTabSelector: () => {},
          isChatActive: () => true,
        },
        'main',
      ),
    [],
  )
  return (
    <div
      style={{
        position: 'relative',
        display: 'flex',
        flexDirection: 'column',
        width: '100%',
        height: '100%',
        backgroundColor: '#16161c',
        selectionColor: 'rgba(139, 92, 246, 0.35)',
      }}
    >
      <div
        testId="chat-messages"
        onMouseDown={(event) => {
          if (event.button === 0 && !event.isRightClick) recordMessageRowMouseDown(event)
        }}
        onMouseUp={(event) => {
          if (event.button === 0 && !event.isRightClick) clearMessageRowMouseDown()
        }}
        style={{
          flexGrow: 1,
          display: 'flex',
          flexDirection: 'column',
          userSelect: 'text',
        }}
      >
        {messages.map((message) => (
          <div key={message.id} testId={`row-${message.id}`}>
            <ChatMessage
              message={message}
              fontSize={15}
              chatTheme="compact"
              showTimestamp
              timestampFormat="HH:MM:SS"
              showAvatar
              showBadges
              visible
              onOpenUserCard={() => {
                userCardClicks += 1
              }}
            />
          </div>
        ))}
      </div>
      {/* Both the real NewYearSnow overlay AND a pointerEvents:none + userSelect:none overlay
          must never block mouse selection underneath. */}
      <NewYearSnow />
      <div
        testId="transparent-overlay"
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          right: 0,
          bottom: 0,
          pointerEvents: 'none',
          userSelect: 'none',
        }}
      />
    </div>
  )
}

const backend = getDesktopBackend()
const manager = new DesktopWindowManager(
  backend,
  () => <Fixture />,
  () => {},
)

function current(): GpuixRenderer {
  assert(renderer)
  return renderer
}
function flatten(node: AutomationNode): AutomationNode[] {
  return [node, ...node.children.flatMap(flatten)]
}
function tree(): AutomationNode {
  return nodeSchema.parse(JSON.parse(current().getAutomationTree()))
}
function find(testId: string): AutomationNode {
  const node = flatten(tree()).find((entry) => entry.testId === testId)
  assert(node?.bounds, `Missing painted ${testId}`)
  return node
}
function findText(substring: string): AutomationNode {
  const node = flatten(tree()).find(
    (entry) => entry.children.length === 0 && entry.text?.includes(substring) && entry.bounds,
  )
  assert(node?.bounds, `Missing painted text containing ${substring}`)
  return node
}
function findBounds(testId: string): z.infer<typeof boundsSchema> {
  const result = find(testId).bounds
  assert(result, `Missing painted bounds for ${testId}`)
  return result
}
function findTextBounds(substring: string): z.infer<typeof boundsSchema> {
  const result = findText(substring).bounds
  assert(result, `Missing painted text bounds for ${substring}`)
  return result
}
async function until(check: () => boolean, label: string): Promise<void> {
  const deadline = performance.now() + 8000
  while (!check()) {
    assert(performance.now() < deadline, `Timed out: ${label}`)
    await Bun.sleep(20)
  }
}
async function dragPoints(start: { x: number; y: number }, end: { x: number; y: number }) {
  current().clearSelection()
  await Bun.sleep(40)
  current().simulateMouseDown(start.x, start.y, 0)
  for (let step = 1; step <= 10; step++) {
    current().simulateMouseMove(
      start.x + ((end.x - start.x) * step) / 10,
      start.y + ((end.y - start.y) * step) / 10,
      0,
    )
    await Bun.sleep(12)
  }
  current().simulateMouseUp(end.x, end.y, 0)
  await Bun.sleep(80)
  return current().getSelectedText()
}

try {
  // Activate New Year theme so NewYearSnow renders its full-chat snowfall overlay.
  const loaded = await backend.api.getSettings()
  settingsStore.set({ ...loaded, theme: 'new-year' })

  await manager.start()
  await until(
    () =>
      Boolean(renderer) &&
      flatten(tree()).some((node) => node.testId === 'new-year-snow') &&
      flatten(tree()).some((node) => node.testId === 'row-msg-second'),
    'initial paint with NewYearSnow',
  )
  await focusNativeQaWindow('TwirChat')
  await nativeWindow(current()).setWindowBounds({ x: 20, y: 20, width: 860, height: 320 })
  await Bun.sleep(400)

  // 1. Drag across row 1 (under NewYearSnow + transparent-overlay):
  //    must include timestamp with space, author, text, emote name "Kappa", and link,
  //    and must exclude Avatar initials ("VI") and "FIRST MESSAGE" badge!
  const row1 = findBounds('row-msg-first')
  const selectedRow1 = await dragPoints(
    { x: row1.x + 10, y: row1.y + row1.height / 2 },
    { x: row1.x + row1.width - 12, y: row1.y + row1.height / 2 },
  )
  assert.equal(
    selectedRow1,
    `${formattedTime} Viewer42: hello Kappa world https://example.invalid/chat`,
    'Drag under NewYearSnow must select timestamp, author, text, emote alt, and link without avatar initials or first-message badge',
  )
  assert.equal(
    userCardClicks,
    0,
    'Dragging across an author name must not open the user card on release',
  )

  const screenshot = await captureGuiQaDisplay('chat-selection-active')

  // 2. Right-click while selected must preserve selection and show "Copy selection" in menu.
  current().simulateMouseDown(row1.x + 120, row1.y + row1.height / 2, 2)
  current().simulateMouseUp(row1.x + 120, row1.y + row1.height / 2, 2)
  await until(
    () => flatten(tree()).some((node) => node.testId === 'message-actions-menu'),
    'context menu open',
  )
  assert.equal(
    current().getSelectedText(),
    selectedRow1,
    'Right-clicking must preserve active chat selection',
  )
  const menuText = current().getPaintedText().join('\n')
  assert(
    menuText.includes('Copy selection') || menuText.includes('Скопировать выделенное'),
    'Context menu must offer Copy selection when text is selected',
  )

  // 3. Escape closes the menu first, then a second Escape clears active text selection.
  current().simulateKeystrokes('escape')
  await until(
    () => !flatten(tree()).some((node) => node.testId === 'message-actions-menu'),
    'context menu closed by Escape',
  )
  assert.equal(current().getSelectedText(), selectedRow1, 'First Escape closes menu only')
  current().simulateKeystrokes('escape')
  await until(() => current().getSelectedText() === null, 'second Escape clears selection')

  // 4. Drag across emote-only message copies both emote names cleanly.
  const row2 = findBounds('row-msg-emotes')
  const selectedEmotes = await dragPoints(
    { x: row2.x + 10, y: row2.y + row2.height / 2 },
    { x: row2.x + row2.width - 12, y: row2.y + row2.height / 2 },
  )
  assert.equal(selectedEmotes, `${formattedTime} Linaryx: Kappa LULW`)

  // 5. Drag starting in row padding (top edge of row 3) inside userSelect:text still selects.
  const row3 = findBounds('row-msg-second')
  const word3 = findTextBounds('second')
  const selectedFromPadding = await dragPoints(
    { x: word3.x + 2, y: row3.y + 1 },
    { x: row3.x + row3.width - 12, y: row3.y + row3.height / 2 },
  )
  assert.equal(selectedFromPadding, 'second line message')

  // 6. Drag ending ON an author name must not open user card, while normal click DOES open it.
  const author3 = findBounds('chat-author-twitch-msg-second')
  const dragOntoAuthor = await dragPoints(
    { x: word3.x + word3.width, y: word3.y + word3.height / 2 },
    { x: author3.x + author3.width / 2, y: author3.y + author3.height / 2 },
  )
  assert(dragOntoAuthor && dragOntoAuthor.includes('second'), 'Backward drag onto author selects')
  assert.equal(userCardClicks, 0, 'Drag releasing on author name must not trigger user card')

  current().clearSelection()
  await Bun.sleep(40)
  current().simulateClick(author3.x + author3.width / 2, author3.y + author3.height / 2)
  await until(() => userCardClicks === 1, 'ordinary click on author still opens user card')

  // 7. Shift+Click extends an existing selection across messages.
  const selectedFirstOnly = await dragPoints(
    { x: row1.x + 10, y: row1.y + row1.height / 2 },
    { x: row1.x + row1.width - 12, y: row1.y + row1.height / 2 },
  )
  assert.equal(
    selectedFirstOnly,
    `${formattedTime} Viewer42: hello Kappa world https://example.invalid/chat`,
  )
  current().simulateMouseDown(row2.x + row2.width - 12, row2.y + row2.height / 2, 0, 'shift')
  current().simulateMouseUp(row2.x + row2.width - 12, row2.y + row2.height / 2, 0, 'shift')
  await Bun.sleep(80)
  const shiftExtended = current().getSelectedText()
  assert.equal(
    shiftExtended,
    `${formattedTime} Viewer42: hello Kappa world https://example.invalid/chat\n${formattedTime} Linaryx: Kappa LULW`,
    'Shift+Click must extend an active selection across rows',
  )

  const reportPath = join(session, 'chat-selection-result.json')
  await Bun.write(
    reportPath,
    JSON.stringify(
      {
        ok: true,
        selectedRow1,
        selectedEmotes,
        selectedFromPadding,
        dragOntoAuthor,
        shiftExtended,
        userCardClicks,
        screenshot,
      },
      null,
      2,
    ),
  )
  console.log(JSON.stringify({ ok: true, report: reportPath }))
} catch (error) {
  await captureGuiQaDisplay('chat-selection-failure').catch(() => {})
  await Bun.write(
    join(session, 'chat-selection-error.json'),
    JSON.stringify(
      {
        error: String(error),
        selected: renderer?.getSelectedText(),
        userCardClicks,
        painted: renderer?.getPaintedText(),
      },
      null,
      2,
    ),
  )
  throw error
} finally {
  await manager.quit()
  await Bun.sleep(100)
}
process.exit(0)

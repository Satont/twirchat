if (process.env.TWIRCHAT_GUI_QA !== '1') throw new Error('Use the isolated qa:gui launcher.')

import assert from 'node:assert/strict'

import { z } from 'zod'

const { assertGuiQaEnvironment } = await import('../src/services/gui-qa')
assertGuiQaEnvironment()

const React = await import('react')
const { createRenderer, createRoot, startFrameLoop, TooltipProvider } = await import('@gpuix/react')
const { APP_FONT_SIZE_DEFAULT, CHAT_FONT_INHERIT, DEFAULT_SETTINGS } =
  await import('@twirchat/shared/types')
const { BackendContext } = await import('../src/gpuix/backend-context')
const { createDesktopEvents } = await import('../src/gpuix/backend/events')
const { registerBundledFonts } = await import('../src/gpuix/fonts')
const { SettingsPanel } = await import('../src/gpuix/components/settings-panel')
const { ChatAppearanceDialog } =
  await import('../src/gpuix/components/settings-panel/chat/editors/ChatAppearanceDialog')
const { settingsStore } = await import('../src/gpuix/state/app')
const { useStore } = await import('../src/gpuix/state/use-store')
const {
  AppFontSizeContext,
  ChatFontContext,
  FontContext,
  resolveAppFontSize,
  resolveChatFont,
  resolveFont,
  resolveTheme,
  ThemeContext,
} = await import('../src/gpuix/theme-context')
const { systemFonts } = await import('../src/services/system-fonts')
const { captureGuiQaDisplay } = await import('../src/services/gui-qa-screenshot')

interface AutomationNode {
  id: number
  type: string
  testId?: string
  text?: string
  children: AutomationNode[]
}

interface Bounds {
  x: number
  y: number
  width: number
  height: number
}

interface QaRenderer {
  getAutomationTree(): string
  getElementBounds(id: number): Bounds | null
  getAllText(): string[]
  simulateClick(x: number, y: number, button?: number): void
  simulateKeystrokes(keystrokes: string): void
  simulateScrollWheel(x: number, y: number, deltaX: number, deltaY: number): void
  focusElement(id: number): void
}

const automationNodeSchema: z.ZodType<AutomationNode> = z.lazy(() =>
  z.object({
    id: z.number(),
    type: z.string(),
    testId: z.string().optional(),
    text: z.string().optional(),
    children: z.array(automationNodeSchema).default([]),
  }),
)

const width = 1180
const height = 860

let durableSettings = structuredClone(DEFAULT_SETTINGS)
let systemFontCalls = 0

const events = createDesktopEvents()
const apiMethods: Record<string, (...args: unknown[]) => unknown> = {
  getSettings: async () => structuredClone(durableSettings),
  saveSettings: async (value: unknown) => {
    durableSettings = structuredClone(value)
  },
  getAppVersion: async () => '1.0.0-qa',
  getSystemFonts: async (params?: { refresh?: boolean }) => {
    systemFontCalls++
    return systemFonts.list(params)
  },
}
const backend = {
  events,
  api: new Proxy(apiMethods, {
    get(target, property) {
      if (typeof property === 'string' && property in target) return target[property]
      return async () => undefined
    },
  }),
}

const renderer = createRenderer()
renderer.init({
  title: 'TwirChat system font selection QA',
  appId: process.env.TWIRCHAT_QA_APP_ID,
  focus: false,
  width,
  height,
})
registerBundledFonts(renderer)

const automation: QaRenderer = renderer
const root = createRoot(renderer)
startFrameLoop(renderer)

function tree(): AutomationNode | null {
  const parsed: unknown = JSON.parse(automation.getAutomationTree())
  if (parsed === null) return null
  return automationNodeSchema.parse(parsed)
}

function find(testId: string): AutomationNode | undefined {
  const rootNode = tree()
  if (!rootNode) return undefined
  const visit = (node: AutomationNode): AutomationNode | undefined => {
    if (node.testId === testId) return node
    for (const child of node.children) {
      const found = visit(child)
      if (found) return found
    }
    return undefined
  }
  return visit(rootNode)
}

function requireNode(testId: string): AutomationNode {
  const node = find(testId)
  assert.ok(node, `Missing node ${testId}`)
  return node
}

function box(testId: string): Bounds {
  const bounds = automation.getElementBounds(requireNode(testId).id)
  assert.ok(bounds && bounds.width > 0 && bounds.height > 0, `No visible bounds for ${testId}`)
  return bounds
}

async function until(check: () => boolean, label: string, timeoutMs = 8000): Promise<void> {
  const deadline = performance.now() + timeoutMs
  while (!check()) {
    assert.ok(performance.now() < deadline, `Timed out waiting for: ${label}`)
    await Bun.sleep(25)
  }
}

async function clickTestId(testId: string): Promise<void> {
  const bounds = box(testId)
  automation.simulateClick(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2, 0)
  await Bun.sleep(160)
}

async function typeInto(testId: string, value: string): Promise<void> {
  await clickTestId(testId)
  automation.simulateKeystrokes('ctrl-a')
  automation.simulateKeystrokes(
    value
      .split('')
      .map((char) => (char === ' ' ? 'space' : char.toLowerCase()))
      .join(' '),
  )
  await Bun.sleep(200)
}

async function scrollSettingsTo(testId: string): Promise<void> {
  const content = box('settings-content')
  for (let attempt = 0; attempt < 16; attempt++) {
    const node = find(testId)
    const bounds = node ? automation.getElementBounds(node.id) : null
    if (bounds && bounds.y >= 100 && bounds.y + bounds.height <= height - 30) return
    automation.simulateScrollWheel(
      content.x + content.width / 2,
      content.y + content.height / 2,
      0,
      -220,
    )
    await Bun.sleep(90)
  }
  throw new Error(`Could not scroll settings to ${testId}`)
}

function Harness({ view }: { view: 'settings' | 'chat-dialog' }) {
  const settings = useStore(settingsStore) ?? durableSettings
  const theme = resolveTheme(settings)
  const uiFont = resolveFont(settings)
  const appFontSize = resolveAppFontSize(settings)
  const chatFont = resolveChatFont(settings)
  return React.createElement(
    BackendContext.Provider,
    { value: backend },
    <TooltipProvider>
      <ThemeContext.Provider value={theme}>
        <FontContext.Provider value={uiFont}>
          <AppFontSizeContext.Provider value={appFontSize}>
            <ChatFontContext.Provider value={chatFont}>
              <div
                style={{
                  width: '100%',
                  height: '100%',
                  display: 'flex',
                  flexDirection: 'column',
                  backgroundColor: theme.bg,
                }}
              >
                {view === 'settings' ? (
                  <SettingsPanel />
                ) : (
                  <ChatAppearanceDialog settings={settings} onClose={() => {}} />
                )}
              </div>
            </ChatFontContext.Provider>
          </AppFontSizeContext.Provider>
        </FontContext.Provider>
      </ThemeContext.Provider>
    </TooltipProvider>,
  )
}

const availableFonts = await systemFonts.list()
const firstAvailableFont = availableFonts[0]
assert.ok(firstAvailableFont, 'Expected installed system fonts on Linux via fc-list')
const appTargetFont = availableFonts.includes('Georgia')
  ? 'Georgia'
  : (availableFonts.find((name) => /serif|sans/i.test(name)) ?? firstAvailableFont)
const chatTargetFont = availableFonts.includes('JetBrains Mono')
  ? 'JetBrains Mono'
  : (availableFonts.find((name) => /mono/i.test(name)) ?? availableFonts[1] ?? firstAvailableFont)

try {
  settingsStore.set(structuredClone(DEFAULT_SETTINGS))
  root.render(<Harness view="settings" />)
  await until(() => Boolean(find('appearance-app-font-picker')), 'settings appearance mounted')
  await Bun.sleep(200)

  // Lazy loading check: opening Settings must NOT query system fonts until user opens a picker.
  assert.equal(systemFontCalls, 0, 'System fonts should load lazily when picker opens')

  await scrollSettingsTo('appearance-font-preview')
  await Bun.sleep(180)
  const shot1 = await captureGuiQaDisplay('01-settings-fonts-default')
  console.log('SHOT:', shot1)

  // Open App Font picker, filter & pick a system font.
  await clickTestId('appearance-app-font-picker')
  await until(() => Boolean(find('font-picker-modal-app')), 'app font picker modal')
  await until(
    () => systemFontCalls >= 1 && Boolean(find('font-picker-list')),
    'system fonts loaded',
  )
  await Bun.sleep(200)

  // Filter for the target system font so it's highlighted cleanly in the modal preview.
  await typeInto('font-picker-search', appTargetFont.slice(0, 5))
  await until(() => Boolean(find(`font-option-${appTargetFont}`)), 'filtered app target font')
  await Bun.sleep(220)
  const shot2 = await captureGuiQaDisplay('02-app-font-picker-modal')
  console.log('SHOT:', shot2)

  await clickTestId(`font-option-${appTargetFont}`)
  await until(() => !find('font-picker-modal-app'), 'app font picker closed')
  await Bun.sleep(160)

  // Open Chat Font picker, search for a monospace system font, and select it.
  await clickTestId('appearance-chat-font-picker')
  await until(() => Boolean(find('font-picker-modal-chat')), 'chat font picker modal')
  await Bun.sleep(180)
  await typeInto('font-picker-search', chatTargetFont.slice(0, 9))
  await until(() => Boolean(find(`font-option-${chatTargetFont}`)), 'filtered chat target font')
  await Bun.sleep(220)
  const shot3 = await captureGuiQaDisplay('03-chat-font-picker-modal')
  console.log('SHOT:', shot3)

  await clickTestId(`font-option-${chatTargetFont}`)
  await until(() => !find('font-picker-modal-chat'), 'chat font picker closed')
  await Bun.sleep(160)

  // Increase App font size from 14px to 17px and verify live scaling.
  await clickTestId('appearance-app-font-size-inc')
  await clickTestId('appearance-app-font-size-inc')
  await clickTestId('appearance-app-font-size-inc')
  await until(() => settingsStore.get()?.appFontSize === 17, 'app font size increased to 17px')
  await scrollSettingsTo('appearance-font-preview')
  await Bun.sleep(220)

  const shot4 = await captureGuiQaDisplay('04-settings-dual-fonts-selected')
  console.log('SHOT:', shot4)

  // Save settings and verify persistence.
  await clickTestId('settings-save')
  await until(
    () =>
      durableSettings.fontFamily === appTargetFont &&
      durableSettings.appFontSize === 17 &&
      durableSettings.chatFontFamily === chatTargetFont,
    'settings saved with system fonts and app font size',
  )

  // Verify reset buttons restore defaults.
  await clickTestId('appearance-app-font-size-reset')
  await until(
    () => settingsStore.get()?.appFontSize === APP_FONT_SIZE_DEFAULT,
    'app font size reset to 14px',
  )
  await clickTestId('appearance-chat-font-picker-reset')
  await until(
    () => settingsStore.get()?.chatFontFamily === CHAT_FONT_INHERIT,
    'chat font reset to inherit',
  )

  // Now render ChatAppearanceDialog with Inter UI font + JetBrains Mono chat font!
  const dialogSettings = {
    ...DEFAULT_SETTINGS,
    fontFamily: 'inter',
    chatFontFamily: chatTargetFont,
    selfPing: { enabled: true, color: 'rgba(167, 139, 250, 0.22)' },
  }
  durableSettings = structuredClone(dialogSettings)
  settingsStore.set(structuredClone(dialogSettings))
  root.render(<Harness view="chat-dialog" />)
  await until(() => Boolean(find('chat-appearance-font-picker')), 'chat appearance dialog mounted')
  await Bun.sleep(240)
  const shot5 = await captureGuiQaDisplay('05-chat-appearance-dialog')
  console.log('SHOT:', shot5)

  // Open nested font picker inside ChatAppearanceDialog and close it with Escape.
  await clickTestId('chat-appearance-font-picker')
  await until(() => Boolean(find('font-picker-modal-chat')), 'nested chat font picker modal')
  await Bun.sleep(180)
  const shot6 = await captureGuiQaDisplay('06-chat-appearance-nested-picker')
  console.log('SHOT:', shot6)

  automation.simulateKeystrokes('escape')
  await until(() => !find('font-picker-modal-chat'), 'nested font picker closed via Escape')
  assert.ok(
    find('appearance-dialog'),
    'ChatAppearanceDialog must remain open after closing nested picker',
  )

  console.log('ALL FONT QA CHECKS PASSED', {
    availableFontsCount: availableFonts.length,
    appTargetFont,
    chatTargetFont,
  })
  process.exit(0)
} catch (error) {
  console.error(error)
  process.exit(1)
}

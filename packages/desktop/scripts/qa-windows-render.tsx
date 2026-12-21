import assert from 'node:assert/strict'
import { mkdir, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { isAbsolute, join, resolve } from 'node:path'

import sharp from 'sharp'
import { z } from 'zod'

import {
  colorDistanceRgb,
  parseHexRgb,
  rgbaFrameHasPaint,
  sampleRegionAverageRgb,
} from '../src/services/windows-render-verify'

if (process.platform !== 'win32') {
  throw new Error(
    'qa-windows-render.tsx must run on Windows. On Linux use qa-windows-chrome-preview.tsx via qa:gui.',
  )
}

interface ParsedCliOptions {
  outputDir: string
  executable: string | null
}

function parseCliArgs(argv: readonly string[]): ParsedCliOptions {
  let outputDir = resolve(process.cwd(), 'dist', 'windows-render-qa')
  let executable: string | null = null
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    if (arg === '--output' && argv[i + 1]) {
      outputDir = resolve(argv[++i] ?? outputDir)
    } else if (arg === '--executable' && argv[i + 1]) {
      executable = resolve(argv[++i] ?? '')
    } else {
      throw new Error(`Unknown argument: ${arg}`)
    }
  }
  return { outputDir, executable }
}

const win32Script = resolve(import.meta.dir, 'qa-windows-win32.ps1')

const inspectSchema = z.discriminatedUnion('found', [
  z.object({ found: z.literal(false) }),
  z.object({
    found: z.literal(true),
    hwnd: z.number(),
    dpi: z.number(),
    scaleFactor: z.number(),
    zoomed: z.boolean(),
    iconic: z.boolean(),
    windowRect: z.object({
      left: z.number(),
      top: z.number(),
      right: z.number(),
      bottom: z.number(),
      width: z.number(),
      height: z.number(),
    }),
    clientScreenOrigin: z.object({ x: z.number(), y: z.number() }),
    clientSize: z.object({ width: z.number(), height: z.number() }),
    topInset: z.number(),
    leftInset: z.number(),
  }),
])

const hitTestSchema = z.object({
  code: z.number(),
  name: z.string(),
  clientX: z.number(),
  clientY: z.number(),
  screenX: z.number(),
  screenY: z.number(),
})

const captureSchema = z.object({
  path: z.string(),
  width: z.number(),
  height: z.number(),
  clientOffsetX: z.number(),
  clientOffsetY: z.number(),
  clientWidth: z.number(),
  clientHeight: z.number(),
  method: z.string(),
})

type InspectFound = Extract<z.infer<typeof inspectSchema>, { found: true }>
type HitTestResult = z.infer<typeof hitTestSchema>
type CaptureResult = z.infer<typeof captureSchema>

async function runWin32Helper(args: string[]): Promise<unknown> {
  // Prefer Windows PowerShell 5.1 so System.Drawing is guaranteed on every Windows host.
  const shell = Bun.which('powershell.exe') ?? Bun.which('pwsh') ?? 'powershell.exe'
  const child = Bun.spawn(
    [shell, '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', win32Script, ...args],
    {
      stdin: 'ignore',
      stdout: 'pipe',
      stderr: 'pipe',
    },
  )
  const [exitCode, stdout, stderr] = await Promise.all([
    child.exited,
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
  ])
  if (exitCode !== 0) {
    throw new Error(
      `qa-windows-win32.ps1 ${args.join(' ')} failed (${exitCode}):\n${stderr}\n${stdout}`,
    )
  }
  const trimmed = stdout.trim()
  const lastLine = trimmed.split(/\r?\n/u).at(-1) ?? ''
  return JSON.parse(lastLine)
}

async function inspectWindow(title: string, pid?: number): Promise<z.infer<typeof inspectSchema>> {
  const args = ['inspect', title]
  if (pid !== undefined) args.push(String(pid))
  return inspectSchema.parse(await runWin32Helper(args))
}

async function waitForWindow(
  title: string,
  pid?: number,
  timeoutMs = 20_000,
): Promise<InspectFound> {
  const deadline = performance.now() + timeoutMs
  while (performance.now() < deadline) {
    const result = await inspectWindow(title, pid)
    if (result.found && result.clientSize.width >= 300 && result.clientSize.height >= 200) {
      return result
    }
    await Bun.sleep(100)
  }
  throw new Error(`Timed out waiting for visible Windows HWND "${title}"`)
}

async function hitTestWindow(
  hwnd: number,
  clientX: number,
  clientY: number,
): Promise<HitTestResult> {
  return hitTestSchema.parse(
    await runWin32Helper([
      'hittest',
      String(hwnd),
      String(Math.round(clientX)),
      String(Math.round(clientY)),
    ]),
  )
}

async function captureWindow(hwnd: number, outputPath: string): Promise<CaptureResult> {
  return captureSchema.parse(await runWin32Helper(['capture', String(hwnd), outputPath]))
}

async function closeHwnd(hwnd: number): Promise<void> {
  await runWin32Helper(['close', String(hwnd)])
}

interface VerifiedScreenshot {
  file: string
  method: string
  width: number
  height: number
  distinctColors: number
  nonBlackRatio: number
  topBarRgb: { r: number; g: number; b: number }
  expectedTopBarHex: string
  topBarColorDistance: number
}

async function captureAndVerifyScreenshot(options: {
  hwnd: number
  outputPath: string
  expectedTopBarHex: string
  topBarClientRect: { x: number; y: number; width: number; height: number }
  maxColorDistance?: number
}): Promise<VerifiedScreenshot> {
  const capture = await captureWindow(options.hwnd, options.outputPath)
  const { data, info } = await sharp(options.outputPath)
    .ensureAlpha()
    .raw()
    .toBuffer({ resolveWithObject: true })
  const paint = rgbaFrameHasPaint(data, info.width, info.height)
  assert.ok(
    paint.painted,
    `Captured Windows screenshot ${options.outputPath} appears blank (colors=${paint.distinctColors}, nonBlackRatio=${paint.nonBlackRatio.toFixed(3)}, method=${capture.method})`,
  )
  const topBarRgb = sampleRegionAverageRgb(data, info.width, info.height, {
    x: capture.clientOffsetX + options.topBarClientRect.x,
    y: capture.clientOffsetY + options.topBarClientRect.y,
    width: options.topBarClientRect.width,
    height: options.topBarClientRect.height,
  })
  const expectedRgb = parseHexRgb(options.expectedTopBarHex)
  const distance = colorDistanceRgb(topBarRgb, expectedRgb)
  const maxDistance = options.maxColorDistance ?? 28
  assert.ok(
    distance <= maxDistance,
    `Top bar color mismatch in ${options.outputPath}: sampled rgb(${topBarRgb.r},${topBarRgb.g},${topBarRgb.b}) vs expected ${options.expectedTopBarHex} (distance=${distance} > ${maxDistance})`,
  )
  return {
    file: options.outputPath,
    method: capture.method,
    width: info.width,
    height: info.height,
    distinctColors: paint.distinctColors,
    nonBlackRatio: Number(paint.nonBlackRatio.toFixed(4)),
    topBarRgb,
    expectedTopBarHex: options.expectedTopBarHex,
    topBarColorDistance: distance,
  }
}

async function verifyPackagedExecutable(executable: string, outputDir: string) {
  assert.ok(isAbsolute(executable), 'Executable path must be absolute')
  const profileDir = await mkdtemp(join(tmpdir(), 'twirchat-win-dist-qa-'))
  const child = Bun.spawn([executable], {
    env: {
      ...process.env,
      USERPROFILE: profileDir,
      DB_PATH: join(profileDir, 'db.sqlite'),
      NODE_ENV: 'production',
    },
    stdin: 'ignore',
    stdout: 'pipe',
    stderr: 'pipe',
  })
  const stdoutPromise = new Response(child.stdout).text()
  const stderrPromise = new Response(child.stderr).text()
  let hwnd: number | null = null
  try {
    const info = await waitForWindow('TwirChat', child.pid, 25_000)
    hwnd = info.hwnd
    assert.equal(
      info.topInset,
      0,
      `Compiled twirchat.exe must hide the native Win32 caption bar (topInset=${info.topInset})`,
    )
    await Bun.sleep(1500)
    assert.equal(child.exitCode, null, 'Compiled twirchat.exe exited prematurely')
    const screenshot = await captureAndVerifyScreenshot({
      hwnd: info.hwnd,
      outputPath: join(outputDir, 'windows-distribution-app.png'),
      expectedTopBarHex: '#121116',
      topBarClientRect: {
        x: Math.round(info.clientSize.width * 0.45),
        y: Math.round(8 * info.scaleFactor),
        width: Math.round(120 * info.scaleFactor),
        height: Math.round(16 * info.scaleFactor),
      },
    })
    await closeHwnd(info.hwnd)
    await Promise.race([child.exited, Bun.sleep(4000)])
    return {
      executable,
      topInset: info.topInset,
      clientSize: info.clientSize,
      dpi: info.dpi,
      screenshot,
    }
  } finally {
    if (hwnd !== null && child.exitCode === null) {
      await closeHwnd(hwnd).catch(() => undefined)
      await Promise.race([child.exited, Bun.sleep(2000)])
    }
    if (child.exitCode === null) child.kill()
    await Promise.allSettled([stdoutPromise, stderrPromise])
    await rm(profileDir, { recursive: true, force: true }).catch(() => undefined)
  }
}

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

async function until(check: () => boolean | Promise<boolean>, label: string, timeoutMs = 10_000) {
  const deadline = performance.now() + timeoutMs
  while (performance.now() < deadline) {
    if (await check()) return
    await Bun.sleep(50)
  }
  throw new Error(`Timed out: ${label}`)
}

async function runLiveTitlebarVerification(outputDir: string) {
  const profileDir = await mkdtemp(join(tmpdir(), 'twirchat-win-live-qa-'))
  process.env.DB_PATH = join(profileDir, 'db.sqlite')
  process.env.TWIRCHAT_APP_VERSION = '0.0.0-qa'

  await import('../src/gpuix/native-bootstrap')
  const { setRuntimeConfig } = await import('../src/runtime-config')
  setRuntimeConfig({ dbPath: join(profileDir, 'db.sqlite'), nodeEnv: 'development' })
  const { DEFAULT_SETTINGS } = await import('@twirchat/shared/types')
  const { createRenderer, createRoot, flushSync, startFrameLoop, TooltipProvider } =
    await import('@gpuix/react')
  const { initializeManagedRenderer } = await import('../src/gpuix/managed-renderer')
  const { nativeWindow } = await import('../src/gpuix/native-window')
  const { usesTransparentNativeTitlebar } = await import('../src/services/window-chrome')
  const { BackendContext } = await import('../src/gpuix/backend-context')
  const { DesktopWindowsContext } = await import('../src/gpuix/state/desktop-windows')
  const { WindowModeProvider } = await import('../src/gpuix/state/window-mode')
  const { WindowScaleProvider } = await import('../src/gpuix/state/window-scale')
  const { WindowScopeContext } = await import('../src/gpuix/state/window-scope')
  const { App } = await import('../src/gpuix/components/App')
  const { WindowTitleBar } = await import('../src/gpuix/components/WindowTitleBar')
  const { settingsStore, watchedChannelsStore, tabChannelIdsStore } =
    await import('../src/gpuix/state/app')
  const { darkTheme, lightTheme } = await import('../src/gpuix/theme')
  const { ThemeContext } = await import('../src/gpuix/theme/context')
  const { getDesktopBackend } = await import('../src/gpuix/backend/server')

  assert.equal(usesTransparentNativeTitlebar(), true, 'Windows must request transparent titlebar')

  const backend = getDesktopBackend()
  settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'dark', themeMode: 'dark' })
  watchedChannelsStore.set([
    {
      id: 'qa-twitch-1',
      platform: 'twitch',
      channelSlug: 'twirapp',
      displayName: 'TwirApp',
      createdAt: Date.now(),
    },
    {
      id: 'qa-twitch-2',
      platform: 'twitch',
      channelSlug: 'satont',
      displayName: 'Satont',
      createdAt: Date.now(),
    },
  ])
  tabChannelIdsStore.set(['qa-twitch-1', 'qa-twitch-2'])

  const mainTitle = 'TwirChat Windows QA'
  const renderer = nativeWindow(createRenderer())
  initializeManagedRenderer(renderer, {
    title: mainTitle,
    appName: 'TwirChat',
    width: 1120,
    height: 700,
    minWidth: 320,
    minHeight: 240,
    kind: 'normal',
    titlebarTransparent: true,
    focus: true,
  })
  const root = createRoot(renderer, { keyboardFocusDim: false })
  const loop = startFrameLoop(renderer)

  const renderMain = () => {
    flushSync(() =>
      root.render(
        <BackendContext.Provider value={backend}>
          <WindowScopeContext.Provider value="main">
            <DesktopWindowsContext.Provider
              value={{
                descriptor: { id: 'main', kind: 'main', title: mainTitle },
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
  }

  const getTree = () => automationNodeSchema.parse(JSON.parse(renderer.getAutomationTree()))
  const boundsOf = (testId: string) => {
    const node = findNode(getTree(), testId)
    assert.ok(node, `Missing element testId=${testId}`)
    const bounds = renderer.getElementBounds(node.id)
    assert.ok(bounds, `Missing painted bounds for testId=${testId}`)
    return { node, bounds }
  }

  try {
    renderMain()
    const info = await waitForWindow(mainTitle, process.pid)
    assert.equal(
      info.topInset,
      0,
      `Main window should have topInset=0 when titlebarTransparent is enabled (got ${info.topInset})`,
    )
    await until(() => {
      const tree = getTree()
      return (
        findNode(tree, 'window-control-close') !== null &&
        findNode(tree, 'window-titlebar-drag') !== null &&
        findNode(tree, 'tab-home') !== null
      )
    }, 'main Windows titlebar elements mounted')
    await Bun.sleep(400)

    const drag = boundsOf('window-titlebar-drag')
    const min = boundsOf('window-control-minimize')
    const max = boundsOf('window-control-maximize')
    const close = boundsOf('window-control-close')
    const navChat = boundsOf('nav-chat')
    const tabHome = boundsOf('tab-home')

    assert.equal(Math.round(min.bounds.width), 46, 'Minimize button width must be 46px')
    assert.equal(Math.round(max.bounds.width), 46, 'Maximize button width must be 46px')
    assert.equal(Math.round(close.bounds.width), 46, 'Close button width must be 46px')
    assert.equal(Math.round(close.bounds.y), 0, 'Caption buttons must be flush to top edge')
    assert.ok(
      tabHome.bounds.x + tabHome.bounds.width <= min.bounds.x,
      'Channel tabs must not overlap Windows caption buttons',
    )

    const scale = info.scaleFactor
    const hitTargets = [
      { label: 'drag', bounds: drag.bounds, expected: 'HTCAPTION' },
      { label: 'minimize', bounds: min.bounds, expected: 'HTMINBUTTON' },
      { label: 'maximize', bounds: max.bounds, expected: 'HTMAXBUTTON' },
      { label: 'close', bounds: close.bounds, expected: 'HTCLOSE' },
      { label: 'nav-chat', bounds: navChat.bounds, expected: 'HTCLIENT' },
      { label: 'tab-home', bounds: tabHome.bounds, expected: 'HTCLIENT' },
    ]
    const hitTests: Record<string, HitTestResult> = {}
    for (const target of hitTargets) {
      const cx = (target.bounds.x + target.bounds.width / 2) * scale
      // Stay below the top resize frame thickness (~8px at 100% DPI) while windowed.
      const cy = Math.max((target.bounds.y + target.bounds.height * 0.6) * scale, 12 * scale)
      const hit = await hitTestWindow(info.hwnd, cx, cy)
      hitTests[target.label] = hit
      assert.equal(
        hit.name,
        target.expected,
        `WM_NCHITTEST for ${target.label} at (${Math.round(cx)},${Math.round(cy)}): expected ${target.expected}, got ${hit.name} (${hit.code})`,
      )
    }

    const topEdgeHit = await hitTestWindow(
      info.hwnd,
      (drag.bounds.x + drag.bounds.width / 2) * scale,
      2,
    )
    hitTests.topEdge = topEdgeHit
    assert.equal(
      topEdgeHit.name,
      'HTTOP',
      `WM_NCHITTEST at top edge should return HTTOP, got ${topEdgeHit.name}`,
    )

    const darkShot = await captureAndVerifyScreenshot({
      hwnd: info.hwnd,
      outputPath: join(outputDir, 'windows-main-dark.png'),
      expectedTopBarHex: darkTheme.navBg,
      topBarClientRect: {
        x: Math.round((drag.bounds.x + 8) * scale),
        y: Math.round((drag.bounds.y + 6) * scale),
        width: Math.max(16, Math.round((drag.bounds.width - 16) * scale)),
        height: Math.max(8, Math.round((drag.bounds.height - 12) * scale)),
      },
    })

    settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'light', themeMode: 'light' })
    await Bun.sleep(450)
    const lightShot = await captureAndVerifyScreenshot({
      hwnd: info.hwnd,
      outputPath: join(outputDir, 'windows-main-light.png'),
      expectedTopBarHex: lightTheme.navBg,
      topBarClientRect: {
        x: Math.round((drag.bounds.x + 8) * scale),
        y: Math.round((drag.bounds.y + 6) * scale),
        width: Math.max(16, Math.round((drag.bounds.width - 16) * scale)),
        height: Math.max(8, Math.round((drag.bounds.height - 12) * scale)),
      },
    })

    settingsStore.set({ ...DEFAULT_SETTINGS, theme: 'dark', themeMode: 'dark' })
    await Bun.sleep(300)

    await renderer.setWindowBounds({ mode: 'maximized' })
    await until(
      () => renderer.getWindowBounds()?.mode === 'maximized',
      'window enters maximized mode',
    )
    await until(
      () => findNode(getTree(), 'window-control-restore') !== null,
      'maximize button switches to restore state',
    )
    const maxInspect = await waitForWindow(mainTitle, process.pid)
    assert.equal(maxInspect.zoomed, true, 'Win32 IsZoomed should be true while maximized')
    await Bun.sleep(350)
    const maxClose = boundsOf('window-control-close')
    const maxCornerHit = await hitTestWindow(
      maxInspect.hwnd,
      (maxClose.bounds.x + maxClose.bounds.width / 2) * maxInspect.scaleFactor,
      1,
    )
    hitTests.maximizedTopRightClose = maxCornerHit
    assert.equal(
      maxCornerHit.name,
      'HTCLOSE',
      `Maximized top-right edge (y=1) should return HTCLOSE for Fitts law, got ${maxCornerHit.name}`,
    )
    const maxDrag = boundsOf('window-titlebar-drag')
    const maxShot = await captureAndVerifyScreenshot({
      hwnd: maxInspect.hwnd,
      outputPath: join(outputDir, 'windows-main-maximized.png'),
      expectedTopBarHex: darkTheme.navBg,
      topBarClientRect: {
        x: Math.round((maxDrag.bounds.x + 8) * maxInspect.scaleFactor),
        y: Math.round((maxDrag.bounds.y + 6) * maxInspect.scaleFactor),
        width: Math.max(16, Math.round((maxDrag.bounds.width - 16) * maxInspect.scaleFactor)),
        height: Math.max(8, Math.round((maxDrag.bounds.height - 12) * maxInspect.scaleFactor)),
      },
    })

    await renderer.setWindowBounds({ mode: 'windowed' })
    await until(
      () => renderer.getWindowBounds()?.mode === 'windowed',
      'window restores to windowed mode',
    )
    await until(
      () => findNode(getTree(), 'window-control-maximize') !== null,
      'restore button switches back to maximize state',
    )

    // Verify narrow/small window dragging across Row 1 gap, wrapped Row 2 area under caption
    // buttons, and interactive header controls staying HTCLIENT.
    await renderer.setWindowBounds({ width: 360, height: 540 })
    await until(
      () => Math.round(boundsOf('app-header').bounds.width) <= 370,
      'window resizes to narrow width',
    )
    await Bun.sleep(350)
    const narrowInfo = await waitForWindow(mainTitle, process.pid)
    const narrowScale = narrowInfo.scaleFactor
    const narrowHeader = boundsOf('app-header').bounds
    const narrowNav = boundsOf('app-navigation').bounds
    const narrowNavChat = boundsOf('nav-chat').bounds
    const narrowTabHome = boundsOf('tab-home').bounds
    const narrowTab1 = boundsOf('tab-qa-twitch-1').bounds
    const narrowTabAdd = boundsOf('tab-add').bounds
    const narrowSpacer = boundsOf('window-titlebar-drag-spacer').bounds
    const narrowMin = boundsOf('window-control-minimize').bounds
    const narrowMax = boundsOf('window-control-maximize').bounds
    const narrowClose = boundsOf('window-control-close').bounds

    assert.ok(
      narrowHeader.height > narrowMin.height + 16,
      `Narrow window header should wrap onto multiple rows (height=${narrowHeader.height})`,
    )
    assert.ok(
      narrowTabHome.y >= narrowNav.y + narrowNav.height - 4,
      'Home tab should wrap below Row 1 at 360px width',
    )
    assert.ok(
      narrowSpacer.x > narrowNav.x + narrowNav.width + 8,
      'Narrow window top bar should leave an empty gap between nav and drag spacer',
    )

    const narrowHitTargets = [
      {
        label: 'narrowRow1Gap',
        x: (narrowNav.x + narrowNav.width + narrowSpacer.x) / 2,
        y: Math.max(narrowMin.height * 0.6, 12),
        expected: 'HTCAPTION',
      },
      {
        label: 'narrowSpacer',
        x: narrowSpacer.x + narrowSpacer.width / 2,
        y: Math.max(narrowSpacer.height * 0.6, 12),
        expected: 'HTCAPTION',
      },
      {
        label: 'narrowRow2UnderControls',
        x: narrowMax.x + narrowMax.width / 2,
        y: (narrowMin.height + narrowHeader.height) / 2,
        expected: 'HTCAPTION',
      },
      {
        label: 'narrowNavChat',
        x: narrowNavChat.x + narrowNavChat.width / 2,
        y: Math.max(narrowNavChat.y + narrowNavChat.height * 0.6, 12),
        expected: 'HTCLIENT',
      },
      {
        label: 'narrowTabHome',
        x: narrowTabHome.x + narrowTabHome.width / 2,
        y: narrowTabHome.y + narrowTabHome.height / 2,
        expected: 'HTCLIENT',
      },
      {
        label: 'narrowTab1',
        x: narrowTab1.x + narrowTab1.width / 2,
        y: narrowTab1.y + narrowTab1.height / 2,
        expected: 'HTCLIENT',
      },
      {
        label: 'narrowTabAdd',
        x: narrowTabAdd.x + narrowTabAdd.width / 2,
        y: narrowTabAdd.y + narrowTabAdd.height / 2,
        expected: 'HTCLIENT',
      },
      {
        label: 'narrowMinimize',
        x: narrowMin.x + narrowMin.width / 2,
        y: Math.max(narrowMin.y + narrowMin.height * 0.6, 12),
        expected: 'HTMINBUTTON',
      },
      {
        label: 'narrowMaximize',
        x: narrowMax.x + narrowMax.width / 2,
        y: Math.max(narrowMax.y + narrowMax.height * 0.6, 12),
        expected: 'HTMAXBUTTON',
      },
      {
        label: 'narrowClose',
        x: narrowClose.x + narrowClose.width / 2,
        y: Math.max(narrowClose.y + narrowClose.height * 0.6, 12),
        expected: 'HTCLOSE',
      },
    ]
    for (const target of narrowHitTargets) {
      const cx = target.x * narrowScale
      const cy = target.y * narrowScale
      const hit = await hitTestWindow(narrowInfo.hwnd, cx, cy)
      hitTests[target.label] = hit
      assert.equal(
        hit.name,
        target.expected,
        `WM_NCHITTEST for ${target.label} at (${Math.round(cx)},${Math.round(cy)}): expected ${target.expected}, got ${hit.name} (${hit.code})`,
      )
    }

    const narrowShot = await captureAndVerifyScreenshot({
      hwnd: narrowInfo.hwnd,
      outputPath: join(outputDir, 'windows-main-narrow.png'),
      expectedTopBarHex: darkTheme.navBg,
      topBarClientRect: {
        x: Math.round((narrowNav.x + narrowNav.width + 4) * narrowScale),
        y: Math.round(10 * narrowScale),
        width: Math.max(
          12,
          Math.round((narrowMin.x - (narrowNav.x + narrowNav.width) - 8) * narrowScale),
        ),
        height: Math.max(8, Math.round((narrowMin.height - 14) * narrowScale)),
      },
    })

    const secondaryTitle = 'TwirChat — Popout QA'
    const secondary = nativeWindow(createRenderer())
    initializeManagedRenderer(secondary, {
      title: secondaryTitle,
      appName: 'TwirChat',
      width: 680,
      height: 480,
      minWidth: 320,
      minHeight: 240,
      kind: 'normal',
      titlebarTransparent: true,
      focus: true,
    })
    const secondaryRoot = createRoot(secondary, { keyboardFocusDim: false })
    const secondaryLoop = startFrameLoop(secondary)
    try {
      flushSync(() =>
        secondaryRoot.render(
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
                    <WindowTitleBar title={secondaryTitle} />
                    <div
                      style={{
                        flexGrow: 1,
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 10,
                        padding: 16,
                      }}
                    >
                      <div
                        style={{
                          padding: 12,
                          borderRadius: 8,
                          backgroundColor: darkTheme.surface,
                          borderWidth: 1,
                          borderColor: darkTheme.border,
                        }}
                      >
                        <text style={{ color: darkTheme.accent.primary, fontWeight: 700 }}>
                          Satont:
                        </text>
                        <text style={{ color: darkTheme.text }}>
                          Secondary chat window content rendered via DirectX
                        </text>
                      </div>
                      <div
                        style={{
                          padding: 12,
                          borderRadius: 8,
                          backgroundColor: darkTheme.surface2,
                          borderWidth: 1,
                          borderColor: darkTheme.accent.primary,
                        }}
                      >
                        <text style={{ color: darkTheme.successText }}>
                          WindowTitleBar + native WindowControlArea verified
                        </text>
                      </div>
                    </div>
                  </div>
                </ThemeContext.Provider>
              </WindowModeProvider>
            </WindowScaleProvider>
          </WindowScopeContext.Provider>,
        ),
      )
      const secInfo = await waitForWindow(secondaryTitle, process.pid)
      assert.equal(secInfo.topInset, 0, 'Secondary window should have topInset=0')
      await Bun.sleep(400)
      const secondaryShot = await captureAndVerifyScreenshot({
        hwnd: secInfo.hwnd,
        outputPath: join(outputDir, 'windows-secondary-dark.png'),
        expectedTopBarHex: darkTheme.navBg,
        topBarClientRect: {
          x: Math.round(180 * secInfo.scaleFactor),
          y: Math.round(8 * secInfo.scaleFactor),
          width: Math.round(160 * secInfo.scaleFactor),
          height: Math.round(16 * secInfo.scaleFactor),
        },
      })
      return {
        windowInfo: info,
        hitTests,
        screenshots: {
          mainDark: darkShot,
          mainLight: lightShot,
          mainMaximized: maxShot,
          mainNarrow: narrowShot,
          secondaryDark: secondaryShot,
        },
      }
    } finally {
      secondaryRoot.unmount()
      if (secondary.isWindowOpen()) secondary.closeWindow()
      secondaryLoop.stop()
    }
  } finally {
    root.unmount()
    if (renderer.isWindowOpen()) renderer.closeWindow()
    loop.stop()
    await backend.dispose().catch(() => undefined)
    await rm(profileDir, { recursive: true, force: true }).catch(() => undefined)
  }
}

const options = parseCliArgs(process.argv.slice(2))
await mkdir(options.outputDir, { recursive: true })

const live = await runLiveTitlebarVerification(options.outputDir)
const distribution = options.executable
  ? await verifyPackagedExecutable(options.executable, options.outputDir)
  : null

const report = {
  platform: process.platform,
  arch: process.arch,
  timestamp: new Date().toISOString(),
  live,
  distribution,
}

const reportPath = join(options.outputDir, 'windows-render-report.json')
await Bun.write(reportPath, `${JSON.stringify(report, null, 2)}\n`)
console.log(JSON.stringify({ reportPath, ok: true, screenshots: live.screenshots }))
process.exit(0)

import { createHash } from 'node:crypto'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import { z } from 'zod'

export interface DrmClient {
  driver: string
  device: string
  clientId: string
  engines: Record<string, bigint>
  capacities: Record<string, number>
  residentBytes: Record<string, number>
}
export interface DrmSnapshot {
  atNs: bigint
  clients: Map<string, DrmClient>
}
export interface GpuMeasurement {
  device: string
  driver: string
  engines: Record<string, number>
  residentBytes: Record<string, number>
}

export const benchmarkReactModeSchema = z.enum(['development', 'production'])
export type BenchmarkReactMode = z.infer<typeof benchmarkReactModeSchema>

export const benchmarkArgumentsSchema = z
  .object({
    duration: z.coerce.number().min(2).max(30).default(12),
    warmup: z.coerce.number().min(1).max(15).default(3),
    smoke: z.boolean().default(false),
    resume: z.boolean().default(false),
    pluginSubscriber: z.boolean().default(false),
    feeds: z.boolean().default(false),
    output: z.string().optional(),
    compositor: z.enum(['xvfb', 'weston']).default('weston'),
    mode: benchmarkReactModeSchema.default('development'),
    scenario: z.string().optional(),
  })
  .refine((options) => !options.smoke || options.scenario === undefined, {
    message: '--smoke and --scenario cannot be combined.',
  })

export function parseBenchmarkArguments(args: string[]): z.infer<typeof benchmarkArgumentsSchema> {
  const values: Record<string, unknown> = {}
  for (let index = 0; index < args.length; index++) {
    const argument = args[index]
    if (argument === '--smoke') values.smoke = true
    else if (argument === '--resume') values.resume = true
    else if (argument === '--plugin-subscriber') values.pluginSubscriber = true
    else if (argument === '--feeds') values.feeds = true
    else if (
      argument === '--duration' ||
      argument === '--warmup' ||
      argument === '--output' ||
      argument === '--compositor' ||
      argument === '--mode' ||
      argument === '--scenario'
    ) {
      const value = args[++index]
      if (!value) throw new Error(`${argument} requires a value.`)
      values[argument.slice(2)] = value
    } else throw new Error(`Unknown benchmark argument: ${argument}`)
  }
  const options = benchmarkArgumentsSchema.parse(values)
  const scenarios = selectBenchmarkScenarios(options)
  if (
    options.feeds &&
    (!options.scenario || scenarios.some(({ channels, panes }) => channels < 2 * panes))
  )
    throw new Error('--feeds requires a scenario with at least two channels per pane.')
  return options
}

export function benchmarkScenarioName(
  config: Pick<BenchmarkCase, 'channels' | 'rate' | 'panes'>,
): string {
  return `c${config.channels}-r${config.rate}-p${config.panes}`
}

export function selectBenchmarkScenarios(
  options: Pick<z.infer<typeof benchmarkArgumentsSchema>, 'smoke' | 'scenario'>,
): Array<Pick<BenchmarkCase, 'channels' | 'rate' | 'panes'>> {
  const scenarios = [
    ...[1, 10, 50].flatMap((channels) =>
      [0, 100, 1000, 5000].map((rate) => ({ channels, rate, panes: 1 })),
    ),
    ...[1000, 5000].map((rate) => ({ channels: 50, rate, panes: 4 })),
    { channels: 100, rate: 5000, panes: 4 },
  ]
  if (options.scenario !== undefined) {
    const scenario = scenarios.find((entry) => benchmarkScenarioName(entry) === options.scenario)
    if (!scenario) throw new Error(`Unknown benchmark scenario: ${options.scenario}`)
    return [scenario]
  }
  return options.smoke ? [{ channels: 10, rate: 1000, panes: 1 }] : scenarios
}

interface ReactModeEvidence {
  requested: BenchmarkReactMode
  nodeEnv: string | undefined
  hasCaptureOwnerStack: boolean
  loadedModules: readonly string[]
}

export function verifyBenchmarkReactMode(evidence: ReactModeEvidence): BenchmarkReactMode {
  const { requested, nodeEnv, hasCaptureOwnerStack, loadedModules } = evidence
  if (nodeEnv !== requested || hasCaptureOwnerStack !== (requested === 'development'))
    throw new Error(`Requested ${requested} React does not match the loaded React runtime.`)
  for (const family of ['react', 'react-jsx-runtime', 'react-reconciler']) {
    const modules = loadedModules.filter((path) => {
      const name = path.replaceAll('\\', '/').split('/').at(-1) ?? ''
      return family === 'react-jsx-runtime'
        ? /^react-jsx-(?:dev-)?runtime\.(?:development|production)\.js$/u.test(name)
        : name === `${family}.development.js` || name === `${family}.production.js`
    })
    if (!modules.length || modules.some((path) => !path.endsWith(`.${requested}.js`)))
      throw new Error(`Requested ${requested} React does not match the loaded ${family} modules.`)
  }
  return requested
}

export const benchmarkProvenanceSchema = z.object({
  gitHead: z.string(),
  dirtyHash: z.string(),
  sourceHash: z.string(),
  sourceFiles: z.number().int(),
})
export type BenchmarkProvenance = z.infer<typeof benchmarkProvenanceSchema>

async function gitOutput(repository: string, arguments_: string[]): Promise<string> {
  const child = Bun.spawn(['git', ...arguments_], {
    cwd: repository,
    stdout: 'pipe',
    stderr: 'pipe',
  })
  const [stdout, stderr, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ])
  if (code !== 0) throw new Error(`Could not read benchmark source provenance: ${stderr}`)
  return stdout
}

export async function readBenchmarkProvenance(repository: string): Promise<BenchmarkProvenance> {
  const [head, diff, untracked] = await Promise.all([
    gitOutput(repository, ['rev-parse', 'HEAD']),
    gitOutput(repository, ['diff', '--binary', 'HEAD']),
    gitOutput(repository, ['ls-files', '--others', '--exclude-standard', '-z']),
  ])
  const dirty = createHash('sha256').update(diff)
  for (const path of untracked.split('\0').filter(Boolean).sort()) {
    dirty
      .update(path)
      .update('\0')
      .update(Buffer.from(await Bun.file(join(repository, path)).arrayBuffer()))
  }
  const files = new Set<string>([
    'package.json',
    'bun.lock',
    'packages/desktop/package.json',
    'packages/desktop/scripts/bench-chat-case.tsx',
    'packages/desktop/scripts/bench-metrics.ts',
    'packages/desktop/scripts/qa-gui.ts',
    'packages/desktop/scripts/qa-weston.ts',
  ])
  for (const pattern of [
    'packages/desktop/src/**/*.{ts,tsx,js,json,vue,css}',
    'packages/shared/**/*.{ts,json,proto}',
    'packages/desktop/native/gpuix/**/*.{json,patch}',
    'packages/desktop/public/fonts/*',
    'packages/desktop/dist/native/*',
  ]) {
    for await (const path of new Bun.Glob(pattern).scan({ cwd: repository, onlyFiles: true })) {
      if (!path.includes('/node_modules/')) files.add(path)
    }
  }
  const source = createHash('sha256')
  for (const path of [...files].sort())
    source
      .update(path)
      .update('\0')
      .update(Buffer.from(await Bun.file(join(repository, path)).arrayBuffer()))
  return {
    gitHead: head.trim(),
    dirtyHash: dirty.digest('hex'),
    sourceHash: source.digest('hex'),
    sourceFiles: files.size,
  }
}

export function parseDrmFdinfo(text: string): DrmClient | null {
  const fields = new Map(
    text.split('\n').flatMap((line) => {
      const separator = line.indexOf(':')
      return separator < 0 ? [] : [[line.slice(0, separator), line.slice(separator + 1).trim()]]
    }),
  )
  const driver = fields.get('drm-driver')
  const device = fields.get('drm-pdev')
  const clientId = fields.get('drm-client-id')
  if (!driver || !device || !clientId) return null
  const engines: Record<string, bigint> = {}
  const capacities: Record<string, number> = {}
  const residentBytes: Record<string, number> = {}
  for (const [key, value] of fields) {
    const engine = key.match(/^drm-engine-(.+)$/)?.[1]
    const capacity = key.match(/^drm-engine-capacity-(.+)$/)?.[1]
    const memory = key.match(/^drm-(?:resident|memory)-(.+)$/)?.[1]
    if (capacity && /^\d+$/.test(value)) capacities[capacity] = Math.max(1, Number(value))
    else if (engine && /^\d+ ns$/.test(value)) engines[engine] = BigInt(value.split(' ')[0] ?? '0')
    if (memory && (key.startsWith('drm-resident-') || !fields.has(`drm-resident-${memory}`))) {
      const amount = value.match(/^(\d+) (KiB|MiB|GiB|B)$/)
      if (amount) {
        const multiplier = { B: 1, KiB: 1024, MiB: 1024 ** 2, GiB: 1024 ** 3 }[amount[2] ?? '']
        if (multiplier) residentBytes[memory] = Number(amount[1]) * multiplier
      }
    }
  }
  return { driver, device, clientId, engines, capacities, residentBytes }
}

export function drmSnapshot(sources: string[], atNs: bigint): DrmSnapshot {
  const clients = new Map<string, DrmClient>()
  for (const source of sources) {
    const client = parseDrmFdinfo(source)
    if (!client) continue
    const key = `${client.device}/${client.clientId}`
    const previous = clients.get(key)
    if (previous) {
      for (const [engine, capacity] of Object.entries(client.capacities))
        previous.capacities[engine] = Math.max(previous.capacities[engine] ?? 1, capacity)
      for (const [engine, counter] of Object.entries(client.engines))
        if ((previous.engines[engine] ?? 0n) < counter) previous.engines[engine] = counter
      for (const [region, bytes] of Object.entries(client.residentBytes))
        previous.residentBytes[region] = Math.max(previous.residentBytes[region] ?? 0, bytes)
    } else clients.set(key, client)
  }
  return { atNs, clients }
}

export function readDrmSnapshot(): DrmSnapshot {
  const sources: string[] = []
  for (const name of readdirSync('/proc/self/fdinfo')) {
    try {
      sources.push(readFileSync(`/proc/self/fdinfo/${name}`, 'utf8'))
    } catch {
      // The native renderer may close descriptors while they are being sampled.
    }
  }
  return drmSnapshot(sources, process.hrtime.bigint())
}

export function gpuMeasurements(previous: DrmSnapshot, next: DrmSnapshot): GpuMeasurement[] {
  const elapsed = Number(next.atNs - previous.atNs)
  if (elapsed <= 0) return []
  const devices = new Map<string, GpuMeasurement>()
  for (const [key, client] of next.clients) {
    let device = devices.get(client.device)
    if (!device) {
      device = { device: client.device, driver: client.driver, engines: {}, residentBytes: {} }
      devices.set(client.device, device)
    }
    for (const [region, bytes] of Object.entries(client.residentBytes))
      device.residentBytes[region] = (device.residentBytes[region] ?? 0) + bytes
    const prior = previous.clients.get(key)
    if (!prior) continue
    for (const [engine, counter] of Object.entries(client.engines)) {
      const before = prior.engines[engine] ?? (client.driver === 'amdgpu' ? 0n : undefined)
      if (before === undefined) continue
      const stable = counter < before ? before : counter
      client.engines[engine] = stable
      const capacity = client.capacities[engine] ?? 1
      device.engines[engine] =
        (device.engines[engine] ?? 0) + (Number(stable - before) / elapsed / capacity) * 100
    }
  }
  return [...devices.values()]
}

export interface NvidiaPmonRow {
  gpuIndex: number
  pid: number
  type: string
  smPercent: number
  memPercent: number
  fbBytes: number
}

export interface NvidiaPmonColumns {
  gpu: number
  pid: number
  type: number
  sm: number
  mem: number
  fb: number
}

const DEFAULT_NVIDIA_PMON_COLUMNS: NvidiaPmonColumns = {
  gpu: 0,
  pid: 1,
  type: 2,
  sm: 3,
  mem: 4,
  fb: 9,
}

export interface NvidiaProcessSampler {
  devices: ReadonlyMap<number, string>
  finish(): Promise<NvidiaPmonRow[]>
  cancel(): Promise<void>
}

export function parseNvidiaPmonHeader(line: string): NvidiaPmonColumns | null {
  const trimmed = line.trim()
  if (!trimmed.startsWith('#')) return null
  const names = trimmed
    .slice(1)
    .trim()
    .split(/\s+/u)
    .map((name) => name.toLowerCase())
  const index = (name: string): number => names.indexOf(name)
  const columns: NvidiaPmonColumns = {
    gpu: index('gpu'),
    pid: index('pid'),
    type: index('type'),
    sm: index('sm'),
    mem: index('mem'),
    fb: index('fb'),
  }
  return Object.values(columns).some((column) => column < 0) ? null : columns
}

export function parseNvidiaPmonLine(
  line: string,
  columns: NvidiaPmonColumns = DEFAULT_NVIDIA_PMON_COLUMNS,
): NvidiaPmonRow | null {
  const trimmed = line.trim()
  if (!trimmed || trimmed.startsWith('#')) return null
  const fields = trimmed.split(/\s+/u)
  const gpu = fields[columns.gpu]
  const pid = fields[columns.pid]
  const type = fields[columns.type]
  const sm = fields[columns.sm]
  const mem = fields[columns.mem]
  const fb = fields[columns.fb]
  if (!gpu || !pid || !type || !sm || !mem || !fb) return null
  if (!/^\d+$/u.test(gpu) || !/^\d+$/u.test(pid) || !/^[CG+]+$/u.test(type)) return null
  const metric = (value: string): number | null => {
    if (value === '-') return 0
    return /^\d+$/u.test(value) ? Number(value) : null
  }
  const smPercent = metric(sm)
  const memPercent = metric(mem)
  const fbMiB = metric(fb)
  if (smPercent === null || memPercent === null || fbMiB === null) return null
  return {
    gpuIndex: Number(gpu),
    pid: Number(pid),
    type,
    smPercent,
    memPercent,
    fbBytes: fbMiB * 1024 ** 2,
  }
}

export function normalizePciBusId(value: string): string {
  const trimmed = value.trim()
  const match = trimmed.match(/^([0-9a-fA-F]+):([0-9a-fA-F]{2}:[0-9a-fA-F]{2}\.[0-7])$/u)
  if (!match) return trimmed
  const domain = match[1] ?? ''
  const rest = match[2] ?? ''
  return `${domain.slice(-4).padStart(4, '0')}:${rest.toLowerCase()}`
}

export function parseNvidiaGpuList(text: string): Map<number, string> {
  const devices = new Map<number, string>()
  for (const line of text.split('\n')) {
    const columns = line.split(',').map((column) => column.trim())
    const indexText = columns[0]
    const busId = columns[1]
    if (!indexText || !busId || !/^\d+$/u.test(indexText)) continue
    devices.set(Number(indexText), normalizePciBusId(busId))
  }
  return devices
}

export function hasDrmEngineCounters(snapshot: DrmSnapshot): boolean {
  return [...snapshot.clients.values()].some((client) => Object.keys(client.engines).length > 0)
}

export function nvidiaGpuMeasurements(
  rows: readonly NvidiaPmonRow[],
  devices: ReadonlyMap<number, string>,
): GpuMeasurement[] {
  const grouped = new Map<number, NvidiaPmonRow[]>()
  for (const row of rows) {
    const group = grouped.get(row.gpuIndex)
    if (group) group.push(row)
    else grouped.set(row.gpuIndex, [row])
  }
  return [...grouped].map(([gpuIndex, entries]): GpuMeasurement => {
    const smPercent =
      entries.reduce((total, entry) => total + entry.smPercent, 0) / Math.max(1, entries.length)
    const fbBytes = Math.max(...entries.map((entry) => entry.fbBytes))
    const residentBytes: Record<string, number> = fbBytes > 0 ? { vram: fbBytes } : {}
    return {
      device: devices.get(gpuIndex) ?? `nvidia:${gpuIndex}`,
      driver: 'nvidia-nvml',
      engines: { gfx: smPercent },
      residentBytes,
    }
  })
}

export async function startNvidiaProcessSampler(options: {
  pid: number
  durationSeconds: number
}): Promise<NvidiaProcessSampler | null> {
  const binary = Bun.which('nvidia-smi')
  if (!binary) return null
  const query = Bun.spawn([binary, '--query-gpu=index,pci.bus_id', '--format=csv,noheader'], {
    stdout: 'pipe',
    stderr: 'pipe',
  })
  const [queryOutput, queryError, queryCode] = await Promise.all([
    new Response(query.stdout).text(),
    new Response(query.stderr).text(),
    query.exited,
  ])
  if (queryCode !== 0) {
    throw new Error(`NVIDIA GPU query failed: ${queryError.trim() || `exit ${queryCode}`}`)
  }
  const devices = parseNvidiaGpuList(queryOutput)
  if (!devices.size) return null
  const count = Math.floor(options.durationSeconds) + 1
  const child = Bun.spawn([binary, 'pmon', '-s', 'um', '-c', String(count), '-d', '1'], {
    stdout: 'pipe',
    stderr: 'pipe',
    env: { ...process.env, LC_ALL: 'C', LANG: 'C' },
  })
  let finished = false
  return {
    devices,
    async finish() {
      finished = true
      const wasRunning = child.exitCode === null
      if (wasRunning) child.kill()
      const [stdout, stderr, code] = await Promise.all([
        new Response(child.stdout).text(),
        new Response(child.stderr).text(),
        child.exited,
      ])
      if (code !== 0 && !wasRunning) {
        throw new Error(`nvidia-smi pmon failed (${code}): ${stderr.trim()}`)
      }
      let columns = DEFAULT_NVIDIA_PMON_COLUMNS
      const rows: NvidiaPmonRow[] = []
      for (const line of stdout.split('\n')) {
        const header = parseNvidiaPmonHeader(line)
        if (header) {
          columns = header
          continue
        }
        const row = parseNvidiaPmonLine(line, columns)
        if (row && row.pid === options.pid) rows.push(row)
      }
      return rows
    },
    async cancel() {
      if (finished) {
        await child.exited
        return
      }
      if (child.exitCode === null) child.kill()
      await Promise.all([
        child.exited,
        new Response(child.stdout).text(),
        new Response(child.stderr).text(),
      ])
    },
  }
}

export function percentile(values: number[], fraction: number): number {
  if (!values.length) return 0
  const sorted = values.toSorted((a, b) => a - b)
  return (
    sorted[Math.min(sorted.length - 1, Math.max(0, Math.ceil(sorted.length * fraction) - 1))] ?? 0
  )
}

export const benchmarkCaseSchema = z.object({
  channels: z.number().int().min(1).max(100),
  rate: z.number().int().min(0).max(20000),
  panes: z.number().int().min(1).max(4),
  warmupSeconds: z.number().min(1).max(15),
  durationSeconds: z.number().min(2).max(30),
  pluginSubscriber: z.boolean().optional(),
  feeds: z.boolean().optional(),
})
export type BenchmarkCase = z.infer<typeof benchmarkCaseSchema>
export const resourceSampleSchema = z.object({
  elapsedMs: z.number(),
  rssBytes: z.number(),
  heapBytes: z.number(),
  processed: z.number(),
  gpu: z.array(
    z.object({
      device: z.string(),
      driver: z.string(),
      engines: z.record(z.string(), z.number()),
      residentBytes: z.record(z.string(), z.number()),
    }),
  ),
})
export type ResourceSample = z.infer<typeof resourceSampleSchema>
export const pluginSubscriberResultSchema = z.object({
  received: z.number().int().nonnegative(),
  cpuMicroseconds: z.number().nonnegative(),
  rssBytes: z.number().nonnegative(),
  wallMs: z.number().positive(),
  warning: z.string().optional(),
})
export const benchmarkResultSchema = z.object({
  config: benchmarkCaseSchema,
  pluginSubscriber: pluginSubscriberResultSchema.optional(),
  reactMode: benchmarkReactModeSchema.default('development'),
  userTimingMeasureCount: z.number().int().min(0).optional(),
  wallMs: z.number(),
  cpuPercent: z.number(),
  requestedMessages: z.number(),
  generatedMessages: z.number(),
  processedMessages: z.number(),
  processedAfterDrain: z.number(),
  achievedRate: z.number(),
  generatorMissedMessages: z.number(),
  rssBaselineBytes: z.number(),
  rssMedianBytes: z.number(),
  rssPeakBytes: z.number(),
  heapPeakBytes: z.number(),
  eventLoopLagP50Ms: z.number(),
  eventLoopLagP95Ms: z.number(),
  eventLoopLagMaxMs: z.number(),
  gpu: resourceSampleSchema.shape.gpu,
  samples: z.array(resourceSampleSchema),
  retainedMessages: z.number(),
  nativeWindow: z.object({ width: z.number(), height: z.number() }),
  bunVersion: z.string(),
  timestamp: z.string(),
  compositor: z.enum(['xvfb', 'weston']),
  hardwareGpuCountersAvailable: z.boolean(),
  paintedTextVerified: z.literal(true),
  provenance: benchmarkProvenanceSchema,
  termination: z.enum(['completed', 'rss-limit']),
})
export type BenchmarkResult = z.infer<typeof benchmarkResultSchema>

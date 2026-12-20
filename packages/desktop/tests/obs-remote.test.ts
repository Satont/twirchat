import { afterEach, expect, test } from 'bun:test'

import { z } from 'zod'

import {
  createObsRemoteSnapshot,
  obsActiveSources,
  ObsRemoteSession,
} from '../src/services/obs-remote'
import type { ObsAudioMeterLevels, ObsRemoteSnapshot } from '../src/services/obs-remote'

const requestSchema = z.object({
  op: z.number(),
  d: z
    .object({
      requestId: z.string(),
      requestType: z.string(),
      requestData: z.record(z.string(), z.unknown()).optional(),
    })
    .optional(),
})
const cleanups: (() => Promise<void>)[] = []
afterEach(async () => {
  await Promise.all(cleanups.splice(0).map((cleanup) => cleanup()))
})

interface FixtureOptions {
  holdHello?: boolean
  replayBuffer?: { outputActive: boolean } | { code: number; comment: string }
}

function fixture({
  holdHello = false,
  replayBuffer = { outputActive: false },
}: FixtureOptions = {}) {
  const requests: string[] = []
  const mutes = new Map([
    ['Microphone', false],
    ['Desktop', true],
  ])
  let pendingScreenshot = false
  let activeSocket: Bun.ServerWebSocket | undefined
  let snapshot: ObsRemoteSnapshot = createObsRemoteSnapshot()
  let snapshotCount = 0
  const meterUpdates: ObsAudioMeterLevels[] = []
  const output = {
    outputActive: false,
    outputPaused: false,
    outputDuration: 0,
    outputBytes: 0,
    outputTotalFrames: 0,
    outputSkippedFrames: 0,
    outputCongestion: 0,
  }
  const responses: Record<string, unknown> = {
    GetVersion: { obsVersion: '33.0.0' },
    GetSceneList: {
      scenes: [{ sceneName: 'Main' }],
      currentProgramSceneName: 'Main',
      currentPreviewSceneName: null,
    },
    GetStudioModeEnabled: { studioModeEnabled: false },
    GetSceneTransitionList: {
      transitions: [{ transitionName: 'Cut', transitionKind: 'cut_transition' }],
      currentSceneTransitionName: 'Cut',
    },
    GetCurrentSceneTransition: { transitionDuration: null, transitionFixed: true },
    GetProfileList: { profiles: ['Default'], currentProfileName: 'Default' },
    GetSceneCollectionList: {
      sceneCollections: ['Collection'],
      currentSceneCollectionName: 'Collection',
    },
    GetInputList: { inputs: [{ inputName: 'Microphone' }, { inputName: 'Image' }] },
    GetSpecialInputs: {
      desktop1: 'Desktop',
      desktop2: null,
      mic1: null,
      mic2: null,
      mic3: null,
      mic4: null,
    },
    GetSceneItemList: {
      sceneItems: [
        {
          sceneItemId: 1,
          sourceName: 'Microphone',
          sceneItemEnabled: true,
          isGroup: null,
          inputKind: 'pulse_input_capture',
          sourceType: 'OBS_SOURCE_TYPE_INPUT',
        },
      ],
    },
    GetInputVolume: { inputVolumeDb: -12, inputVolumeMul: 0.25 },
    GetInputAudioMonitorType: { monitorType: 'OBS_MONITORING_TYPE_NONE' },
    GetStreamStatus: output,
    GetRecordStatus: output,
    GetVirtualCamStatus: output,
    GetReplayBufferStatus: replayBuffer,
    GetStats: {
      cpuUsage: 1,
      memoryUsage: 100,
      availableDiskSpace: 1000,
      activeFps: 60,
      averageFrameRenderTime: 1,
      renderSkippedFrames: 0,
      renderTotalFrames: 100,
      outputSkippedFrames: 0,
      outputTotalFrames: 100,
    },
    GetSourceScreenshot: { imageData: 'data:image/jpeg;base64,AA==' },
  }
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(request, currentServer) {
      if (currentServer.upgrade(request)) return undefined
      return new Response('', { status: 400 })
    },
    websocket: {
      open(socket) {
        activeSocket = socket
        if (holdHello) return
        socket.send(JSON.stringify({ op: 0, d: { obsWebSocketVersion: '5.6.0', rpcVersion: 1 } }))
      },
      message(socket, message) {
        const envelope: unknown = JSON.parse(String(message))
        const op = z.object({ op: z.number() }).parse(envelope).op
        if (op === 1 || op === 3) {
          socket.send(JSON.stringify({ op: 2, d: { negotiatedRpcVersion: 1 } }))
          return
        }
        const { d } = requestSchema.parse(envelope)
        if (!d) return
        requests.push(d.requestType)
        if (d.requestType === 'GetSourceScreenshot' && pendingScreenshot) return
        const inputName = d.requestData?.inputName
        const resourceUnavailable =
          (d.requestType === 'GetInputVolume' && inputName === 'Image') ||
          d.requestType === 'GetVirtualCamStatus'
        const requestError =
          d.requestType === 'GetReplayBufferStatus' && 'code' in replayBuffer
            ? replayBuffer
            : undefined
        if (resourceUnavailable || requestError) {
          socket.send(
            JSON.stringify({
              op: 7,
              d: {
                requestId: d.requestId,
                requestType: d.requestType,
                requestStatus: {
                  result: false,
                  code: requestError?.code ?? 604,
                  comment: requestError?.comment ?? 'Resource unavailable',
                },
              },
            }),
          )
          return
        }
        if (d.requestType === 'SetInputMute' && typeof inputName === 'string') {
          mutes.set(inputName, z.boolean().parse(d.requestData?.inputMuted))
        }
        const responseData =
          d.requestType === 'GetInputMute' && typeof inputName === 'string'
            ? { inputMuted: mutes.get(inputName) ?? false }
            : (responses[d.requestType] ?? {})
        socket.send(
          JSON.stringify({
            op: 7,
            d: {
              requestId: d.requestId,
              requestType: d.requestType,
              requestStatus: { result: true, code: 100 },
              responseData,
            },
          }),
        )
      },
    },
  })
  const session = new ObsRemoteSession(
    `ws://127.0.0.1:${server.port}`,
    '',
    (next) => {
      snapshot = next
      snapshotCount++
    },
    (levels) => {
      meterUpdates.push(levels)
    },
  )
  cleanups.push(async () => {
    await session.dispose()
    await server.stop(true)
  })
  return {
    session,
    requests,
    mutes,
    meterUpdates,
    snapshot: () => snapshot,
    snapshotCount: () => snapshotCount,
    emitMeters: (inputs: { inputName: string; inputLevelsMul: number[][] }[]) => {
      activeSocket?.send(
        JSON.stringify({
          op: 5,
          d: { eventType: 'InputVolumeMeters', eventIntent: 1 << 16, eventData: { inputs } },
        }),
      )
    },
    closeSocket: () => {
      activeSocket?.close()
    },
    holdScreenshot: () => {
      pendingScreenshot = true
    },
  }
}

test('connects to OBS v5 and includes global audio inputs absent from input list', async () => {
  const obs = fixture()
  await obs.session.connect()
  expect(obs.snapshot().connected).toBe(true)
  expect(obs.snapshot().version).toBe('33.0.0')
  expect(obs.snapshot().virtualCameraAvailable).toBe(false)
  expect(obs.snapshot().replayBuffer).toBe('stopped')
  expect(
    obs
      .snapshot()
      .inputs.map((input) => input.name)
      .toSorted(),
  ).toEqual(['Desktop', 'Microphone'])
  expect(obs.snapshot().inputs.find((input) => input.name === 'Desktop')).toMatchObject({
    global: true,
    active: true,
    muted: true,
  })
  expect(await obs.session.preview('Main')).toBe('data:image/jpeg;base64,AA==')
})

test('unavailable replay buffer leaves the OBS session and other controls usable', async () => {
  const obs = fixture({ replayBuffer: { code: 604, comment: 'Replay buffer is not available.' } })
  await obs.session.connect()
  expect(obs.snapshot()).toMatchObject({
    connected: true,
    error: null,
    replayBuffer: 'unavailable',
    programScene: 'Main',
    stats: { activeFps: 60 },
  })
  await obs.session.run({ kind: 'program', scene: 'Main' })
  expect(obs.requests).toContain('SetCurrentProgramScene')
  expect(obs.snapshot().connected).toBe(true)
})

test('reports an active replay buffer', async () => {
  const obs = fixture({ replayBuffer: { outputActive: true } })
  await obs.session.connect()
  expect(obs.snapshot().replayBuffer).toBe('active')
})

test('propagates unexpected replay buffer status errors', async () => {
  const obs = fixture({ replayBuffer: { code: 700, comment: 'Could not read replay status.' } })
  await expect(obs.session.connect()).rejects.toMatchObject({
    code: 700,
    message: 'Could not read replay status.',
  })
  expect(obs.snapshot().connected).toBe(false)
})

test('panic restores original mute states and mixer edits do not reload scene topology', async () => {
  const obs = fixture()
  await obs.session.connect()
  const topologyRequests = obs.requests.filter((request) => request === 'GetSceneItemList').length
  await obs.session.run({ kind: 'panic' })
  await obs.session.run({ kind: 'panic' })
  expect(obs.mutes.get('Microphone')).toBe(true)
  expect(obs.snapshot().panicActive).toBe(true)
  await obs.session.run({ kind: 'undo-panic' })
  expect(obs.mutes.get('Microphone')).toBe(false)
  expect(obs.mutes.get('Desktop')).toBe(true)
  expect(obs.snapshot().panicActive).toBe(false)
  await obs.session.run({ kind: 'volume', input: 'Microphone', db: -20 })
  expect(obs.snapshot().inputs.find((input) => input.name === 'Microphone')?.volumeDb).toBe(-20)
  expect(obs.requests.filter((request) => request === 'GetSceneItemList')).toHaveLength(
    topologyRequests,
  )
})

test('fixed transitions ignore supplied durations', async () => {
  const obs = fixture()
  await obs.session.connect()
  await obs.session.run({ kind: 'transition', name: 'Cut', duration: 300 })
  expect(obs.requests).toContain('TriggerStudioModeTransition')
  expect(obs.requests).not.toContain('SetCurrentSceneTransitionDuration')
})

test('dispose cancels pending requests and stops publishing', async () => {
  const obs = fixture()
  await obs.session.connect()
  obs.holdScreenshot()
  const screenshot = obs.session.preview('Main')
  const rejected = screenshot.then(
    () => {
      throw new Error('Expected cancellation')
    },
    (error: unknown) => {
      expect(error).toEqual(new Error('OBS session is closed'))
    },
  )
  await obs.session.dispose()
  await rejected
  const previous = obs.snapshot()
  await expect(obs.session.run({ kind: 'stream', active: true })).rejects.toThrow(
    'OBS session is closed',
  )
  expect(obs.snapshot()).toBe(previous)
})

test('active source traversal excludes children of hidden groups', () => {
  const item = {
    id: 1,
    scene: 'Main',
    name: 'Group',
    enabled: false,
    kind: 'group',
    children: [{ id: 2, scene: 'Group', name: 'Mic', enabled: true, kind: 'audio', children: [] }],
  }
  expect([...obsActiveSources([item])]).toEqual([])
  expect([...obsActiveSources([{ ...item, enabled: true }])]).toEqual(['Group', 'Mic'])
})

test('dispose cancels a connection awaiting the OBS hello handshake', async () => {
  const obs = fixture({ holdHello: true })
  const connecting = obs.session.connect().then(
    () => {
      throw new Error('Expected cancelled connection')
    },
    (error: unknown) => {
      expect(error).toEqual(new Error('OBS session is closed'))
    },
  )
  await obs.session.dispose()
  await connecting
  expect(obs.snapshot().connected).toBe(false)
})

test('volume meters stream at 50ms cadence without republishing snapshots and coalesce bursts', async () => {
  const obs = fixture()
  await obs.session.connect()
  await obs.session.setMetering(true)
  const snapshotsBefore = obs.snapshotCount()

  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.1, 0.2, 0.2]] }])
  await Bun.sleep(50)
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.2, 0.4, 0.4]] }])
  await Bun.sleep(50)
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.3, 0.6, 0.6]] }])
  await Bun.sleep(30)

  expect(obs.snapshotCount()).toBe(snapshotsBefore)
  expect(obs.meterUpdates.map((levels) => levels.get('Microphone'))).toEqual([[0.2], [0.4], [0.6]])

  // Burst faster than 16ms delivers the latest trailing sample without dropping it.
  const countBeforeBurst = obs.meterUpdates.length
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.1, 0.7, 0.7]] }])
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.1, 0.85, 0.85]] }])
  await Bun.sleep(40)
  expect(obs.meterUpdates.length).toBeGreaterThan(countBeforeBurst)
  expect(obs.meterUpdates.at(-1)?.get('Microphone')).toEqual([0.85])

  // Identical or sub-noise-floor packets do not emit redundant updates.
  const countBeforeSilent = obs.meterUpdates.length
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0, 0.00001, 0.00001]] }])
  await Bun.sleep(30)
  expect(obs.meterUpdates.length).toBe(countBeforeSilent + 1)
  expect(obs.meterUpdates.at(-1)?.size).toBe(0)
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0, 0.00002, 0.00002]] }])
  await Bun.sleep(30)
  expect(obs.meterUpdates.length).toBe(countBeforeSilent + 1)
})

test('disabling metering or closing the socket clears meter levels', async () => {
  const obs = fixture()
  await obs.session.connect()
  await obs.session.setMetering(true)
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.2, 0.5, 0.5]] }])
  await Bun.sleep(30)
  expect(obs.meterUpdates.at(-1)?.get('Microphone')).toEqual([0.5])

  await obs.session.setMetering(false)
  expect(obs.meterUpdates.at(-1)?.size).toBe(0)

  const afterDisable = obs.meterUpdates.length
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.2, 0.7, 0.7]] }])
  await Bun.sleep(30)
  expect(obs.meterUpdates.length).toBe(afterDisable)

  await obs.session.setMetering(true)
  obs.emitMeters([{ inputName: 'Microphone', inputLevelsMul: [[0.2, 0.6, 0.6]] }])
  await Bun.sleep(30)
  expect(obs.meterUpdates.at(-1)?.get('Microphone')).toEqual([0.6])

  obs.closeSocket()
  await Bun.sleep(30)
  expect(obs.meterUpdates.at(-1)?.size).toBe(0)
})

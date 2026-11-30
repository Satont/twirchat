import { expect, test } from 'bun:test'

import { SevenTVEventClient } from '../src/seventv/event-client'
import { sevenTVEventMessageSchema, type SevenTVEventMessage } from '../src/seventv/event-schemas'

type EventSocket = Bun.ServerWebSocket<SevenTVEventMessage[]>

async function until(check: () => boolean): Promise<void> {
  const deadline = performance.now() + 2000
  while (!check()) {
    if (performance.now() >= deadline) throw new Error('Timed out waiting for 7TV subscription.')
    await Bun.sleep(5)
  }
}

function hello(socket: EventSocket, sessionId: string, heartbeatInterval = 45_000): void {
  socket.send(
    JSON.stringify({
      op: 1,
      d: { heartbeat_interval: heartbeatInterval, session_id: sessionId, subscription_limit: 500 },
    }),
  )
}

test.each(['invalid Hello', 'missing heartbeat', 'server reconnect'])(
  '7TV retries a session with %s through the normal backoff',
  async (failure) => {
    const firstOpened = Promise.withResolvers<EventSocket>()
    const secondOpened = Promise.withResolvers<EventSocket>()
    const sessions = [firstOpened, secondOpened]
    const subscribed = Promise.withResolvers<SevenTVEventMessage>()
    let opened = 0
    const server = Bun.serve<SevenTVEventMessage[]>({
      hostname: '127.0.0.1',
      port: 0,
      fetch(request, listener) {
        return listener.upgrade(request, { data: [] })
          ? undefined
          : new Response('WebSocket upgrade required', { status: 400 })
      },
      websocket: {
        open(ws) {
          opened++
          sessions.shift()?.resolve(ws)
        },
        message(ws, raw) {
          const message = sevenTVEventMessageSchema.parse(JSON.parse(raw.toString()))
          ws.data.push(message)
          if (opened === 2) subscribed.resolve(message)
        },
      },
    })
    const client = new SevenTVEventClient(`ws://127.0.0.1:${server.port}`, 50)
    const disconnected = Promise.withResolvers<void>()
    client.onDisconnected = disconnected.resolve
    const type = 'emote_set.update'
    const condition = { object_id: 'retained-set' }
    try {
      client.subscribe(type, condition.object_id)
      await client.connect()
      const first = await firstOpened.promise
      if (failure === 'invalid Hello') {
        first.send(
          JSON.stringify({
            op: 1,
            d: { heartbeat_interval: 0, session_id: 'invalid-session', subscription_limit: 500 },
          }),
        )
        first.send(JSON.stringify({ op: 2 }))
      } else {
        hello(first, 'first-session', failure === 'missing heartbeat' ? 30 : undefined)
        await until(() => first.data.length > 0)
        if (failure === 'server reconnect') first.send(JSON.stringify({ op: 4 }))
      }
      await disconnected.promise
      expect(first.data).toEqual(
        failure === 'invalid Hello' ? [] : [{ op: 35, d: { type, condition } }],
      )

      const retryRequestedAt = performance.now()
      await client.connect()
      await until(() => opened >= 2)
      expect(performance.now() - retryRequestedAt).toBeGreaterThan(250)
      const second = await secondOpened.promise
      hello(second, 'working-session')
      expect(await subscribed.promise).toEqual({ op: 35, d: { type, condition } })
      await Bun.sleep(100)
      client.unsubscribe(type, condition.object_id)
      await until(() => second.data.length >= 2)
      expect(second.data).toEqual([
        { op: 35, d: { type, condition } },
        { op: 36, d: { type, condition } },
      ])
    } finally {
      client.disconnect()
      await server.stop(true)
    }
  },
)

test('7TV reconnect restores desired subscriptions on each new session', async () => {
  const firstOpened = Promise.withResolvers<EventSocket>()
  const secondOpened = Promise.withResolvers<EventSocket>()
  const thirdOpened = Promise.withResolvers<EventSocket>()
  const sessions = [firstOpened, secondOpened, thirdOpened]
  const server = Bun.serve<SevenTVEventMessage[]>({
    hostname: '127.0.0.1',
    port: 0,
    fetch(request, listener) {
      return listener.upgrade(request, { data: [] })
        ? undefined
        : new Response('WebSocket upgrade required', { status: 400 })
    },
    websocket: {
      open(ws) {
        sessions.shift()?.resolve(ws)
      },
      message(ws, raw) {
        const message = sevenTVEventMessageSchema.parse(JSON.parse(raw.toString()))
        ws.data.push(message)
        if (message.op === 34) {
          ws.send(
            JSON.stringify({
              op: 5,
              d: {
                command: 'RESUME',
                data: { success: false, dispatches_replayed: 0, subscriptions_restored: 0 },
              },
            }),
          )
        }
      },
    },
  })
  const client = new SevenTVEventClient(`ws://127.0.0.1:${server.port}`)
  const type = 'emote_set.update'
  const retained = { object_id: 'retained-set' }
  const retired = { object_id: 'retired-set' }
  const added = { object_id: 'new-set' }
  const temporary = { object_id: 'temporary-set' }
  const retainedSubscribe = { op: 35, d: { type, condition: retained } }
  const addedSubscribe = { op: 35, d: { type, condition: added } }
  const retainedDeleteSubscribe = {
    op: 35,
    d: { type: 'emote_set.delete', condition: retained },
  }

  try {
    client.subscribe(type, retained.object_id)
    client.subscribe(type, retired.object_id)
    client.subscribe('emote_set.delete', retained.object_id)
    client.subscribe(type, retained.object_id)
    await client.connect()
    const first = await firstOpened.promise
    hello(first, 'first-session')
    await until(() => first.data.length >= 3)
    expect(first.data).toEqual([
      retainedSubscribe,
      { op: 35, d: { type, condition: retired } },
      retainedDeleteSubscribe,
    ])

    const disconnected = Promise.withResolvers<void>()
    client.onDisconnected = disconnected.resolve
    first.close(1012, 'Restart')
    await disconnected.promise
    client.onDisconnected = null
    client.unsubscribe(type, retired.object_id)
    client.subscribe(type, added.object_id)

    const second = await secondOpened.promise
    hello(second, 'second-session')
    await until(() => second.data.length > 0)
    expect(second.data[0]).toEqual(retainedSubscribe)
    await until(() => second.data.length >= 3)
    expect(second.data).toEqual([retainedSubscribe, retainedDeleteSubscribe, addedSubscribe])

    second.send(JSON.stringify({ op: 4 }))
    const third = await thirdOpened.promise
    await until(() => client.isConnected)
    client.subscribe(type, temporary.object_id)
    client.unsubscribe(type, temporary.object_id)
    hello(third, 'third-session')
    await until(() => third.data.length >= 3)
    expect(third.data).toEqual([retainedSubscribe, retainedDeleteSubscribe, addedSubscribe])

    client.unsubscribe(type, retained.object_id)
    client.unsubscribe(type, retained.object_id)
    client.subscribe('emote_set.delete', retained.object_id)
    client.subscribe(type, temporary.object_id)
    await until(() => third.data.length >= 5)
    expect(third.data).toEqual([
      retainedSubscribe,
      retainedDeleteSubscribe,
      addedSubscribe,
      { op: 36, d: { type, condition: retained } },
      { op: 35, d: { type, condition: temporary } },
    ])
  } finally {
    client.disconnect()
    await server.stop(true)
  }
})

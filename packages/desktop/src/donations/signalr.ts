import { z } from 'zod'

const RECORD_SEPARATOR = '\u001e'
const HANDSHAKE_TIMEOUT_MS = 20_000
const KEEPALIVE_INTERVAL_MS = 15_000
const SERVER_TIMEOUT_MS = 60_000
const MAX_FRAME_BYTES = 1_048_576

const handshakeReply = z.object({
  error: z.string().optional(),
})

const signalRMessage = z.union([
  z.object({
    type: z.literal(1),
    target: z.string().min(1),
    arguments: z.array(z.unknown()).optional(),
  }),
  z.object({ type: z.literal(6) }),
  z.object({
    type: z.literal(7),
    error: z.string().optional(),
    allowReconnect: z.boolean().optional(),
  }),
  z.object({
    type: z.union([z.literal(2), z.literal(3), z.literal(4), z.literal(5)]),
  }),
])

const directNegotiateSchema = z.object({
  negotiateVersion: z.number().int().nonnegative().optional(),
  connectionToken: z.string().min(1).max(4096).optional(),
  connectionId: z.string().min(1).max(4096).optional(),
  availableTransports: z
    .array(
      z.object({
        transport: z.string(),
        transferFormats: z.array(z.string()),
      }),
    )
    .optional(),
})

const redirectNegotiateSchema = z.object({
  url: z.url(),
  accessToken: z.string().min(1).max(8192).optional(),
})

export const signalRNegotiateSchema = z.union([redirectNegotiateSchema, directNegotiateSchema])

export type SignalRNegotiateResponse = z.infer<typeof signalRNegotiateSchema>

interface SignalRConnection {
  socket: WebSocket
  signal: AbortSignal
  onConnected: () => void
  onInvocation: (target: string, args: readonly unknown[]) => void
  keepAliveIntervalMs?: number
  serverTimeoutMs?: number
  handshakeTimeoutMs?: number
}

function toWebSocketUrl(url: URL): URL {
  const next = new URL(url.href)
  if (next.protocol === 'https:') next.protocol = 'wss:'
  else if (next.protocol === 'http:') next.protocol = 'ws:'
  else if (next.protocol !== 'wss:' && next.protocol !== 'ws:')
    throw new Error('Donation SignalR hub returned an unsupported URL protocol.')
  return next
}

export function buildSignalRWebSocketUrl(
  hubUrl: URL,
  accessToken: string,
  negotiate: SignalRNegotiateResponse,
): string {
  if ('url' in negotiate) {
    const redirected = new URL(negotiate.url)
    if (redirected.protocol !== 'https:' && redirected.protocol !== 'wss:')
      throw new Error('Donation SignalR hub redirected to an insecure URL.')
    const wsUrl = toWebSocketUrl(redirected)
    wsUrl.searchParams.set('access_token', negotiate.accessToken ?? accessToken)
    return wsUrl.href
  }

  if (negotiate.availableTransports) {
    const supportsWebSockets = negotiate.availableTransports.some(
      (entry) => entry.transport === 'WebSockets' && entry.transferFormats.includes('Text'),
    )
    if (!supportsWebSockets)
      throw new Error('Donation SignalR hub does not advertise text WebSockets.')
  }

  const wsUrl = toWebSocketUrl(hubUrl)
  const id = negotiate.connectionToken ?? negotiate.connectionId
  if (id) wsUrl.searchParams.set('id', id)
  wsUrl.searchParams.set('access_token', accessToken)
  return wsUrl.href
}

export async function runSignalR({
  socket,
  signal,
  onConnected,
  onInvocation,
  keepAliveIntervalMs = KEEPALIVE_INTERVAL_MS,
  serverTimeoutMs = SERVER_TIMEOUT_MS,
  handshakeTimeoutMs = HANDSHAKE_TIMEOUT_MS,
}: SignalRConnection): Promise<void> {
  const completion = Promise.withResolvers<void>()
  let handshaked = false
  let buffer = ''
  let ended = false
  let keepalive: ReturnType<typeof setInterval> | undefined
  let serverTimeout: ReturnType<typeof setTimeout> | undefined

  function finish(error?: unknown): void {
    if (ended) return
    ended = true
    if (error) completion.reject(error)
    else completion.resolve()
  }

  function sendFrame(payload: object): void {
    if (ended) return
    try {
      socket.send(`${JSON.stringify(payload)}${RECORD_SEPARATOR}`)
    } catch {
      finish(new Error('Donation SignalR send failed.'))
    }
  }

  function resetServerTimeout(): void {
    clearTimeout(serverTimeout)
    serverTimeout = setTimeout(
      () => finish(new Error('Donation SignalR server heartbeat timed out.')),
      serverTimeoutMs,
    )
  }

  function open(): void {
    sendFrame({ protocol: 'json', version: 1 })
  }

  function close(): void {
    finish(new Error('Donation SignalR disconnected.'))
  }

  function fail(): void {
    finish(new Error('Donation SignalR connection failed.'))
  }

  function cancel(): void {
    finish()
  }

  function receiveRecord(raw: unknown): void {
    if (!handshaked) {
      const reply = handshakeReply.parse(raw)
      if (reply.error) {
        finish(new Error(`Donation SignalR handshake rejected: ${reply.error}`))
        return
      }
      handshaked = true
      clearTimeout(handshake)
      resetServerTimeout()
      keepalive = setInterval(() => sendFrame({ type: 6 }), keepAliveIntervalMs)
      onConnected()
      return
    }

    resetServerTimeout()
    const parsed = signalRMessage.parse(raw)
    if (parsed.type === 1) {
      onInvocation(parsed.target, parsed.arguments ?? [])
    } else if (parsed.type === 7) {
      finish(new Error(parsed.error || 'Donation SignalR hub closed the connection.'))
    }
  }

  function message(event: MessageEvent): void {
    try {
      const chunk = z.string().max(MAX_FRAME_BYTES).parse(event.data)
      if (buffer.length + chunk.length > MAX_FRAME_BYTES) {
        finish(new Error('Donation SignalR frame exceeded maximum size.'))
        return
      }
      buffer += chunk
      const records = buffer.split(RECORD_SEPARATOR)
      buffer = records.pop() ?? ''
      for (const record of records) {
        if (ended) break
        if (record.trim()) receiveRecord(JSON.parse(record))
      }
    } catch {
      finish(new Error('Donation SignalR returned an invalid message.'))
    }
  }

  const handshake = setTimeout(
    () => finish(new Error('Donation SignalR handshake timed out.')),
    handshakeTimeoutMs,
  )
  socket.addEventListener('open', open)
  socket.addEventListener('close', close)
  socket.addEventListener('error', fail)
  socket.addEventListener('message', message)
  signal.addEventListener('abort', cancel, { once: true })
  if (signal.aborted) cancel()

  try {
    await completion.promise
  } finally {
    clearTimeout(handshake)
    clearInterval(keepalive)
    clearTimeout(serverTimeout)
    signal.removeEventListener('abort', cancel)
    socket.removeEventListener('open', open)
    socket.removeEventListener('close', close)
    socket.removeEventListener('error', fail)
    socket.removeEventListener('message', message)
    socket.close()
  }
}

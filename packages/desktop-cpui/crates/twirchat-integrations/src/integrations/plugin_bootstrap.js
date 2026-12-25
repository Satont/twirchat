// Embedded QuickJS bootstrap providing Web/Node APIs and the TwirChat v1 PluginApi bridge.
// Native bindings injected on globalThis before this script runs:
//   __twirchat_send(jsonLine)
//   __twirchat_exit(code)
//   __twirchat_log(level, message)
//   __twirchat_uuid()
//   __twirchat_url_parse(input, base)
//   __twirchat_timer_set(id, delayMs)
//   __twirchat_timer_clear(id)
//   __twirchat_fetch_start(id, url, method, headersJson, body)
//   __twirchat_fetch_abort(id)
//   __twirchat_ws_connect(id, url, protocolsJson)
//   __twirchat_ws_send(id, data)
//   __twirchat_ws_close(id, code, reason)

;(function bootstrapTwirChatPluginRuntime() {
  const g = globalThis

  if (typeof Array.prototype.toSorted !== 'function') {
    Object.defineProperty(Array.prototype, 'toSorted', {
      configurable: true,
      writable: true,
      value: function toSorted(compareFn) {
        return Array.from(this).sort(compareFn)
      },
    })
  }

  if (typeof Promise.withResolvers !== 'function') {
    Promise.withResolvers = function withResolvers() {
      let resolve
      let reject
      const promise = new Promise((res, rej) => {
        resolve = res
        reject = rej
      })
      return { promise, resolve, reject }
    }
  }

  // ── console ─────────────────────────────────────────────────────────────
  function formatLogArgs(args) {
    return args
      .map((a) => {
        if (typeof a === 'string') return a
        if (a instanceof Error) return a.stack || a.message || String(a)
        try {
          return JSON.stringify(a)
        } catch {
          return String(a)
        }
      })
      .join(' ')
  }
  g.console = {
    log: (...args) => g.__twirchat_log('info', formatLogArgs(args)),
    info: (...args) => g.__twirchat_log('info', formatLogArgs(args)),
    debug: (...args) => g.__twirchat_log('debug', formatLogArgs(args)),
    warn: (...args) => g.__twirchat_log('warn', formatLogArgs(args)),
    error: (...args) => g.__twirchat_log('error', formatLogArgs(args)),
  }

  // ── crypto ──────────────────────────────────────────────────────────────
  g.crypto = Object.assign(g.crypto || {}, {
    randomUUID: () => g.__twirchat_uuid(),
  })

  // ── Timers ──────────────────────────────────────────────────────────────
  let nextTimerId = 1
  const activeTimers = new Map()

  function scheduleTimer(callback, delay, args, repeating) {
    const id = nextTimerId++
    const ms = Math.max(0, Math.floor(Number(delay) || 0))
    const fn = typeof callback === 'function' ? callback : () => {}
    activeTimers.set(id, { fn, args, ms, repeating })
    g.__twirchat_timer_set(id, ms)
    return id
  }

  function cancelTimer(id) {
    if (activeTimers.delete(id)) {
      g.__twirchat_timer_clear(id)
    }
  }

  g.setTimeout = (fn, delay = 0, ...args) => scheduleTimer(fn, delay, args, false)
  g.clearTimeout = (id) => cancelTimer(id)
  g.setInterval = (fn, delay = 0, ...args) => scheduleTimer(fn, delay, args, true)
  g.clearInterval = (id) => cancelTimer(id)

  g.__twirchat_on_timer = (id) => {
    const entry = activeTimers.get(id)
    if (!entry) return
    if (entry.repeating) {
      g.__twirchat_timer_set(id, entry.ms)
    } else {
      activeTimers.delete(id)
    }
    try {
      entry.fn(...entry.args)
    } catch (err) {
      failPlugin(err)
    }
  }

  // ── AbortSignal & AbortController ───────────────────────────────────────
  function createAbortError(reason) {
    if (reason !== undefined) return reason
    const err = new Error('The operation was aborted.')
    err.name = 'AbortError'
    return err
  }

  class AbortSignal {
    constructor() {
      this._aborted = false
      this._reason = undefined
      this._listeners = []
      this.onabort = null
    }

    get aborted() {
      return this._aborted
    }

    get reason() {
      return this._reason
    }

    throwIfAborted() {
      if (this._aborted) throw this._reason
    }

    addEventListener(type, listener, options) {
      if (type !== 'abort' || typeof listener !== 'function') return
      const once =
        options === true ? false : Boolean(options && typeof options === 'object' && options.once)
      if (this._aborted) {
        return
      }
      this._listeners.push({ listener, once })
    }

    removeEventListener(type, listener) {
      if (type !== 'abort') return
      this._listeners = this._listeners.filter((entry) => entry.listener !== listener)
    }

    _fireAbort(reason) {
      if (this._aborted) return
      this._aborted = true
      this._reason = createAbortError(reason)
      const list = this._listeners.slice()
      this._listeners = []
      const event = { type: 'abort', target: this }
      if (typeof this.onabort === 'function') {
        try {
          this.onabort(event)
        } catch (err) {
          failPlugin(err)
        }
      }
      for (const item of list) {
        try {
          item.listener(event)
        } catch (err) {
          failPlugin(err)
        }
      }
    }

    static abort(reason) {
      const sig = new AbortSignal()
      sig._fireAbort(reason)
      return sig
    }

    static timeout(ms) {
      const sig = new AbortSignal()
      const err = new Error('The operation timed out.')
      err.name = 'TimeoutError'
      g.setTimeout(() => sig._fireAbort(err), ms)
      return sig
    }

    static any(signals) {
      const composite = new AbortSignal()
      const list = Array.from(signals || [])
      for (const s of list) {
        if (s && s.aborted) {
          composite._fireAbort(s.reason)
          return composite
        }
      }
      const cleanups = []
      const onSubAbort = (src) => {
        for (const off of cleanups) off()
        cleanups.length = 0
        composite._fireAbort(src.reason)
      }
      for (const s of list) {
        if (!s || typeof s.addEventListener !== 'function') continue
        const handler = () => onSubAbort(s)
        s.addEventListener('abort', handler, { once: true })
        cleanups.push(() => s.removeEventListener('abort', handler))
      }
      return composite
    }
  }

  class AbortController {
    constructor() {
      this.signal = new AbortSignal()
    }

    abort(reason) {
      this.signal._fireAbort(reason)
    }
  }

  g.AbortSignal = AbortSignal
  g.AbortController = AbortController

  // ── URLSearchParams & URL ───────────────────────────────────────────────
  class URLSearchParams {
    constructor(init) {
      this._entries = []
      if (typeof init === 'string') {
        const s = init.startsWith('?') ? init.slice(1) : init
        if (s) {
          for (const part of s.split('&')) {
            if (!part) continue
            const eq = part.indexOf('=')
            const rawKey = eq >= 0 ? part.slice(0, eq) : part
            const rawVal = eq >= 0 ? part.slice(eq + 1) : ''
            this._entries.push([
              decodeURIComponent(rawKey.replace(/\+/g, ' ')),
              decodeURIComponent(rawVal.replace(/\+/g, ' ')),
            ])
          }
        }
      } else if (init && typeof init === 'object') {
        for (const [k, v] of Object.entries(init)) {
          this._entries.push([String(k), String(v)])
        }
      }
    }

    append(name, value) {
      this._entries.push([String(name), String(value)])
    }

    get(name) {
      const key = String(name)
      const hit = this._entries.find(([k]) => k === key)
      return hit ? hit[1] : null
    }

    set(name, value) {
      const key = String(name)
      const val = String(value)
      let replaced = false
      const next = []
      for (const entry of this._entries) {
        if (entry[0] === key) {
          if (!replaced) {
            next.push([key, val])
            replaced = true
          }
        } else {
          next.push(entry)
        }
      }
      if (!replaced) next.push([key, val])
      this._entries = next
    }

    delete(name) {
      const key = String(name)
      this._entries = this._entries.filter(([k]) => k !== key)
    }

    has(name) {
      return this.get(name) !== null
    }

    entries() {
      return this._entries[Symbol.iterator]()
    }

    [Symbol.iterator]() {
      return this.entries()
    }

    toString() {
      return this._entries
        .map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`)
        .join('&')
    }
  }

  function parseUrlRaw(input, base) {
    const raw = g.__twirchat_url_parse(
      String(input),
      base === undefined || base === null ? null : String(base),
    )
    return JSON.parse(raw)
  }

  class URL {
    constructor(input, base) {
      const parsed = parseUrlRaw(input, base)
      if (!parsed.ok) {
        throw new TypeError(parsed.error || 'Invalid URL')
      }
      this._apply(parsed)
    }

    _apply(parsed) {
      this._href = parsed.href
      this._origin = parsed.origin
      this._protocol = parsed.protocol
      this._username = parsed.username
      this._password = parsed.password
      this._host = parsed.host
      this._hostname = parsed.hostname
      this._port = parsed.port
      this._pathname = parsed.pathname
      this._search = parsed.search
      this._hash = parsed.hash
    }

    _reparse(nextHref) {
      const parsed = parseUrlRaw(nextHref, null)
      if (parsed.ok) this._apply(parsed)
    }

    get href() {
      return this._href
    }
    set href(v) {
      const parsed = parseUrlRaw(v, null)
      if (!parsed.ok) throw new TypeError(parsed.error || 'Invalid URL')
      this._apply(parsed)
    }

    get origin() {
      return this._origin
    }

    get protocol() {
      return this._protocol
    }
    set protocol(v) {
      const clean = String(v).replace(/:+$/u, '')
      const idx = this._href.indexOf(':')
      if (idx > 0 && clean) {
        this._reparse(`${clean}:${this._href.slice(idx + 1)}`)
      }
    }

    get username() {
      return this._username
    }
    get password() {
      return this._password
    }
    get host() {
      return this._host
    }
    get hostname() {
      return this._hostname
    }
    get port() {
      return this._port
    }
    get pathname() {
      return this._pathname
    }
    set pathname(v) {
      const nextPath = String(v).startsWith('/') ? String(v) : `/${String(v)}`
      this._reparse(`${this._origin}${nextPath}${this._search}${this._hash}`)
    }
    get search() {
      return this._search
    }
    set search(v) {
      const s = String(v)
      const q = s ? (s.startsWith('?') ? s : `?${s}`) : ''
      this._reparse(`${this._origin}${this._pathname}${q}${this._hash}`)
    }
    get hash() {
      return this._hash
    }
    set hash(v) {
      const s = String(v)
      const h = s ? (s.startsWith('#') ? s : `#${s}`) : ''
      this._reparse(`${this._origin}${this._pathname}${this._search}${h}`)
    }
    get searchParams() {
      return new URLSearchParams(this._search)
    }

    toString() {
      return this._href
    }

    toJSON() {
      return this._href
    }

    static parse(input, base) {
      try {
        return new URL(input, base)
      } catch {
        return null
      }
    }
  }

  g.URL = URL
  g.URLSearchParams = URLSearchParams

  // ── TextEncoder / TextDecoder (UTF-8) ───────────────────────────────────
  class TextEncoder {
    encode(input = '') {
      const str = String(input)
      const bytes = []
      for (let i = 0; i < str.length; i++) {
        let code = str.codePointAt(i)
        if (code > 0xffff) i++
        if (code <= 0x7f) {
          bytes.push(code)
        } else if (code <= 0x7ff) {
          bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f))
        } else if (code <= 0xffff) {
          bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f))
        } else {
          bytes.push(
            0xf0 | (code >> 18),
            0x80 | ((code >> 12) & 0x3f),
            0x80 | ((code >> 6) & 0x3f),
            0x80 | (code & 0x3f),
          )
        }
      }
      return new Uint8Array(bytes)
    }
  }

  class TextDecoder {
    decode(input) {
      if (!input) return ''
      const bytes = input instanceof Uint8Array ? input : new Uint8Array(input)
      let out = ''
      let i = 0
      while (i < bytes.length) {
        const b0 = bytes[i++]
        if (b0 < 0x80) {
          out += String.fromCharCode(b0)
        } else if ((b0 & 0xe0) === 0xc0 && i < bytes.length) {
          const b1 = bytes[i++] & 0x3f
          out += String.fromCharCode(((b0 & 0x1f) << 6) | b1)
        } else if ((b0 & 0xf0) === 0xe0 && i + 1 < bytes.length) {
          const b1 = bytes[i++] & 0x3f
          const b2 = bytes[i++] & 0x3f
          out += String.fromCharCode(((b0 & 0x0f) << 12) | (b1 << 6) | b2)
        } else if ((b0 & 0xf8) === 0xf0 && i + 2 < bytes.length) {
          const b1 = bytes[i++] & 0x3f
          const b2 = bytes[i++] & 0x3f
          const b3 = bytes[i++] & 0x3f
          const cp = ((b0 & 0x07) << 18) | (b1 << 12) | (b2 << 6) | b3
          out += String.fromCodePoint(cp)
        } else {
          out += '\ufffd'
        }
      }
      return out
    }
  }

  g.TextEncoder = TextEncoder
  g.TextDecoder = TextDecoder

  // ── Headers & fetch ─────────────────────────────────────────────────────
  class Headers {
    constructor(init) {
      this._map = new Map()
      if (init instanceof Headers) {
        for (const [k, v] of init._map.entries()) this._map.set(k, v)
      } else if (Array.isArray(init)) {
        for (const pair of init) {
          if (Array.isArray(pair) && pair.length >= 2) this.set(pair[0], pair[1])
        }
      } else if (init && typeof init === 'object') {
        for (const [k, v] of Object.entries(init)) this.set(k, v)
      }
    }

    get(name) {
      const hit = this._map.get(String(name).toLowerCase())
      return hit === undefined ? null : hit
    }

    set(name, value) {
      this._map.set(String(name).toLowerCase(), String(value))
    }

    has(name) {
      return this._map.has(String(name).toLowerCase())
    }

    entries() {
      return this._map.entries()
    }

    [Symbol.iterator]() {
      return this._map.entries()
    }
  }

  g.Headers = Headers

  let nextFetchId = 1
  const pendingFetches = new Map()

  g.fetch = (input, init = {}) => {
    const url = input instanceof URL ? input.href : String(input)
    const method = init && typeof init.method === 'string' ? init.method : 'GET'
    const signal = init && init.signal ? init.signal : null
    if (signal && signal.aborted) {
      return Promise.reject(createAbortError(signal.reason))
    }
    const headersObj = {}
    if (init && init.headers) {
      const h = new Headers(init.headers)
      for (const [k, v] of h.entries()) headersObj[k] = v
    }
    const body = init && init.body !== undefined && init.body !== null ? String(init.body) : null

    const id = nextFetchId++
    return new Promise((resolve, reject) => {
      let onAbort = null
      const cleanup = () => {
        if (signal && onAbort) {
          signal.removeEventListener('abort', onAbort)
          onAbort = null
        }
      }
      if (signal && typeof signal.addEventListener === 'function') {
        onAbort = () => {
          if (pendingFetches.delete(id)) {
            g.__twirchat_fetch_abort(id)
            reject(createAbortError(signal.reason))
          }
        }
        signal.addEventListener('abort', onAbort, { once: true })
      }
      pendingFetches.set(id, { resolve, reject, cleanup })
      g.__twirchat_fetch_start(id, url, method, JSON.stringify(headersObj), body)
    })
  }

  g.__twirchat_on_fetch = (id, payloadJson) => {
    const entry = pendingFetches.get(id)
    if (!entry) return
    pendingFetches.delete(id)
    entry.cleanup()
    let data
    try {
      data = JSON.parse(payloadJson || '{}')
    } catch {
      entry.reject(new Error('Invalid fetch response payload'))
      return
    }
    if (!data.ok) {
      entry.reject(new Error(data.error || 'Fetch failed'))
      return
    }
    let parsedHeaders = {}
    try {
      parsedHeaders = JSON.parse(data.headersJson || '{}')
    } catch {
      parsedHeaders = {}
    }
    const headers = new Headers(parsedHeaders)
    const text = data.bodyText || ''
    const status = Number(data.status) || 0
    entry.resolve({
      ok: status >= 200 && status < 300,
      status,
      statusText: data.statusText || '',
      url: data.url || '',
      headers,
      text: () => Promise.resolve(text),
      json: () => {
        try {
          return Promise.resolve(JSON.parse(text))
        } catch (err) {
          return Promise.reject(err)
        }
      },
      bytes: () => Promise.resolve(new TextEncoder().encode(text)),
      arrayBuffer: () => Promise.resolve(new TextEncoder().encode(text).buffer),
    })
  }

  // ── WebSocket ───────────────────────────────────────────────────────────
  let nextWsId = 1
  const activeSockets = new Map()

  class WebSocket {
    constructor(url, protocols) {
      this._id = nextWsId++
      this.url = url instanceof URL ? url.href : String(url)
      this.protocol = ''
      this.readyState = WebSocket.CONNECTING
      this.onopen = null
      this.onmessage = null
      this.onclose = null
      this.onerror = null
      this._listeners = { open: [], message: [], close: [], error: [] }
      activeSockets.set(this._id, this)
      const protoList = Array.isArray(protocols)
        ? protocols.map(String)
        : typeof protocols === 'string' && protocols
          ? [protocols]
          : []
      g.__twirchat_ws_connect(this._id, this.url, JSON.stringify(protoList))
    }

    addEventListener(type, listener, options) {
      const list = this._listeners[type]
      if (!list || typeof listener !== 'function') return
      const once =
        options === true ? false : Boolean(options && typeof options === 'object' && options.once)
      list.push({ listener, once })
    }

    removeEventListener(type, listener) {
      const list = this._listeners[type]
      if (!list) return
      this._listeners[type] = list.filter((entry) => entry.listener !== listener)
    }

    _dispatch(type, event) {
      const handler = this[`on${type}`]
      if (typeof handler === 'function') {
        try {
          handler.call(this, event)
        } catch (err) {
          failPlugin(err)
        }
      }
      const list = this._listeners[type]
      if (!list || list.length === 0) return
      const copy = list.slice()
      this._listeners[type] = list.filter((entry) => !entry.once)
      for (const entry of copy) {
        try {
          entry.listener.call(this, event)
        } catch (err) {
          failPlugin(err)
        }
      }
    }

    send(data) {
      if (this.readyState !== WebSocket.OPEN) {
        throw new Error('WebSocket is not open.')
      }
      g.__twirchat_ws_send(this._id, String(data))
    }

    close(code = 1000, reason = '') {
      if (this.readyState === WebSocket.CLOSING || this.readyState === WebSocket.CLOSED) return
      this.readyState = WebSocket.CLOSING
      g.__twirchat_ws_close(this._id, Number(code) || 1000, String(reason || ''))
    }
  }

  WebSocket.CONNECTING = 0
  WebSocket.OPEN = 1
  WebSocket.CLOSING = 2
  WebSocket.CLOSED = 3
  WebSocket.prototype.CONNECTING = 0
  WebSocket.prototype.OPEN = 1
  WebSocket.prototype.CLOSING = 2
  WebSocket.prototype.CLOSED = 3

  g.WebSocket = WebSocket

  g.__twirchat_on_ws = (id, kind, arg1, arg2) => {
    const ws = activeSockets.get(id)
    if (!ws) return
    if (kind === 'open') {
      ws.readyState = WebSocket.OPEN
      ws.protocol = arg1 || ''
      ws._dispatch('open', { type: 'open', target: ws })
    } else if (kind === 'message') {
      ws._dispatch('message', { type: 'message', data: arg1, target: ws })
    } else if (kind === 'error') {
      ws._dispatch('error', { type: 'error', message: arg1 || 'WebSocket error', target: ws })
    } else if (kind === 'close') {
      ws.readyState = WebSocket.CLOSED
      activeSockets.delete(id)
      ws._dispatch('close', {
        type: 'close',
        code: Number(arg1) || 1000,
        reason: arg2 || '',
        wasClean: Number(arg1) === 1000,
        target: ws,
      })
    }
  }

  // ── TwirChat v1 PluginApi & JSON-RPC 2.0 protocol bridge ───────────────
  const PLUGIN_API_VERSION = 1
  const MAX_COMMANDS = 64
  const MAX_TRANSPORTS = 8
  const MAX_CONNECTIONS = 64
  const MAX_PENDING_REQUESTS = 32
  const MAX_BATCH = 32
  const MAX_TRANSPORT_QUEUE = 512
  const MAX_EMOTE_POSITIONS = 64
  const COMMAND_NAME_RE = /^[a-z][a-z\d_-]{0,31}$/u
  const TRANSPORT_ID_RE = /^[a-z][a-z\d-]{0,31}$/u
  const HEX_COLOR_RE = /^#[\da-f]{6}$/iu
  const EVENT_NAMES = [
    'message',
    'channelStatus',
    'chatEvent',
    'roomState',
    'moderation',
    'chatCleared',
  ]

  function pluginError(error) {
    const text =
      error instanceof Error
        ? error.message
        : typeof error === 'string'
          ? error
          : 'Unknown plugin error.'
    return text.slice(0, 1000) || 'Unknown plugin error.'
  }

  function isRecord(v) {
    return typeof v === 'object' && v !== null && !Array.isArray(v)
  }

  function parseChannel(value) {
    if (!isRecord(value)) throw new Error('Invalid channel object.')
    const { platform, id, name, watchedChannelId } = value
    if (typeof platform !== 'string' || !platform || platform.length > 96)
      throw new Error('Invalid channel platform.')
    if (typeof id !== 'string' || !id || id.length > 256) throw new Error('Invalid channel id.')
    if (typeof name !== 'string' || !name.trim() || name.length > 256)
      throw new Error('Invalid channel name.')
    if (
      watchedChannelId !== undefined &&
      (typeof watchedChannelId !== 'string' || !watchedChannelId || watchedChannelId.length > 256)
    ) {
      throw new Error('Invalid watchedChannelId.')
    }
    return watchedChannelId !== undefined
      ? { platform, id, name, watchedChannelId }
      : { platform, id, name }
  }

  function parseTransportStatus(value) {
    if (!isRecord(value)) throw new Error('Invalid transport status.')
    const { status, error } = value
    if (
      status !== 'connecting' &&
      status !== 'connected' &&
      status !== 'disconnected' &&
      status !== 'error'
    ) {
      throw new Error('Invalid transport status value.')
    }
    if (error !== undefined && (typeof error !== 'string' || !error || error.length > 1000)) {
      throw new Error('Invalid transport status error.')
    }
    return error !== undefined ? { status, error } : { status }
  }

  function parseTransportEmotes(raw, messageLength) {
    if (raw === undefined) return undefined
    if (!Array.isArray(raw) || raw.length > MAX_EMOTE_POSITIONS)
      throw new Error('Invalid emote list.')
    const result = []
    let totalPositions = 0
    for (const item of raw) {
      if (!isRecord(item)) throw new Error('Invalid emote entry.')
      const { id, name, imageUrl, positions: rawPositions, aspectRatio } = item
      if (typeof id !== 'string' || !id || id.length > 256) throw new Error('Invalid emote id.')
      if (typeof name !== 'string' || !name.trim() || name.length > 256)
        throw new Error('Invalid emote name.')
      if (
        typeof imageUrl !== 'string' ||
        imageUrl.length > 2048 ||
        !imageUrl.startsWith('https://')
      ) {
        throw new Error('Invalid emote imageUrl.')
      }
      const parsedUrl = URL.parse(imageUrl)
      if (!parsedUrl || parsedUrl.protocol !== 'https:' || parsedUrl.username || parsedUrl.password)
        throw new Error('Invalid emote imageUrl.')
      if (!Array.isArray(rawPositions) || rawPositions.length === 0)
        throw new Error('Invalid emote positions.')
      const positions = []
      for (const pos of rawPositions) {
        if (!isRecord(pos)) throw new Error('Invalid emote position.')
        const { start, end } = pos
        if (
          typeof start !== 'number' ||
          typeof end !== 'number' ||
          !Number.isInteger(start) ||
          !Number.isInteger(end) ||
          start < 0 ||
          start > end ||
          end >= messageLength
        ) {
          throw new Error('Invalid emote positions.')
        }
        totalPositions++
        if (totalPositions > MAX_EMOTE_POSITIONS) throw new Error('Too many emote positions.')
        positions.push({ start, end })
      }
      if (
        aspectRatio !== undefined &&
        (typeof aspectRatio !== 'number' || !Number.isFinite(aspectRatio) || aspectRatio <= 0)
      ) {
        throw new Error('Invalid emote aspectRatio.')
      }
      result.push(
        aspectRatio !== undefined
          ? { id, name, imageUrl, positions, aspectRatio }
          : { id, name, imageUrl, positions },
      )
    }
    return result
  }

  function parseTransportMessage(value) {
    if (!isRecord(value)) throw new Error('Invalid transport message.')
    const { id, text, author: rawAuthor, timestamp, historical } = value
    if (typeof id !== 'string' || !id || id.length > 256) throw new Error('Invalid message id.')
    if (typeof text !== 'string' || !text || text.length > 16384)
      throw new Error('Invalid message text.')
    if (!isRecord(rawAuthor)) throw new Error('Invalid message author.')
    if (typeof rawAuthor.id !== 'string' || !rawAuthor.id || rawAuthor.id.length > 256)
      throw new Error('Invalid author id.')
    if (
      typeof rawAuthor.name !== 'string' ||
      !rawAuthor.name.trim() ||
      rawAuthor.name.length > 256
    ) {
      throw new Error('Invalid author name.')
    }
    const author = { id: rawAuthor.id, name: rawAuthor.name }
    if (
      typeof rawAuthor.username === 'string' &&
      rawAuthor.username.trim() &&
      rawAuthor.username.length <= 256
    ) {
      author.username = rawAuthor.username
    }
    if (typeof rawAuthor.color === 'string' && HEX_COLOR_RE.test(rawAuthor.color)) {
      author.color = rawAuthor.color
    }
    const emotes = parseTransportEmotes(value.emotes, text.length)
    if (
      timestamp !== undefined &&
      (typeof timestamp !== 'number' || !Number.isFinite(timestamp) || timestamp < 0)
    ) {
      throw new Error('Invalid message timestamp.')
    }
    if (historical !== undefined && typeof historical !== 'boolean') {
      throw new Error('Invalid message historical flag.')
    }
    const out = { id, author, text }
    if (emotes !== undefined) out.emotes = emotes
    if (timestamp !== undefined) out.timestamp = timestamp
    if (historical !== undefined) out.historical = historical
    return out
  }

  const commands = new Map()
  const eventHandlers = {
    message: new Set(),
    channelStatus: new Set(),
    chatEvent: new Set(),
    roomState: new Set(),
    moderation: new Set(),
    chatCleared: new Set(),
  }
  const transports = new Map()
  const connections = new Map()
  const pendingHostRequests = new Map()

  let nextHostRequestId = 1
  let active = false
  let failed = false
  let stopping = false
  let cleanupPlugin

  function writeFrame(frame) {
    g.__twirchat_send(JSON.stringify(frame))
  }

  function failPlugin(error) {
    if (failed) return
    failed = true
    writeFrame({
      jsonrpc: '2.0',
      method: 'fatal',
      params: { error: pluginError(error) },
    })
    g.__twirchat_exit(1)
  }

  function ensureRegistering() {
    if (active) throw new Error('Register plugin capabilities during activation.')
  }

  function sendHostRequest(method, params) {
    if (stopping) return Promise.reject(new Error('Plugin is shutting down.'))
    if (pendingHostRequests.size >= MAX_PENDING_REQUESTS) {
      return Promise.reject(new Error('Too many plugin API requests.'))
    }
    const id = nextHostRequestId++
    return new Promise((resolve, reject) => {
      pendingHostRequests.set(id, { resolve, reject })
      writeFrame({ jsonrpc: '2.0', id, method, params })
    })
  }

  let inFlightTransportFlush = false
  let transportFlushTimer
  const queuedUpdates = []

  function scheduleTransportFlush() {
    if (inFlightTransportFlush || transportFlushTimer !== undefined || queuedUpdates.length === 0)
      return
    transportFlushTimer = g.setTimeout(() => {
      transportFlushTimer = undefined
      if (failed || stopping || inFlightTransportFlush || queuedUpdates.length === 0) return
      inFlightTransportFlush = true
      const batch = queuedUpdates.splice(0, MAX_BATCH)
      sendHostRequest('transportUpdates', { updates: batch })
        .catch(failPlugin)
        .finally(() => {
          inFlightTransportFlush = false
          scheduleTransportFlush()
        })
    }, 0)
  }

  function queueTransportUpdate(update) {
    if (failed || stopping) return
    if (queuedUpdates.length >= MAX_TRANSPORT_QUEUE) {
      if (update.kind === 'status') {
        const oldestMessage = queuedUpdates.findIndex((item) => item.kind === 'message')
        if (oldestMessage >= 0) queuedUpdates.splice(oldestMessage, 1)
        else queuedUpdates.shift()
      } else {
        queuedUpdates.shift()
      }
    }
    queuedUpdates.push(update)
    scheduleTransportFlush()
  }

  async function disconnect(connectionId) {
    const conn = connections.get(connectionId)
    if (!conn) return
    connections.delete(connectionId)
    conn.abort.abort()
    if (conn.cleanup) await conn.cleanup()
  }

  async function shutdown() {
    if (stopping) return
    stopping = true
    const disconnects = Array.from(connections.keys(), disconnect)
    await Promise.allSettled(disconnects)
    if (cleanupPlugin) {
      try {
        await cleanupPlugin()
      } catch {
        // Ignore cleanup errors during shutdown
      }
    }
    g.__twirchat_exit(0)
  }

  async function dispatchRequest(method, params) {
    switch (method) {
      case 'ping':
        return 'pong'
      case 'command': {
        const name = isRecord(params) ? params.name : undefined
        if (typeof name !== 'string') throw new Error('Missing command name.')
        const handler = commands.get(name.toLowerCase())
        if (!handler) throw new Error(`Command /${name} is unavailable.`)
        const rawInput = isRecord(params) ? params.input : null
        const input = {
          text: isRecord(rawInput) && typeof rawInput.text === 'string' ? rawInput.text : '',
          args:
            isRecord(rawInput) && Array.isArray(rawInput.args)
              ? rawInput.args.filter((a) => typeof a === 'string')
              : [],
          channel:
            isRecord(rawInput) && rawInput.channel !== null && rawInput.channel !== undefined
              ? parseChannel(rawInput.channel)
              : null,
        }
        await handler(input)
        return { ok: true }
      }
      case 'events': {
        const list = isRecord(params) && Array.isArray(params.events) ? params.events : []
        const pending = []
        for (const item of list) {
          if (!isRecord(item) || typeof item.event !== 'string') continue
          const bucket = eventHandlers[item.event]
          if (!bucket) continue
          for (const handler of bucket) {
            pending.push(Promise.resolve(handler(item.payload)))
          }
        }
        await Promise.all(pending)
        return { ok: true }
      }
      case 'connect': {
        const connectionId = isRecord(params) ? params.connectionId : undefined
        const transportId = isRecord(params) ? params.transportId : undefined
        const channelId = isRecord(params) ? params.channelId : undefined
        if (
          typeof connectionId !== 'number' ||
          typeof transportId !== 'string' ||
          typeof channelId !== 'string'
        ) {
          throw new Error('Invalid connect params.')
        }
        const transport = transports.get(transportId)
        if (!transport || connections.has(connectionId) || connections.size >= MAX_CONNECTIONS) {
          throw new Error('Plugin transport is unavailable.')
        }
        const abort = new AbortController()
        let hasStatus = false
        const context = {
          signal: abort.signal,
          emitMessage(message) {
            if (abort.signal.aborted) return
            queueTransportUpdate({
              kind: 'message',
              connectionId,
              message: parseTransportMessage(message),
            })
          },
          setStatus(status) {
            if (abort.signal.aborted) return
            hasStatus = true
            queueTransportUpdate({
              kind: 'status',
              connectionId,
              status: parseTransportStatus(status),
            })
          },
        }
        const connection = { channelId, transport, context, abort, cleanup: undefined }
        connections.set(connectionId, connection)
        try {
          const cleanup = await transport.connect(channelId, context)
          if (typeof cleanup === 'function') {
            if (abort.signal.aborted) await cleanup()
            else connection.cleanup = cleanup
          }
          if (!hasStatus) context.setStatus({ status: 'connected' })
        } catch (error) {
          connections.delete(connectionId)
          abort.abort()
          throw error
        }
        return { ok: true }
      }
      case 'disconnect': {
        const connectionId = isRecord(params) ? params.connectionId : undefined
        if (typeof connectionId === 'number') await disconnect(connectionId)
        return { ok: true }
      }
      case 'send': {
        const connectionId = isRecord(params) ? params.connectionId : undefined
        const text = isRecord(params) ? params.text : undefined
        if (typeof connectionId !== 'number' || typeof text !== 'string') {
          throw new Error('Invalid send params.')
        }
        const conn = connections.get(connectionId)
        if (!conn || !conn.transport.sendMessage) {
          throw new Error('This plugin channel is read-only.')
        }
        await conn.transport.sendMessage(conn.channelId, text, conn.context)
        return { ok: true }
      }
      default:
        throw new Error(`Unknown method: ${method}`)
    }
  }

  g.__twirchat_receive = (line) => {
    if (failed || stopping) return
    const trimmed = String(line || '').trim()
    if (!trimmed) return
    let parsed
    try {
      parsed = JSON.parse(trimmed)
    } catch {
      return
    }
    if (!isRecord(parsed)) return

    const method = typeof parsed.method === 'string' ? parsed.method : undefined
    const id = typeof parsed.id === 'number' ? parsed.id : undefined

    if (id !== undefined && method === undefined) {
      const pending = pendingHostRequests.get(id)
      if (!pending) return
      pendingHostRequests.delete(id)
      if (isRecord(parsed.error)) {
        pending.reject(
          new Error(
            typeof parsed.error.message === 'string'
              ? parsed.error.message
              : 'Host request failed.',
          ),
        )
      } else {
        pending.resolve(parsed.result)
      }
      return
    }

    if (method === 'stop' || parsed.kind === 'stop') {
      shutdown().catch(() => g.__twirchat_exit(1))
      return
    }

    if (method !== undefined && id !== undefined) {
      dispatchRequest(method, parsed.params)
        .then((result) => {
          writeFrame({ jsonrpc: '2.0', id, result })
          return undefined
        })
        .catch((error) => {
          if (method === 'events') {
            failPlugin(error)
          } else {
            writeFrame({
              jsonrpc: '2.0',
              id,
              error: { code: -32000, message: pluginError(error) },
            })
          }
        })
    }
  }

  g.__twirchat_activate = async (mod, appVersion) => {
    try {
      const activate = mod && typeof mod === 'object' ? mod.default : undefined
      if (typeof activate !== 'function') {
        throw new Error('Plugin entry must default-export an activation function.')
      }
      const api = Object.freeze({
        version: PLUGIN_API_VERSION,
        appVersion: String(appVersion || '0.0.0'),
        registerCommand(name, handler) {
          ensureRegistering()
          const key = String(name).replace(/^\//u, '').toLowerCase()
          if (
            !COMMAND_NAME_RE.test(key) ||
            typeof handler !== 'function' ||
            commands.has(key) ||
            commands.size >= MAX_COMMANDS
          ) {
            throw new Error(`Could not register command /${key}.`)
          }
          commands.set(key, handler)
        },
        on(event, handler) {
          ensureRegistering()
          const bucket = eventHandlers[event]
          if (!bucket || typeof handler !== 'function' || bucket.size >= MAX_COMMANDS) {
            throw new Error(`Could not register a ${event} handler.`)
          }
          bucket.add(handler)
        },
        registerTransport(id, transport) {
          ensureRegistering()
          if (
            !TRANSPORT_ID_RE.test(id) ||
            !transport ||
            typeof transport.name !== 'string' ||
            !transport.name.trim() ||
            typeof transport.connect !== 'function' ||
            (transport.sendMessage !== undefined && typeof transport.sendMessage !== 'function') ||
            transports.has(id) ||
            transports.size >= MAX_TRANSPORTS
          ) {
            throw new Error(`Could not register transport ${id}.`)
          }
          transports.set(id, transport)
        },
        async getChannels() {
          const res = await sendHostRequest('getChannels', {})
          if (!Array.isArray(res)) return []
          const parsed = []
          for (const item of res) {
            try {
              parsed.push(parseChannel(item))
            } catch {
              // skip malformed entries
            }
          }
          return parsed
        },
        async sendMessage(channel, text) {
          const validated = parseChannel(channel)
          if (typeof text !== 'string' || !text) throw new Error('Message text cannot be empty.')
          await sendHostRequest('sendMessage', { channel: validated, text })
        },
        async addSystemMessage(channel, text) {
          const validated = parseChannel(channel)
          if (typeof text !== 'string' || !text) {
            throw new Error('System message text cannot be empty.')
          }
          await sendHostRequest('addSystemMessage', { channel: validated, text })
        },
      })

      const cleanupResult = await Promise.resolve(activate(api))
      if (typeof cleanupResult === 'function') {
        cleanupPlugin = async () => {
          await Promise.resolve(cleanupResult())
        }
      }
      active = true

      writeFrame({
        jsonrpc: '2.0',
        method: 'ready',
        params: {
          commands: [...commands.keys()],
          events: EVENT_NAMES.filter((ev) => eventHandlers[ev].size > 0),
          transports: Array.from(transports, ([id, transport]) => ({
            id,
            name: transport.name,
            canSend: typeof transport.sendMessage === 'function',
          })),
        },
      })
    } catch (error) {
      failPlugin(error)
    }
  }
})()

import { deleteOldestEntry } from './bounded-cache'
import { fetchChatImage, type ChatImageFetchResult } from './chat-image-preview'
import {
  chatImagePreviewSchema,
  prepareChatImage,
  type ChatImagePreview,
} from './chat-image-preview-renderer'
import { paintWorker } from './paint-worker-client'

export type { ChatImagePreview } from './chat-image-preview-renderer'

interface PreviewJob {
  users: number
  controller: AbortController
  run(): void
  cancel(): void
  result: Promise<ChatImagePreview | undefined>
}

const MAX_ACTIVE = 2
const MAX_QUEUED = 24
const CACHE_TTL = 5 * 60_000
const MAX_CACHED = 48

interface CacheOptions {
  load?: (url: string, signal: AbortSignal) => Promise<ChatImageFetchResult | undefined>
  now?: () => number
}

const CACHE_VERSION = 'v4'

export function createChatImagePreviewCache({
  load = fetchChatImage,
  now = Date.now,
}: CacheOptions = {}) {
  const cache = new Map<string, { image: ChatImagePreview | undefined; expires: number }>()
  const jobs = new Map<string, PreviewJob>()
  const queued = new Map<string, PreviewJob>()
  let active = 0

  function drain() {
    while (active < MAX_ACTIVE) {
      const next = queued.entries().next()
      if (next.done) return
      const [url, job] = next.value
      queued.delete(url)
      active++
      job.run()
    }
  }

  function release(url: string, job: PreviewJob) {
    if (--job.users !== 0 || jobs.get(url) !== job) return
    jobs.delete(url)
    job.controller.abort()
    // A queued job hasn't started but must still settle for its subscribers.
    if (queued.delete(url)) job.cancel()
  }

  return (url: string, signal: AbortSignal): Promise<ChatImagePreview | undefined> => {
    if (signal.aborted) return Promise.resolve(undefined)
    const key = `${CACHE_VERSION}:${url}`
    const cached = cache.get(key)
    if (cached && now() < cached.expires) return Promise.resolve(cached.image)
    let job = jobs.get(key)
    if (!job) {
      if (queued.size >= MAX_QUEUED) return Promise.resolve(undefined)
      const controller = new AbortController()
      const { promise: result, resolve } = Promise.withResolvers<ChatImagePreview | undefined>()
      job = {
        users: 0,
        controller,
        result,
        cancel: () => resolve(undefined),
        run: () => {
          const current = job
          const request = async () => {
            let image: ChatImagePreview | undefined
            try {
              if (!controller.signal.aborted) {
                const loaded = await load(url, controller.signal)
                if (loaded && !controller.signal.aborted) {
                  const prepared =
                    import.meta.dir.includes('$bunfs') || import.meta.dir.includes('~BUN')
                      ? chatImagePreviewSchema.parse(
                          await paintWorker.run({
                            kind: 'chat-preview',
                            bytes: Buffer.from(loaded.bytes).toString('base64'),
                          }),
                        )
                      : await prepareChatImage(loaded.bytes)
                  if (prepared) {
                    image = {
                      ...prepared,
                      ...(loaded.title ? { title: loaded.title } : {}),
                      ...(loaded.description ? { description: loaded.description } : {}),
                      ...(loaded.caption ? { caption: loaded.caption } : {}),
                      ...(loaded.avatar ? { avatar: true } : {}),
                    }
                  }
                }
              }
            } catch {
              // Untrusted or undecodable images leave the original link alone.
            }
            if (jobs.get(key) === current) jobs.delete(key)
            if (!controller.signal.aborted) {
              cache.delete(key)
              cache.set(key, { image, expires: now() + CACHE_TTL })
              if (cache.size > MAX_CACHED) deleteOldestEntry(cache)
            }
            resolve(image)
            active--
            drain()
          }
          request().catch(console.error)
        },
      }
      jobs.set(key, job)
      queued.set(key, job)
    }
    const current = job
    current.users++
    const cancel = () => release(key, current)
    signal.addEventListener('abort', cancel, { once: true })
    drain()
    return current.result.then((image) => {
      signal.removeEventListener('abort', cancel)
      return signal.aborted ? undefined : image
    })
  }
}

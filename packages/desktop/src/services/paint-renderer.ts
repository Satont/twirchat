import { createHash } from 'node:crypto'
import { mkdir, rename } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'

import { z } from 'zod'

import { resolveOverlayRuntimePaths } from '../overlay-server'
import { getBackendUrl, getDbPath } from '../runtime-config'
import { sanitizeDisplayText, truncateGraphemes } from '../views/shared/utils/display-text'
import { timelineValue } from './animation-timeline'
import { deleteOldestEntry } from './bounded-cache'
import type { CosmeticPaint } from './cosmetic-paint'
import type { ProviderFetch } from './emote-providers'
import { type ImageSweepLimits, sweepImageDirectoryOnce } from './image-cache-sweep'
import { PACKAGED_PAINT_WORKER, paintWorker } from './paint-worker-client'
import { fetchProviderImage } from './provider-relay'

interface PaintBounds {
  x: number
  y: number
  width: number
  height: number
}
interface Mask {
  imageUrl: string
  width: number
  height: number
  bounds?: PaintBounds
}
interface AlphaSpan {
  minY: number
  maxY: number
}
type SvgRenderer = (
  name: string,
  paint: CosmeticPaint,
  fontSize: number,
  fontFamily: string,
  mask: Mask,
) => { svg: string; width: number; height: number }
interface RenderedPaint {
  path: string
  width: number
  height: number
}
interface ImageData {
  bytes: Buffer
  pages: number
  delay: number[]
  duration: number
  loop: number
}
const escapeMarkup = (text: string): string =>
  text.replace(
    /[&<>"']/g,
    (character) =>
      ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&apos;' })[character] ??
      character,
  )

let sharpFactory: typeof import('sharp').default | null = null
export const PAINT_GLYPH_HORIZONTAL_PADDING = 8
export const PAINT_GLYPH_VERTICAL_PADDING = 4
export const PAINT_LINE_HEIGHT_RATIO = 1.45

function scanAlphaYRange(
  data: Buffer,
  width: number,
  height: number,
  xStart: number,
  xEnd: number,
): AlphaSpan | null {
  let minY = height
  let maxY = -1
  const clampedStart = Math.max(0, xStart)
  const clampedEnd = Math.min(width, xEnd)
  for (let y = 0; y < height; y++) {
    const rowOffset = y * width
    for (let x = clampedStart; x < clampedEnd; x++) {
      if ((data[(rowOffset + x) * 4 + 3] ?? 0) > 0) {
        if (y < minY) minY = y
        if (y > maxY) maxY = y
      }
    }
  }
  return maxY >= minY ? { minY, maxY } : null
}
const DISK_LIMITS: ImageSweepLimits = {
  pattern: /^[a-f0-9]{32}\.webp$/,
  maxFiles: 512,
  keepFiles: 450,
}
const MAX_PAINT_IMAGE_CACHE_ENTRIES = 12
const MAX_PAINT_IMAGE_CACHE_BYTES = 8 * 1024 * 1024

/** Read canvas dimensions from a WebP header without loading sharp/libvips on cache hits. */
export function readWebpDimensions(bytes: Uint8Array): { width: number; height: number } | null {
  if (bytes.byteLength < 30) return null
  if (
    bytes[0] !== 0x52 ||
    bytes[1] !== 0x49 ||
    bytes[2] !== 0x46 ||
    bytes[3] !== 0x46 ||
    bytes[8] !== 0x57 ||
    bytes[9] !== 0x45 ||
    bytes[10] !== 0x42 ||
    bytes[11] !== 0x50
  )
    return null
  const c0 = bytes[12]
  const c1 = bytes[13]
  const c2 = bytes[14]
  const c3 = bytes[15]
  // VP8X (extended / animated WebP)
  if (c0 === 0x56 && c1 === 0x50 && c2 === 0x38 && c3 === 0x58) {
    const width = 1 + ((bytes[24] ?? 0) | ((bytes[25] ?? 0) << 8) | ((bytes[26] ?? 0) << 16))
    const height = 1 + ((bytes[27] ?? 0) | ((bytes[28] ?? 0) << 8) | ((bytes[29] ?? 0) << 16))
    return width > 0 && height > 0 ? { width, height } : null
  }
  // VP8L (lossless WebP)
  if (c0 === 0x56 && c1 === 0x50 && c2 === 0x38 && c3 === 0x4c && bytes[20] === 0x2f) {
    const bits =
      ((bytes[21] ?? 0) |
        ((bytes[22] ?? 0) << 8) |
        ((bytes[23] ?? 0) << 16) |
        ((bytes[24] ?? 0) << 24)) >>>
      0
    const width = (bits & 0x3fff) + 1
    const height = ((bits >> 14) & 0x3fff) + 1
    return width > 0 && height > 0 ? { width, height } : null
  }
  // VP8  (lossy WebP)
  if (
    c0 === 0x56 &&
    c1 === 0x50 &&
    c2 === 0x38 &&
    c3 === 0x20 &&
    bytes[23] === 0x9d &&
    bytes[24] === 0x01 &&
    bytes[25] === 0x2a
  ) {
    const width = ((bytes[26] ?? 0) | ((bytes[27] ?? 0) << 8)) & 0x3fff
    const height = ((bytes[28] ?? 0) | ((bytes[29] ?? 0) << 8)) & 0x3fff
    return width > 0 && height > 0 ? { width, height } : null
  }
  return null
}

const isStandalone = (): boolean =>
  import.meta.dir.includes('$bunfs') || import.meta.dir.includes('~BUN')
export function loadSharp(): typeof import('sharp').default {
  if (sharpFactory) return sharpFactory
  // Standalone Bun executables resolve external native dependencies beside the exe.
  const standalone = isStandalone()
  const require: (specifier: string) => typeof import('sharp').default = createRequire(
    standalone ? join(dirname(process.execPath), 'package.json') : import.meta.url,
  )
  const sharp = require(
    standalone ? join(dirname(process.execPath), 'node_modules/sharp/dist/index.cjs') : 'sharp',
  )
  sharp.cache(false)
  // Keep libvips to one worker thread so it does not spin up per-core glibc arenas.
  sharp.concurrency(1)
  sharpFactory = sharp
  return sharpFactory
}

export function createPaintRenderer(
  options: { fetch?: ProviderFetch; directory?: () => string } = {},
) {
  const fetcher = options.fetch ?? fetchProviderImage
  const images = new Map<string, Promise<ImageData>>()
  const imageBytes = new Map<string, number>()
  let cachedImageBytes = 0
  const renders = new Map<string, Promise<RenderedPaint>>()
  const capWidths = new Map<string, number>()
  const waiting: Array<() => void> = []
  let active = 0

  const evictImages = (protectedUrl?: string) => {
    for (const key of images.keys()) {
      if (
        images.size <= MAX_PAINT_IMAGE_CACHE_ENTRIES &&
        cachedImageBytes <= MAX_PAINT_IMAGE_CACHE_BYTES
      )
        break
      if (key === protectedUrl) continue
      images.delete(key)
      cachedImageBytes -= imageBytes.get(key) ?? 0
      imageBytes.delete(key)
    }
  }

  const loadImage = (url: string): Promise<ImageData> => {
    const pending = images.get(url)
    if (pending) {
      images.delete(url)
      images.set(url, pending)
      return pending
    }
    let promise: Promise<ImageData> | undefined
    promise = (async () => {
      if (!/^https:\/\/cdn\.7tv\.(?:app|io)\//i.test(url))
        throw new Error('Untrusted paint image host.')
      const response = await fetcher(url, { signal: AbortSignal.timeout(10_000) })
      if (!response.ok) throw new Error(`Paint image HTTP ${response.status}`)
      if (Number(response.headers.get('content-length')) > 4_000_000)
        throw new Error('Paint image is too large.')
      const bytes = Buffer.from(await response.arrayBuffer())
      if (bytes.byteLength > 4_000_000) throw new Error('Paint image is too large.')
      const sharp = loadSharp()
      const metadata = await sharp(bytes, { limitInputPixels: 4_000_000 }).metadata()
      const pages = metadata.pages ?? 1
      if (pages > 1000) throw new Error('Paint image has too many animation frames.')
      if (
        (metadata.width ?? 0) * (metadata.pageHeight ?? metadata.height ?? 0) * pages >
        16_000_000
      )
        throw new Error('Paint animation exceeds the decoded pixel budget.')
      const delay = Array.from({ length: pages }, (_, index) =>
        Math.max(20, Math.min(10_000, metadata.delay?.[index] ?? 100)),
      )
      if (images.get(url) === promise) {
        imageBytes.set(url, bytes.byteLength)
        cachedImageBytes += bytes.byteLength
        evictImages(url)
      }
      return {
        bytes,
        pages,
        delay,
        duration: delay.reduce((sum, duration) => sum + duration, 0),
        loop: metadata.loop ?? 0,
      }
    })().catch((error: unknown) => {
      if (images.get(url) === promise) {
        images.delete(url)
        cachedImageBytes -= imageBytes.get(url) ?? 0
        imageBytes.delete(url)
      }
      throw error
    })
    images.set(url, promise)
    evictImages(url)
    return promise
  }

  const render = (
    name: string,
    paint: CosmeticPaint,
    fontSize: number,
    fontFamily: string,
    svgRenderer: SvgRenderer,
  ): Promise<RenderedPaint> => {
    const size = Math.max(8, Math.min(48, Number.isFinite(fontSize) ? fontSize : 14))
    const text = truncateGraphemes(sanitizeDisplayText(name).trim(), 120)
    if (!text.trim() || paint.layers.length > 16)
      return Promise.reject(new Error('Invalid paint name or layers.'))
    const requestedFamily = fontFamily.trim()
    const bundledFamily = /^manrope$/i.test(requestedFamily)
      ? 'Manrope'
      : /^inter$/i.test(requestedFamily)
        ? 'Inter'
        : null
    const family = bundledFamily ?? (requestedFamily || 'Inter')
    const key = createHash('sha256')
      .update(JSON.stringify({ version: 5, text, paint, size, family }))
      .digest('hex')
      .slice(0, 32)
    const pending = renders.get(key)
    if (pending) return pending
    if (waiting.length >= 100) return Promise.reject(new Error('Paint rendering queue is full.'))
    const task = (async () => {
      if (active >= 2) await new Promise<void>((resolve) => waiting.push(resolve))
      else active++
      try {
        const directory =
          options.directory?.() ?? join(dirname(getDbPath()), 'image-cache', 'paints')
        await sweepImageDirectoryOnce(directory, DISK_LIMITS)
        const path = join(directory, `${key}.webp`)
        const cachedFile = Bun.file(path)
        if (await cachedFile.exists()) {
          const header = new Uint8Array(await cachedFile.slice(0, 32).arrayBuffer())
          const dimensions = readWebpDimensions(header)
          if (dimensions) return { path, ...dimensions }
        }
        if (isStandalone()) {
          const workerPath = join(dirname(process.execPath), PACKAGED_PAINT_WORKER)
          if (!(await Bun.file(workerPath).exists()))
            throw new Error('The paint renderer asset is missing.')
          const result = z
            .object({ path: z.string(), width: z.number(), height: z.number() })
            .parse(
              await paintWorker.run({
                kind: 'paint',
                name,
                paint,
                fontSize,
                fontFamily,
                dbPath: getDbPath(),
                backendUrl: getBackendUrl(),
              }),
            )
          if (
            typeof result.path !== 'string' ||
            !Number.isFinite(result.width) ||
            !Number.isFinite(result.height)
          )
            throw new Error('Invalid paint renderer result.')
          return result
        }
        const sharp = loadSharp()
        if (await cachedFile.exists()) {
          const metadata = await sharp(path).metadata()
          return { path, width: metadata.width, height: metadata.pageHeight ?? metadata.height }
        }
        const { fontsDir } = resolveOverlayRuntimePaths(join(import.meta.dir, '..'))
        const bundledFontFile = (name: 'Inter' | 'Manrope') =>
          fontsDir
            ? join(
                fontsDir,
                name === 'Manrope' ? 'manrope/Manrope-VariableFont_wght.ttf' : 'InterVariable.ttf',
              )
            : undefined
        const escapedText = escapeMarkup(text)
        const renderTextRaw = async (markup: string, targetFamily: string, fontfile?: string) =>
          sharp({
            text: {
              text: markup,
              font: `${targetFamily} ${size}`,
              ...(fontfile ? { fontfile } : {}),
              rgba: true,
            },
            limitInputPixels: 2_000_000,
          })
            .ensureAlpha()
            .raw()
            .toBuffer({ resolveWithObject: true })

        let resolvedFamily = family
        let resolvedFontFile: string | undefined
        let glyph: Awaited<ReturnType<typeof renderTextRaw>>
        const glyphMarkup = `<span foreground="white" weight="bold">${escapedText}</span>`
        if (bundledFamily) {
          const fontFile = bundledFontFile(bundledFamily)
          if (!fontFile || !(await Bun.file(fontFile).exists()))
            throw new Error('Bundled font is missing for paint rendering.')
          resolvedFamily = bundledFamily
          resolvedFontFile = fontFile
          glyph = await renderTextRaw(glyphMarkup, resolvedFamily, resolvedFontFile)
        } else {
          try {
            glyph = await renderTextRaw(glyphMarkup, family)
          } catch {
            const fallbackFile = bundledFontFile('Inter')
            if (!fallbackFile || !(await Bun.file(fallbackFile).exists()))
              throw new Error('Bundled font is missing for paint rendering.')
            resolvedFamily = 'Inter'
            resolvedFontFile = fallbackFile
            glyph = await renderTextRaw(glyphMarkup, resolvedFamily, resolvedFontFile)
          }
        }
        const lineHeight = Math.round(size * PAINT_LINE_HEIGHT_RATIO)
        const capCacheKey = `${resolvedFamily}\0${resolvedFontFile ?? ''}\0${size}`
        let capWidth = capWidths.get(capCacheKey)
        if (capWidth === undefined) {
          const cap = await renderTextRaw(
            '<span foreground="white" weight="bold">H</span>',
            resolvedFamily,
            resolvedFontFile,
          )
          capWidth = cap.info.width
          capWidths.set(capCacheKey, capWidth)
          while (capWidths.size > 32) deleteOldestEntry(capWidths)
        }
        const probe = await renderTextRaw(
          `<span foreground="white" weight="bold">\u2066H  \u2069\u2068${escapedText}\u2069</span>`,
          resolvedFamily,
          resolvedFontFile,
        )
        const splitX = Math.min(capWidth + 1, probe.info.width)
        const capSpan = scanAlphaYRange(probe.data, probe.info.width, probe.info.height, 0, splitX)
        const probeTextSpan = scanAlphaYRange(
          probe.data,
          probe.info.width,
          probe.info.height,
          splitX,
          probe.info.width,
        )
        const glyphSpan = scanAlphaYRange(
          glyph.data,
          glyph.info.width,
          glyph.info.height,
          0,
          glyph.info.width,
        )
        // Align the painted glyphs onto the same cap-centered line box GPUI uses for
        // regular chat text, instead of centering Pango's tight ink bounding box.
        const pasteTop =
          capSpan && probeTextSpan
            ? Math.round(
                lineHeight / 2 +
                  (probeTextSpan.minY - (capSpan.minY + capSpan.maxY + 1) / 2) -
                  (glyphSpan?.minY ?? 0),
              )
            : Math.round((lineHeight - glyph.info.height) / 2)
        const extraVertical = Math.max(0, -pasteTop, pasteTop + glyph.info.height - lineHeight)
        const contentHeight = lineHeight + 2 * extraVertical
        const glyphTop = PAINT_GLYPH_VERTICAL_PADDING + pasteTop + extraVertical
        const width = glyph.info.width + 2 * PAINT_GLYPH_HORIZONTAL_PADDING
        const height = contentHeight + 2 * PAINT_GLYPH_VERTICAL_PADDING
        if (width > 2048 || height > 128) throw new Error('Paint name dimensions are too large.')
        const mask = await sharp({
          create: { width, height, channels: 4, background: '#00000000' },
        })
          .composite([
            {
              input: glyph.data,
              raw: { width: glyph.info.width, height: glyph.info.height, channels: 4 },
              left: PAINT_GLYPH_HORIZONTAL_PADDING,
              top: glyphTop,
            },
          ])
          .png()
          .toBuffer()
        const glyphMask: Mask = {
          width,
          height,
          bounds: {
            x: PAINT_GLYPH_HORIZONTAL_PADDING,
            y: glyphTop,
            width: glyph.info.width,
            height: glyph.info.height,
          },
          imageUrl: `data:image/png;base64,${mask.toString('base64')}`,
        }
        const layerImages = await Promise.all(
          paint.layers.map((layer) =>
            layer.type === 'image' ? loadImage(layer.imageUrl) : Promise.resolve(null),
          ),
        )
        const animated = layerImages.filter(
          (image): image is ImageData => image !== null && image.pages > 1,
        )
        const master = [...animated].sort((a, b) => b.duration - a.duration || b.pages - a.pages)[0]
        const frameCount = master
          ? Math.max(1, Math.min(64, master.pages, Math.floor(8_000_000 / (width * height))))
          : 1
        const boundaries = [0]
        for (const delay of master?.delay ?? [100])
          boundaries.push(timelineValue(boundaries, boundaries.length - 1) + delay)
        const indices = Array.from({ length: frameCount + 1 }, (_, index) =>
          Math.floor((index * (master?.pages ?? 1)) / frameCount),
        )
        const timestamps = indices.slice(0, -1).map((index) => timelineValue(boundaries, index))
        const frameDelays = indices
          .slice(0, -1)
          .map((index, position) =>
            Math.min(
              65535,
              Math.max(
                20,
                timelineValue(boundaries, timelineValue(indices, position + 1)) -
                  timelineValue(boundaries, index),
              ),
            ),
          )
        const frames: Buffer[] = []
        const decoded = new Map<string, string>()
        for (let frame = 0; frame < frameCount; frame++) {
          const timestamp = timelineValue(timestamps, frame)
          // Decode at most 64 bounded output frames, preserving the animation duration.
          // eslint-disable-next-line no-await-in-loop
          const layers = await Promise.all(
            paint.layers.map(async (layer, index) => {
              const image = layerImages[index]
              if (layer.type !== 'image' || !image) return layer
              let page = 0,
                elapsed = 0
              const time = timestamp % image.duration
              while (page < image.pages - 1 && elapsed + timelineValue(image.delay, page) <= time) {
                elapsed += timelineValue(image.delay, page)
                page++
              }
              const frameKey = `${index}:${page}`
              let imageUrl = decoded.get(frameKey)
              if (!imageUrl) {
                const pixels = await sharp(image.bytes, {
                  page,
                  pages: 1,
                  limitInputPixels: 4_000_000,
                })
                  .resize(glyph.info.width, glyph.info.height, {
                    fit: 'cover',
                    position: 'left top',
                  })
                  .png()
                  .toBuffer()
                imageUrl = `data:image/png;base64,${pixels.toString('base64')}`
                decoded.set(frameKey, imageUrl)
              }
              return { ...layer, imageUrl }
            }),
          )
          const output = svgRenderer(text, { ...paint, layers }, size, family, glyphMask)
          frames.push(
            await sharp(Buffer.from(output.svg), { limitInputPixels: 2_000_000 })
              .ensureAlpha()
              .raw()
              .toBuffer(),
          )
        }
        const output = await sharp(Buffer.concat(frames), {
          raw: { width, height: height * frameCount, channels: 4, pageHeight: height },
          limitInputPixels: 8_000_000,
        })
          .webp({
            quality: 90,
            alphaQuality: 100,
            effort: 2,
            loop: master?.loop ?? 0,
            delay: frameDelays,
          })
          .toBuffer()
        await mkdir(directory, { recursive: true })
        const temporary = `${path}.${crypto.randomUUID()}.tmp`
        await Bun.write(temporary, output)
        await rename(temporary, path)
        return { path, width, height }
      } finally {
        const next = waiting.shift()
        if (next) next()
        else active--
      }
    })().catch((error: unknown) => {
      renders.delete(key)
      throw error
    })
    renders.set(key, task)
    while (renders.size > 128) deleteOldestEntry(renders)
    return task
  }
  return { render }
}

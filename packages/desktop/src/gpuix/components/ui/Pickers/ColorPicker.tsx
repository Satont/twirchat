/**
 * ColorPicker — GPUIX has no native color input. The pointer fields use cached
 * painted bounds and coalesced motion, so a drag never waits on fresh layout.
 */

import { useGpuixRequired, type EventPayload, type PublicInstance } from '@gpuix/react'
import { useId, useRef, useState } from 'react'

import { useDragCancellation, useDragMotion, type DragPoint } from '../../../hooks/use-drag-motion'
import { nativeWindow, type NativePaintedElementBounds } from '../../../native-window'
import { useTextInputFocusTracking } from '../../../state/focus'
import { useTheme } from '../../../theme-context'

const SV_HEIGHT = 110
const SLIDER_HEIGHT = 12
const HUE_SEGMENTS = 12

export type ColorFormat = 'hex6' | 'hex8' | 'rgb' | 'rgba' | 'transparent'

export interface Hsva {
  h: number
  s: number
  v: number
  a: number
}

export interface ParsedColor {
  hsva: Hsva
  format: ColorFormat
}

type DragKind = 'sv' | 'hue' | 'alpha'

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))

export function hsvToRgb({ h, s, v }: Hsva): [number, number, number] {
  const hue = ((h % 360) + 360) % 360
  const c = v * s
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1))
  const m = v - c
  const sector = Math.floor(hue / 60)
  let r = 0
  let g = 0
  let b = 0
  if (sector === 0) {
    r = c
    g = x
  } else if (sector === 1) {
    r = x
    g = c
  } else if (sector === 2) {
    g = c
    b = x
  } else if (sector === 3) {
    g = x
    b = c
  } else if (sector === 4) {
    r = x
    b = c
  } else {
    r = c
    b = x
  }
  return [Math.round((r + m) * 255), Math.round((g + m) * 255), Math.round((b + m) * 255)]
}

function hueCss(hue: number): string {
  const [r, g, b] = hsvToRgb({ h: hue, s: 1, v: 1, a: 1 })
  return `rgb(${r}, ${g}, ${b})`
}

function rgbToHsv(r: number, g: number, b: number): Hsva {
  const rn = r / 255
  const gn = g / 255
  const bn = b / 255
  const max = Math.max(rn, gn, bn)
  const min = Math.min(rn, gn, bn)
  const delta = max - min
  let h = 0
  if (delta !== 0) {
    if (max === rn) h = ((gn - bn) / delta) % 6
    else if (max === gn) h = (bn - rn) / delta + 2
    else h = (rn - gn) / delta + 4
    h *= 60
    if (h < 0) h += 360
  }
  return { h, s: max === 0 ? 0 : delta / max, v: max, a: 1 }
}

/** Parses every format the desktop settings already store. */
export function parseColor(input: string): ParsedColor | null {
  const text = input.trim().toLowerCase()
  if (text === 'transparent') {
    return { hsva: { h: 0, s: 0, v: 0, a: 0 }, format: 'transparent' }
  }
  const hex = /^#?([\da-f]{3}|[\da-f]{6}|[\da-f]{8})$/iu.exec(text)
  const digits = hex?.[1]
  if (digits !== undefined) {
    const expanded =
      digits.length === 3
        ? digits
            .split('')
            .map((digit) => digit + digit)
            .join('')
        : digits
    const r = parseInt(expanded.slice(0, 2), 16)
    const g = parseInt(expanded.slice(2, 4), 16)
    const b = parseInt(expanded.slice(4, 6), 16)
    const a = expanded.length === 8 ? parseInt(expanded.slice(6, 8), 16) / 255 : 1
    return {
      hsva: { ...rgbToHsv(r, g, b), a },
      format: expanded.length === 8 ? 'hex8' : 'hex6',
    }
  }
  const body = /^rgba?\(([^)]*)\)$/iu.exec(text)?.[1]
  if (body !== undefined) {
    const parts = body.split(',').map((part) => part.trim())
    if (parts.length !== 3 && parts.length !== 4) return null
    const channels = parts.slice(0, 3).map(Number)
    const alpha = parts[3] === undefined ? 1 : Number(parts[3])
    if (channels.some((channel) => !Number.isInteger(channel) || channel < 0 || channel > 255))
      return null
    if (!Number.isFinite(alpha) || alpha < 0 || alpha > 1) return null
    const channel = channels[0] ?? 0
    return {
      hsva: {
        ...rgbToHsv(channel, channels[1] ?? 0, channels[2] ?? 0),
        a: alpha,
      },
      format: parts.length === 4 ? 'rgba' : 'rgb',
    }
  }
  return null
}

/** Keeps the stored format so replacing a field does not rewrite user settings. */
export function serializeColor(hsva: Hsva, format: ColorFormat): string {
  const [r, g, b] = hsvToRgb(hsva)
  const hex = (value: number) =>
    Math.round(clamp(value, 0, 255))
      .toString(16)
      .padStart(2, '0')
  const alpha = Number(clamp(hsva.a, 0, 1).toFixed(3))
  switch (format) {
    case 'hex6':
      return `#${hex(r)}${hex(g)}${hex(b)}`
    case 'hex8':
      return `#${hex(r)}${hex(g)}${hex(b)}${hex(Math.round(alpha * 255))}`
    case 'rgb':
      return `rgb(${r}, ${g}, ${b})`
    case 'rgba':
      return `rgba(${r}, ${g}, ${b}, ${alpha})`
    case 'transparent':
      return alpha <= 0 ? 'transparent' : `rgba(${r}, ${g}, ${b}, ${alpha})`
    default: {
      const exhaustive: never = format
      return exhaustive
    }
  }
}

export function nextColor(current: ParsedColor, patch: Partial<Hsva>): string {
  const hsva = { ...current.hsva, ...patch }
  if (current.format === 'transparent' && hsva.a > 0) {
    return serializeColor(hsva, hsva.a >= 1 ? 'hex6' : 'rgba')
  }
  const needsAlpha = hsva.a < 1
  const format =
    needsAlpha && current.format === 'hex6'
      ? 'hex8'
      : needsAlpha && current.format === 'rgb'
        ? 'rgba'
        : current.format
  return serializeColor(hsva, format)
}

export function ColorPicker({
  value,
  onChange,
  width = 220,
  placeholder = '#a78bfa',
  testId,
}: {
  value: string
  onChange: (value: string) => void
  width?: number
  placeholder?: string
  testId?: string
}) {
  const theme = useTheme()
  const renderer = useGpuixRequired()
  const native = nativeWindow(renderer)
  const id = useId()
  const elements = useRef<Record<DragKind, PublicInstance | null>>({
    sv: null,
    hue: null,
    alpha: null,
  })
  const drag = useRef<{ kind: DragKind; bounds: NativePaintedElementBounds } | null>(null)
  const [dragging, setDragging] = useState(false)
  const [focused, setFocused] = useState(false)
  const [draft, setDraft] = useState<string | null>(null)
  const focus = useTextInputFocusTracking(setFocused)

  const parsed = parseColor(value)
  const [picker, setPicker] = useState(() => ({
    value,
    hsva: parsed?.hsva ?? { h: 0, s: 0, v: 1, a: 1 },
  }))
  const lastValue = useRef(value)

  if (value !== picker.value) {
    const nextParsed = parseColor(value)
    setPicker((prev) => ({
      value,
      hsva: nextParsed
        ? {
            h: nextParsed.hsva.s === 0 || nextParsed.hsva.v === 0 ? prev.hsva.h : nextParsed.hsva.h,
            s: nextParsed.hsva.v === 0 ? prev.hsva.s : nextParsed.hsva.s,
            v: nextParsed.hsva.v,
            a: nextParsed.hsva.a,
          }
        : prev.hsva,
    }))
  }

  const hsva = picker.hsva
  const [r, g, b] = hsvToRgb(hsva)
  const opaque = `rgb(${r}, ${g}, ${b})`

  const commit = (patch: Partial<Hsva>) => {
    const fallbackFormat: ColorFormat = 'hex6'
    const base = parsed ?? { hsva: picker.hsva, format: fallbackFormat }
    const nextHsva = { ...picker.hsva, ...patch }
    const serialized = nextColor({ ...base, hsva: picker.hsva }, patch)
    lastValue.current = serialized
    setPicker({ value: serialized, hsva: nextHsva })
    onChange(serialized)
  }
  const motion = useDragMotion(({ x, y }: DragPoint) => {
    const current = drag.current
    if (!current) return
    const rx = clamp((x - current.bounds.x) / current.bounds.width, 0, 1)
    const ry = clamp((y - current.bounds.y) / current.bounds.height, 0, 1)
    if (current.kind === 'sv') commit({ s: rx, v: 1 - ry })
    else if (current.kind === 'hue') commit({ h: rx * 360 })
    else commit({ a: rx })
  })
  const cancel = () => {
    motion.cancel()
    drag.current = null
    setDragging(false)
  }
  useDragCancellation(dragging, `color-picker:${id}`, cancel)

  const begin = (kind: DragKind, event: EventPayload) => {
    if (event.button !== 0) return
    const instance = elements.current[kind]
    const bounds = instance ? native.getPaintedElementBounds(instance.id) : null
    if (!bounds || bounds.width <= 0 || bounds.height <= 0) return
    drag.current = { kind, bounds }
    setDragging(true)
    motion.schedule({ x: event.x ?? bounds.x, y: event.y ?? bounds.y })
    motion.flush()
  }
  const move = (event: EventPayload) => {
    if (!drag.current) return
    if (event.pressedButton !== 0) {
      cancel()
      return
    }
    motion.schedule({ x: event.x ?? 0, y: event.y ?? 0 })
  }
  const end = (event: EventPayload) => {
    if (!drag.current || event.button !== 0) return
    motion.schedule({ x: event.x ?? 0, y: event.y ?? 0 })
    motion.flush()
    cancel()
  }
  const fieldHandlers = (kind: DragKind) => ({
    onMouseDown: (event: EventPayload) => begin(kind, event),
    onMouseMove: move,
    onMouseUp: end,
  })

  return (
    <div testId={testId} style={{ display: 'flex', flexDirection: 'column', gap: 8, width }}>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}>
        <input
          testId={testId ? `${testId}-input` : undefined}
          value={draft ?? value}
          placeholder={placeholder}
          {...focus}
          onBlur={() => {
            focus.onBlur()
            setDraft(null)
          }}
          onChange={(event) => {
            const next = event.value ?? ''
            setDraft(next)
            const nextParsed = parseColor(next)
            if (nextParsed) onChange(serializeColor(nextParsed.hsva, nextParsed.format))
          }}
          theme={{ caret: theme.accent.primary }}
          style={{
            flexGrow: 1,
            minWidth: 0,
            fontSize: 12,
            color: theme.text,
            backgroundColor: theme.surface2,
            borderWidth: 1,
            borderColor: focused ? theme.accent.primary : theme.border,
            borderRadius: 5,
            padding: 7,
          }}
        />
        <div
          testId={testId ? `${testId}-preview` : undefined}
          style={{
            width: 34,
            height: 34,
            borderRadius: 6,
            backgroundColor: value,
            borderWidth: 1,
            borderColor: theme.border,
            flexShrink: 0,
          }}
        />
      </div>
      <div
        ref={(element) => {
          elements.current.sv = element
        }}
        testId={testId ? `${testId}-sv` : undefined}
        {...fieldHandlers('sv')}
        style={{
          position: 'relative',
          width: '100%',
          height: SV_HEIGHT,
          borderRadius: 6,
          overflowX: 'hidden',
          overflowY: 'hidden',
          borderWidth: 1,
          borderColor: theme.border,
          cursor: 'pointer',
          userSelect: 'none',
        }}
      >
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: '100%',
            height: '100%',
            backgroundColor: hueCss(hsva.h),
            pointerEvents: 'none',
          }}
        />
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: '100%',
            height: '100%',
            background: {
              type: 'linear-gradient',
              angle: 90,
              stops: [
                { color: '#ffffff', position: 0 },
                { color: 'rgba(255, 255, 255, 0)', position: 1 },
              ],
            },
            pointerEvents: 'none',
          }}
        />
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: '100%',
            height: '100%',
            background: {
              type: 'linear-gradient',
              angle: 180,
              stops: [
                { color: 'rgba(0, 0, 0, 0)', position: 0 },
                { color: '#000000', position: 1 },
              ],
            },
            pointerEvents: 'none',
          }}
        />
        <div
          style={{
            position: 'absolute',
            left: clamp(hsva.s, 0, 1) * (width - 12),
            top: (1 - clamp(hsva.v, 0, 1)) * (SV_HEIGHT - 12),
            width: 12,
            height: 12,
            borderRadius: 6,
            borderWidth: 2,
            borderColor: theme.text,
            backgroundColor: value,
            pointerEvents: 'none',
          }}
        />
      </div>
      <div
        ref={(element) => {
          elements.current.hue = element
        }}
        testId={testId ? `${testId}-hue` : undefined}
        {...fieldHandlers('hue')}
        style={{
          position: 'relative',
          width: '100%',
          height: SLIDER_HEIGHT,
          borderRadius: 6,
          overflowX: 'hidden',
          overflowY: 'hidden',
          cursor: 'pointer',
          userSelect: 'none',
        }}
      >
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            display: 'flex',
            flexDirection: 'row',
            width: '100%',
            height: '100%',
            pointerEvents: 'none',
          }}
        >
          {Array.from({ length: HUE_SEGMENTS }, (_, index) => (
            <div
              key={index}
              style={{
                flexGrow: 1,
                backgroundColor: hueCss((index * 360) / HUE_SEGMENTS),
              }}
            />
          ))}
        </div>
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: (clamp(hsva.h, 0, 360) / 360) * (width - 4),
            width: 4,
            height: '100%',
            backgroundColor: theme.text,
            pointerEvents: 'none',
          }}
        />
      </div>
      <div
        ref={(element) => {
          elements.current.alpha = element
        }}
        testId={testId ? `${testId}-alpha` : undefined}
        {...fieldHandlers('alpha')}
        style={{
          position: 'relative',
          width: '100%',
          height: SLIDER_HEIGHT,
          backgroundColor: theme.surface2,
          borderRadius: 6,
          overflowX: 'hidden',
          overflowY: 'hidden',
          cursor: 'pointer',
          userSelect: 'none',
        }}
      >
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: 0,
            width: '100%',
            height: '100%',
            background: {
              type: 'linear-gradient',
              angle: 90,
              stops: [
                { color: `rgba(${r}, ${g}, ${b}, 0)`, position: 0 },
                { color: opaque, position: 1 },
              ],
            },
            pointerEvents: 'none',
          }}
        />
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: clamp(hsva.a, 0, 1) * (width - 4),
            width: 4,
            height: '100%',
            backgroundColor: theme.text,
            pointerEvents: 'none',
          }}
        />
      </div>
    </div>
  )
}

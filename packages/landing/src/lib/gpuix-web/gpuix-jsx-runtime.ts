import type { ElementType } from 'react'
import { Fragment, jsx as reactJsx, jsxs as reactJsxs } from 'react/jsx-runtime'

interface GpuixGradientStop {
  color: string
  position: number
}

interface GpuixLinearGradient {
  type: 'linear-gradient'
  angle?: number
  stops: GpuixGradientStop[]
}

interface GpuixBoxShadow {
  offsetX?: number
  offsetY?: number
  blurRadius?: number
  spreadRadius?: number
  color?: string
}

const BORDER_WIDTH_KEYS = new Set([
  'borderWidth',
  'borderTopWidth',
  'borderRightWidth',
  'borderBottomWidth',
  'borderLeftWidth',
])

const GPUIX_PSEUDO_KEYS = new Set(['hover', 'active', 'focus', 'focusVisible'])

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isLinearGradient(value: unknown): value is GpuixLinearGradient {
  return isRecord(value) && value.type === 'linear-gradient' && Array.isArray(value.stops)
}

function isBoxShadowObject(value: unknown): value is GpuixBoxShadow {
  return isRecord(value) && ('blurRadius' in value || 'offsetX' in value || 'offsetY' in value)
}

function formatBoxShadow(shadow: GpuixBoxShadow): string {
  const x = shadow.offsetX ?? 0
  const y = shadow.offsetY ?? 0
  const blur = shadow.blurRadius ?? 0
  const spread = shadow.spreadRadius ?? 0
  const color = shadow.color ?? 'rgba(0,0,0,0.4)'
  return `${x}px ${y}px ${blur}px ${spread}px ${color}`
}

function formatLinearGradient(gradient: GpuixLinearGradient): string {
  const angle = gradient.angle ?? 180
  const stops = gradient.stops.map((stop) => `${stop.color} ${Math.round(stop.position * 100)}%`)
  return `linear-gradient(${angle}deg, ${stops.join(', ')})`
}

function normalizeStyle(raw: unknown): Record<string, unknown> | undefined {
  if (!isRecord(raw)) return undefined
  const out: Record<string, unknown> = {}
  let hasBorderWidth = false

  for (const [key, value] of Object.entries(raw)) {
    if (GPUIX_PSEUDO_KEYS.has(key) || value === undefined) continue
    if (BORDER_WIDTH_KEYS.has(key) && Number(value) > 0) hasBorderWidth = true

    if (key === 'background' && isLinearGradient(value)) {
      out.background = formatLinearGradient(value)
      continue
    }
    if (key === 'boxShadow') {
      if (isBoxShadowObject(value)) {
        out.boxShadow = formatBoxShadow(value)
        continue
      }
      if (Array.isArray(value)) {
        const parts = value.filter(isBoxShadowObject).map(formatBoxShadow)
        if (parts.length > 0) {
          out.boxShadow = parts.join(', ')
          continue
        }
      }
    }
    out[key] = value
  }

  if (hasBorderWidth && out.borderStyle === undefined) {
    out.borderStyle = 'solid'
  }
  return out
}

function tintSvgSource(source: string): string {
  return source
    .replace('<svg ', '<svg width="100%" height="100%" ')
    .replaceAll('stroke="#000"', 'stroke="currentColor"')
    .replaceAll('fill="#000"', 'fill="currentColor"')
}

function normalizeProps(
  type: ElementType,
  props: Record<string, unknown> | null | undefined,
): Record<string, unknown> {
  if (!props) return {}
  const next: Record<string, unknown> = {}
  let objectFit: unknown

  for (const [key, value] of Object.entries(props)) {
    if (key === 'testId') {
      if (typeof type === 'string' && value !== undefined) next['data-testid'] = value
      continue
    }
    if (key === 'objectFit' && type === 'img') {
      objectFit = value
      continue
    }
    if (key === 'style') {
      next.style = normalizeStyle(value)
      continue
    }
    next[key] = value
  }

  if (objectFit !== undefined) {
    const existing = isRecord(next.style) ? next.style : {}
    next.style = { objectFit, ...existing }
  }

  return next
}

function renderGpuixSvg(
  props: Record<string, unknown>,
  key: string | undefined,
  factory: typeof reactJsx,
) {
  const source = typeof props.source === 'string' ? tintSvgSource(props.source) : ''
  const style = normalizeStyle(props.style)
  const testId = props.testId
  return factory(
    'span',
    {
      'aria-hidden': 'true',
      'data-testid': typeof testId === 'string' ? testId : undefined,
      style: {
        display: 'inline-flex',
        alignItems: 'center',
        justifyContent: 'center',
        ...style,
      },
      dangerouslySetInnerHTML: { __html: source },
    },
    key,
  )
}

function normalizeType(type: ElementType): ElementType {
  return type === 'text' ? 'span' : type
}

export { Fragment }

export function jsx(type: ElementType, props: Record<string, unknown>, key?: string) {
  if (type === 'svg' && 'source' in props) {
    return renderGpuixSvg(props, key, reactJsx)
  }
  return reactJsx(normalizeType(type), normalizeProps(type, props), key)
}

export function jsxs(type: ElementType, props: Record<string, unknown>, key?: string) {
  if (type === 'svg' && 'source' in props) {
    return renderGpuixSvg(props, key, reactJsxs)
  }
  return reactJsxs(normalizeType(type), normalizeProps(type, props), key)
}

export const jsxDEV = jsx

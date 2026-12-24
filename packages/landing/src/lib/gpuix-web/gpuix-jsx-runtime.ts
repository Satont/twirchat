import type { ElementType } from 'react'
import { Fragment, jsx as reactJsx, jsxs as reactJsxs } from 'react/jsx-runtime'

function normalizeProps(
  type: ElementType,
  props: Record<string, unknown> | null | undefined,
): Record<string, unknown> {
  if (!props) return {}
  if (!('testId' in props)) return props
  const { testId, ...rest } = props
  if (typeof type === 'string' && testId !== undefined) {
    return { ...rest, 'data-testid': testId }
  }
  return rest
}

function normalizeType(type: ElementType): ElementType {
  return type === 'text' ? 'span' : type
}

export { Fragment }

export function jsx(type: ElementType, props: Record<string, unknown>, key?: string) {
  return reactJsx(normalizeType(type), normalizeProps(type, props), key)
}

export function jsxs(type: ElementType, props: Record<string, unknown>, key?: string) {
  return reactJsxs(normalizeType(type), normalizeProps(type, props), key)
}

export const jsxDEV = jsx

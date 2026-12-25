import type { CustomPalette } from '@twirchat/shared/types'

export function normalizePaletteColor(input: string): string | null {
  const color = input.trim().toLowerCase()
  if (!/^#?(?:[0-9a-f]{3}|[0-9a-f]{6})$/.test(color)) return null
  const hex = color.startsWith('#') ? color.slice(1) : color
  return `#${hex.length === 3 ? hex.replace(/./g, (digit) => digit + digit) : hex}`
}

export function normalizePaletteBackground(input: string): string | null {
  const match = /^#?([0-9a-f]{8})$/i.exec(input.trim())
  return match?.[1] ? `#${match[1].toLowerCase()}` : normalizePaletteColor(input)
}

export function normalizePaletteField(key: keyof CustomPalette, input: string): string | null {
  switch (key) {
    case 'background':
    case 'tabBackground':
    case 'activeTabBackground':
    case 'chatHeaderBackground':
    case 'chatInputBackground':
      return normalizePaletteBackground(input)
    default:
      return normalizePaletteColor(input)
  }
}

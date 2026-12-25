/** Channel-wise sRGB mix: `pctA` (0..1) of `a` blended with the rest of `b`. */
export function hexMix(a: string, b: string, pctA: number): string {
  const parse = (hex: string): [number, number, number] => {
    let value = hex.replace('#', '')
    if (value.length === 3) {
      value = value
        .split('')
        .map((char) => char + char)
        .join('')
    }
    return [
      parseInt(value.slice(0, 2), 16),
      parseInt(value.slice(2, 4), 16),
      parseInt(value.slice(4, 6), 16),
    ]
  }
  const [ar, ag, ab] = parse(a)
  const [br, bg, bb] = parse(b)
  const channel = (x: number, y: number): string =>
    Math.round(x * pctA + y * (1 - pctA))
      .toString(16)
      .padStart(2, '0')
  return `#${channel(ar, br)}${channel(ag, bg)}${channel(ab, bb)}`
}

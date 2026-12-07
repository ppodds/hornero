/**
 * The geometry of the SVG charts, in plain numbers so it can be tested without a DOM.
 */

/**
 * Round y-axis ticks from 0 past `max` cents: steps of 1, 2, 2.5 or 5 × 10ⁿ, about four of them.
 * A step is at least $1: the labels show dollars, and smaller steps would print the same label
 * twice.
 */
export function niceTicks(max: number): number[] {
  if (max <= 0) return [0, 50_000, 100_000]
  const raw = Math.max(max / 4, 100)
  const magnitude = 10 ** Math.floor(Math.log10(raw))
  const step = [1, 2, 2.5, 5, 10].map((f) => f * magnitude).find((s) => s >= raw) ?? raw
  return Array.from({ length: Math.ceil(max / step) + 1 }, (_, i) => i * step)
}

/**
 * A column from the baseline `bottom` up to `top` (SVG y grows downwards), with a 4px rounded
 * data end and a square foot. Empty when there is nothing to draw.
 */
export function columnPath(x: number, top: number, bottom: number, width: number): string {
  const height = bottom - top
  if (height <= 0) return ''
  const r = Math.min(4, height, width / 2)
  return `M${x},${bottom}V${top + r}A${r},${r} 0 0 1 ${x + r},${top}H${x + width - r}A${r},${r} 0 0 1 ${x + width},${top + r}V${bottom}Z`
}

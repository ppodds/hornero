import { describe, expect, it } from 'vitest'
import { columnPath, niceTicks } from '../../app/utils/chart'

describe('niceTicks', () => {
  it('gives an empty chart an axis', () => {
    expect(niceTicks(0)).toEqual([0, 50_000, 100_000])
  })

  it('steps by 1, 2, 2.5 or 5 × 10ⁿ', () => {
    expect(niceTicks(6_400_000)).toEqual([0, 2_000_000, 4_000_000, 6_000_000, 8_000_000])
    expect(niceTicks(900_000)).toEqual([0, 250_000, 500_000, 750_000, 1_000_000])
    expect(niceTicks(800)).toEqual([0, 200, 400, 600, 800])
  })

  it.each([1, 99, 100, 101, 250, 399, 12_345, 999_999, 100_000_000_000])(
    'covers %i cents with a few evenly spaced, whole-dollar ticks',
    (max) => {
      const ticks = niceTicks(max)
      const step = ticks[1]! - ticks[0]!
      expect(ticks[0]).toBe(0)
      expect(ticks.at(-1)).toBeGreaterThanOrEqual(max)
      expect(ticks.length).toBeGreaterThanOrEqual(2)
      expect(ticks.length).toBeLessThanOrEqual(6)
      ticks.forEach((tick, i) => expect(tick).toBe(i * step))
      // Labels show dollars: a step below $1 would round to the same label twice.
      expect(step % 100).toBe(0)
    },
  )
})

describe('columnPath', () => {
  it('rounds the data end by 4px and keeps the foot square', () => {
    expect(columnPath(10, 50, 100, 20)).toBe('M10,100V54A4,4 0 0 1 14,50H26A4,4 0 0 1 30,54V100Z')
  })

  it('never rounds more than the column is tall or half as wide', () => {
    expect(columnPath(0, 98, 100, 20)).toContain('A2,2')
    expect(columnPath(0, 50, 100, 6)).toContain('A3,3')
  })

  it('draws nothing for a zero', () => {
    expect(columnPath(0, 100, 100, 20)).toBe('')
  })
})

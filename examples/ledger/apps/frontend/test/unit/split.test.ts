import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import type { SplitMethod } from '../../app/composables/useApi'
import { allocate, split } from '../../app/utils/split'
import type { Part } from '../../app/utils/split'

/** The cases the API's tests run too (`transaction/split.rs`). */
interface Cases {
  valid: { name: string; amount: number; method: SplitMethod; participants: Part[]; shares: [number, number][] }[]
  invalid: { name: string; amount: number; method: SplitMethod; participants: Part[]; errors: string[] }[]
}
const cases: Cases = JSON.parse(
  readFileSync(new URL('../../../../split-cases.json', import.meta.url), 'utf8'),
)

describe('split', () => {
  it.each(cases.valid.map((c) => [c.name, c] as const))('%s', (_, c) => {
    const result = split(c.amount, c.method, c.participants)
    expect(result).toEqual({
      ok: true,
      shares: c.shares.map(([user_id, amount]) => ({ user_id, amount })),
    })
  })

  it.each(cases.invalid.map((c) => [c.name, c] as const))('%s', (_, c) => {
    const result = split(c.amount, c.method, c.participants)
    expect(result.ok).toBe(false)
    if (!result.ok) expect(result.errors.map((e) => e.path)).toEqual(c.errors)
  })

  it('says by how much an exact split is off', () => {
    const result = split(1000, 'exact', [{ user_id: 1, value: 300 }, { user_id: 2, value: 600 }])
    expect(result).toMatchObject({ ok: false, errors: [{ path: '', message: expect.stringContaining('$1') }] })
  })
})

describe('allocate', () => {
  it('always adds up to the amount, whatever the weights', () => {
    // A small linear congruential generator: the same "random" cases on every run.
    let seed = 42
    const next = (bound: number) => {
      seed = (seed * 1103515245 + 12345) % 2 ** 31
      return seed % bound
    }
    for (let round = 0; round < 500; round += 1) {
      const amount = 1 + next(10_000_000)
      const weights = Array.from({ length: 1 + next(12) }, () => 1 + next(1000))
      const amounts = allocate(amount, weights)
      expect(amounts.reduce((a, b) => a + b, 0)).toBe(amount)
      const total = weights.reduce((a, b) => a + b, 0)
      amounts.forEach((value, i) => {
        // Never more than a cent from the exact share.
        expect(Math.abs(value - (amount * weights[i]!) / total)).toBeLessThan(1)
      })
    }
  })

  it('stays exact past 2^53', () => {
    expect(allocate(100_000_000_000, [1000, 999, 1])).toEqual([50_000_000_000, 49_950_000_000, 50_000_000])
  })
})

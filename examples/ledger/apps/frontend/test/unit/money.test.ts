import { describe, expect, it } from 'vitest'
import { centsToInput, formatMoney, formatMoneyCompact, formatShare, parseAmount } from '../../app/utils/money'

describe('parseAmount', () => {
  it.each([
    ['120.5', 12050],
    ['0.01', 1],
    ['88', 8800],
    [' 88 ', 8800],
    ['1,234.56', 123456],
    // Binary floating point: 0.29 × 100 is 28.999…, 1.15 × 100 is 114.999….
    ['0.29', 29],
    ['1.15', 115],
    ['1000000000', 100_000_000_000],
  ])('reads %j as %i cents', (text, cents) => {
    expect(parseAmount(text)).toBe(cents)
  })

  it.each(['', '0', '0.00', '-5', '1.234', '.5', '5.', '1e3', 'abc', '12 34'])('rejects %j', (text) => {
    expect(parseAmount(text)).toBeNull()
  })

  it.each([1, 29, 115, 12050, 99_999_999_999])('round-trips %i cents through an input', (cents) => {
    expect(parseAmount(centsToInput(cents))).toBe(cents)
  })
})

describe('formatMoney', () => {
  it('shows major units with up to two decimals and thousands separators', () => {
    expect(formatMoney(123456)).toBe('$1,234.56')
    expect(formatMoney(12050)).toBe('$120.5')
    expect(formatMoney(0)).toBe('$0')
  })

  it('signs incomes and expenses with + and a true minus', () => {
    expect(formatMoney(500, 'income')).toBe('+$5')
    expect(formatMoney(500, 'expense')).toBe('−$5')
  })

  it('signs only negative balances when automatic', () => {
    expect(formatMoney(-500, 'auto')).toBe('−$5')
    expect(formatMoney(500, 'auto')).toBe('$5')
  })
})

describe('formatMoneyCompact', () => {
  it('abbreviates in 萬 for axis ticks', () => {
    expect(formatMoneyCompact(6_400_000)).toBe('$6.4萬')
    expect(formatMoneyCompact(250_000)).toBe('$2500')
    expect(formatMoneyCompact(0)).toBe('$0')
  })
})

describe('formatShare', () => {
  it('keeps a decimal only for small shares', () => {
    expect(formatShare(0.256)).toBe('26%')
    expect(formatShare(1)).toBe('100%')
    expect(formatShare(0.05)).toBe('5.0%')
    expect(formatShare(0.0049)).toBe('0.5%')
  })
})

import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  currentMonth,
  dayLabel,
  isMonth,
  isoDate,
  monthLabel,
  monthRange,
  presetRange,
  shiftMonth,
  shortMonthLabel,
  today,
} from '../../app/utils/dates'

afterEach(() => {
  vi.useRealTimers()
})

describe('today', () => {
  it('is the local day, not the UTC one', () => {
    vi.useFakeTimers()
    // 00:30 in Taipei is still the previous day in UTC.
    vi.setSystemTime(new Date(2026, 0, 1, 0, 30))
    expect(today()).toBe('2026-01-01')
    expect(currentMonth()).toBe('2026-01')
  })
})

describe('isoDate', () => {
  it('pads months and days', () => {
    expect(isoDate(new Date(2026, 0, 5))).toBe('2026-01-05')
  })
})

describe('isMonth', () => {
  it.each(['2026-01', '2026-12'])('accepts %j', (text) => {
    expect(isMonth(text)).toBe(true)
  })

  it.each(['2026-00', '2026-13', '2026-1', '2026-01-01', 202601, undefined])('rejects %j', (text) => {
    expect(isMonth(text)).toBe(false)
  })
})

describe('shiftMonth', () => {
  it.each([
    ['2026-12', 1, '2027-01'],
    ['2026-01', -1, '2025-12'],
    ['2026-03', -14, '2025-01'],
    ['2026-06', 0, '2026-06'],
  ])('%s shifted by %i is %s', (month, by, shifted) => {
    expect(shiftMonth(month, by)).toBe(shifted)
  })
})

describe('monthRange', () => {
  it.each([
    ['2026-12', '2026-12-31'],
    ['2026-04', '2026-04-30'],
    ['2026-02', '2026-02-28'],
    ['2028-02', '2028-02-29'],
  ])('%s ends on %s', (month, last) => {
    expect(monthRange(month)).toEqual({ from: `${month}-01`, to: last })
  })
})

describe('labels', () => {
  it('names months and days the Taiwanese way', () => {
    expect(monthLabel('2026-01')).toBe('2026 年 1 月')
    expect(shortMonthLabel('2026-12')).toBe('12月')
    expect(shortMonthLabel('2027-01', true)).toBe('2027/1')
    expect(dayLabel('2026-12-06')).toBe('12/6（日）')
    expect(dayLabel('2026-12-05')).toBe('12/5（六）')
  })
})

describe('presetRange', () => {
  it('reads the presets from the current month', () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date(2026, 0, 15))
    expect(presetRange('month')).toEqual({ from: '2026-01-01', to: '2026-01-31' })
    expect(presetRange('last-month')).toEqual({ from: '2025-12-01', to: '2025-12-31' })
    expect(presetRange('year')).toEqual({ from: '2026-01-01', to: '2026-12-31' })
  })
})

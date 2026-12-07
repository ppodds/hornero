/**
 * Dates travel as `YYYY-MM-DD` and months as `YYYY-MM`, in the user's local calendar.
 */

const pad = (n: number) => String(n).padStart(2, '0')

/** A local `Date` as `YYYY-MM-DD`. */
export function isoDate(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

export function today(): string {
  return isoDate(new Date())
}

export function currentMonth(): string {
  return today().slice(0, 7)
}

/** Whether `text` is a `YYYY-MM` month. */
export function isMonth(text: unknown): text is string {
  return typeof text === 'string' && /^\d{4}-(0[1-9]|1[0-2])$/.test(text)
}

/** `"2026-12"`, -1 → `"2026-11"`. */
export function shiftMonth(month: string, by: number): string {
  const [year, m] = month.split('-').map(Number) as [number, number]
  const date = new Date(year, m - 1 + by, 1)
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}`
}

/** The first and last day of a month. */
export function monthRange(month: string): { from: string; to: string } {
  const [year, m] = month.split('-').map(Number) as [number, number]
  return { from: `${month}-01`, to: isoDate(new Date(year, m, 0)) }
}

/** `"2026-12"` → `2026 年 12 月`. */
export function monthLabel(month: string): string {
  const [year, m] = month.split('-').map(Number)
  return `${year} 年 ${m} 月`
}

/** `"2026-12"` → `12月`, or `2026/1` at a year boundary when `withYear`. */
export function shortMonthLabel(month: string, withYear = false): string {
  const [year, m] = month.split('-').map(Number)
  return withYear ? `${year}/${m}` : `${m}月`
}

const weekdays = ['日', '一', '二', '三', '四', '五', '六']

/** `"2026-12-06"` → `12/6（日）`. */
export function dayLabel(date: string): string {
  const [year, m, d] = date.split('-').map(Number) as [number, number, number]
  const weekday = weekdays[new Date(year, m - 1, d).getDay()]
  return `${m}/${d}（${weekday}）`
}

/** The date ranges the transaction filters offer. */
export function presetRange(preset: 'month' | 'last-month' | 'year'): { from: string; to: string } {
  const month = currentMonth()
  if (preset === 'month') return monthRange(month)
  if (preset === 'last-month') return monthRange(shiftMonth(month, -1))
  const year = month.slice(0, 4)
  return { from: `${year}-01-01`, to: `${year}-12-31` }
}

/**
 * The API counts money in minor units (cents) to stay exact; these convert at the edges.
 */

const full = new Intl.NumberFormat('zh-TW', { minimumFractionDigits: 0, maximumFractionDigits: 2 })
const compact = new Intl.NumberFormat('zh-TW', { notation: 'compact', maximumFractionDigits: 1 })

/** `123456` → `$1,234.56`; `sign` adds `+` / `−` for incomes and expenses. */
export function formatMoney(cents: number, sign?: Kind | 'auto'): string {
  const text = `$${full.format(Math.abs(cents) / 100)}`
  if (sign === 'income') return `+${text}`
  if (sign === 'expense') return `−${text}`
  if (sign === 'auto' && cents < 0) return `−${text}`
  return text
}

/** For axis ticks: `$12萬`. */
export function formatMoneyCompact(cents: number): string {
  return `$${compact.format(cents / 100)}`
}

/** `"120.5"` → `12050`; `null` when the text is not a positive amount with at most 2 decimals. */
export function parseAmount(text: string): number | null {
  const cents = parseCents(text)
  return cents != null && cents > 0 ? cents : null
}

/** Like `parseAmount`, but zero is an amount too: someone's part of an exact split. */
export function parseCents(text: string): number | null {
  const trimmed = text.trim().replaceAll(',', '')
  if (!/^\d+(\.\d{1,2})?$/.test(trimmed)) return null
  return Math.round(Number(trimmed) * 100)
}

/** `12050` → `"120.5"`, for an input's initial value. */
export function centsToInput(cents: number): string {
  return String(cents / 100)
}

/** `0.256` → `25.6%`. */
export function formatShare(share: number): string {
  return `${(share * 100).toFixed(share < 0.1 ? 1 : 0)}%`
}

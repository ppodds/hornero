import type { SplitInput, SplitMethod, Transaction } from '~/composables/useApi'
import { centsToInput, formatMoney, parseCents } from './money'

/**
 * The arithmetic of a split, the same as the API's (`transaction/split.rs`): the form previews
 * every share as it is typed, and blocks what the API would refuse. Both sides run the cases of
 * `split-cases.json`, so they cannot drift apart.
 */

/** The largest weight of a `shares` split. */
export const MAX_WEIGHT = 1000

export interface Part {
  user_id: number
  /** Cents for `exact`, a weight for `shares`, absent for `equal`. */
  value?: number | null
}

export interface SplitProblem {
  /** Relative to the split, as the API reports it: `participants[1].value`, or `''`. */
  path: string
  message: string
}

export type SplitResult =
  | { ok: true; shares: { user_id: number; amount: number }[] }
  | { ok: false; errors: SplitProblem[] }

export const METHOD_LABELS: Record<SplitMethod, string> = {
  equal: '平均分攤',
  exact: '指定金額',
  shares: '依比例',
}

/** Checks a split of `amount` cents and works out every share, by user id. */
export function split(amount: number, method: SplitMethod, parts: Part[]): SplitResult {
  const errors: SplitProblem[] = []
  if (parts.length === 0) errors.push({ path: 'participants', message: '至少要有一人分攤' })
  parts.forEach((part, index) => {
    if (parts.slice(0, index).some((earlier) => earlier.user_id === part.user_id)) {
      errors.push({ path: `participants[${index}].user_id`, message: '重複的成員' })
    }
    const path = `participants[${index}].value`
    const value = part.value ?? null
    if (method === 'equal' && value != null) {
      errors.push({ path, message: '平均分攤不需要數值' })
    } else if (method !== 'equal' && value == null) {
      errors.push({ path, message: method === 'exact' ? '請輸入金額' : '請輸入份數' })
    } else if (method === 'exact' && value != null && (value < 0 || value > amount)) {
      errors.push({ path, message: `金額需介於 0 與 ${formatMoney(amount)} 之間` })
    } else if (method === 'shares' && value != null && (value < 1 || value > MAX_WEIGHT)) {
      errors.push({ path, message: `份數需介於 1 與 ${MAX_WEIGHT} 之間` })
    }
  })
  if (method === 'exact' && parts.every((part) => part.value != null)) {
    const total = parts.reduce((sum, part) => sum + (part.value ?? 0), 0)
    if (total !== amount) {
      errors.unshift({
        path: '',
        message: `各人金額合計 ${formatMoney(total)}，與總額 ${formatMoney(amount)} 相差 ${formatMoney(Math.abs(amount - total))}`,
      })
    }
  }
  if (errors.length) return { ok: false, errors }

  const sorted = [...parts].sort((a, b) => a.user_id - b.user_id)
  const amounts =
    method === 'exact'
      ? sorted.map((part) => part.value ?? 0)
      : allocate(amount, sorted.map((part) => (method === 'shares' ? (part.value ?? 1) : 1)))
  return { ok: true, shares: sorted.map((part, index) => ({ user_id: part.user_id, amount: amounts[index]! })) }
}

/**
 * Divides `amount` in proportion to `weights` with the largest remainder method: everyone gets
 * the floor of their exact share, and the cents left over go one each to the largest remainders,
 * the earlier position first on a tie. In `BigInt`: amount × weight can pass 2^53.
 */
export function allocate(amount: number, weights: number[]): number[] {
  const total = weights.reduce((sum, weight) => sum + BigInt(weight), 0n)
  if (total === 0n) return weights.map(() => 0)
  const exact = weights.map((weight) => BigInt(amount) * BigInt(weight))
  const amounts = exact.map((product) => Number(product / total))
  let left = amount - amounts.reduce((sum, value) => sum + value, 0)
  const order = weights
    .map((_, index) => index)
    // `sort` is stable: equal remainders keep their positions.
    .sort((a, b) => {
      const ra = exact[a]! % total
      const rb = exact[b]! % total
      return ra === rb ? 0 : ra > rb ? -1 : 1
    })
  for (const index of order) {
    if (left <= 0) break
    amounts[index]! += 1
    left -= 1
  }
  return amounts
}

/**
 * A split as the form holds it: who is in, and what was typed for each. Amounts and weights are
 * kept apart, so switching methods back and forth loses nothing.
 */
export interface SplitDraft {
  method: SplitMethod
  /** The user ids in the split. */
  included: number[]
  /** `exact`: each one's amount, as typed (`"120.5"`). */
  amounts: Record<number, string>
  /** `shares`: each one's weight, as typed. */
  weights: Record<number, string>
}

/** Everyone, equally: what a new transaction starts with. */
export function defaultDraft(userIds: number[]): SplitDraft {
  return {
    method: 'equal',
    included: [...userIds],
    amounts: {},
    weights: Object.fromEntries(userIds.map((id) => [id, '1'])),
  }
}

/** The split a transaction was saved with, to edit it. */
export function draftOf(transaction: Transaction, userIds: number[]): SplitDraft {
  const draft = defaultDraft(userIds)
  draft.method = transaction.split_method
  draft.included = transaction.shares.map((share) => share.user.id)
  for (const share of transaction.shares) {
    if (share.value == null) continue
    if (transaction.split_method === 'exact') draft.amounts[share.user.id] = centsToInput(share.value)
    if (transaction.split_method === 'shares') draft.weights[share.user.id] = String(share.value)
  }
  return draft
}

/** The participants of a draft, in `order` (the members' order), with their parsed values. */
export function draftParts(draft: SplitDraft, order: number[]): Part[] {
  return order
    .filter((id) => draft.included.includes(id))
    .map((user_id) => {
      if (draft.method === 'exact') return { user_id, value: parseCents(draft.amounts[user_id] ?? '') }
      if (draft.method === 'shares') {
        const text = (draft.weights[user_id] ?? '').trim()
        return { user_id, value: /^\d+$/.test(text) ? Number(text) : null }
      }
      return { user_id }
    })
}

/** The request body's `split`. */
export function splitInput(method: SplitMethod, parts: Part[]): SplitInput {
  return {
    method,
    participants: parts.map(({ user_id, value }) => (value == null ? { user_id } : { user_id, value })),
  }
}

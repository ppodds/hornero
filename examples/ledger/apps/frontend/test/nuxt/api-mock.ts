import { vi } from 'vitest'
import type { Category, Group, Transaction, User } from '~/composables/useApi'

/** A stand-in for every method of `useApi()`; tests set what each call answers. */
export function fakeApi() {
  return {
    auth: { me: vi.fn(), register: vi.fn(), login: vi.fn(), logout: vi.fn() },
    groups: { list: vi.fn(), get: vi.fn(), create: vi.fn(), rename: vi.fn(), remove: vi.fn() },
    members: { remove: vi.fn() },
    invites: { list: vi.fn(), create: vi.fn(), revoke: vi.fn(), preview: vi.fn(), accept: vi.fn() },
    categories: { list: vi.fn(), create: vi.fn(), update: vi.fn(), remove: vi.fn() },
    transactions: { list: vi.fn(), create: vi.fn(), update: vi.fn(), remove: vi.fn() },
    reports: { summary: vi.fn(), byCategory: vi.fn(), monthly: vi.fn() },
    settlements: { balances: vi.fn(), plan: vi.fn(), confirm: vi.fn(), list: vi.fn(), undo: vi.fn() },
  }
}

export const categories: Category[] = [
  { id: 1, group_id: 1, name: '餐飲', kind: 'expense', color: '#f97316', icon: '🍜' },
  { id: 2, group_id: 1, name: '交通', kind: 'expense', color: '#0ea5e9', icon: '🚌' },
  { id: 3, group_id: 1, name: '薪資', kind: 'income', color: '#22c55e', icon: '💼' },
]

export const alice = { id: 1, username: 'alice', display_name: 'Alice' }
export const bob = { id: 2, username: 'bob', display_name: 'Bob' }
export const carol = { id: 3, username: 'carol', display_name: 'Carol' }

/** The logged-in user of every test: Alice. */
export function logInAs(user = alice) {
  useState<User | null | undefined>('me').value = { ...user, created_at: '2026-12-01T00:00:00Z' }
}

/** A trip of three, Alice's: she is its owner. */
export const trip: Group = {
  id: 1,
  name: '東京五日遊',
  my_role: 'owner',
  created_at: '2026-12-01T00:00:00Z',
  members: [alice, bob, carol].map((user, index) => ({
    user,
    role: index === 0 ? 'owner' : 'member',
    joined_at: '2026-12-01T00:00:00Z',
  })),
}

/** Lunch, paid by Alice and shared by the three of them. */
export const lunch: Transaction = {
  id: 7,
  category_id: 1,
  kind: 'expense',
  amount: 12050,
  date: '2026-12-06',
  note: '午餐',
  payer: alice,
  created_by: alice,
  split_method: 'equal',
  shares: [
    { user: alice, value: null, amount: 4017 },
    { user: bob, value: null, amount: 4017 },
    { user: carol, value: null, amount: 4016 },
  ],
  created_at: '2026-12-06T04:00:00Z',
  updated_at: '2026-12-06T04:00:00Z',
}

/** The newest toast `useToast()` raised. */
export function lastToast() {
  return useToast().toasts.value.at(-1)
}

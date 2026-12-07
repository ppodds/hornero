import { test as base, expect } from '@playwright/test'
import type { APIRequestContext, BrowserContext, Page } from '@playwright/test'

export type Kind = 'income' | 'expense'

export interface User {
  id: number
  username: string
  display_name: string
}

export interface Category {
  id: number
  name: string
  kind: Kind
}

export interface Transaction {
  id: number
  amount: number
  date: string
  note: string
}

export const PASSWORD = 'correct horse battery'

/**
 * Someone with an account, and an API client logged in as them, to set up data so a test drives
 * the UI only for what it is about. Every test registers people of its own, and every group is
 * its members' alone: tests running in parallel never see each other's data.
 */
export class Person {
  constructor(
    readonly request: APIRequestContext,
    readonly user: User,
    /** Their personal ledger, 「我的帳本」, made when they registered. */
    readonly personal: number,
  ) {}

  get id() {
    return this.user.id
  }

  get name() {
    return this.user.display_name
  }

  private async send<T>(method: 'get' | 'post', url: string, data?: unknown, status = method === 'post' ? 201 : 200): Promise<T> {
    const response = await this.request[method](url, data === undefined ? {} : { data })
    expect(response.status(), `${method.toUpperCase()} ${url}: ${await response.text()}`).toBe(status)
    return response.json()
  }

  async createGroup(name: string): Promise<number> {
    return (await this.send<{ id: number }>('post', '/api/groups', { name })).id
  }

  /** An invite code to the group. */
  async invite(group: number): Promise<string> {
    return (await this.send<{ code: string }>('post', `/api/groups/${group}/invites`, { expires_in_days: 7 })).code
  }

  async join(code: string) {
    await this.send('post', `/api/invites/${code}/accept`)
  }

  /** A group of this person and `others`, made through invites. */
  async groupWith(name: string, ...others: Person[]): Promise<number> {
    const group = await this.createGroup(name)
    for (const other of others) await other.join(await this.invite(group))
    return group
  }

  async category(group: number, name: string, kind: Kind = 'expense', icon = '🧪'): Promise<Category> {
    return this.send('post', `/api/groups/${group}/categories`, { name, kind, color: '#64748b', icon })
  }

  /** One of the categories every group starts with. */
  async defaultCategory(group: number, name = '餐飲'): Promise<Category> {
    const all = await this.send<Category[]>('get', `/api/groups/${group}/categories`)
    const found = all.find((category) => category.name === name)
    if (!found) throw new Error(`no category ${name} in group ${group}`)
    return found
  }

  /** A transaction; paid by this person and shared by everyone, unless `extra` says otherwise. */
  async transaction(
    group: number,
    category: Category,
    amount: number,
    date: string,
    extra: Record<string, unknown> = {},
  ): Promise<Transaction> {
    return this.send('post', `/api/groups/${group}/transactions`, {
      category_id: category.id,
      amount,
      date,
      ...extra,
    })
  }
}

/** Registers `username` through `request`, which keeps the session cookie it gets. */
export async function register(request: APIRequestContext, username: string, displayName: string): Promise<Person> {
  const response = await request.post('/api/auth/register', {
    data: { username, display_name: displayName, password: PASSWORD },
  })
  expect(response.status(), await response.text()).toBe(201)
  const user: User = await response.json()
  const groups: { id: number }[] = await (await request.get('/api/groups')).json()
  return new Person(request, user, groups[0]!.id)
}

/** The rows of the transaction list that carry `text`. */
export function rows(page: Page, text: string) {
  return page.getByRole('region', { name: '紀錄列表' }).getByRole('listitem').filter({ hasText: text })
}

/** The `共 N 筆` count above the transaction list. */
export function listTotal(page: Page) {
  return page.getByRole('region', { name: '紀錄列表' }).getByRole('status')
}

interface Fixtures {
  /** Unique to the test and its retry; lowercase letters and digits, to fit in a username. */
  tag: string
  /** Alice, logged in on `page`: registering through `page.request` sets the page's cookie. */
  me: Person
  /** Someone else, logged in on a page of their own, in a browser context of their own. */
  someone: (name: string) => Promise<{ person: Person; page: Page }>
}

export const test = base.extend<Fixtures>({
  tag: async ({}, use, testInfo) => {
    // A test id is the file's hash, then the test's: the end tells the tests of a file apart.
    await use(`e${testInfo.testId.slice(-6).toLowerCase()}${testInfo.repeatEachIndex}${testInfo.retry}`)
  },
  me: async ({ page, tag }, use) => {
    await use(await register(page.request, `alice_${tag}`, 'Alice'))
  },
  someone: async ({ browser, baseURL, locale, timezoneId, tag }, use) => {
    const contexts: BrowserContext[] = []
    await use(async (name) => {
      const context = await browser.newContext({ baseURL, locale, timezoneId })
      contexts.push(context)
      const page = await context.newPage()
      const person = await register(page.request, `${name.toLowerCase()}_${tag}`, name)
      return { person, page }
    })
    await Promise.all(contexts.map((context) => context.close()))
  },
})

export { expect }

import createClient from 'openapi-fetch'
import type { components, paths } from '~/types/api'

/** The schemas of the API, generated from `openapi.json` by `pnpm generate:api`. */
export type Schemas = components['schemas']
export type User = Schemas['User']
export type UserRef = Schemas['UserRef']
export type Register = Schemas['Register']
export type Login = Schemas['Login']
export type Role = Schemas['Role']
export type GroupSummary = Schemas['GroupSummary']
export type Group = Schemas['Group']
export type Member = Schemas['Member']
export type Invite = Schemas['Invite']
export type CreatedInvite = Schemas['CreatedInvite']
export type InvitePreview = Schemas['InvitePreview']
export type Category = Schemas['Category']
export type Transaction = Schemas['Transaction']
export type TransactionPage = Schemas['TransactionPage']
export type Share = Schemas['Share']
export type SplitMethod = Schemas['SplitMethod']
export type SplitInput = Schemas['SplitInput']
export type Kind = Schemas['Kind']
export type Summary = Schemas['Summary']
export type CategoryTotal = Schemas['CategoryTotal']
export type MonthTotal = Schemas['MonthTotal']
export type CreateTransaction = Schemas['CreateTransaction']
export type UpdateTransaction = Schemas['UpdateTransaction']
export type CreateCategory = Schemas['CreateCategory']
export type UpdateCategory = Schemas['UpdateCategory']
export type Balances = Schemas['Balances']
export type MemberBalance = Schemas['MemberBalance']
export type SettlementPlan = Schemas['SettlementPlan']
export type Settlement = Schemas['Settlement']
export type Transfer = Schemas['Transfer']
export type TransactionQuery = NonNullable<
  paths['/api/groups/{group_id}/transactions']['get']['parameters']['query']
>

/** The API's RFC 9457 problem document. */
export type Problem = Schemas['ProblemDetails']
/** The problem document of a 422: every field at fault, under `errors`. */
export type ValidationProblem = Schemas['ValidationProblem']
export type FieldError = Schemas['FieldError']

/** A failed request: the status and the problem document the API answered with. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly problem: Partial<Problem>,
  ) {
    super(problem.detail ?? `HTTP ${status}`)
    this.name = 'ApiError'
  }

  /** The field errors of a 422, keyed by field: the first message of each. */
  get fieldErrors(): Record<string, string> {
    if (this.status !== 422) return {}
    const { errors } = this.problem as Partial<ValidationProblem>
    if (!Array.isArray(errors)) return {}
    const fields: Record<string, string> = {}
    for (const { path, message } of errors) {
      if (path && !(path in fields)) fields[path] = message
    }
    return fields
  }
}

/**
 * The `ApiError` behind `err`: thrown as is by a call, or wrapped by `useAsyncData`, which keeps
 * it as the `cause` of the `NuxtError` it stores.
 */
export function asApiError(err: unknown): ApiError | undefined {
  if (err instanceof ApiError) return err
  const cause = (err as { cause?: unknown } | null)?.cause
  return cause instanceof ApiError ? cause : undefined
}

/**
 * Called when the API answers 401 to anything but a login: the session has expired, or was
 * logged out in another tab. The session plugin sends the user to the login page.
 */
let unauthorized: (() => void) | undefined
export function onUnauthorized(listener: (() => void) | undefined) {
  unauthorized = listener
}

/** Every path, parameter and body below is checked against the generated `paths`. */
const client = createClient<paths>({ baseUrl: '' })

/** The data of a response, or an `ApiError` for anything but a 2xx. */
export async function unwrap<T>(
  request: Promise<{ data?: T; error?: unknown; response: Response }>,
): Promise<T> {
  let result
  try {
    result = await request
  } catch {
    throw new ApiError(0, { detail: '無法連線到伺服器' })
  }
  const { data, error, response } = result
  if (!response.ok) {
    const problem =
      error && typeof error === 'object' ? (error as Partial<Problem>) : { detail: String(error ?? '') }
    if (response.status === 401) unauthorized?.()
    throw new ApiError(response.status, problem)
  }
  return data as T
}

const group = (group_id: number) => ({ params: { path: { group_id } } })
const inGroup = (group_id: number, id: number) => ({ params: { path: { group_id, id } } })

export function useApi() {
  return {
    auth: {
      me: () => unwrap(client.GET('/api/auth/me')),
      register: (body: Register) => unwrap(client.POST('/api/auth/register', { body })),
      login: (body: Login) => unwrap(client.POST('/api/auth/login', { body })),
      logout: () => unwrap(client.POST('/api/auth/logout')),
    },
    groups: {
      list: () => unwrap(client.GET('/api/groups')),
      get: (id: number) => unwrap(client.GET('/api/groups/{group_id}', group(id))),
      create: (name: string) => unwrap(client.POST('/api/groups', { body: { name } })),
      rename: (id: number, name: string) =>
        unwrap(client.PATCH('/api/groups/{group_id}', { ...group(id), body: { name } })),
      remove: (id: number) => unwrap(client.DELETE('/api/groups/{group_id}', group(id))),
    },
    members: {
      remove: (group_id: number, user_id: number) =>
        unwrap(
          client.DELETE('/api/groups/{group_id}/members/{user_id}', {
            params: { path: { group_id, user_id } },
          }),
        ),
    },
    invites: {
      list: (groupId: number) => unwrap(client.GET('/api/groups/{group_id}/invites', group(groupId))),
      create: (groupId: number, expires_in_days: number) =>
        unwrap(
          client.POST('/api/groups/{group_id}/invites', { ...group(groupId), body: { expires_in_days } }),
        ),
      revoke: (groupId: number, id: number) =>
        unwrap(client.DELETE('/api/groups/{group_id}/invites/{id}', inGroup(groupId, id))),
      preview: (code: string) =>
        unwrap(client.GET('/api/invites/{code}', { params: { path: { code } } })),
      accept: (code: string) =>
        unwrap(client.POST('/api/invites/{code}/accept', { params: { path: { code } } })),
    },
    categories: {
      list: (groupId: number, kind?: Kind) =>
        unwrap(
          client.GET('/api/groups/{group_id}/categories', {
            params: { path: { group_id: groupId }, query: { kind } },
          }),
        ),
      create: (groupId: number, body: CreateCategory) =>
        unwrap(client.POST('/api/groups/{group_id}/categories', { ...group(groupId), body })),
      update: (groupId: number, id: number, body: UpdateCategory) =>
        unwrap(client.PATCH('/api/groups/{group_id}/categories/{id}', { ...inGroup(groupId, id), body })),
      remove: (groupId: number, id: number) =>
        unwrap(client.DELETE('/api/groups/{group_id}/categories/{id}', inGroup(groupId, id))),
    },
    transactions: {
      list: (groupId: number, query: TransactionQuery) =>
        unwrap(
          client.GET('/api/groups/{group_id}/transactions', {
            params: { path: { group_id: groupId }, query },
          }),
        ),
      create: (groupId: number, body: CreateTransaction) =>
        unwrap(client.POST('/api/groups/{group_id}/transactions', { ...group(groupId), body })),
      update: (groupId: number, id: number, body: UpdateTransaction) =>
        unwrap(
          client.PATCH('/api/groups/{group_id}/transactions/{id}', { ...inGroup(groupId, id), body }),
        ),
      remove: (groupId: number, id: number) =>
        unwrap(client.DELETE('/api/groups/{group_id}/transactions/{id}', inGroup(groupId, id))),
    },
    reports: {
      summary: (groupId: number, from?: string, to?: string) =>
        unwrap(
          client.GET('/api/groups/{group_id}/reports/summary', {
            params: { path: { group_id: groupId }, query: { from, to } },
          }),
        ),
      byCategory: (groupId: number, from?: string, to?: string, kind?: Kind) =>
        unwrap(
          client.GET('/api/groups/{group_id}/reports/by-category', {
            params: { path: { group_id: groupId }, query: { from, to, kind } },
          }),
        ),
      monthly: (groupId: number, from: string, to: string) =>
        unwrap(
          client.GET('/api/groups/{group_id}/reports/monthly', {
            params: { path: { group_id: groupId }, query: { from, to } },
          }),
        ),
    },
    settlements: {
      balances: (groupId: number) =>
        unwrap(client.GET('/api/groups/{group_id}/balances', group(groupId))),
      plan: (groupId: number) =>
        unwrap(client.GET('/api/groups/{group_id}/settlement-plan', group(groupId))),
      confirm: (groupId: number, revision: number) =>
        unwrap(
          client.POST('/api/groups/{group_id}/settlements', { ...group(groupId), body: { revision } }),
        ),
      list: (groupId: number) =>
        unwrap(client.GET('/api/groups/{group_id}/settlements', group(groupId))),
      undo: (groupId: number, id: number) =>
        unwrap(client.DELETE('/api/groups/{group_id}/settlements/{id}', inGroup(groupId, id))),
    },
  }
}

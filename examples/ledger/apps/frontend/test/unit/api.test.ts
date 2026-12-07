import { describe, expect, it } from 'vitest'
import { ApiError, unwrap } from '../../app/composables/useApi'
import { errorMessage } from '../../app/composables/useToast'

const respond = <T>(status: number, data?: T, error?: unknown) =>
  Promise.resolve({ data, error, response: new Response(null, { status }) })

describe('unwrap', () => {
  it('passes the data of a 2xx through', async () => {
    await expect(unwrap(respond(200, { id: 1 }))).resolves.toEqual({ id: 1 })
    await expect(unwrap(respond(204))).resolves.toBeUndefined()
  })

  it('turns a problem document into an ApiError', async () => {
    const problem = { status: 409, title: 'Conflict', detail: 'category 1 still has transactions' }
    const err = await unwrap(respond(409, undefined, problem)).catch((e: unknown) => e)
    expect(err).toBeInstanceOf(ApiError)
    expect(err).toMatchObject({ status: 409, problem, message: problem.detail })
  })

  it('keeps a body that is not a problem document as the detail', async () => {
    const err = await unwrap(respond(502, undefined, 'Bad Gateway')).catch((e: unknown) => e)
    expect(err).toMatchObject({ status: 502, problem: { detail: 'Bad Gateway' } })
  })

  it('reports a request that never got an answer as status 0', async () => {
    const err = await unwrap(Promise.reject(new TypeError('fetch failed'))).catch((e: unknown) => e)
    expect(err).toMatchObject({ status: 0 })
  })
})

describe('ApiError.fieldErrors', () => {
  it('keys the first message of each field by its path', () => {
    const err = new ApiError(422, {
      detail: 'validation failed',
      errors: [
        { path: 'amount', message: 'lower than 1' },
        { path: 'amount', message: 'second message' },
        { path: 'category_id', message: 'category 9 not found' },
        { message: 'no path' },
      ],
    })
    expect(err.fieldErrors).toEqual({ amount: 'lower than 1', category_id: 'category 9 not found' })
  })

  it('is empty without an error list', () => {
    expect(new ApiError(404, { detail: 'not found' }).fieldErrors).toEqual({})
    expect(new ApiError(500, {}).message).toBe('HTTP 500')
  })
})

describe('errorMessage', () => {
  it.each([0, 502, 503, 504])('points at the API when it cannot be reached (%i)', (status) => {
    expect(errorMessage(new ApiError(status, {}), 'fallback')).toContain('無法連線到 API')
  })

  it('apologises for other server errors', () => {
    expect(errorMessage(new ApiError(500, {}), 'fallback')).toBe('伺服器發生錯誤，請稍後再試')
  })

  it('leaves client errors and anything else to the caller', () => {
    expect(errorMessage(new ApiError(404, {}), '找不到')).toBe('找不到')
    expect(errorMessage(new Error('boom'), '失敗')).toBe('失敗')
  })
})

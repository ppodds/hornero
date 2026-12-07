import { afterEach, describe, expect, it, vi } from 'vitest'
import { onUnauthorized, unwrap } from '../../app/composables/useApi'
import { safeRedirect } from '../../app/composables/useAuth'

describe('safeRedirect', () => {
  it('goes back to a page of this app', () => {
    expect(safeRedirect('/groups/3/settle?x=1')).toBe('/groups/3/settle?x=1')
    expect(safeRedirect('/invite/abc')).toBe('/invite/abc')
  })

  it.each([undefined, '', 'groups/3', '//evil.example/path', 'https://evil.example', ['/a']])(
    'sends %j home instead',
    (target) => {
      expect(safeRedirect(target)).toBe('/')
    },
  )
})

describe('a 401', () => {
  afterEach(() => onUnauthorized(undefined))

  const respond = (status: number) =>
    Promise.resolve({ data: undefined, error: { detail: 'log in first' }, response: new Response(null, { status }) })

  it('tells the session listener, and still fails the call', async () => {
    const listener = vi.fn()
    onUnauthorized(listener)
    await expect(unwrap(respond(401))).rejects.toMatchObject({ status: 401 })
    expect(listener).toHaveBeenCalledOnce()
  })

  it('is the only status that does', async () => {
    const listener = vi.fn()
    onUnauthorized(listener)
    for (const status of [403, 404, 409, 500]) await unwrap(respond(status)).catch(() => {})
    expect(listener).not.toHaveBeenCalled()
  })
})

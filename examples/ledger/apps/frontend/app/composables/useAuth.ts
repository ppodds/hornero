import { ApiError } from './useApi'
import type { Login, Register, User } from './useApi'

/**
 * The logged-in user. `undefined` until the session has been asked about, `null` when there is
 * none. The session itself is an HttpOnly cookie the API sets: the browser sends it, and no
 * script can read it.
 */
export function useAuth() {
  const api = useApi()
  const user = useState<User | null | undefined>('me', () => undefined)

  /** Asks the API who is logged in, once; later calls answer from memory. */
  async function load(): Promise<User | null> {
    if (user.value !== undefined) return user.value
    try {
      user.value = await api.auth.me()
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) user.value = null
      else throw err
    }
    return user.value
  }

  async function login(body: Login) {
    user.value = await api.auth.login(body)
  }

  async function register(body: Register) {
    user.value = await api.auth.register(body)
  }

  /** Ends the session, and forgets everything fetched with it. */
  async function logout() {
    try {
      await api.auth.logout()
    } finally {
      user.value = null
      clearNuxtData()
    }
  }

  return { user, load, login, register, logout }
}

/** Where to go after logging in: a path of this app, never another site (`//evil.example`). */
export function safeRedirect(target: unknown): string {
  return typeof target === 'string' && target.startsWith('/') && !target.startsWith('//')
    ? target
    : '/'
}

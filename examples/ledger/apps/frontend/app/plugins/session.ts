import { onUnauthorized } from '~/composables/useApi'

/**
 * A 401 while logged in means the session ended elsewhere: it expired, or the user logged out in
 * another tab. Forget it and go to the login page, to come back here afterwards.
 */
export default defineNuxtPlugin((nuxtApp) => {
  onUnauthorized(() =>
    nuxtApp.runWithContext(() => {
      const { user } = useAuth()
      if (!user.value) return
      user.value = null
      clearNuxtData()
      useToast().error('登入已過期，請重新登入')
      navigateTo({ path: '/login', query: { redirect: useRoute().fullPath } })
    }),
  )
})

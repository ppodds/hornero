/** Pages anyone may see; every other page needs a session. */
const PUBLIC = new Set(['/login', '/register'])

/**
 * Sends visitors without a session to the login page, remembering where they were going (an
 * invite link, say), and sends logged-in users away from the login and registration pages.
 */
export default defineNuxtRouteMiddleware(async (to) => {
  let user
  try {
    user = await useAuth().load()
  } catch {
    // The API is down: let the page show what failed, and ask again on the next navigation.
    return
  }
  if (!user && !PUBLIC.has(to.path)) {
    return navigateTo({ path: '/login', query: to.fullPath === '/' ? {} : { redirect: to.fullPath } })
  }
  if (user && PUBLIC.has(to.path)) {
    return navigateTo(safeRedirect(to.query.redirect))
  }
})

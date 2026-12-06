import tailwindcss from '@tailwindcss/vite'

/** Where the hornero API listens: `config.toml` says `127.0.0.1:8000`. */
const api = process.env.LEDGER_API_URL ?? 'http://127.0.0.1:8000'

/**
 * `pnpm test:e2e` starts a dev server of its own, possibly next to `pnpm dev`: it builds into
 * other directories so neither overwrites the other's files.
 */
const e2e = !!process.env.LEDGER_E2E

export default defineNuxtConfig({
  compatibilityDate: '2026-12-01',
  // A client-rendered app: every request goes from the browser to `/api`.
  ssr: false,
  devtools: { enabled: false },
  buildDir: e2e ? '.nuxt-e2e' : '.nuxt',
  css: ['~/assets/css/main.css'],
  vite: {
    plugins: [tailwindcss()],
    cacheDir: e2e ? 'node_modules/.cache/vite-e2e' : undefined,
  },
  app: {
    head: {
      title: '記帳本',
      htmlAttrs: { lang: 'zh-Hant-TW' },
      meta: [{ name: 'description', content: '用 hornero 與 Nuxt 打造的記帳 app' }],
      link: [{ rel: 'icon', href: '/favicon.svg', type: 'image/svg+xml' }],
    },
  },
  // The API, its Swagger UI included, is proxied: the browser sees one origin and needs no CORS.
  routeRules: {
    '/api/**': { proxy: `${api}/api/**` },
    // The pages of the single-user ledger, before there were groups.
    '/transactions': { redirect: '/' },
    '/categories': { redirect: '/' },
  },
  typescript: {
    strict: true,
    // `nuxt typecheck` covers the tests too: unit tests with the app they test, the end-to-end
    // tests and the test runners' configs with the Node.js code.
    tsConfig: { include: ['../test/unit/**/*'] },
    nodeTsConfig: { include: ['../e2e/**/*', '../vitest.config.ts', '../playwright.config.ts'] },
  },
})

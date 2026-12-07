import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { defineConfig, devices } from '@playwright/test'

/**
 * End-to-end tests drive the real app: the hornero API on a fresh SQLite file, and the Nuxt app
 * proxying `/api` to it. Both get ports of their own, so a running `cargo run` / `pnpm dev` is
 * neither reused nor written to.
 */
const API_PORT = 3101
const WEB_PORT = 3110

// Every worker loads this file again: the first process picks the database, the workers inherit it.
process.env.LEDGER_E2E_DB ??= join(tmpdir(), `ledger-e2e-${process.pid}.db`)

export default defineConfig({
  testDir: 'e2e',
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 2 : 0,
  reporter: process.env.CI ? 'github' : 'list',
  globalTeardown: './e2e/teardown.ts',
  expect: { timeout: 10_000 },
  use: {
    baseURL: `http://localhost:${WEB_PORT}`,
    locale: 'zh-TW',
    timezoneId: 'Asia/Taipei',
    trace: 'retain-on-failure',
  },
  projects: [
    { name: 'desktop', use: { ...devices['Desktop Chrome'] }, grepInvert: /@mobile/ },
    // A touch screen without hover, for the tests tagged `@mobile`.
    { name: 'mobile', use: { ...devices['Pixel 7'] }, grep: /@mobile/ },
  ],
  webServer: [
    {
      command: 'cargo run',
      cwd: '../backend',
      // Public, unlike the rest of the API: it answers without a session.
      url: `http://127.0.0.1:${API_PORT}/api/docs/openapi.json`,
      env: {
        LEDGER_SERVER__ADDRESS: `127.0.0.1:${API_PORT}`,
        LEDGER_DATABASE__URL: `sqlite://${process.env.LEDGER_E2E_DB}?mode=rwc`,
        // Every test registers people: cheap password hashing keeps that fast. Never in production.
        LEDGER_AUTH__PASSWORD__MEMORY_KIB: '8',
        LEDGER_AUTH__PASSWORD__ITERATIONS: '1',
      },
      // The first run compiles the API.
      timeout: 600_000,
      reuseExistingServer: false,
    },
    {
      command: `pnpm exec nuxt dev --port ${WEB_PORT}`,
      url: `http://localhost:${WEB_PORT}`,
      env: { LEDGER_E2E: '1', LEDGER_API_URL: `http://127.0.0.1:${API_PORT}` },
      timeout: 180_000,
      reuseExistingServer: false,
    },
  ],
})

import { defineVitestProject } from '@nuxt/test-utils/config'
import { defineConfig } from 'vitest/config'

// Dates are read in the user's local calendar. A zone ahead of UTC makes a slip into UTC
// (`toISOString()`) show up as the previous day just after midnight.
process.env.TZ = 'Asia/Taipei'

export default defineConfig({
  test: {
    projects: [
      {
        // Plain functions: no Nuxt, no DOM, fast.
        test: {
          name: 'unit',
          include: ['test/unit/**/*.test.ts'],
          environment: 'node',
        },
      },
      // Components, with auto-imports and a Nuxt app around them.
      await defineVitestProject({
        test: {
          name: 'nuxt',
          include: ['test/nuxt/**/*.test.ts'],
          environment: 'nuxt',
          environmentOptions: { nuxt: { domEnvironment: 'happy-dom' } },
        },
      }),
    ],
  },
})

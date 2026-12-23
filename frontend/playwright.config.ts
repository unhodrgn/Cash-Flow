import { defineConfig } from '@playwright/test'

const databaseUrl =
  process.env.E2E_DATABASE_URL ?? 'postgres://cashflow:cashflow@127.0.0.1:5433/cashflow'
const appDatabaseUrl =
  process.env.E2E_APP_DATABASE_URL ??
  'postgres://cashflow_app:cashflow_app@127.0.0.1:5433/cashflow'
const apiPort = 18080
const webPort = 15173
const webOrigin = `http://localhost:${webPort}`

export default defineConfig({
  testDir: './e2e',
  timeout: 60_000,
  retries: 0,
  workers: 1,
  use: {
    baseURL: webOrigin,
    locale: 'en-US',
    timezoneId: 'Asia/Seoul',
    acceptDownloads: true,
    trace: 'retain-on-failure',
  },
  webServer: [
    {
      command: '../backend/target/debug/cashflow-api',
      url: `http://127.0.0.1:${apiPort}/api/v1/health`,
      reuseExistingServer: false,
      timeout: 30_000,
      env: {
        ...process.env,
        DATABASE_URL: databaseUrl,
        APP_DATABASE_URL: appDatabaseUrl,
        APP_BIND_ADDR: `127.0.0.1:${apiPort}`,
        APP_FRONTEND_ORIGIN: webOrigin,
        RUST_LOG: 'warn',
      },
    },
    {
      command: `pnpm exec vite --host localhost --port ${webPort} --strictPort`,
      url: `${webOrigin}/login`,
      reuseExistingServer: false,
      timeout: 30_000,
      env: {
        ...process.env,
        API_ORIGIN: `http://127.0.0.1:${apiPort}`,
      },
    },
  ],
})

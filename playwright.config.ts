import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: './tests',
  testMatch: '*.e2e.ts',
  workers: 1,
  timeout: 20000,
  use: { baseURL: 'http://127.0.0.1:1420', viewport: { width: 880, height: 640 }, channel: 'msedge' },
  webServer: { command: 'npm run dev', url: 'http://127.0.0.1:1420', reuseExistingServer: false },
})

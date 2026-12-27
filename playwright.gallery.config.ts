import { defineConfig } from '@playwright/test'
import config from './playwright.config'

export default defineConfig({
  ...config,
  testMatch: '*.gallery.ts',
  timeout: 90000,
  outputDir: 'test-results/gallery',
})

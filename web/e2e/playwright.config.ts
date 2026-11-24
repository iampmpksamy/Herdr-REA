import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  timeout: 120_000,
  workers: 1,
  reporter: [['list'], ['json', { outputFile: process.env.REA_PW_JSON ?? 'playwright-results.json' }]],
  use: { baseURL: process.env.REA_BASE ?? 'http://127.0.0.1:18788', viewport: { width: 1440, height: 900 } },
  projects: [
    { name: 'chrome', use: { browserName: 'chromium', channel: 'chrome' } },
    { name: 'firefox', use: { browserName: 'firefox' } },
    // Playwright's WebKit build: Safari's engine, not Safari itself (no macOS/iOS here).
    { name: 'webkit', use: { browserName: 'webkit' } },
  ],
});

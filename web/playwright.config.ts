import { defineConfig, devices } from '@playwright/test';

const PORT = 8410;
const SCREENS = { phone: 320, 'large-phone': 375, tablet: 768, laptop: 1280, desktop: 1920 };

export default defineConfig({
  testDir: 'e2e',
  forbidOnly: Boolean(process.env.CI),
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? [['github'], ['html', { open: 'never' }]] : 'list',
  use: { baseURL: `http://localhost:${PORT}`, trace: 'retain-on-failure' },
  webServer: {
    command: `node e2e/serve.mjs ${PORT}`,
    url: `http://localhost:${PORT}/api/health`,
    timeout: 600_000,
    gracefulShutdown: { signal: 'SIGTERM', timeout: 10_000 },
  },
  projects: [
    ...Object.entries(SCREENS).map(([name, width]) => ({
      name,
      testMatch: 'screens.spec.ts',
      use: { ...devices['Desktop Chrome'], viewport: { width, height: 900 }, hasTouch: width < 1000 },
    })),
    // These change shared notes and add blocks, so they run by themselves afterwards.
    {
      name: 'use',
      testMatch: 'use.spec.ts',
      fullyParallel: false,
      dependencies: Object.keys(SCREENS),
      use: { ...devices['Desktop Chrome'] },
    },
    { name: 'safari', testMatch: 'safari.spec.ts', dependencies: ['use'], use: { ...devices['iPhone SE'] } },
  ],
});

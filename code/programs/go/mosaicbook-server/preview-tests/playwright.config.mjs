import { defineConfig } from '@playwright/test';
import { fileURLToPath } from 'node:url';

const localURL = 'http://127.0.0.1:7338';
const baseURL = process.env.MOSAICBOOK_URL || localURL;

export default defineConfig({
  testDir: '.',
  testMatch: '*.spec.mjs',
  timeout: 15_000,
  workers: 1,
  use: {
    baseURL,
    browserName: 'chromium',
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  webServer: process.env.MOSAICBOOK_URL ? undefined : {
    command: 'go run . --port 7338 --root ../../../packages/mosaic --compiler "$MOSAICBOOK_COMPILER"',
    cwd: fileURLToPath(new URL('..', import.meta.url)),
    env: { MOSAICBOOK_COMPILER: process.env.MOSAICBOOK_COMPILER || 'mosaic-compile' },
    url: localURL,
    reuseExistingServer: false,
    timeout: 90_000,
  },
});

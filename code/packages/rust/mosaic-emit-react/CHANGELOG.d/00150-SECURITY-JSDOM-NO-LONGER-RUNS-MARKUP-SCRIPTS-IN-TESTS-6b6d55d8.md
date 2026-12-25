## Security: jsdom no longer runs markup scripts in tests

- Emitted `vite.config.ts` sets
  `test.environmentOptions.jsdom.runScripts` to `"outside-only"`. The emitted
  `npm test` runs `vitest --environment jsdom`, whose default is
  `"dangerously"`: markup scripts and `on*` handlers would run in a DOM that is
  not a sandbox. The file also gains `/// <reference types="vitest/config" />`
  so `tsc` accepts the `test` key.


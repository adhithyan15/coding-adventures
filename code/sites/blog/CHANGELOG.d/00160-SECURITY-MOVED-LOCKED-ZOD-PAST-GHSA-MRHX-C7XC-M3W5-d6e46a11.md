- **Security:** the lockfile now resolves `zod` 4.6.7 (was 3.25.76), clearing
  GHSA-mrhx-c7xc-m3w5 (memory exhaustion in `zod <4.6.6`, #24164). It arrived
  through `lighthouse` -> `puppeteer-core` -> `chromium-bidi`, all dev-only.
  `puppeteer-core` moves 25.12.0 -> 25.13.0 (the first release whose
  `chromium-bidi` requires `zod ^4.6.5`), with `chromium-bidi` 157.0.8090-0,
  `@puppeteer/browsers` 3.2.4, `webdriver-bidi-protocol` 1.0.1 and a nested
  `devtools-protocol` 0.0.1696802. `package.json` is unchanged.

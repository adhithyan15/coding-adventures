- `@playwright/test` 1.64.0 (exact-pinned, already on the npm allowlist and used
  by visicalc release tests) as the browser driver: `chromium.launch` with
  `executablePath: CHROME_PATH` and Chrome's sandbox kept on (`chromiumSandbox`
  true unless running as root). No new npm dependency name, so the allowlist is
  unchanged (an earlier revision used `puppeteer-core`, which the policy rejects).

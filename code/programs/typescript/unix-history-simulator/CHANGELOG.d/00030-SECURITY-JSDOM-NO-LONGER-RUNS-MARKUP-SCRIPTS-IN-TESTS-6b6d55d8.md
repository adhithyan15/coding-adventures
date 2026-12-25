## Security: jsdom no longer runs markup scripts in tests

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. `tests/browser.test.ts` now asks for `"outside-only"` through an
  environment pragma, and carries a negative control. Test-only; no dependency
  or lockfile change.


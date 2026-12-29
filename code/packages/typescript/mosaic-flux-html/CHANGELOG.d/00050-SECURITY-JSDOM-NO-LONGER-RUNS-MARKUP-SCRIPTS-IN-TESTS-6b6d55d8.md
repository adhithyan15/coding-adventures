## Security: jsdom no longer runs markup scripts in tests

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.
- Added `tests/jsdom-scripts-off.test.ts`, a negative control that fails under
  vitest's default.


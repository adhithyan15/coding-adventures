## Security: jsdom no longer runs markup scripts in tests

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.
- `scripts/webcomponent-typography.test.mjs` still uses `"dangerously"`: the
  emitted custom element wires its buttons with inline `onclick` attributes.
  A comment there records why.


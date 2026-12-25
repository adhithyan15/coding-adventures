## Security: jsdom no longer runs markup scripts in tests

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.
- `__tests__/webcomponent-host.test.ts` alone keeps `"dangerously"`, through a
  file pragma: the emitted TaskApp custom element wires its controls with inline
  `on*` attributes.


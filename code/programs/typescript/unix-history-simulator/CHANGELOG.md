# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. `tests/browser.test.ts` now asks for `"outside-only"` through an
  environment pragma, and carries a negative control. Test-only; no dependency
  or lockfile change.

## Unreleased

### Security

- `jsdom` `^31.1.0` (was `^25.0.1`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

- Deploy to GitHub Pages at `/coding-adventures/unix-history/` via
  `.github/workflows/deploy-unix-history.yml` (PRs build and test only).
- Add `vite.config.ts` with `base: "./"` so the built artifact is relocatable,
  and verify the built `dist/` in CI with `code/scripts/verify_relocatable_bundle.py`.
- Add selectable live D07 four-stage and classic five-stage register-only Core views.
- Display selected D05/D07 live Core stage names and layout descriptions accurately.
- Load either canonical HOS03 profile trace and replay only its declared input
  transition budget, with the fixture's expected state and effects checked by
  the browser tests.
- Compose the existing Unix file-read session with live synthetic OS profiles
  and stateful RV32I board controls, keeping their transitions independent.
- Add an optional bounded live Core-cycle view over the shared D05 RV32I input;
  preserve the existing instruction-mode default and show native stage,
  retirement, stall, flush, and bypass observations.
- Declare all local package prerequisites for standalone builds on Unix and Windows.

## 0.1.0

- Add a browser console that steps through a First Edition Unix-inspired file read.
- Render the reusable TypeScript simulator's console and syscall trace.

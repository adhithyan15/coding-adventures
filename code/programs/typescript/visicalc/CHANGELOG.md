# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.
- `scripts/webcomponent-typography.test.mjs` still uses `"dangerously"`: the
  emitted custom element wires its buttons with inline `onclick` attributes.
  A comment there records why.

## 2026-12-25

- **Security:** `jsdom` `^31.1.0` (was `^26.1.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

## 2026-09-20

- Prevent programmatic selection reveal and intermediate row-window geometry from feeding back into native table scrolling (#15753).

## 2026-09-20

- Name inline cell editors through the shared grid editor-label slot and the Rust-selected absolute cell address (#15752).

## 2026-09-12

- Forward preferred or explicit text scale to the Rust host without recreating the workbook on live scale changes. Verify startup and edit preservation at 100%, 150% and 200%. Native typography projection and visual acceptance remain tracked separately.

## 2026-09-08

- Guide new workbooks with shared Mosaic content. Keep the same grid mounted
  as the first cell is committed or the last cell is cleared, in both themes.

- Expose the workbook and startup titles as semantic level-two headings through
  Mosaic's shared React emitter; retain their authored typography and spacing.

- Replace plain startup messages with the generated Mosaic loading/error screen.
  Retry failed loads, dispose abandoned instances, and focus the recovered workbook.

- Query the rendered cell matrix once per presentation-fixture step, preserving
  every assertion while avoiding repeated whole-grid scans on Windows CI.

- Wire generated Open/Save buttons to Mosaic's shared protocol-2 file executor.
  Add real-WASM file-byte round-trip, cancellation, malformed-file and unsupported
  browser tests. Keep status and error presentation in the shared Mosaic root.

## 2026-09-05

- Share the budget seed and versioned presentation fixture under the Mosaic
  sources. Replay 16 edit/navigation steps through generated controls and the
  real Rust/WASM engine; check stored source, computed values and visible slots
  after each step. Production builds now type-check the interaction tests too.
- Keep keyboard selection and inline commits inside the rendered row slice;
  translate generated Grid clicks back to absolute workbook rows and clamp
  selection/scroll bounds. Add three regression cases with the real engine.
  Physical scrolling and responsive viewport sizing remain tracked in #14277.
- Direct formula-bar changes now start an edit session, so Enter writes to the
  spreadsheet engine and Escape restores the prior source. Text-input arrow keys
  no longer navigate the grid.
- Added four generated-control regressions using the real Rust/WASM engine and
  a Linux/Windows CI workflow running both tests and the production build.
- Started the Mosaic reference-application backlog in GitHub issue #14267.
- Commit the dependency lockfile and use `npm ci` in CI so Node type metadata
  and the resolved dependencies agree on clean runners.

## Root Mosaic application

- Replace the React reducer and legacy engine bundle with the Rust MosaicApp lifecycle.
- Generate both root themes and replay existing interaction coverage through real WASM.

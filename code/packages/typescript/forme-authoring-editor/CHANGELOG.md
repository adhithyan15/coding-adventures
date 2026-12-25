# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.

## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

- Use a multiline Fence info field and preserve unchanged canonical metadata/payload despite browser newline normalization. Keep no payload distinct from one or more blank payload lines.
- Recognizes and edits existing fenced blocks using the complete Fence info field. Saving recomputes the name token and preserves the discriminator and empty payload; default new code-block creation remains unchanged.

All notable changes to this package will be documented in this file.

## Unreleased

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

### Fixed

- Await React's documented focus-restoration effect in the document lifecycle
  regression so slower macOS CI hosts do not race the assertion against it.

## [0.1.0] - 2026-10-03

### Added

- Added the controlled React editor for site settings, document lifecycle,
  persistent undo/redo, and all eight default Content IR block forms.
- Added immutable insert, replace, reorder, and remove helpers that compose the
  authoring core's complete-body command.
- Added keyboard-complete controls, deterministic focus restoration, busy
  state, polite status, bounded failure alerts, and visible focus styling.
- Added exact-key declarative plugin slots and a frozen least-authority bridge
  request rather than accepting same-realm plugin JSX or callbacks.
- Added pre-allocation list/table limits, synchronous action exclusion, private
  deep-frozen plugin snapshots, bidi-safe attributed labels, bounded plugin
  deadlines, unmount cancellation, and nearest-survivor focus restoration.
- Added browser, hostile-input, persistence-failure, plugin-boundary, and
  structural-edit coverage above the FM09 thresholds.

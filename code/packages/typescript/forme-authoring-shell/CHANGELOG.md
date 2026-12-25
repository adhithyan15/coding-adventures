# Changelog

All notable changes to `@coding-adventures/forme-authoring-shell` are recorded
here.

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

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

## 0.1.0 — 2026-10-04

### Added

- Added the capability-free FM09 first-run React shell over the existing
  authoring core, editor, exact preview, and reviewed publication boundaries.
- Added bounded host and workspace admission, closed theme and target review,
  loopback-only preview URLs, fixed failure messages, and explicit two-step
  publication confirmation.
- Added abortable loading and creation plus one shared idempotent workspace
  retirement boundary, including late completion after unmount.
- Hardened every host call behind a Promise boundary, admitted one action
  synchronously, isolated raw sessions behind a validated snapshot facade, and
  validated preview/publication attribution before rendering results.
- Validated canonical base64 SHA-256 publication identities with the authoring
  core's shared validator and permanently poisoned the mounted shell after an
  indeterminate, malformed, or rejected publisher settlement rather than
  exposing an unsafe publication retry.
- Made one captured workspace-level disposal method authoritative for failed
  admission, replacement, and unmount, serialized the complete open/create,
  admission, and stale-retirement lifecycle on a persistent producer chain,
  and kept poison sticky across rapid host changes after missing, failed, or
  stale retirement.
- Poisoned the workspace after a committed session mutation cannot be safely
  resnapshotted, preventing a stale facade from reporting unsaved state or
  accepting later mutations before reload.
- Snapshotted array length from one own data descriptor before bounded
  iteration so proxy-controlled reads cannot expand admission work.
- Added adversarial browser lifecycle tests for synchronous throws, sparse and
  trapped descriptors, changing getters, hostile result data, duplicate
  actions, real publisher integration, serialized replacement, and stale
  retirement while retaining the FM09 coverage thresholds.

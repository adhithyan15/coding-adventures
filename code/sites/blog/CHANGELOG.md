# Changelog

All notable changes to the blog site package (and its browser-quality harness)
are recorded here.

## [Unreleased]

### Changed

- `products-quality-targets.ts`: the `factory-now-building` byte ceiling is 64 KiB
  instead of 48 KiB. The page is generated from the last 14 days of main and
  the live open-PR list, and its lists are capped by item count, not by bytes.
  Ordinary activity took it from about 47 KB to 51 KB in one day, which failed
  every products PR (#21106, #21088, #21014). The text and selector checks are
  unchanged.

### Added

- PF02a negative-control fixtures recreated and committed
  (`fixtures/responsive/*/dist/*.html`, plus regenerated `manifest.json` hashes).
  They had been silently git-ignored by the blog's `dist/` rule and were lost;
  `.gitignore` now negates `!fixtures/responsive/*/dist/`. The deploy-blog,
  deploy-products and deploy-root workflows now run
  `responsive-audit.fixtures.test.ts` with the pinned Chrome before the gate, so
  the controls are no longer skipped (NOT_RUN) in CI. Includes the earlier
  Windows path fix (2350e23665f) for fixture directory resolution.
- PF02a responsive geometry gate ([spec](../../specs/PF02a-responsive-geometry-gate.md),
  first slice of PF02, #21037): `responsive-audit-core.ts` (pure route inventory
  with sha256 per page, Forme deploy-manifest reconciliation, the single
  `FINDING_POLICY` blocking table, `PASS`/`FAIL`/`INCOMPLETE` verdict, bounds,
  size-bounded report), `responsive-probe.ts` (in-page measurement, including
  attribution of overflow to elements and text runs, clipped content, scroll
  regions, rendered text size, viewport meta, missing stylesheets, image
  distortion) and `responsive-audit.ts` (Playwright boundary that serves only
  audited files, aborts and records every other request, runs JavaScript-disabled
  at 320/360/390/768/1280 px, writes a JSON report). Run with
  `npm run quality:responsive`.
- Blocking CI wiring: `deploy-products.yml`, `deploy-blog.yml` and `deploy-root.yml`
  run `npm run quality:responsive` against each built site (pinned Chrome for
  Testing 154.0.8037.92) before the deploy plan and upload the JSON report as
  `pf02a-responsive-report-<site>`.
- Negative-control fixtures under `fixtures/responsive/` and
  `responsive-audit.fixtures.test.ts`, which runs the real audit over them (needs
  `CHROME_PATH`; otherwise reported as skipped, not passed).
- Unit tests for the pure core and for the run loop with a fake host and browser.
- `@playwright/test` 1.64.0 (exact-pinned, already on the npm allowlist and used
  by visicalc release tests) as the browser driver: `chromium.launch` with
  `executablePath: CHROME_PATH` and Chrome's sandbox kept on (`chromiumSandbox`
  true unless running as root). No new npm dependency name, so the allowlist is
  unchanged (an earlier revision used `puppeteer-core`, which the policy rejects).
- Not yet run, and reported as `NOT_RUN` in every report: dark theme, landscape,
  200% text zoom, 400% reflow, keyboard/touch interaction, print, forced colors.
  No CI step is wired yet; the spec says where it belongs.

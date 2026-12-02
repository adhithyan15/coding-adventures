# Changelog

All notable changes to the products site are recorded here.

## [Unreleased]

### Fixed

- The claims lint finds git on Windows even when the build's PATH lacks it.
  It tries Git for Windows' standard install locations, and otherwise fails
  loudly; it never falls back to the filesystem. The products tests failed on
  the Windows build with `spawnSync git ENOENT`.
- `products.test.ts` derives the repository root with `fileURLToPath`; on
  Windows `URL.pathname` produced `D:\D:\a\...`.
- `package-lock.json` regenerated with npm 11.13.0, the version CI installs. The
  npm 10 lockfile lacked esbuild's platform package entries, so CI's `npm ci`
  refused it and the site failed on Linux and Windows without any output.
- `BUILD` and `BUILD_windows` run `npm ci --no-audit --no-fund` instead of
  `npm ci --silent`, so an install failure prints its reason.

### Added

- Initial Forme site (PF00 PF-010): `.product` model and strict validator, claims
  lint, catalog grouped by the seven product lines, one page per product, and
  seed pages for `build-tool`, `kiln` and `lattice`.
- `verify.ts` build verification (report, sha256 manifest against on-disk bytes,
  a route for every data file) and a byte-identical two-clean-builds test.
- `deploy.github-pages.json` target config; deployed by
  `.github/workflows/deploy-products.yml`.

- Pages for `nib`, `nibble-4`, `board-vm`, `adjudication`, `chief-of-staff` and `database`; tests and BUILD checks now follow `data/*.product` rather than a fixed list of three.

### Changed

- Forme page: the "Cross-backend" evidence row is re-badged "Tested" (the badge means the language execution matrix, not output formats) and points at the terminal renderer's tests.
- Claims lint path check now asks git (`git ls-tree` at HEAD) instead of the filesystem, so sparse and full checkouts agree; a TODO points at the canonical `code/scripts/portfolio_claims_lint.py` (PR #20596) that should replace `claims.ts` once on main.
- Publishes a sanitised build report (`/products/build-report.json` and `/products/build-report/`: stage list, sha256 of every page, content id; no timings, paths or machine data, so builds stay byte-identical). Emitted by the render stage because the deploy input is written before `verify.ts` runs; `verify.ts` checks it against the real report and the bytes on disk. Every page footer now links it.
- Web-quality gate (PF00 §5.4 #1): `npm run quality:products` in `code/sites/blog` reuses the FM-B070 Lighthouse harness (median of five, accessibility 1.00, performance >= 0.95, byte ceilings, no-JS check, strict CSP) on the catalog and a product page; wired into `deploy-products.yml` on Linux with the reviewed Chrome pin. The harness now serves directory routes (`/x/`) as `x/index.html`.
- Registered the site in the build-tool language source-input registry (`typescript-products-site-authored-inputs`), fixing `HASH_PACKAGE_FAILED "unknown/products"`; `products.test.ts` fails with instructions when a `.product` file is not registered.
- Route preservation (PF-011): `preserved-routes.txt` + `route-preservation.ts`. The deploy dry-run plan must touch only `products/` (no updates or deletes elsewhere, 0 deletes, 0 failures) and, after a real deploy, `deploy-products.yml` `curl -sfI`s every preserved route and fails on any non-2xx.

### Notes

- `build-tool` is `Ready`, not the `Live` that PF00 §2.2 lists: it runs all of
  this repository's CI, but there is no tagged release or deployed page, and the
  claims lint requires `Live` to be backed by a deployed route. PF00 §2.2 allows
  a product-page PR to lower a status.

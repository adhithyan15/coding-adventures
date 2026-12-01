# Changelog

All notable changes to the products site are recorded here.

## [Unreleased]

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

### Notes

- `build-tool` is `Ready`, not the `Live` that PF00 §2.2 lists: it runs all of
  this repository's CI, but there is no tagged release or deployed page, and the
  claims lint requires `Live` to be backed by a deployed route. PF00 §2.2 allows
  a product-page PR to lower a status.

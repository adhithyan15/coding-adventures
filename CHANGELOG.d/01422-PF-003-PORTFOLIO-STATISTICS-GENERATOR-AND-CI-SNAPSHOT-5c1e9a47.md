### Added

- **PF-003: portfolio statistics generator and CI time-series snapshot.**

Adds `code/scripts/portfolio_stats.py`, which counts packages, programs,
language lanes, BUILD files, specs, grammar families, lesson shards,
`required_capabilities.json` files, the Rust crate dependency ladder and a
monthly growth series from `git ls-tree` (so it is correct in sparse checkouts),
and writes `code/sites/data/portfolio-stats.json`. `--check` recomputes at the
commit recorded in the file and fails on any difference; it runs in the
`contracts` CI job. Also commits `code/sites/data/ci-time-series.json`, a
measured p50/p90 snapshot of pull-request CI minutes, with a `--refresh-ci`
mode that uses `gh api` and is never run in CI. Tests: 30, 99% coverage.

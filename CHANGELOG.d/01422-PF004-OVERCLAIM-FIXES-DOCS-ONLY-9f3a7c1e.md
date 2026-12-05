### PF-004: docs-only overclaim fixes

- FM00 header now says long-range vision with implemented FM01-FM09 contracts
  (evidence: FM00-forme-completion-roadmap.md, 76 of 76 items done).
- LANG-PLATFORM-MATRIX: fifteen wired languages (`lang-aot/src/lib.rs`
  `Language`), dated 2026-11-30; full unfiltered matrix is not in normal CI (VM-025).
- VER00 section 1: marked as target policy, not yet enforced.
- VOS00: status reflects the nine `vos-*` crates; no OS boots yet.
- ct-compare README: `proved` always qualified with rung R0, trivial-miter DRAT
  certificate and 53 assumptions (`assurance_report.json`).
- Logic gates: LG01/LG02 and the Rust README say tested, not verified; Rust
  report is `report-only` (`BUILD` lines 92-94, `--allow-unverified`).
- v8-test262 / V8C01: a parse-level gate (83,741 of 102,955 per
  `expected/parse.txt`), the engine is not built.

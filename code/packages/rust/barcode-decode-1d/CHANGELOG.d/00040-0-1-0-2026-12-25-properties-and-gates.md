## 0.1.0 — 2026-12-25 — invariants and gates

### Added

- Numbered invariants P1 to P5; P2 to P5 in `tests/properties.rs`, each with a
  mutant that must fail.
- An end-to-end test that a spent step budget gives `WorkLimitExceeded` and
  that the next frame reads.
- A 95% line-coverage gate on Linux, package metadata, and a verification
  status table that says what is not proved.

### Changed

- Specification wording: the 80-character cap counts symbol characters, the
  threshold variants include smoothing, and the step budget is a backstop.

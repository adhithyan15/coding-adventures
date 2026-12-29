## [Unreleased] - CI-S16 transition: evidence drift test

- `tests/evidence.rs` ignores the single panic-hook line when comparing the
  `ct-compare` harness, matching `gen_evidence --check` and `v0_compat`.


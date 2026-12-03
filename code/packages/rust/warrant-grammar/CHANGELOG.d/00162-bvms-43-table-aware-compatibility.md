# Unreleased — BVMS-43 table-aware repository compatibility

- `tests/v0_compat.rs` now loads each bound Warrant document's declared TFV
  tables and uses the existing table-aware generator for its byte comparison.
  It verifies package copies through the bounded, symlink-refusing fixture
  reader and exercises missing, corrupted, linked, and over-limit copy
  controls. Existing v0 hashes and generated harnesses remain pinned.

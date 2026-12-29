## [Unreleased] - UI97 parity corpus case names

### Changed

- `tests/ui97_parity.rs` pins every corpus case by name and by outcome
  (accepted or refused), so a same-count rename fails.
- It also pins a 64-bit FNV-1a digest of the whole fixture (CRLF read as LF).
  A case whose body is swapped for another's, which keeps every name, outcome
  and count, now fails too. The digest is std-only, so the crate gains no
  dependency, and is meant to catch accidental edits, not forgeries.

# Changelog

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased
- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

### Changed

- **WD-HARN1c: negative controls run through the shared checker.** Both sabotage lines in
  `BUILD` and `BUILD_windows` now call `code/scripts/warrant_negctl.py -- cargo test ...` instead of a
  `grep`/`findstr` pipe. Every fault, filter and cargo argument is unchanged and in the same
  order. The checker also requires a non-zero exit, exactly one TAP plan, test points numbered
  `1..N` and no `Bail out!`, and prints the captured output when a control fails (the Windows
  lines printed nothing). Each BUILD file declares `# needs-toolchain: python`. No source,
  test or evidence change.

## 0.2.0 — 2026-11-14

### Added
- `clamp_scalar` is public (RFC 7748 section 5, `decodeScalar25519`); it was a
  private helper.  `x25519` still clamps its scalar itself.
- Warrant pilot of fixed-length byte arrays (VER04j section 14.4):
  `code/specs/x25519.warrant` (RFC 7748 known answers, the clamp as a
  `Bytes<32> -> Bytes<32>` claim), `evidence.bindings`, the generated
  `tests/generated/warrant_evidence.rs` and its `tests/warrant_evidence.rs` shim.
  A pilot of the generator path, not an adoption: no report, no secret labels.
- Dev-dependencies `coding_adventures_test_bootstrap` and `coding_adventures_sha256`
  for the generated harness.

## 0.1.0 — 2026-04-12

### Added
- Initial implementation of X25519 (RFC 7748)
- Field arithmetic over GF(2^255 - 19) using radix-2^51 limbs
- Montgomery ladder with constant-time conditional swap
- Optimized squaring with doubled cross-terms
- Fermat inversion via addition chain
- `x25519()` — core scalar multiplication
- `x25519_base()` — multiplication by base point u=9
- `generate_keypair()` — public key derivation
- Full test suite with RFC 7748 test vectors
- Iterated test (1 and 1000 iterations)

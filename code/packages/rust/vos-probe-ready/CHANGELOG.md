# Changelog

All notable changes to this package are documented here.

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now declare the python toolchain and run
  the monkey-patch policy scoped to this package; its CI-S16
  allowlist entry is deleted. Verdicts and TAP output are unchanged.

## [0.1.0] - Unreleased
- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

### Added (VOS-028b)

- The probe fixture: `insert8`, `insert10`, `pick8`; the Warrant document
  `code/specs/vos-probe-ready.warrant` with five exhaustive claims (binder products 256,
  65,536, 65,536, 262,144 and 393,216) and four examples; the generated harness; behaviour
  tests. Every negative control is a real one (`shift-mask`), so no control is a known failure.

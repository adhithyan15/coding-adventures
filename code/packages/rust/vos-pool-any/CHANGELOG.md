# Changelog

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased

- Regenerate the test harness from the current Warrant evidence generator so its
  Windows observer-worker retirement path matches the generator. This changes no
  Warrant inputs, accepted evidence manifests, or native implementation code;
  no acceptance evidence was replayed.

- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

## 0.1.0

- Add the evidence-only full-byte any-tier implementation of `vos-pool-contract`.
- Add independent Boolean-array behavior tests and generated Warrant evidence.
- Add shape, capability, coverage, and build-tool selection metadata.

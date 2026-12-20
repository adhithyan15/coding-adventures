# Changelog

## Unreleased

- Remove the silent `std::panic::set_hook` line from the generated
  evidence harness (CI-S16 package-level return, issue #21974). Both
  BUILD fronts now run the monkey-patch policy scoped to this
  package, and its CI-S16 allowlist entry is deleted. Verdicts and
  TAP output are unchanged.

## 0.1.0

- Add the canonical eight-id bitmap implementation of `vos-pool-contract`.
- Add independent public-trait behavior tests and generated Warrant evidence.
- Add package shape, capability, coverage, and build-tool selection metadata.
- Refresh the generated Warrant test harness to inherit the current shared observer-retirement producer; the bitmap source, Warrant spec, bindings, and accepted evidence remain unchanged.
- Regenerate the Warrant harness so an output I/O failure is reported after the complete TAP stream.

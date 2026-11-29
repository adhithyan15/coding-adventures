## [Unreleased]

### Added

- PIF-007b.2a: add the default-off `pif-test-observer` feature for observing borrowed declaration and inductive-block arguments immediately before the reader's real kernel calls. The observer has no gate state or result authority; bounded direct tests cover accepted and rejected calls, pre-dispatch refusal, retained error prefixes, unsupported records, and ordinary/observed verdict equivalence. This is not grammar-differential or PIF-007 evidence.

## Unreleased

- Added `tests/error_paths.test.ts` and `tests/types_standalone.test.ts` covering previously unexercised error and edge paths (resource-budget guards in the text, portable-text and JSON parsers; builder section/motif/meter helpers; `TextScore`/`PortableScore` constructor budgets; render duration and sample-budget guards; `mixPcmSamples` overflow checks; validation scanners; fail-fast serializer stubs). Line coverage rises from 94.98% (Windows) to about 99.6%, giving the 95% gate real headroom. Threshold unchanged; no source behaviour changed.


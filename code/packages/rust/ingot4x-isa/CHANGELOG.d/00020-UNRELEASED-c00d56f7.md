## Unreleased

### Fixed

- The fuzz replay (`INGOT4X_FUZZ_CASE`) accepts a case that ends on a checked refusal (an
  undefined byte or a `0xFFF` two-byte refusal) without an agreed step; it still refuses a case
  with no checked work. Module docs and README updated to match (#21601).


# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzAssembleSortedInternalKeysRoundTrip` 80000x. Under Go 1.26.1 a
  `-fuzztime` duration that expires can fail the run with `context deadline
  exceeded` and no failing input. A failing input still fails the build.
- Add bounded in-memory SSTable assembly from an ordered pull source, including
  data blocks, trailers, a filter-free empty metaindex, index, and footer.
- Preserve all versions/tombstones and withhold partial bytes on every refusal.

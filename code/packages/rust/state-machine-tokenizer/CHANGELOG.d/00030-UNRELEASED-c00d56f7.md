## Unreleased

### Changed

- **Breaking for trace readers (#23015, CWE-770):** tracing is now opt-in.
  `Tokenizer::new` records nothing, so `trace()` is empty unless the tokenizer
  was built with `with_tracing()` or `with_trace_capacity(n)`. Before this,
  1 MiB of input retained about 322 MiB of heap; it now retains the 1 MiB of
  text. The wrapped engine's own step trace is switched off too.

### Added

- `with_tracing`, `with_trace_capacity`, `discarded_trace_entries` and
  `DEFAULT_TRACE_CAPACITY` (65,536). An enabled trace keeps only the most
  recent entries.


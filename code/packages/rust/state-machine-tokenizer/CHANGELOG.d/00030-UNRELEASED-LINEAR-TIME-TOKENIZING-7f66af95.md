## Unreleased linear-time tokenizing

### Changed

- **Performance (#23619).** The machine is compiled once into a per-state
  dispatch table and parsed actions, replacing a scan of the whole transition
  list and string matching of effect names on every character. A step no longer
  allocates. Self-looping copy transitions consume a run at once. On four HTML
  pages of 130 to 540 KB, throughput rose from 0.6-0.85 MB/s to 23-83 MB/s.
- **Behaviour change (CWE-770, #23015).** Tracing is off by default. Call
  `with_trace(max_entries)` or `set_trace_limit` to record transitions;
  `trace_dropped` counts those past the cap. Tokens, positions, diagnostics
  and errors are unchanged, which differential tests against the previous
  runtime check.

### Added

- `WorkMeter`, `NoMeter`, `Tokenizer::with_meter` and `Tokenizer::meter`.
  `Tokenizer` is now generic over the meter, with `NoMeter` as the default.
- BR10 no-panic and numeric lint sets, `#![forbid(unsafe_code)]`, `cwe_`
  exploit tests and `code/specs/state-machine-tokenizer.hardening.json`.
- `WorkMeter` fault tests, and an `explore` differential target that takes
  seeds on its command line.

### Fixed

- Clearing the duplicate-attribute index after a tag with very many attributes
  cost time proportional to its capacity on every later tag (CWE-407).
- A seeded start tag with repeated attribute names rebuilt that index at every
  commit (CWE-407).


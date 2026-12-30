# Changelog — iir-int-oracle

## Unreleased

### Added

- Initial oracle: `Op` (8 ops), `Width` (5 widths), `Outcome`, total
  panic-free `eval` derived from `code/specs/iir-int-ops.warrant`.
- Corpus: boundary layer (every op x every width x boundary cross product)
  plus the exhaustive `u8` layer (65,536+ cells per binary op).
- Test doubles: `FakeVm` and trace-recording `FakeBackend`.
- `EngineAdapter` + `check_engine` differential runner; unmappable engine
  errors are mismatches, never coerced.

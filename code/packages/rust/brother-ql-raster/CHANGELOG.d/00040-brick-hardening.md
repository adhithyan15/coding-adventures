### Changed

- **Breaking:** `Ql800::new(ModelLimits)` replaces `Ql800::default()`; `QlGate`
  has a `model` field and its validator is `QlCheck`; `MIN_LINES` and
  `MAX_LINES` are gone (take them from `ModelLimits`).
- A job's feed margin is the medium's; an unknown one is refused.
- `expectations` claims no loaded width. `QlGate` checks the raster line count.
- Pages times copies above the model's cap are refused before a byte.

### Fixed

- A failed encoder stays failed (DI-P6). It carried on before, and could resume
  past a lost row.
- A page with rows left over, or a job whose page count changed, is refused
  rather than cut short.

### Added

- Properties QL-P1 to QL-P13, LG-P3, DI-P2 and DI-P5 with `cfg(test)`-only
  defects; a faulty-printer and faulty-source matrix; a build gate for the
  defects; a `thumbv7em` build.

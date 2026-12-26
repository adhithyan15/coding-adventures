### Added

- The dialect passes the PRN03 conformance kit.
- Encoder fuzzing raised to 10,000 cases with heap and step budgets; every
  16-bit error value is tried.

### Fixed

- A status reply from another model (not `0x38`) was accepted; it is now
  reported as `ModelMatch::Other`.
- `capabilities` said the top offset is 35 dots whatever `feed_margin_dots`
  was.

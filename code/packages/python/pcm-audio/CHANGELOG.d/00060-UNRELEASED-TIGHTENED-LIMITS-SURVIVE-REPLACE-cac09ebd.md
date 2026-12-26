## Unreleased — tightened limits survive replace

### Changed

- `PCMBuffer.max_samples` is stored (outside repr and equality), so `dataclasses.replace()` keeps it.


## Unreleased - 2026-12-26 (CLR: integers ignore the host culture, #23323)

* `tests/clr_raw_stdio.rs` now runs integer input, output and the entry result
  under `sv_SE`, `ar_SA` and `he_IL`. A probe program first asserts that .NET
  took the culture, so a host without ICU fails instead of passing vacuously.

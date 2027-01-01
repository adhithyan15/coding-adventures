## Unreleased — rules among feature bits, the call table, and set helpers

- `FeatureSet::first_broken_rule(watchdog_latch)` and `FeatureRule`: the one
  definition of BVM22's three rules among bits.
- `CALL_FEATURES`, the `(call id, Feature)` pairs, generated with
  `call_feature` from one table.
- `FeatureSet::EMPTY`, `Default`, `with` and `features`; `Feature::from_bit`,
  `from_name` and `mask`; `Feature` is `Ord` and `Hash`.
- `FeatureSetError` implements `Display` and `core::error::Error`.
- BVM22's sentence that `FeatureSet`'s only constructor is hidden is updated
  to match: `EMPTY`, `Default` and `with` are public.

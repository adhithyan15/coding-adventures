## 0.2.0: one accessible-name rule

- Names are now judged by `mosaic_semantics::check_accessible_name`; the
  copied rule (`src/names.rs`) and mark table (`src/marks.rs`) are gone.
- Behaviour change: a name may now end in ZWNJ or ZWJ. Leading, trailing and
  doubled spaces, private use, long mark runs and more are now refused.

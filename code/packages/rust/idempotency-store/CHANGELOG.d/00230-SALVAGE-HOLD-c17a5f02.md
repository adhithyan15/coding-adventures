### Fixed

- After a torn or salvaged log, absent keys no longer answer `Fresh`. `open`
  records `Op::Hold` first, and they answer the new `Begin::Held` until a
  person calls `Store::clear_salvage_hold` (IDM00, ID-P9). Adds `held()` and
  `IdemError::Held`.

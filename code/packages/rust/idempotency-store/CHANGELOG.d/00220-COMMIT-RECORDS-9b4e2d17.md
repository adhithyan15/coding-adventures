### Fixed

- Rot in the last record could turn an acknowledged key `Fresh` again. A new
  entry is now followed by an `Op::Commit` record, `Fresh` is returned only
  after it, and `open` commits an entry it finds uncommitted (IDM00, ID-P8).

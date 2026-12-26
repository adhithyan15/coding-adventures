## Unreleased — #22843: in-place rewrite and an instruction-cache regression test

- `unsafe CodePage::rewrite` replaces the code in an existing page, through the
  same write-then-flush path as `new`; new `LoaderError::DoesNotFit`.
- `tests/icache_rewrite.rs` runs, overwrites and reruns code on Apple Silicon,
  and is reported ignored elsewhere.
- Added a `BUILD` file, so CI now runs this crate's tests.


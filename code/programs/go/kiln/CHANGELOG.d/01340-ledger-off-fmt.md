# internal/ledger no longer uses fmt

`internal/ledger` no longer imports `fmt` (KILN18 §3.5.1, issue #21842).
Its entry (65 references) leaves `fmtBaseline`.

- **What moved where.** The record and manifest validators, the segment
  readers and writers, the store's errors, the merge's errors, and the
  manifest drop reasons are now built in the new
  `internal/ledger/messages.go`.
- **How the bytes stay the same.** The words are constants. Values go in
  with `strconv`, `Duration.String()`, `time.Format` and `+`.
  - Each builder takes exactly the types its call site passes (`int`,
    `int64`, `uint64`, `rune`), so the compiler checks that each number is
    written the way its old verb wrote it.
  - Segment names (`%0*d`) and control characters (`U+%04X`) use a small
    `zeroPad` helper that pads and never shortens.
- **Wrapped errors.** Both `%w` shapes the package used, `prefix: %w` and
  `%w: detail` (`ErrManifestTooLarge`, `errOverCap`), now use one
  `wrapped` type, which is what `fmt.Errorf` builds for a single `%w`. Its
  text is fixed when the error is made, and it unwraps to exactly the one
  error `%w` named. `errOverCapCause` (was `%w: %v`) still unwraps only to
  `errOverCap`.
- **The checks.**
  - `TestMessagesMatchTheFmtOutput` keeps every old fmt call and checks
    each builder over extreme ints, `int64` and `uint64` values (including
    past `maxSeq`), times in UTC and odd offsets, durations, runes across
    the control and format ranges, and strings where `%q` could differ.
  - `TestWrappedUnwrapsLikeFmt` compares `errors.Unwrap` and `errors.Is`
    with fmt's errors.
  - `TestZeroPad` pins the padding.
- **Negative controls, both caught:**
  - a changed constant fails 146 byte checks;
  - a `fmt.Errorf` put back in `store.go` fails `TestFmtRatchet`.

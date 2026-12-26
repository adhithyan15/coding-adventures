# internal/nativeaction no longer uses fmt

`internal/nativeaction` no longer imports `fmt` (KILN18 §3.5.1, issue
#21842). Its entry (45 references) leaves `fmtBaseline`.

- **Error messages.** Each of its 44 errors was `fmt.Errorf` of a constant
  with no verbs. Its 40 distinct sentences are now constants in the new
  `internal/nativeaction/messages.go`, and each call site uses
  `errors.New`. The text is the same, and neither form carries a cause.
- **The one number.** `writer.integer` now writes its one number with
  `strconv.FormatInt(n, 10)`, which is what `%d` wrote for an `int64`.
- **Tests.**
  - `TestMessagesMatchTheFmtOutput` pairs every constant with the old
    `fmt.Errorf` call, copied from the code before this change.
  - `TestIntegerMatchesPercentD` checks the integer writer against `%d`
    from 0 to `MaxInt64`. It also checks that a negative is still refused
    with nothing written.
- **Negative controls, both caught:**
  - a changed constant fails the byte check;
  - a `fmt.Errorf` put back in `request.go` fails `TestFmtRatchet`.

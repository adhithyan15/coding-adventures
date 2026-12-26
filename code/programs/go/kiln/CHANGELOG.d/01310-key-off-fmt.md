# internal/key no longer uses fmt

`internal/key` no longer imports `fmt` (KILN18 §3.5.1, issue #21842). Its
entry (31 references) leaves `fmtBaseline`.

- **What moved where.** The vector-file reader's errors and the failure
  lines of `Verify` and `verifyTraced` are now built in the new
  `internal/key/messages.go`. So are their four inline sentences (both
  "vector file must contain" lines, "set target or target_hex, not both",
  and the trailing-data error).
- **How the bytes stay the same.** The words are constants. Values go in by
  `strconv.Itoa`, `FormatInt`, `FormatUint`, `strconv.Quote` and
  `hex.EncodeToString`, which give exactly what `%d`, `%q` and `%x` did.
- **Wrapped errors.** Errors that wrapped a cause with `%w` now use
  `prefixedError`. Its text is the same, and `Unwrap` still exposes the
  cause, so `errors.Is` and `errors.As` behave as before
  (`TestWrapKeepsTheCause`).
- **The byte-for-byte check.** `TestMessagesMatchTheFmtOutput` keeps the old
  fmt calls and checks every builder against them. It covers:
  - extreme `int`, `int64` and `uint64` values;
  - nil, empty and 32-byte keys;
  - strings where `%q` and `strconv.Quote` could plausibly differ: quotes,
    backslashes, control bytes, invalid UTF-8, U+2028 and stray `%` verbs.
- **Negative controls, both caught:**
  - a changed constant fails the byte check;
  - a `fmt.Errorf` put back in `vectors.go` fails `TestFmtRatchet`.

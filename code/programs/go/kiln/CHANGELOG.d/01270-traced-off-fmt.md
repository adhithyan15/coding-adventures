# internal/traced no longer uses fmt

`internal/traced` no longer imports `fmt` (KILN18 §3.5.1, issue #21842), and
its entry (11 references) leaves `fmtBaseline`.

- The eleven `fmt.Errorf` calls in `Classify` and `prepare` reported a
  malformed `Config` or `Input`. They are now errors built from constants in
  the new `internal/traced/messages.go`:
  - A message with no value in it is a sentinel error, made once.
  - A message that names a value is a prefix and a suffix around it. The
    value is quoted with `strconv.Quote`, exactly as `%q` did, and counts
    are written with `strconv.Itoa`, as `%d` did.
- `TestMessagesMatchTheFmtOutput` keeps the old `fmt.Errorf` calls and checks
  every new error is byte-for-byte the same, including for values where `%q`
  and `strconv.Quote` could plausibly differ:
  - quotes and backslashes;
  - newlines and NUL;
  - invalid UTF-8;
  - non-ASCII text and U+2028.
- `TestClassifyReturnsTheInputErrors` checks `Classify` returns those errors.
  It covers the nil-trace check, which no test reached before.
- Negative controls:
  - Changing a message constant failed the identity test.
  - Removing the nil-trace check failed the wiring test.

# internal/trace no longer uses fmt

`internal/trace` no longer imports `fmt` (KILN18 §3.5.1, issue #21842). Its
entry (10 references) leaves `fmtBaseline`.

- `Diagnose`'s report lines, the lines of a window (`windowOf`), and the
  cross-check's mismatch line on standard error are now built in the new
  `internal/trace/messages.go`. They use constants with `strconv.Itoa`,
  `strconv.FormatInt`, `strconv.FormatBool` and `strconv.Quote`, which
  produce exactly what `%d`, `%v` (bool) and `%q` did. The mismatch line is
  still written in a single `Write`.
- `TestMessagesMatchTheFmtOutput` keeps the old fmt calls and checks every
  builder byte for byte. It covers extreme integers, both booleans, and
  strings where `%q` and `strconv.Quote` could plausibly differ: quotes,
  backslashes, control bytes, invalid UTF-8, U+2028 and stray `%` verbs.
- Before merging, `Diagnose` was run on origin/main and on this change over
  31 inputs (every testdata trace, truncated and corrupted variants, and the
  diagnose tests' inputs). Each input was run with both helper-root values,
  with and without `KILN_TRACE_DIFF=1`. All outputs were byte-identical.
- Negative controls, all caught:
  - a changed constant;
  - swapped booleans;
  - a mislabelled reader.
- Not changed: the package still reads `KILN_TRACE_DIFF` from the
  environment and writes the mismatch to `os.Stderr` directly. Injecting both
  is tracked in #22392.

# internal/exechead no longer uses fmt

`internal/exechead` no longer imports `fmt` (KILN18 §3.5.1, issue #21842).
Its entry (42 references) leaves `fmtBaseline`.

- **What moved where.** The sidecar decoder's and writer's errors, the
  seccomp-size check, and the supervisor's errors and diagnostics are now
  built in the new `internal/exechead/messages.go`.
- **How the bytes stay the same.** The words are constants. Values go in
  with `strconv`, `Duration.String()` and `+`, which give exactly what
  `%d`, `%q`, `%s` and `%v` (of an errno) did. Two verbs need a helper:
  - `%#x` of a byte is `"0x"` plus `strconv.FormatUint(b, 16)`;
  - `%+v` of `notifSizes` is `sizesText`.
- **Wrapped errors.** Errors that wrapped a cause with `%w` now use
  `prefixedError`, which keeps the text and unwraps to the cause.
  `errHead`, which used `%v`, still does not unwrap.
- **One deliberate difference: recovered panic values.** The five
  `recover()` handlers now render the panic value with `panicText`.
  - It matches `%v` for an error (every runtime panic), a `Stringer` and a
    string, in fmt's order: an error wins over a `String` method.
  - Any other value gets a fixed placeholder where fmt printed the value.
  - A value whose `Error` or `String` method panics also gets the
    placeholder, instead of a second panic inside the handler.
  - `TestPanicText` pins both halves.
- **The byte-for-byte check.** `TestMessagesMatchTheFmtOutput` keeps every
  old fmt call and checks its builder over:
  - extreme `int` and `int64` values;
  - every byte class for `%#x`;
  - zero, negative and maximal durations;
  - errnos;
  - strings where `%q` could differ.
  `TestNotifSizesText` checks the real struct on linux/amd64.
- **Negative controls, both caught:**
  - a changed `0x` prefix fails the byte check;
  - a `fmt.Errorf` put back in `writer.go` fails `TestFmtRatchet`.

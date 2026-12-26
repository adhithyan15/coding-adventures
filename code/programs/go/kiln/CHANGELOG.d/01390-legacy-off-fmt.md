# internal/legacy no longer uses fmt

`internal/legacy` no longer imports `fmt` (KILN18 §3.5.1, issue #21842).
Its entry (167 references, every one a `fmt.Errorf`) leaves `fmtBaseline`.

- **What moved where.** Every sentence the legacy planner writes (the
  graph, steps, plan, policy, toolchains, host-roots and env readers, the
  planner and the traced-key code) is now built in the new
  `internal/legacy/messages.go`. It carries no build tag, so it compiles on
  every OS. `go vet` passes for linux, darwin and windows
  (`probe_windows.go`, `probe_unix.go`, `steps_open_unix.go` and
  `steps_open_other.go` never used fmt).
- **How the bytes stay the same.** The words are constants. Values go in
  with `strconv` and `+`, and each builder takes exactly the types its call
  site passed to fmt:
  - `%q` is `strconv.Quote`; `%d` of an `int` (including the untyped
    limits such as `MaxGraphBytes` and `packageLimit`, which fmt saw as
    `int`) is `strconv.Itoa`, and of `readSmall`'s `int64` limit is
    `strconv.FormatInt`.
  - `%v` of `OSes`, a `[]string` (`checkPackage`'s "must name exactly" and
    `DecodeSteps`' "is not one of"), is fmt's slice form:
    `"[" + strings.Join(xs, " ") + "]"`, `[]` for an empty or nil slice.
  - `%v` of an error (one site: `DecodeSteps`' bad package path) is its
    text, `<nil>` for nil, and does not wrap.
- **No text here feeds a key.** The package never called `Sprintf`,
  `Sprint` or `Fprintf`, so no build step, argv, environment entry, path,
  cache key or digest input was ever built with fmt (the
  `kiln:executor-args` value was already `strconv.Quote`'d tokens). Two
  flows still make the exact bytes matter beyond a person reading them:
  - `CurrentDigests` errors (`traced.go`'s `package %s: %w` and `%s: %w`)
    are written, through `short()`, into the plan JSON as
    `ManifestTry.Error`.
  - `IsRefusal` (here and in `internal/record`) finds a `*Refusal` with
    `errors.As`, so every `%w` chain must survive.
- **Wrapped errors.** The 55 `%w` sites use one `wrapped` type, which is
  what `fmt.Errorf` builds for a single `%w`. No message wraps two errors.
  Every `%w` site has checked its error is not nil; `wrap` of a nil error
  would still write fmt's `%!w(<nil>)` and unwrap to nil.
- **The checks.**
  - `TestMessagesMatchTheFmtOutput` keeps every old fmt call and checks
    each builder and constant, 34,012 comparisons, over the corpus of the
    `internal/sandbox` slice (quotes, backslashes, control bytes, invalid
    UTF-8, CJK, emoji, U+2028/9, a byte-order mark, stray verbs, strings
    around `short()`'s 40 runes and one of 120,000 bytes), `int` and
    `int64` edges, eleven `[]string` values for `%v`, and nil, joined,
    path and `*Refusal` errors.
  - `TestWrappedUnwrapsLikeFmt` compares `errors.Unwrap`, `errors.Is`,
    `errors.As` (`*json.SyntaxError`, `*os.PathError`) and `IsRefusal`
    with fmt's errors, including a nested wrap and a nil `%w`.
  - `TestWrappedCauseReachableEndToEnd` checks through `readSmall`,
    `DecodeSteps` and `ParseToolchains` that a `%w` cause
    (`fs.ErrNotExist`, `io.ErrUnexpectedEOF`, `*os.PathError`, an entry
    error) is still reachable, and that `DecodeSteps`' `%v` error is not.
- **Negative controls, all caught:**
  - a changed constant fails the byte check;
  - a `fmt.Errorf` put back in `hostroots.go` fails `TestFmtRatchet`;
  - `listText` joining with `", "`, or `int64Text` in base 16, fails the
    byte check;
  - `errPackage` built with `withCause` instead of `wrap` fails
    `TestWrappedUnwrapsLikeFmt`.

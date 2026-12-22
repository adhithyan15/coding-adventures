# internal/recfmt no longer uses fmt

`internal/recfmt` no longer imports `fmt` (KILN18 §3.5.1, issue #21842).
Its entry (89 references: 85 `fmt.Errorf`, 4 `fmt.Sprintf`) leaves
`fmtBaseline`.

- **What moved where.** The strict decoder's refusals (`decode.go`), the
  validators of the binding, host facts, inventory, shard header and
  record (`recfmt.go`), and `PartitionDigest`'s one error (`digest.go`)
  are now built in the new `internal/recfmt/messages.go`.
- **How the bytes stay the same.** The words are constants. Values go in
  with `strconv` and `+`.
  - Each builder takes exactly the types its call site passes (`int`,
    `int64`, `bool`, `string`), so the compiler checks that each number
    is written the way its old verb wrote it.
  - `%q` is `strconv.Quote`, which is what fmt's `%q` calls for a string.
  - `CheckComplete`'s two flags (`%v` of a `bool`) are
    `strconv.FormatBool`.
- **No digest or encoding changes.** None of the 89 sites fed a digest,
  a hash or encoded record bytes. `digest.go`'s one fmt call was the
  "shard appears twice" error, not part of what `PartitionDigest` hashes.
  The four `fmt.Sprintf` calls built the `record "a" writes` label that a
  list check puts at the front of its error. They are now `recordList`.
- **Wrapped errors.** The eight `%w` sites (`binding: `, `host facts: `,
  `inventory: `, `shard header: `, `record: `, `records: `, `line N: ` and
  `requireKeys`'s `<key>: `) now use one `wrapped` type, which is what
  `fmt.Errorf` builds for a single `%w`. Its text is fixed when the error
  is made, and it unwraps to exactly that one error.
  - The seven `%v` sites (`pathList`, `host facts: %v`, `record action: %v`,
    `record %q: %v`, `record %q entry: %v`) did not wrap, and still do not:
    `withCause` returns `errors.New`, so `errors.Is` reaches nothing new.
  - No caller in the module matches a recfmt error with `errors.Is` or
    `errors.As`. Callers that match on text see the same bytes.
- **The checks.**
  - `TestMessagesMatchTheFmtOutput` keeps every old fmt call and checks
    each builder and constant, 4,243 comparisons in all. It covers `int`
    and `int64` extremes, both `bool`s, and strings where `%q` could
    differ: quotes, backslashes, control characters, invalid UTF-8,
    unicode, line separators and stray verbs.
  - `TestWrappedUnwrapsLikeFmt` compares `errors.Unwrap`, `errors.Is` and
    `errors.As` (`*json.SyntaxError`) with fmt's errors, including a
    nested wrap. It also checks that `withCause` unwraps to nothing.
  - `TestDecodersStillWrap` checks that `DecodeShard` and `ReadLines` still
    reach their cause end to end.
- **Negative controls, both caught:**
  - a changed constant fails the byte check;
  - a `fmt.Errorf` put back in `decode.go` fails `TestFmtRatchet`.

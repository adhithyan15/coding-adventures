## 0.7.0 — Unreleased

### Negated escapes inside bracket classes (#22557)

- `[\S]`, `[\D]`, `[\W]` and `[\P{…}]` now contribute the complement of their
  set. They were parsed as the letters `S`, `D`, `W` and `P{…}`, so `[\S]` did
  not match `a`, while `[^\S]` and `[^\s\S]` did. Answers now agree with the
  `regex` crate, including `[\P{M}]` under case-insensitivity, where the
  property is case-folded before it is complemented.

### Behaviour change: unknown escapes are compile errors

- `Regex`/`RegexBuilder` no longer take an unrecognised escape as a literal.
  Only ASCII punctuation (other than `<` and `>`) may be escaped beyond the
  supported classes, assertions and `\n \r \t \f \v \0`. Patterns using `\q`,
  `\1`, `\a`, `\A`, `\z`, `\x..`, `\u....`, `\<`, `\>` or an escaped non-ASCII
  character now fail to compile, as do `\b`, `\B` and `\0` inside a class.
- The `checked` profile is unchanged; it already refused these.

### Qualification pins

- Refreshed the scalar-receipt source digests for the changed `ast.rs`,
  `checked.rs` and `lib.rs`.


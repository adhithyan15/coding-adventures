### 0.1.0: the regex front end (M7)

- `translate`, `compile` and `compile_bytes` for an allowlisted subset of Rust
  `regex` syntax and of ECMAScript `u`-mode syntax (SAFEX21 §7.5), under
  `leftmost-first`, or a list of typed, spanned diagnostics.
- `explain` for a foreign regex: what was refused, backtracking exposure,
  overlap (the SafeX ambiguity check), a text where leftmost-longest differs,
  and a SafeX source rendering.
- Differential tests against `regex` (and local, ignored ones against Node and
  PCRE2), negative controls, a hostile suite, a ReDoS corpus and two fuzz
  targets. Every safety claim stays `not-live`.

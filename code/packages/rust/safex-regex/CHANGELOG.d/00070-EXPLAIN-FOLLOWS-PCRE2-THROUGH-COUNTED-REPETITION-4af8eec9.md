### explain follows PCRE2 through counted repetition

- Rust dialect: an empty round of `{m,n}` goes on to the next copy, as PCRE2
  does, and no longer leaves the repetition. `^(?:|a){0,25}b`,
  `^(?:a??){0,40}c` and the like were called clean and take seconds in PCRE2
  on a text of ten characters.
- A degree found before the budget ran out is "at least", including when only
  the search's rescan was found (it was reported as quadratic).
- Unit tests give each stage of the analysis every budget too small for it,
  and pin the two caps on a single walk.
- `tests/redos_pcre2.rs`: a local ReDoS property test against PCRE2's
  interpreter and JIT.

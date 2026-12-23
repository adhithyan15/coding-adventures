## Say when a list may be split, and what each built-in costs

- **Corrected a false safety claim (CWE-436).** The docs said an accepted list
  could be split at its separator and that `safex-lang` would report an
  ambiguity if an item could hold it. It does not: a MIME list separated by
  `, ` compiles with only `SFX-LIM-007-W`, and one quoted type splits into a
  `text/html` nobody wrote. SAFEX22 §5.1, the README and the module comments
  now give the rule and a table for each `_text` variant.
  `tests/separators.rs` checks every Unicode scalar value.
- The cost figures are now a table of every built-in, pinned by
  `tests/costs.rs`. Several earlier figures were too low.
- The window rules list every built-in refused inside `before` or `after`,
  the MIME ones included.
- `SFX-S2` excepts what §4 lists as not checked.
- `ipv4_octet` is now private: it was exported but was not a built-in.

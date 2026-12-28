## The crate, its loader, and the evidence for the Tier 1 sets

- `StdLoader` serves built-in modules to `safex-lang` and passes other names
  to an injected fallback; `lock()` pins every module.
- `tests/sets.rs` checks the named sets and set operators over every Unicode
  scalar value.

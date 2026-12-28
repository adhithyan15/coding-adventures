## 0.1.0

Fixes from the security review of the first front end.

- The source file `src/compile.rs` matched the repository's `compile.*` ignore
  rule, so the first commit did not contain it. It is now `src/compiler.rs`.
- Errors are no longer capped with warnings: 64 warnings could hide an error
  and let the source through.
- A `one of` list holding a word was cut to each word's first character inside
  a set. It is now refused.
- Small sources could expand to gigabytes. Set ranges and literal bytes are
  charged during lowering, merged ranges keep no spare capacity, repeated set
  operands cost once, and `explain` has a budget for the whole file.
- A capture nested inside one of the same name was an internal error.
- `explain` quotes literals as SafeX literals and never cuts them.
- A literal reading "the text of " no longer defers the checks.
- A separator that can never be used is refused.
- `SFX-PRIM-006` is checked at every depth and refuses what it cannot check.
- Commas inside `one of` lists no longer reset the nesting count.
- Blank-drawing characters are refused, unusual spaces warn, the token limit
  has a ceiling and lexing stops at it, and the stack requirement is stated.

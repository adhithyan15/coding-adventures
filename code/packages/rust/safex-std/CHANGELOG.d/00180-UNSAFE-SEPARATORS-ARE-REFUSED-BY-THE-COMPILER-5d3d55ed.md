## Unsafe separators are refused by the compiler

- `tests/separators.rs` and the documents now show `safex-lang` refusing an
  unsafe separator with `SFX-AMBIG-004`, not compiling it with a warning.
  Module comments in `mime` and `url` changed, so their hashes changed.
- Open: `safex-lang` also refuses the email, host name and URL built-ins for
  their domain labels, and cannot finish the list check for URLs at a safe
  separator. Their tests fail until that is fixed.

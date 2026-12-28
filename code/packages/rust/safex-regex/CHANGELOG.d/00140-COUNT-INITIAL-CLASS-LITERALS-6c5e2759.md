# Admit every written class item before materializing it

- Count initial literal hyphens and the initial closing-bracket literal against
  the same class-item limit as ordinary literals, ranges and shorthands.
- Stop charging the final closing delimiter as an item, correcting the exact
  boundary for normal and empty classes.
- Check before incrementing or appending; retain typed parse-limit diagnostics.
- Add small exact-boundary cases for Rust literals and ECMAScript empty classes.

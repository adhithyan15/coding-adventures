## VER37 W1 text refinements

- Parse v2 text refinements with quoted text, pure model calls and
  chained ordering comparisons.
- Accept indented predicate continuations that start with a logical
  connective.
- Regenerate the Rust scanner and parser data and run shared syntax
  fixtures for accepted forms, malformed input and v1 compatibility.

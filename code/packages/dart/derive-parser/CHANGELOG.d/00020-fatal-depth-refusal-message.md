## Unreleased

- The 5000-deep-input test now expects the dedicated depth error,
  `GrammarDepthExceededError` with the message `input nests deeper than
  the supported limit (200)`. It used to pin the furthest-failure text
  `Expected input within the supported nesting limit or assignment or
  expr, got "("`. That text existed only because the shared Dart
  `GrammarParser` let an enclosing rule backtrack past the depth
  refusal: the refusal failed open. The refusal is now fatal (#22210),
  and the message now matches the Rust reference, whose parser reports
  `DEPTH_EXCEEDED_MESSAGE` once the cap trips. Parsing behaviour and the
  14/15-level boundary are unchanged.

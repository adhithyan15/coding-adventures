## Registry generator round-trip test

- Mutate the first language that declares scoped inputs instead of the first
  language. `adj` now sorts first and has none, which made the test panic. It
  fails with a message if no language has any.

## Unreleased - a DFA reads its collections once

- `tests/input-types.test.ts`: a Map subclass that yields an extra,
  never-validated transition on later passes. The DFA must validate and store
  one copy (the extra transition never appears), and a ghost on the first pass
  is refused as a StateMachineError. The first test fails against the previous
  constructor, which built its graph from a second pass.
- Endless states, alphabet, accepting-state and transition iterables are
  refused after one item past each limit (4097 states pulled, not millions).
- A shifty object key and a numeric target are refused before any `split()`.

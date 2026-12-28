### The workspace formula is in fixed sizes

- The workspace formula is over fixed sizes (`vm::frozen`), not `size_of`. On
  64-bit targets the numbers are what they were, so `Usage.workspace_bytes` and
  what `compile` admits do not change. A 32-bit target now computes the same
  numbers as a 64-bit one.
- A test compares each constant with its structure on 64-bit targets.

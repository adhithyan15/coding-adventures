### [Unreleased] tar.ts type-checks again

#### Fixed

- `tar.ts` reads the parse result through `flagValues` and `operands`, so
  `tsc --noEmit` passes. The BUILD now runs it.

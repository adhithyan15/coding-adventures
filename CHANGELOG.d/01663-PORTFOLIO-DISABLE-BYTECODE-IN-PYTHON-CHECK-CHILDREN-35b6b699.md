### [Unreleased] — Portfolio checks disable child bytecode

- Pass explicit `-B` to script and unittest check children while preserving
  script isolation, registry validation, ordering and failure aggregation.
- Exercise both actual interpreter modes with fixed owned imports and an
  explicit child environment, without imported-function or global replacements.
- Keep the guarantee limited to automatic direct-child cache writes; existing
  cache reads, explicit writes, descendants and release qualification remain
  separate. Refs #22314 and #22310.

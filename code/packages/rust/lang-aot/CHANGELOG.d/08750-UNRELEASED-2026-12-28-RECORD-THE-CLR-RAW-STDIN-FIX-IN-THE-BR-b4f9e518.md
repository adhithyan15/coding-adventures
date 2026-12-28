## Unreleased — 2026-12-28 record the CLR raw stdin fix in the Brainfuck ledger (#23323)

- The Brainfuck conformance ledger now records six CLR cells (the raw-byte
  input cases) as `pass`: they were recorded as divergences before CLR stdio
  read and wrote raw bytes.


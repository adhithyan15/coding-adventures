---
category: Testing & coverage
---

# node:test exits 0 when a describe body throws, so load fixtures at module top level

On Node v22.23.5 a throw inside a `node:test` `describe` callback prints
`not ok` for the suite, then reports `fail 0` and exits 0. With
`code/specs/fixtures` absent, the `typescript/fuzz` BUILD passed with every
conformance case silently gone (#22716). The same holds for `describe` from
`test-bootstrap/runner`, which wraps node's. Vitest does fail such a run.

Do anything that can throw (reading or parsing a fixture, building a table) at
module top level, where a throw fails the file. Prove it with a negative
control: point the path at a missing file and check the exit code, not the
printed output.

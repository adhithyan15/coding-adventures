## 0.3.0 - regression tests for the hardening, and a per-file coverage gate

- One regression test group for each of the ten defects of issue #22602.
- The coverage guard holds each source file, not only the totals, to 95 % of
  lines and branches, and has its own tests.
- Tests that asserted the old DOT and Mermaid spelling assert the new one.
- A `node:coverage` comment in a package source fails the run.

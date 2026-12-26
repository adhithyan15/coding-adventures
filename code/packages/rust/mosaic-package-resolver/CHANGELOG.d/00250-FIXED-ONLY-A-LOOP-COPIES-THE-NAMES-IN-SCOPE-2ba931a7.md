### Fixed — only a loop copies the names in scope

Six walks over a callee keep the names in scope: binding, hygiene (three
of them) and the callee scope check. Each copied the whole scope at every
node, loop or not: O(scope × nodes) per mount, uncharged (MEDIUM,
CWE-407, found by the review of #22375). A legal layout with 60 nested
loops, each binding `as:` and `index:`, over 50,000 nodes took 26 s for
one mount; 4,000 distinct binders over 4,000 nodes took 3.2 s.

- `for_scope` lends its scope (`Cow::Borrowed`) to the children of any
  node but a `For`, and copies it only for a `For`.
- With one `as:` and one `index:` per loop (#22424), a copy holds at most
  two names per enclosing loop.

Tests: `tests/hygiene_cost.rs`, a timing test: 60 nested loops over a
50,000-node body against one loop over the same body. On the old code
it took 26.4 s against 1.5 s; it now takes about the same. Mutant: a
`For` that lends its scope without adding its binders fails 14 tests.

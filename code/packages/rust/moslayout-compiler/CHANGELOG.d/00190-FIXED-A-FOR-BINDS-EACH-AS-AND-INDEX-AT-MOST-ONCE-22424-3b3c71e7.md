### Fixed — a `For` binds `each:`, `as:` and `index:` at most once (#22424)

The analyzer accepted `For ( each: slot: rows , as: row , as: row … )`.
No emitter gives a repeated binder a meaning, and the inliner paid for
each one (MEDIUM, CWE-407/CWE-1050). Hygiene walked the loop body once per
renamed binder. Once renamed, the P binders were P distinct names in every
scope inside the loop. P = N = 20,000 took 73 s for one mount.

- `validate_for_node` counts `each:`, `as:` and `index:` and reports each
  repeated prop once, as `InvalidPrimitiveUsage`, with its count
  ("binds `as:` more than once (4000 times)"). The error stays small
  however many repeats there are.
- One `as:` with one `index:`, even of the same name, still compiles.

Tests: `tests/repeated_for_props.rs`, 5 tests. Repeated `as:` (one name
and two names), `index:` and `each:` are each refused with exactly one
error; 4,000 binders are one error under 300 bytes, at once; a loop with
one of each compiles. Four of them fail on the old code.

### Fixed — each walk keeps the names in scope in one set, changed in place

The previous entry left a quadratic that its review found (MEDIUM,
CWE-407). Lending the scope at non-loop nodes still copied it at every
`For`. The capture check (`any_capture`, `capturing_binders`) walks each
loop's body, so every `For` was copied once per enclosing loop, with up
to two names per enclosing loop: O(depth² × loops). 61 nested loops
around 50,000 sibling loops took 22 s for one mount.

- `for_scope` is gone. `bind_loop` adds a `For`'s `as:` and `index:`
  names that are not bound yet to the walk's one set, and `unbind_loop`
  takes exactly those out after the body. A name an enclosing loop binds
  stays bound for the nested loop's later siblings.
- All six walks use it: `rewrite_bindings`, `substituted_names`,
  `capturing_binders`, `any_capture`, `Hygiene::visit` and
  `CalleeScope::visit`. A node costs at most two inserts and two
  removes.

Tests: `tests/hygiene_cost.rs`, a timing test of 59 nested loops around
30,000 sibling loops against one loop around them. The old code took
27.4 s against 7.3 s in debug (bound 16 s); it now passes. Mutants (never
unbinding, unbinding a name an enclosing loop bound, binding nothing): 3,
all killed. The review's differential fuzzer found no difference from
the pre-#22375 resolver on 100,000 layouts with at most one `as:` and
one `index:` per loop: 60,622 resolved, 24,680 of them with renames. It
also found none on 100,000 layouts with repeated binders, which both
refuse alike.

### Fixed — the analyzer's scope walks change one set in place (#22424)

Refusing a repeated binder was not enough to make the refusal fast (MEDIUM,
CWE-407). `validate` reports the error, and then the bare-name check
(`check_bare_names`, which runs whenever there is an interface, as for
every package callee) still walked the layout. It bound every repeated
`as:` and copied that scope at each nested `For`. One `For` with 20,000
`as:` over 20,000 sibling loops took 18 s before the error came back.
`validate_node` copied its scope at every node.

- Both walks now keep the `For` names in scope in one set, changed in
  place. A `For` adds the names it binds that are not bound yet and
  takes exactly those out after its children. `validate_node` binds
  each loop's first `as:` and `index:`, as before.
- A name an enclosing loop binds stays bound after a nested loop binds
  it again.

Tests (`tests/repeated_for_props.rs`):
- `a_refused_loop_costs_no_more_than_a_legal_one` compiles, with an
  interface, 20,000 `as:` over 20,000 sibling loops against one `as:`
  over them. The old code took 41.8 s against 5.0 s in debug (bound
  11.4 s); it now passes.
- `a_rebinding_loop_leaves_the_outer_name_bound_after_it` pins the scope
  after a nested rebinding, for `content:` and `each:`, and that the name
  is unbound after the outer loop. It passes on the old code.

Mutants: 4 (never removing, removing an outer loop's name, in each walk),
all killed.

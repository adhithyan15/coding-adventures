## [Unreleased] - cheaper occurs-check

- The occurs-check walks by reference instead of copying each subterm, and
  `Term::node_weight` gives the copy cost of one node.

- `unify_within` unifies under a work allowance, extending one copy of the
  substitution in place.

- `Substitution::resolve_within` pays per binding followed, and variable names
  and exact numbers weigh by their size.


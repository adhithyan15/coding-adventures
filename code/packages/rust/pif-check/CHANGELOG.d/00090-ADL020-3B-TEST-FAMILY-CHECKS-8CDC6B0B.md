# ADL-020.3b test-only inductive-family checks

Adds bounded `cfg(test)` checks that an inductive declaration, its ordered constructors, and
its recursor agree on family identity, parameter counts, constructor fields, and declaration
order. Summary and CLI/report stages remain separate; no production closure traversal, resource
policy, or certificate behavior is added.

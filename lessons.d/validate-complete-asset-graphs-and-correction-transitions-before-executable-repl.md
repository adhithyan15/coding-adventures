---
category: Security boundaries
---

# Validate complete asset graphs and correction transitions before executable replay

The initial MYCIN session implementation checked imports only at the beginning
of lines, retired old evidence before validating replacement semantics, and
checked lineage hashes without proving parent-to-child transitions. Per-child
limits also left total consultation work unbounded. Mandatory static security
review caught these before publication.

Scan every executable import token after applying transformations; reject any
form outside the captured subset. Validate a correction before retiring prior
evidence. Bind contextual answers to the immediate parent's exact question and
check unchanged history/configuration. Validate complete registry/formulary
budgets before starting native work and cap total programs/output as well as
each child. Hash equality establishes identity, not those semantic invariants.

A native probe also showed that loading only the authored formulary restored a
single-agent coverage edge that the existing formulary gate had removed. Match
the existing loader's selection semantics, archive draft and gated sources,
and replay that transformation; a CAS migration must retain prior corrections.

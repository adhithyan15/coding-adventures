## Unreleased — Require two distinct flags in exclusive groups

Refuse exclusive groups with fewer than two distinct flag IDs as
`SPEC_CONTRADICTION`. Count each valid member once in declaration order.

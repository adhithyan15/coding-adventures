## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` drops the invalid `hash` entry: hashing is pure
  computation and the package performs no host I/O. No code change.

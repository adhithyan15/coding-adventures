## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` replaces the invalid `storage:read` with
  `fs:read` of identity sidecars, and declares the `time:read` and `rand:read`
  that minting an identity uses. No code change.

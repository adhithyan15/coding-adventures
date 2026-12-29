## [Unreleased] - closed-table capability pairs (#24242)

- `required_capabilities.json` splits the invalid `fs:read_write` into
  `fs:create`, `fs:write` and `fs:read` on the channel log directory, and
  declares the `rand:read` (`uuid4`) and `stdout:write` (logging) authority the
  code already used. No code change.

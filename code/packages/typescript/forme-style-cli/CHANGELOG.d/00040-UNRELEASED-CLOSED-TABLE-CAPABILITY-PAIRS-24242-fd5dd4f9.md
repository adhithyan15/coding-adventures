## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` replaces the invalid `fs` entry with `fs:read`
  and `fs:write` on the caller-named files, and declares the `stdin:read` and
  `stdout:write` the CLI already used. No code change.

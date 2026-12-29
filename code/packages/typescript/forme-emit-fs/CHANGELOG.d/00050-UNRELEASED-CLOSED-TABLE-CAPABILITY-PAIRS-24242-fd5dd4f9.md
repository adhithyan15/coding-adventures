## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` replaces the invalid `filesystem:write` with
  `fs:read`, `fs:create`, `fs:write` and `fs:delete` under the output
  directory, plus `rand:read` for temporary names. No code change.

## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` replaces the invalid `fs` entry with `fs:read`,
  `fs:list`, `fs:create`, `fs:write` and `fs:delete` scoped to the cache
  directory, plus `rand:read` for the temporary-file suffix. No code change.

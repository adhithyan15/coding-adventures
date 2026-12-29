## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` replaces the invalid `storage:read` and
  `storage:write` with exact `fs` pairs (`list`, `read`, `create`, `write`,
  `delete`) and declares `time:read` and `rand:read`. No code change.

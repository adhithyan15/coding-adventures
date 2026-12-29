## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` replaces the invalid `filesystem.write` with what
  the class-file writer does: `proc:exec` of `python3`/`python`, `fs:read`,
  `fs:create`, `fs:write` and `fs:delete` under the output directory, and
  `rand:read` for the temporary-file suffix. No code change.

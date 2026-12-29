## Unreleased — closed-table capability pairs (#24242)

- `required_capabilities.json` declares the two watch scopes as `fs:read`: the
  closed table has no watch action, and each justification says the read is
  used for watching.
- It also declares authority the code already used: `stdin:read`, `time:read`,
  `env:read` of the home and temporary-directory variables, `proc:exec` of the
  current `node`, and `fs:read` of local dependency manifests. No code change.

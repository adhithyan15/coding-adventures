- **`web-storage:` targets are rejected** (issue 24092). A SKILL.md skill has
  no browser storage, and the target would have become a Deno file permission.
  `deno_permissions` also never emits one.

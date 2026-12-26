## Unreleased - declare the file reads the package makes

- `required_capabilities.json` said the package needed no filesystem access. It
  now declares `fs:read` for the spec file read and the `file`/`directory`
  argument checks. This is an interim declaration until VER38 injects them.

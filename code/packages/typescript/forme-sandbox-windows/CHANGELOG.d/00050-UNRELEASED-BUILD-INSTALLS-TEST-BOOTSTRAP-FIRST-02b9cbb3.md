## Unreleased — BUILD installs test-bootstrap first

- `BUILD` installs `test-bootstrap`, a development dependency of packages in
  the `file:` closure, before anything that declares it (CI-S24, #24083).


## Unreleased — BUILD installs fuzz before its own install

- `BUILD` and `BUILD_windows` install `fuzz` before the package itself, not
  after it (CI-S24, #24083).


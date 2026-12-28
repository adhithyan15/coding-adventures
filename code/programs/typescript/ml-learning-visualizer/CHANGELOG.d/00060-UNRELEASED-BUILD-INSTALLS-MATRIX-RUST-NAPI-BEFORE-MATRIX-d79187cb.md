## Unreleased — BUILD installs matrix-rust-napi before matrix

- `BUILD` installs `matrix-rust-napi`, the `file:` dependency of `matrix`, before
  `matrix`, and declares it in `# build-tool: deps=` (CI-S24, #24083).


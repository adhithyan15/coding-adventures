## Unreleased — BUILD installs matrix and matrix-rust-napi

- `BUILD` and `BUILD_windows` install `matrix-rust-napi` and `matrix`, both in
  the `file:` closure, before `single-layer-network`, and declare
  `matrix-rust-napi` in `# build-tool: deps=` (CI-S24, #24083).


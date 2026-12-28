## Unreleased — BUILD installs matrix-rust-napi before matrix

- `BUILD` and `BUILD_windows` install `matrix-rust-napi`, the `file:` dependency
  of `matrix`, before `matrix`, and declare it in `# build-tool: deps=`
  (CI-S24, #24083).


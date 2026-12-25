- Added `#![forbid(unsafe_code)]`, the capability analyzer (`--dir .` and
  `--check-module`, with the generated `capabilities` module) to `BUILD` and
  `BUILD_windows`, `build = false` in `Cargo.toml`, and a manifest allowlist
  test that rejects a build script, proc-macro or dependency (VER15a
  rust.cwe-416, unsafe and build-script rows).

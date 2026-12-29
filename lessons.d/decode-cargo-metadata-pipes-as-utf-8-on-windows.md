---
category: Cross-platform & Windows BUILD_windows
---

# Decode Cargo metadata pipes as UTF-8 on Windows

The EDSAC simulator passed its Rust tests on Windows in PR #22188, but the
artifact smoke check failed before packaging. `cargo metadata` wrote UTF-8
JSON, and Python's subprocess reader used the runner's CP1252 locale. The
reader thread failed, then the JSON parser received no output.

Decode Cargo's captured output as UTF-8 explicitly. To exercise the same
boundary on Linux, run the real artifact smoke command with `LC_ALL=C`,
`PYTHONUTF8=0`, and `PYTHONCOERCECLOCALE=0`. It should build and consume the
archive even though the parent interpreter's preferred encoding is ASCII.

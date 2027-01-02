---
category: Cross-platform & Windows BUILD_windows
---

# subprocess text mode without an encoding decodes cargo output as cp1252 on Windows runners

`code/scripts/rust_package_artifact_smoke.py` ran `cargo metadata` through
`subprocess.run(..., text=True, capture_output=True)` with no `encoding`. On
the `windows-2025` build shard, text mode decodes with the locale's code page,
cp1252. cargo prints UTF-8, and a workspace member's text containing "ā"
(bytes C4 81) cannot be decoded, because 0x81 has no cp1252 character. The
reader thread raised `UnicodeDecodeError`, `stdout` came back as `None`, and
`json.loads(None)` failed the `edsac-simulator` build on #23720, a PR that only
reached that crate through `test-bootstrap`. Linux runners decode UTF-8, so
every Linux check was green.

Any `subprocess` call in text mode that reads a tool's output must say
`encoding="utf-8"` (and `errors="strict"`, so bad bytes still fail loudly).
`text=True` alone means "the platform's code page", not "UTF-8". A
three-line Python check reproduces it on Linux: decode a child's `"ā"`
with `encoding="cp1252"` and with `encoding="utf-8"`.

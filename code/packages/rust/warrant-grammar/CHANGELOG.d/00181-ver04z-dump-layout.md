# Shared source/layout fixtures for the Go reader (VER04z G1)

- New example `dump_layout` records this crate's answer on every input in
  `code/specs/fixtures/warrant-layout-v1/inputs`. For each input it writes the
  source or layout error, or every token, to `expected.json`, as byte-stable
  JSON. With `--check` it fails if that file is stale.
- BUILD and BUILD_windows run `dump_layout -- --check`. A change in this
  crate's admission or layout behaviour therefore fails its own build until
  the answers are regenerated and reviewed. The independent Go reader,
  `go/warrant-syntax`, must match them.
- No library change.

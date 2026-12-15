### Changed

- The Forme release gate (`forme-release-platform` / `forme-release-verdict` in
  `.github/workflows/ci.yml`, `code/scripts/forme_release_gate.py`) now requires
  exactly Linux and Windows. macOS is a deferred host until the native Tauri
  desktop app ships, so scarce hosted macOS runners no longer block pull
  requests that touch Forme. The verdict refuses a macOS attestation, `build-products`
  and `attest` still accept `--host macos`, and the native gate keeps running on
  Darwin in the ordinary `build` job and the daily full build. FM00 (FM-B072
  section and decision log) and the forme-shell-desktop README/CHANGELOG are
  updated to match; re-promoting macOS is a two-line change documented there.
- `test_ci_gate_registry.py` now pins the two-host matrix and asserts macOS is
  not an active matrix entry (the disabled entry is kept as a comment).

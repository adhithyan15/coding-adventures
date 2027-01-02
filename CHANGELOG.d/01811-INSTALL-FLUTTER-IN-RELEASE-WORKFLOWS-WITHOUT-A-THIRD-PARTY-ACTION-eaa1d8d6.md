### Install Flutter in release workflows without a third-party action

- `release-engram.yml` and `release-task-app.yml` run
  `code/scripts/ci/install_flutter.py` instead of `subosito/flutter-action`.
  It downloads Flutter 3.44.0 stable for the runner (Linux x64, Windows x64 or
  macOS arm64), refuses it unless its SHA-256 matches the committed one,
  unpacks it without letting any entry or link leave the SDK directory, and
  adds `flutter/bin` to `PATH`.
- The Task App Flutter lane no longer restores a Flutter SDK cache.
- `subosito/flutter-action` left the release third-party action allowlist.
  Follow-up: `ci.yml` (2 uses) and `visicalc.yml` (1 use) still use it.

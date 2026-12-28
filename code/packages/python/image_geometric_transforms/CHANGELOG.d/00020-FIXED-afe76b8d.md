### Fixed

- Added `BUILD_windows`. The Unix `BUILD` calls `.venv/bin/python`, which does not
  exist on Windows (the interpreter is `.venv\Scripts\python.exe`), so the package
  failed in the first Windows full build with `'.venv' is not recognized as an
  internal or external command`. The new file runs the same steps with Windows
  paths; no source change.

## [0.1.0] — 2026-04-20


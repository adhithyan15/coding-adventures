## Unreleased

### Changed

- Added conditional `exports` (`development`/`module`/`types`/`import`) in `package.json` while preserving `main: "src/index.ts"` for unmigrated Vitest consumers.

### Fixed

- `writeClassFileWithStrategy` now falls back from `python3` to `python` on `ENOENT` so Windows hosts where Python 3 is installed as `python.exe` can run the secure class-file writer.

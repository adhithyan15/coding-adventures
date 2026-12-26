## Unreleased — pass the start directory to find_repo_root

### Changed

- `find_repo_root()` takes an optional start directory; tests pass one instead of changing the working directory (CI-S16, #22857).


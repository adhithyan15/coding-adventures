## [Unreleased]

### Fixed

- `rm --preserve-root` now recognises the filesystem root on Windows. The guard compared `abspath(path)` with the literal `"/"`, which never matches on Windows (`abspath("/")` is the current drive root, e.g. `D:\`), so `rm -r /` -- and the `test_preserve_root` test -- recursively deleted the whole drive root. In CI that removed the repository checkout (`.cargo/config.toml` first) while the Windows build was still running, failing unrelated build-tool tests. The check is now `is_filesystem_root()`: a directory that is its own parent, after resolving symlinks.

### Changed

- Canonicalize the test-owned temporary root in relative-path tests so their inputs use the same spelling as the realpath helper.
- Port test suite from `pytest` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).


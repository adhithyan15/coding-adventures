# Changelog

## Unreleased

- **Test bootstrap migration.** Declare `# build-tool: deps=...` for `python/test-bootstrap`
  and the five neural-network dependency packages in `BUILD` and `BUILD_windows`, remove the
  redundant `pytest` package-test subshells, and add a `coding_adventures_test_bootstrap` TAP v14
  smoke runner (`tests/run_tests.py`).

- **Windows build.** New `BUILD_windows`: `PYTHONPATH=a:b` assignments inside `(cd ... && ...)`
  cannot run under `cmd /C`, and `:` is not Windows' path separator. The Windows file uses
  `set "PYTHONPATH=a;b" &&` and `uv run --no-project --with pytest`, as the repo's other Python
  programs do on Windows.

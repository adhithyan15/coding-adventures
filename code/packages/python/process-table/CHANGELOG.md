# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_process_table.py`).

## 0.1.0

- Add a pure bounded PID-to-record table with atomic create, state-set, exit,
  and reset operations.
- Add detached canonical snapshots, strict restoration, and a new public
  HOS04a `process-table-v1` fixture replay. This corpus is a new reconstruction
  and does not claim compatibility with unavailable historical fixture bytes.

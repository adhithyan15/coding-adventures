# Changelog

## Unreleased


### Changed — tests on test-bootstrap

- The 15 rfcomm cases that stand a `socket.socketpair()` end in for the Bluetooth stream return early on Windows: the transport reads that stream with `os.get_blocking`/`select` on its descriptor, and a Windows socket handle is not a file descriptor (`EBADF`). The tcp cases and every other test still run there.
- Ported the test suite off pytest/pytest-cov onto `coding_adventures_test_bootstrap` (zero dependencies); 161 tests, run as a standalone script. Removed `pytest`/`pytest-cov` from `pyproject.toml` and the build recipes (`BUILD`, `BUILD_windows`); the Rust extension is still built and staged before the tests run. Native packages test only their public Python interface.
- Tests now reach transports only through public constructors/methods: scripted peers are supplied by replacing standard-library hooks (`socket.create_connection`, `open`, `time.monotonic`, `select.select`, `os.set_blocking`) instead of assigning to private transport attributes, and "latched after failure" is observed through the next `transact` call instead of `_closed_after_failure`.
- Raw-module tests no longer spy on the private `_snapshot_raw_module_bytes` / native builders; they assert the public `TypeError` messages, that no hostile-subclass hook ran, that no frame was sent, and that the built module equals the one built from plain bytes.
### Proposed — unsigned scalar range errors

- Add a draft contract for the native unsigned scalar argument parser. It defines `TypeError` for unsupported integer conversion, `ValueError` for interpreted values outside `u8`/`u16`/`u32`, and preservation of exceptions raised by `__index__`. This is a contract proposal only; it includes no implementation or runtime validation.

### Fixed — bounded TCP and RFCOMM response frames

- Added a configurable host-side payload ceiling (4,096 bytes by default) for
  built-in TCP and stream-backed RFCOMM sessions, clamped to the board's
  advertised limit after HELLO. These transports now stop at a derived wire
  bound and use one monotonic response deadline; native BLE and injected
  transports keep their separate behavior.

### Fixed — raw module input types

- `Session.raw_module()`, its `module` alias, and `upload_raw_module()` now
  accept only `bytes` and `bytearray` inputs for `code` and `const_pool`. Both
  inputs are type-checked before snapshotting; subclasses are copied through
  built-in slice operations that bypass overridden conversion hooks.

### Maintenance — lint and test collection

- Resolved the package's Ruff findings while preserving its exported-name set
  and the Bluetooth transport's close-owned stream lifetime. Removed one
  identical smoke-test definition that Python had shadowed before pytest
  collection, and added a temporary-file regression for stream reuse and
  cleanup.

### Fixed — malformed RUN_REPORT return counts

- The native response decoder now rejects impossible return counts before
  reserving values and reports the existing `RuntimeError` category with the
  language-core diagnostic.

### Fixed — Windows build

- Integer arguments are read with `PyLong_AsLongLong` instead of `PyLong_AsLong`.
  C `long` is 32 bits on Windows, so any `u32` above `i32::MAX` (a random
  `host_nonce`) raised `TypeError: host_nonce must be an integer`.
- Tests compare the Cargo workspace `cwd` with `str(pathlib.Path(...))`, so the
  `/repo/...` fixture matches the backslash form `pathlib` produces on Windows.
- `BUILD_windows` set `PYTHONPATH` on its own line, but the build tool runs every
  BUILD line in a separate shell, so pytest could not import `board_vm_native`.
  The variable is now set on the same command line as pytest.

## 0.1.0

- Initial Python native Board VM bridge package.

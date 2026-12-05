# BVMS-51 — Python lint and test collection repair

## Status and scope

This spec proposes a small cleanup in the Python `board-vm-native` package:
resolve the eight existing Ruff findings without changing the public Python API
or discarding any unique assertions from the shadowed pytest test bodies. The
AST-identical duplicate body is removed. It is based on a read-only inspection
of the candidate package source, tests, and package build entrypoint. No
implementation is authorized until this spec is reviewed.

The repair does not change transport protocol behavior, device discovery,
Bluetooth endpoint selection, or the BVMS46 raw-module input contract. It does
not add a linter dependency or alter package BUILD scripts.

## Findings and proposed edits

The existing findings are five in `src/board_vm_native/__init__.py` and three
in `tests/test_board_vm_native.py`: production rules I001, UP035, UP041, SIM115,
and RUF022; test rules I001, F401, and F811.

### Production module

1. Sort the import block and move `Iterable` from `typing` to
   `collections.abc`; retain `Any` from `typing`. `Iterable` is used as an
   annotation in this module, and the supported Python floor is 3.12.
2. Replace `except socket.timeout` with `except TimeoutError`. The package's
   supported Python versions expose `socket.timeout` as the `TimeoutError`
   alias; preserve the exception message and exception chaining.
3. Sort `__all__` alphabetically while preserving its exact current set of
   exported names. Do not add or remove an export.
4. Keep the Bluetooth stream's current lifetime. `BluetoothTransport._io`
   opens the stream lazily and retains it in `self._stream`; later `write()` and
   `_read_frame()` calls reuse the same object. `BluetoothTransport.close()` is
   the owner: it closes that object and clears the field. A lexical `with
   open(...)` inside `_io()` would close the stream before `_io()` returns and
   break the transport. A small Ruff probe also showed that changing to
   `Path.open()` does not satisfy SIM115.

   If the reviewer accepts the ownership evidence, retain the existing open
   call with a **single-line, rule-specific** SIM115 suppression whose comment
   names `BluetoothTransport.close()` as the lifetime owner. Add a hardware-free
   regression test using `tmp_path` that proves `_io()` returns the same open
   stream on repeated calls, `close()` closes and clears it, and a second
   `close()` remains safe. Do not add a module-wide ignore, change the stream to
   a lexical context manager, or change ownership semantics in this lint slice.
   If the targeted suppression is not accepted, stop before code and agree a
   separate explicit ownership abstraction with review; do not evade the rule
   with another open spelling.

### Test module and collection

1. Sort the test imports and remove the unused `pick_bluetooth_endpoint`
   import; do not remove the production export.
2. The module defines
   `test_session_smoke_dispatches_hello_and_capabilities` twice with identical
   bodies. Python replaces the first function binding with the second before
   pytest collects the module, so only one test is collected. The two bodies
   are AST-identical and contain no comments, so remove one redundant
   definition and retain the other body intact; do not rename or execute a
   duplicate test merely to increase the count. Preserve any unique assertion
   or comment if source review finds one in the final tree. The candidate suite
   currently collects 109 tests; the new stream lifetime test should add one,
   for an expected 110 tests before unrelated additions.

## Qualification after approval

Use the package's existing `BUILD` flow and run full `ruff check
src/board_vm_native tests` with the repository's pinned Ruff. The expected lint
result is no findings, including no module-wide ignore. Run the full pytest
suite against the already-built native extension; include the new temporary
file lifetime regression and report the exact pytest count. Distinguish Python
wrapper tests from Rust extension coverage. No physical board or external
Bluetooth endpoint is needed for this repair.

The ownership regression establishes only the Python file-stream lifecycle
implemented by `BluetoothTransport`; it does not establish OS device discovery,
Bluetooth hardware behavior, deployed extension/ABI closure, or Rust-source
coverage. No fuzzing or formal proof is introduced.

# BVMS-46 — Python raw module byte inputs

## Status and scope

This specification proposes a narrow input-boundary hardening for the existing
`board-vm-native` Python package. It covers `Session.raw_module`, its `module`
alias, and `Session.upload_raw_module`. The Rust extension continues to build
and validate the BVM module; Python only validates and snapshots the two byte
sequences before crossing the extension boundary.

This slice does not define an upload-size limit, change protocol framing, split
large uploads into chunks, change BVM module validation, or claim conformance to
the shared BVM09 protocol corpus. Receive framing and negotiated upload chunking
are separate work items because they need their own frame-limit contracts.

## Existing public behavior and boundary

`Session.raw_module` is annotated to accept `bytes | bytearray` for `code` and
`const_pool`, then currently applies Python's general `bytes(value)` conversion
to each input before calling `_native.raw_module`. That conversion accepts
integers as allocation lengths and accepts iterable or custom-conversion
objects, even though they are outside the advertised API. The native entrypoint
uses `PyBytes_AsStringAndSize`, which accepts Python `bytes` objects and rejects
other objects; wrapper conversion therefore broadens the actual public input
surface and can allocate before native validation.

`Session.upload_raw_module` calls `raw_module` before constructing or dispatching
upload frames. Its invalid-input path must therefore fail before any native
module builder call or transport write.

## Input contract

1. Both `code` and `const_pool` must be validated against their actual runtime
   types before either input is copied or passed to native code. Use
   `issubclass(type(value), (bytes, bytearray))` (or equivalent actual-type
   checks), not `isinstance(value, ...)`: Python's `isinstance` may consult a
   user-controlled `value.__class__` property and accept a non-bytes object or
   run a property that raises. Validate `code` first and `const_pool` second; if
   both are invalid, the `code` error is the deterministic first error.
2. Accept subclasses of the two built-in types. Snapshot their stored byte
   contents using the corresponding built-in base-class slice operation, which
   bypasses an override of `__bytes__`, `__getitem__`, or `__iter__`:
   `bytes.__getitem__(value, slice(None))` for bytes instances and
   `bytes(bytearray.__getitem__(value, slice(None)))` for bytearray instances.
   The values passed to native code are exact immutable `bytes` snapshots.
3. Reject integers (including booleans), memoryviews, lists, iterators, and
   objects accepted only through `__bytes__` or iteration with `TypeError`.
   The message is deterministic and identifies the argument, using the form
   `code must be bytes or bytearray` or
   `const_pool must be bytes or bytearray`.
4. For every rejected argument, do not call a conversion hook, native module
   builder, frame builder, or transport writer. Validation of both argument
   types precedes either snapshot operation, so an invalid `const_pool` does not
   cause an unnecessary copy of valid `code`.
5. Keep validation and snapshotting as distinct operations. A private snapshot
   routine (for example, `_snapshot_raw_module_bytes`) performs the two
   built-in slice operations only after both actual-type checks pass. This
   boundary gives tests a bounded spy point for verifying that no snapshot was
   taken before all arguments were validated.
6. Preserve the existing keyword-only arguments, defaults, alias, Rust-produced
   module bytes, and upload frame order for valid inputs. This proposal adds no
   resource limit beyond the existing BVM module length contract.

## Required tests

Tests use the actual public `Session` methods and the package's existing pytest
suite. They do not call a private validator as a substitute for the public
boundary.

### Refusal cases

For each of `code` and `const_pool`, test a small integer, `bool`, iterable,
iterator, `memoryview`, custom object with a side-effecting `__bytes__` method,
a spoof object whose `__class__` property returns `bytes`, and an object whose
`__class__` property raises. Assert the argument-specific `TypeError`, assert
no conversion or `__class__` hook was called, and assert a monkeypatched
`_native.raw_module` was not called. Keep all invalid integer probes small; do
not allocate large buffers to test this guard.

Exercise the refusal behavior through `Session.raw_module` and the public
`Session.module` alias, including the spoof object, so tests observe both
public names rather than only their shared implementation. Repeat invalid
inputs through `Session.upload_raw_module` with `FakeWriteTransport` for both
argument positions; assert no native module/frame builder ran and the
transport received no writes.

When both arguments are invalid, assert the documented `code`-first error.
Also pass valid `code` with invalid `const_pool` and assert no native call or
transport write. Wrap the actual private snapshot routine with a bounded spy
and assert that it was called zero times for this invalid pair, proving that
the valid `code` input was not copied before `const_pool` validation. For valid
`code` and `const_pool`, assert exactly two snapshot calls with the expected
immutable bytes before the native builder call.

### Accepted values and snapshot behavior

Exercise exact `bytes`, exact `bytearray`, and subclasses of each. Hostile
subclasses override `__bytes__`, `__getitem__`, and `__iter__` to raise or
record a call. Assert those hooks remain untouched and the native builder sees
exact immutable bytes equal to the subclass's stored contents. For bytearray,
mutate the caller's original after the builder captures its argument and assert
the captured snapshot is unchanged. Exercise valid values through
`upload_raw_module` with the existing fake transport and assert the normal
begin/chunk/end dispatch sequence remains intact.

The native Rust module builder remains covered by the existing package tests;
the new boundary tests may replace only `_native.raw_module` when asserting
Python type rejection and snapshot semantics. They must not claim to retest
Rust module encoding or device behavior.

## Qualification and evidence limits

Use the existing package `BUILD` command, which builds the extension and runs
`PYTHONPATH=src python -m pytest tests/ -v`, plus the repository's normal Python
lint command. Run standalone `coverage.py` 7.17.2 over the entire Python
package with branch measurement and the built extension loaded by pytest; report
statement and branch numerators separately. Keep two evidence views distinct:
package tests must run against the built extension, while wrapper-boundary
tests may monkeypatch the private snapshot routine and `_native.raw_module` to
observe type rejection and copy ordering. Python coverage does not instrument
the Rust extension and must not be reported as native-code coverage. The
package's `pyproject.toml` currently declares pytest but no pytest-cov plugin;
the standalone coverage tool is sufficient and should execute the suite
directly. The repository target for a library is above 80 percent and aims for
95 percent. Do not narrow coverage to the new helper or count a test-only shim
as production behavior.

The tests are hardware-free and establish Python wrapper behavior against the
actual built extension or an explicitly monkeypatched boundary, as identified
per test. They do not establish behavior on physical boards, Bluetooth/TCP
peer behavior, native dependency deployment/ABI closure, all Python versions,
or other SDKs. No fuzzing, Python Warrant evidence lane, or formal proof is
introduced by this change. BVM10 remains review-only, and its Python lane stays
Pending until separately adopted.

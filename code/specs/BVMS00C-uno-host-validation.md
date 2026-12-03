# BVMS00C — Uno R4 host-only validation

## Status and scope

This is a test-only qualification slice for the Board VM reset custody work in
BVM03. It validates the fixed-buffer probe stream and safe host-side CLI paths
for the Uno R4 firmware package. It does not change runtime behavior, board
firmware, reset semantics, or public APIs.

All tests run on the host. They must not access a physical serial port, enumerate
host serial devices, touch the bootloader, flash firmware, or execute a real
toolchain, uploader, or Board VM CLI.

## Probe stream contract

Tests for the public `ProbeStream<READ_BYTES, WRITE_BYTES>` must establish:

- `with_read` copies the supplied bytes and rejects input larger than
  `READ_BYTES` with `BufferTooSmall`.
- `read_byte` returns copied input bytes in order; reading past the end returns
  `EndOfInput` without changing the result of later end-of-input reads.
- `write_all` appends bytes up to the fixed `WRITE_BYTES` limit. A write that
  would exceed the limit returns `BufferTooSmall` and leaves the existing
  written prefix unchanged.

These cases test bounded stream behavior and ownership. They do not imply
coverage of the production UART or USB transport.

## Serial USB artifact CLI contract

The CLI tests must execute the actual
`uno-r4-wifi-serialusb-artifact` host binary. Each child receives a `PATH` that
contains only owned logging stubs for `rustup` and `rustc`; all explicit tool
paths also point inside that test's temporary directory. The stubs may answer
the startup `rustup which --toolchain stable rustc` and `rustc -vV` lookups. They
must log every invocation and fail any build request. The parent test must not
modify its own environment.

The tested public modes are:

- `--help`: exits successfully and prints usage.
- An unknown option: exits with status 2 and prints the parse error and usage.
- `--print-only --smoke --port <sentinel>` with explicit tool paths and no
  `--upload`: exits successfully and prints the planned build, objcopy, and
  smoke commands.

For each mode, the owned log must contain only the expected `rustup which` and
`rustc -vV` lookups. It must contain no `rustup run`, cargo, objcopy,
`arduino-cli`, or serial-touch command. The print-only case intentionally omits
`--upload`; no test case may call the real bootloader-touch or serial-port
enumeration path.

Pure CLI tests may additionally pin meaningful parser refusal results and
`CommandSpec::shell_line` quoting for spaces and embedded single quotes. They
must not call `CommandSpec::to_command` to execute a command. No tests are added
solely to reach a coverage percentage.

## Evidence boundary

Run package tests and Clippy for `board-vm-host` and
`board-vm-uno-r4-firmware`. Measure LLVM line coverage for the affected package
source files, including the actual CLI child execution when the coverage tool
collects it. Report the observed per-file counts and any uncovered
hardware-dependent paths. A line percentage is not evidence of physical board
operation, ARM compilation, firmware safety, or complete input-domain coverage.

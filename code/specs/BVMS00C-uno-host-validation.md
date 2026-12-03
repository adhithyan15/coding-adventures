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

### Executed no-upload orchestration

Extend the same actual-binary integration harness to verify the real CLI's
build, objcopy, and smoke process orchestration, using no actual toolchain or
device. Each scenario gets a fresh owned sandbox, explicit sandbox-local paths
for `--rustc`, `--target-dir`, `--objcopy`, and `--arduino-cli`, and a fake port
sentinel passed to `--smoke`. The CLI arguments must include `--smoke` and
`--port <sentinel>` and must omit `--upload`. Set the child working directory
inside the sandbox, clear its inherited environment, and set only the owned
stub `PATH`, log/config paths, and any per-test profile path.

The startup `rustup which --toolchain stable rustc` and `rustc -vV` calls remain
owned stubs. The `rustup` stub may also accept only the build invocation below;
the `rustc` stub accepts only `-vV`. All other argv return a distinctive
failure status. The explicit `llvm-objcopy` stub and `cargo` stub on the owned
`PATH` accept only their listed invocation vectors. Each tool appends an
ordered stage/argv record to the owned log and emits a distinct stage marker;
no stub launches a real process. The explicit Arduino CLI path may be a
rejecting logger, but must never be invoked. The sandbox is the only working
directory and artifact path root; tests assert no unexpected files or tool
invocations appear.

| Stage | Executable | Exact argv (with sandbox paths substituted for placeholders) |
| --- | --- | --- |
| Build | owned `rustup` | `run stable cargo build --target thumbv7em-none-eabihf -p board-vm-uno-r4-firmware --bin uno-r4-wifi-serialusb-server --release` |
| Objcopy | explicit owned stub | `-O binary <target-dir>/thumbv7em-none-eabihf/release/uno-r4-wifi-serialusb-server <target-dir>/thumbv7em-none-eabihf/release/uno-r4-wifi-serialusb-server.bin` |
| Smoke | owned `cargo` | `run -p board-vm-cli --bin board-vm -- smoke --port <sentinel> --baud 115200 --timeout-ms 1000` |

The bounded scenario matrix is:

| Scenario | Stub behavior | Required public result |
| --- | --- | --- |
| All stages succeed | Build, objcopy, smoke return zero | CLI exits zero; invocation records are `rustup which`, `rustc -vV`, build, objcopy, smoke, in that order; all three stage markers appear. |
| Build fails | Build stub returns 41 | CLI exits 41; only `rustup which`, `rustc -vV`, and build are recorded; objcopy and smoke are absent. |
| Objcopy fails | Build succeeds; objcopy returns 42 | CLI exits 42; only startup lookups, build, and objcopy are recorded; smoke is absent. |
| Smoke fails | Build and objcopy succeed; smoke returns 43 | CLI exits 43; `rustup which`, `rustc -vV`, build, objcopy, and smoke are recorded in order. |

Failure cases must also observe the command-failure diagnostic and must not
observe a marker or log record for any later stage. The fake port is passed only
to the smoke stub. No scenario passes `--upload`; therefore `arduino-cli`,
bootloader touch, and serial-port enumeration must not run. Do not introduce a
test hook or change production behavior to route these commands.

As an independent semantic control, run each short-circuit expectation against
an isolated source copy with its own Cargo target directory and one deliberately
wrong CLI gate at a time: (a) continue after a failing build and verify the
build-failure case detects the unexpected objcopy/smoke; (b) continue after a
failing objcopy and verify the objcopy-failure case detects the unexpected
smoke; (c) treat a failing smoke command as success and verify the smoke-failure
case detects the wrong exit status. Keep mutant source/build outputs separate
from the normal and coverage targets, and record the source and executable
hashes and named failing oracle. These controls validate the scenario
assertions; they are not product features or coverage exclusions.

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
Do not add cases solely to reach the repository's percentage floor; if safe
host-only behavior cannot bring the complete package over that floor, report
the measured gap without claiming package qualification.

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
contains only owned logging stubs for `rustup`, `rustc`, and `cargo`, plus a
rejecting `llvm-objcopy` sentinel; all explicit tool paths also point inside
that test's temporary directory. The stubs may answer the startup
`rustup which --toolchain stable rustc` and `rustc -vV` lookups and must log every
invocation. In the help, unknown-option, and print-only scenarios, they reject
any invocation beyond those two startup lookups. In execution scenarios, they
accept only the exact tool vectors listed below and return the scenario's
controlled status; all other invocations fail. The parent test must not modify
its own environment. The integration target uses Unix shell stubs and process
groups, so it is Unix-only and does not qualify native Windows CLI execution.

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
`PATH` accept only their listed invocation vectors. The PATH `llvm-objcopy`
sentinel rejects every invocation and is included only to catch an accidental
fallback from an explicit path. Each tool appends an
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

### No-smoke success and executable-start refusal

Also exercise these two distinct public CLI behaviors with the same actual
binary, owned stubs, and timeout/capture supervisor:

| Scenario | Stub and CLI setup | Required public result |
| --- | --- | --- |
| Build and objcopy succeed without smoke | Run with explicit sandbox paths, `--port <sentinel>`, and no `--smoke` or `--upload`; both stage stubs return zero. | CLI exits zero; ordered records are `rustup which`, `rustc -vV`, build, and objcopy only; no cargo/smoke, Arduino CLI, bootloader, or serial-port path runs. |
| Explicit objcopy executable is missing | Run with `--smoke --port <sentinel>` and no `--upload`; the build stub succeeds. Pass `--objcopy` a sandbox-local path that does not exist. Keep a rejecting owned `llvm-objcopy` sentinel on `PATH`. | CLI exits 1 and reports `failed to start command`; output shows the explicit missing path. Only `rustup which`, `rustc -vV`, and build are logged; no objcopy sentinel or cargo/smoke invocation occurs, and no fallback to a PATH executable is attempted. |

The no-smoke case deliberately supplies a fake port but omits `--smoke`, so a
port value alone cannot imply a smoke run. The missing-executable case uses an
explicit path containing a directory separator; it must fail at process launch
and must not attempt the PATH sentinel. Both cases omit `--upload` and use only
owned files and stubs.

Add two independent source-mutant controls for these assertions: (d) change the
smoke gate so a nonempty port triggers smoke even when `--smoke` is absent; the
no-smoke case must detect an unexpected cargo record. (e) on explicit objcopy
launch failure, retry by the bare name `llvm-objcopy`; the missing-executable
case must detect the PATH sentinel invocation as its primary oracle. Capture
the child status and invocation log before asserting, so the mutant receipt can
also record the wrong status produced by the sentinel (94) without losing the
sentinel evidence to an earlier assertion panic. Run each mutant from its own
source copy and unique Cargo target, separate from normal and coverage targets,
and retain source/executable hashes and named failing oracles.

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

### Missing-port smoke refusals

Exercise two additional public CLI behaviors with the actual binary and the
same bounded owned-stub harness. Both scenarios set the paths for every
invoked tool explicitly, omit `--upload`, run with an owned temporary working
directory, and use no real tool, serial-device enumeration, bootloader touch,
hardware, or port. The
CLI performs its normal startup `rustup which --toolchain stable rustc` and
`rustc -vV` resolver calls. In the print-only case, stubs are in read-only mode
and reject any later invocation. In the execution case, only the exact build
and objcopy vectors below are accepted; cargo/Arduino CLI invocations are
logged and rejected. `fill_host_defaults` may inspect the isolated PATH for
optional compiler executables, but this is filesystem lookup only; PATH
contains only the owned stubs and no serial enumeration occurs.

| Scenario | CLI setup and expected stub behavior | Required public result |
| --- | --- | --- |
| Print-only smoke with no port | Pass `--print-only --smoke` and explicit `--rustc`, `--target-dir`, `--objcopy`, and `--arduino-cli`; omit `--port` and `--upload`. Stubs permit only the two startup resolver lookups. | Exit 2; stderr contains `--port is required with --smoke` and usage; stdout is empty (no planned command is printed); log contains only `rustup which` and `rustc -vV`; no stage or other tool invocation occurs. |
| Executed smoke with no port | Pass `--smoke` and explicit `--rustc`, `--target-dir`, `--objcopy`, and `--arduino-cli`; omit `--port` and `--upload`. In execute mode, build and explicit objcopy stubs return zero for their exact vectors. | Exit 2 after successful build and objcopy; stderr contains `--port is required with --smoke` and usage; log contains startup resolver calls, build, and objcopy only, in that order. Build and objcopy markers appear; no cargo smoke, Arduino CLI, bootloader touch, or serial path is invoked. |

In each case, compare the entire ordered invocation log including argc and each
argv field. The first test's expected log is exactly the two startup resolver
records. The second test's expected log is those records followed by the
existing exact build and objcopy records from the orchestration matrix. Also
assert the expected status, diagnostic, usage, stdout/marker behavior, and that
the sandbox contains no unexpected files. These are missing-port refusals,
distinct from command-launch and stage-failure behavior above.

Add isolated semantic controls for both assertions: (f) make `command_plan`
omit smoke validation when `self.port` is absent (for example, condition the
smoke addition on `self.port.is_some()`); the print-only test must detect the
wrong success status, missing refusal, and planned-command output. (g) make
`smoke_port_after_upload_output` return an empty port instead of `MissingPort`
when no upload-discovered or configured port exists; the execution test must
detect the unexpected cargo smoke invocation as its primary oracle and also
retain the wrong child status and missing-port diagnostic observations. Run
each mutant from its own isolated source copy and unique target, hash the
mutated source/test/binary inputs before execution, and retain the named
failing oracle. These controls test refusal and side-effect assertions; they
are not product behavior or coverage exclusions.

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

# board-vm-cli

Command-line smoke tools for Board VM hardware sessions.

The first command surface is intentionally small:

```sh
cargo run -p board-vm-cli --bin board-vm -- list-ports
```

```sh
cargo run -p board-vm-cli --bin board-vm -- smoke \
  --port /dev/cu.usbmodem... \
  --baud 115200 \
  --timeout-ms 1000
```

```sh
cargo run -p board-vm-cli --bin board-vm -- smoke \
  --endpoint serial:///dev/cu.usbmodem... \
  --board uno-r4-wifi \
  --baud 115200 \
  --timeout-ms 1000
```

```sh
cargo run -p board-vm-cli --bin board-vm -- smoke \
  --endpoint tcp://board-vm.local:4170 \
  --timeout-ms 1000
```

```sh
cargo run -p board-vm-cli --bin board-vm -- smoke \
  --endpoint 'ble://AA:BB:CC:DD:EE:FF?service=6e400001-b5a3-f393-e0a9-e50e24dcca9e&write=6e400002-b5a3-f393-e0a9-e50e24dcca9e&notify=6e400003-b5a3-f393-e0a9-e50e24dcca9e' \
  --timeout-ms 1000
```

```sh
cargo run -p board-vm-cli --bin board-vm -- repl \
  --port /dev/cu.usbmodem... \
  --baud 115200 \
  --timeout-ms 1000
```

```sh
cargo run -p board-vm-cli --bin board-vm -- eject blink \
  --out /tmp/board_vm_blink.rs \
  --boot-policy run-if-no-host
```

`smoke` opens the selected serial device or endpoint, sends `HELLO`, queries
capabilities, uploads the standard onboard LED blink module, starts it with
a bounded instruction budget, verifies the board still answers `PING`, and
then sends `STOP` to prove host control is recovered. It is transport-hosting
glue only; the board firmware still owns the protocol dispatcher and HAL
behavior. The serial path
asks `board-vm-language-core` for the runtime serial open plan, then applies
CLI `--baud` and `--timeout-ms` overrides before touching the OS port. That
keeps DTR/open-settle, stale-byte clearing, endpoint metadata, and wire
protocol ownership in the Rust target layer while this crate performs the
platform-specific open/read/write call. The endpoint path accepts Rust-owned
serial endpoint metadata (`serial://...`), TCP endpoint metadata (`tcp://...` or
bare `host:port`), and Board VM Bluetooth endpoints (`ble://`, `btspp://`, or
`rfcomm://`) through the Rust-owned transport adapters. Endpoint transport
classification comes from the shared `board-vm-language-core`
`parse_host_endpoint_with_error` summary, so the CLI does not maintain its own
endpoint scheme or parse-error tables. Endpoint connection labels also come
from `host_endpoint_connection_label`, which keeps the serial-only baud label
policy in the shared Rust layer. Endpoint open paths consume
`host_endpoint_session_summary`, so the parsed endpoint metadata and display
label arrive together before this crate touches platform transport APIs. The
smoke report starts with a stable `connection transport=...` field so hardware
logs can distinguish serial, TCP socket, BLE GATT, and RFCOMM runs without
parsing endpoint strings. The default run budget is intentionally small because
the current firmware executes blink bytecode synchronously while it prepares
the run report.

On a serial port, `smoke`, `repl` and the bootloader reboot first get the
line in step (BVM04h 2.2), so a half frame an aborted session left in the
board's decoder does not cost the first command.

`repl` opens the same serial-plan-backed transport, sends `HELLO`, and then
accepts a small interactive command set: `caps`, `upload-blink`, `upload-gpio-read <pin>
[mode]`, `upload-time-now`, `run [budget]`, `blink [budget]`, `gpio-read <pin>
[mode] [budget]`, `time-now [budget]`, `ping`, `stop`, `hello`, `help`, and `quit`.
This is the first language-agnostic host shell: it drives the binary protocol
through the shared client library, while future frontend packages can put
richer syntax on top of the same transport calls. `gpio-read` and `time-now`
print Rust-decoded run-report return values from the board. The endpoint path
uses the same serial, TCP socket, and Bluetooth wire transports as `smoke`,
with loopback coverage for interactive upload/run flows over serial endpoint
metadata, TCP, BLE GATT, and RFCOMM.

`eject blink` writes the current blink MVP as embeddable Rust constants with a
program id, slot, boot policy, BVM module metadata, required capabilities,
bytecode CRC, and BVM module bytes. The command report mirrors that metadata so
language frontends can stay thin over the Rust-owned artifact contract instead
of parsing generated Rust constants. The output is intentionally board-agnostic
so Uno R4, ESP32, Pico, and future firmware backends can consume the same
ejected artifact format while owning their own HAL and startup behavior.

## Driving a board from a program

`board-vm` prints for people. A program that wants to drive a board over pipes
should use [`board-vm-session`](../board-vm-session/README.md), which shares
this crate's endpoints through `open_hardware_stream` (the byte streams, on
which it puts its own per-request deadline) and `open_hardware_transport`.

## Try it without hardware

`board-vm sim` (shorthand for `board-vm repl --endpoint sim://`) runs the REPL
against a simulated board built from `board-vm-loopback`. It speaks the real
protocol and runs the real runtime; only the pins are fake, and every change is
printed as it happens:

```text
$ board-vm sim
connected sim://loopback (simulated board, no hardware) timeout_ms=1000
board-vm> caps
board-vm> blink
upload program_id=1 bytes=36 crc32=0xBAD6949E
[sim] D13 open Output
[sim] D13 HIGH
[sim] sleep 250 ms
[sim] D13 LOW
run program_id=1 status=Running instructions=12 elapsed_ms=250 ...
board-vm> stop
board-vm> quit
$ board-vm eject blink --out blink.rs   # standalone artifact; needs no board
```

`--endpoint sim://` also works on `smoke` and `bootloader-reboot`. A mistyped
REPL line prints an error and re-prompts instead of ending the session.

## Bounded simulation output

The existing `sim://` endpoint retains up to 128 detail events and, for each
exchange, prints up to 24 of those retained events. When more events are
retained, its output uses the source-defined form
`[sim] ... <n> retained events hidden`. If the measured drop delta is positive,
the same line adds `; <n> HAL events dropped`. When a counter is saturated,
inconsistent, or being rebaselined, the summary reports
`HAL event loss unknown (counter saturated or inconsistent)`.
No dropped detail is synthesized, and these messages describe the simulation
observer only.

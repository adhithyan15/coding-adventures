# coding-adventures-board-vm-native

Python sugar over the Rust Board VM language core.

The Python package does not implement request IDs, framing, CRCs, or Board VM
message layouts. Those remain in `board-vm-language-core`, with this package
wrapping that Rust boundary through the repo-local `python-bridge`.

```python
from board_vm_native import FrameBuilder

session = FrameBuilder()  # builds frames; nothing is sent
frames = session.blink(program_id=1, instruction_budget=12).frames
read_frames = session.gpio_read(pin=13, mode="pullup").frames
write_frames = session.gpio_write(pin=13, value=True).frames
open_frames = session.gpio_open(pin=13, mode="output").frames
handle_write_frames = session.gpio_handle_write(value=True).frames
handle_read_frames = session.gpio_handle_read().frames
handle_close_frames = session.gpio_handle_close().frames
now_frames = session.time_now(program_id=2, instruction_budget=12).frames
sleep_frames = session.time_sleep_ms(250, program_id=3, instruction_budget=12).frames
store_frame = session.store_program(program_id=1, slot=0, boot_policy="run-if-no-host").frame
raw_module = session.raw_module(code=b"\x00", max_stack=1)
run_frame = session.run(
    program_id=1,
    instruction_budget=1_000,
    keep_handles=True,
    background=False,
    time_budget_ms=250,
).frame
```

## A board on a serial port

```python
from board_vm_native import Program, SerialTransport, Session

p = Program()
led = p.gpio_open(25, "output")
with p.repeat(5):
    p.write(led, True)
    p.sleep_ms(100)
    p.write(led, False)
    p.sleep_ms(100)
p.close(led)

# console_prefix is only for firmware that prints on the protocol's wire.
with SerialTransport("/dev/cu.usbmodem101", timeout_ms=5_000, console_prefix="#BVM") as port:
    session = Session(transport=port, timeout_ms=5_000)
    session.hello()
    session.upload(module_bytes=p.to_module())
    report = session.run(background=False, instruction_budget=100_000)
    print(report.payload["status"])
```

`connect("raspberry-pi-pico", port="/dev/cu.usbmodem101")` does the same for
you, without the settings above: its first session builds the
`SerialTransport`.

The `with` block runs once, on the host, and writes down instructions;
`p.repeat` becomes a loop on the board. The transport is Rust's
`board_vm_session::link`, so Python has no serial behaviour of its own: the
port is brought into step when it opens, every exchange has a deadline, and it
is closed only when the line is quiet. `port.ping()` returns once the board has
finished printing. `experiments/` holds the hardware runs
(`PYTHONPATH=src python3 experiments/run_workloads.py raspberry_pi_pico <port> 115200`)
and `check_workloads.py`, which shows the benchmark programs are
byte-identical to the Rust bench host's.

## The virtual board (`sim://`)

No hardware is needed to try the SDK. A `sim://` endpoint opens the Rust
virtual board, the one `board-vm --endpoint sim://` uses, inside this process.
Python holds no simulator and no sensor driver.

```python
import board_vm_native as board_vm

# Blink in the background, watch it, stop it.
connection = board_vm.connect(endpoint="sim://uno-r4-wifi")
session = connection.session()
session.blink(pin=13, high_ms=250, low_ms=250)
session.hello()                        # the board goes on between requests
print(connection.transport.events().listed)   # ('gpio_write:13:high', ...)
session.stop()

# A BME280 the scenario wires to bus 0, read by the Rust driver.
sensor = board_vm.connect(endpoint=(
    "sim://board uno-r4-wifi\n"
    "i2c 0 0x76 bme280 temperature_centi_c=2400..2500"
))
reading = sensor.transport.read_bme280(bus=0, address=0x76)
print(reading["temperature"].value / reading["temperature"].scale)
```

| Endpoint | Board | Standing |
|---|---|---|
| `sim://` | `esp32` | unqualified profile |
| `sim://uno-r4-wifi` | Arduino Uno R4 WiFi | mirrors a firmware |
| `sim://esp32`, `sim://pico`, `sim://pico-w` | that board | unqualified profile |
| `sim://<scenario>` | starts `board <profile>`; wires parts and faults (BVM26 section 6) | the profile's |

- The label (`connection.transport.label`) says which standing applies. An
  unqualified profile shows nothing about a real board.
- The endpoint is text, never a path: no file is read, and there is a length
  limit. A `sim://` connection never discovers, lists or opens a serial port,
  and `port=`, `via=`, `transport=`, `flash=` and the like are refused with it.
- The Uno R4 WiFi profile refuses what its firmware refuses: its capability
  reply does not fit a frame (issue #24245), so `connect(..., smoke=True)` and
  `capabilities()` raise `BoardError` there; connect without smoke and ask for
  `smoke(query_caps=False)`. It has no GPIO input either.
- `read_bme280` returns integers with a unit and a scale, or raises
  `SimDeviceError` with the driver's error name in `kind`. It is
  **provisional** until the device layer for real boards (BVM26 section 9,
  P1a), which will replace it. It resets the VM, so a background run ends, and
  it uploads to program slot 1, **replacing the stored program** there.


The native glue (the Rust under `src/`) has no coverage figure: it only runs
inside Python, where the coverage tools here do not see it. Every entry point is
exercised by the `sim://` tests.

## A native failure is an exception

A Rust panic that reached CPython would abort the interpreter. Every function
of the extension is netted where the method table is built (`src/net.rs`), so
it raises `RuntimeError("native_panic: <function> panicked: ...")` instead; a
serial link or simulated board it may have left half changed is closed.

To add a function, write it as a plain `unsafe fn` and list it with
`method!("name", body)`. The tests need a `panic-probe` build (the `BUILD`
makes one, and deletes it afterwards): `tests/test_net.py` makes every
exported function panic.

## Frames

Each frame is a Rust-produced Board VM wire frame ready for a transport to
write to a board. A `Session` talks to a board through any object that exposes
`transact(frame, timeout_ms=...)`.

A `Session` call returns only when the board has done what it asked:

| What came back | Raises |
|---|---|
| an error reply, or a run report saying `faulted` | `BoardError` |
| nothing, another request's reply, or another kind of message | `ProtocolError` |
| a failed link, or no transport at all | `TransportError` |

`ProtocolError` is a `TransportError`, as in the Ruby SDK. A call of several
steps stops at the first that fails. `FrameBuilder` has the same calls and only
builds their frames.

The built-in TCP and stream-backed RFCOMM transports bound received frames and
apply one deadline to each complete response. `Session(max_frame_payload=4096)`
sets the host's local payload limit; after HELLO, outbound and inbound payloads
use the smaller of that limit and the board's advertised limit. This is a
Python-side resource policy, not a new protocol-wide maximum. Injected custom
transports remain responsible for bounding their own reads before returning a
frame. Native BLE uses a separate platform notification path and is not covered
by this TCP/RFCOMM limit or deadline.

The high-level `connect()` helpers resolve devices and connection choices
through the Rust-owned target/discovery metadata too:

```python
from board_vm_native import connect

board = connect("esp32", flash=True, firmware_image="board-vm-esp32.bin")
wifi_board = connect("uno-r4-wifi", via="Wi-Fi", transport=wifi_endpoint)
```

`via=` accepts friendly names such as `"serial"`, `"Wi-Fi"`, and `"BLE"`.
`pick_connection=True` prints the board's available transports for REPL flows.
Until the host Wi-Fi/Bluetooth endpoint layers land, wireless choices require
an injected transport object instead of falling back to a serial port.

`run()` is configurable sugar over Rust-owned RUN wire-frame construction:
Python can request reset/background/keep-handle behavior or pass a raw flag
mask, but `board-vm-language-core` owns the actual payload encoding.

`time_now()` uploads a Rust-built `time.now_ms` module and returns the board's
millisecond clock through Rust-decoded run-report values when the transport
returns a response.

`time_sleep_ms()` uploads a Rust-built `time.sleep_ms` module and runs it; the
duration argument is Python sugar over a Rust-owned bytecode module builder.

GPIO reads follow the same path: Python resolves friendly mode names, while
the GPIO-read module bytes, request IDs, frames, and response decoding stay in
Rust.

GPIO writes are also one-shot Rust-built modules:

```python
session.gpio_write(pin=13, value=True)
session.gpio_high(pin=13)
session.gpio_low(pin=13)
```

For REPL-style sessions that keep a handle open across calls, the handle helpers
use Rust-built modules that operate on the VM's top stack handle. `gpio_open()`
duplicates the opened handle so the host can see it in the decoded run report
while the VM keeps the original handle for later `gpio_handle_read()`,
`gpio_handle_write()`, and `gpio_handle_close()` calls.

The REPL-style sugar is intentionally thin as well:

```python
session = FrameBuilder()  # or a Session with a transport
session.run_command("store-program 1 0 run-if-no-host")
session.run_command("gpio-read 13 pullup 24")
session.run_command("gpio-write 13 high 24")
session.run_command("gpio-open 13 output 24")
session.run_command("gpio-handle-write high 24")
session.run_command("gpio-handle-read 24")
session.run_command("gpio-handle-close 24")
session.run_command("time-sleep-ms 250 24")
session.run_command("stop")
```

Python parses the friendly command text, then delegates module construction,
request IDs, framing, and response decoding to `board-vm-language-core` through
the repo-local `python-bridge` extension.

For lower-level language experiments, `raw_module(code:, max_stack:, flags:,
const_pool:)` still routes through Rust. Python supplies bytecode bytes, while
`board-vm-language-core` owns the BVM header, length encoding, validation, and
upload framing. `code` and `const_pool` accept `bytes` or `bytearray`; Python
snapshots both inputs before calling the native module builder and rejects
other types with `TypeError` without invoking conversion hooks. The
`upload_raw_module()` helper applies the same input contract before dispatching
upload frames.

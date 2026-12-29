# coding_adventures_board_vm

Ruby DSL for Board VM hardware sessions.

Ruby is syntax sugar over the Rust Board VM host core. It should not carry its
own implementation of request ids, CRCs, COBS framing, payload encoders, or
binary message layouts. Those pieces live in Rust crates, with
`board-vm-language-core` providing the shared Rust boundary that native bridge
packages wrap. Ruby should go through a `ruby-bridge` extension, Python through
`python-bridge`, and other languages through their repo-local bridge packages.

The first target is the Arduino Uno R4 WiFi. The DSL keeps the frontend shape
language-level and board-agnostic, while the implementation delegates the
board-specific pieces to the Rust packages that already know how to build,
flash, and speak the Board VM protocol.

```ruby
require "coding_adventures_board_vm"

CodingAdventures::BoardVM.uno_r4_wifi(
  port: "/dev/cu.usbmodem1101",
  flash: true,
  arduino_core: "#{Dir.home}/Library/Arduino15/packages/arduino/hardware/renesas_uno/1.5.3",
  arm_toolchain_bin: "/opt/homebrew/bin",
  bossac_path: "/tmp/arduino-bossa/bin"
) do |board|
  board.led.blink
end
```

`flash: true` builds and uploads the Rust SerialUSB Board VM server firmware by
running the Uno R4 artifact helper:

```sh
cargo run -p board-vm-uno-r4-firmware --bin uno-r4-wifi-serialusb-artifact -- --upload ...
```

The helper output is inspected for Arduino CLI's `New upload port:` handoff so
subsequent Ruby DSL commands use the runtime CDC port when the board
re-enumerates.

The gem now ships a `board_vm_native` extension built with `ruby-bridge`. That
extension exposes `CodingAdventures::BoardVM::Native::Session`, whose methods
return binary Ruby strings produced by `board-vm-language-core`:

```ruby
session = CodingAdventures::BoardVM::Native::Session.new
frames = session.blink_upload_run_frames(1, 12, 13, 250, 250, 4)
```

Each element in `frames` is a COBS/CRC-framed Board VM request ready for a
transport to write to the board. Ruby owns the friendly shape; Rust owns the
wire bytes.

## The virtual board (`sim://`)

No hardware is needed to try the DSL. A `sim://` endpoint opens the Rust
virtual board, the one `board-vm --endpoint sim://` uses, inside this process.
Ruby holds no simulator and no sensor driver.

```ruby
require "coding_adventures_board_vm"
BoardVM = CodingAdventures::BoardVM

# Blink in the background, watch it, stop it.
connection = BoardVM.connect(endpoint: "sim://uno-r4-wifi")
session = connection.session
session.blink(pin: 13, high_ms: 250, low_ms: 250)
session.hello                          # the board goes on between requests
p connection.transport.events.listed   # ["gpio_write:13:high", ...]
session.stop

# A BME280 the scenario wires to bus 0, read by the Rust driver.
sensor = BoardVM.connect(endpoint:
  "sim://board uno-r4-wifi\ni2c 0 0x76 bme280 temperature_centi_c=2400..2500")
reading = sensor.transport.read_bme280(bus: 0, address: 0x76)
p reading["temperature"].value.fdiv(reading["temperature"].scale)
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
  and `port:`, `via:`, `transport:`, `flash:` and the like are refused with it.
- The Uno R4 WiFi profile refuses what its firmware refuses: its capability
  reply does not fit a frame (issue #24245), so `smoke: true` on `connect`
  raises `BoardError` there, as on the board; connect without it and ask for
  `smoke!(query_caps: false)`. It has no GPIO input either.
- `read_bme280` returns integers with a unit and a scale, or raises
  `SimDeviceError` with the driver's error name in `kind`. It is
  **provisional** until the device layer for real boards (BVM26 section 9,
  R1), which will replace it. It resets the VM, so a background run ends, and
  it uploads to program slot 1, **replacing the stored program** there.


The native glue (the Rust under `ext/`) has no coverage figure: it only runs
inside Ruby, where the coverage tools here do not see it. Every entry point is
exercised by the `sim://` tests.

## A board on a serial port

```ruby
BoardVM = CodingAdventures::BoardVM

transport = BoardVM::SerialTransport.new(
  port: "/dev/cu.usbmodem101", timeout_ms: 5_000,
  console_prefix: "#BVM" # only for firmware that prints on the same wire
)
board = BoardVM.connect(board: :raspberry_pi_pico, port: transport.port, transport: transport)
session = board.session

blink = BoardVM::Program.build do |p|
  led = p.gpio_open(25, :output)
  p.repeat(5) do
    p.write(led, true)
    p.sleep_ms(100)
    p.write(led, false)
    p.sleep_ms(100)
  end
  p.close(led)
end

session.upload(module_bytes: blink.to_module)
puts session.run(background: false, budget: 100_000).payload["status"]
transport.close
```

The block runs once, on the host, and writes down instructions; `p.repeat`
becomes a loop on the board. The transport is Rust's
`board_vm_session::link`, so Ruby has no serial behaviour of its own: the port
is brought into step when it opens, every exchange has a deadline, and it is
closed only when the line is quiet. `ping` returns once the board has finished
printing. `experiments/` holds the hardware runs
(`ruby -Ilib experiments/run_workloads.rb raspberry_pi_pico <port> 115200`)
and `check_workloads.rb`, which shows the benchmark programs are byte-identical
to the Rust bench host's.

In the first example above, `board.led.blink` creates a
`CodingAdventures::BoardVM::Native::Session`, sends `HELLO`, queries
capabilities, uploads the standard blink module, and starts it through the
Rust-owned binary protocol. By default the Ruby DSL opens the configured serial
device, writes the Rust-produced wire frames, and waits for framed responses.
Responses are decoded by the same Rust language core into Ruby hashes for
`HELLO_ACK`, capability reports, upload acknowledgements, and run reports, while
the raw wire frames and raw response bytes remain available from the returned
session result for debugging.
Some deployed firmware starts the background blink loop without sending a final
run report; `board.led.blink` treats that response timeout as a successful
background start, so the final `:run` result may have no raw or decoded
response. Use `board.session.stop(timeout_ms: 10_000)` to stop a running loop,
then `board.gpio.low(pin: 13)` if you want to leave the onboard LED off.
Tests and alternate runtimes can inject any transport object that responds to
`transact(frame, timeout_ms:)` or `write(frame)`.

Scripts can avoid hard-coded serial paths when the board is discoverable:

```ruby
CodingAdventures::BoardVM.esp32(flash: true, firmware_image: "board-vm-esp32.bin") do |board|
  board.led.blink
end
```

`connect` resolves the board/device through the Rust-owned discovery metadata.
Connection options are also selected from the Rust target registry:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(via: :wifi, transport: wifi_endpoint) do |board|
  board.session { |vm| vm.hello }
end
```

`via:` accepts friendly names such as `:serial`, `"Wi-Fi"`, and `"BLE"`.
`pick_connection: true` prints the board's available transports and lets a REPL
user choose one. Until the host Wi-Fi/Bluetooth endpoint layers land, wireless
choices require an injected transport object; they never silently fall back to a
serial port.

`time.now_ms` follows the same path and returns through Rust-decoded run-report
values:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  result = board.time.now_ms
  millis = result.results.last.decoded_response["payload"]["returns"].first["value"]
end
```

`time.sleep_ms` is exposed as a one-shot Rust-built module too:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  board.time.sleep_ms(250)
end
```

GPIO reads follow the same path:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  result = board.gpio.read(pin: 13, mode: :pullup)
  value = result.results.last.decoded_response["payload"]["returns"].first["value"]
end
```

Ruby selects a friendly mode name, while the module bytes, wire frames, and
decoded responses are still generated by `board-vm-language-core`.

GPIO writes are one-shot Rust-built modules too:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  board.gpio.write(pin: 13, value: :high)
  board.gpio.low(pin: 13)
end
```

For REPL-style sessions, the Ruby surface exposes named commands while keeping
the same Rust-owned protocol boundary:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  board.session do |vm|
    vm.hello
    vm.capabilities
    vm.run_command("blink 24")
    vm.run_command("store-program 1 0 run-if-no-host")
    vm.run_command("gpio-read 13 pullup 24")
    vm.run_command("gpio-write 13 high 24")
    vm.run_command("time-now 24")
    vm.run_command("time-sleep-ms 250 24")
  end
end
```

`hello`, `capabilities`, `upload_blink`, `store_program`, `upload_gpio_read`,
`upload_time_now`, `upload_time_sleep_ms`, `upload_gpio_write`,
`upload_gpio_open`, `upload_gpio_handle_read`, `upload_gpio_handle_write`,
`upload_gpio_handle_close`, `run`, `stop`, `blink`, `gpio_read`, `gpio_write`,
`gpio_open`, `gpio_handle_read`, `gpio_handle_write`, `gpio_handle_close`,
`time_now`, `time_sleep_ms`, and `run_command` return dispatch results with the
Rust-produced frame, optional raw response bytes, and optional Rust-decoded
response hash. The text command parser is Ruby sugar only; every dispatched
frame still comes from
`CodingAdventures::BoardVM::Native::Session`.

`run` also accepts protocol-level options without moving protocol work into
Ruby:

```ruby
board.session do |vm|
  vm.run(program_id: 1, keep_handles: true, background: false, time_budget_ms: 250)
end
```

Ruby turns friendly keywords into a flag mask; the RUN request payload and wire
frame are still built by `board-vm-language-core`.

For REPL-style GPIO sessions, Ruby can keep a VM stack handle open across
commands:

```ruby
board.session do |vm|
  vm.gpio_open(pin: 13, mode: :output)
  vm.gpio_handle_write(value: :high)
  vm.gpio_handle_read
  vm.gpio_handle_close
end
```

Those calls still upload and run Rust-built modules. The open module duplicates
the handle so the host can receive it in the decoded run report while the VM
keeps the original as the top stack value for later read/write/close helpers.

Capability reports can be lifted into Ruby objects after Rust decodes the board
response:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  descriptor = board.capabilities
  descriptor.supports?("gpio.write")
  descriptor.bytecode_capabilities.map(&:name)
  descriptor.protocol_features.map(&:name)
end
```

The descriptor exposes board/runtime ids, VM limits, store-program support, and
capability groups such as `gpio`, `time`, and `program`. Capability flag names
and booleans are supplied by the Rust language core, keeping Ruby out of the
protocol-bit interpretation business.

For lower-level language experiments, Ruby can pass raw bytecode while still
leaving module framing to Rust:

```ruby
board.session do |vm|
  module_bytes = vm.raw_module(code: "\x00".b, max_stack: 1)
  vm.upload(program_id: 42, module_bytes: module_bytes)
end
```

`raw_module` is still sugar over `CodingAdventures::BoardVM::Native::Session`;
the BVM header, length encoding, validation, and upload frames are produced by
`board-vm-language-core`.

## Errors

A Rust panic that reached Ruby's C frames would abort the process. Every method
of the extension is netted where it is defined (`ext/board_vm_native/src/net.rs`),
so it raises `RuntimeError("native_panic: <method> panicked: ...")` instead; a
serial link or simulated board it may have left half changed is closed. To add
a method, write its body as a plain `fn` and define it with `method!` or
`module_function!`. `rake test` needs a `panic-probe` build, which makes every
method panic; `rake test_and_remove_probes` deletes that library afterwards.

Mistakes in a program are reported before a single byte reaches the board, so a
typo never leaves the board half-programmed. A misspelled method is an ordinary
`NoMethodError` (there is no `method_missing`).

| Error | Meaning |
|---|---|
| `ArgumentError` | wrong type, range, arity, keyword, or a stray block |
| `UnsupportedCapabilityError` | the board does not advertise the operation |
| `SessionClosedError` | the session or connection was `close`d |
| `TransportError` | the link failed or timed out |
| `ProtocolError` (a `TransportError`) | corrupt, missing, or echoed reply |
| `BoardError` | the board refused a request, or the program faulted |

`connection.close` releases the link. A transport object that only has `write`
is fire-and-forget: its results carry no response, so they confirm nothing. A
custom `transact` must return the reply or raise. `board.led.blink` still
tolerates a missing report for its background RUN, as described above.

The DSL also exposes the current board-agnostic blink ejection path:

```ruby
CodingAdventures::BoardVM.uno_r4_wifi(port: "/dev/cu.usbmodem1101") do |board|
  board.eject.blink(to: "src/ejected_blink.rs", boot_policy: :run_if_no_host)
end
```

That writes Rust constants for the blink MVP. Board-specific firmware, such as
the Uno R4 ejected runner, decides how to validate and execute those constants.

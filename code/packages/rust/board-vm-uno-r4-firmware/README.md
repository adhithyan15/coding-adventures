# board-vm-uno-r4-firmware

Uno R4 firmware smoke test for the Board VM runtime.

This crate embeds the BVM1 blink module and provides firmware binaries for Uno
R4 WiFi bring-up. The early probes check the Rust target, linker script, GPIO
mapping, runtime, and in-memory stream path. `uno-r4-wifi-uart-server` is the
first interactive firmware: it serves Board VM wire frames over the Uno R4 WiFi
SCI9 UART route exposed by `board-vm-uno-r4-uart`.

Host-side validation:

```sh
cargo test -p board-vm-uno-r4-firmware
```

Target compile from the Rust workspace root:

```sh
rustup target add thumbv7em-none-eabihf
cargo build --target thumbv7em-none-eabihf --bin uno-r4-vm-blink-smoke --release
```

If `cargo` comes from Homebrew or another non-rustup toolchain but the target was
installed with rustup, force cargo to use rustup's `rustc`:

```sh
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf --bin uno-r4-vm-blink-smoke --release
```

The resulting ELF is under:

```text
target/thumbv7em-none-eabihf/release/uno-r4-vm-blink-smoke
```

`uno-r4-wifi-ejected-blink` is the first board-specific ejection runner. It
loads the constants in `src/ejected_blink.rs`, validates their BVM module
metadata against the Uno R4 backend capabilities, and applies the artifact boot
policy before running it directly on boot without a host protocol session:

```sh
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf --bin uno-r4-wifi-ejected-blink --release
```

The constants match the output shape produced by:

```sh
cargo run -p board-vm-cli --bin board-vm -- eject blink --out src/ejected_blink.rs
```

Host-side tests re-run the Rust eject generator and compare the generated
artifact against the embedded constants, so firmware changes catch stale
ejected blink metadata before flashing hardware.

The firmware crate also exposes a compact ejected-artifact summary, letting
board-specific startup paths inspect the embedded program id, slot, boot policy,
module metadata, CRC, capability count, and byte length without parsing the raw
generated constants. Host-side tests compare that firmware summary against the
target-independent `board-vm-eject` artifact summary, so the board-specific view
cannot drift from the Rust-owned eject contract.

The ejected boot-plan helper validates the embedded artifact and returns the
checked summary together with the board startup action, so firmware entrypoints
do not need to interpret raw boot-policy constants separately from artifact
metadata validation. The stricter validated boot-plan path also checks the
artifact against the board capability set and maximum stack before startup code
acts on that plan. The runtime handoff keeps that validated plan together with
the parsed BVM module, so the boot runner uses one board-checked artifact view
for both store-only decisions and direct execution. The checked boot-run result
returns that plan with the optional runtime report, letting diagnostics describe
whether startup validated-and-ran or validated-and-skipped a store-only artifact.
Its compact summary preserves the boot plan plus run status, instruction count,
and open-handle count when execution happened, without inventing a second
artifact interpretation path. Startup diagnostics can also capture failures as
the embedded program summary plus the firmware smoke error, and preserve the
checked boot plan when failure happens after validation. Their compact summary
normalizes completed and failed boot attempts into one board-facing status shape,
so a board-specific entrypoint can report what happened without re-parsing the
generated constants or duplicating enum-specific reporting logic. The summary
also classifies that status as ran, store-only skip, validation failure, or
runtime failure, keeping optional-field interpretation inside the firmware crate.
Firmware smoke errors expose a compact kind for board-facing reports, so callers
can group validation, runtime, metadata, CRC, capability, format, and boot-policy
failures without matching every detailed error payload themselves. Those status
and error-kind values also provide stable snake_case labels for compact serial,
CLI, or host logs without duplicating Rust enum formatting outside the firmware
crate.

The ejected artifact stays board-agnostic; this firmware binary is the Uno R4
backend that decides how to validate and execute it.

The crate injects the Cortex-M `link.x` linker script for each firmware binary
and an Uno R4 sketch-slot `memory.x` from `build.rs`, so the firmware keeps its
vector table and text sections even when built from the workspace root. The
flash origin is `0x4000`, matching the Arduino Renesas core's bootloader-managed
sketch region.

To produce the bootloader-ready binary:

```sh
"$(dirname "$(rustup which rustc)")/../lib/rustlib/aarch64-apple-darwin/bin/llvm-objcopy" \
  -O binary \
  target/thumbv7em-none-eabihf/release/uno-r4-vm-blink-smoke \
  target/thumbv7em-none-eabihf/release/uno-r4-vm-blink-smoke.bin
```

On an Uno R4 WiFi, the built-in D13 LED is RA4M1 `P102`; the Uno R4 Minima maps
D13 differently, to `P111`, and should use a separate Minima smoke backend. For
the WiFi board, upload through Arduino CLI with the board's serial port and the
Arduino-patched BOSSA uploader:

The smoke backend configures `P102` directly through the RA4M1 PFS and PORT
registers. Arduino's Uno R4 WiFi bootloader leaves `LED_BUILTIN` in a PWM
peripheral state, so the firmware must clear peripheral mode before GPIO writes
can drive the visible LED.

The VM's pins are D0 to D19 (input, output, pull-up), each through its own pin
function select register, and the VM's I2C buses are `Wire` on A4/A5 (bus 0)
and `Wire1` on the Qwiic connector (bus 1). The LED matrix, the WiFi module's
link and Serial1 are not numbered pins. BVM26, "Uno R4 WiFi pins and buses",
has the map and its source. I2C needs the linked SerialUSB image.

For hardware bring-up, `uno-r4-wifi-raw-blink-probe` uses the same LED register
driver without the Board VM runtime. Use it to separate reset/vector/GPIO issues
from bytecode runtime issues:

```sh
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf --bin uno-r4-wifi-raw-blink-probe --release
```

`uno-r4-wifi-stream-handshake-probe` validates the board-side protocol path
without requiring USB CDC yet. It creates an in-memory COBS-delimited `HELLO`
request, serves it through `DeviceStreamEndpoint` and the Uno R4 `BoardVmDevice`,
decodes the emitted `HELLO_ACK`, and then blinks the yellow `L` LED. A repeating
three-fast-blink pattern means the stream/protocol/device path passed; a slow
single blink means the probe failed before or during response validation.

```sh
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf --bin uno-r4-wifi-stream-handshake-probe --release
```

`uno-r4-wifi-stream-session-probe` extends the same idea to a complete scripted
session. It feeds `HELLO`, `CAPS_QUERY`, `PROGRAM_BEGIN`, `PROGRAM_CHUNK`,
`PROGRAM_END`, and `RUN` wire frames into the device stream endpoint, verifies
each response, and runs the uploaded blink module through the Uno R4 runtime. A
repeating four-fast-blink pattern means the full scripted upload/run path passed.

```sh
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf --bin uno-r4-wifi-stream-session-probe --release
```

`uno-r4-wifi-uart-server` keeps a `DeviceStreamEndpoint` attached to
`UartByteStream<UnoR4WifiSerialUart>` and serves host requests indefinitely. It
uses the Uno R4 WiFi Arduino `Serial1` route on D22/D23 over SCI9. The built-in
USB-C serial device is Arduino `SerialUSB`, so it will not answer this UART
server until a separate USB CDC transport backend exists. Use a level-compatible
USB-to-UART adapter on D22/D23 for this firmware.

Build the UART server firmware:

```sh
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf --bin uno-r4-wifi-uart-server --release
```

`uno-r4-wifi-serialusb-server` is the matching entrypoint for the built-in
USB-C `SerialUSB` route. It attaches `DeviceStreamEndpoint` to
`UsbCdcByteStream<UnoR4WifiSerialUsb>` and uses the same Uno R4 WiFi board
runtime as the UART server. The reusable server helper is host-tested with a
fake CDC transport so the Board VM wire-frame path is validated before the
Arduino/TinyUSB link layer is wired in. The firmware loop uses the nonblocking
`serve_available()` path so an active background `RUN` can keep advancing in
small instruction slices while the USB host is idle.

The Rust entrypoint now starts Arduino Renesas USB through the `__USBStart()`
C++ ABI symbol exposed by the Arduino core. The `board-vm-uno-r4-usb-cdc`
backend supplies the serial-install descriptor hook and the Uno R4 WiFi USB-C
mux, USB post-initialization hook, and mutable RAM vector-table setup from
Rust, so the final link set does not need Arduino's full `SerialUSB.cpp` object
or WiFi `variant.cpp` just to expose CDC. The RAM vector table matters because
Arduino's `IRQManager.cpp` installs USBFS interrupt handlers dynamically during
`__USBStart()`.

`src/arduino_usb_link.rs` records the Arduino Renesas/TinyUSB link contract for
the built-in USB path: Arduino core version `1.5.3`, FQBN
`arduino:renesas_uno:unor4wifi`, required TinyUSB C objects, `USB.cpp`,
`IRQManager.cpp`, the Arduino GPT/AGT PWM objects, the Uno R4 WiFi `libfsp.a`,
include directories, compile defines, and the Rust-provided C++ ABI hook
symbols. The same bridge exposes FSP-backed PWM writes and ADC reads to the
VM-owned firmware backend. The firmware build script uses the same manifest when
`BOARD_VM_UNO_R4_LINK_ARDUINO_USB=1`, keeping CI independent from a local
Arduino install while giving hardware builds an explicit link path.

Build the firmware library and host-tested server path now:

```sh
cargo test -p board-vm-uno-r4-firmware -- --nocapture
RUSTC="$(rustup which rustc)" rustup run stable cargo build --target thumbv7em-none-eabihf -p board-vm-uno-r4-firmware --lib
```

### Toolchain for the SerialUSB image

The image compiles C and C++ from the Arduino Renesas core, and is built with
exactly the compiler that core installs:

| Part | Version | Where it comes from |
|------|---------|---------------------|
| Arduino Renesas UNO core | 1.5.3 | `arduino-cli core install arduino:renesas_uno@1.5.3` |
| `arm-none-eabi-gcc` and `g++` | 7.2.1 (Arduino package `7-2017q4`, GNU Arm Embedded 7-2017-q4) | installed by the same command, under `packages/arduino/tools/arm-none-eabi-gcc/7-2017q4` |

The build script refuses any other compiler version before compiling anything.
Arduino's macOS build of this compiler is x86_64, so Apple silicon needs
Rosetta. A compiler from `PATH` is not picked up.

Build the SerialUSB server with the Arduino/TinyUSB link path enabled:

```sh
BOARD_VM_UNO_R4_LINK_ARDUINO_USB=1 \
BOARD_VM_UNO_R4_ARDUINO_CORE="$HOME/Library/Arduino15/packages/arduino/hardware/renesas_uno/1.5.3" \
RUSTC="$(rustup which rustc)" \
rustup run stable cargo build \
  --target thumbv7em-none-eabihf \
  -p board-vm-uno-r4-firmware \
  --bin uno-r4-wifi-serialusb-server \
  --release
```

The build script compiles the manifest's Arduino/TinyUSB/PWM/ADC C/C++ sources into
a small archive under Cargo's `OUT_DIR`, links it with the Uno R4 WiFi
`libfsp.a` for `uno-r4-wifi-serialusb-server`, and leaves the other firmware
binaries on the pure-Rust link path. With that link enabled, the SerialUSB
server swaps in the PWM-capable firmware backend and advertises `pwm.write` for
the board's PWM-capable digital pins plus `adc.read` for A0-A5.
`BOARD_VM_UNO_R4_ARM_GCC`, `BOARD_VM_UNO_R4_ARM_GXX` and
`BOARD_VM_UNO_R4_ARM_AR` name the tools when they are not inside the Arduino
data directory; the version check still applies.

For the built-in USB route, the host artifact helper wraps the repeatable
hardware path: build the linked SerialUSB firmware, convert the ELF to the
bootloader `.bin`, optionally upload it with Arduino CLI, and optionally run the
Board VM smoke session. When `--upload` and `--smoke` are used together, the
helper follows Arduino CLI's reported `New upload port` so the smoke session
targets the runtime CDC port after the board re-enumerates. Use `--print-only`
first to inspect the static command plan:

```sh
cargo run -p board-vm-uno-r4-firmware --bin uno-r4-wifi-serialusb-artifact -- \
  --print-only \
  --core "$HOME/Library/Arduino15/packages/arduino/hardware/renesas_uno/1.5.3" \
  --arm-toolchain-bin /opt/homebrew/bin \
  --port /dev/cu.usbmodem... \
  --upload \
  --smoke
```

When the Arduino Renesas core and a compatible ARM GCC toolchain are available,
drop `--print-only` to produce
`target/thumbv7em-none-eabihf/release/uno-r4-wifi-serialusb-server.bin`, flash
it, follow the post-upload runtime port, and run the host smoke path:

```sh
cargo run -p board-vm-uno-r4-firmware --bin uno-r4-wifi-serialusb-artifact -- \
  --core "$HOME/Library/Arduino15/packages/arduino/hardware/renesas_uno/1.5.3" \
  --arm-toolchain-bin /opt/homebrew/bin \
  --port /dev/cu.usbmodem... \
  --upload \
  --smoke
```

The helper discovers Rust's bundled `llvm-objcopy`, the stable rustup `rustc`,
and `arm-none-eabi-*` tools on `PATH` when available. When `--core` points at an
installed Arduino Renesas UNO core, it also discovers Arduino's packaged
`bossac` root and passes it to Arduino CLI as the upload tool path. On Apple
Silicon this keeps the upload path on Arduino's patched BOSSA build; install
Rosetta if that packaged uploader is x86-only. Override `--rustc`, `--arm-gcc`,
`--arm-gxx`, `--arm-ar`, `--objcopy`, `--arduino-cli`,
`--bossac-path`, `--target-dir`, `--baud`, or `--timeout-ms` for local tooling
differences. Before upload, the helper performs the Arduino-compatible
1200-baud bootloader touch on the requested port and waits for the UNO R4 WiFi
bootloader USB identity before invoking Arduino CLI. It no longer treats an
unchanged runtime port as flashable after a failed touch; if the bootloader PID
does not appear, retry with a manual double-tap or tune
`--bootloader-touch-timeout-ms`, `--bootloader-touch-settle-ms`, and
`--bootloader-port-wait-ms` for local USB timing. Pass `--no-bootloader-touch`
only when the board is already in bootloader mode.

After flashing any Board VM server image manually, run the host smoke test
against the adapter serial port:

```sh
cargo run -p board-vm-cli --bin board-vm -- smoke \
  --port /dev/cu.usbmodem... \
  --baud 115200 \
  --timeout-ms 1000
```

For the original `uno-r4-vm-blink-smoke` image, upload the bootloader `.bin`
directly:

```sh
arduino-cli upload \
  -p /dev/cu.usbmodem... \
  -b arduino:renesas_uno:unor4wifi \
  -i target/thumbv7em-none-eabihf/release/uno-r4-vm-blink-smoke.bin
```

On Apple Silicon systems without Rosetta, Arduino's packaged macOS `bossac`
may be x86-only. Prefer installing Rosetta so the helper can keep using
Arduino's packaged patched uploader. If a native uploader is still required,
build Arduino's patched BOSSA locally and override the tool path when uploading:

```sh
git clone --depth 1 https://github.com/arduino/BOSSA.git /tmp/arduino-bossa
make -C /tmp/arduino-bossa bossac \
  CXX=clang++ \
  VERSION=1.9.1-arduino2-3-g37600d1 \
  CXXFLAGS="-arch arm64 -mmacosx-version-min=11.0 -Wno-error=unqualified-std-cast-call -Wno-error=vla-cxx-extension" \
  LDFLAGS="-arch arm64 -mmacosx-version-min=11.0"

arduino-cli upload \
  -p /dev/cu.usbmodem... \
  -b arduino:renesas_uno:unor4wifi \
  -i target/thumbv7em-none-eabihf/release/uno-r4-vm-blink-smoke.bin \
  --upload-property runtime.tools.bossac-1.9.1-arduino5.path=/tmp/arduino-bossa/bin
```

## C++ constructors and the image check

cortex-m-rt goes straight to `main`, so the firmware runs the C++ global
constructors itself: `board_vm_init_array.x` keeps their table in flash and
every image calls `constructors::board_vm_run_constructors` first. Without it
the Arduino core's `Wire`, `Wire1` and `SPI` are zeroed memory (#24278).

`uno-r4-image-check` reads linked images and fails unless everything loads
inside the sketch's flash (so `objcopy -O binary` stays under 240 KiB), the
constructor table is in flash and bounded by the walker's symbols, the
walker is called, and at least 8 KiB of flash is left free. The package `BUILD` runs it on the images that need no
Arduino core, including `uno-r4-constructor-probe`, which has a constructor;
the artifact tool runs it on the SerialUSB image before `objcopy`.

```sh
cargo run -p board-vm-uno-r4-firmware --bin uno-r4-image-check -- <elf>...
```


## The clock probe

`uno-r4-clock-probe` runs no VM and no check. It reads `SCKSCR`, `SCKDIVCR`, `OFS1`,
`HOCOCR2`, `HOCOUTCR` and `LOCOUTCR` and repeats them for ever over the board's USB cable (SCI9 through
the ESP32-S3 bridge, 115200 8N1) and as blinks of D13:

```text
BVMCLK SCKSCR=00 SCKDIVCR=10000100 OFS1=FFFFCFFF HOCOCR2=20
BVMCLK HOCOUTCR=00 LOCOUTCR=00
```

Flash it when a board refuses `RUN` with `boot clock: ...` (BVM26 check 11).
The lines above are the expected shape, not a measurement: the check has not yet
been run on a board.

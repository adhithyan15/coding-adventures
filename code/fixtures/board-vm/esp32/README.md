# ESP32 DevKit V1 dual-link qualification

This bench fixture runs the existing Board VM runtime over both a CP2102 USB-to-UART link and BLE GATT. The firmware owns GPIO2 and limits program GPIO effects to that pin. UART and BLE have independent framing state and use the same VM instance. BLE callbacks buffer bytes for the Arduino loop task. The Mac client uses the production serial and CoreBluetooth adapters.

The test identifies its own unit using the factory MAC reported in a runtime ID. That identifier is suitable for matching a unit on a controlled bench. The fixture has no customer authentication or provisioning. Use the bench image on a controlled test board, and preserve the original image before flashing.

## Build and exercise

Use Rust 1.100.0 on the host, the espup Xtensa 1.100.0.0 toolchain named `bvm-esp`, and Arduino ESP32 core 3.3.13. The build shell takes a local bench directory containing `esp32-tools/export-esp.sh` and `esp32-tools/arduino-data` with that core. It checks the placement of cache-sensitive SDK libc routines in the linked ELF. It only builds files.

```sh
cargo +1.100.0 build --locked --manifest-path host/Cargo.toml
host/target/debug/board-vm-esp32-bench prepare blink-gpio2.bvm
bash build-firmware.sh
PYTHONPATH=.:../qualification python3 -m unittest discover -s tests -v
```

Set `BVM_ESP32_BENCH_DIR` to the bench directory, `BVM_ARDUINO_CLI` if Arduino CLI is outside PATH, and `BVM_ESP32_RECEIVER` if using a shared host build directory. Confirm the serial bridge and board identity with esptool and save a verified backup. Flash the generated image using the Arduino-generated `flash_args`.

The fixture's unit ID is `bvm32-` followed by the lower-case Wi-Fi-station MAC address, with punctuation removed. Point `physical_delivery.py` at that unit with `--unit`. Run `demo --route usb` and `demo --route ble` with the same `--module`. Unplug all ESP32 power and run `enqueue` with the module and database path. Start a new `watch --route ble` process with the same database path, then reconnect the board. `--blink-seconds` requests a separate brief RUN after the upload receipt is committed.

## Observed results

On one ESP32-D0WD-V3 DevKit V1, the Mac received matching 36-byte Blink receipts with CRC32 `0x373CC204` over USB and BLE. Both sessions answered PING and reported zero handles after STOP. A job was also committed while the ESP32 was unplugged. A fresh process reopened the queue and delivered that exact artifact over BLE after reconnection. The operator saw GPIO2 Blink start and stop. The delivery record means the bytes reached VM RAM. It is distinct from standalone firmware installation.

## First cross-language source artifacts

With the existing Python and Ruby Board VM SDKs installed, generate the same
finite GPIO2 write from each SDK. These examples exercise the language-native
module builders.

```sh
python3 -c 'from pathlib import Path; from board_vm_native import Session; Path("python-high.bvm").write_bytes(Session().gpio_write_module(pin=2, value=True))'
ruby -r coding_adventures/board_vm -e 'File.binwrite("ruby-high.bvm", CodingAdventures::BoardVM::Session.new(nil).gpio_write_module(pin: 2, value: true))'
cmp python-high.bvm ruby-high.bvm
```

The two SDKs produced byte-identical modules for HIGH and for LOW. These
artifacts provide shared inputs for the existing VM uploader and the
[first native-ejection lane](../../../specs/BVM19-native-ejection-first-slice.md).
The Python, Ruby and Lua Blink builders also produced the same 36-byte GPIO2
module as the USB, BLE, and offline delivery bench tests.

## Native standalone build

```sh
mkdir -p native_high
host/target/debug/board-vm-esp32-bench native-arduino python-high.bvm native_high/native_high.ino
arduino-cli compile --fqbn esp32:esp32:esp32:FlashSize=4M,PartitionScheme=default \
  --build-path native_high_build native_high
python3 verify-native-build.py native_high_build native_high high
```

The emitter admits only the canonical finite write to the onboard GPIO2 and
creates a new sketch file. The optimized Xtensa `setup` calls `pinMode` and
`digitalWrite` with the independently expected pin, mode and level, then
returns to the Arduino scheduler. The matching tests package the same module
for an embedded VM, check byte identity, and run it through the production
interpreter. It observes one open, one write, one close, and a halted VM with
zero live handles. The close is VM
handle bookkeeping on this board. The bench's Arduino app images for HIGH and
LOW each measured 256,688 bytes, used `-Os`, and contained no Board VM
symbols. This evidence covers the emitted image and the observed calls at its
GPIO boundary. Native flashing and cold-boot observation are separate gates.
Use `--objdump` and `--esptool` to select the ESP32 core tools if they are
outside PATH. The verifier also rebuilds the app image from the inspected ELF
using the fixed bench flash layout and checks for byte identity. It rejects
the linked LOW image when asked to verify a HIGH write, and rejects a flash
image that differs from the checked ELF.

The native HIGH image was flashed to the existing ESP32 application slot at
`0x10000` after verifying the bootloader and partition layout. The Mac's USB
bridge disappeared, and the operator observed the blue GPIO2 LED stay on
after a charger-only cold boot. The exact original VM application was restored
and verified. BLE passed smoke, and USB passed on retry after a HELLO timeout.

## Standalone embedded VM build

Use the same 22-byte HIGH module as the native build. Select a distinct
firmware build directory so the baseline restore artifact stays available.

```sh
BVM_ESP32_EMBEDDED_MODULE="$PWD/python-high.bvm" \
  bash build-firmware.sh firmware-embedded-high
```

The build admits a finite GPIO2 write and stages its canonical bytes unchanged.
The VM runs it once before the firmware services inbound transport requests.
The checked app contained one exact copy of the selected module at app offset
`0x1CD40`, and its bootloader, partitions and boot app bytes matched the
restored VM build. Build controls refused both Blink and a finite write to GPIO4.
A separate default build contained no embedded module. The embedded VM image
has completed the build and layout gate. Its physical cold boot is pending.

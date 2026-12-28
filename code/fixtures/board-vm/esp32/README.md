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

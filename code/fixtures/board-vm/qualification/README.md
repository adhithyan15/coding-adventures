# Board VM qualification fixtures

These host-only fixtures use the production client, codecs, server and runtime with injected transport and HAL behavior. The [board catalog](boards.tsv) maps board names to synthetic profiles. A profile verifies modeled limits, pin roles, link fragmentation and capability behavior. Exact pin mapping, electrical behavior and flash support require separate evidence for the named hardware revision.

From the repository root run the locked, hardware-free suite:

```sh
cargo +1.100.0 test --locked --manifest-path code/fixtures/board-vm/qualification/Cargo.toml
```

`esp32_links` uses the production DevKit V1 HAL adapter and ESP32 firmware
endpoint with virtual GPIO and time. The production serial provider receives
a fake USB-to-UART byte stream and the BLE adapter receives fake GATT
characteristic I/O. Tests compare the GPIO2 Blink effects across providers
and exercise short operations, lost RUN replies, partial request delivery,
BLE reconnect, and an invalid provider byte count. It can run without USB
or Bluetooth devices. Electrical behavior, OS enumeration, and radio
behavior are covered by separate physical gates.

The Rust suite covers profile-independent GPIO effects, bounded framing schedules, fake Wi-Fi, and RUN/STOP recovery with scripted lost replies and failed cleanup. The same fixtures can run on hosts without attached boards. See the [board-port qualification contract](../../../specs/BVM14-board-port-contract-and-qualification.md) for physical evidence requirements.

`experimental_ports` runs one host sequence against the real ESP32 DevKit
V1, Uno R4 WiFi, and RP2040 Pico adapters with injected GPIO and time. It
uploads one byte-identical timer module to all three, then uses the same
Blink builder with the LED pin from each profile. Independent expected
traces check GPIO2, D13, and GP25 respectively. The Uno and Pico are
experimental portability backends. ESP32 is the shipping reference.

The [manuscript](board-vm-manuscript.md) accompanies the
[public results issue](https://github.com/adhithyan15/coding-adventures/issues/23997).
From this directory, render the reading copy with Pandoc and XeLaTeX:

```sh
pandoc board-vm-manuscript.md --number-sections \
  --citeproc --bibliography board-vm-references.bib \
  --lua-filter board-vm-manuscript-layout.lua --pdf-engine=xelatex \
  -o board-vm-manuscript.pdf
```

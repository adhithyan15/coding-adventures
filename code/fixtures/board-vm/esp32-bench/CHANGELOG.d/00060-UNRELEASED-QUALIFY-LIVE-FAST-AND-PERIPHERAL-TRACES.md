## Unreleased

- Measure embedded fast-form translation after admission. Measure live
  uploads through receipt of a fast-route trace checked against the bytecode
  oracle. Record linked recorder limits and Uno memory guards separately.
- Add an opt-in ESP32 owned-pin port and check placement of its fast dispatch
  tables. Keep the Pico's hot ownership checks and pin rights in SRAM.
- Exercise a single BMP388 conversion in BVM1, C, wasm3 and MicroPython.
  Verify the simulated effect trace across all four, and offer separate
  on-device builds and trace verification for supported boards.
- Check logic-analyzer CSV and VCD captures against sealed GPIO cycle traces.

## Unreleased: the fast loop runs from RAM

- With `hot-path-in-ram` the fast loop is placed in IRAM on the ESP32 and in
  SRAM on the Pico, as the stack interpreter's is.
- In such builds `pop_gpio_mode` is inlined again, so the fallback
  interpreter's `call` does not jump to flash for it.

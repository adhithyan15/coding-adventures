## Unreleased — forced inlining is release only

- The value-slot, stack and instruction helpers are inlined by force only
  without `debug_assertions`. The Uno R4's debug `uart-server` links again,
  at 204,644 of 245,760 bytes of flash (it needed 279,836). Release firmware
  images and the ESP32, Pico and Uno R4 bench libraries are byte-identical.

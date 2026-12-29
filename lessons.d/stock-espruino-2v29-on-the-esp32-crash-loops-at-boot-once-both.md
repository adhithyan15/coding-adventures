---
category: Compiler / VM / language pipeline
---

# Stock Espruino 2v29 on the ESP32 crash-loops at boot once both radios are off, because it sizes its variable store from total free heap, not the largest free block

**What happened.** The BVM21 Espruino harness was written and tested on
Espruino's Linux build, then flashed to the ESP32 (2026-12-28). Its sweep
first switches Bluetooth and Wi-Fi off. After `ESP32.enableBLE(false)` the
board reset in a loop: a StoreProhibited panic in ROM `memset` at address
0, from `jsvReset`. The official `espruino_2v29_esp32.bin`, with no bench
code in it, did the same once Wi-Fi was off too.

**Why.** `targets/esp32/main.c` sizes the variable store as
`(esp_get_free_heap_size() - 40000) / sizeof(JsVar)` and allocates it as
one block. Releasing a radio's memory raises the *total* free heap above
what its *largest block* can hold, so `malloc` returns NULL and nothing
checks it. Our image's extra static RAM (the 6 KB trace) crossed the line
with Bluetooth alone off. A host build cannot show this: its heap is one
block.

**What to do.** Bring a new interpreter up on the board in the exact
configuration the run will use (radios, clock, heap) before writing the
sweep around it, and read the boot log, not only the bench's own
messages. Where a stock interpreter cannot boot in that configuration, fix
the one line by exact, fail-closed replacement in the build script and
say in the report what changed and that it does not touch execution
(`build_espruino.sh` now caps the store at the largest free block).

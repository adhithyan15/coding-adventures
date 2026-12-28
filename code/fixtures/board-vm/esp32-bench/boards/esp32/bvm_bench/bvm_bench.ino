/*
 * esp32 sketch of the BVM20 bench: the port layer is in bench_port.cpp.
 * Kept apart because the Arduino builder inserts prototypes for every
 * .ino function ahead of the first one, which would put setup() and loop()
 * inside an extern "C" block.
 */
#include "bench_core.h"
#include "bench_config.h"

void setup() {
  Serial.setRxBufferSize(4096);
  Serial.begin(BENCH_BAUD);
  bench_core_setup();
}

void loop() { bench_core_loop(); }

/*
 * esp32 sketch of the BVM20 bench: the port layer is in bench_port.cpp.
 * Kept apart because the Arduino builder inserts prototypes for every
 * .ino function ahead of the first one, which would put setup() and loop()
 * inside an extern "C" block.
 */
#include "bench_core.h"
#include "bench_config.h"

#ifdef BVM_BENCH_ESP32_OWNED_GPIO
extern "C" void bench_claim_gpio(void);
#endif

void setup() {
  Serial.setRxBufferSize(4096);
  Serial.begin(BENCH_BAUD);
#ifdef BVM_BENCH_ESP32_OWNED_GPIO
  bench_claim_gpio();
#endif
  bench_core_setup();
}

void loop() { bench_core_loop(); }

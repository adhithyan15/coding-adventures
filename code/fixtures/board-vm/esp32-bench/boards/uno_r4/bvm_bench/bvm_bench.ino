/*
 * uno_r4 sketch of the BVM20 bench: the port layer is in bench_port.cpp.
 * Kept apart because the Arduino builder inserts prototypes for every
 * .ino function ahead of the first one, which would put setup() and loop()
 * inside an extern "C" block.
 */
#include "bench_core.h"
#include "bench_config.h"

extern "C" void uno_paint_stack(void);
extern "C" void uno_run_on_bench_stack(void (*fn)(void));

void setup() {
  uno_paint_stack(); /* first: see bench_port.cpp */
  /* Start the DWT cycle counter. */
  CoreDebug->DEMCR |= CoreDebug_DEMCR_TRCENA_Msk;
  DWT->CYCCNT = 0;
  DWT->CTRL |= DWT_CTRL_CYCCNTENA_Msk;
  Serial.begin(BENCH_BAUD);
  uno_run_on_bench_stack(bench_core_setup); /* see bench_port.cpp */
}

void loop() { uno_run_on_bench_stack(bench_core_loop); }

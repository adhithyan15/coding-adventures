/* BVM21 pulse, as WebAssembly: 5 x (HIGH, 100 ms, LOW, 200 ms) on pin 2.
   Mirrors handwritten/pulse.c. The delays are the board's (bvm.sleep_ms),
   so this measures how quickly the runtime gets from a wake-up to the next
   effect, not how it waits. */
#include "bvm_imports.h"

BVM_EXPORT("workload") void workload(void) {
  gpio_open(2, 1);
  for (int i = 0; i < 5; i++) {
    gpio_write(2, 1);
    sleep_ms(100);
    gpio_write(2, 0);
    sleep_ms(200);
  }
  gpio_close(2);
}

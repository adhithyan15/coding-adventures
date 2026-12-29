/* BVM21 toggle, as WebAssembly: open pin 2 as an output, write it 500
   times, alternating, close it. Mirrors handwritten/toggle.c and the
   MicroPython and Espruino workloads: write n = 500..1, high when n is
   even. The module exports one function, "workload", with no result. */
#include "bvm_imports.h"

BVM_EXPORT("workload") void workload(void) {
  gpio_open(2, 1);
  for (unsigned n = 500; n != 0; n--) {
    gpio_write(2, (n & 1u) == 0);
  }
  gpio_close(2);
}

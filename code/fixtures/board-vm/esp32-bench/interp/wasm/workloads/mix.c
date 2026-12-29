/* BVM21 mix, as WebAssembly: 256 rounds of read pin 4, update a 32-bit
   linear congruential state with the level, xorshift it, write its top bit
   to pin 2; return the state. Mirrors handwritten/mix.c. wasm32's i32
   arithmetic wraps modulo 2^32, as C's unsigned arithmetic does, so this
   is the same C. The exported "workload" returns one i32, which the
   runtime reports as the run's u32 result. */
#include "bvm_imports.h"

/* The flashed control runs one round short (build_wasm.sh, controls.py). */
#ifndef BVM_MIX_ITERATIONS
#define BVM_MIX_ITERATIONS 256
#endif

BVM_EXPORT("workload") unsigned workload(void) {
  gpio_open(2, 1);
  gpio_open(4, 2);
  unsigned state = 0x12345678u;
  for (int i = 0; i < BVM_MIX_ITERATIONS; i++) {
    unsigned level = (unsigned)gpio_read(4);
    state = state * 1664525u + 1013904223u + level;
    state ^= state >> 13;
    gpio_write(2, (int)(state >> 31));
  }
  gpio_write(2, 0);
  gpio_close(2);
  gpio_close(4);
  return state;
}

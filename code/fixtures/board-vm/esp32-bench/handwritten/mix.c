/* mix, written by hand against the Board VM hook ABI (bvm_native.h): what a
   developer would write in C for the same behaviour. Yardstick for the
   ejected code; never generated. */
#include "bvm_native.h"

bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (bvm_hook_gpio_open(2, 1) < 0 || bvm_hook_gpio_open(4, 2) < 0) return result;
  uint32_t state = 0x12345678u;
  for (int i = 0; i < 256; i++) {
    int32_t level = bvm_hook_gpio_read(4);
    if (level < 0) return result;
    state = state * 1664525u + 1013904223u + (uint32_t)level;
    state ^= state >> 13;
    if (bvm_hook_gpio_write(2, (uint8_t)(state >> 31)) < 0) return result;
  }
  if (bvm_hook_gpio_write(2, 0) < 0 || bvm_hook_gpio_close(2) < 0 || bvm_hook_gpio_close(4) < 0)
    return result;
  result.status = BVM_NATIVE_HALTED;
  result.kind = BVM_NATIVE_U32;
  result.value = state;
  return result;
}

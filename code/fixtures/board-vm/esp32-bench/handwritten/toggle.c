/* toggle, written by hand against the Board VM hook ABI. Yardstick only. */
#include "bvm_native.h"

bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (bvm_hook_gpio_open(2, 1) < 0) return result;
  for (uint32_t n = 1000; n != 0; n--) {
    if (bvm_hook_gpio_write(2, (n & 1u) == 0) < 0) return result;
  }
  if (bvm_hook_gpio_close(2) < 0) return result;
  result.status = BVM_NATIVE_HALTED;
  return result;
}

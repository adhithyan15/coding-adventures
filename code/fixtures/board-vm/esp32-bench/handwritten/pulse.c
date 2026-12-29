/* pulse, written by hand against the Board VM hook ABI. Yardstick only. */
#include "bvm_native.h"

bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (bvm_hook_gpio_open(2, 1) < 0) return result;
  for (int i = 0; i < 5; i++) {
    if (bvm_hook_gpio_write(2, 1) < 0 || bvm_hook_sleep_ms(100) < 0 ||
        bvm_hook_gpio_write(2, 0) < 0 || bvm_hook_sleep_ms(200) < 0)
      return result;
  }
  if (bvm_hook_gpio_close(2) < 0) return result;
  result.status = BVM_NATIVE_HALTED;
  return result;
}

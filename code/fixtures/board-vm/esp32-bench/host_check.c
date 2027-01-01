/* Host-side check of native C (ejected or hand-written): link the workload
   against recording hooks with the bench pin policy, run it once, and print
   the trace in the .vmtrace format so check_host.py can compare it with the
   oracle. This is a simulation: it checks the C, not the board. */
#include <stdio.h>
#include "bvm_native.h"

/* The workload under test: ejected or hand-written. */
bvm_native_result_t bench_workload(void);

static void ev(int kind, int pin, int arg) { printf("%d %d %d\n", kind, pin, arg); }
static int allowed(uint16_t pin) { return pin == 2 || pin == 4; }

int32_t bvm_hook_gpio_open(uint16_t pin, uint8_t mode) {
  if (!allowed(pin) || mode > 3) return -1;
  ev(1, pin, mode); return 0;
}
int32_t bvm_hook_gpio_write(uint16_t pin, uint8_t level) {
  if (!allowed(pin)) return -1;
  ev(2, pin, level ? 1 : 0); return 0;
}
int32_t bvm_hook_gpio_read(uint16_t pin) {
  if (!allowed(pin)) return -1;
  ev(3, pin, pin == 4); return pin == 4;
}
int32_t bvm_hook_gpio_close(uint16_t pin) {
  if (!allowed(pin)) return -1;
  ev(4, pin, 0); return 0;
}
int32_t bvm_hook_sleep_ms(uint16_t ms) { ev(5, 0, ms); return 0; }
uint32_t bvm_hook_now_ms(void) { return 0; }

/* The cycle counter a hosted glue times its load with; no real clock here. */
uint32_t port_cycles(void) {
  static uint32_t t;
  return t += 7u;
}

int main(void) {
  bvm_native_result_t r = bench_workload();
  printf("return status=%u kind=%u value=%lu\n", (unsigned)r.status, (unsigned)r.kind,
         (unsigned long)r.value);
  return r.status == BVM_NATIVE_HALTED ? 0 : 1;
}

/* Offline GPIO-free adapter. A workload must request the expected effects,
 * in order, with exact arguments. Read values come from the supplied oracle. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include "bench_port.h"
#include "bvm_native.h"
extern bvm_native_result_t bench_workload(void);
uint32_t port_cycles(void) { return 0; }
static unsigned seen;

static int step(unsigned kind, unsigned pin, int arg) {
  unsigned k, p, a;
  if (scanf("%u%u%u", &k, &p, &a) != 3 || k != kind || p != pin ||
      (arg >= 0 && a != (unsigned)arg) || (arg < 0 && a > 255)) {
    fprintf(stderr, "sensor_loop effect mismatch at %u\n", seen);
    exit(1);
  }
  ++seen;
  return arg < 0 ? (int)a : 0;
}
int32_t bvm_sensor_open(void) { return step(8, 0, 0); }
int32_t bvm_sensor_close(void) { return step(11, 0, 0); }
int32_t bvm_sensor_write(uint8_t addr, const uint8_t *b, uint8_t len) {
  if (len == 1) return step(9, addr, b[0]);
  if (len == 2) return step(9, addr | 128, b[0] * 256 + b[1]);
  return -1;
}
int32_t bvm_sensor_read_u8(uint8_t addr) { return step(10, addr, -1); }
int32_t bvm_hook_sleep_ms(uint16_t n) { return step(5, 0, n); }
int main(void) {
  unsigned kind, value, insns;
  if (scanf("return kind=%u value=%u insns=%u", &kind, &value, &insns) != 3 || kind != 4)
    return 2;
  bvm_native_result_t result = bench_workload();
  char extra;
  if (result.status != BVM_NATIVE_HALTED || result.kind != kind ||
      result.value != value || scanf(" %c", &extra) != EOF) return 1;
  printf("sensor_loop value=%u effects=%u\n", result.value, seen);
  return 0;
}

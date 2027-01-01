/*
 * BVM21: the bench port for Espruino's Linux build, used only to test the
 * library and the workloads under the real interpreter without a board
 * (test_espruino_linux.py). Its pins are two variables and its "cycles" are
 * nanoseconds: nothing it reports is a measurement.
 */
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

#include "jsutils.h"

#include "bench_config.h"
#include "bench_port.h"
#include "bench_port_espruino.h"

static uint64_t now_ns(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (uint64_t)t.tv_sec * 1000000000u + (uint64_t)t.tv_nsec;
}
uint32_t port_cycles(void) { return (uint32_t)now_ns(); }
uint32_t port_cpu_hz(void) { return 1000000000u; }
uint32_t port_core(void) { return 0u; } /* a host test, never a measurement */
uint32_t port_flash_hz(void) { return 0; } /* no flash bus on the host */
const char *port_flash_mode(void) { return "unknown"; }

static uint8_t level_of[40];
static uint8_t mode_of[40];
int port_pin_mode(uint8_t pin, uint8_t mode) {
  if (mode > 3 || pin >= 40) return -1;
  mode_of[pin] = mode;
  return 0;
}
void port_pin_write(uint8_t pin, uint8_t level) { level_of[pin % 40] = level; }
/* An unattached input with a pull-up reads high, as on the board. */
int port_pin_read(uint8_t pin) { return mode_of[pin % 40] == 2 ? 1 : level_of[pin % 40]; }

void port_delay_ms(uint16_t ms) { usleep((useconds_t)ms * 1000u); }
uint32_t port_millis(void) { return (uint32_t)(now_ns() / 1000000u); }
void bench_port_idle(void) { usleep(1000); }
void port_serial_flush(void) {}
void port_reset(void) { exit(0); }
void port_bootloader(void) {}
void port_panic(void) { abort(); }

int bench_port_info(char *buf, size_t cap, unsigned vars, unsigned free_vars,
                    const char *where, int tokenised) {
  return snprintf(buf, cap,
                  " impl=espruino-linux espruino=%s vars=%u free_vars=%u "
                  "ble=0 wifi=0 code=%s tokens=%d",
                  JS_VERSION, vars, free_vars, where, tokenised);
}

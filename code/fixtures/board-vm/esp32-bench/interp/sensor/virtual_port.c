/* Offline MicroPython binding smoke test. Synthetic counters, no timing claim.
 * Host input and output are confined to a single process. */
#include <stdio.h>
#include <stdlib.h>
#include "bench_port.h"
static uint32_t fake_tick;
uint32_t port_cycles(void) { return ++fake_tick; }
uint32_t port_cpu_hz(void) { return 1; }
uint32_t port_core(void) { return 0; }
uint32_t port_flash_hz(void) { return 0; }
const char *port_flash_mode(void) { return "virtual"; }
int port_pin_mode(uint8_t p, uint8_t m) { (void)p; (void)m; abort(); }
void port_pin_write(uint8_t p, uint8_t v) { (void)p; (void)v; abort(); }
int port_pin_read(uint8_t p) { (void)p; abort(); }
void port_delay_ms(uint16_t ms) { fake_tick += ms; }
uint32_t port_millis(void) { return fake_tick; }
int port_serial_read(void) {
  static const char text[] = "#I\n#T 2\n#X\n";
  static unsigned index;
  if (index >= sizeof(text) - 1) abort();
  return text[index++];
}
void port_serial_write(const uint8_t *b, size_t n) { (void)fwrite(b, 1, n, stdout); }
void port_serial_flush(void) { fflush(stdout); }
void port_reset(void) { abort(); }
void port_bootloader(void) { abort(); }
void port_panic(void) { abort(); }
size_t port_info(char *buf, size_t cap) { (void)buf; (void)cap; return 0; }

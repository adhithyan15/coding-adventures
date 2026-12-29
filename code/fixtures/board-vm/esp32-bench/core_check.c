/*
 * The bench core on the host: a fake board port, so the core's text
 * protocol can be checked without hardware (test_core.py drives it).
 *
 * The fake is deterministic. Its cycle counter advances by 7 on every read,
 * its millisecond clock by 1 on every read (so read_wait's 100 ms timeout
 * ends after 100 polls instead of hanging), and its input pin returns a
 * fixed pseudo-random bit sequence. The same input bytes therefore produce
 * the same output bytes on every run, which is what lets test_core.py
 * compare two builds of the core byte for byte.
 *
 * Input: the bytes the host would send, read whole from stdin.
 * Output: the bytes the board would send, on stdout, with the control
 * calls the core makes marked as <reset>, <bootloader> and <exit>.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "bench_config.h"
#include "bench_core.h"
#include "bench_port.h"
#include "bvm_native.h"

static unsigned char input[4096];
static size_t input_len, input_pos;
static uint32_t cycles, millis, pin_reads;

uint32_t port_cycles(void) { return cycles += 7u; }
uint32_t port_cpu_hz(void) { return 1000000u; }

int port_pin_mode(uint8_t pin, uint8_t mode) {
  (void)pin;
  return mode > 3 ? -1 : 0;
}
void port_pin_write(uint8_t pin, uint8_t level) {
  (void)pin;
  (void)level;
}
/* Knuth's multiplicative hash of a counter: a fixed, irregular bit stream. */
int port_pin_read(uint8_t pin) {
  (void)pin;
  return (int)((pin_reads++ * 2654435761u) >> 31);
}

void port_delay_ms(uint16_t ms) { millis += ms; }
uint32_t port_millis(void) { return millis++; }

int port_serial_read(void) { return input_pos < input_len ? input[input_pos++] : -1; }
void port_serial_write(const uint8_t *bytes, size_t len) { fwrite(bytes, 1, len, stdout); }
void port_serial_flush(void) { fflush(stdout); }

void port_reset(void) { fputs("<reset>", stdout); }
void port_bootloader(void) { fputs("<bootloader>", stdout); }
void port_panic(void) { abort(); }

size_t port_info(char *buf, size_t cap) {
  static const char info[] = " fake=1";
  size_t n = sizeof info - 1;
  if (n > cap) n = cap;
  memcpy(buf, info, n);
  return n;
}

#if BVM_BENCH_MODE == BVM_MODE_INTERP
/* What an interpreter port supplies: the names serve() was given. The
   workload itself is the hand-written C linked beside this file, standing
   in for the language's function. */
const char *bench_interp_mode_name(void) { return "mpy"; }
const char *bench_interp_workload_name(void) { return "toggle"; }
#endif

int main(void) {
  input_len = fread(input, 1, sizeof input, stdin);
  bench_core_setup();
  /* Every loop consumes at least one byte, so this ends. */
  while (input_pos < input_len) {
    bench_core_loop();
#if BVM_BENCH_MODE == BVM_MODE_INTERP
    if (bench_core_exit_requested()) {
      fputs("<exit>", stdout);
      break;
    }
#endif
  }
  return 0;
}

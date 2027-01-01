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

#ifdef BVM_CHECK_SPLIT
extern bvm_native_result_t bench_workload(void);
#endif

static unsigned char input[4096];
static size_t input_len, input_pos;
static uint32_t cycles, millis, pin_reads;

uint32_t port_cycles(void) { return cycles += 7u; }
uint32_t port_cpu_hz(void) { return 1000000u; }
uint32_t port_core(void) { return 1u; }
uint32_t port_flash_hz(void) { return 80000000u; }
const char *port_flash_mode(void) { return "qio"; }

/* The last mode each pin was put in, as a digit ('-' for never): the one
 * piece of electrical state test_core.py checks, through port_info. Mode 1
 * is the only driven one; a close must leave mode 0. */
static char pin_mode_of[256];
int port_pin_mode(uint8_t pin, uint8_t mode) {
  if (mode > 3) return -1;
  pin_mode_of[pin] = (char)('0' + mode);
  return 0;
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
  char info[] = " fake=1 pin2=- pin4=-";
  if (pin_mode_of[2]) info[13] = pin_mode_of[2];
  if (pin_mode_of[4]) info[20] = pin_mode_of[4];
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

#ifdef BVM_CHECK_FAKE_EMBEDDED
/* Stand in for the Rust entries to test the C wire gate. The second trial
   of the negative control reports a successful program but no fast route. */
typedef struct {
  uint8_t status;
  uint8_t kind;
  uint32_t value;
  uint32_t instructions;
} bench_result_t;

static unsigned embedded_runs;
int32_t bench_embedded_init(void) { return 42; }
void bench_embedded_run(uint32_t budget, bench_result_t *out) {
  (void)budget;
  bvm_hook_gpio_open(2, 1);
  bvm_hook_gpio_close(2);
  *out = (bench_result_t){0, 0, 0, 2};
  embedded_runs++;
}
void bench_embedded_release(void) {}
uint32_t bench_embedded_translation_cycles(void) { return 314; }
uint8_t bench_embedded_ran_fast(void) {
#ifdef BVM_CHECK_FAST_FALLBACK
  return embedded_runs == 1;
#else
  return embedded_runs != 0;
#endif
}
#endif

#ifdef BVM_BENCH_HOSTED
/* A hosted glue's facts, as a runtime's host file would supply them. */
static size_t copy_text(char *buf, size_t cap, const char *text) {
  size_t n = strlen(text);
  if (n > cap) n = cap;
  memcpy(buf, text, n);
  return n;
}
size_t bench_hosted_boot_info(char *buf, size_t cap) {
  return copy_text(buf, cap, " int_bits=64");
}
size_t bench_hosted_run_facts(char *buf, size_t cap) {
  return copy_text(buf, cap, " load_cycles=1234");
}
#endif

int main(void) {
  input_len = fread(input, 1, sizeof input, stdin);
  bench_core_setup();
  /* Every loop consumes at least one byte, so this ends. */
  while (input_pos < input_len) {
#ifdef BVM_CHECK_SPLIT
    /* The language drives, as AtomVM's Erlang loop does (bench_core.h). */
    uint32_t n = bench_core_poll();
    for (uint32_t i = 0; i < n; i++) {
      bench_trial_begin();
      bvm_native_result_t r = bench_workload();
      bench_trial_end(r.status, r.kind, r.value);
    }
    if (n) bench_core_done();
#else
    bench_core_loop();
#endif
#if BVM_BENCH_MODE == BVM_MODE_INTERP
    if (bench_core_exit_requested()) {
      fputs("<exit>", stdout);
      break;
    }
#endif
  }
  return 0;
}

/*
 * BVM27 W0: the on-board measurements, in "w0" builds only (build.sh).
 *
 * The host sends "#M <what> <number>"; the answer is one checksummed text
 * chunk starting "#BVMW0 <what>". Each kind measures one constant of BVM27
 * sections 2.5 and 2.6:
 *
 *   #M turn <n>    30 trials of n slice turns of the running background
 *                  program (bench_w0_turns in the Rust firmware)
 *   #M clock <n>   30 trials of n reads each of: the cycle counter pair alone
 *                  (the cost of measuring), port_millis (the board's clock),
 *                  and the traced now_ms hook the VM calls
 *   #M tick <n>    30 trials of n milliseconds spent reading the clock as fast
 *                  as possible: the largest step between two values
 *   #M rx <ms>     stop reading for <ms>, then count what the transport still
 *                  holds. "#BVMW0 rxready" is sent first; the host then
 *                  writes, and the count tells whether bytes were dropped
 *   #M tx <n>      send n filler bytes in one chunk, for the host to time
 *   #M drift <ms>  two chunks <ms> apart by the board's clock
 */
#include "bench_config.h"
#include "bench_core.h"
#include "bench_port.h"
#include "bvm_native.h"

void bench_w0_clear_trace(void);
void bench_w0_out_str(const char *s);
void bench_w0_out_kv(const char *key, uint32_t v);
void bench_w0_out_byte(uint8_t b);
void bench_w0_out_end_chunk(void);

#define W0_TRIALS 30u

typedef struct {
  uint32_t serve_total, poll_total, turn_min, turn_max, running;
} bench_w0_turns_t; /* mirrors W0Turns in firmware/src/lib.rs */
extern void bench_w0_turns(uint32_t turns, bench_w0_turns_t *out);

static void line_end(void) { bench_w0_out_byte('\n'); }

static void begin(const char *what) {
  bench_w0_out_str("#BVMW0 ");
  bench_w0_out_str(what);
}

/* The digits after the command word, 0 if there are none. */
static uint32_t number_after(const char *s) {
  uint32_t v = 0;
  while (*s && *s != ' ') s++;
  while (*s == ' ') s++;
  while (*s >= '0' && *s <= '9' && v < 100000000u) v = v * 10u + (uint32_t)(*s++ - '0');
  return v;
}

static void w0_turn(uint32_t turns) {
  begin("turn");
  line_end();
  for (uint32_t trial = 0; trial < W0_TRIALS; trial++) {
    bench_w0_turns_t r;
    bench_w0_turns(turns, &r);
    bench_w0_out_str("t");
    bench_w0_out_kv("turns", r.running);
    bench_w0_out_kv("serve", r.serve_total);
    bench_w0_out_kv("poll", r.poll_total);
    bench_w0_out_kv("min", r.turn_min);
    bench_w0_out_kv("max", r.turn_max);
    line_end();
  }
}

static void w0_clock(uint32_t n) {
  begin("clock");
  line_end();
  for (uint32_t trial = 0; trial < W0_TRIALS; trial++) {
    uint32_t empty = 0, raw = 0, hook = 0;
    for (uint32_t i = 0; i < n; i++) {
      bench_w0_clear_trace();
      uint32_t a = port_cycles();
      uint32_t b = port_cycles();
      (void)port_millis();
      uint32_t c = port_cycles();
      uint32_t now_ms;
      (void)bvm_hook_now_ms(&now_ms);
      uint32_t d = port_cycles();
      empty += b - a;
      raw += c - b;
      hook += d - c;
    }
    bench_w0_out_str("t");
    bench_w0_out_kv("n", n);
    bench_w0_out_kv("empty", empty);
    bench_w0_out_kv("millis", raw);
    bench_w0_out_kv("hook", hook);
    line_end();
  }
}

static void w0_tick(uint32_t window_ms) {
  begin("tick");
  line_end();
  for (uint32_t trial = 0; trial < W0_TRIALS; trial++) {
    uint32_t start = port_millis(), last = start, max_step = 0, changes = 0;
    uint32_t now = start;
    while (now - start < window_ms) {
      now = port_millis();
      if (now != last) {
        if (now - last > max_step) max_step = now - last;
        changes++;
        last = now;
      }
    }
    bench_w0_out_str("t");
    bench_w0_out_kv("window_ms", window_ms);
    bench_w0_out_kv("max_step", max_step);
    bench_w0_out_kv("changes", changes);
    line_end();
  }
}

/* The host's bytes are read with port_serial_read directly, so the command
   and frame parsing above cannot swallow any of them. Reading stops after
   500 ms of silence. */
static void w0_rx(uint32_t stall_ms) {
  begin("rxready");
  line_end();
  bench_w0_out_end_chunk();
  while (stall_ms > 0) {
    uint16_t step = stall_ms > 60000u ? 60000u : (uint16_t)stall_ms;
    port_delay_ms(step);
    stall_ms -= step;
  }
  uint32_t got = 0, in_order = 0, quiet_since = port_millis();
  uint8_t expect = 'A';
  while (port_millis() - quiet_since < 500u) {
    int b = port_serial_read();
    if (b < 0) continue;
    quiet_since = port_millis();
    /* The host sends 'A'..'Z' repeating; "in_order" counts the unbroken
       prefix, so a loss shows where it began. */
    if ((uint8_t)b == expect && in_order == got) in_order++;
    expect = expect == 'Z' ? 'A' : (uint8_t)(expect + 1);
    got++;
  }
  begin("rx");
  bench_w0_out_kv("got", got);
  bench_w0_out_kv("in_order", in_order);
  line_end();
}

static void w0_tx(uint32_t n) {
  begin("tx");
  bench_w0_out_kv("n", n);
  line_end();
  uint32_t start = port_millis();
  for (uint32_t i = 0; i < n; i++) bench_w0_out_byte('u');
  bench_w0_out_byte('\n');
  port_serial_flush();
  begin("txms");
  bench_w0_out_kv("ms", port_millis() - start);
  line_end();
}

static void w0_drift(uint32_t ms) {
  begin("driftstart");
  line_end();
  bench_w0_out_end_chunk();
  uint32_t start = port_millis();
  while (port_millis() - start < ms) {
  }
  begin("driftend");
  bench_w0_out_kv("ms", ms);
  line_end();
}

void bench_w0_run(const char *line) {
  /* line is "M <what> <number>" */
  const char *p = line + 1;
  while (*p == ' ') p++;
  uint32_t n = number_after(p);
  if (p[0] == 't' && p[1] == 'u') w0_turn(n);
  else if (p[0] == 'c') w0_clock(n);
  else if (p[0] == 't' && p[1] == 'i') w0_tick(n);
  else if (p[0] == 'r') w0_rx(n);
  else if (p[0] == 't' && p[1] == 'x') w0_tx(n);
  else if (p[0] == 'd') w0_drift(n);
  else {
    begin("unknown");
    line_end();
  }
  bench_w0_out_end_chunk();
  bench_w0_clear_trace();
}

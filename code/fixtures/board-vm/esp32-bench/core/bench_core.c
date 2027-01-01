/*
 * BVM20 bench core, shared by every board and every deployment mode.
 *
 * What lives here:
 *   - the six hooks of the Board VM native ABI (bvm_native.h), each timing
 *     its effect with the board's cycle counter into the trace;
 *   - the trial runner for the embedded, native and hand-written builds;
 *   - the live loop, which lets the VM's protocol endpoint serve frames;
 *   - the text side channel the host uses to control the board.
 *
 * Wire format. Everything the board sends is a chunk ending in one 0x00
 * byte: either a COBS-encoded protocol frame (live mode) or ASCII text that
 * starts with "#BVM" and ends with a "#SUM <fnv1a32>" line (see out_end_chunk). Host commands are text lines starting with '#':
 *
 *   #I        reply with a #BVMBOOT chunk describing board, build and mode
 *             (hosted builds also send a #BVMFACTS chunk after the trials)
 *   #T <n>    run the workload n times (not in live mode): one #BVMTRACE
 *             chunk per run, then #BVMDONE; a count that is not 1 to 5
 *             plain digits, or is over BENCH_MAX_TRIALS, gets #BVMERR
 *   #R        software reset (every start, reset or not, sends #BVMRESET)
 *   #B        reset into the bootloader, where the board has one we can reach
 *   #X        interpreter builds only: answer #BVMEXIT and return from
 *             serve() to the language's REPL
 *
 * The host sends a 0x00 before every command. It ends whatever partial frame
 * or command line a failed write or a lost byte left behind, so the board can
 * always be reached again without a power cycle (see read_command).
 *
 * In live mode commands share the stream with protocol frames. They are
 * recognised only at a frame boundary (stream start or after 0x00): a COBS
 * frame there starts with its code byte and then the protocol version 0x01,
 * so "#" followed by anything but 0x01 is a command. See bench_serial_read.
 *
 * No C library is used, so the same file builds unchanged for Xtensa,
 * Cortex-M4 and Cortex-M0+.
 */
#include "bench_core.h"
#include "bench_port.h"
#include "bench_config.h"
#include "bvm_native.h"
#ifdef BVM_BENCH_SENSOR_PICO
#include "bench_pico_i2c.h"
#endif

#if defined(BVM_BENCH_EMBEDDED_FAST) && BVM_BENCH_MODE != BVM_MODE_EMBEDDED
#error "BVM_BENCH_EMBEDDED_FAST needs embedded mode"
#endif

/* BVM21: an on-board interpreter hosting this core (see bench_core.h). */
#ifndef BVM_MODE_INTERP
#define BVM_MODE_INTERP 5
#endif

/* Room for the largest workload's trace (mix: 2 opens, 256 reads, 256
   writes, 2 closes = 516 events) with a little slack, at 12 bytes an event.
   The Uno R4 WiFi has 32 KB of RAM, 8 KB of it the Arduino core's heap: the
   live endpoint (about 7.5 KB) and a trace for the pilot's 1000-write toggle
   (12 KB) did not fit together, so the workloads were sized to this buffer.
   A trial that overflows is flagged, never silently truncated (see
   "overflow=" in the trace header). */
#ifndef BENCH_TRACE_MAX
#define BENCH_TRACE_MAX 528u
#endif

/* ----- Trace -------------------------------------------------------------- */

enum { EV_OPEN = 1, EV_WRITE, EV_READ, EV_CLOSE, EV_SLEEP, EV_NOW, EV_REFUSED };
#ifdef BVM_BENCH_SENSOR
enum { EV_I2C_OPEN = 8, EV_I2C_WRITE, EV_I2C_READ, EV_I2C_CLOSE };
#endif

/* 12 bytes per effect; 1,100 effects fit the largest workload (toggle, 1,002)
   in 13.2 KiB, which the 32 KiB Uno R4 can spare. */
typedef struct {
  uint32_t t_in;  /* cycle counter on hook entry */
  uint32_t t_out; /* cycle counter once the effect has completed */
  uint8_t kind;
  uint8_t pin;
  uint16_t arg;   /* mode, level, value read, or sleep milliseconds */
} bench_event_t;

static uint32_t event_count;
static uint32_t event_overflow;
#if !defined(BVM_BENCH_DIGEST_RECORDER) && !defined(BVM_BENCH_NO_RECORDER)
static bench_event_t events[BENCH_TRACE_MAX];
#define TRACE_BYTES sizeof(events)
#define hook_start() port_cycles()
#else
#define TRACE_BYTES 0u
#define hook_start() 0u
#endif

#ifdef BVM_BENCH_DIGEST_RECORDER
static uint32_t effect_digest;
#endif

static void reset_recorder(void) {
  event_count = 0;
  event_overflow = 0;
#ifdef BVM_BENCH_DIGEST_RECORDER
  effect_digest = 2166136261u;
#endif
}

static void record(uint8_t kind, uint16_t pin, uint16_t arg, uint32_t t_in) {
#ifdef BVM_BENCH_NO_RECORDER
  (void)kind;
  (void)pin;
  (void)arg;
  (void)t_in;
#elif defined(BVM_BENCH_DIGEST_RECORDER)
  (void)t_in;
  if (kind == EV_NOW) return; /* Protocol clock observations are not effects. */
  if (event_count == UINT32_MAX) {
    event_overflow = 1;
    return;
  }
  event_count++;
  const uint8_t bytes[] = {kind, (uint8_t)pin, (uint8_t)(pin >> 8),
                           (uint8_t)arg, (uint8_t)(arg >> 8)};
  for (unsigned i = 0; i < sizeof bytes; ++i) {
    effect_digest = (effect_digest ^ bytes[i]) * 16777619u;
  }
#else
  uint32_t t_out = port_cycles();
  if (event_count < BENCH_TRACE_MAX) {
    bench_event_t *e = &events[event_count++];
    e->t_in = t_in;
    e->t_out = t_out;
    e->kind = kind;
    e->pin = (uint8_t)pin;
    e->arg = arg;
  } else {
    event_overflow++;
  }
#endif
}

/* ----- Hooks: the only way any build touches the hardware ------------------ */

/* Bench pin policy: GPIO2 (output) and GPIO4 (input with pull-up, nothing
   attached, so it reads HIGH). The same numbers on every board, so every
   board runs byte-identical modules and the same ejected C. */
static int pin_allowed(uint16_t pin) { return pin == 2 || pin == 4; }

#ifdef BVM_BENCH_SENSOR
int32_t bvm_sensor_open(void) {
  uint32_t t = hook_start();
  int32_t status = port_i2c_open();
  record(status < 0 ? EV_REFUSED : EV_I2C_OPEN, 0, 0, t);
  return status;
}

int32_t bvm_sensor_write(uint8_t address, const uint8_t *bytes, uint8_t len) {
  uint32_t t = hook_start();
  if (address != 0x76 || (len != 1 && len != 2)) {
    record(EV_REFUSED, address, len, t);
    return -1;
  }
  int32_t status = port_i2c_write(address, bytes, len);
  uint16_t payload = len == 1 ? bytes[0] : (uint16_t)((bytes[0] << 8) | bytes[1]);
  /* High bit of the address field distinguishes two-byte writes. */
  record(status < 0 ? EV_REFUSED : EV_I2C_WRITE, address | ((len - 1) << 7), payload, t);
  return status;
}

int32_t bvm_sensor_read_u8(uint8_t address) {
  uint32_t t = hook_start();
  int32_t byte = address == 0x76 ? port_i2c_read_u8(address) : -1;
  record(byte < 0 ? EV_REFUSED : EV_I2C_READ, address, byte < 0 ? 0 : (uint16_t)byte, t);
  return byte;
}

int32_t bvm_sensor_close(void) {
  uint32_t t = hook_start();
  int32_t status = port_i2c_close();
  record(status < 0 ? EV_REFUSED : EV_I2C_CLOSE, 0, 0, t);
  return status;
}
#endif

int32_t bvm_hook_gpio_open(uint16_t pin, uint8_t mode) {
  uint32_t t = hook_start();
  if (!pin_allowed(pin) || mode > 3) {
    record(EV_REFUSED, pin, mode, t);
    return -1;
  }
  /* Modes past 3 do not exist; a mode the board lacks is refused by the
   * port. Either way the open fails and is recorded as refused. */
  if (mode > 3 || port_pin_mode((uint8_t)pin, mode) != 0) {
    record(EV_REFUSED, pin, mode, t);
    return -1;
  }
  record(EV_OPEN, pin, mode, t);
  return 0;
}

int32_t bvm_hook_gpio_write(uint16_t pin, uint8_t level) {
  uint32_t t = hook_start();
  if (!pin_allowed(pin)) {
    record(EV_REFUSED, pin, level, t);
    return -1;
  }
  port_pin_write((uint8_t)pin, level ? 1 : 0);
  record(EV_WRITE, pin, level ? 1 : 0, t);
  return 0;
}

int32_t bvm_hook_gpio_read(uint16_t pin) {
  uint32_t t = hook_start();
  if (!pin_allowed(pin)) {
    record(EV_REFUSED, pin, 0, t);
    return -1;
  }
  int32_t value = port_pin_read((uint8_t)pin) ? 1 : 0;
  record(EV_READ, pin, (uint16_t)value, t);
  return value;
}

int32_t bvm_hook_gpio_close(uint16_t pin) {
  uint32_t t = hook_start();
  if (!pin_allowed(pin)) {
    record(EV_REFUSED, pin, 0, t);
    return -1;
  }
  /* Closing returns the pin to the safe state (BVM22): mode 0, an input
   * with no pull, undriven, on every board port. It was once a record
   * only, which left pin 2 driving its last level after a close. */
  port_pin_mode((uint8_t)pin, 0);
  record(EV_CLOSE, pin, 0, t);
  return 0;
}

int32_t bvm_hook_sleep_ms(uint16_t duration_ms) {
  uint32_t t = hook_start();
  port_delay_ms(duration_ms);
  record(EV_SLEEP, 0, duration_ms, t);
  return 0;
}

uint32_t bvm_hook_now_ms(void) {
  uint32_t t = hook_start();
  uint32_t now = port_millis();
  record(EV_NOW, 0, 0, t);
  return now;
}

/* ----- Text output, without a C library ------------------------------------ */

static uint8_t out_buf[96];
static size_t out_len;

/* Every chunk ends with a line "#SUM <h>\n", where h is the 32-bit FNV-1a
   hash of every byte of the chunk before that line. Serial links drop and
   corrupt bytes; a lost digit in a timestamp would otherwise pass as a
   plausible measurement. The analysis rejects any chunk whose sum does not
   match, and counts it apart from oracle mismatches.

     FNV-1a:  h = 2166136261;  for each byte b:  h = (h ^ b) * 16777619  */
#define FNV_OFFSET 2166136261u
#define FNV_PRIME 16777619u
static uint32_t chunk_sum = FNV_OFFSET;

static void out_flush(void) {
  if (out_len) {
    port_serial_write(out_buf, out_len);
    out_len = 0;
  }
}

static void out_byte(uint8_t b) {
  if (out_len == sizeof out_buf) out_flush();
  out_buf[out_len++] = b;
  chunk_sum = (chunk_sum ^ b) * FNV_PRIME;
}

static void out_str(const char *s) {
  while (*s) out_byte((uint8_t)*s++);
}

static void out_u32(uint32_t v) {
  char digits[10];
  int n = 0;
  do {
    digits[n++] = (char)('0' + v % 10u);
    v /= 10u;
  } while (v);
  while (n) out_byte((uint8_t)digits[--n]);
}

static void out_kv(const char *key, uint32_t v) {
  out_byte(' ');
  out_str(key);
  out_byte('=');
  out_u32(v);
}

/* End a chunk: the 0x00 delimiter, then let the link drain so transmission
   never overlaps the next measured run. */
static void out_end_chunk(void) {
  uint32_t sum = chunk_sum;
  out_str("#SUM ");
  out_u32(sum);
  out_byte('\n');
  out_byte(0);
  chunk_sum = FNV_OFFSET;
  out_flush();
  port_serial_flush();
}

static int32_t module_len = -1; /* embedded builds: bytes compiled in */
#ifdef BVM_BENCH_EMBEDDED_FAST
extern uint32_t bench_embedded_translation_cycles(void);
#endif
#ifdef BVM_BENCH_LIVE_FAST
extern int32_t bench_live_fast_route(void);
extern uint32_t bench_live_translation_cycles(void);
#endif

/* The build's mode and workload names, as the boot, reset and trace chunks
   report them. Firmware builds fix both at compile time; an interpreter
   build (BVM21) learns them when the language calls serve(). */
#if BVM_BENCH_MODE == BVM_MODE_INTERP
extern const char *bench_interp_mode_name(void);
extern const char *bench_interp_workload_name(void);
#define MODE_NAME bench_interp_mode_name()
#define WORKLOAD_NAME bench_interp_workload_name()
#else
#define MODE_NAME BVM_BENCH_MODE_NAME
#define WORKLOAD_NAME BVM_BENCH_WORKLOAD
#endif

__attribute__((noinline)) static void emit_boot(void) {
  char info[256];
  size_t n = port_info(info, sizeof info - 1);
  info[n] = 0;
  out_str("#BVMBOOT board=" BENCH_BOARD " mode=");
  out_str(MODE_NAME);
  out_str(" wl=");
  out_str(WORKLOAD_NAME);
  out_kv("cpu_hz", port_cpu_hz());
  /* Before anything a port appends, so a long port_info cannot cut them. */
  uint32_t flash_hz = port_flash_hz();
  if (flash_hz == BENCH_FLASH_NOT_APPLICABLE) {
    out_str(" flash_hz=n/a");
  } else if (flash_hz) {
    out_kv("flash_hz", flash_hz);
  } else {
    out_str(" flash_hz=unknown");
  }
  out_str(" flash_mode=");
  out_str(port_flash_mode());
  out_kv("core", port_core());
#ifdef BVM_BENCH_HOSTED
  char hosted[96];
  size_t h = bench_hosted_boot_info(hosted, sizeof hosted - 1);
  hosted[h] = 0;
  out_str(hosted);
#endif
  out_kv("trace_max", BENCH_TRACE_MAX);
  out_kv("trace_bytes", TRACE_BYTES);
#ifdef BVM_BENCH_DIGEST_RECORDER
  out_str(" recorder=digest");
#elif defined(BVM_BENCH_NO_RECORDER)
  out_str(" recorder=none");
#else
  out_str(" recorder=full");
#endif
#ifdef BVM_BENCH_LIVE_FAST
  int32_t live_route = bench_live_fast_route();
  if (live_route == 1) out_str(" ran_in=fast");
  if (live_route == 0) out_str(" ran_in=stack");
  out_kv("translate_cycles", bench_live_translation_cycles());
#endif
#ifdef BVM_BENCH_ESP32_OWNED_GPIO
  out_str(" gpio_port=owned");
#endif
#ifdef BVM_BENCH_EXTRA_FEATURES_NAME
  /* build.sh: firmware features added beyond the mode's own, or "none". */
  out_str(" extra_features=" BVM_BENCH_EXTRA_FEATURES_NAME);
#endif
  if (module_len >= 0) {
    out_kv("module_len", (uint32_t)module_len);
#ifdef BVM_BENCH_EMBEDDED_FAST
    out_kv("translate_cycles", bench_embedded_translation_cycles());
#endif
  }
  out_str(info);
  out_byte('\n');
  out_end_chunk();
}

/* Sent once at startup, unasked: a host that sees it in the middle of a run
   knows the board rebooted (brownout, watchdog, a USB glitch) and fails the
   run at once instead of waiting out a timeout. */
static void emit_reset(void) {
  out_str("#BVMRESET board=" BENCH_BOARD " mode=");
  out_str(MODE_NAME);
  out_str("\n");
  out_end_chunk();
}

static void emit_trial(uint32_t trial, uint8_t status, uint8_t kind, uint32_t value,
                       uint32_t instructions, uint32_t call_cycles) {
  out_str("#BVMTRACE board=" BENCH_BOARD " mode=");
  out_str(MODE_NAME);
  out_str(" wl=");
  out_str(WORKLOAD_NAME);
  out_kv("trial", trial);
  out_kv("status", status);
  out_kv("kind", kind);
  out_kv("value", value);
  out_kv("insns", instructions);
  out_kv("call", call_cycles);
  out_kv("n", event_count);
  out_kv("overflow", event_overflow);
#ifdef BVM_BENCH_DIGEST_RECORDER
  out_kv("effect_digest", effect_digest);
#endif
#ifdef BVM_BENCH_EMBEDDED_FAST
  /* run_trials emits a trace only after hearing that the VM ran fast. */
  out_str(" ran_in=fast");
#endif
#ifdef BVM_BENCH_LIVE_FAST
  int32_t route = bench_live_fast_route();
  if (route == 1) out_str(" ran_in=fast");
  if (route == 0) out_str(" ran_in=stack");
  out_kv("translate_cycles", bench_live_translation_cycles());
#endif
  out_byte('\n');
#if !defined(BVM_BENCH_DIGEST_RECORDER) && !defined(BVM_BENCH_NO_RECORDER)
  for (uint32_t i = 0; i < event_count; i++) {
    const bench_event_t *e = &events[i];
    out_u32(e->kind);
    out_byte(' ');
    out_u32(e->pin);
    out_byte(' ');
    out_u32(e->arg);
    out_byte(' ');
    out_u32(e->t_in);
    out_byte(' ');
    out_u32(e->t_out);
    out_byte('\n');
  }
#endif
  out_end_chunk();
}

/* ----- Commands ------------------------------------------------------------ */

/* The most trials one "#T" may ask for. A run asks for 30; the limit only
   stops a damaged command line from starting a run that would hold the
   board for hours (no command, not even "#R", is read during trials). */
#define BENCH_MAX_TRIALS 10000u

/* The trial count of "#T <n>": decimal digits, optionally surrounded by
   spaces, at most BENCH_MAX_TRIALS. Anything else (no digits, a trailing
   character, too many digits) returns -1, never a wrapped or partial
   number.

     " 30"  -> 30     "30x" -> -1     ""  -> -1     "99999999999" -> -1 */
static int32_t parse_trial_count(const char *s) {
  uint32_t v = 0;
  unsigned digits = 0;
  while (*s == ' ') s++;
  while (*s >= '0' && *s <= '9') {
    if (++digits > 5) return -1; /* 5 digits can't overflow; 10000 has 5 */
    v = v * 10u + (uint32_t)(*s++ - '0');
  }
  while (*s == ' ') s++;
  if (digits == 0 || *s != '\0' || v > BENCH_MAX_TRIALS) return -1;
  return (int32_t)v;
}

static void run_trials(uint32_t n);

#if BVM_BENCH_MODE == BVM_MODE_INTERP
/* The split trial (see bench_core.h): while bench_core_poll() reads, a "#T"
   is only remembered here for the language to run. */
static int polling;
static uint32_t pending_trials;
static uint32_t split_trial, split_t0;
static int split_open;
#endif

#ifdef BVM_BENCH_W0
/* BVM27 W0 (measurement builds only, see bench_w0.c): a "#M ..." command is
   only remembered here. It arrives from inside the VM's endpoint, which is in
   use at that moment, so the loop runs it after the poll has returned. */
char bench_w0_command[24];
void bench_w0_clear_trace(void) {
  reset_recorder();
}
void bench_w0_out_str(const char *s) { out_str(s); }
void bench_w0_out_kv(const char *key, uint32_t v) { out_kv(key, v); }
void bench_w0_out_byte(uint8_t b) { out_byte(b); }
void bench_w0_out_end_chunk(void) { out_end_chunk(); }
void bench_w0_run(const char *line);
#endif

/* line excludes the leading '#' and the '\n'. */
#if BVM_BENCH_MODE == BVM_MODE_INTERP
static volatile int exit_requested;
int bench_core_exit_requested(void) { return exit_requested; }
#endif

static void handle_command(const char *line) {
  switch (line[0]) {
    case 'I': emit_boot(); break;
    case 'T': {
      int32_t n = parse_trial_count(line + 1);
      if (n < 0) {
        out_str("#BVMERR bad trial count\n");
        out_end_chunk();
      } else {
#if BVM_BENCH_MODE == BVM_MODE_INTERP
        if (polling && n > 0) {
          pending_trials = (uint32_t)n;
          break;
        }
#endif
        run_trials((uint32_t)n);
      }
      break;
    }
    case 'R': out_flush(); port_serial_flush(); port_reset(); break;
    case 'B': out_flush(); port_serial_flush(); port_bootloader(); break;
#ifdef BVM_BENCH_W0
    case 'M': {
      size_t i = 0;
      while (line[i] && i + 1 < sizeof bench_w0_command) {
        bench_w0_command[i] = line[i];
        i++;
      }
      bench_w0_command[i] = '\0';
      break;
    }
#endif
#if BVM_BENCH_MODE == BVM_MODE_INTERP
    /* Interpreter builds only: leave serve() for the language's REPL, so the
       host can upload an edited workload (BVM21 iteration latency). */
    case 'X':
      out_str("#BVMEXIT\n");
      out_end_chunk();
      out_flush();
      exit_requested = 1;
      break;
#endif
    default: break;
  }
}

/* Read a byte, waiting up to timeout_ms. */
static int read_wait(uint32_t timeout_ms) {
  uint32_t start = port_millis();
  for (;;) {
    int b = port_serial_read();
    if (b >= 0) return b;
    if (port_millis() - start >= timeout_ms) return -1;
  }
}

/* Read the rest of a command line after '#' (first already read).

   A command runs only when its '\n' arrives. Anything else discards it:
   a 0x00 (the host's resynchronisation byte), a 100 ms gap, or a line too
   long for the buffer. A line cut short by a lost byte or a failed write
   must never run as a different command: "#T 30" losing its last digit is
   "#T 3", so a partial line is dropped, never executed. */
static void read_command(int first) {
  char line[24];
  size_t n = 0;
  int too_long = 0;
  int c = first;
  while (c >= 0 && c != '\n' && c != 0) {
    if (n + 1 < sizeof line) {
      line[n++] = (char)c;
    } else {
      too_long = 1;
    }
    c = read_wait(100);
  }
  line[n] = 0;
  if (c == '\n' && n && !too_long) handle_command(line);
}

/* ----- Live mode: the VM's endpoint reads through here --------------------- */

#if BVM_BENCH_MODE == BVM_MODE_LIVE
extern void bench_live_init(uint32_t nonce);
extern int32_t bench_live_poll(void);

static int at_frame_boundary = 1;
static int stashed = -1;

int32_t bench_serial_read(void) {
  if (stashed >= 0) {
    int b = stashed;
    stashed = -1;
    at_frame_boundary = 0;
    return b;
  }
  int b = port_serial_read();
  if (b < 0) return -1;
  if (at_frame_boundary && b == '#') {
    int next = read_wait(50);
    if (next == 0x01) {
      /* A COBS frame whose first zero is 35 bytes in: pass it through. */
      stashed = next;
      at_frame_boundary = 0;
      return b;
    }
    read_command(next);
    return -1;
  }
  at_frame_boundary = (b == 0);
  return b;
}

int32_t bench_serial_write(const uint8_t *bytes, size_t len) {
  out_flush();
  port_serial_write(bytes, len);
  return 0;
}

static uint32_t live_trials;

static void run_trials(uint32_t n) { (void)n; /* live runs come as RUN frames */ }

void bench_core_setup(void) {
  bench_live_init(port_cycles() ^ 0xB20B20u);
  emit_reset();
}

void bench_core_loop(void) {
  /* Hooks fire only while a RUN frame is served, so a non-empty trace after
     a poll means that poll ran the program; the cycles around it are the
     device-side cost of the RUN: frame input, decode, CRC, validation,
     execution and the report frame. */
  reset_recorder();
  uint32_t t0 = port_cycles();
  int32_t served = bench_live_poll();
  uint32_t t1 = port_cycles();
  if (served == 1 && event_count > 0) {
    /* Status and return value travel in the RUN_REPORT frame. */
    emit_trial(live_trials++, 255, 255, 0, 0, t1 - t0);
  }
#ifdef BVM_BENCH_W0
  if (bench_w0_command[0]) {
    bench_w0_run(bench_w0_command);
    bench_w0_command[0] = '\0';
  }
#endif
}

/* ----- Embedded, native and hand-written builds ----------------------------- */

#else

typedef struct {
  uint8_t status;
  uint8_t kind;
  uint32_t value;
  uint32_t instructions;
} bench_result_t;

#if BVM_BENCH_MODE == BVM_MODE_EMBEDDED
extern int32_t bench_embedded_init(void);
extern void bench_embedded_run(uint32_t budget, bench_result_t *out);
extern void bench_embedded_release(void);
#ifdef BVM_BENCH_EMBEDDED_FAST
extern uint8_t bench_embedded_ran_fast(void);
#endif
/* An instruction budget far above any workload; native code has none. */
#define VM_BUDGET 10000000u
#else
extern bvm_native_result_t bench_workload(void);
#endif

int32_t bench_serial_read(void) { return port_serial_read(); }
int32_t bench_serial_write(const uint8_t *bytes, size_t len) {
  port_serial_write(bytes, len);
  return 0;
}

/* What ends the answer to a "#T": a hosted build's facts about the run,
   then #BVMDONE. */
static void end_of_trials(void) {
#ifdef BVM_BENCH_HOSTED
  char facts[128];
  size_t n = bench_hosted_run_facts(facts, sizeof facts - 1);
  facts[n] = 0;
  out_str("#BVMFACTS board=" BENCH_BOARD " mode=");
  out_str(MODE_NAME);
  out_str(" wl=");
  out_str(WORKLOAD_NAME);
  out_str(facts);
  out_byte('\n');
  out_end_chunk();
#endif
  out_str("#BVMDONE\n");
  out_end_chunk();
}

static void run_trials(uint32_t n) {
#ifdef BVM_BENCH_EMBEDDED_FAST
  if (module_len < 0) {
    out_str("#BVMERR no checked embedded fast image\n");
    out_end_chunk();
    return;
  }
#endif
  for (uint32_t trial = 0; trial < n; trial++) {
    bench_result_t r = {1, 0, 0, 0};
    reset_recorder();
    uint32_t t0 = port_cycles();
#if BVM_BENCH_MODE == BVM_MODE_EMBEDDED
    bench_embedded_run(VM_BUDGET, &r);
#else
    bvm_native_result_t native = bench_workload();
    r.status = native.status;
    r.kind = native.kind;
    r.value = native.value;
#endif
#ifndef BVM_BENCH_SENSOR
    uint32_t t1 = port_cycles();
#endif
#if BVM_BENCH_MODE == BVM_MODE_EMBEDDED
    /* What a halt left (the VM keeps it for exactly this call) is released
     * after the clock stops, so the timed region holds interpretation
     * only, as the native modes' does. See README, "What a trial times". */
    bench_embedded_release();
#ifdef BVM_BENCH_EMBEDDED_FAST
    if (bench_embedded_ran_fast() != 1) {
      out_str("#BVMERR embedded trial did not run fast or release failed\n");
      out_end_chunk();
      return;
    }
#endif
#endif
#ifdef BVM_BENCH_SENSOR
    /* Charge the bus close in all sensor arms, including VM-owned release. */
    uint32_t t1 = port_cycles();
#endif
    emit_trial(trial, r.status, r.kind, r.value, r.instructions, t1 - t0);
    port_delay_ms(20);
  }
  end_of_trials();
}

#if BVM_BENCH_MODE == BVM_MODE_INTERP
uint32_t bench_core_poll(void) {
  int b;
  polling = 1;
  while (!pending_trials && !exit_requested && (b = port_serial_read()) >= 0) {
    if (b == '#') read_command(read_wait(100));
  }
  polling = 0;
  uint32_t n = pending_trials;
  pending_trials = 0;
  if (n) split_trial = 0;
  return n;
}

void bench_trial_begin(void) {
  reset_recorder();
  split_open = 1;
  split_t0 = port_cycles(); /* last, so only the workload follows */
}

void bench_trial_end(uint8_t status, uint8_t kind, uint32_t value) {
  uint32_t t1 = port_cycles(); /* first, as in run_trials */
  if (!split_open) return;
  split_open = 0;
  emit_trial(split_trial++, status, kind, value, 0, t1 - split_t0);
  port_delay_ms(20);
}

void bench_core_done(void) { end_of_trials(); }
#endif

void bench_core_setup(void) {
#if BVM_BENCH_MODE == BVM_MODE_EMBEDDED
  module_len = bench_embedded_init();
#endif
#if BVM_BENCH_MODE == BVM_MODE_INTERP
  exit_requested = 0;
#endif
  emit_reset();
}

void bench_core_loop(void) {
  int b = port_serial_read();
  if (b == '#') read_command(read_wait(100));
}
#endif

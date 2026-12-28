/*
 * The six hardware hooks of the Board VM native ABI (bvm_native.h).
 *
 * Every deployment mode reaches the hardware only through these functions:
 * the VM's BoardHal (Rust, live and embedded builds) calls them, and native
 * ejected or hand-written C calls them directly. They use the ordinary
 * Arduino API, as an Arduino developer would, and record each call in the
 * trace. The recording cost is therefore identical in every mode.
 *
 * Bench pin policy: a program may use GPIO2 (the DevKit's blue LED, output)
 * and GPIO4 (input with pull-up, nothing attached, so it always reads HIGH).
 * Any other pin is refused with -1, which the VM reports as a fault and
 * native code turns into a faulted result.
 */
#include <Arduino.h>
#include "bvm_native.h"
#include "bench_trace.h"
#include "bench_config.h"

enum { EV_OPEN = 1, EV_WRITE, EV_READ, EV_CLOSE, EV_SLEEP, EV_NOW, EV_REFUSED };

typedef struct {
  uint32_t t_in;
  uint32_t t_out;
  uint8_t kind;
  uint8_t pin;
  uint16_t arg;
} bench_event_t;

static bench_event_t events[BENCH_TRACE_MAX];
static uint32_t event_count;
static uint32_t event_overflow;

extern "C" uint32_t bench_cycles(void) { return ESP.getCycleCount(); }

static void record(uint8_t kind, uint16_t pin, uint16_t arg, uint32_t t_in) {
  uint32_t t_out = ESP.getCycleCount();
  if (event_count < BENCH_TRACE_MAX) {
    events[event_count].t_in = t_in;
    events[event_count].t_out = t_out;
    events[event_count].kind = kind;
    events[event_count].pin = (uint8_t)pin;
    events[event_count].arg = arg;
    event_count++;
  } else {
    event_overflow++;
  }
}

static bool pin_allowed(uint16_t pin) { return pin == 2 || pin == 4; }

extern "C" int32_t bvm_hook_gpio_open(uint16_t pin, uint8_t mode) {
  uint32_t t = ESP.getCycleCount();
  static const uint8_t modes[4] = {INPUT, OUTPUT, INPUT_PULLUP, INPUT_PULLDOWN};
  if (!pin_allowed(pin) || mode > 3) {
    record(EV_REFUSED, pin, mode, t);
    return -1;
  }
  pinMode(pin, modes[mode]);
  record(EV_OPEN, pin, mode, t);
  return 0;
}

extern "C" int32_t bvm_hook_gpio_write(uint16_t pin, uint8_t level) {
  uint32_t t = ESP.getCycleCount();
  if (!pin_allowed(pin)) {
    record(EV_REFUSED, pin, level, t);
    return -1;
  }
  digitalWrite(pin, level ? HIGH : LOW);
  record(EV_WRITE, pin, level ? 1 : 0, t);
  return 0;
}

extern "C" int32_t bvm_hook_gpio_read(uint16_t pin) {
  uint32_t t = ESP.getCycleCount();
  if (!pin_allowed(pin)) {
    record(EV_REFUSED, pin, 0, t);
    return -1;
  }
  int32_t value = digitalRead(pin) == HIGH ? 1 : 0;
  record(EV_READ, pin, (uint16_t)value, t);
  return value;
}

extern "C" int32_t bvm_hook_gpio_close(uint16_t pin) {
  uint32_t t = ESP.getCycleCount();
  if (!pin_allowed(pin)) {
    record(EV_REFUSED, pin, 0, t);
    return -1;
  }
  /* Releasing ownership has no electrical effect on this bench; the
     workloads drive the LED low before closing it. */
  record(EV_CLOSE, pin, 0, t);
  return 0;
}

extern "C" int32_t bvm_hook_sleep_ms(uint16_t duration_ms) {
  uint32_t t = ESP.getCycleCount();
  delay(duration_ms);
  record(EV_SLEEP, 0, duration_ms, t);
  return 0;
}

extern "C" uint32_t bvm_hook_now_ms(void) {
  uint32_t t = ESP.getCycleCount();
  uint32_t now = millis();
  record(EV_NOW, 0, 0, t);
  return now;
}

extern "C" void bench_trace_reset(void) {
  event_count = 0;
  event_overflow = 0;
}

extern "C" uint32_t bench_trace_count(void) { return event_count; }

extern "C" void bench_emit_trial(uint32_t trial, uint8_t status, uint8_t kind, uint32_t value,
                                 uint32_t instructions, uint32_t call_cycles) {
  Serial.printf("#BVMTRACE mode=%s wl=%s trial=%lu status=%u kind=%u value=%lu insns=%lu "
                "call=%lu n=%lu overflow=%lu\n",
                BVM_BENCH_MODE_NAME, BVM_BENCH_WORKLOAD, (unsigned long)trial, status, kind,
                (unsigned long)value, (unsigned long)instructions, (unsigned long)call_cycles,
                (unsigned long)event_count, (unsigned long)event_overflow);
  for (uint32_t i = 0; i < event_count; i++) {
    Serial.printf("%u %u %u %lu %lu\n", events[i].kind, events[i].pin, events[i].arg,
                  (unsigned long)events[i].t_in, (unsigned long)events[i].t_out);
  }
  Serial.write((uint8_t)0);
  /* Let the UART drain before the next trial, so transmit interrupts never
     overlap a measured run. */
  Serial.flush();
}

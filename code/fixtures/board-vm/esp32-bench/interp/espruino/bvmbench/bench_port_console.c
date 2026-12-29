/*
 * BVM21: the half of the bench port that is the same on the ESP32 and in the
 * host build: the serial link, which is Espruino's own console. Command
 * bytes are taken from the console's event queue, where REPL input would
 * arrive, and chunks go out through jshTransmit, as print() output does.
 */
#include <stdbool.h>

#include "jsdevices.h"
#include "jshardware.h"
#include "jsinteractive.h"
#include "jsvar.h"

#include "bench_config.h"
#include "bench_port.h"
#include "bench_port_espruino.h"

int port_serial_read(void) {
  static uint8_t event[IOEVENT_MAX_LEN];
  static unsigned int len, pos;
  while (pos >= len) {
    pos = 0;
    len = 0;
    if (jshPopIOEventOfType(jsiGetConsoleDevice(), event, &len) == EV_NONE) {
      len = 0;
      /* If the queue once filled and Espruino sent XOFF, send XON: its
         idle loop, which normally does, is not running under serve(). */
      jshSetFlowControlAllReady();
      bench_port_idle();
      return -1;
    }
  }
  return event[pos++];
}

void port_serial_write(const uint8_t *bytes, size_t len) {
  IOEventFlags console = jsiGetConsoleDevice();
  for (size_t i = 0; i < len; i++) jshTransmit(console, bytes[i]);
}

/* After cpu_hz and trace_max: what was built, how much the interpreter has
   left, and what is true of this run that the host refuses to take on
   trust (the radios' state, where the workload's code is). */
size_t port_info(char *buf, size_t cap) {
  const char *where;
  int tokenised;
  bvmbench_code_info(&where, &tokenised);
  unsigned total = jsvGetMemoryTotal();
  int n = bench_port_info(buf, cap, total, total - jsvGetMemoryUsage(), where,
                          tokenised);
  if (n < 0) return 0;
  return (size_t)n < cap ? (size_t)n : cap - 1;
}

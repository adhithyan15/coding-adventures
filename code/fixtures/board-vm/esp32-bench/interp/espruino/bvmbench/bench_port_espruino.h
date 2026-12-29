/* BVM21: what the shared console half of the Espruino bench port asks of the
   half for one machine (the ESP32, or the host used to test it). */
#ifndef BENCH_PORT_ESPRUINO_H
#define BENCH_PORT_ESPRUINO_H
#include <stddef.h>
#include "jswrap_bvmbench.h"

/* No command byte is waiting: give other tasks the CPU briefly. */
void bench_port_idle(void);

/* port_info, as snprintf would return it. */
int bench_port_info(char *buf, size_t cap, unsigned vars, unsigned free_vars,
                    const char *where, int tokenised);
#endif

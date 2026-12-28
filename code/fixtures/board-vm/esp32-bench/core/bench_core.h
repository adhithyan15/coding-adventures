/* The shared bench core: see bench_core.c. */
#ifndef BENCH_CORE_H
#define BENCH_CORE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

void bench_core_setup(void);
void bench_core_loop(void);

/* For the VM's live endpoint (Rust): the serial stream with the bench's
   text commands removed, and the raw write path. */
int32_t bench_serial_read(void);
int32_t bench_serial_write(const uint8_t *bytes, size_t len);

/* Interpreter builds (BVM_MODE_INTERP, BVM21) only: nonzero once the host
   has sent #X. The interpreter's serve() calls bench_core_setup() once and
   then bench_core_loop() until this is set, then returns to its REPL. In
   that mode the port also supplies bench_workload() (it calls the language's
   function) and the two names the chunks report. */
int bench_core_exit_requested(void);
const char *bench_interp_mode_name(void);
const char *bench_interp_workload_name(void);

#ifdef __cplusplus
}
#endif
#endif

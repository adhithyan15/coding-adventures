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

/*
 * Interpreter builds whose language cannot be called from C (AtomVM's NIFs
 * cannot call Erlang): the language drives the trials itself (BVM21a,
 * "Calling the workload"). It loops on bench_core_poll(); for each trial of
 * a "#T n" it calls bench_trial_begin(), runs the workload, then
 * bench_trial_end() with the result; after the last, bench_core_done().
 *
 *   n = bench_core_poll();          answers #I, #R, #B, #X in place
 *   repeat n times:
 *       bench_trial_begin();        clears the trace, reads the counter
 *       ... the workload ...
 *       bench_trial_end(s, k, v);   reads the counter, sends the trace
 *   bench_core_done();              sends #BVMDONE
 *
 * bench_core_poll() returns 0 when no trials are asked for. It consumes
 * whatever serial bytes are waiting and runs no workload itself. A
 * "#T 0" is answered with #BVMDONE at once, as the firmware builds do. A
 * bench_trial_end() without a begin sends nothing, so a driver bug shows as
 * a missing trial, never as a trace with made-up times.
 */
uint32_t bench_core_poll(void);
void bench_trial_begin(void);
void bench_trial_end(uint8_t status, uint8_t kind, uint32_t value);
void bench_core_done(void);

/*
 * Hosted builds only (build.sh <board> hosted, which defines
 * BVM_BENCH_HOSTED): what only the engine's glue knows, written into buf as
 * " key=value" words. Both return the bytes written, at most cap.
 *
 *   boot   on the boot chunk: the integer width and the like. Must not load
 *          the engine: it is asked before any trial.
 *   run    after the trials of a "#T", in a "#BVMFACTS" chunk:
 *          load_cycles=<cycles to create the engine and load the program>,
 *          heap use.
 */
size_t bench_hosted_boot_info(char *buf, size_t cap);
size_t bench_hosted_run_facts(char *buf, size_t cap);

#ifdef __cplusplus
}
#endif
#endif

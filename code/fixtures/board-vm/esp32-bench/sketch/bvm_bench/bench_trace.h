/*
 * Bench trace: every hardware effect, timestamped with the Xtensa cycle
 * counter (CCOUNT, 240 MHz on this bench, so one count is ~4.17 ns).
 *
 * One record per hook call:
 *   t_in   CCOUNT when the hook was entered
 *   t_out  CCOUNT when the effect had completed
 *   kind   1 open, 2 write, 3 read, 4 close, 5 sleep, 6 now, 7 refused
 *   pin    GPIO number
 *   arg    mode, level, value read, or sleep milliseconds
 *
 * CCOUNT wraps every 2^32 cycles (about 17.9 s at 240 MHz). Every region we
 * measure is far shorter, so unsigned subtraction gives the right interval.
 */
#ifndef BENCH_TRACE_H
#define BENCH_TRACE_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

#define BENCH_TRACE_MAX 1100u

uint32_t bench_cycles(void);
void bench_trace_reset(void);
uint32_t bench_trace_count(void);
/* Write one trial as a text chunk ending in a 0x00 byte (see host). */
void bench_emit_trial(uint32_t trial, uint8_t status, uint8_t kind, uint32_t value,
                      uint32_t instructions, uint32_t call_cycles);

#ifdef __cplusplus
}
#endif
#endif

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

#ifdef __cplusplus
}
#endif
#endif

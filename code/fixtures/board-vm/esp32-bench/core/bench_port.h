/*
 * The board port: everything the bench core needs from a board, and nothing
 * else. Each board implements these once (boards/<board>/). The bench core,
 * the hooks and the trace are shared, so every board is measured by the same
 * code; only these primitives differ.
 *
 *   cycles     a free-running 32-bit CPU cycle counter
 *   pins       configure, drive and sample one GPIO
 *   time       blocking delay and a millisecond clock
 *   serial     non-blocking byte read, blocking write, flush
 *   control    software reset, and (where possible) reset into the
 *              bootloader so the host can reflash without hands
 */
#ifndef BENCH_PORT_H
#define BENCH_PORT_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

uint32_t port_cycles(void);
uint32_t port_cpu_hz(void);

/* The CPU core the caller is running on, from the chip (0 on a single-core
 * part). The ESP32's cycle counter is per core and the two cores do not do
 * the same background work, so every boot chunk says which one the bench
 * runs on and the comparison holds engines to Board VM's (BVM21a). */
uint32_t port_core(void);

/* The clock and read mode of the bus code is fetched from flash on, as read
 * from the controller. 0 and "unknown" where there is a setting that could
 * not be read. BENCH_FLASH_NOT_APPLICABLE and "n/a" where there is no such
 * setting at all: code in internal flash (Uno R4).
 * Every port must implement both, so no build can leave them out, and a
 * comparison never treats "unknown" as equal to anything without being told
 * to (analyze.py). */
#define BENCH_FLASH_NOT_APPLICABLE 0xFFFFFFFFu
uint32_t port_flash_hz(void);
const char *port_flash_mode(void);

/* mode: 0 input, 1 output, 2 input with pull-up, 3 input with pull-down.
 * Returns 0, or -1 if this board cannot provide that mode; then nothing is
 * changed. A port must never substitute a different mode (for example a
 * floating input for a pull-down it lacks): the program asked for a
 * specific electrical state, and a silent substitute reads differently. */
int port_pin_mode(uint8_t pin, uint8_t mode);
void port_pin_write(uint8_t pin, uint8_t level);
int port_pin_read(uint8_t pin);

/* The optional sensor fixture uses STOP-delimited transfers on one bus.
 * The write length is one register pointer or a register plus one byte. */
int32_t port_i2c_open(void);
int32_t port_i2c_write(uint8_t address, const uint8_t *bytes, uint8_t len);
int32_t port_i2c_read_u8(uint8_t address);
int32_t port_i2c_close(void);

int32_t bvm_sensor_open(void);
int32_t bvm_sensor_write(uint8_t address, const uint8_t *bytes, uint8_t len);
int32_t bvm_sensor_read_u8(uint8_t address);
int32_t bvm_sensor_close(void);

void port_delay_ms(uint16_t ms);
uint32_t port_millis(void);

int port_serial_read(void); /* next byte, or -1 if none is waiting */
void port_serial_write(const uint8_t *bytes, size_t len);
void port_serial_flush(void);

void port_reset(void);
void port_bootloader(void);

/* The Board VM library panicked (a bug, never a program's fault): stop and
 * restart the board. Each port chooses how; it must not return. A port
 * implements this instead of defining the C library's abort(), which would
 * replace a function it does not own. */
void port_panic(void) __attribute__((noreturn));

/* Append " key=value" board facts (chip, memory, SDK) to buf. */
size_t port_info(char *buf, size_t cap);

#ifdef __cplusplus
}
#endif
#endif

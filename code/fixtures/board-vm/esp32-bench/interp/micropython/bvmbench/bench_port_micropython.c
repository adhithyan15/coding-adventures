/*
 * BVM21: the BVM20 board port (bench_port.h) on top of MicroPython.
 *
 * The bench core measures every contender with the same C code. This file
 * supplies what the core needs from a board, choosing at each point the
 * same primitive the BVM20 firmware port for that board uses, so the
 * interpreter is not measured with a cheaper or dearer effect than the VM:
 *
 *   | Need          | ESP32 here                | ESP32 in BVM20 (Arduino)          |
 *   |---------------|---------------------------|-----------------------------------|
 *   | cycle counter | CCOUNT (mp_hal_ticks_cpu) | CCOUNT (ESP.getCycleCount)        |
 *   | pin write     | gpio_set_level            | digitalWrite → gpio_set_level     |
 *   | pin read      | gpio_get_level            | digitalRead → gpio_get_level      |
 *   | delay         | mp_hal_delay_ms (FreeRTOS)| delay (FreeRTOS)                  |
 *   | serial        | the REPL's UART0          | Serial (UART0)                    |
 *
 * Arduino's digitalWrite also checks its peripheral manager before calling
 * gpio_set_level, so on the ESP32 this side's effect is, if anything, a few
 * cycles cheaper. The effect *gap* (cycles between one effect finishing and
 * the next starting) excludes the effect itself either way.
 *
 * The serial link is the interpreter's own console: the host's command
 * lines arrive where REPL input would, and the core's chunks go out where
 * print() output would. serve() turns off the Ctrl-C character while it
 * runs, so no byte of the protocol is taken as an interrupt.
 *
 * Nothing here identifies the unit: unlike the BVM20 firmware, the boot
 * chunk carries no MAC address or unique ID.
 */
#include <stdio.h>
#include <stdlib.h>

#include "py/gc.h"
#include "py/mphal.h"
#include "py/mpconfig.h"
#include "py/stream.h"

#include "bench_config.h"
#include "bench_port.h"

#if defined(BVM_BENCH_BOARD_ESP32)
#include "driver/gpio.h"
#include "esp_idf_version.h"
#include "esp_system.h"

extern int esp_clk_cpu_freq(void);

uint32_t port_cycles(void) { return (uint32_t)mp_hal_ticks_cpu(); }
uint32_t port_cpu_hz(void) { return (uint32_t)esp_clk_cpu_freq(); }

/* mode: 0 input, 1 output, 2 input with pull-up, 3 input with pull-down,
   as Arduino's pinMode configures them. */
int port_pin_mode(uint8_t pin, uint8_t mode) {
  if (mode > 3 || !GPIO_IS_VALID_GPIO(pin)) return -1;
  gpio_config_t config = {
      .pin_bit_mask = 1ULL << pin,
      .mode = mode == 1 ? GPIO_MODE_INPUT_OUTPUT : GPIO_MODE_INPUT,
      .pull_up_en = mode == 2 ? GPIO_PULLUP_ENABLE : GPIO_PULLUP_DISABLE,
      .pull_down_en = mode == 3 ? GPIO_PULLDOWN_ENABLE : GPIO_PULLDOWN_DISABLE,
      .intr_type = GPIO_INTR_DISABLE,
  };
  return gpio_config(&config) == ESP_OK ? 0 : -1;
}
void port_pin_write(uint8_t pin, uint8_t level) { gpio_set_level(pin, level ? 1 : 0); }
int port_pin_read(uint8_t pin) { return gpio_get_level(pin) != 0; }

/* The REPL UART is driven through the HAL, with no driver to wait on, and
   writes block until bytes are in its 128-byte FIFO. At 115,200 baud that
   FIFO drains in about 11 ms. */
void port_serial_flush(void) { mp_hal_delay_ms(20); }
void port_reset(void) { esp_restart(); }

/* The SDK under the interpreter, as " key=value". */
static const char *port_sdk_key(void) { return "idf"; }
static const char *port_sdk_version(void) { return esp_get_idf_version(); }

#else
#error "bvmbench: this MicroPython port has no bench port yet"
#endif

/* ----- The same on every MicroPython port ---------------------------------- */

void port_delay_ms(uint16_t ms) { mp_hal_delay_ms(ms); }
uint32_t port_millis(void) { return (uint32_t)mp_hal_ticks_ms(); }

int port_serial_read(void) {
  if ((mp_hal_stdio_poll(MP_STREAM_POLL_RD) & MP_STREAM_POLL_RD) == 0) return -1;
  return mp_hal_stdin_rx_chr();
}
void port_serial_write(const uint8_t *bytes, size_t len) {
  mp_hal_stdout_tx_strn((const char *)bytes, len);
}

/* MicroPython is reflashed with its own tools, not through the bench. */
void port_bootloader(void) {}

void port_panic(void) { abort(); }

/* After cpu_hz and trace_max: what was built, and how much heap the
   workload has left. Free heap matters here as it does not for firmware:
   MicroPython allocates (big integers, closures) while a workload runs. */
size_t port_info(char *buf, size_t cap) {
  gc_info_t heap;
  gc_info(&heap);
  int n = snprintf(buf, cap, " impl=micropython mpy=%s %s=%s heap_free=%u",
                   MICROPY_VERSION_STRING, port_sdk_key(), port_sdk_version(),
                   (unsigned)heap.free);
  if (n < 0) return 0;
  return (size_t)n < cap ? (size_t)n : cap - 1;
}

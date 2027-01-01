/*
 * port_flash_hz and port_flash_mode (bench_port.h) for any ESP32 build:
 * BVM20's Arduino firmware, and the MicroPython and Espruino modules, which
 * sit on ESP-IDF 5.x and 4.4. Include it in exactly one file of a port; it
 * defines the two functions.
 *
 * Read when the boot chunk is written, so after the application has set the
 * flash clock it runs with.
 */
#ifndef BENCH_ESP32_FLASH_H
#define BENCH_ESP32_FLASH_H
#include "soc/soc.h"
#include "soc/spi_reg.h"

#include "bench_flash.h"

uint32_t port_flash_hz(void) {
  return bench_esp32_flash_hz(REG_READ(SPI_CLOCK_REG(0)), APB_CLK_FREQ);
}
const char *port_flash_mode(void) {
  return bench_esp32_flash_mode(REG_READ(SPI_CTRL_REG(0)));
}

#endif

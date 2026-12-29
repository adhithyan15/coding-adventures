/*
 * BVM21: the BVM20 board port (bench_port.h) on Espruino's ESP32 build.
 *
 * Every effect is made with the primitive the MicroPython ESP32 port uses
 * (../../micropython/bvmbench/bench_port_micropython.c), which is the one
 * BVM20's Arduino firmware reaches, so the hooks cost the same:
 *
 *   | Need          | here                      | BVM20 (Arduino)                   |
 *   |---------------|---------------------------|-----------------------------------|
 *   | cycle counter | CCOUNT (rsr)              | CCOUNT (ESP.getCycleCount)        |
 *   | pin write     | gpio_set_level            | digitalWrite → gpio_set_level     |
 *   | pin read      | gpio_get_level            | digitalRead → gpio_get_level      |
 *   | delay         | vTaskDelay + busy-wait    | delay (FreeRTOS, 1000 Hz tick)    |
 *   | serial        | Espruino's console, UART0 | Serial (UART0)                    |
 *
 * Espruino's own digitalWrite also re-routes the pin through the GPIO matrix
 * on every write; the hooks do not use it.
 *
 * Espruino's FreeRTOS tick is 100 Hz, so vTaskDelay alone rounds a delay to
 * 10 ms and can end up to a tick early. The delay here sleeps whole ticks
 * while more than one remains and busy-waits the rest, so it lasts what was
 * asked, as delay() and MicroPython's mp_hal_delay_ms do.
 *
 * The task that runs JavaScript is pinned to core 0, so CCOUNT is one
 * counter throughout.
 *
 * Nothing here identifies the unit: no MAC address or serial number.
 */
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

#include "driver/gpio.h"
#include "esp_heap_caps.h"
#include "esp_idf_version.h"
#include "esp_log.h"
#include "esp_system.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "rom/ets_sys.h"

#include "jshardware.h"
#include "jshardwareESP32.h"
#include "jsutils.h"

#include "bench_build.h" /* written by build_espruino.sh */
#include "bench_config.h"
#include "bench_port.h"
#include "bench_port_espruino.h"

extern int esp_clk_cpu_freq(void);

/* Defines port_flash_hz and port_flash_mode from the SPI0 registers. */
#include "bench_esp32_flash.h"

uint32_t port_cycles(void) {
  uint32_t count;
  __asm__ __volatile__("rsr %0, ccount" : "=a"(count));
  return count;
}
uint32_t port_cpu_hz(void) { return (uint32_t)esp_clk_cpu_freq(); }
uint32_t port_core(void) { return (uint32_t)xPortGetCoreID(); }

/* mode: 0 input, 1 output, 2 input with pull-up, 3 input with pull-down,
   as Arduino's pinMode configures them.

   ESP-IDF 4.4's gpio_config logs every call at INFO level to UART0, which
   carries the bench protocol here: the line landed inside the trace chunk
   of every trial, so the host could not read one (measured on the board,
   2026-12-28). The Arduino ESP32 core BVM20 runs on builds its IDF with
   CONFIG_LOG_DEFAULT_LEVEL=1 (errors only), so its pinMode prints nothing;
   this sets the gpio driver to the same level before its first call. */
int port_pin_mode(uint8_t pin, uint8_t mode) {
  static bool gpio_log_quiet;
  if (!gpio_log_quiet) {
    esp_log_level_set("gpio", ESP_LOG_ERROR);
    gpio_log_quiet = true;
  }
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

void port_delay_ms(uint16_t ms) {
  const int64_t tick_us = 1000 * portTICK_PERIOD_MS;
  int64_t end = esp_timer_get_time() + (int64_t)ms * 1000;
  int64_t left;
  while ((left = end - esp_timer_get_time()) > 2 * tick_us)
    vTaskDelay((TickType_t)(left / tick_us - 1));
  /* Every delay longer than a tick blocks at least once, until the next
     tick (at most one tick, so never past the end), so the 20 ms pause
     between trials lets core 0's idle task run. Without it a run of trials
     never blocked (a 20 ms delay was all busy-wait), and ESP-IDF's task
     watchdog (5 s) printed its report into the trace of the trial it fired
     in (measured, 2026-12-28: one toggle and one mix trial in five
     corrupt). vTaskDelay(0) would not do: it yields only to tasks of the
     same or higher priority, and the idle task's is the lowest. */
  if (left > tick_us) vTaskDelay(1);
  while ((left = end - esp_timer_get_time()) > 0) ets_delay_us((uint32_t)left);
}
uint32_t port_millis(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

/* Espruino's console bytes reach the queue from another task in batches up to
   50 ms apart; sleeping a tick here also lets the idle task run, so the task
   watchdog has nothing to report into the protocol stream. */
void bench_port_idle(void) { vTaskDelay(1); }

/* The UART's FIFO (128 bytes) drains in about 11 ms at 115,200 baud. */
void port_serial_flush(void) {
  jshTransmitFlush();
  port_delay_ms(20);
}
void port_reset(void) { esp_restart(); }
/* Espruino is reflashed with esptool, not through the bench. */
void port_bootloader(void) {}
void port_panic(void) { abort(); }

int bench_port_info(char *buf, size_t cap, unsigned vars, unsigned free_vars,
                    const char *where, int tokenised) {
  return snprintf(buf, cap,
                  " impl=espruino opt=" BVM_BENCH_ESPRUINO_OPT " espruino=%s idf=%s "
                  "vars=%u free_vars=%u heap_free=%u ble=%d wifi=%d code=%s "
                  "tokens=%d",
                  JS_VERSION, esp_get_idf_version(), vars, free_vars,
                  (unsigned)heap_caps_get_free_size(MALLOC_CAP_8BIT),
                  (int)ESP32_Get_NVS_Status(ESP_NETWORK_BLE),
                  (int)ESP32_Get_NVS_Status(ESP_NETWORK_WIFI), where, tokenised);
}

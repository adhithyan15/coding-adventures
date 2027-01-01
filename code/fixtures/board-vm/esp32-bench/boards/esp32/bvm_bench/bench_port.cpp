/*
 * ESP32 DevKit V1 port layer of the BVM20 bench (see core/bench_port.h).
 * Cycle counter: Xtensa CCOUNT, the CPU clock (240 MHz on this bench).
 * Pins, delay and clock: the Arduino ESP32 core, as an Arduino developer
 * would use them.
 */
#include <Arduino.h>
#include <esp_mac.h>
#include "bench_core.h"
#include "bench_port.h"
#include "bench_config.h"

extern "C" {
/* Defines port_flash_hz and port_flash_mode from the SPI0 registers. */
#include "bench_esp32_flash.h"

uint32_t port_cycles(void) { return ESP.getCycleCount(); }
uint32_t port_cpu_hz(void) { return getCpuFrequencyMhz() * 1000000u; }
uint32_t port_core(void) { return (uint32_t)xPortGetCoreID(); }

int port_pin_mode(uint8_t pin, uint8_t mode) {
  static const uint8_t modes[4] = {INPUT, OUTPUT, INPUT_PULLUP, INPUT_PULLDOWN};
  if (mode > 3) return -1;
  pinMode(pin, modes[mode]);
  return 0;
}
void port_pin_write(uint8_t pin, uint8_t level) { digitalWrite(pin, level ? HIGH : LOW); }
int port_pin_read(uint8_t pin) { return digitalRead(pin) == HIGH; }

void port_delay_ms(uint16_t ms) { delay(ms); }
uint32_t port_millis(void) { return millis(); }

int port_serial_read(void) { return Serial.available() ? Serial.read() : -1; }
void port_serial_write(const uint8_t *bytes, size_t len) { Serial.write(bytes, len); }
void port_serial_flush(void) { Serial.flush(); }

void port_reset(void) { esp_restart(); }
/* abort() prints a backtrace on the console before the restart, which is
   how the boot-stack overflow was found. */
void port_panic(void) { abort(); }
/* The ESP32 enters its ROM bootloader through esptool's RTS/DTR sequence. */
void port_bootloader(void) {}

size_t port_info(char *buf, size_t cap) {
  uint8_t mac[6] = {0};
  esp_read_mac(mac, ESP_MAC_WIFI_STA);
  int n = snprintf(buf, cap,
                   " chip=%s chip_rev=%u free_heap=%lu idf=%s arduino_core=%d.%d.%d "
                   "mac=%02x%02x%02x%02x%02x%02x",
                   ESP.getChipModel(), (unsigned)ESP.getChipRevision(),
                   (unsigned long)ESP.getFreeHeap(), esp_get_idf_version(),
                   ESP_ARDUINO_VERSION_MAJOR, ESP_ARDUINO_VERSION_MINOR,
                   ESP_ARDUINO_VERSION_PATCH, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]);
  size_t len = n < 0 ? 0 : ((size_t)n < cap ? (size_t)n : cap - 1);
#ifdef BVM_BENCH_W0
  /* BVM27 W0: FreeRTOS paints a task's stack when it creates it and reports
     the bytes never used. This runs on the Arduino loop task, the one the VM
     runs on. */
  int more = snprintf(buf + len, cap - len, " loop_stack_bytes=%lu loop_stack_min_free=%lu",
                      (unsigned long)getArduinoLoopTaskStackSize(),
                      (unsigned long)uxTaskGetStackHighWaterMark(NULL));
  if (more > 0) len += (size_t)more < cap - len ? (size_t)more : cap - len - 1;
#endif
  return len;
}

}  // extern "C"

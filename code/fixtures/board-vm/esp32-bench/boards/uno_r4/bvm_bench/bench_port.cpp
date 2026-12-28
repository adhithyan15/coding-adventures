/*
 * Arduino Uno R4 WiFi port layer of the BVM20 bench (see core/bench_port.h).
 * Cycle counter: the Cortex-M4 DWT cycle counter (CYCCNT) at the 48 MHz CPU
 * clock. Pins, delay and clock: the Arduino Renesas core.
 *
 * On the R4 WiFi, Serial reaches the host through the board's ESP32-S3
 * USB bridge, so the host must open the port at BENCH_BAUD.
 */
#include <Arduino.h>
#include "bench_core.h"
#include "bench_port.h"
#include "bench_config.h"

extern "C" {

uint32_t port_cycles(void) { return DWT->CYCCNT; }
uint32_t port_cpu_hz(void) { return SystemCoreClock; }

void port_pin_mode(uint8_t pin, uint8_t mode) {
  static const PinMode modes[4] = {INPUT, OUTPUT, INPUT_PULLUP, INPUT};
  pinMode(pin, modes[mode & 3]); /* the RA4M1 has no pull-down */
}
void port_pin_write(uint8_t pin, uint8_t level) { digitalWrite(pin, level ? HIGH : LOW); }
int port_pin_read(uint8_t pin) { return digitalRead(pin) == HIGH; }

void port_delay_ms(uint16_t ms) { delay(ms); }
uint32_t port_millis(void) { return millis(); }

int port_serial_read(void) { return Serial.available() ? Serial.read() : -1; }
void port_serial_write(const uint8_t *bytes, size_t len) { Serial.write(bytes, len); }
void port_serial_flush(void) { Serial.flush(); }

void port_reset(void) { NVIC_SystemReset(); }
/* Reflashing goes through the bridge's own 1200-baud bootloader entry. */
void port_bootloader(void) {}

extern "C" char *sbrk(int incr);
size_t port_info(char *buf, size_t cap) {
  char stack_top;
  uint32_t free_ram = (uint32_t)(&stack_top - sbrk(0));
  const bsp_unique_id_t *id = R_BSP_UniqueIdGet();
  int n = snprintf(buf, cap, " chip=R7FA4M1AB free_ram=%lu uid=%08lx%08lx%08lx%08lx",
                   (unsigned long)free_ram, (unsigned long)id->unique_id_words[0],
                   (unsigned long)id->unique_id_words[1], (unsigned long)id->unique_id_words[2],
                   (unsigned long)id->unique_id_words[3]);
  return n < 0 ? 0 : ((size_t)n < cap ? (size_t)n : cap - 1);
}

}  // extern "C"

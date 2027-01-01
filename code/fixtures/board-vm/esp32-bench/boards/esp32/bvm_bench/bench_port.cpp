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
#ifdef BVM_BENCH_SENSOR
#include <Wire.h>
#endif
#ifdef BVM_BENCH_ESP32_OWNED_GPIO
#include <driver/gpio.h>
#include <esp32-hal-periman.h>
#include <hal/gpio_ll.h>
#endif

extern "C" {
/* Defines port_flash_hz and port_flash_mode from the SPI0 registers. */
#include "bench_esp32_flash.h"

uint32_t port_cycles(void) { return ESP.getCycleCount(); }
uint32_t port_cpu_hz(void) { return getCpuFrequencyMhz() * 1000000u; }
uint32_t port_core(void) { return (uint32_t)xPortGetCoreID(); }

#ifdef BVM_BENCH_ESP32_OWNED_GPIO
static bool fixture_gpio(uint8_t pin) { return pin == 2 || pin == 4; }

static bool owns_gpio(uint8_t pin) {
  return fixture_gpio(pin) && perimanGetPinBus(pin, ESP32_BUS_TYPE_GPIO) != nullptr;
}

/* Only the bench loop changes the two fixture pins after Arduino installs
 * their GPIO matrix routes and claims. Track pulls so a timed open/close
 * only calls the driver when they change. Direction always takes effect. */
static gpio_pull_mode_t current_pull[2] = {GPIO_FLOATING, GPIO_FLOATING};

void bench_claim_gpio(void) {
  for (uint8_t pin : {2, 4}) {
    pinMode(pin, INPUT);
    if (!owns_gpio(pin)) abort();
  }
}

int port_pin_mode(uint8_t pin, uint8_t mode) {
  if (!owns_gpio(pin) || mode > 3) return -1;
  static const gpio_pull_mode_t pulls[] = {
      GPIO_FLOATING, GPIO_FLOATING, GPIO_PULLUP_ONLY, GPIO_PULLDOWN_ONLY,
  };
  const unsigned slot = pin == 2 ? 0 : 1;
  gpio_dev_t *const hw = GPIO_LL_GET_HW(GPIO_PORT_0);
  if (mode != 1) gpio_ll_output_disable(hw, pin);
  gpio_ll_input_enable(hw, pin);
  if (current_pull[slot] != pulls[mode]) {
    if (gpio_set_pull_mode(static_cast<gpio_num_t>(pin), pulls[mode]) != ESP_OK) return -1;
    current_pull[slot] = pulls[mode];
  }
  if (mode == 1) {
    gpio_ll_od_disable(hw, pin);
    gpio_ll_output_enable(hw, pin);
  }
  return 0;
}

void port_pin_write(uint8_t pin, uint8_t level) {
  if (fixture_gpio(pin)) gpio_ll_set_level(GPIO_LL_GET_HW(GPIO_PORT_0), pin, level != 0);
}

int port_pin_read(uint8_t pin) {
  return fixture_gpio(pin) ? gpio_ll_get_level(GPIO_LL_GET_HW(GPIO_PORT_0), pin) : 0;
}
#else
int port_pin_mode(uint8_t pin, uint8_t mode) {
  static const uint8_t modes[4] = {INPUT, OUTPUT, INPUT_PULLUP, INPUT_PULLDOWN};
  if (mode > 3) return -1;
  pinMode(pin, modes[mode]);
  return 0;
}
void port_pin_write(uint8_t pin, uint8_t level) { digitalWrite(pin, level ? HIGH : LOW); }
int port_pin_read(uint8_t pin) { return digitalRead(pin) == HIGH; }
#endif

#ifdef BVM_BENCH_SENSOR
int32_t port_i2c_open(void) {
  if (!Wire.begin(21, 22, 100000)) return -1;
  Wire.setTimeOut(25);
  return 0;
}

int32_t port_i2c_write(uint8_t address, const uint8_t *bytes, uint8_t len) {
  Wire.beginTransmission(address);
  size_t buffered = Wire.write(bytes, len);
  uint8_t status = Wire.endTransmission(true);
  return buffered == len && status == 0 ? 0 : -1;
}

int32_t port_i2c_read_u8(uint8_t address) {
  return Wire.requestFrom(address, size_t{1}, true) == 1 ? Wire.read() : -1;
}

int32_t port_i2c_close(void) {
  bool ended = Wire.end();
  pinMode(21, INPUT);
  pinMode(22, INPUT);
  return ended ? 0 : -1;
}
#endif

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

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
 *   | Need          | Pico here                 | Pico in BVM20 (Rust, rp2040-hal)  |
 *   |---------------|---------------------------|-----------------------------------|
 *   | cycle counter | SysTick + wrap count      | SysTick + wrap count              |
 *   | pin write     | gpio_put (SIO register)   | SIO register                      |
 *   | pin read      | gpio_get (SIO register)   | SIO register                      |
 *   | delay         | mp_hal_delay_ms           | busy-wait on the timer            |
 *   | serial        | the REPL's USB CDC        | USB CDC                           |
 *
 *   | Need          | Uno R4 WiFi here          | Uno R4 in BVM20 (Arduino)         |
 *   |---------------|---------------------------|-----------------------------------|
 *   | cycle counter | DWT CYCCNT                | DWT CYCCNT                        |
 *   | pin write     | PCNTR3 (POSR/PORR)        | digitalWrite → R_IOPORT_PinWrite → PCNTR3 |
 *   | pin read      | PCNTR2 (PIDR)             | digitalRead → R_IOPORT_PinRead → PCNTR2   |
 *   | delay         | mp_hal_delay_ms           | delay                             |
 *   | serial        | the REPL on SCI9 (bridge) | Serial (SCI9, to the USB bridge)  |
 *
 * MicroPython's renesas-ra HAL writes pins through the PFS registers with a
 * write-protect unlock around each write, several times the cost of the
 * PCNTR3 store Arduino makes, so this port makes that store itself.
 *
 * MicroPython's ticks_cpu() on the RP2040 is the microsecond timer, 125
 * times coarser than BVM20's counter, so this port counts cycles itself.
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
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

extern int esp_clk_cpu_freq(void);

uint32_t port_cycles(void) { return (uint32_t)mp_hal_ticks_cpu(); }
uint32_t port_cpu_hz(void) { return (uint32_t)esp_clk_cpu_freq(); }
uint32_t port_core(void) { return (uint32_t)xPortGetCoreID(); }
/* The SSI registers are the Pico's; nothing to add here. */
static size_t port_registers(char *buf, size_t cap) {
  (void)buf, (void)cap;
  return 0;
}
/* Defines port_flash_hz and port_flash_mode from the SPI0 registers. */
#include "bench_esp32_flash.h"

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

#elif defined(BVM_BENCH_BOARD_PICO)
#include "hardware/clocks.h"
#include "hardware/structs/scb.h"
#include "hardware/structs/sio.h"
#include "hardware/structs/ssi.h"
#include "hardware/structs/xip_ctrl.h"
#include "bench_flash.h"
#include "hardware/gpio.h"
#include "hardware/structs/systick.h"
#include "hardware/watchdog.h"
#include "pico/version.h"

/* SysTick counts down from 0xFF_FFFF at the CPU clock, so it wraps every
   134 ms at 125 MHz; its interrupt counts the wraps for the upper 8 bits,
   as in the BVM20 Pico port. Nothing else in the rp2 port uses SysTick
   (machine.bitstream would, and the workloads do not call it). It starts
   on the first call, because the port has no init hook.

   The handler goes straight into the vector table, as the SDK's
   exception_set_exclusive_handler() does (that library's headers are not
   given to user C modules). The SDK copies the table to RAM at boot; if it
   is not there, a write would fault, so the bench stops instead of timing
   with a counter that cannot see its wraps. */
static volatile uint32_t systick_wraps;
static bool systick_started;

static void systick_wrapped(void) { systick_wraps++; }

#define SYSTICK_VECTOR 15

static void systick_start(void) {
  uintptr_t table = scb_hw->vtor;
  if (table < SRAM_BASE || table >= SRAM_END) port_panic();
  ((void (**)(void))table)[SYSTICK_VECTOR] = systick_wrapped;
  systick_hw->csr = 0;
  systick_hw->rvr = 0x00FFFFFF;
  systick_hw->cvr = 0;
  /* ENABLE | TICKINT | CLKSOURCE (the processor clock). */
  systick_hw->csr = 7;
  systick_started = true;
}

uint32_t port_cycles(void) {
  if (!systick_started) systick_start();
  for (;;) {
    uint32_t high = systick_wraps;
    uint32_t current = systick_hw->cvr;
    if (systick_wraps == high) return (high << 24) | (0x00FFFFFF - current);
  }
}
uint32_t port_cpu_hz(void) { return clock_get_hz(clk_sys); }
uint32_t port_core(void) { return sio_hw->cpuid; }
/* The SSI's three registers and the XIP cache's control, as the Board VM
   port reports them. */
static size_t port_registers(char *buf, size_t cap) {
  int n = snprintf(
      buf, cap, " ssi_baudr=%u ssi_ctrlr0=%u ssi_spi_ctrlr0=%u xip_ctrl=%u",
      (unsigned)ssi_hw->baudr, (unsigned)ssi_hw->ctrlr0,
      (unsigned)ssi_hw->spi_ctrlr0, (unsigned)xip_ctrl_hw->ctrl);
  if (n < 0) return 0;
  return (size_t)n < cap ? (size_t)n : cap - 1;
}
/* The SSI as it is now: MicroPython sets its divider again after it writes
   the flash. */
uint32_t port_flash_hz(void) {
  return bench_rp2040_flash_hz(ssi_hw->baudr, clock_get_hz(clk_sys));
}
const char *port_flash_mode(void) { return bench_rp2040_flash_mode(ssi_hw->ctrlr0); }

/* mode: 0 input, 1 output, 2 input with pull-up, 3 input with pull-down. */
int port_pin_mode(uint8_t pin, uint8_t mode) {
  if (mode > 3 || pin >= NUM_BANK0_GPIOS) return -1;
  gpio_init(pin);
  gpio_set_dir(pin, mode == 1);
  gpio_set_pulls(pin, mode == 2, mode == 3);
  return 0;
}
void port_pin_write(uint8_t pin, uint8_t level) { gpio_put(pin, level != 0); }
int port_pin_read(uint8_t pin) { return gpio_get(pin); }

/* USB CDC: give TinyUSB time to send what is queued. */
void port_serial_flush(void) { mp_hal_delay_ms(20); }
void port_reset(void) {
  watchdog_reboot(0, SRAM_END, 0);
  for (;;) {
  }
}

static const char *port_sdk_key(void) { return "pico_sdk"; }
static const char *port_sdk_version(void) { return PICO_SDK_VERSION_STRING; }

#elif defined(BVM_BENCH_BOARD_UNO_R4)
#include "bsp_api.h"
#include "fsp_version.h"
#include "ra/ra_gpio.h"

/* The bench's pins are Arduino pin numbers, as in BVM20; on the Uno R4
   WiFi, D2 is P104 and D4 is P106, both on port 1. Only the pins the
   workloads use are mapped: any other is refused. */
static int uno_port1_bit(uint8_t pin) {
  switch (pin) {
    case 2: return 4;
    case 4: return 6;
    default: return -1;
  }
}

static bool cyccnt_started;

uint32_t port_cycles(void) {
  if (!cyccnt_started) {
    CoreDebug->DEMCR |= CoreDebug_DEMCR_TRCENA_Msk;
    DWT->CYCCNT = 0;
    DWT->CTRL |= DWT_CTRL_CYCCNTENA_Msk;
    cyccnt_started = true;
  }
  return DWT->CYCCNT;
}
uint32_t port_cpu_hz(void) { return SystemCoreClock; }
uint32_t port_core(void) { return 0u; } /* one core */
static size_t port_registers(char *buf, size_t cap) {
  (void)buf, (void)cap;
  return 0;
}
/* The RA4M1 runs from internal flash: nothing to read. */
/* The RA4M1 runs from internal flash: no flash bus clock or read mode. */
uint32_t port_flash_hz(void) { return BENCH_FLASH_NOT_APPLICABLE; }
const char *port_flash_mode(void) { return "n/a"; }

/* Setup only, not timed: MicroPython's own pin configuration. */
int port_pin_mode(uint8_t pin, uint8_t mode) {
  int bit = uno_port1_bit(pin);
  /* The RA4M1 has pull-ups but no pull-downs: mode 3 is refused. */
  if (mode > 2 || bit < 0) return -1;
  uint32_t ra_pin = (1u << 4) | (uint32_t)bit;
  ra_gpio_config(ra_pin, mode == 1 ? GPIO_MODE_OUTPUT_PP : GPIO_MODE_INPUT,
                 mode == 2 ? GPIO_PULLUP : GPIO_NOPULL, GPIO_LOW_POWER, 0);
  return 0;
}
void port_pin_write(uint8_t pin, uint8_t level) {
  int bit = uno_port1_bit(pin);
  if (bit < 0) return;
  R_PORT1->PCNTR3 = level ? (1u << bit) : (1u << (bit + 16));
}
int port_pin_read(uint8_t pin) {
  int bit = uno_port1_bit(pin);
  if (bit < 0) return 0;
  return (R_PORT1->PCNTR2 >> bit) & 1u;
}

/* The REPL UART: wait out its buffer at 115,200 baud. */
void port_serial_flush(void) { mp_hal_delay_ms(20); }
void port_reset(void) { NVIC_SystemReset(); }

static const char *port_sdk_key(void) { return "fsp"; }
static const char *port_sdk_version(void) { return FSP_VERSION_STRING; }

#else
#error "bvmbench: this MicroPython port has no bench port yet"
#endif

/* ----- The same on every MicroPython port ---------------------------------- */

void port_delay_ms(uint16_t ms) { mp_hal_delay_ms(ms); }
uint32_t port_millis(void) { return (uint32_t)mp_hal_ticks_ms(); }

#if defined(BVM_BENCH_BOARD_UNO_R4)
/* renesas-ra's mp_hal_stdio_poll() does not report bytes waiting on the
   REPL UART: its receive interrupt puts them in stdin_ringbuf, which only
   mp_hal_stdin_rx_chr() reads, and that blocks. So take them from the
   ring buffer, as that function does, without waiting. */
int port_serial_read(void) { return ringbuf_get(&stdin_ringbuf); }
#else
int port_serial_read(void) {
  if ((mp_hal_stdio_poll(MP_STREAM_POLL_RD) & MP_STREAM_POLL_RD) == 0) return -1;
  return mp_hal_stdin_rx_chr();
}
#endif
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
  size_t used = port_registers(buf, cap);
  int n = snprintf(buf + used, cap - used, " impl=micropython mpy=%s %s=%s heap_free=%u",
                   MICROPY_VERSION_STRING, port_sdk_key(), port_sdk_version(),
                   (unsigned)heap.free);
  if (n < 0) return used;
  return used + ((size_t)n < cap - used ? (size_t)n : cap - used - 1);
}

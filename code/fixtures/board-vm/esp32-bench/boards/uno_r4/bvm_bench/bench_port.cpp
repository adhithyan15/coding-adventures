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
#ifdef BVM_BENCH_UNO_LIVE_GUARD
extern "C" {
#include "bench_uno_live_guard.h"
}
#endif
#ifdef BVM_BENCH_SENSOR
#include <Wire.h>
#endif

extern "C" {

uint32_t port_cycles(void) { return DWT->CYCCNT; }
uint32_t port_cpu_hz(void) { return SystemCoreClock; }
uint32_t port_core(void) { return 0u; } /* the RA4M1 has one core */
/* The RA4M1 runs from its own internal flash: there is no flash bus clock
 * or read mode to set. */
uint32_t port_flash_hz(void) { return BENCH_FLASH_NOT_APPLICABLE; }
const char *port_flash_mode(void) { return "n/a"; }

int port_pin_mode(uint8_t pin, uint8_t mode) {
  /* The RA4M1 has no internal pull-down, so mode 3 is refused rather than
   * quietly given as a floating input. */
  static const PinMode modes[3] = {INPUT, OUTPUT, INPUT_PULLUP};
  if (mode > 2) return -1;
  pinMode(pin, modes[mode]);
  return 0;
}
void port_pin_write(uint8_t pin, uint8_t level) { digitalWrite(pin, level ? HIGH : LOW); }
int port_pin_read(uint8_t pin) { return digitalRead(pin) == HIGH; }

#ifdef BVM_BENCH_SENSOR
int32_t port_i2c_open(void) {
  Wire1.begin(); /* Qwiic at 3.3 V, separate from Wire on A4/A5. */
  Wire1.setWireTimeout(25000);
  return 0;
}

int32_t port_i2c_write(uint8_t address, const uint8_t *bytes, uint8_t len) {
  Wire1.beginTransmission(address);
  size_t buffered = Wire1.write(bytes, len);
  uint8_t status = Wire1.endTransmission(true);
  return buffered == len && status == 0 ? 0 : -1;
}

int32_t port_i2c_read_u8(uint8_t address) {
  return Wire1.requestFrom(address, size_t{1}, true) == 1 ? Wire1.read() : -1;
}

int32_t port_i2c_close(void) {
  Wire1.end();
  pinMode(WIRE1_SDA_PIN, INPUT);
  pinMode(WIRE1_SCL_PIN, INPUT);
  return 0;
}
#endif

void port_delay_ms(uint16_t ms) { delay(ms); }
uint32_t port_millis(void) { return millis(); }

int port_serial_read(void) { return Serial.available() ? Serial.read() : -1; }
void port_serial_write(const uint8_t *bytes, size_t len) { Serial.write(bytes, len); }
void port_serial_flush(void) { Serial.flush(); }

void port_reset(void) { NVIC_SystemReset(); }
void port_panic(void) {
  NVIC_SystemReset();
  for (;;) {
  }
}
/* Reflashing does not come through here: flash.sh enters the bootloader over
 * SWD (the bridge's CMSIS-DAP), because on this board the bridge's
 * 1200-baud entry did not reset the RA4M1 (see flash.sh). */
void port_bootloader(void) {}

/* Stack high-water mark. The main stack is a fixed 1 KB region at the top of
 * RAM (BSP_CFG_STACK_MAIN_BYTES = 0x400), with the heap ending just below it,
 * so an overflow corrupts memory without any trap. At boot every word of the
 * stack below the current frame is filled with a pattern; the words still
 * holding it are stack that has never been used. port_info reports the
 * smallest headroom seen, so a run's evidence says how close it came. */
#ifndef BVM_BENCH_UNO_LIVE_GUARD
extern "C" uint32_t __StackLimit;
extern "C" uint32_t __StackTop;
#define STACK_PAINT_WORD 0xA5A5A5A5u
static const uint32_t STACK_PAINT = STACK_PAINT_WORD;

extern "C" char *sbrk(int incr);

/* The bench's own stack. The core main stack is 1 KB and about 600 bytes of
 * it are already in use (Arduino start-up, the USB interrupt, the C core)
 * before the VM runs, which leaves the live VM's protocol and interpreter
 * frames too little: measured, they reached 220 bytes below the stack. So
 * setup() and loop() run the bench on this 2 KB region instead, and it is
 * painted and measured the same way, so a run reports how much of it the
 * bench used. Interrupts taken while it is active use it too. */
#define BENCH_STACK_WORDS 512u
static uint32_t bench_stack[BENCH_STACK_WORDS] __attribute__((aligned(8)));

extern "C" void uno_run_on_bench_stack(void (*fn)(void)) {
  /* Switch MSP to the top of bench_stack, call fn, switch back. r4 is
   * callee-saved, so fn preserves the saved stack pointer in it. */
  __asm volatile("mov r4, sp\n"
                 "mov sp, %1\n"
                 "blx %0\n"
                 "mov sp, r4\n"
                 :
                 : "r"(fn), "r"(&bench_stack[BENCH_STACK_WORDS])
                 : "r0", "r1", "r2", "r3", "r4", "r12", "lr", "d0", "d1", "d2", "d3", "d4",
                   "d5", "d6", "d7", "memory", "cc");
}

static uint32_t bench_stack_used(void) {
  uint32_t i = 0;
  while (i < BENCH_STACK_WORDS && bench_stack[i] == STACK_PAINT_WORD) i++;
  return (BENCH_STACK_WORDS - i) * 4u;
}

/* The paint also covers the free gap below the stack (from the heap's end),
 * so an overflow shows as how far below __StackLimit the stack reached. */
static uint32_t *paint_floor;

extern "C" void uno_paint_stack(void) {
  paint_floor = (uint32_t *)(((uintptr_t)sbrk(0) + 3u) & ~(uintptr_t)3u);
  uint32_t *word = paint_floor;
  uint32_t *below_frame = (uint32_t *)(__get_MSP() - 64u);
  while (word < below_frame) *word++ = STACK_PAINT;
  for (uint32_t i = 0; i < BENCH_STACK_WORDS; i++) bench_stack[i] = STACK_PAINT;
}

/* Lowest word the stack has ever written. The scan starts at the heap's
 * end now, not at boot: the heap grows up into the painted gap (malloc
 * through sbrk), and what it writes there is not stack. Between the heap's
 * end and the stack's limit is memory nobody owns, so a word written there
 * can only be the stack overflowing. (Scanning from the boot-time floor
 * read a WebAssembly runtime's 4 KB of heap as a 16 KB stack overflow,
 * BVM21 run uno_r4-wasm3-a.) */
static const uint32_t *stack_lowest(void) {
  const uint32_t *heap_end = (const uint32_t *)(((uintptr_t)sbrk(0) + 3u) & ~(uintptr_t)3u);
  const uint32_t *word = heap_end > paint_floor ? heap_end : paint_floor;
  while (word < &__StackTop && *word == STACK_PAINT) word++;
  return word;
}

static uint32_t stack_min_free(void) {
  const uint32_t *low = stack_lowest();
  return low > &__StackLimit ? (uint32_t)((const char *)low - (const char *)&__StackLimit) : 0;
}

static uint32_t stack_overflow_bytes(void) {
  const uint32_t *low = stack_lowest();
  return low < &__StackLimit ? (uint32_t)((const char *)&__StackLimit - (const char *)low) : 0;
}

size_t port_info(char *buf, size_t cap) {
  /* Unused RAM between the heap's end and the main stack. (This used to be
   * measured from a local's address, which is wrong now that the bench runs
   * on bench_stack, below the heap.) */
  uint32_t free_ram = (uint32_t)((char *)&__StackLimit - sbrk(0));
  const bsp_unique_id_t *id = R_BSP_UniqueIdGet();
  uint32_t stack_bytes = (uint32_t)((char *)&__StackTop - (char *)&__StackLimit);
  int n = snprintf(buf, cap,
                   " chip=R7FA4M1AB free_ram=%lu stack_bytes=%lu stack_min_free=%lu"
                   " stack_overflow_bytes=%lu bench_stack_bytes=%lu bench_stack_used=%lu"
                   " uid=%08lx%08lx%08lx%08lx",
                   (unsigned long)free_ram, (unsigned long)stack_bytes,
                   (unsigned long)stack_min_free(), (unsigned long)stack_overflow_bytes(),
                   (unsigned long)(BENCH_STACK_WORDS * 4u), (unsigned long)bench_stack_used(),
                   (unsigned long)id->unique_id_words[0],
                   (unsigned long)id->unique_id_words[1], (unsigned long)id->unique_id_words[2],
                   (unsigned long)id->unique_id_words[3]);
  return n < 0 ? 0 : ((size_t)n < cap ? (size_t)n : cap - 1);
}
#endif

}  // extern "C"

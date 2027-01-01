/* BMP388 forced mode. Build the same 32-bit algorithm for C and wasm32.
 * Every read uses a pointer write and STOP followed by a one-byte read.
 * Separate statements preserve register order even on optimizing compilers. */
#include <stdint.h>
#ifdef __wasm__
#define IMPORT(name) __attribute__((import_module("bvm"), import_name(#name)))
IMPORT(sensor_open) int sensor_open(void);
IMPORT(sensor_write) int sensor_write(int addr, int len, int packed);
IMPORT(sensor_read_u8) int sensor_read_u8(int addr);
IMPORT(sensor_close) int sensor_close(void);
IMPORT(sleep_ms) void sleep_ms(int ms);
#else
#include "bench_port.h"
#include "bvm_native.h"
#define sensor_open bvm_sensor_open
#define sensor_read_u8 bvm_sensor_read_u8
#define sensor_close bvm_sensor_close
static int sensor_write(int addr, int len, int packed) {
  uint8_t bytes[2] = {(uint8_t)(len == 1 ? packed : packed >> 8), (uint8_t)packed};
  return bvm_sensor_write((uint8_t)addr, bytes, (uint8_t)len);
}
#endif
#define ADDR 0x76

/* Sticky per-invocation transport error. The harness is single-threaded. */
#ifdef __wasm__
/* The wasm3 adapter traps on failed transfers and releases the bus on trap.
 * No linear memory or mutable data is needed by the guest. */
#define FAILED 0
#define FAIL() __builtin_trap()
#else
static int failed;
#define FAILED failed
#define FAIL() (failed = 1)
#endif
static uint32_t rd(int reg) {
  if (FAILED || sensor_write(ADDR, 1, reg) < 0) {
    FAIL();
    return 0;
  }
  int result = sensor_read_u8(ADDR);
  if (result < 0 || result > 255) {
    FAIL();
    return 0;
  }
  return (uint32_t)result;
}
static uint32_t u16reg(int reg) {
  uint32_t lo = rd(reg);
  return lo | (rd(reg + 1) << 8);
}
static uint32_t u24reg(int reg) {
  uint32_t lo = u16reg(reg);
  return lo | (rd(reg + 2) << 16);
}
static uint32_t i8reg(int reg) { return (rd(reg) ^ 128u) - 128u; }
static uint32_t i16reg(int reg) { return (u16reg(reg) ^ 32768u) - 32768u; }
/* Arithmetic right shift without implementation-defined signed shifts. */
static uint32_t sar(uint32_t x, unsigned n) {
  uint32_t sign = 0x80000000u >> n;
  return ((x >> n) ^ sign) - sign;
}
static uint32_t measure(void) {
  if (rd(0) != 0x50) return 0;
  if (sensor_write(ADDR, 2, 0x1b00) < 0 || sensor_write(ADDR, 2, 0x1c00) < 0 ||
      sensor_write(ADDR, 2, 0x1b13) < 0) {
    FAIL();
    return 0;
  }
#ifdef __wasm__
  sleep_ms(10);
#else
  if (bvm_hook_sleep_ms(10) < 0) {
    FAIL();
    return 0;
  }
#endif
  if ((rd(3) & 0x60) != 0x60) return 0;
  uint32_t raw = u24reg(4);
  uint32_t dt = u24reg(7);
  dt -= u16reg(0x31) << 8;
  uint32_t slope = u16reg(0x33);
  if (!slope || slope == 65535) return 0;
  uint32_t t = sar(sar(dt, 12) * slope, 6) + (((dt & 4095) * slope) >> 18);
  t += sar(((sar(dt, 9) * sar(dt, 9)) >> 8) * i8reg(0x35), 10);
  t = sar(t + 8, 4);
  if (t + 10240u > 32000u) return 0;
  uint32_t square = (t * t) >> 12;
  uint32_t cube = sar((square >> 2) * t, 10);
  uint32_t sens = (i16reg(0x36) - 16384u) << 8;
  sens += sar((i16reg(0x38) - 16384u) * t, 9);
  sens += sar(i8reg(0x3a) * square, 8);
  sens += sar(i8reg(0x3b) * cube, 9);
  uint32_t p = u16reg(0x3c) << 7;
  p += sar(u16reg(0x3e) * t, 10);
  p += sar(i8reg(0x40) * square, 8);
  p += sar(i8reg(0x41) * cube, 11);
  p += sar(sens, 12) * (raw >> 12);
  p += sar(sar(sens, 12) * (raw & 4095) + (sens & 4095) * (raw >> 12), 12);
  uint32_t curve = i16reg(0x42);
  curve += sar(i8reg(0x44) * t, 8);
  curve += sar(i8reg(0x45) * raw, 17);
  p += sar((((raw >> 9) * (raw >> 9)) >> 15) * curve, 11);
  p = sar(p + 8, 4);
  if (p - 30000u > 95000u) return 0;
  return (p << 14) | (4000u + sar(t * 100 + 128, 8));
}

static uint32_t run_sensor(void) {
#ifndef __wasm__
  failed = 0;
#endif
  if (sensor_open() < 0) {
    FAIL();
    return 0;
  }
  uint32_t value = measure();
  if (sensor_close() < 0) FAIL();
  return value;
}
#ifdef __wasm__
__attribute__((export_name("workload"))) uint32_t run(void) {
  uint32_t value = run_sensor();
  return value;
}
#else
bvm_native_result_t bench_workload(void) {
  uint32_t value = run_sensor();
  bvm_native_result_t result = {BVM_NATIVE_HALTED, BVM_NATIVE_U32, value};
  if (failed) {
    result.status = BVM_NATIVE_FAULTED;
    result.kind = BVM_NATIVE_UNIT;
    result.value = 0;
  }
  return result;
}
#endif

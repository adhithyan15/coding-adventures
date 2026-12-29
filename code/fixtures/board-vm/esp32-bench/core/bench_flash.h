/*
 * How the ESP32 is reading its flash, decoded from the SPI0 registers.
 *
 * Code and constants run from flash through a cache that SPI0 fills, so the
 * clock and width of that bus change what every interpreter costs (BVM21
 * measured Espruino 1.7 times faster at 80 MHz than at 40 MHz). The image
 * header and the build's configuration only say what was asked for, and the
 * application sets the clock again after boot; these registers say what the
 * chip is doing, so every ESP32 build reports them on its boot line.
 *
 * Pure arithmetic on two register values, so it can be tested on the host
 * (test_bench_flash.c). bench_esp32_flash.h does the reading.
 *
 * SPI_CLOCK_REG(0):
 *
 *   bit 31        clk_equ_sysclk: the SPI clock is the APB clock itself
 *   bits 18..30   clkdiv_pre      \ otherwise the SPI clock is
 *   bits 12..17   clkcnt_n        / apb / ((pre + 1) * (n + 1))
 *
 *   0x80000000 -> 80,000,000 Hz        0x00001001 -> 40,000,000 Hz
 *
 * SPI_CTRL_REG(0), the read mode. The width bits act only with fastrd_mode
 * (bit 13) set, so without it the mode is "unknown"; with it, the widest bit:
 *
 *   bit 24 fread_qio   bit 23 fread_dio   bit 20 fread_quad
 *   bit 14 fread_dual  none of them: "fastrd"
 */
#ifndef BENCH_FLASH_H
#define BENCH_FLASH_H
#include <stdint.h>

static inline uint32_t bench_esp32_flash_hz(uint32_t clock_reg, uint32_t apb_hz) {
  if (clock_reg & 0x80000000u) return apb_hz;
  uint32_t pre = (clock_reg >> 18) & 0x1FFFu;
  uint32_t n = (clock_reg >> 12) & 0x3Fu;
  return apb_hz / ((pre + 1u) * (n + 1u));
}

static inline const char *bench_esp32_flash_mode(uint32_t ctrl_reg) {
  if (!(ctrl_reg & (1u << 13))) return "unknown";
  if (ctrl_reg & (1u << 24)) return "qio";
  if (ctrl_reg & (1u << 20)) return "qout";
  if (ctrl_reg & (1u << 23)) return "dio";
  if (ctrl_reg & (1u << 14)) return "dout";
  return "fastrd";
}

/*
 * The RP2040 fetches code through its SSI controller. The clock is clk_sys
 * divided by SSI BAUDR's SCKDV field (0 disables the clock), and CTRLR0's
 * SPI_FRF field (bits 21..22) is the width: 0 one data line, 1 two, 2 four.
 *
 *   BAUDR = 4 at 125 MHz -> 31,250,000 Hz
 */
static inline uint32_t bench_rp2040_flash_hz(uint32_t baudr, uint32_t sys_hz) {
  uint32_t sckdv = baudr & 0xFFFFu;
  return sckdv ? sys_hz / sckdv : 0u;
}

static inline const char *bench_rp2040_flash_mode(uint32_t ctrlr0) {
  switch ((ctrlr0 >> 21) & 3u) {
    case 0: return "spi";
    case 1: return "dual";
    case 2: return "quad";
    default: return "unknown";
  }
}

#endif

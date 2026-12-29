/* Host checks of core/bench_flash.h, run by check.sh. */
#include <stdio.h>
#include <string.h>

#include "core/bench_flash.h"

static int failures;

static void check(int ok, const char *what) {
  if (!ok) {
    printf("FAIL %s\n", what);
    failures++;
  }
}

int main(void) {
  const uint32_t apb = 80000000u;
  const uint32_t fast = 1u << 13;
  /* The two values read on the bench's ESP32. */
  check(bench_esp32_flash_hz(0x80000000u, apb) == 80000000u, "80 MHz");
  check(bench_esp32_flash_hz(0x00001001u, apb) == 40000000u, "40 MHz");
  /* n = 2, l = 2, h = 1: divide by three; pre = 1 halves it again. */
  check(bench_esp32_flash_hz(0x00002042u, apb) == 26666666u, "26 MHz");
  check(bench_esp32_flash_hz((1u << 18) | 0x00001001u, apb) == 20000000u, "20 MHz");
  check(strcmp(bench_esp32_flash_mode((1u << 24) | fast), "qio") == 0, "qio");
  check(strcmp(bench_esp32_flash_mode((1u << 23) | fast), "dio") == 0, "dio");
  check(strcmp(bench_esp32_flash_mode((1u << 20) | fast), "qout") == 0, "qout");
  check(strcmp(bench_esp32_flash_mode((1u << 14) | fast), "dout") == 0, "dout");
  check(strcmp(bench_esp32_flash_mode(fast), "fastrd") == 0, "fastrd");
  check(strcmp(bench_esp32_flash_mode(0), "unknown") == 0, "no fast read");
  check(strcmp(bench_esp32_flash_mode(1u << 24), "unknown") == 0,
        "a width bit without fast read");
  check(bench_rp2040_flash_hz(4, 125000000u) == 31250000u, "rp2040 /4");
  check(bench_rp2040_flash_hz(2, 125000000u) == 62500000u, "rp2040 /2");
  check(bench_rp2040_flash_hz(0, 125000000u) == 0u, "rp2040 off");
  check(strcmp(bench_rp2040_flash_mode(0), "spi") == 0, "rp2040 spi");
  check(strcmp(bench_rp2040_flash_mode(2u << 21), "quad") == 0, "rp2040 quad");
  if (failures) return 1;
  printf("bench_flash: ok\n");
  return 0;
}

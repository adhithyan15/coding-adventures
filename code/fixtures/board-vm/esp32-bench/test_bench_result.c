/* Host test of the range rule (core/bench_result.h).
 *
 * It must mean the same compiled with a port's flags, so no case is a decimal
 * literal: under -fsingle-precision-constant (MicroPython's renesas-ra port)
 * 4294967295.0 is the float 4294967296.0. Each double is built from
 * integers, and NAN and INFINITY, which are floats, are cast explicitly
 * (-Wdouble-promotion). */
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "core/bench_result.h"

#define UNTOUCHED 0x5A5A5A5Au

static void u32_i64(int64_t v, int ok, uint32_t want) {
  uint32_t out = UNTOUCHED;
  assert(bench_u32_from_i64(v, &out) == ok);
  assert(out == (ok ? want : UNTOUCHED));
}

static void u32_double(double v, int ok, uint32_t want) {
  uint32_t out = UNTOUCHED;
  assert(bench_u32_from_double(v, &out) == ok);
  assert(out == (ok ? want : UNTOUCHED));
}

static void i32_range(int64_t v, int ok, uint32_t want) {
  uint32_t out = UNTOUCHED;
  assert(bench_u32_from_i32_range(v, &out) == ok);
  assert(out == (ok ? want : UNTOUCHED));
}

int main(void) {
  u32_i64(0, 1, 0);
  u32_i64(0x3B14078C, 1, 0x3B14078Cu);
  u32_i64(0xFFFFFFFFll, 1, 0xFFFFFFFFu);
  u32_i64(0x100000000ll, 0, 0);
  u32_i64(0x3B14078Cll + 0x100000000ll, 0, 0);
  u32_i64(-1, 0, 0);
  u32_i64(INT64_MIN, 0, 0);
  u32_i64(INT64_MAX, 0, 0);

  const double one = (double)1, two = (double)2;
  const double max = (double)UINT32_MAX; /* exact in a double */
  u32_double((double)0, 1, 0);
  u32_double(-(double)0, 1, 0);
  u32_double((double)991168396, 1, 991168396u);
  u32_double(max, 1, 0xFFFFFFFFu);
  u32_double(max + one, 0, 0);
  u32_double(-one, 0, 0);
  u32_double((double)5 / two, 0, 0);       /* 2.5 */
  u32_double(max - one / two, 0, 0);       /* 4294967294.5 */
  u32_double((double)NAN, 0, 0);
  u32_double((double)INFINITY, 0, 0);
  u32_double(-(double)INFINITY, 0, 0);

  i32_range(-1, 1, 0xFFFFFFFFu);
  i32_range(INT32_MIN, 1, 0x80000000u);
  i32_range(INT32_MAX, 1, 0x7FFFFFFFu);
  i32_range((int64_t)INT32_MAX + 1, 0, 0);
  i32_range((int64_t)INT32_MIN - 1, 0, 0);

  char buf[32];
  size_t n = bench_load_fact(buf, sizeof buf, 1234u);
  assert(n == strlen(" load_cycles=1234") && !memcmp(buf, " load_cycles=1234", n));
  n = bench_load_fact(buf, sizeof buf, 4294967295u);
  assert(!memcmp(buf, " load_cycles=4294967295", n) && n == 23);
  assert(bench_load_fact(buf, 14, 1234u) == 0); /* would be cut: nothing */

  puts("test_bench_result: ok");
  return 0;
}

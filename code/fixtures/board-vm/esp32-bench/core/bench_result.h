/*
 * The binding's range rule (BVM21a, "The check that fails closed", rule 2).
 *
 * A workload's result is accepted only if it is an integer inside the range
 * its row declares. Anything else (too big, negative, a fraction, not a
 * number) faults the trial. A value is never cut to 32 bits to make it fit:
 *
 *   returned            the old cut gave       the rule
 *   0x3B14078C          0x3B14078C             halted, u32 0x3B14078C
 *   0x3B14078C + 2^32   0x3B14078C  (wrong!)   faulted, result refused
 *   -1                  0xFFFFFFFF             faulted, result refused
 *   2.5                 2                      faulted, result refused
 *
 * Two ranges, one for each kind of row:
 *   u32      0 .. 2^32 - 1        64-bit and JavaScript rows, MicroPython
 *   i32 bits -2^31 .. 2^31 - 1    a 32-bit build, read as two's complement
 *
 * A refused result is its own trial status, so that a control image can show
 * the refusal came from this rule and not from some other fault. It is not
 * halted, so the oracle never accepts it.
 *
 * Pure functions with no board in them: test_bench_result.c runs them on the
 * host, and every binding (and every hosted engine's glue) calls them.
 */
#ifndef BENCH_RESULT_H
#define BENCH_RESULT_H
#include <stddef.h>
#include <stdint.h>

/* The trial status of a result the binding refused. */
#define BENCH_STATUS_RESULT_REFUSED 100u

/* *out = v and 1 if v is in 0 .. 2^32 - 1, else 0 and *out untouched. */
static inline int bench_u32_from_i64(int64_t v, uint32_t *out) {
  if (v < 0 || v > (int64_t)0xFFFFFFFFu) return 0;
  *out = (uint32_t)v;
  return 1;
}

/* The same for a language whose numbers are doubles: also refused if v has a
   fraction, or is a NaN or an infinity (the first test is false for a NaN).

   The bounds are integers cast to double, never floating literals: some
   ports (MicroPython's renesas-ra) compile with -fsingle-precision-constant,
   which makes 4294967295.0 the float 4294967296.0, so "v <= 4294967295.0"
   would let 2^32 through and converting it is undefined. */
static inline int bench_u32_from_double(double v, uint32_t *out) {
  const double first_too_big = (double)(UINT64_C(1) << 32);
  if (!(v >= (double)0 && v < first_too_big)) return 0;
  uint32_t whole = (uint32_t)v;
  if ((double)whole != v) return 0;
  *out = whole;
  return 1;
}

/* A 32-bit build's result: any int32, as its two's-complement bits. */
static inline int bench_u32_from_i32_range(int64_t v, uint32_t *out) {
  if (v < INT32_MIN || v > INT32_MAX) return 0;
  *out = (uint32_t)(int32_t)v;
  return 1;
}

/* A hosted build's run fact " load_cycles=<n>" (bench_core.h), without a C
 * library. Returns the bytes written, or 0 if buf is too small for all of it:
 * a half-written number would read as a wrong one. */
static inline size_t bench_load_fact(char *buf, size_t cap, uint32_t cycles) {
  static const char key[] = " load_cycles=";
  char digits[10];
  size_t n = 0, out = 0;
  do {
    digits[n++] = (char)('0' + cycles % 10u);
    cycles /= 10u;
  } while (cycles);
  if (sizeof key - 1 + n > cap) return 0;
  while (key[out]) {
    buf[out] = key[out];
    out++;
  }
  while (n) buf[out++] = digits[--n];
  return out;
}

#endif

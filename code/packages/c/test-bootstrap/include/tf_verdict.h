/*
 * tf_verdict.h -- Pure verdict core & IEEE-754 float64 bit comparison (TF01 §3).
 */
#ifndef TF_VERDICT_H
#define TF_VERDICT_H

#include <stdbool.h>
#include <stdint.h>

#include "tf_types.h"

#define TF_CANONICAL_NAN_BITS UINT64_C(0x7ff8000000000000)

/* Extract raw 64-bit IEEE-754 bit pattern via memcpy (strict-aliasing safe). */
uint64_t tf_double_to_f64_bits(double value);

/* Reconstruct double from raw 64-bit IEEE-754 bit pattern via memcpy. */
double tf_f64_bits_to_double(uint64_t bits);

/*
 * Canonicalize NaN bit patterns to TF_CANONICAL_NAN_BITS while preserving
 * -0.0 (0x8000000000000000) distinct from +0.0 (0x0000000000000000).
 */
uint64_t tf_canonical_f64(uint64_t bits);

/* Structural bit-exact deep equality under TF01 §3.1. */
bool tf_values_equal(const tf_value_t *a, const tf_value_t *b);

/* Pure `deep_equal(actual, expected)` check returning Pass or Fail("not-deep-equal", ...). */
tf_verdict_t tf_deep_equal(const tf_value_t *actual, const tf_value_t *expected);

/* Pure `error_is(raised, expected_id)` check returning Pass, Fail("no-error", ...), or Fail("wrong-error", ...). */
tf_verdict_t tf_error_is(const char *raised, const char *expected_id);

#endif /* TF_VERDICT_H */

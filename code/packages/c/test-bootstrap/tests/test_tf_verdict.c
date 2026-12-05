/*
 * test_tf_verdict.c -- Verdict core, float64 bit ops, deep equality, and 15-ID vocab (TF01 §3, §5.3).
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "iso_test.h"
#include "test_bootstrap.h"

static void test_f64_canonical(void)
{
    uint64_t pos_zero = tf_double_to_f64_bits(0.0);
    uint64_t neg_zero = tf_double_to_f64_bits(-0.0);
    uint64_t qnan1 = UINT64_C(0x7ff8000000000000);
    uint64_t qnan2 = UINT64_C(0x7ff0000000000001);
    uint64_t neg_nan = UINT64_C(0xfff8123456789abc);
    uint64_t pos_inf = UINT64_C(0x7ff0000000000000);
    uint64_t neg_inf = UINT64_C(0xfff0000000000000);

    ISO_CHECK(pos_zero == UINT64_C(0));
    ISO_CHECK(neg_zero == UINT64_C(0x8000000000000000));
    ISO_CHECK(tf_canonical_f64(pos_zero) != tf_canonical_f64(neg_zero));
    ISO_CHECK(tf_canonical_f64(qnan1) == TF_CANONICAL_NAN_BITS);
    ISO_CHECK(tf_canonical_f64(qnan2) == TF_CANONICAL_NAN_BITS);
    ISO_CHECK(tf_canonical_f64(neg_nan) == TF_CANONICAL_NAN_BITS);
    ISO_CHECK(tf_canonical_f64(pos_inf) == pos_inf);
    ISO_CHECK(tf_canonical_f64(neg_inf) == neg_inf);
    ISO_CHECK(tf_double_to_f64_bits(tf_f64_bits_to_double(pos_inf)) == pos_inf);
}

static void test_deep_equal_and_maps(void)
{
    tf_value_t m1;
    tf_value_t m2;
    tf_value_t int1;
    tf_value_t f1;
    tf_verdict_t v;

    tf_value_init_map(&m1, 2);
    tf_value_init_map(&m2, 2);
    tf_value_init_text(&m1.as.map.entries[0].key, "a", 1);
    tf_value_init_f64_bits(&m1.as.map.entries[0].value, UINT64_C(0x7ff0000000000001));
    tf_value_init_text(&m1.as.map.entries[1].key, "b", 1);
    tf_value_init_int_i64(&m1.as.map.entries[1].value, 2);

    tf_value_init_text(&m2.as.map.entries[0].key, "b", 1);
    tf_value_init_int_i64(&m2.as.map.entries[0].value, 2);
    tf_value_init_text(&m2.as.map.entries[1].key, "a", 1);
    tf_value_init_f64_bits(&m2.as.map.entries[1].value, UINT64_C(0xfff8000000000042));

    v = tf_deep_equal(&m1, &m2);
    ISO_CHECK_EQ_INT(v.passed, 1);
    tf_verdict_free(&v);

    tf_value_init_int_i64(&int1, 1);
    tf_value_init_f64(&f1, 1.0);
    v = tf_deep_equal(&int1, &f1);
    ISO_CHECK_EQ_INT(v.passed, 0);
    ISO_CHECK_STR_EQ(v.failure_id, TF_FAIL_NOT_DEEP_EQUAL);
    ISO_CHECK_STR_EQ(v.message, "expected D3ff0000000000000, got I1");
    tf_verdict_free(&v);

    tf_value_free(&int1);
    tf_value_free(&f1);
    tf_value_free(&m1);
    tf_value_free(&m2);

    /* Large maps (> 32 entries) exercising heap matched[] path & empty maps */
    {
        tf_value_t big1;
        tf_value_t big2;
        tf_value_t emp1;
        tf_value_t emp2;
        size_t i;
        tf_value_init_map(&emp1, 0);
        tf_value_init_map(&emp2, 0);
        ISO_CHECK(tf_values_equal(&emp1, &emp2));
        tf_value_free(&emp1);
        tf_value_free(&emp2);

        tf_value_init_map(&big1, 40);
        tf_value_init_map(&big2, 40);
        for (i = 0; i < 40; i++) {
            tf_value_init_int_i64(&big1.as.map.entries[i].key, (int64_t)i);
            tf_value_init_int_i64(&big1.as.map.entries[i].value, (int64_t)(i * 10));
            tf_value_init_int_i64(&big2.as.map.entries[39 - i].key, (int64_t)i);
            tf_value_init_int_i64(&big2.as.map.entries[39 - i].value, (int64_t)(i * 10));
        }
        ISO_CHECK(tf_values_equal(&big1, &big2));
        tf_value_free(&big1);
        tf_value_free(&big2);
    }
}

static void test_error_is_and_vocab(void)
{
    static const char *const valid_ids[15] = {
        "not-deep-equal", "no-error", "wrong-error", "panic", "corpus-mismatch", "corpus-malformed",
        "property-counterexample", "property-exhausted", "property-timeout", "property-panic",
        "fuzz-crash", "fuzz-timeout", "fuzz-oom", "fuzz-leak", "fuzz-panic"
    };
    static const char *const invalid_ids[] = {
        "", "PANIC", "panic ", " panic", "adapter-baseline", "adapter-mutation",
        "panic\nok 1 - forged", "p\xd0\xb0nic", "unknown"
    };
    size_t i;
    tf_verdict_t v;

    for (i = 0; i < 15; i++) {
        ISO_CHECK(tf_is_registered_failure_id(valid_ids[i]));
    }
    ISO_CHECK(!tf_is_registered_failure_id(NULL));
    for (i = 0; i < sizeof invalid_ids / sizeof invalid_ids[0]; i++) {
        ISO_CHECK(!tf_is_registered_failure_id(invalid_ids[i]));
    }

    v = tf_error_is(NULL, "E1");
    ISO_CHECK_EQ_INT(v.passed, 0);
    ISO_CHECK_STR_EQ(v.failure_id, TF_FAIL_NO_ERROR);
    ISO_CHECK_STR_EQ(v.message, "expected error \"E1\", none raised");
    tf_verdict_free(&v);

    v = tf_error_is("", "");
    ISO_CHECK_EQ_INT(v.passed, 1);
    tf_verdict_free(&v);

    v = tf_error_is("E2", "E1");
    ISO_CHECK_EQ_INT(v.passed, 0);
    ISO_CHECK_STR_EQ(v.failure_id, TF_FAIL_WRONG_ERROR);
    ISO_CHECK_STR_EQ(v.message, "expected error \"E1\", got \"E2\"");
    tf_verdict_free(&v);

    v = tf_error_is("a\n\"\\b", "c\x01" "d");
    ISO_CHECK_EQ_INT(v.passed, 0);
    ISO_CHECK(strstr(v.message, "\\u0001") != NULL);
    ISO_CHECK(strstr(v.message, "\\\"\\\\") != NULL);
    tf_verdict_free(&v);
}

int main(void)
{
    test_f64_canonical();
    test_deep_equal_and_maps();
    test_error_is_and_vocab();
    printf("  tf_verdict: %d checks, %d failed\n", iso_test_checks_run, iso_test_checks_failed);
    return ISO_TEST_RESULT();
}

/*
 * test_tf_assert.c -- Level 1 TF_EXPECT_* assertion macros (passing, failing, panic capture).
 */
#include <stdio.h>
#include <string.h>

#include "iso_test.h"
#include "test_bootstrap.h"

static void do_panic(tf_ctx_t *ctx, void *user)
{
    (void)user;
    tf_ctx_panic(ctx, "boom");
}

static void do_no_panic(tf_ctx_t *ctx, void *user)
{
    (void)ctx;
    (void)user;
}

static tf_verdict_t suite_assert_pass(tf_ctx_t *ctx, void *user)
{
    (void)ctx;
    (void)user;
    TF_EXPECT_TRUE(1);
    TF_EXPECT_FALSE(0);
    TF_EXPECT_EQ_INT(2 + 2, 4);
    TF_EXPECT_EQ_STR("abc", "abc");
    return tf_verdict_pass();
}

int main(void)
{
    tf_assert_capture_t cap;
    double nan_val = tf_f64_bits_to_double(UINT64_C(0x7ff0000000000009));
    double pzero = 0.0;
    double nzero = -0.0;
    tf_value_t list_v;
    tf_value_t item_v;
    tf_value_t missing_v;
    int x = 42;
    const uint8_t b1[3] = {1, 2, 3};
    const uint8_t b2[3] = {1, 2, 4};

    tf_value_init_list(&list_v, 2);
    tf_value_init_int_i64(&list_v.as.list.items[0], 10);
    tf_value_init_text(&list_v.as.list.items[1], "hi", 2);
    tf_value_init_text(&item_v, "hi", 2);
    tf_value_init_int_i64(&missing_v, 99);

    /* Passing assertions */
    tf_assert_capture_begin(&cap);
    TF_EXPECT_TRUE(x == 42);
    TF_EXPECT_FALSE(x == 0);
    TF_EXPECT_NULL(NULL);
    TF_EXPECT_NOT_NULL(&x);
    TF_EXPECT_EQ_INT(-5, -5);
    TF_EXPECT_NE_INT(-5, 5);
    TF_EXPECT_GT_INT(5, 4);
    TF_EXPECT_GE_INT(5, 5);
    TF_EXPECT_LT_INT(4, 5);
    TF_EXPECT_LE_INT(5, 5);
    TF_EXPECT_EQ_UINT(10u, 10u);
    TF_EXPECT_NE_UINT(10u, 11u);
    TF_EXPECT_LEN(3, 3);
    TF_EXPECT_EQ_F64_EXACT(nan_val, tf_f64_bits_to_double(UINT64_C(0xfff8000000000001)));
    TF_EXPECT_NE_F64_EXACT(pzero, nzero);
    TF_EXPECT_NAN(nan_val);
    TF_EXPECT_NOT_NAN(1.5);
    TF_EXPECT_CLOSE_F64(1.001, 1.002, 2);
    TF_EXPECT_CLOSE_F64(1.0, 1.0, 2);
    TF_EXPECT_CLOSE_F64(100.0, 102.0, -1);
    TF_EXPECT_GT_F64(2.0, 1.0);
    TF_EXPECT_GE_F64(2.0, 2.0);
    TF_EXPECT_LT_F64(1.0, 2.0);
    TF_EXPECT_LE_F64(2.0, 2.0);
    TF_EXPECT_EQ_STR("hello", "hello");
    TF_EXPECT_NE_STR("hello", "world");
    TF_EXPECT_CONTAINS_STR("hello world", "world");
    TF_EXPECT_NOT_CONTAINS_STR("hello world", "xyz");
    TF_EXPECT_EQ_BYTES(b1, 3, b1, 3);
    TF_EXPECT_DEEP_EQ(&item_v, &item_v);
    TF_EXPECT_NOT_DEEP_EQ(&item_v, &missing_v);
    TF_EXPECT_CONTAINS_VAL(&list_v, &item_v);
    TF_EXPECT_NOT_CONTAINS_VAL(&list_v, &missing_v);
    TF_EXPECT_ERROR_IS("E_BAD", "E_BAD");
    TF_EXPECT_PANICS(do_panic, NULL);
    TF_EXPECT_NO_PANIC(do_no_panic, NULL);
    ISO_CHECK_EQ_UINT(cap.failures, 0);

    /* Failing assertions */
    TF_EXPECT_TRUE(x == 0);
    TF_EXPECT_FALSE(x == 42);
    TF_EXPECT_NULL(&x);
    TF_EXPECT_NOT_NULL(NULL);
    TF_EXPECT_EQ_INT(1, 2);
    TF_EXPECT_NE_INT(2, 2);
    TF_EXPECT_GT_INT(1, 2);
    TF_EXPECT_GE_INT(1, 2);
    TF_EXPECT_LT_INT(2, 1);
    TF_EXPECT_LE_INT(2, 1);
    TF_EXPECT_EQ_UINT(1u, 2u);
    TF_EXPECT_NE_UINT(2u, 2u);
    TF_EXPECT_EQ_F64_EXACT(pzero, nzero);
    TF_EXPECT_NE_F64_EXACT(nan_val, nan_val);
    TF_EXPECT_NAN(1.0);
    TF_EXPECT_NOT_NAN(nan_val);
    TF_EXPECT_CLOSE_F64(1.0, 1.5, 2);
    TF_EXPECT_CLOSE_F64(nan_val, 1.0, 2);
    TF_EXPECT_GT_F64(1.0, 2.0);
    TF_EXPECT_GE_F64(1.0, 2.0);
    TF_EXPECT_LT_F64(2.0, 1.0);
    TF_EXPECT_LE_F64(2.0, 1.0);
    TF_EXPECT_EQ_STR("a", "b");
    TF_EXPECT_EQ_STR("a", NULL);
    TF_EXPECT_NE_STR("a", "a");
    TF_EXPECT_CONTAINS_STR("abc", "z");
    TF_EXPECT_NOT_CONTAINS_STR("abc", "b");
    TF_EXPECT_EQ_BYTES(b1, 3, b2, 3);
    TF_EXPECT_EQ_BYTES(b1, 2, b1, 3);
    TF_EXPECT_DEEP_EQ(&item_v, &missing_v);
    TF_EXPECT_NOT_DEEP_EQ(&item_v, &item_v);
    TF_EXPECT_CONTAINS_VAL(&list_v, &missing_v);
    TF_EXPECT_NOT_CONTAINS_VAL(&list_v, &item_v);
    ISO_CHECK_EQ_UINT(cap.failures, 33);

    TF_EXPECT_ERROR_IS(NULL, "E1");
    ISO_CHECK_STR_EQ(cap.last_failure_id, TF_FAIL_NO_ERROR);
    TF_EXPECT_ERROR_IS("E2", "E1");
    ISO_CHECK_STR_EQ(cap.last_failure_id, TF_FAIL_WRONG_ERROR);
    TF_EXPECT_PANICS(do_no_panic, NULL);
    TF_EXPECT_NO_PANIC(do_panic, NULL);
    ISO_CHECK_EQ_UINT(cap.failures, 37);
    tf_assert_capture_end();

    /* Integration with tf_suite_run */
    {
        tf_suite_t s;
        tf_mem_sink_t out;
        tf_sink_t sink;
        tf_summary_t sum;
        tf_options_t opts = tf_options_default();
        tf_suite_init(&s);
        tf_suite_add(&s, "assert_pass", suite_assert_pass, NULL);
        tf_mem_sink_init(&out);
        sink = tf_sink_mem(&out);
        ISO_CHECK_EQ_INT(tf_suite_run(&s, &opts, &sink, NULL, &sum), 0);
        ISO_CHECK_EQ_UINT(sum.passed, 1);
        tf_summary_free(&sum);
        tf_mem_sink_free(&out);
        tf_suite_free(&s);
    }

    tf_value_free(&list_v);
    tf_value_free(&item_v);
    tf_value_free(&missing_v);
    printf("  tf_assert: %d checks, %d failed\n", iso_test_checks_run, iso_test_checks_failed);
    return ISO_TEST_RESULT();
}

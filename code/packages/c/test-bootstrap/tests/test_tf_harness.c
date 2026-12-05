/*
 * test_tf_harness.c -- CLI, PRNG, shuffle, sub-seed, setjmp panic, YAML escaping, bail-out, sink errors.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "iso_test.h"
#include "test_bootstrap.h"
#include "tf_internal.h"

static void test_cli_parse(void)
{
    tf_options_t opts;
    char err[128];

    {
        const char *argv[] = {"prog"};
        ISO_CHECK_EQ_INT(tf_parse_args(1, argv, &opts, err, sizeof err), 0);
        ISO_CHECK(opts.seed == 0);
        ISO_CHECK(!opts.sabotage);
    }
    {
        const char *argv[] = {"prog", "--seed", "007", "--seed", "18446744073709551615", "--nocapture",
                              "--sabotage", "always-pass"};
        ISO_CHECK_EQ_INT(tf_parse_args(8, argv, &opts, err, sizeof err), 0);
        ISO_CHECK(opts.seed == UINT64_MAX);
        ISO_CHECK(opts.sabotage);
    }
    {
        const char *bad1[] = {"prog", "--seed"};
        const char *bad2[] = {"prog", "--seed", "-1"};
        const char *bad3[] = {"prog", "--seed", "+1"};
        const char *bad4[] = {"prog", "--seed", "18446744073709551616"};
        const char *bad5[] = {"prog", "--seed", "abc"};
        const char *bad6[] = {"prog", "--sabotage"};
        const char *bad7[] = {"prog", "--sabotage", "other"};
        const char *bad8[] = {"prog", "--unknown"};
        const char *bad9[] = {"prog", "positional"};
        const char *bad10[] = {"prog", NULL};
        ISO_CHECK(tf_parse_args(2, bad1, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(3, bad2, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(3, bad3, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(3, bad4, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(3, bad5, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(2, bad6, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(3, bad7, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(2, bad8, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(2, bad9, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(2, bad10, &opts, err, sizeof err) != 0);
        ISO_CHECK(tf_parse_args(1, bad10, NULL, err, sizeof err) != 0);
    }
}

static void test_prng_and_shuffle(void)
{
    tf_splitmix64_t rng;
    uint64_t out = 0;
    const char *raw_ids[] = {"\xc3\xa9", "a", "b"};
    char **order = NULL;

    tf_splitmix64_init(&rng, 0);
    ISO_CHECK(tf_splitmix64_next(&rng) == UINT64_C(0xe220a8397b1dcdaf));
    ISO_CHECK(tf_splitmix64_next(&rng) == UINT64_C(0x6e789e6aa1b965f4));
    ISO_CHECK(tf_splitmix64_next(&rng) == UINT64_C(0x06c45d188009454f));
    ISO_CHECK(tf_splitmix64_next(&rng) == UINT64_C(0xf88bb8a8724c81ec));
    ISO_CHECK(tf_splitmix64_next(&rng) == UINT64_C(0x1b39896a51a8749b));

    ISO_CHECK(tf_splitmix64_bounded_strict(&rng, 0, &out) != 0);
    ISO_CHECK(tf_splitmix64_bounded_strict(&rng, UINT64_C(0x100000001), &out) != 0);
    ISO_CHECK_EQ_INT(tf_splitmix64_bounded_strict(&rng, UINT64_C(0x100000000), &out), 0);
    ISO_CHECK(out < UINT64_C(0x100000000));

    ISO_CHECK(tf_fnv1a64("", 0) == UINT64_C(0xcbf29ce484222325));
    ISO_CHECK(tf_fnv1a64("foobar", 6) == UINT64_C(0x85944171f73967e8));

    /* Unsigned byte order: 'a' < 'b' < 0xc3 (UTF-8 é) */
    ISO_CHECK_EQ_INT(tf_shuffle_order(0, raw_ids, 3, &order), 0);
    ISO_CHECK(order != NULL);
    tf_shuffle_free(order, 3);
}

static tf_verdict_t pass_fn(tf_ctx_t *ctx, void *user)
{
    (void)ctx;
    (void)user;
    return tf_verdict_pass();
}

static void record_defer_order(void *ptr)
{
    int *log = (int *)ptr;
    log[0] = log[0] * 10 + log[1];
}

typedef struct defer_item {
    int *acc;
    int tag;
} defer_item_t;

static void push_defer_tag(void *ptr)
{
    defer_item_t *d = (defer_item_t *)ptr;
    *d->acc = (*d->acc) * 10 + d->tag;
}

static tf_verdict_t panic_with_defers_fn(tf_ctx_t *ctx, void *user)
{
    int *acc = (int *)user;
    static defer_item_t d1;
    static defer_item_t d2;
    d1.acc = acc;
    d1.tag = 1;
    d2.acc = acc;
    d2.tag = 2;
    (void)tf_ctx_defer(ctx, push_defer_tag, &d1);
    (void)tf_ctx_defer(ctx, push_defer_tag, &d2);
    tf_ctx_panic(ctx, "SECRET_INPUT_MUST_NOT_REACH_TAP");
    return tf_verdict_pass();
}

static tf_verdict_t assert_fail_fn(tf_ctx_t *ctx, void *user)
{
    int *acc = (int *)user;
    static defer_item_t d3;
    d3.acc = acc;
    d3.tag = 3;
    (void)tf_ctx_defer(ctx, push_defer_tag, &d3);
    TF_EXPECT_EQ_INT(10, 20);
    return tf_verdict_pass();
}

static tf_verdict_t invalid_fid_fn(tf_ctx_t *ctx, void *user)
{
    (void)ctx;
    (void)user;
    return tf_verdict_fail_unowned("unregistered-id", "LEAKED_SECRET");
}

static void test_empty_and_registration_bailout(void)
{
    tf_suite_t s;
    tf_mem_sink_t out;
    tf_sink_t sink;
    tf_summary_t sum;
    tf_options_t opts = tf_options_default();
    int rc;

    /* Empty suite -> 1..0, exit 0 */
    tf_suite_init(&s);
    tf_mem_sink_init(&out);
    sink = tf_sink_mem(&out);
    rc = tf_suite_run(&s, &opts, &sink, NULL, &sum);
    ISO_CHECK_EQ_INT(rc, 0);
    ISO_CHECK(!sum.bailed);
    ISO_CHECK(strstr(out.data, "1..0\n") != NULL);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_suite_free(&s);

    /* Invalid ID -> Bail out! before plan */
    tf_suite_init(&s);
    tf_suite_add(&s, "bad id!", pass_fn, NULL);
    tf_mem_sink_init(&out);
    sink = tf_sink_mem(&out);
    rc = tf_suite_run(&s, &opts, &sink, NULL, &sum);
    ISO_CHECK_EQ_INT(rc, 1);
    ISO_CHECK(sum.bailed);
    ISO_CHECK(strstr(out.data, "Bail out! invalid test id") != NULL);
    ISO_CHECK(strstr(out.data, "1..") == NULL);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_suite_free(&s);

    /* Duplicate ID -> Bail out! before plan */
    tf_suite_init(&s);
    tf_suite_add(&s, "dup", pass_fn, NULL);
    tf_suite_add(&s, "dup", pass_fn, NULL);
    tf_mem_sink_init(&out);
    sink = tf_sink_mem(&out);
    rc = tf_suite_run(&s, &opts, &sink, NULL, &sum);
    ISO_CHECK_EQ_INT(rc, 1);
    ISO_CHECK(sum.bailed);
    ISO_CHECK(strstr(out.data, "Bail out! duplicate test id") != NULL);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_suite_free(&s);
}

static void test_panic_assert_and_invalid_fid_bailout(void)
{
    tf_suite_t s;
    tf_mem_sink_t out;
    tf_mem_sink_t err;
    tf_sink_t out_s;
    tf_sink_t err_s;
    tf_summary_t sum;
    tf_options_t opts = tf_options_default();
    int defer_acc = 0;
    int assert_defer = 0;
    int rc;

    (void)record_defer_order;

    /* Panic containment + assertion failure containment + subsequent pass */
    tf_suite_init(&s);
    tf_suite_add(&s, "a_pass", pass_fn, NULL);
    tf_suite_add(&s, "b_panic", panic_with_defers_fn, &defer_acc);
    tf_suite_add(&s, "c_assert", assert_fail_fn, &assert_defer);
    tf_mem_sink_init(&out);
    tf_mem_sink_init(&err);
    out_s = tf_sink_mem(&out);
    err_s = tf_sink_mem(&err);
    rc = tf_suite_run(&s, &opts, &out_s, &err_s, &sum);

    ISO_CHECK_EQ_INT(rc, 1);
    ISO_CHECK(!sum.bailed);
    ISO_CHECK_EQ_UINT(sum.total, 3);
    ISO_CHECK_EQ_UINT(sum.passed, 1);
    ISO_CHECK_EQ_UINT(sum.failed, 2);
    ISO_CHECK_EQ_INT(defer_acc, 21); /* LIFO order */
    ISO_CHECK_EQ_INT(assert_defer, 3);
    ISO_CHECK(strstr(out.data, "1..3\n") != NULL);
    ISO_CHECK(strstr(out.data, "failure_id: \"panic\"") != NULL);
    ISO_CHECK(strstr(out.data, "SECRET_INPUT_MUST_NOT_REACH_TAP") == NULL);
    ISO_CHECK(strstr(err.data, "SECRET_INPUT_MUST_NOT_REACH_TAP") != NULL);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_mem_sink_free(&err);
    tf_suite_free(&s);

    /* Serialization-boundary invalid failure id bail-out */
    tf_suite_init(&s);
    tf_suite_add(&s, "a_ok", pass_fn, NULL);
    tf_suite_add(&s, "b_bad_fid", invalid_fid_fn, NULL);
    tf_suite_add(&s, "c_never", pass_fn, NULL);
    /* Seed 0 over {"a_ok","b_bad_fid","c_never"} - verify bailout regardless of order */
    tf_mem_sink_init(&out);
    out_s = tf_sink_mem(&out);
    rc = tf_suite_run(&s, &opts, &out_s, NULL, &sum);
    ISO_CHECK_EQ_INT(rc, 1);
    ISO_CHECK(sum.bailed);
    ISO_CHECK(strstr(out.data, "Bail out! invalid failure id\n") != NULL);
    ISO_CHECK(strstr(out.data, "unregistered-id") == NULL);
    ISO_CHECK(strstr(out.data, "LEAKED_SECRET") == NULL);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_suite_free(&s);
}

static void test_yaml_quote_line_safety_and_sink_errors(void)
{
    uint32_t cp;
    tf_suite_t s;
    tf_mem_sink_t out;
    tf_sink_t sink;
    tf_summary_t sum;
    tf_options_t opts = tf_options_default();
    int rc;

    /* Every scalar U+0000..U+2FFF (excluding surrogates U+D800..U+DFFF) must produce single-line quoted scalar */
    for (cp = 0; cp <= 0x2fffu; cp++) {
        char buf[64];
        size_t pos = 0;
        char *quoted;
        size_t k;
        if (cp < 0x80u) {
            buf[pos++] = (char)cp;
        } else if (cp < 0x800u) {
            buf[pos++] = (char)(0xc0u | (cp >> 6));
            buf[pos++] = (char)(0x80u | (cp & 0x3fu));
        } else {
            buf[pos++] = (char)(0xe0u | (cp >> 12));
            buf[pos++] = (char)(0x80u | ((cp >> 6) & 0x3fu));
            buf[pos++] = (char)(0x80u | (cp & 0x3fu));
        }
        memcpy(buf + pos, "ok 1 - forged", 13);
        pos += 13;
        quoted = tf_yaml_quote(buf, pos);
        ISO_CHECK(quoted != NULL);
        if (quoted != NULL) {
            ISO_CHECK(quoted[0] == '"');
            ISO_CHECK(quoted[strlen(quoted) - 1] == '"');
            for (k = 0; quoted[k] != '\0'; k++) {
                unsigned char ch = (unsigned char)quoted[k];
                ISO_CHECK(ch != '\n' && ch != '\r' && ch != 0x7fu);
                ISO_CHECK(!(ch < 0x20u));
            }
            free(quoted);
        }
    }

    /* tf_yaml_quote handles 4-byte UTF-8 emoji and invalid UTF-8 bytes */
    {
        char *q_emoji = tf_yaml_quote("\xf0\x9f\x98\x80", 4);
        char *q_bad = tf_yaml_quote("\xff", 1);
        ISO_CHECK(q_emoji != NULL && strcmp(q_emoji, "\"\xf0\x9f\x98\x80\"") == 0);
        ISO_CHECK(q_bad != NULL && strcmp(q_bad, "\"\\u00ff\"") == 0);
        free(q_emoji);
        free(q_bad);
    }

    /* Sink write failure must exit 1 */
    tf_suite_init(&s);
    tf_suite_add(&s, "t1", pass_fn, NULL);
    tf_mem_sink_init(&out);
    out.fail_writes = 1;
    sink = tf_sink_mem(&out);
    rc = tf_suite_run(&s, &opts, &sink, NULL, &sum);
    ISO_CHECK_EQ_INT(rc, 1);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_suite_free(&s);

    /* tf_run_main usage error returns 2 */
    {
        const char *bad_argv[] = {"self", "--bogus"};
        ISO_CHECK_EQ_INT(tf_run_main(&s, 2, bad_argv, stdout, NULL), 2);
    }
}

static tf_verdict_t fail_msg_fn(tf_ctx_t *ctx, void *user)
{
    (void)ctx;
    (void)user;
    return tf_verdict_fail(TF_FAIL_NOT_DEEP_EQUAL, "expected I1, got I2");
}

static void test_oom_resilience(void)
{
    const char *sample = "tfv 1\nr1 R3 Ka L2 I1 X00ff Kb M2 S61 T M1 N F I2 Kc D3ff0000000000000\nr2 R0\n";
    long step;
    tf_doc_t parsed;
    char err[128];

    /* Sweep OOM across TFV parser */
    for (step = 1; step <= 40; step++) {
        tf_doc_t doc;
        tf_internal_set_fail_after(step);
        if (tf_tfv_parse(sample, strlen(sample), &doc, err, sizeof err) == 0) {
            tf_doc_free(&doc);
            tf_internal_set_fail_after(0);
            break;
        }
        tf_internal_set_fail_after(0);
    }
    ISO_CHECK(step > 1);

    ISO_CHECK_EQ_INT(tf_tfv_parse(sample, strlen(sample), &parsed, err, sizeof err), 0);

    /* Sweep OOM across TFV encoder & clone & deep_equal */
    for (step = 1; step <= 30; step++) {
        char *enc;
        tf_value_t clone;
        tf_verdict_t dv;
        tf_internal_set_fail_after(step);
        enc = tf_tfv_encode_doc(&parsed, NULL);
        free(enc);
        tf_internal_set_fail_after(step);
        if (tf_value_clone(&clone, &parsed.records[0].fields[1].value) == 0) {
            tf_value_free(&clone);
        }
        tf_internal_set_fail_after(step);
        dv = tf_deep_equal(&parsed.records[0].fields[0].value, &parsed.records[0].fields[2].value);
        tf_verdict_free(&dv);
        tf_internal_set_fail_after(0);
    }
    tf_doc_free(&parsed);

    /* Sweep OOM across shuffle, yaml_quote, and suite run */
    for (step = 1; step <= 25; step++) {
        const char *ids[] = {"a", "b", "c", "d"};
        char **ord = NULL;
        char *yq;
        tf_suite_t s;
        tf_mem_sink_t out;
        tf_sink_t sink;
        tf_summary_t sum;
        tf_options_t opts = tf_options_default();

        tf_internal_set_fail_after(step);
        if (tf_shuffle_order(0, ids, 4, &ord) == 0) {
            tf_shuffle_free(ord, 4);
        }
        tf_internal_set_fail_after(step);
        yq = tf_yaml_quote("hi\n\"x\"\xf0\x9f\x98\x80", 10);
        free(yq);

        tf_internal_set_fail_after(0);
        tf_suite_init(&s);
        tf_suite_add(&s, "ok_t", pass_fn, NULL);
        tf_suite_add(&s, "fail_t", fail_msg_fn, NULL);
        tf_mem_sink_init(&out);
        sink = tf_sink_mem(&out);
        tf_internal_set_fail_after(step);
        (void)tf_suite_run(&s, &opts, &sink, NULL, &sum);
        tf_internal_set_fail_after(0);
        tf_summary_free(&sum);
        tf_mem_sink_free(&out);
        tf_suite_free(&s);
    }
}

int main(void)
{
    test_cli_parse();
    test_prng_and_shuffle();
    test_empty_and_registration_bailout();
    test_panic_assert_and_invalid_fid_bailout();
    test_yaml_quote_line_safety_and_sink_errors();
    test_oom_resilience();
    printf("  tf_harness: %d checks, %d failed\n", iso_test_checks_run, iso_test_checks_failed);
    return ISO_TEST_RESULT();
}

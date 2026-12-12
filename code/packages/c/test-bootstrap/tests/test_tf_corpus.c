/*
 * test_tf_corpus.c -- Full 85-case test-bootstrap-v1 replay, sabotage parity, and malformed records.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "iso_test.h"
#include "test_bootstrap.h"

static char *read_repo_file(const char *relpath, size_t *out_len)
{
    static const char *const prefixes[] = {"", "../", "../../", "../../../", "../../../../", "../../../../../"};
    size_t i;
    for (i = 0; i < sizeof prefixes / sizeof prefixes[0]; i++) {
        char path[320];
        FILE *f;
        (void)snprintf(path, sizeof path, "%s%s", prefixes[i], relpath);
        f = fopen(path, "rb");
        if (f != NULL) {
            long size;
            char *buf;
            size_t got;
            if (fseek(f, 0, SEEK_END) == 0 && (size = ftell(f)) >= 0 && fseek(f, 0, SEEK_SET) == 0) {
                buf = (char *)malloc((size_t)size + 1);
                if (buf != NULL) {
                    got = fread(buf, 1, (size_t)size, f);
                    buf[got] = '\0';
                    (void)fclose(f);
                    if (out_len != NULL) {
                        *out_len = got;
                    }
                    return buf;
                }
            }
            (void)fclose(f);
        }
    }
    return NULL;
}

static bool is_expected_fail_case(const tf_record_t *rec)
{
    const tf_value_t *op = tf_record_get(rec, "op");
    const tf_value_t *verdict = tf_record_get(rec, "verdict");
    if (op == NULL || op->kind != TF_VAL_TEXT || verdict == NULL || verdict->kind != TF_VAL_TEXT) {
        return false;
    }
    return (strcmp(op->as.text.data, "deep_equal") == 0 || strcmp(op->as.text.data, "error_is") == 0) &&
           strcmp(verdict->as.text.data, "fail") == 0;
}

static void test_self_corpus_normal_and_sabotage(void)
{
    size_t len = 0;
    char *text = read_repo_file("code/specs/fixtures/test-bootstrap-v1/cases.tfv", &len);
    tf_doc_t doc;
    tf_suite_t suite;
    tf_mem_sink_t out;
    tf_sink_t sink;
    tf_summary_t sum;
    tf_options_t opts = tf_options_default();
    char err[128];
    size_t expected_sabotage_fails = 0;
    size_t i;

    ISO_CHECK_MSG(text != NULL, "cases.tfv must be readable");
    if (text == NULL) {
        return;
    }
    ISO_CHECK_EQ_INT(tf_tfv_parse(text, len, &doc, err, sizeof err), 0);
    free(text);
    ISO_CHECK_EQ_UINT(doc.record_count, 85);

    for (i = 0; i < doc.record_count; i++) {
        if (is_expected_fail_case(&doc.records[i])) {
            expected_sabotage_fails++;
        }
    }
    ISO_CHECK(expected_sabotage_fails > 0);

    tf_suite_init(&suite);
    ISO_CHECK_EQ_INT(tf_build_self_corpus_suite(&doc, &suite), 0);

    /* Normal run */
    tf_mem_sink_init(&out);
    sink = tf_sink_mem(&out);
    ISO_CHECK_EQ_INT(tf_suite_run(&suite, &opts, &sink, NULL, &sum), 0);
    ISO_CHECK_EQ_UINT(sum.total, 85);
    ISO_CHECK_EQ_UINT(sum.passed, 85);
    ISO_CHECK_EQ_UINT(sum.failed, 0);
    ISO_CHECK(!sum.bailed);
    ISO_CHECK(strstr(out.data, "# tf-lane: c\n") != NULL);
    ISO_CHECK(strstr(out.data, "1..85\n") != NULL);
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);

    /* Sabotage run: exactly expected-fail deep_equal/error_is cases fail with corpus-mismatch */
    opts.sabotage = true;
    tf_mem_sink_init(&out);
    sink = tf_sink_mem(&out);
    ISO_CHECK_EQ_INT(tf_suite_run(&suite, &opts, &sink, NULL, &sum), 1);
    ISO_CHECK_EQ_UINT(sum.total, 85);
    ISO_CHECK_EQ_UINT(sum.failed, expected_sabotage_fails);
    ISO_CHECK_EQ_UINT(sum.passed + sum.failed, 85);
    ISO_CHECK(!sum.bailed);
    for (i = 0; i < sum.outcome_count; i++) {
        size_t j;
        bool want_fail = false;
        for (j = 0; j < doc.record_count; j++) {
            if (strcmp(doc.records[j].id, sum.outcomes[i].id) == 0) {
                want_fail = is_expected_fail_case(&doc.records[j]);
                break;
            }
        }
        if (want_fail) {
            ISO_CHECK_EQ_INT(sum.outcomes[i].verdict.passed, 0);
            ISO_CHECK_STR_EQ(sum.outcomes[i].verdict.failure_id, TF_FAIL_CORPUS_MISMATCH);
        } else {
            ISO_CHECK_EQ_INT(sum.outcomes[i].verdict.passed, 1);
        }
    }
    tf_summary_free(&sum);
    tf_mem_sink_free(&out);
    tf_suite_free(&suite);
    tf_doc_free(&doc);
}

static void expect_corpus_fail_id(const char *tfv_text, const char *want_fid)
{
    tf_doc_t doc;
    char err[128];
    tf_ctx_t ctx;
    tf_verdict_t v;

    memset(&ctx, 0, sizeof ctx);
    ISO_CHECK_EQ_INT(tf_tfv_parse(tfv_text, strlen(tfv_text), &doc, err, sizeof err), 0);
    ISO_CHECK_EQ_UINT(doc.record_count, 1);
    v = tf_check_corpus_record(&ctx, &doc.records[0]);
    ISO_CHECK_EQ_INT(v.passed, 0);
    ISO_CHECK_STR_EQ(v.failure_id, want_fid);
    tf_verdict_free(&v);
    tf_doc_free(&doc);
}

static void expect_malformed_doc(const char *tfv_text)
{
    expect_corpus_fail_id(tfv_text, TF_FAIL_CORPUS_MALFORMED);
}

static void test_malformed_corpus_records(void)
{
    expect_malformed_doc("tfv 1\nr0 R0\n");
    expect_malformed_doc("tfv 1\nr1 R1 Kop S6e6f7065\n"); /* unknown op */
    expect_malformed_doc("tfv 1\nr2 R2 Kop S646565705f657175616c Kactual I1\n"); /* missing expected */
    expect_malformed_doc("tfv 1\nr3 R3 Kop S6572726f725f6973 Kraised I1 Kexpected S61\n"); /* wrong raised type */
    expect_malformed_doc("tfv 1\nr4 R4 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict S626164\n");
    expect_malformed_doc("tfv 1\nr5 R3 Kop S73706c69746d69783634 Kseed I-1 Koutputs L0\n"); /* negative u64 */
    expect_malformed_doc("tfv 1\nr6 R4 Kop S73687566666c65 Kseed I0 Kids L1 I1 Korder L0\n"); /* non-text id */
    expect_malformed_doc("tfv 1\nr7 R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 S61\n"); /* non-u64 output */
    expect_malformed_doc("tfv 1\nr8 R3 Kop S666e7631613634 Kinput I0 Khash I0\n"); /* wrong fnv1a input type */
    expect_malformed_doc("tfv 1\nr9 R4 Kop S73687566666c65 Kseed I0 Kids L0 Korder L1 I1\n"); /* non-text order */
    expect_malformed_doc("tfv 1\nr10 R3 Kop S7375625f73656564 Kseed I0 Ktest_id I1\n"); /* wrong test_id */
    expect_malformed_doc("tfv 1\nr11 R2 Kop S7466765f72656a656374 Ktext I1\n"); /* wrong tfv_reject text */
    expect_malformed_doc("tfv 1\nr12 R3 Kop S6661696c7572655f69645f76616c6964 Kinput S61 Kvalid I1\n"); /* wrong valid */

    /* Corpus mismatches */
    expect_corpus_fail_id("tfv 1\nm1 R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 I0\n", TF_FAIL_CORPUS_MISMATCH);
    expect_corpus_fail_id("tfv 1\nm2 R3 Kop S666e7631613634 Kinput X Khash I0\n", TF_FAIL_CORPUS_MISMATCH);
    expect_corpus_fail_id("tfv 1\nm3 R4 Kop S73687566666c65 Kseed I0 Kids L1 S61 Korder L0\n", TF_FAIL_CORPUS_MISMATCH);
    expect_corpus_fail_id("tfv 1\nm3b R4 Kop S73687566666c65 Kseed I0 Kids L1 S61 Korder L1 S62\n", TF_FAIL_CORPUS_MISMATCH);
    expect_corpus_fail_id("tfv 1\nm4 R4 Kop S7375625f73656564 Kseed I0 Ktest_id S61 Ksub_seed I0\n", TF_FAIL_CORPUS_MISMATCH);
    expect_corpus_fail_id("tfv 1\nm5 R2 Kop S7466765f72656a656374 Ktext S74667620310a\n", TF_FAIL_CORPUS_MISMATCH);
    expect_corpus_fail_id("tfv 1\nm6 R3 Kop S6661696c7572655f69645f76616c6964 Kinput S70616e6963 Kvalid F\n",
                          TF_FAIL_CORPUS_MISMATCH);
    {
        tf_ctx_t ctx;
        tf_verdict_t v;
        memset(&ctx, 0, sizeof ctx);
        v = tf_check_corpus_record(&ctx, NULL);
        ISO_CHECK_EQ_INT(v.passed, 0);
        ISO_CHECK_STR_EQ(v.failure_id, TF_FAIL_CORPUS_MALFORMED);
        tf_verdict_free(&v);
    }
}

int main(void)
{
    test_self_corpus_normal_and_sabotage();
    test_malformed_corpus_records();
    printf("  tf_corpus: %d checks, %d failed\n", iso_test_checks_run, iso_test_checks_failed);
    return ISO_TEST_RESULT();
}

/*
 * test_tf_tfv.c -- TFV v1 parser, canonical encoder, and rejection vectors (TF01 §2, §8.1).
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

static void expect_parse_ok(const char *text, size_t len, size_t want_records)
{
    tf_doc_t doc;
    char err[128];
    int rc = tf_tfv_parse(text, len, &doc, err, sizeof err);
    if (rc != 0) {
        printf("  unexpected parse failure: %s\n", err);
    }
    ISO_CHECK_EQ_INT(rc, 0);
    ISO_CHECK_EQ_UINT(doc.record_count, want_records);
    tf_doc_free(&doc);
}

static void expect_parse_bad(const char *text, size_t len)
{
    tf_doc_t doc;
    char err[128];
    int rc = tf_tfv_parse(text, len, &doc, err, sizeof err);
    if (rc == 0) {
        printf("  expected rejection for input of len %lu\n", (unsigned long)len);
    }
    ISO_CHECK(rc != 0);
    ISO_CHECK_EQ_UINT(doc.record_count, 0);
    tf_doc_free(&doc);
}

static void expect_parse_ok_str(const char *text, size_t want_records)
{
    expect_parse_ok(text, strlen(text), want_records);
}

static void expect_parse_bad_str(const char *text)
{
    expect_parse_bad(text, strlen(text));
}

static void test_header_and_comments(void)
{
    expect_parse_ok_str("tfv 1", 0);
    expect_parse_ok_str("tfv 1\n", 0);
    expect_parse_ok_str("tfv 1\n\n# comment\n# comment with CR\r\nr0 R0\n", 1);

    /* Rejections: empty, single newline, BOM, CRLF header, CR in record. */
    expect_parse_bad("", 0);
    expect_parse_bad_str("\n");
    expect_parse_bad_str("\xef\xbb\xbftfv 1\n");
    expect_parse_bad_str("tfv 1\r\n");
    expect_parse_bad_str("tfv 2\n");
    expect_parse_bad_str("tfv 1 \n");
    expect_parse_bad_str("tfv 1\nr0 R0\r\n");
}

static void test_whitespace_ids_and_fields(void)
{
    expect_parse_ok_str("tfv 1\na R0\nA R0\na.b_c/1-2 R0\n", 3);
    expect_parse_ok_str("tfv 1\nr R2 Ka N Kb T\n", 1);

    /* Spaces, tabs, NBSP */
    expect_parse_bad_str("tfv 1\n r R0\n");
    expect_parse_bad_str("tfv 1\nr R0 \n");
    expect_parse_bad_str("tfv 1\nr  R0\n");
    expect_parse_bad_str("tfv 1\nr\tR0\n");
    expect_parse_bad_str("tfv 1\nr\xc2\xa0R0\n");

    /* Record IDs */
    expect_parse_bad_str("tfv 1\nr! R0\n");
    expect_parse_bad_str("tfv 1\nr R0\nr R0\n");
    expect_parse_bad_str("tfv 1\nr R0\n# comment\n\nr R0\n");

    /* Field counts & names */
    expect_parse_bad_str("tfv 1\nr\n");
    expect_parse_bad_str("tfv 1\nr X0\n");
    expect_parse_bad_str("tfv 1\nr R01\n");
    expect_parse_bad_str("tfv 1\nr R-1\n");
    expect_parse_bad_str("tfv 1\nr R+1\n");
    expect_parse_bad_str("tfv 1\nr R\n");
    expect_parse_bad_str("tfv 1\nr R2 Ka N\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka N N\n");
    expect_parse_bad_str("tfv 1\nr R1 KV N\n");
    expect_parse_bad_str("tfv 1\nr R1 K0a N\n");
    expect_parse_bad_str("tfv 1\nr R1 v N\n");
    expect_parse_bad_str("tfv 1\nr R2 Ka N Ka T\n");
}

static void test_integers_and_floats(void)
{
    char buf1000[1040];
    char buf1001[1040];
    char neg1000[1040];
    char neg1001[1040];
    size_t i;

    expect_parse_ok_str("tfv 1\nr R3 Ka I0 Kb I-42 Kc I999999999999999999999\n", 1);
    expect_parse_bad_str("tfv 1\nr R1 Ka I\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka I-\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka I-0\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka I007\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka I12a\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka I\xd9\xa1\n"); /* Arabic-Indic digit */

    /* 1000 digits accepted, 1001 rejected, both signs */
    memcpy(buf1000, "tfv 1\nr R1 Ka I", 15);
    buf1000[15] = '1';
    for (i = 1; i < 1000; i++) {
        buf1000[15 + i] = '0';
    }
    buf1000[15 + 1000] = '\n';
    buf1000[15 + 1001] = '\0';
    expect_parse_ok(buf1000, 15 + 1001, 1);

    memcpy(buf1001, "tfv 1\nr R1 Ka I", 15);
    buf1001[15] = '1';
    for (i = 1; i < 1001; i++) {
        buf1001[15 + i] = '0';
    }
    buf1001[15 + 1001] = '\n';
    buf1001[15 + 1002] = '\0';
    expect_parse_bad(buf1001, 15 + 1002);

    memcpy(neg1000, "tfv 1\nr R1 Ka I-", 16);
    neg1000[16] = '9';
    for (i = 1; i < 1000; i++) {
        neg1000[16 + i] = '9';
    }
    neg1000[16 + 1000] = '\n';
    neg1000[16 + 1001] = '\0';
    expect_parse_ok(neg1000, 16 + 1001, 1);

    memcpy(neg1001, "tfv 1\nr R1 Ka I-", 16);
    neg1001[16] = '9';
    for (i = 1; i < 1001; i++) {
        neg1001[16 + i] = '9';
    }
    neg1001[16 + 1001] = '\n';
    neg1001[16 + 1002] = '\0';
    expect_parse_bad(neg1001, 16 + 1002);

    /* Floats */
    expect_parse_ok_str("tfv 1\nr R2 Ka D0000000000000000 Kb D7ff0000000000001\n", 1);
    expect_parse_bad_str("tfv 1\nr R1 Ka D3ff0\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka D3ff00000000000000\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka D3FF0000000000000\n");
}

static void test_bytes_text_and_utf8(void)
{
    tf_doc_t doc;
    char err[128];
    const tf_value_t *s_nul;

    expect_parse_ok_str("tfv 1\nr R3 Ka X Kb X00ff Kc S\n", 1);
    /* Embedded NUL + U+FFFE + U+FFFF are valid UTF-8 */
    {
        const char *s_nul_doc = "tfv 1\nr R2 Ka S610062 Kb Sefbfbcefbfbf\n";
        ISO_CHECK_EQ_INT(tf_tfv_parse(s_nul_doc, strlen(s_nul_doc), &doc, err, sizeof err), 0);
    }
    s_nul = tf_record_get(&doc.records[0], "a");
    ISO_CHECK(s_nul != NULL && s_nul->kind == TF_VAL_TEXT);
    if (s_nul != NULL) {
        ISO_CHECK_EQ_UINT(s_nul->as.text.len, 3);
        ISO_CHECK(memcmp(s_nul->as.text.data, "a\0b", 3) == 0);
    }
    tf_doc_free(&doc);

    /* 4-byte UTF-8 emoji U+1F600 (f0 9f 98 80) */
    expect_parse_ok_str("tfv 1\nr R1 Ka Sf09f9880\n", 1);

    /* Duplicate map keys with N, T, F, X, L, M keys exercising canonical key encoder */
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 N I1 N I2\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 T I1 T I2\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 F I1 F I2\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 X00ff I1 X00ff I2\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 L2 I1 S61 N L2 I1 S61 T\n");

    /* Hex & strict UTF-8 rejections */
    expect_parse_bad_str("tfv 1\nr R1 Ka XFF\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka X0\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka SFF\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka S0\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka Sff\n");       /* invalid start byte */
    expect_parse_bad_str("tfv 1\nr R1 Ka Sc080\n");     /* overlong 2-byte */
    expect_parse_bad_str("tfv 1\nr R1 Ka Se08080\n");   /* overlong 3-byte */
    expect_parse_bad_str("tfv 1\nr R1 Ka Sf0808080\n"); /* overlong 4-byte */
    expect_parse_bad_str("tfv 1\nr R1 Ka Seda080\n");   /* UTF-16 surrogate */
    expect_parse_bad_str("tfv 1\nr R1 Ka Sf4908080\n"); /* > U+10FFFF */
    expect_parse_bad_str("tfv 1\nr R1 Ka Se282\n");     /* truncated */
    expect_parse_bad_str("tfv 1\nr R1 Ka S80\n");       /* stray continuation */
    expect_parse_bad("tfv 1\nr R1 Ka S\xff\n", 18);     /* invalid UTF-8 in document itself */
}

static void test_nesting_maps_and_cwe400(void)
{
    char deep64[512];
    char deep65[512];
    char mix64[512];
    char mix65[512];
    size_t pos;
    int i;

    /* 64 levels of L1 accepted, 65 rejected */
    pos = 0;
    memcpy(deep64 + pos, "tfv 1\nr R1 Ka ", 14);
    pos += 14;
    for (i = 0; i < 64; i++) {
        memcpy(deep64 + pos, "L1 ", 3);
        pos += 3;
    }
    memcpy(deep64 + pos, "N\n", 2);
    pos += 2;
    expect_parse_ok(deep64, pos, 1);

    pos = 0;
    memcpy(deep65 + pos, "tfv 1\nr R1 Ka ", 14);
    pos += 14;
    for (i = 0; i < 65; i++) {
        memcpy(deep65 + pos, "L1 ", 3);
        pos += 3;
    }
    memcpy(deep65 + pos, "N\n", 2);
    pos += 2;
    expect_parse_bad(deep65, pos);

    /* Mixed M1/L1 at depth 64 vs 65 */
    pos = 0;
    memcpy(mix64 + pos, "tfv 1\nr R1 Ka ", 14);
    pos += 14;
    for (i = 0; i < 64; i++) {
        if (i % 2 == 0) {
            memcpy(mix64 + pos, "M1 N ", 5);
            pos += 5;
        } else {
            memcpy(mix64 + pos, "L1 ", 3);
            pos += 3;
        }
    }
    memcpy(mix64 + pos, "N\n", 2);
    pos += 2;
    expect_parse_ok(mix64, pos, 1);

    pos = 0;
    memcpy(mix65 + pos, "tfv 1\nr R1 Ka ", 14);
    pos += 14;
    for (i = 0; i < 65; i++) {
        if (i % 2 == 0) {
            memcpy(mix65 + pos, "M1 N ", 5);
            pos += 5;
        } else {
            memcpy(mix65 + pos, "L1 ", 3);
            pos += 3;
        }
    }
    memcpy(mix65 + pos, "N\n", 2);
    pos += 2;
    expect_parse_bad(mix65, pos);

    /* Duplicate map keys including distinct NaN payloads and reordered nested maps */
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 I1 N I1 T\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 D7ff8000000000000 N D7ff0000000000001 T\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M2 M2 S61 I1 S62 I2 N M2 S62 I2 S61 I1 T\n");

    /* CWE-400 huge counts must reject immediately without reserving memory for the count */
    expect_parse_bad_str("tfv 1\nr R999999999 Ka N\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka L999999999 N\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka M999999999 N N\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka L18446744073709551616 N\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka Na\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka Ta\n");
    expect_parse_bad_str("tfv 1\nr R1 Ka Q\n");
}

static void test_roundtrip_and_values(void)
{
    size_t len = 0;
    char *corpus = read_repo_file("code/specs/fixtures/test-bootstrap-v1/cases.tfv", &len);
    tf_doc_t doc;
    char err[128];
    char *encoded;
    size_t enc_len = 0;
    tf_value_t v;
    tf_value_t clone;
    uint64_t u = 0;

    ISO_CHECK_MSG(corpus != NULL, "cases.tfv must be readable");
    if (corpus != NULL) {
        ISO_CHECK_EQ_INT(tf_tfv_parse(corpus, len, &doc, err, sizeof err), 0);
        ISO_CHECK_EQ_UINT(doc.record_count, 85);
        encoded = tf_tfv_encode_doc(&doc, &enc_len);
        ISO_CHECK(encoded != NULL);
        if (encoded != NULL) {
            ISO_CHECK_EQ_UINT(enc_len, len);
            ISO_CHECK(memcmp(encoded, corpus, len) == 0);
            free(encoded);
        }
        tf_doc_free(&doc);
        free(corpus);
    }

    /* Value constructors, clones, and u64 conversions */
    ISO_CHECK_EQ_INT(tf_value_init_int_i64(&v, -42), 0);
    ISO_CHECK(tf_value_to_u64(&v, &u) != 0);
    ISO_CHECK_EQ_INT(tf_value_clone(&clone, &v), 0);
    ISO_CHECK(tf_values_equal(&v, &clone));
    tf_value_free(&v);
    tf_value_free(&clone);

    ISO_CHECK_EQ_INT(tf_value_init_int_u64(&v, UINT64_MAX), 0);
    ISO_CHECK_EQ_INT(tf_value_to_u64(&v, &u), 0);
    ISO_CHECK(u == UINT64_MAX);
    tf_value_free(&v);

    ISO_CHECK_EQ_INT(tf_value_init_int_str(&v, "18446744073709551616", 20), 0);
    ISO_CHECK(tf_value_to_u64(&v, &u) != 0);
    tf_value_free(&v);

    ISO_CHECK(tf_value_init_int_str(&v, "-0", 2) != 0);
    ISO_CHECK(tf_value_init_int_str(&v, "01", 2) != 0);
    ISO_CHECK(tf_value_init_text(&v, "\xff", 1) != 0);

    ISO_CHECK_EQ_INT(tf_value_init_bytes(&v, (const uint8_t *)"\x01\x02", 2), 0);
    ISO_CHECK_EQ_INT(tf_value_clone(&clone, &v), 0);
    ISO_CHECK(tf_values_equal(&v, &clone));
    tf_value_free(&v);
    tf_value_free(&clone);

    /* Encode single record & clone nested list/map */
    {
        tf_doc_t doc2;
        char err2[128];
        const char *sample = "tfv 1\nrec1 R2 Ka L2 T N Kb M1 S6b Xff00\n";
        char *rec_s;
        size_t rlen = 0;
        tf_value_t cloned_list;
        tf_value_t cloned_map;
        ISO_CHECK_EQ_INT(tf_tfv_parse(sample, strlen(sample), &doc2, err2, sizeof err2), 0);
        rec_s = tf_tfv_encode_record(&doc2.records[0], &rlen);
        ISO_CHECK(rec_s != NULL);
        if (rec_s != NULL) {
            ISO_CHECK_STR_EQ(rec_s, "rec1 R2 Ka L2 T N Kb M1 S6b Xff00");
            free(rec_s);
        }
        ISO_CHECK_EQ_INT(tf_value_clone(&cloned_list, tf_record_get(&doc2.records[0], "a")), 0);
        ISO_CHECK(tf_values_equal(&cloned_list, tf_record_get(&doc2.records[0], "a")));
        ISO_CHECK_EQ_INT(tf_value_clone(&cloned_map, tf_record_get(&doc2.records[0], "b")), 0);
        ISO_CHECK(tf_values_equal(&cloned_map, tf_record_get(&doc2.records[0], "b")));
        tf_value_free(&cloned_list);
        tf_value_free(&cloned_map);
        tf_doc_free(&doc2);
    }
}

int main(void)
{
    test_header_and_comments();
    test_whitespace_ids_and_fields();
    test_integers_and_floats();
    test_bytes_text_and_utf8();
    test_nesting_maps_and_cwe400();
    test_roundtrip_and_values();
    printf("  tf_tfv: %d checks, %d failed\n", iso_test_checks_run, iso_test_checks_failed);
    return ISO_TEST_RESULT();
}

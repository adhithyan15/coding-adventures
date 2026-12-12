/*
 * tf_verdict.c -- Pure verdict core & IEEE-754 float64 bit comparison (TF01 §3).
 *
 * Float64 bit patterns are copied into `uint64_t` via `memcpy` (never pointer
 * casting, which would violate strict aliasing). NaNs are canonicalized to
 * 0x7ff8000000000000 while -0.0 (0x8000000000000000) stays distinct from +0.0.
 */
#include "tf_verdict.h"
#include "tf_internal.h"
#include "tf_tfv.h"

#include <string.h>

_Static_assert(sizeof(double) == sizeof(uint64_t), "IEEE-754 double must be 64 bits");

uint64_t tf_double_to_f64_bits(double value)
{
    uint64_t bits = 0;
    memcpy(&bits, &value, sizeof bits);
    return bits;
}

double tf_f64_bits_to_double(uint64_t bits)
{
    double value = 0.0;
    memcpy(&value, &bits, sizeof value);
    return value;
}

uint64_t tf_canonical_f64(uint64_t bits)
{
    uint64_t exponent = (bits >> 52) & UINT64_C(0x7ff);
    uint64_t mantissa = bits & UINT64_C(0x000fffffffffffff);
    if (exponent == UINT64_C(0x7ff) && mantissa != 0) {
        return TF_CANONICAL_NAN_BITS;
    }
    return bits;
}

static bool values_equal_depth(const tf_value_t *a, const tf_value_t *b, int depth)
{
    size_t i;
    size_t j;
    if (a == b) {
        return true;
    }
    if (a == NULL || b == NULL || a->kind != b->kind) {
        return false;
    }
    if (depth > TF_TFV_MAX_DEPTH + 16) {
        return false;
    }
    switch (a->kind) {
    case TF_VAL_NULL:
        return true;
    case TF_VAL_BOOL:
        return a->as.boolean == b->as.boolean;
    case TF_VAL_INT:
        return a->as.integer.len == b->as.integer.len &&
               memcmp(a->as.integer.dec, b->as.integer.dec, a->as.integer.len) == 0;
    case TF_VAL_F64:
        return tf_canonical_f64(a->as.f64_bits) == tf_canonical_f64(b->as.f64_bits);
    case TF_VAL_BYTES:
        return a->as.bytes.len == b->as.bytes.len &&
               (a->as.bytes.len == 0 || memcmp(a->as.bytes.data, b->as.bytes.data, a->as.bytes.len) == 0);
    case TF_VAL_TEXT:
        return a->as.text.len == b->as.text.len &&
               (a->as.text.len == 0 || memcmp(a->as.text.data, b->as.text.data, a->as.text.len) == 0);
    case TF_VAL_LIST:
        if (a->as.list.len != b->as.list.len) {
            return false;
        }
        for (i = 0; i < a->as.list.len; i++) {
            if (!values_equal_depth(&a->as.list.items[i], &b->as.list.items[i], depth + 1)) {
                return false;
            }
        }
        return true;
    case TF_VAL_MAP: {
        size_t n = a->as.map.len;
        unsigned char stack_matched[32];
        unsigned char *matched = stack_matched;
        bool eq = true;
        if (n != b->as.map.len) {
            return false;
        }
        if (n == 0) {
            return true;
        }
        if (n > sizeof stack_matched) {
            matched = (unsigned char *)tf_calloc(n, 1);
            if (matched == NULL) {
                return false;
            }
        } else {
            memset(stack_matched, 0, n);
        }
        for (i = 0; i < n; i++) {
            bool found = false;
            for (j = 0; j < n; j++) {
                if (matched[j]) {
                    continue;
                }
                if (values_equal_depth(&a->as.map.entries[i].key, &b->as.map.entries[j].key, depth + 1) &&
                    values_equal_depth(&a->as.map.entries[i].value, &b->as.map.entries[j].value, depth + 1)) {
                    matched[j] = 1;
                    found = true;
                    break;
                }
            }
            if (!found) {
                eq = false;
                break;
            }
        }
        if (matched != stack_matched) {
            tf_free(matched);
        }
        return eq;
    }
    }
    return false;
}

bool tf_values_equal(const tf_value_t *a, const tf_value_t *b)
{
    return values_equal_depth(a, b, 0);
}

tf_verdict_t tf_deep_equal(const tf_value_t *actual, const tf_value_t *expected)
{
    char *exp_s;
    char *act_s;
    tf_strbuf_t msg;
    tf_verdict_t v;
    if (tf_values_equal(actual, expected)) {
        return tf_verdict_pass();
    }
    exp_s = tf_tfv_encode_value(expected, NULL);
    act_s = tf_tfv_encode_value(actual, NULL);
    tf_sb_init(&msg);
    if (exp_s != NULL && act_s != NULL &&
        tf_sb_appendf(&msg, "expected %s, got %s", exp_s, act_s) == 0) {
        v = tf_verdict_fail(TF_FAIL_NOT_DEEP_EQUAL, msg.data);
    } else {
        v = tf_verdict_fail(TF_FAIL_NOT_DEEP_EQUAL, "values are not deep-equal");
    }
    tf_sb_free(&msg);
    tf_free(exp_s);
    tf_free(act_s);
    return v;
}

static int append_quoted_id(tf_strbuf_t *sb, const char *s)
{
    size_t i;
    if (tf_sb_append_char(sb, '"') != 0) {
        return -1;
    }
    for (i = 0; s[i] != '\0'; i++) {
        unsigned char ch = (unsigned char)s[i];
        if (ch == '"' || ch == '\\') {
            if (tf_sb_append_char(sb, '\\') != 0 || tf_sb_append_char(sb, (char)ch) != 0) {
                return -1;
            }
        } else if (ch < 0x20u || ch == 0x7fu) {
            if (tf_sb_appendf(sb, "\\u%04x", (unsigned)ch) != 0) {
                return -1;
            }
        } else {
            if (tf_sb_append_char(sb, (char)ch) != 0) {
                return -1;
            }
        }
    }
    return tf_sb_append_char(sb, '"');
}

tf_verdict_t tf_error_is(const char *raised, const char *expected_id)
{
    tf_strbuf_t msg;
    tf_verdict_t v;
    const char *exp = expected_id != NULL ? expected_id : "";
    if (raised == NULL) {
        tf_sb_init(&msg);
        if (tf_sb_append_cstr(&msg, "expected error ") == 0 && append_quoted_id(&msg, exp) == 0 &&
            tf_sb_append_cstr(&msg, ", none raised") == 0) {
            v = tf_verdict_fail(TF_FAIL_NO_ERROR, msg.data);
        } else {
            v = tf_verdict_fail(TF_FAIL_NO_ERROR, "expected error, none raised");
        }
        tf_sb_free(&msg);
        return v;
    }
    if (strcmp(raised, exp) == 0) {
        return tf_verdict_pass();
    }
    tf_sb_init(&msg);
    if (tf_sb_append_cstr(&msg, "expected error ") == 0 && append_quoted_id(&msg, exp) == 0 &&
        tf_sb_append_cstr(&msg, ", got ") == 0 && append_quoted_id(&msg, raised) == 0) {
        v = tf_verdict_fail(TF_FAIL_WRONG_ERROR, msg.data);
    } else {
        v = tf_verdict_fail(TF_FAIL_WRONG_ERROR, "wrong error raised");
    }
    tf_sb_free(&msg);
    return v;
}

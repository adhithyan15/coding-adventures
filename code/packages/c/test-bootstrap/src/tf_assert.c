/*
 * tf_assert.c -- Level 1 assertion helpers built on TF01 core (TF01j §8).
 */
#include "tf_assert.h"
#include "tf_internal.h"
#include "tf_verdict.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static tf_assert_capture_t *g_capture = NULL;

void tf_assert_capture_begin(tf_assert_capture_t *cap)
{
    if (cap != NULL) {
        memset(cap, 0, sizeof *cap);
    }
    g_capture = cap;
}

void tf_assert_capture_end(void)
{
    g_capture = NULL;
}

static void record_failure_v(const char *file, int line, const char *failure_id, const char *fmt, va_list ap)
{
    tf_strbuf_t body;
    tf_strbuf_t full;
    va_list ap2;
    int need;
    tf_ctx_t *ctx;
    const char *fid = failure_id != NULL ? failure_id : TF_FAIL_NOT_DEEP_EQUAL;

    tf_sb_init(&body);
    va_copy(ap2, ap);
    need = vsnprintf(NULL, 0, fmt, ap);
    if (need >= 0 && tf_sb_append_n(&body, "", 0) == 0) {
        char *tmp = (char *)tf_malloc((size_t)need + 1, 1);
        if (tmp != NULL) {
            (void)vsnprintf(tmp, (size_t)need + 1, fmt, ap2);
            (void)tf_sb_append_n(&body, tmp, (size_t)need);
            tf_free(tmp);
        }
    }
    va_end(ap2);

    tf_sb_init(&full);
    if (tf_sb_appendf(&full, "%s:%d: %s", file != NULL ? file : "<unknown>", line,
                      body.data != NULL ? body.data : "assertion failed") != 0) {
        tf_sb_free(&full);
    }
    tf_sb_free(&body);

    if (g_capture != NULL) {
        g_capture->failures++;
        (void)snprintf(g_capture->last_failure_id, sizeof g_capture->last_failure_id, "%s", fid);
        (void)snprintf(g_capture->last_message, sizeof g_capture->last_message, "%s",
                       full.data != NULL ? full.data : "assertion failed");
        tf_sb_free(&full);
        return;
    }

    ctx = tf_current_ctx();
    if (ctx != NULL && ctx->jmp_env != NULL) {
        tf_free(ctx->assert_message);
        ctx->assert_failure_id = fid;
        ctx->assert_message = tf_sb_take(&full, NULL);
        longjmp(*ctx->jmp_env, TF_JMP_ASSERT);
    }

    (void)fprintf(stderr, "TF_EXPECT FAILED [%s]: %s\n", fid, full.data != NULL ? full.data : "assertion failed");
    tf_sb_free(&full);
}

void tf_assert_fail_raw(const char *file, int line, const char *failure_id, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    record_failure_v(file, line, failure_id, fmt, ap);
    va_end(ap);
}

void tf_assert_bool(const char *file, int line, const char *expr, int cond, int want)
{
    int actual = cond ? 1 : 0;
    if (actual != want) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected (%s) to be %s", expr,
                           want ? "true" : "false");
    }
}

void tf_assert_null(const char *file, int line, const char *expr, const void *ptr, int want_null)
{
    int is_null = (ptr == NULL) ? 1 : 0;
    if (is_null != want_null) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected (%s) to be %s", expr,
                           want_null ? "NULL" : "non-NULL");
    }
}

static bool eval_cmp_i64(int64_t a, int64_t e, int op)
{
    switch (op) {
    case TF_CMP_EQ:
        return a == e;
    case TF_CMP_NE:
        return a != e;
    case TF_CMP_GT:
        return a > e;
    case TF_CMP_GE:
        return a >= e;
    case TF_CMP_LT:
        return a < e;
    case TF_CMP_LE:
        return a <= e;
    default:
        return false;
    }
}

static const char *cmp_op_name(int op)
{
    switch (op) {
    case TF_CMP_EQ:
        return "==";
    case TF_CMP_NE:
        return "!=";
    case TF_CMP_GT:
        return ">";
    case TF_CMP_GE:
        return ">=";
    case TF_CMP_LT:
        return "<";
    case TF_CMP_LE:
        return "<=";
    default:
        return "?";
    }
}

void tf_assert_cmp_i64(const char *file, int line, const char *ae, const char *ee, int64_t a, int64_t e, int op)
{
    if (!eval_cmp_i64(a, e, op)) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (%lld) %s %s (%lld)", ae, (long long)a,
                           cmp_op_name(op), ee, (long long)e);
    }
}

static bool eval_cmp_u64(uint64_t a, uint64_t e, int op)
{
    switch (op) {
    case TF_CMP_EQ:
        return a == e;
    case TF_CMP_NE:
        return a != e;
    case TF_CMP_GT:
        return a > e;
    case TF_CMP_GE:
        return a >= e;
    case TF_CMP_LT:
        return a < e;
    case TF_CMP_LE:
        return a <= e;
    default:
        return false;
    }
}

void tf_assert_cmp_u64(const char *file, int line, const char *ae, const char *ee, uint64_t a, uint64_t e, int op)
{
    if (!eval_cmp_u64(a, e, op)) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (%llu) %s %s (%llu)", ae,
                           (unsigned long long)a, cmp_op_name(op), ee, (unsigned long long)e);
    }
}

void tf_assert_eq_f64_exact(const char *file, int line, const char *ae, const char *ee, double a, double e, int want_eq)
{
    uint64_t ca = tf_canonical_f64(tf_double_to_f64_bits(a));
    uint64_t ce = tf_canonical_f64(tf_double_to_f64_bits(e));
    int eq = (ca == ce) ? 1 : 0;
    if (eq != want_eq) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (0x%016llx) %s %s (0x%016llx)", ae,
                           (unsigned long long)tf_double_to_f64_bits(a), want_eq ? "==" : "!=", ee,
                           (unsigned long long)tf_double_to_f64_bits(e));
    }
}

void tf_assert_nan(const char *file, int line, const char *expr, double a, int want_nan)
{
    int is_nan = (a != a) ? 1 : 0;
    if (is_nan != want_nan) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (%g) %s NaN", expr, a,
                           want_nan ? "to be" : "not to be");
    }
}

void tf_assert_close_f64(const char *file, int line, const char *ae, const char *ee, double a, double e, int precision)
{
    double tol = 0.5;
    double diff;
    int i;
    if (a != a || e != e) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s close to %s (NaN encountered)", ae, ee);
        return;
    }
    if (a == e) {
        return;
    }
    if (precision > 0) {
        int lim = precision > 308 ? 308 : precision;
        for (i = 0; i < lim; i++) {
            tol *= 0.1;
        }
    } else if (precision < 0) {
        int lim = precision < -308 ? -308 : precision;
        for (i = 0; i > lim; i--) {
            tol *= 10.0;
        }
    }
    diff = a > e ? (a - e) : (e - a);
    if (!(diff < tol)) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (%g) close to %s (%g) within %g", ae, a, ee,
                           e, tol);
    }
}

void tf_assert_cmp_f64(const char *file, int line, const char *ae, const char *ee, double a, double e, int op)
{
    bool ok = false;
    if (a == a && e == e) {
        switch (op) {
        case TF_CMP_GT:
            ok = a > e;
            break;
        case TF_CMP_GE:
            ok = a >= e;
            break;
        case TF_CMP_LT:
            ok = a < e;
            break;
        case TF_CMP_LE:
            ok = a <= e;
            break;
        default:
            ok = false;
            break;
        }
    }
    if (!ok) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (%g) %s %s (%g)", ae, a, cmp_op_name(op),
                           ee, e);
    }
}

void tf_assert_eq_str(const char *file, int line, const char *ae, const char *ee, const char *a, const char *e,
                      int want_eq)
{
    int eq;
    if (a == NULL && e == NULL) {
        eq = 1;
    } else if (a == NULL || e == NULL) {
        eq = 0;
    } else {
        eq = (strcmp(a, e) == 0) ? 1 : 0;
    }
    if (eq != want_eq) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (\"%s\") %s %s (\"%s\")", ae,
                           a != NULL ? a : "(null)", want_eq ? "==" : "!=", ee, e != NULL ? e : "(null)");
    }
}

void tf_assert_contains_str(const char *file, int line, const char *he, const char *ne, const char *haystack,
                            const char *needle, int want_contains)
{
    int found = 0;
    if (haystack != NULL && needle != NULL && strstr(haystack, needle) != NULL) {
        found = 1;
    }
    if (found != want_contains) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s %s %s", he,
                           want_contains ? "to contain" : "not to contain", ne);
    }
}

void tf_assert_eq_bytes(const char *file, int line, const char *ae, const char *ee, const void *a, size_t alen,
                        const void *e, size_t elen)
{
    if (alen != elen) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s (len %lu) == %s (len %lu)", ae,
                           (unsigned long)alen, ee, (unsigned long)elen);
        return;
    }
    if (alen > 0) {
        if (a == NULL || e == NULL || memcmp(a, e, alen) != 0) {
            tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "bytes differ between %s and %s", ae, ee);
        }
    }
}

void tf_assert_deep_eq(const char *file, int line, const char *ae, const char *ee, const tf_value_t *a,
                       const tf_value_t *e, int want_eq)
{
    int eq = tf_values_equal(a, e) ? 1 : 0;
    if (eq != want_eq) {
        tf_verdict_t v = tf_deep_equal(a, e);
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "%s vs %s: %s", ae, ee,
                           !v.passed && v.message != NULL ? v.message : "deep equality mismatch");
        tf_verdict_free(&v);
    }
}

void tf_assert_contains_val(const char *file, int line, const char *le, const char *ie, const tf_value_t *list,
                            const tf_value_t *item, int want_contains)
{
    int found = 0;
    size_t i;
    if (list != NULL && list->kind == TF_VAL_LIST && item != NULL) {
        for (i = 0; i < list->as.list.len; i++) {
            if (tf_values_equal(&list->as.list.items[i], item)) {
                found = 1;
                break;
            }
        }
    }
    if (found != want_contains) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s %s %s", le,
                           want_contains ? "to contain" : "not to contain", ie);
    }
}

void tf_assert_error_is(const char *file, int line, const char *raised, const char *expected_id)
{
    tf_verdict_t v = tf_error_is(raised, expected_id);
    if (!v.passed) {
        tf_assert_fail_raw(file, line, v.failure_id, "%s", v.message != NULL ? v.message : "error mismatch");
    }
    tf_verdict_free(&v);
}

void tf_assert_panics(const char *file, int line, const char *expr, void (*fn)(tf_ctx_t *, void *), void *user,
                      int want_panic)
{
    tf_ctx_t inner;
    jmp_buf env;
    int panicked = 0;
    int jmp_rc;
    if (fn == NULL) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "null function passed to TF_EXPECT_PANICS(%s)", expr);
        return;
    }
    memset(&inner, 0, sizeof inner);
    inner.jmp_env = &env;
    jmp_rc = setjmp(env);
    if (jmp_rc == 0) {
        fn(&inner, user);
    } else {
        panicked = 1;
    }
    inner.jmp_env = NULL;
    while (inner.defer_count > 0) {
        tf_defer_entry_t e = inner.defers[--inner.defer_count];
        e.fn(e.ptr);
    }
    tf_free(inner.defers);
    tf_free(inner.assert_message);
    if (panicked != want_panic) {
        tf_assert_fail_raw(file, line, TF_FAIL_NOT_DEEP_EQUAL, "expected %s %s", expr,
                           want_panic ? "to panic" : "not to panic");
    }
}

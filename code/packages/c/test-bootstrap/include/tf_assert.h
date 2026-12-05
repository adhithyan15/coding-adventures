/*
 * tf_assert.h -- Level 1 assertion macros & helpers built on TF01 core (TF01j §8).
 * ============================================================================
 *
 * Inside an active `tf_suite_run` test, any failing `TF_EXPECT_*` records a
 * registered failure ID (`not-deep-equal`, `no-error`, or `wrong-error`) plus a
 * formatted `<file>:<line>: ...` message and unwinds cleanly via `longjmp`
 * (running any `tf_ctx_defer` cleanups).
 *
 * Outside a suite (or inside `tf_assert_capture_begin` / `tf_assert_capture_end`),
 * failures increment a counter and capture the failure ID/message without
 * jumping, so standalone programs and assertion unit tests can inspect them.
 */
#ifndef TF_ASSERT_H
#define TF_ASSERT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "tf_harness.h"
#include "tf_types.h"

typedef struct tf_assert_capture {
    size_t failures;
    char last_failure_id[64];
    char last_message[512];
} tf_assert_capture_t;

/* Begin/end capturing Level 1 assertion failures instead of jumping. */
void tf_assert_capture_begin(tf_assert_capture_t *cap);
void tf_assert_capture_end(void);

/* Runtime assertion helpers invoked by the TF_EXPECT_* macros. */
void tf_assert_fail_raw(const char *file, int line, const char *failure_id, const char *fmt, ...);
void tf_assert_bool(const char *file, int line, const char *expr, int cond, int want);
void tf_assert_null(const char *file, int line, const char *expr, const void *ptr, int want_null);
void tf_assert_cmp_i64(const char *file, int line, const char *ae, const char *ee, int64_t a, int64_t e, int op);
void tf_assert_cmp_u64(const char *file, int line, const char *ae, const char *ee, uint64_t a, uint64_t e, int op);
void tf_assert_eq_f64_exact(const char *file, int line, const char *ae, const char *ee, double a, double e, int want_eq);
void tf_assert_nan(const char *file, int line, const char *expr, double a, int want_nan);
void tf_assert_close_f64(const char *file, int line, const char *ae, const char *ee, double a, double e, int precision);
void tf_assert_cmp_f64(const char *file, int line, const char *ae, const char *ee, double a, double e, int op);
void tf_assert_eq_str(const char *file, int line, const char *ae, const char *ee, const char *a, const char *e,
                      int want_eq);
void tf_assert_contains_str(const char *file, int line, const char *he, const char *ne, const char *haystack,
                            const char *needle, int want_contains);
void tf_assert_eq_bytes(const char *file, int line, const char *ae, const char *ee, const void *a, size_t alen,
                        const void *e, size_t elen);
void tf_assert_deep_eq(const char *file, int line, const char *ae, const char *ee, const tf_value_t *a,
                       const tf_value_t *e, int want_eq);
void tf_assert_contains_val(const char *file, int line, const char *le, const char *ie, const tf_value_t *list,
                            const tf_value_t *item, int want_contains);
void tf_assert_error_is(const char *file, int line, const char *raised, const char *expected_id);
void tf_assert_panics(const char *file, int line, const char *expr, void (*fn)(tf_ctx_t *, void *), void *user,
                      int want_panic);

enum {
    TF_CMP_EQ = 0,
    TF_CMP_NE = 1,
    TF_CMP_GT = 2,
    TF_CMP_GE = 3,
    TF_CMP_LT = 4,
    TF_CMP_LE = 5
};

#define TF_EXPECT_TRUE(cond) tf_assert_bool(__FILE__, __LINE__, #cond, (cond) ? 1 : 0, 1)
#define TF_EXPECT_FALSE(cond) tf_assert_bool(__FILE__, __LINE__, #cond, (cond) ? 1 : 0, 0)

#define TF_EXPECT_NULL(ptr) tf_assert_null(__FILE__, __LINE__, #ptr, (const void *)(ptr), 1)
#define TF_EXPECT_NOT_NULL(ptr) tf_assert_null(__FILE__, __LINE__, #ptr, (const void *)(ptr), 0)

#define TF_EXPECT_EQ_INT(a, e) tf_assert_cmp_i64(__FILE__, __LINE__, #a, #e, (int64_t)(a), (int64_t)(e), TF_CMP_EQ)
#define TF_EXPECT_NE_INT(a, e) tf_assert_cmp_i64(__FILE__, __LINE__, #a, #e, (int64_t)(a), (int64_t)(e), TF_CMP_NE)
#define TF_EXPECT_GT_INT(a, e) tf_assert_cmp_i64(__FILE__, __LINE__, #a, #e, (int64_t)(a), (int64_t)(e), TF_CMP_GT)
#define TF_EXPECT_GE_INT(a, e) tf_assert_cmp_i64(__FILE__, __LINE__, #a, #e, (int64_t)(a), (int64_t)(e), TF_CMP_GE)
#define TF_EXPECT_LT_INT(a, e) tf_assert_cmp_i64(__FILE__, __LINE__, #a, #e, (int64_t)(a), (int64_t)(e), TF_CMP_LT)
#define TF_EXPECT_LE_INT(a, e) tf_assert_cmp_i64(__FILE__, __LINE__, #a, #e, (int64_t)(a), (int64_t)(e), TF_CMP_LE)

#define TF_EXPECT_EQ_UINT(a, e) tf_assert_cmp_u64(__FILE__, __LINE__, #a, #e, (uint64_t)(a), (uint64_t)(e), TF_CMP_EQ)
#define TF_EXPECT_NE_UINT(a, e) tf_assert_cmp_u64(__FILE__, __LINE__, #a, #e, (uint64_t)(a), (uint64_t)(e), TF_CMP_NE)
#define TF_EXPECT_LEN(a, e) tf_assert_cmp_u64(__FILE__, __LINE__, #a, #e, (uint64_t)(a), (uint64_t)(e), TF_CMP_EQ)

#define TF_EXPECT_EQ_F64_EXACT(a, e) tf_assert_eq_f64_exact(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), 1)
#define TF_EXPECT_NE_F64_EXACT(a, e) tf_assert_eq_f64_exact(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), 0)
#define TF_EXPECT_NAN(a) tf_assert_nan(__FILE__, __LINE__, #a, (double)(a), 1)
#define TF_EXPECT_NOT_NAN(a) tf_assert_nan(__FILE__, __LINE__, #a, (double)(a), 0)
#define TF_EXPECT_CLOSE_F64(a, e, prec) tf_assert_close_f64(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), (prec))
#define TF_EXPECT_GT_F64(a, e) tf_assert_cmp_f64(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), TF_CMP_GT)
#define TF_EXPECT_GE_F64(a, e) tf_assert_cmp_f64(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), TF_CMP_GE)
#define TF_EXPECT_LT_F64(a, e) tf_assert_cmp_f64(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), TF_CMP_LT)
#define TF_EXPECT_LE_F64(a, e) tf_assert_cmp_f64(__FILE__, __LINE__, #a, #e, (double)(a), (double)(e), TF_CMP_LE)

#define TF_EXPECT_EQ_STR(a, e) tf_assert_eq_str(__FILE__, __LINE__, #a, #e, (a), (e), 1)
#define TF_EXPECT_NE_STR(a, e) tf_assert_eq_str(__FILE__, __LINE__, #a, #e, (a), (e), 0)
#define TF_EXPECT_CONTAINS_STR(h, n) tf_assert_contains_str(__FILE__, __LINE__, #h, #n, (h), (n), 1)
#define TF_EXPECT_NOT_CONTAINS_STR(h, n) tf_assert_contains_str(__FILE__, __LINE__, #h, #n, (h), (n), 0)

#define TF_EXPECT_EQ_BYTES(a, al, e, el)                                                                              \
    tf_assert_eq_bytes(__FILE__, __LINE__, #a, #e, (a), (size_t)(al), (e), (size_t)(el))

#define TF_EXPECT_DEEP_EQ(a, e) tf_assert_deep_eq(__FILE__, __LINE__, #a, #e, (a), (e), 1)
#define TF_EXPECT_NOT_DEEP_EQ(a, e) tf_assert_deep_eq(__FILE__, __LINE__, #a, #e, (a), (e), 0)
#define TF_EXPECT_CONTAINS_VAL(l, i) tf_assert_contains_val(__FILE__, __LINE__, #l, #i, (l), (i), 1)
#define TF_EXPECT_NOT_CONTAINS_VAL(l, i) tf_assert_contains_val(__FILE__, __LINE__, #l, #i, (l), (i), 0)

#define TF_EXPECT_ERROR_IS(raised, expected_id) tf_assert_error_is(__FILE__, __LINE__, (raised), (expected_id))
#define TF_EXPECT_PANICS(fn, user) tf_assert_panics(__FILE__, __LINE__, #fn, (fn), (user), 1)
#define TF_EXPECT_NO_PANIC(fn, user) tf_assert_panics(__FILE__, __LINE__, #fn, (fn), (user), 0)

#endif /* TF_ASSERT_H */

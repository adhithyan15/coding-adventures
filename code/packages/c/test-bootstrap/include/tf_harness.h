/*
 * tf_harness.h -- Level 0 runner, CLI parser, setjmp/longjmp containment, and TAP v14 (TF01 §5, §6).
 */
#ifndef TF_HARNESS_H
#define TF_HARNESS_H

#include <setjmp.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#include "tf_types.h"

#define TF_LANE "c"
#define TF_USAGE_EXIT 2

typedef enum tf_jmp_reason {
    TF_JMP_NONE = 0,
    TF_JMP_PANIC = 1,
    TF_JMP_ASSERT = 2
} tf_jmp_reason_t;

typedef struct tf_options {
    uint64_t seed;
    bool sabotage;
    const char *lane; /* NULL or empty defaults to TF_LANE ("c") */
} tf_options_t;

tf_options_t tf_options_default(void);

/*
 * Parse CLI arguments (`argv[0]` is skipped).
 * Accepts `--seed <decimal u64>`, `--sabotage always-pass`, `--nocapture`.
 * Returns 0 on success, -1 on usage error (message written to `err`).
 */
int tf_parse_args(int argc, const char *const *argv, tf_options_t *out, char *err, size_t errcap);

/* ---- Output sink abstraction (FILE*, memory buffer, or custom) ---------- */

typedef struct tf_sink {
    int (*write_fn)(void *user, const char *data, size_t len);
    int (*flush_fn)(void *user);
    void *user;
} tf_sink_t;

tf_sink_t tf_sink_file(FILE *f);

typedef struct tf_mem_sink {
    char *data;
    size_t len;
    size_t cap;
    int fail_writes; /* test seam: when nonzero, writes fail */
} tf_mem_sink_t;

void tf_mem_sink_init(tf_mem_sink_t *ms);
void tf_mem_sink_free(tf_mem_sink_t *ms);
tf_sink_t tf_sink_mem(tf_mem_sink_t *ms);

/* Format `text[0..len)` as a YAML double-quoted scalar. Caller frees with `free()`. */
char *tf_yaml_quote(const char *text, size_t len);

/* ---- Execution context, defer stack, and suite -------------------------- */

typedef void (*tf_defer_fn)(void *ptr);

typedef struct tf_defer_entry {
    tf_defer_fn fn;
    void *ptr;
} tf_defer_entry_t;

typedef struct tf_ctx {
    uint64_t seed;
    bool sabotage;
    const tf_sink_t *err_out;
    jmp_buf *jmp_env;
    const char *assert_failure_id;
    char *assert_message;
    tf_defer_entry_t *defers;
    size_t defer_count;
    size_t defer_cap;
} tf_ctx_t;

/* Verdict wrappers honoring `--sabotage always-pass`. */
tf_verdict_t tf_ctx_deep_equal(const tf_ctx_t *ctx, const tf_value_t *actual, const tf_value_t *expected);
tf_verdict_t tf_ctx_error_is(const tf_ctx_t *ctx, const char *raised, const char *expected_id);

/* Register a LIFO cleanup callback executed when the test returns or unwinds. */
int tf_ctx_defer(tf_ctx_t *ctx, tf_defer_fn fn, void *ptr);

/* Abort the current test cleanly via longjmp with failure_id `"panic"`. */
void tf_ctx_panic(tf_ctx_t *ctx, const char *detail);

/* Return the currently executing context (NULL outside tf_suite_run). */
tf_ctx_t *tf_current_ctx(void);

typedef tf_verdict_t (*tf_test_fn)(tf_ctx_t *ctx, void *user);

typedef struct tf_test_entry {
    char *id;
    tf_test_fn fn;
    void *user;
} tf_test_entry_t;

typedef struct tf_suite {
    tf_test_entry_t *tests;
    size_t test_count;
    size_t test_cap;
    char **problems;
    size_t problem_count;
    size_t problem_cap;
    const char *lane; /* Optional override when options.lane is NULL */
} tf_suite_t;

void tf_suite_init(tf_suite_t *suite);
void tf_suite_free(tf_suite_t *suite);
void tf_suite_set_lane(tf_suite_t *suite, const char *lane);
int tf_suite_add(tf_suite_t *suite, const char *id, tf_test_fn fn, void *user);

typedef struct tf_outcome {
    char *id;
    tf_verdict_t verdict;
} tf_outcome_t;

typedef struct tf_summary {
    size_t total;
    size_t passed;
    size_t failed;
    bool bailed;
    int exit_code;
    tf_outcome_t *outcomes;
    size_t outcome_count;
} tf_summary_t;

void tf_summary_init(tf_summary_t *summary);
void tf_summary_free(tf_summary_t *summary);

/*
 * Run all tests in `suite` in deterministic shuffled order, emitting TAP v14
 * to `out`. `err_out` may be NULL. Returns summary.exit_code (0 or 1).
 */
int tf_suite_run(const tf_suite_t *suite, const tf_options_t *options, const tf_sink_t *out, const tf_sink_t *err_out,
                 tf_summary_t *out_summary);

/*
 * Parse CLI arguments and run `suite`, writing TAP to `out` and diagnostics to
 * `err_out`. Returns 0 (all passed), 1 (failure / bail-out / I/O error), or 2 (usage error).
 */
int tf_run_main(const tf_suite_t *suite, int argc, const char *const *argv, FILE *out, FILE *err_out);

#endif /* TF_HARNESS_H */

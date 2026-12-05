/*
 * tf_harness.c -- Level 0 runner, CLI parser, setjmp/longjmp containment, and TAP v14 (TF01 §5, §6).
 */
#include "tf_harness.h"
#include "tf_internal.h"
#include "tf_prng.h"
#include "tf_verdict.h"

#include <stdlib.h>
#include <string.h>

static tf_ctx_t *g_active_ctx = NULL;

tf_ctx_t *tf_current_ctx(void)
{
    return g_active_ctx;
}

tf_options_t tf_options_default(void)
{
    tf_options_t opts;
    opts.seed = 0;
    opts.sabotage = false;
    opts.lane = NULL;
    return opts;
}

static int parse_decimal_u64(const char *s, uint64_t *out)
{
    uint64_t val = 0;
    size_t i;
    if (s == NULL || s[0] == '\0') {
        return -1;
    }
    for (i = 0; s[i] != '\0'; i++) {
        uint64_t d;
        if (s[i] < '0' || s[i] > '9') {
            return -1;
        }
        d = (uint64_t)(s[i] - '0');
        if (val > (UINT64_MAX - d) / 10u) {
            return -1;
        }
        val = val * 10u + d;
    }
    *out = val;
    return 0;
}

int tf_parse_args(int argc, const char *const *argv, tf_options_t *out, char *err, size_t errcap)
{
    int i;
    if (out == NULL) {
        return -1;
    }
    *out = tf_options_default();
    if (err != NULL && errcap > 0) {
        err[0] = '\0';
    }
    for (i = 1; i < argc; i++) {
        const char *arg = argv[i];
        if (arg == NULL) {
            if (err != NULL && errcap > 0) {
                (void)snprintf(err, errcap, "null argument at index %d", i);
            }
            return -1;
        }
        if (strcmp(arg, "--seed") == 0) {
            i++;
            if (i >= argc || argv[i] == NULL) {
                if (err != NULL && errcap > 0) {
                    (void)snprintf(err, errcap, "--seed needs a decimal u64 value");
                }
                return -1;
            }
            if (parse_decimal_u64(argv[i], &out->seed) != 0) {
                if (err != NULL && errcap > 0) {
                    (void)snprintf(err, errcap, "--seed needs a valid decimal u64, got \"%s\"", argv[i]);
                }
                return -1;
            }
        } else if (strcmp(arg, "--sabotage") == 0) {
            i++;
            if (i >= argc || argv[i] == NULL || strcmp(argv[i], "always-pass") != 0) {
                if (err != NULL && errcap > 0) {
                    (void)snprintf(err, errcap, "--sabotage needs mode always-pass");
                }
                return -1;
            }
            out->sabotage = true;
        } else if (strcmp(arg, "--nocapture") == 0) {
            /* Accepted and ignored per TF01 §5.3. */
        } else {
            if (err != NULL && errcap > 0) {
                (void)snprintf(err, errcap, "unknown argument \"%s\"", arg);
            }
            return -1;
        }
    }
    return 0;
}

/* ---- Sinks -------------------------------------------------------------- */

static int file_sink_write(void *user, const char *data, size_t len)
{
    FILE *f = (FILE *)user;
    if (f == NULL) {
        return -1;
    }
    if (len > 0 && fwrite(data, 1, len, f) != len) {
        return -1;
    }
    return ferror(f) ? -1 : 0;
}

static int file_sink_flush(void *user)
{
    FILE *f = (FILE *)user;
    if (f == NULL) {
        return -1;
    }
    if (fflush(f) != 0 || ferror(f)) {
        return -1;
    }
    return 0;
}

tf_sink_t tf_sink_file(FILE *f)
{
    tf_sink_t s;
    s.write_fn = file_sink_write;
    s.flush_fn = file_sink_flush;
    s.user = f;
    return s;
}

void tf_mem_sink_init(tf_mem_sink_t *ms)
{
    ms->data = NULL;
    ms->len = 0;
    ms->cap = 0;
    ms->fail_writes = 0;
}

void tf_mem_sink_free(tf_mem_sink_t *ms)
{
    tf_free(ms->data);
    tf_mem_sink_init(ms);
}

static int mem_sink_write(void *user, const char *data, size_t len)
{
    tf_mem_sink_t *ms = (tf_mem_sink_t *)user;
    tf_strbuf_t sb;
    if (ms == NULL || ms->fail_writes) {
        return -1;
    }
    sb.data = ms->data;
    sb.len = ms->len;
    sb.cap = ms->cap;
    if (tf_sb_append_n(&sb, data, len) != 0) {
        ms->data = sb.data;
        ms->len = sb.len;
        ms->cap = sb.cap;
        return -1;
    }
    ms->data = sb.data;
    ms->len = sb.len;
    ms->cap = sb.cap;
    return 0;
}

static int mem_sink_flush(void *user)
{
    tf_mem_sink_t *ms = (tf_mem_sink_t *)user;
    if (ms == NULL || ms->fail_writes) {
        return -1;
    }
    return 0;
}

tf_sink_t tf_sink_mem(tf_mem_sink_t *ms)
{
    tf_sink_t s;
    s.write_fn = mem_sink_write;
    s.flush_fn = mem_sink_flush;
    s.user = ms;
    return s;
}

static int sink_write(const tf_sink_t *s, const char *data, size_t len)
{
    if (s == NULL || s->write_fn == NULL) {
        return -1;
    }
    return s->write_fn(s->user, data, len);
}

static int sink_write_cstr(const tf_sink_t *s, const char *str)
{
    return sink_write(s, str, strlen(str));
}

static int sink_flush(const tf_sink_t *s)
{
    if (s == NULL) {
        return -1;
    }
    if (s->flush_fn == NULL) {
        return 0;
    }
    return s->flush_fn(s->user);
}

/* ---- YAML double-quoted scalar escaping --------------------------------- */

static uint32_t decode_utf8_cp(const unsigned char *s, size_t step)
{
    if (step == 1) {
        return (uint32_t)s[0];
    }
    if (step == 2) {
        return ((uint32_t)(s[0] & 0x1fu) << 6) | (uint32_t)(s[1] & 0x3fu);
    }
    if (step == 3) {
        return ((uint32_t)(s[0] & 0x0fu) << 12) | ((uint32_t)(s[1] & 0x3fu) << 6) | (uint32_t)(s[2] & 0x3fu);
    }
    return ((uint32_t)(s[0] & 0x07u) << 18) | ((uint32_t)(s[1] & 0x3fu) << 12) |
           ((uint32_t)(s[2] & 0x3fu) << 6) | (uint32_t)(s[3] & 0x3fu);
}

char *tf_yaml_quote(const char *text, size_t len)
{
    tf_strbuf_t sb;
    size_t i = 0;
    const unsigned char *u = (const unsigned char *)text;
    tf_sb_init(&sb);
    if (tf_sb_append_char(&sb, '"') != 0) {
        tf_sb_free(&sb);
        return NULL;
    }
    while (i < len) {
        size_t step = tf_utf8_char_len(u + i, len - i);
        if (step == 0) {
            if (tf_sb_appendf(&sb, "\\u%04x", (unsigned)u[i]) != 0) {
                tf_sb_free(&sb);
                return NULL;
            }
            i += 1;
            continue;
        }
        {
            uint32_t cp = decode_utf8_cp(u + i, step);
            int rc = 0;
            if (cp == 0x22u) {
                rc = tf_sb_append_cstr(&sb, "\\\"");
            } else if (cp == 0x5cu) {
                rc = tf_sb_append_cstr(&sb, "\\\\");
            } else if (cp == 0x0au) {
                rc = tf_sb_append_cstr(&sb, "\\n");
            } else if (cp == 0x09u) {
                rc = tf_sb_append_cstr(&sb, "\\t");
            } else if (cp == 0x0du) {
                rc = tf_sb_append_cstr(&sb, "\\r");
            } else if (cp <= 0x1fu || (cp >= 0x7fu && cp <= 0x9fu) || cp == 0x2028u || cp == 0x2029u ||
                       cp == 0xfeffu) {
                rc = tf_sb_appendf(&sb, "\\u%04x", (unsigned)cp);
            } else {
                rc = tf_sb_append_n(&sb, text + i, step);
            }
            if (rc != 0) {
                tf_sb_free(&sb);
                return NULL;
            }
            i += step;
        }
    }
    if (tf_sb_append_char(&sb, '"') != 0) {
        tf_sb_free(&sb);
        return NULL;
    }
    return tf_sb_take(&sb, NULL);
}

/* ---- Ctx operations ----------------------------------------------------- */

tf_verdict_t tf_ctx_deep_equal(const tf_ctx_t *ctx, const tf_value_t *actual, const tf_value_t *expected)
{
    if (ctx != NULL && ctx->sabotage) {
        return tf_verdict_pass();
    }
    return tf_deep_equal(actual, expected);
}

tf_verdict_t tf_ctx_error_is(const tf_ctx_t *ctx, const char *raised, const char *expected_id)
{
    if (ctx != NULL && ctx->sabotage) {
        return tf_verdict_pass();
    }
    return tf_error_is(raised, expected_id);
}

int tf_ctx_defer(tf_ctx_t *ctx, tf_defer_fn fn, void *ptr)
{
    if (ctx == NULL || fn == NULL) {
        return -1;
    }
    if (ctx->defer_count == ctx->defer_cap) {
        size_t ncap = ctx->defer_cap == 0 ? 4 : ctx->defer_cap * 2;
        tf_defer_entry_t *nd = (tf_defer_entry_t *)tf_realloc(ctx->defers, ncap, sizeof *nd);
        if (nd == NULL) {
            return -1;
        }
        ctx->defers = nd;
        ctx->defer_cap = ncap;
    }
    ctx->defers[ctx->defer_count].fn = fn;
    ctx->defers[ctx->defer_count].ptr = ptr;
    ctx->defer_count++;
    return 0;
}

static void run_defers(tf_ctx_t *ctx)
{
    while (ctx->defer_count > 0) {
        tf_defer_entry_t e = ctx->defers[--ctx->defer_count];
        e.fn(e.ptr);
    }
    tf_free(ctx->defers);
    ctx->defers = NULL;
    ctx->defer_cap = 0;
}

void tf_ctx_panic(tf_ctx_t *ctx, const char *detail)
{
    if (ctx != NULL && ctx->err_out != NULL && detail != NULL) {
        (void)sink_write_cstr(ctx->err_out, detail);
        (void)sink_write_cstr(ctx->err_out, "\n");
    }
    if (ctx != NULL && ctx->jmp_env != NULL) {
        longjmp(*ctx->jmp_env, TF_JMP_PANIC);
    }
}

/* ---- Suite registration ------------------------------------------------- */

void tf_suite_init(tf_suite_t *suite)
{
    memset(suite, 0, sizeof *suite);
}

void tf_suite_set_lane(tf_suite_t *suite, const char *lane)
{
    if (suite != NULL) {
        suite->lane = lane;
    }
}

void tf_suite_free(tf_suite_t *suite)
{
    size_t i;
    if (suite == NULL) {
        return;
    }
    for (i = 0; i < suite->test_count; i++) {
        tf_free(suite->tests[i].id);
    }
    tf_free(suite->tests);
    for (i = 0; i < suite->problem_count; i++) {
        tf_free(suite->problems[i]);
    }
    tf_free(suite->problems);
    tf_suite_init(suite);
}

static bool valid_test_id(const char *id)
{
    size_t i;
    if (id == NULL || id[0] == '\0') {
        return false;
    }
    for (i = 0; id[i] != '\0'; i++) {
        unsigned char ch = (unsigned char)id[i];
        if (!((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') ||
              ch == '.' || ch == '_' || ch == '/' || ch == '-')) {
            return false;
        }
    }
    return true;
}

static int record_problem(tf_suite_t *suite, const char *msg)
{
    if (suite->problem_count == suite->problem_cap) {
        size_t ncap = suite->problem_cap == 0 ? 4 : suite->problem_cap * 2;
        char **np = (char **)tf_realloc(suite->problems, ncap, sizeof *np);
        if (np == NULL) {
            return -1;
        }
        suite->problems = np;
        suite->problem_cap = ncap;
    }
    suite->problems[suite->problem_count] = tf_strdup_n(msg, strlen(msg));
    if (suite->problems[suite->problem_count] == NULL) {
        return -1;
    }
    suite->problem_count++;
    return 0;
}

int tf_suite_add(tf_suite_t *suite, const char *id, tf_test_fn fn, void *user)
{
    size_t i;
    char buf[256];
    if (suite == NULL || fn == NULL) {
        return -1;
    }
    if (!valid_test_id(id)) {
        (void)snprintf(buf, sizeof buf, "invalid test id \"%s\"", id != NULL ? id : "");
        return record_problem(suite, buf);
    }
    for (i = 0; i < suite->test_count; i++) {
        if (strcmp(suite->tests[i].id, id) == 0) {
            (void)snprintf(buf, sizeof buf, "duplicate test id \"%s\"", id);
            return record_problem(suite, buf);
        }
    }
    if (suite->test_count == suite->test_cap) {
        size_t ncap = suite->test_cap == 0 ? 16 : suite->test_cap * 2;
        tf_test_entry_t *nt = (tf_test_entry_t *)tf_realloc(suite->tests, ncap, sizeof *nt);
        if (nt == NULL) {
            return -1;
        }
        suite->tests = nt;
        suite->test_cap = ncap;
    }
    suite->tests[suite->test_count].id = tf_strdup_n(id, strlen(id));
    if (suite->tests[suite->test_count].id == NULL) {
        return -1;
    }
    suite->tests[suite->test_count].fn = fn;
    suite->tests[suite->test_count].user = user;
    suite->test_count++;
    return 0;
}

/* ---- Summary ------------------------------------------------------------ */

void tf_summary_init(tf_summary_t *summary)
{
    memset(summary, 0, sizeof *summary);
}

void tf_summary_free(tf_summary_t *summary)
{
    size_t i;
    if (summary == NULL) {
        return;
    }
    for (i = 0; i < summary->outcome_count; i++) {
        tf_free(summary->outcomes[i].id);
        tf_verdict_free(&summary->outcomes[i].verdict);
    }
    tf_free(summary->outcomes);
    tf_summary_init(summary);
}

/* ---- Runner ------------------------------------------------------------- */

static tf_verdict_t run_one_test(const tf_test_entry_t *entry, tf_ctx_t *ctx)
{
    tf_verdict_t verdict;
    jmp_buf env;
    int jmp_rc;
    tf_ctx_t *prev = g_active_ctx;
    g_active_ctx = ctx;
    ctx->jmp_env = &env;
    jmp_rc = setjmp(env);
    if (jmp_rc == 0) {
        verdict = entry->fn(ctx, entry->user);
    } else if (jmp_rc == TF_JMP_ASSERT) {
        verdict = tf_verdict_fail(ctx->assert_failure_id != NULL ? ctx->assert_failure_id : TF_FAIL_NOT_DEEP_EQUAL,
                                  ctx->assert_message != NULL ? ctx->assert_message : "assertion failed");
    } else {
        verdict = tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked");
    }
    ctx->jmp_env = NULL;
    g_active_ctx = prev;
    run_defers(ctx);
    tf_free(ctx->assert_message);
    ctx->assert_message = NULL;
    ctx->assert_failure_id = NULL;
    return verdict;
}

static const tf_test_entry_t *find_test(const tf_suite_t *suite, const char *id)
{
    size_t i;
    for (i = 0; i < suite->test_count; i++) {
        if (strcmp(suite->tests[i].id, id) == 0) {
            return &suite->tests[i];
        }
    }
    return NULL;
}

int tf_suite_run(const tf_suite_t *suite, const tf_options_t *options, const tf_sink_t *out, const tf_sink_t *err_out,
                 tf_summary_t *out_summary)
{
    tf_options_t opts = options != NULL ? *options : tf_options_default();
    tf_summary_t sum;
    char header[128];
    const char **id_ptrs = NULL;
    char **order = NULL;
    size_t i;

    tf_summary_init(&sum);
    if (suite == NULL || out == NULL) {
        sum.exit_code = 1;
        if (out_summary != NULL) {
            *out_summary = sum;
        }
        return 1;
    }
    sum.total = suite->test_count;

    {
        const char *lane = TF_LANE;
        if (opts.lane != NULL && opts.lane[0] != '\0') {
            lane = opts.lane;
        } else if (suite->lane != NULL && suite->lane[0] != '\0') {
            lane = suite->lane;
        }
        (void)snprintf(header, sizeof header, "TAP version 14\n# tf-lane: %s\n# tf-seed: %llu\n", lane,
                       (unsigned long long)opts.seed);
    }
    if (sink_write_cstr(out, header) != 0) {
        sum.exit_code = 1;
        goto done;
    }

    if (suite->problem_count > 0) {
        tf_strbuf_t bail;
        tf_sb_init(&bail);
        if (tf_sb_append_cstr(&bail, "Bail out! ") != 0) {
            tf_sb_free(&bail);
            sum.exit_code = 1;
            goto done;
        }
        for (i = 0; i < suite->problem_count; i++) {
            if (i > 0 && tf_sb_append_cstr(&bail, "; ") != 0) {
                tf_sb_free(&bail);
                sum.exit_code = 1;
                goto done;
            }
            if (tf_sb_append_cstr(&bail, suite->problems[i]) != 0) {
                tf_sb_free(&bail);
                sum.exit_code = 1;
                goto done;
            }
        }
        if (tf_sb_append_char(&bail, '\n') != 0 || sink_write(out, bail.data, bail.len) != 0) {
            tf_sb_free(&bail);
            sum.exit_code = 1;
            goto done;
        }
        tf_sb_free(&bail);
        (void)sink_flush(out);
        sum.bailed = true;
        sum.exit_code = 1;
        goto done;
    }

    if (suite->test_count > 0) {
        id_ptrs = (const char **)tf_malloc(suite->test_count, sizeof *id_ptrs);
        if (id_ptrs == NULL) {
            sum.exit_code = 1;
            goto done;
        }
        for (i = 0; i < suite->test_count; i++) {
            id_ptrs[i] = suite->tests[i].id;
        }
        if (tf_shuffle_order(opts.seed, id_ptrs, suite->test_count, &order) != 0) {
            tf_free((void *)id_ptrs);
            sum.exit_code = 1;
            goto done;
        }
        tf_free((void *)id_ptrs);

        sum.outcomes = (tf_outcome_t *)tf_calloc(suite->test_count, sizeof *sum.outcomes);
        if (sum.outcomes == NULL) {
            tf_shuffle_free(order, suite->test_count);
            sum.exit_code = 1;
            goto done;
        }
    }

    {
        char plan[64];
        (void)snprintf(plan, sizeof plan, "1..%lu\n", (unsigned long)suite->test_count);
        if (sink_write_cstr(out, plan) != 0 || sink_flush(out) != 0) {
            tf_shuffle_free(order, suite->test_count);
            sum.exit_code = 1;
            goto done;
        }
    }

    for (i = 0; i < suite->test_count; i++) {
        const char *id = order[i];
        const tf_test_entry_t *entry = find_test(suite, id);
        tf_ctx_t ctx;
        tf_verdict_t verdict;
        unsigned long num = (unsigned long)(i + 1);

        memset(&ctx, 0, sizeof ctx);
        ctx.seed = tf_sub_seed(opts.seed, id);
        ctx.sabotage = opts.sabotage;
        ctx.err_out = err_out;

        verdict = run_one_test(entry, &ctx);

        if (!verdict.passed && !tf_is_registered_failure_id(verdict.failure_id)) {
            tf_verdict_free(&verdict);
            if (sink_write_cstr(out, "Bail out! invalid failure id\n") != 0) {
                sum.exit_code = 1;
                break;
            }
            (void)sink_flush(out);
            sum.bailed = true;
            sum.exit_code = 1;
            break;
        }

        if (verdict.passed) {
            char line_buf[32];
            sum.passed++;
            if (snprintf(line_buf, sizeof line_buf, "ok %lu - ", num) < 0 ||
                sink_write_cstr(out, line_buf) != 0 ||
                sink_write_cstr(out, id) != 0 ||
                sink_write_cstr(out, "\n") != 0) {
                tf_verdict_free(&verdict);
                sum.exit_code = 1;
                break;
            }
        } else {
            char line_buf[32];
            const char *msg = verdict.message != NULL ? verdict.message : "";
            char *q_fid = tf_yaml_quote(verdict.failure_id, strlen(verdict.failure_id));
            char *q_msg = tf_yaml_quote(msg, strlen(msg));
            int werr = 0;
            sum.failed++;
            if (q_fid == NULL || q_msg == NULL) {
                tf_free(q_fid);
                tf_free(q_msg);
                tf_verdict_free(&verdict);
                sum.exit_code = 1;
                break;
            }
            if (snprintf(line_buf, sizeof line_buf, "not ok %lu - ", num) < 0 ||
                sink_write_cstr(out, line_buf) != 0 ||
                sink_write_cstr(out, id) != 0 ||
                sink_write_cstr(out, "\n  ---\n  failure_id: ") != 0 ||
                sink_write_cstr(out, q_fid) != 0 ||
                sink_write_cstr(out, "\n  message: ") != 0 ||
                sink_write_cstr(out, q_msg) != 0 ||
                sink_write_cstr(out, "\n  ...\n") != 0) {
                werr = 1;
            }
            tf_free(q_fid);
            tf_free(q_msg);
            if (werr) {
                tf_verdict_free(&verdict);
                sum.exit_code = 1;
                break;
            }
        }

        if (out_summary != NULL) {
            sum.outcomes[sum.outcome_count].id = tf_strdup_n(id, strlen(id));
            sum.outcomes[sum.outcome_count].verdict = verdict;
            sum.outcome_count++;
        } else {
            tf_verdict_free(&verdict);
        }
    }

    tf_shuffle_free(order, suite->test_count);

    if (sink_flush(out) != 0) {
        sum.exit_code = 1;
    } else if (!sum.bailed && sum.failed == 0 && sum.exit_code == 0) {
        sum.exit_code = 0;
    } else {
        sum.exit_code = 1;
    }

done:
    if (out_summary != NULL) {
        *out_summary = sum;
        return sum.exit_code;
    } else {
        int code = sum.exit_code;
        tf_summary_free(&sum);
        return code;
    }
}

int tf_run_main(const tf_suite_t *suite, int argc, const char *const *argv, FILE *out, FILE *err_out)
{
    tf_options_t opts;
    char err[256];
    tf_sink_t out_sink;
    tf_sink_t err_sink;
    int rc;

    if (tf_parse_args(argc, argv, &opts, err, sizeof err) != 0) {
        if (err_out != NULL) {
            (void)fprintf(err_out, "usage error: %s\n", err);
            (void)fflush(err_out);
        }
        return TF_USAGE_EXIT;
    }
    out_sink = tf_sink_file(out);
    err_sink = tf_sink_file(err_out);
    rc = tf_suite_run(suite, &opts, &out_sink, err_out != NULL ? &err_sink : NULL, NULL);
    return rc;
}

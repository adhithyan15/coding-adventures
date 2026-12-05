/*
 * tf_corpus.c -- Self-corpus evaluator for test-bootstrap-v1/cases.tfv (TF01 §4).
 */
#include "tf_corpus.h"
#include "tf_internal.h"
#include "tf_prng.h"
#include "tf_tfv.h"
#include "tf_verdict.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static tf_verdict_t malformed(const char *msg)
{
    return tf_verdict_fail(TF_FAIL_CORPUS_MALFORMED, msg);
}

static tf_verdict_t mismatch(const char *msg)
{
    return tf_verdict_fail(TF_FAIL_CORPUS_MISMATCH, msg);
}

static const tf_value_t *req_field(const tf_record_t *rec, const char *name, tf_verdict_t *err_out)
{
    const tf_value_t *v = tf_record_get(rec, name);
    if (v == NULL) {
        char buf[128];
        (void)snprintf(buf, sizeof buf, "missing field \"%s\"", name);
        *err_out = malformed(buf);
    }
    return v;
}

static const tf_value_t *req_kind(const tf_record_t *rec, const char *name, tf_value_kind_t kind, tf_verdict_t *err_out)
{
    const tf_value_t *v = req_field(rec, name, err_out);
    if (v == NULL) {
        return NULL;
    }
    if (v->kind != kind) {
        char buf[128];
        (void)snprintf(buf, sizeof buf, "field \"%s\" has unexpected type", name);
        *err_out = malformed(buf);
        return NULL;
    }
    return v;
}

static int req_u64(const tf_record_t *rec, const char *name, uint64_t *out, tf_verdict_t *err_out)
{
    const tf_value_t *v = req_kind(rec, name, TF_VAL_INT, err_out);
    if (v == NULL) {
        return -1;
    }
    if (tf_value_to_u64(v, out) != 0) {
        char buf[128];
        (void)snprintf(buf, sizeof buf, "field \"%s\" out of u64 range", name);
        *err_out = malformed(buf);
        return -1;
    }
    return 0;
}

static tf_verdict_t expect_verdict_field(const tf_record_t *rec, tf_verdict_t got)
{
    tf_verdict_t err = tf_verdict_pass();
    const tf_value_t *want_v = req_kind(rec, "verdict", TF_VAL_TEXT, &err);
    const char *want;
    bool matches = false;
    tf_verdict_t res;

    if (want_v == NULL) {
        tf_verdict_free(&got);
        return err;
    }
    want = want_v->as.text.data;
    if (strcmp(want, "pass") == 0) {
        matches = got.passed != 0;
    } else if (strcmp(want, "fail") == 0) {
        const tf_value_t *fid_v = req_kind(rec, "failure_id", TF_VAL_TEXT, &err);
        if (fid_v == NULL) {
            tf_verdict_free(&got);
            return err;
        }
        matches = (got.passed == 0) && (got.failure_id != NULL) && (strcmp(got.failure_id, fid_v->as.text.data) == 0);
    } else {
        tf_verdict_free(&got);
        return malformed("unknown verdict value");
    }

    if (matches) {
        res = tf_verdict_pass();
    } else {
        char buf[256];
        (void)snprintf(buf, sizeof buf, "corpus expects %s, core returned %s (%s)", want,
                       got.passed ? "pass" : "fail", got.failure_id != NULL ? got.failure_id : "none");
        res = mismatch(buf);
    }
    tf_verdict_free(&got);
    return res;
}

tf_verdict_t tf_check_corpus_record(tf_ctx_t *ctx, const tf_record_t *rec)
{
    tf_verdict_t err = tf_verdict_pass();
    const tf_value_t *op_v;
    const char *op;

    if (rec == NULL) {
        return malformed("null record");
    }
    op_v = req_kind(rec, "op", TF_VAL_TEXT, &err);
    if (op_v == NULL) {
        return err;
    }
    op = op_v->as.text.data;

    if (strcmp(op, "deep_equal") == 0) {
        const tf_value_t *actual = req_field(rec, "actual", &err);
        const tf_value_t *expected;
        if (actual == NULL) {
            return err;
        }
        expected = req_field(rec, "expected", &err);
        if (expected == NULL) {
            return err;
        }
        return expect_verdict_field(rec, tf_ctx_deep_equal(ctx, actual, expected));
    }

    if (strcmp(op, "error_is") == 0) {
        const tf_value_t *raised_v = req_field(rec, "raised", &err);
        const tf_value_t *expected_v;
        const char *raised = NULL;
        if (raised_v == NULL) {
            return err;
        }
        if (raised_v->kind == TF_VAL_NULL) {
            raised = NULL;
        } else if (raised_v->kind == TF_VAL_TEXT) {
            raised = raised_v->as.text.data;
        } else {
            return malformed("raised must be null or text");
        }
        expected_v = req_kind(rec, "expected", TF_VAL_TEXT, &err);
        if (expected_v == NULL) {
            return err;
        }
        return expect_verdict_field(rec, tf_ctx_error_is(ctx, raised, expected_v->as.text.data));
    }

    if (strcmp(op, "failure_id_valid") == 0) {
        const tf_value_t *input_v = req_kind(rec, "input", TF_VAL_TEXT, &err);
        const tf_value_t *valid_v;
        bool actual_valid;
        if (input_v == NULL) {
            return err;
        }
        valid_v = req_kind(rec, "valid", TF_VAL_BOOL, &err);
        if (valid_v == NULL) {
            return err;
        }
        actual_valid = tf_is_registered_failure_id(input_v->as.text.data);
        if (actual_valid == valid_v->as.boolean) {
            return tf_verdict_pass();
        }
        return mismatch("failure_id_valid disagreement");
    }

    if (strcmp(op, "splitmix64") == 0) {
        uint64_t seed = 0;
        const tf_value_t *outs;
        tf_splitmix64_t rng;
        size_t i;
        if (req_u64(rec, "seed", &seed, &err) != 0) {
            return err;
        }
        outs = req_kind(rec, "outputs", TF_VAL_LIST, &err);
        if (outs == NULL) {
            return err;
        }
        tf_splitmix64_init(&rng, seed);
        for (i = 0; i < outs->as.list.len; i++) {
            uint64_t want = 0;
            uint64_t got = tf_splitmix64_next(&rng);
            if (outs->as.list.items[i].kind != TF_VAL_INT ||
                tf_value_to_u64(&outs->as.list.items[i], &want) != 0) {
                return malformed("splitmix64 output item must be u64");
            }
            if (got != want) {
                return mismatch("splitmix64 output mismatch");
            }
        }
        return tf_verdict_pass();
    }

    if (strcmp(op, "fnv1a64") == 0) {
        const tf_value_t *in_v = req_kind(rec, "input", TF_VAL_BYTES, &err);
        uint64_t want = 0;
        uint64_t got;
        if (in_v == NULL) {
            return err;
        }
        if (req_u64(rec, "hash", &want, &err) != 0) {
            return err;
        }
        got = tf_fnv1a64(in_v->as.bytes.data, in_v->as.bytes.len);
        return got == want ? tf_verdict_pass() : mismatch("fnv1a64 hash mismatch");
    }

    if (strcmp(op, "shuffle") == 0) {
        uint64_t seed = 0;
        const tf_value_t *ids_v;
        const tf_value_t *want_v;
        const char **ids = NULL;
        char **got = NULL;
        size_t i;
        bool ok = true;
        if (req_u64(rec, "seed", &seed, &err) != 0) {
            return err;
        }
        ids_v = req_kind(rec, "ids", TF_VAL_LIST, &err);
        if (ids_v == NULL) {
            return err;
        }
        want_v = req_kind(rec, "order", TF_VAL_LIST, &err);
        if (want_v == NULL) {
            return err;
        }
        for (i = 0; i < ids_v->as.list.len; i++) {
            if (ids_v->as.list.items[i].kind != TF_VAL_TEXT) {
                return malformed("shuffle ids item must be text");
            }
        }
        for (i = 0; i < want_v->as.list.len; i++) {
            if (want_v->as.list.items[i].kind != TF_VAL_TEXT) {
                return malformed("shuffle order item must be text");
            }
        }
        if (ids_v->as.list.len > 0) {
            ids = (const char **)tf_malloc(ids_v->as.list.len, sizeof *ids);
            if (ids == NULL) {
                return malformed("out of memory");
            }
            for (i = 0; i < ids_v->as.list.len; i++) {
                ids[i] = ids_v->as.list.items[i].as.text.data;
            }
        }
        if (tf_shuffle_order(seed, ids, ids_v->as.list.len, &got) != 0) {
            tf_free((void *)ids);
            return malformed("shuffle failed");
        }
        tf_free((void *)ids);
        if (ids_v->as.list.len != want_v->as.list.len) {
            ok = false;
        } else {
            for (i = 0; i < want_v->as.list.len; i++) {
                if (strcmp(got[i], want_v->as.list.items[i].as.text.data) != 0) {
                    ok = false;
                    break;
                }
            }
        }
        tf_shuffle_free(got, ids_v->as.list.len);
        return ok ? tf_verdict_pass() : mismatch("shuffle order mismatch");
    }

    if (strcmp(op, "sub_seed") == 0) {
        uint64_t seed = 0;
        const tf_value_t *tid_v;
        uint64_t want = 0;
        uint64_t got;
        if (req_u64(rec, "seed", &seed, &err) != 0) {
            return err;
        }
        tid_v = req_kind(rec, "test_id", TF_VAL_TEXT, &err);
        if (tid_v == NULL) {
            return err;
        }
        if (req_u64(rec, "sub_seed", &want, &err) != 0) {
            return err;
        }
        got = tf_sub_seed(seed, tid_v->as.text.data);
        return got == want ? tf_verdict_pass() : mismatch("sub_seed mismatch");
    }

    if (strcmp(op, "tfv_reject") == 0) {
        const tf_value_t *text_v = req_kind(rec, "text", TF_VAL_TEXT, &err);
        tf_doc_t parsed;
        char perr[128];
        if (text_v == NULL) {
            return err;
        }
        if (tf_tfv_parse(text_v->as.text.data, text_v->as.text.len, &parsed, perr, sizeof perr) == 0) {
            tf_doc_free(&parsed);
            return mismatch("parser accepted a text it must reject");
        }
        return tf_verdict_pass();
    }

    return malformed("unknown corpus op");
}

static tf_verdict_t corpus_test_trampoline(tf_ctx_t *ctx, void *user)
{
    return tf_check_corpus_record(ctx, (const tf_record_t *)user);
}

int tf_build_self_corpus_suite(const tf_doc_t *doc, tf_suite_t *suite)
{
    size_t i;
    if (doc == NULL || suite == NULL) {
        return -1;
    }
    for (i = 0; i < doc->record_count; i++) {
        if (tf_suite_add(suite, doc->records[i].id, corpus_test_trampoline, (void *)&doc->records[i]) != 0) {
            return -1;
        }
    }
    return 0;
}

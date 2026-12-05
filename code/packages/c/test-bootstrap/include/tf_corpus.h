/*
 * tf_corpus.h -- Self-corpus evaluator for test-bootstrap-v1/cases.tfv (TF01 §4).
 */
#ifndef TF_CORPUS_H
#define TF_CORPUS_H

#include "tf_harness.h"
#include "tf_types.h"

/* Evaluate a single parsed self-corpus record under `ctx`. */
tf_verdict_t tf_check_corpus_record(tf_ctx_t *ctx, const tf_record_t *rec);

/* Register every record in `doc` as a test in `suite`. Returns 0 on success, -1 on OOM. */
int tf_build_self_corpus_suite(const tf_doc_t *doc, tf_suite_t *suite);

#endif /* TF_CORPUS_H */

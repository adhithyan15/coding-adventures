/*
 * tf_tfv.h -- TFV v1 strict parser and canonical encoder (TF01 §2, §8.1).
 */
#ifndef TF_TFV_H
#define TF_TFV_H

#include <stddef.h>

#include "tf_types.h"

/*
 * Parse a complete TFV v1 document from `text[0..len)`.
 * Returns 0 on success (caller owns `out`, release with `tf_doc_free`).
 * Returns -1 on syntax, validation, resource-limit, or OOM error, writing a
 * short diagnostic into `err[0..errcap)` if `err != NULL && errcap > 0`, and
 * leaving `out` empty.
 */
int tf_tfv_parse(const char *text, size_t len, tf_doc_t *out, char *err, size_t errcap);

/*
 * Canonical encoders returning a heap-allocated NUL-terminated string (caller
 * frees with `free()`), or NULL on OOM / invalid value. If `out_len != NULL`,
 * stores the byte length excluding the trailing NUL.
 */
char *tf_tfv_encode_value(const tf_value_t *value, size_t *out_len);
char *tf_tfv_encode_record(const tf_record_t *rec, size_t *out_len);
char *tf_tfv_encode_doc(const tf_doc_t *doc, size_t *out_len);

#endif /* TF_TFV_H */

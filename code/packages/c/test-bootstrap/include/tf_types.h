/*
 * tf_types.h -- TFV v1 AST, verdict, and closed 15-ID failure vocabulary (TF01j).
 * ============================================================================
 *
 * This header defines the core data model for the C Level 0 bootstrap harness:
 *
 *   1. `tf_value_t`: tagged union covering all 8 TFV v1 value kinds
 *      (null, bool, arbitrary-precision decimal integer up to 1000 digits,
 *      exact IEEE-754 float64 bit pattern, raw bytes, strict UTF-8 text,
 *      ordered list, ordered map).
 *   2. `tf_record_t` / `tf_doc_t`: parsed TFV records and documents.
 *   3. `tf_verdict_t`: Pass or Fail(failure_id, message).
 *   4. Closed 15-ID failure vocabulary predicate `tf_is_registered_failure_id`.
 *
 * Pure ISO C11/C17, zero third-party dependencies, no link dependency on pbt/fuzz.
 */
#ifndef TF_TYPES_H
#define TF_TYPES_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define TF_TFV_MAX_DEPTH 64
#define TF_TFV_MAX_INT_DIGITS 1000
#define TF_TFV_MAX_BYTES ((size_t)16 << 20)
#define TF_TFV_MAX_TOKENS ((size_t)400000)

/* ---- Closed 15-ID failure vocabulary (TF01 §5.3) ------------------------ */

/* L0 Core & Runner (6 IDs) */
#define TF_FAIL_NOT_DEEP_EQUAL "not-deep-equal"
#define TF_FAIL_NO_ERROR "no-error"
#define TF_FAIL_WRONG_ERROR "wrong-error"
#define TF_FAIL_PANIC "panic"
#define TF_FAIL_CORPUS_MISMATCH "corpus-mismatch"
#define TF_FAIL_CORPUS_MALFORMED "corpus-malformed"

/* L2 Property (VER05, 4 IDs) */
#define TF_FAIL_PROPERTY_COUNTEREXAMPLE "property-counterexample"
#define TF_FAIL_PROPERTY_EXHAUSTED "property-exhausted"
#define TF_FAIL_PROPERTY_TIMEOUT "property-timeout"
#define TF_FAIL_PROPERTY_PANIC "property-panic"

/* L3 Fuzz (VER06, 5 IDs) */
#define TF_FAIL_FUZZ_CRASH "fuzz-crash"
#define TF_FAIL_FUZZ_TIMEOUT "fuzz-timeout"
#define TF_FAIL_FUZZ_OOM "fuzz-oom"
#define TF_FAIL_FUZZ_LEAK "fuzz-leak"
#define TF_FAIL_FUZZ_PANIC "fuzz-panic"

/* Returns true iff `id` is non-NULL and one of the 15 registered failure IDs. */
bool tf_is_registered_failure_id(const char *id);

/* ---- TFV v1 Typed AST --------------------------------------------------- */

typedef enum tf_value_kind {
    TF_VAL_NULL = 0,
    TF_VAL_BOOL,
    TF_VAL_INT,
    TF_VAL_F64,
    TF_VAL_BYTES,
    TF_VAL_TEXT,
    TF_VAL_LIST,
    TF_VAL_MAP
} tf_value_kind_t;

typedef struct tf_value tf_value_t;
typedef struct tf_map_entry tf_map_entry_t;

struct tf_value {
    tf_value_kind_t kind;
    union {
        bool boolean;
        struct {
            char *dec;  /* NUL-terminated canonical decimal ("0", "-42", ...) */
            size_t len; /* byte length excluding NUL */
        } integer;
        uint64_t f64_bits; /* raw IEEE-754 big-endian bit pattern */
        struct {
            uint8_t *data; /* NULL when len == 0 */
            size_t len;
        } bytes;
        struct {
            char *data; /* NUL-terminated strict UTF-8 (may hold inner NUL) */
            size_t len; /* byte length excluding trailing NUL */
        } text;
        struct {
            tf_value_t *items; /* NULL when len == 0 */
            size_t len;
        } list;
        struct {
            tf_map_entry_t *entries; /* NULL when len == 0 */
            size_t len;
        } map;
    } as;
};

struct tf_map_entry {
    tf_value_t key;
    tf_value_t value;
};

typedef struct tf_field {
    char *name;
    size_t name_len;
    tf_value_t value;
} tf_field_t;

typedef struct tf_record {
    char *id;
    size_t id_len;
    tf_field_t *fields;
    size_t field_count;
} tf_record_t;

typedef struct tf_doc {
    tf_record_t *records;
    size_t record_count;
} tf_doc_t;

/* Initialize `out` to null (owns nothing). Safe to call tf_value_free on. */
void tf_value_init_null(tf_value_t *out);
void tf_value_init_bool(tf_value_t *out, bool v);
void tf_value_init_f64_bits(tf_value_t *out, uint64_t bits);
void tf_value_init_f64(tf_value_t *out, double v);

/*
 * Constructors that allocate or validate return 0 on success and -1 on invalid
 * input or out-of-memory (leaving `out` initialized to null).
 */
int tf_value_init_int_str(tf_value_t *out, const char *dec, size_t len);
int tf_value_init_int_i64(tf_value_t *out, int64_t v);
int tf_value_init_int_u64(tf_value_t *out, uint64_t v);
int tf_value_init_bytes(tf_value_t *out, const uint8_t *data, size_t len);
int tf_value_init_text(tf_value_t *out, const char *data, size_t len);
int tf_value_init_list(tf_value_t *out, size_t len);
int tf_value_init_map(tf_value_t *out, size_t len);

/* Deep clone `src` into `dst`. Returns 0 on success, -1 on error/OOM. */
int tf_value_clone(tf_value_t *dst, const tf_value_t *src);

/* Release owned storage recursively and reset `v` to null. */
void tf_value_free(tf_value_t *v);

/* Initialize/free records and documents. */
void tf_record_init(tf_record_t *rec);
void tf_record_free(tf_record_t *rec);
void tf_doc_init(tf_doc_t *doc);
void tf_doc_free(tf_doc_t *doc);

/* Find field by name in `rec`, or NULL if absent. */
const tf_value_t *tf_record_get(const tf_record_t *rec, const char *field_name);

/* Convert a TF_VAL_INT to uint64_t if non-negative and <= UINT64_MAX; returns 0 on success, -1 otherwise. */
int tf_value_to_u64(const tf_value_t *v, uint64_t *out);

/* ---- Verdict Type (TF01 §3) --------------------------------------------- */

typedef struct tf_verdict {
    int passed;             /* 1 = Pass, 0 = Fail */
    const char *failure_id; /* NULL when passed */
    const char *message;    /* NULL or diagnostic text when failed */
    char *owned_id;         /* internal heap buffer freed by tf_verdict_free */
    char *owned_msg;        /* internal heap buffer freed by tf_verdict_free */
} tf_verdict_t;

tf_verdict_t tf_verdict_pass(void);
tf_verdict_t tf_verdict_fail(const char *failure_id, const char *message);
tf_verdict_t tf_verdict_fail_unowned(const char *failure_id, const char *message);
void tf_verdict_free(tf_verdict_t *v);

#endif /* TF_TYPES_H */

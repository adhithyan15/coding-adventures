/*
 * tf_types.c -- Checked allocators, strict UTF-8, growable buffers, TFV AST, and 15-ID vocabulary.
 */
#include "tf_internal.h"
#include "tf_types.h"
#include "tf_verdict.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- Checked arithmetic & allocation ------------------------------------ */

size_t tf_mul_size(size_t a, size_t b, int *ok)
{
    if (a != 0 && b > ((size_t)-1) / a) {
        *ok = 0;
        return 0;
    }
    return a * b;
}

size_t tf_add_size(size_t a, size_t b, int *ok)
{
    if (b > ((size_t)-1) - a) {
        *ok = 0;
        return 0;
    }
    return a + b;
}

static long g_tf_fail_after = 0;

void tf_internal_set_fail_after(long n)
{
    g_tf_fail_after = n;
}

static int tf_should_fail_alloc(void)
{
    if (g_tf_fail_after > 0) {
        g_tf_fail_after--;
        if (g_tf_fail_after == 0) {
            return 1;
        }
    }
    return 0;
}

void *tf_malloc(size_t count, size_t width)
{
    int ok = 1;
    size_t bytes = tf_mul_size(count, width, &ok);
    if (!ok || tf_should_fail_alloc()) {
        return NULL;
    }
    return malloc(bytes == 0 ? 1 : bytes);
}

void *tf_calloc(size_t count, size_t width)
{
    int ok = 1;
    size_t bytes = tf_mul_size(count, width, &ok);
    if (!ok || tf_should_fail_alloc()) {
        return NULL;
    }
    if (bytes == 0) {
        return calloc(1, 1);
    }
    return calloc(count, width);
}

void *tf_realloc(void *ptr, size_t count, size_t width)
{
    int ok = 1;
    size_t bytes = tf_mul_size(count, width, &ok);
    if (!ok || tf_should_fail_alloc()) {
        return NULL;
    }
    return realloc(ptr, bytes == 0 ? 1 : bytes);
}

void tf_free(void *ptr)
{
    free(ptr);
}

char *tf_strdup_n(const char *s, size_t len)
{
    char *copy;
    int ok = 1;
    size_t cap = tf_add_size(len, 1, &ok);
    if (!ok) {
        return NULL;
    }
    copy = (char *)tf_malloc(cap, 1);
    if (copy == NULL) {
        return NULL;
    }
    if (len > 0 && s != NULL) {
        memcpy(copy, s, len);
    }
    copy[len] = '\0';
    return copy;
}

/* ---- Strict UTF-8 validation (RFC 3629) --------------------------------- */

size_t tf_utf8_char_len(const unsigned char *s, size_t avail)
{
    unsigned char b0;
    unsigned char b1;
    unsigned char b2;
    unsigned char b3;
    if (avail == 0 || s == NULL) {
        return 0;
    }
    b0 = s[0];
    if (b0 <= 0x7fu) {
        return 1;
    }
    if (b0 >= 0xc2u && b0 <= 0xdfu) {
        if (avail < 2) {
            return 0;
        }
        b1 = s[1];
        if ((b1 & 0xc0u) != 0x80u) {
            return 0;
        }
        return 2;
    }
    if (b0 >= 0xe0u && b0 <= 0xefu) {
        if (avail < 3) {
            return 0;
        }
        b1 = s[1];
        b2 = s[2];
        if ((b1 & 0xc0u) != 0x80u || (b2 & 0xc0u) != 0x80u) {
            return 0;
        }
        if (b0 == 0xe0u && b1 < 0xa0u) {
            return 0; /* overlong */
        }
        if (b0 == 0xedu && b1 >= 0xa0u) {
            return 0; /* UTF-16 surrogates U+D800..U+DFFF */
        }
        return 3;
    }
    if (b0 >= 0xf0u && b0 <= 0xf4u) {
        if (avail < 4) {
            return 0;
        }
        b1 = s[1];
        b2 = s[2];
        b3 = s[3];
        if ((b1 & 0xc0u) != 0x80u || (b2 & 0xc0u) != 0x80u || (b3 & 0xc0u) != 0x80u) {
            return 0;
        }
        if (b0 == 0xf0u && b1 < 0x90u) {
            return 0; /* overlong */
        }
        if (b0 == 0xf4u && b1 > 0x8fu) {
            return 0; /* > U+10FFFF */
        }
        return 4;
    }
    return 0;
}

bool tf_utf8_valid(const unsigned char *s, size_t len)
{
    size_t i = 0;
    if (len == 0) {
        return true;
    }
    if (s == NULL) {
        return false;
    }
    while (i < len) {
        size_t step = tf_utf8_char_len(s + i, len - i);
        if (step == 0) {
            return false;
        }
        i += step;
    }
    return true;
}

/* ---- Growable string buffer --------------------------------------------- */

void tf_sb_init(tf_strbuf_t *sb)
{
    sb->data = NULL;
    sb->len = 0;
    sb->cap = 0;
}

void tf_sb_free(tf_strbuf_t *sb)
{
    tf_free(sb->data);
    sb->data = NULL;
    sb->len = 0;
    sb->cap = 0;
}

static int sb_reserve(tf_strbuf_t *sb, size_t extra)
{
    int ok = 1;
    size_t need = tf_add_size(sb->len, extra, &ok);
    need = tf_add_size(need, 1, &ok);
    if (!ok) {
        return -1;
    }
    if (need > sb->cap) {
        size_t cap = sb->cap == 0 ? 64 : sb->cap;
        char *next;
        while (cap < need) {
            size_t dbl = tf_mul_size(cap, 2, &ok);
            if (!ok) {
                cap = need;
                break;
            }
            cap = dbl;
        }
        next = (char *)tf_realloc(sb->data, cap, 1);
        if (next == NULL) {
            return -1;
        }
        sb->data = next;
        sb->cap = cap;
    }
    return 0;
}

int tf_sb_append_n(tf_strbuf_t *sb, const char *s, size_t n)
{
    if (sb_reserve(sb, n) != 0) {
        return -1;
    }
    if (n > 0 && s != NULL) {
        memcpy(sb->data + sb->len, s, n);
    }
    sb->len += n;
    sb->data[sb->len] = '\0';
    return 0;
}

int tf_sb_append_cstr(tf_strbuf_t *sb, const char *s)
{
    if (s == NULL) {
        return 0;
    }
    return tf_sb_append_n(sb, s, strlen(s));
}

int tf_sb_append_char(tf_strbuf_t *sb, char ch)
{
    return tf_sb_append_n(sb, &ch, 1);
}

int tf_sb_appendf(tf_strbuf_t *sb, const char *fmt, ...)
{
    va_list ap;
    va_list ap2;
    int need;
    va_start(ap, fmt);
    va_copy(ap2, ap);
    need = vsnprintf(NULL, 0, fmt, ap);
    va_end(ap);
    if (need < 0) {
        va_end(ap2);
        return -1;
    }
    if (sb_reserve(sb, (size_t)need) != 0) {
        va_end(ap2);
        return -1;
    }
    (void)vsnprintf(sb->data + sb->len, (size_t)need + 1, fmt, ap2);
    va_end(ap2);
    sb->len += (size_t)need;
    return 0;
}

char *tf_sb_take(tf_strbuf_t *sb, size_t *out_len)
{
    char *res;
    if (sb->data == NULL) {
        if (tf_sb_append_n(sb, "", 0) != 0) {
            return NULL;
        }
    }
    if (out_len != NULL) {
        *out_len = sb->len;
    }
    res = sb->data;
    sb->data = NULL;
    sb->len = 0;
    sb->cap = 0;
    return res;
}

/* ---- Closed 15-ID failure vocabulary (TF01 §5.3) ------------------------ */

static const char *const k_registered_failure_ids[15] = {
    TF_FAIL_NOT_DEEP_EQUAL,
    TF_FAIL_NO_ERROR,
    TF_FAIL_WRONG_ERROR,
    TF_FAIL_PANIC,
    TF_FAIL_CORPUS_MISMATCH,
    TF_FAIL_CORPUS_MALFORMED,
    TF_FAIL_PROPERTY_COUNTEREXAMPLE,
    TF_FAIL_PROPERTY_EXHAUSTED,
    TF_FAIL_PROPERTY_TIMEOUT,
    TF_FAIL_PROPERTY_PANIC,
    TF_FAIL_FUZZ_CRASH,
    TF_FAIL_FUZZ_TIMEOUT,
    TF_FAIL_FUZZ_OOM,
    TF_FAIL_FUZZ_LEAK,
    TF_FAIL_FUZZ_PANIC
};

static const char *find_static_failure_id(const char *id)
{
    size_t i;
    if (id == NULL) {
        return NULL;
    }
    for (i = 0; i < sizeof k_registered_failure_ids / sizeof k_registered_failure_ids[0]; i++) {
        if (strcmp(id, k_registered_failure_ids[i]) == 0) {
            return k_registered_failure_ids[i];
        }
    }
    return NULL;
}

bool tf_is_registered_failure_id(const char *id)
{
    return find_static_failure_id(id) != NULL;
}

/* ---- TFV v1 AST constructors & destructors ------------------------------ */

void tf_value_init_null(tf_value_t *out)
{
    memset(out, 0, sizeof *out);
    out->kind = TF_VAL_NULL;
}

void tf_value_init_bool(tf_value_t *out, bool v)
{
    tf_value_init_null(out);
    out->kind = TF_VAL_BOOL;
    out->as.boolean = v;
}

void tf_value_init_f64_bits(tf_value_t *out, uint64_t bits)
{
    tf_value_init_null(out);
    out->kind = TF_VAL_F64;
    out->as.f64_bits = bits;
}

void tf_value_init_f64(tf_value_t *out, double v)
{
    tf_value_init_f64_bits(out, tf_double_to_f64_bits(v));
}

static bool valid_canonical_int_str(const char *dec, size_t len)
{
    size_t i = 0;
    size_t digits;
    bool neg = false;
    if (dec == NULL || len == 0) {
        return false;
    }
    if (dec[0] == '-') {
        neg = true;
        i = 1;
    }
    digits = len - i;
    if (digits == 0 || digits > TF_TFV_MAX_INT_DIGITS) {
        return false;
    }
    for (; i < len; i++) {
        if (dec[i] < '0' || dec[i] > '9') {
            return false;
        }
    }
    if (dec[neg ? 1 : 0] == '0' && (digits > 1 || neg)) {
        return false;
    }
    return true;
}

int tf_value_init_int_str(tf_value_t *out, const char *dec, size_t len)
{
    char *copy;
    tf_value_init_null(out);
    if (!valid_canonical_int_str(dec, len)) {
        return -1;
    }
    copy = tf_strdup_n(dec, len);
    if (copy == NULL) {
        return -1;
    }
    out->kind = TF_VAL_INT;
    out->as.integer.dec = copy;
    out->as.integer.len = len;
    return 0;
}

int tf_value_init_int_i64(tf_value_t *out, int64_t v)
{
    char buf[32];
    int n = snprintf(buf, sizeof buf, "%lld", (long long)v);
    if (n <= 0 || (size_t)n >= sizeof buf) {
        tf_value_init_null(out);
        return -1;
    }
    return tf_value_init_int_str(out, buf, (size_t)n);
}

int tf_value_init_int_u64(tf_value_t *out, uint64_t v)
{
    char buf[32];
    int n = snprintf(buf, sizeof buf, "%llu", (unsigned long long)v);
    if (n <= 0 || (size_t)n >= sizeof buf) {
        tf_value_init_null(out);
        return -1;
    }
    return tf_value_init_int_str(out, buf, (size_t)n);
}

int tf_value_init_bytes(tf_value_t *out, const uint8_t *data, size_t len)
{
    uint8_t *copy = NULL;
    tf_value_init_null(out);
    if (len > 0) {
        if (data == NULL) {
            return -1;
        }
        copy = (uint8_t *)tf_malloc(len, 1);
        if (copy == NULL) {
            return -1;
        }
        memcpy(copy, data, len);
    }
    out->kind = TF_VAL_BYTES;
    out->as.bytes.data = copy;
    out->as.bytes.len = len;
    return 0;
}

int tf_value_init_text(tf_value_t *out, const char *data, size_t len)
{
    char *copy;
    tf_value_init_null(out);
    if (len > 0 && data == NULL) {
        return -1;
    }
    if (!tf_utf8_valid((const unsigned char *)data, len)) {
        return -1;
    }
    copy = tf_strdup_n(data, len);
    if (copy == NULL) {
        return -1;
    }
    out->kind = TF_VAL_TEXT;
    out->as.text.data = copy;
    out->as.text.len = len;
    return 0;
}

int tf_value_init_list(tf_value_t *out, size_t len)
{
    tf_value_t *items = NULL;
    size_t i;
    tf_value_init_null(out);
    if (len > 0) {
        items = (tf_value_t *)tf_malloc(len, sizeof *items);
        if (items == NULL) {
            return -1;
        }
        for (i = 0; i < len; i++) {
            tf_value_init_null(&items[i]);
        }
    }
    out->kind = TF_VAL_LIST;
    out->as.list.items = items;
    out->as.list.len = len;
    return 0;
}

int tf_value_init_map(tf_value_t *out, size_t len)
{
    tf_map_entry_t *entries = NULL;
    size_t i;
    tf_value_init_null(out);
    if (len > 0) {
        entries = (tf_map_entry_t *)tf_malloc(len, sizeof *entries);
        if (entries == NULL) {
            return -1;
        }
        for (i = 0; i < len; i++) {
            tf_value_init_null(&entries[i].key);
            tf_value_init_null(&entries[i].value);
        }
    }
    out->kind = TF_VAL_MAP;
    out->as.map.entries = entries;
    out->as.map.len = len;
    return 0;
}

static int clone_depth(tf_value_t *dst, const tf_value_t *src, int depth)
{
    size_t i;
    tf_value_init_null(dst);
    if (depth > TF_TFV_MAX_DEPTH + 16) {
        return -1;
    }
    switch (src->kind) {
    case TF_VAL_NULL:
        return 0;
    case TF_VAL_BOOL:
        tf_value_init_bool(dst, src->as.boolean);
        return 0;
    case TF_VAL_INT:
        return tf_value_init_int_str(dst, src->as.integer.dec, src->as.integer.len);
    case TF_VAL_F64:
        tf_value_init_f64_bits(dst, src->as.f64_bits);
        return 0;
    case TF_VAL_BYTES:
        return tf_value_init_bytes(dst, src->as.bytes.data, src->as.bytes.len);
    case TF_VAL_TEXT:
        return tf_value_init_text(dst, src->as.text.data, src->as.text.len);
    case TF_VAL_LIST:
        if (tf_value_init_list(dst, src->as.list.len) != 0) {
            return -1;
        }
        for (i = 0; i < src->as.list.len; i++) {
            if (clone_depth(&dst->as.list.items[i], &src->as.list.items[i], depth + 1) != 0) {
                tf_value_free(dst);
                return -1;
            }
        }
        return 0;
    case TF_VAL_MAP:
        if (tf_value_init_map(dst, src->as.map.len) != 0) {
            return -1;
        }
        for (i = 0; i < src->as.map.len; i++) {
            if (clone_depth(&dst->as.map.entries[i].key, &src->as.map.entries[i].key, depth + 1) != 0 ||
                clone_depth(&dst->as.map.entries[i].value, &src->as.map.entries[i].value, depth + 1) != 0) {
                tf_value_free(dst);
                return -1;
            }
        }
        return 0;
    }
    return -1;
}

int tf_value_clone(tf_value_t *dst, const tf_value_t *src)
{
    return clone_depth(dst, src, 0);
}

static void free_depth(tf_value_t *v, int depth)
{
    size_t i;
    if (v == NULL) {
        return;
    }
    switch (v->kind) {
    case TF_VAL_INT:
        tf_free(v->as.integer.dec);
        break;
    case TF_VAL_BYTES:
        tf_free(v->as.bytes.data);
        break;
    case TF_VAL_TEXT:
        tf_free(v->as.text.data);
        break;
    case TF_VAL_LIST:
        if (depth < 256) {
            for (i = 0; i < v->as.list.len; i++) {
                free_depth(&v->as.list.items[i], depth + 1);
            }
            tf_free(v->as.list.items);
        }
        break;
    case TF_VAL_MAP:
        if (depth < 256) {
            for (i = 0; i < v->as.map.len; i++) {
                free_depth(&v->as.map.entries[i].key, depth + 1);
                free_depth(&v->as.map.entries[i].value, depth + 1);
            }
            tf_free(v->as.map.entries);
        }
        break;
    case TF_VAL_NULL:
    case TF_VAL_BOOL:
    case TF_VAL_F64:
        break;
    }
    tf_value_init_null(v);
}

void tf_value_free(tf_value_t *v)
{
    free_depth(v, 0);
}

void tf_record_init(tf_record_t *rec)
{
    memset(rec, 0, sizeof *rec);
}

void tf_record_free(tf_record_t *rec)
{
    size_t i;
    if (rec == NULL) {
        return;
    }
    tf_free(rec->id);
    for (i = 0; i < rec->field_count; i++) {
        tf_free(rec->fields[i].name);
        tf_value_free(&rec->fields[i].value);
    }
    tf_free(rec->fields);
    tf_record_init(rec);
}

void tf_doc_init(tf_doc_t *doc)
{
    memset(doc, 0, sizeof *doc);
}

void tf_doc_free(tf_doc_t *doc)
{
    size_t i;
    if (doc == NULL) {
        return;
    }
    for (i = 0; i < doc->record_count; i++) {
        tf_record_free(&doc->records[i]);
    }
    tf_free(doc->records);
    tf_doc_init(doc);
}

const tf_value_t *tf_record_get(const tf_record_t *rec, const char *field_name)
{
    size_t i;
    size_t flen;
    if (rec == NULL || field_name == NULL) {
        return NULL;
    }
    flen = strlen(field_name);
    for (i = 0; i < rec->field_count; i++) {
        if (rec->fields[i].name_len == flen && memcmp(rec->fields[i].name, field_name, flen) == 0) {
            return &rec->fields[i].value;
        }
    }
    return NULL;
}

int tf_value_to_u64(const tf_value_t *v, uint64_t *out)
{
    uint64_t acc = 0;
    size_t i;
    if (v == NULL || out == NULL || v->kind != TF_VAL_INT) {
        return -1;
    }
    if (v->as.integer.len == 0 || v->as.integer.dec[0] == '-') {
        return -1;
    }
    for (i = 0; i < v->as.integer.len; i++) {
        uint64_t d = (uint64_t)(v->as.integer.dec[i] - '0');
        if (acc > (UINT64_MAX - d) / 10u) {
            return -1;
        }
        acc = acc * 10u + d;
    }
    *out = acc;
    return 0;
}

/* ---- Verdict helpers ---------------------------------------------------- */

tf_verdict_t tf_verdict_pass(void)
{
    tf_verdict_t v;
    v.passed = 1;
    v.failure_id = NULL;
    v.message = NULL;
    v.owned_id = NULL;
    v.owned_msg = NULL;
    return v;
}

tf_verdict_t tf_verdict_fail(const char *failure_id, const char *message)
{
    tf_verdict_t v;
    const char *static_id = find_static_failure_id(failure_id);
    v.passed = 0;
    v.owned_id = NULL;
    v.owned_msg = NULL;
    if (static_id != NULL) {
        v.failure_id = static_id;
    } else if (failure_id != NULL) {
        v.owned_id = tf_strdup_n(failure_id, strlen(failure_id));
        v.failure_id = v.owned_id != NULL ? v.owned_id : "invalid";
    } else {
        v.failure_id = NULL;
    }
    if (message != NULL) {
        v.owned_msg = tf_strdup_n(message, strlen(message));
        v.message = v.owned_msg != NULL ? v.owned_msg : "out of memory";
    } else {
        v.message = "";
    }
    return v;
}

tf_verdict_t tf_verdict_fail_unowned(const char *failure_id, const char *message)
{
    tf_verdict_t v;
    v.passed = 0;
    v.failure_id = failure_id;
    v.message = message;
    v.owned_id = NULL;
    v.owned_msg = NULL;
    return v;
}

void tf_verdict_free(tf_verdict_t *v)
{
    if (v == NULL) {
        return;
    }
    tf_free(v->owned_id);
    tf_free(v->owned_msg);
    *v = tf_verdict_pass();
}

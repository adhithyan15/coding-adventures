/*
 * tf_internal.h -- Internal checked allocation, growable buffers, and strict UTF-8 helpers.
 *
 * Self-contained so the `tf_*` harness has zero link-time dependency on `pbt_*`
 * or `fuzz_*` modules.
 */
#ifndef TF_INTERNAL_H
#define TF_INTERNAL_H

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>

size_t tf_mul_size(size_t a, size_t b, int *ok);
size_t tf_add_size(size_t a, size_t b, int *ok);

void *tf_malloc(size_t count, size_t width);
void *tf_calloc(size_t count, size_t width);
void *tf_realloc(void *ptr, size_t count, size_t width);
void tf_free(void *ptr);
char *tf_strdup_n(const char *s, size_t len);
void tf_internal_set_fail_after(long n);

/*
 * Returns byte length (1..4) of the strictly valid UTF-8 sequence at
 * `s[0..avail)`, or 0 if invalid (rejects overlongs, surrogates U+D800..U+DFFF,
 * code points above U+10FFFF, truncated sequences, and stray continuations).
 */
size_t tf_utf8_char_len(const unsigned char *s, size_t avail);

/* Returns true iff `s[0..len)` is strictly valid UTF-8. */
bool tf_utf8_valid(const unsigned char *s, size_t len);

typedef struct tf_strbuf {
    char *data;
    size_t len;
    size_t cap;
} tf_strbuf_t;

void tf_sb_init(tf_strbuf_t *sb);
void tf_sb_free(tf_strbuf_t *sb);
int tf_sb_append_n(tf_strbuf_t *sb, const char *s, size_t n);
int tf_sb_append_cstr(tf_strbuf_t *sb, const char *s);
int tf_sb_append_char(tf_strbuf_t *sb, char ch);
int tf_sb_appendf(tf_strbuf_t *sb, const char *fmt, ...);
char *tf_sb_take(tf_strbuf_t *sb, size_t *out_len);

#endif /* TF_INTERNAL_H */

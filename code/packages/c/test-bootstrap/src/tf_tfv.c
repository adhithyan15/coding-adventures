/*
 * tf_tfv.c -- TFV v1 strict parser and canonical encoder (TF01 §2, §8.1).
 *
 * Security & resource invariants:
 *   - Never pre-allocates memory from untrusted R<n>, L<n>, or M<n> counts
 *     (CWE-400): containers grow dynamically as elements are actually parsed.
 *   - Enforces depth <= 64 (outermost container is depth 1; depth 65 rejected).
 *   - Enforces integer digit count <= 1000 (sign excluded), canonical decimal.
 *   - Validates strict UTF-8 across the whole input and inside S<hex> payloads.
 *   - Rejects duplicate record IDs and duplicate field names in O(n log n).
 *   - Rejects duplicate map keys under deep equality (including distinct NaNs)
 *     in O(n log n) using canonicalized key encodings.
 */
#include "tf_tfv.h"
#include "tf_internal.h"
#include "tf_verdict.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct tfv_parser {
    const char *cur;
    const char *lend;
    size_t tokens;
    char msg[128];
    int oom;
} tfv_parser_t;

typedef struct tfv_ref {
    const char *p;
    size_t n;
} tfv_ref_t;

static int parse_err(tfv_parser_t *p, const char *m)
{
    if (p->msg[0] == '\0') {
        (void)snprintf(p->msg, sizeof p->msg, "%s", m);
    }
    return -1;
}

static int next_token(tfv_parser_t *p, const char **tok, size_t *tl)
{
    const char *end;
    if (p->cur >= p->lend) {
        return parse_err(p, "record ends early");
    }
    end = p->cur;
    while (end < p->lend && *end != ' ') {
        end++;
    }
    *tok = p->cur;
    *tl = (size_t)(end - p->cur);
    p->cur = (end < p->lend) ? (end + 1) : end;
    if (++p->tokens > TF_TFV_MAX_TOKENS) {
        return parse_err(p, "too many tokens");
    }
    return 0;
}

static int is_id_byte(unsigned char ch)
{
    return (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || ch == '.' ||
           ch == '_' || ch == '/' || ch == '-';
}

static bool valid_field_name(const char *s, size_t n)
{
    size_t i;
    if (n == 0 || s[0] < 'a' || s[0] > 'z') {
        return false;
    }
    for (i = 1; i < n; i++) {
        char ch = s[i];
        if (!((ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9') || ch == '_')) {
            return false;
        }
    }
    return true;
}

static int parse_canonical_nat(tfv_parser_t *p, const char *s, size_t n, size_t *out)
{
    size_t i;
    size_t val = 0;
    if (n == 0) {
        return parse_err(p, "empty count");
    }
    for (i = 0; i < n; i++) {
        if (s[i] < '0' || s[i] > '9') {
            return parse_err(p, "non-digit in count");
        }
    }
    if (n > 1 && s[0] == '0') {
        return parse_err(p, "leading zero in count");
    }
    for (i = 0; i < n; i++) {
        size_t d = (size_t)(s[i] - '0');
        if (val > (((size_t)-1) - d) / 10u) {
            return parse_err(p, "count too large");
        }
        val = val * 10u + d;
    }
    *out = val;
    return 0;
}

static int hex_nibble(char ch)
{
    if (ch >= '0' && ch <= '9') {
        return ch - '0';
    }
    if (ch >= 'a' && ch <= 'f') {
        return ch - 'a' + 10;
    }
    return -1;
}

static bool decode_lower_hex(const char *s, size_t n, uint8_t *out)
{
    size_t i;
    if (n % 2 != 0) {
        return false;
    }
    for (i = 0; i < n; i += 2) {
        int hi = hex_nibble(s[i]);
        int lo = hex_nibble(s[i + 1]);
        if (hi < 0 || lo < 0) {
            return false;
        }
        if (out != NULL) {
            out[i / 2] = (uint8_t)((hi << 4) | lo);
        }
    }
    return true;
}

static int cmp_ref(const void *a, const void *b)
{
    const tfv_ref_t *x = (const tfv_ref_t *)a;
    const tfv_ref_t *y = (const tfv_ref_t *)b;
    size_t m = x->n < y->n ? x->n : y->n;
    int r = m == 0 ? 0 : memcmp(x->p, y->p, m);
    if (r != 0) {
        return r;
    }
    return x->n < y->n ? -1 : (x->n > y->n ? 1 : 0);
}

static bool has_dup_refs(tfv_ref_t *refs, size_t n)
{
    size_t i;
    if (n < 2) {
        return false;
    }
    qsort(refs, n, sizeof *refs, cmp_ref);
    for (i = 1; i < n; i++) {
        if (cmp_ref(&refs[i - 1], &refs[i]) == 0) {
            return true;
        }
    }
    return false;
}

static int cmp_cstr_ptr(const void *a, const void *b)
{
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

/*
 * Encode a parsed value into a canonical deep-equality key string so map keys
 * can be duplicate-checked in O(n log n) via qsort + strcmp.
 * Scalars use only [A-Za-z0-9-], so container delimiters [,]()=>{} never alias.
 */
static int encode_canon_key(const tf_value_t *v, tf_strbuf_t *out, int depth)
{
    size_t i;
    if (depth > TF_TFV_MAX_DEPTH + 4) {
        return -1;
    }
    switch (v->kind) {
    case TF_VAL_NULL:
        return tf_sb_append_char(out, 'N');
    case TF_VAL_BOOL:
        return tf_sb_append_char(out, v->as.boolean ? 'T' : 'F');
    case TF_VAL_INT:
        if (tf_sb_append_char(out, 'I') != 0) {
            return -1;
        }
        return tf_sb_append_n(out, v->as.integer.dec, v->as.integer.len);
    case TF_VAL_F64: {
        uint64_t canon = tf_canonical_f64(v->as.f64_bits);
        return tf_sb_appendf(out, "D%016llx", (unsigned long long)canon);
    }
    case TF_VAL_BYTES:
        if (tf_sb_append_char(out, 'X') != 0) {
            return -1;
        }
        for (i = 0; i < v->as.bytes.len; i++) {
            if (tf_sb_appendf(out, "%02x", (unsigned)v->as.bytes.data[i]) != 0) {
                return -1;
            }
        }
        return 0;
    case TF_VAL_TEXT:
        if (tf_sb_append_char(out, 'S') != 0) {
            return -1;
        }
        for (i = 0; i < v->as.text.len; i++) {
            if (tf_sb_appendf(out, "%02x", (unsigned)(unsigned char)v->as.text.data[i]) != 0) {
                return -1;
            }
        }
        return 0;
    case TF_VAL_LIST:
        if (tf_sb_append_cstr(out, "L[") != 0) {
            return -1;
        }
        for (i = 0; i < v->as.list.len; i++) {
            if (encode_canon_key(&v->as.list.items[i], out, depth + 1) != 0 ||
                tf_sb_append_char(out, ',') != 0) {
                return -1;
            }
        }
        return tf_sb_append_char(out, ']');
    case TF_VAL_MAP: {
        size_t n = v->as.map.len;
        char **entries = NULL;
        size_t built = 0;
        int rc = 0;
        if (n > 0) {
            entries = (char **)tf_calloc(n, sizeof *entries);
            if (entries == NULL) {
                return -1;
            }
        }
        for (i = 0; i < n; i++) {
            tf_strbuf_t eb;
            tf_sb_init(&eb);
            if (tf_sb_append_char(&eb, '(') != 0 ||
                encode_canon_key(&v->as.map.entries[i].key, &eb, depth + 1) != 0 ||
                tf_sb_append_cstr(&eb, "=>") != 0 ||
                encode_canon_key(&v->as.map.entries[i].value, &eb, depth + 1) != 0 ||
                tf_sb_append_char(&eb, ')') != 0) {
                tf_sb_free(&eb);
                rc = -1;
                break;
            }
            entries[i] = tf_sb_take(&eb, NULL);
            if (entries[i] == NULL) {
                rc = -1;
                break;
            }
            built++;
        }
        if (rc == 0 && n > 1) {
            qsort(entries, n, sizeof *entries, cmp_cstr_ptr);
        }
        if (rc == 0 && tf_sb_append_cstr(out, "M{") != 0) {
            rc = -1;
        }
        for (i = 0; i < n && rc == 0; i++) {
            if (tf_sb_append_cstr(out, entries[i]) != 0) {
                rc = -1;
            }
        }
        if (rc == 0 && tf_sb_append_char(out, '}') != 0) {
            rc = -1;
        }
        for (i = 0; i < built; i++) {
            tf_free(entries[i]);
        }
        tf_free(entries);
        return rc;
    }
    }
    return -1;
}

static int check_map_unique_keys(tfv_parser_t *p, const tf_map_entry_t *entries, size_t n)
{
    char **keys;
    size_t built = 0;
    size_t i;
    int rc = 0;
    if (n < 2) {
        return 0;
    }
    keys = (char **)tf_calloc(n, sizeof *keys);
    if (keys == NULL) {
        p->oom = 1;
        return -1;
    }
    for (i = 0; i < n; i++) {
        tf_strbuf_t kb;
        tf_sb_init(&kb);
        if (encode_canon_key(&entries[i].key, &kb, 0) != 0) {
            tf_sb_free(&kb);
            p->oom = 1;
            rc = -1;
            break;
        }
        keys[i] = tf_sb_take(&kb, NULL);
        if (keys[i] == NULL) {
            p->oom = 1;
            rc = -1;
            break;
        }
        built++;
    }
    if (rc == 0) {
        qsort(keys, n, sizeof *keys, cmp_cstr_ptr);
        for (i = 1; i < n; i++) {
            if (strcmp(keys[i - 1], keys[i]) == 0) {
                rc = parse_err(p, "duplicate map key");
                break;
            }
        }
    }
    for (i = 0; i < built; i++) {
        tf_free(keys[i]);
    }
    tf_free(keys);
    return rc;
}

static int parse_value(tfv_parser_t *p, int depth, tf_value_t *out)
{
    const char *tok;
    size_t tl;
    char tag;
    const char *body;
    size_t bl;
    tf_value_init_null(out);

    if (next_token(p, &tok, &tl) != 0) {
        return -1;
    }
    tag = tok[0];
    body = tok + 1;
    bl = tl - 1;

    switch (tag) {
    case 'N':
        if (bl != 0) {
            return parse_err(p, "unexpected body after N");
        }
        return 0;
    case 'T':
    case 'F':
        if (bl != 0) {
            return parse_err(p, "unexpected body after T or F");
        }
        tf_value_init_bool(out, tag == 'T');
        return 0;
    case 'I': {
        size_t i = 0;
        bool neg = false;
        size_t digits;
        if (bl > 0 && body[0] == '-') {
            neg = true;
            i = 1;
        }
        digits = bl - i;
        if (digits == 0) {
            return parse_err(p, "empty integer");
        }
        for (; i < bl; i++) {
            if (body[i] < '0' || body[i] > '9') {
                return parse_err(p, "non-digit in integer");
            }
        }
        if (body[neg ? 1 : 0] == '0' && (digits > 1 || neg)) {
            return parse_err(p, "non-canonical integer");
        }
        if (digits > TF_TFV_MAX_INT_DIGITS) {
            return parse_err(p, "integer has too many digits");
        }
        if (tf_value_init_int_str(out, body, bl) != 0) {
            p->oom = 1;
            return -1;
        }
        return 0;
    }
    case 'D': {
        uint8_t raw[8];
        uint64_t bits = 0;
        int i;
        if (bl != 16 || !decode_lower_hex(body, bl, raw)) {
            return parse_err(p, "float needs exactly 16 lowercase hex digits");
        }
        for (i = 0; i < 8; i++) {
            bits = (bits << 8) | (uint64_t)raw[i];
        }
        tf_value_init_f64_bits(out, bits);
        return 0;
    }
    case 'X': {
        size_t nbytes;
        uint8_t *buf = NULL;
        if (!decode_lower_hex(body, bl, NULL)) {
            return parse_err(p, "bytes need even-length lowercase hex");
        }
        nbytes = bl / 2;
        if (nbytes > 0) {
            buf = (uint8_t *)tf_malloc(nbytes, 1);
            if (buf == NULL) {
                p->oom = 1;
                return -1;
            }
            (void)decode_lower_hex(body, bl, buf);
        }
        out->kind = TF_VAL_BYTES;
        out->as.bytes.data = buf;
        out->as.bytes.len = nbytes;
        return 0;
    }
    case 'S': {
        size_t nbytes;
        char *buf;
        if (!decode_lower_hex(body, bl, NULL)) {
            return parse_err(p, "text needs even-length lowercase hex");
        }
        nbytes = bl / 2;
        buf = (char *)tf_malloc(nbytes + 1, 1);
        if (buf == NULL) {
            p->oom = 1;
            return -1;
        }
        if (nbytes > 0) {
            (void)decode_lower_hex(body, bl, (uint8_t *)buf);
        }
        buf[nbytes] = '\0';
        if (!tf_utf8_valid((const unsigned char *)buf, nbytes)) {
            tf_free(buf);
            return parse_err(p, "text is not strict UTF-8");
        }
        out->kind = TF_VAL_TEXT;
        out->as.text.data = buf;
        out->as.text.len = nbytes;
        return 0;
    }
    case 'L': {
        size_t count;
        size_t i;
        tf_value_t *items = NULL;
        size_t len = 0;
        size_t cap = 0;
        if (depth + 1 > TF_TFV_MAX_DEPTH) {
            return parse_err(p, "nesting too deep");
        }
        if (parse_canonical_nat(p, body, bl, &count) != 0) {
            return -1;
        }
        for (i = 0; i < count; i++) {
            tf_value_t item;
            if (parse_value(p, depth + 1, &item) != 0) {
                out->kind = TF_VAL_LIST;
                out->as.list.items = items;
                out->as.list.len = len;
                tf_value_free(out);
                return -1;
            }
            if (len == cap) {
                size_t ncap = cap == 0 ? 4 : cap * 2;
                tf_value_t *next = (tf_value_t *)tf_realloc(items, ncap, sizeof *next);
                if (next == NULL) {
                    tf_value_free(&item);
                    out->kind = TF_VAL_LIST;
                    out->as.list.items = items;
                    out->as.list.len = len;
                    tf_value_free(out);
                    p->oom = 1;
                    return -1;
                }
                items = next;
                cap = ncap;
            }
            items[len++] = item;
        }
        out->kind = TF_VAL_LIST;
        out->as.list.items = items;
        out->as.list.len = len;
        return 0;
    }
    case 'M': {
        size_t count;
        size_t i;
        tf_map_entry_t *entries = NULL;
        size_t len = 0;
        size_t cap = 0;
        if (depth + 1 > TF_TFV_MAX_DEPTH) {
            return parse_err(p, "nesting too deep");
        }
        if (parse_canonical_nat(p, body, bl, &count) != 0) {
            return -1;
        }
        for (i = 0; i < count; i++) {
            tf_value_t k;
            tf_value_t v;
            tf_value_init_null(&k);
            tf_value_init_null(&v);
            if (parse_value(p, depth + 1, &k) != 0 || parse_value(p, depth + 1, &v) != 0) {
                tf_value_free(&k);
                tf_value_free(&v);
                out->kind = TF_VAL_MAP;
                out->as.map.entries = entries;
                out->as.map.len = len;
                tf_value_free(out);
                return -1;
            }
            if (len == cap) {
                size_t ncap = cap == 0 ? 4 : cap * 2;
                tf_map_entry_t *next = (tf_map_entry_t *)tf_realloc(entries, ncap, sizeof *next);
                if (next == NULL) {
                    tf_value_free(&k);
                    tf_value_free(&v);
                    out->kind = TF_VAL_MAP;
                    out->as.map.entries = entries;
                    out->as.map.len = len;
                    tf_value_free(out);
                    p->oom = 1;
                    return -1;
                }
                entries = next;
                cap = ncap;
            }
            entries[len].key = k;
            entries[len].value = v;
            len++;
        }
        out->kind = TF_VAL_MAP;
        out->as.map.entries = entries;
        out->as.map.len = len;
        if (check_map_unique_keys(p, entries, len) != 0) {
            tf_value_free(out);
            return -1;
        }
        return 0;
    }
    default:
        return parse_err(p, "unknown value tag");
    }
}

static int parse_record_line(tfv_parser_t *p, const char *line, size_t len, tf_record_t *out)
{
    const char *tok;
    size_t tl;
    size_t count;
    size_t i;
    size_t capf = 0;
    tfv_ref_t *frefs = NULL;

    tf_record_init(out);
    if (memchr(line, '\r', len) != NULL) {
        return parse_err(p, "carriage return in a record line");
    }
    if (line[0] == ' ' || line[len - 1] == ' ') {
        return parse_err(p, "leading, trailing or doubled space");
    }
    for (i = 1; i < len; i++) {
        if (line[i] == ' ' && line[i - 1] == ' ') {
            return parse_err(p, "leading, trailing or doubled space");
        }
    }

    p->cur = line;
    p->lend = line + len;

    if (next_token(p, &tok, &tl) != 0) {
        return -1;
    }
    for (i = 0; i < tl; i++) {
        if (!is_id_byte((unsigned char)tok[i])) {
            return parse_err(p, "bad record id");
        }
    }
    out->id = tf_strdup_n(tok, tl);
    if (out->id == NULL) {
        p->oom = 1;
        return -1;
    }
    out->id_len = tl;

    if (next_token(p, &tok, &tl) != 0) {
        tf_record_free(out);
        return parse_err(p, "record missing R<n>");
    }
    if (tok[0] != 'R') {
        tf_record_free(out);
        return parse_err(p, "expected R<n>");
    }
    if (parse_canonical_nat(p, tok + 1, tl - 1, &count) != 0) {
        tf_record_free(out);
        return -1;
    }

    for (i = 0; i < count; i++) {
        const char *ftok;
        size_t ftl;
        tf_value_t val;
        if (next_token(p, &ftok, &ftl) != 0) {
            tf_record_free(out);
            return -1;
        }
        if (ftok[0] != 'K' || !valid_field_name(ftok + 1, ftl - 1)) {
            tf_record_free(out);
            return parse_err(p, "bad field key");
        }
        if (parse_value(p, 0, &val) != 0) {
            tf_record_free(out);
            return -1;
        }
        if (out->field_count == capf) {
            size_t ncap = capf == 0 ? 4 : capf * 2;
            tf_field_t *nf = (tf_field_t *)tf_realloc(out->fields, ncap, sizeof *nf);
            if (nf == NULL) {
                tf_value_free(&val);
                tf_record_free(out);
                p->oom = 1;
                return -1;
            }
            out->fields = nf;
            capf = ncap;
        }
        out->fields[out->field_count].name = tf_strdup_n(ftok + 1, ftl - 1);
        if (out->fields[out->field_count].name == NULL) {
            tf_value_free(&val);
            tf_record_free(out);
            p->oom = 1;
            return -1;
        }
        out->fields[out->field_count].name_len = ftl - 1;
        out->fields[out->field_count].value = val;
        out->field_count++;
    }

    if (p->cur < p->lend) {
        tf_record_free(out);
        return parse_err(p, "trailing tokens after last field");
    }

    if (out->field_count > 1) {
        frefs = (tfv_ref_t *)tf_malloc(out->field_count, sizeof *frefs);
        if (frefs == NULL) {
            tf_record_free(out);
            p->oom = 1;
            return -1;
        }
        for (i = 0; i < out->field_count; i++) {
            frefs[i].p = out->fields[i].name;
            frefs[i].n = out->fields[i].name_len;
        }
        if (has_dup_refs(frefs, out->field_count)) {
            tf_free(frefs);
            tf_record_free(out);
            return parse_err(p, "duplicate field");
        }
        tf_free(frefs);
    }
    return 0;
}

int tf_tfv_parse(const char *text, size_t len, tf_doc_t *out, char *err, size_t errcap)
{
    tfv_parser_t p;
    size_t pos = 0;
    size_t lineno = 0;
    size_t capr = 0;
    tfv_ref_t *idrefs = NULL;
    size_t i;

    if (out == NULL) {
        return -1;
    }
    tf_doc_init(out);
    memset(&p, 0, sizeof p);

    if (len > 0 && text == NULL) {
        (void)parse_err(&p, "null input buffer");
        goto fail;
    }
    if (len > TF_TFV_MAX_BYTES) {
        (void)parse_err(&p, "input exceeds byte limit");
        goto fail;
    }
    if (!tf_utf8_valid((const unsigned char *)text, len)) {
        (void)parse_err(&p, "document is not valid UTF-8");
        goto fail;
    }

    /* First line must be literally "tfv 1". */
    {
        size_t e = 0;
        while (e < len && text[e] != '\n') {
            e++;
        }
        if (e != 5 || memcmp(text, "tfv 1", 5) != 0) {
            (void)parse_err(&p, "first line must be literally \"tfv 1\"");
            goto fail;
        }
        pos = (e < len) ? (e + 1) : len;
        lineno = 1;
    }

    while (pos < len) {
        size_t e = pos;
        tf_record_t rec;
        while (e < len && text[e] != '\n') {
            e++;
        }
        lineno++;
        if (e == pos || text[pos] == '#') {
            pos = (e < len) ? (e + 1) : len;
            continue;
        }
        if (parse_record_line(&p, text + pos, e - pos, &rec) != 0) {
            goto fail_line;
        }
        if (out->record_count == capr) {
            size_t ncap = capr == 0 ? 16 : capr * 2;
            tf_record_t *nr = (tf_record_t *)tf_realloc(out->records, ncap, sizeof *nr);
            if (nr == NULL) {
                tf_record_free(&rec);
                p.oom = 1;
                goto fail;
            }
            out->records = nr;
            capr = ncap;
        }
        out->records[out->record_count++] = rec;
        pos = (e < len) ? (e + 1) : len;
    }

    if (out->record_count > 1) {
        idrefs = (tfv_ref_t *)tf_malloc(out->record_count, sizeof *idrefs);
        if (idrefs == NULL) {
            p.oom = 1;
            goto fail;
        }
        for (i = 0; i < out->record_count; i++) {
            idrefs[i].p = out->records[i].id;
            idrefs[i].n = out->records[i].id_len;
        }
        if (has_dup_refs(idrefs, out->record_count)) {
            tf_free(idrefs);
            (void)parse_err(&p, "duplicate record id");
            goto fail;
        }
        tf_free(idrefs);
    }

    return 0;

fail_line:
    tf_doc_free(out);
    if (err != NULL && errcap > 0) {
        (void)snprintf(err, errcap, "line %lu: %s", (unsigned long)lineno, p.oom ? "out of memory" : p.msg);
    }
    return -1;

fail:
    tf_doc_free(out);
    if (err != NULL && errcap > 0) {
        (void)snprintf(err, errcap, "%s", p.oom ? "out of memory" : p.msg);
    }
    return -1;
}

/* ---- Canonical Encoder -------------------------------------------------- */

static int encode_value_sb(const tf_value_t *v, tf_strbuf_t *sb, int depth)
{
    size_t i;
    if (v == NULL || depth > TF_TFV_MAX_DEPTH + 16) {
        return -1;
    }
    switch (v->kind) {
    case TF_VAL_NULL:
        return tf_sb_append_char(sb, 'N');
    case TF_VAL_BOOL:
        return tf_sb_append_char(sb, v->as.boolean ? 'T' : 'F');
    case TF_VAL_INT:
        if (tf_sb_append_char(sb, 'I') != 0) {
            return -1;
        }
        return tf_sb_append_n(sb, v->as.integer.dec, v->as.integer.len);
    case TF_VAL_F64:
        return tf_sb_appendf(sb, "D%016llx", (unsigned long long)v->as.f64_bits);
    case TF_VAL_BYTES:
        if (tf_sb_append_char(sb, 'X') != 0) {
            return -1;
        }
        for (i = 0; i < v->as.bytes.len; i++) {
            if (tf_sb_appendf(sb, "%02x", (unsigned)v->as.bytes.data[i]) != 0) {
                return -1;
            }
        }
        return 0;
    case TF_VAL_TEXT:
        if (tf_sb_append_char(sb, 'S') != 0) {
            return -1;
        }
        for (i = 0; i < v->as.text.len; i++) {
            if (tf_sb_appendf(sb, "%02x", (unsigned)(unsigned char)v->as.text.data[i]) != 0) {
                return -1;
            }
        }
        return 0;
    case TF_VAL_LIST:
        if (tf_sb_appendf(sb, "L%lu", (unsigned long)v->as.list.len) != 0) {
            return -1;
        }
        for (i = 0; i < v->as.list.len; i++) {
            if (tf_sb_append_char(sb, ' ') != 0 ||
                encode_value_sb(&v->as.list.items[i], sb, depth + 1) != 0) {
                return -1;
            }
        }
        return 0;
    case TF_VAL_MAP:
        if (tf_sb_appendf(sb, "M%lu", (unsigned long)v->as.map.len) != 0) {
            return -1;
        }
        for (i = 0; i < v->as.map.len; i++) {
            if (tf_sb_append_char(sb, ' ') != 0 ||
                encode_value_sb(&v->as.map.entries[i].key, sb, depth + 1) != 0 ||
                tf_sb_append_char(sb, ' ') != 0 ||
                encode_value_sb(&v->as.map.entries[i].value, sb, depth + 1) != 0) {
                return -1;
            }
        }
        return 0;
    }
    return -1;
}

static int encode_record_sb(const tf_record_t *rec, tf_strbuf_t *sb)
{
    size_t i;
    if (rec == NULL || rec->id == NULL) {
        return -1;
    }
    if (tf_sb_append_n(sb, rec->id, rec->id_len) != 0 ||
        tf_sb_appendf(sb, " R%lu", (unsigned long)rec->field_count) != 0) {
        return -1;
    }
    for (i = 0; i < rec->field_count; i++) {
        if (tf_sb_append_cstr(sb, " K") != 0 ||
            tf_sb_append_n(sb, rec->fields[i].name, rec->fields[i].name_len) != 0 ||
            tf_sb_append_char(sb, ' ') != 0 ||
            encode_value_sb(&rec->fields[i].value, sb, 0) != 0) {
            return -1;
        }
    }
    return 0;
}

char *tf_tfv_encode_value(const tf_value_t *value, size_t *out_len)
{
    tf_strbuf_t sb;
    tf_sb_init(&sb);
    if (encode_value_sb(value, &sb, 0) != 0) {
        tf_sb_free(&sb);
        return NULL;
    }
    return tf_sb_take(&sb, out_len);
}

char *tf_tfv_encode_record(const tf_record_t *rec, size_t *out_len)
{
    tf_strbuf_t sb;
    tf_sb_init(&sb);
    if (encode_record_sb(rec, &sb) != 0) {
        tf_sb_free(&sb);
        return NULL;
    }
    return tf_sb_take(&sb, out_len);
}

char *tf_tfv_encode_doc(const tf_doc_t *doc, size_t *out_len)
{
    tf_strbuf_t sb;
    size_t i;
    if (doc == NULL) {
        return NULL;
    }
    tf_sb_init(&sb);
    if (tf_sb_append_cstr(&sb, "tfv 1\n") != 0) {
        tf_sb_free(&sb);
        return NULL;
    }
    for (i = 0; i < doc->record_count; i++) {
        if (encode_record_sb(&doc->records[i], &sb) != 0 || tf_sb_append_char(&sb, '\n') != 0) {
            tf_sb_free(&sb);
            return NULL;
        }
    }
    return tf_sb_take(&sb, out_len);
}

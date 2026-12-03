/*
 * midi_core.c — Standard MIDI File (SMF), MIDI 1.0, MPE & Tempo-Map Core
 *               (pure ISO C17).
 *
 * Hardened for VER15 & Zero-CVE:
 * - Zero <math.h> / -lm: pure IEEE-754 exp2/rounding helpers.
 * - Zero __int128: portable 64-bit split 128-bit unsigned arithmetic.
 * - Pre-flight pointer, enum, capacity, and slice bounds checks before
 *   any dereference or scan (CWE-476 / CWE-125 / CWE-119 / CWE-787).
 * - Volatile zero-on-free (volatile unsigned char *) and idempotent NULL-ing
 *   for all heap-allocated structures and byte buffers (CWE-415 / CWE-416).
 * - Leak-free error cleanup on all allocation/parse failure paths (CWE-401).
 * - Strictly iterative (zero recursion, CWE-674; zero regex, CWE-1333).
 */
#include "midi_core.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Error Strings & Safe Memory Helpers (CWE-401 / CWE-415 / CWE-416)  */
/* ================================================================== */

const char *midi_error_str(midi_error_t err) {
    switch (err) {
        case MIDI_OK: return "ok";
        case MIDI_ERR_INVALID_HEADER: return "invalid SMF header";
        case MIDI_ERR_INVALID_TRACK_HEADER: return "invalid SMF track header";
        case MIDI_ERR_UNEXPECTED_EOF: return "unexpected end of MIDI input";
        case MIDI_ERR_VLQ_TOO_LONG: return "VLQ exceeded maximum of 4 bytes";
        case MIDI_ERR_VLQ_OVERFLOW: return "VLQ value exceeds 28-bit maximum";
        case MIDI_ERR_MISSING_STATUS_BYTE: return "data byte without active running status";
        case MIDI_ERR_INVALID_STATUS_BYTE: return "invalid SMF status byte";
        case MIDI_ERR_INVALID_DATA_BYTE: return "expected 7-bit MIDI data byte (< 0x80)";
        case MIDI_ERR_LIMIT_EXCEEDED: return "resource or structural limit exceeded";
        case MIDI_ERR_INVALID_PARAMETER: return "invalid parameter";
        case MIDI_ERR_ARITHMETIC_OVERFLOW: return "integer arithmetic overflow";
        case MIDI_ERR_TRACK_LENGTH_MISMATCH: return "track length or EndOfTrack mismatch";
        case MIDI_ERR_ALLOC: return "memory allocation failed";
        default: return "unknown midi_core error";
    }
}

static int checked_add_size(size_t a, size_t b, size_t *out) {
    if (SIZE_MAX - a < b) {
        return 0;
    }
    *out = a + b;
    return 1;
}

static int checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static void zero_bytes_volatile(void *ptr, size_t byte_len) {
    volatile unsigned char *vp;
    size_t i;
    if (ptr == NULL || byte_len == 0u) {
        return;
    }
    vp = (volatile unsigned char *)ptr;
    for (i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

void midi_free_bytes(uint8_t **buf, size_t len) {
    if (buf == NULL || *buf == NULL) {
        return;
    }
    if (len > 0u) {
        zero_bytes_volatile(*buf, len);
    }
    free(*buf);
    *buf = NULL;
}

static midi_error_t copy_bytes_checked(const uint8_t *src,
                                       size_t len,
                                       uint8_t **out_buf) {
    uint8_t *copy;
    *out_buf = NULL;
    if (len == 0u) {
        return MIDI_OK;
    }
    if (src == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    copy = (uint8_t *)malloc(len);
    if (copy == NULL) {
        return MIDI_ERR_ALLOC;
    }
    memcpy(copy, src, len);
    *out_buf = copy;
    return MIDI_OK;
}

/* ================================================================== */
/* Portable 128-bit Unsigned Arithmetic (zero __int128)               */
/* ================================================================== */

typedef struct {
    uint64_t hi;
    uint64_t lo;
} u128_t;

static u128_t u128_from_u64(uint64_t x) {
    u128_t r;
    r.hi = 0u;
    r.lo = x;
    return r;
}

static int u128_cmp(u128_t a, u128_t b) {
    if (a.hi < b.hi) return -1;
    if (a.hi > b.hi) return 1;
    if (a.lo < b.lo) return -1;
    if (a.lo > b.lo) return 1;
    return 0;
}

static u128_t u128_sub(u128_t a, u128_t b) {
    u128_t r;
    uint64_t borrow = (a.lo < b.lo) ? 1u : 0u;
    r.lo = a.lo - b.lo;
    r.hi = a.hi - b.hi - borrow;
    return r;
}

static int u128_add_checked(u128_t a, u128_t b, u128_t *out) {
    uint64_t lo = a.lo + b.lo;
    uint64_t carry = (lo < a.lo) ? 1u : 0u;
    uint64_t hi;
    if (a.hi > UINT64_MAX - b.hi) {
        return 0;
    }
    hi = a.hi + b.hi;
    if (hi > UINT64_MAX - carry) {
        return 0;
    }
    hi += carry;
    out->hi = hi;
    out->lo = lo;
    return 1;
}

static u128_t u128_mul_u64_pair(uint64_t a, uint64_t b) {
    uint64_t a0 = a & UINT64_C(0xFFFFFFFF);
    uint64_t a1 = a >> 32;
    uint64_t b0 = b & UINT64_C(0xFFFFFFFF);
    uint64_t b1 = b >> 32;
    uint64_t p00 = a0 * b0;
    uint64_t p01 = a0 * b1;
    uint64_t p10 = a1 * b0;
    uint64_t p11 = a1 * b1;
    uint64_t mid = (p00 >> 32) + (p01 & UINT64_C(0xFFFFFFFF)) +
                   (p10 & UINT64_C(0xFFFFFFFF));
    u128_t r;
    r.lo = (p00 & UINT64_C(0xFFFFFFFF)) | (mid << 32);
    r.hi = p11 + (p01 >> 32) + (p10 >> 32) + (mid >> 32);
    return r;
}

static int u128_mul_u64_checked(u128_t a, uint64_t b, u128_t *out) {
    u128_t lo_prod = u128_mul_u64_pair(a.lo, b);
    u128_t hi_prod = u128_mul_u64_pair(a.hi, b);
    u128_t shifted;
    if (hi_prod.hi != 0u) {
        return 0;
    }
    shifted.hi = hi_prod.lo;
    shifted.lo = 0u;
    return u128_add_checked(lo_prod, shifted, out);
}

static int u128_div_u64(u128_t n, uint64_t d, u128_t *q_out) {
    u128_t d128;
    u128_t q;
    u128_t r;
    int i;
    if (d == 0u) {
        return 0;
    }
    d128 = u128_from_u64(d);
    q.hi = 0u;
    q.lo = 0u;
    r.hi = 0u;
    r.lo = 0u;
    for (i = 127; i >= 0; --i) {
        uint64_t bit;
        uint64_t r_top = r.hi >> 63;
        if (i >= 64) {
            bit = (n.hi >> (unsigned int)(i - 64)) & UINT64_C(1);
        } else {
            bit = (n.lo >> (unsigned int)i) & UINT64_C(1);
        }
        r.hi = (r.hi << 1) | (r.lo >> 63);
        r.lo = (r.lo << 1) | bit;
        if (r_top != 0u || u128_cmp(r, d128) >= 0) {
            r = u128_sub(r, d128);
            if (i >= 64) {
                q.hi |= (UINT64_C(1) << (unsigned int)(i - 64));
            } else {
                q.lo |= (UINT64_C(1) << (unsigned int)i);
            }
        }
    }
    *q_out = q;
    return 1;
}

static int u128_to_u64_checked(u128_t v, uint64_t *out) {
    if (v.hi != 0u) {
        return 0;
    }
    *out = v.lo;
    return 1;
}

/* ================================================================== */
/* Pure ISO IEEE-754 Math Helpers (zero <math.h> / -lm)              */
/* ================================================================== */

static int d_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double d_canon_zero(double x) {
    return (x == 0.0) ? 0.0 : x;
}

static double pow2i_d(int k) {
    double result = 1.0;
    double base = (k < 0) ? 0.5 : 2.0;
    unsigned int n = (k < 0)
                         ? (unsigned int)(-(k + 1)) + 1u
                         : (unsigned int)k;
    while (n > 0u) {
        if ((n & 1u) != 0u) {
            result *= base;
        }
        n >>= 1;
        if (n > 0u) {
            base *= base;
        }
    }
    return result;
}

static double d_exp2(double x) {
    const double LN2 = 0.69314718055994530942;
    double kf;
    int k;
    double f;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!d_isfinite(x)) {
        return x;
    }
    if (x >= 1024.0) {
        return DBL_MAX;
    }
    if (x < -1075.0) {
        return 0.0;
    }
    kf = (x >= 0.0) ? (x + 0.5) : (x - 0.5);
    k = (int)kf;
    f = x - (double)k;
    r = f * LN2;
    for (i = 1; i <= 17; ++i) {
        term *= r / (double)i;
        sum += term;
    }
    if (k >= 1024) {
        double v = (sum * pow2i_d(1023)) * 2.0;
        return d_isfinite(v) ? v : DBL_MAX;
    }
    return sum * pow2i_d(k);
}

static int64_t d_round_nonneg(double x) {
    int64_t t = (int64_t)x;
    double frac = x - (double)t;
    if (frac >= 0.5) {
        t += 1;
    }
    return t;
}

/* ================================================================== */
/* Big-endian read/write & growable byte buffer                       */
/* ================================================================== */

static uint16_t read_be_u16(const uint8_t *p) {
    return (uint16_t)(((uint16_t)p[0] << 8) | (uint16_t)p[1]);
}

static uint32_t read_be_u32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) |
           ((uint32_t)p[2] << 8) | (uint32_t)p[3];
}

static void write_be_u16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)((v >> 8) & 0xFFu);
    p[1] = (uint8_t)(v & 0xFFu);
}

static void write_be_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)((v >> 24) & 0xFFu);
    p[1] = (uint8_t)((v >> 16) & 0xFFu);
    p[2] = (uint8_t)((v >> 8) & 0xFFu);
    p[3] = (uint8_t)(v & 0xFFu);
}

typedef struct {
    uint8_t *data;
    size_t len;
    size_t cap;
} byte_vec_t;

static void byte_vec_free(byte_vec_t *v) {
    if (v == NULL) {
        return;
    }
    midi_free_bytes(&v->data, v->cap);
    v->len = 0u;
    v->cap = 0u;
}

static midi_error_t byte_vec_reserve(byte_vec_t *v, size_t extra) {
    size_t needed;
    size_t new_cap;
    uint8_t *new_buf;
    if (!checked_add_size(v->len, extra, &needed)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    if (needed > (size_t)MIDI_MAX_BYTES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (needed <= v->cap) {
        return MIDI_OK;
    }
    new_cap = (v->cap == 0u) ? 64u : v->cap;
    while (new_cap < needed) {
        if (new_cap > SIZE_MAX / 2u) {
            new_cap = needed;
            break;
        }
        new_cap *= 2u;
    }
    if (new_cap > (size_t)MIDI_MAX_BYTES) {
        new_cap = (size_t)MIDI_MAX_BYTES;
    }
    new_buf = (uint8_t *)malloc(new_cap);
    if (new_buf == NULL) {
        return MIDI_ERR_ALLOC;
    }
    if (v->data != NULL && v->len > 0u) {
        memcpy(new_buf, v->data, v->len);
    }
    midi_free_bytes(&v->data, v->cap);
    v->data = new_buf;
    v->cap = new_cap;
    return MIDI_OK;
}

static midi_error_t byte_vec_push_slice(byte_vec_t *v,
                                        const uint8_t *src,
                                        size_t n) {
    midi_error_t err;
    if (n == 0u) {
        return MIDI_OK;
    }
    if (src == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    err = byte_vec_reserve(v, n);
    if (err != MIDI_OK) {
        return err;
    }
    memcpy(v->data + v->len, src, n);
    v->len += n;
    return MIDI_OK;
}

static midi_error_t byte_vec_push_byte(byte_vec_t *v, uint8_t b) {
    return byte_vec_push_slice(v, &b, 1u);
}

/* ================================================================== */
/* Strict 4-Byte VLQ Codec                                          */
/* ================================================================== */

midi_error_t midi_encode_vlq(uint32_t value,
                             uint8_t out_buf[MIDI_MAX_VLQ_BYTES],
                             size_t *out_len) {
    if (out_buf == NULL || out_len == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_len = 0u;
    if (value > MIDI_MAX_VLQ_VALUE) {
        return MIDI_ERR_VLQ_OVERFLOW;
    }
    if (value < 0x80u) {
        out_buf[0] = (uint8_t)value;
        *out_len = 1u;
    } else if (value < 0x4000u) {
        out_buf[0] = (uint8_t)(((value >> 7) & 0x7Fu) | 0x80u);
        out_buf[1] = (uint8_t)(value & 0x7Fu);
        *out_len = 2u;
    } else if (value < 0x200000u) {
        out_buf[0] = (uint8_t)(((value >> 14) & 0x7Fu) | 0x80u);
        out_buf[1] = (uint8_t)(((value >> 7) & 0x7Fu) | 0x80u);
        out_buf[2] = (uint8_t)(value & 0x7Fu);
        *out_len = 3u;
    } else {
        out_buf[0] = (uint8_t)(((value >> 21) & 0x7Fu) | 0x80u);
        out_buf[1] = (uint8_t)(((value >> 14) & 0x7Fu) | 0x80u);
        out_buf[2] = (uint8_t)(((value >> 7) & 0x7Fu) | 0x80u);
        out_buf[3] = (uint8_t)(value & 0x7Fu);
        *out_len = 4u;
    }
    return MIDI_OK;
}

midi_error_t midi_decode_vlq(const uint8_t *input,
                             size_t input_len,
                             midi_vlq_decoded_t *out) {
    uint32_t value = 0u;
    size_t limit;
    size_t i;
    if (out == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    out->value = 0u;
    out->consumed = 0u;
    if (input == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    limit = (input_len < (size_t)MIDI_MAX_VLQ_BYTES)
                ? input_len
                : (size_t)MIDI_MAX_VLQ_BYTES;
    for (i = 0u; i < limit; ++i) {
        uint8_t byte = input[i];
        value = (value << 7) | (uint32_t)(byte & 0x7Fu);
        if ((byte & 0x80u) == 0u) {
            out->value = value;
            out->consumed = (uint8_t)(i + 1u);
            return MIDI_OK;
        }
        if (i + 1u == (size_t)MIDI_MAX_VLQ_BYTES) {
            return MIDI_ERR_VLQ_TOO_LONG;
        }
    }
    return MIDI_ERR_UNEXPECTED_EOF;
}

/* ================================================================== */
/* MIDI 1.0 Channel, SysEx & Meta Types                               */
/* ================================================================== */

midi_error_t midi_validate_channel(uint8_t channel) {
    if (channel > 15u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

midi_error_t midi_validate_data7(uint8_t value) {
    if (value > 127u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

midi_error_t midi_validate_pitch_bend_14(uint16_t value) {
    if (value > (uint16_t)MIDI_PITCH_BEND_MAX) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

static int is_valid_channel_kind(midi_channel_msg_kind_t k) {
    return k >= MIDI_CH_NOTE_OFF && k <= MIDI_CH_PITCH_BEND;
}

midi_error_t midi_channel_msg_validate(const midi_channel_msg_t *msg) {
    if (msg == NULL || !is_valid_channel_kind(msg->kind)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (midi_validate_channel(msg->channel) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    switch (msg->kind) {
        case MIDI_CH_NOTE_OFF:
        case MIDI_CH_NOTE_ON:
        case MIDI_CH_POLY_AFTERTOUCH:
        case MIDI_CH_CONTROL_CHANGE:
            if (midi_validate_data7(msg->data1) != MIDI_OK ||
                midi_validate_data7(msg->data2) != MIDI_OK) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            return MIDI_OK;
        case MIDI_CH_PROGRAM_CHANGE:
        case MIDI_CH_CHANNEL_PRESSURE:
            return midi_validate_data7(msg->data1);
        case MIDI_CH_PITCH_BEND:
            return midi_validate_pitch_bend_14(msg->pitch_bend);
        default:
            return MIDI_ERR_INVALID_PARAMETER;
    }
}

midi_error_t midi_channel_msg_status_byte(const midi_channel_msg_t *msg,
                                          uint8_t *out_status) {
    midi_error_t err;
    uint8_t hi = 0u;
    if (out_status == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_status = 0u;
    err = midi_channel_msg_validate(msg);
    if (err != MIDI_OK) {
        return err;
    }
    switch (msg->kind) {
        case MIDI_CH_NOTE_OFF: hi = 0x80u; break;
        case MIDI_CH_NOTE_ON: hi = 0x90u; break;
        case MIDI_CH_POLY_AFTERTOUCH: hi = 0xA0u; break;
        case MIDI_CH_CONTROL_CHANGE: hi = 0xB0u; break;
        case MIDI_CH_PROGRAM_CHANGE: hi = 0xC0u; break;
        case MIDI_CH_CHANNEL_PRESSURE: hi = 0xD0u; break;
        case MIDI_CH_PITCH_BEND: hi = 0xE0u; break;
        default: return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_status = (uint8_t)(hi | msg->channel);
    return MIDI_OK;
}

midi_error_t midi_channel_msg_encode(const midi_channel_msg_t *msg,
                                     uint8_t out_buf[3],
                                     size_t *out_len) {
    uint8_t status = 0u;
    midi_error_t err;
    if (out_buf == NULL || out_len == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_len = 0u;
    err = midi_channel_msg_status_byte(msg, &status);
    if (err != MIDI_OK) {
        return err;
    }
    out_buf[0] = status;
    switch (msg->kind) {
        case MIDI_CH_NOTE_OFF:
        case MIDI_CH_NOTE_ON:
        case MIDI_CH_POLY_AFTERTOUCH:
        case MIDI_CH_CONTROL_CHANGE:
            out_buf[1] = msg->data1;
            out_buf[2] = msg->data2;
            *out_len = 3u;
            break;
        case MIDI_CH_PROGRAM_CHANGE:
        case MIDI_CH_CHANNEL_PRESSURE:
            out_buf[1] = msg->data1;
            *out_len = 2u;
            break;
        case MIDI_CH_PITCH_BEND:
            out_buf[1] = (uint8_t)(msg->pitch_bend & 0x7Fu);
            out_buf[2] = (uint8_t)((msg->pitch_bend >> 7) & 0x7Fu);
            *out_len = 3u;
            break;
        default:
            return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

static midi_error_t decode_channel_with_status(uint8_t status,
                                               const uint8_t *data,
                                               size_t data_len,
                                               midi_channel_msg_t *out_msg,
                                               size_t *out_used) {
    uint8_t kind = (uint8_t)(status & 0xF0u);
    uint8_t channel = (uint8_t)(status & 0x0Fu);
    memset(out_msg, 0, sizeof(*out_msg));
    *out_used = 0u;
    if (kind == 0x80u || kind == 0x90u || kind == 0xA0u ||
        kind == 0xB0u || kind == 0xE0u) {
        uint8_t d0;
        uint8_t d1;
        if (data_len < 2u) {
            return MIDI_ERR_UNEXPECTED_EOF;
        }
        d0 = data[0];
        d1 = data[1];
        if (d0 >= 0x80u || d1 >= 0x80u) {
            return MIDI_ERR_INVALID_DATA_BYTE;
        }
        out_msg->channel = channel;
        if (kind == 0x80u) {
            out_msg->kind = MIDI_CH_NOTE_OFF;
            out_msg->data1 = d0;
            out_msg->data2 = d1;
        } else if (kind == 0x90u) {
            out_msg->kind = MIDI_CH_NOTE_ON;
            out_msg->data1 = d0;
            out_msg->data2 = d1;
        } else if (kind == 0xA0u) {
            out_msg->kind = MIDI_CH_POLY_AFTERTOUCH;
            out_msg->data1 = d0;
            out_msg->data2 = d1;
        } else if (kind == 0xB0u) {
            out_msg->kind = MIDI_CH_CONTROL_CHANGE;
            out_msg->data1 = d0;
            out_msg->data2 = d1;
        } else {
            out_msg->kind = MIDI_CH_PITCH_BEND;
            out_msg->pitch_bend = (uint16_t)((uint16_t)d0 | ((uint16_t)d1 << 7));
        }
        *out_used = 2u;
        return MIDI_OK;
    }
    if (kind == 0xC0u || kind == 0xD0u) {
        uint8_t d0;
        if (data_len < 1u) {
            return MIDI_ERR_UNEXPECTED_EOF;
        }
        d0 = data[0];
        if (d0 >= 0x80u) {
            return MIDI_ERR_INVALID_DATA_BYTE;
        }
        out_msg->channel = channel;
        out_msg->kind = (kind == 0xC0u)
                            ? MIDI_CH_PROGRAM_CHANGE
                            : MIDI_CH_CHANNEL_PRESSURE;
        out_msg->data1 = d0;
        *out_used = 1u;
        return MIDI_OK;
    }
    return MIDI_ERR_INVALID_STATUS_BYTE;
}

midi_error_t midi_event_validate(const midi_event_t *ev) {
    if (ev == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (ev->delta_ticks > MIDI_MAX_VLQ_VALUE) {
        return MIDI_ERR_VLQ_OVERFLOW;
    }
    switch (ev->kind) {
        case MIDI_EVENT_CHANNEL:
            return midi_channel_msg_validate(&ev->channel_msg);
        case MIDI_EVENT_SYSEX:
            if (ev->sysex_kind != MIDI_SYSEX_F0 && ev->sysex_kind != MIDI_SYSEX_F7) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            if (ev->data_len > (size_t)MIDI_MAX_SYSEX_BYTES) {
                return MIDI_ERR_LIMIT_EXCEEDED;
            }
            if (ev->data_len > 0u && ev->data == NULL) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            return MIDI_OK;
        case MIDI_EVENT_META:
            if (ev->meta_type >= 0x80u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            if (ev->data_len > (size_t)MIDI_MAX_META_BYTES) {
                return MIDI_ERR_LIMIT_EXCEEDED;
            }
            if (ev->data_len > 0u && ev->data == NULL) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            if (ev->meta_type == 0x2Fu && ev->data_len != 0u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            return MIDI_OK;
        default:
            return MIDI_ERR_INVALID_PARAMETER;
    }
}

static void free_event_payload(midi_event_t *ev) {
    if (ev == NULL) {
        return;
    }
    if (ev->data != NULL) {
        midi_free_bytes(&ev->data, ev->data_len);
    }
    zero_bytes_volatile(ev, sizeof(*ev));
}

void midi_events_destroy(midi_event_t **events, size_t count) {
    size_t i;
    if (events == NULL || *events == NULL) {
        return;
    }
    for (i = 0u; i < count; ++i) {
        free_event_payload(&(*events)[i]);
    }
    free(*events);
    *events = NULL;
}

midi_error_t midi_meta_from_raw(uint8_t meta_type,
                                const uint8_t *data,
                                size_t data_len,
                                midi_meta_event_t *out) {
    midi_error_t err;
    if (out == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    memset(out, 0, sizeof(*out));
    if (meta_type >= 0x80u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (data_len > (size_t)MIDI_MAX_META_BYTES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (data_len > 0u && data == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    out->meta_type = meta_type;
    switch (meta_type) {
        case 0x2Fu:
            if (data_len != 0u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            out->kind = MIDI_META_END_OF_TRACK;
            return MIDI_OK;
        case 0x51u: {
            uint32_t us;
            if (data_len != 3u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            us = ((uint32_t)data[0] << 16) | ((uint32_t)data[1] << 8) |
                 (uint32_t)data[2];
            if (us < MIDI_MIN_TEMPO_US_PER_QUARTER) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            out->kind = MIDI_META_SET_TEMPO;
            out->microseconds_per_quarter = us;
            return MIDI_OK;
        }
        case 0x58u:
            if (data_len != 4u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            out->kind = MIDI_META_TIME_SIGNATURE;
            out->numerator = data[0];
            out->denominator_pow2 = data[1];
            out->clocks_per_click = data[2];
            out->thirty_seconds_per_quarter = data[3];
            return MIDI_OK;
        case 0x59u: {
            int8_t sf;
            if (data_len != 2u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            sf = (int8_t)data[0];
            if (sf < -7 || sf > 7 || data[1] > 1u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            out->kind = MIDI_META_KEY_SIGNATURE;
            out->sharps_flats = sf;
            out->is_minor = (data[1] != 0u) ? 1u : 0u;
            return MIDI_OK;
        }
        case 0x03u:
            out->kind = MIDI_META_TRACK_NAME;
            err = copy_bytes_checked(data, data_len, &out->data);
            if (err != MIDI_OK) {
                return err;
            }
            out->data_len = data_len;
            return MIDI_OK;
        default:
            out->kind = MIDI_META_OTHER;
            err = copy_bytes_checked(data, data_len, &out->data);
            if (err != MIDI_OK) {
                return err;
            }
            out->data_len = data_len;
            return MIDI_OK;
    }
}

midi_error_t midi_meta_to_raw(const midi_meta_event_t *meta,
                              uint8_t *out_meta_type,
                              uint8_t **out_data,
                              size_t *out_len) {
    uint8_t *buf = NULL;
    midi_error_t err;
    if (out_meta_type == NULL || out_data == NULL || out_len == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_meta_type = 0u;
    *out_data = NULL;
    *out_len = 0u;
    if (meta == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    switch (meta->kind) {
        case MIDI_META_END_OF_TRACK:
            *out_meta_type = 0x2Fu;
            return MIDI_OK;
        case MIDI_META_SET_TEMPO: {
            uint32_t us = meta->microseconds_per_quarter;
            if (us < MIDI_MIN_TEMPO_US_PER_QUARTER ||
                us > MIDI_MAX_TEMPO_US_PER_QUARTER) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            buf = (uint8_t *)malloc(3u);
            if (buf == NULL) {
                return MIDI_ERR_ALLOC;
            }
            buf[0] = (uint8_t)((us >> 16) & 0xFFu);
            buf[1] = (uint8_t)((us >> 8) & 0xFFu);
            buf[2] = (uint8_t)(us & 0xFFu);
            *out_meta_type = 0x51u;
            *out_data = buf;
            *out_len = 3u;
            return MIDI_OK;
        }
        case MIDI_META_TIME_SIGNATURE:
            buf = (uint8_t *)malloc(4u);
            if (buf == NULL) {
                return MIDI_ERR_ALLOC;
            }
            buf[0] = meta->numerator;
            buf[1] = meta->denominator_pow2;
            buf[2] = meta->clocks_per_click;
            buf[3] = meta->thirty_seconds_per_quarter;
            *out_meta_type = 0x58u;
            *out_data = buf;
            *out_len = 4u;
            return MIDI_OK;
        case MIDI_META_KEY_SIGNATURE:
            if (meta->sharps_flats < -7 || meta->sharps_flats > 7) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            buf = (uint8_t *)malloc(2u);
            if (buf == NULL) {
                return MIDI_ERR_ALLOC;
            }
            buf[0] = (uint8_t)meta->sharps_flats;
            buf[1] = meta->is_minor ? 1u : 0u;
            *out_meta_type = 0x59u;
            *out_data = buf;
            *out_len = 2u;
            return MIDI_OK;
        case MIDI_META_TRACK_NAME:
            if (meta->data_len > (size_t)MIDI_MAX_META_BYTES) {
                return MIDI_ERR_LIMIT_EXCEEDED;
            }
            err = copy_bytes_checked(meta->data, meta->data_len, &buf);
            if (err != MIDI_OK) {
                return err;
            }
            *out_meta_type = 0x03u;
            *out_data = buf;
            *out_len = meta->data_len;
            return MIDI_OK;
        case MIDI_META_OTHER:
            if (meta->meta_type >= 0x80u) {
                return MIDI_ERR_INVALID_PARAMETER;
            }
            if (meta->data_len > (size_t)MIDI_MAX_META_BYTES) {
                return MIDI_ERR_LIMIT_EXCEEDED;
            }
            err = copy_bytes_checked(meta->data, meta->data_len, &buf);
            if (err != MIDI_OK) {
                return err;
            }
            *out_meta_type = meta->meta_type;
            *out_data = buf;
            *out_len = meta->data_len;
            return MIDI_OK;
        default:
            return MIDI_ERR_INVALID_PARAMETER;
    }
}

void midi_meta_free(midi_meta_event_t *meta) {
    if (meta == NULL) {
        return;
    }
    midi_free_bytes(&meta->data, meta->data_len);
    zero_bytes_volatile(meta, sizeof(*meta));
}

/* ================================================================== */
/* Standard MIDI File (SMF Type 0 / 1 / 2) Parser & Encoder           */
/* ================================================================== */

midi_error_t midi_time_division_from_u16(uint16_t raw,
                                         midi_time_division_t *out) {
    if (out == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    memset(out, 0, sizeof(*out));
    if ((raw & 0x8000u) == 0u) {
        uint16_t ppqn = (uint16_t)(raw & 0x7FFFu);
        if (ppqn < MIDI_MIN_PPQN || ppqn > MIDI_MAX_PPQN) {
            return MIDI_ERR_INVALID_HEADER;
        }
        out->kind = MIDI_DIV_PPQN;
        out->ppqn = ppqn;
        return MIDI_OK;
    } else {
        int8_t fps_byte = (int8_t)(uint8_t)((raw >> 8) & 0xFFu);
        uint8_t subframes = (uint8_t)(raw & 0xFFu);
        midi_smpte_fps_t fps;
        switch (fps_byte) {
            case -24: fps = MIDI_SMPTE_24; break;
            case -25: fps = MIDI_SMPTE_25; break;
            case -29: fps = MIDI_SMPTE_29_DROP; break;
            case -30: fps = MIDI_SMPTE_30; break;
            default: return MIDI_ERR_INVALID_HEADER;
        }
        if (subframes == 0u) {
            return MIDI_ERR_INVALID_HEADER;
        }
        out->kind = MIDI_DIV_SMPTE;
        out->smpte_fps = fps;
        out->ticks_per_frame = subframes;
        return MIDI_OK;
    }
}

midi_error_t midi_time_division_to_u16(const midi_time_division_t *div,
                                       uint16_t *out_raw) {
    if (div == NULL || out_raw == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_raw = 0u;
    if (div->kind == MIDI_DIV_PPQN) {
        if (div->ppqn < MIDI_MIN_PPQN || div->ppqn > MIDI_MAX_PPQN) {
            return MIDI_ERR_INVALID_HEADER;
        }
        *out_raw = div->ppqn;
        return MIDI_OK;
    }
    if (div->kind == MIDI_DIV_SMPTE) {
        int8_t fps_byte;
        uint16_t hi;
        if (div->ticks_per_frame == 0u) {
            return MIDI_ERR_INVALID_HEADER;
        }
        switch (div->smpte_fps) {
            case MIDI_SMPTE_24: fps_byte = -24; break;
            case MIDI_SMPTE_25: fps_byte = -25; break;
            case MIDI_SMPTE_29_DROP: fps_byte = -29; break;
            case MIDI_SMPTE_30: fps_byte = -30; break;
            default: return MIDI_ERR_INVALID_HEADER;
        }
        hi = (uint16_t)(uint8_t)fps_byte;
        *out_raw = (uint16_t)((hi << 8) | (uint16_t)div->ticks_per_frame);
        return MIDI_OK;
    }
    return MIDI_ERR_INVALID_HEADER;
}

static midi_error_t track_append_event(midi_track_t *track,
                                       const midi_event_t *ev) {
    if (track->event_count >= track->event_capacity) {
        size_t new_cap = (track->event_capacity == 0u) ? 16u : track->event_capacity * 2u;
        size_t bytes = 0u;
        midi_event_t *new_arr;
        if (new_cap > (size_t)MIDI_MAX_EVENTS) {
            new_cap = (size_t)MIDI_MAX_EVENTS;
        }
        if (new_cap <= track->event_count) {
            return MIDI_ERR_LIMIT_EXCEEDED;
        }
        if (!checked_mul_size(new_cap, sizeof(midi_event_t), &bytes)) {
            return MIDI_ERR_ARITHMETIC_OVERFLOW;
        }
        new_arr = (midi_event_t *)calloc(new_cap, sizeof(midi_event_t));
        if (new_arr == NULL) {
            return MIDI_ERR_ALLOC;
        }
        if (track->events != NULL && track->event_count > 0u) {
            memcpy(new_arr, track->events, track->event_count * sizeof(midi_event_t));
            zero_bytes_volatile(track->events, track->event_count * sizeof(midi_event_t));
            free(track->events);
        }
        track->events = new_arr;
        track->event_capacity = new_cap;
    }
    track->events[track->event_count] = *ev;
    track->event_count += 1u;
    return MIDI_OK;
}

midi_error_t midi_file_create(midi_smf_format_t format,
                              midi_time_division_t division,
                              size_t track_count,
                              midi_file_t **out_file) {
    uint16_t div_u16 = 0u;
    midi_file_t *file;
    midi_error_t err;
    if (out_file == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_file = NULL;
    if (format < MIDI_SMF_SINGLE_TRACK || format > MIDI_SMF_MULTI_TRACK_ASYNC) {
        return MIDI_ERR_INVALID_HEADER;
    }
    err = midi_time_division_to_u16(&division, &div_u16);
    if (err != MIDI_OK) {
        return err;
    }
    if (track_count == 0u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    if (track_count > (size_t)MIDI_MAX_TRACKS) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (format == MIDI_SMF_SINGLE_TRACK && track_count != 1u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    file = (midi_file_t *)calloc(1u, sizeof(midi_file_t));
    if (file == NULL) {
        return MIDI_ERR_ALLOC;
    }
    file->tracks = (midi_track_t *)calloc(track_count, sizeof(midi_track_t));
    if (file->tracks == NULL) {
        free(file);
        return MIDI_ERR_ALLOC;
    }
    file->format = format;
    file->division = division;
    file->track_count = track_count;
    *out_file = file;
    return MIDI_OK;
}

void midi_file_destroy(midi_file_t **file) {
    size_t i;
    midi_file_t *f;
    if (file == NULL || *file == NULL) {
        return;
    }
    f = *file;
    if (f->tracks != NULL) {
        for (i = 0u; i < f->track_count; ++i) {
            if (f->tracks[i].events != NULL) {
                midi_events_destroy(&f->tracks[i].events, f->tracks[i].event_count);
            }
            zero_bytes_volatile(&f->tracks[i], sizeof(f->tracks[i]));
        }
        free(f->tracks);
    }
    zero_bytes_volatile(f, sizeof(*f));
    free(f);
    *file = NULL;
}

midi_error_t midi_track_push_channel(midi_track_t *track,
                                     uint32_t delta_ticks,
                                     const midi_channel_msg_t *msg) {
    midi_event_t ev;
    midi_error_t err;
    if (track == NULL || msg == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    memset(&ev, 0, sizeof(ev));
    ev.delta_ticks = delta_ticks;
    ev.kind = MIDI_EVENT_CHANNEL;
    ev.channel_msg = *msg;
    err = midi_event_validate(&ev);
    if (err != MIDI_OK) {
        return err;
    }
    return track_append_event(track, &ev);
}

midi_error_t midi_track_push_sysex(midi_track_t *track,
                                   uint32_t delta_ticks,
                                   midi_sysex_kind_t kind,
                                   const uint8_t *data,
                                   size_t len) {
    midi_event_t ev;
    midi_error_t err;
    if (track == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (delta_ticks > MIDI_MAX_VLQ_VALUE) {
        return MIDI_ERR_VLQ_OVERFLOW;
    }
    if (kind != MIDI_SYSEX_F0 && kind != MIDI_SYSEX_F7) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (len > (size_t)MIDI_MAX_SYSEX_BYTES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (len > 0u && data == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    memset(&ev, 0, sizeof(ev));
    ev.delta_ticks = delta_ticks;
    ev.kind = MIDI_EVENT_SYSEX;
    ev.sysex_kind = kind;
    ev.data_len = len;
    err = copy_bytes_checked(data, len, &ev.data);
    if (err != MIDI_OK) {
        return err;
    }
    err = track_append_event(track, &ev);
    if (err != MIDI_OK) {
        free_event_payload(&ev);
    }
    return err;
}

midi_error_t midi_track_push_meta(midi_track_t *track,
                                  uint32_t delta_ticks,
                                  uint8_t meta_type,
                                  const uint8_t *data,
                                  size_t len) {
    midi_event_t ev;
    midi_error_t err;
    if (track == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (delta_ticks > MIDI_MAX_VLQ_VALUE) {
        return MIDI_ERR_VLQ_OVERFLOW;
    }
    if (meta_type >= 0x80u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (len > (size_t)MIDI_MAX_META_BYTES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (len > 0u && data == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (meta_type == 0x2Fu && len != 0u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    memset(&ev, 0, sizeof(ev));
    ev.delta_ticks = delta_ticks;
    ev.kind = MIDI_EVENT_META;
    ev.meta_type = meta_type;
    ev.data_len = len;
    err = copy_bytes_checked(data, len, &ev.data);
    if (err != MIDI_OK) {
        return err;
    }
    err = track_append_event(track, &ev);
    if (err != MIDI_OK) {
        free_event_payload(&ev);
    }
    return err;
}

midi_error_t midi_file_validate(const midi_file_t *file) {
    uint16_t div_u16 = 0u;
    midi_error_t err;
    size_t total_events = 0u;
    size_t t;
    if (file == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (file->format < MIDI_SMF_SINGLE_TRACK ||
        file->format > MIDI_SMF_MULTI_TRACK_ASYNC) {
        return MIDI_ERR_INVALID_HEADER;
    }
    err = midi_time_division_to_u16(&file->division, &div_u16);
    if (err != MIDI_OK) {
        return err;
    }
    if (file->track_count == 0u || file->tracks == NULL) {
        return MIDI_ERR_INVALID_HEADER;
    }
    if (file->track_count > (size_t)MIDI_MAX_TRACKS) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (file->format == MIDI_SMF_SINGLE_TRACK && file->track_count != 1u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    for (t = 0u; t < file->track_count; ++t) {
        const midi_track_t *trk = &file->tracks[t];
        size_t e;
        if (trk->event_count == 0u || trk->events == NULL) {
            return MIDI_ERR_TRACK_LENGTH_MISMATCH;
        }
        for (e = 0u; e < trk->event_count; ++e) {
            const midi_event_t *ev = &trk->events[e];
            int is_eot;
            int is_last;
            if (!checked_add_size(total_events, 1u, &total_events)) {
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            if (total_events > (size_t)MIDI_MAX_EVENTS) {
                return MIDI_ERR_LIMIT_EXCEEDED;
            }
            err = midi_event_validate(ev);
            if (err != MIDI_OK) {
                return err;
            }
            is_eot = (ev->kind == MIDI_EVENT_META && ev->meta_type == 0x2Fu &&
                      ev->data_len == 0u);
            is_last = (e + 1u == trk->event_count);
            if (is_eot && !is_last) {
                return MIDI_ERR_TRACK_LENGTH_MISMATCH;
            }
            if (is_last && !is_eot) {
                return MIDI_ERR_TRACK_LENGTH_MISMATCH;
            }
        }
    }
    return MIDI_OK;
}

static midi_error_t parse_track(const uint8_t *track_slice,
                                size_t track_len,
                                size_t *total_events,
                                midi_track_t *out_track) {
    size_t cursor = 0u;
    int has_running_status = 0;
    uint8_t running_status = 0u;
    int saw_eot = 0;

    while (cursor < track_len) {
        midi_vlq_decoded_t delta_dec;
        midi_error_t err;
        uint8_t first;
        midi_event_t ev;

        if (saw_eot) {
            return MIDI_ERR_TRACK_LENGTH_MISMATCH;
        }
        if (*total_events >= (size_t)MIDI_MAX_EVENTS) {
            return MIDI_ERR_LIMIT_EXCEEDED;
        }
        err = midi_decode_vlq(track_slice + cursor, track_len - cursor, &delta_dec);
        if (err != MIDI_OK) {
            return err;
        }
        cursor += (size_t)delta_dec.consumed;
        if (cursor >= track_len) {
            return MIDI_ERR_UNEXPECTED_EOF;
        }

        memset(&ev, 0, sizeof(ev));
        ev.delta_ticks = delta_dec.value;
        first = track_slice[cursor];

        if (first < 0x80u) {
            size_t used = 0u;
            if (!has_running_status) {
                return MIDI_ERR_MISSING_STATUS_BYTE;
            }
            err = decode_channel_with_status(running_status,
                                             track_slice + cursor,
                                             track_len - cursor,
                                             &ev.channel_msg,
                                             &used);
            if (err != MIDI_OK) {
                return err;
            }
            cursor += used;
            ev.kind = MIDI_EVENT_CHANNEL;
        } else {
            cursor += 1u;
            if (first >= 0x80u && first <= 0xEFu) {
                size_t used = 0u;
                running_status = first;
                has_running_status = 1;
                err = decode_channel_with_status(first,
                                                 track_slice + cursor,
                                                 track_len - cursor,
                                                 &ev.channel_msg,
                                                 &used);
                if (err != MIDI_OK) {
                    return err;
                }
                cursor += used;
                ev.kind = MIDI_EVENT_CHANNEL;
            } else if (first == 0xF0u || first == 0xF7u) {
                midi_vlq_decoded_t len_dec;
                size_t payload_len;
                /* SMF spec: SysEx strictly clears running status. */
                has_running_status = 0;
                running_status = 0u;
                err = midi_decode_vlq(track_slice + cursor,
                                      track_len - cursor,
                                      &len_dec);
                if (err != MIDI_OK) {
                    return err;
                }
                cursor += (size_t)len_dec.consumed;
                payload_len = (size_t)len_dec.value;
                if (payload_len > (size_t)MIDI_MAX_SYSEX_BYTES) {
                    return MIDI_ERR_LIMIT_EXCEEDED;
                }
                if (payload_len > track_len - cursor) {
                    return MIDI_ERR_UNEXPECTED_EOF;
                }
                ev.kind = MIDI_EVENT_SYSEX;
                ev.sysex_kind = (first == 0xF0u) ? MIDI_SYSEX_F0 : MIDI_SYSEX_F7;
                ev.data_len = payload_len;
                err = copy_bytes_checked(track_slice + cursor, payload_len, &ev.data);
                if (err != MIDI_OK) {
                    return err;
                }
                cursor += payload_len;
            } else if (first == 0xFFu) {
                uint8_t meta_type;
                midi_vlq_decoded_t len_dec;
                size_t payload_len;
                /* SMF spec: Meta events strictly clear running status. */
                has_running_status = 0;
                running_status = 0u;
                if (cursor >= track_len) {
                    return MIDI_ERR_UNEXPECTED_EOF;
                }
                meta_type = track_slice[cursor];
                if (meta_type >= 0x80u) {
                    return MIDI_ERR_INVALID_DATA_BYTE;
                }
                cursor += 1u;
                err = midi_decode_vlq(track_slice + cursor,
                                      track_len - cursor,
                                      &len_dec);
                if (err != MIDI_OK) {
                    return err;
                }
                cursor += (size_t)len_dec.consumed;
                payload_len = (size_t)len_dec.value;
                if (payload_len > (size_t)MIDI_MAX_META_BYTES) {
                    return MIDI_ERR_LIMIT_EXCEEDED;
                }
                if (payload_len > track_len - cursor) {
                    return MIDI_ERR_UNEXPECTED_EOF;
                }
                if (meta_type == 0x2Fu) {
                    if (payload_len != 0u) {
                        return MIDI_ERR_TRACK_LENGTH_MISMATCH;
                    }
                    saw_eot = 1;
                }
                ev.kind = MIDI_EVENT_META;
                ev.meta_type = meta_type;
                ev.data_len = payload_len;
                err = copy_bytes_checked(track_slice + cursor, payload_len, &ev.data);
                if (err != MIDI_OK) {
                    return err;
                }
                cursor += payload_len;
            } else {
                return MIDI_ERR_INVALID_STATUS_BYTE;
            }
        }

        err = track_append_event(out_track, &ev);
        if (err != MIDI_OK) {
            free_event_payload(&ev);
            return err;
        }
        *total_events += 1u;
    }

    if (!saw_eot) {
        return MIDI_ERR_TRACK_LENGTH_MISMATCH;
    }
    return MIDI_OK;
}

midi_error_t midi_parse_smf(const uint8_t *bytes,
                            size_t len,
                            midi_file_t **out_file) {
    static const uint8_t MTHD[4] = {'M', 'T', 'h', 'd'};
    static const uint8_t MTRK[4] = {'M', 'T', 'r', 'k'};
    uint32_t header_len;
    uint16_t raw_format;
    uint16_t track_count_u16;
    size_t track_count;
    midi_smf_format_t format;
    midi_time_division_t division;
    midi_file_t *file = NULL;
    midi_error_t err;
    size_t pos = 14u;
    size_t total_events = 0u;
    size_t t;

    if (out_file == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_file = NULL;
    if (bytes == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (len > (size_t)MIDI_MAX_BYTES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (len < 14u) {
        return MIDI_ERR_UNEXPECTED_EOF;
    }
    if (memcmp(bytes, MTHD, 4u) != 0) {
        return MIDI_ERR_INVALID_HEADER;
    }
    header_len = read_be_u32(bytes + 4);
    if (header_len != 6u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    raw_format = read_be_u16(bytes + 8);
    if (raw_format > 2u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    format = (midi_smf_format_t)raw_format;
    track_count_u16 = read_be_u16(bytes + 10);
    track_count = (size_t)track_count_u16;
    if (track_count == 0u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    if (track_count > (size_t)MIDI_MAX_TRACKS) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (format == MIDI_SMF_SINGLE_TRACK && track_count != 1u) {
        return MIDI_ERR_INVALID_HEADER;
    }
    err = midi_time_division_from_u16(read_be_u16(bytes + 12), &division);
    if (err != MIDI_OK) {
        return err;
    }

    err = midi_file_create(format, division, track_count, &file);
    if (err != MIDI_OK) {
        return err;
    }

    for (t = 0u; t < track_count; ++t) {
        uint32_t declared_len_u32;
        size_t declared_len;
        size_t avail;
        if (len - pos < 8u) {
            midi_file_destroy(&file);
            return MIDI_ERR_UNEXPECTED_EOF;
        }
        if (memcmp(bytes + pos, MTRK, 4u) != 0) {
            midi_file_destroy(&file);
            return MIDI_ERR_INVALID_TRACK_HEADER;
        }
        declared_len_u32 = read_be_u32(bytes + pos + 4);
        pos += 8u;
        declared_len = (size_t)declared_len_u32;
        avail = len - pos;
        if (declared_len > avail) {
            midi_file_destroy(&file);
            return MIDI_ERR_TRACK_LENGTH_MISMATCH;
        }
        err = parse_track(bytes + pos, declared_len, &total_events, &file->tracks[t]);
        if (err != MIDI_OK) {
            midi_file_destroy(&file);
            return err;
        }
        pos += declared_len;
    }

    if (pos != len) {
        midi_file_destroy(&file);
        return MIDI_ERR_INVALID_TRACK_HEADER;
    }

    *out_file = file;
    return MIDI_OK;
}

midi_error_t midi_encode_smf(const midi_file_t *file,
                             uint8_t **out_bytes,
                             size_t *out_len) {
    static const uint8_t MTHD[4] = {'M', 'T', 'h', 'd'};
    static const uint8_t MTRK[4] = {'M', 'T', 'r', 'k'};
    uint16_t div_u16 = 0u;
    uint8_t header[14];
    byte_vec_t out;
    byte_vec_t trk_buf;
    midi_error_t err;
    size_t t;

    if (out_bytes == NULL || out_len == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_bytes = NULL;
    *out_len = 0u;
    err = midi_file_validate(file);
    if (err != MIDI_OK) {
        return err;
    }
    err = midi_time_division_to_u16(&file->division, &div_u16);
    if (err != MIDI_OK) {
        return err;
    }

    memset(&out, 0, sizeof(out));
    memset(&trk_buf, 0, sizeof(trk_buf));

    memcpy(header, MTHD, 4u);
    write_be_u32(header + 4, 6u);
    write_be_u16(header + 8, (uint16_t)file->format);
    write_be_u16(header + 10, (uint16_t)file->track_count);
    write_be_u16(header + 12, div_u16);
    err = byte_vec_push_slice(&out, header, sizeof(header));
    if (err != MIDI_OK) {
        byte_vec_free(&out);
        return err;
    }

    for (t = 0u; t < file->track_count; ++t) {
        const midi_track_t *trk = &file->tracks[t];
        uint8_t trk_hdr[8];
        size_t e;
        size_t projected = 0u;

        trk_buf.len = 0u;
        for (e = 0u; e < trk->event_count; ++e) {
            const midi_event_t *ev = &trk->events[e];
            uint8_t vlq_buf[MIDI_MAX_VLQ_BYTES];
            size_t vlq_len = 0u;

            err = midi_encode_vlq(ev->delta_ticks, vlq_buf, &vlq_len);
            if (err != MIDI_OK) {
                byte_vec_free(&trk_buf);
                byte_vec_free(&out);
                return err;
            }
            err = byte_vec_push_slice(&trk_buf, vlq_buf, vlq_len);
            if (err != MIDI_OK) {
                byte_vec_free(&trk_buf);
                byte_vec_free(&out);
                return err;
            }

            if (ev->kind == MIDI_EVENT_CHANNEL) {
                uint8_t ch_buf[3];
                size_t ch_len = 0u;
                err = midi_channel_msg_encode(&ev->channel_msg, ch_buf, &ch_len);
                if (err != MIDI_OK) {
                    byte_vec_free(&trk_buf);
                    byte_vec_free(&out);
                    return err;
                }
                err = byte_vec_push_slice(&trk_buf, ch_buf, ch_len);
            } else if (ev->kind == MIDI_EVENT_SYSEX) {
                uint8_t tag = (ev->sysex_kind == MIDI_SYSEX_F0) ? 0xF0u : 0xF7u;
                err = byte_vec_push_byte(&trk_buf, tag);
                if (err == MIDI_OK) {
                    err = midi_encode_vlq((uint32_t)ev->data_len, vlq_buf, &vlq_len);
                }
                if (err == MIDI_OK) {
                    err = byte_vec_push_slice(&trk_buf, vlq_buf, vlq_len);
                }
                if (err == MIDI_OK) {
                    err = byte_vec_push_slice(&trk_buf, ev->data, ev->data_len);
                }
            } else {
                err = byte_vec_push_byte(&trk_buf, 0xFFu);
                if (err == MIDI_OK) {
                    err = byte_vec_push_byte(&trk_buf, ev->meta_type);
                }
                if (err == MIDI_OK) {
                    err = midi_encode_vlq((uint32_t)ev->data_len, vlq_buf, &vlq_len);
                }
                if (err == MIDI_OK) {
                    err = byte_vec_push_slice(&trk_buf, vlq_buf, vlq_len);
                }
                if (err == MIDI_OK) {
                    err = byte_vec_push_slice(&trk_buf, ev->data, ev->data_len);
                }
            }
            if (err != MIDI_OK) {
                byte_vec_free(&trk_buf);
                byte_vec_free(&out);
                return err;
            }
            if (!checked_add_size(out.len, 8u, &projected) ||
                !checked_add_size(projected, trk_buf.len, &projected)) {
                byte_vec_free(&trk_buf);
                byte_vec_free(&out);
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            if (projected > (size_t)MIDI_MAX_BYTES) {
                byte_vec_free(&trk_buf);
                byte_vec_free(&out);
                return MIDI_ERR_LIMIT_EXCEEDED;
            }
        }

        if (trk_buf.len > (size_t)UINT32_MAX) {
            byte_vec_free(&trk_buf);
            byte_vec_free(&out);
            return MIDI_ERR_TRACK_LENGTH_MISMATCH;
        }
        memcpy(trk_hdr, MTRK, 4u);
        write_be_u32(trk_hdr + 4, (uint32_t)trk_buf.len);
        err = byte_vec_push_slice(&out, trk_hdr, sizeof(trk_hdr));
        if (err == MIDI_OK) {
            err = byte_vec_push_slice(&out, trk_buf.data, trk_buf.len);
        }
        if (err != MIDI_OK) {
            byte_vec_free(&trk_buf);
            byte_vec_free(&out);
            return err;
        }
    }

    byte_vec_free(&trk_buf);
    *out_bytes = out.data;
    *out_len = out.len;
    return MIDI_OK;
}

/* ================================================================== */
/* MPE (MIDI Polyphonic Expression) & Microtonal Glide                */
/* ================================================================== */

midi_error_t midi_validate_bend_range(uint8_t semitones) {
    if (semitones > MIDI_MAX_MPE_BEND_RANGE_SEMITONES) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

midi_error_t midi_mpe_zone_init(midi_mpe_zone_kind_t kind,
                                uint8_t member_channels,
                                midi_mpe_zone_config_t *out) {
    if (out == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (kind != MIDI_MPE_LOWER && kind != MIDI_MPE_UPPER) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (member_channels > 15u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    out->kind = kind;
    out->member_channels = member_channels;
    out->member_pitch_bend_range_semitones = MIDI_DEFAULT_MPE_BEND_RANGE_SEMITONES;
    out->master_pitch_bend_range_semitones = 2u;
    return MIDI_OK;
}

midi_error_t midi_mpe_zone_with_bend_ranges(midi_mpe_zone_config_t *zone,
                                            uint8_t member_semitones,
                                            uint8_t master_semitones) {
    if (zone == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (midi_validate_bend_range(member_semitones) != MIDI_OK ||
        midi_validate_bend_range(master_semitones) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    zone->member_pitch_bend_range_semitones = member_semitones;
    zone->master_pitch_bend_range_semitones = master_semitones;
    return MIDI_OK;
}

midi_error_t midi_mpe_zone_master_channel(const midi_mpe_zone_config_t *zone,
                                          uint8_t *out_ch) {
    if (zone == NULL || out_ch == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (zone->kind == MIDI_MPE_LOWER) {
        *out_ch = 0u;
        return MIDI_OK;
    }
    if (zone->kind == MIDI_MPE_UPPER) {
        *out_ch = 15u;
        return MIDI_OK;
    }
    return MIDI_ERR_INVALID_PARAMETER;
}

int midi_mpe_zone_contains_member(const midi_mpe_zone_config_t *zone,
                                  uint8_t channel) {
    if (zone == NULL || zone->member_channels == 0u ||
        zone->member_channels > 15u || channel > 15u) {
        return 0;
    }
    if (zone->kind == MIDI_MPE_LOWER) {
        return (channel >= 1u && channel <= zone->member_channels) ? 1 : 0;
    }
    if (zone->kind == MIDI_MPE_UPPER) {
        uint8_t low = (uint8_t)(15u - zone->member_channels);
        return (channel >= low && channel <= 14u) ? 1 : 0;
    }
    return 0;
}

midi_error_t midi_mpe_config_init(const midi_mpe_zone_config_t *lower,
                                  const midi_mpe_zone_config_t *upper,
                                  midi_mpe_config_t *out) {
    uint16_t l_cnt = 0u;
    uint16_t u_cnt = 0u;
    if (out == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    memset(out, 0, sizeof(*out));
    if (lower != NULL) {
        if (lower->kind != MIDI_MPE_LOWER || lower->member_channels > 15u ||
            midi_validate_bend_range(lower->member_pitch_bend_range_semitones) != MIDI_OK ||
            midi_validate_bend_range(lower->master_pitch_bend_range_semitones) != MIDI_OK) {
            return MIDI_ERR_INVALID_PARAMETER;
        }
        l_cnt = lower->member_channels;
    }
    if (upper != NULL) {
        if (upper->kind != MIDI_MPE_UPPER || upper->member_channels > 15u ||
            midi_validate_bend_range(upper->member_pitch_bend_range_semitones) != MIDI_OK ||
            midi_validate_bend_range(upper->master_pitch_bend_range_semitones) != MIDI_OK) {
            return MIDI_ERR_INVALID_PARAMETER;
        }
        u_cnt = upper->member_channels;
    }
    if (l_cnt > 0u && u_cnt > 0u && (l_cnt + u_cnt) > 14u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (lower != NULL && lower->member_channels > 0u) {
        out->has_lower = 1;
        out->lower = *lower;
    }
    if (upper != NULL && upper->member_channels > 0u) {
        out->has_upper = 1;
        out->upper = *upper;
    }
    return MIDI_OK;
}

void midi_mpe_config_default_lower_15(midi_mpe_config_t *out) {
    if (out == NULL) {
        return;
    }
    memset(out, 0, sizeof(*out));
    out->has_lower = 1;
    out->lower.kind = MIDI_MPE_LOWER;
    out->lower.member_channels = 15u;
    out->lower.member_pitch_bend_range_semitones = MIDI_DEFAULT_MPE_BEND_RANGE_SEMITONES;
    out->lower.master_pitch_bend_range_semitones = 2u;
}

midi_error_t midi_mpe_config_bend_range_for_channel(const midi_mpe_config_t *cfg,
                                                    uint8_t channel,
                                                    uint8_t *out_range) {
    if (cfg == NULL || out_range == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (midi_validate_channel(channel) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (cfg->has_lower) {
        if (channel == 0u) {
            *out_range = cfg->lower.master_pitch_bend_range_semitones;
            return MIDI_OK;
        }
        if (midi_mpe_zone_contains_member(&cfg->lower, channel)) {
            *out_range = cfg->lower.member_pitch_bend_range_semitones;
            return MIDI_OK;
        }
    }
    if (cfg->has_upper) {
        if (channel == 15u) {
            *out_range = cfg->upper.master_pitch_bend_range_semitones;
            return MIDI_OK;
        }
        if (midi_mpe_zone_contains_member(&cfg->upper, channel)) {
            *out_range = cfg->upper.member_pitch_bend_range_semitones;
            return MIDI_OK;
        }
    }
    *out_range = 2u;
    return MIDI_OK;
}

midi_error_t midi_mpe_encode_mcm_messages(const midi_mpe_zone_config_t *zone,
                                          midi_channel_msg_t out_msgs[3]) {
    uint8_t ch = 0u;
    midi_error_t err;
    if (zone == NULL || out_msgs == NULL || zone->member_channels > 15u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    err = midi_mpe_zone_master_channel(zone, &ch);
    if (err != MIDI_OK) {
        return err;
    }
    memset(out_msgs, 0, 3u * sizeof(midi_channel_msg_t));
    out_msgs[0].kind = MIDI_CH_CONTROL_CHANGE;
    out_msgs[0].channel = ch;
    out_msgs[0].data1 = 101u;
    out_msgs[0].data2 = 0u;

    out_msgs[1].kind = MIDI_CH_CONTROL_CHANGE;
    out_msgs[1].channel = ch;
    out_msgs[1].data1 = 100u;
    out_msgs[1].data2 = 6u;

    out_msgs[2].kind = MIDI_CH_CONTROL_CHANGE;
    out_msgs[2].channel = ch;
    out_msgs[2].data1 = 6u;
    out_msgs[2].data2 = zone->member_channels;
    return MIDI_OK;
}

midi_error_t midi_mpe_pitch_bend_cents_x1000(uint16_t bend_14,
                                             uint8_t bend_range_semitones,
                                             int64_t *out_cents_x1000) {
    int64_t centered;
    int64_t scaled;
    if (out_cents_x1000 == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_cents_x1000 = 0;
    if (bend_14 > (uint16_t)MIDI_PITCH_BEND_MAX) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (midi_validate_bend_range(bend_range_semitones) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    centered = (int64_t)bend_14 - (int64_t)MIDI_PITCH_BEND_CENTER;
    scaled = centered * (int64_t)bend_range_semitones * INT64_C(100000);
    *out_cents_x1000 = scaled / (int64_t)MIDI_PITCH_BEND_CENTER;
    return MIDI_OK;
}

midi_error_t midi_mpe_pitch_bend_semitones(uint16_t bend_14,
                                           uint8_t bend_range_semitones,
                                           double *out_semitones) {
    int64_t millicents = 0;
    midi_error_t err;
    if (out_semitones == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_semitones = 0.0;
    err = midi_mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones, &millicents);
    if (err != MIDI_OK) {
        return err;
    }
    *out_semitones = d_canon_zero((double)millicents / 100000.0);
    return MIDI_OK;
}

midi_error_t midi_mpe_note_frequency_hz(uint8_t note,
                                        uint16_t bend_14,
                                        uint8_t bend_range_semitones,
                                        double a4_hz,
                                        double *out_hz) {
    double bend_semis = 0.0;
    double total_semis;
    double freq;
    midi_error_t err;
    if (out_hz == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_hz = 0.0;
    if (note > 127u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    /* Bounds checked strictly before any floating-point arithmetic. */
    if (!d_isfinite(a4_hz) || a4_hz < 1.0e-30 || a4_hz > 100000.0) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    err = midi_mpe_pitch_bend_semitones(bend_14, bend_range_semitones, &bend_semis);
    if (err != MIDI_OK) {
        return err;
    }
    total_semis = ((double)note - 69.0) + bend_semis;
    freq = a4_hz * d_exp2(total_semis / 12.0);
    if (!d_isfinite(freq) || freq < 0.0) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (freq < 1.0e-30) {
        freq = 0.0;
    }
    *out_hz = d_canon_zero(freq);
    return MIDI_OK;
}

midi_error_t midi_semitones_to_pitch_bend_14(double semitones_offset,
                                             uint8_t bend_range_semitones,
                                             uint16_t *out_bend) {
    double norm;
    double raw_d;
    int64_t raw;
    if (out_bend == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_bend = 0u;
    if (!d_isfinite(semitones_offset)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (bend_range_semitones == 0u ||
        bend_range_semitones > MIDI_MAX_MPE_BEND_RANGE_SEMITONES) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    /* FTZ and -0.0 canonicalization applied after finiteness & domain validation. */
    if (semitones_offset > -1.0e-30 && semitones_offset < 1.0e-30) {
        semitones_offset = 0.0;
    }
    norm = semitones_offset / (double)bend_range_semitones;
    if (norm < -1.0) norm = -1.0;
    if (norm > 1.0) norm = 1.0;
    raw_d = (double)MIDI_PITCH_BEND_CENTER + norm * (double)MIDI_PITCH_BEND_CENTER;
    if (raw_d <= 0.0) {
        *out_bend = 0u;
        return MIDI_OK;
    }
    if (raw_d >= (double)MIDI_PITCH_BEND_MAX) {
        *out_bend = MIDI_PITCH_BEND_MAX;
        return MIDI_OK;
    }
    raw = d_round_nonneg(raw_d);
    if (raw <= 0) {
        *out_bend = 0u;
    } else if (raw >= (int64_t)MIDI_PITCH_BEND_MAX) {
        *out_bend = MIDI_PITCH_BEND_MAX;
    } else {
        *out_bend = (uint16_t)raw;
    }
    return MIDI_OK;
}

midi_error_t midi_encode_meend_glide(uint8_t channel,
                                     double start_semitones,
                                     double end_semitones,
                                     uint8_t bend_range_semitones,
                                     size_t steps,
                                     uint32_t step_delta_ticks,
                                     midi_event_t **out_events,
                                     size_t *out_count) {
    midi_event_t *events = NULL;
    uint16_t probe = 0u;
    midi_error_t err;
    double denom;
    size_t i;

    if (out_events == NULL || out_count == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_events = NULL;
    *out_count = 0u;

    if (midi_validate_channel(channel) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!d_isfinite(start_semitones) || !d_isfinite(end_semitones)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (steps == 0u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (steps > (size_t)MIDI_MAX_EVENTS) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (step_delta_ticks > MIDI_MAX_VLQ_VALUE) {
        return MIDI_ERR_VLQ_OVERFLOW;
    }
    err = midi_semitones_to_pitch_bend_14(start_semitones, bend_range_semitones, &probe);
    if (err != MIDI_OK) {
        return err;
    }

    if (start_semitones > -1.0e-30 && start_semitones < 1.0e-30) {
        start_semitones = 0.0;
    }
    if (end_semitones > -1.0e-30 && end_semitones < 1.0e-30) {
        end_semitones = 0.0;
    }

    events = (midi_event_t *)calloc(steps, sizeof(midi_event_t));
    if (events == NULL) {
        return MIDI_ERR_ALLOC;
    }

    denom = (steps <= 1u) ? 1.0 : (double)(steps - 1u);
    for (i = 0u; i < steps; ++i) {
        double offset;
        uint16_t bend = 0u;
        if (steps == 1u || i + 1u == steps) {
            offset = end_semitones;
        } else if (i == 0u) {
            offset = start_semitones;
        } else {
            double t = (double)i / denom;
            double span = end_semitones - start_semitones;
            if (d_isfinite(span)) {
                offset = start_semitones + span * t;
            } else {
                offset = (1.0 - t) * start_semitones + t * end_semitones;
            }
        }
        err = midi_semitones_to_pitch_bend_14(offset, bend_range_semitones, &bend);
        if (err != MIDI_OK) {
            midi_events_destroy(&events, steps);
            return err;
        }
        events[i].delta_ticks = (i == 0u) ? 0u : step_delta_ticks;
        events[i].kind = MIDI_EVENT_CHANNEL;
        events[i].channel_msg.kind = MIDI_CH_PITCH_BEND;
        events[i].channel_msg.channel = channel;
        events[i].channel_msg.pitch_bend = bend;
    }

    *out_events = events;
    *out_count = steps;
    return MIDI_OK;
}

midi_error_t midi_mpe_processor_create(const midi_mpe_config_t *config,
                                       midi_mpe_processor_t **out_proc) {
    midi_mpe_config_t validated;
    midi_mpe_processor_t *proc;
    midi_error_t err;
    size_t i;
    if (out_proc == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_proc = NULL;
    memset(&validated, 0, sizeof(validated));
    if (config != NULL) {
        const midi_mpe_zone_config_t *l = config->has_lower ? &config->lower : NULL;
        const midi_mpe_zone_config_t *u = config->has_upper ? &config->upper : NULL;
        err = midi_mpe_config_init(l, u, &validated);
        if (err != MIDI_OK) {
            return err;
        }
    }
    proc = (midi_mpe_processor_t *)calloc(1u, sizeof(midi_mpe_processor_t));
    if (proc == NULL) {
        return MIDI_ERR_ALLOC;
    }
    proc->config = validated;
    for (i = 0u; i < 16u; ++i) {
        proc->channels[i].channel = (uint8_t)i;
        proc->channels[i].pitch_bend_14 = MIDI_PITCH_BEND_CENTER;
        proc->channels[i].slide_cc74 = 64u;
        proc->rpn_msb[i] = 127u;
        proc->rpn_lsb[i] = 127u;
    }
    *out_proc = proc;
    return MIDI_OK;
}

void midi_mpe_processor_destroy(midi_mpe_processor_t **proc) {
    if (proc == NULL || *proc == NULL) {
        return;
    }
    zero_bytes_volatile(*proc, sizeof(midi_mpe_processor_t));
    free(*proc);
    *proc = NULL;
}

static midi_error_t apply_rpn_data_msb(midi_mpe_processor_t *proc,
                                       uint8_t channel,
                                       uint8_t value) {
    uint8_t msb = proc->rpn_msb[channel];
    uint8_t lsb = proc->rpn_lsb[channel];
    if (msb == 0u && lsb == 6u) {
        if (channel == 0u) {
            midi_mpe_zone_config_t next_lower;
            midi_mpe_zone_config_t next_upper = proc->config.upper;
            int has_next_lower = 0;
            int has_next_upper = proc->config.has_upper;
            memset(&next_lower, 0, sizeof(next_lower));
            if (value > 0u) {
                uint8_t cnt = (value > 15u) ? 15u : value;
                midi_error_t err = midi_mpe_zone_init(MIDI_MPE_LOWER, cnt, &next_lower);
                if (err != MIDI_OK) return err;
                has_next_lower = 1;
            }
            if (has_next_lower && has_next_upper &&
                (uint16_t)next_lower.member_channels +
                (uint16_t)next_upper.member_channels > 14u) {
                uint8_t avail = (next_lower.member_channels >= 14u)
                                    ? 0u
                                    : (uint8_t)(14u - next_lower.member_channels);
                if (avail == 0u) {
                    has_next_upper = 0;
                } else {
                    next_upper.member_channels = avail;
                }
            }
            return midi_mpe_config_init(has_next_lower ? &next_lower : NULL,
                                        has_next_upper ? &next_upper : NULL,
                                        &proc->config);
        } else if (channel == 15u) {
            midi_mpe_zone_config_t next_upper;
            midi_mpe_zone_config_t next_lower = proc->config.lower;
            int has_next_upper = 0;
            int has_next_lower = proc->config.has_lower;
            memset(&next_upper, 0, sizeof(next_upper));
            if (value > 0u) {
                uint8_t cnt = (value > 15u) ? 15u : value;
                midi_error_t err = midi_mpe_zone_init(MIDI_MPE_UPPER, cnt, &next_upper);
                if (err != MIDI_OK) return err;
                has_next_upper = 1;
            }
            if (has_next_lower && has_next_upper &&
                (uint16_t)next_lower.member_channels +
                (uint16_t)next_upper.member_channels > 14u) {
                uint8_t avail = (next_upper.member_channels >= 14u)
                                    ? 0u
                                    : (uint8_t)(14u - next_upper.member_channels);
                if (avail == 0u) {
                    has_next_lower = 0;
                } else {
                    next_lower.member_channels = avail;
                }
            }
            return midi_mpe_config_init(has_next_lower ? &next_lower : NULL,
                                        has_next_upper ? &next_upper : NULL,
                                        &proc->config);
        }
    } else if (msb == 0u && lsb == 0u) {
        uint8_t clamped = (value > MIDI_MAX_MPE_BEND_RANGE_SEMITONES)
                              ? MIDI_MAX_MPE_BEND_RANGE_SEMITONES
                              : value;
        if (proc->config.has_lower) {
            if (channel == 0u) {
                proc->config.lower.master_pitch_bend_range_semitones = clamped;
            } else if (midi_mpe_zone_contains_member(&proc->config.lower, channel)) {
                proc->config.lower.member_pitch_bend_range_semitones = clamped;
            }
        }
        if (proc->config.has_upper) {
            if (channel == 15u) {
                proc->config.upper.master_pitch_bend_range_semitones = clamped;
            } else if (midi_mpe_zone_contains_member(&proc->config.upper, channel)) {
                proc->config.upper.member_pitch_bend_range_semitones = clamped;
            }
        }
    }
    return MIDI_OK;
}

midi_error_t midi_mpe_processor_process(midi_mpe_processor_t *proc,
                                        const midi_channel_msg_t *msg) {
    midi_error_t err;
    uint8_t ch;
    if (proc == NULL || msg == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    err = midi_channel_msg_validate(msg);
    if (err != MIDI_OK) {
        return err;
    }
    ch = msg->channel;
    switch (msg->kind) {
        case MIDI_CH_NOTE_ON:
            if (msg->data2 == 0u) {
                proc->channels[ch].active = 0u;
                proc->channels[ch].velocity = 0u;
            } else {
                proc->channels[ch].active = 1u;
                proc->channels[ch].note = msg->data1;
                proc->channels[ch].velocity = msg->data2;
            }
            break;
        case MIDI_CH_NOTE_OFF:
            proc->channels[ch].active = 0u;
            proc->channels[ch].velocity = 0u;
            break;
        case MIDI_CH_PITCH_BEND:
            proc->channels[ch].pitch_bend_14 = msg->pitch_bend;
            break;
        case MIDI_CH_CHANNEL_PRESSURE:
            proc->channels[ch].pressure = msg->data1;
            break;
        case MIDI_CH_CONTROL_CHANGE:
            if (msg->data1 == 74u) {
                proc->channels[ch].slide_cc74 = msg->data2;
            } else if (msg->data1 == 98u || msg->data1 == 99u) {
                proc->rpn_msb[ch] = 127u;
                proc->rpn_lsb[ch] = 127u;
            } else if (msg->data1 == 101u) {
                proc->rpn_msb[ch] = msg->data2;
            } else if (msg->data1 == 100u) {
                proc->rpn_lsb[ch] = msg->data2;
            } else if (msg->data1 == 6u) {
                return apply_rpn_data_msb(proc, ch, msg->data2);
            } else if (msg->data1 == 123u) {
                proc->channels[ch].active = 0u;
            }
            break;
        case MIDI_CH_POLY_AFTERTOUCH:
        case MIDI_CH_PROGRAM_CHANGE:
        default:
            break;
    }
    return MIDI_OK;
}

midi_error_t midi_mpe_processor_channel_state(const midi_mpe_processor_t *proc,
                                              uint8_t channel,
                                              midi_mpe_member_state_t *out_state) {
    if (proc == NULL || out_state == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (midi_validate_channel(channel) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_state = proc->channels[channel];
    return MIDI_OK;
}

midi_error_t midi_mpe_processor_active_channels(const midi_mpe_processor_t *proc,
                                                midi_mpe_member_state_t out_states[16],
                                                size_t *out_count) {
    size_t i;
    size_t n = 0u;
    if (proc == NULL || out_states == NULL || out_count == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    for (i = 0u; i < 16u; ++i) {
        if (proc->channels[i].active != 0u) {
            out_states[n++] = proc->channels[i];
        }
    }
    *out_count = n;
    return MIDI_OK;
}

/* ================================================================== */
/* Exact Tempo-Map & Timing Conversions                               */
/* ================================================================== */

midi_error_t midi_validate_ppqn(uint16_t ppqn) {
    if (ppqn < MIDI_MIN_PPQN || ppqn > MIDI_MAX_PPQN) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

midi_error_t midi_validate_tempo_us(uint32_t us_per_quarter) {
    if (us_per_quarter < MIDI_MIN_TEMPO_US_PER_QUARTER ||
        us_per_quarter > MIDI_MAX_TEMPO_US_PER_QUARTER) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

midi_error_t midi_validate_sample_rate(uint32_t sample_rate_hz) {
    if (sample_rate_hz < MIDI_MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > MIDI_MAX_SAMPLE_RATE_HZ) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    return MIDI_OK;
}

midi_error_t midi_bpm_to_us_per_quarter(double bpm, uint32_t *out_us) {
    double ratio;
    int64_t rounded;
    if (out_us == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_us = 0u;
    if (!d_isfinite(bpm) || bpm <= 0.0) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    ratio = 60000000.0 / bpm;
    if (!d_isfinite(ratio) || ratio < 0.5 ||
        ratio > (double)MIDI_MAX_TEMPO_US_PER_QUARTER + 0.5) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    rounded = d_round_nonneg(ratio);
    if (rounded < (int64_t)MIDI_MIN_TEMPO_US_PER_QUARTER ||
        rounded > (int64_t)MIDI_MAX_TEMPO_US_PER_QUARTER) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_us = (uint32_t)rounded;
    return MIDI_OK;
}

midi_error_t midi_ticks_to_micros_checked(uint64_t delta_ticks,
                                          uint16_t ppqn,
                                          uint32_t us_per_quarter,
                                          uint64_t *out_micros) {
    u128_t num;
    u128_t q;
    if (out_micros == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_micros = 0u;
    if (midi_validate_ppqn(ppqn) != MIDI_OK ||
        midi_validate_tempo_us(us_per_quarter) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    num = u128_mul_u64_pair(delta_ticks, (uint64_t)us_per_quarter);
    if (!u128_div_u64(num, (uint64_t)ppqn, &q)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!u128_to_u64_checked(q, out_micros)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    return MIDI_OK;
}

midi_error_t midi_ticks_to_samples_checked(uint64_t delta_ticks,
                                           uint16_t ppqn,
                                           uint32_t us_per_quarter,
                                           uint32_t sample_rate_hz,
                                           uint64_t *out_samples) {
    u128_t num;
    u128_t q;
    uint64_t den;
    if (out_samples == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_samples = 0u;
    if (midi_validate_ppqn(ppqn) != MIDI_OK ||
        midi_validate_tempo_us(us_per_quarter) != MIDI_OK ||
        midi_validate_sample_rate(sample_rate_hz) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    num = u128_mul_u64_pair(delta_ticks, (uint64_t)us_per_quarter);
    if (!u128_mul_u64_checked(num, (uint64_t)sample_rate_hz, &num)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    den = (uint64_t)ppqn * UINT64_C(1000000);
    if (!u128_div_u64(num, den, &q)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!u128_to_u64_checked(q, out_samples)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    return MIDI_OK;
}

midi_error_t midi_micros_to_ticks_checked(uint64_t micros,
                                          uint16_t ppqn,
                                          uint32_t us_per_quarter,
                                          uint64_t *out_ticks) {
    u128_t num;
    u128_t q;
    if (out_ticks == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_ticks = 0u;
    if (midi_validate_ppqn(ppqn) != MIDI_OK ||
        midi_validate_tempo_us(us_per_quarter) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    num = u128_mul_u64_pair(micros, (uint64_t)ppqn);
    if (!u128_div_u64(num, (uint64_t)us_per_quarter, &q)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!u128_to_u64_checked(q, out_ticks)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    return MIDI_OK;
}

midi_error_t midi_samples_to_ticks_checked(uint64_t samples,
                                           uint16_t ppqn,
                                           uint32_t us_per_quarter,
                                           uint32_t sample_rate_hz,
                                           uint64_t *out_ticks) {
    u128_t num;
    u128_t q;
    uint64_t den;
    if (out_ticks == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_ticks = 0u;
    if (midi_validate_ppqn(ppqn) != MIDI_OK ||
        midi_validate_tempo_us(us_per_quarter) != MIDI_OK ||
        midi_validate_sample_rate(sample_rate_hz) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    num = u128_mul_u64_pair(samples, (uint64_t)ppqn);
    if (!u128_mul_u64_checked(num, UINT64_C(1000000), &num)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    den = (uint64_t)us_per_quarter * (uint64_t)sample_rate_hz;
    if (!u128_div_u64(num, den, &q)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!u128_to_u64_checked(q, out_ticks)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    return MIDI_OK;
}

midi_error_t midi_tempo_map_create(uint16_t ppqn,
                                   const midi_tempo_change_t *changes,
                                   size_t change_count,
                                   midi_tempo_map_t **out_map) {
    midi_tempo_change_t *buf;
    midi_tempo_map_t *map;
    size_t cap;
    size_t out_n = 0u;
    size_t i;

    if (out_map == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_map = NULL;
    if (midi_validate_ppqn(ppqn) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (change_count > (size_t)MIDI_MAX_TEMPO_CHANGES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (change_count > 0u && changes == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }

    cap = (change_count == (size_t)MIDI_MAX_TEMPO_CHANGES)
              ? (size_t)MIDI_MAX_TEMPO_CHANGES
              : change_count + 1u;
    buf = (midi_tempo_change_t *)calloc(cap, sizeof(midi_tempo_change_t));
    if (buf == NULL) {
        return MIDI_ERR_ALLOC;
    }

    for (i = 0u; i < change_count; ++i) {
        midi_tempo_change_t entry = changes[i];
        if (midi_validate_tempo_us(entry.microseconds_per_quarter) != MIDI_OK) {
            zero_bytes_volatile(buf, cap * sizeof(midi_tempo_change_t));
            free(buf);
            return MIDI_ERR_INVALID_PARAMETER;
        }
        if (out_n > 0u) {
            if (entry.tick < buf[out_n - 1u].tick) {
                zero_bytes_volatile(buf, cap * sizeof(midi_tempo_change_t));
                free(buf);
                return MIDI_ERR_INVALID_PARAMETER;
            }
            if (entry.tick == buf[out_n - 1u].tick) {
                buf[out_n - 1u].microseconds_per_quarter = entry.microseconds_per_quarter;
                continue;
            }
        } else if (entry.tick > 0u) {
            buf[out_n].tick = 0u;
            buf[out_n].microseconds_per_quarter = MIDI_DEFAULT_TEMPO_US_PER_QUARTER;
            out_n += 1u;
        }
        if (out_n >= (size_t)MIDI_MAX_TEMPO_CHANGES) {
            zero_bytes_volatile(buf, cap * sizeof(midi_tempo_change_t));
            free(buf);
            return MIDI_ERR_LIMIT_EXCEEDED;
        }
        buf[out_n++] = entry;
    }

    if (out_n == 0u) {
        buf[out_n].tick = 0u;
        buf[out_n].microseconds_per_quarter = MIDI_DEFAULT_TEMPO_US_PER_QUARTER;
        out_n = 1u;
    }

    map = (midi_tempo_map_t *)calloc(1u, sizeof(midi_tempo_map_t));
    if (map == NULL) {
        zero_bytes_volatile(buf, cap * sizeof(midi_tempo_change_t));
        free(buf);
        return MIDI_ERR_ALLOC;
    }
    map->ticks_per_quarter = ppqn;
    map->changes = buf;
    map->change_count = out_n;
    *out_map = map;
    return MIDI_OK;
}

typedef struct {
    uint64_t tick;
    size_t seq;
    uint32_t us_per_quarter;
} indexed_tempo_t;

static int cmp_indexed_tempo(const void *a, const void *b) {
    const indexed_tempo_t *ta = (const indexed_tempo_t *)a;
    const indexed_tempo_t *tb = (const indexed_tempo_t *)b;
    if (ta->tick < tb->tick) return -1;
    if (ta->tick > tb->tick) return 1;
    if (ta->seq < tb->seq) return -1;
    if (ta->seq > tb->seq) return 1;
    return 0;
}

midi_error_t midi_tempo_map_from_midi_file(const midi_file_t *file,
                                           midi_tempo_map_t **out_map) {
    indexed_tempo_t *raw = NULL;
    midi_tempo_change_t *flat = NULL;
    size_t raw_count = 0u;
    size_t raw_cap = 0u;
    size_t t;
    midi_error_t err;

    if (out_map == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_map = NULL;
    if (file == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    err = midi_file_validate(file);
    if (err != MIDI_OK) {
        return err;
    }
    if (file->division.kind != MIDI_DIV_PPQN ||
        midi_validate_ppqn(file->division.ppqn) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }

    for (t = 0u; t < file->track_count; ++t) {
        const midi_track_t *trk = &file->tracks[t];
        uint64_t abs_tick = 0u;
        size_t e;
        if (trk->event_count > 0u && trk->events == NULL) {
            zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
            free(raw);
            return MIDI_ERR_INVALID_PARAMETER;
        }
        for (e = 0u; e < trk->event_count; ++e) {
            const midi_event_t *ev = &trk->events[e];
            if (UINT64_MAX - abs_tick < (uint64_t)ev->delta_ticks) {
                zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
                free(raw);
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            abs_tick += (uint64_t)ev->delta_ticks;
            if (ev->kind == MIDI_EVENT_META && ev->meta_type == 0x51u) {
                midi_meta_event_t meta;
                err = midi_meta_from_raw(ev->meta_type, ev->data, ev->data_len, &meta);
                if (err != MIDI_OK) {
                    zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
                    free(raw);
                    return err;
                }
                if (raw_count >= (size_t)MIDI_MAX_TEMPO_CHANGES) {
                    midi_meta_free(&meta);
                    zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
                    free(raw);
                    return MIDI_ERR_LIMIT_EXCEEDED;
                }
                if (raw_count >= raw_cap) {
                    size_t next_cap = (raw_cap == 0u) ? 16u : raw_cap * 2u;
                    indexed_tempo_t *next_buf;
                    if (next_cap > (size_t)MIDI_MAX_TEMPO_CHANGES) {
                        next_cap = (size_t)MIDI_MAX_TEMPO_CHANGES;
                    }
                    next_buf = (indexed_tempo_t *)calloc(next_cap, sizeof(indexed_tempo_t));
                    if (next_buf == NULL) {
                        midi_meta_free(&meta);
                        zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
                        free(raw);
                        return MIDI_ERR_ALLOC;
                    }
                    if (raw != NULL && raw_count > 0u) {
                        memcpy(next_buf, raw, raw_count * sizeof(indexed_tempo_t));
                        zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
                        free(raw);
                    }
                    raw = next_buf;
                    raw_cap = next_cap;
                }
                raw[raw_count].tick = abs_tick;
                raw[raw_count].seq = raw_count;
                raw[raw_count].us_per_quarter = meta.microseconds_per_quarter;
                raw_count += 1u;
                midi_meta_free(&meta);
            }
        }
    }

    if (raw_count > 0u) {
        size_t i;
        qsort(raw, raw_count, sizeof(indexed_tempo_t), cmp_indexed_tempo);
        flat = (midi_tempo_change_t *)calloc(raw_count, sizeof(midi_tempo_change_t));
        if (flat == NULL) {
            zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
            free(raw);
            return MIDI_ERR_ALLOC;
        }
        for (i = 0u; i < raw_count; ++i) {
            flat[i].tick = raw[i].tick;
            flat[i].microseconds_per_quarter = raw[i].us_per_quarter;
        }
    }

    err = midi_tempo_map_create(file->division.ppqn, flat, raw_count, out_map);
    if (flat != NULL) {
        zero_bytes_volatile(flat, raw_count * sizeof(midi_tempo_change_t));
        free(flat);
    }
    if (raw != NULL) {
        zero_bytes_volatile(raw, raw_cap * sizeof(indexed_tempo_t));
        free(raw);
    }
    return err;
}

void midi_tempo_map_destroy(midi_tempo_map_t **map) {
    midi_tempo_map_t *m;
    if (map == NULL || *map == NULL) {
        return;
    }
    m = *map;
    if (m->changes != NULL) {
        zero_bytes_volatile(m->changes, m->change_count * sizeof(midi_tempo_change_t));
        free(m->changes);
    }
    zero_bytes_volatile(m, sizeof(*m));
    free(m);
    *map = NULL;
}

static midi_error_t tempo_map_validate(const midi_tempo_map_t *map) {
    size_t i;
    if (map == NULL || map->changes == NULL || map->change_count == 0u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (map->change_count > (size_t)MIDI_MAX_TEMPO_CHANGES) {
        return MIDI_ERR_LIMIT_EXCEEDED;
    }
    if (midi_validate_ppqn(map->ticks_per_quarter) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (map->changes[0].tick != 0u) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    for (i = 0u; i < map->change_count; ++i) {
        if (midi_validate_tempo_us(map->changes[i].microseconds_per_quarter) != MIDI_OK) {
            return MIDI_ERR_INVALID_PARAMETER;
        }
        if (i > 0u && map->changes[i].tick < map->changes[i - 1u].tick) {
            return MIDI_ERR_INVALID_PARAMETER;
        }
    }
    return MIDI_OK;
}

static midi_error_t integrated_tick_us_num(const midi_tempo_map_t *map,
                                           uint64_t tick,
                                           u128_t *out_num) {
    u128_t acc = u128_from_u64(0u);
    size_t i;
    for (i = 0u; i < map->change_count; ++i) {
        uint64_t seg_start = map->changes[i].tick;
        uint64_t seg_end;
        uint64_t seg_ticks;
        u128_t term;
        if (tick <= seg_start) {
            break;
        }
        if (i + 1u < map->change_count && map->changes[i + 1u].tick < tick) {
            seg_end = map->changes[i + 1u].tick;
        } else {
            seg_end = tick;
        }
        seg_ticks = seg_end - seg_start;
        term = u128_mul_u64_pair(seg_ticks, (uint64_t)map->changes[i].microseconds_per_quarter);
        if (!u128_add_checked(acc, term, &acc)) {
            return MIDI_ERR_ARITHMETIC_OVERFLOW;
        }
    }
    *out_num = acc;
    return MIDI_OK;
}

midi_error_t midi_tempo_map_tick_to_micros(const midi_tempo_map_t *map,
                                           uint64_t tick,
                                           uint64_t *out_micros) {
    u128_t num;
    u128_t q;
    midi_error_t err;
    if (out_micros == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_micros = 0u;
    err = tempo_map_validate(map);
    if (err != MIDI_OK) {
        return err;
    }
    err = integrated_tick_us_num(map, tick, &num);
    if (err != MIDI_OK) {
        return err;
    }
    if (!u128_div_u64(num, (uint64_t)map->ticks_per_quarter, &q)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!u128_to_u64_checked(q, out_micros)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    return MIDI_OK;
}

midi_error_t midi_tempo_map_tick_to_samples(const midi_tempo_map_t *map,
                                            uint64_t tick,
                                            uint32_t sample_rate_hz,
                                            uint64_t *out_samples) {
    u128_t num;
    u128_t q;
    uint64_t den;
    midi_error_t err;
    if (out_samples == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_samples = 0u;
    err = tempo_map_validate(map);
    if (err != MIDI_OK) {
        return err;
    }
    if (midi_validate_sample_rate(sample_rate_hz) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    err = integrated_tick_us_num(map, tick, &num);
    if (err != MIDI_OK) {
        return err;
    }
    if (!u128_mul_u64_checked(num, (uint64_t)sample_rate_hz, &num)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    den = (uint64_t)map->ticks_per_quarter * UINT64_C(1000000);
    if (!u128_div_u64(num, den, &q)) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    if (!u128_to_u64_checked(q, out_samples)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    return MIDI_OK;
}

midi_error_t midi_tempo_map_micros_to_tick(const midi_tempo_map_t *map,
                                           uint64_t micros,
                                           uint64_t *out_tick) {
    u128_t target_num;
    u128_t acc = u128_from_u64(0u);
    midi_error_t err;
    size_t i;
    if (out_tick == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_tick = 0u;
    err = tempo_map_validate(map);
    if (err != MIDI_OK) {
        return err;
    }
    target_num = u128_mul_u64_pair(micros, (uint64_t)map->ticks_per_quarter);
    for (i = 0u; i < map->change_count; ++i) {
        midi_tempo_change_t cur = map->changes[i];
        uint64_t us = (uint64_t)cur.microseconds_per_quarter;
        if (midi_validate_tempo_us(cur.microseconds_per_quarter) != MIDI_OK) {
            return MIDI_ERR_INVALID_PARAMETER;
        }
        if (i + 1u < map->change_count) {
            uint64_t seg_ticks = map->changes[i + 1u].tick - cur.tick;
            u128_t seg_num = u128_mul_u64_pair(seg_ticks, us);
            u128_t end_acc;
            if (!u128_add_checked(acc, seg_num, &end_acc)) {
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            if (u128_cmp(end_acc, target_num) > 0) {
                u128_t q;
                uint64_t offset = 0u;
                u128_div_u64(u128_sub(target_num, acc), us, &q);
                if (!u128_to_u64_checked(q, &offset) ||
                    UINT64_MAX - cur.tick < offset) {
                    return MIDI_ERR_ARITHMETIC_OVERFLOW;
                }
                *out_tick = cur.tick + offset;
                return MIDI_OK;
            }
            acc = end_acc;
        } else {
            u128_t q;
            uint64_t offset = 0u;
            u128_div_u64(u128_sub(target_num, acc), us, &q);
            if (!u128_to_u64_checked(q, &offset) ||
                UINT64_MAX - cur.tick < offset) {
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            *out_tick = cur.tick + offset;
            return MIDI_OK;
        }
    }
    return MIDI_OK;
}

midi_error_t midi_tempo_map_samples_to_tick(const midi_tempo_map_t *map,
                                            uint64_t samples,
                                            uint32_t sample_rate_hz,
                                            uint64_t *out_tick) {
    u128_t target_num;
    u128_t acc = u128_from_u64(0u);
    midi_error_t err;
    size_t i;
    if (out_tick == NULL) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    *out_tick = 0u;
    err = tempo_map_validate(map);
    if (err != MIDI_OK) {
        return err;
    }
    if (midi_validate_sample_rate(sample_rate_hz) != MIDI_OK) {
        return MIDI_ERR_INVALID_PARAMETER;
    }
    target_num = u128_mul_u64_pair(samples, (uint64_t)map->ticks_per_quarter);
    if (!u128_mul_u64_checked(target_num, UINT64_C(1000000), &target_num)) {
        return MIDI_ERR_ARITHMETIC_OVERFLOW;
    }
    for (i = 0u; i < map->change_count; ++i) {
        midi_tempo_change_t cur = map->changes[i];
        uint64_t rate_factor;
        if (midi_validate_tempo_us(cur.microseconds_per_quarter) != MIDI_OK) {
            return MIDI_ERR_INVALID_PARAMETER;
        }
        rate_factor = (uint64_t)cur.microseconds_per_quarter * (uint64_t)sample_rate_hz;
        if (i + 1u < map->change_count) {
            uint64_t seg_ticks = map->changes[i + 1u].tick - cur.tick;
            u128_t seg_num = u128_mul_u64_pair(seg_ticks, rate_factor);
            u128_t end_acc;
            if (!u128_add_checked(acc, seg_num, &end_acc)) {
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            if (u128_cmp(end_acc, target_num) > 0) {
                u128_t q;
                uint64_t offset = 0u;
                u128_div_u64(u128_sub(target_num, acc), rate_factor, &q);
                if (!u128_to_u64_checked(q, &offset) ||
                    UINT64_MAX - cur.tick < offset) {
                    return MIDI_ERR_ARITHMETIC_OVERFLOW;
                }
                *out_tick = cur.tick + offset;
                return MIDI_OK;
            }
            acc = end_acc;
        } else {
            u128_t q;
            uint64_t offset = 0u;
            u128_div_u64(u128_sub(target_num, acc), rate_factor, &q);
            if (!u128_to_u64_checked(q, &offset) ||
                UINT64_MAX - cur.tick < offset) {
                return MIDI_ERR_ARITHMETIC_OVERFLOW;
            }
            *out_tick = cur.tick + offset;
            return MIDI_OK;
        }
    }
    return MIDI_OK;
}

/*
 * audio_edit_core.c — AUD01 Non-Destructive Audio Clip Editor Core (pure ISO C17).
 * ====================================================================================
 *
 * Pure ISO C17 implementation matching `code/specs/AUD01-audio-edit-core.md`
 * and `code/specs/audio-edit-core.warrant`.
 *
 * Design & Memory-Safety Guarantees:
 * - Zero recursion (CWE-674): every piece-tree operation (count, depth, validate,
 *   clone, slice, reverse, invert, scale_gain, free, render) is strictly iterative
 *   using explicit heap-allocated work stacks.
 * - Stack-safe (CWE-400 / -Wframe-larger-than=16384): all render chunk buffers,
 *   piece stacks, and LUFS gating arrays live on the heap.
 * - Volatile zero-on-free & NULL-on-destroy (CWE-415 / CWE-416).
 * - Leak-free error exits (CWE-401) & checked arithmetic (CWE-190 / CWE-789).
 * - Transactional document edits: pre-allocated undo/redo ring buffers (256 slots)
 *   plus pre-validated next piece tables guarantee atomic rollback on any error.
 */
#include "audio_edit_core.h"

#include <float.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define AEC_PI              3.14159265358979323846264338327950288
#define AEC_FRAC_PI_2       1.57079632679489661923132169163975144
#define AEC_RENDER_CHUNK    ((size_t)4096u)
#define AEC_SILENCE_DBFS    (-144.0)

/* ================================================================== */
/* Internal Piece-Table & Snapshot Structures                         */
/* ================================================================== */

typedef struct aec_piece aec_piece_t;

typedef struct {
    aec_piece_t *items;
    size_t len;
} aec_piece_list_t;

struct aec_piece {
    aec_piece_kind_t kind;
    union {
        aec_source_span_t source;
        struct {
            uint64_t len_frames;
        } silence;
        struct {
            aec_piece_list_t left;
            aec_piece_list_t right;
            uint64_t len_frames;
            aec_crossfade_curve_t curve;
            uint64_t window_start;
            uint64_t total_xfade_frames;
            bool reversed;
        } xfade;
    } data;
};

struct aec_source {
    uint32_t sample_rate_hz;
    size_t channel_count;
    uint64_t len_frames;
    double **channels;
    double *backing_data;
};

struct aec_clipboard {
    uint32_t sample_rate_hz;
    size_t channel_count;
    uint64_t len_frames;
    aec_piece_list_t pieces;
};

typedef struct {
    aec_piece_list_t pieces;
    uint64_t total_frames;
} aec_snapshot_t;

struct aec_document {
    uint32_t sample_rate_hz;
    size_t channel_count;
    aec_source_t **sources;
    size_t source_count;
    size_t source_cap;
    aec_piece_list_t pieces;
    uint64_t total_frames;
    aec_snapshot_t *undo_ring;
    size_t undo_head;
    size_t undo_len;
    aec_snapshot_t *redo_stack;
    size_t redo_len;
};

/* ================================================================== */
/* Low-Level Checked Arithmetic & Memory Hygiene                      */
/* ================================================================== */

void aec_volatile_zero(void *ptr, size_t len_bytes) {
    volatile unsigned char *p;
    size_t i;
    if (ptr == NULL || len_bytes == 0u) {
        return;
    }
    p = (volatile unsigned char *)ptr;
    for (i = 0u; i < len_bytes; ++i) {
        p[i] = 0u;
    }
}

static int aec_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double aec_abs_d(double x) {
    if (x == 0.0) {
        return 0.0;
    }
    return x < 0.0 ? -x : x;
}

static aec_error_t aec_checked_add_u64(uint64_t a, uint64_t b, uint64_t *out) {
    if (a > UINT64_MAX - b) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    *out = a + b;
    return AEC_OK;
}

static aec_error_t aec_checked_mul_u64(uint64_t a, uint64_t b, uint64_t *out) {
    if (a != 0u && b > UINT64_MAX / a) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    *out = a * b;
    return AEC_OK;
}

static aec_error_t aec_checked_add_sz(size_t a, size_t b, size_t *out) {
    if (a > SIZE_MAX - b) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    *out = a + b;
    return AEC_OK;
}

static aec_error_t aec_checked_mul_sz(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    *out = a * b;
    return AEC_OK;
}

static void *aec_calloc_checked(size_t count, size_t elem_size, aec_error_t *out_err) {
    size_t total = 0u;
    void *ptr;
    if (count == 0u || elem_size == 0u) {
        *out_err = AEC_ERR_INVALID_PARAMETER;
        return NULL;
    }
    if (aec_checked_mul_sz(count, elem_size, &total) != AEC_OK) {
        *out_err = AEC_ERR_ARITHMETIC_OVERFLOW;
        return NULL;
    }
    if (total > AEC_MAX_ALLOC_BYTES) {
        *out_err = AEC_ERR_LIMIT_EXCEEDED;
        return NULL;
    }
    ptr = calloc(count, elem_size);
    if (ptr == NULL) {
        *out_err = AEC_ERR_ALLOC;
        return NULL;
    }
    *out_err = AEC_OK;
    return ptr;
}

const char *aec_error_str(aec_error_t err) {
    switch (err) {
        case AEC_OK: return "ok";
        case AEC_ERR_INVALID_PARAMETER: return "invalid parameter";
        case AEC_ERR_ARITHMETIC_OVERFLOW: return "arithmetic overflow";
        case AEC_ERR_LIMIT_EXCEEDED: return "limit exceeded";
        case AEC_ERR_OUT_OF_BOUNDS: return "out of bounds";
        case AEC_ERR_NOT_FOUND: return "not found";
        case AEC_ERR_EMPTY_UNDO_STACK: return "empty undo stack";
        case AEC_ERR_EMPTY_REDO_STACK: return "empty redo stack";
        case AEC_ERR_PCM_EXPORT_ERROR: return "pcm export error";
        case AEC_ERR_NULL_POINTER: return "null pointer";
        case AEC_ERR_ALLOC: return "allocation failed";
        default: return "unknown error";
    }
}

aec_error_t aec_canonicalize_sample(double x, double *out_val) {
    if (out_val == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (!aec_isfinite_d(x)) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (x == 0.0 || aec_abs_d(x) < AEC_SUBNORMAL_THRESHOLD) {
        *out_val = 0.0;
    } else {
        *out_val = x;
    }
    return AEC_OK;
}

aec_error_t aec_validate_sample_rate(uint32_t sample_rate_hz) {
    if (sample_rate_hz < AEC_MIN_SAMPLE_RATE_HZ || sample_rate_hz > AEC_MAX_SAMPLE_RATE_HZ) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    return AEC_OK;
}

aec_error_t aec_validate_channel_count(size_t channel_count) {
    if (channel_count < AEC_MIN_CHANNELS) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (channel_count > AEC_MAX_CHANNELS) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    return AEC_OK;
}

aec_error_t aec_validate_gain(double gain, double *out_gain) {
    double clean = 0.0;
    aec_error_t err;
    if (out_gain == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    /* Raw bounds BEFORE FTZ: -1e-31 / -DBL_MIN must be rejected, not flushed to
     * +0.0 and accepted. -0.0 satisfies gain >= 0.0 and canonicalizes to +0.0.
     * NaN fails both comparisons and is rejected here as well. */
    if (!(gain >= 0.0 && gain <= AEC_MAX_GAIN)) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    err = aec_canonicalize_sample(gain, &clean);
    if (err != AEC_OK) {
        return err;
    }
    *out_gain = clean;
    return AEC_OK;
}

static int aec_valid_curve(aec_crossfade_curve_t curve) {
    return curve == AEC_CURVE_LINEAR ||
           curve == AEC_CURVE_EQUAL_POWER ||
           curve == AEC_CURVE_S_CURVE;
}

static int aec_valid_fade_kind(aec_fade_kind_t kind) {
    return kind == AEC_FADE_IN || kind == AEC_FADE_OUT;
}

aec_error_t aec_crossfade_gains_at(
    aec_crossfade_curve_t curve,
    uint64_t pos,
    uint64_t total_frames,
    double *out_left_gain,
    double *out_right_gain
) {
    double t;
    if (out_left_gain == NULL || out_right_gain == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (!aec_valid_curve(curve)) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (total_frames <= 1u) {
        t = 0.5;
    } else {
        uint64_t clamped = pos < (total_frames - 1u) ? pos : (total_frames - 1u);
        t = (double)clamped / (double)(total_frames - 1u);
    }
    switch (curve) {
        case AEC_CURVE_LINEAR:
            *out_left_gain = 1.0 - t;
            *out_right_gain = t;
            break;
        case AEC_CURVE_EQUAL_POWER: {
            double angle = t * AEC_FRAC_PI_2;
            *out_left_gain = cos(angle);
            *out_right_gain = sin(angle);
            break;
        }
        case AEC_CURVE_S_CURVE: {
            double s = t * t * (3.0 - 2.0 * t);
            *out_left_gain = 1.0 - s;
            *out_right_gain = s;
            break;
        }
        default:
            return AEC_ERR_INVALID_PARAMETER;
    }
    return AEC_OK;
}

/* ================================================================== */
/* 8 Exact-Domain Warrant Operations                                  */
/* ================================================================== */

aec_error_t aec_warrant_validate_range_u64(
    uint64_t start,
    uint64_t span_len,
    uint64_t total_frames,
    uint64_t *out_start,
    uint64_t *out_end
) {
    uint64_t end = 0u;
    if (out_start == NULL || out_end == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (span_len == 0u) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (total_frames > AEC_MAX_TOTAL_FRAMES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    if (aec_checked_add_u64(start, span_len, &end) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (end > total_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    *out_start = start;
    *out_end = end;
    return AEC_OK;
}

aec_error_t aec_warrant_validate_xfade_u64(
    uint64_t len_frames,
    aec_frame_count_t *out_count
) {
    if (out_count == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (len_frames == 0u) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (len_frames > AEC_MAX_XFADE_FRAMES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    out_count->frames = len_frames;
    return AEC_OK;
}

aec_error_t aec_warrant_validate_piece_budget_u64(
    uint64_t current_pieces,
    uint64_t delta_pieces,
    aec_piece_count_t *out_count
) {
    uint64_t total = 0u;
    if (out_count == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (aec_checked_add_u64(current_pieces, delta_pieces, &total) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (total > (uint64_t)AEC_MAX_PIECES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    out_count->pieces = total;
    return AEC_OK;
}

aec_error_t aec_warrant_validate_undo_depth_u64(
    uint64_t current_depth,
    aec_undo_step_t *out_step
) {
    uint64_t cap = (uint64_t)AEC_MAX_UNDO_DEPTH;
    if (out_step == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (current_depth > cap) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    if (current_depth == cap) {
        out_step->depth_after = cap;
        out_step->evicted = 1u;
    } else {
        out_step->depth_after = current_depth + 1u;
        out_step->evicted = 0u;
    }
    return AEC_OK;
}

aec_error_t aec_warrant_split_piece_bounds(
    uint64_t piece_start,
    uint64_t piece_len,
    uint64_t split_at,
    uint64_t *out_left_len,
    uint64_t *out_right_len
) {
    uint64_t piece_end = 0u;
    if (out_left_len == NULL || out_right_len == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (piece_len == 0u) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (aec_checked_add_u64(piece_start, piece_len, &piece_end) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (split_at <= piece_start || split_at >= piece_end) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    *out_left_len = split_at - piece_start;
    *out_right_len = piece_end - split_at;
    return AEC_OK;
}

aec_error_t aec_warrant_cut_length_after(
    uint64_t total_frames,
    uint64_t start,
    uint64_t span_len,
    aec_frame_count_t *out_count
) {
    uint64_t s = 0u;
    uint64_t e = 0u;
    aec_error_t err;
    if (out_count == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    err = aec_warrant_validate_range_u64(start, span_len, total_frames, &s, &e);
    if (err != AEC_OK) {
        return err;
    }
    out_count->frames = total_frames - span_len;
    return AEC_OK;
}

aec_error_t aec_warrant_paste_length_after(
    uint64_t total_frames,
    uint64_t paste_at,
    uint64_t clip_len,
    aec_frame_count_t *out_count
) {
    uint64_t next = 0u;
    if (out_count == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (clip_len == 0u) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if (total_frames > AEC_MAX_TOTAL_FRAMES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    if (paste_at > total_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    if (aec_checked_add_u64(total_frames, clip_len, &next) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (next > AEC_MAX_TOTAL_FRAMES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    out_count->frames = next;
    return AEC_OK;
}

aec_error_t aec_warrant_snap_window_bounds(
    uint64_t frame,
    uint64_t max_search_frames,
    uint64_t total_frames,
    uint64_t *out_lo,
    uint64_t *out_hi
) {
    uint64_t lo;
    uint64_t hi;
    if (out_lo == NULL || out_hi == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (total_frames > AEC_MAX_TOTAL_FRAMES || max_search_frames > AEC_MAX_SNAP_WINDOW) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    if (total_frames == 0u || frame >= total_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    lo = (frame >= max_search_frames) ? (frame - max_search_frames) : 0u;
    if (frame > UINT64_MAX - max_search_frames) {
        hi = total_frames - 1u;
    } else {
        uint64_t raw_hi = frame + max_search_frames;
        hi = raw_hi < (total_frames - 1u) ? raw_hi : (total_frames - 1u);
    }
    *out_lo = lo;
    *out_hi = hi;
    return AEC_OK;
}

/* ================================================================== */
/* AudioSource Construction & Destruction                             */
/* ================================================================== */

aec_error_t aec_source_create(
    uint32_t sample_rate_hz,
    size_t channel_count,
    size_t frame_count,
    const double *const *channels,
    aec_source_t **out_src
) {
    aec_error_t err;
    size_t total_samples = 0u;
    aec_source_t *src;
    size_t ch;
    size_t i;

    if (out_src == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    *out_src = NULL;
    if (channels == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    err = aec_validate_sample_rate(sample_rate_hz);
    if (err != AEC_OK) {
        return err;
    }
    err = aec_validate_channel_count(channel_count);
    if (err != AEC_OK) {
        return err;
    }
    if (frame_count == 0u) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    if ((uint64_t)frame_count > AEC_MAX_TOTAL_FRAMES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    for (ch = 0u; ch < channel_count; ++ch) {
        if (channels[ch] == NULL) {
            return AEC_ERR_NULL_POINTER;
        }
    }
    err = aec_checked_mul_sz(channel_count, frame_count, &total_samples);
    if (err != AEC_OK) {
        return err;
    }

    src = (aec_source_t *)aec_calloc_checked(1u, sizeof(aec_source_t), &err);
    if (src == NULL) {
        return err;
    }
    src->channels = (double **)aec_calloc_checked(channel_count, sizeof(double *), &err);
    if (src->channels == NULL) {
        aec_source_destroy(&src);
        return err;
    }
    src->backing_data = (double *)aec_calloc_checked(total_samples, sizeof(double), &err);
    if (src->backing_data == NULL) {
        aec_source_destroy(&src);
        return err;
    }

    src->sample_rate_hz = sample_rate_hz;
    src->channel_count = channel_count;
    src->len_frames = (uint64_t)frame_count;

    for (ch = 0u; ch < channel_count; ++ch) {
        double *dst_ch = src->backing_data + (ch * frame_count);
        src->channels[ch] = dst_ch;
        for (i = 0u; i < frame_count; ++i) {
            double clean = 0.0;
            err = aec_canonicalize_sample(channels[ch][i], &clean);
            if (err != AEC_OK) {
                aec_source_destroy(&src);
                return err;
            }
            if (aec_abs_d(clean) > AEC_MAX_SAMPLE_AMPLITUDE) {
                aec_source_destroy(&src);
                return AEC_ERR_INVALID_PARAMETER;
            }
            dst_ch[i] = clean;
        }
    }

    *out_src = src;
    return AEC_OK;
}

static aec_error_t aec_source_clone(const aec_source_t *src, aec_source_t **out_copy) {
    return aec_source_create(
        src->sample_rate_hz,
        src->channel_count,
        (size_t)src->len_frames,
        (const double *const *)src->channels,
        out_copy
    );
}

void aec_source_destroy(aec_source_t **src) {
    aec_source_t *s;
    if (src == NULL || *src == NULL) {
        return;
    }
    s = *src;
    if (s->backing_data != NULL && s->channel_count > 0u && s->len_frames > 0u) {
        size_t total_samples = 0u;
        size_t bytes = 0u;
        if (aec_checked_mul_sz(s->channel_count, (size_t)s->len_frames, &total_samples) == AEC_OK &&
            aec_checked_mul_sz(total_samples, sizeof(double), &bytes) == AEC_OK) {
            aec_volatile_zero(s->backing_data, bytes);
        }
        free(s->backing_data);
    }
    if (s->channels != NULL) {
        aec_volatile_zero(s->channels, s->channel_count * sizeof(double *));
        free(s->channels);
    }
    aec_volatile_zero(s, sizeof(*s));
    free(s);
    *src = NULL;
}

uint32_t aec_source_sample_rate_hz(const aec_source_t *src) {
    return src != NULL ? src->sample_rate_hz : 0u;
}

size_t aec_source_channel_count(const aec_source_t *src) {
    return src != NULL ? src->channel_count : 0u;
}

uint64_t aec_source_len_frames(const aec_source_t *src) {
    return src != NULL ? src->len_frames : 0u;
}

aec_error_t aec_source_sample_at(
    const aec_source_t *src,
    size_t channel,
    uint64_t frame,
    double *out_val
) {
    if (src == NULL || out_val == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (channel >= src->channel_count || frame >= src->len_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    *out_val = src->channels[channel][(size_t)frame];
    return AEC_OK;
}

/* ================================================================== */
/* Iterative Piece-List Primitives (Zero Recursion / CWE-674)         */
/* ================================================================== */

static uint64_t piece_len_frames(const aec_piece_t *p) {
    switch (p->kind) {
        case AEC_PIECE_SOURCE: return p->data.source.len_frames;
        case AEC_PIECE_SILENCE: return p->data.silence.len_frames;
        case AEC_PIECE_CROSSFADE: return p->data.xfade.len_frames;
        default: return 0u;
    }
}

/*
 * piece_list_free — allocation-free, strictly iterative teardown (CWE-401 / CWE-674).
 *
 * Teardown MUST NOT allocate: an out-of-memory failure while releasing memory
 * would leak every child list. So the walk uses a fixed-size cursor stack that
 * lives in this frame (FREE_STACK_CAP entries of {list, next_idx} = 16 B + 8 B
 * each, ~3 KiB, far below the 16 KiB frame limit).
 *
 * Depth invariant: every producer of piece trees (transform, apply_fade,
 * crossfade_join, comp_takes) rejects trees nested deeper than
 * AEC_MAX_XFADE_DEPTH (32) before they can be committed, and a partially built
 * tree is at most one level deeper. A crossfade child list therefore never sits
 * more than ~34 levels below the root list; FREE_STACK_CAP leaves a large margin.
 *
 * The walk is a depth-first post-order traversal: a list's backing array is
 * freed only after every crossfade child list below it has been freed. Each
 * visited child pointer is nulled in place so a (hypothetical) re-entry is safe.
 */
#define FREE_STACK_CAP ((size_t)128u)

typedef struct {
    aec_piece_list_t list;
    size_t next_idx;  /* next piece to inspect */
    int next_side;    /* 0: left child of next_idx pending, 1: right child pending */
} free_cursor_t;

static void piece_list_free(aec_piece_list_t *root) {
    free_cursor_t stack[FREE_STACK_CAP];
    size_t sp = 0u;

    if (root == NULL) {
        return;
    }
    if (root->items == NULL) {
        root->len = 0u;
        return;
    }
    stack[0].list = *root;
    stack[0].next_idx = 0u;
    stack[0].next_side = 0;
    sp = 1u;
    root->items = NULL;
    root->len = 0u;

    while (sp > 0u) {
        free_cursor_t *cur = &stack[sp - 1u];
        int descended = 0;

        while (cur->next_idx < cur->list.len) {
            aec_piece_t *p = &cur->list.items[cur->next_idx];
            if (p->kind == AEC_PIECE_CROSSFADE) {
                aec_piece_list_t *child = (cur->next_side == 0)
                    ? &p->data.xfade.left
                    : &p->data.xfade.right;
                if (cur->next_side == 0) {
                    cur->next_side = 1;
                } else {
                    cur->next_side = 0;
                    cur->next_idx++;
                }
                if (child->items != NULL) {
                    if (sp >= FREE_STACK_CAP) {
                        /* Unreachable under the depth invariant above; if a
                         * corrupted tree ever got here, refuse to descend
                         * further rather than overflow the cursor stack. */
                        continue;
                    }
                    stack[sp].list = *child;
                    stack[sp].next_idx = 0u;
                    stack[sp].next_side = 0;
                    child->items = NULL;
                    child->len = 0u;
                    sp++;
                    descended = 1;
                    break;
                }
            } else {
                cur->next_idx++;
            }
        }
        if (descended) {
            continue;
        }
        /* All children released: free this list's own array and pop. */
        aec_volatile_zero(cur->list.items, cur->list.len * sizeof(aec_piece_t));
        free(cur->list.items);
        cur->list.items = NULL;
        cur->list.len = 0u;
        sp--;
    }
}

typedef struct {
    const aec_piece_t *piece;
    size_t depth;
} piece_visit_t;

static aec_error_t piece_list_node_count_and_depth(
    const aec_piece_list_t *list,
    size_t *out_nodes,
    size_t *out_max_depth
) {
    piece_visit_t *stack = NULL;
    size_t stack_len = 0u;
    size_t stack_cap = 0u;
    size_t total_nodes = 0u;
    size_t max_depth = 0u;
    size_t i;
    aec_error_t err = AEC_OK;

    if (list == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (list->len == 0u) {
        if (out_nodes != NULL) {
            *out_nodes = 0u;
        }
        if (out_max_depth != NULL) {
            *out_max_depth = 0u;
        }
        return AEC_OK;
    }

    stack_cap = list->len > 32u ? list->len : 32u;
    stack = (piece_visit_t *)aec_calloc_checked(stack_cap, sizeof(piece_visit_t), &err);
    if (stack == NULL) {
        return err;
    }
    for (i = 0u; i < list->len; ++i) {
        stack[stack_len].piece = &list->items[i];
        stack[stack_len].depth = 0u;
        stack_len++;
    }

    while (stack_len > 0u) {
        piece_visit_t cur = stack[--stack_len];
        if (cur.depth > AEC_MAX_XFADE_DEPTH) {
            free(stack);
            return AEC_ERR_LIMIT_EXCEEDED;
        }
        if (cur.piece->kind == AEC_PIECE_CROSSFADE && cur.depth + 1u > AEC_MAX_XFADE_DEPTH) {
            free(stack);
            return AEC_ERR_LIMIT_EXCEEDED;
        }
        if (cur.depth > max_depth) {
            max_depth = cur.depth;
        }
        total_nodes++;
        if (total_nodes > AEC_MAX_PIECES) {
            free(stack);
            return AEC_ERR_LIMIT_EXCEEDED;
        }
        if (cur.piece->kind == AEC_PIECE_CROSSFADE) {
            const aec_piece_list_t *L = &cur.piece->data.xfade.left;
            const aec_piece_list_t *R = &cur.piece->data.xfade.right;
            size_t needed = stack_len + L->len + R->len;
            if (needed > stack_cap) {
                size_t next_cap = needed > stack_cap * 2u ? needed : stack_cap * 2u;
                piece_visit_t *next;
                if (next_cap > AEC_MAX_PIECES * 2u) {
                    free(stack);
                    return AEC_ERR_LIMIT_EXCEEDED;
                }
                next = (piece_visit_t *)realloc(stack, next_cap * sizeof(piece_visit_t));
                if (next == NULL) {
                    free(stack);
                    return AEC_ERR_ALLOC;
                }
                stack = next;
                stack_cap = next_cap;
            }
            for (i = 0u; i < L->len; ++i) {
                stack[stack_len].piece = &L->items[i];
                stack[stack_len].depth = cur.depth + 1u;
                stack_len++;
            }
            for (i = 0u; i < R->len; ++i) {
                stack[stack_len].piece = &R->items[i];
                stack[stack_len].depth = cur.depth + 1u;
                stack_len++;
            }
        }
    }

    free(stack);
    if (out_nodes != NULL) {
        *out_nodes = total_nodes;
    }
    if (out_max_depth != NULL) {
        *out_max_depth = max_depth;
    }
    return AEC_OK;
}

static aec_error_t sum_piece_list_frames(const aec_piece_list_t *list, uint64_t *out_frames) {
    uint64_t total = 0u;
    size_t i;
    for (i = 0u; i < list->len; ++i) {
        uint64_t plen = piece_len_frames(&list->items[i]);
        if (aec_checked_add_u64(total, plen, &total) != AEC_OK) {
            return AEC_ERR_ARITHMETIC_OVERFLOW;
        }
        if (total > AEC_MAX_TOTAL_FRAMES) {
            return AEC_ERR_LIMIT_EXCEEDED;
        }
    }
    *out_frames = total;
    return AEC_OK;
}

typedef enum {
    XFORM_CLONE = 0,
    XFORM_SLICE = 1,
    XFORM_REVERSE = 2,
    XFORM_INVERT = 3,
    XFORM_SCALE_GAIN = 4
} xform_mode_t;

typedef struct {
    const aec_piece_list_t *src;
    aec_piece_list_t *dst;
    uint64_t sub_start;
    uint64_t sub_len;
    size_t depth;
    xform_mode_t mode;
    double gain_scale;
} xform_task_t;

static aec_error_t xform_push_task(
    xform_task_t **tasks,
    size_t *len,
    size_t *cap,
    xform_task_t task
) {
    if (*len == *cap) {
        size_t next_cap = (*cap == 0u) ? 32u : (*cap * 2u);
        xform_task_t *next;
        if (next_cap > AEC_MAX_PIECES * 4u) {
            return AEC_ERR_LIMIT_EXCEEDED;
        }
        next = (xform_task_t *)realloc(*tasks, next_cap * sizeof(xform_task_t));
        if (next == NULL) {
            return AEC_ERR_ALLOC;
        }
        *tasks = next;
        *cap = next_cap;
    }
    (*tasks)[(*len)++] = task;
    return AEC_OK;
}

static aec_error_t piece_list_transform_iter(
    const aec_piece_list_t *src,
    aec_piece_list_t *out_dst,
    xform_mode_t mode,
    uint64_t sub_start,
    uint64_t sub_len,
    double gain_scale
) {
    xform_task_t *tasks = NULL;
    size_t t_len = 0u;
    size_t t_cap = 0u;
    aec_error_t err = AEC_OK;
    aec_piece_list_t root_dst;

    root_dst.items = NULL;
    root_dst.len = 0u;
    out_dst->items = NULL;
    out_dst->len = 0u;

    if (mode == XFORM_SLICE && sub_len == 0u) {
        return AEC_OK;
    }
    if (src->len == 0u) {
        if (mode == XFORM_SLICE && sub_len > 0u) {
            return AEC_ERR_OUT_OF_BOUNDS;
        }
        return AEC_OK;
    }

    err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
        src, &root_dst, sub_start, sub_len, 0u, mode, gain_scale
    });
    if (err != AEC_OK) {
        return err;
    }

    while (t_len > 0u) {
        xform_task_t cur = tasks[--t_len];
        size_t i;

        if (cur.depth > AEC_MAX_XFADE_DEPTH) {
            err = AEC_ERR_LIMIT_EXCEEDED;
            goto fail;
        }

        if (cur.mode == XFORM_SLICE) {
            uint64_t end = 0u;
            uint64_t cursor = 0u;
            size_t count = 0u;
            size_t out_idx = 0u;

            if (cur.sub_len == 0u) {
                cur.dst->items = NULL;
                cur.dst->len = 0u;
                continue;
            }
            if (aec_checked_add_u64(cur.sub_start, cur.sub_len, &end) != AEC_OK) {
                err = AEC_ERR_ARITHMETIC_OVERFLOW;
                goto fail;
            }
            /* Pass 1: count overlapping pieces */
            for (i = 0u; i < cur.src->len; ++i) {
                uint64_t plen = piece_len_frames(&cur.src->items[i]);
                uint64_t pend = 0u;
                if (aec_checked_add_u64(cursor, plen, &pend) != AEC_OK) {
                    err = AEC_ERR_ARITHMETIC_OVERFLOW;
                    goto fail;
                }
                if (pend > cur.sub_start && cursor < end) {
                    count++;
                }
                cursor = pend;
                if (cursor >= end) {
                    break;
                }
            }
            if (cursor < end) {
                err = AEC_ERR_OUT_OF_BOUNDS;
                goto fail;
            }
            if (count == 0u) {
                continue;
            }
            cur.dst->items = (aec_piece_t *)aec_calloc_checked(count, sizeof(aec_piece_t), &err);
            if (cur.dst->items == NULL) {
                goto fail;
            }
            cur.dst->len = count;

            /* Pass 2: populate overlapping pieces */
            cursor = 0u;
            for (i = 0u; i < cur.src->len; ++i) {
                const aec_piece_t *p = &cur.src->items[i];
                uint64_t plen = piece_len_frames(p);
                uint64_t pend = cursor + plen;
                if (pend > cur.sub_start && cursor < end) {
                    uint64_t local_start = cur.sub_start > cursor ? (cur.sub_start - cursor) : 0u;
                    uint64_t local_end = (end < pend ? end : pend) - cursor;
                    uint64_t local_len = local_end - local_start;
                    aec_piece_t *dst_p = &cur.dst->items[out_idx++];

                    if (local_start == 0u && local_len == plen) {
                        *dst_p = *p;
                        if (p->kind == AEC_PIECE_CROSSFADE) {
                            dst_p->data.xfade.left.items = NULL;
                            dst_p->data.xfade.left.len = 0u;
                            dst_p->data.xfade.right.items = NULL;
                            dst_p->data.xfade.right.len = 0u;
                            err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
                                &p->data.xfade.left, &dst_p->data.xfade.left,
                                0u, 0u, cur.depth + 1u, XFORM_CLONE, 1.0
                            });
                            if (err != AEC_OK) goto fail;
                            err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
                                &p->data.xfade.right, &dst_p->data.xfade.right,
                                0u, 0u, cur.depth + 1u, XFORM_CLONE, 1.0
                            });
                            if (err != AEC_OK) goto fail;
                        }
                    } else if (p->kind == AEC_PIECE_SILENCE) {
                        dst_p->kind = AEC_PIECE_SILENCE;
                        dst_p->data.silence.len_frames = local_len;
                    } else if (p->kind == AEC_PIECE_SOURCE) {
                        aec_source_span_t sp = p->data.source;
                        uint64_t new_start = 0u;
                        if (sp.reversed) {
                            uint64_t rem_high = sp.len_frames - local_end;
                            if (aec_checked_add_u64(sp.start_frame, rem_high, &new_start) != AEC_OK) {
                                err = AEC_ERR_ARITHMETIC_OVERFLOW;
                                goto fail;
                            }
                        } else {
                            if (aec_checked_add_u64(sp.start_frame, local_start, &new_start) != AEC_OK) {
                                err = AEC_ERR_ARITHMETIC_OVERFLOW;
                                goto fail;
                            }
                        }
                        sp.start_frame = new_start;
                        sp.len_frames = local_len;
                        dst_p->kind = AEC_PIECE_SOURCE;
                        dst_p->data.source = sp;
                    } else {
                        uint64_t new_wstart = 0u;
                        if (p->data.xfade.reversed) {
                            uint64_t tail = p->data.xfade.len_frames - local_end;
                            if (aec_checked_add_u64(p->data.xfade.window_start, tail, &new_wstart) != AEC_OK) {
                                err = AEC_ERR_ARITHMETIC_OVERFLOW;
                                goto fail;
                            }
                        } else {
                            if (aec_checked_add_u64(p->data.xfade.window_start, local_start, &new_wstart) != AEC_OK) {
                                err = AEC_ERR_ARITHMETIC_OVERFLOW;
                                goto fail;
                            }
                        }
                        dst_p->kind = AEC_PIECE_CROSSFADE;
                        dst_p->data.xfade.len_frames = local_len;
                        dst_p->data.xfade.curve = p->data.xfade.curve;
                        dst_p->data.xfade.window_start = new_wstart;
                        dst_p->data.xfade.total_xfade_frames = p->data.xfade.total_xfade_frames;
                        dst_p->data.xfade.reversed = p->data.xfade.reversed;
                        dst_p->data.xfade.left.items = NULL;
                        dst_p->data.xfade.left.len = 0u;
                        dst_p->data.xfade.right.items = NULL;
                        dst_p->data.xfade.right.len = 0u;
                        err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
                            &p->data.xfade.left, &dst_p->data.xfade.left,
                            local_start, local_len, cur.depth + 1u, XFORM_SLICE, 1.0
                        });
                        if (err != AEC_OK) goto fail;
                        err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
                            &p->data.xfade.right, &dst_p->data.xfade.right,
                            local_start, local_len, cur.depth + 1u, XFORM_SLICE, 1.0
                        });
                        if (err != AEC_OK) goto fail;
                    }
                }
                cursor = pend;
                if (cursor >= end) {
                    break;
                }
            }
        } else {
            /* CLONE, REVERSE, INVERT, SCALE_GAIN */
            if (cur.src->len == 0u) {
                cur.dst->items = NULL;
                cur.dst->len = 0u;
                continue;
            }
            cur.dst->items = (aec_piece_t *)aec_calloc_checked(cur.src->len, sizeof(aec_piece_t), &err);
            if (cur.dst->items == NULL) {
                goto fail;
            }
            cur.dst->len = cur.src->len;

            for (i = 0u; i < cur.src->len; ++i) {
                size_t src_idx = (cur.mode == XFORM_REVERSE) ? (cur.src->len - 1u - i) : i;
                const aec_piece_t *sp = &cur.src->items[src_idx];
                aec_piece_t *dp = &cur.dst->items[i];

                *dp = *sp;
                if (sp->kind == AEC_PIECE_SOURCE) {
                    if (cur.mode == XFORM_REVERSE) {
                        dp->data.source.reversed = !dp->data.source.reversed;
                    } else if (cur.mode == XFORM_INVERT) {
                        dp->data.source.inverted = !dp->data.source.inverted;
                    } else if (cur.mode == XFORM_SCALE_GAIN) {
                        double next_g = 0.0;
                        err = aec_validate_gain(dp->data.source.gain * cur.gain_scale, &next_g);
                        if (err != AEC_OK) {
                            goto fail;
                        }
                        dp->data.source.gain = next_g;
                    }
                } else if (sp->kind == AEC_PIECE_CROSSFADE) {
                    dp->data.xfade.left.items = NULL;
                    dp->data.xfade.left.len = 0u;
                    dp->data.xfade.right.items = NULL;
                    dp->data.xfade.right.len = 0u;
                    if (cur.mode == XFORM_REVERSE) {
                        dp->data.xfade.reversed = !dp->data.xfade.reversed;
                    }
                    err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
                        &sp->data.xfade.left, &dp->data.xfade.left,
                        0u, 0u, cur.depth + 1u, cur.mode, cur.gain_scale
                    });
                    if (err != AEC_OK) goto fail;
                    err = xform_push_task(&tasks, &t_len, &t_cap, (xform_task_t){
                        &sp->data.xfade.right, &dp->data.xfade.right,
                        0u, 0u, cur.depth + 1u, cur.mode, cur.gain_scale
                    });
                    if (err != AEC_OK) goto fail;
                }
            }
        }
    }

    free(tasks);
    *out_dst = root_dst;
    return AEC_OK;

fail:
    free(tasks);
    piece_list_free(&root_dst);
    return err;
}

static int try_merge_source_spans(aec_source_span_t *prev, const aec_source_span_t *next) {
    uint64_t combined_len = 0u;
    uint64_t edge = 0u;
    if (prev->buffer_id != next->buffer_id ||
        prev->reversed != next->reversed ||
        prev->inverted != next->inverted ||
        memcmp(&prev->gain, &next->gain, sizeof(double)) != 0) {
        return 0;
    }
    if (aec_checked_add_u64(prev->len_frames, next->len_frames, &combined_len) != AEC_OK) {
        return 0;
    }
    if (!prev->reversed) {
        if (aec_checked_add_u64(prev->start_frame, prev->len_frames, &edge) == AEC_OK &&
            edge == next->start_frame) {
            prev->len_frames = combined_len;
            return 1;
        }
    } else {
        if (aec_checked_add_u64(next->start_frame, next->len_frames, &edge) == AEC_OK &&
            edge == prev->start_frame) {
            prev->start_frame = next->start_frame;
            prev->len_frames = combined_len;
            return 1;
        }
    }
    return 0;
}

/* Coalesce adjacent compatible Source or Silence pieces in-place; consumes src list. */
static aec_error_t coalesce_piece_list(aec_piece_list_t *list) {
    size_t write_idx = 0u;
    size_t i;
    if (list->len == 0u) {
        return AEC_OK;
    }
    for (i = 0u; i < list->len; ++i) {
        aec_piece_t cur = list->items[i];
        uint64_t cur_len = piece_len_frames(&cur);
        if (cur_len == 0u) {
            continue;
        }
        if (write_idx > 0u) {
            aec_piece_t *prev = &list->items[write_idx - 1u];
            if (prev->kind == AEC_PIECE_SILENCE && cur.kind == AEC_PIECE_SILENCE) {
                uint64_t sum = 0u;
                if (aec_checked_add_u64(prev->data.silence.len_frames,
                                        cur.data.silence.len_frames, &sum) == AEC_OK &&
                    sum <= AEC_MAX_TOTAL_FRAMES) {
                    prev->data.silence.len_frames = sum;
                    continue;
                }
            } else if (prev->kind == AEC_PIECE_SOURCE && cur.kind == AEC_PIECE_SOURCE) {
                if (try_merge_source_spans(&prev->data.source, &cur.data.source)) {
                    continue;
                }
            }
        }
        list->items[write_idx++] = cur;
    }
    list->len = write_idx;
    if (write_idx == 0u) {
        free(list->items);
        list->items = NULL;
    }
    return AEC_OK;
}

static aec_error_t validate_piece_list_budget_and_tree(
    const aec_document_t *doc,
    const aec_piece_list_t *list,
    size_t *out_nodes
) {
    piece_visit_t *stack = NULL;
    size_t stack_len = 0u;
    size_t stack_cap = 0u;
    size_t total_nodes = 0u;
    size_t i;
    aec_error_t err = AEC_OK;

    if (list->len == 0u) {
        if (out_nodes != NULL) {
            *out_nodes = 0u;
        }
        return AEC_OK;
    }

    stack_cap = list->len > 32u ? list->len : 32u;
    stack = (piece_visit_t *)aec_calloc_checked(stack_cap, sizeof(piece_visit_t), &err);
    if (stack == NULL) {
        return err;
    }
    for (i = 0u; i < list->len; ++i) {
        stack[stack_len].piece = &list->items[i];
        stack[stack_len].depth = 0u;
        stack_len++;
    }

    while (stack_len > 0u) {
        piece_visit_t cur = stack[--stack_len];
        const aec_piece_t *p = cur.piece;

        if (cur.depth > AEC_MAX_XFADE_DEPTH) {
            free(stack);
            return AEC_ERR_LIMIT_EXCEEDED;
        }
        total_nodes++;
        if (total_nodes > AEC_MAX_PIECES) {
            free(stack);
            return AEC_ERR_LIMIT_EXCEEDED;
        }
        if (p->kind == AEC_PIECE_SOURCE) {
            const aec_source_t *src;
            double clean_g = 0.0;
            uint64_t s = 0u, e = 0u;
            if ((size_t)p->data.source.buffer_id >= doc->source_count) {
                free(stack);
                return AEC_ERR_NOT_FOUND;
            }
            src = doc->sources[p->data.source.buffer_id];
            err = aec_validate_gain(p->data.source.gain, &clean_g);
            if (err != AEC_OK) {
                free(stack);
                return err;
            }
            err = aec_warrant_validate_range_u64(
                p->data.source.start_frame, p->data.source.len_frames,
                src->len_frames, &s, &e);
            if (err != AEC_OK) {
                free(stack);
                return err;
            }
        } else if (p->kind == AEC_PIECE_SILENCE) {
            if (p->data.silence.len_frames == 0u ||
                p->data.silence.len_frames > AEC_MAX_TOTAL_FRAMES) {
                free(stack);
                return AEC_ERR_INVALID_PARAMETER;
            }
        } else if (p->kind == AEC_PIECE_CROSSFADE) {
            uint64_t win_end = 0u;
            uint64_t lsum = 0u, rsum = 0u;
            size_t needed;
            if (cur.depth + 1u > AEC_MAX_XFADE_DEPTH) {
                free(stack);
                return AEC_ERR_LIMIT_EXCEEDED;
            }
            if (!aec_valid_curve(p->data.xfade.curve) ||
                p->data.xfade.len_frames == 0u ||
                p->data.xfade.len_frames > AEC_MAX_TOTAL_FRAMES) {
                free(stack);
                return AEC_ERR_INVALID_PARAMETER;
            }
            if (aec_checked_add_u64(p->data.xfade.window_start,
                                    p->data.xfade.len_frames, &win_end) != AEC_OK) {
                free(stack);
                return AEC_ERR_ARITHMETIC_OVERFLOW;
            }
            if (win_end > p->data.xfade.total_xfade_frames) {
                free(stack);
                return AEC_ERR_INVALID_PARAMETER;
            }
            if (sum_piece_list_frames(&p->data.xfade.left, &lsum) != AEC_OK ||
                sum_piece_list_frames(&p->data.xfade.right, &rsum) != AEC_OK ||
                lsum != p->data.xfade.len_frames || rsum != p->data.xfade.len_frames) {
                free(stack);
                return AEC_ERR_INVALID_PARAMETER;
            }
            needed = stack_len + p->data.xfade.left.len + p->data.xfade.right.len;
            if (needed > stack_cap) {
                size_t next_cap = needed > stack_cap * 2u ? needed : stack_cap * 2u;
                piece_visit_t *next;
                if (next_cap > AEC_MAX_PIECES * 2u) {
                    free(stack);
                    return AEC_ERR_LIMIT_EXCEEDED;
                }
                next = (piece_visit_t *)realloc(stack, next_cap * sizeof(piece_visit_t));
                if (next == NULL) {
                    free(stack);
                    return AEC_ERR_ALLOC;
                }
                stack = next;
                stack_cap = next_cap;
            }
            for (i = 0u; i < p->data.xfade.left.len; ++i) {
                stack[stack_len].piece = &p->data.xfade.left.items[i];
                stack[stack_len].depth = cur.depth + 1u;
                stack_len++;
            }
            for (i = 0u; i < p->data.xfade.right.len; ++i) {
                stack[stack_len].piece = &p->data.xfade.right.items[i];
                stack[stack_len].depth = cur.depth + 1u;
                stack_len++;
            }
        } else {
            free(stack);
            return AEC_ERR_INVALID_PARAMETER;
        }
    }

    free(stack);
    if (out_nodes != NULL) {
        *out_nodes = total_nodes;
    }
    return AEC_OK;
}

/* Combine up to 3 piece lists into one contiguous list (moves ownership of a, b, c). */
static aec_error_t concat_piece_lists_move(
    aec_piece_list_t *a,
    aec_piece_list_t *b,
    aec_piece_list_t *c,
    aec_piece_list_t *out
) {
    size_t total_len = 0u;
    size_t offset = 0u;
    aec_error_t err = AEC_OK;
    aec_piece_t *items = NULL;

    out->items = NULL;
    out->len = 0u;
    if (a != NULL && aec_checked_add_sz(total_len, a->len, &total_len) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (b != NULL && aec_checked_add_sz(total_len, b->len, &total_len) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (c != NULL && aec_checked_add_sz(total_len, c->len, &total_len) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (total_len == 0u) {
        return AEC_OK;
    }
    items = (aec_piece_t *)aec_calloc_checked(total_len, sizeof(aec_piece_t), &err);
    if (items == NULL) {
        return err;
    }
    if (a != NULL && a->len > 0u) {
        memcpy(items + offset, a->items, a->len * sizeof(aec_piece_t));
        offset += a->len;
        free(a->items);
        a->items = NULL;
        a->len = 0u;
    }
    if (b != NULL && b->len > 0u) {
        memcpy(items + offset, b->items, b->len * sizeof(aec_piece_t));
        offset += b->len;
        free(b->items);
        b->items = NULL;
        b->len = 0u;
    }
    if (c != NULL && c->len > 0u) {
        memcpy(items + offset, c->items, c->len * sizeof(aec_piece_t));
        free(c->items);
        c->items = NULL;
        c->len = 0u;
    }
    out->items = items;
    out->len = total_len;
    return AEC_OK;
}

/* ================================================================== */
/* Clipboard & Document Lifecycle                                     */
/* ================================================================== */

void aec_clipboard_destroy(aec_clipboard_t **clip) {
    aec_clipboard_t *c;
    if (clip == NULL || *clip == NULL) {
        return;
    }
    c = *clip;
    piece_list_free(&c->pieces);
    aec_volatile_zero(c, sizeof(*c));
    free(c);
    *clip = NULL;
}

uint32_t aec_clipboard_sample_rate_hz(const aec_clipboard_t *clip) {
    return clip != NULL ? clip->sample_rate_hz : 0u;
}

size_t aec_clipboard_channel_count(const aec_clipboard_t *clip) {
    return clip != NULL ? clip->channel_count : 0u;
}

uint64_t aec_clipboard_len_frames(const aec_clipboard_t *clip) {
    return clip != NULL ? clip->len_frames : 0u;
}

aec_error_t aec_document_create(
    uint32_t sample_rate_hz,
    size_t channel_count,
    aec_document_t **out_doc
) {
    aec_error_t err;
    aec_document_t *doc;

    if (out_doc == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    *out_doc = NULL;
    err = aec_validate_sample_rate(sample_rate_hz);
    if (err != AEC_OK) return err;
    err = aec_validate_channel_count(channel_count);
    if (err != AEC_OK) return err;

    doc = (aec_document_t *)aec_calloc_checked(1u, sizeof(aec_document_t), &err);
    if (doc == NULL) return err;

    doc->undo_ring = (aec_snapshot_t *)aec_calloc_checked(
        AEC_MAX_UNDO_DEPTH, sizeof(aec_snapshot_t), &err);
    if (doc->undo_ring == NULL) {
        aec_document_destroy(&doc);
        return err;
    }
    doc->redo_stack = (aec_snapshot_t *)aec_calloc_checked(
        AEC_MAX_UNDO_DEPTH, sizeof(aec_snapshot_t), &err);
    if (doc->redo_stack == NULL) {
        aec_document_destroy(&doc);
        return err;
    }

    doc->sample_rate_hz = sample_rate_hz;
    doc->channel_count = channel_count;
    *out_doc = doc;
    return AEC_OK;
}

aec_error_t aec_document_from_source(
    const aec_source_t *source,
    aec_document_t **out_doc
) {
    aec_error_t err;
    aec_document_t *doc = NULL;
    aec_buffer_id_t id = 0u;
    aec_piece_t *items = NULL;

    if (source == NULL || out_doc == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    *out_doc = NULL;

    err = aec_document_create(source->sample_rate_hz, source->channel_count, &doc);
    if (err != AEC_OK) return err;

    err = aec_document_add_source(doc, source, &id);
    if (err != AEC_OK) {
        aec_document_destroy(&doc);
        return err;
    }

    items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
    if (items == NULL) {
        aec_document_destroy(&doc);
        return err;
    }
    items[0].kind = AEC_PIECE_SOURCE;
    items[0].data.source.buffer_id = id;
    items[0].data.source.start_frame = 0u;
    items[0].data.source.len_frames = source->len_frames;
    items[0].data.source.reversed = false;
    items[0].data.source.inverted = false;
    items[0].data.source.gain = 1.0;

    doc->pieces.items = items;
    doc->pieces.len = 1u;
    doc->total_frames = source->len_frames;
    *out_doc = doc;
    return AEC_OK;
}

void aec_document_destroy(aec_document_t **doc) {
    aec_document_t *d;
    size_t i;
    if (doc == NULL || *doc == NULL) {
        return;
    }
    d = *doc;
    piece_list_free(&d->pieces);
    if (d->undo_ring != NULL) {
        for (i = 0u; i < AEC_MAX_UNDO_DEPTH; ++i) {
            piece_list_free(&d->undo_ring[i].pieces);
        }
        aec_volatile_zero(d->undo_ring, AEC_MAX_UNDO_DEPTH * sizeof(aec_snapshot_t));
        free(d->undo_ring);
    }
    if (d->redo_stack != NULL) {
        for (i = 0u; i < AEC_MAX_UNDO_DEPTH; ++i) {
            piece_list_free(&d->redo_stack[i].pieces);
        }
        aec_volatile_zero(d->redo_stack, AEC_MAX_UNDO_DEPTH * sizeof(aec_snapshot_t));
        free(d->redo_stack);
    }
    if (d->sources != NULL) {
        for (i = 0u; i < d->source_count; ++i) {
            aec_source_destroy(&d->sources[i]);
        }
        aec_volatile_zero(d->sources, d->source_cap * sizeof(aec_source_t *));
        free(d->sources);
    }
    aec_volatile_zero(d, sizeof(*d));
    free(d);
    *doc = NULL;
}

uint32_t aec_document_sample_rate_hz(const aec_document_t *doc) {
    return doc != NULL ? doc->sample_rate_hz : 0u;
}

size_t aec_document_channel_count(const aec_document_t *doc) {
    return doc != NULL ? doc->channel_count : 0u;
}

uint64_t aec_document_total_frames(const aec_document_t *doc) {
    return doc != NULL ? doc->total_frames : 0u;
}

size_t aec_document_piece_count(const aec_document_t *doc) {
    return doc != NULL ? doc->pieces.len : 0u;
}

aec_error_t aec_document_node_count(const aec_document_t *doc, size_t *out_nodes) {
    if (doc == NULL || out_nodes == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    return piece_list_node_count_and_depth(&doc->pieces, out_nodes, NULL);
}

size_t aec_document_buffer_count(const aec_document_t *doc) {
    return doc != NULL ? doc->source_count : 0u;
}

size_t aec_document_undo_depth(const aec_document_t *doc) {
    return doc != NULL ? doc->undo_len : 0u;
}

size_t aec_document_redo_depth(const aec_document_t *doc) {
    return doc != NULL ? doc->redo_len : 0u;
}

const aec_source_t *aec_document_get_source(const aec_document_t *doc, aec_buffer_id_t id) {
    if (doc == NULL || (size_t)id >= doc->source_count) {
        return NULL;
    }
    return doc->sources[id];
}

aec_error_t aec_document_piece_info(
    const aec_document_t *doc,
    size_t piece_index,
    aec_piece_info_t *out_info
) {
    const aec_piece_t *p;
    if (doc == NULL || out_info == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    if (piece_index >= doc->pieces.len) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    memset(out_info, 0, sizeof(*out_info));
    p = &doc->pieces.items[piece_index];
    out_info->kind = p->kind;
    out_info->len_frames = piece_len_frames(p);
    if (p->kind == AEC_PIECE_SOURCE) {
        out_info->span = p->data.source;
    } else if (p->kind == AEC_PIECE_CROSSFADE) {
        out_info->curve = p->data.xfade.curve;
        out_info->window_start = p->data.xfade.window_start;
        out_info->total_xfade_frames = p->data.xfade.total_xfade_frames;
        out_info->reversed = p->data.xfade.reversed;
    }
    return AEC_OK;
}

static void doc_commit_edit(
    aec_document_t *doc,
    aec_piece_list_t next_pieces,
    uint64_t next_total
) {
    size_t i;
    size_t slot;
    if (doc->undo_len >= AEC_MAX_UNDO_DEPTH) {
        piece_list_free(&doc->undo_ring[doc->undo_head].pieces);
        doc->undo_ring[doc->undo_head].total_frames = 0u;
        doc->undo_head = (doc->undo_head + 1u) % AEC_MAX_UNDO_DEPTH;
        doc->undo_len--;
    }
    slot = (doc->undo_head + doc->undo_len) % AEC_MAX_UNDO_DEPTH;
    doc->undo_ring[slot].pieces = doc->pieces;
    doc->undo_ring[slot].total_frames = doc->total_frames;
    doc->undo_len++;

    doc->pieces = next_pieces;
    doc->total_frames = next_total;

    for (i = 0u; i < doc->redo_len; ++i) {
        piece_list_free(&doc->redo_stack[i].pieces);
        doc->redo_stack[i].total_frames = 0u;
    }
    doc->redo_len = 0u;
}

static aec_error_t doc_check_source_compat(
    const aec_document_t *doc,
    const aec_source_t *source
) {
    if (source->sample_rate_hz != doc->sample_rate_hz ||
        source->channel_count != doc->channel_count) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    return AEC_OK;
}

static aec_error_t doc_reserve_source_slot(aec_document_t *doc) {
    if (doc->source_count >= AEC_MAX_BUFFERS) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    if (doc->source_count == doc->source_cap) {
        size_t next_cap = (doc->source_cap == 0u) ? 8u : (doc->source_cap * 2u);
        aec_source_t **next;
        if (next_cap > AEC_MAX_BUFFERS) {
            next_cap = AEC_MAX_BUFFERS;
        }
        next = (aec_source_t **)realloc(doc->sources, next_cap * sizeof(aec_source_t *));
        if (next == NULL) {
            return AEC_ERR_ALLOC;
        }
        doc->sources = next;
        doc->source_cap = next_cap;
    }
    return AEC_OK;
}

aec_error_t aec_document_add_source(
    aec_document_t *doc,
    const aec_source_t *source,
    aec_buffer_id_t *out_id
) {
    aec_error_t err;
    aec_source_t *copy = NULL;
    if (doc == NULL || source == NULL || out_id == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    err = doc_check_source_compat(doc, source);
    if (err != AEC_OK) return err;
    err = doc_reserve_source_slot(doc);
    if (err != AEC_OK) return err;
    err = aec_source_clone(source, &copy);
    if (err != AEC_OK) return err;

    *out_id = (aec_buffer_id_t)doc->source_count;
    doc->sources[doc->source_count++] = copy;
    return AEC_OK;
}

aec_error_t aec_document_append_source(
    aec_document_t *doc,
    const aec_source_t *source,
    aec_buffer_id_t *out_id
) {
    aec_error_t err;
    aec_frame_count_t next_total_rec;
    aec_source_t *copy = NULL;
    aec_piece_list_t prefix = {NULL, 0u};
    aec_piece_list_t tail = {NULL, 0u};
    aec_piece_list_t next_pieces = {NULL, 0u};
    aec_buffer_id_t next_id;

    if (doc == NULL || source == NULL || out_id == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    err = doc_check_source_compat(doc, source);
    if (err != AEC_OK) return err;
    err = doc_reserve_source_slot(doc);
    if (err != AEC_OK) return err;
    err = aec_warrant_paste_length_after(
        doc->total_frames, doc->total_frames, source->len_frames, &next_total_rec);
    if (err != AEC_OK) return err;

    next_id = (aec_buffer_id_t)doc->source_count;
    err = aec_source_clone(source, &copy);
    if (err != AEC_OK) return err;

    err = piece_list_transform_iter(&doc->pieces, &prefix, XFORM_CLONE, 0u, 0u, 1.0);
    if (err != AEC_OK) goto fail;

    tail.items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
    if (tail.items == NULL) goto fail;
    tail.len = 1u;
    tail.items[0].kind = AEC_PIECE_SOURCE;
    tail.items[0].data.source.buffer_id = next_id;
    tail.items[0].data.source.start_frame = 0u;
    tail.items[0].data.source.len_frames = source->len_frames;
    tail.items[0].data.source.reversed = false;
    tail.items[0].data.source.inverted = false;
    tail.items[0].data.source.gain = 1.0;

    err = concat_piece_lists_move(&prefix, &tail, NULL, &next_pieces);
    if (err != AEC_OK) goto fail;
    (void)coalesce_piece_list(&next_pieces);

    /* Validate node count before registering source */
    {
        size_t nodes = 0u;
        err = piece_list_node_count_and_depth(&next_pieces, &nodes, NULL);
        if (err != AEC_OK) goto fail;
    }

    doc->sources[doc->source_count++] = copy;
    doc_commit_edit(doc, next_pieces, next_total_rec.frames);
    *out_id = next_id;
    return AEC_OK;

fail:
    aec_source_destroy(&copy);
    piece_list_free(&prefix);
    piece_list_free(&tail);
    piece_list_free(&next_pieces);
    return err;
}

static aec_error_t doc_build_insert_pieces(
    const aec_document_t *doc,
    uint64_t at,
    const aec_piece_list_t *inserted,
    aec_piece_list_t *out_pieces
) {
    aec_piece_list_t left = {NULL, 0u};
    aec_piece_list_t mid = {NULL, 0u};
    aec_piece_list_t right = {NULL, 0u};
    aec_error_t err;

    out_pieces->items = NULL;
    out_pieces->len = 0u;
    if (at > doc->total_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    if (at > 0u) {
        err = piece_list_transform_iter(&doc->pieces, &left, XFORM_SLICE, 0u, at, 1.0);
        if (err != AEC_OK) goto fail;
    }
    err = piece_list_transform_iter(inserted, &mid, XFORM_CLONE, 0u, 0u, 1.0);
    if (err != AEC_OK) goto fail;
    if (at < doc->total_frames) {
        err = piece_list_transform_iter(&doc->pieces, &right, XFORM_SLICE,
                                        at, doc->total_frames - at, 1.0);
        if (err != AEC_OK) goto fail;
    }
    err = concat_piece_lists_move(&left, &mid, &right, out_pieces);
    if (err != AEC_OK) goto fail;
    return AEC_OK;

fail:
    piece_list_free(&left);
    piece_list_free(&mid);
    piece_list_free(&right);
    return err;
}

static aec_error_t doc_build_replace_pieces(
    const aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    const aec_piece_list_t *replacement,
    aec_piece_list_t *out_pieces
) {
    uint64_t end = 0u;
    aec_piece_list_t left = {NULL, 0u};
    aec_piece_list_t mid = {NULL, 0u};
    aec_piece_list_t right = {NULL, 0u};
    aec_error_t err;

    out_pieces->items = NULL;
    out_pieces->len = 0u;
    if (aec_checked_add_u64(start, len, &end) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (end > doc->total_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    if (start > 0u) {
        err = piece_list_transform_iter(&doc->pieces, &left, XFORM_SLICE, 0u, start, 1.0);
        if (err != AEC_OK) goto fail;
    }
    err = piece_list_transform_iter(replacement, &mid, XFORM_CLONE, 0u, 0u, 1.0);
    if (err != AEC_OK) goto fail;
    if (end < doc->total_frames) {
        err = piece_list_transform_iter(&doc->pieces, &right, XFORM_SLICE,
                                        end, doc->total_frames - end, 1.0);
        if (err != AEC_OK) goto fail;
    }
    err = concat_piece_lists_move(&left, &mid, &right, out_pieces);
    if (err != AEC_OK) goto fail;
    return AEC_OK;

fail:
    piece_list_free(&left);
    piece_list_free(&mid);
    piece_list_free(&right);
    return err;
}

aec_error_t aec_document_insert_buffer_span(
    aec_document_t *doc,
    uint64_t at,
    aec_buffer_id_t buffer_id,
    uint64_t start_frame,
    uint64_t len_frames,
    double gain
) {
    aec_error_t err;
    double clean_gain = 0.0;
    const aec_source_t *src;
    uint64_t s = 0u, e = 0u;
    aec_frame_count_t next_total;
    aec_piece_t span_piece;
    aec_piece_list_t span_list;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_validate_gain(gain, &clean_gain);
    if (err != AEC_OK) return err;
    src = aec_document_get_source(doc, buffer_id);
    if (src == NULL) return AEC_ERR_NOT_FOUND;
    err = aec_warrant_validate_range_u64(start_frame, len_frames, src->len_frames, &s, &e);
    if (err != AEC_OK) return err;
    err = aec_warrant_paste_length_after(doc->total_frames, at, len_frames, &next_total);
    if (err != AEC_OK) return err;

    span_piece.kind = AEC_PIECE_SOURCE;
    span_piece.data.source.buffer_id = buffer_id;
    span_piece.data.source.start_frame = start_frame;
    span_piece.data.source.len_frames = len_frames;
    span_piece.data.source.reversed = false;
    span_piece.data.source.inverted = false;
    span_piece.data.source.gain = clean_gain;
    span_list.items = &span_piece;
    span_list.len = 1u;

    err = doc_build_insert_pieces(doc, at, &span_list, &next_pieces);
    if (err != AEC_OK) return err;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, next_total.frames);
    return AEC_OK;
}

/* ================================================================== */
/* Core Editing Operations                                            */
/* ================================================================== */

aec_error_t aec_document_copy(
    const aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_clipboard_t **out_clip
) {
    aec_error_t err;
    uint64_t s = 0u, e = 0u;
    aec_clipboard_t *clip = NULL;

    if (doc == NULL || out_clip == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    *out_clip = NULL;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    clip = (aec_clipboard_t *)aec_calloc_checked(1u, sizeof(aec_clipboard_t), &err);
    if (clip == NULL) return err;

    err = piece_list_transform_iter(&doc->pieces, &clip->pieces, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) {
        aec_clipboard_destroy(&clip);
        return err;
    }
    clip->sample_rate_hz = doc->sample_rate_hz;
    clip->channel_count = doc->channel_count;
    clip->len_frames = len;
    *out_clip = clip;
    return AEC_OK;
}

aec_error_t aec_document_cut(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_clipboard_t **out_clip
) {
    aec_error_t err;
    aec_frame_count_t next_total;
    uint64_t end;
    aec_clipboard_t *clip = NULL;
    aec_piece_list_t left = {NULL, 0u};
    aec_piece_list_t right = {NULL, 0u};
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL || out_clip == NULL) {
        return AEC_ERR_NULL_POINTER;
    }
    *out_clip = NULL;
    err = aec_warrant_cut_length_after(doc->total_frames, start, len, &next_total);
    if (err != AEC_OK) return err;
    end = start + len;

    clip = (aec_clipboard_t *)aec_calloc_checked(1u, sizeof(aec_clipboard_t), &err);
    if (clip == NULL) return err;

    err = piece_list_transform_iter(&doc->pieces, &clip->pieces, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) goto fail;

    if (start > 0u) {
        err = piece_list_transform_iter(&doc->pieces, &left, XFORM_SLICE, 0u, start, 1.0);
        if (err != AEC_OK) goto fail;
    }
    if (end < doc->total_frames) {
        err = piece_list_transform_iter(&doc->pieces, &right, XFORM_SLICE,
                                        end, doc->total_frames - end, 1.0);
        if (err != AEC_OK) goto fail;
    }
    err = concat_piece_lists_move(&left, &right, NULL, &next_pieces);
    if (err != AEC_OK) goto fail;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) goto fail;

    clip->sample_rate_hz = doc->sample_rate_hz;
    clip->channel_count = doc->channel_count;
    clip->len_frames = len;
    doc_commit_edit(doc, next_pieces, next_total.frames);
    *out_clip = clip;
    return AEC_OK;

fail:
    piece_list_free(&left);
    piece_list_free(&right);
    piece_list_free(&next_pieces);
    aec_clipboard_destroy(&clip);
    return err;
}

aec_error_t aec_document_paste(
    aec_document_t *doc,
    uint64_t at,
    const aec_clipboard_t *clip
) {
    aec_error_t err;
    uint64_t actual_len = 0u;
    aec_frame_count_t next_total;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL || clip == NULL) return AEC_ERR_NULL_POINTER;
    if (clip->sample_rate_hz != doc->sample_rate_hz ||
        clip->channel_count != doc->channel_count) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    err = sum_piece_list_frames(&clip->pieces, &actual_len);
    if (err != AEC_OK) return err;
    if (actual_len != clip->len_frames) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    err = aec_warrant_paste_length_after(doc->total_frames, at, clip->len_frames, &next_total);
    if (err != AEC_OK) return err;
    err = validate_piece_list_budget_and_tree(doc, &clip->pieces, NULL);
    if (err != AEC_OK) return err;

    err = doc_build_insert_pieces(doc, at, &clip->pieces, &next_pieces);
    if (err != AEC_OK) return err;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, next_total.frames);
    return AEC_OK;
}

aec_error_t aec_document_split(aec_document_t *doc, uint64_t at) {
    aec_error_t err;
    aec_piece_list_t next_pieces = {NULL, 0u};
    uint64_t cursor = 0u;
    size_t i;
    size_t out_idx = 0u;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (doc->total_frames < 2u || at == 0u || at >= doc->total_frames) {
        return AEC_ERR_INVALID_PARAMETER;
    }

    next_pieces.items = (aec_piece_t *)aec_calloc_checked(
        doc->pieces.len + 1u, sizeof(aec_piece_t), &err);
    if (next_pieces.items == NULL) return err;
    next_pieces.len = doc->pieces.len + 1u;

    for (i = 0u; i < doc->pieces.len; ++i) {
        const aec_piece_t *p = &doc->pieces.items[i];
        uint64_t plen = piece_len_frames(p);
        uint64_t pend = cursor + plen;
        aec_piece_list_t one = {(aec_piece_t *)p, 1u};
        aec_piece_list_t tmp = {NULL, 0u};

        if (at > cursor && at < pend) {
            uint64_t l_len = 0u, r_len = 0u;
            err = aec_warrant_split_piece_bounds(cursor, plen, at, &l_len, &r_len);
            if (err != AEC_OK) goto fail;

            err = piece_list_transform_iter(&one, &tmp, XFORM_SLICE, 0u, l_len, 1.0);
            if (err != AEC_OK || tmp.len != 1u) {
                piece_list_free(&tmp);
                if (err == AEC_OK) err = AEC_ERR_INVALID_PARAMETER;
                goto fail;
            }
            next_pieces.items[out_idx++] = tmp.items[0];
            free(tmp.items);

            err = piece_list_transform_iter(&one, &tmp, XFORM_SLICE, l_len, r_len, 1.0);
            if (err != AEC_OK || tmp.len != 1u) {
                piece_list_free(&tmp);
                if (err == AEC_OK) err = AEC_ERR_INVALID_PARAMETER;
                goto fail;
            }
            next_pieces.items[out_idx++] = tmp.items[0];
            free(tmp.items);
        } else {
            err = piece_list_transform_iter(&one, &tmp, XFORM_CLONE, 0u, 0u, 1.0);
            if (err != AEC_OK || tmp.len != 1u) {
                piece_list_free(&tmp);
                if (err == AEC_OK) err = AEC_ERR_INVALID_PARAMETER;
                goto fail;
            }
            next_pieces.items[out_idx++] = tmp.items[0];
            free(tmp.items);
        }
        cursor = pend;
    }
    next_pieces.len = out_idx;
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) goto fail;
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;

fail:
    next_pieces.len = out_idx;
    piece_list_free(&next_pieces);
    return err;
}

aec_error_t aec_document_trim(aec_document_t *doc, uint64_t start, uint64_t len) {
    aec_error_t err;
    uint64_t s = 0u, e = 0u;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    err = piece_list_transform_iter(&doc->pieces, &next_pieces, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) return err;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, len);
    return AEC_OK;
}

aec_error_t aec_document_silence(aec_document_t *doc, uint64_t start, uint64_t len) {
    aec_error_t err;
    uint64_t s = 0u, e = 0u;
    aec_piece_t sil;
    aec_piece_list_t rep;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    sil.kind = AEC_PIECE_SILENCE;
    sil.data.silence.len_frames = len;
    rep.items = &sil;
    rep.len = 1u;

    err = doc_build_replace_pieces(doc, start, len, &rep, &next_pieces);
    if (err != AEC_OK) return err;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

aec_error_t aec_document_reverse(aec_document_t *doc, uint64_t start, uint64_t len) {
    aec_error_t err;
    uint64_t s = 0u, e = 0u;
    aec_piece_list_t target = {NULL, 0u};
    aec_piece_list_t rev = {NULL, 0u};
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    err = piece_list_transform_iter(&doc->pieces, &target, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) return err;
    err = piece_list_transform_iter(&target, &rev, XFORM_REVERSE, 0u, 0u, 1.0);
    piece_list_free(&target);
    if (err != AEC_OK) return err;

    err = doc_build_replace_pieces(doc, start, len, &rev, &next_pieces);
    piece_list_free(&rev);
    if (err != AEC_OK) return err;

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

aec_error_t aec_document_invert(aec_document_t *doc, uint64_t start, uint64_t len) {
    aec_error_t err;
    uint64_t s = 0u, e = 0u;
    aec_piece_list_t target = {NULL, 0u};
    aec_piece_list_t inv = {NULL, 0u};
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    err = piece_list_transform_iter(&doc->pieces, &target, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) return err;
    err = piece_list_transform_iter(&target, &inv, XFORM_INVERT, 0u, 0u, 1.0);
    piece_list_free(&target);
    if (err != AEC_OK) return err;

    err = doc_build_replace_pieces(doc, start, len, &inv, &next_pieces);
    piece_list_free(&inv);
    if (err != AEC_OK) return err;

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

aec_error_t aec_document_apply_fade(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_fade_kind_t kind,
    aec_crossfade_curve_t curve
) {
    aec_error_t err;
    aec_frame_count_t xf;
    uint64_t s = 0u, e = 0u;
    aec_piece_list_t target = {NULL, 0u};
    aec_piece_list_t silence_list = {NULL, 0u};
    aec_piece_t faded;
    aec_piece_list_t rep;
    aec_piece_list_t next_pieces = {NULL, 0u};
    size_t depth = 0u;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (!aec_valid_fade_kind(kind) || !aec_valid_curve(curve)) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    err = aec_warrant_validate_xfade_u64(len, &xf);
    if (err != AEC_OK) return err;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    err = piece_list_transform_iter(&doc->pieces, &target, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) return err;

    silence_list.items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
    if (silence_list.items == NULL) {
        piece_list_free(&target);
        return err;
    }
    silence_list.len = 1u;
    silence_list.items[0].kind = AEC_PIECE_SILENCE;
    silence_list.items[0].data.silence.len_frames = len;

    faded.kind = AEC_PIECE_CROSSFADE;
    faded.data.xfade.len_frames = len;
    faded.data.xfade.curve = curve;
    faded.data.xfade.window_start = 0u;
    faded.data.xfade.total_xfade_frames = len;
    faded.data.xfade.reversed = false;
    if (kind == AEC_FADE_IN) {
        faded.data.xfade.left = silence_list;
        faded.data.xfade.right = target;
    } else {
        faded.data.xfade.left = target;
        faded.data.xfade.right = silence_list;
    }

    rep.items = &faded;
    rep.len = 1u;
    err = piece_list_node_count_and_depth(&rep, NULL, &depth);
    if (err != AEC_OK) {
        piece_list_free(&faded.data.xfade.left);
        piece_list_free(&faded.data.xfade.right);
        return err;
    }

    err = doc_build_replace_pieces(doc, start, len, &rep, &next_pieces);
    piece_list_free(&faded.data.xfade.left);
    piece_list_free(&faded.data.xfade.right);
    if (err != AEC_OK) return err;

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

aec_error_t aec_document_crossfade_join(
    aec_document_t *doc,
    uint64_t at,
    uint64_t len,
    aec_crossfade_curve_t curve
) {
    aec_error_t err;
    aec_frame_count_t xf;
    uint64_t right_end = 0u;
    uint64_t left_start = 0u;
    uint64_t window_total = 0u;
    aec_piece_list_t left = {NULL, 0u};
    aec_piece_list_t right = {NULL, 0u};
    aec_piece_t xfade;
    aec_piece_list_t rep;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (!aec_valid_curve(curve)) return AEC_ERR_INVALID_PARAMETER;
    err = aec_warrant_validate_xfade_u64(len, &xf);
    if (err != AEC_OK) return err;
    if (at < len) return AEC_ERR_OUT_OF_BOUNDS;
    if (aec_checked_add_u64(at, len, &right_end) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (right_end > doc->total_frames) return AEC_ERR_OUT_OF_BOUNDS;
    left_start = at - len;
    if (aec_checked_mul_u64(len, 2u, &window_total) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }

    err = piece_list_transform_iter(&doc->pieces, &left, XFORM_SLICE, left_start, len, 1.0);
    if (err != AEC_OK) return err;
    err = piece_list_transform_iter(&doc->pieces, &right, XFORM_SLICE, at, len, 1.0);
    if (err != AEC_OK) {
        piece_list_free(&left);
        return err;
    }

    xfade.kind = AEC_PIECE_CROSSFADE;
    xfade.data.xfade.left = left;
    xfade.data.xfade.right = right;
    xfade.data.xfade.len_frames = len;
    xfade.data.xfade.curve = curve;
    xfade.data.xfade.window_start = 0u;
    xfade.data.xfade.total_xfade_frames = len;
    xfade.data.xfade.reversed = false;

    rep.items = &xfade;
    rep.len = 1u;
    err = piece_list_node_count_and_depth(&rep, NULL, NULL);
    if (err != AEC_OK) {
        piece_list_free(&xfade.data.xfade.left);
        piece_list_free(&xfade.data.xfade.right);
        return err;
    }

    err = doc_build_replace_pieces(doc, left_start, window_total, &rep, &next_pieces);
    piece_list_free(&xfade.data.xfade.left);
    piece_list_free(&xfade.data.xfade.right);
    if (err != AEC_OK) return err;

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames - len);
    return AEC_OK;
}

/* ================================================================== */
/* Extended DAW Editing: Slip, Ripple, Roll, Slide, Gap-Free Comping  */
/* ================================================================== */

aec_error_t aec_document_slip_piece(
    aec_document_t *doc,
    size_t piece_index,
    int64_t delta_frames
) {
    aec_error_t err;
    aec_piece_list_t next_pieces = {NULL, 0u};
    aec_piece_t *target;
    const aec_source_t *src;
    uint64_t new_start;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (piece_index >= doc->pieces.len) return AEC_ERR_OUT_OF_BOUNDS;
    if (doc->pieces.items[piece_index].kind != AEC_PIECE_SOURCE) {
        return AEC_ERR_INVALID_PARAMETER;
    }

    err = piece_list_transform_iter(&doc->pieces, &next_pieces, XFORM_CLONE, 0u, 0u, 1.0);
    if (err != AEC_OK) return err;

    target = &next_pieces.items[piece_index];
    src = doc->sources[target->data.source.buffer_id];

    if (delta_frames >= 0) {
        uint64_t d = (uint64_t)delta_frames;
        uint64_t end = 0u;
        if (aec_checked_add_u64(target->data.source.start_frame, d, &new_start) != AEC_OK ||
            aec_checked_add_u64(new_start, target->data.source.len_frames, &end) != AEC_OK) {
            piece_list_free(&next_pieces);
            return AEC_ERR_ARITHMETIC_OVERFLOW;
        }
        if (end > src->len_frames) {
            piece_list_free(&next_pieces);
            return AEC_ERR_OUT_OF_BOUNDS;
        }
    } else {
        uint64_t d = (delta_frames == INT64_MIN)
            ? ((uint64_t)INT64_MAX + 1u)
            : (uint64_t)(-delta_frames);
        if (d > target->data.source.start_frame) {
            piece_list_free(&next_pieces);
            return AEC_ERR_OUT_OF_BOUNDS;
        }
        new_start = target->data.source.start_frame - d;
    }

    target->data.source.start_frame = new_start;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

aec_error_t aec_document_ripple_delete(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len
) {
    aec_clipboard_t *tmp = NULL;
    aec_error_t err;
    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_document_cut(doc, start, len, &tmp);
    aec_clipboard_destroy(&tmp);
    return err;
}

aec_error_t aec_document_ripple_insert_silence(
    aec_document_t *doc,
    uint64_t at,
    uint64_t len
) {
    aec_error_t err;
    aec_frame_count_t next_total;
    aec_piece_t sil;
    aec_piece_list_t ins;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_paste_length_after(doc->total_frames, at, len, &next_total);
    if (err != AEC_OK) return err;

    sil.kind = AEC_PIECE_SILENCE;
    sil.data.silence.len_frames = len;
    ins.items = &sil;
    ins.len = 1u;

    err = doc_build_insert_pieces(doc, at, &ins, &next_pieces);
    if (err != AEC_OK) return err;
    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, next_total.frames);
    return AEC_OK;
}

aec_error_t aec_document_roll_edit(
    aec_document_t *doc,
    size_t boundary_index,
    int64_t delta_frames
) {
    aec_error_t err;
    aec_piece_list_t next_pieces = {NULL, 0u};
    aec_piece_t *L;
    aec_piece_t *R;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (boundary_index == 0u || boundary_index >= doc->pieces.len) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    if (delta_frames == 0) {
        return AEC_OK;
    }

    err = piece_list_transform_iter(&doc->pieces, &next_pieces, XFORM_CLONE, 0u, 0u, 1.0);
    if (err != AEC_OK) return err;

    L = &next_pieces.items[boundary_index - 1u];
    R = &next_pieces.items[boundary_index];
    if (L->kind == AEC_PIECE_CROSSFADE || R->kind == AEC_PIECE_CROSSFADE) {
        piece_list_free(&next_pieces);
        return AEC_ERR_INVALID_PARAMETER;
    }

    if (delta_frames > 0) {
        uint64_t d = (uint64_t)delta_frames;
        uint64_t r_len = piece_len_frames(R);
        if (d >= r_len) {
            piece_list_free(&next_pieces);
            return AEC_ERR_OUT_OF_BOUNDS;
        }
        /* Grow L tail by d */
        if (L->kind == AEC_PIECE_SILENCE) {
            L->data.silence.len_frames += d;
        } else {
            const aec_source_t *lsrc = doc->sources[L->data.source.buffer_id];
            if (!L->data.source.reversed) {
                uint64_t new_end = 0u;
                if (aec_checked_add_u64(L->data.source.start_frame,
                                        L->data.source.len_frames + d, &new_end) != AEC_OK ||
                    new_end > lsrc->len_frames) {
                    piece_list_free(&next_pieces);
                    return AEC_ERR_OUT_OF_BOUNDS;
                }
                L->data.source.len_frames += d;
            } else {
                if (d > L->data.source.start_frame) {
                    piece_list_free(&next_pieces);
                    return AEC_ERR_OUT_OF_BOUNDS;
                }
                L->data.source.start_frame -= d;
                L->data.source.len_frames += d;
            }
        }
        /* Shrink R front by d */
        if (R->kind == AEC_PIECE_SILENCE) {
            R->data.silence.len_frames -= d;
        } else {
            if (!R->data.source.reversed) {
                R->data.source.start_frame += d;
                R->data.source.len_frames -= d;
            } else {
                R->data.source.len_frames -= d;
            }
        }
    } else {
        uint64_t d = (delta_frames == INT64_MIN)
            ? ((uint64_t)INT64_MAX + 1u)
            : (uint64_t)(-delta_frames);
        uint64_t l_len = piece_len_frames(L);
        if (d >= l_len) {
            piece_list_free(&next_pieces);
            return AEC_ERR_OUT_OF_BOUNDS;
        }
        /* Shrink L tail by d */
        if (L->kind == AEC_PIECE_SILENCE) {
            L->data.silence.len_frames -= d;
        } else {
            if (!L->data.source.reversed) {
                L->data.source.len_frames -= d;
            } else {
                L->data.source.start_frame += d;
                L->data.source.len_frames -= d;
            }
        }
        /* Grow R front by d */
        if (R->kind == AEC_PIECE_SILENCE) {
            R->data.silence.len_frames += d;
        } else {
            const aec_source_t *rsrc = doc->sources[R->data.source.buffer_id];
            if (!R->data.source.reversed) {
                if (d > R->data.source.start_frame) {
                    piece_list_free(&next_pieces);
                    return AEC_ERR_OUT_OF_BOUNDS;
                }
                R->data.source.start_frame -= d;
                R->data.source.len_frames += d;
            } else {
                uint64_t new_end = 0u;
                if (aec_checked_add_u64(R->data.source.start_frame,
                                        R->data.source.len_frames + d, &new_end) != AEC_OK ||
                    new_end > rsrc->len_frames) {
                    piece_list_free(&next_pieces);
                    return AEC_ERR_OUT_OF_BOUNDS;
                }
                R->data.source.len_frames += d;
            }
        }
    }

    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

static int piece_list_is_pure_silence(const aec_piece_list_t *list) {
    size_t i;
    for (i = 0u; i < list->len; ++i) {
        if (list->items[i].kind != AEC_PIECE_SILENCE) {
            return 0;
        }
    }
    return 1;
}

aec_error_t aec_document_slide_region(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    int64_t delta_frames
) {
    aec_error_t err;
    uint64_t s = 0u, e = 0u;
    aec_piece_list_t clip = {NULL, 0u};
    aec_piece_list_t gap = {NULL, 0u};
    aec_piece_list_t left = {NULL, 0u};
    aec_piece_list_t right = {NULL, 0u};
    aec_piece_list_t sil_list = {NULL, 0u};
    aec_piece_list_t mid_pair = {NULL, 0u};
    aec_piece_list_t next_pieces = {NULL, 0u};
    uint64_t abs_d;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;
    if (delta_frames == 0) return AEC_OK;

    if (delta_frames > 0) {
        uint64_t slide_end = 0u;
        abs_d = (uint64_t)delta_frames;
        if (aec_checked_add_u64(e, abs_d, &slide_end) != AEC_OK) {
            return AEC_ERR_ARITHMETIC_OVERFLOW;
        }
        if (slide_end > doc->total_frames) {
            return AEC_ERR_OUT_OF_BOUNDS;
        }
        err = piece_list_transform_iter(&doc->pieces, &gap, XFORM_SLICE, e, abs_d, 1.0);
        if (err != AEC_OK) return err;
        if (!piece_list_is_pure_silence(&gap)) {
            piece_list_free(&gap);
            return AEC_ERR_INVALID_PARAMETER;
        }
        piece_list_free(&gap);

        err = piece_list_transform_iter(&doc->pieces, &clip, XFORM_SLICE, start, len, 1.0);
        if (err != AEC_OK) return err;

        sil_list.items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
        if (sil_list.items == NULL) goto fail;
        sil_list.len = 1u;
        sil_list.items[0].kind = AEC_PIECE_SILENCE;
        sil_list.items[0].data.silence.len_frames = abs_d;

        if (start > 0u) {
            err = piece_list_transform_iter(&doc->pieces, &left, XFORM_SLICE, 0u, start, 1.0);
            if (err != AEC_OK) goto fail;
        }
        if (slide_end < doc->total_frames) {
            err = piece_list_transform_iter(&doc->pieces, &right, XFORM_SLICE,
                                            slide_end, doc->total_frames - slide_end, 1.0);
            if (err != AEC_OK) goto fail;
        }
        err = concat_piece_lists_move(&sil_list, &clip, NULL, &mid_pair);
        if (err != AEC_OK) goto fail;
        err = concat_piece_lists_move(&left, &mid_pair, &right, &next_pieces);
        if (err != AEC_OK) goto fail;
    } else {
        uint64_t new_start;
        abs_d = (delta_frames == INT64_MIN)
            ? ((uint64_t)INT64_MAX + 1u)
            : (uint64_t)(-delta_frames);
        if (abs_d > start) {
            return AEC_ERR_OUT_OF_BOUNDS;
        }
        new_start = start - abs_d;
        err = piece_list_transform_iter(&doc->pieces, &gap, XFORM_SLICE, new_start, abs_d, 1.0);
        if (err != AEC_OK) return err;
        if (!piece_list_is_pure_silence(&gap)) {
            piece_list_free(&gap);
            return AEC_ERR_INVALID_PARAMETER;
        }
        piece_list_free(&gap);

        err = piece_list_transform_iter(&doc->pieces, &clip, XFORM_SLICE, start, len, 1.0);
        if (err != AEC_OK) return err;

        sil_list.items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
        if (sil_list.items == NULL) goto fail;
        sil_list.len = 1u;
        sil_list.items[0].kind = AEC_PIECE_SILENCE;
        sil_list.items[0].data.silence.len_frames = abs_d;

        if (new_start > 0u) {
            err = piece_list_transform_iter(&doc->pieces, &left, XFORM_SLICE, 0u, new_start, 1.0);
            if (err != AEC_OK) goto fail;
        }
        if (e < doc->total_frames) {
            err = piece_list_transform_iter(&doc->pieces, &right, XFORM_SLICE,
                                            e, doc->total_frames - e, 1.0);
            if (err != AEC_OK) goto fail;
        }
        err = concat_piece_lists_move(&clip, &sil_list, NULL, &mid_pair);
        if (err != AEC_OK) goto fail;
        err = concat_piece_lists_move(&left, &mid_pair, &right, &next_pieces);
        if (err != AEC_OK) goto fail;
    }

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) goto fail;
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;

fail:
    piece_list_free(&clip);
    piece_list_free(&sil_list);
    piece_list_free(&left);
    piece_list_free(&right);
    piece_list_free(&mid_pair);
    piece_list_free(&next_pieces);
    return err;
}

aec_error_t aec_document_comp_takes(
    aec_document_t *doc,
    const aec_comp_region_t *regions,
    size_t region_count,
    uint64_t xfade_frames,
    aec_crossfade_curve_t curve
) {
    aec_error_t err;
    size_t i;
    uint64_t total_len = 0u;
    aec_piece_list_t next_pieces = {NULL, 0u};

    if (doc == NULL || regions == NULL) return AEC_ERR_NULL_POINTER;
    if (region_count == 0u) return AEC_ERR_INVALID_PARAMETER;
    if (region_count > AEC_MAX_PIECES) return AEC_ERR_LIMIT_EXCEEDED;
    if (!aec_valid_curve(curve)) return AEC_ERR_INVALID_PARAMETER;
    if (xfade_frames > 0u) {
        aec_frame_count_t xf;
        err = aec_warrant_validate_xfade_u64(xfade_frames, &xf);
        if (err != AEC_OK) return err;
    }

    /* Validate all regions upfront before building pieces */
    for (i = 0u; i < region_count; ++i) {
        const aec_source_t *src = aec_document_get_source(doc, regions[i].buffer_id);
        double clean_g = 0.0;
        uint64_t s = 0u, e = 0u;
        if (src == NULL) return AEC_ERR_NOT_FOUND;
        err = aec_validate_gain(regions[i].gain, &clean_g);
        if (err != AEC_OK) return err;
        err = aec_warrant_validate_range_u64(
            regions[i].start_frame, regions[i].len_frames, src->len_frames, &s, &e);
        if (err != AEC_OK) return err;
        if (xfade_frames > 0u && region_count > 1u) {
            uint64_t needed = (i == 0u || i + 1u == region_count) ? xfade_frames : (xfade_frames * 2u);
            if (regions[i].len_frames < needed) {
                return AEC_ERR_INVALID_PARAMETER;
            }
        }
    }

    if (xfade_frames == 0u || region_count == 1u) {
        next_pieces.items = (aec_piece_t *)aec_calloc_checked(
            region_count, sizeof(aec_piece_t), &err);
        if (next_pieces.items == NULL) return err;
        next_pieces.len = region_count;
        for (i = 0u; i < region_count; ++i) {
            double clean_g = 0.0;
            (void)aec_validate_gain(regions[i].gain, &clean_g);
            next_pieces.items[i].kind = AEC_PIECE_SOURCE;
            next_pieces.items[i].data.source.buffer_id = regions[i].buffer_id;
            next_pieces.items[i].data.source.start_frame = regions[i].start_frame;
            next_pieces.items[i].data.source.len_frames = regions[i].len_frames;
            next_pieces.items[i].data.source.reversed = false;
            next_pieces.items[i].data.source.inverted = false;
            next_pieces.items[i].data.source.gain = clean_g;
            if (aec_checked_add_u64(total_len, regions[i].len_frames, &total_len) != AEC_OK) {
                piece_list_free(&next_pieces);
                return AEC_ERR_ARITHMETIC_OVERFLOW;
            }
            if (total_len > AEC_MAX_TOTAL_FRAMES) {
                piece_list_free(&next_pieces);
                return AEC_ERR_LIMIT_EXCEEDED;
            }
        }
    } else {
        /* Up to 2 * region_count - 1 pieces (body + xfade joins) */
        size_t max_out = region_count * 2u - 1u;
        size_t out_idx = 0u;
        if (max_out > AEC_MAX_PIECES) return AEC_ERR_LIMIT_EXCEEDED;
        next_pieces.items = (aec_piece_t *)aec_calloc_checked(max_out, sizeof(aec_piece_t), &err);
        if (next_pieces.items == NULL) return err;
        next_pieces.len = max_out;

        for (i = 0u; i < region_count; ++i) {
            double clean_g = 0.0;
            uint64_t lead_trim = (i == 0u) ? 0u : xfade_frames;
            uint64_t trail_trim = (i + 1u == region_count) ? 0u : xfade_frames;
            uint64_t body_len = regions[i].len_frames - lead_trim - trail_trim;
            (void)aec_validate_gain(regions[i].gain, &clean_g);

            if (body_len > 0u) {
                next_pieces.items[out_idx].kind = AEC_PIECE_SOURCE;
                next_pieces.items[out_idx].data.source.buffer_id = regions[i].buffer_id;
                next_pieces.items[out_idx].data.source.start_frame = regions[i].start_frame + lead_trim;
                next_pieces.items[out_idx].data.source.len_frames = body_len;
                next_pieces.items[out_idx].data.source.reversed = false;
                next_pieces.items[out_idx].data.source.inverted = false;
                next_pieces.items[out_idx].data.source.gain = clean_g;
                out_idx++;
                if (aec_checked_add_u64(total_len, body_len, &total_len) != AEC_OK ||
                    total_len > AEC_MAX_TOTAL_FRAMES) {
                    next_pieces.len = out_idx;
                    piece_list_free(&next_pieces);
                    return AEC_ERR_LIMIT_EXCEEDED;
                }
            }
            if (i + 1u < region_count) {
                double next_g = 0.0;
                aec_piece_list_t L = {NULL, 0u};
                aec_piece_list_t R = {NULL, 0u};
                (void)aec_validate_gain(regions[i + 1u].gain, &next_g);
                L.items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
                if (L.items == NULL) {
                    next_pieces.len = out_idx;
                    piece_list_free(&next_pieces);
                    return err;
                }
                L.len = 1u;
                L.items[0].kind = AEC_PIECE_SOURCE;
                L.items[0].data.source.buffer_id = regions[i].buffer_id;
                L.items[0].data.source.start_frame =
                    regions[i].start_frame + regions[i].len_frames - xfade_frames;
                L.items[0].data.source.len_frames = xfade_frames;
                L.items[0].data.source.reversed = false;
                L.items[0].data.source.inverted = false;
                L.items[0].data.source.gain = clean_g;

                R.items = (aec_piece_t *)aec_calloc_checked(1u, sizeof(aec_piece_t), &err);
                if (R.items == NULL) {
                    piece_list_free(&L);
                    next_pieces.len = out_idx;
                    piece_list_free(&next_pieces);
                    return err;
                }
                R.len = 1u;
                R.items[0].kind = AEC_PIECE_SOURCE;
                R.items[0].data.source.buffer_id = regions[i + 1u].buffer_id;
                R.items[0].data.source.start_frame = regions[i + 1u].start_frame;
                R.items[0].data.source.len_frames = xfade_frames;
                R.items[0].data.source.reversed = false;
                R.items[0].data.source.inverted = false;
                R.items[0].data.source.gain = next_g;

                next_pieces.items[out_idx].kind = AEC_PIECE_CROSSFADE;
                next_pieces.items[out_idx].data.xfade.left = L;
                next_pieces.items[out_idx].data.xfade.right = R;
                next_pieces.items[out_idx].data.xfade.len_frames = xfade_frames;
                next_pieces.items[out_idx].data.xfade.curve = curve;
                next_pieces.items[out_idx].data.xfade.window_start = 0u;
                next_pieces.items[out_idx].data.xfade.total_xfade_frames = xfade_frames;
                next_pieces.items[out_idx].data.xfade.reversed = false;
                out_idx++;
                if (aec_checked_add_u64(total_len, xfade_frames, &total_len) != AEC_OK ||
                    total_len > AEC_MAX_TOTAL_FRAMES) {
                    next_pieces.len = out_idx;
                    piece_list_free(&next_pieces);
                    return AEC_ERR_LIMIT_EXCEEDED;
                }
            }
        }
        next_pieces.len = out_idx;
    }

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, total_len);
    return AEC_OK;
}

/* ================================================================== */
/* Undo / Redo                                                        */
/* ================================================================== */

aec_error_t aec_document_undo(aec_document_t *doc) {
    size_t idx;
    aec_snapshot_t prev;
    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (doc->undo_len == 0u) return AEC_ERR_EMPTY_UNDO_STACK;

    idx = (doc->undo_head + doc->undo_len - 1u) % AEC_MAX_UNDO_DEPTH;
    prev = doc->undo_ring[idx];
    doc->undo_ring[idx].pieces.items = NULL;
    doc->undo_ring[idx].pieces.len = 0u;
    doc->undo_ring[idx].total_frames = 0u;
    doc->undo_len--;

    if (doc->redo_len >= AEC_MAX_UNDO_DEPTH) {
        size_t i;
        piece_list_free(&doc->redo_stack[0].pieces);
        for (i = 1u; i < AEC_MAX_UNDO_DEPTH; ++i) {
            doc->redo_stack[i - 1u] = doc->redo_stack[i];
        }
        doc->redo_len--;
    }
    doc->redo_stack[doc->redo_len].pieces = doc->pieces;
    doc->redo_stack[doc->redo_len].total_frames = doc->total_frames;
    doc->redo_len++;

    doc->pieces = prev.pieces;
    doc->total_frames = prev.total_frames;
    return AEC_OK;
}

aec_error_t aec_document_redo(aec_document_t *doc) {
    aec_snapshot_t next;
    size_t slot;
    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (doc->redo_len == 0u) return AEC_ERR_EMPTY_REDO_STACK;

    next = doc->redo_stack[doc->redo_len - 1u];
    doc->redo_stack[doc->redo_len - 1u].pieces.items = NULL;
    doc->redo_stack[doc->redo_len - 1u].pieces.len = 0u;
    doc->redo_stack[doc->redo_len - 1u].total_frames = 0u;
    doc->redo_len--;

    if (doc->undo_len >= AEC_MAX_UNDO_DEPTH) {
        piece_list_free(&doc->undo_ring[doc->undo_head].pieces);
        doc->undo_ring[doc->undo_head].total_frames = 0u;
        doc->undo_head = (doc->undo_head + 1u) % AEC_MAX_UNDO_DEPTH;
        doc->undo_len--;
    }
    slot = (doc->undo_head + doc->undo_len) % AEC_MAX_UNDO_DEPTH;
    doc->undo_ring[slot].pieces = doc->pieces;
    doc->undo_ring[slot].total_frames = doc->total_frames;
    doc->undo_len++;

    doc->pieces = next.pieces;
    doc->total_frames = next.total_frames;
    return AEC_OK;
}

/* ================================================================== */
/* Strictly Iterative Chunked Renderer (CWE-674 / CWE-400 / CWE-407)  */
/* ================================================================== */

typedef struct {
    const aec_piece_list_t *list;
    uint64_t start_frame;
    uint64_t end_frame;
    size_t piece_idx;
    uint64_t cursor;
    double **out_channels;
    size_t out_base;
    size_t depth;
    int in_xfade; /* 0: scan, 1: waiting left, 2: waiting right */
    const aec_piece_t *xf_piece;
    uint64_t xf_local_start;
    size_t xf_local_len;
    size_t xf_done;
    size_t xf_step;
    size_t xf_out_offset;
} render_frame_t;

typedef struct {
    double **left_ptrs;
    double *left_data;
    double **right_ptrs;
    double *right_data;
} render_scratch_t;

static void render_scratch_free(render_scratch_t *sc, size_t count, size_t out_channels) {
    size_t d;
    if (sc == NULL) return;
    for (d = 0u; d < count; ++d) {
        if (sc[d].left_data != NULL) {
            aec_volatile_zero(sc[d].left_data, out_channels * AEC_RENDER_CHUNK * sizeof(double));
            free(sc[d].left_data);
        }
        if (sc[d].right_data != NULL) {
            aec_volatile_zero(sc[d].right_data, out_channels * AEC_RENDER_CHUNK * sizeof(double));
            free(sc[d].right_data);
        }
        free(sc[d].left_ptrs);
        free(sc[d].right_ptrs);
    }
    free(sc);
}

static aec_error_t render_scratch_ensure(
    render_scratch_t *sc,
    size_t depth,
    size_t out_channels
) {
    aec_error_t err;
    size_t ch;
    if (sc[depth].left_data != NULL) {
        return AEC_OK;
    }
    sc[depth].left_ptrs = (double **)aec_calloc_checked(out_channels, sizeof(double *), &err);
    if (sc[depth].left_ptrs == NULL) return err;
    sc[depth].right_ptrs = (double **)aec_calloc_checked(out_channels, sizeof(double *), &err);
    if (sc[depth].right_ptrs == NULL) return err;
    sc[depth].left_data = (double *)aec_calloc_checked(
        out_channels * AEC_RENDER_CHUNK, sizeof(double), &err);
    if (sc[depth].left_data == NULL) return err;
    sc[depth].right_data = (double *)aec_calloc_checked(
        out_channels * AEC_RENDER_CHUNK, sizeof(double), &err);
    if (sc[depth].right_data == NULL) return err;
    for (ch = 0u; ch < out_channels; ++ch) {
        sc[depth].left_ptrs[ch] = sc[depth].left_data + (ch * AEC_RENDER_CHUNK);
        sc[depth].right_ptrs[ch] = sc[depth].right_data + (ch * AEC_RENDER_CHUNK);
    }
    return AEC_OK;
}

static aec_error_t render_charge_budget(uint64_t *budget, uint64_t frames) {
    if (frames > *budget) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    *budget -= frames;
    return AEC_OK;
}

static aec_error_t render_pieces_iter(
    const aec_document_t *doc,
    size_t out_channels,
    uint64_t start_frame,
    size_t num_frames,
    double **out_ptrs,
    uint64_t *budget
) {
    aec_error_t err = AEC_OK;
    size_t max_frames = AEC_MAX_XFADE_DEPTH + 2u;
    render_frame_t *stack = NULL;
    render_scratch_t *scratch = NULL;
    size_t sp = 0u;

    if (num_frames == 0u) return AEC_OK;

    stack = (render_frame_t *)aec_calloc_checked(max_frames, sizeof(render_frame_t), &err);
    if (stack == NULL) return err;
    scratch = (render_scratch_t *)aec_calloc_checked(max_frames, sizeof(render_scratch_t), &err);
    if (scratch == NULL) {
        free(stack);
        return err;
    }

    stack[0].list = &doc->pieces;
    stack[0].start_frame = start_frame;
    stack[0].end_frame = start_frame + (uint64_t)num_frames;
    stack[0].piece_idx = 0u;
    stack[0].cursor = 0u;
    stack[0].out_channels = out_ptrs;
    stack[0].out_base = 0u;
    stack[0].depth = 0u;
    stack[0].in_xfade = 0;
    sp = 1u;

    while (sp > 0u) {
        render_frame_t *f = &stack[sp - 1u];

        if (f->depth > AEC_MAX_XFADE_DEPTH) {
            err = AEC_ERR_LIMIT_EXCEEDED;
            goto cleanup;
        }

        if (f->in_xfade == 1) {
            /* Left chunk finished; now push right chunk */
            uint64_t chunk_start = f->xf_local_start + (uint64_t)f->xf_done;
            f->in_xfade = 2;
            if (sp >= max_frames || f->depth + 1u > AEC_MAX_XFADE_DEPTH) {
                err = AEC_ERR_LIMIT_EXCEEDED;
                goto cleanup;
            }
            memset(&stack[sp], 0, sizeof(render_frame_t));
            stack[sp].list = &f->xf_piece->data.xfade.right;
            stack[sp].start_frame = chunk_start;
            stack[sp].end_frame = chunk_start + (uint64_t)f->xf_step;
            stack[sp].out_channels = scratch[f->depth].right_ptrs;
            stack[sp].out_base = 0u;
            stack[sp].depth = f->depth + 1u;
            sp++;
            continue;
        } else if (f->in_xfade == 2) {
            /* Both left and right chunks finished; blend into f->out_channels */
            const aec_piece_t *xfp = f->xf_piece;
            uint64_t chunk_start = f->xf_local_start + (uint64_t)f->xf_done;
            size_t i;
            for (i = 0u; i < f->xf_step; ++i) {
                uint64_t local_idx = chunk_start + (uint64_t)i;
                uint64_t curve_pos;
                double lg = 0.0, rg = 0.0;
                size_t ch;
                if (xfp->data.xfade.reversed) {
                    uint64_t tail = (xfp->data.xfade.len_frames - 1u) - local_idx;
                    curve_pos = xfp->data.xfade.window_start + tail;
                } else {
                    curve_pos = xfp->data.xfade.window_start + local_idx;
                }
                err = aec_crossfade_gains_at(
                    xfp->data.xfade.curve, curve_pos, xfp->data.xfade.total_xfade_frames, &lg, &rg);
                if (err != AEC_OK) goto cleanup;
                for (ch = 0u; ch < out_channels; ++ch) {
                    double mixed = lg * scratch[f->depth].left_ptrs[ch][i] +
                                   rg * scratch[f->depth].right_ptrs[ch][i];
                    double clean = 0.0;
                    err = aec_canonicalize_sample(mixed, &clean);
                    if (err != AEC_OK) goto cleanup;
                    f->out_channels[ch][f->xf_out_offset + f->xf_done + i] = clean;
                }
            }
            f->xf_done += f->xf_step;
            if (f->xf_done < f->xf_local_len) {
                uint64_t next_chunk_start = f->xf_local_start + (uint64_t)f->xf_done;
                size_t rem = f->xf_local_len - f->xf_done;
                f->xf_step = rem < AEC_RENDER_CHUNK ? rem : AEC_RENDER_CHUNK;
                f->in_xfade = 1;
                if (sp >= max_frames || f->depth + 1u > AEC_MAX_XFADE_DEPTH) {
                    err = AEC_ERR_LIMIT_EXCEEDED;
                    goto cleanup;
                }
                memset(&stack[sp], 0, sizeof(render_frame_t));
                stack[sp].list = &xfp->data.xfade.left;
                stack[sp].start_frame = next_chunk_start;
                stack[sp].end_frame = next_chunk_start + (uint64_t)f->xf_step;
                stack[sp].out_channels = scratch[f->depth].left_ptrs;
                stack[sp].out_base = 0u;
                stack[sp].depth = f->depth + 1u;
                sp++;
                continue;
            } else {
                f->in_xfade = 0;
                f->cursor += piece_len_frames(xfp);
                f->piece_idx++;
                if (f->cursor >= f->end_frame) {
                    sp--;
                }
                continue;
            }
        }

        /* State 0: scan pieces in f->list */
        if (f->piece_idx >= f->list->len || f->cursor >= f->end_frame) {
            sp--;
            continue;
        }
        {
            const aec_piece_t *p = &f->list->items[f->piece_idx];
            uint64_t plen = piece_len_frames(p);
            uint64_t pend = 0u;
            if (aec_checked_add_u64(f->cursor, plen, &pend) != AEC_OK) {
                err = AEC_ERR_ARITHMETIC_OVERFLOW;
                goto cleanup;
            }
            if (pend > f->start_frame && f->cursor < f->end_frame) {
                uint64_t local_start = f->start_frame > f->cursor ? (f->start_frame - f->cursor) : 0u;
                uint64_t local_end = (f->end_frame < pend ? f->end_frame : pend) - f->cursor;
                size_t local_len = (size_t)(local_end - local_start);
                uint64_t cmax = f->cursor > f->start_frame ? f->cursor : f->start_frame;
                size_t out_offset = f->out_base + (size_t)(cmax - f->start_frame);

                err = render_charge_budget(budget, (uint64_t)local_len);
                if (err != AEC_OK) goto cleanup;

                if (p->kind == AEC_PIECE_SILENCE) {
                    size_t ch;
                    for (ch = 0u; ch < out_channels; ++ch) {
                        size_t i;
                        for (i = 0u; i < local_len; ++i) {
                            f->out_channels[ch][out_offset + i] = 0.0;
                        }
                    }
                } else if (p->kind == AEC_PIECE_SOURCE) {
                    const aec_source_span_t *spn = &p->data.source;
                    const aec_source_t *src;
                    uint64_t src_end = 0u;
                    size_t i;
                    if ((size_t)spn->buffer_id >= doc->source_count) {
                        err = AEC_ERR_NOT_FOUND;
                        goto cleanup;
                    }
                    src = doc->sources[spn->buffer_id];
                    if (src->channel_count != doc->channel_count) {
                        err = AEC_ERR_INVALID_PARAMETER;
                        goto cleanup;
                    }
                    if (aec_checked_add_u64(spn->start_frame, spn->len_frames, &src_end) != AEC_OK) {
                        err = AEC_ERR_ARITHMETIC_OVERFLOW;
                        goto cleanup;
                    }
                    if (src_end > src->len_frames) {
                        err = AEC_ERR_OUT_OF_BOUNDS;
                        goto cleanup;
                    }
                    for (i = 0u; i < local_len; ++i) {
                        uint64_t rel = local_start + (uint64_t)i;
                        size_t fidx = spn->reversed
                            ? (size_t)(src_end - 1u - rel)
                            : (size_t)(spn->start_frame + rel);
                        size_t ch;
                        for (ch = 0u; ch < out_channels; ++ch) {
                            double raw = src->channels[ch][fidx] * spn->gain;
                            double signed_v = spn->inverted ? -raw : raw;
                            double clean = 0.0;
                            err = aec_canonicalize_sample(signed_v, &clean);
                            if (err != AEC_OK) goto cleanup;
                            f->out_channels[ch][out_offset + i] = clean;
                        }
                    }
                } else if (p->kind == AEC_PIECE_CROSSFADE) {
                    err = render_scratch_ensure(scratch, f->depth, out_channels);
                    if (err != AEC_OK) goto cleanup;
                    f->xf_piece = p;
                    f->xf_local_start = local_start;
                    f->xf_local_len = local_len;
                    f->xf_done = 0u;
                    f->xf_step = local_len < AEC_RENDER_CHUNK ? local_len : AEC_RENDER_CHUNK;
                    f->xf_out_offset = out_offset;
                    f->in_xfade = 1;
                    if (sp >= max_frames || f->depth + 1u > AEC_MAX_XFADE_DEPTH) {
                        err = AEC_ERR_LIMIT_EXCEEDED;
                        goto cleanup;
                    }
                    memset(&stack[sp], 0, sizeof(render_frame_t));
                    stack[sp].list = &p->data.xfade.left;
                    stack[sp].start_frame = local_start;
                    stack[sp].end_frame = local_start + (uint64_t)f->xf_step;
                    stack[sp].out_channels = scratch[f->depth].left_ptrs;
                    stack[sp].out_base = 0u;
                    stack[sp].depth = f->depth + 1u;
                    sp++;
                    continue;
                }
            }
            f->cursor = pend;
            f->piece_idx++;
            if (f->cursor >= f->end_frame) {
                sp--;
            }
        }
    }

cleanup:
    render_scratch_free(scratch, max_frames, out_channels);
    free(stack);
    return err;
}

static aec_error_t render_range_internal(
    const aec_document_t *doc,
    size_t out_channels,
    uint64_t start_frame,
    size_t num_frames,
    aec_render_buffer_t **out_buf
) {
    aec_error_t err;
    uint64_t end_frame = 0u;
    aec_render_buffer_t *buf = NULL;
    size_t total_samples = 0u;
    size_t ch;
    uint64_t budget = AEC_MAX_RENDER_WORK_FRAMES;

    if (doc == NULL || out_buf == NULL) return AEC_ERR_NULL_POINTER;
    *out_buf = NULL;

    if (num_frames > AEC_MAX_RENDER_FRAMES) {
        return AEC_ERR_LIMIT_EXCEEDED;
    }
    if (aec_checked_add_u64(start_frame, (uint64_t)num_frames, &end_frame) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (end_frame > doc->total_frames) {
        return AEC_ERR_OUT_OF_BOUNDS;
    }
    if (out_channels == 0u || out_channels > doc->channel_count) {
        return AEC_ERR_INVALID_PARAMETER;
    }

    buf = (aec_render_buffer_t *)aec_calloc_checked(1u, sizeof(aec_render_buffer_t), &err);
    if (buf == NULL) return err;
    buf->channel_count = out_channels;
    buf->num_frames = num_frames;
    buf->channels = (double **)aec_calloc_checked(out_channels, sizeof(double *), &err);
    if (buf->channels == NULL) {
        aec_render_buffer_destroy(&buf);
        return err;
    }
    if (num_frames > 0u) {
        err = aec_checked_mul_sz(out_channels, num_frames, &total_samples);
        if (err != AEC_OK) {
            aec_render_buffer_destroy(&buf);
            return err;
        }
        buf->backing_data = (double *)aec_calloc_checked(total_samples, sizeof(double), &err);
        if (buf->backing_data == NULL) {
            aec_render_buffer_destroy(&buf);
            return err;
        }
        for (ch = 0u; ch < out_channels; ++ch) {
            buf->channels[ch] = buf->backing_data + (ch * num_frames);
        }
        err = render_pieces_iter(doc, out_channels, start_frame, num_frames, buf->channels, &budget);
        if (err != AEC_OK) {
            aec_render_buffer_destroy(&buf);
            return err;
        }
    }

    *out_buf = buf;
    return AEC_OK;
}

aec_error_t aec_document_render_range(
    const aec_document_t *doc,
    uint64_t start_frame,
    size_t num_frames,
    aec_render_buffer_t **out_buf
) {
    if (doc == NULL || out_buf == NULL) return AEC_ERR_NULL_POINTER;
    return render_range_internal(doc, doc->channel_count, start_frame, num_frames, out_buf);
}

void aec_render_buffer_destroy(aec_render_buffer_t **buf) {
    aec_render_buffer_t *b;
    if (buf == NULL || *buf == NULL) return;
    b = *buf;
    if (b->backing_data != NULL && b->channel_count > 0u && b->num_frames > 0u) {
        size_t total = 0u, bytes = 0u;
        if (aec_checked_mul_sz(b->channel_count, b->num_frames, &total) == AEC_OK &&
            aec_checked_mul_sz(total, sizeof(double), &bytes) == AEC_OK) {
            aec_volatile_zero(b->backing_data, bytes);
        }
        free(b->backing_data);
    }
    if (b->channels != NULL) {
        aec_volatile_zero(b->channels, b->channel_count * sizeof(double *));
        free(b->channels);
    }
    aec_volatile_zero(b, sizeof(*b));
    free(b);
    *buf = NULL;
}

/* ================================================================== */
/* Zero-Crossing Snap                                                 */
/* ================================================================== */

aec_error_t aec_document_snap_to_zero_crossing(
    const aec_document_t *doc,
    uint64_t frame,
    uint64_t max_search_frames,
    uint64_t *out_frame
) {
    aec_error_t err;
    uint64_t lo = 0u, hi = 0u;
    uint64_t look;
    uint64_t render_lo;
    uint64_t span64;
    size_t win_len;
    aec_render_buffer_t *buf = NULL;
    const double *ch0;
    size_t idx;
    int has_zc = 0;
    uint64_t best_zc_dist = 0u;
    uint64_t best_zc_frame = 0u;
    int has_min = 0;
    double best_min_amp = 0.0;
    uint64_t best_min_dist = 0u;
    uint64_t best_min_frame = 0u;

    if (doc == NULL || out_frame == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_snap_window_bounds(frame, max_search_frames, doc->total_frames, &lo, &hi);
    if (err != AEC_OK) return err;

    look = (lo > 0u) ? 1u : 0u;
    render_lo = lo - look;
    span64 = (hi - render_lo) + 1u;
    if (span64 > (uint64_t)SIZE_MAX) return AEC_ERR_ARITHMETIC_OVERFLOW;
    win_len = (size_t)span64;

    err = render_range_internal(doc, 1u, render_lo, win_len, &buf);
    if (err != AEC_OK) return err;
    ch0 = buf->channels[0];

    for (idx = 0u; idx < win_len; ++idx) {
        uint64_t abs_frame;
        uint64_t dist;
        double sample;
        int is_exact_zero;
        int is_sign_change;
        double abs_amp;

        if ((uint64_t)idx < look) {
            continue;
        }
        abs_frame = render_lo + (uint64_t)idx;
        dist = (abs_frame >= frame) ? (abs_frame - frame) : (frame - abs_frame);
        sample = ch0[idx];
        is_exact_zero = (sample == 0.0);
        is_sign_change = (idx > 0u) &&
            ((ch0[idx - 1u] < 0.0 && sample > 0.0) ||
             (ch0[idx - 1u] > 0.0 && sample < 0.0));

        if (is_exact_zero || is_sign_change) {
            if (!has_zc || dist < best_zc_dist || (dist == best_zc_dist && abs_frame < best_zc_frame)) {
                has_zc = 1;
                best_zc_dist = dist;
                best_zc_frame = abs_frame;
            }
        }

        abs_amp = aec_abs_d(sample);
        if (!has_min || abs_amp < best_min_amp ||
            (abs_amp == best_min_amp &&
             (dist < best_min_dist || (dist == best_min_dist && abs_frame < best_min_frame)))) {
            has_min = 1;
            best_min_amp = abs_amp;
            best_min_dist = dist;
            best_min_frame = abs_frame;
        }
    }

    aec_render_buffer_destroy(&buf);
    if (has_zc) {
        *out_frame = best_zc_frame;
    } else if (has_min) {
        *out_frame = best_min_frame;
    } else {
        *out_frame = frame;
    }
    return AEC_OK;
}

/* ================================================================== */
/* Peak & ITU-R BS.1770-4 LUFS Metering and Normalization             */
/* ================================================================== */

typedef struct {
    double b0, b1, b2, a1, a2;
    double z1, z2;
} kw_biquad_t;

static void kw_design_stage1(double fs, kw_biquad_t *q) {
    double f0 = 1681.974450955533;
    double g_db = 3.999843853973347;
    double qf = 0.7071752369554196;
    double k = tan(AEC_PI * f0 / fs);
    double vh = pow(10.0, g_db / 20.0);
    double vb = pow(vh, 0.4996667741545416);
    double a0 = 1.0 + k / qf + k * k;
    q->b0 = (vh + vb * k / qf + k * k) / a0;
    q->b1 = 2.0 * (k * k - vh) / a0;
    q->b2 = (vh - vb * k / qf + k * k) / a0;
    q->a1 = 2.0 * (k * k - 1.0) / a0;
    q->a2 = (1.0 - k / qf + k * k) / a0;
    q->z1 = 0.0;
    q->z2 = 0.0;
}

static void kw_design_stage2(double fs, kw_biquad_t *q) {
    double f0 = 38.13547087602444;
    double qf = 0.5003270373238773;
    double k = tan(AEC_PI * f0 / fs);
    double a0 = 1.0 + k / qf + k * k;
    q->b0 = 1.0 / a0;
    q->b1 = -2.0 / a0;
    q->b2 = 1.0 / a0;
    q->a1 = 2.0 * (k * k - 1.0) / a0;
    q->a2 = (1.0 - k / qf + k * k) / a0;
    q->z1 = 0.0;
    q->z2 = 0.0;
}

static double kw_step(kw_biquad_t *q, double x) {
    double y = q->b0 * x + q->z1;
    double z1_next = q->b1 * x - q->a1 * y + q->z2;
    double z2_next = q->b2 * x - q->a2 * y;
    q->z1 = aec_abs_d(z1_next) < AEC_SUBNORMAL_THRESHOLD ? 0.0 : z1_next;
    q->z2 = aec_abs_d(z2_next) < AEC_SUBNORMAL_THRESHOLD ? 0.0 : z2_next;
    return y;
}

aec_error_t aec_document_measure_loudness(
    const aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_loudness_t *out_loudness
) {
    aec_error_t err = AEC_OK;
    uint64_t s = 0u, e = 0u;
    double fs;
    size_t ch_count;
    size_t block_frames;
    size_t hop_frames;
    size_t sub_slots;
    double *sub_energy = NULL; /* sub_slots * ch_count */
    kw_biquad_t *s1 = NULL;
    kw_biquad_t *s2 = NULL;
    double *block_powers = NULL;
    size_t block_cap = 0u;
    size_t block_count = 0u;
    size_t cur_slot = 0u;
    size_t slot_fill = 0u;
    size_t total_slots_filled = 0u;
    double peak_lin = 0.0;
    uint64_t done = 0u;
    size_t ch;
    double *chunk_data = NULL;
    double **chunk_ptrs = NULL;
    /* ONE call-wide work budget (CWE-400 / CWE-407): a per-chunk budget would let a
     * deep crossfade tree amplify a single call into 65,536 x 16.7M evaluations. */
    uint64_t budget = AEC_MAX_RENDER_WORK_FRAMES;

    if (doc == NULL || out_loudness == NULL) return AEC_ERR_NULL_POINTER;
    err = aec_warrant_validate_range_u64(start, len, doc->total_frames, &s, &e);
    if (err != AEC_OK) return err;

    fs = (double)doc->sample_rate_hz;
    ch_count = doc->channel_count;
    block_frames = (size_t)(0.4 * fs + 0.5);
    if (block_frames < 4u) block_frames = 4u;
    hop_frames = block_frames / 4u;
    if (hop_frames < 1u) hop_frames = 1u;
    sub_slots = 4u;

    s1 = (kw_biquad_t *)aec_calloc_checked(ch_count, sizeof(kw_biquad_t), &err);
    if (s1 == NULL) goto cleanup;
    s2 = (kw_biquad_t *)aec_calloc_checked(ch_count, sizeof(kw_biquad_t), &err);
    if (s2 == NULL) goto cleanup;
    sub_energy = (double *)aec_calloc_checked(sub_slots * ch_count, sizeof(double), &err);
    if (sub_energy == NULL) goto cleanup;
    chunk_ptrs = (double **)aec_calloc_checked(ch_count, sizeof(double *), &err);
    if (chunk_ptrs == NULL) goto cleanup;
    chunk_data = (double *)aec_calloc_checked(ch_count * AEC_RENDER_CHUNK, sizeof(double), &err);
    if (chunk_data == NULL) goto cleanup;

    for (ch = 0u; ch < ch_count; ++ch) {
        kw_design_stage1(fs, &s1[ch]);
        kw_design_stage2(fs, &s2[ch]);
        chunk_ptrs[ch] = chunk_data + (ch * AEC_RENDER_CHUNK);
    }

    block_cap = 256u;
    block_powers = (double *)aec_calloc_checked(block_cap, sizeof(double), &err);
    if (block_powers == NULL) goto cleanup;

    while (done < len) {
        uint64_t rem = len - done;
        size_t step = rem < (uint64_t)AEC_RENDER_CHUNK ? (size_t)rem : AEC_RENDER_CHUNK;
        size_t i;

        err = render_pieces_iter(doc, ch_count, start + done, step, chunk_ptrs, &budget);
        if (err != AEC_OK) goto cleanup;

        for (i = 0u; i < step; ++i) {
            for (ch = 0u; ch < ch_count; ++ch) {
                double x = chunk_ptrs[ch][i];
                double ax = aec_abs_d(x);
                double y;
                if (ax > peak_lin) peak_lin = ax;
                y = kw_step(&s2[ch], kw_step(&s1[ch], x));
                sub_energy[cur_slot * ch_count + ch] += y * y;
            }
            slot_fill++;
            if (slot_fill == hop_frames) {
                total_slots_filled++;
                if (total_slots_filled >= sub_slots) {
                    double z_sum = 0.0;
                    double l_j;
                    for (ch = 0u; ch < ch_count; ++ch) {
                        double e_ch = 0.0;
                        size_t k;
                        double weight = (ch == 3u || ch == 4u) ? 1.41 : 1.0;
                        for (k = 0u; k < sub_slots; ++k) {
                            e_ch += sub_energy[k * ch_count + ch];
                        }
                        z_sum += weight * (e_ch / (double)(sub_slots * hop_frames));
                    }
                    l_j = (z_sum > 1.0e-30) ? (-0.691 + 10.0 * log10(z_sum)) : AEC_SILENCE_DBFS;
                    if (l_j > -70.0) {
                        if (block_count == block_cap) {
                            size_t next_cap = block_cap * 2u;
                            double *next_bp;
                            if (next_cap * sizeof(double) > AEC_MAX_ALLOC_BYTES) {
                                err = AEC_ERR_LIMIT_EXCEEDED;
                                goto cleanup;
                            }
                            next_bp = (double *)realloc(block_powers, next_cap * sizeof(double));
                            if (next_bp == NULL) {
                                err = AEC_ERR_ALLOC;
                                goto cleanup;
                            }
                            block_powers = next_bp;
                            block_cap = next_cap;
                        }
                        block_powers[block_count++] = z_sum;
                    }
                }
                cur_slot = (cur_slot + 1u) % sub_slots;
                for (ch = 0u; ch < ch_count; ++ch) {
                    sub_energy[cur_slot * ch_count + ch] = 0.0;
                }
                slot_fill = 0u;
            }
        }
        done += (uint64_t)step;
    }

    /* Short-clip fallback when total len < 400 ms block */
    if (total_slots_filled < sub_slots && len > 0u) {
        double z_sum = 0.0;
        double l_j;
        for (ch = 0u; ch < ch_count; ++ch) {
            double e_ch = 0.0;
            size_t k;
            double weight = (ch == 3u || ch == 4u) ? 1.41 : 1.0;
            for (k = 0u; k < sub_slots; ++k) {
                e_ch += sub_energy[k * ch_count + ch];
            }
            z_sum += weight * (e_ch / (double)len);
        }
        l_j = (z_sum > 1.0e-30) ? (-0.691 + 10.0 * log10(z_sum)) : AEC_SILENCE_DBFS;
        if (l_j > -70.0) {
            block_powers[block_count++] = z_sum;
        }
    }

    out_loudness->peak_linear = peak_lin;
    out_loudness->peak_dbfs = (peak_lin > 1.0e-30) ? (20.0 * log10(peak_lin)) : AEC_SILENCE_DBFS;

    if (block_count == 0u) {
        out_loudness->integrated_lufs = AEC_SILENCE_DBFS;
    } else {
        double sum_abs = 0.0;
        double mean_abs;
        double rel_gate;
        double sum_rel = 0.0;
        size_t rel_count = 0u;
        size_t b;
        for (b = 0u; b < block_count; ++b) {
            sum_abs += block_powers[b];
        }
        mean_abs = sum_abs / (double)block_count;
        rel_gate = -0.691 + 10.0 * log10(mean_abs) - 10.0;
        for (b = 0u; b < block_count; ++b) {
            double lb = -0.691 + 10.0 * log10(block_powers[b]);
            if (lb > rel_gate) {
                sum_rel += block_powers[b];
                rel_count++;
            }
        }
        if (rel_count == 0u) {
            out_loudness->integrated_lufs = AEC_SILENCE_DBFS;
        } else {
            out_loudness->integrated_lufs = -0.691 + 10.0 * log10(sum_rel / (double)rel_count);
        }
    }

cleanup:
    free(s1);
    free(s2);
    free(sub_energy);
    free(block_powers);
    free(chunk_ptrs);
    if (chunk_data != NULL) {
        aec_volatile_zero(chunk_data, ch_count * AEC_RENDER_CHUNK * sizeof(double));
        free(chunk_data);
    }
    return err;
}

static aec_error_t doc_apply_gain_range(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    double gain_scale
) {
    aec_error_t err;
    aec_piece_list_t target = {NULL, 0u};
    aec_piece_list_t scaled = {NULL, 0u};
    aec_piece_list_t next_pieces = {NULL, 0u};

    err = piece_list_transform_iter(&doc->pieces, &target, XFORM_SLICE, start, len, 1.0);
    if (err != AEC_OK) return err;
    err = piece_list_transform_iter(&target, &scaled, XFORM_SCALE_GAIN, 0u, 0u, gain_scale);
    piece_list_free(&target);
    if (err != AEC_OK) return err;

    err = doc_build_replace_pieces(doc, start, len, &scaled, &next_pieces);
    piece_list_free(&scaled);
    if (err != AEC_OK) return err;

    (void)coalesce_piece_list(&next_pieces);
    err = validate_piece_list_budget_and_tree(doc, &next_pieces, NULL);
    if (err != AEC_OK) {
        piece_list_free(&next_pieces);
        return err;
    }
    doc_commit_edit(doc, next_pieces, doc->total_frames);
    return AEC_OK;
}

aec_error_t aec_document_normalize_peak(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    double target_peak_db
) {
    aec_error_t err;
    aec_loudness_t m;
    double scale;
    double clean_scale = 0.0;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (!aec_isfinite_d(target_peak_db) || target_peak_db < -120.0 || target_peak_db > 24.0) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    err = aec_document_measure_loudness(doc, start, len, &m);
    if (err != AEC_OK) return err;
    if (m.peak_linear <= 1.0e-30) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    scale = pow(10.0, (target_peak_db - m.peak_dbfs) / 20.0);
    err = aec_validate_gain(scale, &clean_scale);
    if (err != AEC_OK) return err;
    return doc_apply_gain_range(doc, start, len, clean_scale);
}

aec_error_t aec_document_normalize_lufs(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    double target_lufs
) {
    aec_error_t err;
    aec_loudness_t m;
    double scale;
    double clean_scale = 0.0;

    if (doc == NULL) return AEC_ERR_NULL_POINTER;
    if (!aec_isfinite_d(target_lufs) || target_lufs < -69.0 || target_lufs > 0.0) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    err = aec_document_measure_loudness(doc, start, len, &m);
    if (err != AEC_OK) return err;
    if (m.integrated_lufs <= -70.0) {
        return AEC_ERR_INVALID_PARAMETER;
    }
    scale = pow(10.0, (target_lufs - m.integrated_lufs) / 20.0);
    err = aec_validate_gain(scale, &clean_scale);
    if (err != AEC_OK) return err;
    return doc_apply_gain_range(doc, start, len, clean_scale);
}

/* ================================================================== */
/* Canonical 16-bit PCM RIFF/WAVE Export (pcm-audio Parity)           */
/* ================================================================== */

static void write_u16_le(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static void write_u32_le(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static int16_t float_to_pcm16_safe(double sample) {
    double clamped = sample;
    double scaled;
    double rounded;
    if (!aec_isfinite_d(clamped)) {
        return 0;
    }
    if (clamped > 1.0) clamped = 1.0;
    if (clamped < -1.0) clamped = -1.0;
    scaled = (clamped >= 0.0) ? (clamped * 32767.0) : (clamped * 32768.0);
    rounded = (scaled >= 0.0) ? floor(scaled + 0.5) : ceil(scaled - 0.5);
    if (rounded >= 32767.0) return 32767;
    if (rounded <= -32768.0) return -32768;
    return (int16_t)rounded;
}

static aec_error_t validate_wav_export_limits(
    uint32_t sample_rate_hz,
    size_t channel_count,
    size_t num_frames
) {
    size_t total_samples = 0u;
    uint64_t data_bytes = 0u;
    uint64_t file_bytes = 0u;
    double duration;

    if (num_frames == 0u) return AEC_ERR_INVALID_PARAMETER;
    if (num_frames > AEC_MAX_RENDER_FRAMES) return AEC_ERR_LIMIT_EXCEEDED;
    if (channel_count == 0u || channel_count > AEC_WAV_MAX_CHANNELS) {
        return AEC_ERR_PCM_EXPORT_ERROR;
    }
    if (sample_rate_hz == 0u || sample_rate_hz > AEC_WAV_MAX_SAMPLE_RATE_HZ) {
        return AEC_ERR_PCM_EXPORT_ERROR;
    }
    if (aec_checked_mul_sz(num_frames, channel_count, &total_samples) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (total_samples > AEC_WAV_MAX_SAMPLES) {
        return AEC_ERR_PCM_EXPORT_ERROR;
    }
    duration = (double)total_samples / (double)sample_rate_hz;
    if (duration > AEC_WAV_MAX_DURATION_SEC) {
        return AEC_ERR_PCM_EXPORT_ERROR;
    }
    if (aec_checked_mul_u64((uint64_t)total_samples, 2u, &data_bytes) != AEC_OK ||
        aec_checked_add_u64(data_bytes, (uint64_t)AEC_WAV_HEADER_BYTES, &file_bytes) != AEC_OK) {
        return AEC_ERR_ARITHMETIC_OVERFLOW;
    }
    if (file_bytes > (uint64_t)AEC_WAV_MAX_BYTES) {
        return AEC_ERR_PCM_EXPORT_ERROR;
    }
    return AEC_OK;
}

aec_error_t aec_document_export_wav_bytes(
    const aec_document_t *doc,
    uint64_t start_frame,
    size_t num_frames,
    aec_wav_bytes_t **out_wav
) {
    aec_error_t err;
    aec_render_buffer_t *rb = NULL;
    aec_wav_bytes_t *wav = NULL;
    size_t total_samples;
    size_t data_bytes;
    size_t total_bytes;
    uint32_t sr;
    uint16_t ch16;
    uint16_t block_align;
    uint32_t byte_rate;
    size_t f, ch, pos;

    if (doc == NULL || out_wav == NULL) return AEC_ERR_NULL_POINTER;
    *out_wav = NULL;

    err = validate_wav_export_limits(doc->sample_rate_hz, doc->channel_count, num_frames);
    if (err != AEC_OK) return err;

    err = aec_document_render_range(doc, start_frame, num_frames, &rb);
    if (err != AEC_OK) return err;

    total_samples = num_frames * doc->channel_count;
    data_bytes = total_samples * 2u;
    total_bytes = AEC_WAV_HEADER_BYTES + data_bytes;

    wav = (aec_wav_bytes_t *)aec_calloc_checked(1u, sizeof(aec_wav_bytes_t), &err);
    if (wav == NULL) {
        aec_render_buffer_destroy(&rb);
        return err;
    }
    wav->data = (uint8_t *)aec_calloc_checked(total_bytes, sizeof(uint8_t), &err);
    if (wav->data == NULL) {
        aec_render_buffer_destroy(&rb);
        aec_wav_bytes_destroy(&wav);
        return err;
    }
    wav->len = total_bytes;

    sr = doc->sample_rate_hz;
    ch16 = (uint16_t)doc->channel_count;
    block_align = (uint16_t)(ch16 * 2u);
    byte_rate = sr * (uint32_t)block_align;

    /* RIFF header */
    memcpy(wav->data + 0, "RIFF", 4u);
    write_u32_le(wav->data + 4, (uint32_t)(total_bytes - 8u));
    memcpy(wav->data + 8, "WAVE", 4u);
    /* fmt subchunk */
    memcpy(wav->data + 12, "fmt ", 4u);
    write_u32_le(wav->data + 16, 16u);
    write_u16_le(wav->data + 20, 1u);
    write_u16_le(wav->data + 22, ch16);
    write_u32_le(wav->data + 24, sr);
    write_u32_le(wav->data + 28, byte_rate);
    write_u16_le(wav->data + 32, block_align);
    write_u16_le(wav->data + 34, 16u);
    /* data subchunk */
    memcpy(wav->data + 36, "data", 4u);
    write_u32_le(wav->data + 40, (uint32_t)data_bytes);

    pos = AEC_WAV_HEADER_BYTES;
    for (f = 0u; f < num_frames; ++f) {
        for (ch = 0u; ch < doc->channel_count; ++ch) {
            int16_t q = float_to_pcm16_safe(rb->channels[ch][f]);
            write_u16_le(wav->data + pos, (uint16_t)q);
            pos += 2u;
        }
    }

    aec_render_buffer_destroy(&rb);
    *out_wav = wav;
    return AEC_OK;
}

void aec_wav_bytes_destroy(aec_wav_bytes_t **wav) {
    aec_wav_bytes_t *w;
    if (wav == NULL || *wav == NULL) return;
    w = *wav;
    if (w->data != NULL && w->len > 0u) {
        aec_volatile_zero(w->data, w->len);
        free(w->data);
    }
    aec_volatile_zero(w, sizeof(*w));
    free(w);
    *wav = NULL;
}

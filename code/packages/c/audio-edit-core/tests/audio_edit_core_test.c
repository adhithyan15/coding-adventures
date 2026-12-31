/*
 * audio_edit_core_test.c — Unit, Warrant, Extended DAW, Hostile-Input, Heap-Boundary & PBT Tests (pure ISO C17).
 */
#include "audio_edit_core.h"
#include "iso_test.h"

#include <float.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static double t_abs(double x) {
    return x < 0.0 ? -x : x;
}

/* IEEE-754 specials are built from bit patterns, never from 0.0/0.0 or 1.0/0.0:
 * those divisions trap under -fsanitize=float-divide-by-zero (CWE-369). */
static double bits_to_double(uint64_t bits) {
    double d;
    memcpy(&d, &bits, sizeof(d));
    return d;
}

static double make_nan(void) {
    return bits_to_double(UINT64_C(0x7FF8000000000000));
}

static double make_pos_inf(void) {
    return bits_to_double(UINT64_C(0x7FF0000000000000));
}

static double make_neg_inf(void) {
    return bits_to_double(UINT64_C(0xFFF0000000000000));
}

static double make_neg_zero(void) {
    volatile double n = -1.0;
    volatile double z = 0.0;
    return n * z;
}

static void assert_hygienic(double v, double lo, double hi) {
    double nz = make_neg_zero();
    ISO_CHECK((v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX));
    ISO_CHECK(v >= lo && v <= hi);
    ISO_CHECK(v == 0.0 || t_abs(v) >= AEC_SUBNORMAL_THRESHOLD);
    ISO_CHECK(memcmp(&v, &nz, sizeof(double)) != 0);
}

typedef struct {
    uint64_t state;
} splitmix64_t;

static uint64_t sm_next(splitmix64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9E3779B97F4A7C15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
    return z ^ (z >> 31);
}

static uint64_t sm_bounded(splitmix64_t *rng, uint64_t n) {
    uint64_t threshold = (UINT64_C(0) - n) % n;
    for (;;) {
        uint64_t x = sm_next(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static double sm_bipolar(splitmix64_t *rng) {
    return ((double)(sm_next(rng) >> 11) / 9007199254740992.0) * 2.0 - 1.0;
}

static aec_source_t *make_ramp_source(uint32_t sr, size_t frames) {
    double *c0 = (double *)malloc(frames * sizeof(double));
    double *c1 = (double *)malloc(frames * sizeof(double));
    const double *ptrs[2];
    aec_source_t *src = NULL;
    size_t i;
    double denom = (double)(frames > 2u ? (frames - 1u) : 1u);
    for (i = 0u; i < frames; ++i) {
        double v = -0.8 + 1.6 * ((double)i / denom);
        c0[i] = v;
        c1[i] = -v;
    }
    ptrs[0] = c0;
    ptrs[1] = c1;
    ISO_CHECK_EQ_INT(aec_source_create(sr, 2u, frames, ptrs, &src), AEC_OK);
    free(c0);
    free(c1);
    return src;
}

static void test_warrant_8_ops(void) {
    uint64_t a = 0u, b = 0u;
    aec_frame_count_t fc;
    aec_piece_count_t pc;
    aec_undo_step_t us;

    /* 1. validate_range_u64 */
    ISO_CHECK_EQ_INT(aec_warrant_validate_range_u64(100u, 250u, 1000u, &a, &b), AEC_OK);
    ISO_CHECK(a == 100u && b == 350u);
    ISO_CHECK_EQ_INT(aec_warrant_validate_range_u64(100u, 0u, 1000u, &a, &b), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_warrant_validate_range_u64(UINT64_MAX, 1u, 1000u, &a, &b), AEC_ERR_ARITHMETIC_OVERFLOW);
    ISO_CHECK_EQ_INT(aec_warrant_validate_range_u64(900u, 101u, 1000u, &a, &b), AEC_ERR_OUT_OF_BOUNDS);
    ISO_CHECK_EQ_INT(aec_warrant_validate_range_u64(0u, 1u, AEC_MAX_TOTAL_FRAMES + 1u, &a, &b), AEC_ERR_LIMIT_EXCEEDED);

    /* 2. validate_xfade_u64 */
    ISO_CHECK_EQ_INT(aec_warrant_validate_xfade_u64(4800u, &fc), AEC_OK);
    ISO_CHECK(fc.frames == 4800u);
    ISO_CHECK_EQ_INT(aec_warrant_validate_xfade_u64(0u, &fc), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_warrant_validate_xfade_u64(AEC_MAX_XFADE_FRAMES + 1u, &fc), AEC_ERR_LIMIT_EXCEEDED);

    /* 3. validate_piece_budget_u64 */
    ISO_CHECK_EQ_INT(aec_warrant_validate_piece_budget_u64(100u, 3u, &pc), AEC_OK);
    ISO_CHECK(pc.pieces == 103u);
    ISO_CHECK_EQ_INT(aec_warrant_validate_piece_budget_u64(65535u, 1u, &pc), AEC_OK);
    ISO_CHECK(pc.pieces == 65536u);
    ISO_CHECK_EQ_INT(aec_warrant_validate_piece_budget_u64(65536u, 1u, &pc), AEC_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(aec_warrant_validate_piece_budget_u64(UINT64_MAX, 1u, &pc), AEC_ERR_ARITHMETIC_OVERFLOW);

    /* 4. validate_undo_depth_u64 */
    ISO_CHECK_EQ_INT(aec_warrant_validate_undo_depth_u64(0u, &us), AEC_OK);
    ISO_CHECK(us.depth_after == 1u && us.evicted == 0u);
    ISO_CHECK_EQ_INT(aec_warrant_validate_undo_depth_u64(256u, &us), AEC_OK);
    ISO_CHECK(us.depth_after == 256u && us.evicted == 1u);
    ISO_CHECK_EQ_INT(aec_warrant_validate_undo_depth_u64(257u, &us), AEC_ERR_LIMIT_EXCEEDED);

    /* 5. split_piece_bounds */
    ISO_CHECK_EQ_INT(aec_warrant_split_piece_bounds(100u, 500u, 250u, &a, &b), AEC_OK);
    ISO_CHECK(a == 150u && b == 350u);
    ISO_CHECK_EQ_INT(aec_warrant_split_piece_bounds(100u, 500u, 100u, &a, &b), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_warrant_split_piece_bounds(100u, 500u, 600u, &a, &b), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_warrant_split_piece_bounds(UINT64_MAX - 5u, 10u, UINT64_MAX - 3u, &a, &b), AEC_ERR_ARITHMETIC_OVERFLOW);

    /* 6. cut_length_after */
    ISO_CHECK_EQ_INT(aec_warrant_cut_length_after(1000u, 200u, 300u, &fc), AEC_OK);
    ISO_CHECK(fc.frames == 700u);
    ISO_CHECK_EQ_INT(aec_warrant_cut_length_after(1000u, 0u, 1000u, &fc), AEC_OK);
    ISO_CHECK(fc.frames == 0u);

    /* 7. paste_length_after */
    ISO_CHECK_EQ_INT(aec_warrant_paste_length_after(1000u, 500u, 250u, &fc), AEC_OK);
    ISO_CHECK(fc.frames == 1250u);
    ISO_CHECK_EQ_INT(aec_warrant_paste_length_after(1000u, 1001u, 10u, &fc), AEC_ERR_OUT_OF_BOUNDS);
    ISO_CHECK_EQ_INT(aec_warrant_paste_length_after(AEC_MAX_TOTAL_FRAMES, 0u, 1u, &fc), AEC_ERR_LIMIT_EXCEEDED);

    /* 8. snap_window_bounds */
    ISO_CHECK_EQ_INT(aec_warrant_snap_window_bounds(50u, 100u, 1000u, &a, &b), AEC_OK);
    ISO_CHECK(a == 0u && b == 150u);
    ISO_CHECK_EQ_INT(aec_warrant_snap_window_bounds(950u, 100u, 1000u, &a, &b), AEC_OK);
    ISO_CHECK(a == 850u && b == 999u);
    ISO_CHECK_EQ_INT(aec_warrant_snap_window_bounds(0u, 10u, 0u, &a, &b), AEC_ERR_OUT_OF_BOUNDS);
    ISO_CHECK_EQ_INT(aec_warrant_snap_window_bounds(5u, AEC_MAX_SNAP_WINDOW + 1u, 1000u, &a, &b), AEC_ERR_LIMIT_EXCEEDED);
}

static void test_core_cut_copy_paste_split_trim_undo_redo(void) {
    aec_source_t *src = make_ramp_source(48000u, 100u);
    aec_document_t *doc = NULL;
    aec_clipboard_t *clip = NULL;
    aec_clipboard_t *cut_clip = NULL;
    aec_render_buffer_t *rb = NULL;
    double orig0 = 0.0;

    ISO_CHECK_EQ_INT(aec_document_from_source(src, &doc), AEC_OK);
    /* Caller can destroy their own source immediately; doc owns an isolated copy */
    aec_source_destroy(&src);
    ISO_CHECK(src == NULL);

    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 100u);
    ISO_CHECK_EQ_UINT(aec_document_piece_count(doc), 1u);

    ISO_CHECK_EQ_INT(aec_document_split(doc, 40u), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_piece_count(doc), 2u);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 100u);

    ISO_CHECK_EQ_INT(aec_document_copy(doc, 10u, 20u, &clip), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_clipboard_len_frames(clip), 20u);

    ISO_CHECK_EQ_INT(aec_document_cut(doc, 20u, 30u, &cut_clip), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_clipboard_len_frames(cut_clip), 30u);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 70u);

    ISO_CHECK_EQ_INT(aec_document_paste(doc, 10u, clip), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 90u);

    ISO_CHECK_EQ_INT(aec_document_trim(doc, 5u, 50u), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 50u);

    /* Undo back through trim, paste, cut, split */
    ISO_CHECK_EQ_INT(aec_document_undo(doc), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 90u);
    ISO_CHECK_EQ_INT(aec_document_undo(doc), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 70u);
    ISO_CHECK_EQ_INT(aec_document_undo(doc), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 100u);
    ISO_CHECK_EQ_INT(aec_document_undo(doc), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_piece_count(doc), 1u);
    ISO_CHECK_EQ_INT(aec_document_undo(doc), AEC_ERR_EMPTY_UNDO_STACK);

    /* Redo forward, then silence clears redo */
    ISO_CHECK_EQ_INT(aec_document_redo(doc), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_redo(doc), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 70u);
    ISO_CHECK_EQ_INT(aec_document_silence(doc, 0u, 10u), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_redo_depth(doc), 0u);
    ISO_CHECK_EQ_INT(aec_document_redo(doc), AEC_ERR_EMPTY_REDO_STACK);

    /* Verify render and untouched backing buffer */
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 10u, &rb), AEC_OK);
    ISO_CHECK_EQ_DBL(rb->channels[0][0], 0.0, 0.0);
    ISO_CHECK_EQ_DBL(rb->channels[1][9], 0.0, 0.0);
    ISO_CHECK_EQ_INT(aec_source_sample_at(aec_document_get_source(doc, 0u), 0u, 0u, &orig0), AEC_OK);
    ISO_CHECK_EQ_DBL(orig0, -0.8, 1e-12);

    aec_render_buffer_destroy(&rb);
    aec_clipboard_destroy(&clip);
    aec_clipboard_destroy(&cut_clip);
    aec_document_destroy(&doc);
    /* Double-destroy idempotence */
    aec_render_buffer_destroy(&rb);
    aec_clipboard_destroy(&clip);
    aec_document_destroy(&doc);
}

static void test_reverse_invert_fades_crossfade_and_wav_export(void) {
    const double d1[4] = {0.2, 0.4, 0.6, 0.8};
    const double d2[4] = {-0.8, -0.6, -0.4, -0.2};
    const double *p1[1];
    const double *p2[1];
    aec_source_t *s1 = NULL;
    aec_source_t *s2 = NULL;
    aec_document_t *doc = NULL;
    aec_buffer_id_t id2 = 0u;
    aec_render_buffer_t *rb = NULL;
    aec_wav_bytes_t *wav = NULL;

    p1[0] = d1;
    p2[0] = d2;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 4u, p1, &s1), AEC_OK);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 4u, p2, &s2), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(s1, &doc), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_append_source(doc, s2, &id2), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 8u);

    ISO_CHECK_EQ_INT(aec_document_invert(doc, 0u, 4u), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 4u, &rb), AEC_OK);
    ISO_CHECK_EQ_DBL(rb->channels[0][0], -0.2, 1e-12);
    ISO_CHECK_EQ_DBL(rb->channels[0][3], -0.8, 1e-12);
    aec_render_buffer_destroy(&rb);

    ISO_CHECK_EQ_INT(aec_document_reverse(doc, 0u, 4u), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 4u, &rb), AEC_OK);
    ISO_CHECK_EQ_DBL(rb->channels[0][0], -0.8, 1e-12);
    ISO_CHECK_EQ_DBL(rb->channels[0][3], -0.2, 1e-12);
    aec_render_buffer_destroy(&rb);

    ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, 0u, 4u, AEC_FADE_IN, AEC_CURVE_LINEAR), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 4u, &rb), AEC_OK);
    ISO_CHECK_EQ_DBL(rb->channels[0][0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(rb->channels[0][3], -0.2, 1e-12);
    aec_render_buffer_destroy(&rb);

    ISO_CHECK_EQ_INT(aec_document_crossfade_join(doc, 4u, 2u, AEC_CURVE_EQUAL_POWER), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 6u);

    ISO_CHECK_EQ_INT(aec_document_export_wav_bytes(doc, 0u, 6u, &wav), AEC_OK);
    ISO_CHECK(wav != NULL && wav->len == 44u + 12u);
    ISO_CHECK(memcmp(wav->data, "RIFF", 4u) == 0);
    ISO_CHECK(memcmp(wav->data + 8, "WAVE", 4u) == 0);
    ISO_CHECK(memcmp(wav->data + 12, "fmt ", 4u) == 0);
    ISO_CHECK(memcmp(wav->data + 36, "data", 4u) == 0);

    aec_wav_bytes_destroy(&wav);
    ISO_CHECK(wav == NULL);
    aec_source_destroy(&s1);
    aec_source_destroy(&s2);
    aec_document_destroy(&doc);
}

static void test_zero_crossing_snap(void) {
    const double d[9] = {0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 0.0, 0.4};
    const double tie[7] = {0.5, 0.0, 0.5, 0.5, 0.5, 0.0, 0.5};
    const double *pd[1];
    const double *ptie[1];
    aec_source_t *s1 = NULL, *s2 = NULL;
    aec_document_t *doc1 = NULL, *doc2 = NULL;
    uint64_t f = 0u;

    pd[0] = d;
    ptie[0] = tie;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 9u, pd, &s1), AEC_OK);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 7u, ptie, &s2), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(s1, &doc1), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(s2, &doc2), AEC_OK);

    ISO_CHECK_EQ_INT(aec_document_snap_to_zero_crossing(doc1, 4u, 4u, &f), AEC_OK);
    ISO_CHECK_EQ_UINT(f, 3u);
    ISO_CHECK_EQ_INT(aec_document_snap_to_zero_crossing(doc1, 6u, 4u, &f), AEC_OK);
    ISO_CHECK_EQ_UINT(f, 7u);
    /* Tie breaks to smaller frame index */
    ISO_CHECK_EQ_INT(aec_document_snap_to_zero_crossing(doc2, 3u, 4u, &f), AEC_OK);
    ISO_CHECK_EQ_UINT(f, 1u);

    aec_source_destroy(&s1);
    aec_source_destroy(&s2);
    aec_document_destroy(&doc1);
    aec_document_destroy(&doc2);
}

static void test_slip_ripple_roll_slide_and_comping(void) {
    double raw1[10];
    double raw2[10];
    const double *p1[1];
    const double *p2[1];
    aec_source_t *s1 = NULL, *s2 = NULL;
    aec_document_t *doc = NULL;
    aec_buffer_id_t id2 = 0u;
    aec_render_buffer_t *rb = NULL;
    aec_piece_info_t info;
    aec_comp_region_t regions[2];
    size_t i;

    for (i = 0u; i < 10u; ++i) {
        raw1[i] = 0.1 * (double)(i + 1u); /* 0.1 .. 1.0 */
        raw2[i] = -0.1 * (double)(i + 1u);
    }
    p1[0] = raw1;
    p2[0] = raw2;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 10u, p1, &s1), AEC_OK);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 10u, p2, &s2), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(s1, &doc), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_add_source(doc, s2, &id2), AEC_OK);

    /* Trim to middle [2..6) then slip +2 frames forward inside backing source */
    ISO_CHECK_EQ_INT(aec_document_trim(doc, 2u, 4u), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_slip_piece(doc, 0u, 2), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 4u, &rb), AEC_OK);
    ISO_CHECK_EQ_DBL(rb->channels[0][0], 0.5, 1e-12);
    aec_render_buffer_destroy(&rb);

    /* Ripple insert silence at 4, then roll edit boundary forward by 1 */
    ISO_CHECK_EQ_INT(aec_document_ripple_insert_silence(doc, 4u, 4u), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 8u);
    ISO_CHECK_EQ_INT(aec_document_roll_edit(doc, 1u, 1), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 8u);
    ISO_CHECK_EQ_INT(aec_document_piece_info(doc, 0u, &info), AEC_OK);
    ISO_CHECK_EQ_UINT(info.len_frames, 5u);

    /* Slide [0..5) right by +2 into trailing silence */
    ISO_CHECK_EQ_INT(aec_document_slide_region(doc, 0u, 5u, 2), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 8u);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 8u, &rb), AEC_OK);
    ISO_CHECK_EQ_DBL(rb->channels[0][0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(rb->channels[0][1], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(rb->channels[0][2], 0.5, 1e-12);
    aec_render_buffer_destroy(&rb);

    /* Ripple delete [0..2) */
    ISO_CHECK_EQ_INT(aec_document_ripple_delete(doc, 0u, 2u), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 6u);

    /* Gap-free comping with 2-frame EqualPower crossfade */
    regions[0].buffer_id = 0u;
    regions[0].start_frame = 0u;
    regions[0].len_frames = 5u;
    regions[0].gain = 1.0;
    regions[1].buffer_id = id2;
    regions[1].start_frame = 0u;
    regions[1].len_frames = 5u;
    regions[1].gain = 1.0;
    ISO_CHECK_EQ_INT(aec_document_comp_takes(doc, regions, 2u, 2u, AEC_CURVE_EQUAL_POWER), AEC_OK);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 8u);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 8u, &rb), AEC_OK);
    for (i = 0u; i < 8u; ++i) {
        assert_hygienic(rb->channels[0][i], -1.0, 1.0);
    }
    aec_render_buffer_destroy(&rb);

    aec_source_destroy(&s1);
    aec_source_destroy(&s2);
    aec_document_destroy(&doc);
}

static void test_peak_and_lufs_normalize(void) {
    size_t frames = 48000u; /* 1 second @ 48 kHz */
    double *tone = (double *)malloc(frames * sizeof(double));
    const double *ptrs[1];
    aec_source_t *src = NULL;
    aec_document_t *doc = NULL;
    aec_loudness_t m;
    size_t i;

    for (i = 0u; i < frames; ++i) {
        tone[i] = 0.25 * sin(2.0 * 3.14159265358979323846 * 1000.0 * (double)i / 48000.0);
    }
    ptrs[0] = tone;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, frames, ptrs, &src), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(src, &doc), AEC_OK);

    ISO_CHECK_EQ_INT(aec_document_measure_loudness(doc, 0u, frames, &m), AEC_OK);
    ISO_CHECK_EQ_DBL(m.peak_linear, 0.25, 1e-4);
    ISO_CHECK(m.integrated_lufs > -25.0 && m.integrated_lufs < -10.0);

    /* Peak normalize to -6.0206 dBFS (~0.5 linear) */
    ISO_CHECK_EQ_INT(aec_document_normalize_peak(doc, 0u, frames, -6.020599913279624), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_measure_loudness(doc, 0u, frames, &m), AEC_OK);
    ISO_CHECK_EQ_DBL(m.peak_linear, 0.5, 1e-4);

    /* LUFS normalize to -14.0 LUFS */
    ISO_CHECK_EQ_INT(aec_document_normalize_lufs(doc, 0u, frames, -14.0), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_measure_loudness(doc, 0u, frames, &m), AEC_OK);
    ISO_CHECK_EQ_DBL(m.integrated_lufs, -14.0, 0.05);

    free(tone);
    aec_source_destroy(&src);
    aec_document_destroy(&doc);
}

static void test_hostile_inputs_and_exact_heap_boundary(void) {
    double bad_nan[2];
    double bad_inf[2];
    double bad_amp[2];
    double neg_z_and_sub[2];
    const double *ptrs[1];
    aec_source_t *src = NULL;
    aec_document_t *doc = NULL;
    aec_render_buffer_t *rb = NULL;
    aec_wav_bytes_t *wav = NULL;
    double *exact_buf = NULL;
    size_t i;

    bad_nan[0] = 0.0; bad_nan[1] = make_nan();
    bad_inf[0] = make_pos_inf(); bad_inf[1] = make_neg_inf();
    bad_amp[0] = 0.0; bad_amp[1] = AEC_MAX_SAMPLE_AMPLITUDE + 1.0;

    ptrs[0] = bad_nan;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 2u, ptrs, &src), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK(src == NULL);
    ptrs[0] = bad_inf;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 2u, ptrs, &src), AEC_ERR_INVALID_PARAMETER);
    ptrs[0] = bad_amp;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 2u, ptrs, &src), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_source_create(7999u, 1u, 2u, ptrs, &src), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 17u, 2u, ptrs, &src), AEC_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 0u, 2u, ptrs, &src), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 0u, ptrs, &src), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 2u, NULL, &src), AEC_ERR_NULL_POINTER);

    /* FTZ and -0.0 -> +0.0 canonicalization */
    neg_z_and_sub[0] = make_neg_zero();
    neg_z_and_sub[1] = 1.0e-35;
    ptrs[0] = neg_z_and_sub;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 2u, ptrs, &src), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(src, &doc), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 2u, &rb), AEC_OK);
    assert_hygienic(rb->channels[0][0], 0.0, 0.0);
    assert_hygienic(rb->channels[0][1], 0.0, 0.0);
    aec_render_buffer_destroy(&rb);

    /* Transactional atomicity: failed split/cut/fade/undo leaves doc unchanged */
    ISO_CHECK_EQ_INT(aec_document_split(doc, 0u), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_document_split(doc, 2u), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, 0u, 3u, AEC_FADE_IN, AEC_CURVE_LINEAR), AEC_ERR_OUT_OF_BOUNDS);
    ISO_CHECK_EQ_UINT(aec_document_total_frames(doc), 2u);
    ISO_CHECK_EQ_UINT(aec_document_undo_depth(doc), 0u);

    /* WAV export limit rejection before render */
    ISO_CHECK_EQ_INT(aec_document_export_wav_bytes(doc, 0u, 0u, &wav), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK(wav == NULL);

    /* Crossfade depth cap (MAX_XFADE_DEPTH = 32) */
    for (i = 0u; i < AEC_MAX_XFADE_DEPTH; ++i) {
        ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, 0u, 2u, AEC_FADE_IN, AEC_CURVE_EQUAL_POWER), AEC_OK);
    }
    ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, 0u, 2u, AEC_FADE_IN, AEC_CURVE_EQUAL_POWER), AEC_ERR_LIMIT_EXCEEDED);

    aec_source_destroy(&src);
    aec_document_destroy(&doc);

    /* Exact-size heap boundary test (verified under ASan redzones) */
    exact_buf = (double *)malloc(17u * sizeof(double));
    ISO_CHECK(exact_buf != NULL);
    for (i = 0u; i < 17u; ++i) exact_buf[i] = 0.25 * (double)i / 17.0;
    ptrs[0] = exact_buf;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 17u, ptrs, &src), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(src, &doc), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, 17u, &rb), AEC_OK);
    for (i = 0u; i < 17u; ++i) assert_hygienic(rb->channels[0][i], -1.0, 1.0);
    aec_render_buffer_destroy(&rb);
    aec_source_destroy(&src);
    aec_document_destroy(&doc);
    free(exact_buf);
}

static void test_splitmix64_pbt_edits(void) {
    splitmix64_t rng;
    double *buf = (double *)malloc(1024u * sizeof(double));
    const double *ptrs[1];
    aec_source_t *src = NULL;
    aec_document_t *doc = NULL;
    size_t step;
    size_t i;

    rng.state = UINT64_C(0xA0D01234CAFEBEEF);
    for (i = 0u; i < 1024u; ++i) {
        buf[i] = sm_bipolar(&rng);
    }
    ptrs[0] = buf;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, 1024u, ptrs, &src), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(src, &doc), AEC_OK);

    for (step = 0u; step < 60u; ++step) {
        uint64_t total = aec_document_total_frames(doc);
        uint64_t op = sm_bounded(&rng, 6u);
        aec_render_buffer_t *rb = NULL;
        size_t check_len;

        if (total < 16u) {
            ISO_CHECK_EQ_INT(aec_document_ripple_insert_silence(doc, total, 64u), AEC_OK);
            total = aec_document_total_frames(doc);
        }
        if (op == 0u && total >= 4u) {
            uint64_t at = 1u + sm_bounded(&rng, total - 1u);
            ISO_CHECK_EQ_INT(aec_document_split(doc, at), AEC_OK);
        } else if (op == 1u) {
            uint64_t s = sm_bounded(&rng, total);
            uint64_t l = 1u + sm_bounded(&rng, (total - s) > 32u ? 32u : (total - s));
            ISO_CHECK_EQ_INT(aec_document_reverse(doc, s, l), AEC_OK);
        } else if (op == 2u) {
            uint64_t s = sm_bounded(&rng, total);
            uint64_t l = 1u + sm_bounded(&rng, (total - s) > 32u ? 32u : (total - s));
            ISO_CHECK_EQ_INT(aec_document_invert(doc, s, l), AEC_OK);
        } else if (op == 3u) {
            uint64_t s = sm_bounded(&rng, total);
            uint64_t l = 1u + sm_bounded(&rng, (total - s) > 32u ? 32u : (total - s));
            ISO_CHECK_EQ_INT(aec_document_silence(doc, s, l), AEC_OK);
        } else if (op == 4u && aec_document_undo_depth(doc) > 0u) {
            ISO_CHECK_EQ_INT(aec_document_undo(doc), AEC_OK);
        } else {
            uint64_t s = sm_bounded(&rng, total);
            uint64_t l = 1u + sm_bounded(&rng, (total - s) > 32u ? 32u : (total - s));
            ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, s, l, AEC_FADE_IN, AEC_CURVE_S_CURVE), AEC_OK);
        }

        total = aec_document_total_frames(doc);
        check_len = (size_t)(total < 128u ? total : 128u);
        ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, check_len, &rb), AEC_OK);
        for (i = 0u; i < check_len; ++i) {
            assert_hygienic(rb->channels[0][i], -AEC_MAX_SAMPLE_AMPLITUDE, AEC_MAX_SAMPLE_AMPLITUDE);
        }
        aec_render_buffer_destroy(&rb);
    }

    free(buf);
    aec_source_destroy(&src);
    aec_document_destroy(&doc);
}

/* F7: raw bounds are checked BEFORE FTZ so -1e-31 / -DBL_MIN are rejected. */
static void test_validate_gain_raw_bounds_before_ftz(void) {
    double g = -1.0;
    ISO_CHECK_EQ_INT(aec_validate_gain(-1.0e-31, &g), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_validate_gain(-DBL_MIN, &g), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_validate_gain(make_nan(), &g), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_validate_gain(make_pos_inf(), &g), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_validate_gain(make_neg_inf(), &g), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_validate_gain(AEC_MAX_GAIN + 1.0e-9, &g), AEC_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(aec_validate_gain(1.0, NULL), AEC_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(aec_validate_gain(make_neg_zero(), &g), AEC_OK);
    assert_hygienic(g, 0.0, 0.0);
    ISO_CHECK_EQ_INT(aec_validate_gain(1.0e-31, &g), AEC_OK);
    assert_hygienic(g, 0.0, 0.0);
    ISO_CHECK_EQ_INT(aec_validate_gain(AEC_MAX_GAIN, &g), AEC_OK);
    ISO_CHECK_EQ_DBL(g, AEC_MAX_GAIN, 0.0);
}

/* Builds a mono document of `frames` frames wrapped in `fades` nested whole-range fades. */
static aec_document_t *make_nested_fade_doc(size_t frames, size_t fades) {
    double *buf = (double *)malloc(frames * sizeof(double));
    const double *ptrs[1];
    aec_source_t *src = NULL;
    aec_document_t *doc = NULL;
    size_t i;
    for (i = 0u; i < frames; ++i) {
        buf[i] = 0.25;
    }
    ptrs[0] = buf;
    ISO_CHECK_EQ_INT(aec_source_create(48000u, 1u, frames, ptrs, &src), AEC_OK);
    ISO_CHECK_EQ_INT(aec_document_from_source(src, &doc), AEC_OK);
    for (i = 0u; i < fades; ++i) {
        ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, 0u, (uint64_t)frames,
                                                 AEC_FADE_IN, AEC_CURVE_LINEAR), AEC_OK);
    }
    free(buf);
    aec_source_destroy(&src);
    return doc;
}

/* F4: measure_loudness / normalize_* share ONE call-wide render budget, exactly like
 * render_range, so a deep crossfade tree cannot amplify one call into unbounded work. */
static void test_loudness_uses_call_wide_work_budget(void) {
    const size_t frames = 400000u;
    aec_document_t *doc = make_nested_fade_doc(frames, AEC_MAX_XFADE_DEPTH);
    aec_render_buffer_t *rb = NULL;
    aec_loudness_t m;
    size_t pieces_before;

    ISO_CHECK(doc != NULL);
    /* ~65 evaluations per frame x 400k frames = 26M > MAX_RENDER_WORK_FRAMES (16.7M). */
    ISO_CHECK_EQ_INT(aec_document_render_range(doc, 0u, frames, &rb), AEC_ERR_LIMIT_EXCEEDED);
    ISO_CHECK(rb == NULL);
    ISO_CHECK_EQ_INT(aec_document_measure_loudness(doc, 0u, frames, &m), AEC_ERR_LIMIT_EXCEEDED);
    pieces_before = aec_document_undo_depth(doc);
    ISO_CHECK_EQ_INT(aec_document_normalize_peak(doc, 0u, frames, -3.0), AEC_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(aec_document_normalize_lufs(doc, 0u, frames, -14.0), AEC_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_UINT(aec_document_undo_depth(doc), pieces_before);
    /* A small window inside the same tree stays inside the budget. */
    ISO_CHECK_EQ_INT(aec_document_measure_loudness(doc, 0u, 4096u, &m), AEC_OK);
    aec_document_destroy(&doc);
}

/* F2: teardown of a maximum-depth crossfade tree must be allocation-free and leak-free. */
static void test_deep_crossfade_teardown_is_allocation_free(void) {
    aec_document_t *doc = make_nested_fade_doc(64u, AEC_MAX_XFADE_DEPTH);
    aec_clipboard_t *clip = NULL;
    size_t nodes = 0u;
    ISO_CHECK(doc != NULL);
    ISO_CHECK_EQ_INT(aec_document_node_count(doc, &nodes), AEC_OK);
    ISO_CHECK(nodes >= 2u * AEC_MAX_XFADE_DEPTH);
    ISO_CHECK_EQ_INT(aec_document_apply_fade(doc, 0u, 64u, AEC_FADE_IN, AEC_CURVE_LINEAR), AEC_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(aec_document_copy(doc, 8u, 32u, &clip), AEC_OK);
    aec_clipboard_destroy(&clip);
    ISO_CHECK(clip == NULL);
    /* Every undo snapshot keeps a deep tree alive; destroy must release all of them (ASan LSan). */
    aec_document_destroy(&doc);
    ISO_CHECK(doc == NULL);
}

int main(void) {
    test_validate_gain_raw_bounds_before_ftz();
    test_loudness_uses_call_wide_work_budget();
    test_deep_crossfade_teardown_is_allocation_free();
    test_warrant_8_ops();
    test_core_cut_copy_paste_split_trim_undo_redo();
    test_reverse_invert_fades_crossfade_and_wav_export();
    test_zero_crossing_snap();
    test_slip_ripple_roll_slide_and_comping();
    test_peak_and_lufs_normalize();
    test_hostile_inputs_and_exact_heap_boundary();
    test_splitmix64_pbt_edits();
    return ISO_TEST_RESULT();
}

/*
 * audio_edit_core.h — AUD01 Non-Destructive Audio Clip Editor Core (pure ISO C17).
 * ----------------------------------------------------------------------------------
 *
 * Pure ISO C17 implementation matching `code/specs/AUD01-audio-edit-core.md`
 * and `code/specs/audio-edit-core.warrant`:
 * - Immutable multi-channel backing buffers (`aec_source_t`) with finite,
 *   bounded, FTZ-canonicalized (`1.0e-30`, `-0.0 -> +0.0`) IEEE-754 samples.
 * - Transactional non-destructive piece-table timeline (`aec_document_t`) with
 *   Copy, Cut, Paste, Split, Trim, Silence, Reverse, Invert, Fade, Crossfade
 *   Join, Zero-Crossing Snap, Slip, Ripple, Roll, Slide, Gap-Free Comping,
 *   Peak & BS.1770-4 LUFS Normalize, and bounded Undo/Redo (`MAX_UNDO_DEPTH`).
 * - Strictly iterative (`CWE-674`) chunked `render_range` bounded by
 *   `MAX_RENDER_FRAMES` and `MAX_RENDER_WORK_FRAMES` (`CWE-400`/`CWE-407`).
 * - Canonical 16-bit PCM RIFF/WAVE export with upfront `pcm-audio` limit checks.
 * - All 8 exact-domain `uint64_t` Warrant validation/boundary operations.
 *
 * Family-1 Memory-Safety & Zero-CVE Guarantees:
 * - CWE-20: Finite/bounds/enum checks before scans; FTZ `1.0e-30` & `-0.0 -> +0.0`.
 * - CWE-119/125/476/787: NULL pointers and structural bounds checked upfront.
 * - CWE-190/369/681: Checked `uint64_t`/`size_t` math, zero-divisor guards, safe PCM narrowing.
 * - CWE-400/674/835: `MAX_ALLOC_BYTES`, `MAX_RENDER_WORK_FRAMES`, zero recursion, bounded loops.
 * - CWE-401/415/416: Leak-free error exits; `*_destroy` volatile-zeros state & nulls `*ptr`.
 */
#ifndef AUDIO_EDIT_CORE_H
#define AUDIO_EDIT_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* Bounded Domain Constants (AUD01 / audio-edit-core.warrant)         */
/* ================================================================== */

#define AEC_MIN_CHANNELS            ((size_t)1u)
#define AEC_MAX_CHANNELS            ((size_t)16u)
#define AEC_MAX_BUFFERS             ((size_t)4096u)
#define AEC_MAX_PIECES              ((size_t)65536u)
#define AEC_MAX_TOTAL_FRAMES        UINT64_C(268435456)
#define AEC_MAX_UNDO_DEPTH          ((size_t)256u)
#define AEC_MAX_XFADE_FRAMES        UINT64_C(1048576)
#define AEC_MAX_SNAP_WINDOW         UINT64_C(16384)
#define AEC_MAX_RENDER_FRAMES       ((size_t)1048576u)
#define AEC_MAX_XFADE_DEPTH         ((size_t)32u)
#define AEC_MAX_RENDER_WORK_FRAMES  UINT64_C(16777216)
#define AEC_MAX_SAMPLE_AMPLITUDE    1.0e6
#define AEC_MIN_SAMPLE_RATE_HZ      UINT32_C(8000)
#define AEC_MAX_SAMPLE_RATE_HZ      UINT32_C(384000)
#define AEC_MAX_GAIN                16.0
#define AEC_SUBNORMAL_THRESHOLD     1.0e-30
#define AEC_MAX_ALLOC_BYTES         ((size_t)268435456u)

/* Canonical 16-bit PCM WAV export limits matching `pcm-audio` */
#define AEC_WAV_MAX_CHANNELS        ((size_t)8u)
#define AEC_WAV_MAX_SAMPLE_RATE_HZ  UINT32_C(192000)
#define AEC_WAV_MAX_SAMPLES         ((size_t)16777216u)
#define AEC_WAV_MAX_DURATION_SEC    60.0
#define AEC_WAV_MAX_BYTES           ((size_t)(64u * 1024u * 1024u))
#define AEC_WAV_HEADER_BYTES        ((size_t)44u)

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    AEC_OK = 0,
    AEC_ERR_INVALID_PARAMETER,
    AEC_ERR_ARITHMETIC_OVERFLOW,
    AEC_ERR_LIMIT_EXCEEDED,
    AEC_ERR_OUT_OF_BOUNDS,
    AEC_ERR_NOT_FOUND,
    AEC_ERR_EMPTY_UNDO_STACK,
    AEC_ERR_EMPTY_REDO_STACK,
    AEC_ERR_PCM_EXPORT_ERROR,
    AEC_ERR_NULL_POINTER,
    AEC_ERR_ALLOC
} aec_error_t;

/* ================================================================== */
/* Public Value Types & Handles                                       */
/* ================================================================== */

typedef uint32_t aec_buffer_id_t;

typedef enum {
    AEC_CURVE_LINEAR = 0,
    AEC_CURVE_EQUAL_POWER = 1,
    AEC_CURVE_S_CURVE = 2
} aec_crossfade_curve_t;

typedef enum {
    AEC_FADE_IN = 0,
    AEC_FADE_OUT = 1
} aec_fade_kind_t;

typedef enum {
    AEC_PIECE_SOURCE = 0,
    AEC_PIECE_SILENCE = 1,
    AEC_PIECE_CROSSFADE = 2
} aec_piece_kind_t;

typedef struct {
    aec_buffer_id_t buffer_id;
    uint64_t start_frame;
    uint64_t len_frames;
    bool reversed;
    bool inverted;
    double gain;
} aec_source_span_t;

typedef struct {
    aec_piece_kind_t kind;
    uint64_t len_frames;
    aec_source_span_t span;       /* Valid when kind == AEC_PIECE_SOURCE */
    aec_crossfade_curve_t curve;  /* Valid when kind == AEC_PIECE_CROSSFADE */
    uint64_t window_start;        /* Valid when kind == AEC_PIECE_CROSSFADE */
    uint64_t total_xfade_frames;  /* Valid when kind == AEC_PIECE_CROSSFADE */
    bool reversed;                /* Valid when kind == AEC_PIECE_CROSSFADE */
} aec_piece_info_t;

typedef struct {
    aec_buffer_id_t buffer_id;
    uint64_t start_frame;
    uint64_t len_frames;
    double gain;
} aec_comp_region_t;

typedef struct {
    double peak_linear;
    double peak_dbfs;
    double integrated_lufs;
} aec_loudness_t;

/* Warrant return records */
typedef struct {
    uint64_t frames;
} aec_frame_count_t;

typedef struct {
    uint64_t pieces;
} aec_piece_count_t;

typedef struct {
    uint64_t depth_after;
    uint64_t evicted;
} aec_undo_step_t;

/* Opaque handles */
typedef struct aec_source aec_source_t;
typedef struct aec_clipboard aec_clipboard_t;
typedef struct aec_document aec_document_t;

/* Rendered multi-channel buffer (planar channels[ch][frame]) */
typedef struct {
    size_t channel_count;
    size_t num_frames;
    double **channels;
    double *backing_data;
} aec_render_buffer_t;

/* Serialized RIFF/WAVE payload */
typedef struct {
    uint8_t *data;
    size_t len;
} aec_wav_bytes_t;

/* ================================================================== */
/* Memory Hygiene & Validation Helpers                                */
/* ================================================================== */

void aec_volatile_zero(void *ptr, size_t len_bytes);
const char *aec_error_str(aec_error_t err);

aec_error_t aec_canonicalize_sample(double x, double *out_val);
aec_error_t aec_validate_sample_rate(uint32_t sample_rate_hz);
aec_error_t aec_validate_channel_count(size_t channel_count);
aec_error_t aec_validate_gain(double gain, double *out_gain);
aec_error_t aec_crossfade_gains_at(
    aec_crossfade_curve_t curve,
    uint64_t pos,
    uint64_t total_frames,
    double *out_left_gain,
    double *out_right_gain
);

/* ================================================================== */
/* 8 Exact-Domain Warrant Operations (`audio-edit-core.warrant`)      */
/* ================================================================== */

aec_error_t aec_warrant_validate_range_u64(
    uint64_t start,
    uint64_t span_len,
    uint64_t total_frames,
    uint64_t *out_start,
    uint64_t *out_end
);

aec_error_t aec_warrant_validate_xfade_u64(
    uint64_t len_frames,
    aec_frame_count_t *out_count
);

aec_error_t aec_warrant_validate_piece_budget_u64(
    uint64_t current_pieces,
    uint64_t delta_pieces,
    aec_piece_count_t *out_count
);

aec_error_t aec_warrant_validate_undo_depth_u64(
    uint64_t current_depth,
    aec_undo_step_t *out_step
);

aec_error_t aec_warrant_split_piece_bounds(
    uint64_t piece_start,
    uint64_t piece_len,
    uint64_t split_at,
    uint64_t *out_left_len,
    uint64_t *out_right_len
);

aec_error_t aec_warrant_cut_length_after(
    uint64_t total_frames,
    uint64_t start,
    uint64_t span_len,
    aec_frame_count_t *out_count
);

aec_error_t aec_warrant_paste_length_after(
    uint64_t total_frames,
    uint64_t paste_at,
    uint64_t clip_len,
    aec_frame_count_t *out_count
);

aec_error_t aec_warrant_snap_window_bounds(
    uint64_t frame,
    uint64_t max_search_frames,
    uint64_t total_frames,
    uint64_t *out_lo,
    uint64_t *out_hi
);

/* ================================================================== */
/* Backing AudioSource API                                            */
/* ================================================================== */

aec_error_t aec_source_create(
    uint32_t sample_rate_hz,
    size_t channel_count,
    size_t frame_count,
    const double *const *channels,
    aec_source_t **out_src
);

void aec_source_destroy(aec_source_t **src);

uint32_t aec_source_sample_rate_hz(const aec_source_t *src);
size_t aec_source_channel_count(const aec_source_t *src);
uint64_t aec_source_len_frames(const aec_source_t *src);
aec_error_t aec_source_sample_at(
    const aec_source_t *src,
    size_t channel,
    uint64_t frame,
    double *out_val
);

/* ================================================================== */
/* Clipboard API                                                      */
/* ================================================================== */

void aec_clipboard_destroy(aec_clipboard_t **clip);
uint32_t aec_clipboard_sample_rate_hz(const aec_clipboard_t *clip);
size_t aec_clipboard_channel_count(const aec_clipboard_t *clip);
uint64_t aec_clipboard_len_frames(const aec_clipboard_t *clip);

/* ================================================================== */
/* AudioDocument Non-Destructive Timeline API                         */
/* ================================================================== */

aec_error_t aec_document_create(
    uint32_t sample_rate_hz,
    size_t channel_count,
    aec_document_t **out_doc
);

aec_error_t aec_document_from_source(
    const aec_source_t *source,
    aec_document_t **out_doc
);

void aec_document_destroy(aec_document_t **doc);

uint32_t aec_document_sample_rate_hz(const aec_document_t *doc);
size_t aec_document_channel_count(const aec_document_t *doc);
uint64_t aec_document_total_frames(const aec_document_t *doc);
size_t aec_document_piece_count(const aec_document_t *doc);
aec_error_t aec_document_node_count(const aec_document_t *doc, size_t *out_nodes);
size_t aec_document_buffer_count(const aec_document_t *doc);
size_t aec_document_undo_depth(const aec_document_t *doc);
size_t aec_document_redo_depth(const aec_document_t *doc);
const aec_source_t *aec_document_get_source(const aec_document_t *doc, aec_buffer_id_t id);
aec_error_t aec_document_piece_info(
    const aec_document_t *doc,
    size_t piece_index,
    aec_piece_info_t *out_info
);

aec_error_t aec_document_add_source(
    aec_document_t *doc,
    const aec_source_t *source,
    aec_buffer_id_t *out_id
);

aec_error_t aec_document_append_source(
    aec_document_t *doc,
    const aec_source_t *source,
    aec_buffer_id_t *out_id
);

aec_error_t aec_document_insert_buffer_span(
    aec_document_t *doc,
    uint64_t at,
    aec_buffer_id_t buffer_id,
    uint64_t start_frame,
    uint64_t len_frames,
    double gain
);

/* Core transactional editing operations */
aec_error_t aec_document_copy(
    const aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_clipboard_t **out_clip
);

aec_error_t aec_document_cut(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_clipboard_t **out_clip
);

aec_error_t aec_document_paste(
    aec_document_t *doc,
    uint64_t at,
    const aec_clipboard_t *clip
);

aec_error_t aec_document_split(aec_document_t *doc, uint64_t at);
aec_error_t aec_document_trim(aec_document_t *doc, uint64_t start, uint64_t len);
aec_error_t aec_document_silence(aec_document_t *doc, uint64_t start, uint64_t len);
aec_error_t aec_document_reverse(aec_document_t *doc, uint64_t start, uint64_t len);
aec_error_t aec_document_invert(aec_document_t *doc, uint64_t start, uint64_t len);

aec_error_t aec_document_apply_fade(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_fade_kind_t kind,
    aec_crossfade_curve_t curve
);

aec_error_t aec_document_crossfade_join(
    aec_document_t *doc,
    uint64_t at,
    uint64_t len,
    aec_crossfade_curve_t curve
);

aec_error_t aec_document_snap_to_zero_crossing(
    const aec_document_t *doc,
    uint64_t frame,
    uint64_t max_search_frames,
    uint64_t *out_frame
);

/* Extended DAW editing: Slip, Ripple, Roll, Slide, Gap-Free Comping */
aec_error_t aec_document_slip_piece(
    aec_document_t *doc,
    size_t piece_index,
    int64_t delta_frames
);

aec_error_t aec_document_ripple_delete(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len
);

aec_error_t aec_document_ripple_insert_silence(
    aec_document_t *doc,
    uint64_t at,
    uint64_t len
);

aec_error_t aec_document_roll_edit(
    aec_document_t *doc,
    size_t boundary_index,
    int64_t delta_frames
);

aec_error_t aec_document_slide_region(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    int64_t delta_frames
);

aec_error_t aec_document_comp_takes(
    aec_document_t *doc,
    const aec_comp_region_t *regions,
    size_t region_count,
    uint64_t xfade_frames,
    aec_crossfade_curve_t curve
);

/* Peak & ITU-R BS.1770-4 LUFS Metering and Non-Destructive Normalization */
aec_error_t aec_document_measure_loudness(
    const aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    aec_loudness_t *out_loudness
);

aec_error_t aec_document_normalize_peak(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    double target_peak_db
);

aec_error_t aec_document_normalize_lufs(
    aec_document_t *doc,
    uint64_t start,
    uint64_t len,
    double target_lufs
);

/* Undo / Redo */
aec_error_t aec_document_undo(aec_document_t *doc);
aec_error_t aec_document_redo(aec_document_t *doc);

/* Rendering & Canonical 16-bit PCM WAV Export */
aec_error_t aec_document_render_range(
    const aec_document_t *doc,
    uint64_t start_frame,
    size_t num_frames,
    aec_render_buffer_t **out_buf
);

void aec_render_buffer_destroy(aec_render_buffer_t **buf);

aec_error_t aec_document_export_wav_bytes(
    const aec_document_t *doc,
    uint64_t start_frame,
    size_t num_frames,
    aec_wav_bytes_t **out_wav
);

void aec_wav_bytes_destroy(aec_wav_bytes_t **wav);

#ifdef __cplusplus
}
#endif

#endif /* AUDIO_EDIT_CORE_H */

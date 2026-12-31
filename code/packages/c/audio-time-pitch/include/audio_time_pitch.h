/*
 * audio_time_pitch.h — AUD02 Time-Stretching, Pitch-Shifting & Time-Warping (pure ISO C17).
 * -------------------------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm, zero external
 * runtime deps) matching the AUD02 specification and `audio-time-pitch.warrant`:
 *
 * - Bounded Domain, Checked Arithmetic & WorkBudget (`ATP_MAX_WORK_BUDGET = 268435456`)
 *   charged at every loop level (CWE-20 / CWE-190 / CWE-369 / CWE-400 / CWE-407 / CWE-681).
 * - `atp_wsola_t`: Streaming-safe per-channel WSOLA time-stretcher (`1..=16` channels,
 *   ratio in `[0.25, 4.0]`, periodic Hann COLA, bounded NCC search `<= 1024`).
 * - `atp_vocoder_t`: Self-contained radix-2 iterative STFT/ISTFT Phase Vocoder
 *   (`CWE-674` zero recursion), Laroche & Dolson identity phase-locking, spectral-flux
 *   transient phase reset, 16-tap Hann-windowed anti-aliased sinc resampling (`[-24, +24]`
 *   semitones), and cepstral-liftering formant preservation mode.
 * - `atp_processor_t`: Unified WSOLA/PhaseVocoder processor with canonical 16-bit PCM
 *   RIFF/WAVE export bytes and `atp_measure_peak_frequency_hz`.
 * - `atp_varispeed_t`: Coupled speed+pitch 16-tap windowed-sinc resampler.
 * - Beat-Sync & Tempo Ramp Warp (`atp_render_beat_sync`, `atp_render_tempo_ramp`):
 *   Piecewise-linear beat-anchor and linear/BPM tempo-ramp time-warping.
 * - All 11 exact-domain Warrant validation/budget/FTZ operations.
 *
 * Family-1 Memory-Safety & Zero-CVE Guarantees:
 * - CWE-20: Finite/non-subnormal scalar validation, amplitude bounds, FTZ `1.0e-30`, `-0.0 -> +0.0`.
 * - CWE-119/125/476/787: NULL checks and structural bounds checked before any scan.
 * - CWE-190/369/681: Checked `size_t`/`uint64_t` math, zero-divisor guards, safe PCM narrowing.
 * - CWE-400/674/835: Single shared `WorkBudget`, strictly iterative algorithms, heap buffers.
 * - CWE-401/415/416: Leak-free error paths; `*_destroy` volatile-zeros state & nulls `*ptr`.
 */
#ifndef AUDIO_TIME_PITCH_H
#define AUDIO_TIME_PITCH_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* Bounded Domain Constants & Thresholds (AUD02 / Zero-CVE)           */
/* ================================================================== */

#define ATP_MIN_CHANNELS            ((size_t)1u)
#define ATP_MAX_CHANNELS            ((size_t)16u)
#define ATP_MIN_SAMPLE_RATE_HZ      8000.0
#define ATP_MAX_SAMPLE_RATE_HZ      384000.0
#define ATP_MIN_TIME_RATIO          0.25
#define ATP_MAX_TIME_RATIO          4.0
#define ATP_MIN_PITCH_SEMITONES     (-24.0)
#define ATP_MAX_PITCH_SEMITONES     24.0
#define ATP_MIN_FRAME_SIZE          ((size_t)64u)
#define ATP_MAX_FRAME_SIZE          ((size_t)8192u)
#define ATP_MAX_SEARCH_WINDOW       ((size_t)1024u)
#define ATP_MAX_INPUT_FRAMES        ((size_t)1048576u)
#define ATP_MAX_OUTPUT_FRAMES       ((size_t)4194304u)
#define ATP_MAX_BUFFERED_INPUT_FRAMES \
    (ATP_MAX_INPUT_FRAMES + ATP_MAX_FRAME_SIZE + ATP_MAX_SEARCH_WINDOW)
#define ATP_MAX_WORK_BUDGET         UINT64_C(268435456)
#define ATP_MAX_SAMPLE_AMPLITUDE    1.0e6
#define ATP_SUBNORMAL_THRESHOLD     1.0e-30
#define ATP_MIN_TRANSIENT_THRESHOLD 1.0
#define ATP_MAX_TRANSIENT_THRESHOLD 20.0
#define ATP_MAX_WARP_ANCHORS        ((size_t)4096u)

/* Canonical 16-bit PCM RIFF/WAVE export bounds matching `pcm-audio` */
#define ATP_WAV_MAX_CHANNELS        ((size_t)8u)
#define ATP_WAV_MAX_SAMPLE_RATE_HZ  192000.0
#define ATP_WAV_MAX_SAMPLES         ((size_t)16777216u)
#define ATP_WAV_MAX_DURATION_SEC    60.0
#define ATP_WAV_MAX_BYTES           ((size_t)(64u * 1024u * 1024u))
#define ATP_WAV_HEADER_BYTES        ((size_t)44u)

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    ATP_OK = 0,
    ATP_ERR_NON_FINITE_INPUT,
    ATP_ERR_SUBNORMAL_INPUT,
    ATP_ERR_OUT_OF_RANGE,
    ATP_ERR_ZERO_DIVISION,
    ATP_ERR_ZERO_DIMENSION,
    ATP_ERR_INVALID_PARAMETER,
    ATP_ERR_LIMIT_EXCEEDED,
    ATP_ERR_CHECKED_OVERFLOW,
    ATP_ERR_SHAPE_MISMATCH,
    ATP_ERR_NON_FINITE_OUTPUT,
    ATP_ERR_PCM_EXPORT_ERROR,
    ATP_ERR_NULL_POINTER,
    ATP_ERR_ALIASING,
    ATP_ERR_ALLOC
} atp_error_t;

const char *atp_error_str(atp_error_t err);

/* ================================================================== */
/* Shared Enums, Budgets, Buffers & Configurations                    */
/* ================================================================== */

typedef enum {
    ATP_WINDOW_RECTANGULAR = 0,
    ATP_WINDOW_HAMMING = 1,
    ATP_WINDOW_HANN = 2,
    ATP_WINDOW_BLACKMAN = 3
} atp_window_type_t;

typedef enum {
    ATP_MODE_WSOLA = 0,
    ATP_MODE_PHASE_VOCODER = 1
} atp_mode_t;

typedef struct {
    uint64_t remaining;
} atp_work_budget_t;

typedef struct {
    double *samples;
    size_t len;
    size_t frames;
    size_t channels;
} atp_buffer_t;

typedef struct {
    uint8_t *data;
    size_t len;
} atp_wav_bytes_t;

typedef struct {
    double sample_rate_hz;
    size_t channels;
    double time_ratio;
    size_t frame_size;
    size_t search_window;
} atp_wsola_config_t;

typedef struct {
    double sample_rate_hz;
    size_t channels;
    double time_ratio;
    double pitch_semitones;
    size_t frame_size;
    atp_window_type_t window;
    bool phase_locking;
    bool transient_reset;
    double transient_threshold;
    bool preserve_formants;
    size_t formant_lifter_order; /* 0 = automatic (~2.5 ms quefrency) */
} atp_vocoder_config_t;

typedef struct {
    atp_mode_t mode;
    double sample_rate_hz;
    size_t channels;
    double time_ratio;
    double pitch_semitones;
    size_t frame_size;
    size_t search_window;
    atp_window_type_t window;
    bool phase_locking;
    bool transient_reset;
    double transient_threshold;
    bool preserve_formants;
    size_t formant_lifter_order;
} atp_config_t;

typedef struct {
    double sample_rate_hz;
    size_t channels;
    double speed_ratio;
} atp_varispeed_config_t;

typedef struct {
    double input_frame;
    double output_frame;
} atp_warp_anchor_t;

typedef struct {
    atp_mode_t mode;
    double sample_rate_hz;
    size_t channels;
    double start_time_ratio;
    double end_time_ratio;
    double pitch_semitones;
    size_t frame_size;
    size_t search_window;
    atp_window_type_t window;
    bool phase_locking;
    bool transient_reset;
    double transient_threshold;
    bool preserve_formants;
    size_t formant_lifter_order;
} atp_tempo_ramp_config_t;

atp_wsola_config_t atp_wsola_config_default(void);
atp_vocoder_config_t atp_vocoder_config_default(void);
atp_config_t atp_config_default(void);
atp_varispeed_config_t atp_varispeed_config_default(void);
atp_tempo_ramp_config_t atp_tempo_ramp_config_default(void);

/* ================================================================== */
/* Opaque State Handles                                               */
/* ================================================================== */

typedef struct atp_wsola atp_wsola_t;
typedef struct atp_vocoder atp_vocoder_t;
typedef struct atp_processor atp_processor_t;
typedef struct atp_varispeed atp_varispeed_t;

/* ================================================================== */
/* Memory Hygiene, WorkBudget & Scalar/Buffer Validation              */
/* ================================================================== */

void atp_volatile_zero(void *ptr, size_t len_bytes);
void atp_buffer_free(atp_buffer_t *buf);
void atp_wav_bytes_free(atp_wav_bytes_t *wav);

atp_error_t atp_work_budget_init(atp_work_budget_t *budget, uint64_t limit);
atp_error_t atp_work_budget_default(atp_work_budget_t *budget);
uint64_t atp_work_budget_remaining(const atp_work_budget_t *budget);
atp_error_t atp_work_budget_charge(atp_work_budget_t *budget, uint64_t cost);

atp_error_t atp_validate_finite_non_subnormal(double value, double *out);
atp_error_t atp_validate_sample_rate(double sample_rate_hz, double *out);
atp_error_t atp_validate_channels(size_t channels, size_t *out);
atp_error_t atp_validate_time_ratio(double ratio, double *out);
atp_error_t atp_validate_pitch_semitones(double semitones, double *out);
atp_error_t atp_validate_frame_size(size_t frame_size, size_t *out);
atp_error_t atp_validate_search_window(size_t search_window, size_t *out);
atp_error_t atp_validate_transient_threshold(double threshold, double *out);

atp_error_t atp_checked_output_frames(size_t input_frames, double ratio, size_t *out);
atp_error_t atp_checked_output_frames_u64(uint64_t input_frames,
                                          uint64_t ratio_milli,
                                          uint64_t *out);
atp_error_t atp_checked_interleaved_len(size_t frames, size_t channels, size_t *out);

atp_error_t atp_flush_denormal(double x, double *out);
atp_error_t atp_canonicalize_input_sample(double x, double *out);
atp_error_t atp_canonicalize_output_sample(double x, double *out);

/* ================================================================== */
/* All 11 Exact-Domain Warrant Operations                             */
/* ================================================================== */

atp_error_t atp_warrant_validate_sample_rate(int64_t rate_hz, int64_t *out);
atp_error_t atp_warrant_validate_channels(int64_t channels, int64_t *out);
atp_error_t atp_warrant_validate_time_ratio_milli(int64_t ratio_milli, int64_t *out);
atp_error_t atp_warrant_validate_pitch_milli(int64_t semitones_milli, int64_t *out);
atp_error_t atp_warrant_validate_frame_size(int64_t frame_size, int64_t *out);
atp_error_t atp_warrant_validate_search_window(int64_t window, int64_t *out);
atp_error_t atp_warrant_validate_input_frames(int64_t frames, int64_t *out);
atp_error_t atp_warrant_checked_output_frames(uint64_t input_frames,
                                                  uint64_t ratio_milli,
                                                  uint64_t *out);
atp_error_t atp_warrant_charge_work_budget(uint64_t remaining,
                                               uint64_t cost,
                                               uint64_t *out);
int64_t atp_warrant_clamp_sample_micro(int64_t sample_micro);
uint64_t atp_warrant_flush_subnormal_abs(uint64_t abs_scaled, uint64_t threshold);

/* ================================================================== */
/* Self-Contained Iterative Radix-2 FFT/IFFT                          */
/* ================================================================== */

atp_error_t atp_fft_forward(size_t n,
                            const double *in_re,
                            const double *in_im,
                            double *out_re,
                            double *out_im,
                            atp_work_budget_t *budget);

atp_error_t atp_fft_inverse(size_t n,
                            const double *in_re,
                            const double *in_im,
                            double *out_re,
                            double *out_im,
                            atp_work_budget_t *budget);

/* ================================================================== */
/* WSOLA Time-Stretcher API                                           */
/* ================================================================== */

atp_error_t atp_wsola_create(const atp_wsola_config_t *config, atp_wsola_t **out);
void atp_wsola_destroy(atp_wsola_t **wsola);

atp_error_t atp_wsola_config(const atp_wsola_t *wsola, atp_wsola_config_t *out);
uint64_t atp_wsola_total_in_frames(const atp_wsola_t *wsola);
uint64_t atp_wsola_total_out_frames(const atp_wsola_t *wsola);
atp_error_t atp_wsola_set_time_ratio(atp_wsola_t *wsola, double ratio);
atp_error_t atp_wsola_reset(atp_wsola_t *wsola);

atp_error_t atp_wsola_process(atp_wsola_t *wsola,
                              const double *input,
                              size_t input_len,
                              atp_buffer_t *out_buf);
atp_error_t atp_wsola_flush(atp_wsola_t *wsola, atp_buffer_t *out_buf);
atp_error_t atp_wsola_render_offline(const atp_wsola_config_t *config,
                                     const double *input,
                                     size_t input_len,
                                     atp_buffer_t *out_buf);

/* ================================================================== */
/* Phase-Locked Phase Vocoder API                                     */
/* ================================================================== */

atp_error_t atp_vocoder_create(const atp_vocoder_config_t *config, atp_vocoder_t **out);
void atp_vocoder_destroy(atp_vocoder_t **vocoder);

atp_error_t atp_vocoder_config(const atp_vocoder_t *vocoder, atp_vocoder_config_t *out);
uint64_t atp_vocoder_total_in_frames(const atp_vocoder_t *vocoder);
uint64_t atp_vocoder_total_out_frames(const atp_vocoder_t *vocoder);
atp_error_t atp_vocoder_set_time_ratio(atp_vocoder_t *vocoder, double ratio);
atp_error_t atp_vocoder_set_pitch_semitones(atp_vocoder_t *vocoder, double semitones);
atp_error_t atp_vocoder_set_preserve_formants(atp_vocoder_t *vocoder,
                                              bool preserve,
                                              size_t lifter_order);
atp_error_t atp_vocoder_reset(atp_vocoder_t *vocoder);

atp_error_t atp_vocoder_process(atp_vocoder_t *vocoder,
                                const double *input,
                                size_t input_len,
                                atp_buffer_t *out_buf);
atp_error_t atp_vocoder_flush(atp_vocoder_t *vocoder, atp_buffer_t *out_buf);
atp_error_t atp_vocoder_render_offline(const atp_vocoder_config_t *config,
                                       const double *input,
                                       size_t input_len,
                                       atp_buffer_t *out_buf);

/* ================================================================== */
/* Unified Processor, WAV Export & Spectral Analysis API              */
/* ================================================================== */

atp_error_t atp_processor_create(const atp_config_t *config, atp_processor_t **out);
void atp_processor_destroy(atp_processor_t **proc);

atp_error_t atp_processor_mode(const atp_processor_t *proc, atp_mode_t *out);
uint64_t atp_processor_total_in_frames(const atp_processor_t *proc);
uint64_t atp_processor_total_out_frames(const atp_processor_t *proc);
atp_error_t atp_processor_reset(atp_processor_t *proc);

atp_error_t atp_processor_process(atp_processor_t *proc,
                                  const double *input,
                                  size_t input_len,
                                  atp_buffer_t *out_buf);
atp_error_t atp_processor_flush(atp_processor_t *proc, atp_buffer_t *out_buf);

atp_error_t atp_processor_render_offline(const atp_config_t *config,
                                         const double *input,
                                         size_t input_len,
                                         atp_buffer_t *out_buf);
atp_error_t atp_processor_render_offline_wav(const atp_config_t *config,
                                             const double *input,
                                             size_t input_len,
                                             atp_wav_bytes_t *out_wav);

atp_error_t atp_measure_peak_frequency_hz(const double *signal,
                                          size_t len,
                                          double sample_rate_hz,
                                          size_t n_fft,
                                          double *out_freq_hz);

/* ================================================================== */
/* Varispeed Resampler API (Coupled Speed + Pitch)                    */
/* ================================================================== */

atp_error_t atp_varispeed_create(const atp_varispeed_config_t *config,
                                 atp_varispeed_t **out);
void atp_varispeed_destroy(atp_varispeed_t **vs);

atp_error_t atp_varispeed_config(const atp_varispeed_t *vs, atp_varispeed_config_t *out);
uint64_t atp_varispeed_total_in_frames(const atp_varispeed_t *vs);
uint64_t atp_varispeed_total_out_frames(const atp_varispeed_t *vs);
atp_error_t atp_varispeed_set_speed_ratio(atp_varispeed_t *vs, double speed_ratio);
atp_error_t atp_varispeed_reset(atp_varispeed_t *vs);

atp_error_t atp_varispeed_process(atp_varispeed_t *vs,
                                  const double *input,
                                  size_t input_len,
                                  atp_buffer_t *out_buf);
atp_error_t atp_varispeed_flush(atp_varispeed_t *vs, atp_buffer_t *out_buf);
atp_error_t atp_varispeed_render_offline(const atp_varispeed_config_t *config,
                                         const double *input,
                                         size_t input_len,
                                         atp_buffer_t *out_buf);

/* ================================================================== */
/* Beat-Sync Warp & Tempo Ramp API                                    */
/* ================================================================== */

atp_error_t atp_build_bpm_ramp_anchors(size_t input_frames,
                                       double source_bpm,
                                       double start_bpm,
                                       double end_bpm,
                                       atp_warp_anchor_t *out_anchors,
                                       size_t max_anchors,
                                       size_t *out_count);

atp_error_t atp_render_beat_sync(const atp_config_t *config,
                                 const double *input,
                                 size_t input_len,
                                 const atp_warp_anchor_t *anchors,
                                 size_t anchor_count,
                                 atp_buffer_t *out_buf);

atp_error_t atp_render_tempo_ramp(const atp_tempo_ramp_config_t *config,
                                  const double *input,
                                  size_t input_len,
                                  atp_buffer_t *out_buf);

#ifdef __cplusplus
}
#endif

#endif /* AUDIO_TIME_PITCH_H */

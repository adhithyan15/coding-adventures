/*
 * audio_restoration.h — AUD03 Audio Restoration Suite (pure ISO C17).
 * --------------------------------------------------------------------
 *
 * Pure, deterministic, self-contained ISO C17 implementation matching
 * `code/specs/AUD03-audio-restoration.md` and `audio-restoration.warrant`
 * (zero <math.h> / -lm, zero runtime dependencies):
 *
 * 1. `ar_spectral_denoiser_t` — Self-contained iterative radix-2 FFT/IFFT STFT
 *    noise profile capture (strided-median + mean), Ephraim-Malah decision-directed
 *    Wiener gain, triangular frequency smoothing (<= 15 bins), and safe COLA
 *    synthesis (`AR_COLA_NORM_FLOOR = 1.0e-3`).
 * 2. `ar_declicker_t` — O(N) circular sliding-window `med_slope` + MAD impulse
 *    detector with overshoot-clamped cubic Hermite/linear repair (`<= 128`),
 *    plus De-Crackle mode/suppression for dense micro-impulses.
 * 3. `ar_declipper_t` — Contiguous same-sign clipped dome cubic Hermite
 *    reconstruction (`<= 128`) + optional `gain_headroom_db`.
 * 4. `ar_dehummer_t` — 50/60 Hz harmonic DFII-T RBJ notch cascade (`<= 10`)
 *    with Jury stability triangle and exact pole-radius `< 1.0` verification.
 * 5. `ar_deesser_t` — Pole-checked LR4 crossover (`LP^2 + HP^2`) + RBJ bandpass
 *    sibilance detector + EMA RMS envelope attenuation.
 * 6. `ar_dc_remover_t` — Passive 1-pole DC blocker (`R in [0.95, 0.9999]`) +
 *    Neumaier-compensated `ar_remove_dc_mean` / `ar_remove_dc_mean_inplace`.
 * 7. `ar_phase_repair_t` — Per-channel polarity inversion, integer + Thiran
 *    fractional time-delay alignment, pole-checked all-pass phase rotation,
 *    and bounded cross-correlation alignment estimation.
 * 8. `ar_restoration_chain_t` — Composable multi-channel pipeline (`<= 16`
 *    stages, `1..=16` channels) with shared `ar_work_budget_t` and atomic
 *    error rollback, plus all 15 exact-domain Warrant ops (`ar_warrant_*`).
 *
 * Family-1 Memory-Safety & Zero-CVE Guarantees:
 * - CWE-20: Finite/bounds/enum checks before scans; `|x| <= AR_MAX_SAMPLE_AMPLITUDE`;
 *   FTZ (`1.0e-30`) and `-0.0 -> +0.0` canonicalization.
 * - CWE-119/125/476/787: NULL pointers, aliasing, and bounds checked upfront.
 * - CWE-190/369/681: Checked `size_t`/`uint64_t` math, zero-divisor guards.
 * - CWE-400/674/835: `ar_work_budget_t`, zero recursion, bounded loops, heap buffers.
 * - CWE-401/415/416: Leak-free error exits; `*_destroy` volatile-zeros state & nulls `*ptr`.
 */
#ifndef AUDIO_RESTORATION_H
#define AUDIO_RESTORATION_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* Bounded Domain Constants & Thresholds (AUD03 / Warrant)            */
/* ================================================================== */

#define AR_MIN_CHANNELS             ((size_t)1u)
#define AR_MAX_CHANNELS             ((size_t)16u)
#define AR_MIN_SAMPLE_RATE_HZ       8000.0
#define AR_MAX_SAMPLE_RATE_HZ       384000.0
#define AR_MAX_INPUT_FRAMES         ((size_t)1048576u)
#define AR_MAX_SAMPLE_AMPLITUDE     1.0e6
#define AR_SUBNORMAL_THRESHOLD      1.0e-30
#define AR_COLA_NORM_FLOOR          1.0e-3
#define AR_MIN_FFT_SIZE             ((size_t)64u)
#define AR_MAX_FFT_SIZE             ((size_t)8192u)
#define AR_MAX_REDUCTION_DB         48.0
#define AR_MAX_FREQ_SMOOTHING_BINS  ((size_t)15u)
#define AR_MAX_NOISE_STAT_FRAMES    ((size_t)512u)
#define AR_MAX_CLICK_RUN            ((size_t)128u)
#define AR_MAX_CLICK_WINDOW         ((size_t)65u)
#define AR_MAX_CLIP_RUN             ((size_t)128u)
#define AR_MIN_CLIP_THRESHOLD       0.1
#define AR_MAX_CLIP_THRESHOLD       1.0
#define AR_MAX_HUM_HARMONICS        ((size_t)10u)
#define AR_MIN_DEESS_FREQ_HZ        2000.0
#define AR_MAX_DEESS_FREQ_HZ        12000.0
#define AR_MIN_DEESS_RATIO          1.0
#define AR_MAX_DEESS_RATIO          20.0
#define AR_MIN_DC_POLE_R            0.95
#define AR_MAX_DC_POLE_R            0.9999
#define AR_MAX_PHASE_DELAY_SAMPLES  4096.0
#define AR_MAX_PHASE_ALLPASS_STAGES ((size_t)4u)
#define AR_MAX_PHASE_LAG            ((size_t)512u)
#define AR_MAX_CHAIN_STAGES         ((size_t)16u)
#define AR_MAX_WORK_BUDGET          UINT64_C(268435456)
#define AR_NYQUIST_GUARD_RATIO      0.495

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    AR_OK = 0,
    AR_ERR_NON_FINITE_INPUT,
    AR_ERR_OUT_OF_RANGE,
    AR_ERR_ZERO_DIVISION,
    AR_ERR_ZERO_DIMENSION,
    AR_ERR_LIMIT_EXCEEDED,
    AR_ERR_CHECKED_OVERFLOW,
    AR_ERR_UNSTABLE_FILTER,
    AR_ERR_SHAPE_MISMATCH,
    AR_ERR_MISSING_NOISE_PROFILE,
    AR_ERR_NON_FINITE_OUTPUT,
    AR_ERR_NULL_POINTER,
    AR_ERR_ALIASING,
    AR_ERR_ALLOC
} ar_error_t;

const char *ar_error_string(ar_error_t err);

/* ================================================================== */
/* Shared WorkBudget & Numeric Hygiene                                */
/* ================================================================== */

typedef struct {
    uint64_t remaining;
    uint64_t limit;
} ar_work_budget_t;

ar_work_budget_t ar_work_budget_init(uint64_t limit);
ar_work_budget_t ar_work_budget_default(void);
ar_error_t ar_work_budget_charge(ar_work_budget_t *budget, uint64_t units);

double ar_flush_denormal_unchecked(double x);
ar_error_t ar_canonicalize_scalar(double x, double *out);
ar_error_t ar_canonicalize_sample(double x, double *out);
ar_error_t ar_validate_finite_range(double value, double lo, double hi, double *out);
ar_error_t ar_validate_positive_nonzero(double value, double lo, double hi, double *out);
ar_error_t ar_validate_sample_rate(double sample_rate_hz, double *out);
ar_error_t ar_validate_channels(size_t channels, size_t *out);

/* ================================================================== */
/* 15 Exact-Domain Warrant Operations (`audio-restoration.warrant`)   */
/* ================================================================== */

ar_error_t ar_warrant_validate_sample_rate(int64_t rate_hz, int64_t *out);
ar_error_t ar_warrant_validate_channels(int64_t channels, int64_t *out);
ar_error_t ar_warrant_validate_input_frames(int64_t frames, int64_t *out);
ar_error_t ar_warrant_validate_fft_size(int64_t fft_size, int64_t *out);
ar_error_t ar_warrant_validate_reduction_cdb(int64_t cdb, int64_t *out);
ar_error_t ar_warrant_validate_freq_smoothing(int64_t bins, int64_t *out);
ar_error_t ar_warrant_validate_click_run(int64_t run_len, int64_t *out);
ar_error_t ar_warrant_validate_clip_run(int64_t run_len, int64_t *out);
ar_error_t ar_warrant_validate_clip_threshold_milli(int64_t thresh_milli, int64_t *out);
ar_error_t ar_warrant_validate_hum_harmonics(int64_t harmonics, int64_t *out);
ar_error_t ar_warrant_validate_deess_freq_hz(int64_t freq_hz, int64_t rate_hz, int64_t *out);
ar_error_t ar_warrant_validate_deess_ratio_centi(int64_t ratio_centi, int64_t *out);
ar_error_t ar_warrant_validate_dc_pole_bps(int64_t r_bps, int64_t *out);
ar_error_t ar_warrant_charge_work_budget(uint64_t remaining, uint64_t units, uint64_t *out);
uint64_t ar_warrant_flush_subnormal_abs(uint64_t abs_scaled, uint64_t threshold);

/* ================================================================== */
/* Opaque Processor Handles                                           */
/* ================================================================== */

typedef struct ar_spectral_denoiser ar_spectral_denoiser_t;
typedef struct ar_declicker ar_declicker_t;
typedef struct ar_declipper ar_declipper_t;
typedef struct ar_dehummer ar_dehummer_t;
typedef struct ar_deesser ar_deesser_t;
typedef struct ar_dc_remover ar_dc_remover_t;
typedef struct ar_phase_repair ar_phase_repair_t;
typedef struct ar_restoration_chain ar_restoration_chain_t;

/* ================================================================== */
/* 1. SpectralDenoiser                                                */
/* ================================================================== */

typedef struct {
    double sample_rate_hz;
    size_t fft_size;
    size_t hop_size;
    double reduction_db;
    double sensitivity;
    size_t freq_smoothing_bins;
    double time_smoothing;
} ar_spectral_denoiser_config_t;

ar_spectral_denoiser_config_t ar_spectral_denoiser_config_default(void);
ar_error_t ar_spectral_denoiser_create(const ar_spectral_denoiser_config_t *config,
                                       ar_spectral_denoiser_t **out);
ar_error_t ar_spectral_denoiser_clone(const ar_spectral_denoiser_t *src,
                                      ar_spectral_denoiser_t **out);
void ar_spectral_denoiser_destroy(ar_spectral_denoiser_t **denoiser);

ar_error_t ar_spectral_denoiser_config(const ar_spectral_denoiser_t *denoiser,
                                       ar_spectral_denoiser_config_t *out);
bool ar_spectral_denoiser_has_noise_profile(const ar_spectral_denoiser_t *denoiser);
size_t ar_spectral_denoiser_noise_profile_bins(const ar_spectral_denoiser_t *denoiser);
ar_error_t ar_spectral_denoiser_copy_noise_profile(const ar_spectral_denoiser_t *denoiser,
                                                   double *out,
                                                   size_t out_len);
ar_error_t ar_spectral_denoiser_reset_temporal_state(ar_spectral_denoiser_t *denoiser);
ar_error_t ar_spectral_denoiser_capture_noise_profile(ar_spectral_denoiser_t *denoiser,
                                                      const double *noise_only,
                                                      size_t frames);
ar_error_t ar_spectral_denoiser_process(ar_spectral_denoiser_t *denoiser,
                                        const double *input,
                                        double *output,
                                        size_t frames);
ar_error_t ar_spectral_denoiser_process_inplace(ar_spectral_denoiser_t *denoiser,
                                                double *samples,
                                                size_t frames);

/* ================================================================== */
/* 2. DeClicker & De-Crackle                                          */
/* ================================================================== */

typedef enum {
    AR_DECLICK_STANDARD = 0,
    AR_DECLICK_DECRACKLE = 1
} ar_declick_mode_t;

typedef struct {
    double threshold_sigma;
    double mad_floor;
    size_t window_size;
    size_t max_click_len;
    ar_declick_mode_t mode;
    double crackle_suppression; /* [0.0, 1.0]; > 0.0 enables dense micro-impulse suppression */
} ar_declicker_config_t;

ar_declicker_config_t ar_declicker_config_default(void);
ar_declicker_config_t ar_declicker_decrackle_config_default(void);
ar_error_t ar_declicker_create(const ar_declicker_config_t *config, ar_declicker_t **out);
ar_error_t ar_declicker_clone(const ar_declicker_t *src, ar_declicker_t **out);
void ar_declicker_destroy(ar_declicker_t **declicker);

ar_error_t ar_declicker_config(const ar_declicker_t *declicker, ar_declicker_config_t *out);
size_t ar_declicker_last_repaired_samples(const ar_declicker_t *declicker);
ar_error_t ar_declicker_process(ar_declicker_t *declicker,
                                const double *input,
                                double *output,
                                size_t frames);
ar_error_t ar_declicker_process_inplace(ar_declicker_t *declicker,
                                        double *samples,
                                        size_t frames);

/* ================================================================== */
/* 3. DeClipper                                                       */
/* ================================================================== */

typedef struct {
    double threshold;
    size_t max_clip_run;
    double gain_headroom_db;
} ar_declipper_config_t;

ar_declipper_config_t ar_declipper_config_default(void);
ar_error_t ar_declipper_create(const ar_declipper_config_t *config, ar_declipper_t **out);
ar_error_t ar_declipper_clone(const ar_declipper_t *src, ar_declipper_t **out);
void ar_declipper_destroy(ar_declipper_t **declipper);

ar_error_t ar_declipper_config(const ar_declipper_t *declipper, ar_declipper_config_t *out);
size_t ar_declipper_last_repaired_samples(const ar_declipper_t *declipper);
ar_error_t ar_declipper_process(ar_declipper_t *declipper,
                                const double *input,
                                double *output,
                                size_t frames);
ar_error_t ar_declipper_process_inplace(ar_declipper_t *declipper,
                                        double *samples,
                                        size_t frames);

/* ================================================================== */
/* 4. DeHummer                                                        */
/* ================================================================== */

typedef enum {
    AR_HUM_50HZ = 0,
    AR_HUM_60HZ = 1
} ar_hum_frequency_t;

typedef struct {
    ar_hum_frequency_t fundamental;
    size_t harmonics;
    double q;
} ar_dehummer_config_t;

ar_dehummer_config_t ar_dehummer_config_default(void);
ar_error_t ar_dehummer_create(double sample_rate_hz,
                              size_t channels,
                              const ar_dehummer_config_t *config,
                              ar_dehummer_t **out);
ar_error_t ar_dehummer_clone(const ar_dehummer_t *src, ar_dehummer_t **out);
void ar_dehummer_destroy(ar_dehummer_t **dehummer);

double ar_dehummer_sample_rate_hz(const ar_dehummer_t *dehummer);
size_t ar_dehummer_channels(const ar_dehummer_t *dehummer);
size_t ar_dehummer_stage_count(const ar_dehummer_t *dehummer);
ar_error_t ar_dehummer_stage_freq_hz(const ar_dehummer_t *dehummer, size_t index, double *out);
ar_error_t ar_dehummer_stage_max_pole_radius(const ar_dehummer_t *dehummer,
                                             size_t index,
                                             double *out);
ar_error_t ar_dehummer_config(const ar_dehummer_t *dehummer, ar_dehummer_config_t *out);
ar_error_t ar_dehummer_reset(ar_dehummer_t *dehummer);
ar_error_t ar_dehummer_process(ar_dehummer_t *dehummer,
                               size_t channel_idx,
                               const double *input,
                               double *output,
                               size_t frames);
ar_error_t ar_dehummer_process_inplace(ar_dehummer_t *dehummer,
                                       size_t channel_idx,
                                       double *samples,
                                       size_t frames);

/* ================================================================== */
/* 5. DeEsser                                                         */
/* ================================================================== */

typedef struct {
    double sibilance_freq_hz;
    double q;
    double threshold_db;
    double ratio;
    double attack_ms;
    double release_ms;
    double max_reduction_db;
} ar_deesser_config_t;

ar_deesser_config_t ar_deesser_config_default(void);
ar_error_t ar_deesser_create(double sample_rate_hz,
                             size_t channels,
                             const ar_deesser_config_t *config,
                             ar_deesser_t **out);
ar_error_t ar_deesser_clone(const ar_deesser_t *src, ar_deesser_t **out);
void ar_deesser_destroy(ar_deesser_t **deesser);

double ar_deesser_sample_rate_hz(const ar_deesser_t *deesser);
size_t ar_deesser_channels(const ar_deesser_t *deesser);
double ar_deesser_max_pole_radius(const ar_deesser_t *deesser);
ar_error_t ar_deesser_config(const ar_deesser_t *deesser, ar_deesser_config_t *out);
ar_error_t ar_deesser_reset(ar_deesser_t *deesser);
ar_error_t ar_deesser_process(ar_deesser_t *deesser,
                              size_t channel_idx,
                              const double *input,
                              double *output,
                              size_t frames);
ar_error_t ar_deesser_process_inplace(ar_deesser_t *deesser,
                                      size_t channel_idx,
                                      double *samples,
                                      size_t frames);

/* ================================================================== */
/* 6. DcRemover & Neumaier Mean Subtraction                           */
/* ================================================================== */

typedef struct {
    double pole_r;
} ar_dc_remover_config_t;

ar_dc_remover_config_t ar_dc_remover_config_default(void);
ar_error_t ar_dc_remover_create(size_t channels,
                                const ar_dc_remover_config_t *config,
                                ar_dc_remover_t **out);
ar_error_t ar_dc_remover_clone(const ar_dc_remover_t *src, ar_dc_remover_t **out);
void ar_dc_remover_destroy(ar_dc_remover_t **dc_remover);

double ar_dc_remover_pole_r(const ar_dc_remover_t *dc_remover);
size_t ar_dc_remover_channels(const ar_dc_remover_t *dc_remover);
ar_error_t ar_dc_remover_reset(ar_dc_remover_t *dc_remover);
ar_error_t ar_dc_remover_process(ar_dc_remover_t *dc_remover,
                                 size_t channel_idx,
                                 const double *input,
                                 double *output,
                                 size_t frames);
ar_error_t ar_dc_remover_process_inplace(ar_dc_remover_t *dc_remover,
                                         size_t channel_idx,
                                         double *samples,
                                         size_t frames);

ar_error_t ar_remove_dc_mean_inplace(double *samples, size_t frames, double *mean_out);
ar_error_t ar_remove_dc_mean(const double *input,
                             double *output,
                             size_t frames,
                             double *mean_out);

/* ================================================================== */
/* 7. PhaseRepair (Polarity / Time-Delay Alignment & All-Pass)        */
/* ================================================================== */

typedef struct {
    bool invert_polarity;
    double delay_samples;     /* [0.0, AR_MAX_PHASE_DELAY_SAMPLES] (integer + Thiran frac) */
    double allpass_freq_hz;   /* [20.0, 0.495 * sr] when allpass_stages > 0 */
    double allpass_q;         /* [0.5, 10.0] when allpass_stages > 0 */
    size_t allpass_stages;    /* 0..=AR_MAX_PHASE_ALLPASS_STAGES (0 = disabled) */
} ar_phase_channel_config_t;

typedef struct {
    ar_phase_channel_config_t per_channel[AR_MAX_CHANNELS];
} ar_phase_repair_config_t;

ar_phase_channel_config_t ar_phase_channel_config_default(void);
ar_phase_repair_config_t ar_phase_repair_config_default(void);
ar_error_t ar_phase_repair_create(double sample_rate_hz,
                                  size_t channels,
                                  const ar_phase_repair_config_t *config,
                                  ar_phase_repair_t **out);
ar_error_t ar_phase_repair_clone(const ar_phase_repair_t *src, ar_phase_repair_t **out);
void ar_phase_repair_destroy(ar_phase_repair_t **phase_repair);

double ar_phase_repair_sample_rate_hz(const ar_phase_repair_t *phase_repair);
size_t ar_phase_repair_channels(const ar_phase_repair_t *phase_repair);
double ar_phase_repair_max_pole_radius(const ar_phase_repair_t *phase_repair);
ar_error_t ar_phase_repair_reset(ar_phase_repair_t *phase_repair);
ar_error_t ar_phase_repair_process(ar_phase_repair_t *phase_repair,
                                   size_t channel_idx,
                                   const double *input,
                                   double *output,
                                   size_t frames);
ar_error_t ar_phase_repair_process_inplace(ar_phase_repair_t *phase_repair,
                                           size_t channel_idx,
                                           double *samples,
                                           size_t frames);

/* Bounded cross-correlation alignment helper (`max_lag <= AR_MAX_PHASE_LAG`).
 * Estimates whether `target` is inverted relative to `reference` and the integer
 * lag `delay_out` (in `[-max_lag, +max_lag]`) where `target[n + delay] ~ ±ref[n]`. */
ar_error_t ar_estimate_channel_phase_alignment(const double *reference,
                                               const double *target,
                                               size_t frames,
                                               size_t max_lag,
                                               bool *invert_out,
                                               int64_t *delay_out,
                                               double *correlation_out);

/* ================================================================== */
/* 8. Unified RestorationChain                                        */
/* ================================================================== */

ar_error_t ar_restoration_chain_create(double sample_rate_hz,
                                       size_t channels,
                                       ar_restoration_chain_t **out);
ar_error_t ar_restoration_chain_clone(const ar_restoration_chain_t *src,
                                      ar_restoration_chain_t **out);
void ar_restoration_chain_destroy(ar_restoration_chain_t **chain);

double ar_restoration_chain_sample_rate_hz(const ar_restoration_chain_t *chain);
size_t ar_restoration_chain_channels(const ar_restoration_chain_t *chain);
size_t ar_restoration_chain_stage_count(const ar_restoration_chain_t *chain);

ar_error_t ar_restoration_chain_add_dc_remover(ar_restoration_chain_t *chain,
                                               const ar_dc_remover_config_t *config);
ar_error_t ar_restoration_chain_add_de_hummer(ar_restoration_chain_t *chain,
                                              const ar_dehummer_config_t *config);
ar_error_t ar_restoration_chain_add_de_clicker(ar_restoration_chain_t *chain,
                                               const ar_declicker_config_t *config);
ar_error_t ar_restoration_chain_add_de_clipper(ar_restoration_chain_t *chain,
                                               const ar_declipper_config_t *config);
ar_error_t ar_restoration_chain_add_de_esser(ar_restoration_chain_t *chain,
                                             const ar_deesser_config_t *config);
ar_error_t ar_restoration_chain_add_spectral_denoiser(ar_restoration_chain_t *chain,
                                                      const ar_spectral_denoiser_t *denoiser);
ar_error_t ar_restoration_chain_add_phase_repair(ar_restoration_chain_t *chain,
                                                 const ar_phase_repair_config_t *config);

ar_error_t ar_restoration_chain_reset(ar_restoration_chain_t *chain);
ar_error_t ar_restoration_chain_process_block(ar_restoration_chain_t *chain,
                                              double *const *channels,
                                              size_t num_channels,
                                              size_t frames);
ar_error_t ar_restoration_chain_process_block_with_budget(ar_restoration_chain_t *chain,
                                                          double *const *channels,
                                                          size_t num_channels,
                                                          size_t frames,
                                                          uint64_t budget_limit);
ar_error_t ar_restoration_chain_process(ar_restoration_chain_t *chain,
                                        const double *const *inputs,
                                        double *const *outputs,
                                        size_t num_channels,
                                        size_t frames);

#ifdef __cplusplus
}
#endif

#endif /* AUDIO_RESTORATION_H */

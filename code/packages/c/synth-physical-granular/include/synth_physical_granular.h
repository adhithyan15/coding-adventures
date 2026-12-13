/*
 * synth_physical_granular.h — SYN03 Physical Modeling & Granular Synthesis (pure ISO C17).
 * -------------------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `synth-physical-granular` (`SYN03`) specification:
 * - Extended Karplus-Strong Plucked String (`spg_karplus_strong_t`)
 * - Bidirectional Digital Waveguide (`spg_bidirectional_waveguide_t`)
 * - Modal Body Resonator Bank (`spg_modal_resonator_t`)
 * - Granular Cloud Synthesizer (`spg_granular_synth_t`)
 *
 * Security & Memory Contract:
 * - All constructors initialize `*out = NULL` first and clean up leak-free on
 *   any error (CWE-401).
 * - All `*_destroy(&ptr)` functions volatile-zero internal buffers and structs
 *   via `volatile unsigned char *`, free memory, and set `*ptr = NULL`
 *   idempotently (CWE-415 / CWE-416).
 * - All `*_default_config()` / `*_default()` functions `memset` to 0 first so
 *   no padding bytes remain uninitialized (CWE-908).
 * - All `process_block` / `render_block` calls validate pointers, counts,
 *   domain bounds, `uintptr_t` buffer non-overlap, and finiteness BEFORE
 *   modifying processor state or caller buffers (strict transactional atomicity).
 */
#ifndef CA_SYNTH_PHYSICAL_GRANULAR_H
#define CA_SYNTH_PHYSICAL_GRANULAR_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* SYN03 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define SPG_MIN_SAMPLE_RATE_HZ        1.0
#define SPG_MAX_SAMPLE_RATE_HZ        384000.0
#define SPG_MAX_BLOCK_FRAMES          ((size_t)65536u)
#define SPG_MAX_STRING_DELAY_SAMPLES  ((size_t)384000u)
#define SPG_MAX_BRIDGE_GAIN           0.999999
#define SPG_NYQUIST_GUARD_RATIO       0.495
#define SPG_MAX_GLIDE_MS              10000.0
#define SPG_MAX_MODES                 ((size_t)64u)
#define SPG_MIN_DECAY_SECONDS         1.0e-4
#define SPG_MAX_DECAY_SECONDS         60.0
#define SPG_MAX_MODE_AMPLITUDE        16.0
#define SPG_MAX_GRAINS                ((size_t)128u)
#define SPG_MAX_SOURCE_SAMPLES        ((size_t)16777216u)
#define SPG_MIN_GRAIN_DURATION_MS     0.1
#define SPG_MAX_GRAIN_DURATION_MS     10000.0
#define SPG_MAX_GRAIN_DENSITY_HZ      2000.0
#define SPG_MIN_PITCH_RATIO           0.0625
#define SPG_MAX_PITCH_RATIO           16.0
#define SPG_MAX_PITCH_SPRAY_SEMITONES 24.0
#define SPG_MAX_GRAIN_GAIN            4.0
#define SPG_MAX_PLUCK_AMPLITUDE       16.0
#define SPG_SUBNORMAL_THRESHOLD       1.0e-30
#define SPG_MAX_SEMITONE_BEND         48.0
#define SPG_MIN_GAUSSIAN_SIGMA        0.05
#define SPG_MAX_GAUSSIAN_SIGMA        1.0

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    SPG_OK                    = 0,
    SPG_ERR_NON_FINITE_INPUT  = 1,
    SPG_ERR_OUT_OF_RANGE      = 2,
    SPG_ERR_ZERO_DIVISION     = 3,
    SPG_ERR_ZERO_DIMENSION    = 4,
    SPG_ERR_LIMIT_EXCEEDED    = 5,
    SPG_ERR_CHECKED_OVERFLOW  = 6,
    SPG_ERR_SHAPE_MISMATCH    = 7,
    SPG_ERR_NON_FINITE_OUTPUT = 8,
    SPG_ERR_NULL_POINTER      = 9,
    SPG_ERR_ALLOC             = 10
} spg_error_t;

const char *spg_error_str(spg_error_t err);

/* ================================================================== */
/* Validation & FTZ Helpers                                           */
/* ================================================================== */

spg_error_t spg_flush_denormal(double x, double *out);
spg_error_t spg_validate_finite(double value);
spg_error_t spg_validate_range(double value, double min_val, double max_val);
spg_error_t spg_validate_sample_rate(double sample_rate_hz);
spg_error_t spg_validate_positive_bounded(double value, double min_val, double max_val);
spg_error_t spg_validate_nyquist_freq(double freq_hz, double sample_rate_hz, double min_hz);
spg_error_t spg_validate_bridge_gain(double gain, double *out);
spg_error_t spg_ms_to_samples_checked(double ms, double sample_rate_hz,
                                      size_t max_samples, size_t *out);
spg_error_t spg_narrow_f32(double x, float *out);

/* ================================================================== */
/* 1. Extended Karplus-Strong Plucked String                          */
/* ================================================================== */

typedef enum {
    SPG_FRAC_THIRAN_ALLPASS = 0,
    SPG_FRAC_LAGRANGE_CUBIC = 1
} spg_fractional_delay_mode_t;

typedef struct {
    double frequency_hz;
    int has_min_frequency_hz;
    double min_frequency_hz;
    double damping_gain;
    double brightness;
    int has_bridge_cutoff_hz;
    double bridge_cutoff_hz;
    double pick_position;
    spg_fractional_delay_mode_t fractional_mode;
    double glide_ms;
} spg_karplus_strong_config_t;

typedef struct spg_karplus_strong spg_karplus_strong_t;

spg_karplus_strong_config_t spg_karplus_strong_default_config(void);

spg_error_t spg_karplus_strong_create(double sample_rate_hz,
                                      const spg_karplus_strong_config_t *config,
                                      spg_karplus_strong_t **out);
spg_error_t spg_karplus_strong_clone(const spg_karplus_strong_t *src,
                                     spg_karplus_strong_t **out);
int spg_karplus_strong_equals(const spg_karplus_strong_t *a,
                              const spg_karplus_strong_t *b);
void spg_karplus_strong_destroy(spg_karplus_strong_t **proc);
spg_error_t spg_karplus_strong_reset(spg_karplus_strong_t *proc);

double spg_karplus_strong_sample_rate_hz(const spg_karplus_strong_t *proc);
double spg_karplus_strong_frequency_hz(const spg_karplus_strong_t *proc);
double spg_karplus_strong_target_frequency_hz(const spg_karplus_strong_t *proc);
double spg_karplus_strong_min_frequency_hz(const spg_karplus_strong_t *proc);
double spg_karplus_strong_bridge_gain(const spg_karplus_strong_t *proc);
double spg_karplus_strong_lowpass_pole(const spg_karplus_strong_t *proc);
double spg_karplus_strong_thiran_coeff(const spg_karplus_strong_t *proc);
double spg_karplus_strong_total_energy_sq(const spg_karplus_strong_t *proc);

spg_error_t spg_karplus_strong_set_frequency(spg_karplus_strong_t *proc,
                                             double freq_hz, double glide_ms);
spg_error_t spg_karplus_strong_set_pitch_bend_semitones(spg_karplus_strong_t *proc,
                                                        double base_freq_hz,
                                                        double semitones,
                                                        double glide_ms);
spg_error_t spg_karplus_strong_set_pick_position(spg_karplus_strong_t *proc,
                                                 double pick_position);
spg_error_t spg_karplus_strong_set_damping_gain(spg_karplus_strong_t *proc,
                                                double damping_gain);
spg_error_t spg_karplus_strong_pluck(spg_karplus_strong_t *proc,
                                     double amplitude, uint64_t seed);
spg_error_t spg_karplus_strong_pluck_with_excitation(spg_karplus_strong_t *proc,
                                                     const double *excitation,
                                                     size_t num_frames);
spg_error_t spg_karplus_strong_process_block(spg_karplus_strong_t *proc,
                                             const double *excitation_opt,
                                             double *output,
                                             size_t num_frames);
spg_error_t spg_karplus_strong_process_block_with_freq(spg_karplus_strong_t *proc,
                                                       const double *freq_hz_curve,
                                                       const double *excitation_opt,
                                                       double *output,
                                                       size_t num_frames);

/* ================================================================== */
/* 2. Bidirectional Digital Waveguide                                 */
/* ================================================================== */

typedef struct {
    double frequency_hz;
    int has_min_frequency_hz;
    double min_frequency_hz;
    double bridge_damping_gain;
    double nut_reflection_gain;
    double brightness;
    int has_bridge_cutoff_hz;
    double bridge_cutoff_hz;
    double pick_position;
    double pickup_position;
    spg_fractional_delay_mode_t fractional_mode;
    double glide_ms;
} spg_bidirectional_waveguide_config_t;

typedef struct spg_bidirectional_waveguide spg_bidirectional_waveguide_t;

spg_bidirectional_waveguide_config_t spg_bidirectional_waveguide_default_config(void);

spg_error_t spg_bidirectional_waveguide_create(
    double sample_rate_hz,
    const spg_bidirectional_waveguide_config_t *config,
    spg_bidirectional_waveguide_t **out);
spg_error_t spg_bidirectional_waveguide_clone(const spg_bidirectional_waveguide_t *src,
                                              spg_bidirectional_waveguide_t **out);
int spg_bidirectional_waveguide_equals(const spg_bidirectional_waveguide_t *a,
                                       const spg_bidirectional_waveguide_t *b);
void spg_bidirectional_waveguide_destroy(spg_bidirectional_waveguide_t **proc);
spg_error_t spg_bidirectional_waveguide_reset(spg_bidirectional_waveguide_t *proc);

double spg_bidirectional_waveguide_sample_rate_hz(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_frequency_hz(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_target_frequency_hz(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_min_frequency_hz(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_bridge_gain(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_nut_reflection_gain(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_lowpass_pole(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_thiran_coeff(const spg_bidirectional_waveguide_t *proc);
double spg_bidirectional_waveguide_total_energy_sq(const spg_bidirectional_waveguide_t *proc);

spg_error_t spg_bidirectional_waveguide_set_frequency(spg_bidirectional_waveguide_t *proc,
                                                      double freq_hz, double glide_ms);
spg_error_t spg_bidirectional_waveguide_set_pitch_bend_semitones(
    spg_bidirectional_waveguide_t *proc,
    double base_freq_hz,
    double semitones,
    double glide_ms);
spg_error_t spg_bidirectional_waveguide_pluck(spg_bidirectional_waveguide_t *proc,
                                              double amplitude, uint64_t seed);
spg_error_t spg_bidirectional_waveguide_process_block(spg_bidirectional_waveguide_t *proc,
                                                      const double *excitation_opt,
                                                      double *output,
                                                      size_t num_frames);
spg_error_t spg_bidirectional_waveguide_process_block_with_freq(
    spg_bidirectional_waveguide_t *proc,
    const double *freq_hz_curve,
    const double *excitation_opt,
    double *output,
    size_t num_frames);

/* ================================================================== */
/* 3. Modal Body Resonator Bank                                       */
/* ================================================================== */

typedef struct {
    double freq_hz;
    double decay_seconds;
    double amplitude;
} spg_modal_mode_t;

typedef struct spg_modal_resonator spg_modal_resonator_t;

spg_modal_mode_t spg_modal_mode_default(void);

spg_error_t spg_modal_resonator_create(double sample_rate_hz,
                                       const spg_modal_mode_t *modes,
                                       size_t num_modes,
                                       spg_modal_resonator_t **out);
spg_error_t spg_modal_resonator_clone(const spg_modal_resonator_t *src,
                                      spg_modal_resonator_t **out);
int spg_modal_resonator_equals(const spg_modal_resonator_t *a,
                               const spg_modal_resonator_t *b);
void spg_modal_resonator_destroy(spg_modal_resonator_t **proc);
spg_error_t spg_modal_resonator_reset(spg_modal_resonator_t *proc);

double spg_modal_resonator_sample_rate_hz(const spg_modal_resonator_t *proc);
size_t spg_modal_resonator_mode_count(const spg_modal_resonator_t *proc);
spg_error_t spg_modal_resonator_pole_radii(const spg_modal_resonator_t *proc,
                                           double *out_radii,
                                           size_t capacity);
double spg_modal_resonator_total_energy_sq(const spg_modal_resonator_t *proc);

spg_error_t spg_modal_resonator_strike(spg_modal_resonator_t *proc,
                                       double impulse_amplitude);
spg_error_t spg_modal_resonator_process_block(spg_modal_resonator_t *proc,
                                              const double *input,
                                              double *output,
                                              size_t num_frames);

/* ================================================================== */
/* 4. Granular Cloud Synthesizer                                      */
/* ================================================================== */

typedef enum {
    SPG_WINDOW_HANN     = 0,
    SPG_WINDOW_TUKEY    = 1,
    SPG_WINDOW_GAUSSIAN = 2
} spg_grain_window_type_t;

typedef struct {
    spg_grain_window_type_t type;
    double param; /* Tukey alpha in [0, 1], or Gaussian sigma in [0.05, 1.0]. */
} spg_grain_window_t;

typedef enum {
    SPG_INTERP_LINEAR        = 0,
    SPG_INTERP_CUBIC_HERMITE = 1
} spg_grain_interpolation_t;

typedef struct {
    spg_grain_window_t window;
    spg_grain_interpolation_t interpolation;
    double position;
    double grain_duration_ms;
    double density_hz;
    double pitch_ratio;
    double position_spray;
    double pitch_spray_semitones;
    double pan;
    double pan_spray;
    double gain;
    size_t max_grains;
    uint64_t seed;
} spg_granular_config_t;

typedef struct spg_granular_synth spg_granular_synth_t;

spg_grain_window_t spg_grain_window_hann(void);
spg_grain_window_t spg_grain_window_tukey(double alpha);
spg_grain_window_t spg_grain_window_gaussian(double sigma);
spg_error_t spg_grain_window_validate(const spg_grain_window_t *win);
double spg_grain_window_eval(const spg_grain_window_t *win, double u);

spg_granular_config_t spg_granular_default_config(void);

spg_error_t spg_granular_synth_create(double sample_rate_hz,
                                      const double *source,
                                      size_t source_len,
                                      const spg_granular_config_t *config,
                                      spg_granular_synth_t **out);
spg_error_t spg_granular_synth_clone(const spg_granular_synth_t *src,
                                     spg_granular_synth_t **out);
int spg_granular_synth_equals(const spg_granular_synth_t *a,
                              const spg_granular_synth_t *b);
void spg_granular_synth_destroy(spg_granular_synth_t **proc);
spg_error_t spg_granular_synth_reset(spg_granular_synth_t *proc);

double spg_granular_synth_sample_rate_hz(const spg_granular_synth_t *proc);
size_t spg_granular_synth_source_len(const spg_granular_synth_t *proc);
size_t spg_granular_synth_active_grain_count(const spg_granular_synth_t *proc);
spg_error_t spg_granular_synth_get_config(const spg_granular_synth_t *proc,
                                          spg_granular_config_t *out);

spg_error_t spg_granular_synth_set_source(spg_granular_synth_t *proc,
                                          const double *source,
                                          size_t source_len);
spg_error_t spg_granular_synth_set_config(spg_granular_synth_t *proc,
                                          const spg_granular_config_t *config);
spg_error_t spg_granular_synth_trigger_grain(spg_granular_synth_t *proc,
                                             double position,
                                             double pitch_ratio,
                                             double pan,
                                             double gain);
spg_error_t spg_granular_synth_render_block(spg_granular_synth_t *proc,
                                            double *left,
                                            double *right,
                                            size_t num_frames);
spg_error_t spg_granular_synth_render_stereo(spg_granular_synth_t *proc,
                                             double * const *channels,
                                             size_t num_channels,
                                             size_t num_frames);

#ifdef __cplusplus
}
#endif

#endif /* CA_SYNTH_PHYSICAL_GRANULAR_H */

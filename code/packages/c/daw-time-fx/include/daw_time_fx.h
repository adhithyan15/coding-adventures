/*
 * daw_time_fx.h — DAW06 Studio Time & Modulation FX (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `daw-time-fx` (`DAW06`) specification:
 * - Modulated Stereo & Ping-Pong Tape Delay (`daw_tape_delay_t`)
 * - Multi-Voice Chorus (`daw_chorus_t`)
 * - Through-Zero Flanger (`daw_flanger_t`)
 * - All-Pass Phaser (`daw_phaser_t`)
 * - 8-Channel Unitary Hadamard / Householder FDN Reverb (`daw_fdn_reverb_t`)
 *
 * Security & Memory Contract:
 * - All constructors initialize `*out = NULL` first and clean up leak-free on
 *   any error (CWE-401).
 * - All `*_destroy(&ptr)` functions volatile-zero internal buffers and structs
 *   via `volatile unsigned char *`, free memory, and set `*ptr = NULL`
 *   idempotently (CWE-415 / CWE-416).
 * - All `process_block` calls reject NULL pointers, mismatched channel counts,
 *   aliased or overlapping channel buffers (`ch[i] == ch[j]`), frame counts
 *   above `DAW_TFX_MAX_BLOCK_FRAMES`, and non-finite samples BEFORE modifying
 *   any processor state or caller buffers (strict transactional atomicity).
 */
#ifndef CA_DAW_TIME_FX_H
#define CA_DAW_TIME_FX_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* DAW06 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define DAW_TFX_MIN_SAMPLE_RATE_HZ       1.0
#define DAW_TFX_MAX_SAMPLE_RATE_HZ       384000.0
#define DAW_TFX_MAX_CHANNELS             ((size_t)16u)
#define DAW_TFX_MAX_BLOCK_FRAMES         ((size_t)65536u)
#define DAW_TFX_MAX_DELAY_SECONDS        10.0
#define DAW_TFX_MAX_FEEDBACK             0.995
#define DAW_TFX_MAX_VOICES               ((size_t)8u)
#define DAW_TFX_MAX_STAGES               ((size_t)16u)
#define DAW_TFX_FDN_CHANNELS             ((size_t)8u)
#define DAW_TFX_NYQUIST_GUARD_RATIO      0.495
#define DAW_TFX_MAX_LFO_RATE_HZ          20.0
#define DAW_TFX_MAX_MOD_DEPTH_MS         50.0
#define DAW_TFX_MAX_CHORUS_BASE_DELAY_MS 50.0
#define DAW_TFX_MAX_FLANGER_DELAY_MS     50.0
#define DAW_TFX_MIN_RT60_SECONDS         0.05
#define DAW_TFX_MAX_RT60_SECONDS         30.0
#define DAW_TFX_MIN_ROOM_SIZE            0.1
#define DAW_TFX_MAX_ROOM_SIZE            2.0
#define DAW_TFX_MAX_PRE_DELAY_MS         250.0
#define DAW_TFX_MAX_DRIVE                10.0
#define DAW_TFX_SUBNORMAL_THRESHOLD      1.0e-30

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    DAW_TFX_OK = 0,
    DAW_TFX_ERR_NON_FINITE_INPUT  = 1,
    DAW_TFX_ERR_OUT_OF_RANGE      = 2,
    DAW_TFX_ERR_ZERO_DIVISION     = 3,
    DAW_TFX_ERR_ZERO_DIMENSION    = 4,
    DAW_TFX_ERR_LIMIT_EXCEEDED    = 5,
    DAW_TFX_ERR_CHECKED_OVERFLOW  = 6,
    DAW_TFX_ERR_SHAPE_MISMATCH    = 7,
    DAW_TFX_ERR_NON_FINITE_OUTPUT = 8,
    DAW_TFX_ERR_NULL_POINTER      = 9,
    DAW_TFX_ERR_ALLOC             = 10
} daw_tfx_error_t;

const char *daw_tfx_error_str(daw_tfx_error_t err);

/* ================================================================== */
/* Validation & FTZ Helpers                                           */
/* ================================================================== */

daw_tfx_error_t daw_tfx_flush_denormal(double x, double *out);
daw_tfx_error_t daw_tfx_validate_finite(double value);
daw_tfx_error_t daw_tfx_validate_range(double value, double min_val, double max_val);
daw_tfx_error_t daw_tfx_validate_sample_rate(double sample_rate_hz);
daw_tfx_error_t daw_tfx_validate_channels(size_t channels);
daw_tfx_error_t daw_tfx_validate_feedback(double feedback);
daw_tfx_error_t daw_tfx_validate_nyquist_freq(double freq_hz, double sample_rate_hz);
daw_tfx_error_t daw_tfx_validate_positive_bounded(double value, double min_val, double max_val);
daw_tfx_error_t daw_tfx_seconds_to_samples_checked(double seconds, double sample_rate_hz,
                                                   size_t *out);
daw_tfx_error_t daw_tfx_narrow_f32(double x, float *out);

/* ================================================================== */
/* 1. Modulated Stereo & Ping-Pong Tape Delay                         */
/* ================================================================== */

typedef enum {
    DAW_DELAY_STEREO    = 0,
    DAW_DELAY_PING_PONG = 1
} daw_delay_mode_t;

typedef struct {
    daw_delay_mode_t mode;
    double delay_seconds;
    int has_right_delay_seconds;
    double right_delay_seconds;
    double feedback;
    int has_damping_hz;
    double damping_hz;
    double wow_flutter_rate_hz;
    double wow_flutter_depth_ms;
    double saturation_drive;
    double mix;
} daw_tape_delay_config_t;

typedef struct daw_tape_delay daw_tape_delay_t;

daw_tape_delay_config_t daw_tape_delay_default_config(void);

daw_tfx_error_t daw_tape_delay_create(double sample_rate_hz, size_t channels,
                                      const daw_tape_delay_config_t *config,
                                      daw_tape_delay_t **out);

daw_tfx_error_t daw_tape_delay_create_with_max_delay(double sample_rate_hz, size_t channels,
                                                     double max_delay_seconds,
                                                     const daw_tape_delay_config_t *config,
                                                     daw_tape_delay_t **out);

daw_tfx_error_t daw_tape_delay_clone(const daw_tape_delay_t *src, daw_tape_delay_t **out);
int daw_tape_delay_equals(const daw_tape_delay_t *a, const daw_tape_delay_t *b);
void daw_tape_delay_destroy(daw_tape_delay_t **proc);

daw_tfx_error_t daw_tape_delay_set_config(daw_tape_delay_t *proc,
                                          const daw_tape_delay_config_t *config);
daw_tfx_error_t daw_tape_delay_reset(daw_tape_delay_t *proc);

double daw_tape_delay_sample_rate_hz(const daw_tape_delay_t *proc);
size_t daw_tape_delay_channels(const daw_tape_delay_t *proc);
daw_tfx_error_t daw_tape_delay_get_config(const daw_tape_delay_t *proc,
                                          daw_tape_delay_config_t *out);
double daw_tape_delay_total_energy_sq(const daw_tape_delay_t *proc);

daw_tfx_error_t daw_tape_delay_process_block(daw_tape_delay_t *proc,
                                             double * const *channels,
                                             size_t num_channels,
                                             size_t num_frames);

/* ================================================================== */
/* 2. Multi-Voice Chorus                                              */
/* ================================================================== */

typedef struct {
    size_t voices;
    double rate_hz;
    double base_delay_ms;
    double depth_ms;
    double phase_spread;
    double feedback;
    double mix;
} daw_chorus_config_t;

typedef struct daw_chorus daw_chorus_t;

daw_chorus_config_t daw_chorus_default_config(void);

daw_tfx_error_t daw_chorus_create(double sample_rate_hz, size_t channels,
                                  const daw_chorus_config_t *config,
                                  daw_chorus_t **out);
daw_tfx_error_t daw_chorus_clone(const daw_chorus_t *src, daw_chorus_t **out);
int daw_chorus_equals(const daw_chorus_t *a, const daw_chorus_t *b);
void daw_chorus_destroy(daw_chorus_t **proc);
daw_tfx_error_t daw_chorus_reset(daw_chorus_t *proc);

double daw_chorus_sample_rate_hz(const daw_chorus_t *proc);
size_t daw_chorus_channels(const daw_chorus_t *proc);
daw_tfx_error_t daw_chorus_get_config(const daw_chorus_t *proc, daw_chorus_config_t *out);

daw_tfx_error_t daw_chorus_process_block(daw_chorus_t *proc,
                                         double * const *channels,
                                         size_t num_channels,
                                         size_t num_frames);

/* ================================================================== */
/* 3. Through-Zero Flanger                                            */
/* ================================================================== */

typedef struct {
    double center_delay_ms;
    double depth_ms;
    double rate_hz;
    double feedback;
    double phase_spread;
    int invert;
    double mix;
} daw_flanger_config_t;

typedef struct daw_flanger daw_flanger_t;

daw_flanger_config_t daw_flanger_default_config(void);

daw_tfx_error_t daw_flanger_create(double sample_rate_hz, size_t channels,
                                   const daw_flanger_config_t *config,
                                   daw_flanger_t **out);
daw_tfx_error_t daw_flanger_clone(const daw_flanger_t *src, daw_flanger_t **out);
int daw_flanger_equals(const daw_flanger_t *a, const daw_flanger_t *b);
void daw_flanger_destroy(daw_flanger_t **proc);
daw_tfx_error_t daw_flanger_reset(daw_flanger_t *proc);

double daw_flanger_sample_rate_hz(const daw_flanger_t *proc);
size_t daw_flanger_channels(const daw_flanger_t *proc);
daw_tfx_error_t daw_flanger_get_config(const daw_flanger_t *proc, daw_flanger_config_t *out);
daw_tfx_error_t daw_flanger_current_relative_delay_samples(const daw_flanger_t *proc,
                                                           size_t channel,
                                                           double *out);

daw_tfx_error_t daw_flanger_process_block(daw_flanger_t *proc,
                                          double * const *channels,
                                          size_t num_channels,
                                          size_t num_frames);

/* ================================================================== */
/* 4. All-Pass Phaser                                                 */
/* ================================================================== */

typedef struct {
    size_t stages;
    double min_freq_hz;
    double max_freq_hz;
    double rate_hz;
    double feedback;
    double phase_spread;
    double mix;
} daw_phaser_config_t;

typedef struct daw_phaser daw_phaser_t;

daw_phaser_config_t daw_phaser_default_config(void);

daw_tfx_error_t daw_phaser_create(double sample_rate_hz, size_t channels,
                                  const daw_phaser_config_t *config,
                                  daw_phaser_t **out);
daw_tfx_error_t daw_phaser_clone(const daw_phaser_t *src, daw_phaser_t **out);
int daw_phaser_equals(const daw_phaser_t *a, const daw_phaser_t *b);
void daw_phaser_destroy(daw_phaser_t **proc);
daw_tfx_error_t daw_phaser_reset(daw_phaser_t *proc);

double daw_phaser_sample_rate_hz(const daw_phaser_t *proc);
size_t daw_phaser_channels(const daw_phaser_t *proc);
daw_tfx_error_t daw_phaser_get_config(const daw_phaser_t *proc, daw_phaser_config_t *out);

daw_tfx_error_t daw_phaser_process_block(daw_phaser_t *proc,
                                         double * const *channels,
                                         size_t num_channels,
                                         size_t num_frames);

/* ================================================================== */
/* 5. 8-Channel Unitary FDN Reverb                                    */
/* ================================================================== */

typedef enum {
    DAW_FDN_HADAMARD    = 0,
    DAW_FDN_HOUSEHOLDER = 1
} daw_fdn_matrix_t;

typedef struct {
    daw_fdn_matrix_t matrix;
    double rt60_seconds;
    double room_size;
    int has_damping_hz;
    double damping_hz;
    double pre_delay_ms;
    double mix;
} daw_fdn_reverb_config_t;

typedef struct daw_fdn_reverb daw_fdn_reverb_t;

daw_fdn_reverb_config_t daw_fdn_reverb_default_config(void);

daw_tfx_error_t daw_fdn_reverb_create(double sample_rate_hz, size_t channels,
                                      const daw_fdn_reverb_config_t *config,
                                      daw_fdn_reverb_t **out);
daw_tfx_error_t daw_fdn_reverb_clone(const daw_fdn_reverb_t *src, daw_fdn_reverb_t **out);
int daw_fdn_reverb_equals(const daw_fdn_reverb_t *a, const daw_fdn_reverb_t *b);
void daw_fdn_reverb_destroy(daw_fdn_reverb_t **proc);
daw_tfx_error_t daw_fdn_reverb_reset(daw_fdn_reverb_t *proc);

double daw_fdn_reverb_sample_rate_hz(const daw_fdn_reverb_t *proc);
size_t daw_fdn_reverb_channels(const daw_fdn_reverb_t *proc);
daw_tfx_error_t daw_fdn_reverb_get_config(const daw_fdn_reverb_t *proc,
                                          daw_fdn_reverb_config_t *out);
daw_tfx_error_t daw_fdn_reverb_delay_lengths(const daw_fdn_reverb_t *proc,
                                             size_t out[DAW_TFX_FDN_CHANNELS]);
daw_tfx_error_t daw_fdn_reverb_line_gains(const daw_fdn_reverb_t *proc,
                                          double out[DAW_TFX_FDN_CHANNELS]);
double daw_fdn_reverb_tank_energy(const daw_fdn_reverb_t *proc);

daw_tfx_error_t daw_fdn_reverb_process_block(daw_fdn_reverb_t *proc,
                                             double * const *channels,
                                             size_t num_channels,
                                             size_t num_frames);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* CA_DAW_TIME_FX_H */

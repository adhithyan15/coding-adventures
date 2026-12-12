/*
 * daw_eq_dynamics.h — DAW05 Studio 8-Band Parametric EQ, Compressor,
 * Lookahead True-Peak Limiter, Noise Gate, and ITU-R BS.1770 Loudness Meter
 * (pure ISO C17, zero <math.h> / -lm).
 * ---------------------------------------------------------------------------
 *
 * Hardened for Zero-CVE & Family-1 invariants:
 * - Pre-flight validation of NULL pointers, enum domains, dimensions, caps,
 *   Nyquist/ratio/Q/gain bounds, and buffer aliasing BEFORE dereferencing or
 *   mutating state.
 * - Checked size_t arithmetic (CWE-190), zero-divisor guards (CWE-369),
 *   FLT_MAX narrowing guard (CWE-681), FTZ (1.0e-30) + -0.0 -> +0.0.
 * - Heap-allocated internal state and large buffers (< 16 KiB stack frames).
 * - Volatile zero-on-free and idempotent NULL-ing of destroyed handles
 *   (CWE-415 / CWE-416).
 * - Transactional fail-closed process_block APIs (no partial output or state
 *   mutation on input validation or mid-block non-finite errors).
 */
#ifndef DAW_EQ_DYNAMICS_H
#define DAW_EQ_DYNAMICS_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* Hardening Constants & Resource Caps (DAW05 / CWE-20 / CWE-400)     */
/* ================================================================== */

#define DAW_MIN_SAMPLE_RATE_HZ          1.0
#define DAW_MIN_LOUDNESS_SAMPLE_RATE_HZ 8000.0
#define DAW_MAX_SAMPLE_RATE_HZ          384000.0
#define DAW_MAX_CHANNELS                16u
#define DAW_MAX_BLOCK_FRAMES            65536u
#define DAW_MAX_EQ_BANDS                8u
#define DAW_NYQUIST_GUARD_RATIO         0.495
#define DAW_MIN_Q                       1.0e-4
#define DAW_MAX_Q                       1000.0
#define DAW_MIN_EQ_GAIN_DB              (-36.0)
#define DAW_MAX_EQ_GAIN_DB              36.0
#define DAW_MIN_RATIO                   1.0
#define DAW_MAX_RATIO                   100.0
#define DAW_MIN_KNEE_DB                 0.0
#define DAW_MAX_KNEE_DB                 48.0
#define DAW_MAX_LOOKAHEAD_MS            50.0
#define DAW_MIN_THRESHOLD_DB            (-120.0)
#define DAW_MAX_THRESHOLD_DB            24.0
#define DAW_MIN_CEILING_DB              (-60.0)
#define DAW_MAX_CEILING_DB              0.0
#define DAW_MIN_GATE_FLOOR_DB           (-120.0)
#define DAW_MAX_GATE_FLOOR_DB           0.0
#define DAW_MIN_HYSTERESIS_DB           0.0
#define DAW_MAX_HYSTERESIS_DB           24.0
#define DAW_MAX_ATTACK_MS               5000.0
#define DAW_MAX_HOLD_MS                 10000.0
#define DAW_MAX_RELEASE_MS              10000.0
#define DAW_MIN_MAKEUP_DB               (-36.0)
#define DAW_MAX_MAKEUP_DB               36.0
#define DAW_MIN_RMS_WINDOW_MS           0.1
#define DAW_MAX_RMS_WINDOW_MS           500.0
#define DAW_MIN_GAIN_DB                 (-144.0)
#define DAW_SUBNORMAL_THRESHOLD         1.0e-30
#define DAW_SURROUND_WEIGHT             1.4125375446227544

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    DAW_OK = 0,
    DAW_ERR_NON_FINITE_INPUT,
    DAW_ERR_OUT_OF_RANGE,
    DAW_ERR_ZERO_DIVISION,
    DAW_ERR_ZERO_DIMENSION,
    DAW_ERR_LIMIT_EXCEEDED,
    DAW_ERR_CHECKED_OVERFLOW,
    DAW_ERR_UNSTABLE_FILTER,
    DAW_ERR_SHAPE_MISMATCH,
    DAW_ERR_NON_FINITE_OUTPUT,
    DAW_ERR_NULL_POINTER,
    DAW_ERR_ALLOC
} daw_error_t;

const char *daw_error_str(daw_error_t err);

/* ================================================================== */
/* Shared Math & True-Peak Helpers                                    */
/* ================================================================== */

daw_error_t daw_flush_denormal(double x, double *out);
daw_error_t daw_db_to_linear(double db, double *out);
daw_error_t daw_linear_to_db_floored(double amp, double floor_db, double *out);
daw_error_t daw_ms_to_samples(double ms, double max_ms, double sample_rate_hz, size_t *out);
daw_error_t daw_narrow_float(double x, float *out);
daw_error_t daw_measure_true_peak(const double *const *channels,
                                  size_t channel_count,
                                  size_t frames,
                                  double *out);

/* ================================================================== */
/* 1. 8-Band Parametric EQ                                            */
/* ================================================================== */

typedef enum {
    DAW_EQ_HPF = 0,
    DAW_EQ_LPF = 1,
    DAW_EQ_BANDPASS = 2,
    DAW_EQ_NOTCH = 3,
    DAW_EQ_PEAKING = 4,
    DAW_EQ_LOW_SHELF = 5,
    DAW_EQ_HIGH_SHELF = 6
} daw_eq_band_type_t;

typedef enum {
    DAW_EQ_ZDF_SVF = 0,
    DAW_EQ_BIQUAD_DF2T = 1
} daw_eq_topology_t;

typedef struct {
    int enabled;
    daw_eq_band_type_t band_type;
    daw_eq_topology_t topology;
    double freq_hz;
    double q;
    double gain_db;
} daw_eq_band_t;

daw_eq_band_t daw_eq_band_default(void);

typedef struct daw_parametric_eq daw_parametric_eq_t;

daw_error_t daw_parametric_eq_create(double sample_rate_hz,
                                     size_t channels,
                                     const daw_eq_band_t *bands,
                                     size_t band_count,
                                     daw_parametric_eq_t **out);
void daw_parametric_eq_destroy(daw_parametric_eq_t **eq);

double daw_parametric_eq_sample_rate(const daw_parametric_eq_t *eq);
size_t daw_parametric_eq_channels(const daw_parametric_eq_t *eq);
size_t daw_parametric_eq_band_count(const daw_parametric_eq_t *eq);
daw_error_t daw_parametric_eq_band(const daw_parametric_eq_t *eq, size_t index, daw_eq_band_t *out);
daw_error_t daw_parametric_eq_band_max_pole_radius(const daw_parametric_eq_t *eq, size_t index, double *out);

daw_error_t daw_parametric_eq_set_bands(daw_parametric_eq_t *eq,
                                        const daw_eq_band_t *bands,
                                        size_t band_count);
daw_error_t daw_parametric_eq_set_band(daw_parametric_eq_t *eq,
                                       size_t index,
                                       const daw_eq_band_t *band);
void daw_parametric_eq_reset(daw_parametric_eq_t *eq);

daw_error_t daw_parametric_eq_process_sample(daw_parametric_eq_t *eq,
                                             size_t ch,
                                             double sample,
                                             double *out);
daw_error_t daw_parametric_eq_process_block(daw_parametric_eq_t *eq,
                                            double *const *channels,
                                            size_t channel_count,
                                            size_t frames);

/* ================================================================== */
/* 2. VCA / RMS Compressor                                            */
/* ================================================================== */

typedef enum {
    DAW_DETECT_PEAK = 0,
    DAW_DETECT_RMS = 1
} daw_detection_mode_t;

typedef struct {
    daw_detection_mode_t mode;
    double threshold_db;
    double ratio;
    double knee_db;
    double attack_ms;
    double release_ms;
    double makeup_db;
    double lookahead_ms;
    double rms_window_ms;
    int link_channels;
} daw_compressor_config_t;

typedef struct {
    double max_gain_reduction_db;
    double peak_detector_db;
} daw_compressor_telemetry_t;

daw_compressor_config_t daw_compressor_config_default(void);

typedef struct daw_compressor daw_compressor_t;

daw_error_t daw_compressor_create(double sample_rate_hz,
                                  size_t channels,
                                  const daw_compressor_config_t *config,
                                  daw_compressor_t **out);
void daw_compressor_destroy(daw_compressor_t **comp);

double daw_compressor_sample_rate(const daw_compressor_t *comp);
size_t daw_compressor_channels(const daw_compressor_t *comp);
size_t daw_compressor_lookahead_frames(const daw_compressor_t *comp);
daw_error_t daw_compressor_config(const daw_compressor_t *comp, daw_compressor_config_t *out);
daw_error_t daw_compressor_set_config(daw_compressor_t *comp, const daw_compressor_config_t *config);
void daw_compressor_reset(daw_compressor_t *comp);

daw_error_t daw_compressor_process_block(daw_compressor_t *comp,
                                         double *const *channels,
                                         size_t channel_count,
                                         size_t frames,
                                         const double *const *sidechain,
                                         size_t sidechain_channels,
                                         daw_compressor_telemetry_t *out_tel);

/* ================================================================== */
/* 3. Brickwall Lookahead True-Peak Limiter                           */
/* ================================================================== */

typedef struct {
    double ceiling_db;
    double lookahead_ms;
    double release_ms;
    int link_channels;
} daw_limiter_config_t;

typedef struct {
    double input_true_peak;
    double output_peak;
    double min_gain_applied;
    size_t limited_samples;
} daw_limiter_telemetry_t;

daw_limiter_config_t daw_limiter_config_default(void);

typedef struct daw_lookahead_limiter daw_lookahead_limiter_t;

daw_error_t daw_limiter_create(double sample_rate_hz,
                               size_t channels,
                               const daw_limiter_config_t *config,
                               daw_lookahead_limiter_t **out);
void daw_limiter_destroy(daw_lookahead_limiter_t **lim);

double daw_limiter_sample_rate(const daw_lookahead_limiter_t *lim);
size_t daw_limiter_channels(const daw_lookahead_limiter_t *lim);
double daw_limiter_ceiling_linear(const daw_lookahead_limiter_t *lim);
size_t daw_limiter_lookahead_frames(const daw_lookahead_limiter_t *lim);
daw_error_t daw_limiter_config(const daw_lookahead_limiter_t *lim, daw_limiter_config_t *out);
void daw_limiter_reset(daw_lookahead_limiter_t *lim);

daw_error_t daw_limiter_process_block(daw_lookahead_limiter_t *lim,
                                      double *const *channels,
                                      size_t channel_count,
                                      size_t frames,
                                      daw_limiter_telemetry_t *out_tel);

/* ================================================================== */
/* 4. Noise Gate / Downward Expander                                  */
/* ================================================================== */

typedef enum {
    DAW_GATE_CLOSED = 0,
    DAW_GATE_OPEN = 1,
    DAW_GATE_HOLD = 2
} daw_gate_state_t;

typedef struct {
    double threshold_db;
    double ratio;
    double hysteresis_db;
    double attack_ms;
    double hold_ms;
    double release_ms;
    double floor_db;
    int link_channels;
} daw_gate_config_t;

typedef struct {
    daw_gate_state_t state;
    double min_gain_db;
    double peak_detector_db;
} daw_gate_telemetry_t;

daw_gate_config_t daw_gate_config_default(void);

typedef struct daw_noise_gate daw_noise_gate_t;

daw_error_t daw_gate_create(double sample_rate_hz,
                            size_t channels,
                            const daw_gate_config_t *config,
                            daw_noise_gate_t **out);
void daw_gate_destroy(daw_noise_gate_t **gate);

double daw_gate_sample_rate(const daw_noise_gate_t *gate);
size_t daw_gate_channels(const daw_noise_gate_t *gate);
double daw_gate_close_threshold_db(const daw_noise_gate_t *gate);
daw_gate_state_t daw_gate_state(const daw_noise_gate_t *gate);
daw_error_t daw_gate_config(const daw_noise_gate_t *gate, daw_gate_config_t *out);
daw_error_t daw_gate_set_config(daw_noise_gate_t *gate, const daw_gate_config_t *config);
void daw_gate_reset(daw_noise_gate_t *gate);

daw_error_t daw_gate_process_block(daw_noise_gate_t *gate,
                                   double *const *channels,
                                   size_t channel_count,
                                   size_t frames,
                                   const double *const *sidechain,
                                   size_t sidechain_channels,
                                   daw_gate_telemetry_t *out_tel);

/* ================================================================== */
/* 5. ITU-R BS.1770-4 Loudness & 4x True-Peak Meter                   */
/* ================================================================== */

typedef struct {
    double momentary_lufs;
    double short_term_lufs;
    double integrated_lufs;
    double rms_linear;
    double rms_dbfs;
    double sample_peak;
    double true_peak;
    double true_peak_dbfs;
} daw_loudness_snapshot_t;

typedef struct daw_loudness_meter daw_loudness_meter_t;

daw_error_t daw_loudness_meter_create(double sample_rate_hz,
                                      size_t channels,
                                      daw_loudness_meter_t **out);
daw_error_t daw_loudness_meter_create_with_weights(double sample_rate_hz,
                                                   const double *channel_weights,
                                                   size_t channels,
                                                   daw_loudness_meter_t **out);
void daw_loudness_meter_destroy(daw_loudness_meter_t **meter);

double daw_loudness_meter_sample_rate(const daw_loudness_meter_t *meter);
size_t daw_loudness_meter_channels(const daw_loudness_meter_t *meter);
size_t daw_loudness_meter_hop_frames(const daw_loudness_meter_t *meter);
daw_error_t daw_loudness_meter_channel_weights(const daw_loudness_meter_t *meter,
                                               double *out_weights,
                                               size_t capacity);
void daw_loudness_meter_reset(daw_loudness_meter_t *meter);

daw_error_t daw_loudness_meter_process_block(daw_loudness_meter_t *meter,
                                             const double *const *channels,
                                             size_t channel_count,
                                             size_t frames,
                                             daw_loudness_snapshot_t *out_snap);
daw_error_t daw_loudness_meter_snapshot(const daw_loudness_meter_t *meter,
                                        daw_loudness_snapshot_t *out_snap);

#ifdef __cplusplus
}
#endif

#endif /* DAW_EQ_DYNAMICS_H */

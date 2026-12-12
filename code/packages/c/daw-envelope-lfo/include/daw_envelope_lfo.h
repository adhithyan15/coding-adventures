/*
 * daw_envelope_lfo.h — DAW01 Envelope, LFO & Acyclic Modulation Matrix (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `daw-envelope-lfo` (`DAW01`) specification:
 * - 6-stage DAHDSR Envelope (`daw_el_dahdsr_t`) with Linear/Exponential/Logarithmic
 *   curves and Retrigger/Legato/Steal trigger modes.
 * - Multi-Stage Breakpoint Envelope (`daw_el_mseg_t`) up to `DAW_EL_MAX_STAGES` (32)
 *   monotonic breakpoints, optional sustain index, and optional non-zero-length loop.
 * - LFO Engine (`daw_el_lfo_t`) with Sine, Triangle, SawUp, SawDown, Square, and
 *   deterministic SplitMix64 SampleAndHold; Hz or TempoSync; Bipolar/Unipolar.
 * - Zipper-free Parameter Smoothers (`daw_el_one_pole_smoother_t`,
 *   `daw_el_linear_ramp_smoother_t`) with FTZ (`1.0e-30`) and zero-duration guards.
 * - Acyclic Modulation Matrix (`daw_el_mod_matrix_t`) up to `DAW_EL_MAX_MOD_NODES` (128)
 *   and `DAW_EL_MAX_MOD_ROUTES` (128) with iterative Kahn cycle detection.
 *
 * Family-1 Memory-Safety & Zero-CVE Guarantees:
 * - CWE-20: Finite input checks, explicit enum domain validation, bounds checked
 *   prior to FTZ (`1.0e-30`), and `-0.0` canonicalized to `+0.0`.
 * - CWE-119/125/476/787: NULL-pointer and structural bounds validated before scanning.
 * - CWE-190/369: Checked integer arithmetic and explicit zero-divisor guards.
 * - CWE-400/674/835: Bounded allocations, strictly iterative execution, zero regex.
 * - CWE-401/415/416: Volatile zero-on-free and idempotent `*ptr = NULL` on destroy.
 */
#ifndef DAW_ENVELOPE_LFO_H
#define DAW_ENVELOPE_LFO_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* Defensive Resource Bounds & Thresholds (DAW01 / Zero-CVE)          */
/* ================================================================== */

#define DAW_EL_MAX_STAGES           ((size_t)32u)
#define DAW_EL_MAX_MOD_ROUTES       ((size_t)128u)
#define DAW_EL_MAX_MOD_NODES        ((size_t)128u)
#define DAW_EL_MAX_BLOCK_FRAMES     ((size_t)65536u)
#define DAW_EL_MAX_SAMPLE_RATE_HZ   384000.0
#define DAW_EL_MIN_SAMPLE_RATE_HZ   1.0
#define DAW_EL_MAX_STAGE_SECONDS    3600.0
#define DAW_EL_MIN_BPM              1.0
#define DAW_EL_MAX_BPM              999.0
#define DAW_EL_SUBNORMAL_THRESHOLD  1.0e-30

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    DAW_EL_OK = 0,
    DAW_EL_ERR_NON_FINITE_INPUT,
    DAW_EL_ERR_OUT_OF_RANGE,
    DAW_EL_ERR_ZERO_DIVISION,
    DAW_EL_ERR_NON_MONOTONIC_TIME,
    DAW_EL_ERR_INVALID_LOOP_OR_SUSTAIN,
    DAW_EL_ERR_LIMIT_EXCEEDED,
    DAW_EL_ERR_CYCLE_DETECTED,
    DAW_EL_ERR_NON_FINITE_OUTPUT,
    DAW_EL_ERR_NULL_POINTER,
    DAW_EL_ERR_ALIASING,
    DAW_EL_ERR_ALLOC
} daw_el_error_t;

/* ================================================================== */
/* Shared Enums                                                       */
/* ================================================================== */

typedef enum {
    DAW_EL_CURVE_LINEAR = 0,
    DAW_EL_CURVE_EXPONENTIAL = 1,
    DAW_EL_CURVE_LOGARITHMIC = 2
} daw_el_curve_shape_t;

typedef enum {
    DAW_EL_STAGE_IDLE = 0,
    DAW_EL_STAGE_DELAY = 1,
    DAW_EL_STAGE_ATTACK = 2,
    DAW_EL_STAGE_HOLD = 3,
    DAW_EL_STAGE_DECAY = 4,
    DAW_EL_STAGE_SUSTAIN = 5,
    DAW_EL_STAGE_RELEASE = 6
} daw_el_dahdsr_stage_t;

typedef enum {
    DAW_EL_TRIGGER_RETRIGGER = 0,
    DAW_EL_TRIGGER_LEGATO = 1,
    DAW_EL_TRIGGER_STEAL = 2
} daw_el_trigger_mode_t;

typedef enum {
    DAW_EL_LFO_SINE = 0,
    DAW_EL_LFO_TRIANGLE = 1,
    DAW_EL_LFO_SAW_UP = 2,
    DAW_EL_LFO_SAW_DOWN = 3,
    DAW_EL_LFO_SQUARE = 4,
    DAW_EL_LFO_SAMPLE_AND_HOLD = 5
} daw_el_lfo_waveform_t;

typedef enum {
    DAW_EL_DIV_WHOLE = 0,
    DAW_EL_DIV_HALF = 1,
    DAW_EL_DIV_QUARTER = 2,
    DAW_EL_DIV_EIGHTH = 3,
    DAW_EL_DIV_SIXTEENTH = 4,
    DAW_EL_DIV_THIRTY_SECOND = 5,
    DAW_EL_DIV_DOTTED_HALF = 6,
    DAW_EL_DIV_DOTTED_QUARTER = 7,
    DAW_EL_DIV_DOTTED_EIGHTH = 8,
    DAW_EL_DIV_TRIPLET_QUARTER = 9,
    DAW_EL_DIV_TRIPLET_EIGHTH = 10
} daw_el_tempo_division_t;

typedef enum {
    DAW_EL_RATE_HZ = 0,
    DAW_EL_RATE_TEMPO_SYNC = 1
} daw_el_lfo_rate_kind_t;

typedef enum {
    DAW_EL_POLARITY_BIPOLAR = 0,
    DAW_EL_POLARITY_UNIPOLAR = 1
} daw_el_lfo_polarity_t;

/* ================================================================== */
/* Configuration Structs                                              */
/* ================================================================== */

typedef struct {
    double delay_seconds;
    double attack_seconds;
    double hold_seconds;
    double decay_seconds;
    double sustain_level;
    double release_seconds;
    daw_el_curve_shape_t attack_curve;
    daw_el_curve_shape_t decay_curve;
    daw_el_curve_shape_t release_curve;
    daw_el_trigger_mode_t trigger_mode;
} daw_el_dahdsr_config_t;

typedef struct {
    double time_seconds;
    double level;
    daw_el_curve_shape_t curve;
} daw_el_mseg_point_t;

typedef struct {
    const daw_el_mseg_point_t *points;
    size_t point_count;
    int has_sustain;
    size_t sustain_index;
    int has_loop;
    size_t loop_start;
    size_t loop_end;
} daw_el_mseg_config_t;

typedef struct {
    daw_el_lfo_rate_kind_t kind;
    double hz;
    double bpm;
    daw_el_tempo_division_t division;
} daw_el_lfo_rate_t;

typedef struct {
    daw_el_lfo_waveform_t waveform;
    daw_el_lfo_rate_t rate;
    double phase_offset;
    daw_el_lfo_polarity_t polarity;
    uint64_t seed;
} daw_el_lfo_config_t;

typedef struct {
    uint16_t source;
    uint16_t target;
    double depth;
    int bipolar;
} daw_el_mod_route_t;

/* ================================================================== */
/* Opaque State Handles                                               */
/* ================================================================== */

typedef struct daw_el_dahdsr daw_el_dahdsr_t;
typedef struct daw_el_mseg daw_el_mseg_t;
typedef struct daw_el_lfo daw_el_lfo_t;
typedef struct daw_el_one_pole_smoother daw_el_one_pole_smoother_t;
typedef struct daw_el_linear_ramp_smoother daw_el_linear_ramp_smoother_t;
typedef struct daw_el_mod_matrix daw_el_mod_matrix_t;

/* ================================================================== */
/* Validation, FTZ, and Curve Utilities                               */
/* ================================================================== */

daw_el_error_t daw_el_flush_denormal(double x, double *out);
daw_el_error_t daw_el_validate_finite(double value, double *out);
daw_el_error_t daw_el_validate_sample_rate(double sample_rate_hz, double *out);
daw_el_error_t daw_el_validate_unit_interval(double value, double *out);
daw_el_error_t daw_el_validate_stage_duration(double seconds, double *out);
daw_el_error_t daw_el_duration_to_samples(double seconds, double sample_rate_hz, uint64_t *out);
daw_el_error_t daw_el_checked_sum_samples(const uint64_t *counts, size_t len, uint64_t *out);
daw_el_error_t daw_el_validate_block_len(size_t len);
daw_el_error_t daw_el_shape_unit(double u, daw_el_curve_shape_t curve, double *out);
daw_el_error_t daw_el_tempo_division_beats(daw_el_tempo_division_t division, double *out);

/* ================================================================== */
/* DAHDSR Envelope API                                                */
/* ================================================================== */

daw_el_dahdsr_config_t daw_el_dahdsr_default_config(void);
daw_el_error_t daw_el_dahdsr_create(double sample_rate_hz,
                                    const daw_el_dahdsr_config_t *config,
                                    daw_el_dahdsr_t **out);
void daw_el_dahdsr_destroy(daw_el_dahdsr_t **env);
daw_el_error_t daw_el_dahdsr_set_config(daw_el_dahdsr_t *env,
                                        const daw_el_dahdsr_config_t *config);
daw_el_error_t daw_el_dahdsr_set_sample_rate(daw_el_dahdsr_t *env, double sample_rate_hz);
daw_el_error_t daw_el_dahdsr_note_on(daw_el_dahdsr_t *env);
daw_el_error_t daw_el_dahdsr_note_off(daw_el_dahdsr_t *env);
daw_el_error_t daw_el_dahdsr_reset(daw_el_dahdsr_t *env);
daw_el_dahdsr_stage_t daw_el_dahdsr_stage(const daw_el_dahdsr_t *env);
double daw_el_dahdsr_level(const daw_el_dahdsr_t *env);
double daw_el_dahdsr_sample_rate_hz(const daw_el_dahdsr_t *env);
daw_el_error_t daw_el_dahdsr_next_sample(daw_el_dahdsr_t *env, double *out);
daw_el_error_t daw_el_dahdsr_process_block(daw_el_dahdsr_t *env, double *output, size_t len);

/* ================================================================== */
/* MSEG Breakpoint Envelope API                                       */
/* ================================================================== */

daw_el_error_t daw_el_mseg_create(double sample_rate_hz,
                                  const daw_el_mseg_config_t *config,
                                  daw_el_mseg_t **out);
void daw_el_mseg_destroy(daw_el_mseg_t **env);
daw_el_error_t daw_el_mseg_note_on(daw_el_mseg_t *env);
daw_el_error_t daw_el_mseg_note_off(daw_el_mseg_t *env);
daw_el_error_t daw_el_mseg_reset(daw_el_mseg_t *env);
double daw_el_mseg_sample_rate_hz(const daw_el_mseg_t *env);
double daw_el_mseg_level(const daw_el_mseg_t *env);
int daw_el_mseg_is_active(const daw_el_mseg_t *env);
daw_el_error_t daw_el_mseg_next_sample(daw_el_mseg_t *env, double *out);
daw_el_error_t daw_el_mseg_process_block(daw_el_mseg_t *env, double *output, size_t len);

/* ================================================================== */
/* LFO Engine API                                                     */
/* ================================================================== */

daw_el_lfo_config_t daw_el_lfo_default_config(void);
daw_el_error_t daw_el_lfo_create(double sample_rate_hz,
                                 const daw_el_lfo_config_t *config,
                                 daw_el_lfo_t **out);
void daw_el_lfo_destroy(daw_el_lfo_t **lfo);
daw_el_error_t daw_el_lfo_set_rate(daw_el_lfo_t *lfo, const daw_el_lfo_rate_t *rate);
daw_el_error_t daw_el_lfo_set_sample_rate(daw_el_lfo_t *lfo, double sample_rate_hz);
daw_el_error_t daw_el_lfo_reset_phase(daw_el_lfo_t *lfo);
double daw_el_lfo_phase(const daw_el_lfo_t *lfo);
double daw_el_lfo_frequency_hz(const daw_el_lfo_t *lfo);
daw_el_error_t daw_el_lfo_next_sample(daw_el_lfo_t *lfo, double *out);
daw_el_error_t daw_el_lfo_process_block(daw_el_lfo_t *lfo, double *output, size_t len);

/* ================================================================== */
/* Parameter Smoother APIs                                            */
/* ================================================================== */

daw_el_error_t daw_el_one_pole_create(double sample_rate_hz,
                                      double time_seconds,
                                      double initial_value,
                                      daw_el_one_pole_smoother_t **out);
void daw_el_one_pole_destroy(daw_el_one_pole_smoother_t **smoother);
daw_el_error_t daw_el_one_pole_set_target(daw_el_one_pole_smoother_t *smoother, double target);
daw_el_error_t daw_el_one_pole_set_time(daw_el_one_pole_smoother_t *smoother, double time_seconds);
daw_el_error_t daw_el_one_pole_reset(daw_el_one_pole_smoother_t *smoother, double value);
double daw_el_one_pole_current(const daw_el_one_pole_smoother_t *smoother);
double daw_el_one_pole_target(const daw_el_one_pole_smoother_t *smoother);
int daw_el_one_pole_is_settled(const daw_el_one_pole_smoother_t *smoother);
daw_el_error_t daw_el_one_pole_next_sample(daw_el_one_pole_smoother_t *smoother, double *out);
daw_el_error_t daw_el_one_pole_process_block(daw_el_one_pole_smoother_t *smoother,
                                             double *output,
                                             size_t len);

daw_el_error_t daw_el_linear_ramp_create(double sample_rate_hz,
                                         double time_seconds,
                                         double initial_value,
                                         daw_el_linear_ramp_smoother_t **out);
void daw_el_linear_ramp_destroy(daw_el_linear_ramp_smoother_t **smoother);
daw_el_error_t daw_el_linear_ramp_set_target(daw_el_linear_ramp_smoother_t *smoother, double target);
daw_el_error_t daw_el_linear_ramp_set_time(daw_el_linear_ramp_smoother_t *smoother, double time_seconds);
daw_el_error_t daw_el_linear_ramp_reset(daw_el_linear_ramp_smoother_t *smoother, double value);
double daw_el_linear_ramp_current(const daw_el_linear_ramp_smoother_t *smoother);
double daw_el_linear_ramp_target(const daw_el_linear_ramp_smoother_t *smoother);
int daw_el_linear_ramp_is_settled(const daw_el_linear_ramp_smoother_t *smoother);
daw_el_error_t daw_el_linear_ramp_next_sample(daw_el_linear_ramp_smoother_t *smoother, double *out);
daw_el_error_t daw_el_linear_ramp_process_block(daw_el_linear_ramp_smoother_t *smoother,
                                                double *output,
                                                size_t len);

/* ================================================================== */
/* Acyclic Modulation Matrix API                                      */
/* ================================================================== */

daw_el_error_t daw_el_mod_matrix_create(size_t node_count, daw_el_mod_matrix_t **out);
void daw_el_mod_matrix_destroy(daw_el_mod_matrix_t **matrix);
daw_el_error_t daw_el_mod_matrix_clear(daw_el_mod_matrix_t *matrix);
daw_el_error_t daw_el_mod_matrix_add_route(daw_el_mod_matrix_t *matrix,
                                           const daw_el_mod_route_t *route);
size_t daw_el_mod_matrix_node_count(const daw_el_mod_matrix_t *matrix);
size_t daw_el_mod_matrix_route_count(const daw_el_mod_matrix_t *matrix);
daw_el_error_t daw_el_mod_matrix_get_routes(const daw_el_mod_matrix_t *matrix,
                                            daw_el_mod_route_t *out_routes,
                                            size_t capacity,
                                            size_t *out_count);
daw_el_error_t daw_el_mod_matrix_get_topo_order(const daw_el_mod_matrix_t *matrix,
                                                uint16_t *out_order,
                                                size_t capacity,
                                                size_t *out_count);
daw_el_error_t daw_el_mod_matrix_evaluate(const daw_el_mod_matrix_t *matrix,
                                          const double *base_values,
                                          size_t base_len,
                                          double *out_values,
                                          size_t out_len);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* DAW_ENVELOPE_LFO_H */

/*
 * indian_wind_bowed_reed.h — IND03 Indian Wind, Bowed, and Free-Reed Physical
 * Instrument Models (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `indian-wind-bowed-reed` (`IND03`) and C++ `indian-wind-bowed-reed`
 * specifications:
 * - Bansuri (`ind03_bansuri_t`): side-blown bamboo flute waveguide + jet + meend/gamaka/murki
 * - Shehnai (`ind03_shehnai_t`): quadruple-reed conical oboe + nasal FormantBank + expression
 * - Harmonium (`ind03_harmonium_t`): leaky bellows + 22-Shruti / 12-TET + 32 voices + 4 drones
 * - Sarangi (`ind03_sarangi_t`): 3 bowed gut strings + 36 sympathetic taraf + scattering bridge
 *
 * Security & Memory Contract:
 * - All constructors initialize `*out = NULL` first and free partial allocations
 *   leak-free on any error (CWE-401).
 * - All `*_destroy(&ptr)` functions volatile-zero internal buffers and structs
 *   via `volatile unsigned char *`, free memory, and set `*ptr = NULL`
 *   idempotently (CWE-415 / CWE-416).
 * - Pre-flight NULL pointer, count, capacity, enum domain, and `uintptr_t`
 *   byte-range overlap checks run BEFORE indexing buffers or mutating state.
 * - Strict FTZ (`1.0e-30`) and `-0.0` -> `+0.0` canonicalization across configs,
 *   filters, and outputs; non-finite values fail closed BEFORE soft clipping.
 */
#ifndef CA_INDIAN_WIND_BOWED_REED_H
#define CA_INDIAN_WIND_BOWED_REED_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* IND03 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define IND03_MIN_SAMPLE_RATE_HZ   8000.0
#define IND03_MAX_SAMPLE_RATE_HZ   384000.0
#define IND03_MIN_FREQ_HZ          20.0
#define IND03_MAX_FREQ_HZ          20000.0
#define IND03_MAX_TARAF_STRINGS    ((size_t)36u)
#define IND03_MAX_VOICES           ((size_t)32u)
#define IND03_MAX_BLOCK_SAMPLES    ((size_t)4096u)
#define IND03_MAX_FORMANTS         ((size_t)16u)
#define IND03_MAX_MAIN_STRINGS     ((size_t)3u)
#define IND03_MAX_DRONE_STOPS      ((size_t)4u)
#define IND03_MAX_DELAY_SAMPLES    ((size_t)24576u)
#define IND03_SUBNORMAL_THRESHOLD  1.0e-30
#define IND03_MAX_POLE_RADIUS      0.9999
#define IND03_MAX_BRIDGE_COUPLING  0.98
#define IND03_MAX_MEEND_CENTS      2400.0
#define IND03_MAX_ORNAMENT_CENTS   600.0
#define IND03_MAX_GLIDE_SECONDS    10.0
#define IND03_MAX_DETUNE_CENTS     50.0

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    IND03_OK = 0,
    IND03_ERR_NON_FINITE_INPUT = 1,
    IND03_ERR_SUBNORMAL_INPUT = 2,
    IND03_ERR_ZERO_DIVISION = 3,
    IND03_ERR_OUT_OF_RANGE = 4,
    IND03_ERR_LIMIT_EXCEEDED = 5,
    IND03_ERR_INVALID_VOICE_INDEX = 6,
    IND03_ERR_INVALID_CONFIGURATION = 7,
    IND03_ERR_NON_FINITE_OUTPUT = 8,
    IND03_ERR_NULL_POINTER = 9,
    IND03_ERR_CHECKED_OVERFLOW = 10,
    IND03_ERR_OVERLAP = 11,
    IND03_ERR_ALLOC = 12
} ind03_error_t;

const char *ind03_error_str(ind03_error_t err);

/* ================================================================== */
/* Validation & Numeric Hygiene Helpers                               */
/* ================================================================== */

ind03_error_t ind03_flush_denormal(double x, double *out);
ind03_error_t ind03_validate_finite(double value);
ind03_error_t ind03_validate_positive_finite(double value);
ind03_error_t ind03_validate_positive_range_finite(double value, double min_val, double max_val,
                                                   double *out);
ind03_error_t ind03_validate_range_finite(double value, double min_val, double max_val,
                                          double *out);
ind03_error_t ind03_validate_sample_rate(double sample_rate_hz, double *out);
double ind03_max_derived_freq_hz(double sample_rate_hz);
ind03_error_t ind03_validate_frequency_hz(double freq_hz, double sample_rate_hz, double *out);
ind03_error_t ind03_clamp_derived_freq_hz(double freq_hz, double sample_rate_hz, double *out);
ind03_error_t ind03_validate_block_len(size_t len);
ind03_error_t ind03_validate_pole_radius(double pole, double *out);
ind03_error_t ind03_validate_bridge_coupling(double k, double *out);
ind03_error_t ind03_cents_to_ratio(double cents, double *out);
ind03_error_t ind03_safe_soft_clip(double x, double *out);
ind03_error_t ind03_narrow_f32(double x, float *out);

/* ================================================================== */
/* Shared Physical, Filter, Formant & Expression Primitives           */
/* ================================================================== */

typedef struct {
    uint64_t state;
} ind03_splitmix64_t;

void ind03_splitmix64_init(ind03_splitmix64_t *rng, uint64_t seed);
uint64_t ind03_splitmix64_next_u64(ind03_splitmix64_t *rng);
double ind03_splitmix64_next_unit(ind03_splitmix64_t *rng);
double ind03_splitmix64_next_bipolar(ind03_splitmix64_t *rng);

typedef struct ind03_waveguide_delay ind03_waveguide_delay_t;

ind03_error_t ind03_waveguide_delay_create(size_t max_delay_samples,
                                           ind03_waveguide_delay_t **out);
void ind03_waveguide_delay_destroy(ind03_waveguide_delay_t **delay);
ind03_error_t ind03_waveguide_delay_reset(ind03_waveguide_delay_t *delay);
size_t ind03_waveguide_delay_max_delay(const ind03_waveguide_delay_t *delay);
ind03_error_t ind03_waveguide_delay_read_fractional(const ind03_waveguide_delay_t *delay,
                                                    double delay_samples, double *out);
ind03_error_t ind03_waveguide_delay_push(ind03_waveguide_delay_t *delay, double sample);

typedef struct {
    double g;
    double state;
} ind03_one_pole_loss_t;

ind03_error_t ind03_one_pole_loss_init(ind03_one_pole_loss_t *loss, double g);
ind03_error_t ind03_one_pole_loss_set_damping(ind03_one_pole_loss_t *loss, double g);
void ind03_one_pole_loss_reset(ind03_one_pole_loss_t *loss);
ind03_error_t ind03_one_pole_loss_process(ind03_one_pole_loss_t *loss, double x, double *out);

typedef struct {
    double r;
    double gain;
    double x_prev;
    double y_prev;
} ind03_dc_blocker_t;

ind03_error_t ind03_dc_blocker_init(ind03_dc_blocker_t *dc, double r);
void ind03_dc_blocker_reset(ind03_dc_blocker_t *dc);
ind03_error_t ind03_dc_blocker_process(ind03_dc_blocker_t *dc, double x, double *out);

typedef struct {
    double freq_hz;
    double bandwidth_hz;
    double gain;
} ind03_formant_spec_t;

ind03_error_t ind03_formant_spec_validate(const ind03_formant_spec_t *spec,
                                          double sample_rate_hz,
                                          ind03_formant_spec_t *out);

typedef struct {
    double a1;
    double a2;
    double b0;
    double x1;
    double x2;
    double y1;
    double y2;
    double pole_radius;
} ind03_formant_filter_t;

ind03_error_t ind03_formant_filter_init(ind03_formant_filter_t *flt,
                                        const ind03_formant_spec_t *spec,
                                        double sample_rate_hz);
double ind03_formant_filter_pole_radius(const ind03_formant_filter_t *flt);
void ind03_formant_filter_reset(ind03_formant_filter_t *flt);
ind03_error_t ind03_formant_filter_process(ind03_formant_filter_t *flt, double x, double *out);

typedef struct ind03_formant_bank ind03_formant_bank_t;

ind03_error_t ind03_formant_bank_create(const ind03_formant_spec_t *specs, size_t count,
                                        double sample_rate_hz, ind03_formant_bank_t **out);
void ind03_formant_bank_destroy(ind03_formant_bank_t **bank);
size_t ind03_formant_bank_len(const ind03_formant_bank_t *bank);
void ind03_formant_bank_reset(ind03_formant_bank_t *bank);
ind03_error_t ind03_formant_bank_process(ind03_formant_bank_t *bank, double x, double *out);

typedef struct {
    double base_freq_hz;
    double current_cents;
    double target_cents;
    double glide_seconds;
    double glide_coeff;
    double gamaka_rate_hz;
    double gamaka_depth_cents;
    double gamaka_phase;
    double murki_depth_cents;
    size_t murki_total_samples;
    size_t murki_elapsed_samples;
    double sample_rate_hz;
} ind03_pitch_expression_t;

ind03_error_t ind03_pitch_expression_init(ind03_pitch_expression_t *expr,
                                          double sample_rate_hz,
                                          double base_freq_hz,
                                          double glide_seconds,
                                          double gamaka_rate_hz,
                                          double gamaka_depth_cents);
ind03_error_t ind03_pitch_expression_target_freq_hz(const ind03_pitch_expression_t *expr,
                                                    double *out);
double ind03_pitch_expression_current_cents(const ind03_pitch_expression_t *expr);
ind03_error_t ind03_pitch_expression_set_meend_cents(ind03_pitch_expression_t *expr,
                                                     double cents);
ind03_error_t ind03_pitch_expression_set_target_frequency(ind03_pitch_expression_t *expr,
                                                          double freq_hz);
ind03_error_t ind03_pitch_expression_set_glide_seconds(ind03_pitch_expression_t *expr,
                                                       double seconds);
ind03_error_t ind03_pitch_expression_set_gamaka(ind03_pitch_expression_t *expr,
                                                double rate_hz, double depth_cents);
ind03_error_t ind03_pitch_expression_trigger_murki(ind03_pitch_expression_t *expr,
                                                   double depth_cents,
                                                   double duration_seconds);
void ind03_pitch_expression_reset(ind03_pitch_expression_t *expr);
ind03_error_t ind03_pitch_expression_next_freq_hz(ind03_pitch_expression_t *expr, double *out);

/* ================================================================== */
/* 1. Bansuri (Bamboo Side-Blown Flute)                               */
/* ================================================================== */

typedef struct {
    double sample_rate_hz;
    double base_freq_hz;
    double breath_pressure;
    double breath_noise_level;
    double jet_ratio;
    double bore_damping;
    double meend_glide_seconds;
    double gamaka_rate_hz;
    double gamaka_depth_cents;
    uint64_t seed;
} ind03_bansuri_config_t;

typedef struct ind03_bansuri ind03_bansuri_t;

ind03_error_t ind03_bansuri_default_config(double sample_rate_hz, ind03_bansuri_config_t *out);
ind03_error_t ind03_bansuri_config_validate(const ind03_bansuri_config_t *cfg,
                                            ind03_bansuri_config_t *out);
ind03_error_t ind03_bansuri_create(const ind03_bansuri_config_t *cfg, ind03_bansuri_t **out);
ind03_error_t ind03_bansuri_clone(const ind03_bansuri_t *src, ind03_bansuri_t **out);
int ind03_bansuri_equals(const ind03_bansuri_t *a, const ind03_bansuri_t *b);
void ind03_bansuri_destroy(ind03_bansuri_t **inst);

double ind03_bansuri_sample_rate_hz(const ind03_bansuri_t *inst);
double ind03_bansuri_breath_pressure(const ind03_bansuri_t *inst);
ind03_error_t ind03_bansuri_target_frequency_hz(const ind03_bansuri_t *inst, double *out);
ind03_error_t ind03_bansuri_get_config(const ind03_bansuri_t *inst, ind03_bansuri_config_t *out);

ind03_error_t ind03_bansuri_set_breath_pressure(ind03_bansuri_t *inst, double pressure);
ind03_error_t ind03_bansuri_set_target_frequency(ind03_bansuri_t *inst, double freq_hz);
ind03_error_t ind03_bansuri_set_meend_cents(ind03_bansuri_t *inst, double cents);
ind03_error_t ind03_bansuri_set_meend_glide_seconds(ind03_bansuri_t *inst, double seconds);
ind03_error_t ind03_bansuri_set_gamaka(ind03_bansuri_t *inst, double rate_hz,
                                       double depth_cents);
ind03_error_t ind03_bansuri_trigger_murki(ind03_bansuri_t *inst, double depth_cents,
                                          double duration_seconds);
void ind03_bansuri_reset(ind03_bansuri_t *inst);
ind03_error_t ind03_bansuri_process_sample(ind03_bansuri_t *inst, double *out);
ind03_error_t ind03_bansuri_render_block(ind03_bansuri_t *inst, double *output, size_t len);

/* ================================================================== */
/* 2. Shehnai (Quadruple-Reed Conical Oboe)                           */
/* ================================================================== */

typedef struct {
    double sample_rate_hz;
    double base_freq_hz;
    double breath_pressure;
    double reed_stiffness;
    double reed_damping;
    double nasal_mix;
    double meend_glide_seconds;
    double gamaka_rate_hz;
    double gamaka_depth_cents;
    ind03_formant_spec_t formants[IND03_MAX_FORMANTS];
    size_t formant_count;
    uint64_t seed;
} ind03_shehnai_config_t;

typedef struct ind03_shehnai ind03_shehnai_t;

ind03_error_t ind03_shehnai_default_formants(double sample_rate_hz,
                                             ind03_formant_spec_t *out_specs,
                                             size_t max_specs, size_t *out_count);
ind03_error_t ind03_shehnai_default_config(double sample_rate_hz, ind03_shehnai_config_t *out);
ind03_error_t ind03_shehnai_config_validate(const ind03_shehnai_config_t *cfg,
                                            ind03_shehnai_config_t *out);
ind03_error_t ind03_shehnai_create(const ind03_shehnai_config_t *cfg, ind03_shehnai_t **out);
ind03_error_t ind03_shehnai_clone(const ind03_shehnai_t *src, ind03_shehnai_t **out);
int ind03_shehnai_equals(const ind03_shehnai_t *a, const ind03_shehnai_t *b);
void ind03_shehnai_destroy(ind03_shehnai_t **inst);

double ind03_shehnai_sample_rate_hz(const ind03_shehnai_t *inst);
size_t ind03_shehnai_formant_count(const ind03_shehnai_t *inst);
ind03_error_t ind03_shehnai_target_frequency_hz(const ind03_shehnai_t *inst, double *out);
ind03_error_t ind03_shehnai_get_config(const ind03_shehnai_t *inst, ind03_shehnai_config_t *out);

ind03_error_t ind03_shehnai_set_breath_pressure(ind03_shehnai_t *inst, double pressure);
ind03_error_t ind03_shehnai_set_target_frequency(ind03_shehnai_t *inst, double freq_hz);
ind03_error_t ind03_shehnai_set_meend_cents(ind03_shehnai_t *inst, double cents);
ind03_error_t ind03_shehnai_set_gamaka(ind03_shehnai_t *inst, double rate_hz,
                                       double depth_cents);
ind03_error_t ind03_shehnai_trigger_murki(ind03_shehnai_t *inst, double depth_cents,
                                          double duration_seconds);
void ind03_shehnai_reset(ind03_shehnai_t *inst);
ind03_error_t ind03_shehnai_process_sample(ind03_shehnai_t *inst, double *out);
ind03_error_t ind03_shehnai_render_block(ind03_shehnai_t *inst, double *output, size_t len);

/* ================================================================== */
/* 3. Harmonium (Hand-Pumped Free-Reed Aerophone)                     */
/* ================================================================== */

typedef enum {
    IND03_TUNING_TWELVE_TET = 0,
    IND03_TUNING_SHRUTI22 = 1
} ind03_tuning_system_t;

typedef enum {
    IND03_REED_SINGLE = 0,
    IND03_REED_DUAL = 1,
    IND03_REED_TRIPLE = 2
} ind03_reed_bank_mode_t;

typedef struct {
    int enabled;
    uint8_t degree;
    int8_t octave_offset;
    double gain;
} ind03_drone_stop_t;

typedef struct {
    double sample_rate_hz;
    double sa_freq_hz;
    ind03_tuning_system_t tuning;
    ind03_reed_bank_mode_t reed_mode;
    double reed_detune_cents;
    int octave_coupler;
    double bellows_capacity;
    double bellows_leak_rate;
    ind03_formant_spec_t box_formants[IND03_MAX_FORMANTS];
    size_t box_formant_count;
    double box_mix;
} ind03_harmonium_config_t;

typedef struct ind03_harmonium ind03_harmonium_t;

ind03_error_t ind03_shruti_22_ratio(size_t index, double *out);
ind03_error_t ind03_drone_stop_validate(const ind03_drone_stop_t *stop,
                                        ind03_tuning_system_t tuning,
                                        ind03_drone_stop_t *out);
ind03_error_t ind03_harmonium_default_box_formants(double sample_rate_hz,
                                                   ind03_formant_spec_t *out_specs,
                                                   size_t max_specs, size_t *out_count);
ind03_error_t ind03_harmonium_default_config(double sample_rate_hz,
                                             ind03_harmonium_config_t *out);
ind03_error_t ind03_harmonium_config_validate(const ind03_harmonium_config_t *cfg,
                                              ind03_harmonium_config_t *out);
ind03_error_t ind03_harmonium_create(const ind03_harmonium_config_t *cfg,
                                     ind03_harmonium_t **out);
ind03_error_t ind03_harmonium_clone(const ind03_harmonium_t *src, ind03_harmonium_t **out);
int ind03_harmonium_equals(const ind03_harmonium_t *a, const ind03_harmonium_t *b);
void ind03_harmonium_destroy(ind03_harmonium_t **inst);

double ind03_harmonium_sample_rate_hz(const ind03_harmonium_t *inst);
double ind03_harmonium_bellows_pressure(const ind03_harmonium_t *inst);
ind03_tuning_system_t ind03_harmonium_tuning(const ind03_harmonium_t *inst);
ind03_error_t ind03_harmonium_drone_stop(const ind03_harmonium_t *inst, size_t index,
                                         ind03_drone_stop_t *out);
size_t ind03_harmonium_active_voice_count(const ind03_harmonium_t *inst);
ind03_error_t ind03_harmonium_tuning_freq_hz(const ind03_harmonium_t *inst, uint8_t degree,
                                             int8_t octave_offset, double *out);
ind03_error_t ind03_harmonium_get_config(const ind03_harmonium_t *inst,
                                         ind03_harmonium_config_t *out);

ind03_error_t ind03_harmonium_set_tuning(ind03_harmonium_t *inst, ind03_tuning_system_t tuning);
ind03_error_t ind03_harmonium_set_reed_bank(ind03_harmonium_t *inst,
                                            ind03_reed_bank_mode_t mode,
                                            double detune_cents, int octave_coupler);
ind03_error_t ind03_harmonium_pump_bellows(ind03_harmonium_t *inst, double impulse);
ind03_error_t ind03_harmonium_set_pump_rate(ind03_harmonium_t *inst, double rate);
ind03_error_t ind03_harmonium_set_drone_stop(ind03_harmonium_t *inst, size_t index,
                                             const ind03_drone_stop_t *stop);
ind03_error_t ind03_harmonium_note_on(ind03_harmonium_t *inst, uint8_t degree,
                                      int8_t octave_offset, double velocity);
ind03_error_t ind03_harmonium_note_off(ind03_harmonium_t *inst, uint8_t degree,
                                       int8_t octave_offset);
void ind03_harmonium_reset(ind03_harmonium_t *inst);
ind03_error_t ind03_harmonium_process_sample(ind03_harmonium_t *inst, double *out);
ind03_error_t ind03_harmonium_render_block(ind03_harmonium_t *inst, double *output, size_t len);

/* ================================================================== */
/* 4. Sarangi (Bowed Fretless Lute with Sympathetic Taraf Bank)       */
/* ================================================================== */

typedef struct {
    double freq_hz;
    double damping;
    double coupling;
} ind03_taraf_string_config_t;

typedef struct {
    double sample_rate_hz;
    double main_string_freqs_hz[IND03_MAX_MAIN_STRINGS];
    size_t active_string;
    double bow_force;
    double bow_velocity;
    double bow_position;
    double string_damping;
    double bridge_coupling;
    double meend_glide_seconds;
    double gamaka_rate_hz;
    double gamaka_depth_cents;
    ind03_taraf_string_config_t taraf_strings[IND03_MAX_TARAF_STRINGS];
    size_t taraf_count;
    ind03_formant_spec_t body_formants[IND03_MAX_FORMANTS];
    size_t body_formant_count;
    uint64_t seed;
} ind03_sarangi_config_t;

typedef struct ind03_sarangi ind03_sarangi_t;

ind03_error_t ind03_taraf_string_config_validate(const ind03_taraf_string_config_t *cfg,
                                                 double sample_rate_hz,
                                                 ind03_taraf_string_config_t *out);
ind03_error_t ind03_sarangi_default_body_formants(double sample_rate_hz,
                                                  ind03_formant_spec_t *out_specs,
                                                  size_t max_specs, size_t *out_count);
ind03_error_t ind03_sarangi_default_config(double sample_rate_hz, ind03_sarangi_config_t *out);
ind03_error_t ind03_sarangi_config_validate(const ind03_sarangi_config_t *cfg,
                                            ind03_sarangi_config_t *out);
ind03_error_t ind03_sarangi_create(const ind03_sarangi_config_t *cfg, ind03_sarangi_t **out);
ind03_error_t ind03_sarangi_clone(const ind03_sarangi_t *src, ind03_sarangi_t **out);
int ind03_sarangi_equals(const ind03_sarangi_t *a, const ind03_sarangi_t *b);
void ind03_sarangi_destroy(ind03_sarangi_t **inst);

double ind03_sarangi_sample_rate_hz(const ind03_sarangi_t *inst);
size_t ind03_sarangi_active_string(const ind03_sarangi_t *inst);
size_t ind03_sarangi_taraf_count(const ind03_sarangi_t *inst);
double ind03_sarangi_bridge_coupling(const ind03_sarangi_t *inst);
ind03_error_t ind03_sarangi_taraf_wave_amplitude(const ind03_sarangi_t *inst, size_t index,
                                                 double *out);
ind03_error_t ind03_sarangi_get_config(const ind03_sarangi_t *inst, ind03_sarangi_config_t *out);

ind03_error_t ind03_sarangi_select_main_string(ind03_sarangi_t *inst, size_t index);
ind03_error_t ind03_sarangi_set_bow(ind03_sarangi_t *inst, double force, double velocity);
ind03_error_t ind03_sarangi_set_bow_position(ind03_sarangi_t *inst, double position);
ind03_error_t ind03_sarangi_set_bridge_coupling(ind03_sarangi_t *inst, double coupling);
ind03_error_t ind03_sarangi_set_target_frequency(ind03_sarangi_t *inst, double freq_hz);
ind03_error_t ind03_sarangi_set_meend_cents(ind03_sarangi_t *inst, double cents);
ind03_error_t ind03_sarangi_set_gamaka(ind03_sarangi_t *inst, double rate_hz,
                                       double depth_cents);
ind03_error_t ind03_sarangi_trigger_murki(ind03_sarangi_t *inst, double depth_cents,
                                          double duration_seconds);
ind03_error_t ind03_sarangi_set_taraf_strings(ind03_sarangi_t *inst,
                                              const ind03_taraf_string_config_t *configs,
                                              size_t count);
void ind03_sarangi_reset(ind03_sarangi_t *inst);
ind03_error_t ind03_sarangi_process_sample(ind03_sarangi_t *inst, double *out);
ind03_error_t ind03_sarangi_render_block(ind03_sarangi_t *inst, double *output, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* CA_INDIAN_WIND_BOWED_REED_H */

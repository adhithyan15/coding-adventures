/*
 * indian_percussion.h — IND04 Indian Percussion & Deterministic Bol/Tala Engine (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching the
 * Rust `indian-percussion` (`IND04`) and C++ `ca::indian_percussion` contracts:
 * - Passive coupled-form ModalResonator / ModalBank & HelmholtzCavity (|p| < 1, |k| < 1)
 * - Tabla (Dayan + Bayan + compound Dha/Dhin/Tit/Tirakit)
 * - Mridangam, Pakhawaj, Ghatam, Kanjira, Dholak
 * - Iterative zero-regex Bol parser (MAX_GROUP_DEPTH = 4) and TalaRenderer
 *
 * Security & Memory Contract:
 * - Constructors initialize `*out = NULL` first and clean up leak-free on error (CWE-401).
 * - All `*_destroy(&ptr)` functions volatile-zero internal buffers/structs via
 *   `volatile unsigned char *`, free heap memory, and set `*ptr = NULL` idempotently
 *   (CWE-415 / CWE-416).
 * - All entry points validate pointers, enum domains, counts, capacities, and
 *   byte-range overlaps BEFORE indexing or mutating state (transactional atomicity).
 */
#ifndef CA_INDIAN_PERCUSSION_H
#define CA_INDIAN_PERCUSSION_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* IND04 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define IND_MIN_SAMPLE_RATE_HZ   8000.0
#define IND_MAX_SAMPLE_RATE_HZ   384000.0
#define IND_MIN_FREQ_HZ          20.0
#define IND_MAX_FREQ_HZ          20000.0
#define IND_MAX_MODES            ((size_t)32u)
#define IND_MAX_BLOCK_SAMPLES    ((size_t)4096u)
#define IND_MAX_BOL_BYTES        ((size_t)16384u)
#define IND_MAX_BOL_TOKENS       ((size_t)2048u)
#define IND_MAX_SUBDIV           ((size_t)16u)
#define IND_MAX_GROUP_DEPTH      ((size_t)4u)
#define IND_MIN_TEMPO_BPM        20.0
#define IND_MAX_TEMPO_BPM        400.0
#define IND_MAX_DECAY_SECONDS    30.0
#define IND_MAX_BEND_CENTS       2400.0
#define IND_SUBNORMAL_THRESHOLD  1.0e-30
#define IND_MAX_POLE_RADIUS      0.9999
#define IND_MAX_COUPLING         0.98

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    IND_OK                    = 0,
    IND_ERR_NON_FINITE_INPUT  = 1,
    IND_ERR_SUBNORMAL_INPUT   = 2,
    IND_ERR_ZERO_DIVISION     = 3,
    IND_ERR_OUT_OF_RANGE      = 4,
    IND_ERR_LIMIT_EXCEEDED    = 5,
    IND_ERR_SYNTAX_ERROR      = 6,
    IND_ERR_INVALID_CONFIG    = 7,
    IND_ERR_NON_FINITE_OUTPUT = 8,
    IND_ERR_NULL_POINTER      = 9,
    IND_ERR_ALLOC             = 10,
    IND_ERR_CHECKED_OVERFLOW  = 11
} ind_err_t;

const char *ind_error_str(ind_err_t err);

/* ================================================================== */
/* Validation, FTZ & Narrowing Helpers                                */
/* ================================================================== */

ind_err_t ind_flush_denormal(double x, double *out);
ind_err_t ind_flush_denormal_f32(float x, float *out);
ind_err_t ind_narrow_f32(double x, float *out);
ind_err_t ind_validate_finite(double value);
ind_err_t ind_validate_positive_range_finite(double value, double min_val, double max_val,
                                             double *out);
ind_err_t ind_validate_range_finite(double value, double min_val, double max_val,
                                    double *out);
ind_err_t ind_validate_unit(double value, double *out);
ind_err_t ind_validate_sample_rate(double sample_rate_hz, double *out);
ind_err_t ind_validate_tempo_bpm(double tempo_bpm, double *out);
ind_err_t ind_max_derived_freq_hz(double sample_rate_hz, double *out);
ind_err_t ind_validate_frequency_hz(double freq_hz, double sample_rate_hz, double *out);
ind_err_t ind_clamp_derived_freq_hz(double freq_hz, double sample_rate_hz, double *out);
ind_err_t ind_validate_block_len(size_t len);
ind_err_t ind_validate_mode_count(size_t count);
ind_err_t ind_validate_pole_radius(double pole, double *out);
ind_err_t ind_validate_coupling(double k, double *out);
ind_err_t ind_cents_to_ratio(double cents, double *out);
ind_err_t ind_safe_soft_clip(double x, double *out);

/* ================================================================== */
/* Deterministic SplitMix64 PRNG                                      */
/* ================================================================== */

typedef struct {
    uint64_t state;
} ind_splitmix64_t;

void ind_splitmix64_init(ind_splitmix64_t *rng, uint64_t seed);
uint64_t ind_splitmix64_next_u64(ind_splitmix64_t *rng);
double ind_splitmix64_next_bipolar(ind_splitmix64_t *rng);

/* ================================================================== */
/* Modal Resonator, Modal Bank & Helmholtz Cavity                     */
/* ================================================================== */

typedef struct {
    double ratio;
    double gain;
    double decay_seconds;
} ind_mode_spec_t;

ind_mode_spec_t ind_mode_spec_default(void);
ind_err_t ind_mode_spec_validate(const ind_mode_spec_t *in, ind_mode_spec_t *out);

typedef struct ind_modal_resonator ind_modal_resonator_t;

ind_err_t ind_modal_resonator_create(double sample_rate_hz, double freq_hz,
                                     double decay_seconds, double gain,
                                     ind_modal_resonator_t **out);
ind_err_t ind_modal_resonator_clone(const ind_modal_resonator_t *src,
                                    ind_modal_resonator_t **out);
int ind_modal_resonator_equals(const ind_modal_resonator_t *a,
                               const ind_modal_resonator_t *b);
void ind_modal_resonator_destroy(ind_modal_resonator_t **res);
ind_err_t ind_modal_resonator_modulate(ind_modal_resonator_t *res, double sample_rate_hz,
                                       double freq_ratio, double decay_scale);
ind_err_t ind_modal_resonator_set_weight(ind_modal_resonator_t *res, double weight);
double ind_modal_resonator_pole_radius(const ind_modal_resonator_t *res);
double ind_modal_resonator_current_freq_hz(const ind_modal_resonator_t *res);
ind_err_t ind_modal_resonator_reset(ind_modal_resonator_t *res);
ind_err_t ind_modal_resonator_process_coupled(ind_modal_resonator_t *res,
                                              double impulse_drive,
                                              double continuous_drive,
                                              double *out);
ind_err_t ind_modal_resonator_process(ind_modal_resonator_t *res, double drive, double *out);

typedef struct ind_modal_bank ind_modal_bank_t;

ind_err_t ind_modal_bank_create(double sample_rate_hz, double fundamental_hz,
                                const ind_mode_spec_t *specs, size_t num_specs,
                                ind_modal_bank_t **out);
ind_err_t ind_modal_bank_clone(const ind_modal_bank_t *src, ind_modal_bank_t **out);
int ind_modal_bank_equals(const ind_modal_bank_t *a, const ind_modal_bank_t *b);
void ind_modal_bank_destroy(ind_modal_bank_t **bank);
double ind_modal_bank_sample_rate_hz(const ind_modal_bank_t *bank);
size_t ind_modal_bank_len(const ind_modal_bank_t *bank);
ind_err_t ind_modal_bank_mode_pole_radius(const ind_modal_bank_t *bank, size_t index,
                                          double *out);
ind_err_t ind_modal_bank_mode_freq_hz(const ind_modal_bank_t *bank, size_t index,
                                      double *out);
ind_err_t ind_modal_bank_reset(ind_modal_bank_t *bank);
ind_err_t ind_modal_bank_apply_modulation(ind_modal_bank_t *bank, double bend_cents,
                                          double decay_scale);
ind_err_t ind_modal_bank_configure_stroke(ind_modal_bank_t *bank, const double *weights,
                                          size_t num_weights, double decay_scale);
ind_err_t ind_modal_bank_process_sample_coupled(ind_modal_bank_t *bank, double impulse_drive,
                                                double continuous_drive, double *out);
ind_err_t ind_modal_bank_process_sample(ind_modal_bank_t *bank, double drive, double *out);

typedef struct ind_helmholtz_cavity ind_helmholtz_cavity_t;

ind_err_t ind_helmholtz_cavity_create(double sample_rate_hz, double cavity_freq_hz,
                                      double decay_seconds, double coupling,
                                      double radiation_gain,
                                      ind_helmholtz_cavity_t **out);
ind_err_t ind_helmholtz_cavity_clone(const ind_helmholtz_cavity_t *src,
                                     ind_helmholtz_cavity_t **out);
int ind_helmholtz_cavity_equals(const ind_helmholtz_cavity_t *a,
                                const ind_helmholtz_cavity_t *b);
void ind_helmholtz_cavity_destroy(ind_helmholtz_cavity_t **cav);
double ind_helmholtz_cavity_membrane_feedback(const ind_helmholtz_cavity_t *cav);
double ind_helmholtz_cavity_pole_radius(const ind_helmholtz_cavity_t *cav);
double ind_helmholtz_cavity_current_freq_hz(const ind_helmholtz_cavity_t *cav);
ind_err_t ind_helmholtz_cavity_modulate(ind_helmholtz_cavity_t *cav, double freq_ratio,
                                        double decay_scale);
ind_err_t ind_helmholtz_cavity_process_sample(ind_helmholtz_cavity_t *cav,
                                              double membrane_disp, double *out);
ind_err_t ind_helmholtz_cavity_process_coupled(ind_helmholtz_cavity_t *cav,
                                               double impulse_drive,
                                               double membrane_disp, double *out);
ind_err_t ind_helmholtz_cavity_reset(ind_helmholtz_cavity_t *cav);

/* ================================================================== */
/* 1. Tabla (Dayan, Bayan, Compound Strokes)                          */
/* ================================================================== */

typedef enum {
    IND_DAYAN_NA  = 0,
    IND_DAYAN_TA  = 1,
    IND_DAYAN_TIN = 2,
    IND_DAYAN_TUN = 3,
    IND_DAYAN_TE  = 4,
    IND_DAYAN_TI  = 5,
    IND_DAYAN_RE  = 6
} ind_dayan_stroke_t;

typedef enum {
    IND_BAYAN_GE  = 0,
    IND_BAYAN_GHE = 1,
    IND_BAYAN_KE  = 2,
    IND_BAYAN_KA  = 3,
    IND_BAYAN_KAT = 4
} ind_bayan_stroke_t;

typedef enum {
    IND_TABLA_STROKE_DAYAN   = 0,
    IND_TABLA_STROKE_BAYAN   = 1,
    IND_TABLA_STROKE_DHA     = 2,
    IND_TABLA_STROKE_DHIN    = 3,
    IND_TABLA_STROKE_TIT     = 4,
    IND_TABLA_STROKE_TIRAKIT = 5
} ind_tabla_stroke_kind_t;

typedef struct {
    ind_tabla_stroke_kind_t kind;
    ind_dayan_stroke_t dayan;
    ind_bayan_stroke_t bayan;
} ind_tabla_stroke_t;

ind_tabla_stroke_t ind_tabla_stroke_dayan(ind_dayan_stroke_t ds);
ind_tabla_stroke_t ind_tabla_stroke_bayan(ind_bayan_stroke_t bs);
ind_tabla_stroke_t ind_tabla_stroke_compound(ind_tabla_stroke_kind_t kind);

typedef struct {
    double fundamental_hz;
    double syahi_harmonics;
    double damping;
    uint64_t seed;
} ind_dayan_config_t;

typedef struct {
    double fundamental_hz;
    double cavity_hz;
    double cavity_coupling;
    double heel_pressure;
    double damping;
    uint64_t seed;
} ind_bayan_config_t;

typedef struct {
    ind_dayan_config_t dayan;
    ind_bayan_config_t bayan;
    double dayan_level;
    double bayan_level;
} ind_tabla_config_t;

ind_dayan_config_t ind_dayan_default_config(void);
ind_bayan_config_t ind_bayan_default_config(void);
ind_tabla_config_t ind_tabla_default_config(void);

ind_err_t ind_dayan_validate_config(double sample_rate_hz, const ind_dayan_config_t *in,
                                    ind_dayan_config_t *out);
ind_err_t ind_bayan_validate_config(double sample_rate_hz, const ind_bayan_config_t *in,
                                    ind_bayan_config_t *out);
ind_err_t ind_tabla_validate_config(double sample_rate_hz, const ind_tabla_config_t *in,
                                    ind_tabla_config_t *out);

typedef struct ind_dayan ind_dayan_t;
typedef struct ind_bayan ind_bayan_t;
typedef struct ind_tabla ind_tabla_t;

ind_err_t ind_dayan_create(double sample_rate_hz, const ind_dayan_config_t *config,
                           ind_dayan_t **out);
ind_err_t ind_dayan_clone(const ind_dayan_t *src, ind_dayan_t **out);
int ind_dayan_equals(const ind_dayan_t *a, const ind_dayan_t *b);
void ind_dayan_destroy(ind_dayan_t **drum);
ind_err_t ind_dayan_trigger(ind_dayan_t *drum, ind_dayan_stroke_t stroke, double velocity);
ind_err_t ind_dayan_reset(ind_dayan_t *drum);
double ind_dayan_sample_rate_hz(const ind_dayan_t *drum);
double ind_dayan_max_pole_radius(const ind_dayan_t *drum);
ind_err_t ind_dayan_process_sample(ind_dayan_t *drum, double *out);
ind_err_t ind_dayan_render_block(ind_dayan_t *drum, double *output, size_t num_samples);

ind_err_t ind_bayan_create(double sample_rate_hz, const ind_bayan_config_t *config,
                           ind_bayan_t **out);
ind_err_t ind_bayan_clone(const ind_bayan_t *src, ind_bayan_t **out);
int ind_bayan_equals(const ind_bayan_t *a, const ind_bayan_t *b);
void ind_bayan_destroy(ind_bayan_t **drum);
ind_err_t ind_bayan_set_heel_pressure(ind_bayan_t *drum, double heel_pressure);
ind_err_t ind_bayan_trigger(ind_bayan_t *drum, ind_bayan_stroke_t stroke, double velocity);
ind_err_t ind_bayan_reset(ind_bayan_t *drum);
double ind_bayan_sample_rate_hz(const ind_bayan_t *drum);
double ind_bayan_max_pole_radius(const ind_bayan_t *drum);
ind_err_t ind_bayan_process_sample(ind_bayan_t *drum, double *out);
ind_err_t ind_bayan_render_block(ind_bayan_t *drum, double *output, size_t num_samples);

ind_err_t ind_tabla_create(double sample_rate_hz, const ind_tabla_config_t *config,
                           ind_tabla_t **out);
ind_err_t ind_tabla_clone(const ind_tabla_t *src, ind_tabla_t **out);
int ind_tabla_equals(const ind_tabla_t *a, const ind_tabla_t *b);
void ind_tabla_destroy(ind_tabla_t **drum);
ind_err_t ind_tabla_set_heel_pressure(ind_tabla_t *drum, double heel_pressure);
ind_err_t ind_tabla_trigger(ind_tabla_t *drum, ind_tabla_stroke_t stroke, double velocity);
ind_err_t ind_tabla_reset(ind_tabla_t *drum);
double ind_tabla_sample_rate_hz(const ind_tabla_t *drum);
double ind_tabla_max_pole_radius(const ind_tabla_t *drum);
ind_err_t ind_tabla_process_sample(ind_tabla_t *drum, double *out);
ind_err_t ind_tabla_render_block(ind_tabla_t *drum, double *output, size_t num_samples);

/* ================================================================== */
/* 2. Mridangam, Pakhawaj, Ghatam, Kanjira, Dholak                    */
/* ================================================================== */

typedef enum {
    IND_MRIDANGAM_THA   = 0,
    IND_MRIDANGAM_THOM  = 1,
    IND_MRIDANGAM_NAM   = 2,
    IND_MRIDANGAM_DHIN  = 3,
    IND_MRIDANGAM_CHAPU = 4,
    IND_MRIDANGAM_GUMKI = 5,
    IND_MRIDANGAM_KI    = 6,
    IND_MRIDANGAM_TA    = 7
} ind_mridangam_stroke_t;

typedef struct {
    double treble_hz;
    double bass_hz;
    double cavity_hz;
    double cavity_coupling;
    double gumki_pressure;
    double damping;
    uint64_t seed;
} ind_mridangam_config_t;

ind_mridangam_config_t ind_mridangam_default_config(void);
ind_err_t ind_mridangam_validate_config(double sample_rate_hz,
                                        const ind_mridangam_config_t *in,
                                        ind_mridangam_config_t *out);

typedef struct ind_mridangam ind_mridangam_t;

ind_err_t ind_mridangam_create(double sample_rate_hz, const ind_mridangam_config_t *config,
                               ind_mridangam_t **out);
ind_err_t ind_mridangam_clone(const ind_mridangam_t *src, ind_mridangam_t **out);
int ind_mridangam_equals(const ind_mridangam_t *a, const ind_mridangam_t *b);
void ind_mridangam_destroy(ind_mridangam_t **drum);
ind_err_t ind_mridangam_set_gumki_pressure(ind_mridangam_t *drum, double pressure);
ind_err_t ind_mridangam_trigger(ind_mridangam_t *drum, ind_mridangam_stroke_t stroke,
                                double velocity);
ind_err_t ind_mridangam_reset(ind_mridangam_t *drum);
double ind_mridangam_sample_rate_hz(const ind_mridangam_t *drum);
double ind_mridangam_max_pole_radius(const ind_mridangam_t *drum);
ind_err_t ind_mridangam_process_sample(ind_mridangam_t *drum, double *out);
ind_err_t ind_mridangam_render_block(ind_mridangam_t *drum, double *output,
                                     size_t num_samples);

typedef enum {
    IND_PAKHAWAJ_TA   = 0,
    IND_PAKHAWAJ_NA   = 1,
    IND_PAKHAWAJ_DHIN = 2,
    IND_PAKHAWAJ_DHA  = 3,
    IND_PAKHAWAJ_KAT  = 4,
    IND_PAKHAWAJ_THOM = 5,
    IND_PAKHAWAJ_GE   = 6,
    IND_PAKHAWAJ_TI   = 7,
    IND_PAKHAWAJ_RA   = 8,
    IND_PAKHAWAJ_KI   = 9
} ind_pakhawaj_stroke_t;

typedef struct {
    double dayan_hz;
    double bayan_hz;
    double cavity_hz;
    double cavity_coupling;
    double gumki_pressure;
    double damping;
    uint64_t seed;
} ind_pakhawaj_config_t;

ind_pakhawaj_config_t ind_pakhawaj_default_config(void);
ind_err_t ind_pakhawaj_validate_config(double sample_rate_hz,
                                       const ind_pakhawaj_config_t *in,
                                       ind_pakhawaj_config_t *out);

typedef struct ind_pakhawaj ind_pakhawaj_t;

ind_err_t ind_pakhawaj_create(double sample_rate_hz, const ind_pakhawaj_config_t *config,
                              ind_pakhawaj_t **out);
ind_err_t ind_pakhawaj_clone(const ind_pakhawaj_t *src, ind_pakhawaj_t **out);
int ind_pakhawaj_equals(const ind_pakhawaj_t *a, const ind_pakhawaj_t *b);
void ind_pakhawaj_destroy(ind_pakhawaj_t **drum);
ind_err_t ind_pakhawaj_set_gumki_pressure(ind_pakhawaj_t *drum, double pressure);
ind_err_t ind_pakhawaj_trigger(ind_pakhawaj_t *drum, ind_pakhawaj_stroke_t stroke,
                               double velocity);
ind_err_t ind_pakhawaj_reset(ind_pakhawaj_t *drum);
double ind_pakhawaj_sample_rate_hz(const ind_pakhawaj_t *drum);
double ind_pakhawaj_max_pole_radius(const ind_pakhawaj_t *drum);
ind_err_t ind_pakhawaj_process_sample(ind_pakhawaj_t *drum, double *out);
ind_err_t ind_pakhawaj_render_block(ind_pakhawaj_t *drum, double *output,
                                    size_t num_samples);

typedef enum {
    IND_GHATAM_THA   = 0,
    IND_GHATAM_KI    = 1,
    IND_GHATAM_TA    = 2,
    IND_GHATAM_NAM   = 3,
    IND_GHATAM_GUMKI = 4
} ind_ghatam_stroke_t;

typedef struct {
    double shell_hz;
    double cavity_hz;
    double cavity_coupling;
    double gumki_pressure;
    double damping;
    uint64_t seed;
} ind_ghatam_config_t;

ind_ghatam_config_t ind_ghatam_default_config(void);
ind_err_t ind_ghatam_validate_config(double sample_rate_hz, const ind_ghatam_config_t *in,
                                     ind_ghatam_config_t *out);

typedef struct ind_ghatam ind_ghatam_t;

ind_err_t ind_ghatam_create(double sample_rate_hz, const ind_ghatam_config_t *config,
                            ind_ghatam_t **out);
ind_err_t ind_ghatam_clone(const ind_ghatam_t *src, ind_ghatam_t **out);
int ind_ghatam_equals(const ind_ghatam_t *a, const ind_ghatam_t *b);
void ind_ghatam_destroy(ind_ghatam_t **drum);
ind_err_t ind_ghatam_set_gumki_pressure(ind_ghatam_t *drum, double pressure);
ind_err_t ind_ghatam_trigger(ind_ghatam_t *drum, ind_ghatam_stroke_t stroke,
                             double velocity);
ind_err_t ind_ghatam_reset(ind_ghatam_t *drum);
double ind_ghatam_sample_rate_hz(const ind_ghatam_t *drum);
double ind_ghatam_max_pole_radius(const ind_ghatam_t *drum);
ind_err_t ind_ghatam_process_sample(ind_ghatam_t *drum, double *out);
ind_err_t ind_ghatam_render_block(ind_ghatam_t *drum, double *output, size_t num_samples);

typedef enum {
    IND_KANJIRA_TA    = 0,
    IND_KANJIRA_THA   = 1,
    IND_KANJIRA_KI    = 2,
    IND_KANJIRA_NAM   = 3,
    IND_KANJIRA_GUMKI = 4
} ind_kanjira_stroke_t;

typedef struct {
    double fundamental_hz;
    double pitch_bend;
    double jingle_mix;
    double damping;
    uint64_t seed;
} ind_kanjira_config_t;

ind_kanjira_config_t ind_kanjira_default_config(void);
ind_err_t ind_kanjira_validate_config(double sample_rate_hz,
                                      const ind_kanjira_config_t *in,
                                      ind_kanjira_config_t *out);

typedef struct ind_kanjira ind_kanjira_t;

ind_err_t ind_kanjira_create(double sample_rate_hz, const ind_kanjira_config_t *config,
                             ind_kanjira_t **out);
ind_err_t ind_kanjira_clone(const ind_kanjira_t *src, ind_kanjira_t **out);
int ind_kanjira_equals(const ind_kanjira_t *a, const ind_kanjira_t *b);
void ind_kanjira_destroy(ind_kanjira_t **drum);
ind_err_t ind_kanjira_set_pitch_bend(ind_kanjira_t *drum, double pitch_bend);
ind_err_t ind_kanjira_trigger(ind_kanjira_t *drum, ind_kanjira_stroke_t stroke,
                              double velocity);
ind_err_t ind_kanjira_reset(ind_kanjira_t *drum);
double ind_kanjira_sample_rate_hz(const ind_kanjira_t *drum);
double ind_kanjira_max_pole_radius(const ind_kanjira_t *drum);
ind_err_t ind_kanjira_process_sample(ind_kanjira_t *drum, double *out);
ind_err_t ind_kanjira_render_block(ind_kanjira_t *drum, double *output, size_t num_samples);

typedef enum {
    IND_DHOLAK_NA   = 0,
    IND_DHOLAK_TA   = 1,
    IND_DHOLAK_TIN  = 2,
    IND_DHOLAK_GE   = 3,
    IND_DHOLAK_DHA  = 4,
    IND_DHOLAK_DHIN = 5,
    IND_DHOLAK_KE   = 6
} ind_dholak_stroke_t;

typedef struct {
    double chaati_hz;
    double dugga_hz;
    double cavity_hz;
    double cavity_coupling;
    double bass_bend;
    double damping;
    uint64_t seed;
} ind_dholak_config_t;

ind_dholak_config_t ind_dholak_default_config(void);
ind_err_t ind_dholak_validate_config(double sample_rate_hz, const ind_dholak_config_t *in,
                                     ind_dholak_config_t *out);

typedef struct ind_dholak ind_dholak_t;

ind_err_t ind_dholak_create(double sample_rate_hz, const ind_dholak_config_t *config,
                            ind_dholak_t **out);
ind_err_t ind_dholak_clone(const ind_dholak_t *src, ind_dholak_t **out);
int ind_dholak_equals(const ind_dholak_t *a, const ind_dholak_t *b);
void ind_dholak_destroy(ind_dholak_t **drum);
ind_err_t ind_dholak_set_bass_bend(ind_dholak_t *drum, double bass_bend);
ind_err_t ind_dholak_trigger(ind_dholak_t *drum, ind_dholak_stroke_t stroke,
                             double velocity);
ind_err_t ind_dholak_reset(ind_dholak_t *drum);
double ind_dholak_sample_rate_hz(const ind_dholak_t *drum);
double ind_dholak_max_pole_radius(const ind_dholak_t *drum);
ind_err_t ind_dholak_process_sample(ind_dholak_t *drum, double *out);
ind_err_t ind_dholak_render_block(ind_dholak_t *drum, double *output, size_t num_samples);

/* ================================================================== */
/* 3. Zero-Regex Iterative Bol Parser & Tala Renderer                 */
/* ================================================================== */

typedef enum {
    IND_BOL_REST    = 0,
    IND_BOL_DHA     = 1,
    IND_BOL_DHIN    = 2,
    IND_BOL_TIN     = 3,
    IND_BOL_TA      = 4,
    IND_BOL_NA      = 5,
    IND_BOL_TUN     = 6,
    IND_BOL_TE      = 7,
    IND_BOL_TI      = 8,
    IND_BOL_RE      = 9,
    IND_BOL_GE      = 10,
    IND_BOL_GHE     = 11,
    IND_BOL_KE      = 12,
    IND_BOL_KA      = 13,
    IND_BOL_KAT     = 14,
    IND_BOL_TIT     = 15,
    IND_BOL_TIRAKIT = 16,
    IND_BOL_THA     = 17,
    IND_BOL_THOM    = 18,
    IND_BOL_NAM     = 19,
    IND_BOL_CHAPU   = 20,
    IND_BOL_GUMKI   = 21,
    IND_BOL_KI      = 22,
    IND_BOL_RA      = 23
} ind_bol_t;

ind_err_t ind_bol_parse_token(const char *token, size_t token_len, ind_bol_t *out);

typedef struct {
    ind_bol_t bol;
    double beat_offset;
    double beat_duration;
    double velocity;
    int vibhag_start;
} ind_bol_event_t;

typedef struct ind_bol_sequence ind_bol_sequence_t;

ind_err_t ind_parse_bols(const char *input, size_t input_len, ind_bol_sequence_t **out);
ind_err_t ind_parse_bols_cstr(const char *input, ind_bol_sequence_t **out);
ind_err_t ind_bol_sequence_clone(const ind_bol_sequence_t *src, ind_bol_sequence_t **out);
int ind_bol_sequence_equals(const ind_bol_sequence_t *a, const ind_bol_sequence_t *b);
void ind_bol_sequence_destroy(ind_bol_sequence_t **seq);
size_t ind_bol_sequence_len(const ind_bol_sequence_t *seq);
double ind_bol_sequence_total_beats(const ind_bol_sequence_t *seq);
ind_err_t ind_bol_sequence_get(const ind_bol_sequence_t *seq, size_t index,
                               ind_bol_event_t *out);

typedef enum {
    IND_INST_TABLA     = 0,
    IND_INST_MRIDANGAM = 1,
    IND_INST_PAKHAWAJ  = 2,
    IND_INST_GHATAM    = 3,
    IND_INST_KANJIRA   = 4,
    IND_INST_DHOLAK    = 5
} ind_instrument_kind_t;

typedef struct ind_tala_renderer ind_tala_renderer_t;

ind_err_t ind_tala_renderer_create(double sample_rate_hz, double tempo_bpm,
                                   const char *bol_notation, size_t bol_len,
                                   int looping, ind_instrument_kind_t kind,
                                   const void *opt_config,
                                   ind_tala_renderer_t **out);
ind_err_t ind_tala_renderer_create_cstr(double sample_rate_hz, double tempo_bpm,
                                        const char *bol_notation, int looping,
                                        ind_instrument_kind_t kind,
                                        const void *opt_config,
                                        ind_tala_renderer_t **out);
ind_err_t ind_tala_renderer_clone(const ind_tala_renderer_t *src,
                                  ind_tala_renderer_t **out);
int ind_tala_renderer_equals(const ind_tala_renderer_t *a,
                             const ind_tala_renderer_t *b);
void ind_tala_renderer_destroy(ind_tala_renderer_t **renderer);

ind_err_t ind_tala_renderer_load_bols(ind_tala_renderer_t *renderer,
                                      const char *bol_notation, size_t bol_len);
ind_err_t ind_tala_renderer_load_bols_cstr(ind_tala_renderer_t *renderer,
                                           const char *bol_notation);
ind_err_t ind_tala_renderer_set_tempo_bpm(ind_tala_renderer_t *renderer,
                                          double tempo_bpm);
double ind_tala_renderer_tempo_bpm(const ind_tala_renderer_t *renderer);
double ind_tala_renderer_sample_rate_hz(const ind_tala_renderer_t *renderer);
uint64_t ind_tala_renderer_cycle_samples(const ind_tala_renderer_t *renderer);
const ind_bol_sequence_t *ind_tala_renderer_sequence(const ind_tala_renderer_t *renderer);
double ind_tala_renderer_max_pole_radius(const ind_tala_renderer_t *renderer);
ind_err_t ind_tala_renderer_reset(ind_tala_renderer_t *renderer);
ind_err_t ind_tala_renderer_process_sample(ind_tala_renderer_t *renderer, double *out);
ind_err_t ind_tala_renderer_render_block(ind_tala_renderer_t *renderer,
                                         double *output, size_t num_samples);

#ifdef __cplusplus
}
#endif

#endif /* CA_INDIAN_PERCUSSION_H */

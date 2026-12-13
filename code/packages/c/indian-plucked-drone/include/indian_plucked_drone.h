/*
 * indian_plucked_drone.h — IND02 Indian Plucked & Drone Instruments (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm, zero regex,
 * zero recursion) matching the Rust `indian-plucked-drone` (`IND02`) spec:
 * - Passive *Jawari* Curved Bridge & *Jiva* Thread (`ipd_jawari_t`)
 * - Continuous Fractional-Delay Waveguide (`ipd_plucked_string_t`)
 * - Sympathetic *Taraf* String Bank (`ipd_taraf_bank_t`, max 16 strings)
 * - Parallel Coupled-Form Modal Body Resonator (`ipd_modal_body_t`, max 32 modes)
 * - Tanpura (`ipd_tanpura_t`), Sitar (`ipd_sitar_t`), Sarod (`ipd_sarod_t`),
 *   Rudra/Saraswati Veena (`ipd_veena_t`), and Santoor (`ipd_santoor_t`)
 *
 * Security & Memory Contract:
 * - All constructors initialize `*out = NULL` first and clean up leak-free on
 *   any error (CWE-401).
 * - All `*_destroy(&ptr)` functions volatile-zero internal delay lines, string
 *   banks, modal states, and structs via `volatile unsigned char *`, free
 *   memory, and set `*ptr = NULL` idempotently (CWE-415 / CWE-416).
 * - All block and setter APIs validate pointers (CWE-476), counts/indices
 *   (CWE-119/125/787), enum domains, checked sizes (CWE-190/191), pointer
 *   non-overlap (`uintptr_t`), and finite inputs BEFORE mutating any DSP state
 *   or caller buffer (strict transactional atomicity).
 */
#ifndef CA_INDIAN_PLUCKED_DRONE_H
#define CA_INDIAN_PLUCKED_DRONE_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* IND02 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define IPD_MIN_SAMPLE_RATE_HZ   8000.0
#define IPD_MAX_SAMPLE_RATE_HZ   384000.0
#define IPD_MIN_STRING_FREQ_HZ   20.0
#define IPD_MAX_STRING_FREQ_HZ   12000.0
#define IPD_MAX_TARAF_STRINGS    ((size_t)16u)
#define IPD_MAX_STRINGS          ((size_t)32u)
#define IPD_MAX_BLOCK_SAMPLES    ((size_t)4096u)
#define IPD_MAX_MODES            ((size_t)32u)
#define IPD_MAX_DELAY_SAMPLES    ((size_t)20000u)
#define IPD_MAX_MEEND_CENTS      700.0
#define IPD_MAX_CONTROL_SECONDS  60.0
#define IPD_SUBNORMAL_THRESHOLD  1.0e-30

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    IPD_OK                    = 0,
    IPD_ERR_NON_FINITE_INPUT  = 1,
    IPD_ERR_OUT_OF_RANGE      = 2,
    IPD_ERR_ZERO_DIVISION     = 3,
    IPD_ERR_LIMIT_EXCEEDED    = 4,
    IPD_ERR_EMPTY_INPUT       = 5,
    IPD_ERR_LENGTH_MISMATCH   = 6,
    IPD_ERR_NON_FINITE_OUTPUT = 7,
    IPD_ERR_NULL_POINTER      = 8,
    IPD_ERR_ALLOC             = 9,
    IPD_ERR_CHECKED_OVERFLOW  = 10,
    IPD_ERR_OVERLAP           = 11
} ipd_error_t;

const char *ipd_error_str(ipd_error_t err);

/* ================================================================== */
/* Deterministic SplitMix64 PRNG                                      */
/* ================================================================== */

typedef struct {
    uint64_t state;
} ipd_splitmix64_t;

void ipd_splitmix64_init(ipd_splitmix64_t *rng, uint64_t seed);
uint64_t ipd_splitmix64_next_u64(ipd_splitmix64_t *rng);
double ipd_splitmix64_next_unit(ipd_splitmix64_t *rng);
double ipd_splitmix64_next_bipolar(ipd_splitmix64_t *rng);

/* ================================================================== */
/* Validation & FTZ / CWE-681 Numeric Hygiene Helpers                 */
/* ================================================================== */

ipd_error_t ipd_flush_denormal(double x, double *out);
ipd_error_t ipd_validate_finite(double value);
ipd_error_t ipd_validate_sample_rate(double sample_rate_hz);
ipd_error_t ipd_validate_frequency(double freq_hz, double sample_rate_hz);
ipd_error_t ipd_validate_unit_interval(double value, double *out);
ipd_error_t ipd_validate_range(double value, double min_val, double max_val, double *out);
ipd_error_t ipd_validate_positive_bounded(double value, double max_val, double *out);
ipd_error_t ipd_validate_bridge_admittance(double k, double *out);
ipd_error_t ipd_validate_meend_cents(double cents, double *out);
ipd_error_t ipd_validate_block_len(size_t len);
ipd_error_t ipd_validate_taraf_count(size_t count);
ipd_error_t ipd_validate_string_count(size_t count);
ipd_error_t ipd_validate_mode_count(size_t count);
ipd_error_t ipd_narrow_f32(double x, float *out);

/* ================================================================== */
/* 1. Passive Jawari Curved Bridge & Jiva Thread                      */
/* ================================================================== */

typedef struct {
    double curvature;
    double grazing_threshold;
    double jiva_thread;
    double brightness;
    double formant_sweep_depth;
} ipd_jawari_config_t;

typedef struct ipd_jawari ipd_jawari_t;

ipd_jawari_config_t ipd_jawari_default_config(void);
ipd_jawari_config_t ipd_jawari_tanpura_config(void);
ipd_jawari_config_t ipd_jawari_sitar_config(void);
ipd_jawari_config_t ipd_jawari_sarod_config(void);
ipd_jawari_config_t ipd_jawari_veena_config(void);

ipd_error_t ipd_jawari_validate_config(const ipd_jawari_config_t *cfg,
                                       ipd_jawari_config_t *out);

ipd_error_t ipd_jawari_create(const ipd_jawari_config_t *cfg, ipd_jawari_t **out);
ipd_error_t ipd_jawari_clone(const ipd_jawari_t *src, ipd_jawari_t **out);
int ipd_jawari_equals(const ipd_jawari_t *a, const ipd_jawari_t *b);
void ipd_jawari_destroy(ipd_jawari_t **bridge);

ipd_error_t ipd_jawari_get_config(const ipd_jawari_t *bridge, ipd_jawari_config_t *out);
ipd_error_t ipd_jawari_set_config(ipd_jawari_t *bridge, const ipd_jawari_config_t *cfg);
ipd_error_t ipd_jawari_reset(ipd_jawari_t *bridge);

double ipd_jawari_effective_reflection_gain(const ipd_jawari_t *bridge, double incoming);
ipd_error_t ipd_jawari_reflect(ipd_jawari_t *bridge, double incoming,
                               double *reflected_out, double *bridge_out);
double ipd_jawari_envelope(const ipd_jawari_t *bridge);
double ipd_jawari_nominal_group_delay_samples(const ipd_jawari_t *bridge);

/* ================================================================== */
/* 2. Continuous Fractional-Delay Plucked Waveguide                   */
/* ================================================================== */

typedef struct {
    double freq_hz;
    double decay;
    double damping;
    double pluck_pos;
    double bend_smoothing_seconds;
    int has_jawari;
    ipd_jawari_config_t jawari;
} ipd_string_params_t;

typedef struct ipd_plucked_string ipd_plucked_string_t;

ipd_string_params_t ipd_string_params_melody(double freq_hz);

ipd_error_t ipd_plucked_string_create(double sample_rate_hz,
                                      const ipd_string_params_t *params,
                                      uint64_t seed,
                                      ipd_plucked_string_t **out);
ipd_error_t ipd_plucked_string_clone(const ipd_plucked_string_t *src,
                                     ipd_plucked_string_t **out);
void ipd_plucked_string_destroy(ipd_plucked_string_t **s);

double ipd_plucked_string_sample_rate_hz(const ipd_plucked_string_t *s);
double ipd_plucked_string_base_freq_hz(const ipd_plucked_string_t *s);
double ipd_plucked_string_effective_freq_hz(const ipd_plucked_string_t *s);
double ipd_plucked_string_current_delay_samples(const ipd_plucked_string_t *s);
double ipd_plucked_string_current_bend_cents(const ipd_plucked_string_t *s);

ipd_error_t ipd_plucked_string_set_pitch_bend_cents_bounded(ipd_plucked_string_t *s,
                                                            double cents,
                                                            double min_cents,
                                                            double max_cents);
ipd_error_t ipd_plucked_string_set_pitch_bend_immediate_bounded(ipd_plucked_string_t *s,
                                                                double cents,
                                                                double min_cents,
                                                                double max_cents);
ipd_error_t ipd_plucked_string_set_target_frequency(ipd_plucked_string_t *s,
                                                    double freq_hz,
                                                    double glide_seconds);
ipd_error_t ipd_plucked_string_set_decay_and_damping(ipd_plucked_string_t *s,
                                                     double decay,
                                                     double damping);

ipd_jawari_t *ipd_plucked_string_jawari_mut(ipd_plucked_string_t *s);
const ipd_jawari_t *ipd_plucked_string_jawari(const ipd_plucked_string_t *s);

ipd_error_t ipd_plucked_string_pluck(ipd_plucked_string_t *s,
                                     double velocity,
                                     int has_pluck_pos,
                                     double pluck_pos_override,
                                     int has_brightness,
                                     double brightness_override);
ipd_error_t ipd_plucked_string_inject_transient(ipd_plucked_string_t *s, double impulse);
ipd_error_t ipd_plucked_string_reset(ipd_plucked_string_t *s);
double ipd_plucked_string_energy(const ipd_plucked_string_t *s);

ipd_error_t ipd_plucked_string_tick_with_excitation(ipd_plucked_string_t *s,
                                                    double external_input,
                                                    double *bridge_out,
                                                    double *audio_out);
double ipd_plucked_string_process_sample(ipd_plucked_string_t *s);
ipd_error_t ipd_plucked_string_render_block(ipd_plucked_string_t *s,
                                            double *output,
                                            size_t len);

/* ================================================================== */
/* 3. Sympathetic Taraf String Bank                                   */
/* ================================================================== */

typedef struct {
    const double *frequencies_hz;
    size_t num_frequencies;
    double bridge_admittance;
    double decay;
    double damping;
    double output_gain;
} ipd_taraf_config_t;

typedef struct ipd_taraf_bank ipd_taraf_bank_t;

ipd_taraf_config_t ipd_taraf_default_config(void);
ipd_error_t ipd_taraf_sitar_yaman_11_config(double sa_hz,
                                            double *freq_buf,
                                            size_t freq_cap,
                                            ipd_taraf_config_t *out);
ipd_error_t ipd_taraf_sitar_bhairav_13_config(double sa_hz,
                                              double *freq_buf,
                                              size_t freq_cap,
                                              ipd_taraf_config_t *out);
ipd_error_t ipd_taraf_sarod_15_config(double sa_hz,
                                        double *freq_buf,
                                        size_t freq_cap,
                                        ipd_taraf_config_t *out);

ipd_error_t ipd_taraf_bank_create(double sample_rate_hz,
                                  const ipd_taraf_config_t *cfg,
                                  uint64_t seed,
                                  ipd_taraf_bank_t **out);
ipd_error_t ipd_taraf_bank_clone(const ipd_taraf_bank_t *src, ipd_taraf_bank_t **out);
void ipd_taraf_bank_destroy(ipd_taraf_bank_t **bank);

size_t ipd_taraf_bank_len(const ipd_taraf_bank_t *bank);
int ipd_taraf_bank_is_empty(const ipd_taraf_bank_t *bank);
double ipd_taraf_bank_bridge_admittance(const ipd_taraf_bank_t *bank);
ipd_error_t ipd_taraf_bank_set_bridge_admittance(ipd_taraf_bank_t *bank, double k);
ipd_error_t ipd_taraf_bank_pluck_string(ipd_taraf_bank_t *bank, size_t index, double velocity);
ipd_error_t ipd_taraf_bank_reset(ipd_taraf_bank_t *bank);
ipd_error_t ipd_taraf_bank_string_energy(const ipd_taraf_bank_t *bank, size_t index, double *out);
ipd_error_t ipd_taraf_bank_delay_line_energy(const ipd_taraf_bank_t *bank, size_t index, double *out);

double ipd_taraf_bank_process_sample(ipd_taraf_bank_t *bank, double bridge_velocity);
ipd_error_t ipd_taraf_bank_render_block(ipd_taraf_bank_t *bank,
                                        const double *bridge_velocities,
                                        double *output,
                                        size_t len);

/* ================================================================== */
/* 4. Modal Body Resonator                                            */
/* ================================================================== */

typedef enum {
    IPD_VEENA_RUDRA     = 0,
    IPD_VEENA_SARASWATI = 1
} ipd_veena_variant_t;

typedef struct {
    double freq_hz;
    double decay_radius;
    double gain;
} ipd_modal_spec_t;

typedef struct ipd_modal_body ipd_modal_body_t;

ipd_error_t ipd_modal_body_create(double sample_rate_hz,
                                  const ipd_modal_spec_t *specs,
                                  size_t num_modes,
                                  double dry_mix,
                                  double wet_mix,
                                  ipd_modal_body_t **out);
ipd_error_t ipd_modal_body_tanpura_tumbi(double sample_rate_hz,
                                         double wet_mix,
                                         ipd_modal_body_t **out);
ipd_error_t ipd_modal_body_sitar_tumba(double sample_rate_hz,
                                       double wet_mix,
                                       ipd_modal_body_t **out);
ipd_error_t ipd_modal_body_sarod_chamra(double sample_rate_hz,
                                        double wet_mix,
                                        ipd_modal_body_t **out);
ipd_error_t ipd_modal_body_veena_tumbi(double sample_rate_hz,
                                       ipd_veena_variant_t variant,
                                       double wet_mix,
                                       ipd_modal_body_t **out);
ipd_error_t ipd_modal_body_santoor_box(double sample_rate_hz,
                                       double wet_mix,
                                       ipd_modal_body_t **out);
ipd_error_t ipd_modal_body_clone(const ipd_modal_body_t *src, ipd_modal_body_t **out);
void ipd_modal_body_destroy(ipd_modal_body_t **body);

size_t ipd_modal_body_mode_count(const ipd_modal_body_t *body);
ipd_error_t ipd_modal_body_reset(ipd_modal_body_t *body);
double ipd_modal_body_process_sample(ipd_modal_body_t *body, double input);

/* ================================================================== */
/* 5. Tanpura Drone Synthesizer                                       */
/* ================================================================== */

typedef enum {
    IPD_TANPURA_PA_SA_SA_SA            = 0,
    IPD_TANPURA_MA_SA_SA_SA            = 1,
    IPD_TANPURA_NI_SA_SA_SA            = 2,
    IPD_TANPURA_FIVE_STRING_PA_SA_SA_SA = 3,
    IPD_TANPURA_CUSTOM                 = 4
} ipd_tanpura_tuning_t;

typedef struct {
    double sa_hz;
    ipd_tanpura_tuning_t tuning;
    const double *custom_freqs_hz;
    size_t num_custom_freqs;
    double pluck_interval_seconds;
    double pluck_velocity;
    ipd_jawari_config_t jawari;
    double body_resonance;
    uint64_t seed;
} ipd_tanpura_config_t;

typedef struct ipd_tanpura ipd_tanpura_t;

ipd_tanpura_config_t ipd_tanpura_default_config(double sa_hz, ipd_tanpura_tuning_t tuning);
ipd_error_t ipd_tanpura_create(double sample_rate_hz,
                               const ipd_tanpura_config_t *cfg,
                               ipd_tanpura_t **out);
ipd_error_t ipd_tanpura_clone(const ipd_tanpura_t *src, ipd_tanpura_t **out);
void ipd_tanpura_destroy(ipd_tanpura_t **synth);

size_t ipd_tanpura_string_count(const ipd_tanpura_t *synth);
size_t ipd_tanpura_next_string_index(const ipd_tanpura_t *synth);
ipd_error_t ipd_tanpura_set_auto_cycle(ipd_tanpura_t *synth, int enabled);
ipd_error_t ipd_tanpura_trigger_next_pluck(ipd_tanpura_t *synth, size_t *index_out);
double ipd_tanpura_total_string_energy(const ipd_tanpura_t *synth);
ipd_error_t ipd_tanpura_reset(ipd_tanpura_t *synth);
double ipd_tanpura_process_sample(ipd_tanpura_t *synth);
ipd_error_t ipd_tanpura_render_block(ipd_tanpura_t *synth, double *output, size_t len);
double ipd_tanpura_sample_rate_hz(const ipd_tanpura_t *synth);

/* ================================================================== */
/* 6. Sitar Synthesizer                                               */
/* ================================================================== */

typedef struct {
    double sa_hz;
    double baj_freq_hz;
    const double *chikari_freqs_hz;
    size_t num_chikari;
    ipd_taraf_config_t taraf;
    ipd_jawari_config_t jawari;
    double body_resonance;
    uint64_t seed;
} ipd_sitar_config_t;

typedef struct ipd_sitar ipd_sitar_t;

ipd_sitar_config_t ipd_sitar_default_config(void);
ipd_error_t ipd_sitar_create(double sample_rate_hz,
                             const ipd_sitar_config_t *cfg,
                             ipd_sitar_t **out);
ipd_error_t ipd_sitar_create_yaman_11(double sample_rate_hz, double sa_hz, ipd_sitar_t **out);
ipd_error_t ipd_sitar_create_bhairav_13(double sample_rate_hz, double sa_hz, ipd_sitar_t **out);
ipd_error_t ipd_sitar_clone(const ipd_sitar_t *src, ipd_sitar_t **out);
void ipd_sitar_destroy(ipd_sitar_t **synth);

ipd_error_t ipd_sitar_pluck_baj(ipd_sitar_t *synth,
                                double freq_hz,
                                double velocity,
                                double pluck_pos);
ipd_error_t ipd_sitar_set_meend_cents(ipd_sitar_t *synth, double cents);
ipd_error_t ipd_sitar_strum_chikari(ipd_sitar_t *synth, double velocity);
ipd_error_t ipd_sitar_pluck_chikari(ipd_sitar_t *synth, size_t index, double velocity);

double ipd_sitar_baj_effective_freq_hz(const ipd_sitar_t *synth);
double ipd_sitar_baj_delay_samples(const ipd_sitar_t *synth);
size_t ipd_sitar_total_strings(const ipd_sitar_t *synth);
const ipd_taraf_bank_t *ipd_sitar_taraf(const ipd_sitar_t *synth);
ipd_taraf_bank_t *ipd_sitar_taraf_mut(ipd_sitar_t *synth);

ipd_error_t ipd_sitar_reset(ipd_sitar_t *synth);
double ipd_sitar_process_sample(ipd_sitar_t *synth);
ipd_error_t ipd_sitar_render_block(ipd_sitar_t *synth, double *output, size_t len);
ipd_error_t ipd_sitar_render_block_with_meend(ipd_sitar_t *synth,
                                              const double *meend_cents_curve,
                                              double *output,
                                              size_t len);
double ipd_sitar_sample_rate_hz(const ipd_sitar_t *synth);

/* ================================================================== */
/* 7. Sarod Synthesizer                                               */
/* ================================================================== */

typedef struct {
    double sa_hz;
    double baj_freq_hz;
    const double *chikari_freqs_hz;
    size_t num_chikari;
    ipd_taraf_config_t taraf;
    ipd_jawari_config_t jawari;
    double java_crispness;
    double body_resonance;
    uint64_t seed;
} ipd_sarod_config_t;

typedef struct ipd_sarod ipd_sarod_t;

ipd_sarod_config_t ipd_sarod_default_config(void);
ipd_error_t ipd_sarod_create(double sample_rate_hz,
                             const ipd_sarod_config_t *cfg,
                             ipd_sarod_t **out);
ipd_error_t ipd_sarod_create_default(double sample_rate_hz, double sa_hz, ipd_sarod_t **out);
ipd_error_t ipd_sarod_clone(const ipd_sarod_t *src, ipd_sarod_t **out);
void ipd_sarod_destroy(ipd_sarod_t **synth);

ipd_error_t ipd_sarod_pluck_baj(ipd_sarod_t *synth,
                                double freq_hz,
                                double velocity,
                                double glide_seconds);
ipd_error_t ipd_sarod_glide_to(ipd_sarod_t *synth, double freq_hz, double glide_seconds);
ipd_error_t ipd_sarod_set_meend_cents(ipd_sarod_t *synth, double cents);
ipd_error_t ipd_sarod_strum_chikari(ipd_sarod_t *synth, double velocity);

double ipd_sarod_baj_effective_freq_hz(const ipd_sarod_t *synth);
const ipd_taraf_bank_t *ipd_sarod_taraf(const ipd_sarod_t *synth);
ipd_taraf_bank_t *ipd_sarod_taraf_mut(ipd_sarod_t *synth);

ipd_error_t ipd_sarod_reset(ipd_sarod_t *synth);
double ipd_sarod_process_sample(ipd_sarod_t *synth);
ipd_error_t ipd_sarod_render_block(ipd_sarod_t *synth, double *output, size_t len);
double ipd_sarod_sample_rate_hz(const ipd_sarod_t *synth);

/* ================================================================== */
/* 8. Rudra / Saraswati Veena Synthesizer                             */
/* ================================================================== */

typedef struct {
    ipd_veena_variant_t variant;
    double sa_hz;
    double melody_freq_hz;
    const double *tala_freqs_hz;
    size_t num_tala;
    ipd_jawari_config_t jawari;
    double gamaka_rate_hz;
    double gamaka_depth_cents;
    double body_resonance;
    uint64_t seed;
} ipd_veena_config_t;

typedef struct ipd_veena ipd_veena_t;

ipd_veena_config_t ipd_veena_default_config(ipd_veena_variant_t variant, double sa_hz);
ipd_error_t ipd_veena_create(double sample_rate_hz,
                             const ipd_veena_config_t *cfg,
                             ipd_veena_t **out);
ipd_error_t ipd_veena_create_default(double sample_rate_hz,
                                     ipd_veena_variant_t variant,
                                     double sa_hz,
                                     ipd_veena_t **out);
ipd_error_t ipd_veena_clone(const ipd_veena_t *src, ipd_veena_t **out);
void ipd_veena_destroy(ipd_veena_t **synth);

ipd_veena_variant_t ipd_veena_variant(const ipd_veena_t *synth);
ipd_error_t ipd_veena_set_gamaka(ipd_veena_t *synth, double rate_hz, double depth_cents);
ipd_error_t ipd_veena_set_base_deflection_cents(ipd_veena_t *synth, double cents);
ipd_error_t ipd_veena_pluck_melody(ipd_veena_t *synth, double freq_hz, double velocity);
ipd_error_t ipd_veena_strum_tala(ipd_veena_t *synth, double velocity);

double ipd_veena_effective_melody_freq_hz(const ipd_veena_t *synth);
size_t ipd_veena_body_mode_count(const ipd_veena_t *synth);

ipd_error_t ipd_veena_reset(ipd_veena_t *synth);
double ipd_veena_process_sample(ipd_veena_t *synth);
ipd_error_t ipd_veena_render_block(ipd_veena_t *synth, double *output, size_t len);
double ipd_veena_sample_rate_hz(const ipd_veena_t *synth);

/* ================================================================== */
/* 9. Santoor Hammered Box-Zither Synthesizer                         */
/* ================================================================== */

typedef struct {
    double freq_hz;
    size_t strings_in_course;
    double detune_cents;
} ipd_santoor_course_t;

typedef struct {
    const ipd_santoor_course_t *courses;
    size_t num_courses;
    double dual_strike_delay_seconds;
    double dual_strike_ratio;
    double body_resonance;
    uint64_t seed;
} ipd_santoor_config_t;

typedef struct ipd_santoor ipd_santoor_t;

ipd_santoor_config_t ipd_santoor_default_config(void);
ipd_error_t ipd_santoor_create(double sample_rate_hz,
                               const ipd_santoor_config_t *cfg,
                               ipd_santoor_t **out);
ipd_error_t ipd_santoor_create_standard_10(double sample_rate_hz,
                                           double sa_hz,
                                           ipd_santoor_t **out);
ipd_error_t ipd_santoor_clone(const ipd_santoor_t *src, ipd_santoor_t **out);
void ipd_santoor_destroy(ipd_santoor_t **synth);

size_t ipd_santoor_course_count(const ipd_santoor_t *synth);
size_t ipd_santoor_total_strings(const ipd_santoor_t *synth);
ipd_error_t ipd_santoor_strike_course(ipd_santoor_t *synth,
                                      size_t course_index,
                                      double velocity);

ipd_error_t ipd_santoor_reset(ipd_santoor_t *synth);
double ipd_santoor_process_sample(ipd_santoor_t *synth);
ipd_error_t ipd_santoor_render_block(ipd_santoor_t *synth, double *output, size_t len);
double ipd_santoor_sample_rate_hz(const ipd_santoor_t *synth);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* CA_INDIAN_PLUCKED_DRONE_H */

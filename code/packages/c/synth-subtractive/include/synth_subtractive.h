/*
 * synth_subtractive.h — SYN01 Polyphonic Subtractive Synthesizer (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `synth-subtractive` (`SYN01`) specification and warrant:
 * - Band-limited PolyBLEP / PolyBLAMP Oscillators with PWM and stereo unison
 *   up to `SYN_MAX_UNISON` (8) (`syn_osc_t`)
 * - Resonant Zero-Delay-Feedback State Variable Filter (`syn_svf_t`) with
 *   proved Lyapunov zero-input energy decay
 * - 24 dB/oct 4-Pole ZDF Nonlinear Ladder Filter (`syn_ladder_t`) with
 *   sector-bounded tanh saturation
 * - Sample-accurate ADSR Envelope (`syn_adsr_t`) and deterministic SplitMix64
 *   LFO (`syn_lfo_t`)
 * - Deterministic Polyphonic Voice Allocator (`syn_voice_alloc_t`, up to
 *   `SYN_MAX_VOICES` = 64) with MPE per-channel expression
 * - Polyphonic Subtractive Synthesizer (`syn_synth_t`) with transactional
 *   stereo `syn_synth_render_block`
 *
 * Security & Memory Contract (Family-1..4 Zero-CVE):
 * - CWE-20: Finite validation, explicit enum domain checks, bounds checked
 *   prior to FTZ (`1.0e-30`), `-0.0` / `-0.0f` canonicalized to `+0.0`.
 * - CWE-119/125/476/787: NULL pointers, capacities, counts, and byte-range
 *   buffer overlaps (`uintptr_t`) validated BEFORE any element scan.
 * - CWE-190/369/681: Checked `size_t` sizing, zero-divisor guards, safe
 *   `double -> float` narrowing (`<= FLT_MAX`).
 * - CWE-400/674/835: Bounded allocations, strictly iterative execution, heap-
 *   allocated voice banks keeping stack frames well under 16 KiB.
 * - CWE-401/415/416/908: `memset` zero-init in all `*_default_config()`,
 *   field-by-field structural equality (no `memcmp` over padding), leak-free
 *   error cleanup, volatile zero-on-destroy with idempotent `*ptr = NULL`.
 */
#ifndef CA_SYNTH_SUBTRACTIVE_H
#define CA_SYNTH_SUBTRACTIVE_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* SYN01 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define SYN_MIN_SAMPLE_RATE_HZ       1.0
#define SYN_MAX_SAMPLE_RATE_HZ       384000.0
#define SYN_MAX_BLOCK_FRAMES         ((size_t)65536u)
#define SYN_MAX_UNISON               ((size_t)8u)
#define SYN_MAX_VOICES               ((size_t)64u)
#define SYN_MIN_OSC_FREQ_HZ          0.01
#define SYN_OSC_NYQUIST_RATIO        0.495
#define SYN_MIN_DUTY_CYCLE           0.05
#define SYN_MAX_DUTY_CYCLE           0.95
#define SYN_MAX_DETUNE_CENTS         1200.0
#define SYN_MIN_CUTOFF_HZ            20.0
#define SYN_FILTER_NYQUIST_RATIO     0.45
#define SYN_MAX_SVF_RESONANCE        0.995
#define SYN_MAX_LADDER_RESONANCE     0.99
#define SYN_MIN_FILTER_DRIVE         0.1
#define SYN_MAX_FILTER_DRIVE         10.0
#define SYN_MAX_ADSR_SECONDS         60.0
#define SYN_MAX_LFO_RATE_HZ          100.0
#define SYN_MAX_PITCH_BEND_SEMITONES 96.0
#define SYN_MAX_OSC_DETUNE_SEMITONES 24.0
#define SYN_MAX_ENV_DEPTH_OCTAVES    8.0
#define SYN_MAX_MASTER_GAIN          2.0
#define SYN_MAX_MIDI_CHANNEL         ((uint8_t)15u)
#define SYN_MAX_MIDI_NOTE            ((uint8_t)127u)
#define SYN_SUBNORMAL_THRESHOLD      1.0e-30

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    SYN_OK = 0,
    SYN_ERR_NON_FINITE_INPUT  = 1,
    SYN_ERR_OUT_OF_RANGE      = 2,
    SYN_ERR_ZERO_DIVISION     = 3,
    SYN_ERR_ZERO_DIMENSION    = 4,
    SYN_ERR_LIMIT_EXCEEDED    = 5,
    SYN_ERR_CHECKED_OVERFLOW  = 6,
    SYN_ERR_SHAPE_MISMATCH    = 7,
    SYN_ERR_NON_FINITE_OUTPUT = 8,
    SYN_ERR_NULL_POINTER      = 9,
    SYN_ERR_ALIASING          = 10,
    SYN_ERR_ALLOC             = 11
} syn_error_t;

const char *syn_error_str(syn_error_t err);

/* ================================================================== */
/* Validation, FTZ & Narrowing Helpers                                */
/* ================================================================== */

syn_error_t syn_flush_denormal(double x, double *out);
syn_error_t syn_validate_finite(double value);
syn_error_t syn_validate_range(double value, double min_val, double max_val);
syn_error_t syn_validate_positive_nonzero(double value, double min_val, double max_val);
syn_error_t syn_validate_sample_rate(double sample_rate_hz);
syn_error_t syn_validate_block_frames(size_t frames);
syn_error_t syn_validate_unison(size_t unison);
syn_error_t syn_validate_voices(size_t voices);
syn_error_t syn_validate_osc_frequency(double freq_hz, double sample_rate_hz);
syn_error_t syn_validate_filter_cutoff(double cutoff_hz, double sample_rate_hz);
syn_error_t syn_validate_unit(double value);
syn_error_t syn_validate_midi_channel(uint8_t channel);
syn_error_t syn_validate_midi_note(uint8_t note);
syn_error_t syn_narrow_f32(double x, float *out);

/* ================================================================== */
/* Deterministic SplitMix64 PRNG                                      */
/* ================================================================== */

typedef struct {
    uint64_t state;
} syn_splitmix64_t;

void syn_splitmix64_init(syn_splitmix64_t *rng, uint64_t seed);
uint64_t syn_splitmix64_next_u64(syn_splitmix64_t *rng);
double syn_splitmix64_next_unit(syn_splitmix64_t *rng);
double syn_splitmix64_next_bipolar(syn_splitmix64_t *rng);

/* ================================================================== */
/* 1. PolyBLEP / PolyBLAMP Unison Oscillator                          */
/* ================================================================== */

typedef enum {
    SYN_OSC_SAW      = 0,
    SYN_OSC_SQUARE   = 1,
    SYN_OSC_TRIANGLE = 2,
    SYN_OSC_SINE     = 3,
    SYN_OSC_SUB_OSC  = 4,
    SYN_OSC_NOISE    = 5
} syn_osc_waveform_t;

typedef struct {
    syn_osc_waveform_t waveform;
    double freq_hz;
    double duty_cycle;
    size_t unison_voices;
    double detune_cents;
    double stereo_spread;
    uint64_t seed;
} syn_osc_config_t;

typedef struct syn_osc syn_osc_t;

syn_osc_config_t syn_osc_default_config(void);
syn_error_t syn_osc_create(double sample_rate_hz, const syn_osc_config_t *config,
                           syn_osc_t **out);
syn_error_t syn_osc_clone(const syn_osc_t *src, syn_osc_t **out);
int syn_osc_equals(const syn_osc_t *a, const syn_osc_t *b);
void syn_osc_destroy(syn_osc_t **osc);

void syn_osc_reset(syn_osc_t *osc);
double syn_osc_sample_rate_hz(const syn_osc_t *osc);
syn_error_t syn_osc_get_config(const syn_osc_t *osc, syn_osc_config_t *out);
syn_error_t syn_osc_set_frequency(syn_osc_t *osc, double freq_hz);
syn_error_t syn_osc_set_duty_cycle(syn_osc_t *osc, double duty_cycle);
syn_error_t syn_osc_set_waveform(syn_osc_t *osc, syn_osc_waveform_t waveform);
syn_error_t syn_osc_set_unison(syn_osc_t *osc, size_t unison_voices,
                               double detune_cents, double stereo_spread);

syn_error_t syn_osc_next_stereo_sample(syn_osc_t *osc, double *out_left, double *out_right);
syn_error_t syn_osc_next_sample(syn_osc_t *osc, double *out_sample);
syn_error_t syn_osc_process_block(syn_osc_t *osc, double *out, size_t frames);
syn_error_t syn_osc_render_stereo_block(syn_osc_t *osc, double *left, double *right,
                                        size_t frames);

/* ================================================================== */
/* 2. Resonant ZDF SVF & 24 dB/oct 4-Pole ZDF Ladder Filters          */
/* ================================================================== */

typedef enum {
    SYN_FILTER_LOWPASS  = 0,
    SYN_FILTER_HIGHPASS = 1,
    SYN_FILTER_BANDPASS = 2,
    SYN_FILTER_NOTCH    = 3
} syn_filter_mode_t;

typedef struct {
    syn_filter_mode_t mode;
    double cutoff_hz;
    double resonance;
    double drive;
} syn_svf_config_t;

typedef struct syn_svf syn_svf_t;

syn_svf_config_t syn_svf_default_config(void);
syn_error_t syn_svf_create(double sample_rate_hz, const syn_svf_config_t *config,
                           syn_svf_t **out);
syn_error_t syn_svf_clone(const syn_svf_t *src, syn_svf_t **out);
int syn_svf_equals(const syn_svf_t *a, const syn_svf_t *b);
void syn_svf_destroy(syn_svf_t **svf);

void syn_svf_reset(syn_svf_t *svf);
double syn_svf_sample_rate_hz(const syn_svf_t *svf);
double syn_svf_g_coeff(const syn_svf_t *svf);
double syn_svf_total_energy_sq(const syn_svf_t *svf);
syn_error_t syn_svf_get_config(const syn_svf_t *svf, syn_svf_config_t *out);
syn_error_t syn_svf_set_params(syn_svf_t *svf, double cutoff_hz, double resonance,
                               double drive);
syn_error_t syn_svf_set_cutoff(syn_svf_t *svf, double cutoff_hz);
syn_error_t syn_svf_set_mode(syn_svf_t *svf, syn_filter_mode_t mode);
syn_error_t syn_svf_process_sample(syn_svf_t *svf, double x, double *out);
syn_error_t syn_svf_process_block(syn_svf_t *svf, const double *input, double *output,
                                  size_t frames);
syn_error_t syn_svf_process_block_in_place(syn_svf_t *svf, double *buf, size_t frames);

typedef struct {
    syn_filter_mode_t mode;
    double cutoff_hz;
    double resonance;
    double drive;
} syn_ladder_config_t;

typedef struct syn_ladder syn_ladder_t;

syn_ladder_config_t syn_ladder_default_config(void);
syn_error_t syn_ladder_create(double sample_rate_hz, const syn_ladder_config_t *config,
                              syn_ladder_t **out);
syn_error_t syn_ladder_clone(const syn_ladder_t *src, syn_ladder_t **out);
int syn_ladder_equals(const syn_ladder_t *a, const syn_ladder_t *b);
void syn_ladder_destroy(syn_ladder_t **ladder);

void syn_ladder_reset(syn_ladder_t *ladder);
double syn_ladder_sample_rate_hz(const syn_ladder_t *ladder);
double syn_ladder_g_coeff(const syn_ladder_t *ladder);
double syn_ladder_total_energy_sq(const syn_ladder_t *ladder);
syn_error_t syn_ladder_get_config(const syn_ladder_t *ladder, syn_ladder_config_t *out);
syn_error_t syn_ladder_set_params(syn_ladder_t *ladder, double cutoff_hz, double resonance,
                                  double drive);
syn_error_t syn_ladder_set_cutoff(syn_ladder_t *ladder, double cutoff_hz);
syn_error_t syn_ladder_set_mode(syn_ladder_t *ladder, syn_filter_mode_t mode);
syn_error_t syn_ladder_process_sample(syn_ladder_t *ladder, double x, double *out);
syn_error_t syn_ladder_process_block(syn_ladder_t *ladder, const double *input,
                                     double *output, size_t frames);
syn_error_t syn_ladder_process_block_in_place(syn_ladder_t *ladder, double *buf,
                                              size_t frames);

/* ================================================================== */
/* 3. Per-Voice ADSR Envelope & Deterministic LFO                     */
/* ================================================================== */

typedef struct {
    double attack_seconds;
    double decay_seconds;
    double sustain_level;
    double release_seconds;
} syn_adsr_config_t;

typedef enum {
    SYN_ADSR_IDLE    = 0,
    SYN_ADSR_ATTACK  = 1,
    SYN_ADSR_DECAY   = 2,
    SYN_ADSR_SUSTAIN = 3,
    SYN_ADSR_RELEASE = 4
} syn_adsr_stage_t;

typedef struct syn_adsr syn_adsr_t;

syn_adsr_config_t syn_adsr_default_config(void);
syn_error_t syn_adsr_create(double sample_rate_hz, const syn_adsr_config_t *config,
                            syn_adsr_t **out);
syn_error_t syn_adsr_clone(const syn_adsr_t *src, syn_adsr_t **out);
int syn_adsr_equals(const syn_adsr_t *a, const syn_adsr_t *b);
void syn_adsr_destroy(syn_adsr_t **env);

syn_error_t syn_adsr_set_config(syn_adsr_t *env, const syn_adsr_config_t *config);
void syn_adsr_trigger(syn_adsr_t *env, int reset_level);
void syn_adsr_release(syn_adsr_t *env);
void syn_adsr_reset(syn_adsr_t *env);
syn_adsr_stage_t syn_adsr_stage(const syn_adsr_t *env);
int syn_adsr_is_idle(const syn_adsr_t *env);
double syn_adsr_level(const syn_adsr_t *env);
double syn_adsr_next_sample(syn_adsr_t *env);

typedef enum {
    SYN_LFO_SINE            = 0,
    SYN_LFO_TRIANGLE        = 1,
    SYN_LFO_SAW             = 2,
    SYN_LFO_SQUARE          = 3,
    SYN_LFO_SAMPLE_AND_HOLD = 4
} syn_lfo_waveform_t;

typedef struct {
    syn_lfo_waveform_t waveform;
    double rate_hz;
    int bipolar;
    uint64_t seed;
} syn_lfo_config_t;

typedef struct syn_lfo syn_lfo_t;

syn_lfo_config_t syn_lfo_default_config(void);
syn_error_t syn_lfo_create(double sample_rate_hz, const syn_lfo_config_t *config,
                           syn_lfo_t **out);
syn_error_t syn_lfo_clone(const syn_lfo_t *src, syn_lfo_t **out);
int syn_lfo_equals(const syn_lfo_t *a, const syn_lfo_t *b);
void syn_lfo_destroy(syn_lfo_t **lfo);

void syn_lfo_reset(syn_lfo_t *lfo);
syn_error_t syn_lfo_set_config(syn_lfo_t *lfo, const syn_lfo_config_t *config);
double syn_lfo_next_sample(syn_lfo_t *lfo);

/* ================================================================== */
/* 4. Polyphonic Voice Allocator & MPE Expression                     */
/* ================================================================== */

typedef enum {
    SYN_STEAL_OLDEST   = 0,
    SYN_STEAL_QUIETEST = 1,
    SYN_STEAL_LOWEST   = 2,
    SYN_STEAL_HIGHEST  = 3
} syn_steal_policy_t;

typedef struct {
    int active;
    int held;
    uint8_t channel;
    uint8_t note;
    double velocity;
    double aftertouch;
    double cc74;
    double pitch_bend_semitones;
    double amp_level;
    uint64_t age;
} syn_voice_slot_t;

typedef struct syn_voice_alloc syn_voice_alloc_t;

syn_error_t syn_voice_alloc_create(size_t max_voices, syn_steal_policy_t steal_policy,
                                   syn_voice_alloc_t **out);
syn_error_t syn_voice_alloc_clone(const syn_voice_alloc_t *src, syn_voice_alloc_t **out);
void syn_voice_alloc_destroy(syn_voice_alloc_t **alloc);

size_t syn_voice_alloc_max_voices(const syn_voice_alloc_t *alloc);
syn_steal_policy_t syn_voice_alloc_steal_policy(const syn_voice_alloc_t *alloc);
syn_error_t syn_voice_alloc_set_steal_policy(syn_voice_alloc_t *alloc,
                                             syn_steal_policy_t policy);
size_t syn_voice_alloc_active_count(const syn_voice_alloc_t *alloc);
syn_error_t syn_voice_alloc_slot_at(const syn_voice_alloc_t *alloc, size_t slot_idx,
                                    syn_voice_slot_t *out_slot);
void syn_voice_alloc_reset(syn_voice_alloc_t *alloc);

syn_error_t syn_voice_alloc_allocate(syn_voice_alloc_t *alloc, uint8_t channel,
                                     uint8_t note, double velocity,
                                     size_t *out_slot_idx, int *out_was_stolen);
syn_error_t syn_voice_alloc_release(syn_voice_alloc_t *alloc, uint8_t channel,
                                    uint8_t note, size_t *out_slots, size_t out_cap,
                                    size_t *out_count);
syn_error_t syn_voice_alloc_release_all(syn_voice_alloc_t *alloc, size_t *out_slots,
                                        size_t out_cap, size_t *out_count);
syn_error_t syn_voice_alloc_set_amp_level(syn_voice_alloc_t *alloc, size_t slot,
                                          double level);
void syn_voice_alloc_mark_idle(syn_voice_alloc_t *alloc, size_t slot);
syn_error_t syn_voice_alloc_set_channel_pitch_bend(syn_voice_alloc_t *alloc,
                                                   uint8_t channel, double semitones);
syn_error_t syn_voice_alloc_set_channel_aftertouch(syn_voice_alloc_t *alloc,
                                                   uint8_t channel, double value);
syn_error_t syn_voice_alloc_set_note_aftertouch(syn_voice_alloc_t *alloc,
                                                uint8_t channel, uint8_t note,
                                                double value);
syn_error_t syn_voice_alloc_set_channel_cc74(syn_voice_alloc_t *alloc, uint8_t channel,
                                             double value);

/* ================================================================== */
/* 5. Complete Polyphonic Subtractive Synthesizer                     */
/* ================================================================== */

typedef enum {
    SYN_FILTER_KIND_ZDF_SVF = 0,
    SYN_FILTER_KIND_LADDER  = 1
} syn_filter_kind_t;

typedef struct {
    size_t max_voices;
    syn_steal_policy_t steal_policy;
    syn_osc_waveform_t osc1_waveform;
    double osc1_duty_cycle;
    double osc1_level;
    syn_osc_waveform_t osc2_waveform;
    double osc2_duty_cycle;
    double osc2_detune_semitones;
    double osc2_level;
    size_t unison_voices;
    double unison_detune_cents;
    double unison_stereo_spread;
    syn_filter_kind_t filter_kind;
    syn_filter_mode_t filter_mode;
    double filter_cutoff_hz;
    double filter_resonance;
    double filter_drive;
    double filter_env_depth_octaves;
    double filter_key_track;
    syn_adsr_config_t amp_adsr;
    syn_adsr_config_t filter_adsr;
    syn_lfo_config_t lfo_config;
    double lfo_pitch_depth_semitones;
    double lfo_cutoff_depth_octaves;
    double lfo_pwm_depth;
    double cc74_cutoff_octaves;
    double aftertouch_cutoff_octaves;
    double aftertouch_lfo_depth;
    double master_gain;
    uint64_t seed;
} syn_synth_config_t;

typedef struct syn_synth syn_synth_t;

syn_synth_config_t syn_synth_default_config(void);
syn_error_t syn_synth_create(double sample_rate_hz, const syn_synth_config_t *config,
                             syn_synth_t **out);
syn_error_t syn_synth_clone(const syn_synth_t *src, syn_synth_t **out);
int syn_synth_equals(const syn_synth_t *a, const syn_synth_t *b);
void syn_synth_destroy(syn_synth_t **synth);

double syn_synth_sample_rate_hz(const syn_synth_t *synth);
syn_error_t syn_synth_get_config(const syn_synth_t *synth, syn_synth_config_t *out);
size_t syn_synth_active_voices(const syn_synth_t *synth);
syn_error_t syn_synth_voice_slot_at(const syn_synth_t *synth, size_t slot_idx,
                                    syn_voice_slot_t *out_slot);
void syn_synth_reset(syn_synth_t *synth);

syn_error_t syn_synth_note_on(syn_synth_t *synth, uint8_t channel, uint8_t note,
                              double velocity);
syn_error_t syn_synth_note_off(syn_synth_t *synth, uint8_t channel, uint8_t note);
void syn_synth_all_notes_off(syn_synth_t *synth);
syn_error_t syn_synth_set_pitch_bend(syn_synth_t *synth, uint8_t channel,
                                     double semitones);
syn_error_t syn_synth_set_aftertouch(syn_synth_t *synth, uint8_t channel, double value);
syn_error_t syn_synth_set_note_aftertouch(syn_synth_t *synth, uint8_t channel,
                                          uint8_t note, double value);
syn_error_t syn_synth_set_cc74(syn_synth_t *synth, uint8_t channel, double value);
syn_error_t syn_synth_render_block(syn_synth_t *synth, double *left, double *right,
                                   size_t frames);

#ifdef __cplusplus
}
#endif

#endif /* CA_SYNTH_SUBTRACTIVE_H */

/*
 * synth_fm_wavetable.h — SYN02 6-Operator FM/PM & Mip-Mapped Wavetable Synth (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `synth-fm-wavetable` (`SYN02`) specification and Warrant contract:
 * - 6-operator DX7-style FM/PM engine (`syn_fm_voice_t`) with all 32 DX7 topologies
 *   and custom 6x6 modulation matrix + 2-sample averaged self-feedback
 * - Load-time FFT-derived band-limited mip-mapped wavetable engine
 *   (`syn_wavetable_bank_t`, `syn_wavetable_voice_t`) with 2D morphing,
 *   Linear/Cubic Hermite interpolation, unison (1..=8), phase distortion,
 *   bounded sinusoidal wavefolder, and 1-pole spectral tilt
 * - 5-stage DX-style / ADSR operator envelopes (`syn_envelope_t`) with
 *   key-rate scaling and ultra-short stage lockup guard
 * - Per-voice LFO (`syn_lfo_t`) and 64-voice polyphonic allocator
 *   (`syn_voice_allocator_t`) with per-channel MPE isolation
 * - Transactional, zero-audio-thread-allocation `syn_synth_render_block`
 */
#ifndef CA_SYNTH_FM_WAVETABLE_H
#define CA_SYNTH_FM_WAVETABLE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* SYN02 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define SYN_MIN_SAMPLE_RATE_HZ       8000.0
#define SYN_MAX_SAMPLE_RATE_HZ       384000.0
#define SYN_MAX_VOICES               ((size_t)64u)
#define SYN_NUM_OPERATORS            ((size_t)6u)
#define SYN_MAX_DX7_ALGORITHMS       ((uint8_t)32u)
#define SYN_MAX_MOD_INDEX            16.0
#define SYN_MAX_FEEDBACK             1.0
#define SYN_MAX_OP_RATIO             64.0
#define SYN_MAX_OP_FIXED_HZ          190000.0
#define SYN_MAX_DETUNE_CENTS         1200.0
#define SYN_MAX_FRAMES               ((size_t)64u)
#define SYN_MIN_FRAME_LEN            ((size_t)64u)
#define SYN_DEFAULT_FRAME_LEN        ((size_t)2048u)
#define SYN_MAX_FRAME_LEN            ((size_t)4096u)
#define SYN_MAX_WAVETABLE_SAMPLE     16.0
#define SYN_MAX_BLOCK_SAMPLES        ((size_t)4096u)
#define SYN_MAX_UNISON               ((size_t)8u)
#define SYN_MAX_UNISON_DETUNE_CENTS  100.0
#define SYN_MAX_WAVEFOLD_DRIVE       16.0
#define SYN_MAX_PITCH_BEND_SEMITONES 96.0
#define SYN_MAX_ENV_SECONDS          120.0
#define SYN_MAX_LFO_HZ               200.0
#define SYN_MAX_MASTER_GAIN          2.0
#define SYN_SUBNORMAL_THRESHOLD      1.0e-30

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    SYN_OK = 0,
    SYN_ERR_INVALID_SAMPLE_RATE = 1,
    SYN_ERR_INVALID_ALGORITHM = 2,
    SYN_ERR_INVALID_PARAMETER = 3,
    SYN_ERR_INVALID_WAVETABLE = 4,
    SYN_ERR_INVALID_BLOCK_SIZE = 5,
    SYN_ERR_INVALID_VOICE_COUNT = 6,
    SYN_ERR_NON_FINITE_INPUT = 7,
    SYN_ERR_NON_FINITE_OUTPUT = 8,
    SYN_ERR_OUT_OF_RANGE = 9,
    SYN_ERR_NULL_POINTER = 10,
    SYN_ERR_ALLOC = 11,
    SYN_ERR_CHECKED_OVERFLOW = 12
} syn_error_t;

const char *syn_error_str(syn_error_t err);

/* ================================================================== */
/* IEEE-754 Safety, Validation, PRNG & Warrant Helpers                */
/* ================================================================== */

double syn_flush_denormal(double x);
double syn_flush_coeff(double x);
syn_error_t syn_validate_sample_rate(double sample_rate_hz);
syn_error_t syn_validate_finite(double value);
syn_error_t syn_validate_range(double value, double min_val, double max_val);
syn_error_t syn_validate_unit(double value);
syn_error_t syn_validate_bipolar(double value);
syn_error_t syn_validate_positive_bounded(double value, double min_val, double max_val);
syn_error_t syn_narrow_f32(double x, float *out);
double syn_midi_note_to_hz(uint8_t note, double bend_semitones);
double syn_convex_mix(double a, double b, double t);
double syn_safe_tanh(double x);

typedef struct {
    uint64_t state;
} syn_splitmix64_t;

void syn_splitmix64_init(syn_splitmix64_t *rng, uint64_t seed);
uint64_t syn_splitmix64_next_u64(syn_splitmix64_t *rng);
double syn_splitmix64_next_unit_f64(syn_splitmix64_t *rng);
double syn_splitmix64_next_bipolar_f64(syn_splitmix64_t *rng);

syn_error_t syn_warrant_validate_sample_rate(uint64_t rate_hz, int *out_ok);
syn_error_t syn_warrant_validate_algorithm(uint64_t alg, int *out_ok);
syn_error_t syn_warrant_validate_voice_count(uint64_t voices, int *out_ok);
syn_error_t syn_warrant_validate_block_len(uint64_t frames, int *out_ok);
syn_error_t syn_warrant_validate_wavetable_dims(uint64_t num_frames, uint64_t frame_len,
                                                int *out_ok);
syn_error_t syn_warrant_validate_midi_event(uint64_t ch, uint64_t note, uint64_t vel_bps,
                                            int *out_ok);
int64_t syn_warrant_clamp_feedback_bps(int64_t fb_bps);
uint64_t syn_warrant_clamp_mod_index_bps(uint64_t idx_bps);
uint64_t syn_warrant_flush_denormal_scaled(uint64_t scaled_e30);

/* ================================================================== */
/* 5-Stage Operator Envelope & Per-Voice LFO                          */
/* ================================================================== */

typedef enum {
    SYN_ENV_IDLE = 0,
    SYN_ENV_DELAY = 1,
    SYN_ENV_ATTACK = 2,
    SYN_ENV_DECAY1 = 3,
    SYN_ENV_DECAY2 = 4,
    SYN_ENV_SUSTAIN = 5,
    SYN_ENV_RELEASE = 6
} syn_envelope_stage_t;

typedef struct {
    double delay_seconds;
    double attack_seconds;
    double decay1_seconds;
    double break_level;
    double decay2_seconds;
    double sustain_level;
    double release_seconds;
} syn_envelope_config_t;

syn_envelope_config_t syn_envelope_default_config(void);
syn_envelope_config_t syn_envelope_adsr_config(double attack_seconds, double decay_seconds,
                                               double sustain_level, double release_seconds);
syn_error_t syn_envelope_config_validate(const syn_envelope_config_t *cfg);

typedef struct syn_envelope syn_envelope_t;

syn_error_t syn_envelope_create(double sample_rate_hz, const syn_envelope_config_t *cfg,
                                syn_envelope_t **out);
void syn_envelope_destroy(syn_envelope_t **env);
syn_error_t syn_envelope_set_config(syn_envelope_t *env, const syn_envelope_config_t *cfg);
syn_error_t syn_envelope_set_sample_rate(syn_envelope_t *env, double sample_rate_hz);
void syn_envelope_trigger(syn_envelope_t *env, uint8_t midi_note, double key_rate_scaling);
void syn_envelope_release(syn_envelope_t *env);
void syn_envelope_reset(syn_envelope_t *env);
syn_envelope_stage_t syn_envelope_stage(const syn_envelope_t *env);
double syn_envelope_current_level(const syn_envelope_t *env);
int syn_envelope_is_active(const syn_envelope_t *env);
double syn_envelope_next_sample(syn_envelope_t *env);

typedef enum {
    SYN_LFO_SINE = 0,
    SYN_LFO_TRIANGLE = 1,
    SYN_LFO_SAW = 2,
    SYN_LFO_SQUARE = 3
} syn_lfo_waveform_t;

typedef struct {
    syn_lfo_waveform_t waveform;
    double rate_hz;
    double initial_phase;
} syn_lfo_config_t;

syn_lfo_config_t syn_lfo_default_config(void);
syn_error_t syn_lfo_config_validate(const syn_lfo_config_t *cfg);

typedef struct syn_lfo syn_lfo_t;

syn_error_t syn_lfo_create(double sample_rate_hz, const syn_lfo_config_t *cfg, syn_lfo_t **out);
void syn_lfo_destroy(syn_lfo_t **lfo);
syn_error_t syn_lfo_set_config(syn_lfo_t *lfo, const syn_lfo_config_t *cfg);
void syn_lfo_trigger(syn_lfo_t *lfo);
double syn_lfo_next_sample(syn_lfo_t *lfo);

/* ================================================================== */
/* 6-Operator FM / PM Engine                                          */
/* ================================================================== */

typedef enum {
    SYN_FREQ_RATIO = 0,
    SYN_FREQ_FIXED_HZ = 1
} syn_freq_mode_kind_t;

typedef struct {
    syn_freq_mode_kind_t kind;
    double value;
} syn_freq_mode_t;

typedef struct {
    syn_freq_mode_t freq_mode;
    double detune_cents;
    double level;
    double mod_index;
    double velocity_sensitivity;
    double key_rate_scaling;
    syn_envelope_config_t envelope;
} syn_fm_operator_config_t;

typedef struct {
    double matrix[SYN_NUM_OPERATORS][SYN_NUM_OPERATORS];
    double carrier_weights[SYN_NUM_OPERATORS];
    double feedback[SYN_NUM_OPERATORS];
} syn_custom_fm_routing_t;

typedef enum {
    SYN_FM_ROUTING_DX7 = 0,
    SYN_FM_ROUTING_CUSTOM = 1
} syn_fm_routing_kind_t;

typedef struct {
    syn_fm_routing_kind_t kind;
    uint8_t dx7_algorithm;
    syn_custom_fm_routing_t custom;
} syn_fm_routing_t;

typedef struct {
    syn_fm_routing_t routing;
    double feedback;
    syn_fm_operator_config_t operators[SYN_NUM_OPERATORS];
} syn_fm_patch_config_t;

typedef struct {
    uint8_t carriers_mask;
    uint8_t mod_masks[SYN_NUM_OPERATORS];
    size_t feedback_op;
} syn_dx7_topology_t;

syn_fm_operator_config_t syn_fm_operator_default_config(void);
syn_custom_fm_routing_t syn_custom_fm_routing_default(void);
syn_fm_patch_config_t syn_fm_patch_default_config(void);
syn_error_t syn_fm_patch_validate(const syn_fm_patch_config_t *patch);
syn_error_t syn_dx7_topology(uint8_t algorithm_id, syn_dx7_topology_t *out);

typedef struct syn_fm_voice syn_fm_voice_t;

syn_error_t syn_fm_voice_create(double sample_rate_hz, const syn_fm_patch_config_t *patch,
                                syn_fm_voice_t **out);
void syn_fm_voice_destroy(syn_fm_voice_t **voice);
syn_error_t syn_fm_voice_apply_patch(syn_fm_voice_t *voice, double sample_rate_hz,
                                     const syn_fm_patch_config_t *patch);
void syn_fm_voice_note_on(syn_fm_voice_t *voice, uint8_t midi_note,
                          const syn_fm_patch_config_t *patch);
void syn_fm_voice_note_off(syn_fm_voice_t *voice);
void syn_fm_voice_reset(syn_fm_voice_t *voice);
int syn_fm_voice_is_active(const syn_fm_voice_t *voice);
double syn_fm_voice_carrier_envelope_level(const syn_fm_voice_t *voice,
                                           const syn_fm_patch_config_t *patch);
double syn_fm_voice_process_sample(syn_fm_voice_t *voice, double note_hz, double velocity,
                                   double mod_index_scale, const syn_fm_patch_config_t *patch);

/* ================================================================== */
/* Band-Limited Mip-Mapped Wavetable Engine                           */
/* ================================================================== */

typedef enum {
    SYN_INTERP_LINEAR = 0,
    SYN_INTERP_CUBIC_HERMITE = 1
} syn_sample_interpolation_t;

typedef struct {
    double wt_pos;
    syn_sample_interpolation_t interpolation;
    size_t unison_voices;
    double unison_detune_cents;
    double stereo_spread;
    double phase_distortion;
    double wavefold_drive;
    double wavefold_mix;
    double spectral_tilt;
} syn_wavetable_config_t;

syn_wavetable_config_t syn_wavetable_default_config(void);
syn_error_t syn_wavetable_config_validate(const syn_wavetable_config_t *cfg);
double syn_warp_phase_distortion(double phase, double pd_amount);
double syn_apply_wavefolder(double x, double drive, double mix);

typedef struct syn_wavetable_bank syn_wavetable_bank_t;

syn_error_t syn_wavetable_bank_from_frames(const double * const *frames, size_t num_frames,
                                           size_t frame_len, syn_wavetable_bank_t **out);
syn_error_t syn_wavetable_bank_basic_shapes(size_t frame_len, syn_wavetable_bank_t **out);
syn_error_t syn_wavetable_bank_pwm_sweep(size_t num_frames, size_t frame_len,
                                         syn_wavetable_bank_t **out);
syn_error_t syn_wavetable_bank_harmonic_morph(size_t num_frames, size_t frame_len,
                                              syn_wavetable_bank_t **out);
syn_error_t syn_wavetable_bank_clone(const syn_wavetable_bank_t *src, syn_wavetable_bank_t **out);
void syn_wavetable_bank_destroy(syn_wavetable_bank_t **bank);

size_t syn_wavetable_bank_num_frames(const syn_wavetable_bank_t *bank);
size_t syn_wavetable_bank_frame_len(const syn_wavetable_bank_t *bank);
size_t syn_wavetable_bank_num_levels(const syn_wavetable_bank_t *bank);
int syn_wavetable_bank_level_max_harmonic(const syn_wavetable_bank_t *bank, size_t level,
                                          size_t *out_k);
double syn_wavetable_bank_read_mip_sample(const syn_wavetable_bank_t *bank, size_t level,
                                          size_t frame_idx, size_t sample_idx);
double syn_wavetable_bank_sample_bandlimited(const syn_wavetable_bank_t *bank, double wt_pos,
                                             double phase, double freq_hz, double sample_rate_hz,
                                             syn_sample_interpolation_t interp);

typedef struct syn_wavetable_voice syn_wavetable_voice_t;

syn_error_t syn_wavetable_voice_create(double sample_rate_hz, syn_wavetable_voice_t **out);
void syn_wavetable_voice_destroy(syn_wavetable_voice_t **voice);
syn_error_t syn_wavetable_voice_set_sample_rate(syn_wavetable_voice_t *voice,
                                                double sample_rate_hz);
void syn_wavetable_voice_note_on(syn_wavetable_voice_t *voice, size_t unison_voices);
void syn_wavetable_voice_reset(syn_wavetable_voice_t *voice);
void syn_wavetable_voice_process_sample(syn_wavetable_voice_t *voice,
                                        const syn_wavetable_bank_t *bank,
                                        const syn_wavetable_config_t *cfg,
                                        double note_hz, double wt_pos_offset,
                                        double *out_l, double *out_r);

/* ================================================================== */
/* Polyphonic Voice Allocator with MPE Isolation                      */
/* ================================================================== */

typedef enum {
    SYN_STEAL_OLDEST = 0,
    SYN_STEAL_QUIETEST = 1,
    SYN_STEAL_LOWEST = 2,
    SYN_STEAL_HIGHEST = 3
} syn_steal_policy_t;

typedef enum {
    SYN_VOICE_IDLE = 0,
    SYN_VOICE_ACTIVE = 1,
    SYN_VOICE_RELEASING = 2
} syn_voice_state_t;

typedef struct {
    syn_voice_state_t state;
    uint8_t channel;
    uint8_t note;
    double velocity;
    uint64_t age;
    double amp_level;
    double pitch_bend_semitones;
    double aftertouch;
    double cc74;
} syn_voice_slot_t;

typedef struct {
    size_t slot;
    int stolen;
} syn_allocation_outcome_t;

typedef struct syn_voice_allocator syn_voice_allocator_t;

syn_error_t syn_voice_allocator_create(size_t max_voices, syn_steal_policy_t policy,
                                       syn_voice_allocator_t **out);
void syn_voice_allocator_destroy(syn_voice_allocator_t **alloc);
size_t syn_voice_allocator_max_voices(const syn_voice_allocator_t *alloc);
syn_steal_policy_t syn_voice_allocator_policy(const syn_voice_allocator_t *alloc);
syn_error_t syn_voice_allocator_set_policy(syn_voice_allocator_t *alloc,
                                           syn_steal_policy_t policy);
const syn_voice_slot_t *syn_voice_allocator_slots(const syn_voice_allocator_t *alloc,
                                                  size_t *out_count);
size_t syn_voice_allocator_active_count(const syn_voice_allocator_t *alloc);
void syn_voice_allocator_reset(syn_voice_allocator_t *alloc);
syn_error_t syn_voice_allocator_allocate(syn_voice_allocator_t *alloc, uint8_t channel,
                                         uint8_t note, double velocity,
                                         syn_allocation_outcome_t *out);
syn_error_t syn_voice_allocator_release_note(syn_voice_allocator_t *alloc, uint8_t channel,
                                             uint8_t note, size_t *out_count);
syn_error_t syn_voice_allocator_set_amp_level(syn_voice_allocator_t *alloc, size_t slot,
                                              double level);
syn_error_t syn_voice_allocator_mark_idle(syn_voice_allocator_t *alloc, size_t slot);
syn_error_t syn_voice_allocator_set_channel_pitch_bend(syn_voice_allocator_t *alloc,
                                                       uint8_t channel, double semitones);
syn_error_t syn_voice_allocator_set_channel_aftertouch(syn_voice_allocator_t *alloc,
                                                       uint8_t channel, double value);
syn_error_t syn_voice_allocator_set_note_aftertouch(syn_voice_allocator_t *alloc,
                                                    uint8_t channel, uint8_t note, double value);
syn_error_t syn_voice_allocator_set_channel_cc74(syn_voice_allocator_t *alloc,
                                                 uint8_t channel, double value);

/* ================================================================== */
/* Hybrid Polyphonic Synthesizer                                      */
/* ================================================================== */

typedef struct {
    size_t max_voices;
    syn_steal_policy_t steal_policy;
    double fm_mix;
    double wt_mix;
    double master_gain;
    int soft_clip;
    syn_fm_patch_config_t fm_patch;
    syn_wavetable_config_t wavetable;
    syn_envelope_config_t amp_envelope;
    syn_envelope_config_t mod_envelope;
    syn_lfo_config_t lfo;
    double lfo_to_pitch_semitones;
    double lfo_to_wt_pos;
    double lfo_to_fm_index;
    double mod_env_to_wt_pos;
    double mod_env_to_fm_index;
    double cc74_to_wt_pos;
    double aftertouch_to_fm_index;
} syn_synth_config_t;

syn_synth_config_t syn_synth_default_config(void);
syn_error_t syn_synth_config_validate(const syn_synth_config_t *cfg);

typedef struct syn_synth syn_synth_t;

syn_error_t syn_synth_create(double sample_rate_hz, const syn_synth_config_t *cfg,
                             syn_synth_t **out);
syn_error_t syn_synth_create_with_wavetable(double sample_rate_hz, const syn_synth_config_t *cfg,
                                            const syn_wavetable_bank_t *bank, syn_synth_t **out);
syn_error_t syn_synth_clone(const syn_synth_t *src, syn_synth_t **out);
void syn_synth_destroy(syn_synth_t **synth);

double syn_synth_sample_rate_hz(const syn_synth_t *synth);
syn_error_t syn_synth_get_config(const syn_synth_t *synth, syn_synth_config_t *out);
const syn_wavetable_bank_t *syn_synth_wavetable_bank(const syn_synth_t *synth);
syn_error_t syn_synth_set_wavetable_bank(syn_synth_t *synth, const syn_wavetable_bank_t *bank);
syn_error_t syn_synth_set_config(syn_synth_t *synth, const syn_synth_config_t *cfg);
const syn_voice_slot_t *syn_synth_voice_slots(const syn_synth_t *synth, size_t *out_count);
size_t syn_synth_active_voice_count(const syn_synth_t *synth);
void syn_synth_reset(syn_synth_t *synth);
syn_error_t syn_synth_note_on(syn_synth_t *synth, uint8_t channel, uint8_t note, double velocity,
                              size_t *out_slot);
syn_error_t syn_synth_note_off(syn_synth_t *synth, uint8_t channel, uint8_t note,
                               size_t *out_released);
syn_error_t syn_synth_set_pitch_bend(syn_synth_t *synth, uint8_t channel, double semitones);
syn_error_t syn_synth_set_channel_aftertouch(syn_synth_t *synth, uint8_t channel, double value);
syn_error_t syn_synth_set_note_aftertouch(syn_synth_t *synth, uint8_t channel, uint8_t note,
                                          double value);
syn_error_t syn_synth_set_cc74(syn_synth_t *synth, uint8_t channel, double value);
syn_error_t syn_synth_render_block(syn_synth_t *synth, double *left, double *right,
                                   size_t num_frames);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* CA_SYNTH_FM_WAVETABLE_H */

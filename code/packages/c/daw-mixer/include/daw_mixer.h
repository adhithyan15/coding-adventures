/*
 * daw_mixer.h — DAW02 Studio Mixer, Acyclic Bus Routing, Automation & True-Peak Limiter (pure ISO C17).
 * -----------------------------------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching the
 * Rust `daw-mixer` (`DAW02`) specification and warrant:
 * - Multichannel planar `AudioBlock` (`daw_mix_audio_block_t`) with checked
 *   `size_t` sizing and safe `float` / `int16_t` narrowing (CWE-190 / CWE-681).
 * - Channel Strips (`daw_mix_channel_strip_t`) with linear/dB gain, Mute,
 *   Exclusive/Multi Solo, polarity invert, `-3 dB` constant-power panning, and
 *   pre/post-fader `AuxSend`s (`daw_mix_aux_send_t`).
 * - Acyclic Aux / Submix Routing Graph (`daw_mix_studio_mixer_t`) up to
 *   `DAW_MIX_MAX_BUSES` (32), `DAW_MIX_MAX_STRIPS` (128), `DAW_MIX_MAX_SENDS`
 *   (256) with iterative Kahn topological sort and atomic cycle rejection.
 * - Sample-Accurate Automation (`daw_mix_automation_lane_t`) up to
 *   `DAW_MIX_MAX_AUTOMATION_POINTS` (65536) monotonic breakpoints with Step,
 *   Linear, and Exponential interpolation.
 * - Metering & Brickwall True-Peak Safety Limiter (`daw_mix_meter_measure_block`,
 *   `daw_mix_safety_limiter_t`) with 4x polyphase True-Peak detection, lookahead
 *   or instantaneous brickwall clamping, and FTZ (`1.0e-30`) flushing.
 *
 * Family-1 Memory-Safety & Zero-CVE Guarantees:
 * - CWE-20: Finite checks, explicit enum domain validation, bounds checked
 *   prior to FTZ (`1.0e-30`), and `-0.0` canonicalized to `+0.0`.
 * - CWE-119/125/476/787: NULL pointers and structural bounds checked before scans.
 * - CWE-190/369: Checked `size_t` arithmetic and explicit zero-divisor guards.
 * - CWE-400/674/835: Bounded allocations, strictly iterative Kahn sort, zero regex.
 * - CWE-401/415/416: Volatile zero-on-free and idempotent `*ptr = NULL` on destroy.
 * - CWE-681: Explicit `<= FLT_MAX` and `[-1.0, 1.0]` / `i16` clamping guards.
 */
#ifndef DAW_MIXER_H
#define DAW_MIXER_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* Defensive Resource Bounds & Thresholds (DAW02 / Zero-CVE)          */
/* ================================================================== */

#define DAW_MIX_MAX_CHANNELS            ((size_t)16u)
#define DAW_MIX_MAX_BLOCK_FRAMES        ((size_t)65536u)
#define DAW_MIX_MAX_SAMPLE_RATE_HZ      384000.0
#define DAW_MIX_MIN_SAMPLE_RATE_HZ      1.0
#define DAW_MIX_MAX_BUSES               ((size_t)32u)
#define DAW_MIX_MAX_STRIPS              ((size_t)128u)
#define DAW_MIX_MAX_SENDS               ((size_t)256u)
#define DAW_MIX_MAX_AUTOMATION_POINTS   ((size_t)65536u)
#define DAW_MIX_MAX_AUTOMATION_SECONDS  86400.0
#define DAW_MIX_MIN_GAIN_DB             (-144.0)
#define DAW_MIX_MAX_GAIN_DB             24.0
#define DAW_MIX_MIN_GAIN_LINEAR         0.0
#define DAW_MIX_MAX_GAIN_LINEAR         16.0
#define DAW_MIX_MAX_LOOKAHEAD_SECONDS   0.02
#define DAW_MIX_MIN_RELEASE_SECONDS     0.001
#define DAW_MIX_MAX_RELEASE_SECONDS     5.0
#define DAW_MIX_SUBNORMAL_THRESHOLD     1.0e-30
#define DAW_MIX_SUBNORMAL_THRESHOLD_F32 1.0e-20f

/* ================================================================== */
/* Error Taxonomy                                                     */
/* ================================================================== */

typedef enum {
    DAW_MIX_OK = 0,
    DAW_MIX_ERR_NON_FINITE_INPUT,
    DAW_MIX_ERR_OUT_OF_RANGE,
    DAW_MIX_ERR_ZERO_DIVISION,
    DAW_MIX_ERR_ZERO_DIMENSION,
    DAW_MIX_ERR_LIMIT_EXCEEDED,
    DAW_MIX_ERR_CHECKED_OVERFLOW,
    DAW_MIX_ERR_DIMENSION_MISMATCH,
    DAW_MIX_ERR_NON_MONOTONIC_TIME,
    DAW_MIX_ERR_CYCLE_DETECTED,
    DAW_MIX_ERR_INVALID_ROUTING,
    DAW_MIX_ERR_NON_FINITE_OUTPUT,
    DAW_MIX_ERR_NULL_POINTER,
    DAW_MIX_ERR_ALIASING,
    DAW_MIX_ERR_ALLOC
} daw_mix_error_t;

/* ================================================================== */
/* Shared Enums & Value Types                                         */
/* ================================================================== */

typedef enum {
    DAW_MIX_SOLO_EXCLUSIVE = 0,
    DAW_MIX_SOLO_MULTI = 1
} daw_mix_solo_mode_t;

typedef struct {
    size_t bus_index;
    double level_linear;
    int pre_fader;
} daw_mix_aux_send_t;

typedef enum {
    DAW_MIX_CURVE_STEP = 0,
    DAW_MIX_CURVE_LINEAR = 1,
    DAW_MIX_CURVE_EXPONENTIAL = 2
} daw_mix_automation_curve_t;

typedef struct {
    double time_seconds;
    double value;
    daw_mix_automation_curve_t curve;
} daw_mix_automation_point_t;

typedef struct {
    double sample_peak;
    double rms;
    double true_peak;
    double sample_peak_dbfs;
    double true_peak_dbfs;
} daw_mix_meter_snapshot_t;

typedef struct {
    double ceiling_linear;
    double lookahead_seconds;
    double release_seconds;
} daw_mix_limiter_config_t;

typedef struct {
    double input_true_peak;
    double output_peak;
    double min_gain_applied;
    size_t clamped_samples;
} daw_mix_limiter_telemetry_t;

/* ================================================================== */
/* Opaque State Handles                                               */
/* ================================================================== */

typedef struct daw_mix_audio_block daw_mix_audio_block_t;
typedef struct daw_mix_channel_strip daw_mix_channel_strip_t;
typedef struct daw_mix_studio_mixer daw_mix_studio_mixer_t;
typedef struct daw_mix_automation_lane daw_mix_automation_lane_t;
typedef struct daw_mix_safety_limiter daw_mix_safety_limiter_t;

/* ================================================================== */
/* Validation, FTZ, Math & Narrowing Utilities                        */
/* ================================================================== */

daw_mix_error_t daw_mix_flush_denormal(double x, double *out);
daw_mix_error_t daw_mix_validate_finite(double x, double *out);
daw_mix_error_t daw_mix_validate_sample_rate(double rate_hz, double *out);
daw_mix_error_t daw_mix_validate_channels(size_t channels, size_t *out);
daw_mix_error_t daw_mix_validate_frames(size_t frames, size_t *out);
daw_mix_error_t daw_mix_checked_sample_count(size_t channels, size_t frames, size_t *out);
daw_mix_error_t daw_mix_validate_gain_linear(double gain, double *out);
daw_mix_error_t daw_mix_validate_gain_db(double db, double *out);
daw_mix_error_t daw_mix_db_to_linear(double db, double *out);
daw_mix_error_t daw_mix_linear_to_db(double gain, double *out);
daw_mix_error_t daw_mix_validate_pan(double pan, double *out);
daw_mix_error_t daw_mix_f64_to_f32_audio(double sample, float *out);
daw_mix_error_t daw_mix_f64_to_f32_finite(double sample, float *out);
daw_mix_error_t daw_mix_f64_to_i16_pcm(double sample, int16_t *out);
daw_mix_error_t daw_mix_constant_power_gains(double pan, double *left_out, double *right_out);
double daw_mix_channel_pan_gain(double left_gain, double right_gain, size_t channel, size_t total_channels);

/* ================================================================== */
/* AudioBlock API                                                     */
/* ================================================================== */

daw_mix_error_t daw_mix_audio_block_create(size_t channels,
                                           size_t frames,
                                           double sample_rate_hz,
                                           daw_mix_audio_block_t **out);
daw_mix_error_t daw_mix_audio_block_from_channels(double sample_rate_hz,
                                                  const double *const *channel_data,
                                                  size_t channels,
                                                  size_t frames,
                                                  daw_mix_audio_block_t **out);
daw_mix_error_t daw_mix_audio_block_from_interleaved_f64(size_t channels,
                                                         size_t frames,
                                                         double sample_rate_hz,
                                                         const double *interleaved,
                                                         size_t interleaved_len,
                                                         daw_mix_audio_block_t **out);
daw_mix_error_t daw_mix_audio_block_from_interleaved_f32(size_t channels,
                                                         size_t frames,
                                                         double sample_rate_hz,
                                                         const float *interleaved,
                                                         size_t interleaved_len,
                                                         daw_mix_audio_block_t **out);
void daw_mix_audio_block_destroy(daw_mix_audio_block_t **block);

size_t daw_mix_audio_block_channels(const daw_mix_audio_block_t *block);
size_t daw_mix_audio_block_frames(const daw_mix_audio_block_t *block);
double daw_mix_audio_block_sample_rate_hz(const daw_mix_audio_block_t *block);
size_t daw_mix_audio_block_sample_count(const daw_mix_audio_block_t *block);
const double *daw_mix_audio_block_samples(const daw_mix_audio_block_t *block);
const double *daw_mix_audio_block_channel(const daw_mix_audio_block_t *block, size_t ch);
double *daw_mix_audio_block_channel_mut(daw_mix_audio_block_t *block, size_t ch);

daw_mix_error_t daw_mix_audio_block_clear(daw_mix_audio_block_t *block);
daw_mix_error_t daw_mix_audio_block_sanitize(daw_mix_audio_block_t *block);
daw_mix_error_t daw_mix_audio_block_copy_from(daw_mix_audio_block_t *dst,
                                              const daw_mix_audio_block_t *src);
daw_mix_error_t daw_mix_audio_block_accumulate_from(daw_mix_audio_block_t *dst,
                                                    const daw_mix_audio_block_t *src,
                                                    double gain);
daw_mix_error_t daw_mix_audio_block_to_interleaved_f64(const daw_mix_audio_block_t *block,
                                                       double *out,
                                                       size_t out_len);
daw_mix_error_t daw_mix_audio_block_to_interleaved_f32(const daw_mix_audio_block_t *block,
                                                       float *out,
                                                       size_t out_len);
daw_mix_error_t daw_mix_audio_block_to_interleaved_f32_finite(const daw_mix_audio_block_t *block,
                                                              float *out,
                                                              size_t out_len);
daw_mix_error_t daw_mix_audio_block_to_interleaved_i16(const daw_mix_audio_block_t *block,
                                                       int16_t *out,
                                                       size_t out_len);

/* ================================================================== */
/* AuxSend & ChannelStrip API                                         */
/* ================================================================== */

daw_mix_error_t daw_mix_aux_send_make(size_t bus_index,
                                      double level_linear,
                                      int pre_fader,
                                      daw_mix_aux_send_t *out);
daw_mix_error_t daw_mix_aux_send_make_db(size_t bus_index,
                                         double level_db,
                                         int pre_fader,
                                         daw_mix_aux_send_t *out);

daw_mix_error_t daw_mix_channel_strip_create(size_t target_bus,
                                             daw_mix_channel_strip_t **out);
void daw_mix_channel_strip_destroy(daw_mix_channel_strip_t **strip);

double daw_mix_channel_strip_gain_linear(const daw_mix_channel_strip_t *strip);
int daw_mix_channel_strip_is_muted(const daw_mix_channel_strip_t *strip);
int daw_mix_channel_strip_is_soloed(const daw_mix_channel_strip_t *strip);
int daw_mix_channel_strip_is_polarity_inverted(const daw_mix_channel_strip_t *strip);
double daw_mix_channel_strip_pan(const daw_mix_channel_strip_t *strip);
size_t daw_mix_channel_strip_target_bus(const daw_mix_channel_strip_t *strip);
size_t daw_mix_channel_strip_send_count(const daw_mix_channel_strip_t *strip);
daw_mix_error_t daw_mix_channel_strip_get_send(const daw_mix_channel_strip_t *strip,
                                               size_t send_idx,
                                               daw_mix_aux_send_t *out);

daw_mix_error_t daw_mix_channel_strip_set_gain_linear(daw_mix_channel_strip_t *strip, double gain);
daw_mix_error_t daw_mix_channel_strip_set_gain_db(daw_mix_channel_strip_t *strip, double db);
daw_mix_error_t daw_mix_channel_strip_set_mute(daw_mix_channel_strip_t *strip, int mute);
daw_mix_error_t daw_mix_channel_strip_set_solo(daw_mix_channel_strip_t *strip, int solo);
daw_mix_error_t daw_mix_channel_strip_set_polarity_invert(daw_mix_channel_strip_t *strip, int invert);
daw_mix_error_t daw_mix_channel_strip_set_pan(daw_mix_channel_strip_t *strip, double pan);
daw_mix_error_t daw_mix_channel_strip_set_target_bus(daw_mix_channel_strip_t *strip, size_t target_bus);
daw_mix_error_t daw_mix_channel_strip_add_send(daw_mix_channel_strip_t *strip,
                                               const daw_mix_aux_send_t *send);

int daw_mix_channel_strip_is_audible(const daw_mix_channel_strip_t *strip, int any_solo);
daw_mix_error_t daw_mix_channel_strip_process_into(const daw_mix_channel_strip_t *strip,
                                                   const daw_mix_audio_block_t *input,
                                                   int any_solo,
                                                   daw_mix_audio_block_t *output);

/* ================================================================== */
/* Metering & True-Peak SafetyLimiter API                             */
/* ================================================================== */

daw_mix_error_t daw_mix_meter_measure_block(const daw_mix_audio_block_t *block,
                                            daw_mix_meter_snapshot_t *out);

daw_mix_limiter_config_t daw_mix_limiter_default_config(void);
daw_mix_error_t daw_mix_safety_limiter_create(size_t channels,
                                              double sample_rate_hz,
                                              const daw_mix_limiter_config_t *config,
                                              daw_mix_safety_limiter_t **out);
void daw_mix_safety_limiter_destroy(daw_mix_safety_limiter_t **limiter);

size_t daw_mix_safety_limiter_channels(const daw_mix_safety_limiter_t *limiter);
double daw_mix_safety_limiter_sample_rate_hz(const daw_mix_safety_limiter_t *limiter);
double daw_mix_safety_limiter_ceiling_linear(const daw_mix_safety_limiter_t *limiter);
size_t daw_mix_safety_limiter_lookahead_frames(const daw_mix_safety_limiter_t *limiter);
daw_mix_error_t daw_mix_safety_limiter_reset(daw_mix_safety_limiter_t *limiter);
daw_mix_error_t daw_mix_safety_limiter_process_block(daw_mix_safety_limiter_t *limiter,
                                                     daw_mix_audio_block_t *block,
                                                     daw_mix_limiter_telemetry_t *out_telemetry);

/* ================================================================== */
/* Sample-Accurate AutomationLane API                                 */
/* ================================================================== */

daw_mix_error_t daw_mix_automation_lane_create(double default_value,
                                               daw_mix_automation_lane_t **out);
daw_mix_error_t daw_mix_automation_lane_from_points(double default_value,
                                                    const daw_mix_automation_point_t *points,
                                                    size_t point_count,
                                                    daw_mix_automation_lane_t **out);
void daw_mix_automation_lane_destroy(daw_mix_automation_lane_t **lane);

double daw_mix_automation_lane_default_value(const daw_mix_automation_lane_t *lane);
size_t daw_mix_automation_lane_point_count(const daw_mix_automation_lane_t *lane);
daw_mix_error_t daw_mix_automation_lane_get_point(const daw_mix_automation_lane_t *lane,
                                                  size_t index,
                                                  daw_mix_automation_point_t *out);
daw_mix_error_t daw_mix_automation_lane_add_point(daw_mix_automation_lane_t *lane,
                                                  const daw_mix_automation_point_t *point);
daw_mix_error_t daw_mix_automation_lane_value_at_time(const daw_mix_automation_lane_t *lane,
                                                      double time_seconds,
                                                      double *out);
daw_mix_error_t daw_mix_automation_lane_render_block(const daw_mix_automation_lane_t *lane,
                                                     double start_time_seconds,
                                                     double sample_rate_hz,
                                                     double *out,
                                                     size_t frame_count);

/* ================================================================== */
/* StudioMixer & Acyclic Bus Routing Graph API                        */
/* ================================================================== */

daw_mix_error_t daw_mix_studio_mixer_create(size_t channels,
                                            size_t frames,
                                            double sample_rate_hz,
                                            size_t bus_count,
                                            daw_mix_studio_mixer_t **out);
void daw_mix_studio_mixer_destroy(daw_mix_studio_mixer_t **mixer);

size_t daw_mix_studio_mixer_channels(const daw_mix_studio_mixer_t *mixer);
size_t daw_mix_studio_mixer_frames(const daw_mix_studio_mixer_t *mixer);
double daw_mix_studio_mixer_sample_rate_hz(const daw_mix_studio_mixer_t *mixer);
size_t daw_mix_studio_mixer_bus_count(const daw_mix_studio_mixer_t *mixer);
size_t daw_mix_studio_mixer_strip_count(const daw_mix_studio_mixer_t *mixer);
size_t daw_mix_studio_mixer_total_sends(const daw_mix_studio_mixer_t *mixer);
daw_mix_error_t daw_mix_studio_mixer_get_topo_order(const daw_mix_studio_mixer_t *mixer,
                                                    size_t *out_order,
                                                    size_t capacity,
                                                    size_t *out_count);

daw_mix_error_t daw_mix_studio_mixer_add_strip(daw_mix_studio_mixer_t *mixer,
                                               const daw_mix_channel_strip_t *strip,
                                               size_t *out_idx);
daw_mix_error_t daw_mix_studio_mixer_strip_gain_linear(const daw_mix_studio_mixer_t *mixer,
                                                       size_t strip_idx,
                                                       double *out);
daw_mix_error_t daw_mix_studio_mixer_strip_is_muted(const daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    int *out);
daw_mix_error_t daw_mix_studio_mixer_strip_is_soloed(const daw_mix_studio_mixer_t *mixer,
                                                     size_t strip_idx,
                                                     int *out);
daw_mix_error_t daw_mix_studio_mixer_strip_is_polarity_inverted(const daw_mix_studio_mixer_t *mixer,
                                                                 size_t strip_idx,
                                                                 int *out);
daw_mix_error_t daw_mix_studio_mixer_strip_pan(const daw_mix_studio_mixer_t *mixer,
                                               size_t strip_idx,
                                               double *out);
daw_mix_error_t daw_mix_studio_mixer_strip_target_bus(const daw_mix_studio_mixer_t *mixer,
                                                      size_t strip_idx,
                                                      size_t *out);
daw_mix_error_t daw_mix_studio_mixer_strip_send_count(const daw_mix_studio_mixer_t *mixer,
                                                      size_t strip_idx,
                                                      size_t *out);
daw_mix_error_t daw_mix_studio_mixer_strip_get_send(const daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    size_t send_idx,
                                                    daw_mix_aux_send_t *out);

daw_mix_error_t daw_mix_studio_mixer_set_strip_gain_linear(daw_mix_studio_mixer_t *mixer,
                                                           size_t strip_idx,
                                                           double gain);
daw_mix_error_t daw_mix_studio_mixer_set_strip_gain_db(daw_mix_studio_mixer_t *mixer,
                                                       size_t strip_idx,
                                                       double db);
daw_mix_error_t daw_mix_studio_mixer_set_strip_mute(daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    int mute);
daw_mix_error_t daw_mix_studio_mixer_set_strip_polarity_invert(daw_mix_studio_mixer_t *mixer,
                                                               size_t strip_idx,
                                                               int invert);
daw_mix_error_t daw_mix_studio_mixer_set_strip_pan(daw_mix_studio_mixer_t *mixer,
                                                   size_t strip_idx,
                                                   double pan);
daw_mix_error_t daw_mix_studio_mixer_set_strip_target_bus(daw_mix_studio_mixer_t *mixer,
                                                          size_t strip_idx,
                                                          size_t target_bus);
daw_mix_error_t daw_mix_studio_mixer_add_strip_send(daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    const daw_mix_aux_send_t *send);
daw_mix_error_t daw_mix_studio_mixer_set_strip_solo(daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    int solo,
                                                    daw_mix_solo_mode_t mode);

daw_mix_error_t daw_mix_studio_mixer_bus_gain_linear(const daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     double *out);
daw_mix_error_t daw_mix_studio_mixer_bus_is_muted(const daw_mix_studio_mixer_t *mixer,
                                                  size_t bus_idx,
                                                  int *out);
daw_mix_error_t daw_mix_studio_mixer_bus_is_polarity_inverted(const daw_mix_studio_mixer_t *mixer,
                                                               size_t bus_idx,
                                                               int *out);
daw_mix_error_t daw_mix_studio_mixer_bus_pan(const daw_mix_studio_mixer_t *mixer,
                                             size_t bus_idx,
                                             double *out);
daw_mix_error_t daw_mix_studio_mixer_bus_parent(const daw_mix_studio_mixer_t *mixer,
                                                size_t bus_idx,
                                                int *out_has_parent,
                                                size_t *out_parent_bus);
daw_mix_error_t daw_mix_studio_mixer_bus_send_count(const daw_mix_studio_mixer_t *mixer,
                                                    size_t bus_idx,
                                                    size_t *out);
daw_mix_error_t daw_mix_studio_mixer_bus_get_send(const daw_mix_studio_mixer_t *mixer,
                                                  size_t bus_idx,
                                                  size_t send_idx,
                                                  daw_mix_aux_send_t *out);
daw_mix_error_t daw_mix_studio_mixer_bus_has_limiter(const daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     int *out);

daw_mix_error_t daw_mix_studio_mixer_set_bus_gain_linear(daw_mix_studio_mixer_t *mixer,
                                                         size_t bus_idx,
                                                         double gain);
daw_mix_error_t daw_mix_studio_mixer_set_bus_gain_db(daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     double db);
daw_mix_error_t daw_mix_studio_mixer_set_bus_mute(daw_mix_studio_mixer_t *mixer,
                                                  size_t bus_idx,
                                                  int mute);
daw_mix_error_t daw_mix_studio_mixer_set_bus_polarity_invert(daw_mix_studio_mixer_t *mixer,
                                                             size_t bus_idx,
                                                             int invert);
daw_mix_error_t daw_mix_studio_mixer_set_bus_pan(daw_mix_studio_mixer_t *mixer,
                                                 size_t bus_idx,
                                                 double pan);
daw_mix_error_t daw_mix_studio_mixer_set_bus_limiter(daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     const daw_mix_limiter_config_t *config);
daw_mix_error_t daw_mix_studio_mixer_set_bus_parent(daw_mix_studio_mixer_t *mixer,
                                                    size_t bus_idx,
                                                    int has_parent,
                                                    size_t parent_bus);
daw_mix_error_t daw_mix_studio_mixer_add_bus_send(daw_mix_studio_mixer_t *mixer,
                                                  size_t source_bus,
                                                  const daw_mix_aux_send_t *send);

daw_mix_error_t daw_mix_studio_mixer_process(daw_mix_studio_mixer_t *mixer,
                                             const daw_mix_audio_block_t *const *strip_inputs,
                                             size_t strip_input_count,
                                             daw_mix_audio_block_t *out_master);
daw_mix_error_t daw_mix_studio_mixer_process_with_bus_outputs(
    daw_mix_studio_mixer_t *mixer,
    const daw_mix_audio_block_t *const *strip_inputs,
    size_t strip_input_count,
    daw_mix_audio_block_t *const *out_bus_blocks,
    size_t out_bus_count);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* DAW_MIXER_H */

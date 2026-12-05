/*
 * midi_core.h — Standard MIDI File (SMF), MIDI 1.0, MPE & Tempo-Map Core
 *               (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm, zero
 * __int128 GNU extensions) matching the DAW03 specification and Rust
 * `midi-core` contract.
 *
 * Hardening & Zero-CVE Guarantees:
 * - Pre-flight NULL, enum-domain, and capacity/bounds validation BEFORE
 *   dereferencing or scanning (CWE-476 / CWE-125 / CWE-119 / CWE-787).
 * - Strict 4-byte VLQ bound (0..=0x0FFFFFFF, CWE-835) and SMF caps
 *   (16 MiB, 128 tracks, 500,000 events, 64 KiB SysEx/Meta, 65,536 tempos).
 * - Portable 128-bit unsigned arithmetic for exact tick <-> us <-> sample
 *   conversions with zero division-by-zero (CWE-369) or overflow (CWE-190).
 * - Pure IEEE-754 double-precision exp2/round helpers with bounds checked
 *   prior to FTZ (1.0e-30) and -0.0 canonicalization.
 * - Heap-allocated large containers (`midi_file_t`, `midi_tempo_map_t`,
 *   `midi_mpe_processor_t`) and volatile zero-on-free (`volatile unsigned char *`)
 *   with idempotent NULL-ing (CWE-415 / CWE-416).
 */
#ifndef MIDI_CORE_H
#define MIDI_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Defensive resource bounds and MIDI constants (DAW03 / CWE-400 / CWE-835). */
#define MIDI_MAX_BYTES 16777216u               /* 16 MiB */
#define MIDI_MAX_TRACKS 128u
#define MIDI_MAX_EVENTS 500000u
#define MIDI_MAX_SYSEX_BYTES 65536u            /* 64 KiB */
#define MIDI_MAX_META_BYTES 65536u             /* 64 KiB */
#define MIDI_MAX_TEMPO_CHANGES 65536u
#define MIDI_MAX_VLQ_BYTES 4u
#define MIDI_MAX_VLQ_VALUE 0x0FFFFFFFu
#define MIDI_MIN_PPQN 1u
#define MIDI_MAX_PPQN 32767u
#define MIDI_MIN_TEMPO_US_PER_QUARTER 1u
#define MIDI_MAX_TEMPO_US_PER_QUARTER 16777215u
#define MIDI_DEFAULT_TEMPO_US_PER_QUARTER 500000u
#define MIDI_MIN_SAMPLE_RATE_HZ 1u
#define MIDI_MAX_SAMPLE_RATE_HZ 384000u
#define MIDI_PITCH_BEND_CENTER 8192u
#define MIDI_PITCH_BEND_MAX 16383u
#define MIDI_DEFAULT_MPE_BEND_RANGE_SEMITONES 48u
#define MIDI_MAX_MPE_BEND_RANGE_SEMITONES 96u

typedef enum {
    MIDI_OK = 0,
    MIDI_ERR_INVALID_HEADER,
    MIDI_ERR_INVALID_TRACK_HEADER,
    MIDI_ERR_UNEXPECTED_EOF,
    MIDI_ERR_VLQ_TOO_LONG,
    MIDI_ERR_VLQ_OVERFLOW,
    MIDI_ERR_MISSING_STATUS_BYTE,
    MIDI_ERR_INVALID_STATUS_BYTE,
    MIDI_ERR_INVALID_DATA_BYTE,
    MIDI_ERR_LIMIT_EXCEEDED,
    MIDI_ERR_INVALID_PARAMETER,
    MIDI_ERR_ARITHMETIC_OVERFLOW,
    MIDI_ERR_TRACK_LENGTH_MISMATCH,
    MIDI_ERR_ALLOC
} midi_error_t;

const char *midi_error_str(midi_error_t err);

/* Volatile-zero `len` bytes, free `*buf`, and set `*buf = NULL` (idempotent). */
void midi_free_bytes(uint8_t **buf, size_t len);

/* ---- Strict 4-Byte VLQ Codec --------------------------------------------- */

typedef struct {
    uint32_t value;
    uint8_t consumed;
} midi_vlq_decoded_t;

midi_error_t midi_encode_vlq(uint32_t value,
                             uint8_t out_buf[MIDI_MAX_VLQ_BYTES],
                             size_t *out_len);

midi_error_t midi_decode_vlq(const uint8_t *input,
                             size_t input_len,
                             midi_vlq_decoded_t *out);

/* ---- MIDI 1.0 Channel, SysEx & Meta Types -------------------------------- */

typedef enum {
    MIDI_CH_NOTE_OFF = 0,
    MIDI_CH_NOTE_ON,
    MIDI_CH_POLY_AFTERTOUCH,
    MIDI_CH_CONTROL_CHANGE,
    MIDI_CH_PROGRAM_CHANGE,
    MIDI_CH_CHANNEL_PRESSURE,
    MIDI_CH_PITCH_BEND
} midi_channel_msg_kind_t;

typedef struct {
    midi_channel_msg_kind_t kind;
    uint8_t channel;
    uint8_t data1;       /* note, controller, program, or pressure */
    uint8_t data2;       /* velocity, pressure, or CC value */
    uint16_t pitch_bend; /* 0..=16383 for MIDI_CH_PITCH_BEND */
} midi_channel_msg_t;

typedef enum {
    MIDI_SYSEX_F0 = 0,
    MIDI_SYSEX_F7 = 1
} midi_sysex_kind_t;

typedef enum {
    MIDI_META_END_OF_TRACK = 0,
    MIDI_META_SET_TEMPO,
    MIDI_META_TIME_SIGNATURE,
    MIDI_META_KEY_SIGNATURE,
    MIDI_META_TRACK_NAME,
    MIDI_META_OTHER
} midi_meta_kind_t;

typedef struct {
    midi_meta_kind_t kind;
    uint8_t meta_type;
    uint32_t microseconds_per_quarter;
    uint8_t numerator;
    uint8_t denominator_pow2;
    uint8_t clocks_per_click;
    uint8_t thirty_seconds_per_quarter;
    int8_t sharps_flats;
    uint8_t is_minor;
    uint8_t *data;
    size_t data_len;
} midi_meta_event_t;

typedef enum {
    MIDI_EVENT_CHANNEL = 0,
    MIDI_EVENT_SYSEX,
    MIDI_EVENT_META
} midi_event_kind_t;

typedef struct {
    uint32_t delta_ticks;
    midi_event_kind_t kind;
    midi_channel_msg_t channel_msg;
    midi_sysex_kind_t sysex_kind;
    uint8_t meta_type;
    uint8_t *data;
    size_t data_len;
} midi_event_t;

midi_error_t midi_validate_channel(uint8_t channel);
midi_error_t midi_validate_data7(uint8_t value);
midi_error_t midi_validate_pitch_bend_14(uint16_t value);

midi_error_t midi_channel_msg_validate(const midi_channel_msg_t *msg);
midi_error_t midi_channel_msg_status_byte(const midi_channel_msg_t *msg,
                                          uint8_t *out_status);
midi_error_t midi_channel_msg_encode(const midi_channel_msg_t *msg,
                                     uint8_t out_buf[3],
                                     size_t *out_len);

midi_error_t midi_event_validate(const midi_event_t *ev);
void midi_events_destroy(midi_event_t **events, size_t count);

midi_error_t midi_meta_from_raw(uint8_t meta_type,
                                const uint8_t *data,
                                size_t data_len,
                                midi_meta_event_t *out);
midi_error_t midi_meta_to_raw(const midi_meta_event_t *meta,
                              uint8_t *out_meta_type,
                              uint8_t **out_data,
                              size_t *out_len);
void midi_meta_free(midi_meta_event_t *meta);

/* ---- Standard MIDI File (SMF Type 0 / 1 / 2) ----------------------------- */

typedef enum {
    MIDI_SMF_SINGLE_TRACK = 0,
    MIDI_SMF_MULTI_TRACK_SYNC = 1,
    MIDI_SMF_MULTI_TRACK_ASYNC = 2
} midi_smf_format_t;

typedef enum {
    MIDI_SMPTE_24 = 0,
    MIDI_SMPTE_25,
    MIDI_SMPTE_29_DROP,
    MIDI_SMPTE_30
} midi_smpte_fps_t;

typedef enum {
    MIDI_DIV_PPQN = 0,
    MIDI_DIV_SMPTE = 1
} midi_division_kind_t;

typedef struct {
    midi_division_kind_t kind;
    uint16_t ppqn;
    midi_smpte_fps_t smpte_fps;
    uint8_t ticks_per_frame;
} midi_time_division_t;

typedef struct {
    midi_event_t *events;
    size_t event_count;
    size_t event_capacity;
} midi_track_t;

typedef struct {
    midi_smf_format_t format;
    midi_time_division_t division;
    midi_track_t *tracks;
    size_t track_count;
} midi_file_t;

midi_error_t midi_time_division_from_u16(uint16_t raw,
                                         midi_time_division_t *out);
midi_error_t midi_time_division_to_u16(const midi_time_division_t *div,
                                       uint16_t *out_raw);

midi_error_t midi_file_create(midi_smf_format_t format,
                              midi_time_division_t division,
                              size_t track_count,
                              midi_file_t **out_file);
void midi_file_destroy(midi_file_t **file);

midi_error_t midi_track_push_channel(midi_track_t *track,
                                     uint32_t delta_ticks,
                                     const midi_channel_msg_t *msg);
midi_error_t midi_track_push_sysex(midi_track_t *track,
                                   uint32_t delta_ticks,
                                   midi_sysex_kind_t kind,
                                   const uint8_t *data,
                                   size_t len);
midi_error_t midi_track_push_meta(midi_track_t *track,
                                  uint32_t delta_ticks,
                                  uint8_t meta_type,
                                  const uint8_t *data,
                                  size_t len);

midi_error_t midi_file_validate(const midi_file_t *file);
midi_error_t midi_parse_smf(const uint8_t *bytes,
                            size_t len,
                            midi_file_t **out_file);
midi_error_t midi_encode_smf(const midi_file_t *file,
                             uint8_t **out_bytes,
                             size_t *out_len);

/* ---- MPE (MIDI Polyphonic Expression) & Microtonal Glide ----------------- */

typedef enum {
    MIDI_MPE_LOWER = 0,
    MIDI_MPE_UPPER = 1
} midi_mpe_zone_kind_t;

typedef struct {
    midi_mpe_zone_kind_t kind;
    uint8_t member_channels;
    uint8_t member_pitch_bend_range_semitones;
    uint8_t master_pitch_bend_range_semitones;
} midi_mpe_zone_config_t;

typedef struct {
    int has_lower;
    midi_mpe_zone_config_t lower;
    int has_upper;
    midi_mpe_zone_config_t upper;
} midi_mpe_config_t;

typedef struct {
    uint8_t channel;
    uint8_t active;
    uint8_t note;
    uint8_t velocity;
    uint16_t pitch_bend_14;
    uint8_t slide_cc74;
    uint8_t pressure;
} midi_mpe_member_state_t;

typedef struct {
    midi_mpe_config_t config;
    midi_mpe_member_state_t channels[16];
    uint8_t rpn_msb[16];
    uint8_t rpn_lsb[16];
} midi_mpe_processor_t;

midi_error_t midi_validate_bend_range(uint8_t semitones);

midi_error_t midi_mpe_zone_init(midi_mpe_zone_kind_t kind,
                                uint8_t member_channels,
                                midi_mpe_zone_config_t *out);
midi_error_t midi_mpe_zone_with_bend_ranges(midi_mpe_zone_config_t *zone,
                                            uint8_t member_semitones,
                                            uint8_t master_semitones);
midi_error_t midi_mpe_zone_master_channel(const midi_mpe_zone_config_t *zone,
                                          uint8_t *out_ch);
int midi_mpe_zone_contains_member(const midi_mpe_zone_config_t *zone,
                                  uint8_t channel);

midi_error_t midi_mpe_config_init(const midi_mpe_zone_config_t *lower,
                                  const midi_mpe_zone_config_t *upper,
                                  midi_mpe_config_t *out);
void midi_mpe_config_default_lower_15(midi_mpe_config_t *out);
midi_error_t midi_mpe_config_bend_range_for_channel(const midi_mpe_config_t *cfg,
                                                    uint8_t channel,
                                                    uint8_t *out_range);
midi_error_t midi_mpe_encode_mcm_messages(const midi_mpe_zone_config_t *zone,
                                          midi_channel_msg_t out_msgs[3]);

midi_error_t midi_mpe_pitch_bend_cents_x1000(uint16_t bend_14,
                                             uint8_t bend_range_semitones,
                                             int64_t *out_cents_x1000);
midi_error_t midi_mpe_pitch_bend_semitones(uint16_t bend_14,
                                           uint8_t bend_range_semitones,
                                           double *out_semitones);
midi_error_t midi_mpe_note_frequency_hz(uint8_t note,
                                        uint16_t bend_14,
                                        uint8_t bend_range_semitones,
                                        double a4_hz,
                                        double *out_hz);
midi_error_t midi_semitones_to_pitch_bend_14(double semitones_offset,
                                             uint8_t bend_range_semitones,
                                             uint16_t *out_bend);
midi_error_t midi_encode_meend_glide(uint8_t channel,
                                     double start_semitones,
                                     double end_semitones,
                                     uint8_t bend_range_semitones,
                                     size_t steps,
                                     uint32_t step_delta_ticks,
                                     midi_event_t **out_events,
                                     size_t *out_count);

midi_error_t midi_mpe_processor_create(const midi_mpe_config_t *config,
                                       midi_mpe_processor_t **out_proc);
void midi_mpe_processor_destroy(midi_mpe_processor_t **proc);
midi_error_t midi_mpe_processor_process(midi_mpe_processor_t *proc,
                                        const midi_channel_msg_t *msg);
midi_error_t midi_mpe_processor_channel_state(const midi_mpe_processor_t *proc,
                                              uint8_t channel,
                                              midi_mpe_member_state_t *out_state);
midi_error_t midi_mpe_processor_active_channels(const midi_mpe_processor_t *proc,
                                                midi_mpe_member_state_t out_states[16],
                                                size_t *out_count);

/* ---- Exact Tempo-Map & Timing Conversions -------------------------------- */

typedef struct {
    uint64_t tick;
    uint32_t microseconds_per_quarter;
} midi_tempo_change_t;

typedef struct {
    uint16_t ticks_per_quarter;
    midi_tempo_change_t *changes;
    size_t change_count;
} midi_tempo_map_t;

midi_error_t midi_validate_ppqn(uint16_t ppqn);
midi_error_t midi_validate_tempo_us(uint32_t us_per_quarter);
midi_error_t midi_validate_sample_rate(uint32_t sample_rate_hz);
midi_error_t midi_bpm_to_us_per_quarter(double bpm, uint32_t *out_us);

midi_error_t midi_ticks_to_micros_checked(uint64_t delta_ticks,
                                          uint16_t ppqn,
                                          uint32_t us_per_quarter,
                                          uint64_t *out_micros);
midi_error_t midi_ticks_to_samples_checked(uint64_t delta_ticks,
                                           uint16_t ppqn,
                                           uint32_t us_per_quarter,
                                           uint32_t sample_rate_hz,
                                           uint64_t *out_samples);
midi_error_t midi_micros_to_ticks_checked(uint64_t micros,
                                          uint16_t ppqn,
                                          uint32_t us_per_quarter,
                                          uint64_t *out_ticks);
midi_error_t midi_samples_to_ticks_checked(uint64_t samples,
                                           uint16_t ppqn,
                                           uint32_t us_per_quarter,
                                           uint32_t sample_rate_hz,
                                           uint64_t *out_ticks);

midi_error_t midi_tempo_map_create(uint16_t ppqn,
                                   const midi_tempo_change_t *changes,
                                   size_t change_count,
                                   midi_tempo_map_t **out_map);
midi_error_t midi_tempo_map_from_midi_file(const midi_file_t *file,
                                           midi_tempo_map_t **out_map);
void midi_tempo_map_destroy(midi_tempo_map_t **map);

midi_error_t midi_tempo_map_tick_to_micros(const midi_tempo_map_t *map,
                                           uint64_t tick,
                                           uint64_t *out_micros);
midi_error_t midi_tempo_map_tick_to_samples(const midi_tempo_map_t *map,
                                            uint64_t tick,
                                            uint32_t sample_rate_hz,
                                            uint64_t *out_samples);
midi_error_t midi_tempo_map_micros_to_tick(const midi_tempo_map_t *map,
                                           uint64_t micros,
                                           uint64_t *out_tick);
midi_error_t midi_tempo_map_samples_to_tick(const midi_tempo_map_t *map,
                                            uint64_t samples,
                                            uint32_t sample_rate_hz,
                                            uint64_t *out_tick);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* MIDI_CORE_H */

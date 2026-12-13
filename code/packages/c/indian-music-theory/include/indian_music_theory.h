/*
 * indian_music_theory.h - IND01 Indian Classical Music Theory (pure ISO C17).
 * ---------------------------------------------------------------------------
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm) matching
 * the Rust `indian-music-theory` (`IND01`) and `indian-music-theory.warrant`
 * contracts:
 * - Exact-rational 22-Shruti tuning & checked arithmetic (`imt_shruti_*`, `imt_rational_*`)
 * - Bounded, zero-regex Scala (`.scl`) parser & exporter (`imt_parse_scl*`, `imt_export_22_shruti_scl`)
 * - 10 Hindustani Thaats, algorithmic 72 Carnatic Melakartas, & 17 canonical Ragas
 * - 12 canonical Talas, Laya/Layakari, & deterministic Tihai solver
 * - Microtonal ornament curve generators (Meend, Gamaka, Andolan, Kan-Swar)
 * - Bounded MIDI 1.0 / MPE byte-stream exporter (`+-48` semitone default, up to `+-96`)
 *
 * Security & Memory Contract:
 * - All heap-returning constructors initialize `*out = NULL` first and clean
 *   up leak-free on any error path (CWE-401).
 * - All `*_destroy(&ptr)` functions volatile-zero internal buffers and structs
 *   via `volatile unsigned char *`, free memory, and set `*ptr = NULL`
 *   idempotently (CWE-415 / CWE-416).
 * - All `*_default_config()` functions zero-initialize via `memset(&cfg, 0, sizeof(cfg))`
 *   before setting fields; never `memcmp` structs with padding (CWE-908).
 * - Pre-flight pointer, count, capacity, enum-domain, index, and `uintptr_t`
 *   byte-range overlap validation BEFORE indexing or scanning any buffer.
 */
#ifndef CA_INDIAN_MUSIC_THEORY_H
#define CA_INDIAN_MUSIC_THEORY_H

#include <float.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ================================================================== */
/* IND01 Defensive Bounds & Constants                                 */
/* ================================================================== */

#define IMT_SHRUTI_COUNT                   ((size_t)22u)
#define IMT_MIN_SA_HZ                      20.0
#define IMT_MAX_SA_HZ                      2000.0
#define IMT_DEFAULT_SA_HZ                  261.6255653005986
#define IMT_MIN_OCTAVE_SHIFT               (-8)
#define IMT_MAX_OCTAVE_SHIFT               8

#define IMT_MAX_SCL_BYTES                  ((size_t)65536u)
#define IMT_MAX_SCL_DEGREES                ((size_t)128u)
#define IMT_MAX_SCL_CENTS                  12000.0
#define IMT_MAX_SCL_DESCRIPTION_BYTES      ((size_t)512u)

#define IMT_THAAT_COUNT                    ((size_t)10u)
#define IMT_MELAKARTA_COUNT                ((uint8_t)72u)
#define IMT_CHAKRA_COUNT                   ((size_t)12u)
#define IMT_CANONICAL_RAGA_COUNT           ((size_t)17u)
#define IMT_CANONICAL_TALA_COUNT           ((size_t)12u)
#define IMT_MAX_RAGA_STEPS                 ((size_t)4096u)

#define IMT_MAX_TALA_BEATS                 UINT64_C(1000000)
#define IMT_MAX_TIHAI_BEATS                UINT64_C(1000000)
#define IMT_MAX_TIHAI_RESULTS              ((size_t)4096u)

#define IMT_MAX_CURVE_POINTS               ((size_t)65536u)
#define IMT_MAX_ORNAMENT_DURATION_SECONDS  60.0
#define IMT_MAX_ORNAMENT_CENTS             4800.0
#define IMT_MAX_MODULATION_RATE_HZ         50.0

#define IMT_DEFAULT_MPE_BEND_RANGE_ST      ((uint8_t)48u)
#define IMT_MAX_MPE_BEND_RANGE_ST          ((uint8_t)96u)
#define IMT_MIDI_PITCH_BEND_CENTER         ((uint16_t)8192u)
#define IMT_MIDI_PITCH_BEND_MAX            ((uint16_t)16383u)
#define IMT_MAX_MPE_EVENTS                 ((size_t)65536u)
#define IMT_MAX_MPE_BYTES                  ((size_t)1048576u)

#define IMT_MAX_ERROR_MESSAGE_BYTES        ((size_t)256u)
#define IMT_SUBNORMAL_THRESHOLD            1.0e-30

/* ================================================================== */
/* Error Taxonomy & Hygiene Helpers                                   */
/* ================================================================== */

typedef enum {
    IMT_OK                    = 0,
    IMT_ERR_INVALID_INPUT     = 1,
    IMT_ERR_OVERFLOW          = 2,
    IMT_ERR_MALFORMED_SCALE   = 3,
    IMT_ERR_CAPACITY_EXCEEDED = 4,
    IMT_ERR_NULL_POINTER      = 5,
    IMT_ERR_ALLOC             = 6
} imt_error_t;

const char *imt_error_str(imt_error_t err);

imt_error_t imt_bound_error_message(const char *msg, size_t msg_len,
                                    char *out_buf, size_t out_cap,
                                    size_t *out_len);

imt_error_t imt_flush_denormal(double x, double *out);
imt_error_t imt_narrow_f32(double x, float *out);

/* ================================================================== */
/* Portable 128-bit Unsigned Integer & GCD Helpers (No __int128)      */
/* ================================================================== */

typedef struct {
    uint64_t hi;
    uint64_t lo;
} imt_u128_t;

uint64_t imt_gcd_u64(uint64_t a, uint64_t b);
imt_u128_t imt_gcd_u128(imt_u128_t a, imt_u128_t b);

/* ================================================================== */
/* 1. 22-Shruti Exact-Rational Tuning Engine                          */
/* ================================================================== */

typedef struct {
    uint64_t num;
    uint64_t den;
} imt_rational_ratio_t;

typedef struct {
    uint8_t index;
    const char *name;
    const char *swara_symbol;
    imt_rational_ratio_t ratio;
} imt_shruti_info_t;

imt_error_t imt_validate_sa_hz(double sa_hz, double *out_sa_hz);

imt_error_t imt_rational_new(uint64_t num, uint64_t den, imt_rational_ratio_t *out);
imt_error_t imt_rational_checked_mul(imt_rational_ratio_t a, imt_rational_ratio_t b,
                                     imt_rational_ratio_t *out);
imt_error_t imt_rational_recip(imt_rational_ratio_t a, imt_rational_ratio_t *out);
imt_error_t imt_rational_checked_div(imt_rational_ratio_t a, imt_rational_ratio_t b,
                                     imt_rational_ratio_t *out);
imt_error_t imt_rational_normalize_to_octave(imt_rational_ratio_t a,
                                             imt_rational_ratio_t *out);
int imt_rational_cmp(imt_rational_ratio_t a, imt_rational_ratio_t b);
int imt_rational_equals(imt_rational_ratio_t a, imt_rational_ratio_t b);
double imt_rational_to_f64(imt_rational_ratio_t a);
double imt_rational_to_cents(imt_rational_ratio_t a);
imt_error_t imt_rational_to_frequency_hz(imt_rational_ratio_t a, double sa_hz,
                                         int32_t octave_shift, double *out_hz);

imt_error_t imt_shruti_ratio(uint8_t index, imt_rational_ratio_t *out);
imt_error_t imt_shruti_info(uint8_t index, imt_shruti_info_t *out);
imt_error_t imt_shruti_frequency_hz(uint8_t index, double sa_hz,
                                       int32_t octave_shift, double *out_hz);

/* ================================================================== */
/* 2. Bounded Scala (.scl) Scale Parser & Exporter                    */
/* ================================================================== */

typedef enum {
    IMT_SCL_PITCH_RATIO = 0,
    IMT_SCL_PITCH_CENTS = 1
} imt_scl_pitch_kind_t;

typedef struct {
    imt_scl_pitch_kind_t kind;
    imt_rational_ratio_t ratio;
    double cents;
} imt_scl_pitch_t;

double imt_scl_pitch_to_cents(imt_scl_pitch_t pitch);
double imt_scl_pitch_to_multiplier(imt_scl_pitch_t pitch);

typedef struct imt_scala_scale imt_scala_scale_t;

imt_error_t imt_parse_scl(const char *input, size_t len, imt_scala_scale_t **out);
imt_error_t imt_parse_scl_cstr(const char *cstr, imt_scala_scale_t **out);
imt_error_t imt_scala_scale_create(const char *description,
                                   const imt_scl_pitch_t *degrees,
                                   size_t degree_count,
                                   imt_scala_scale_t **out);
imt_error_t imt_scala_scale_clone(const imt_scala_scale_t *src, imt_scala_scale_t **out);
int imt_scala_scale_equals(const imt_scala_scale_t *a, const imt_scala_scale_t *b);
void imt_scala_scale_destroy(imt_scala_scale_t **scale);

const char *imt_scala_scale_description(const imt_scala_scale_t *scale);
size_t imt_scala_scale_degree_count(const imt_scala_scale_t *scale);
imt_error_t imt_scala_scale_degree(const imt_scala_scale_t *scale, size_t idx,
                                   imt_scl_pitch_t *out);
imt_error_t imt_scala_scale_period_multiplier(const imt_scala_scale_t *scale,
                                              double *out_mult);
imt_error_t imt_scala_scale_frequency_for_degree(const imt_scala_scale_t *scale,
                                                 double base_hz,
                                                 int32_t degree,
                                                 double *out_hz);
imt_error_t imt_export_22_shruti_scl(char *out_buf, size_t out_cap, size_t *out_len);

/* ================================================================== */
/* 3. Hindustani Thaats, 72 Carnatic Melakartas & Canonical Ragas     */
/* ================================================================== */

typedef enum {
    IMT_TRADITION_HINDUSTANI = 0,
    IMT_TRADITION_CARNATIC   = 1
} imt_tradition_t;

typedef enum {
    IMT_SWARA_SA         = 0,
    IMT_SWARA_KOMAL_RE   = 1,
    IMT_SWARA_SHUDDHA_RE = 2,
    IMT_SWARA_KOMAL_GA   = 3,
    IMT_SWARA_SHUDDHA_GA = 4,
    IMT_SWARA_SHUDDHA_MA = 5,
    IMT_SWARA_TIVRA_MA   = 6,
    IMT_SWARA_PA         = 7,
    IMT_SWARA_KOMAL_DHA  = 8,
    IMT_SWARA_SHUDDHA_DHA= 9,
    IMT_SWARA_KOMAL_NI   = 10,
    IMT_SWARA_SHUDDHA_NI = 11
} imt_swara_t;

typedef enum {
    IMT_THAAT_BILAWAL  = 0,
    IMT_THAAT_KALYAN   = 1,
    IMT_THAAT_KHAMAJ   = 2,
    IMT_THAAT_BHAIRAV  = 3,
    IMT_THAAT_POORVI   = 4,
    IMT_THAAT_MARWA    = 5,
    IMT_THAAT_KAFI     = 6,
    IMT_THAAT_ASAVARI  = 7,
    IMT_THAAT_BHAIRAVI = 8,
    IMT_THAAT_TODI     = 9
} imt_thaat_t;

typedef enum {
    IMT_RAGA_YAMAN            = 0,
    IMT_RAGA_BHAIRAV          = 1,
    IMT_RAGA_BHAIRAVI         = 2,
    IMT_RAGA_BHIMPALASI       = 3,
    IMT_RAGA_DARBARI_KANADA   = 4,
    IMT_RAGA_MALKAUNS         = 5,
    IMT_RAGA_BAGESHRI         = 6,
    IMT_RAGA_KHAMAJ           = 7,
    IMT_RAGA_TODI             = 8,
    IMT_RAGA_KALYANI          = 9,
    IMT_RAGA_SHANKARABHARANAM = 10,
    IMT_RAGA_KHARAHARAPRIYA   = 11,
    IMT_RAGA_MAYAMALAVAGOWLA  = 12,
    IMT_RAGA_MOHANAM          = 13,
    IMT_RAGA_HAMSADHWANI      = 14,
    IMT_RAGA_DESH             = 15,
    IMT_RAGA_BHOOPALI         = 16
} imt_raga_id_t;

typedef struct {
    imt_thaat_t thaat;
    const char *name;
    imt_swara_t swaras[7];
    uint8_t shruti_indices[7];
} imt_thaat_info_t;

typedef struct {
    uint8_t r;
    uint8_t g;
    uint8_t m;
    uint8_t d;
    uint8_t n;
} imt_melakarta_swaras_t;

typedef struct {
    uint8_t number;
    const char *name;
    uint8_t chakra_index;
    const char *chakra_name;
    imt_melakarta_swaras_t swaras;
    uint8_t shruti_indices[7];
} imt_melakarta_info_t;

typedef struct {
    imt_swara_t swara;
    uint8_t shruti_index;
    int8_t octave_offset;
} imt_swara_step_t;

typedef struct {
    imt_raga_id_t id;
    const char *name;
    imt_tradition_t tradition;
    int has_thaat;
    imt_thaat_t thaat;
    int has_melakarta;
    uint8_t melakarta;
    const imt_swara_step_t *aroha;
    size_t aroha_len;
    const imt_swara_step_t *avaroha;
    size_t avaroha_len;
    imt_swara_t vadi;
    imt_swara_t samvadi;
    const imt_swara_step_t *pakad;
    size_t pakad_len;
    const char *praahara;
} imt_raga_t;

const char *imt_swara_symbol(imt_swara_t swara);
imt_error_t imt_swara_default_shruti_index(imt_swara_t swara, uint8_t *out_idx);

imt_error_t imt_thaat_info(imt_thaat_t thaat, imt_thaat_info_t *out);
imt_error_t imt_thaat_by_index(size_t idx, imt_thaat_info_t *out);

const char *imt_chakra_name(size_t chakra_zero_idx);
const char *imt_melakarta_name(uint8_t number);

imt_error_t imt_melakarta_swaras(uint8_t number, imt_melakarta_swaras_t *out);
imt_error_t imt_melakarta_swaras_to_shruti_indices(imt_melakarta_swaras_t swaras,
                                                   uint8_t out_indices[7]);
imt_error_t imt_melakarta_info(uint8_t number, imt_melakarta_info_t *out);

imt_error_t imt_swara_step_ratio(imt_swara_step_t step, imt_rational_ratio_t *out);
imt_error_t imt_swara_step_frequency_hz(imt_swara_step_t step, double sa_hz,
                                        int32_t base_octave, double *out_hz);

imt_error_t imt_get_raga(imt_raga_id_t id, imt_raga_t *out);
imt_error_t imt_raga_by_index(size_t idx, imt_raga_t *out);
imt_error_t imt_find_raga_by_name(const char *name, size_t len, imt_raga_t *out);
imt_error_t imt_find_raga_by_name_cstr(const char *name, imt_raga_t *out);
imt_error_t imt_raga_aroha_frequencies(const imt_raga_t *raga, double sa_hz,
                                       double *out_freqs, size_t out_cap,
                                       size_t *out_len);
imt_error_t imt_raga_avaroha_frequencies(const imt_raga_t *raga, double sa_hz,
                                         double *out_freqs, size_t out_cap,
                                         size_t *out_len);

/* ================================================================== */
/* 4. Tala Engine & Deterministic Tihai Solver                        */
/* ================================================================== */

typedef enum {
    IMT_MARKER_SAM   = 0,
    IMT_MARKER_TALI  = 1,
    IMT_MARKER_KHALI = 2,
    IMT_MARKER_BEAT  = 3
} imt_beat_marker_kind_t;

typedef struct {
    imt_beat_marker_kind_t kind;
    uint8_t clap_number;
} imt_beat_marker_t;

typedef enum {
    IMT_ANGA_VIBHAG    = 0,
    IMT_ANGA_LAGHU     = 1,
    IMT_ANGA_DRUTAM    = 2,
    IMT_ANGA_ANUDRUTAM = 3,
    IMT_ANGA_CHAPU     = 4
} imt_anga_kind_t;

typedef struct {
    imt_anga_kind_t kind;
    uint8_t laghu_beats;
} imt_anga_t;

typedef struct {
    uint8_t beats;
    imt_beat_marker_t start_marker;
    imt_anga_t anga;
} imt_tala_division_t;

typedef enum {
    IMT_LAYA_VILAMBIT = 0,
    IMT_LAYA_MADHYA   = 1,
    IMT_LAYA_DRUT     = 2
} imt_laya_t;

typedef enum {
    IMT_LAYAKARI_BARABAR = 0,
    IMT_LAYAKARI_DUGUN   = 1,
    IMT_LAYAKARI_TIGUN   = 2,
    IMT_LAYAKARI_CHAUGUN = 3,
    IMT_LAYAKARI_AADI    = 4,
    IMT_LAYAKARI_KUADI   = 5,
    IMT_LAYAKARI_BIADI   = 6
} imt_layakari_t;

typedef enum {
    IMT_TALA_TEENTAL         = 0,
    IMT_TALA_EKTAAL          = 1,
    IMT_TALA_JHAPTAAL        = 2,
    IMT_TALA_RUPAK           = 3,
    IMT_TALA_DADRA           = 4,
    IMT_TALA_KEHERWA         = 5,
    IMT_TALA_ADA_CHAUTAAL    = 6,
    IMT_TALA_DHAMAR          = 7,
    IMT_TALA_ADI_TALA        = 8,
    IMT_TALA_RUPAKA_CARNATIC = 9,
    IMT_TALA_MISRA_CHAPU     = 10,
    IMT_TALA_KHANDA_CHAPU    = 11
} imt_tala_id_t;

typedef struct {
    imt_tala_id_t id;
    const char *name;
    uint8_t total_beats;
    const imt_tala_division_t *divisions;
    size_t divisions_len;
} imt_tala_t;

typedef struct {
    uint64_t total_span;
    uint64_t cycles_spanned;
    uint64_t start_beat;
} imt_tihai_plan_t;

typedef struct {
    uint64_t phrase_beats;
    uint64_t gap_beats;
    imt_tihai_plan_t plan;
} imt_tihai_candidate_t;

typedef struct imt_tihai_list imt_tihai_list_t;

imt_error_t imt_laya_default_bpm(imt_laya_t laya, double *out_bpm);
imt_error_t imt_layakari_ratio(imt_layakari_t layakari, imt_rational_ratio_t *out);

imt_error_t imt_get_tala(imt_tala_id_t id, imt_tala_t *out);
imt_error_t imt_tala_by_index(size_t idx, imt_tala_t *out);
imt_error_t imt_tala_beat_markers(const imt_tala_t *tala,
                                  imt_beat_marker_t *out_markers,
                                  size_t out_cap,
                                  size_t *out_len);
imt_error_t imt_tala_cycle_duration_seconds(const imt_tala_t *tala,
                                            double bpm,
                                            imt_layakari_t layakari,
                                            double *out_secs);

imt_error_t imt_tihai_solve(uint64_t total_beats, uint64_t phrase_beats,
                            uint64_t gap_beats, imt_tihai_plan_t *out);
imt_error_t imt_find_tihai_candidates(uint64_t total_beats,
                                      uint64_t max_cycles,
                                      uint64_t max_gap,
                                      int exact_sam_start_only,
                                      imt_tihai_list_t **out);
size_t imt_tihai_list_len(const imt_tihai_list_t *list);
imt_error_t imt_tihai_list_get(const imt_tihai_list_t *list, size_t idx,
                               imt_tihai_candidate_t *out);
void imt_tihai_list_destroy(imt_tihai_list_t **list);

/* ================================================================== */
/* 5. Microtonal Ornament Curves                                      */
/* ================================================================== */

typedef struct {
    double time_seconds;
    double pitch_cents;
    uint8_t timbre_cc74;
    uint8_t pressure;
} imt_curve_point_t;

typedef enum {
    IMT_MEEND_LINEAR          = 0,
    IMT_MEEND_SMOOTH_COSINE   = 1,
    IMT_MEEND_EASED_QUADRATIC = 2
} imt_meend_kind_t;

typedef struct {
    double start_cents;
    double end_cents;
    double duration_seconds;
    size_t sample_count;
    imt_meend_kind_t kind;
} imt_meend_config_t;

typedef struct {
    double center_cents;
    double depth_cents;
    double rate_hz;
    double duration_seconds;
    size_t sample_count;
} imt_gamaka_config_t;

typedef struct {
    double center_cents;
    double depth_cents;
    double rate_hz;
    double duration_seconds;
    size_t sample_count;
} imt_andolan_config_t;

typedef struct {
    double grace_cents;
    double main_cents;
    double grace_fraction;
    double duration_seconds;
    size_t sample_count;
} imt_kan_swar_config_t;

typedef struct imt_curve imt_curve_t;

imt_meend_config_t imt_meend_default_config(void);
imt_gamaka_config_t imt_gamaka_default_config(void);
imt_andolan_config_t imt_andolan_default_config(void);
imt_kan_swar_config_t imt_kan_swar_default_config(void);

imt_error_t imt_generate_meend_curve(double start_cents, double end_cents,
                                     double duration_seconds, size_t sample_count,
                                     imt_meend_kind_t kind, imt_curve_t **out);
imt_error_t imt_generate_meend_curve_from_config(const imt_meend_config_t *cfg,
                                                 imt_curve_t **out);

imt_error_t imt_generate_gamaka_curve(double center_cents, double depth_cents,
                                      double rate_hz, double duration_seconds,
                                      size_t sample_count, imt_curve_t **out);
imt_error_t imt_generate_gamaka_curve_from_config(const imt_gamaka_config_t *cfg,
                                                  imt_curve_t **out);

imt_error_t imt_generate_andolan_curve(double center_cents, double depth_cents,
                                       double rate_hz, double duration_seconds,
                                       size_t sample_count, imt_curve_t **out);
imt_error_t imt_generate_andolan_curve_from_config(const imt_andolan_config_t *cfg,
                                                   imt_curve_t **out);

imt_error_t imt_generate_kan_swar_curve(double grace_cents, double main_cents,
                                        double grace_fraction, double duration_seconds,
                                        size_t sample_count, imt_curve_t **out);
imt_error_t imt_generate_kan_swar_curve_from_config(const imt_kan_swar_config_t *cfg,
                                                    imt_curve_t **out);

imt_error_t imt_curve_clone(const imt_curve_t *src, imt_curve_t **out);
int imt_curve_equals(const imt_curve_t *a, const imt_curve_t *b);
void imt_curve_destroy(imt_curve_t **curve);
size_t imt_curve_len(const imt_curve_t *curve);
imt_error_t imt_curve_get(const imt_curve_t *curve, size_t idx, imt_curve_point_t *out);
const imt_curve_point_t *imt_curve_data(const imt_curve_t *curve);

/* ================================================================== */
/* 6. Self-Contained MIDI 1.0 / MPE Exporter                          */
/* ================================================================== */

typedef struct {
    uint16_t value;
} imt_pitch_bend14_t;

typedef enum {
    IMT_MPE_CONFIGURATION      = 0,
    IMT_MPE_RPN_PITCH_BEND_RNG = 1,
    IMT_MPE_NOTE_ON            = 2,
    IMT_MPE_NOTE_OFF           = 3,
    IMT_MPE_PITCH_BEND         = 4,
    IMT_MPE_SLIDE_CC74         = 5,
    IMT_MPE_CHANNEL_PRESSURE   = 6
} imt_mpe_event_kind_t;

typedef struct {
    imt_mpe_event_kind_t kind;
    uint8_t channel;
    uint8_t data1;
    uint8_t data2;
    uint16_t value_14bit;
} imt_mpe_event_t;

typedef struct {
    uint8_t member_channel;
    uint8_t base_midi_note;
    uint8_t velocity;
    uint8_t bend_range_semitones;
} imt_mpe_export_config_t;

typedef struct imt_mpe_stream imt_mpe_stream_t;
typedef struct imt_midi_bytes imt_midi_bytes_t;

imt_mpe_export_config_t imt_mpe_export_default_config(void);

imt_error_t imt_mpe_pitch_bend_14bit(int64_t cents, uint8_t bend_range_semitones,
                                     uint16_t *out);
imt_error_t imt_mpe_pitch_bend_14bit_record(int64_t cents, uint8_t bend_range_semitones,
                                            imt_pitch_bend14_t *out);
imt_error_t imt_mpe_pitch_bend_14bit_f64(double cents, uint8_t bend_range_semitones,
                                         uint16_t *out);

imt_error_t imt_configure_lower_zone(uint8_t member_channels,
                                     uint8_t bend_range_semitones,
                                     imt_mpe_stream_t **out);
imt_error_t imt_export_ornament_note(uint8_t member_channel,
                                     uint8_t base_midi_note,
                                     uint8_t velocity,
                                     const imt_curve_point_t *curve,
                                     size_t curve_len,
                                     uint8_t bend_range_semitones,
                                     imt_mpe_stream_t **out);
imt_error_t imt_export_ornament_note_from_config(const imt_mpe_export_config_t *cfg,
                                                 const imt_curve_t *curve,
                                                 imt_mpe_stream_t **out);

imt_error_t imt_mpe_stream_clone(const imt_mpe_stream_t *src, imt_mpe_stream_t **out);
int imt_mpe_stream_equals(const imt_mpe_stream_t *a, const imt_mpe_stream_t *b);
void imt_mpe_stream_destroy(imt_mpe_stream_t **stream);
size_t imt_mpe_stream_len(const imt_mpe_stream_t *stream);
imt_error_t imt_mpe_stream_get(const imt_mpe_stream_t *stream, size_t idx,
                               imt_mpe_event_t *out);
const imt_mpe_event_t *imt_mpe_stream_data(const imt_mpe_stream_t *stream);

imt_error_t imt_encode_midi_messages(const imt_mpe_event_t *events,
                                     size_t event_count,
                                     imt_midi_bytes_t **out);
imt_error_t imt_encode_midi_messages_into(const imt_mpe_event_t *events,
                                          size_t event_count,
                                          uint8_t *out_bytes,
                                          size_t out_cap,
                                          size_t *out_len);

imt_error_t imt_midi_bytes_clone(const imt_midi_bytes_t *src, imt_midi_bytes_t **out);
int imt_midi_bytes_equals(const imt_midi_bytes_t *a, const imt_midi_bytes_t *b);
void imt_midi_bytes_destroy(imt_midi_bytes_t **buf);
size_t imt_midi_bytes_len(const imt_midi_bytes_t *buf);
const uint8_t *imt_midi_bytes_data(const imt_midi_bytes_t *buf);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* CA_INDIAN_MUSIC_THEORY_H */

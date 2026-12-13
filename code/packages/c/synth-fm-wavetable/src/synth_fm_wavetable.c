/*
 * synth_fm_wavetable.c — SYN02 6-Operator FM/PM & Mip-Mapped Wavetable Synth (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, exp, ln, pow2, tanh,
 * floor, ceil, round, rem_euclid) are implemented in pure IEEE-754 double
 * precision.
 */
#include "synth_fm_wavetable.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define SYN_PI        3.14159265358979323846264338327950288
#define SYN_TAU       6.28318530717958647692528676655900577
#define SYN_PIO2      1.57079632679489661923132169163975144
#define SYN_PIO4      0.78539816339744830961566084581987572
#define SYN_INV_PIO2  0.63661977236758134307553505349005745
#define SYN_LN2       0.69314718055994530941723212145817657
#define SYN_SQRT2     1.41421356237309504880168872420969808

static int syn_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int syn_isfinite_f(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double syn_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static float syn_abs_f(float x) {
    return x < 0.0f ? -x : x;
}

static double syn_canon_zero_d(double x) {
    return x == 0.0 ? 0.0 : x;
}

static double syn_min_d(double a, double b) {
    return a <= b ? a : b;
}

static double syn_max_d(double a, double b) {
    return a >= b ? a : b;
}

static double syn_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static size_t syn_min_sz(size_t a, size_t b) {
    return a <= b ? a : b;
}

static double syn_floor(double x) {
    double t;
    if (!syn_isfinite_d(x)) {
        return x;
    }
    if (syn_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x < t) ? (t - 1.0) : t;
}

static double syn_round(double x) {
    double ax;
    double fl;
    double frac;
    double r;
    if (!syn_isfinite_d(x)) {
        return x;
    }
    ax = syn_abs_d(x);
    if (ax >= 4503599627370496.0) {
        return x;
    }
    fl = syn_floor(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

static double syn_rem_euclid(double x, double m) {
    double q;
    double r;
    if (!syn_isfinite_d(x) || !syn_isfinite_d(m) || m <= 0.0) {
        return 0.0;
    }
    if (syn_abs_d(x / m) >= 4503599627370496.0) {
        return 0.0;
    }
    q = syn_floor(x / m);
    r = x - q * m;
    if (r < 0.0) {
        r += m;
    }
    if (r >= m) {
        r -= m;
    }
    if (r < 0.0 || r >= m) {
        r = 0.0;
    }
    return syn_canon_zero_d(r);
}

static void syn_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!syn_isfinite_d(x) || syn_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (syn_abs_d(x) > 1.0e6) {
        int64_t turns = (int64_t)(x / SYN_TAU);
        x -= (double)turns * SYN_TAU;
    }

    q_raw = x * SYN_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > SYN_PIO2) {
        r -= SYN_PIO2;
        q += 1;
    } else if (r < -SYN_PIO2) {
        r += SYN_PIO2;
        q -= 1;
    }
    z = r * r;

    s = 1.0 / 355687428096000.0;
    s = -1.0 / 1307674368000.0 + z * s;
    s = 1.0 / 6227020800.0 + z * s;
    s = -1.0 / 39916800.0 + z * s;
    s = 1.0 / 362880.0 + z * s;
    s = -1.0 / 5040.0 + z * s;
    s = 1.0 / 120.0 + z * s;
    s = -1.0 / 6.0 + z * s;
    s = r + r * z * s;

    c = -1.0 / 6402373705728000.0;
    c = 1.0 / 20922789888000.0 + z * c;
    c = -1.0 / 87178291200.0 + z * c;
    c = 1.0 / 479001600.0 + z * c;
    c = -1.0 / 3628800.0 + z * c;
    c = 1.0 / 40320.0 + z * c;
    c = -1.0 / 720.0 + z * c;
    c = 1.0 / 24.0 + z * c;
    c = 1.0 - 0.5 * z + z * z * c;

    quad = (int)(q & 3);
    if (quad < 0) {
        quad += 4;
    }
    switch (quad) {
        case 0:  *sin_out = s;  *cos_out = c;  break;
        case 1:  *sin_out = c;  *cos_out = -s; break;
        case 2:  *sin_out = -s; *cos_out = -c; break;
        default: *sin_out = -c; *cos_out = s;  break;
    }
}

static double syn_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    syn_sincos(x, &s, &c);
    return s;
}

static double syn_cos(double x) {
    double s = 0.0;
    double c = 1.0;
    syn_sincos(x, &s, &c);
    return c;
}

static double syn_pow2i(int k) {
    double result = 1.0;
    double base = k < 0 ? 0.5 : 2.0;
    unsigned int n = k < 0 ? (unsigned int)(-(k + 1)) + 1u : (unsigned int)k;
    while (n > 0u) {
        if ((n & 1u) != 0u) {
            result *= base;
        }
        n >>= 1u;
        if (n > 0u) {
            base *= base;
        }
    }
    return result;
}

static double syn_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!syn_isfinite_d(x)) {
        return x;
    }
    if (x == 0.0) {
        return 1.0;
    }
    if (x < -745.13321910194) {
        return 0.0;
    }
    if (x > 709.782712893384) {
        return DBL_MAX;
    }
    kf = x * INV_LN2;
    k = (int)(kf >= 0.0 ? (kf + 0.5) : (kf - 0.5));
    r = (x - (double)k * C1) - (double)k * C2;
    for (i = 1; i <= 20; ++i) {
        term *= r / (double)i;
        sum += term;
    }
    if (k >= 1024) {
        double v = (sum * syn_pow2i(1023)) * 2.0;
        return syn_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * syn_pow2i(k);
}

static double syn_pow2(double x) {
    int k;
    double f;
    if (!syn_isfinite_d(x)) {
        return 0.0;
    }
    if (x < -1022.0) {
        return 0.0;
    }
    if (x > 1023.0) {
        return DBL_MAX;
    }
    k = (int)syn_round(x);
    f = x - (double)k;
    return syn_exp(f * SYN_LN2) * syn_pow2i(k);
}

static double syn_tanh(double x) {
    double ax;
    double t;
    if (!syn_isfinite_d(x)) {
        return x > 0.0 ? 1.0 : -1.0;
    }
    ax = syn_abs_d(x);
    if (ax < 1.0e-4) {
        double x2 = ax * ax;
        t = ax * (1.0 - x2 * (1.0 / 3.0 - x2 * (2.0 / 15.0 - x2 * (17.0 / 315.0))));
    } else if (ax >= 20.0) {
        t = 1.0;
    } else {
        double em2 = syn_exp(-2.0 * ax);
        t = (1.0 - em2) / (1.0 + em2);
    }
    return x < 0.0 ? -t : t;
}

/* ================================================================== */
/* Checked Arithmetic & Volatile Memory Zeroing (CWE-190 / CWE-401)   */
/* ================================================================== */

static int checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > (SIZE_MAX / a)) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static void secure_zero_bytes(void *ptr, size_t byte_len) {
    volatile unsigned char *vp = (volatile unsigned char *)ptr;
    size_t i;
    if (vp == NULL) {
        return;
    }
    for (i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

static double *alloc_doubles(size_t count) {
    size_t bytes = 0u;
    double *p;
    if (count == 0u) {
        return NULL;
    }
    if (!checked_mul_size(count, sizeof(double), &bytes)) {
        return NULL;
    }
    p = (double *)calloc(count, sizeof(double));
    return p;
}

static void zero_and_free_doubles(double **p, size_t count) {
    size_t bytes = 0u;
    if (p == NULL || *p == NULL) {
        return;
    }
    if (count > 0u && checked_mul_size(count, sizeof(double), &bytes)) {
        secure_zero_bytes(*p, bytes);
    }
    free(*p);
    *p = NULL;
}

static void zero_and_free_sizes(size_t **p, size_t count) {
    size_t bytes = 0u;
    if (p == NULL || *p == NULL) {
        return;
    }
    if (count > 0u && checked_mul_size(count, sizeof(size_t), &bytes)) {
        secure_zero_bytes(*p, bytes);
    }
    free(*p);
    *p = NULL;
}

static int is_power_of_two(size_t n) {
    return n != 0u && (n & (n - 1u)) == 0u;
}

/* ================================================================== */
/* Public Error, Validation, Math, PRNG, and Warrant Functions        */
/* ================================================================== */

const char *syn_error_str(syn_error_t err) {
    switch (err) {
        case SYN_OK:                        return "ok";
        case SYN_ERR_INVALID_SAMPLE_RATE:   return "invalid sample rate";
        case SYN_ERR_INVALID_ALGORITHM:     return "invalid DX7 algorithm";
        case SYN_ERR_INVALID_PARAMETER:     return "invalid parameter";
        case SYN_ERR_INVALID_WAVETABLE:     return "invalid wavetable";
        case SYN_ERR_INVALID_BLOCK_SIZE:    return "invalid block size";
        case SYN_ERR_INVALID_VOICE_COUNT:   return "invalid voice count";
        case SYN_ERR_NON_FINITE_INPUT:      return "non-finite input";
        case SYN_ERR_NON_FINITE_OUTPUT:     return "non-finite DSP output";
        case SYN_ERR_OUT_OF_RANGE:          return "index out of range";
        case SYN_ERR_NULL_POINTER:          return "null pointer";
        case SYN_ERR_ALLOC:                 return "allocation failed";
        case SYN_ERR_CHECKED_OVERFLOW:      return "checked arithmetic overflow";
        default:                            return "unknown error";
    }
}

double syn_flush_denormal(double x) {
    if (!syn_isfinite_d(x) || syn_abs_d(x) < SYN_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

double syn_flush_coeff(double x) {
    if (!syn_isfinite_d(x) || x <= 0.0 || x < SYN_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static double canon_stored(double x) {
    return syn_canon_zero_d(syn_flush_denormal(x));
}

syn_error_t syn_validate_sample_rate(double sample_rate_hz) {
    if (!syn_isfinite_d(sample_rate_hz) ||
        sample_rate_hz < SYN_MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > SYN_MAX_SAMPLE_RATE_HZ) {
        return SYN_ERR_INVALID_SAMPLE_RATE;
    }
    return SYN_OK;
}

syn_error_t syn_validate_finite(double value) {
    return syn_isfinite_d(value) ? SYN_OK : SYN_ERR_NON_FINITE_INPUT;
}

syn_error_t syn_validate_range(double value, double min_val, double max_val) {
    if (!syn_isfinite_d(value)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    return SYN_OK;
}

syn_error_t syn_validate_unit(double value) {
    return syn_validate_range(value, 0.0, 1.0);
}

syn_error_t syn_validate_bipolar(double value) {
    return syn_validate_range(value, -1.0, 1.0);
}

syn_error_t syn_validate_positive_bounded(double value, double min_val, double max_val) {
    if (!syn_isfinite_d(value)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (value <= 0.0 || value < SYN_SUBNORMAL_THRESHOLD) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    if (value < min_val || value > max_val) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    return SYN_OK;
}

syn_error_t syn_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_isfinite_d(x)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (syn_abs_d(x) > (double)FLT_MAX) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!syn_isfinite_f(f)) {
        return SYN_ERR_NON_FINITE_OUTPUT;
    }
    if (f == 0.0f || syn_abs_f(f) < FLT_MIN) {
        f = 0.0f;
    }
    *out = f;
    return SYN_OK;
}

double syn_midi_note_to_hz(uint8_t note, double bend_semitones) {
    double clamped_bend = syn_isfinite_d(bend_semitones)
        ? syn_clamp_d(bend_semitones, -SYN_MAX_PITCH_BEND_SEMITONES, SYN_MAX_PITCH_BEND_SEMITONES)
        : 0.0;
    uint8_t n = note > 127u ? 127u : note;
    double semitone_offset = ((double)n - 69.0) + clamped_bend;
    return 440.0 * syn_pow2(semitone_offset / 12.0);
}

double syn_convex_mix(double a, double b, double t) {
    double tc = syn_isfinite_d(t) ? syn_clamp_d(t, 0.0, 1.0) : 0.0;
    return syn_flush_denormal((1.0 - tc) * a + tc * b);
}

double syn_safe_tanh(double x) {
    if (!syn_isfinite_d(x)) {
        if (x != x) {
            return 0.0;
        }
        return x > 0.0 ? 1.0 : -1.0;
    }
    if (x > 20.0) {
        return 1.0;
    }
    if (x < -20.0) {
        return -1.0;
    }
    return syn_flush_denormal(syn_tanh(x));
}

void syn_splitmix64_init(syn_splitmix64_t *rng, uint64_t seed) {
    if (rng != NULL) {
        rng->state = seed;
    }
}

uint64_t syn_splitmix64_next_u64(syn_splitmix64_t *rng) {
    uint64_t z;
    if (rng == NULL) {
        return 0u;
    }
    rng->state += UINT64_C(0x9e3779b97f4a7c15);
    z = rng->state;
    z = (z ^ (z >> 30u)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27u)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31u);
}

double syn_splitmix64_next_unit_f64(syn_splitmix64_t *rng) {
    uint64_t bits = syn_splitmix64_next_u64(rng) >> 11u;
    return (double)bits * (1.0 / 9007199254740992.0);
}

double syn_splitmix64_next_bipolar_f64(syn_splitmix64_t *rng) {
    return 2.0 * syn_splitmix64_next_unit_f64(rng) - 1.0;
}

syn_error_t syn_warrant_validate_sample_rate(uint64_t rate_hz, int *out_ok) {
    if (out_ok == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (rate_hz >= UINT64_C(8000) && rate_hz <= UINT64_C(384000)) {
        *out_ok = 1;
        return SYN_OK;
    }
    *out_ok = 0;
    return SYN_ERR_INVALID_SAMPLE_RATE;
}

syn_error_t syn_warrant_validate_algorithm(uint64_t alg, int *out_ok) {
    if (out_ok == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (alg >= UINT64_C(1) && alg <= (uint64_t)SYN_MAX_DX7_ALGORITHMS) {
        *out_ok = 1;
        return SYN_OK;
    }
    *out_ok = 0;
    return SYN_ERR_INVALID_ALGORITHM;
}

syn_error_t syn_warrant_validate_voice_count(uint64_t voices, int *out_ok) {
    if (out_ok == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (voices >= UINT64_C(1) && voices <= (uint64_t)SYN_MAX_VOICES) {
        *out_ok = 1;
        return SYN_OK;
    }
    *out_ok = 0;
    return SYN_ERR_INVALID_VOICE_COUNT;
}

syn_error_t syn_warrant_validate_block_len(uint64_t frames, int *out_ok) {
    if (out_ok == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (frames >= UINT64_C(1) && frames <= (uint64_t)SYN_MAX_BLOCK_SAMPLES) {
        *out_ok = 1;
        return SYN_OK;
    }
    *out_ok = 0;
    return SYN_ERR_INVALID_BLOCK_SIZE;
}

syn_error_t syn_warrant_validate_wavetable_dims(uint64_t num_frames, uint64_t frame_len,
                                                int *out_ok) {
    if (out_ok == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (num_frames >= UINT64_C(1) && num_frames <= (uint64_t)SYN_MAX_FRAMES &&
        frame_len >= (uint64_t)SYN_MIN_FRAME_LEN && frame_len <= (uint64_t)SYN_MAX_FRAME_LEN) {
        *out_ok = 1;
        return SYN_OK;
    }
    *out_ok = 0;
    return SYN_ERR_INVALID_WAVETABLE;
}

syn_error_t syn_warrant_validate_midi_event(uint64_t ch, uint64_t note, uint64_t vel_bps,
                                            int *out_ok) {
    if (out_ok == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out_ok = 0;
    if (ch > UINT64_C(15) || note > UINT64_C(127)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    if (vel_bps > UINT64_C(10000)) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    *out_ok = 1;
    return SYN_OK;
}

int64_t syn_warrant_clamp_feedback_bps(int64_t fb_bps) {
    if (fb_bps > INT64_C(10000)) {
        return INT64_C(10000);
    }
    if (fb_bps < INT64_C(-10000)) {
        return INT64_C(-10000);
    }
    return fb_bps;
}

uint64_t syn_warrant_clamp_mod_index_bps(uint64_t idx_bps) {
    if (idx_bps > UINT64_C(160000)) {
        return UINT64_C(160000);
    }
    return idx_bps;
}

uint64_t syn_warrant_flush_denormal_scaled(uint64_t scaled_e30) {
    if (scaled_e30 < UINT64_C(1)) {
        return UINT64_C(0);
    }
    return scaled_e30;
}

/* ================================================================== */
/* 5-Stage Operator Envelope & Per-Voice LFO                          */
/* ================================================================== */

struct syn_envelope {
    syn_envelope_config_t config;
    double sample_rate_hz;
    double rate_scale;
    syn_envelope_stage_t stage;
    double level;
    double stage_pos;
    double stage_start_level;
    uint64_t delay_remaining;
    double attack_inc;
    double decay1_inc;
    double decay2_inc;
    double release_inc;
};

syn_envelope_config_t syn_envelope_adsr_config(double attack_seconds, double decay_seconds,
                                               double sustain_level, double release_seconds) {
    syn_envelope_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.delay_seconds = 0.0;
    cfg.attack_seconds = attack_seconds;
    cfg.decay1_seconds = decay_seconds;
    cfg.break_level = sustain_level;
    cfg.decay2_seconds = 0.0;
    cfg.sustain_level = sustain_level;
    cfg.release_seconds = release_seconds;
    return cfg;
}

syn_envelope_config_t syn_envelope_default_config(void) {
    return syn_envelope_adsr_config(0.005, 0.25, 0.7, 0.2);
}

syn_error_t syn_envelope_config_validate(const syn_envelope_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_range(cfg->delay_seconds, 0.0, SYN_MAX_ENV_SECONDS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->attack_seconds, 0.0, SYN_MAX_ENV_SECONDS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->decay1_seconds, 0.0, SYN_MAX_ENV_SECONDS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->break_level);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->decay2_seconds, 0.0, SYN_MAX_ENV_SECONDS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->sustain_level);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->release_seconds, 0.0, SYN_MAX_ENV_SECONDS);
    return err;
}

static syn_envelope_config_t canonicalize_env_config(const syn_envelope_config_t *in) {
    syn_envelope_config_t out;
    memset(&out, 0, sizeof(out));
    out.delay_seconds = canon_stored(in->delay_seconds);
    out.attack_seconds = canon_stored(in->attack_seconds);
    out.decay1_seconds = canon_stored(in->decay1_seconds);
    out.break_level = canon_stored(in->break_level);
    out.decay2_seconds = canon_stored(in->decay2_seconds);
    out.sustain_level = canon_stored(in->sustain_level);
    out.release_seconds = canon_stored(in->release_seconds);
    return out;
}

static double env_compute_inc(double duration_seconds, double sr, double rate_scale) {
    double samples = (duration_seconds / rate_scale) * sr;
    double inv;
    if (!syn_isfinite_d(samples) || samples <= 1.0) {
        return 1.0;
    }
    inv = syn_flush_coeff(1.0 / samples);
    return syn_max_d(inv, SYN_SUBNORMAL_THRESHOLD);
}

static void env_recompute_steps(syn_envelope_t *env) {
    double sr = env->sample_rate_hz;
    double rs = env->rate_scale;
    env->attack_inc = env_compute_inc(env->config.attack_seconds, sr, rs);
    env->decay1_inc = env_compute_inc(env->config.decay1_seconds, sr, rs);
    env->decay2_inc = env_compute_inc(env->config.decay2_seconds, sr, rs);
    env->release_inc = env_compute_inc(env->config.release_seconds, sr, rs);
}

static void env_init_internal(syn_envelope_t *env, double sr, const syn_envelope_config_t *cfg) {
    memset(env, 0, sizeof(*env));
    env->config = canonicalize_env_config(cfg);
    env->sample_rate_hz = sr;
    env->rate_scale = 1.0;
    env->stage = SYN_ENV_IDLE;
    env->level = 0.0;
    env->stage_pos = 0.0;
    env->stage_start_level = 0.0;
    env->delay_remaining = 0u;
    env_recompute_steps(env);
}

syn_error_t syn_envelope_create(double sample_rate_hz, const syn_envelope_config_t *cfg,
                                syn_envelope_t **out) {
    syn_error_t err;
    syn_envelope_t *env;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    err = syn_envelope_config_validate(cfg);
    if (err != SYN_OK) { return err; }

    env = (syn_envelope_t *)calloc(1u, sizeof(*env));
    if (env == NULL) {
        return SYN_ERR_ALLOC;
    }
    env_init_internal(env, sample_rate_hz, cfg);
    *out = env;
    return SYN_OK;
}

void syn_envelope_destroy(syn_envelope_t **env) {
    if (env == NULL || *env == NULL) {
        return;
    }
    secure_zero_bytes(*env, sizeof(**env));
    free(*env);
    *env = NULL;
}

syn_error_t syn_envelope_set_config(syn_envelope_t *env, const syn_envelope_config_t *cfg) {
    syn_error_t err;
    if (env == NULL || cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_envelope_config_validate(cfg);
    if (err != SYN_OK) { return err; }
    env->config = canonicalize_env_config(cfg);
    env_recompute_steps(env);
    return SYN_OK;
}

syn_error_t syn_envelope_set_sample_rate(syn_envelope_t *env, double sample_rate_hz) {
    syn_error_t err;
    if (env == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    env->sample_rate_hz = sample_rate_hz;
    env_recompute_steps(env);
    return SYN_OK;
}

void syn_envelope_trigger(syn_envelope_t *env, uint8_t midi_note, double key_rate_scaling) {
    double krs;
    uint8_t n;
    double note_offset;
    double delay_samples;
    if (env == NULL) {
        return;
    }
    krs = syn_isfinite_d(key_rate_scaling) ? syn_clamp_d(key_rate_scaling, 0.0, 1.0) : 0.0;
    n = midi_note > 127u ? 127u : midi_note;
    note_offset = (double)n - 60.0;
    env->rate_scale = syn_clamp_d(syn_pow2(krs * note_offset / 24.0), 0.125, 8.0);
    env_recompute_steps(env);

    env->stage_pos = 0.0;
    env->stage_start_level = 0.0;
    env->level = 0.0;
    delay_samples = (env->config.delay_seconds / env->rate_scale) * env->sample_rate_hz;
    if (syn_isfinite_d(delay_samples) && delay_samples > 1.0) {
        double rounded = syn_round(delay_samples);
        if (rounded > 1.844674407370955e19) {
            env->delay_remaining = UINT64_MAX;
        } else {
            env->delay_remaining = (uint64_t)rounded;
        }
        env->stage = SYN_ENV_DELAY;
    } else {
        env->delay_remaining = 0u;
        env->stage = SYN_ENV_ATTACK;
    }
}

void syn_envelope_release(syn_envelope_t *env) {
    if (env == NULL || env->stage == SYN_ENV_IDLE) {
        return;
    }
    env->release_inc = env_compute_inc(env->config.release_seconds, env->sample_rate_hz,
                                       env->rate_scale);
    if (env->level <= 0.0 || env->release_inc >= 1.0) {
        env->level = 0.0;
        env->stage_pos = 0.0;
        env->stage_start_level = 0.0;
        env->stage = SYN_ENV_IDLE;
    } else {
        env->stage_start_level = env->level;
        env->stage_pos = 0.0;
        env->stage = SYN_ENV_RELEASE;
    }
}

void syn_envelope_reset(syn_envelope_t *env) {
    if (env == NULL) {
        return;
    }
    env->stage = SYN_ENV_IDLE;
    env->level = 0.0;
    env->stage_pos = 0.0;
    env->stage_start_level = 0.0;
    env->delay_remaining = 0u;
}

syn_envelope_stage_t syn_envelope_stage(const syn_envelope_t *env) {
    if (env == NULL) {
        return SYN_ENV_IDLE;
    }
    return env->stage;
}

double syn_envelope_current_level(const syn_envelope_t *env) {
    if (env == NULL) {
        return 0.0;
    }
    return env->level;
}

int syn_envelope_is_active(const syn_envelope_t *env) {
    if (env == NULL) {
        return 0;
    }
    return env->stage != SYN_ENV_IDLE ? 1 : 0;
}

static void env_advance_from_decay1(syn_envelope_t *env) {
    env->stage_pos = 0.0;
    env->stage_start_level = env->config.break_level;
    if (env->decay2_inc >= 1.0) {
        env->stage = SYN_ENV_SUSTAIN;
    } else {
        env->stage = SYN_ENV_DECAY2;
    }
}

static void env_advance_from_attack(syn_envelope_t *env) {
    env->stage_pos = 0.0;
    env->stage_start_level = 1.0;
    if (env->decay1_inc >= 1.0) {
        env_advance_from_decay1(env);
    } else {
        env->stage = SYN_ENV_DECAY1;
    }
}

double syn_envelope_next_sample(syn_envelope_t *env) {
    if (env == NULL) {
        return 0.0;
    }
    switch (env->stage) {
        case SYN_ENV_IDLE:
            env->level = 0.0;
            break;
        case SYN_ENV_DELAY:
            if (env->delay_remaining > 1u) {
                env->delay_remaining -= 1u;
                env->level = 0.0;
            } else {
                env->delay_remaining = 0u;
                env->stage = SYN_ENV_ATTACK;
                env->stage_pos = 0.0;
                env->stage_start_level = 0.0;
                env->level = 0.0;
            }
            break;
        case SYN_ENV_ATTACK:
            env->stage_pos = syn_min_d(env->stage_pos + env->attack_inc, 1.0);
            env->level = syn_convex_mix(env->stage_start_level, 1.0, env->stage_pos);
            if (env->stage_pos >= 1.0) {
                env->level = 1.0;
                env_advance_from_attack(env);
            }
            break;
        case SYN_ENV_DECAY1:
            env->stage_pos = syn_min_d(env->stage_pos + env->decay1_inc, 1.0);
            env->level = syn_convex_mix(1.0, env->config.break_level, env->stage_pos);
            if (env->stage_pos >= 1.0) {
                env->level = env->config.break_level;
                env_advance_from_decay1(env);
            }
            break;
        case SYN_ENV_DECAY2:
            env->stage_pos = syn_min_d(env->stage_pos + env->decay2_inc, 1.0);
            env->level = syn_convex_mix(env->config.break_level, env->config.sustain_level,
                                        env->stage_pos);
            if (env->stage_pos >= 1.0) {
                env->level = env->config.sustain_level;
                env->stage_pos = 0.0;
                env->stage = SYN_ENV_SUSTAIN;
            }
            break;
        case SYN_ENV_SUSTAIN:
            env->level = env->config.sustain_level;
            break;
        case SYN_ENV_RELEASE:
            env->stage_pos = syn_min_d(env->stage_pos + env->release_inc, 1.0);
            env->level = syn_convex_mix(env->stage_start_level, 0.0, env->stage_pos);
            if (env->stage_pos >= 1.0) {
                env->level = 0.0;
                env->stage_pos = 0.0;
                env->stage_start_level = 0.0;
                env->stage = SYN_ENV_IDLE;
            }
            break;
    }
    env->level = syn_clamp_d(syn_flush_denormal(env->level), 0.0, 1.0);
    return env->level;
}

/* ------------------------------------------------------------------ */
/* Per-Voice LFO                                                      */
/* ------------------------------------------------------------------ */

struct syn_lfo {
    syn_lfo_config_t config;
    double sample_rate_hz;
    double phase;
    double phase_inc;
};

syn_lfo_config_t syn_lfo_default_config(void) {
    syn_lfo_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.waveform = SYN_LFO_SINE;
    cfg.rate_hz = 4.5;
    cfg.initial_phase = 0.0;
    return cfg;
}

syn_error_t syn_lfo_config_validate(const syn_lfo_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (cfg->waveform < SYN_LFO_SINE || cfg->waveform > SYN_LFO_SQUARE) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    err = syn_validate_range(cfg->rate_hz, 0.0, SYN_MAX_LFO_HZ);
    if (err != SYN_OK) { return err; }
    return syn_validate_unit(cfg->initial_phase);
}

static syn_lfo_config_t canonicalize_lfo_config(const syn_lfo_config_t *in) {
    syn_lfo_config_t out;
    memset(&out, 0, sizeof(out));
    out.waveform = in->waveform;
    out.rate_hz = canon_stored(in->rate_hz);
    out.initial_phase = canon_stored(in->initial_phase);
    return out;
}

static void lfo_recompute_inc(syn_lfo_t *lfo) {
    if (lfo->config.rate_hz <= 0.0 || lfo->config.rate_hz >= 0.495 * lfo->sample_rate_hz) {
        lfo->phase_inc = 0.0;
    } else {
        lfo->phase_inc = lfo->config.rate_hz / lfo->sample_rate_hz;
    }
}

static void lfo_init_internal(syn_lfo_t *lfo, double sr, const syn_lfo_config_t *cfg) {
    memset(lfo, 0, sizeof(*lfo));
    lfo->config = canonicalize_lfo_config(cfg);
    lfo->sample_rate_hz = sr;
    lfo->phase = syn_rem_euclid(lfo->config.initial_phase, 1.0);
    lfo_recompute_inc(lfo);
}

syn_error_t syn_lfo_create(double sample_rate_hz, const syn_lfo_config_t *cfg, syn_lfo_t **out) {
    syn_error_t err;
    syn_lfo_t *lfo;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    err = syn_lfo_config_validate(cfg);
    if (err != SYN_OK) { return err; }

    lfo = (syn_lfo_t *)calloc(1u, sizeof(*lfo));
    if (lfo == NULL) {
        return SYN_ERR_ALLOC;
    }
    lfo_init_internal(lfo, sample_rate_hz, cfg);
    *out = lfo;
    return SYN_OK;
}

void syn_lfo_destroy(syn_lfo_t **lfo) {
    if (lfo == NULL || *lfo == NULL) {
        return;
    }
    secure_zero_bytes(*lfo, sizeof(**lfo));
    free(*lfo);
    *lfo = NULL;
}

syn_error_t syn_lfo_set_config(syn_lfo_t *lfo, const syn_lfo_config_t *cfg) {
    syn_error_t err;
    if (lfo == NULL || cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_lfo_config_validate(cfg);
    if (err != SYN_OK) { return err; }
    lfo->config = canonicalize_lfo_config(cfg);
    lfo_recompute_inc(lfo);
    return SYN_OK;
}

void syn_lfo_trigger(syn_lfo_t *lfo) {
    if (lfo == NULL) {
        return;
    }
    lfo->phase = syn_rem_euclid(lfo->config.initial_phase, 1.0);
}

double syn_lfo_next_sample(syn_lfo_t *lfo) {
    double p;
    double out;
    double next;
    if (lfo == NULL) {
        return 0.0;
    }
    p = lfo->phase;
    switch (lfo->config.waveform) {
        case SYN_LFO_SINE:
            out = syn_sin(p * SYN_TAU);
            break;
        case SYN_LFO_TRIANGLE:
            if (p < 0.25) {
                out = 4.0 * p;
            } else if (p < 0.75) {
                out = 2.0 - 4.0 * p;
            } else {
                out = 4.0 * p - 4.0;
            }
            break;
        case SYN_LFO_SAW:
            out = 2.0 * p - 1.0;
            break;
        case SYN_LFO_SQUARE:
            out = (p < 0.5) ? 1.0 : -1.0;
            break;
        default:
            out = 0.0;
            break;
    }
    next = syn_rem_euclid(lfo->phase + lfo->phase_inc, 1.0);
    lfo->phase = syn_isfinite_d(next) ? next : 0.0;
    return syn_flush_denormal(out);
}

/* ================================================================== */
/* 6-Operator FM / PM Engine                                          */
/* ================================================================== */

static const syn_dx7_topology_t DX7_TOPOLOGIES[SYN_MAX_DX7_ALGORITHMS] = {
    /* 1: Carriers {1,3}, 6->5->4->3, 2->1, fb=6 */
    { 0x05u, { 0x02u, 0x00u, 0x08u, 0x10u, 0x20u, 0x00u }, 5u },
    /* 2: Carriers {1,3}, 6->5->4->3, 2->1, fb=2 */
    { 0x05u, { 0x02u, 0x00u, 0x08u, 0x10u, 0x20u, 0x00u }, 1u },
    /* 3: Carriers {1,4}, 6->5->4, 3->2->1, fb=6 */
    { 0x09u, { 0x02u, 0x04u, 0x00u, 0x10u, 0x20u, 0x00u }, 5u },
    /* 4: Carriers {1,4}, 6->5->4, 3->2->1, fb=4 */
    { 0x09u, { 0x02u, 0x04u, 0x00u, 0x10u, 0x20u, 0x00u }, 3u },
    /* 5: Carriers {1,3,5}, 6->5, 4->3, 2->1, fb=6 */
    { 0x15u, { 0x02u, 0x00u, 0x08u, 0x00u, 0x20u, 0x00u }, 5u },
    /* 6: Carriers {1,3,5}, 6->5, 4->3, 2->1, fb=5 */
    { 0x15u, { 0x02u, 0x00u, 0x08u, 0x00u, 0x20u, 0x00u }, 4u },
    /* 7: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=6 */
    { 0x05u, { 0x02u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }, 5u },
    /* 8: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=4 */
    { 0x05u, { 0x02u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }, 3u },
    /* 9: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=2 */
    { 0x05u, { 0x02u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }, 1u },
    /* 10: Carriers {1,4}, 6->4, 5->4, 3->2->1, fb=3 */
    { 0x09u, { 0x02u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }, 2u },
    /* 11: Carriers {1,4}, 6->4, 5->4, 3->2->1, fb=6 */
    { 0x09u, { 0x02u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }, 5u },
    /* 12: Carriers {1,3}, 6->3, 5->3, 4->3, 2->1, fb=2 */
    { 0x05u, { 0x02u, 0x00u, 0x38u, 0x00u, 0x00u, 0x00u }, 1u },
    /* 13: Carriers {1,3}, 6->3, 5->3, 4->3, 2->1, fb=6 */
    { 0x05u, { 0x02u, 0x00u, 0x38u, 0x00u, 0x00u, 0x00u }, 5u },
    /* 14: Carriers {1,3}, 6->4, 5->4, 4->3, 2->1, fb=6 */
    { 0x05u, { 0x02u, 0x00u, 0x08u, 0x30u, 0x00u, 0x00u }, 5u },
    /* 15: Carriers {1,3}, 6->4, 5->4, 4->3, 2->1, fb=2 */
    { 0x05u, { 0x02u, 0x00u, 0x08u, 0x30u, 0x00u, 0x00u }, 1u },
    /* 16: Carriers {1}, 6->5, 5->3, 4->3, 3->1, 2->1, fb=6 */
    { 0x01u, { 0x06u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }, 5u },
    /* 17: Carriers {1}, 6->5, 5->3, 4->3, 3->1, 2->1, fb=2 */
    { 0x01u, { 0x06u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }, 1u },
    /* 18: Carriers {1}, 6->5, 5->4, 4->3, 3->1, 2->1, fb=3 */
    { 0x01u, { 0x06u, 0x00u, 0x08u, 0x10u, 0x20u, 0x00u }, 2u },
    /* 19: Carriers {1,4,5}, 6->5, 6->4, 3->2->1, fb=6 */
    { 0x19u, { 0x02u, 0x04u, 0x00u, 0x20u, 0x20u, 0x00u }, 5u },
    /* 20: Carriers {1,2,4}, 6->4, 5->4, 3->2, 3->1, fb=3 */
    { 0x0Bu, { 0x04u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }, 2u },
    /* 21: Carriers {1,2,4,5}, 6->5, 6->4, 3->2, 3->1, fb=3 */
    { 0x1Bu, { 0x04u, 0x04u, 0x00u, 0x20u, 0x20u, 0x00u }, 2u },
    /* 22: Carriers {1,3,4,5}, 6->5, 6->4, 6->3, 2->1, fb=6 */
    { 0x1Du, { 0x02u, 0x00u, 0x20u, 0x20u, 0x20u, 0x00u }, 5u },
    /* 23: Carriers {1,2,4,5}, 6->5, 6->4, 3->2, fb=6 */
    { 0x1Bu, { 0x00u, 0x04u, 0x00u, 0x20u, 0x20u, 0x00u }, 5u },
    /* 24: Carriers {1,2,3,4,5}, 6->5, 6->4, 6->3, fb=6 */
    { 0x1Fu, { 0x00u, 0x00u, 0x20u, 0x20u, 0x20u, 0x00u }, 5u },
    /* 25: Carriers {1,2,3,4,5}, 6->5, 6->4, fb=6 */
    { 0x1Fu, { 0x00u, 0x00u, 0x00u, 0x20u, 0x20u, 0x00u }, 5u },
    /* 26: Carriers {1,2,4}, 6->4, 5->4, 3->2, fb=6 */
    { 0x0Bu, { 0x00u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }, 5u },
    /* 27: Carriers {1,2,4}, 6->4, 5->4, 3->2, fb=3 */
    { 0x0Bu, { 0x00u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }, 2u },
    /* 28: Carriers {1,3,6}, 5->4, 4->3, 2->1, fb=5 */
    { 0x25u, { 0x02u, 0x00u, 0x08u, 0x10u, 0x00u, 0x00u }, 4u },
    /* 29: Carriers {1,2,3,5}, 6->5, 4->3, fb=6 */
    { 0x17u, { 0x00u, 0x00u, 0x08u, 0x00u, 0x20u, 0x00u }, 5u },
    /* 30: Carriers {1,2,3,6}, 5->4, 4->3, fb=5 */
    { 0x27u, { 0x00u, 0x00u, 0x08u, 0x10u, 0x00u, 0x00u }, 4u },
    /* 31: Carriers {1,2,3,4,5}, 6->5, fb=6 */
    { 0x1Fu, { 0x00u, 0x00u, 0x00u, 0x00u, 0x20u, 0x00u }, 5u },
    /* 32: Carriers {1,2,3,4,5,6}, additive, fb=6 */
    { 0x3Fu, { 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u }, 5u }
};

static size_t popcount_u8(uint8_t x) {
    size_t c = 0u;
    size_t i;
    for (i = 0u; i < 8u; ++i) {
        if ((x & (uint8_t)(1u << i)) != 0u) {
            ++c;
        }
    }
    return c;
}

syn_fm_operator_config_t syn_fm_operator_default_config(void) {
    syn_fm_operator_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.freq_mode.kind = SYN_FREQ_RATIO;
    cfg.freq_mode.value = 1.0;
    cfg.detune_cents = 0.0;
    cfg.level = 1.0;
    cfg.mod_index = 2.5;
    cfg.velocity_sensitivity = 0.5;
    cfg.key_rate_scaling = 0.25;
    cfg.envelope = syn_envelope_default_config();
    return cfg;
}

syn_custom_fm_routing_t syn_custom_fm_routing_default(void) {
    syn_custom_fm_routing_t c;
    memset(&c, 0, sizeof(c));
    c.matrix[0][1] = 2.5;
    c.carrier_weights[0] = 1.0;
    return c;
}

syn_fm_patch_config_t syn_fm_patch_default_config(void) {
    syn_fm_patch_config_t p;
    size_t i;
    memset(&p, 0, sizeof(p));
    p.routing.kind = SYN_FM_ROUTING_DX7;
    p.routing.dx7_algorithm = 1u;
    p.routing.custom = syn_custom_fm_routing_default();
    p.feedback = 0.2;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        p.operators[i] = syn_fm_operator_default_config();
    }
    p.operators[0].level = 0.9;
    p.operators[1].freq_mode.kind = SYN_FREQ_RATIO;
    p.operators[1].freq_mode.value = 1.0;
    p.operators[1].mod_index = 2.2;
    p.operators[1].envelope = syn_envelope_adsr_config(0.002, 0.35, 0.2, 0.25);

    p.operators[2].level = 0.7;
    p.operators[3].freq_mode.kind = SYN_FREQ_RATIO;
    p.operators[3].freq_mode.value = 2.0;
    p.operators[3].mod_index = 1.8;
    p.operators[3].envelope = syn_envelope_adsr_config(0.002, 0.2, 0.1, 0.2);

    p.operators[4].freq_mode.kind = SYN_FREQ_RATIO;
    p.operators[4].freq_mode.value = 3.0;
    p.operators[4].level = 0.5;
    p.operators[4].mod_index = 1.2;

    p.operators[5].freq_mode.kind = SYN_FREQ_RATIO;
    p.operators[5].freq_mode.value = 7.0;
    p.operators[5].level = 0.4;
    p.operators[5].mod_index = 1.0;
    return p;
}

static syn_error_t fm_operator_validate(const syn_fm_operator_config_t *op) {
    syn_error_t err;
    if (op == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (op->freq_mode.kind == SYN_FREQ_RATIO) {
        err = syn_validate_range(op->freq_mode.value, 0.0, SYN_MAX_OP_RATIO);
    } else if (op->freq_mode.kind == SYN_FREQ_FIXED_HZ) {
        err = syn_validate_range(op->freq_mode.value, 0.0, SYN_MAX_OP_FIXED_HZ);
    } else {
        return SYN_ERR_INVALID_PARAMETER;
    }
    if (err != SYN_OK) { return err; }

    err = syn_validate_range(op->detune_cents, -SYN_MAX_DETUNE_CENTS, SYN_MAX_DETUNE_CENTS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(op->level);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(op->mod_index, 0.0, SYN_MAX_MOD_INDEX);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(op->velocity_sensitivity);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(op->key_rate_scaling);
    if (err != SYN_OK) { return err; }
    return syn_envelope_config_validate(&op->envelope);
}

static syn_error_t custom_fm_routing_validate(const syn_custom_fm_routing_t *c) {
    size_t dst;
    size_t src;
    size_t i;
    syn_error_t err;
    for (dst = 0u; dst < SYN_NUM_OPERATORS; ++dst) {
        for (src = 0u; src < SYN_NUM_OPERATORS; ++src) {
            err = syn_validate_range(c->matrix[dst][src], -SYN_MAX_MOD_INDEX, SYN_MAX_MOD_INDEX);
            if (err != SYN_OK) { return err; }
        }
    }
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        err = syn_validate_unit(c->carrier_weights[i]);
        if (err != SYN_OK) { return err; }
        err = syn_validate_bipolar(c->feedback[i]);
        if (err != SYN_OK) { return err; }
    }
    return SYN_OK;
}

syn_error_t syn_fm_patch_validate(const syn_fm_patch_config_t *patch) {
    syn_error_t err;
    size_t i;
    if (patch == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (patch->routing.kind == SYN_FM_ROUTING_DX7) {
        if (patch->routing.dx7_algorithm < 1u ||
            patch->routing.dx7_algorithm > SYN_MAX_DX7_ALGORITHMS) {
            return SYN_ERR_INVALID_ALGORITHM;
        }
    } else if (patch->routing.kind == SYN_FM_ROUTING_CUSTOM) {
        err = custom_fm_routing_validate(&patch->routing.custom);
        if (err != SYN_OK) { return err; }
    } else {
        return SYN_ERR_INVALID_ALGORITHM;
    }
    err = syn_validate_range(patch->feedback, -SYN_MAX_FEEDBACK, SYN_MAX_FEEDBACK);
    if (err != SYN_OK) { return err; }
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        err = fm_operator_validate(&patch->operators[i]);
        if (err != SYN_OK) { return err; }
    }
    return SYN_OK;
}

static syn_fm_patch_config_t canonicalize_fm_patch(const syn_fm_patch_config_t *in) {
    syn_fm_patch_config_t out;
    size_t i;
    size_t j;
    memset(&out, 0, sizeof(out));
    out.routing.kind = in->routing.kind;
    if (in->routing.kind == SYN_FM_ROUTING_DX7) {
        out.routing.dx7_algorithm = in->routing.dx7_algorithm;
    } else if (in->routing.kind == SYN_FM_ROUTING_CUSTOM) {
        out.routing.dx7_algorithm = 1u;
        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            for (j = 0u; j < SYN_NUM_OPERATORS; ++j) {
                out.routing.custom.matrix[i][j] = canon_stored(in->routing.custom.matrix[i][j]);
            }
            out.routing.custom.carrier_weights[i] = canon_stored(in->routing.custom.carrier_weights[i]);
            out.routing.custom.feedback[i] = canon_stored(in->routing.custom.feedback[i]);
        }
    } else {
        out.routing.dx7_algorithm = 1u;
    }
    out.feedback = canon_stored(in->feedback);
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        out.operators[i].freq_mode.kind = in->operators[i].freq_mode.kind;
        out.operators[i].freq_mode.value = canon_stored(in->operators[i].freq_mode.value);
        out.operators[i].detune_cents = canon_stored(in->operators[i].detune_cents);
        out.operators[i].level = canon_stored(in->operators[i].level);
        out.operators[i].mod_index = canon_stored(in->operators[i].mod_index);
        out.operators[i].velocity_sensitivity = canon_stored(in->operators[i].velocity_sensitivity);
        out.operators[i].key_rate_scaling = canon_stored(in->operators[i].key_rate_scaling);
        out.operators[i].envelope = canonicalize_env_config(&in->operators[i].envelope);
    }
    return out;
}

syn_error_t syn_dx7_topology(uint8_t algorithm_id, syn_dx7_topology_t *out) {
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (algorithm_id < 1u || algorithm_id > SYN_MAX_DX7_ALGORITHMS) {
        return SYN_ERR_INVALID_ALGORITHM;
    }
    *out = DX7_TOPOLOGIES[(size_t)(algorithm_id - 1u)];
    return SYN_OK;
}

typedef struct {
    double phase;
    double y_prev1;
    double y_prev2;
    syn_envelope_t envelope;
} fm_op_state_t;

struct syn_fm_voice {
    double sample_rate_hz;
    fm_op_state_t operators[SYN_NUM_OPERATORS];
};

static void fm_voice_init_internal(syn_fm_voice_t *v, double sr,
                                   const syn_fm_patch_config_t *patch) {
    size_t i;
    memset(v, 0, sizeof(*v));
    v->sample_rate_hz = sr;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        v->operators[i].phase = 0.0;
        v->operators[i].y_prev1 = 0.0;
        v->operators[i].y_prev2 = 0.0;
        env_init_internal(&v->operators[i].envelope, sr, &patch->operators[i].envelope);
    }
}

syn_error_t syn_fm_voice_create(double sample_rate_hz, const syn_fm_patch_config_t *patch,
                                syn_fm_voice_t **out) {
    syn_error_t err;
    syn_fm_voice_t *v;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    err = syn_fm_patch_validate(patch);
    if (err != SYN_OK) { return err; }

    v = (syn_fm_voice_t *)calloc(1u, sizeof(*v));
    if (v == NULL) {
        return SYN_ERR_ALLOC;
    }
    fm_voice_init_internal(v, sample_rate_hz, patch);
    *out = v;
    return SYN_OK;
}

void syn_fm_voice_destroy(syn_fm_voice_t **voice) {
    if (voice == NULL || *voice == NULL) {
        return;
    }
    secure_zero_bytes(*voice, sizeof(**voice));
    free(*voice);
    *voice = NULL;
}

syn_error_t syn_fm_voice_apply_patch(syn_fm_voice_t *voice, double sample_rate_hz,
                                     const syn_fm_patch_config_t *patch) {
    syn_error_t err;
    size_t i;
    if (voice == NULL || patch == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    err = syn_fm_patch_validate(patch);
    if (err != SYN_OK) { return err; }

    voice->sample_rate_hz = sample_rate_hz;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        voice->operators[i].envelope.sample_rate_hz = sample_rate_hz;
        voice->operators[i].envelope.config = canonicalize_env_config(&patch->operators[i].envelope);
        env_recompute_steps(&voice->operators[i].envelope);
    }
    return SYN_OK;
}

void syn_fm_voice_note_on(syn_fm_voice_t *voice, uint8_t midi_note,
                          const syn_fm_patch_config_t *patch) {
    uint8_t note;
    size_t i;
    if (voice == NULL || patch == NULL) {
        return;
    }
    note = midi_note > 127u ? 127u : midi_note;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        voice->operators[i].phase = 0.0;
        voice->operators[i].y_prev1 = 0.0;
        voice->operators[i].y_prev2 = 0.0;
        if (syn_envelope_config_validate(&patch->operators[i].envelope) == SYN_OK) {
            voice->operators[i].envelope.config = canonicalize_env_config(&patch->operators[i].envelope);
            env_recompute_steps(&voice->operators[i].envelope);
        }
        syn_envelope_trigger(&voice->operators[i].envelope, note,
                             patch->operators[i].key_rate_scaling);
    }
}

void syn_fm_voice_note_off(syn_fm_voice_t *voice) {
    size_t i;
    if (voice == NULL) {
        return;
    }
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        syn_envelope_release(&voice->operators[i].envelope);
    }
}

void syn_fm_voice_reset(syn_fm_voice_t *voice) {
    size_t i;
    if (voice == NULL) {
        return;
    }
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        voice->operators[i].phase = 0.0;
        voice->operators[i].y_prev1 = 0.0;
        voice->operators[i].y_prev2 = 0.0;
        syn_envelope_reset(&voice->operators[i].envelope);
    }
}

int syn_fm_voice_is_active(const syn_fm_voice_t *voice) {
    size_t i;
    if (voice == NULL) {
        return 0;
    }
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        if (syn_envelope_is_active(&voice->operators[i].envelope)) {
            return 1;
        }
    }
    return 0;
}

double syn_fm_voice_carrier_envelope_level(const syn_fm_voice_t *voice,
                                           const syn_fm_patch_config_t *patch) {
    double peak = 0.0;
    size_t i;
    if (voice == NULL || patch == NULL) {
        return 0.0;
    }
    if (patch->routing.kind == SYN_FM_ROUTING_DX7) {
        uint8_t alg = patch->routing.dx7_algorithm;
        const syn_dx7_topology_t *topo;
        if (alg < 1u) { alg = 1u; }
        if (alg > SYN_MAX_DX7_ALGORITHMS) { alg = SYN_MAX_DX7_ALGORITHMS; }
        topo = &DX7_TOPOLOGIES[(size_t)(alg - 1u)];
        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            if ((topo->carriers_mask & (uint8_t)(1u << i)) != 0u) {
                double lvl = voice->operators[i].envelope.level * patch->operators[i].level;
                if (lvl > peak) {
                    peak = lvl;
                }
            }
        }
    } else if (patch->routing.kind == SYN_FM_ROUTING_CUSTOM) {
        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            double cw = syn_clamp_d(patch->routing.custom.carrier_weights[i], 0.0, 1.0);
            if (cw > 0.0) {
                double lvl = voice->operators[i].envelope.level * patch->operators[i].level * cw;
                if (lvl > peak) {
                    peak = lvl;
                }
            }
        }
    }
    return syn_clamp_d(syn_flush_denormal(peak), 0.0, 1.0);
}

double syn_fm_voice_process_sample(syn_fm_voice_t *voice, double note_hz, double velocity,
                                   double mod_index_scale, const syn_fm_patch_config_t *patch) {
    double sr;
    double vel;
    double mod_scale;
    double base_hz;
    double curr_out[SYN_NUM_OPERATORS];
    double op_amps[SYN_NUM_OPERATORS];
    size_t i;
    size_t j;

    if (voice == NULL || patch == NULL) {
        return 0.0;
    }
    sr = voice->sample_rate_hz;
    vel = syn_isfinite_d(velocity) ? syn_clamp_d(velocity, 0.0, 1.0) : 0.0;
    mod_scale = syn_isfinite_d(mod_index_scale) ? syn_clamp_d(mod_index_scale, 0.0, 4.0) : 1.0;
    base_hz = (syn_isfinite_d(note_hz) && note_hz > 0.0) ? note_hz : 0.0;

    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        curr_out[i] = 0.0;
        op_amps[i] = 0.0;
    }

    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        const syn_fm_operator_config_t *cfg = &patch->operators[i];
        fm_op_state_t *op_state = &voice->operators[i];
        double env_lvl = syn_envelope_next_sample(&op_state->envelope);
        double vel_scale = (1.0 - cfg->velocity_sensitivity) + cfg->velocity_sensitivity * vel;
        double detune_mul = syn_pow2(cfg->detune_cents / 1200.0);
        double op_hz;
        double phase_inc;
        double next_phase;

        op_amps[i] = syn_flush_denormal(cfg->level * vel_scale * env_lvl);
        if (cfg->freq_mode.kind == SYN_FREQ_RATIO) {
            op_hz = base_hz * cfg->freq_mode.value * detune_mul;
        } else {
            op_hz = cfg->freq_mode.value * detune_mul;
        }

        if (!syn_isfinite_d(op_hz) || op_hz <= 0.0 || op_hz >= 0.495 * sr) {
            phase_inc = 0.0;
            op_amps[i] = 0.0;
        } else {
            phase_inc = SYN_TAU * op_hz / sr;
        }

        next_phase = syn_rem_euclid(op_state->phase + phase_inc, SYN_TAU);
        op_state->phase = syn_isfinite_d(next_phase) ? next_phase : 0.0;
    }

    if (patch->routing.kind == SYN_FM_ROUTING_DX7) {
        uint8_t alg = patch->routing.dx7_algorithm;
        const syn_dx7_topology_t *topo;
        double fb_clamped = syn_clamp_d(patch->feedback, -SYN_MAX_FEEDBACK, SYN_MAX_FEEDBACK);
        size_t num_carriers_cnt;
        double num_carriers;
        double sum = 0.0;

        if (alg < 1u) { alg = 1u; }
        if (alg > SYN_MAX_DX7_ALGORITHMS) { alg = SYN_MAX_DX7_ALGORITHMS; }
        topo = &DX7_TOPOLOGIES[(size_t)(alg - 1u)];

        for (i = SYN_NUM_OPERATORS; i-- > 0u; ) {
            double mod_sum = 0.0;
            uint8_t mask = topo->mod_masks[i];
            double phase = voice->operators[i].phase;

            if (i == topo->feedback_op && fb_clamped != 0.0) {
                double avg = 0.5 * (voice->operators[i].y_prev1 + voice->operators[i].y_prev2);
                mod_sum += fb_clamped * avg;
            }
            for (j = 0u; j < SYN_NUM_OPERATORS; ++j) {
                if ((mask & (uint8_t)(1u << j)) != 0u) {
                    double idx_j = syn_clamp_d(patch->operators[j].mod_index * mod_scale,
                                               0.0, SYN_MAX_MOD_INDEX);
                    double sig = (j > i) ? curr_out[j] : voice->operators[j].y_prev1;
                    mod_sum += idx_j * sig;
                }
            }
            curr_out[i] = (op_amps[i] == 0.0)
                ? 0.0
                : syn_flush_denormal(op_amps[i] * syn_sin(phase + mod_sum));
        }

        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            voice->operators[i].y_prev2 = voice->operators[i].y_prev1;
            voice->operators[i].y_prev1 = curr_out[i];
        }

        num_carriers_cnt = popcount_u8(topo->carriers_mask);
        num_carriers = (double)(num_carriers_cnt > 0u ? num_carriers_cnt : 1u);
        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            if ((topo->carriers_mask & (uint8_t)(1u << i)) != 0u) {
                sum += curr_out[i];
            }
        }
        return syn_flush_denormal(sum / num_carriers);
    } else {
        const syn_custom_fm_routing_t *custom = &patch->routing.custom;
        double weight_sum = 0.0;
        double out_sum = 0.0;

        for (i = SYN_NUM_OPERATORS; i-- > 0u; ) {
            double mod_sum = 0.0;
            double fb_i = syn_clamp_d(custom->feedback[i], -SYN_MAX_FEEDBACK, SYN_MAX_FEEDBACK);
            double phase = voice->operators[i].phase;

            if (fb_i != 0.0) {
                double avg = 0.5 * (voice->operators[i].y_prev1 + voice->operators[i].y_prev2);
                mod_sum += fb_i * avg;
            }
            for (j = 0u; j < SYN_NUM_OPERATORS; ++j) {
                double w;
                if (j == i) {
                    continue;
                }
                w = syn_clamp_d(custom->matrix[i][j] * mod_scale,
                                -SYN_MAX_MOD_INDEX, SYN_MAX_MOD_INDEX);
                if (w != 0.0) {
                    double sig = (j > i) ? curr_out[j] : voice->operators[j].y_prev1;
                    mod_sum += w * sig;
                }
            }
            curr_out[i] = (op_amps[i] == 0.0)
                ? 0.0
                : syn_flush_denormal(op_amps[i] * syn_sin(phase + mod_sum));
        }

        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            double cw = syn_clamp_d(custom->carrier_weights[i], 0.0, 1.0);
            voice->operators[i].y_prev2 = voice->operators[i].y_prev1;
            voice->operators[i].y_prev1 = curr_out[i];
            if (cw > 0.0) {
                weight_sum += cw;
                out_sum += cw * curr_out[i];
            }
        }
        if (weight_sum <= 0.0) {
            return 0.0;
        }
        return syn_flush_denormal(out_sum / syn_max_d(weight_sum, 1.0));
    }
}

/* ================================================================== */
/* Band-Limited Mip-Mapped Wavetable Engine                           */
/* ================================================================== */

static void fft_radix2(double *re, double *im, size_t n, int inverse) {
    size_t i;
    size_t j = 0u;
    size_t len;
    double sign = inverse ? 1.0 : -1.0;

    for (i = 1u; i < n; ++i) {
        size_t bit = n >> 1u;
        double tmp;
        while ((j & bit) != 0u) {
            j ^= bit;
            bit >>= 1u;
        }
        j ^= bit;
        if (i < j) {
            tmp = re[i]; re[i] = re[j]; re[j] = tmp;
            tmp = im[i]; im[i] = im[j]; im[j] = tmp;
        }
    }

    for (len = 2u; len <= n; len <<= 1u) {
        size_t half = len >> 1u;
        double angle = sign * SYN_TAU / (double)len;
        double wlen_re = 1.0;
        double wlen_im = 0.0;
        size_t start;
        syn_sincos(angle, &wlen_im, &wlen_re);

        for (start = 0u; start < n; start += len) {
            double w_re = 1.0;
            double w_im = 0.0;
            size_t k;
            for (k = 0u; k < half; ++k) {
                size_t u_idx = start + k;
                size_t v_idx = u_idx + half;
                double u_re = re[u_idx];
                double u_im = im[u_idx];
                double v_re = re[v_idx] * w_re - im[v_idx] * w_im;
                double v_im = re[v_idx] * w_im + im[v_idx] * w_re;
                double next_w_re;

                re[u_idx] = u_re + v_re;
                im[u_idx] = u_im + v_im;
                re[v_idx] = u_re - v_re;
                im[v_idx] = u_im - v_im;

                next_w_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
            }
        }
    }

    if (inverse) {
        double inv_n = 1.0 / (double)n;
        for (i = 0u; i < n; ++i) {
            re[i] *= inv_n;
            im[i] *= inv_n;
        }
    }
}

struct syn_wavetable_bank {
    size_t num_frames;
    size_t frame_len;
    size_t frame_mask;
    size_t num_levels;
    size_t *mip_k_max;
    double *mip_tables;
};

syn_error_t syn_wavetable_bank_from_frames(const double * const *frames, size_t num_frames,
                                           size_t frame_len, syn_wavetable_bank_t **out) {
    size_t f;
    size_t i;
    size_t k;
    size_t num_levels = 0u;
    size_t *mip_k_max = NULL;
    double *mip_tables = NULL;
    double *base_re = NULL;
    double *base_im = NULL;
    double *work_re = NULL;
    double *work_im = NULL;
    size_t nf_fl = 0u;
    size_t total_samples = 0u;
    syn_wavetable_bank_t *bank = NULL;
    syn_error_t err = SYN_OK;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (frames == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (num_frames == 0u || num_frames > SYN_MAX_FRAMES) {
        return SYN_ERR_INVALID_WAVETABLE;
    }
    if (frame_len < SYN_MIN_FRAME_LEN || frame_len > SYN_MAX_FRAME_LEN ||
        !is_power_of_two(frame_len)) {
        return SYN_ERR_INVALID_WAVETABLE;
    }

    for (f = 0u; f < num_frames; ++f) {
        if (frames[f] == NULL) {
            return SYN_ERR_NULL_POINTER;
        }
    }
    for (f = 0u; f < num_frames; ++f) {
        for (i = 0u; i < frame_len; ++i) {
            double s = frames[f][i];
            if (!syn_isfinite_d(s)) {
                return SYN_ERR_NON_FINITE_INPUT;
            }
            if (syn_abs_d(s) > SYN_MAX_WAVETABLE_SAMPLE) {
                return SYN_ERR_INVALID_WAVETABLE;
            }
        }
    }

    k = frame_len / 2u;
    while (k >= 1u) {
        ++num_levels;
        if (k == 1u) {
            break;
        }
        k >>= 1u;
    }

    if (!checked_mul_size(num_levels, num_frames, &nf_fl) ||
        !checked_mul_size(nf_fl, frame_len, &total_samples)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }

    mip_k_max = (size_t *)calloc(num_levels, sizeof(size_t));
    mip_tables = alloc_doubles(total_samples);
    base_re = alloc_doubles(frame_len);
    base_im = alloc_doubles(frame_len);
    work_re = alloc_doubles(frame_len);
    work_im = alloc_doubles(frame_len);
    bank = (syn_wavetable_bank_t *)calloc(1u, sizeof(*bank));
    if (mip_k_max == NULL || mip_tables == NULL || base_re == NULL || base_im == NULL ||
        work_re == NULL || work_im == NULL || bank == NULL) {
        err = SYN_ERR_ALLOC;
        goto fail;
    }

    k = frame_len / 2u;
    for (i = 0u; i < num_levels; ++i) {
        mip_k_max[i] = k;
        k >>= 1u;
    }

    for (f = 0u; f < num_frames; ++f) {
        size_t lvl_idx;
        for (i = 0u; i < frame_len; ++i) {
            base_re[i] = syn_flush_denormal(frames[f][i]);
            base_im[i] = 0.0;
        }
        fft_radix2(base_re, base_im, frame_len, 0);

        for (lvl_idx = 0u; lvl_idx < num_levels; ++lvl_idx) {
            size_t k_max = mip_k_max[lvl_idx];
            size_t taper_start = (k_max >= 8u) ? ((k_max * 7u) / 8u) : (k_max + 1u);
            size_t bin;
            size_t offset = (lvl_idx * num_frames + f) * frame_len;

            for (i = 0u; i < frame_len; ++i) {
                work_re[i] = 0.0;
                work_im[i] = 0.0;
            }
            work_re[0] = base_re[0];
            work_im[0] = base_im[0];

            for (bin = 1u; bin <= k_max; ++bin) {
                double gain;
                size_t mirror;
                if (bin >= frame_len / 2u) {
                    gain = (lvl_idx == 0u) ? 1.0 : 0.0;
                } else if (bin >= taper_start) {
                    double span = (double)(k_max - taper_start + 1u);
                    double pos = (double)(bin - taper_start) / span;
                    gain = 0.5 * (1.0 + syn_cos(SYN_PI * pos));
                } else {
                    gain = 1.0;
                }
                work_re[bin] = base_re[bin] * gain;
                work_im[bin] = base_im[bin] * gain;
                mirror = frame_len - bin;
                if (mirror != bin) {
                    work_re[mirror] = base_re[mirror] * gain;
                    work_im[mirror] = base_im[mirror] * gain;
                }
            }

            fft_radix2(work_re, work_im, frame_len, 1);
            for (i = 0u; i < frame_len; ++i) {
                if (!syn_isfinite_d(work_re[i]) || !syn_isfinite_d(work_im[i])) {
                    err = SYN_ERR_NON_FINITE_OUTPUT;
                    goto fail;
                }
                mip_tables[offset + i] = syn_flush_denormal(work_re[i]);
            }
        }
    }

    zero_and_free_doubles(&base_re, frame_len);
    zero_and_free_doubles(&base_im, frame_len);
    zero_and_free_doubles(&work_re, frame_len);
    zero_and_free_doubles(&work_im, frame_len);

    bank->num_frames = num_frames;
    bank->frame_len = frame_len;
    bank->frame_mask = frame_len - 1u;
    bank->num_levels = num_levels;
    bank->mip_k_max = mip_k_max;
    bank->mip_tables = mip_tables;
    *out = bank;
    return SYN_OK;

fail:
    zero_and_free_doubles(&base_re, frame_len);
    zero_and_free_doubles(&base_im, frame_len);
    zero_and_free_doubles(&work_re, frame_len);
    zero_and_free_doubles(&work_im, frame_len);
    zero_and_free_doubles(&mip_tables, total_samples);
    zero_and_free_sizes(&mip_k_max, num_levels);
    if (bank != NULL) {
        secure_zero_bytes(bank, sizeof(*bank));
        free(bank);
    }
    return err;
}

syn_error_t syn_wavetable_bank_basic_shapes(size_t frame_len, syn_wavetable_bank_t **out) {
    double *buf = NULL;
    const double *ptrs[4];
    size_t total = 0u;
    size_t i;
    double n;
    syn_error_t err;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (frame_len < SYN_MIN_FRAME_LEN || frame_len > SYN_MAX_FRAME_LEN ||
        !is_power_of_two(frame_len)) {
        return SYN_ERR_INVALID_WAVETABLE;
    }
    if (!checked_mul_size(4u, frame_len, &total)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    buf = alloc_doubles(total);
    if (buf == NULL) {
        return SYN_ERR_ALLOC;
    }
    n = (double)frame_len;
    for (i = 0u; i < 4u; ++i) {
        ptrs[i] = buf + i * frame_len;
    }
    for (i = 0u; i < frame_len; ++i) {
        double p = (double)i / n;
        buf[0u * frame_len + i] = syn_sin(p * SYN_TAU);
        if (p < 0.25) {
            buf[1u * frame_len + i] = 4.0 * p;
        } else if (p < 0.75) {
            buf[1u * frame_len + i] = 2.0 - 4.0 * p;
        } else {
            buf[1u * frame_len + i] = 4.0 * p - 4.0;
        }
        buf[2u * frame_len + i] = 2.0 * p - 1.0;
        buf[3u * frame_len + i] = (p < 0.5) ? 1.0 : -1.0;
    }
    err = syn_wavetable_bank_from_frames(ptrs, 4u, frame_len, out);
    zero_and_free_doubles(&buf, total);
    return err;
}

syn_error_t syn_wavetable_bank_pwm_sweep(size_t num_frames, size_t frame_len,
                                         syn_wavetable_bank_t **out) {
    double *buf = NULL;
    const double *ptrs[SYN_MAX_FRAMES];
    size_t total = 0u;
    size_t f;
    size_t i;
    syn_error_t err;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (num_frames == 0u || num_frames > SYN_MAX_FRAMES) {
        return SYN_ERR_INVALID_WAVETABLE;
    }
    if (frame_len < SYN_MIN_FRAME_LEN || frame_len > SYN_MAX_FRAME_LEN ||
        !is_power_of_two(frame_len)) {
        return SYN_ERR_INVALID_WAVETABLE;
    }
    if (!checked_mul_size(num_frames, frame_len, &total)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    buf = alloc_doubles(total);
    if (buf == NULL) {
        return SYN_ERR_ALLOC;
    }
    for (f = 0u; f < num_frames; ++f) {
        double t = (num_frames == 1u) ? 0.0 : ((double)f / (double)(num_frames - 1u));
        double duty = 0.5 - 0.45 * t;
        ptrs[f] = buf + f * frame_len;
        for (i = 0u; i < frame_len; ++i) {
            double p = (double)i / (double)frame_len;
            buf[f * frame_len + i] = (p < duty) ? 1.0 : -1.0;
        }
    }
    err = syn_wavetable_bank_from_frames(ptrs, num_frames, frame_len, out);
    zero_and_free_doubles(&buf, total);
    return err;
}

syn_error_t syn_wavetable_bank_harmonic_morph(size_t num_frames, size_t frame_len,
                                              syn_wavetable_bank_t **out) {
    double *buf = NULL;
    const double *ptrs[SYN_MAX_FRAMES];
    size_t total = 0u;
    size_t max_h;
    size_t f;
    size_t h;
    size_t i;
    syn_error_t err;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (num_frames == 0u || num_frames > SYN_MAX_FRAMES) {
        return SYN_ERR_INVALID_WAVETABLE;
    }
    if (frame_len < SYN_MIN_FRAME_LEN || frame_len > SYN_MAX_FRAME_LEN ||
        !is_power_of_two(frame_len)) {
        return SYN_ERR_INVALID_WAVETABLE;
    }
    if (!checked_mul_size(num_frames, frame_len, &total)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    buf = alloc_doubles(total);
    if (buf == NULL) {
        return SYN_ERR_ALLOC;
    }
    max_h = syn_min_sz(frame_len / 4u, 32u);
    for (f = 0u; f < num_frames; ++f) {
        double morph = (num_frames == 1u) ? 0.0 : ((double)f / (double)(num_frames - 1u));
        double active_h = 1.0 + morph * (double)(max_h - 1u);
        double norm = 0.0;
        ptrs[f] = buf + f * frame_len;
        for (h = 1u; h <= max_h; ++h) {
            double weight = syn_clamp_d(active_h + 1.0 - (double)h, 0.0, 1.0) / (double)h;
            if (weight > 0.0) {
                norm += weight;
                for (i = 0u; i < frame_len; ++i) {
                    double p = (double)i / (double)frame_len;
                    buf[f * frame_len + i] += weight * syn_sin(SYN_TAU * (double)h * p);
                }
            }
        }
        if (norm > 0.0) {
            for (i = 0u; i < frame_len; ++i) {
                buf[f * frame_len + i] /= norm;
            }
        }
    }
    err = syn_wavetable_bank_from_frames(ptrs, num_frames, frame_len, out);
    zero_and_free_doubles(&buf, total);
    return err;
}

syn_error_t syn_wavetable_bank_clone(const syn_wavetable_bank_t *src, syn_wavetable_bank_t **out) {
    size_t nf_fl = 0u;
    size_t total_samples = 0u;
    size_t k_bytes = 0u;
    size_t t_bytes = 0u;
    syn_wavetable_bank_t *dst = NULL;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(src->num_levels, src->num_frames, &nf_fl) ||
        !checked_mul_size(nf_fl, src->frame_len, &total_samples) ||
        !checked_mul_size(src->num_levels, sizeof(size_t), &k_bytes) ||
        !checked_mul_size(total_samples, sizeof(double), &t_bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    dst = (syn_wavetable_bank_t *)calloc(1u, sizeof(*dst));
    if (dst == NULL) {
        return SYN_ERR_ALLOC;
    }
    dst->mip_k_max = (size_t *)calloc(src->num_levels, sizeof(size_t));
    dst->mip_tables = alloc_doubles(total_samples);
    if (dst->mip_k_max == NULL || dst->mip_tables == NULL) {
        zero_and_free_doubles(&dst->mip_tables, total_samples);
        zero_and_free_sizes(&dst->mip_k_max, src->num_levels);
        secure_zero_bytes(dst, sizeof(*dst));
        free(dst);
        return SYN_ERR_ALLOC;
    }
    dst->num_frames = src->num_frames;
    dst->frame_len = src->frame_len;
    dst->frame_mask = src->frame_mask;
    dst->num_levels = src->num_levels;
    memcpy(dst->mip_k_max, src->mip_k_max, k_bytes);
    memcpy(dst->mip_tables, src->mip_tables, t_bytes);
    *out = dst;
    return SYN_OK;
}

void syn_wavetable_bank_destroy(syn_wavetable_bank_t **bank) {
    size_t nf_fl = 0u;
    size_t total = 0u;
    syn_wavetable_bank_t *b;
    if (bank == NULL || *bank == NULL) {
        return;
    }
    b = *bank;
    if (checked_mul_size(b->num_levels, b->num_frames, &nf_fl) &&
        checked_mul_size(nf_fl, b->frame_len, &total)) {
        zero_and_free_doubles(&b->mip_tables, total);
    } else {
        free(b->mip_tables);
        b->mip_tables = NULL;
    }
    zero_and_free_sizes(&b->mip_k_max, b->num_levels);
    secure_zero_bytes(b, sizeof(*b));
    free(b);
    *bank = NULL;
}

size_t syn_wavetable_bank_num_frames(const syn_wavetable_bank_t *bank) {
    return bank == NULL ? 0u : bank->num_frames;
}

size_t syn_wavetable_bank_frame_len(const syn_wavetable_bank_t *bank) {
    return bank == NULL ? 0u : bank->frame_len;
}

size_t syn_wavetable_bank_num_levels(const syn_wavetable_bank_t *bank) {
    return bank == NULL ? 0u : bank->num_levels;
}

int syn_wavetable_bank_level_max_harmonic(const syn_wavetable_bank_t *bank, size_t level,
                                          size_t *out_k) {
    if (bank == NULL || out_k == NULL || level >= bank->num_levels) {
        return 0;
    }
    *out_k = bank->mip_k_max[level];
    return 1;
}

double syn_wavetable_bank_read_mip_sample(const syn_wavetable_bank_t *bank, size_t level,
                                          size_t frame_idx, size_t sample_idx) {
    size_t lvl;
    size_t frm;
    size_t idx;
    if (bank == NULL || bank->num_levels == 0u || bank->num_frames == 0u ||
        bank->frame_len == 0u) {
        return 0.0;
    }
    lvl = syn_min_sz(level, bank->num_levels - 1u);
    frm = syn_min_sz(frame_idx, bank->num_frames - 1u);
    idx = sample_idx & bank->frame_mask;
    return bank->mip_tables[(lvl * bank->num_frames + frm) * bank->frame_len + idx];
}

static double wt_sample_frame_phase(const syn_wavetable_bank_t *bank, size_t level,
                                    size_t frame_idx, double phase,
                                    syn_sample_interpolation_t interp) {
    double pos = syn_rem_euclid(phase, 1.0) * (double)bank->frame_len;
    double fl = syn_floor(pos);
    size_t i0 = ((size_t)fl) & bank->frame_mask;
    double t = pos - fl;
    size_t base = (level * bank->num_frames + frame_idx) * bank->frame_len;

    if (interp == SYN_INTERP_LINEAR) {
        size_t i1 = (i0 + 1u) & bank->frame_mask;
        double y0 = bank->mip_tables[base + i0];
        double y1 = bank->mip_tables[base + i1];
        return syn_convex_mix(y0, y1, t);
    } else {
        size_t im1 = (i0 + bank->frame_len - 1u) & bank->frame_mask;
        size_t i1 = (i0 + 1u) & bank->frame_mask;
        size_t i2 = (i0 + 2u) & bank->frame_mask;
        double ym1 = bank->mip_tables[base + im1];
        double y0 = bank->mip_tables[base + i0];
        double y1 = bank->mip_tables[base + i1];
        double y2 = bank->mip_tables[base + i2];
        double c0 = y0;
        double c1 = 0.5 * (y1 - ym1);
        double c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
        double c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
        return syn_flush_denormal(((c3 * t + c2) * t + c1) * t + c0);
    }
}

static double wt_eval_level(const syn_wavetable_bank_t *bank, size_t lvl, size_t f0, size_t f1,
                            double f_frac, double phase, syn_sample_interpolation_t interp) {
    double s0 = wt_sample_frame_phase(bank, lvl, f0, phase, interp);
    if (f1 == f0 || f_frac == 0.0) {
        return s0;
    } else {
        double s1 = wt_sample_frame_phase(bank, lvl, f1, phase, interp);
        return syn_convex_mix(s0, s1, f_frac);
    }
}

double syn_wavetable_bank_sample_bandlimited(const syn_wavetable_bank_t *bank, double wt_pos,
                                             double phase, double freq_hz, double sample_rate_hz,
                                             syn_sample_interpolation_t interp) {
    double nyquist_k;
    size_t chosen_lvl;
    size_t lvl_idx;
    double wt_clamped;
    double f_pos;
    size_t f0;
    size_t f1;
    double f_frac;
    double s_fine;

    if (bank == NULL || bank->num_levels == 0u || bank->num_frames == 0u) {
        return 0.0;
    }
    if (!syn_isfinite_d(freq_hz) || !syn_isfinite_d(sample_rate_hz) ||
        freq_hz <= 0.0 || sample_rate_hz <= 0.0 || freq_hz >= 0.495 * sample_rate_hz) {
        return 0.0;
    }

    nyquist_k = syn_max_d(0.49 * sample_rate_hz / freq_hz, 1.0);
    chosen_lvl = bank->num_levels - 1u;
    for (lvl_idx = 0u; lvl_idx < bank->num_levels; ++lvl_idx) {
        if ((double)bank->mip_k_max[lvl_idx] <= nyquist_k) {
            chosen_lvl = lvl_idx;
            break;
        }
    }

    wt_clamped = syn_isfinite_d(wt_pos) ? syn_clamp_d(wt_pos, 0.0, 1.0) : 0.0;
    f_pos = wt_clamped * (double)(bank->num_frames - 1u);
    f0 = (size_t)syn_floor(f_pos);
    f1 = syn_min_sz(f0 + 1u, bank->num_frames - 1u);
    f_frac = f_pos - (double)f0;

    s_fine = wt_eval_level(bank, chosen_lvl, f0, f1, f_frac, phase, interp);
    if (chosen_lvl + 1u < bank->num_levels) {
        double k_lvl = (double)bank->mip_k_max[chosen_lvl];
        double alpha = syn_clamp_d(nyquist_k / k_lvl - 1.0, 0.0, 1.0);
        double s_coarse = wt_eval_level(bank, chosen_lvl + 1u, f0, f1, f_frac, phase, interp);
        return syn_convex_mix(s_coarse, s_fine, alpha);
    }
    return s_fine;
}

syn_wavetable_config_t syn_wavetable_default_config(void) {
    syn_wavetable_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.wt_pos = 0.35;
    cfg.interpolation = SYN_INTERP_CUBIC_HERMITE;
    cfg.unison_voices = 1u;
    cfg.unison_detune_cents = 12.0;
    cfg.stereo_spread = 0.5;
    cfg.phase_distortion = 0.0;
    cfg.wavefold_drive = 1.0;
    cfg.wavefold_mix = 0.0;
    cfg.spectral_tilt = 0.0;
    return cfg;
}

syn_error_t syn_wavetable_config_validate(const syn_wavetable_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (cfg->interpolation != SYN_INTERP_LINEAR &&
        cfg->interpolation != SYN_INTERP_CUBIC_HERMITE) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    err = syn_validate_unit(cfg->wt_pos);
    if (err != SYN_OK) { return err; }
    if (cfg->unison_voices == 0u || cfg->unison_voices > SYN_MAX_UNISON) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    err = syn_validate_range(cfg->unison_detune_cents, 0.0, SYN_MAX_UNISON_DETUNE_CENTS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->stereo_spread);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->phase_distortion);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->wavefold_drive, 1.0, SYN_MAX_WAVEFOLD_DRIVE);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->wavefold_mix);
    if (err != SYN_OK) { return err; }
    return syn_validate_bipolar(cfg->spectral_tilt);
}

static syn_wavetable_config_t canonicalize_wt_config(const syn_wavetable_config_t *in) {
    syn_wavetable_config_t out;
    memset(&out, 0, sizeof(out));
    out.wt_pos = canon_stored(in->wt_pos);
    out.interpolation = in->interpolation;
    out.unison_voices = in->unison_voices;
    out.unison_detune_cents = canon_stored(in->unison_detune_cents);
    out.stereo_spread = canon_stored(in->stereo_spread);
    out.phase_distortion = canon_stored(in->phase_distortion);
    out.wavefold_drive = canon_stored(in->wavefold_drive);
    out.wavefold_mix = canon_stored(in->wavefold_mix);
    out.spectral_tilt = canon_stored(in->spectral_tilt);
    return out;
}

double syn_warp_phase_distortion(double phase, double pd_amount) {
    double p_rem = syn_isfinite_d(phase) ? syn_rem_euclid(phase, 1.0) : 0.0;
    double p = (syn_isfinite_d(p_rem) && p_rem != 0.0) ? p_rem : 0.0;
    double pd = syn_isfinite_d(pd_amount) ? syn_clamp_d(pd_amount, 0.0, 1.0) : 0.0;
    double pivot;
    double out;
    if (pd == 0.0) {
        return syn_flush_denormal(p);
    }
    pivot = 0.5 - 0.45 * pd;
    if (p < pivot) {
        out = 0.5 * (p / pivot);
    } else {
        out = 0.5 + 0.5 * ((p - pivot) / (1.0 - pivot));
    }
    return syn_flush_denormal(out);
}

double syn_apply_wavefolder(double x, double drive, double mix) {
    double xc = syn_isfinite_d(x) ? syn_clamp_d(x, -4.0, 4.0) : 0.0;
    double m = syn_isfinite_d(mix) ? syn_clamp_d(mix, 0.0, 1.0) : 0.0;
    double d;
    double folded;
    if (m == 0.0) {
        return syn_flush_denormal(xc);
    }
    d = syn_isfinite_d(drive) ? syn_clamp_d(drive, 1.0, SYN_MAX_WAVEFOLD_DRIVE) : 1.0;
    folded = syn_sin(xc * d * SYN_PIO2);
    return syn_convex_mix(xc, folded, m);
}

struct syn_wavetable_voice {
    double sample_rate_hz;
    double phases[SYN_MAX_UNISON];
    double tilt_lp_l;
    double tilt_lp_r;
    double tilt_alpha;
};

static double wt_compute_tilt_alpha(double sr) {
    double w = syn_clamp_d(SYN_TAU * 1000.0 / sr, 1.0e-4, 1.5);
    return syn_clamp_d(1.0 - syn_exp(-w), 1.0e-6, 0.999);
}

static void wt_voice_init_internal(syn_wavetable_voice_t *v, double sr) {
    memset(v, 0, sizeof(*v));
    v->sample_rate_hz = sr;
    v->tilt_alpha = wt_compute_tilt_alpha(sr);
}

syn_error_t syn_wavetable_voice_create(double sample_rate_hz, syn_wavetable_voice_t **out) {
    syn_error_t err;
    syn_wavetable_voice_t *v;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }

    v = (syn_wavetable_voice_t *)calloc(1u, sizeof(*v));
    if (v == NULL) {
        return SYN_ERR_ALLOC;
    }
    wt_voice_init_internal(v, sample_rate_hz);
    *out = v;
    return SYN_OK;
}

void syn_wavetable_voice_destroy(syn_wavetable_voice_t **voice) {
    if (voice == NULL || *voice == NULL) {
        return;
    }
    secure_zero_bytes(*voice, sizeof(**voice));
    free(*voice);
    *voice = NULL;
}

syn_error_t syn_wavetable_voice_set_sample_rate(syn_wavetable_voice_t *voice,
                                                double sample_rate_hz) {
    syn_error_t err;
    if (voice == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    voice->sample_rate_hz = sample_rate_hz;
    voice->tilt_alpha = wt_compute_tilt_alpha(sample_rate_hz);
    return SYN_OK;
}

void syn_wavetable_voice_note_on(syn_wavetable_voice_t *voice, size_t unison_voices) {
    size_t n;
    size_t i;
    if (voice == NULL) {
        return;
    }
    n = unison_voices < 1u ? 1u : (unison_voices > SYN_MAX_UNISON ? SYN_MAX_UNISON : unison_voices);
    for (i = 0u; i < SYN_MAX_UNISON; ++i) {
        voice->phases[i] = (n == 1u) ? 0.0 : ((double)i / (double)n);
    }
    voice->tilt_lp_l = 0.0;
    voice->tilt_lp_r = 0.0;
}

void syn_wavetable_voice_reset(syn_wavetable_voice_t *voice) {
    size_t i;
    if (voice == NULL) {
        return;
    }
    for (i = 0u; i < SYN_MAX_UNISON; ++i) {
        voice->phases[i] = 0.0;
    }
    voice->tilt_lp_l = 0.0;
    voice->tilt_lp_r = 0.0;
}

void syn_wavetable_voice_process_sample(syn_wavetable_voice_t *voice,
                                        const syn_wavetable_bank_t *bank,
                                        const syn_wavetable_config_t *cfg,
                                        double note_hz, double wt_pos_offset,
                                        double *out_l, double *out_r) {
    double sr;
    double base_hz;
    size_t n_uni;
    double wt_pos;
    double spread;
    double detune_cents;
    double sum_l = 0.0;
    double sum_r = 0.0;
    size_t u;
    double norm_uni;
    double mono_norm;
    double pre_l;
    double pre_r;
    double tilt;
    double a;
    double hp_l;
    double hp_r;

    if (out_l != NULL) { *out_l = 0.0; }
    if (out_r != NULL) { *out_r = 0.0; }
    if (voice == NULL || bank == NULL || cfg == NULL || out_l == NULL || out_r == NULL) {
        return;
    }

    sr = voice->sample_rate_hz;
    base_hz = (syn_isfinite_d(note_hz) && note_hz > 0.0) ? note_hz : 0.0;
    n_uni = cfg->unison_voices < 1u
        ? 1u
        : (cfg->unison_voices > SYN_MAX_UNISON ? SYN_MAX_UNISON : cfg->unison_voices);
    wt_pos = syn_clamp_d(
        cfg->wt_pos + (syn_isfinite_d(wt_pos_offset) ? wt_pos_offset : 0.0),
        0.0, 1.0);
    spread = syn_clamp_d(cfg->stereo_spread, 0.0, 1.0);
    detune_cents = syn_clamp_d(cfg->unison_detune_cents, 0.0, SYN_MAX_UNISON_DETUNE_CENTS);

    for (u = 0u; u < n_uni; ++u) {
        double norm_offset = (n_uni == 1u)
            ? 0.0
            : ((double)u / (double)(n_uni - 1u) - 0.5);
        double cents = norm_offset * detune_cents;
        double freq_u = base_hz * syn_pow2(cents / 1200.0);
        double phase_u = voice->phases[u];
        double warped_phase = syn_warp_phase_distortion(phase_u, cfg->phase_distortion);
        double raw = syn_wavetable_bank_sample_bandlimited(
            bank, wt_pos, warped_phase, freq_u, sr, cfg->interpolation);
        double shaped = syn_apply_wavefolder(raw, cfg->wavefold_drive, cfg->wavefold_mix);
        double phase_inc = (syn_isfinite_d(freq_u) && freq_u > 0.0 && freq_u < 0.495 * sr)
            ? (freq_u / sr)
            : 0.0;
        double next_p = syn_rem_euclid(phase_u + phase_inc, 1.0);
        double pan = syn_clamp_d(norm_offset * 2.0 * spread, -1.0, 1.0);
        double theta = (pan + 1.0) * SYN_PIO4;
        double gain_l = 1.0;
        double gain_r = 0.0;

        voice->phases[u] = syn_isfinite_d(next_p) ? next_p : 0.0;
        syn_sincos(theta, &gain_r, &gain_l);
        sum_l += shaped * gain_l;
        sum_r += shaped * gain_r;
    }

    norm_uni = 1.0 / (double)n_uni;
    mono_norm = (n_uni == 1u) ? SYN_SQRT2 : 1.0;
    pre_l = syn_flush_denormal(sum_l * norm_uni * mono_norm);
    pre_r = syn_flush_denormal(sum_r * norm_uni * mono_norm);

    tilt = syn_clamp_d(cfg->spectral_tilt, -1.0, 1.0);
    if (tilt == 0.0) {
        *out_l = pre_l;
        *out_r = pre_r;
        return;
    }

    a = voice->tilt_alpha;
    voice->tilt_lp_l = syn_flush_denormal(voice->tilt_lp_l + a * (pre_l - voice->tilt_lp_l));
    voice->tilt_lp_r = syn_flush_denormal(voice->tilt_lp_r + a * (pre_r - voice->tilt_lp_r));
    hp_l = pre_l - voice->tilt_lp_l;
    hp_r = pre_r - voice->tilt_lp_r;
    *out_l = syn_flush_denormal(pre_l + tilt * (hp_l - voice->tilt_lp_l) * 0.5);
    *out_r = syn_flush_denormal(pre_r + tilt * (hp_r - voice->tilt_lp_r) * 0.5);
}

/* ================================================================== */
/* Polyphonic Voice Allocator with MPE Isolation                      */
/* ================================================================== */

struct syn_voice_allocator {
    size_t max_voices;
    syn_steal_policy_t policy;
    syn_voice_slot_t *slots;
    uint64_t next_age;
    double channel_bend[16];
    double channel_aftertouch[16];
    double channel_cc74[16];
};

static syn_voice_slot_t default_voice_slot(void) {
    syn_voice_slot_t s;
    memset(&s, 0, sizeof(s));
    s.state = SYN_VOICE_IDLE;
    s.cc74 = 0.5;
    return s;
}

static void allocator_reset_internal(syn_voice_allocator_t *alloc) {
    size_t i;
    for (i = 0u; i < alloc->max_voices; ++i) {
        alloc->slots[i] = default_voice_slot();
    }
    alloc->next_age = 1u;
    for (i = 0u; i < 16u; ++i) {
        alloc->channel_bend[i] = 0.0;
        alloc->channel_aftertouch[i] = 0.0;
        alloc->channel_cc74[i] = 0.5;
    }
}

static void allocator_copy_existing(syn_voice_allocator_t *dst, const syn_voice_allocator_t *src) {
    size_t i;
    dst->max_voices = src->max_voices;
    dst->policy = src->policy;
    dst->next_age = src->next_age;
    for (i = 0u; i < 16u; ++i) {
        dst->channel_bend[i] = src->channel_bend[i];
        dst->channel_aftertouch[i] = src->channel_aftertouch[i];
        dst->channel_cc74[i] = src->channel_cc74[i];
    }
    for (i = 0u; i < dst->max_voices; ++i) {
        dst->slots[i] = src->slots[i];
    }
}

syn_error_t syn_voice_allocator_create(size_t max_voices, syn_steal_policy_t policy,
                                       syn_voice_allocator_t **out) {
    syn_voice_allocator_t *alloc;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (max_voices == 0u || max_voices > SYN_MAX_VOICES) {
        return SYN_ERR_INVALID_VOICE_COUNT;
    }
    if (policy < SYN_STEAL_OLDEST || policy > SYN_STEAL_HIGHEST) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    alloc = (syn_voice_allocator_t *)calloc(1u, sizeof(*alloc));
    if (alloc == NULL) {
        return SYN_ERR_ALLOC;
    }
    alloc->slots = (syn_voice_slot_t *)calloc(max_voices, sizeof(syn_voice_slot_t));
    if (alloc->slots == NULL) {
        secure_zero_bytes(alloc, sizeof(*alloc));
        free(alloc);
        return SYN_ERR_ALLOC;
    }
    alloc->max_voices = max_voices;
    alloc->policy = policy;
    allocator_reset_internal(alloc);
    *out = alloc;
    return SYN_OK;
}

void syn_voice_allocator_destroy(syn_voice_allocator_t **alloc) {
    syn_voice_allocator_t *a;
    size_t bytes = 0u;
    if (alloc == NULL || *alloc == NULL) {
        return;
    }
    a = *alloc;
    if (a->slots != NULL) {
        if (checked_mul_size(a->max_voices, sizeof(syn_voice_slot_t), &bytes)) {
            secure_zero_bytes(a->slots, bytes);
        }
        free(a->slots);
        a->slots = NULL;
    }
    secure_zero_bytes(a, sizeof(*a));
    free(a);
    *alloc = NULL;
}

size_t syn_voice_allocator_max_voices(const syn_voice_allocator_t *alloc) {
    return alloc == NULL ? 0u : alloc->max_voices;
}

syn_steal_policy_t syn_voice_allocator_policy(const syn_voice_allocator_t *alloc) {
    return alloc == NULL ? SYN_STEAL_OLDEST : alloc->policy;
}

syn_error_t syn_voice_allocator_set_policy(syn_voice_allocator_t *alloc,
                                           syn_steal_policy_t policy) {
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (policy < SYN_STEAL_OLDEST || policy > SYN_STEAL_HIGHEST) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    alloc->policy = policy;
    return SYN_OK;
}

const syn_voice_slot_t *syn_voice_allocator_slots(const syn_voice_allocator_t *alloc,
                                                  size_t *out_count) {
    if (out_count != NULL) {
        *out_count = (alloc == NULL) ? 0u : alloc->max_voices;
    }
    return (alloc == NULL) ? NULL : alloc->slots;
}

size_t syn_voice_allocator_active_count(const syn_voice_allocator_t *alloc) {
    size_t i;
    size_t count = 0u;
    if (alloc == NULL) {
        return 0u;
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state != SYN_VOICE_IDLE) {
            ++count;
        }
    }
    return count;
}

void syn_voice_allocator_reset(syn_voice_allocator_t *alloc) {
    if (alloc == NULL) {
        return;
    }
    allocator_reset_internal(alloc);
}

static void allocator_assign_slot(syn_voice_allocator_t *alloc, size_t idx, uint8_t channel,
                                  uint8_t note, double velocity) {
    size_t ch = (size_t)channel;
    uint64_t age = alloc->next_age;
    syn_voice_slot_t s;
    if (alloc->next_age < UINT64_MAX) {
        alloc->next_age += 1u;
    }
    memset(&s, 0, sizeof(s));
    s.state = SYN_VOICE_ACTIVE;
    s.channel = channel;
    s.note = note;
    s.velocity = velocity;
    s.age = age;
    s.amp_level = velocity;
    s.pitch_bend_semitones = alloc->channel_bend[ch];
    s.aftertouch = alloc->channel_aftertouch[ch];
    s.cc74 = alloc->channel_cc74[ch];
    alloc->slots[idx] = s;
}

static size_t allocator_pick_steal(const syn_voice_allocator_t *alloc, int prefer_releasing) {
    size_t best_idx = 0u;
    int found = 0;
    size_t i;

    for (i = 0u; i < alloc->max_voices; ++i) {
        const syn_voice_slot_t *slot = &alloc->slots[i];
        const syn_voice_slot_t *best;
        int better = 0;
        if (prefer_releasing && slot->state != SYN_VOICE_RELEASING) {
            continue;
        }
        if (!found) {
            best_idx = i;
            found = 1;
            continue;
        }
        best = &alloc->slots[best_idx];
        switch (alloc->policy) {
            case SYN_STEAL_OLDEST:
                better = slot->age < best->age;
                break;
            case SYN_STEAL_QUIETEST:
                better = (slot->amp_level < best->amp_level) ||
                         (slot->amp_level == best->amp_level && slot->age < best->age);
                break;
            case SYN_STEAL_LOWEST:
                better = (slot->note < best->note) ||
                         (slot->note == best->note && slot->age < best->age);
                break;
            case SYN_STEAL_HIGHEST:
                better = (slot->note > best->note) ||
                         (slot->note == best->note && slot->age < best->age);
                break;
            default:
                better = slot->age < best->age;
                break;
        }
        if (better) {
            best_idx = i;
        }
    }
    return best_idx;
}

syn_error_t syn_voice_allocator_allocate(syn_voice_allocator_t *alloc, uint8_t channel,
                                         uint8_t note, double velocity,
                                         syn_allocation_outcome_t *out) {
    syn_error_t err;
    double vel;
    size_t i;
    int releasing_exists = 0;
    size_t idx;

    if (alloc == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    if (channel > 15u || note > 127u) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_unit(velocity);
    if (err != SYN_OK) { return err; }
    vel = syn_flush_coeff(velocity);

    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state != SYN_VOICE_IDLE &&
            alloc->slots[i].channel == channel &&
            alloc->slots[i].note == note) {
            allocator_assign_slot(alloc, i, channel, note, vel);
            out->slot = i;
            out->stolen = 0;
            return SYN_OK;
        }
    }

    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state == SYN_VOICE_IDLE) {
            allocator_assign_slot(alloc, i, channel, note, vel);
            out->slot = i;
            out->stolen = 0;
            return SYN_OK;
        }
    }

    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state == SYN_VOICE_RELEASING) {
            releasing_exists = 1;
            break;
        }
    }
    idx = allocator_pick_steal(alloc, releasing_exists);
    allocator_assign_slot(alloc, idx, channel, note, vel);
    out->slot = idx;
    out->stolen = 1;
    return SYN_OK;
}

syn_error_t syn_voice_allocator_release_note(syn_voice_allocator_t *alloc, uint8_t channel,
                                             uint8_t note, size_t *out_count) {
    size_t i;
    size_t count = 0u;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (out_count != NULL) {
        *out_count = 0u;
    }
    if (channel > 15u || note > 127u) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state == SYN_VOICE_ACTIVE &&
            alloc->slots[i].channel == channel &&
            alloc->slots[i].note == note) {
            alloc->slots[i].state = SYN_VOICE_RELEASING;
            ++count;
        }
    }
    if (out_count != NULL) {
        *out_count = count;
    }
    return SYN_OK;
}

syn_error_t syn_voice_allocator_set_amp_level(syn_voice_allocator_t *alloc, size_t slot,
                                              double level) {
    syn_error_t err;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (slot >= alloc->max_voices) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_unit(level);
    if (err != SYN_OK) { return err; }
    alloc->slots[slot].amp_level = syn_flush_coeff(level);
    return SYN_OK;
}

syn_error_t syn_voice_allocator_mark_idle(syn_voice_allocator_t *alloc, size_t slot) {
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (slot >= alloc->max_voices) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    alloc->slots[slot].state = SYN_VOICE_IDLE;
    alloc->slots[slot].amp_level = 0.0;
    return SYN_OK;
}

syn_error_t syn_voice_allocator_set_channel_pitch_bend(syn_voice_allocator_t *alloc,
                                                       uint8_t channel, double semitones) {
    syn_error_t err;
    double bend;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (channel > 15u) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_range(semitones, -SYN_MAX_PITCH_BEND_SEMITONES, SYN_MAX_PITCH_BEND_SEMITONES);
    if (err != SYN_OK) { return err; }
    bend = syn_canon_zero_d(syn_flush_denormal(semitones));
    alloc->channel_bend[channel] = bend;
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state != SYN_VOICE_IDLE && alloc->slots[i].channel == channel) {
            alloc->slots[i].pitch_bend_semitones = bend;
        }
    }
    return SYN_OK;
}

syn_error_t syn_voice_allocator_set_channel_aftertouch(syn_voice_allocator_t *alloc,
                                                       uint8_t channel, double value) {
    syn_error_t err;
    double at;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (channel > 15u) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_unit(value);
    if (err != SYN_OK) { return err; }
    at = syn_flush_coeff(value);
    alloc->channel_aftertouch[channel] = at;
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state != SYN_VOICE_IDLE && alloc->slots[i].channel == channel) {
            alloc->slots[i].aftertouch = at;
        }
    }
    return SYN_OK;
}

syn_error_t syn_voice_allocator_set_note_aftertouch(syn_voice_allocator_t *alloc,
                                                    uint8_t channel, uint8_t note, double value) {
    syn_error_t err;
    double at;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (channel > 15u || note > 127u) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_unit(value);
    if (err != SYN_OK) { return err; }
    at = syn_flush_coeff(value);
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state != SYN_VOICE_IDLE &&
            alloc->slots[i].channel == channel &&
            alloc->slots[i].note == note) {
            alloc->slots[i].aftertouch = at;
        }
    }
    return SYN_OK;
}

syn_error_t syn_voice_allocator_set_channel_cc74(syn_voice_allocator_t *alloc,
                                                 uint8_t channel, double value) {
    syn_error_t err;
    double cc;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (channel > 15u) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_unit(value);
    if (err != SYN_OK) { return err; }
    cc = syn_flush_coeff(value);
    alloc->channel_cc74[channel] = cc;
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].state != SYN_VOICE_IDLE && alloc->slots[i].channel == channel) {
            alloc->slots[i].cc74 = cc;
        }
    }
    return SYN_OK;
}

/* ================================================================== */
/* Hybrid Polyphonic Synthesizer                                      */
/* ================================================================== */

typedef struct {
    syn_fm_voice_t fm;
    syn_wavetable_voice_t wt;
    syn_envelope_t amp_env;
    syn_envelope_t mod_env;
    syn_lfo_t lfo;
} synth_voice_t;

static void synth_voice_init(synth_voice_t *v, double sr, const syn_synth_config_t *cfg) {
    memset(v, 0, sizeof(*v));
    fm_voice_init_internal(&v->fm, sr, &cfg->fm_patch);
    wt_voice_init_internal(&v->wt, sr);
    env_init_internal(&v->amp_env, sr, &cfg->amp_envelope);
    env_init_internal(&v->mod_env, sr, &cfg->mod_envelope);
    lfo_init_internal(&v->lfo, sr, &cfg->lfo);
}

static void synth_voice_apply_config(synth_voice_t *v, double sr, const syn_synth_config_t *cfg) {
    size_t i;
    v->fm.sample_rate_hz = sr;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        v->fm.operators[i].envelope.sample_rate_hz = sr;
        v->fm.operators[i].envelope.config = canonicalize_env_config(&cfg->fm_patch.operators[i].envelope);
        env_recompute_steps(&v->fm.operators[i].envelope);
    }
    v->wt.sample_rate_hz = sr;
    v->wt.tilt_alpha = wt_compute_tilt_alpha(sr);
    v->amp_env.sample_rate_hz = sr;
    v->amp_env.config = canonicalize_env_config(&cfg->amp_envelope);
    env_recompute_steps(&v->amp_env);
    v->mod_env.sample_rate_hz = sr;
    v->mod_env.config = canonicalize_env_config(&cfg->mod_envelope);
    env_recompute_steps(&v->mod_env);
    v->lfo.sample_rate_hz = sr;
    v->lfo.config = canonicalize_lfo_config(&cfg->lfo);
    lfo_recompute_inc(&v->lfo);
}

static void synth_voice_note_on(synth_voice_t *v, uint8_t note, const syn_synth_config_t *cfg) {
    syn_fm_voice_note_on(&v->fm, note, &cfg->fm_patch);
    syn_wavetable_voice_note_on(&v->wt, cfg->wavetable.unison_voices);
    v->amp_env.config = canonicalize_env_config(&cfg->amp_envelope);
    env_recompute_steps(&v->amp_env);
    v->mod_env.config = canonicalize_env_config(&cfg->mod_envelope);
    env_recompute_steps(&v->mod_env);
    syn_envelope_trigger(&v->amp_env, note, 0.0);
    syn_envelope_trigger(&v->mod_env, note, 0.0);
    syn_lfo_trigger(&v->lfo);
}

static void synth_voice_note_off(synth_voice_t *v) {
    syn_fm_voice_note_off(&v->fm);
    syn_envelope_release(&v->amp_env);
    syn_envelope_release(&v->mod_env);
}

static void synth_voice_reset(synth_voice_t *v) {
    syn_fm_voice_reset(&v->fm);
    syn_wavetable_voice_reset(&v->wt);
    syn_envelope_reset(&v->amp_env);
    syn_envelope_reset(&v->mod_env);
    syn_lfo_trigger(&v->lfo);
}

static int synth_voice_is_active(const synth_voice_t *v) {
    return (syn_envelope_is_active(&v->amp_env) || syn_fm_voice_is_active(&v->fm)) ? 1 : 0;
}

syn_synth_config_t syn_synth_default_config(void) {
    syn_synth_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.max_voices = 16u;
    cfg.steal_policy = SYN_STEAL_OLDEST;
    cfg.fm_mix = 0.7;
    cfg.wt_mix = 0.5;
    cfg.master_gain = 0.8;
    cfg.soft_clip = 1;
    cfg.fm_patch = syn_fm_patch_default_config();
    cfg.wavetable = syn_wavetable_default_config();
    cfg.amp_envelope = syn_envelope_adsr_config(0.005, 0.2, 0.8, 0.25);
    cfg.mod_envelope = syn_envelope_adsr_config(0.01, 0.4, 0.2, 0.3);
    cfg.lfo = syn_lfo_default_config();
    cfg.lfo_to_pitch_semitones = 0.0;
    cfg.lfo_to_wt_pos = 0.0;
    cfg.lfo_to_fm_index = 0.0;
    cfg.mod_env_to_wt_pos = 0.25;
    cfg.mod_env_to_fm_index = 0.0;
    cfg.cc74_to_wt_pos = 0.5;
    cfg.aftertouch_to_fm_index = 0.5;
    return cfg;
}

syn_error_t syn_synth_config_validate(const syn_synth_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (cfg->max_voices == 0u || cfg->max_voices > SYN_MAX_VOICES) {
        return SYN_ERR_INVALID_VOICE_COUNT;
    }
    if (cfg->steal_policy < SYN_STEAL_OLDEST || cfg->steal_policy > SYN_STEAL_HIGHEST) {
        return SYN_ERR_INVALID_PARAMETER;
    }
    err = syn_validate_unit(cfg->fm_mix);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->wt_mix);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->master_gain, 0.0, SYN_MAX_MASTER_GAIN);
    if (err != SYN_OK) { return err; }
    err = syn_fm_patch_validate(&cfg->fm_patch);
    if (err != SYN_OK) { return err; }
    err = syn_wavetable_config_validate(&cfg->wavetable);
    if (err != SYN_OK) { return err; }
    err = syn_envelope_config_validate(&cfg->amp_envelope);
    if (err != SYN_OK) { return err; }
    err = syn_envelope_config_validate(&cfg->mod_envelope);
    if (err != SYN_OK) { return err; }
    err = syn_lfo_config_validate(&cfg->lfo);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->lfo_to_pitch_semitones, 0.0, 24.0);
    if (err != SYN_OK) { return err; }
    err = syn_validate_bipolar(cfg->lfo_to_wt_pos);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->lfo_to_fm_index, 0.0, 2.0);
    if (err != SYN_OK) { return err; }
    err = syn_validate_bipolar(cfg->mod_env_to_wt_pos);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->mod_env_to_fm_index, 0.0, 2.0);
    if (err != SYN_OK) { return err; }
    err = syn_validate_bipolar(cfg->cc74_to_wt_pos);
    if (err != SYN_OK) { return err; }
    return syn_validate_range(cfg->aftertouch_to_fm_index, 0.0, 2.0);
}

static syn_synth_config_t canonicalize_synth_config(const syn_synth_config_t *in) {
    syn_synth_config_t out;
    memset(&out, 0, sizeof(out));
    out.max_voices = in->max_voices;
    out.steal_policy = in->steal_policy;
    out.fm_mix = canon_stored(in->fm_mix);
    out.wt_mix = canon_stored(in->wt_mix);
    out.master_gain = canon_stored(in->master_gain);
    out.soft_clip = in->soft_clip ? 1 : 0;
    out.fm_patch = canonicalize_fm_patch(&in->fm_patch);
    out.wavetable = canonicalize_wt_config(&in->wavetable);
    out.amp_envelope = canonicalize_env_config(&in->amp_envelope);
    out.mod_envelope = canonicalize_env_config(&in->mod_envelope);
    out.lfo = canonicalize_lfo_config(&in->lfo);
    out.lfo_to_pitch_semitones = canon_stored(in->lfo_to_pitch_semitones);
    out.lfo_to_wt_pos = canon_stored(in->lfo_to_wt_pos);
    out.lfo_to_fm_index = canon_stored(in->lfo_to_fm_index);
    out.mod_env_to_wt_pos = canon_stored(in->mod_env_to_wt_pos);
    out.mod_env_to_fm_index = canon_stored(in->mod_env_to_fm_index);
    out.cc74_to_wt_pos = canon_stored(in->cc74_to_wt_pos);
    out.aftertouch_to_fm_index = canon_stored(in->aftertouch_to_fm_index);
    return out;
}

struct syn_synth {
    double sample_rate_hz;
    syn_synth_config_t config;
    syn_wavetable_bank_t *bank;
    syn_voice_allocator_t *allocator;
    synth_voice_t *voices;
    syn_voice_allocator_t *staging_allocator;
    synth_voice_t *staging_voices;
    double *staging_left;
    double *staging_right;
};

syn_error_t syn_synth_create_with_wavetable(double sample_rate_hz, const syn_synth_config_t *cfg,
                                            const syn_wavetable_bank_t *bank, syn_synth_t **out) {
    syn_error_t err;
    syn_synth_t *s = NULL;
    size_t i;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL || bank == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    err = syn_synth_config_validate(cfg);
    if (err != SYN_OK) { return err; }

    s = (syn_synth_t *)calloc(1u, sizeof(*s));
    if (s == NULL) {
        return SYN_ERR_ALLOC;
    }
    s->sample_rate_hz = sample_rate_hz;
    s->config = canonicalize_synth_config(cfg);

    err = syn_wavetable_bank_clone(bank, &s->bank);
    if (err != SYN_OK) { goto fail; }

    err = syn_voice_allocator_create(cfg->max_voices, cfg->steal_policy, &s->allocator);
    if (err != SYN_OK) { goto fail; }

    err = syn_voice_allocator_create(cfg->max_voices, cfg->steal_policy, &s->staging_allocator);
    if (err != SYN_OK) { goto fail; }

    s->voices = (synth_voice_t *)calloc(cfg->max_voices, sizeof(synth_voice_t));
    s->staging_voices = (synth_voice_t *)calloc(cfg->max_voices, sizeof(synth_voice_t));
    s->staging_left = alloc_doubles(SYN_MAX_BLOCK_SAMPLES);
    s->staging_right = alloc_doubles(SYN_MAX_BLOCK_SAMPLES);
    if (s->voices == NULL || s->staging_voices == NULL ||
        s->staging_left == NULL || s->staging_right == NULL) {
        err = SYN_ERR_ALLOC;
        goto fail;
    }

    for (i = 0u; i < cfg->max_voices; ++i) {
        synth_voice_init(&s->voices[i], sample_rate_hz, &s->config);
        s->staging_voices[i] = s->voices[i];
    }

    *out = s;
    return SYN_OK;

fail:
    syn_synth_destroy(&s);
    return err;
}

syn_error_t syn_synth_create(double sample_rate_hz, const syn_synth_config_t *cfg,
                             syn_synth_t **out) {
    syn_error_t err;
    syn_wavetable_bank_t *bank = NULL;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) { return err; }
    err = syn_synth_config_validate(cfg);
    if (err != SYN_OK) { return err; }

    err = syn_wavetable_bank_basic_shapes(SYN_DEFAULT_FRAME_LEN, &bank);
    if (err != SYN_OK) { return err; }

    err = syn_synth_create_with_wavetable(sample_rate_hz, cfg, bank, out);
    syn_wavetable_bank_destroy(&bank);
    return err;
}

syn_error_t syn_synth_clone(const syn_synth_t *src, syn_synth_t **out) {
    syn_synth_t *dst = NULL;
    syn_error_t err;
    size_t vbytes = 0u;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(src->config.max_voices, sizeof(synth_voice_t), &vbytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }

    dst = (syn_synth_t *)calloc(1u, sizeof(*dst));
    if (dst == NULL) {
        return SYN_ERR_ALLOC;
    }
    dst->sample_rate_hz = src->sample_rate_hz;
    dst->config = src->config;

    err = syn_wavetable_bank_clone(src->bank, &dst->bank);
    if (err != SYN_OK) { goto fail; }

    err = syn_voice_allocator_create(src->config.max_voices, src->config.steal_policy,
                                     &dst->allocator);
    if (err != SYN_OK) { goto fail; }
    allocator_copy_existing(dst->allocator, src->allocator);

    err = syn_voice_allocator_create(src->config.max_voices, src->config.steal_policy,
                                     &dst->staging_allocator);
    if (err != SYN_OK) { goto fail; }
    allocator_copy_existing(dst->staging_allocator, src->staging_allocator);

    dst->voices = (synth_voice_t *)calloc(src->config.max_voices, sizeof(synth_voice_t));
    dst->staging_voices = (synth_voice_t *)calloc(src->config.max_voices, sizeof(synth_voice_t));
    dst->staging_left = alloc_doubles(SYN_MAX_BLOCK_SAMPLES);
    dst->staging_right = alloc_doubles(SYN_MAX_BLOCK_SAMPLES);
    if (dst->voices == NULL || dst->staging_voices == NULL ||
        dst->staging_left == NULL || dst->staging_right == NULL) {
        err = SYN_ERR_ALLOC;
        goto fail;
    }

    memcpy(dst->voices, src->voices, vbytes);
    memcpy(dst->staging_voices, src->staging_voices, vbytes);
    *out = dst;
    return SYN_OK;

fail:
    syn_synth_destroy(&dst);
    return err;
}

void syn_synth_destroy(syn_synth_t **synth) {
    syn_synth_t *s;
    size_t vbytes = 0u;
    if (synth == NULL || *synth == NULL) {
        return;
    }
    s = *synth;
    syn_wavetable_bank_destroy(&s->bank);
    syn_voice_allocator_destroy(&s->allocator);
    syn_voice_allocator_destroy(&s->staging_allocator);
    if (s->voices != NULL) {
        if (checked_mul_size(s->config.max_voices, sizeof(synth_voice_t), &vbytes)) {
            secure_zero_bytes(s->voices, vbytes);
        }
        free(s->voices);
        s->voices = NULL;
    }
    if (s->staging_voices != NULL) {
        if (checked_mul_size(s->config.max_voices, sizeof(synth_voice_t), &vbytes)) {
            secure_zero_bytes(s->staging_voices, vbytes);
        }
        free(s->staging_voices);
        s->staging_voices = NULL;
    }
    zero_and_free_doubles(&s->staging_left, SYN_MAX_BLOCK_SAMPLES);
    zero_and_free_doubles(&s->staging_right, SYN_MAX_BLOCK_SAMPLES);
    secure_zero_bytes(s, sizeof(*s));
    free(s);
    *synth = NULL;
}

double syn_synth_sample_rate_hz(const syn_synth_t *synth) {
    return synth == NULL ? 0.0 : synth->sample_rate_hz;
}

syn_error_t syn_synth_get_config(const syn_synth_t *synth, syn_synth_config_t *out) {
    if (synth == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = synth->config;
    return SYN_OK;
}

const syn_wavetable_bank_t *syn_synth_wavetable_bank(const syn_synth_t *synth) {
    return synth == NULL ? NULL : synth->bank;
}

syn_error_t syn_synth_set_wavetable_bank(syn_synth_t *synth, const syn_wavetable_bank_t *bank) {
    syn_wavetable_bank_t *cloned = NULL;
    syn_error_t err;
    if (synth == NULL || bank == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_wavetable_bank_clone(bank, &cloned);
    if (err != SYN_OK) { return err; }
    syn_wavetable_bank_destroy(&synth->bank);
    synth->bank = cloned;
    return SYN_OK;
}

syn_error_t syn_synth_set_config(syn_synth_t *synth, const syn_synth_config_t *cfg) {
    syn_error_t err;
    syn_synth_config_t clean;
    size_t i;
    if (synth == NULL || cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_synth_config_validate(cfg);
    if (err != SYN_OK) { return err; }
    if (cfg->max_voices != synth->config.max_voices) {
        return SYN_ERR_INVALID_VOICE_COUNT;
    }
    clean = canonicalize_synth_config(cfg);
    for (i = 0u; i < synth->config.max_voices; ++i) {
        synth_voice_apply_config(&synth->voices[i], synth->sample_rate_hz, &clean);
    }
    synth->allocator->policy = clean.steal_policy;
    synth->config = clean;
    return SYN_OK;
}

const syn_voice_slot_t *syn_synth_voice_slots(const syn_synth_t *synth, size_t *out_count) {
    if (synth == NULL) {
        if (out_count != NULL) { *out_count = 0u; }
        return NULL;
    }
    return syn_voice_allocator_slots(synth->allocator, out_count);
}

size_t syn_synth_active_voice_count(const syn_synth_t *synth) {
    return synth == NULL ? 0u : syn_voice_allocator_active_count(synth->allocator);
}

void syn_synth_reset(syn_synth_t *synth) {
    size_t i;
    if (synth == NULL) {
        return;
    }
    syn_voice_allocator_reset(synth->allocator);
    for (i = 0u; i < synth->config.max_voices; ++i) {
        synth_voice_reset(&synth->voices[i]);
    }
}

syn_error_t syn_synth_note_on(syn_synth_t *synth, uint8_t channel, uint8_t note, double velocity,
                              size_t *out_slot) {
    syn_allocation_outcome_t outcome;
    syn_error_t err;
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_voice_allocator_allocate(synth->allocator, channel, note, velocity, &outcome);
    if (err != SYN_OK) { return err; }
    synth_voice_note_on(&synth->voices[outcome.slot], note, &synth->config);
    if (out_slot != NULL) {
        *out_slot = outcome.slot;
    }
    return SYN_OK;
}

syn_error_t syn_synth_note_off(syn_synth_t *synth, uint8_t channel, uint8_t note,
                               size_t *out_released) {
    size_t released = 0u;
    syn_error_t err;
    size_t i;
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_voice_allocator_release_note(synth->allocator, channel, note, &released);
    if (err != SYN_OK) { return err; }
    if (released > 0u) {
        for (i = 0u; i < synth->allocator->max_voices; ++i) {
            const syn_voice_slot_t *slot = &synth->allocator->slots[i];
            if (slot->state == SYN_VOICE_RELEASING &&
                slot->channel == channel &&
                slot->note == note) {
                synth_voice_note_off(&synth->voices[i]);
            }
        }
    }
    if (out_released != NULL) {
        *out_released = released;
    }
    return SYN_OK;
}

syn_error_t syn_synth_set_pitch_bend(syn_synth_t *synth, uint8_t channel, double semitones) {
    if (synth == NULL) { return SYN_ERR_NULL_POINTER; }
    return syn_voice_allocator_set_channel_pitch_bend(synth->allocator, channel, semitones);
}

syn_error_t syn_synth_set_channel_aftertouch(syn_synth_t *synth, uint8_t channel, double value) {
    if (synth == NULL) { return SYN_ERR_NULL_POINTER; }
    return syn_voice_allocator_set_channel_aftertouch(synth->allocator, channel, value);
}

syn_error_t syn_synth_set_note_aftertouch(syn_synth_t *synth, uint8_t channel, uint8_t note,
                                          double value) {
    if (synth == NULL) { return SYN_ERR_NULL_POINTER; }
    return syn_voice_allocator_set_note_aftertouch(synth->allocator, channel, note, value);
}

syn_error_t syn_synth_set_cc74(syn_synth_t *synth, uint8_t channel, double value) {
    if (synth == NULL) { return SYN_ERR_NULL_POINTER; }
    return syn_voice_allocator_set_channel_cc74(synth->allocator, channel, value);
}

syn_error_t syn_synth_render_block(syn_synth_t *synth, double *left, double *right,
                                   size_t num_frames) {
    size_t frame_bytes = 0u;
    size_t vbytes = 0u;
    size_t max_v;
    size_t i;
    size_t slot_idx;
    const syn_synth_config_t *cfg;
    const syn_wavetable_bank_t *bank;

    if (synth == NULL || left == NULL || right == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (num_frames == 0u || num_frames > SYN_MAX_BLOCK_SAMPLES) {
        return SYN_ERR_INVALID_BLOCK_SIZE;
    }
    if (!checked_mul_size(num_frames, sizeof(double), &frame_bytes) ||
        !checked_mul_size(synth->config.max_voices, sizeof(synth_voice_t), &vbytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    if (left == right) {
        return SYN_ERR_INVALID_PARAMETER;
    }
#ifdef UINTPTR_MAX
    {
        uintptr_t l_addr = (uintptr_t)left;
        uintptr_t r_addr = (uintptr_t)right;
        if ((l_addr < r_addr && (r_addr - l_addr) < (uintptr_t)frame_bytes) ||
            (r_addr < l_addr && (l_addr - r_addr) < (uintptr_t)frame_bytes)) {
            return SYN_ERR_INVALID_PARAMETER;
        }
    }
#endif

    allocator_copy_existing(synth->staging_allocator, synth->allocator);
    memcpy(synth->staging_voices, synth->voices, vbytes);

    cfg = &synth->config;
    bank = synth->bank;
    max_v = synth->staging_allocator->max_voices;

    for (i = 0u; i < num_frames; ++i) {
        double mix_l = 0.0;
        double mix_r = 0.0;
        double pre_master_l;
        double pre_master_r;
        double out_l;
        double out_r;

        for (slot_idx = 0u; slot_idx < max_v; ++slot_idx) {
            syn_voice_slot_t slot = synth->staging_allocator->slots[slot_idx];
            synth_voice_t *voice;
            double amp_env_val;
            double mod_env_val;
            double lfo_val;
            double total_bend;
            double note_hz;
            double wt_pos_offset;
            double fm_mod_scale;
            double fm_sample;
            double wt_l = 0.0;
            double wt_r = 0.0;
            double wt_amp;
            double voice_l;
            double voice_r;
            double fm_env_lvl;
            double mix_sum;
            double combined_level;
            int still_active;

            if (slot.state == SYN_VOICE_IDLE) {
                continue;
            }

            voice = &synth->staging_voices[slot_idx];
            amp_env_val = syn_envelope_next_sample(&voice->amp_env);
            mod_env_val = syn_envelope_next_sample(&voice->mod_env);
            lfo_val = syn_lfo_next_sample(&voice->lfo);

            total_bend = slot.pitch_bend_semitones + lfo_val * cfg->lfo_to_pitch_semitones;
            note_hz = syn_midi_note_to_hz(slot.note, total_bend);

            wt_pos_offset = lfo_val * cfg->lfo_to_wt_pos +
                            mod_env_val * cfg->mod_env_to_wt_pos +
                            (slot.cc74 - 0.5) * 2.0 * cfg->cc74_to_wt_pos;

            fm_mod_scale = syn_clamp_d(
                1.0 + lfo_val * cfg->lfo_to_fm_index +
                mod_env_val * cfg->mod_env_to_fm_index +
                slot.aftertouch * cfg->aftertouch_to_fm_index,
                0.0, 4.0);

            fm_sample = (cfg->fm_mix > 0.0)
                ? syn_fm_voice_process_sample(&voice->fm, note_hz, slot.velocity,
                                              fm_mod_scale, &cfg->fm_patch)
                : 0.0;

            if (cfg->wt_mix > 0.0) {
                syn_wavetable_voice_process_sample(&voice->wt, bank, &cfg->wavetable,
                                                   note_hz, wt_pos_offset, &wt_l, &wt_r);
            }

            wt_amp = amp_env_val * slot.velocity;
            voice_l = cfg->fm_mix * fm_sample + cfg->wt_mix * wt_l * wt_amp;
            voice_r = cfg->fm_mix * fm_sample + cfg->wt_mix * wt_r * wt_amp;
            if (!syn_isfinite_d(voice_l) || !syn_isfinite_d(voice_r)) {
                return SYN_ERR_NON_FINITE_OUTPUT;
            }

            mix_l += voice_l;
            mix_r += voice_r;
            if (!syn_isfinite_d(mix_l) || !syn_isfinite_d(mix_r)) {
                return SYN_ERR_NON_FINITE_OUTPUT;
            }

            fm_env_lvl = (cfg->fm_mix > 0.0)
                ? (syn_fm_voice_carrier_envelope_level(&voice->fm, &cfg->fm_patch) * slot.velocity)
                : 0.0;
            mix_sum = cfg->fm_mix + cfg->wt_mix;
            combined_level = (mix_sum > 0.0)
                ? syn_clamp_d((cfg->fm_mix * fm_env_lvl + cfg->wt_mix * wt_amp) / mix_sum, 0.0, 1.0)
                : 0.0;
            syn_voice_allocator_set_amp_level(synth->staging_allocator, slot_idx, combined_level);

            still_active = ((cfg->wt_mix > 0.0 && syn_envelope_is_active(&voice->amp_env)) ||
                            (cfg->fm_mix > 0.0 && syn_fm_voice_is_active(&voice->fm))) ? 1 : 0;
            if ((slot.state == SYN_VOICE_RELEASING && !still_active) ||
                !synth_voice_is_active(voice)) {
                syn_voice_allocator_mark_idle(synth->staging_allocator, slot_idx);
                synth_voice_reset(voice);
            }
        }

        pre_master_l = mix_l * cfg->master_gain;
        pre_master_r = mix_r * cfg->master_gain;
        if (!syn_isfinite_d(pre_master_l) || !syn_isfinite_d(pre_master_r)) {
            return SYN_ERR_NON_FINITE_OUTPUT;
        }

        if (cfg->soft_clip) {
            out_l = syn_safe_tanh(pre_master_l);
            out_r = syn_safe_tanh(pre_master_r);
        } else {
            out_l = syn_flush_denormal(pre_master_l);
            out_r = syn_flush_denormal(pre_master_r);
        }

        if (!syn_isfinite_d(out_l) || !syn_isfinite_d(out_r)) {
            return SYN_ERR_NON_FINITE_OUTPUT;
        }

        synth->staging_left[i] = out_l;
        synth->staging_right[i] = out_r;
    }

    memcpy(left, synth->staging_left, frame_bytes);
    memcpy(right, synth->staging_right, frame_bytes);
    allocator_copy_existing(synth->allocator, synth->staging_allocator);
    memcpy(synth->voices, synth->staging_voices, vbytes);
    return SYN_OK;
}

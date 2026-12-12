/*
 * daw_envelope_lfo.c — DAW01 Envelope, LFO & Acyclic Modulation Matrix (pure ISO C17).
 * ====================================================================================
 *
 * Pure ISO C17 implementation with zero <math.h> / -lm dependencies.
 * All exponentials, sines, rounding, and floor operations run in IEEE-754
 * double precision with explicit finite checks, FTZ (`1.0e-30`) flushing,
 * `-0.0` -> `+0.0` canonicalization, volatile zero-on-free, and strictly
 * iterative execution (zero recursion, zero regex).
 */
#include "daw_envelope_lfo.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Pure ISO IEEE-754 Math & Numeric Hygiene (Zero <math.h> / -lm)     */
/* ================================================================== */

#define EL_PI       3.14159265358979323846264338327950288
#define EL_TWO_PI   6.28318530717958647692528676655900577
#define EL_HALF_PI  1.57079632679489661923132169163975144
#define EL_INV_PIO2 0.63661977236758134307553505349005745
#define EL_PIO2_1   1.57079632673412561417
#define EL_PIO2_2   6.07710050650619224932e-11
#define EL_PIO2_3   2.02226624879595063154e-21
#define EL_LN2_HI   0.69314718036912381649
#define EL_LN2_LO   1.90821492927058770002e-10
#define EL_INV_LN2  1.44269504088896340736
#define EL_CURVE_K  4.0
#define EL_SETTLE_EPSILON 1.0e-12

static double d_abs(double x) {
    return x < 0.0 ? -x : x;
}

static int d_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double d_clamp(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double flush_denormal_unchecked(double x) {
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < DAW_EL_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static double d_floor(double x) {
    /* For |x| >= 2^52 every finite IEEE-754 double is already an exact integer. */
    static const double TWO_POW_52 = 4503599627370496.0;
    int64_t i;
    double d;
    if (!d_isfinite(x) || d_abs(x) >= TWO_POW_52) {
        return x;
    }
    i = (int64_t)x;
    d = (double)i;
    if (d > x) {
        d -= 1.0;
    }
    return d == 0.0 ? 0.0 : d;
}

/* Tie-away-from-zero rounding matching Rust `f64::round()`. */
static double d_round(double x) {
    static const double TWO_POW_52 = 4503599627370496.0;
    double ax;
    double fl;
    if (!d_isfinite(x) || d_abs(x) >= TWO_POW_52) {
        return x;
    }
    ax = d_abs(x);
    fl = d_floor(ax + 0.5);
    if (x < 0.0) {
        return fl == 0.0 ? 0.0 : -fl;
    }
    return fl;
}

static double scale_pow2(double m, int k) {
    double res = m;
    while (k > 0) {
        int step = k > 512 ? 512 : k;
        double factor = 1.0;
        int i;
        for (i = 0; i < step; ++i) {
            factor *= 2.0;
        }
        res *= factor;
        k -= step;
    }
    while (k < 0) {
        int step = k < -512 ? 512 : -k;
        double factor = 1.0;
        int i;
        for (i = 0; i < step; ++i) {
            factor *= 0.5;
        }
        res *= factor;
        k += step;
    }
    return res;
}

static double d_expm1(double x) {
    double kf;
    int k;
    double r;
    double term;
    double sum;
    int n;
    if (!d_isfinite(x)) {
        return x;
    }
    if (x == 0.0) {
        return 0.0;
    }
    if (x < -40.0) {
        return -1.0;
    }
    if (x > 709.78) {
        return DBL_MAX;
    }
    if (d_abs(x) < 0.35) {
        term = x;
        sum = x;
        for (n = 2; n <= 18; ++n) {
            term *= x / (double)n;
            sum += term;
            if (d_abs(term) < 1.0e-18 * d_abs(sum)) {
                break;
            }
        }
        return sum;
    }
    kf = d_round(x * EL_INV_LN2);
    k = (int)kf;
    r = (x - kf * EL_LN2_HI) - kf * EL_LN2_LO;
    term = 1.0;
    sum = 1.0;
    for (n = 1; n <= 16; ++n) {
        term *= r / (double)n;
        sum += term;
    }
    return scale_pow2(sum, k) - 1.0;
}

static double d_exp(double x) {
    if (!d_isfinite(x)) {
        return x;
    }
    if (x < -745.0) {
        return 0.0;
    }
    if (x > 709.78) {
        return DBL_MAX;
    }
    return 1.0 + d_expm1(x);
}

static double d_sin(double x) {
    double kf;
    int64_t k;
    double r;
    double r2;
    double term;
    double sum;
    int n;
    int q;
    if (!d_isfinite(x)) {
        return 0.0;
    }
    kf = d_round(x * EL_INV_PIO2);
    k = (int64_t)kf;
    r = ((x - kf * EL_PIO2_1) - kf * EL_PIO2_2) - kf * EL_PIO2_3;
    r2 = r * r;
    q = (int)(k & 3);
    if ((q & 1) == 0) {
        term = r;
        sum = r;
        for (n = 1; n <= 9; ++n) {
            term *= -r2 / (double)((2 * n) * (2 * n + 1));
            sum += term;
        }
        return (q == 0) ? sum : -sum;
    } else {
        term = 1.0;
        sum = 1.0;
        for (n = 1; n <= 9; ++n) {
            term *= -r2 / (double)((2 * n - 1) * (2 * n));
            sum += term;
        }
        return (q == 1) ? sum : -sum;
    }
}

/* ================================================================== */
/* Zero-on-Free & Checked Allocation Helpers (CWE-401/415/416/190)    */
/* ================================================================== */

static void zero_bytes_volatile(void *ptr, size_t byte_len) {
    volatile unsigned char *vp;
    size_t i;
    if (ptr == NULL || byte_len == 0u) {
        return;
    }
    vp = (volatile unsigned char *)ptr;
    for (i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

static int checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static void *checked_calloc(size_t count, size_t elem_size) {
    size_t total = 0u;
    size_t n = count == 0u ? 1u : count;
    if (!checked_mul_size(n, elem_size, &total)) {
        return NULL;
    }
    return calloc(n, elem_size);
}

static int is_valid_curve(daw_el_curve_shape_t c) {
    return c == DAW_EL_CURVE_LINEAR || c == DAW_EL_CURVE_EXPONENTIAL ||
           c == DAW_EL_CURVE_LOGARITHMIC;
}

static int is_valid_trigger_mode(daw_el_trigger_mode_t m) {
    return m == DAW_EL_TRIGGER_RETRIGGER || m == DAW_EL_TRIGGER_LEGATO ||
           m == DAW_EL_TRIGGER_STEAL;
}

static int is_valid_waveform(daw_el_lfo_waveform_t w) {
    return w == DAW_EL_LFO_SINE || w == DAW_EL_LFO_TRIANGLE ||
           w == DAW_EL_LFO_SAW_UP || w == DAW_EL_LFO_SAW_DOWN ||
           w == DAW_EL_LFO_SQUARE || w == DAW_EL_LFO_SAMPLE_AND_HOLD;
}

static int is_valid_polarity(daw_el_lfo_polarity_t p) {
    return p == DAW_EL_POLARITY_BIPOLAR || p == DAW_EL_POLARITY_UNIPOLAR;
}

static int is_valid_division(daw_el_tempo_division_t d) {
    return (int)d >= (int)DAW_EL_DIV_WHOLE && (int)d <= (int)DAW_EL_DIV_TRIPLET_EIGHTH;
}

/* ================================================================== */
/* SplitMix64 PRNG                                                    */
/* ================================================================== */

typedef struct {
    uint64_t state;
} splitmix64_t;

static void sm64_init(splitmix64_t *rng, uint64_t seed) {
    rng->state = seed;
}

static uint64_t sm64_next_u64(splitmix64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9e3779b97f4a7c15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}

static double sm64_next_bipolar(splitmix64_t *rng) {
    uint64_t bits = sm64_next_u64(rng) >> 11;
    double unit = (double)bits / 9007199254740992.0;
    return flush_denormal_unchecked((unit * 2.0) - 1.0);
}

/* ================================================================== */
/* Public Validation, FTZ & Curve Utilities                           */
/* ================================================================== */

daw_el_error_t daw_el_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return DAW_EL_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(x);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_validate_finite(double value, double *out) {
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!d_isfinite(value)) {
        return DAW_EL_ERR_NON_FINITE_INPUT;
    }
    *out = value;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_validate_sample_rate(double sample_rate_hz, double *out) {
    double inv;
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!d_isfinite(sample_rate_hz)) {
        return DAW_EL_ERR_NON_FINITE_INPUT;
    }
    if (sample_rate_hz == 0.0) {
        return DAW_EL_ERR_ZERO_DIVISION;
    }
    if (sample_rate_hz < DAW_EL_MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > DAW_EL_MAX_SAMPLE_RATE_HZ) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    inv = 1.0 / sample_rate_hz;
    if (!d_isfinite(inv)) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    *out = sample_rate_hz;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_validate_unit_interval(double value, double *out) {
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!d_isfinite(value)) {
        return DAW_EL_ERR_NON_FINITE_INPUT;
    }
    if (value < 0.0 || value > 1.0) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(value);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_validate_stage_duration(double seconds, double *out) {
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!d_isfinite(seconds)) {
        return DAW_EL_ERR_NON_FINITE_INPUT;
    }
    if (seconds < 0.0 || seconds > DAW_EL_MAX_STAGE_SECONDS) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(seconds);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_duration_to_samples(double seconds, double sample_rate_hz, uint64_t *out) {
    double secs = 0.0;
    double rate = 0.0;
    double raw;
    double rounded;
    double max_samples;
    daw_el_error_t err;
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_stage_duration(seconds, &secs);
    if (err != DAW_EL_OK) {
        return err;
    }
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_EL_OK) {
        return err;
    }
    if (secs == 0.0) {
        *out = 0u;
        return DAW_EL_OK;
    }
    raw = secs * rate;
    if (!d_isfinite(raw) || raw < 0.0) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    rounded = d_round(raw);
    max_samples = d_round(DAW_EL_MAX_STAGE_SECONDS * DAW_EL_MAX_SAMPLE_RATE_HZ);
    if (rounded > max_samples || rounded > 18446744073709549568.0) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    *out = (uint64_t)rounded;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_checked_sum_samples(const uint64_t *counts, size_t len, uint64_t *out) {
    uint64_t total = 0u;
    size_t i;
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (len > 0u && counts == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    for (i = 0u; i < len; ++i) {
        if (UINT64_MAX - total < counts[i]) {
            return DAW_EL_ERR_OUT_OF_RANGE;
        }
        total += counts[i];
    }
    *out = total;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_validate_block_len(size_t len) {
    if (len > DAW_EL_MAX_BLOCK_FRAMES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    return DAW_EL_OK;
}

static double shape_unit_unchecked(double u, daw_el_curve_shape_t curve) {
    double t;
    double raw = 0.0;
    if (!d_isfinite(u)) {
        return 0.0;
    }
    t = d_clamp(u, 0.0, 1.0);
    if (curve == DAW_EL_CURVE_LINEAR) {
        raw = t;
    } else if (curve == DAW_EL_CURVE_EXPONENTIAL) {
        double denom = d_expm1(EL_CURVE_K);
        raw = d_expm1(EL_CURVE_K * t) / denom;
    } else {
        double denom = 1.0 - d_exp(-EL_CURVE_K);
        raw = (1.0 - d_exp(-EL_CURVE_K * t)) / denom;
    }
    return flush_denormal_unchecked(d_clamp(raw, 0.0, 1.0));
}

daw_el_error_t daw_el_shape_unit(double u, daw_el_curve_shape_t curve, double *out) {
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!is_valid_curve(curve)) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    *out = shape_unit_unchecked(u, curve);
    return DAW_EL_OK;
}

static double tempo_division_beats_unchecked(daw_el_tempo_division_t division) {
    switch (division) {
        case DAW_EL_DIV_WHOLE:           return 4.0;
        case DAW_EL_DIV_HALF:            return 2.0;
        case DAW_EL_DIV_QUARTER:         return 1.0;
        case DAW_EL_DIV_EIGHTH:          return 0.5;
        case DAW_EL_DIV_SIXTEENTH:       return 0.25;
        case DAW_EL_DIV_THIRTY_SECOND:   return 0.125;
        case DAW_EL_DIV_DOTTED_HALF:     return 3.0;
        case DAW_EL_DIV_DOTTED_QUARTER:  return 1.5;
        case DAW_EL_DIV_DOTTED_EIGHTH:   return 0.75;
        case DAW_EL_DIV_TRIPLET_QUARTER: return 2.0 / 3.0;
        case DAW_EL_DIV_TRIPLET_EIGHTH:  return 1.0 / 3.0;
    }
    return 1.0;
}

daw_el_error_t daw_el_tempo_division_beats(daw_el_tempo_division_t division, double *out) {
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!is_valid_division(division)) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    *out = tempo_division_beats_unchecked(division);
    return DAW_EL_OK;
}

/* ================================================================== */
/* DAHDSR Envelope                                                    */
/* ================================================================== */

struct daw_el_dahdsr {
    double sample_rate_hz;
    daw_el_dahdsr_config_t config;
    uint64_t delay_samples;
    uint64_t attack_samples;
    uint64_t hold_samples;
    uint64_t decay_samples;
    uint64_t release_samples;
    daw_el_dahdsr_stage_t stage;
    uint64_t stage_sample;
    double level;
    double attack_start_level;
    double release_start_level;
};

daw_el_dahdsr_config_t daw_el_dahdsr_default_config(void) {
    daw_el_dahdsr_config_t cfg;
    cfg.delay_seconds = 0.0;
    cfg.attack_seconds = 0.01;
    cfg.hold_seconds = 0.0;
    cfg.decay_seconds = 0.1;
    cfg.sustain_level = 0.7;
    cfg.release_seconds = 0.2;
    cfg.attack_curve = DAW_EL_CURVE_LINEAR;
    cfg.decay_curve = DAW_EL_CURVE_LOGARITHMIC;
    cfg.release_curve = DAW_EL_CURVE_LOGARITHMIC;
    cfg.trigger_mode = DAW_EL_TRIGGER_RETRIGGER;
    return cfg;
}

static daw_el_error_t validate_dahdsr_config(double sample_rate_hz,
                                             const daw_el_dahdsr_config_t *config,
                                             daw_el_dahdsr_config_t *out_clean,
                                             uint64_t counts[5]) {
    daw_el_error_t err;
    double sustain = 0.0;
    uint64_t total = 0u;
    if (config == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!is_valid_curve(config->attack_curve) ||
        !is_valid_curve(config->decay_curve) ||
        !is_valid_curve(config->release_curve) ||
        !is_valid_trigger_mode(config->trigger_mode)) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    err = daw_el_validate_unit_interval(config->sustain_level, &sustain);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(config->delay_seconds, sample_rate_hz, &counts[0]);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(config->attack_seconds, sample_rate_hz, &counts[1]);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(config->hold_seconds, sample_rate_hz, &counts[2]);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(config->decay_seconds, sample_rate_hz, &counts[3]);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(config->release_seconds, sample_rate_hz, &counts[4]);
    if (err != DAW_EL_OK) return err;
    err = daw_el_checked_sum_samples(counts, 5u, &total);
    if (err != DAW_EL_OK) return err;

    *out_clean = *config;
    out_clean->delay_seconds = flush_denormal_unchecked(config->delay_seconds);
    out_clean->attack_seconds = flush_denormal_unchecked(config->attack_seconds);
    out_clean->hold_seconds = flush_denormal_unchecked(config->hold_seconds);
    out_clean->decay_seconds = flush_denormal_unchecked(config->decay_seconds);
    out_clean->sustain_level = sustain;
    out_clean->release_seconds = flush_denormal_unchecked(config->release_seconds);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_dahdsr_create(double sample_rate_hz,
                                    const daw_el_dahdsr_config_t *config,
                                    daw_el_dahdsr_t **out) {
    double rate = 0.0;
    daw_el_dahdsr_config_t clean;
    uint64_t counts[5] = {0u, 0u, 0u, 0u, 0u};
    daw_el_error_t err;
    daw_el_dahdsr_t *env;
    if (out == NULL || config == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_EL_OK) return err;
    err = validate_dahdsr_config(rate, config, &clean, counts);
    if (err != DAW_EL_OK) return err;

    env = (daw_el_dahdsr_t *)checked_calloc(1u, sizeof(daw_el_dahdsr_t));
    if (env == NULL) {
        return DAW_EL_ERR_ALLOC;
    }
    env->sample_rate_hz = rate;
    env->config = clean;
    env->delay_samples = counts[0];
    env->attack_samples = counts[1];
    env->hold_samples = counts[2];
    env->decay_samples = counts[3];
    env->release_samples = counts[4];
    env->stage = DAW_EL_STAGE_IDLE;
    env->stage_sample = 0u;
    env->level = 0.0;
    env->attack_start_level = 0.0;
    env->release_start_level = 0.0;
    *out = env;
    return DAW_EL_OK;
}

void daw_el_dahdsr_destroy(daw_el_dahdsr_t **env) {
    if (env == NULL || *env == NULL) {
        return;
    }
    zero_bytes_volatile(*env, sizeof(daw_el_dahdsr_t));
    free(*env);
    *env = NULL;
}

daw_el_error_t daw_el_dahdsr_set_config(daw_el_dahdsr_t *env,
                                        const daw_el_dahdsr_config_t *config) {
    daw_el_dahdsr_config_t clean;
    uint64_t counts[5] = {0u, 0u, 0u, 0u, 0u};
    daw_el_error_t err;
    if (env == NULL || config == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = validate_dahdsr_config(env->sample_rate_hz, config, &clean, counts);
    if (err != DAW_EL_OK) return err;
    env->config = clean;
    env->delay_samples = counts[0];
    env->attack_samples = counts[1];
    env->hold_samples = counts[2];
    env->decay_samples = counts[3];
    env->release_samples = counts[4];
    return DAW_EL_OK;
}

daw_el_error_t daw_el_dahdsr_set_sample_rate(daw_el_dahdsr_t *env, double sample_rate_hz) {
    double rate = 0.0;
    daw_el_dahdsr_config_t clean;
    uint64_t counts[5] = {0u, 0u, 0u, 0u, 0u};
    daw_el_error_t err;
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_EL_OK) return err;
    err = validate_dahdsr_config(rate, &env->config, &clean, counts);
    if (err != DAW_EL_OK) return err;
    env->sample_rate_hz = rate;
    env->delay_samples = counts[0];
    env->attack_samples = counts[1];
    env->hold_samples = counts[2];
    env->decay_samples = counts[3];
    env->release_samples = counts[4];
    return DAW_EL_OK;
}

static void dahdsr_enter_stage(daw_el_dahdsr_t *env, daw_el_dahdsr_stage_t target) {
    int step;
    for (step = 0; step < 6; ++step) {
        env->stage_sample = 0u;
        switch (target) {
            case DAW_EL_STAGE_DELAY:
                if (env->delay_samples > 0u) {
                    env->stage = DAW_EL_STAGE_DELAY;
                    return;
                }
                target = DAW_EL_STAGE_ATTACK;
                break;
            case DAW_EL_STAGE_ATTACK:
                if (env->attack_samples > 0u) {
                    env->stage = DAW_EL_STAGE_ATTACK;
                    return;
                }
                env->level = 1.0;
                target = DAW_EL_STAGE_HOLD;
                break;
            case DAW_EL_STAGE_HOLD:
                if (env->hold_samples > 0u) {
                    env->level = 1.0;
                    env->stage = DAW_EL_STAGE_HOLD;
                    return;
                }
                target = DAW_EL_STAGE_DECAY;
                break;
            case DAW_EL_STAGE_DECAY:
                if (env->decay_samples > 0u) {
                    env->stage = DAW_EL_STAGE_DECAY;
                    return;
                }
                env->level = env->config.sustain_level;
                target = DAW_EL_STAGE_SUSTAIN;
                break;
            case DAW_EL_STAGE_SUSTAIN:
                env->level = env->config.sustain_level;
                env->stage = DAW_EL_STAGE_SUSTAIN;
                return;
            case DAW_EL_STAGE_RELEASE:
                if (env->release_samples > 0u) {
                    env->stage = DAW_EL_STAGE_RELEASE;
                    return;
                }
                env->level = 0.0;
                target = DAW_EL_STAGE_IDLE;
                break;
            case DAW_EL_STAGE_IDLE:
                env->level = 0.0;
                env->stage = DAW_EL_STAGE_IDLE;
                return;
        }
    }
}

daw_el_error_t daw_el_dahdsr_note_on(daw_el_dahdsr_t *env) {
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    switch (env->config.trigger_mode) {
        case DAW_EL_TRIGGER_RETRIGGER:
            env->level = 0.0;
            env->attack_start_level = 0.0;
            dahdsr_enter_stage(env, DAW_EL_STAGE_DELAY);
            break;
        case DAW_EL_TRIGGER_LEGATO:
            if (env->stage == DAW_EL_STAGE_IDLE) {
                env->level = 0.0;
                env->attack_start_level = 0.0;
                dahdsr_enter_stage(env, DAW_EL_STAGE_DELAY);
            } else if (env->stage == DAW_EL_STAGE_RELEASE) {
                env->attack_start_level = env->level;
                dahdsr_enter_stage(env, DAW_EL_STAGE_ATTACK);
            }
            break;
        case DAW_EL_TRIGGER_STEAL:
            env->attack_start_level = env->level;
            dahdsr_enter_stage(env, DAW_EL_STAGE_DELAY);
            break;
    }
    return DAW_EL_OK;
}

daw_el_error_t daw_el_dahdsr_note_off(daw_el_dahdsr_t *env) {
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (env->stage != DAW_EL_STAGE_IDLE && env->stage != DAW_EL_STAGE_RELEASE) {
        env->release_start_level = env->level;
        dahdsr_enter_stage(env, DAW_EL_STAGE_RELEASE);
    }
    return DAW_EL_OK;
}

daw_el_error_t daw_el_dahdsr_reset(daw_el_dahdsr_t *env) {
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    env->stage = DAW_EL_STAGE_IDLE;
    env->stage_sample = 0u;
    env->level = 0.0;
    env->attack_start_level = 0.0;
    env->release_start_level = 0.0;
    return DAW_EL_OK;
}

daw_el_dahdsr_stage_t daw_el_dahdsr_stage(const daw_el_dahdsr_t *env) {
    return env == NULL ? DAW_EL_STAGE_IDLE : env->stage;
}

double daw_el_dahdsr_level(const daw_el_dahdsr_t *env) {
    return env == NULL ? 0.0 : env->level;
}

double daw_el_dahdsr_sample_rate_hz(const daw_el_dahdsr_t *env) {
    return env == NULL ? 0.0 : env->sample_rate_hz;
}

static double dahdsr_next_sample_internal(daw_el_dahdsr_t *env) {
    switch (env->stage) {
        case DAW_EL_STAGE_IDLE:
            env->level = 0.0;
            return 0.0;
        case DAW_EL_STAGE_DELAY: {
            double out = env->attack_start_level;
            env->level = out;
            env->stage_sample += 1u;
            if (env->stage_sample >= env->delay_samples) {
                dahdsr_enter_stage(env, DAW_EL_STAGE_ATTACK);
            }
            return out;
        }
        case DAW_EL_STAGE_ATTACK: {
            uint64_t n = env->attack_samples > 0u ? env->attack_samples : 1u;
            uint64_t next_idx = env->stage_sample + 1u;
            double u = (double)next_idx / (double)n;
            double shaped = shape_unit_unchecked(u, env->config.attack_curve);
            double val = env->attack_start_level + (1.0 - env->attack_start_level) * shaped;
            double out = flush_denormal_unchecked(d_clamp(val, 0.0, 1.0));
            env->level = out;
            env->stage_sample = next_idx;
            if (env->stage_sample >= env->attack_samples) {
                env->level = 1.0;
                dahdsr_enter_stage(env, DAW_EL_STAGE_HOLD);
            }
            return out;
        }
        case DAW_EL_STAGE_HOLD: {
            env->level = 1.0;
            env->stage_sample += 1u;
            if (env->stage_sample >= env->hold_samples) {
                dahdsr_enter_stage(env, DAW_EL_STAGE_DECAY);
            }
            return 1.0;
        }
        case DAW_EL_STAGE_DECAY: {
            uint64_t n = env->decay_samples > 0u ? env->decay_samples : 1u;
            uint64_t next_idx = env->stage_sample + 1u;
            double u = (double)next_idx / (double)n;
            double shaped = shape_unit_unchecked(u, env->config.decay_curve);
            double val = 1.0 + (env->config.sustain_level - 1.0) * shaped;
            double out = flush_denormal_unchecked(d_clamp(val, 0.0, 1.0));
            env->level = out;
            env->stage_sample = next_idx;
            if (env->stage_sample >= env->decay_samples) {
                env->level = env->config.sustain_level;
                dahdsr_enter_stage(env, DAW_EL_STAGE_SUSTAIN);
            }
            return out;
        }
        case DAW_EL_STAGE_SUSTAIN:
            env->level = env->config.sustain_level;
            return env->level;
        case DAW_EL_STAGE_RELEASE: {
            uint64_t n = env->release_samples > 0u ? env->release_samples : 1u;
            uint64_t next_idx = env->stage_sample + 1u;
            double u = (double)next_idx / (double)n;
            double shaped = shape_unit_unchecked(u, env->config.release_curve);
            double val = env->release_start_level * (1.0 - shaped);
            double out = flush_denormal_unchecked(d_clamp(val, 0.0, 1.0));
            env->level = out;
            env->stage_sample = next_idx;
            if (env->stage_sample >= env->release_samples) {
                env->level = 0.0;
                dahdsr_enter_stage(env, DAW_EL_STAGE_IDLE);
            }
            return out;
        }
    }
    return 0.0;
}

daw_el_error_t daw_el_dahdsr_next_sample(daw_el_dahdsr_t *env, double *out) {
    if (env == NULL || out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = dahdsr_next_sample_internal(env);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_dahdsr_process_block(daw_el_dahdsr_t *env, double *output, size_t len) {
    size_t i;
    if (env == NULL || output == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (len > DAW_EL_MAX_BLOCK_FRAMES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = dahdsr_next_sample_internal(env);
    }
    return DAW_EL_OK;
}

/* ================================================================== */
/* MSEG Breakpoint Envelope                                           */
/* ================================================================== */

struct daw_el_mseg {
    double sample_rate_hz;
    daw_el_mseg_point_t *points;
    size_t point_count;
    uint64_t *segment_samples;
    int has_sustain;
    size_t sustain_index;
    int has_loop;
    size_t loop_start;
    size_t loop_end;
    size_t segment_index;
    uint64_t sample_in_segment;
    int gate_on;
    int holding_sustain;
    int active;
    double level;
};

daw_el_error_t daw_el_mseg_create(double sample_rate_hz,
                                  const daw_el_mseg_config_t *config,
                                  daw_el_mseg_t **out) {
    double rate = 0.0;
    size_t n;
    size_t i;
    daw_el_mseg_point_t *clean_pts = NULL;
    uint64_t *seg_samples = NULL;
    daw_el_mseg_t *env = NULL;
    double prev_t = 0.0;
    uint64_t total = 0u;
    daw_el_error_t err;

    if (out == NULL || config == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_el_validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_EL_OK) return err;

    n = config->point_count;
    if (n > DAW_EL_MAX_STAGES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    if (n > 0u && config->points == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (n < 2u) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }

    clean_pts = (daw_el_mseg_point_t *)checked_calloc(n, sizeof(daw_el_mseg_point_t));
    seg_samples = (uint64_t *)checked_calloc(n - 1u, sizeof(uint64_t));
    if (clean_pts == NULL || seg_samples == NULL) {
        zero_bytes_volatile(clean_pts, n * sizeof(daw_el_mseg_point_t));
        zero_bytes_volatile(seg_samples, (n - 1u) * sizeof(uint64_t));
        free(clean_pts);
        free(seg_samples);
        return DAW_EL_ERR_ALLOC;
    }

    for (i = 0u; i < n; ++i) {
        double t = config->points[i].time_seconds;
        double lvl = 0.0;
        if (!d_isfinite(t)) {
            err = DAW_EL_ERR_NON_FINITE_INPUT;
            goto fail;
        }
        if (t < 0.0) {
            err = DAW_EL_ERR_OUT_OF_RANGE;
            goto fail;
        }
        if (i == 0u && t != 0.0) {
            err = DAW_EL_ERR_OUT_OF_RANGE;
            goto fail;
        }
        if (i > 0u && t < prev_t) {
            err = DAW_EL_ERR_NON_MONOTONIC_TIME;
            goto fail;
        }
        if (!is_valid_curve(config->points[i].curve)) {
            err = DAW_EL_ERR_OUT_OF_RANGE;
            goto fail;
        }
        err = daw_el_validate_unit_interval(config->points[i].level, &lvl);
        if (err != DAW_EL_OK) {
            goto fail;
        }
        clean_pts[i].time_seconds = flush_denormal_unchecked(t);
        clean_pts[i].level = lvl;
        clean_pts[i].curve = config->points[i].curve;
        prev_t = t;
    }

    for (i = 0u; i < n - 1u; ++i) {
        double dt = clean_pts[i + 1u].time_seconds - clean_pts[i].time_seconds;
        err = daw_el_duration_to_samples(dt, rate, &seg_samples[i]);
        if (err != DAW_EL_OK) {
            goto fail;
        }
    }
    err = daw_el_checked_sum_samples(seg_samples, n - 1u, &total);
    if (err != DAW_EL_OK) {
        goto fail;
    }

    if (config->has_sustain && config->sustain_index >= n) {
        err = DAW_EL_ERR_INVALID_LOOP_OR_SUSTAIN;
        goto fail;
    }
    if (config->has_loop) {
        uint64_t loop_len = 0u;
        if (config->loop_start >= config->loop_end || config->loop_end >= n) {
            err = DAW_EL_ERR_INVALID_LOOP_OR_SUSTAIN;
            goto fail;
        }
        if (config->has_sustain && config->loop_end > config->sustain_index) {
            err = DAW_EL_ERR_INVALID_LOOP_OR_SUSTAIN;
            goto fail;
        }
        err = daw_el_checked_sum_samples(seg_samples + config->loop_start,
                                         config->loop_end - config->loop_start,
                                         &loop_len);
        if (err != DAW_EL_OK || loop_len == 0u) {
            err = DAW_EL_ERR_INVALID_LOOP_OR_SUSTAIN;
            goto fail;
        }
    }

    env = (daw_el_mseg_t *)checked_calloc(1u, sizeof(daw_el_mseg_t));
    if (env == NULL) {
        err = DAW_EL_ERR_ALLOC;
        goto fail;
    }
    env->sample_rate_hz = rate;
    env->points = clean_pts;
    env->point_count = n;
    env->segment_samples = seg_samples;
    env->has_sustain = config->has_sustain ? 1 : 0;
    env->sustain_index = config->sustain_index;
    env->has_loop = config->has_loop ? 1 : 0;
    env->loop_start = config->loop_start;
    env->loop_end = config->loop_end;
    env->segment_index = 0u;
    env->sample_in_segment = 0u;
    env->gate_on = 0;
    env->holding_sustain = 0;
    env->active = 0;
    env->level = 0.0;
    *out = env;
    return DAW_EL_OK;

fail:
    zero_bytes_volatile(clean_pts, n * sizeof(daw_el_mseg_point_t));
    zero_bytes_volatile(seg_samples, (n - 1u) * sizeof(uint64_t));
    free(clean_pts);
    free(seg_samples);
    return err;
}

void daw_el_mseg_destroy(daw_el_mseg_t **env) {
    daw_el_mseg_t *p;
    if (env == NULL || *env == NULL) {
        return;
    }
    p = *env;
    if (p->points != NULL && p->point_count > 0u) {
        zero_bytes_volatile(p->points, p->point_count * sizeof(daw_el_mseg_point_t));
        free(p->points);
    }
    if (p->segment_samples != NULL && p->point_count > 1u) {
        zero_bytes_volatile(p->segment_samples, (p->point_count - 1u) * sizeof(uint64_t));
        free(p->segment_samples);
    }
    zero_bytes_volatile(p, sizeof(daw_el_mseg_t));
    free(p);
    *env = NULL;
}

static void mseg_advance_zero_segments(daw_el_mseg_t *env) {
    size_t max_iters = env->point_count + 2u;
    size_t iter;
    for (iter = 0u; iter < max_iters; ++iter) {
        size_t next_pt;
        if (!env->active || env->holding_sustain) {
            return;
        }
        if (env->gate_on) {
            if (env->has_loop && env->segment_index >= env->loop_end) {
                env->segment_index = env->loop_start;
                env->sample_in_segment = 0u;
                if (env->segment_samples[env->loop_start] == 0u) {
                    env->level = env->points[env->loop_start].level;
                }
            }
            if (env->has_sustain && env->segment_index == env->sustain_index) {
                env->holding_sustain = 1;
                env->level = env->points[env->segment_index].level;
                return;
            }
        }
        if (env->segment_index >= env->point_count - 1u) {
            env->level = env->points[env->point_count - 1u].level;
            env->active = 0;
            return;
        }
        if (env->segment_samples[env->segment_index] > 0u) {
            return;
        }
        next_pt = env->segment_index + 1u;
        env->level = env->points[next_pt].level;
        env->segment_index = next_pt;
        env->sample_in_segment = 0u;
    }
}

daw_el_error_t daw_el_mseg_note_on(daw_el_mseg_t *env) {
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    env->segment_index = 0u;
    env->sample_in_segment = 0u;
    env->gate_on = 1;
    env->holding_sustain = 0;
    env->active = 1;
    env->level = env->points[0].level;
    mseg_advance_zero_segments(env);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_mseg_note_off(daw_el_mseg_t *env) {
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (!env->active || !env->gate_on) {
        return DAW_EL_OK;
    }
    env->gate_on = 0;
    if (env->holding_sustain) {
        env->holding_sustain = 0;
        if (env->has_sustain) {
            if (env->sustain_index >= env->point_count - 1u) {
                env->level = env->points[env->point_count - 1u].level;
                env->active = 0;
                return DAW_EL_OK;
            }
            env->segment_index = env->sustain_index;
            env->sample_in_segment = 0u;
            mseg_advance_zero_segments(env);
        }
    }
    return DAW_EL_OK;
}

daw_el_error_t daw_el_mseg_reset(daw_el_mseg_t *env) {
    if (env == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    env->segment_index = 0u;
    env->sample_in_segment = 0u;
    env->gate_on = 0;
    env->holding_sustain = 0;
    env->active = 0;
    env->level = 0.0;
    return DAW_EL_OK;
}

double daw_el_mseg_sample_rate_hz(const daw_el_mseg_t *env) {
    return env == NULL ? 0.0 : env->sample_rate_hz;
}

double daw_el_mseg_level(const daw_el_mseg_t *env) {
    return env == NULL ? 0.0 : env->level;
}

int daw_el_mseg_is_active(const daw_el_mseg_t *env) {
    return env == NULL ? 0 : env->active;
}

static double mseg_next_sample_internal(daw_el_mseg_t *env) {
    uint64_t seg_len;
    uint64_t next_idx;
    double u;
    const daw_el_mseg_point_t *p0;
    const daw_el_mseg_point_t *p1;
    double shaped;
    double val;
    double out;
    if (!env->active || env->holding_sustain) {
        return env->level;
    }
    if (env->segment_index >= env->point_count - 1u) {
        env->level = env->points[env->point_count - 1u].level;
        env->active = 0;
        return env->level;
    }
    seg_len = env->segment_samples[env->segment_index];
    if (seg_len == 0u) {
        seg_len = 1u;
    }
    next_idx = env->sample_in_segment + 1u;
    u = (double)next_idx / (double)seg_len;
    p0 = &env->points[env->segment_index];
    p1 = &env->points[env->segment_index + 1u];
    shaped = shape_unit_unchecked(u, p0->curve);
    val = p0->level + (p1->level - p0->level) * shaped;
    out = flush_denormal_unchecked(d_clamp(val, 0.0, 1.0));
    env->level = out;
    env->sample_in_segment = next_idx;

    if (env->sample_in_segment >= seg_len) {
        env->level = p1->level;
        env->segment_index += 1u;
        env->sample_in_segment = 0u;
        mseg_advance_zero_segments(env);
    }
    return out;
}

daw_el_error_t daw_el_mseg_next_sample(daw_el_mseg_t *env, double *out) {
    if (env == NULL || out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = mseg_next_sample_internal(env);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_mseg_process_block(daw_el_mseg_t *env, double *output, size_t len) {
    size_t i;
    if (env == NULL || output == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (len > DAW_EL_MAX_BLOCK_FRAMES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = mseg_next_sample_internal(env);
    }
    return DAW_EL_OK;
}

/* ================================================================== */
/* LFO Engine                                                         */
/* ================================================================== */

struct daw_el_lfo {
    double sample_rate_hz;
    daw_el_lfo_config_t config;
    double frequency_hz;
    double phase_inc;
    double phase;
    splitmix64_t rng;
    double sh_value;
};

daw_el_lfo_config_t daw_el_lfo_default_config(void) {
    daw_el_lfo_config_t cfg;
    cfg.waveform = DAW_EL_LFO_SINE;
    cfg.rate.kind = DAW_EL_RATE_HZ;
    cfg.rate.hz = 1.0;
    cfg.rate.bpm = 120.0;
    cfg.rate.division = DAW_EL_DIV_QUARTER;
    cfg.phase_offset = 0.0;
    cfg.polarity = DAW_EL_POLARITY_BIPOLAR;
    cfg.seed = UINT64_C(0x44415730315F4C46);
    return cfg;
}

static daw_el_error_t lfo_resolve_frequency(double sample_rate_hz,
                                            const daw_el_lfo_rate_t *rate,
                                            double *out_freq) {
    double nyquist = sample_rate_hz * 0.5;
    if (rate == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (rate->kind == DAW_EL_RATE_HZ) {
        double h = rate->hz;
        if (!d_isfinite(h)) {
            return DAW_EL_ERR_NON_FINITE_INPUT;
        }
        if (h < 0.0 || h > nyquist) {
            return DAW_EL_ERR_OUT_OF_RANGE;
        }
        *out_freq = flush_denormal_unchecked(h);
        return DAW_EL_OK;
    } else if (rate->kind == DAW_EL_RATE_TEMPO_SYNC) {
        double b = rate->bpm;
        double beats;
        double f;
        if (!d_isfinite(b)) {
            return DAW_EL_ERR_NON_FINITE_INPUT;
        }
        if (b == 0.0) {
            return DAW_EL_ERR_ZERO_DIVISION;
        }
        if (b < DAW_EL_MIN_BPM || b > DAW_EL_MAX_BPM) {
            return DAW_EL_ERR_OUT_OF_RANGE;
        }
        if (!is_valid_division(rate->division)) {
            return DAW_EL_ERR_OUT_OF_RANGE;
        }
        beats = tempo_division_beats_unchecked(rate->division);
        f = (b / 60.0) / beats;
        if (!d_isfinite(f) || f > nyquist) {
            return DAW_EL_ERR_OUT_OF_RANGE;
        }
        *out_freq = f;
        return DAW_EL_OK;
    }
    return DAW_EL_ERR_OUT_OF_RANGE;
}

daw_el_error_t daw_el_lfo_create(double sample_rate_hz,
                                 const daw_el_lfo_config_t *config,
                                 daw_el_lfo_t **out) {
    double rate_hz = 0.0;
    double phase_offset = 0.0;
    double freq = 0.0;
    daw_el_error_t err;
    daw_el_lfo_t *lfo;

    if (out == NULL || config == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = NULL;

    if (!is_valid_waveform(config->waveform) || !is_valid_polarity(config->polarity)) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate_hz);
    if (err != DAW_EL_OK) return err;
    err = daw_el_validate_unit_interval(config->phase_offset, &phase_offset);
    if (err != DAW_EL_OK) return err;
    err = lfo_resolve_frequency(rate_hz, &config->rate, &freq);
    if (err != DAW_EL_OK) return err;

    lfo = (daw_el_lfo_t *)checked_calloc(1u, sizeof(daw_el_lfo_t));
    if (lfo == NULL) {
        return DAW_EL_ERR_ALLOC;
    }
    lfo->sample_rate_hz = rate_hz;
    lfo->config = *config;
    lfo->config.phase_offset = phase_offset;
    lfo->frequency_hz = freq;
    lfo->phase_inc = freq / rate_hz;
    lfo->phase = phase_offset >= 1.0 ? 0.0 : phase_offset;
    sm64_init(&lfo->rng, config->seed);
    lfo->sh_value = sm64_next_bipolar(&lfo->rng);
    *out = lfo;
    return DAW_EL_OK;
}

void daw_el_lfo_destroy(daw_el_lfo_t **lfo) {
    if (lfo == NULL || *lfo == NULL) {
        return;
    }
    zero_bytes_volatile(*lfo, sizeof(daw_el_lfo_t));
    free(*lfo);
    *lfo = NULL;
}

daw_el_error_t daw_el_lfo_set_rate(daw_el_lfo_t *lfo, const daw_el_lfo_rate_t *rate) {
    double freq = 0.0;
    daw_el_error_t err;
    if (lfo == NULL || rate == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = lfo_resolve_frequency(lfo->sample_rate_hz, rate, &freq);
    if (err != DAW_EL_OK) return err;
    lfo->config.rate = *rate;
    lfo->frequency_hz = freq;
    lfo->phase_inc = freq / lfo->sample_rate_hz;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_lfo_set_sample_rate(daw_el_lfo_t *lfo, double sample_rate_hz) {
    double rate_hz = 0.0;
    double freq = 0.0;
    daw_el_error_t err;
    if (lfo == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate_hz);
    if (err != DAW_EL_OK) return err;
    err = lfo_resolve_frequency(rate_hz, &lfo->config.rate, &freq);
    if (err != DAW_EL_OK) return err;
    lfo->sample_rate_hz = rate_hz;
    lfo->frequency_hz = freq;
    lfo->phase_inc = freq / rate_hz;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_lfo_reset_phase(daw_el_lfo_t *lfo) {
    if (lfo == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    lfo->phase = lfo->config.phase_offset >= 1.0 ? 0.0 : lfo->config.phase_offset;
    sm64_init(&lfo->rng, lfo->config.seed);
    lfo->sh_value = sm64_next_bipolar(&lfo->rng);
    return DAW_EL_OK;
}

double daw_el_lfo_phase(const daw_el_lfo_t *lfo) {
    return lfo == NULL ? 0.0 : lfo->phase;
}

double daw_el_lfo_frequency_hz(const daw_el_lfo_t *lfo) {
    return lfo == NULL ? 0.0 : lfo->frequency_hz;
}

static double lfo_next_sample_internal(daw_el_lfo_t *lfo) {
    double p = lfo->phase;
    double bipolar = 0.0;
    double out;
    double next_p;
    switch (lfo->config.waveform) {
        case DAW_EL_LFO_SINE:
            bipolar = d_sin(EL_TWO_PI * p);
            break;
        case DAW_EL_LFO_TRIANGLE:
            if (p < 0.25) {
                bipolar = 4.0 * p;
            } else if (p < 0.75) {
                bipolar = 2.0 - 4.0 * p;
            } else {
                bipolar = 4.0 * p - 4.0;
            }
            break;
        case DAW_EL_LFO_SAW_UP:
            bipolar = 2.0 * p - 1.0;
            break;
        case DAW_EL_LFO_SAW_DOWN:
            bipolar = 1.0 - 2.0 * p;
            break;
        case DAW_EL_LFO_SQUARE:
            bipolar = (p < 0.5) ? 1.0 : -1.0;
            break;
        case DAW_EL_LFO_SAMPLE_AND_HOLD:
            bipolar = lfo->sh_value;
            break;
    }

    if (lfo->config.polarity == DAW_EL_POLARITY_BIPOLAR) {
        out = d_clamp(bipolar, -1.0, 1.0);
    } else {
        out = d_clamp(0.5 * (bipolar + 1.0), 0.0, 1.0);
    }

    next_p = lfo->phase + lfo->phase_inc;
    if (next_p >= 1.0) {
        lfo->phase = next_p - d_floor(next_p);
        if (lfo->config.waveform == DAW_EL_LFO_SAMPLE_AND_HOLD) {
            lfo->sh_value = sm64_next_bipolar(&lfo->rng);
        }
    } else {
        lfo->phase = next_p;
    }
    return flush_denormal_unchecked(out);
}

daw_el_error_t daw_el_lfo_next_sample(daw_el_lfo_t *lfo, double *out) {
    if (lfo == NULL || out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = lfo_next_sample_internal(lfo);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_lfo_process_block(daw_el_lfo_t *lfo, double *output, size_t len) {
    size_t i;
    if (lfo == NULL || output == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (len > DAW_EL_MAX_BLOCK_FRAMES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = lfo_next_sample_internal(lfo);
    }
    return DAW_EL_OK;
}

/* ================================================================== */
/* Parameter Smoothers                                                */
/* ================================================================== */

struct daw_el_one_pole_smoother {
    double sample_rate_hz;
    double time_seconds;
    double coeff;
    double current;
    double target;
};

static double one_pole_compute_coeff(double sample_rate_hz, double time_seconds) {
    double samples;
    if (time_seconds == 0.0) {
        return 0.0;
    }
    samples = time_seconds * sample_rate_hz;
    if (samples <= 0.0 || !d_isfinite(samples)) {
        return 0.0;
    }
    return flush_denormal_unchecked(d_exp(-1.0 / samples));
}

daw_el_error_t daw_el_one_pole_create(double sample_rate_hz,
                                      double time_seconds,
                                      double initial_value,
                                      daw_el_one_pole_smoother_t **out) {
    double rate = 0.0;
    double time_s = 0.0;
    double init = 0.0;
    daw_el_error_t err;
    daw_el_one_pole_smoother_t *sm;

    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_EL_OK) return err;
    err = daw_el_validate_stage_duration(time_seconds, &time_s);
    if (err != DAW_EL_OK) return err;
    err = daw_el_validate_finite(initial_value, &init);
    if (err != DAW_EL_OK) return err;
    init = flush_denormal_unchecked(init);

    sm = (daw_el_one_pole_smoother_t *)checked_calloc(1u, sizeof(daw_el_one_pole_smoother_t));
    if (sm == NULL) {
        return DAW_EL_ERR_ALLOC;
    }
    sm->sample_rate_hz = rate;
    sm->time_seconds = time_s;
    sm->coeff = one_pole_compute_coeff(rate, time_s);
    sm->current = init;
    sm->target = init;
    *out = sm;
    return DAW_EL_OK;
}

void daw_el_one_pole_destroy(daw_el_one_pole_smoother_t **smoother) {
    if (smoother == NULL || *smoother == NULL) {
        return;
    }
    zero_bytes_volatile(*smoother, sizeof(daw_el_one_pole_smoother_t));
    free(*smoother);
    *smoother = NULL;
}

daw_el_error_t daw_el_one_pole_set_target(daw_el_one_pole_smoother_t *smoother, double target) {
    double t = 0.0;
    daw_el_error_t err;
    if (smoother == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_finite(target, &t);
    if (err != DAW_EL_OK) return err;
    t = flush_denormal_unchecked(t);
    smoother->target = t;
    if (smoother->coeff == 0.0) {
        smoother->current = t;
    }
    return DAW_EL_OK;
}

daw_el_error_t daw_el_one_pole_set_time(daw_el_one_pole_smoother_t *smoother, double time_seconds) {
    double t = 0.0;
    daw_el_error_t err;
    if (smoother == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_stage_duration(time_seconds, &t);
    if (err != DAW_EL_OK) return err;
    smoother->time_seconds = t;
    smoother->coeff = one_pole_compute_coeff(smoother->sample_rate_hz, t);
    if (smoother->coeff == 0.0) {
        smoother->current = smoother->target;
    }
    return DAW_EL_OK;
}

daw_el_error_t daw_el_one_pole_reset(daw_el_one_pole_smoother_t *smoother, double value) {
    double v = 0.0;
    daw_el_error_t err;
    if (smoother == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_finite(value, &v);
    if (err != DAW_EL_OK) return err;
    v = flush_denormal_unchecked(v);
    smoother->current = v;
    smoother->target = v;
    return DAW_EL_OK;
}

double daw_el_one_pole_current(const daw_el_one_pole_smoother_t *smoother) {
    return smoother == NULL ? 0.0 : smoother->current;
}

double daw_el_one_pole_target(const daw_el_one_pole_smoother_t *smoother) {
    return smoother == NULL ? 0.0 : smoother->target;
}

int daw_el_one_pole_is_settled(const daw_el_one_pole_smoother_t *smoother) {
    if (smoother == NULL) {
        return 0;
    }
    return d_abs(smoother->current - smoother->target) <= EL_SETTLE_EPSILON ? 1 : 0;
}

static double one_pole_next_internal(daw_el_one_pole_smoother_t *sm) {
    double raw_diff;
    double next;
    if (sm->coeff == 0.0 || d_abs(sm->current - sm->target) <= EL_SETTLE_EPSILON) {
        sm->current = sm->target;
        return sm->current;
    }
    raw_diff = sm->current - sm->target;
    if (d_isfinite(raw_diff)) {
        double diff = flush_denormal_unchecked(raw_diff);
        next = flush_denormal_unchecked(sm->target + sm->coeff * diff);
    } else {
        next = flush_denormal_unchecked((1.0 - sm->coeff) * sm->target + sm->coeff * sm->current);
    }
    sm->current = next;
    return sm->current;
}

daw_el_error_t daw_el_one_pole_next_sample(daw_el_one_pole_smoother_t *smoother, double *out) {
    if (smoother == NULL || out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = one_pole_next_internal(smoother);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_one_pole_process_block(daw_el_one_pole_smoother_t *smoother,
                                             double *output,
                                             size_t len) {
    size_t i;
    if (smoother == NULL || output == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (len > DAW_EL_MAX_BLOCK_FRAMES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = one_pole_next_internal(smoother);
    }
    return DAW_EL_OK;
}

struct daw_el_linear_ramp_smoother {
    double sample_rate_hz;
    double time_seconds;
    uint64_t ramp_samples;
    uint64_t remaining;
    double current;
    double target;
    double step;
};

static daw_el_error_t linear_ramp_compute_step(double current,
                                               double target,
                                               uint64_t ramp_samples,
                                               double *out_step) {
    double n = (double)ramp_samples;
    double diff = target - current;
    double step;
    if (d_isfinite(diff)) {
        step = diff / n;
    } else if (ramp_samples >= 2u) {
        step = (target / n) - (current / n);
    } else {
        step = 0.0;
    }
    if (!d_isfinite(step)) {
        return DAW_EL_ERR_NON_FINITE_OUTPUT;
    }
    *out_step = step;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_linear_ramp_create(double sample_rate_hz,
                                         double time_seconds,
                                         double initial_value,
                                         daw_el_linear_ramp_smoother_t **out) {
    double rate = 0.0;
    double time_s = 0.0;
    uint64_t ramp_samples = 0u;
    double init = 0.0;
    daw_el_error_t err;
    daw_el_linear_ramp_smoother_t *sm;

    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = daw_el_validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_EL_OK) return err;
    err = daw_el_validate_stage_duration(time_seconds, &time_s);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(time_s, rate, &ramp_samples);
    if (err != DAW_EL_OK) return err;
    err = daw_el_validate_finite(initial_value, &init);
    if (err != DAW_EL_OK) return err;
    init = flush_denormal_unchecked(init);

    sm = (daw_el_linear_ramp_smoother_t *)checked_calloc(1u, sizeof(daw_el_linear_ramp_smoother_t));
    if (sm == NULL) {
        return DAW_EL_ERR_ALLOC;
    }
    sm->sample_rate_hz = rate;
    sm->time_seconds = time_s;
    sm->ramp_samples = ramp_samples;
    sm->remaining = 0u;
    sm->current = init;
    sm->target = init;
    sm->step = 0.0;
    *out = sm;
    return DAW_EL_OK;
}

void daw_el_linear_ramp_destroy(daw_el_linear_ramp_smoother_t **smoother) {
    if (smoother == NULL || *smoother == NULL) {
        return;
    }
    zero_bytes_volatile(*smoother, sizeof(daw_el_linear_ramp_smoother_t));
    free(*smoother);
    *smoother = NULL;
}

daw_el_error_t daw_el_linear_ramp_set_target(daw_el_linear_ramp_smoother_t *smoother, double target) {
    double t = 0.0;
    double step = 0.0;
    daw_el_error_t err;
    if (smoother == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_finite(target, &t);
    if (err != DAW_EL_OK) return err;
    t = flush_denormal_unchecked(t);
    if (smoother->ramp_samples == 0u) {
        smoother->target = t;
        smoother->current = t;
        smoother->remaining = 0u;
        smoother->step = 0.0;
        return DAW_EL_OK;
    }
    err = linear_ramp_compute_step(smoother->current, t, smoother->ramp_samples, &step);
    if (err != DAW_EL_OK) return err;
    smoother->target = t;
    smoother->remaining = smoother->ramp_samples;
    smoother->step = step;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_linear_ramp_set_time(daw_el_linear_ramp_smoother_t *smoother, double time_seconds) {
    double time_s = 0.0;
    uint64_t ramp_samples = 0u;
    daw_el_error_t err;
    if (smoother == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_stage_duration(time_seconds, &time_s);
    if (err != DAW_EL_OK) return err;
    err = daw_el_duration_to_samples(time_s, smoother->sample_rate_hz, &ramp_samples);
    if (err != DAW_EL_OK) return err;
    if (ramp_samples == 0u) {
        smoother->time_seconds = time_s;
        smoother->ramp_samples = 0u;
        smoother->current = smoother->target;
        smoother->remaining = 0u;
        smoother->step = 0.0;
        return DAW_EL_OK;
    }
    if (smoother->remaining > 0u) {
        double step = 0.0;
        err = linear_ramp_compute_step(smoother->current, smoother->target, ramp_samples, &step);
        if (err != DAW_EL_OK) return err;
        smoother->remaining = ramp_samples;
        smoother->step = step;
    }
    smoother->time_seconds = time_s;
    smoother->ramp_samples = ramp_samples;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_linear_ramp_reset(daw_el_linear_ramp_smoother_t *smoother, double value) {
    double v = 0.0;
    daw_el_error_t err;
    if (smoother == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    err = daw_el_validate_finite(value, &v);
    if (err != DAW_EL_OK) return err;
    v = flush_denormal_unchecked(v);
    smoother->current = v;
    smoother->target = v;
    smoother->remaining = 0u;
    smoother->step = 0.0;
    return DAW_EL_OK;
}

double daw_el_linear_ramp_current(const daw_el_linear_ramp_smoother_t *smoother) {
    return smoother == NULL ? 0.0 : smoother->current;
}

double daw_el_linear_ramp_target(const daw_el_linear_ramp_smoother_t *smoother) {
    return smoother == NULL ? 0.0 : smoother->target;
}

int daw_el_linear_ramp_is_settled(const daw_el_linear_ramp_smoother_t *smoother) {
    return smoother == NULL ? 0 : (smoother->remaining == 0u ? 1 : 0);
}

static double linear_ramp_next_internal(daw_el_linear_ramp_smoother_t *sm) {
    if (sm->remaining == 0u) {
        return sm->current;
    }
    if (sm->remaining == 1u) {
        sm->remaining = 0u;
        sm->step = 0.0;
        sm->current = sm->target;
        return sm->current;
    }
    sm->remaining -= 1u;
    sm->current = flush_denormal_unchecked(sm->current + sm->step);
    return sm->current;
}

daw_el_error_t daw_el_linear_ramp_next_sample(daw_el_linear_ramp_smoother_t *smoother, double *out) {
    if (smoother == NULL || out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = linear_ramp_next_internal(smoother);
    return DAW_EL_OK;
}

daw_el_error_t daw_el_linear_ramp_process_block(daw_el_linear_ramp_smoother_t *smoother,
                                                double *output,
                                                size_t len) {
    size_t i;
    if (smoother == NULL || output == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (len > DAW_EL_MAX_BLOCK_FRAMES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = linear_ramp_next_internal(smoother);
    }
    return DAW_EL_OK;
}

/* ================================================================== */
/* Acyclic Modulation Matrix (Heap-Allocated Scratch, Tiny Stack)     */
/* ================================================================== */

struct daw_el_mod_matrix {
    size_t node_count;
    size_t route_count;
    daw_el_mod_route_t routes[DAW_EL_MAX_MOD_ROUTES];
    uint16_t topo_order[DAW_EL_MAX_MOD_NODES];
    /* Pre-allocated scratch buffers so add_route/evaluate keep stack frames < 1 KiB. */
    size_t in_degree[DAW_EL_MAX_MOD_NODES];
    uint16_t queue[DAW_EL_MAX_MOD_NODES];
    uint16_t cand_order[DAW_EL_MAX_MOD_NODES];
    size_t out_counts[DAW_EL_MAX_MOD_NODES];
    size_t out_offsets[DAW_EL_MAX_MOD_NODES];
    size_t route_by_src[DAW_EL_MAX_MOD_ROUTES];
    double eval_scratch[DAW_EL_MAX_MOD_NODES];
};

daw_el_error_t daw_el_mod_matrix_create(size_t node_count, daw_el_mod_matrix_t **out) {
    daw_el_mod_matrix_t *mat;
    size_t i;
    if (out == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (node_count == 0u) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    if (node_count > DAW_EL_MAX_MOD_NODES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    mat = (daw_el_mod_matrix_t *)checked_calloc(1u, sizeof(daw_el_mod_matrix_t));
    if (mat == NULL) {
        return DAW_EL_ERR_ALLOC;
    }
    mat->node_count = node_count;
    mat->route_count = 0u;
    for (i = 0u; i < node_count; ++i) {
        mat->topo_order[i] = (uint16_t)i;
    }
    *out = mat;
    return DAW_EL_OK;
}

void daw_el_mod_matrix_destroy(daw_el_mod_matrix_t **matrix) {
    if (matrix == NULL || *matrix == NULL) {
        return;
    }
    zero_bytes_volatile(*matrix, sizeof(daw_el_mod_matrix_t));
    free(*matrix);
    *matrix = NULL;
}

daw_el_error_t daw_el_mod_matrix_clear(daw_el_mod_matrix_t *matrix) {
    size_t i;
    if (matrix == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    matrix->route_count = 0u;
    zero_bytes_volatile(matrix->routes, sizeof(matrix->routes));
    zero_bytes_volatile(matrix->out_counts, sizeof(matrix->out_counts));
    zero_bytes_volatile(matrix->out_offsets, sizeof(matrix->out_offsets));
    zero_bytes_volatile(matrix->route_by_src, sizeof(matrix->route_by_src));
    for (i = 0u; i < matrix->node_count; ++i) {
        matrix->topo_order[i] = (uint16_t)i;
    }
    return DAW_EL_OK;
}

static void matrix_rebuild_csr(daw_el_mod_matrix_t *mat) {
    size_t i;
    size_t r;
    size_t cursor = 0u;
    for (i = 0u; i < mat->node_count; ++i) {
        mat->out_counts[i] = 0u;
    }
    for (r = 0u; r < mat->route_count; ++r) {
        mat->out_counts[mat->routes[r].source] += 1u;
    }
    for (i = 0u; i < mat->node_count; ++i) {
        mat->out_offsets[i] = cursor;
        cursor += mat->out_counts[i];
        mat->out_counts[i] = 0u;
    }
    for (r = 0u; r < mat->route_count; ++r) {
        uint16_t src = mat->routes[r].source;
        size_t pos = mat->out_offsets[src] + mat->out_counts[src];
        mat->route_by_src[pos] = r;
        mat->out_counts[src] += 1u;
    }
}

static int matrix_kahn_toposort(daw_el_mod_matrix_t *mat,
                                const daw_el_mod_route_t *extra_route) {
    size_t n = mat->node_count;
    size_t rcount = mat->route_count + (extra_route != NULL ? 1u : 0u);
    size_t i;
    size_t head = 0u;
    size_t tail = 0u;
    size_t ord_len = 0u;
    size_t cursor = 0u;

    for (i = 0u; i < n; ++i) {
        mat->in_degree[i] = 0u;
        mat->out_counts[i] = 0u;
    }
    for (i = 0u; i < rcount; ++i) {
        const daw_el_mod_route_t *r = (i < mat->route_count) ? &mat->routes[i] : extra_route;
        mat->out_counts[r->source] += 1u;
        mat->in_degree[r->target] += 1u;
    }
    for (i = 0u; i < n; ++i) {
        mat->out_offsets[i] = cursor;
        cursor += mat->out_counts[i];
        mat->out_counts[i] = 0u; /* reused as fill cursor */
    }
    for (i = 0u; i < rcount; ++i) {
        const daw_el_mod_route_t *r = (i < mat->route_count) ? &mat->routes[i] : extra_route;
        size_t pos = mat->out_offsets[r->source] + mat->out_counts[r->source];
        mat->route_by_src[pos] = i;
        mat->out_counts[r->source] += 1u;
    }
    for (i = 0u; i < n; ++i) {
        if (mat->in_degree[i] == 0u) {
            mat->queue[tail++] = (uint16_t)i;
        }
    }
    while (head < tail) {
        uint16_t u = mat->queue[head++];
        size_t start = mat->out_offsets[u];
        size_t count = mat->out_counts[u];
        size_t j;
        mat->cand_order[ord_len++] = u;
        for (j = 0u; j < count; ++j) {
            size_t ridx = mat->route_by_src[start + j];
            const daw_el_mod_route_t *r = (ridx < mat->route_count) ? &mat->routes[ridx] : extra_route;
            uint16_t v = r->target;
            mat->in_degree[v] -= 1u;
            if (mat->in_degree[v] == 0u) {
                mat->queue[tail++] = v;
            }
        }
    }
    return ord_len == n ? 1 : 0;
}

daw_el_error_t daw_el_mod_matrix_add_route(daw_el_mod_matrix_t *matrix,
                                           const daw_el_mod_route_t *route) {
    daw_el_mod_route_t clean;
    size_t i;
    if (matrix == NULL || route == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (matrix->route_count >= DAW_EL_MAX_MOD_ROUTES) {
        return DAW_EL_ERR_LIMIT_EXCEEDED;
    }
    if ((size_t)route->source >= matrix->node_count ||
        (size_t)route->target >= matrix->node_count) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    if (!d_isfinite(route->depth)) {
        return DAW_EL_ERR_NON_FINITE_INPUT;
    }
    if (route->source == route->target) {
        return DAW_EL_ERR_CYCLE_DETECTED;
    }
    clean.source = route->source;
    clean.target = route->target;
    clean.depth = flush_denormal_unchecked(d_clamp(route->depth, -1.0, 1.0));
    clean.bipolar = route->bipolar ? 1 : 0;

    if (!matrix_kahn_toposort(matrix, &clean)) {
        matrix_rebuild_csr(matrix);
        return DAW_EL_ERR_CYCLE_DETECTED;
    }
    matrix->routes[matrix->route_count] = clean;
    matrix->route_count += 1u;
    for (i = 0u; i < matrix->node_count; ++i) {
        matrix->topo_order[i] = matrix->cand_order[i];
    }
    matrix_rebuild_csr(matrix);
    return DAW_EL_OK;
}

size_t daw_el_mod_matrix_node_count(const daw_el_mod_matrix_t *matrix) {
    return matrix == NULL ? 0u : matrix->node_count;
}

size_t daw_el_mod_matrix_route_count(const daw_el_mod_matrix_t *matrix) {
    return matrix == NULL ? 0u : matrix->route_count;
}

daw_el_error_t daw_el_mod_matrix_get_routes(const daw_el_mod_matrix_t *matrix,
                                            daw_el_mod_route_t *out_routes,
                                            size_t capacity,
                                            size_t *out_count) {
    size_t i;
    if (matrix == NULL || out_count == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (matrix->route_count > 0u && out_routes == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (capacity < matrix->route_count) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    for (i = 0u; i < matrix->route_count; ++i) {
        out_routes[i] = matrix->routes[i];
    }
    *out_count = matrix->route_count;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_mod_matrix_get_topo_order(const daw_el_mod_matrix_t *matrix,
                                                uint16_t *out_order,
                                                size_t capacity,
                                                size_t *out_count) {
    size_t i;
    if (matrix == NULL || out_order == NULL || out_count == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    if (capacity < matrix->node_count) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    for (i = 0u; i < matrix->node_count; ++i) {
        out_order[i] = matrix->topo_order[i];
    }
    *out_count = matrix->node_count;
    return DAW_EL_OK;
}

daw_el_error_t daw_el_mod_matrix_evaluate(const daw_el_mod_matrix_t *matrix,
                                          const double *base_values,
                                          size_t base_len,
                                          double *out_values,
                                          size_t out_len) {
    double *staged;
    size_t i;
    size_t k;
    uintptr_t b_start;
    uintptr_t o_start;
    size_t bytes;
    if (matrix == NULL || base_values == NULL || out_values == NULL) {
        return DAW_EL_ERR_NULL_POINTER;
    }
    b_start = (uintptr_t)base_values;
    o_start = (uintptr_t)out_values;
    if (b_start == o_start) {
        return DAW_EL_ERR_ALIASING;
    }
    if (base_len != matrix->node_count || out_len != matrix->node_count) {
        return DAW_EL_ERR_OUT_OF_RANGE;
    }
    bytes = matrix->node_count * sizeof(double);
    if (bytes > 0u && (~(uintptr_t)0u - b_start >= (uintptr_t)bytes) &&
        (~(uintptr_t)0u - o_start >= (uintptr_t)bytes)) {
        if (b_start < o_start + (uintptr_t)bytes && o_start < b_start + (uintptr_t)bytes) {
            return DAW_EL_ERR_ALIASING;
        }
    }
    for (i = 0u; i < matrix->node_count; ++i) {
        if (!d_isfinite(base_values[i])) {
            return DAW_EL_ERR_NON_FINITE_INPUT;
        }
    }

    staged = (double *)checked_calloc(matrix->node_count, sizeof(double));
    if (staged == NULL) {
        return DAW_EL_ERR_ALLOC;
    }
    for (i = 0u; i < matrix->node_count; ++i) {
        staged[i] = flush_denormal_unchecked(d_clamp(base_values[i], -1.0, 1.0));
    }

    for (k = 0u; k < matrix->node_count; ++k) {
        uint16_t u = matrix->topo_order[k];
        double clamped_node = flush_denormal_unchecked(d_clamp(staged[u], -1.0, 1.0));
        size_t start = matrix->out_offsets[u];
        size_t count = matrix->out_counts[u];
        size_t j;
        staged[u] = clamped_node;
        for (j = 0u; j < count; ++j) {
            const daw_el_mod_route_t *route = &matrix->routes[matrix->route_by_src[start + j]];
            double eff_src = route->bipolar ? clamped_node : d_clamp(clamped_node, 0.0, 1.0);
            double updated = staged[route->target] + eff_src * route->depth;
            if (!d_isfinite(updated)) {
                zero_bytes_volatile(staged, matrix->node_count * sizeof(double));
                free(staged);
                return DAW_EL_ERR_NON_FINITE_OUTPUT;
            }
            staged[route->target] = flush_denormal_unchecked(d_clamp(updated, -1.0, 1.0));
        }
    }

    for (i = 0u; i < matrix->node_count; ++i) {
        out_values[i] = staged[i];
    }
    zero_bytes_volatile(staged, matrix->node_count * sizeof(double));
    free(staged);
    return DAW_EL_OK;
}

/*
 * daw_mixer.c — DAW02 Studio Mixer, Acyclic Bus Routing, Automation & True-Peak Limiter (pure ISO C17).
 * =====================================================================================================
 *
 * Pure ISO C17 implementation with zero <math.h> / -lm dependencies.
 * All exponentials, logarithms, trigonometric functions, square roots, and
 * rounding execute in IEEE-754 double precision with explicit finite checks,
 * bounds-before-FTZ (`1.0e-30`), `-0.0` -> `+0.0` canonicalization, checked
 * `size_t` sizing, volatile zero-on-free, and strictly iterative algorithms.
 */
#include "daw_mixer.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Pure ISO IEEE-754 Math & Numeric Hygiene (Zero <math.h> / -lm)     */
/* ================================================================== */

#define DM_PI            3.14159265358979323846264338327950288
#define DM_TWO_PI        6.28318530717958647692528676655900577
#define DM_HALF_PI       1.57079632679489661923132169163975144
#define DM_FRAC_PI_4     0.78539816339744830961566084581987572
#define DM_FRAC_1_SQRT_2 0.70710678118654752440084436210484904
#define DM_SQRT_TWO      1.41421356237309504880168872420969808
#define DM_INV_PIO2      0.63661977236758134307553505349005745
#define DM_PIO2_1        1.57079632673412561417
#define DM_PIO2_2        6.07710050650619224932e-11
#define DM_PIO2_3        2.02226624879595063154e-21
#define DM_LN2           0.69314718055994530941723212145817657
#define DM_LN2_HI        0.69314718036912381649
#define DM_LN2_LO        1.90821492927058770002e-10
#define DM_INV_LN2       1.44269504088896340736
#define DM_LN10          2.30258509299404568401799145468436421
#define DM_INV_LN10      0.43429448190325182765112891891660508
#define DM_EXP_CURVE_K   4.0

static int d_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int f_isfinite(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double d_abs(double x) {
    if (x == 0.0) {
        return 0.0;
    }
    return x < 0.0 ? -x : x;
}

static float f_abs(float x) {
    if (x == 0.0f) {
        return 0.0f;
    }
    return x < 0.0f ? -x : x;
}

static double d_min(double a, double b) {
    return a < b ? a : b;
}

static double d_max(double a, double b) {
    return a > b ? a : b;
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
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < DAW_MIX_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static float flush_denormal_f32_unchecked(float x) {
    if (!f_isfinite(x) || x == 0.0f || f_abs(x) < DAW_MIX_SUBNORMAL_THRESHOLD_F32) {
        return 0.0f;
    }
    return x;
}

static double d_floor(double x) {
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

/* Tie-away-from-zero rounding matching Rust f64::round(). */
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
        for (n = 2; n <= 20; ++n) {
            term *= x / (double)n;
            sum += term;
            if (d_abs(term) < 1.0e-18 * d_abs(sum)) {
                break;
            }
        }
        return sum;
    }
    kf = d_round(x * DM_INV_LN2);
    k = (int)kf;
    r = (x - kf * DM_LN2_HI) - kf * DM_LN2_LO;
    term = 1.0;
    sum = 1.0;
    for (n = 1; n <= 18; ++n) {
        term *= r / (double)n;
        sum += term;
    }
    return scale_pow2(sum, k) - 1.0;
}

static double d_exp(double x) {
    if (!d_isfinite(x)) {
        return x;
    }
    if (x == 0.0) {
        return 1.0;
    }
    if (x < -745.0) {
        return 0.0;
    }
    if (x > 709.78) {
        return DBL_MAX;
    }
    return 1.0 + d_expm1(x);
}

static double d_sqrt(double x) {
    double scaled;
    double factor;
    double g;
    int i;
    if (!d_isfinite(x) || x <= 0.0) {
        return 0.0;
    }
    scaled = x;
    factor = 1.0;
    while (scaled < 0.25) {
        scaled *= 4.0;
        factor *= 0.5;
    }
    while (scaled >= 4.0) {
        scaled *= 0.25;
        factor *= 2.0;
    }
    g = scaled >= 1.0 ? scaled : 1.0;
    for (i = 0; i < 16; ++i) {
        g = 0.5 * (g + scaled / g);
    }
    return g * factor;
}

static double d_ln(double x) {
    double m;
    int k = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;
    if (!d_isfinite(x) || x <= 0.0) {
        return 0.0;
    }
    m = x;
    while (m < DM_FRAC_1_SQRT_2) {
        m *= 2.0;
        --k;
    }
    while (m >= DM_SQRT_TWO) {
        m *= 0.5;
        ++k;
    }
    u = (m - 1.0) / (m + 1.0);
    u2 = u * u;
    term = u;
    for (i = 0; i < 18; ++i) {
        sum += term / (double)(2 * i + 1);
        term *= u2;
    }
    return 2.0 * sum + (double)k * DM_LN2;
}

static double d_log10(double x) {
    return d_ln(x) * DM_INV_LN10;
}

static double d_pow10(double x) {
    if (!d_isfinite(x)) {
        return x;
    }
    if (x == 0.0) {
        return 1.0;
    }
    if (x > 308.25) {
        return DBL_MAX;
    }
    if (x < -323.0) {
        return 0.0;
    }
    return d_exp(x * DM_LN10);
}

static void d_sincos(double x, double *sin_out, double *cos_out) {
    double kf;
    int64_t k;
    double r;
    double r2;
    double s_term;
    double s_sum;
    double c_term;
    double c_sum;
    int n;
    int q;
    if (!d_isfinite(x) || x > 9.0e15 || x < -9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (d_abs(x) > 1.0e12) {
        int64_t turns = (int64_t)(x / DM_TWO_PI);
        x -= (double)turns * DM_TWO_PI;
    }
    kf = d_round(x * DM_INV_PIO2);
    k = (int64_t)kf;
    r = ((x - kf * DM_PIO2_1) - kf * DM_PIO2_2) - kf * DM_PIO2_3;
    if (r > DM_HALF_PI) {
        r -= DM_HALF_PI;
        k += 1;
    } else if (r < -DM_HALF_PI) {
        r += DM_HALF_PI;
        k -= 1;
    }
    r2 = r * r;
    s_term = r;
    s_sum = r;
    c_term = 1.0;
    c_sum = 1.0;
    for (n = 1; n <= 11; ++n) {
        s_term *= -r2 / (double)((2 * n) * (2 * n + 1));
        s_sum += s_term;
        c_term *= -r2 / (double)((2 * n - 1) * (2 * n));
        c_sum += c_term;
    }
    q = (int)(k & 3);
    switch (q) {
        case 0:
            *sin_out = s_sum;
            *cos_out = c_sum;
            break;
        case 1:
            *sin_out = c_sum;
            *cos_out = -s_sum;
            break;
        case 2:
            *sin_out = -s_sum;
            *cos_out = -c_sum;
            break;
        default:
            *sin_out = -c_sum;
            *cos_out = s_sum;
            break;
    }
}

/* ================================================================== */
/* Checked Arithmetic, Volatile Zero-on-Free, and Aliasing Checks     */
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

static int checked_add_size(size_t a, size_t b, size_t *out) {
    if (SIZE_MAX - a < b) {
        return 0;
    }
    *out = a + b;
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

static int slices_overlap(const void *a, size_t a_bytes, const void *b, size_t b_bytes) {
    uintptr_t pa;
    uintptr_t pb;
    if (a == NULL || b == NULL || a_bytes == 0u || b_bytes == 0u) {
        return 0;
    }
    pa = (uintptr_t)a;
    pb = (uintptr_t)b;
    if (pa >= pb) {
        return (pa - pb) < b_bytes;
    }
    return (pb - pa) < a_bytes;
}

static int is_valid_solo_mode(daw_mix_solo_mode_t mode) {
    return mode == DAW_MIX_SOLO_EXCLUSIVE || mode == DAW_MIX_SOLO_MULTI;
}

static int is_valid_curve(daw_mix_automation_curve_t curve) {
    return curve == DAW_MIX_CURVE_STEP ||
           curve == DAW_MIX_CURVE_LINEAR ||
           curve == DAW_MIX_CURVE_EXPONENTIAL;
}

/* ================================================================== */
/* Validation, FTZ & Safe Numeric Narrowing                           */
/* ================================================================== */

daw_mix_error_t daw_mix_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(x);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_finite(double x, double *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    *out = flush_denormal_unchecked(x);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_sample_rate(double rate_hz, double *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(rate_hz)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (rate_hz == 0.0) {
        return DAW_MIX_ERR_ZERO_DIVISION;
    }
    if (rate_hz < DAW_MIX_MIN_SAMPLE_RATE_HZ || rate_hz > DAW_MIX_MAX_SAMPLE_RATE_HZ) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = rate_hz;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_channels(size_t channels, size_t *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (channels == 0u) {
        return DAW_MIX_ERR_ZERO_DIMENSION;
    }
    if (channels > DAW_MIX_MAX_CHANNELS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    *out = channels;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_frames(size_t frames, size_t *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (frames == 0u) {
        return DAW_MIX_ERR_ZERO_DIMENSION;
    }
    if (frames > DAW_MIX_MAX_BLOCK_FRAMES) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    *out = frames;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_checked_sample_count(size_t channels, size_t frames, size_t *out) {
    size_t ch = 0u;
    size_t fr = 0u;
    size_t total = 0u;
    daw_mix_error_t err;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_channels(channels, &ch);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_frames(frames, &fr);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (!checked_mul_size(ch, fr, &total)) {
        return DAW_MIX_ERR_CHECKED_OVERFLOW;
    }
    *out = total;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_gain_linear(double gain, double *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(gain)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    /* Bounds checked before FTZ so negative subnormals fail closed. */
    if (gain < DAW_MIX_MIN_GAIN_LINEAR || gain > DAW_MIX_MAX_GAIN_LINEAR) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(gain);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_gain_db(double db, double *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(db)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (db < DAW_MIX_MIN_GAIN_DB || db > DAW_MIX_MAX_GAIN_DB) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(db);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_db_to_linear(double db, double *out) {
    double d = 0.0;
    double lin;
    daw_mix_error_t err;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_gain_db(db, &d);
    if (err != DAW_MIX_OK) {
        return err;
    }
    lin = d_pow10(d / 20.0);
    if (!d_isfinite(lin)) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(lin);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_linear_to_db(double gain, double *out) {
    double g = 0.0;
    double db;
    daw_mix_error_t err;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_gain_linear(gain, &g);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (g == 0.0) {
        return DAW_MIX_ERR_ZERO_DIVISION;
    }
    db = 20.0 * d_log10(g);
    if (!d_isfinite(db)) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(db);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_validate_pan(double pan, double *out) {
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(pan)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (pan < -1.0 || pan > 1.0) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(pan);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_f64_to_f32_audio(double sample, float *out) {
    double clamped;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(sample)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    clamped = d_clamp(flush_denormal_unchecked(sample), -1.0, 1.0);
    *out = flush_denormal_f32_unchecked((float)clamped);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_f64_to_f32_finite(double sample, float *out) {
    double max_f32;
    double clamped;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(sample)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    max_f32 = (double)FLT_MAX;
    clamped = d_clamp(flush_denormal_unchecked(sample), -max_f32, max_f32);
    *out = flush_denormal_f32_unchecked((float)clamped);
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_f64_to_i16_pcm(double sample, int16_t *out) {
    double clamped;
    double scaled;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!d_isfinite(sample)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    clamped = d_clamp(flush_denormal_unchecked(sample), -1.0, 1.0);
    if (clamped >= 0.0) {
        scaled = d_clamp(d_round(clamped * 32767.0), 0.0, 32767.0);
    } else {
        scaled = d_clamp(d_round(clamped * 32768.0), -32768.0, 0.0);
    }
    *out = (int16_t)scaled;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_constant_power_gains(double pan, double *left_out, double *right_out) {
    double p = 0.0;
    double theta;
    double s = 0.0;
    double c = 0.0;
    daw_mix_error_t err;
    if (left_out == NULL || right_out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_pan(pan, &p);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (p == -1.0) {
        *left_out = 1.0;
        *right_out = 0.0;
        return DAW_MIX_OK;
    }
    if (p == 0.0) {
        *left_out = DM_FRAC_1_SQRT_2;
        *right_out = DM_FRAC_1_SQRT_2;
        return DAW_MIX_OK;
    }
    if (p == 1.0) {
        *left_out = 0.0;
        *right_out = 1.0;
        return DAW_MIX_OK;
    }
    theta = (p + 1.0) * DM_FRAC_PI_4;
    d_sincos(theta, &s, &c);
    *left_out = flush_denormal_unchecked(d_clamp(c, 0.0, 1.0));
    *right_out = flush_denormal_unchecked(d_clamp(s, 0.0, 1.0));
    return DAW_MIX_OK;
}

double daw_mix_channel_pan_gain(double left_gain, double right_gain, size_t channel, size_t total_channels) {
    if (total_channels <= 1u) {
        return 1.0;
    }
    if ((channel & 1u) == 0u) {
        if (channel + 1u == total_channels) {
            return DM_FRAC_1_SQRT_2;
        }
        return left_gain;
    }
    return right_gain;
}

/* ================================================================== */
/* AudioBlock Implementation                                          */
/* ================================================================== */

struct daw_mix_audio_block {
    size_t channels;
    size_t frames;
    double sample_rate_hz;
    size_t sample_count;
    double *samples;
};

static daw_mix_error_t audio_block_check_compatible(const daw_mix_audio_block_t *a,
                                                    const daw_mix_audio_block_t *b) {
    if (a->channels != b->channels || a->frames != b->frames) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (d_abs(a->sample_rate_hz - b->sample_rate_hz) > DBL_EPSILON) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_create(size_t channels,
                                           size_t frames,
                                           double sample_rate_hz,
                                           daw_mix_audio_block_t **out) {
    size_t total = 0u;
    double sr = 0.0;
    daw_mix_error_t err;
    daw_mix_audio_block_t *blk;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_mix_checked_sample_count(channels, frames, &total);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }

    blk = (daw_mix_audio_block_t *)checked_calloc(1u, sizeof(daw_mix_audio_block_t));
    if (blk == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    blk->samples = (double *)checked_calloc(total, sizeof(double));
    if (blk->samples == NULL) {
        zero_bytes_volatile(blk, sizeof(daw_mix_audio_block_t));
        free(blk);
        return DAW_MIX_ERR_ALLOC;
    }
    blk->channels = channels;
    blk->frames = frames;
    blk->sample_rate_hz = sr;
    blk->sample_count = total;
    *out = blk;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_from_channels(double sample_rate_hz,
                                                  const double *const *channel_data,
                                                  size_t channels,
                                                  size_t frames,
                                                  daw_mix_audio_block_t **out) {
    size_t total = 0u;
    double sr = 0.0;
    size_t ch;
    size_t f;
    daw_mix_error_t err;
    daw_mix_audio_block_t *blk;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_mix_checked_sample_count(channels, frames, &total);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (channel_data == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    for (ch = 0u; ch < channels; ++ch) {
        if (channel_data[ch] == NULL) {
            return DAW_MIX_ERR_NULL_POINTER;
        }
        for (f = 0u; f < frames; ++f) {
            if (!d_isfinite(channel_data[ch][f])) {
                return DAW_MIX_ERR_NON_FINITE_INPUT;
            }
        }
    }

    err = daw_mix_audio_block_create(channels, frames, sr, &blk);
    if (err != DAW_MIX_OK) {
        return err;
    }
    for (ch = 0u; ch < channels; ++ch) {
        size_t base = ch * frames;
        for (f = 0u; f < frames; ++f) {
            blk->samples[base + f] = flush_denormal_unchecked(channel_data[ch][f]);
        }
    }
    *out = blk;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_from_interleaved_f64(size_t channels,
                                                         size_t frames,
                                                         double sample_rate_hz,
                                                         const double *interleaved,
                                                         size_t interleaved_len,
                                                         daw_mix_audio_block_t **out) {
    size_t total = 0u;
    double sr = 0.0;
    size_t i;
    size_t f;
    size_t ch;
    daw_mix_error_t err;
    daw_mix_audio_block_t *blk;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_mix_checked_sample_count(channels, frames, &total);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (interleaved == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (interleaved_len != total) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    for (i = 0u; i < total; ++i) {
        if (!d_isfinite(interleaved[i])) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
    }

    err = daw_mix_audio_block_create(channels, frames, sr, &blk);
    if (err != DAW_MIX_OK) {
        return err;
    }
    for (f = 0u; f < frames; ++f) {
        size_t base = f * channels;
        for (ch = 0u; ch < channels; ++ch) {
            blk->samples[ch * frames + f] = flush_denormal_unchecked(interleaved[base + ch]);
        }
    }
    *out = blk;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_from_interleaved_f32(size_t channels,
                                                         size_t frames,
                                                         double sample_rate_hz,
                                                         const float *interleaved,
                                                         size_t interleaved_len,
                                                         daw_mix_audio_block_t **out) {
    size_t total = 0u;
    double sr = 0.0;
    size_t i;
    size_t f;
    size_t ch;
    daw_mix_error_t err;
    daw_mix_audio_block_t *blk;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_mix_checked_sample_count(channels, frames, &total);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (interleaved == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (interleaved_len != total) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    for (i = 0u; i < total; ++i) {
        if (!f_isfinite(interleaved[i])) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
    }

    err = daw_mix_audio_block_create(channels, frames, sr, &blk);
    if (err != DAW_MIX_OK) {
        return err;
    }
    for (f = 0u; f < frames; ++f) {
        size_t base = f * channels;
        for (ch = 0u; ch < channels; ++ch) {
            blk->samples[ch * frames + f] = flush_denormal_unchecked((double)interleaved[base + ch]);
        }
    }
    *out = blk;
    return DAW_MIX_OK;
}

void daw_mix_audio_block_destroy(daw_mix_audio_block_t **block) {
    size_t bytes = 0u;
    if (block == NULL || *block == NULL) {
        return;
    }
    if ((*block)->samples != NULL) {
        if (checked_mul_size((*block)->sample_count, sizeof(double), &bytes)) {
            zero_bytes_volatile((*block)->samples, bytes);
        }
        free((*block)->samples);
    }
    zero_bytes_volatile(*block, sizeof(daw_mix_audio_block_t));
    free(*block);
    *block = NULL;
}

size_t daw_mix_audio_block_channels(const daw_mix_audio_block_t *block) {
    return block == NULL ? 0u : block->channels;
}

size_t daw_mix_audio_block_frames(const daw_mix_audio_block_t *block) {
    return block == NULL ? 0u : block->frames;
}

double daw_mix_audio_block_sample_rate_hz(const daw_mix_audio_block_t *block) {
    return block == NULL ? 0.0 : block->sample_rate_hz;
}

size_t daw_mix_audio_block_sample_count(const daw_mix_audio_block_t *block) {
    return block == NULL ? 0u : block->sample_count;
}

const double *daw_mix_audio_block_samples(const daw_mix_audio_block_t *block) {
    return block == NULL ? NULL : block->samples;
}

const double *daw_mix_audio_block_channel(const daw_mix_audio_block_t *block, size_t ch) {
    if (block == NULL || ch >= block->channels) {
        return NULL;
    }
    return &block->samples[ch * block->frames];
}

double *daw_mix_audio_block_channel_mut(daw_mix_audio_block_t *block, size_t ch) {
    if (block == NULL || ch >= block->channels) {
        return NULL;
    }
    return &block->samples[ch * block->frames];
}

daw_mix_error_t daw_mix_audio_block_clear(daw_mix_audio_block_t *block) {
    size_t i;
    if (block == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        block->samples[i] = 0.0;
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_sanitize(daw_mix_audio_block_t *block) {
    size_t i;
    if (block == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        if (!d_isfinite(block->samples[i])) {
            return DAW_MIX_ERR_NON_FINITE_OUTPUT;
        }
    }
    for (i = 0u; i < block->sample_count; ++i) {
        block->samples[i] = flush_denormal_unchecked(block->samples[i]);
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_copy_from(daw_mix_audio_block_t *dst,
                                              const daw_mix_audio_block_t *src) {
    size_t i;
    daw_mix_error_t err;
    if (dst == NULL || src == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (dst == src ||
        slices_overlap(dst->samples, dst->sample_count * sizeof(double),
                       src->samples, src->sample_count * sizeof(double))) {
        return DAW_MIX_ERR_ALIASING;
    }
    err = audio_block_check_compatible(dst, src);
    if (err != DAW_MIX_OK) {
        return err;
    }
    for (i = 0u; i < src->sample_count; ++i) {
        if (!d_isfinite(src->samples[i])) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
    }
    for (i = 0u; i < src->sample_count; ++i) {
        dst->samples[i] = flush_denormal_unchecked(src->samples[i]);
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_accumulate_from(daw_mix_audio_block_t *dst,
                                                    const daw_mix_audio_block_t *src,
                                                    double gain) {
    double g = 0.0;
    size_t i;
    daw_mix_error_t err;
    if (dst == NULL || src == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (dst == src ||
        slices_overlap(dst->samples, dst->sample_count * sizeof(double),
                       src->samples, src->sample_count * sizeof(double))) {
        return DAW_MIX_ERR_ALIASING;
    }
    err = audio_block_check_compatible(dst, src);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_finite(gain, &g);
    if (err != DAW_MIX_OK) {
        return err;
    }
    for (i = 0u; i < src->sample_count; ++i) {
        double ds = dst->samples[i];
        double ss = src->samples[i];
        double sum;
        if (!d_isfinite(ds) || !d_isfinite(ss)) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
        sum = ds + ss * g;
        if (!d_isfinite(sum)) {
            return DAW_MIX_ERR_NON_FINITE_OUTPUT;
        }
    }
    for (i = 0u; i < src->sample_count; ++i) {
        dst->samples[i] = flush_denormal_unchecked(dst->samples[i] + src->samples[i] * g);
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_to_interleaved_f64(const daw_mix_audio_block_t *block,
                                                       double *out,
                                                       size_t out_len) {
    size_t i;
    size_t f;
    size_t ch;
    if (block == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (out_len != block->sample_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (slices_overlap(block->samples, block->sample_count * sizeof(double),
                       out, out_len * sizeof(double))) {
        return DAW_MIX_ERR_ALIASING;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        if (!d_isfinite(block->samples[i])) {
            return DAW_MIX_ERR_NON_FINITE_OUTPUT;
        }
    }
    for (f = 0u; f < block->frames; ++f) {
        size_t base = f * block->channels;
        for (ch = 0u; ch < block->channels; ++ch) {
            out[base + ch] = flush_denormal_unchecked(block->samples[ch * block->frames + f]);
        }
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_to_interleaved_f32(const daw_mix_audio_block_t *block,
                                                       float *out,
                                                       size_t out_len) {
    size_t i;
    size_t f;
    size_t ch;
    if (block == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (out_len != block->sample_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (slices_overlap(block->samples, block->sample_count * sizeof(double),
                       out, out_len * sizeof(float))) {
        return DAW_MIX_ERR_ALIASING;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        float tmp = 0.0f;
        daw_mix_error_t err = daw_mix_f64_to_f32_audio(block->samples[i], &tmp);
        if (err != DAW_MIX_OK) {
            return err;
        }
    }
    for (f = 0u; f < block->frames; ++f) {
        size_t base = f * block->channels;
        for (ch = 0u; ch < block->channels; ++ch) {
            float tmp = 0.0f;
            (void)daw_mix_f64_to_f32_audio(block->samples[ch * block->frames + f], &tmp);
            out[base + ch] = tmp;
        }
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_to_interleaved_f32_finite(const daw_mix_audio_block_t *block,
                                                              float *out,
                                                              size_t out_len) {
    size_t i;
    size_t f;
    size_t ch;
    if (block == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (out_len != block->sample_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (slices_overlap(block->samples, block->sample_count * sizeof(double),
                       out, out_len * sizeof(float))) {
        return DAW_MIX_ERR_ALIASING;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        float tmp = 0.0f;
        daw_mix_error_t err = daw_mix_f64_to_f32_finite(block->samples[i], &tmp);
        if (err != DAW_MIX_OK) {
            return err;
        }
    }
    for (f = 0u; f < block->frames; ++f) {
        size_t base = f * block->channels;
        for (ch = 0u; ch < block->channels; ++ch) {
            float tmp = 0.0f;
            (void)daw_mix_f64_to_f32_finite(block->samples[ch * block->frames + f], &tmp);
            out[base + ch] = tmp;
        }
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_audio_block_to_interleaved_i16(const daw_mix_audio_block_t *block,
                                                       int16_t *out,
                                                       size_t out_len) {
    size_t i;
    size_t f;
    size_t ch;
    if (block == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (out_len != block->sample_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (slices_overlap(block->samples, block->sample_count * sizeof(double),
                       out, out_len * sizeof(int16_t))) {
        return DAW_MIX_ERR_ALIASING;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        int16_t tmp = 0;
        daw_mix_error_t err = daw_mix_f64_to_i16_pcm(block->samples[i], &tmp);
        if (err != DAW_MIX_OK) {
            return err;
        }
    }
    for (f = 0u; f < block->frames; ++f) {
        size_t base = f * block->channels;
        for (ch = 0u; ch < block->channels; ++ch) {
            int16_t tmp = 0;
            (void)daw_mix_f64_to_i16_pcm(block->samples[ch * block->frames + f], &tmp);
            out[base + ch] = tmp;
        }
    }
    return DAW_MIX_OK;
}

/* ================================================================== */
/* AuxSend & ChannelStrip Implementation                              */
/* ================================================================== */

struct daw_mix_channel_strip {
    double gain_linear;
    int mute;
    int solo;
    int polarity_invert;
    double pan;
    size_t target_bus;
    daw_mix_aux_send_t *sends;
    size_t send_count;
    size_t send_cap;
};

static daw_mix_error_t validate_aux_send(const daw_mix_aux_send_t *in, daw_mix_aux_send_t *out) {
    double level = 0.0;
    daw_mix_error_t err;
    if (in == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (in->bus_index >= DAW_MIX_MAX_BUSES) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    err = daw_mix_validate_gain_linear(in->level_linear, &level);
    if (err != DAW_MIX_OK) {
        return err;
    }
    out->bus_index = in->bus_index;
    out->level_linear = level;
    out->pre_fader = in->pre_fader ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_aux_send_make(size_t bus_index,
                                      double level_linear,
                                      int pre_fader,
                                      daw_mix_aux_send_t *out) {
    daw_mix_aux_send_t raw;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    raw.bus_index = bus_index;
    raw.level_linear = level_linear;
    raw.pre_fader = pre_fader ? 1 : 0;
    return validate_aux_send(&raw, out);
}

daw_mix_error_t daw_mix_aux_send_make_db(size_t bus_index,
                                         double level_db,
                                         int pre_fader,
                                         daw_mix_aux_send_t *out) {
    double level = 0.0;
    daw_mix_error_t err;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_db_to_linear(level_db, &level);
    if (err != DAW_MIX_OK) {
        return err;
    }
    return daw_mix_aux_send_make(bus_index, level, pre_fader, out);
}

static daw_mix_error_t send_list_push(daw_mix_aux_send_t **arr,
                                      size_t *count,
                                      size_t *cap,
                                      const daw_mix_aux_send_t *send) {
    daw_mix_aux_send_t clean;
    daw_mix_error_t err;
    if (*count >= DAW_MIX_MAX_SENDS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    err = validate_aux_send(send, &clean);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (*count == *cap) {
        size_t new_cap = (*cap == 0u) ? 4u : (*cap * 2u);
        daw_mix_aux_send_t *grown;
        if (new_cap > DAW_MIX_MAX_SENDS) {
            new_cap = DAW_MIX_MAX_SENDS;
        }
        grown = (daw_mix_aux_send_t *)checked_calloc(new_cap, sizeof(daw_mix_aux_send_t));
        if (grown == NULL) {
            return DAW_MIX_ERR_ALLOC;
        }
        if (*arr != NULL && *count > 0u) {
            memcpy(grown, *arr, (*count) * sizeof(daw_mix_aux_send_t));
            zero_bytes_volatile(*arr, (*cap) * sizeof(daw_mix_aux_send_t));
            free(*arr);
        }
        *arr = grown;
        *cap = new_cap;
    }
    (*arr)[*count] = clean;
    *count += 1u;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_create(size_t target_bus,
                                             daw_mix_channel_strip_t **out) {
    daw_mix_channel_strip_t *strip;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (target_bus >= DAW_MIX_MAX_BUSES) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    strip = (daw_mix_channel_strip_t *)checked_calloc(1u, sizeof(daw_mix_channel_strip_t));
    if (strip == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    strip->gain_linear = 1.0;
    strip->mute = 0;
    strip->solo = 0;
    strip->polarity_invert = 0;
    strip->pan = 0.0;
    strip->target_bus = target_bus;
    strip->sends = NULL;
    strip->send_count = 0u;
    strip->send_cap = 0u;
    *out = strip;
    return DAW_MIX_OK;
}

void daw_mix_channel_strip_destroy(daw_mix_channel_strip_t **strip) {
    if (strip == NULL || *strip == NULL) {
        return;
    }
    if ((*strip)->sends != NULL) {
        zero_bytes_volatile((*strip)->sends, (*strip)->send_cap * sizeof(daw_mix_aux_send_t));
        free((*strip)->sends);
    }
    zero_bytes_volatile(*strip, sizeof(daw_mix_channel_strip_t));
    free(*strip);
    *strip = NULL;
}

double daw_mix_channel_strip_gain_linear(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0.0 : strip->gain_linear;
}

int daw_mix_channel_strip_is_muted(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0 : strip->mute;
}

int daw_mix_channel_strip_is_soloed(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0 : strip->solo;
}

int daw_mix_channel_strip_is_polarity_inverted(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0 : strip->polarity_invert;
}

double daw_mix_channel_strip_pan(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0.0 : strip->pan;
}

size_t daw_mix_channel_strip_target_bus(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0u : strip->target_bus;
}

size_t daw_mix_channel_strip_send_count(const daw_mix_channel_strip_t *strip) {
    return strip == NULL ? 0u : strip->send_count;
}

daw_mix_error_t daw_mix_channel_strip_get_send(const daw_mix_channel_strip_t *strip,
                                               size_t send_idx,
                                               daw_mix_aux_send_t *out) {
    if (strip == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (send_idx >= strip->send_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = strip->sends[send_idx];
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_gain_linear(daw_mix_channel_strip_t *strip, double gain) {
    double g = 0.0;
    daw_mix_error_t err;
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_gain_linear(gain, &g);
    if (err != DAW_MIX_OK) {
        return err;
    }
    strip->gain_linear = g;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_gain_db(daw_mix_channel_strip_t *strip, double db) {
    double g = 0.0;
    daw_mix_error_t err;
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_db_to_linear(db, &g);
    if (err != DAW_MIX_OK) {
        return err;
    }
    strip->gain_linear = g;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_mute(daw_mix_channel_strip_t *strip, int mute) {
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    strip->mute = mute ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_solo(daw_mix_channel_strip_t *strip, int solo) {
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    strip->solo = solo ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_polarity_invert(daw_mix_channel_strip_t *strip, int invert) {
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    strip->polarity_invert = invert ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_pan(daw_mix_channel_strip_t *strip, double pan) {
    double p = 0.0;
    daw_mix_error_t err;
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_pan(pan, &p);
    if (err != DAW_MIX_OK) {
        return err;
    }
    strip->pan = p;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_set_target_bus(daw_mix_channel_strip_t *strip, size_t target_bus) {
    if (strip == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (target_bus >= DAW_MIX_MAX_BUSES) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    strip->target_bus = target_bus;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_channel_strip_add_send(daw_mix_channel_strip_t *strip,
                                               const daw_mix_aux_send_t *send) {
    if (strip == NULL || send == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    return send_list_push(&strip->sends, &strip->send_count, &strip->send_cap, send);
}

int daw_mix_channel_strip_is_audible(const daw_mix_channel_strip_t *strip, int any_solo) {
    if (strip == NULL) {
        return 0;
    }
    if (any_solo) {
        return (strip->solo && !strip->mute) ? 1 : 0;
    }
    return strip->mute ? 0 : 1;
}

daw_mix_error_t daw_mix_channel_strip_process_into(const daw_mix_channel_strip_t *strip,
                                                   const daw_mix_audio_block_t *input,
                                                   int any_solo,
                                                   daw_mix_audio_block_t *output) {
    size_t i;
    size_t ch;
    size_t f;
    double left_gain = 0.0;
    double right_gain = 0.0;
    double polarity;
    double ch_gains[DAW_MIX_MAX_CHANNELS];
    daw_mix_error_t err;

    if (strip == NULL || input == NULL || output == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (input == output ||
        slices_overlap(input->samples, input->sample_count * sizeof(double),
                       output->samples, output->sample_count * sizeof(double))) {
        return DAW_MIX_ERR_ALIASING;
    }
    err = audio_block_check_compatible(input, output);
    if (err != DAW_MIX_OK) {
        return err;
    }
    for (i = 0u; i < input->sample_count; ++i) {
        if (!d_isfinite(input->samples[i])) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
    }
    err = daw_mix_constant_power_gains(strip->pan, &left_gain, &right_gain);
    if (err != DAW_MIX_OK) {
        return err;
    }

    if (!daw_mix_channel_strip_is_audible(strip, any_solo) || strip->gain_linear == 0.0) {
        return daw_mix_audio_block_clear(output);
    }

    polarity = strip->polarity_invert ? -1.0 : 1.0;
    for (ch = 0u; ch < input->channels; ++ch) {
        double g = polarity * strip->gain_linear *
                   daw_mix_channel_pan_gain(left_gain, right_gain, ch, input->channels);
        if (!d_isfinite(g)) {
            return DAW_MIX_ERR_NON_FINITE_OUTPUT;
        }
        ch_gains[ch] = g;
    }

    for (ch = 0u; ch < input->channels; ++ch) {
        const double *src = &input->samples[ch * input->frames];
        double g = ch_gains[ch];
        for (f = 0u; f < input->frames; ++f) {
            if (!d_isfinite(src[f] * g)) {
                return DAW_MIX_ERR_NON_FINITE_OUTPUT;
            }
        }
    }

    for (ch = 0u; ch < input->channels; ++ch) {
        const double *src = &input->samples[ch * input->frames];
        double *dst = &output->samples[ch * output->frames];
        double g = ch_gains[ch];
        for (f = 0u; f < input->frames; ++f) {
            dst[f] = flush_denormal_unchecked(src[f] * g);
        }
    }
    return DAW_MIX_OK;
}

/* ================================================================== */
/* Metering & True-Peak SafetyLimiter Implementation                  */
/* ================================================================== */

static const double TRUE_PEAK_PHASES[3][4] = {
    {-0.0703125, 0.8671875, 0.2265625, -0.0234375},
    {-0.0625,    0.5625,    0.5625,    -0.0625},
    {-0.0234375, 0.2265625, 0.8671875, -0.0703125}
};

static daw_mix_error_t amplitude_to_dbfs_floored(double amp, double *out) {
    double db;
    if (!d_isfinite(amp)) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    if (amp <= 0.0) {
        *out = DAW_MIX_MIN_GAIN_DB;
        return DAW_MIX_OK;
    }
    db = 20.0 * d_log10(amp);
    if (!d_isfinite(db)) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(d_max(db, DAW_MIX_MIN_GAIN_DB));
    return DAW_MIX_OK;
}

static daw_mix_error_t measure_channel_true_peak(const double *slice,
                                                 size_t n,
                                                 double scale_hint,
                                                 double *out_peak) {
    double peak = 0.0;
    double scale;
    size_t i;
    for (i = 0u; i < n; ++i) {
        double a = d_abs(slice[i]);
        if (a > peak) {
            peak = a;
        }
    }
    if (n < 2u || peak == 0.0) {
        *out_peak = peak;
        return DAW_MIX_OK;
    }
    scale = (scale_hint > 1.0e150) ? scale_hint : 1.0;
    for (i = 0u; i < n; ++i) {
        double s0 = (i == 0u) ? 0.0 : (slice[i - 1u] / scale);
        double s1 = slice[i] / scale;
        double s2 = (i + 1u < n) ? (slice[i + 1u] / scale) : 0.0;
        double s3 = (i + 2u < n) ? (slice[i + 2u] / scale) : 0.0;
        size_t p;
        for (p = 0u; p < 3u; ++p) {
            const double *c = TRUE_PEAK_PHASES[p];
            double interp = (c[0] * s0 + c[1] * s1 + c[2] * s2 + c[3] * s3) * scale;
            double a;
            if (!d_isfinite(interp)) {
                return DAW_MIX_ERR_NON_FINITE_OUTPUT;
            }
            a = d_abs(interp);
            if (a > peak) {
                peak = a;
            }
        }
    }
    *out_peak = peak;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_meter_measure_block(const daw_mix_audio_block_t *block,
                                            daw_mix_meter_snapshot_t *out) {
    size_t i;
    size_t ch;
    double sample_peak = 0.0;
    double rms = 0.0;
    double true_peak = 0.0;
    double sp_db = 0.0;
    double tp_db = 0.0;
    daw_mix_error_t err;

    if (block == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        if (!d_isfinite(block->samples[i])) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
    }
    for (i = 0u; i < block->sample_count; ++i) {
        double a = d_abs(block->samples[i]);
        if (a > sample_peak) {
            sample_peak = a;
        }
    }
    sample_peak = flush_denormal_unchecked(sample_peak);

    if (sample_peak > 0.0) {
        double sum_sq = 0.0;
        double mean_sq;
        double val;
        for (i = 0u; i < block->sample_count; ++i) {
            double norm = block->samples[i] / sample_peak;
            sum_sq += norm * norm;
        }
        mean_sq = sum_sq / (double)block->sample_count;
        val = sample_peak * d_sqrt(mean_sq);
        if (!d_isfinite(val)) {
            return DAW_MIX_ERR_NON_FINITE_OUTPUT;
        }
        rms = flush_denormal_unchecked(val);
    }

    true_peak = sample_peak;
    for (ch = 0u; ch < block->channels; ++ch) {
        double ch_tp = 0.0;
        err = measure_channel_true_peak(&block->samples[ch * block->frames],
                                        block->frames, sample_peak, &ch_tp);
        if (err != DAW_MIX_OK) {
            return err;
        }
        if (ch_tp > true_peak) {
            true_peak = ch_tp;
        }
    }
    true_peak = flush_denormal_unchecked(true_peak);

    err = amplitude_to_dbfs_floored(sample_peak, &sp_db);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = amplitude_to_dbfs_floored(true_peak, &tp_db);
    if (err != DAW_MIX_OK) {
        return err;
    }

    out->sample_peak = sample_peak;
    out->rms = rms;
    out->true_peak = true_peak;
    out->sample_peak_dbfs = sp_db;
    out->true_peak_dbfs = tp_db;
    return DAW_MIX_OK;
}

typedef struct {
    uint64_t idx;
    double gain;
} gain_window_entry_t;

struct daw_mix_safety_limiter {
    size_t channels;
    double sample_rate_hz;
    double ceiling_linear;
    size_t lookahead_frames;
    double release_coeff;
    double attack_coeff;
    double *delay_lines; /* channels * lookahead_frames */
    size_t delay_pos;
    double tp_hist[DAW_MIX_MAX_CHANNELS][3];
    double out_tp_hist[DAW_MIX_MAX_CHANNELS][3];
    gain_window_entry_t *gain_window;
    size_t gw_cap;
    size_t gw_head;
    size_t gw_len;
    uint64_t sample_counter;
    double gain_envelope;
};

static double eval_polyphase_window(double w0, double w1, double w2, double w3) {
    double scale = d_max(d_max(d_abs(w0), d_abs(w1)), d_max(d_abs(w2), d_abs(w3)));
    double denom;
    double x0;
    double x1;
    double x2;
    double x3;
    double peak = 0.0;
    size_t p;
    if (scale == 0.0) {
        return 0.0;
    }
    denom = (scale > 1.0e150) ? scale : 1.0;
    x0 = w0 / denom;
    x1 = w1 / denom;
    x2 = w2 / denom;
    x3 = w3 / denom;
    for (p = 0u; p < 3u; ++p) {
        const double *c = TRUE_PEAK_PHASES[p];
        double interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
        if (d_isfinite(interp)) {
            double ia = d_abs(interp);
            if (ia > peak) {
                peak = ia;
            }
        }
    }
    return peak;
}

static double constrain_true_peak_gain(double a, double b, double ceiling) {
    double raw;
    if (b == 0.0) {
        return 1.0;
    }
    if (d_abs(a) > ceiling) {
        return 0.0;
    }
    raw = (b > 0.0) ? ((ceiling - a) / b) : ((-ceiling - a) / b);
    if (d_isfinite(raw)) {
        return d_clamp(raw, 0.0, 1.0);
    }
    return 1.0;
}

daw_mix_limiter_config_t daw_mix_limiter_default_config(void) {
    daw_mix_limiter_config_t cfg;
    cfg.ceiling_linear = 1.0;
    cfg.lookahead_seconds = 0.002;
    cfg.release_seconds = 0.05;
    return cfg;
}

daw_mix_error_t daw_mix_safety_limiter_create(size_t channels,
                                              double sample_rate_hz,
                                              const daw_mix_limiter_config_t *config,
                                              daw_mix_safety_limiter_t **out) {
    size_t ch = 0u;
    double sr = 0.0;
    double ceiling;
    double lookahead;
    double release;
    size_t lookahead_frames;
    daw_mix_safety_limiter_t *lim;
    daw_mix_error_t err;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }

    err = daw_mix_validate_channels(channels, &ch);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }

    if (!d_isfinite(config->ceiling_linear)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (config->ceiling_linear <= 0.0 || config->ceiling_linear > 1.0) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    ceiling = flush_denormal_unchecked(config->ceiling_linear);
    if (ceiling <= 0.0) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }

    if (!d_isfinite(config->lookahead_seconds)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (config->lookahead_seconds < 0.0 || config->lookahead_seconds > DAW_MIX_MAX_LOOKAHEAD_SECONDS) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    lookahead = flush_denormal_unchecked(config->lookahead_seconds);

    if (!d_isfinite(config->release_seconds)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (config->release_seconds < DAW_MIX_MIN_RELEASE_SECONDS ||
        config->release_seconds > DAW_MIX_MAX_RELEASE_SECONDS) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    release = flush_denormal_unchecked(config->release_seconds);

    lookahead_frames = (size_t)d_round(lookahead * sr);

    lim = (daw_mix_safety_limiter_t *)checked_calloc(1u, sizeof(daw_mix_safety_limiter_t));
    if (lim == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    lim->channels = ch;
    lim->sample_rate_hz = sr;
    lim->ceiling_linear = ceiling;
    lim->lookahead_frames = lookahead_frames;
    lim->release_coeff = d_exp(-1.0 / (release * sr));
    lim->attack_coeff = (lookahead_frames > 0u) ? d_exp(-3.0 / (double)lookahead_frames) : 0.0;
    lim->gain_envelope = 1.0;

    if (lookahead_frames > 0u) {
        size_t delay_total = 0u;
        if (!checked_mul_size(ch, lookahead_frames, &delay_total)) {
            zero_bytes_volatile(lim, sizeof(daw_mix_safety_limiter_t));
            free(lim);
            return DAW_MIX_ERR_CHECKED_OVERFLOW;
        }
        lim->delay_lines = (double *)checked_calloc(delay_total, sizeof(double));
        if (lim->delay_lines == NULL) {
            zero_bytes_volatile(lim, sizeof(daw_mix_safety_limiter_t));
            free(lim);
            return DAW_MIX_ERR_ALLOC;
        }
        if (!checked_add_size(lookahead_frames, 1u, &lim->gw_cap)) {
            zero_bytes_volatile(lim->delay_lines, delay_total * sizeof(double));
            free(lim->delay_lines);
            zero_bytes_volatile(lim, sizeof(daw_mix_safety_limiter_t));
            free(lim);
            return DAW_MIX_ERR_CHECKED_OVERFLOW;
        }
        lim->gain_window = (gain_window_entry_t *)checked_calloc(
            lim->gw_cap, sizeof(gain_window_entry_t));
        if (lim->gain_window == NULL) {
            zero_bytes_volatile(lim->delay_lines, delay_total * sizeof(double));
            free(lim->delay_lines);
            zero_bytes_volatile(lim, sizeof(daw_mix_safety_limiter_t));
            free(lim);
            return DAW_MIX_ERR_ALLOC;
        }
    }

    *out = lim;
    return DAW_MIX_OK;
}

static daw_mix_error_t safety_limiter_clone(const daw_mix_safety_limiter_t *src,
                                            daw_mix_safety_limiter_t **out) {
    daw_mix_safety_limiter_t *dst;
    size_t delay_total = 0u;
    *out = NULL;
    dst = (daw_mix_safety_limiter_t *)checked_calloc(1u, sizeof(daw_mix_safety_limiter_t));
    if (dst == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    *dst = *src;
    dst->delay_lines = NULL;
    dst->gain_window = NULL;

    if (src->lookahead_frames > 0u) {
        if (!checked_mul_size(src->channels, src->lookahead_frames, &delay_total)) {
            zero_bytes_volatile(dst, sizeof(daw_mix_safety_limiter_t));
            free(dst);
            return DAW_MIX_ERR_CHECKED_OVERFLOW;
        }
        dst->delay_lines = (double *)checked_calloc(delay_total, sizeof(double));
        dst->gain_window = (gain_window_entry_t *)checked_calloc(
            src->gw_cap, sizeof(gain_window_entry_t));
        if (dst->delay_lines == NULL || dst->gain_window == NULL) {
            daw_mix_safety_limiter_destroy(&dst);
            return DAW_MIX_ERR_ALLOC;
        }
        memcpy(dst->delay_lines, src->delay_lines, delay_total * sizeof(double));
        memcpy(dst->gain_window, src->gain_window, src->gw_cap * sizeof(gain_window_entry_t));
    }
    *out = dst;
    return DAW_MIX_OK;
}

void daw_mix_safety_limiter_destroy(daw_mix_safety_limiter_t **limiter) {
    if (limiter == NULL || *limiter == NULL) {
        return;
    }
    if ((*limiter)->delay_lines != NULL) {
        size_t delay_total = (*limiter)->channels * (*limiter)->lookahead_frames;
        zero_bytes_volatile((*limiter)->delay_lines, delay_total * sizeof(double));
        free((*limiter)->delay_lines);
    }
    if ((*limiter)->gain_window != NULL) {
        zero_bytes_volatile((*limiter)->gain_window,
                            (*limiter)->gw_cap * sizeof(gain_window_entry_t));
        free((*limiter)->gain_window);
    }
    zero_bytes_volatile(*limiter, sizeof(daw_mix_safety_limiter_t));
    free(*limiter);
    *limiter = NULL;
}

size_t daw_mix_safety_limiter_channels(const daw_mix_safety_limiter_t *limiter) {
    return limiter == NULL ? 0u : limiter->channels;
}

double daw_mix_safety_limiter_sample_rate_hz(const daw_mix_safety_limiter_t *limiter) {
    return limiter == NULL ? 0.0 : limiter->sample_rate_hz;
}

double daw_mix_safety_limiter_ceiling_linear(const daw_mix_safety_limiter_t *limiter) {
    return limiter == NULL ? 0.0 : limiter->ceiling_linear;
}

size_t daw_mix_safety_limiter_lookahead_frames(const daw_mix_safety_limiter_t *limiter) {
    return limiter == NULL ? 0u : limiter->lookahead_frames;
}

daw_mix_error_t daw_mix_safety_limiter_reset(daw_mix_safety_limiter_t *limiter) {
    size_t i;
    size_t delay_total;
    if (limiter == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (limiter->delay_lines != NULL) {
        delay_total = limiter->channels * limiter->lookahead_frames;
        for (i = 0u; i < delay_total; ++i) {
            limiter->delay_lines[i] = 0.0;
        }
    }
    limiter->delay_pos = 0u;
    for (i = 0u; i < DAW_MIX_MAX_CHANNELS; ++i) {
        limiter->tp_hist[i][0] = 0.0;
        limiter->tp_hist[i][1] = 0.0;
        limiter->tp_hist[i][2] = 0.0;
        limiter->out_tp_hist[i][0] = 0.0;
        limiter->out_tp_hist[i][1] = 0.0;
        limiter->out_tp_hist[i][2] = 0.0;
    }
    limiter->gw_head = 0u;
    limiter->gw_len = 0u;
    limiter->sample_counter = 0u;
    limiter->gain_envelope = 1.0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_safety_limiter_process_block(daw_mix_safety_limiter_t *limiter,
                                                     daw_mix_audio_block_t *block,
                                                     daw_mix_limiter_telemetry_t *out_telemetry) {
    size_t i;
    size_t f;
    size_t ch;
    size_t channels;
    size_t frames;
    double input_true_peak = 0.0;
    double output_peak = 0.0;
    double min_gain_applied = 1.0;
    size_t clamped_samples = 0u;

    if (limiter == NULL || block == NULL || out_telemetry == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (block->channels != limiter->channels) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (d_abs(block->sample_rate_hz - limiter->sample_rate_hz) > DBL_EPSILON) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    for (i = 0u; i < block->sample_count; ++i) {
        if (!d_isfinite(block->samples[i])) {
            return DAW_MIX_ERR_NON_FINITE_INPUT;
        }
    }

    channels = limiter->channels;
    frames = block->frames;

    for (f = 0u; f < frames; ++f) {
        double frame_tp = 0.0;
        double req_gain;
        double target_gain;
        double out_samples[DAW_MIX_MAX_CHANNELS];
        double g_frame;
        double ceiling = limiter->ceiling_linear;
        int was_clamped;

        for (ch = 0u; ch < channels; ++ch) {
            double s = flush_denormal_unchecked(block->samples[ch * frames + f]);
            double abs_s = d_abs(s);
            double h0 = limiter->tp_hist[ch][0];
            double h1 = limiter->tp_hist[ch][1];
            double h2 = limiter->tp_hist[ch][2];
            if (abs_s > frame_tp) {
                frame_tp = abs_s;
            }
            frame_tp = d_max(frame_tp, eval_polyphase_window(h0, h1, h2, s));
            frame_tp = d_max(frame_tp, eval_polyphase_window(h1, h2, s, 0.0));
            if (f == 1u) {
                frame_tp = d_max(frame_tp, eval_polyphase_window(0.0, h2, s, 0.0));
            } else if (f == 2u) {
                frame_tp = d_max(frame_tp, eval_polyphase_window(0.0, h1, h2, s));
            }
            limiter->tp_hist[ch][0] = h1;
            limiter->tp_hist[ch][1] = h2;
            limiter->tp_hist[ch][2] = s;
        }

        if (frame_tp > input_true_peak) {
            input_true_peak = frame_tp;
        }

        req_gain = (frame_tp > ceiling) ? d_clamp(ceiling / frame_tp, 0.0, 1.0) : 1.0;

        if (limiter->lookahead_frames > 0u) {
            uint64_t idx = limiter->sample_counter;
            uint64_t la = (uint64_t)limiter->lookahead_frames;
            uint64_t window_start = (idx > la) ? (idx - la) : 0u;
            size_t tail_pos;

            while (limiter->gw_len > 0u) {
                size_t back_slot = (limiter->gw_head + limiter->gw_len - 1u) % limiter->gw_cap;
                if (limiter->gain_window[back_slot].gain >= req_gain) {
                    limiter->gw_len -= 1u;
                } else {
                    break;
                }
            }
            tail_pos = (limiter->gw_head + limiter->gw_len) % limiter->gw_cap;
            limiter->gain_window[tail_pos].idx = idx;
            limiter->gain_window[tail_pos].gain = req_gain;
            limiter->gw_len += 1u;

            while (limiter->gw_len > 0u) {
                if (limiter->gain_window[limiter->gw_head].idx < window_start) {
                    limiter->gw_head = (limiter->gw_head + 1u) % limiter->gw_cap;
                    limiter->gw_len -= 1u;
                } else {
                    break;
                }
            }
            target_gain = (limiter->gw_len > 0u) ? limiter->gain_window[limiter->gw_head].gain : 1.0;
        } else {
            target_gain = req_gain;
        }

        if (target_gain < limiter->gain_envelope) {
            if (limiter->lookahead_frames == 0u) {
                limiter->gain_envelope = target_gain;
            } else {
                limiter->gain_envelope =
                    target_gain + limiter->attack_coeff * (limiter->gain_envelope - target_gain);
            }
        } else {
            limiter->gain_envelope = 1.0 - limiter->release_coeff * (1.0 - limiter->gain_envelope);
        }
        limiter->gain_envelope = d_clamp(limiter->gain_envelope, 0.0, 1.0);

        for (ch = 0u; ch < channels; ++ch) {
            double in_s = flush_denormal_unchecked(block->samples[ch * frames + f]);
            if (limiter->lookahead_frames > 0u) {
                double *line = &limiter->delay_lines[ch * limiter->lookahead_frames];
                out_samples[ch] = line[limiter->delay_pos];
                line[limiter->delay_pos] = in_s;
            } else {
                out_samples[ch] = in_s;
            }
        }

        g_frame = limiter->gain_envelope;
        for (ch = 0u; ch < channels; ++ch) {
            double u = out_samples[ch];
            double abs_u = d_abs(u);
            if (abs_u > 0.0) {
                double h0 = limiter->out_tp_hist[ch][0];
                double h1 = limiter->out_tp_hist[ch][1];
                double h2 = limiter->out_tp_hist[ch][2];
                size_t p;
                g_frame = d_min(g_frame, d_clamp(ceiling / abs_u, 0.0, 1.0));
                for (p = 0u; p < 3u; ++p) {
                    const double *c = TRUE_PEAK_PHASES[p];
                    g_frame = d_min(g_frame, constrain_true_peak_gain(
                        c[0] * h0 + c[1] * h1 + c[2] * h2, c[3] * u, ceiling));
                    g_frame = d_min(g_frame, constrain_true_peak_gain(
                        c[0] * h1 + c[1] * h2, c[2] * u, ceiling));
                    g_frame = d_min(g_frame, constrain_true_peak_gain(
                        c[0] * h2, c[1] * u, ceiling));
                    if (f == 1u) {
                        g_frame = d_min(g_frame, constrain_true_peak_gain(
                            c[1] * h2, c[2] * u, ceiling));
                    } else if (f == 2u) {
                        g_frame = d_min(g_frame, constrain_true_peak_gain(
                            c[1] * h1 + c[2] * h2, c[3] * u, ceiling));
                    }
                }
            }
        }
        g_frame = d_clamp(g_frame, 0.0, 1.0);
        if (g_frame < min_gain_applied) {
            min_gain_applied = g_frame;
        }
        was_clamped = (g_frame < limiter->gain_envelope) ? 1 : 0;

        for (ch = 0u; ch < channels; ++ch) {
            double scaled;
            double clean;
            double a;
            if (was_clamped) {
                clamped_samples += 1u;
            }
            scaled = d_clamp(out_samples[ch] * g_frame, -ceiling, ceiling);
            clean = flush_denormal_unchecked(scaled);
            block->samples[ch * frames + f] = clean;
            limiter->out_tp_hist[ch][0] = limiter->out_tp_hist[ch][1];
            limiter->out_tp_hist[ch][1] = limiter->out_tp_hist[ch][2];
            limiter->out_tp_hist[ch][2] = clean;
            a = d_abs(clean);
            if (a > output_peak) {
                output_peak = a;
            }
        }

        if (limiter->lookahead_frames > 0u) {
            limiter->delay_pos = (limiter->delay_pos + 1u) % limiter->lookahead_frames;
        }
        if (limiter->sample_counter < UINT64_MAX) {
            limiter->sample_counter += 1u;
        }
    }

    out_telemetry->input_true_peak = flush_denormal_unchecked(input_true_peak);
    out_telemetry->output_peak = flush_denormal_unchecked(output_peak);
    out_telemetry->min_gain_applied = flush_denormal_unchecked(min_gain_applied);
    out_telemetry->clamped_samples = clamped_samples;
    return DAW_MIX_OK;
}

/* ================================================================== */
/* Sample-Accurate AutomationLane Implementation                      */
/* ================================================================== */

struct daw_mix_automation_lane {
    double default_value;
    daw_mix_automation_point_t *points;
    size_t point_count;
    size_t point_cap;
};

static daw_mix_error_t validate_timestamp(double t, double *out) {
    if (!d_isfinite(t)) {
        return DAW_MIX_ERR_NON_FINITE_INPUT;
    }
    if (t < 0.0 || t > DAW_MIX_MAX_AUTOMATION_SECONDS) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(t);
    return DAW_MIX_OK;
}

static daw_mix_error_t validate_automation_point(const daw_mix_automation_point_t *in,
                                                 daw_mix_automation_point_t *out) {
    double t = 0.0;
    double v = 0.0;
    daw_mix_error_t err;
    if (in == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!is_valid_curve(in->curve)) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    err = validate_timestamp(in->time_seconds, &t);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_finite(in->value, &v);
    if (err != DAW_MIX_OK) {
        return err;
    }
    out->time_seconds = t;
    out->value = v;
    out->curve = in->curve;
    return DAW_MIX_OK;
}

static daw_mix_error_t interpolate_segment(double v0,
                                           double v1,
                                           double u,
                                           daw_mix_automation_curve_t curve,
                                           double *out) {
    double s;
    double diff;
    double raw;
    if (v0 == v1) {
        *out = flush_denormal_unchecked(v0);
        return DAW_MIX_OK;
    }
    switch (curve) {
        case DAW_MIX_CURVE_STEP:
            s = (u >= 1.0) ? 1.0 : 0.0;
            break;
        case DAW_MIX_CURVE_LINEAR:
            s = u;
            break;
        case DAW_MIX_CURVE_EXPONENTIAL: {
            double denom = d_expm1(DM_EXP_CURVE_K);
            s = d_clamp(d_expm1(DM_EXP_CURVE_K * u) / denom, 0.0, 1.0);
            break;
        }
        default:
            return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    if (s == 0.0) {
        *out = flush_denormal_unchecked(v0);
        return DAW_MIX_OK;
    }
    if (s == 1.0) {
        *out = flush_denormal_unchecked(v1);
        return DAW_MIX_OK;
    }
    diff = v1 - v0;
    if (d_isfinite(diff)) {
        raw = v0 + diff * s;
    } else {
        raw = (1.0 - s) * v0 + s * v1;
    }
    if (!d_isfinite(raw)) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(raw);
    return DAW_MIX_OK;
}

static daw_mix_error_t lane_eval_unbounded_upper(const daw_mix_automation_lane_t *lane,
                                                 double t,
                                                 double *out) {
    size_t lo;
    size_t hi;
    size_t idx;
    const daw_mix_automation_point_t *p0;
    const daw_mix_automation_point_t *p1;
    double dt;
    double u;
    if (!d_isfinite(t) || t < 0.0) {
        return DAW_MIX_ERR_NON_FINITE_OUTPUT;
    }
    if (lane->point_count == 0u) {
        *out = lane->default_value;
        return DAW_MIX_OK;
    }
    if (t < lane->points[0].time_seconds) {
        *out = lane->points[0].value;
        return DAW_MIX_OK;
    }
    if (t >= lane->points[lane->point_count - 1u].time_seconds) {
        *out = lane->points[lane->point_count - 1u].value;
        return DAW_MIX_OK;
    }
    /* Binary search for first point strictly after t (partition_point). */
    lo = 0u;
    hi = lane->point_count;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2u;
        if (lane->points[mid].time_seconds <= t) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    idx = lo;
    p0 = &lane->points[idx - 1u];
    p1 = &lane->points[idx];
    dt = p1->time_seconds - p0->time_seconds;
    if (dt <= 0.0 || !d_isfinite(dt)) {
        *out = p0->value;
        return DAW_MIX_OK;
    }
    u = d_clamp((t - p0->time_seconds) / dt, 0.0, 1.0);
    return interpolate_segment(p0->value, p1->value, u, p0->curve, out);
}

daw_mix_error_t daw_mix_automation_lane_create(double default_value,
                                               daw_mix_automation_lane_t **out) {
    double def = 0.0;
    daw_mix_error_t err;
    daw_mix_automation_lane_t *lane;
    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = daw_mix_validate_finite(default_value, &def);
    if (err != DAW_MIX_OK) {
        return err;
    }
    lane = (daw_mix_automation_lane_t *)checked_calloc(1u, sizeof(daw_mix_automation_lane_t));
    if (lane == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    lane->default_value = def;
    lane->points = NULL;
    lane->point_count = 0u;
    lane->point_cap = 0u;
    *out = lane;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_automation_lane_from_points(double default_value,
                                                    const daw_mix_automation_point_t *points,
                                                    size_t point_count,
                                                    daw_mix_automation_lane_t **out) {
    double def = 0.0;
    daw_mix_error_t err;
    daw_mix_automation_lane_t *lane;
    size_t i;
    double prev_t = 0.0;
    int has_prev = 0;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = daw_mix_validate_finite(default_value, &def);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (point_count > DAW_MIX_MAX_AUTOMATION_POINTS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    if (point_count > 0u && points == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }

    for (i = 0u; i < point_count; ++i) {
        daw_mix_automation_point_t cp;
        err = validate_automation_point(&points[i], &cp);
        if (err != DAW_MIX_OK) {
            return err;
        }
        if (has_prev && cp.time_seconds < prev_t) {
            return DAW_MIX_ERR_NON_MONOTONIC_TIME;
        }
        prev_t = cp.time_seconds;
        has_prev = 1;
    }

    lane = (daw_mix_automation_lane_t *)checked_calloc(1u, sizeof(daw_mix_automation_lane_t));
    if (lane == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    lane->default_value = def;
    if (point_count > 0u) {
        lane->points = (daw_mix_automation_point_t *)checked_calloc(
            point_count, sizeof(daw_mix_automation_point_t));
        if (lane->points == NULL) {
            zero_bytes_volatile(lane, sizeof(daw_mix_automation_lane_t));
            free(lane);
            return DAW_MIX_ERR_ALLOC;
        }
        for (i = 0u; i < point_count; ++i) {
            (void)validate_automation_point(&points[i], &lane->points[i]);
        }
        lane->point_count = point_count;
        lane->point_cap = point_count;
    }
    *out = lane;
    return DAW_MIX_OK;
}

void daw_mix_automation_lane_destroy(daw_mix_automation_lane_t **lane) {
    if (lane == NULL || *lane == NULL) {
        return;
    }
    if ((*lane)->points != NULL) {
        zero_bytes_volatile((*lane)->points,
                            (*lane)->point_cap * sizeof(daw_mix_automation_point_t));
        free((*lane)->points);
    }
    zero_bytes_volatile(*lane, sizeof(daw_mix_automation_lane_t));
    free(*lane);
    *lane = NULL;
}

double daw_mix_automation_lane_default_value(const daw_mix_automation_lane_t *lane) {
    return lane == NULL ? 0.0 : lane->default_value;
}

size_t daw_mix_automation_lane_point_count(const daw_mix_automation_lane_t *lane) {
    return lane == NULL ? 0u : lane->point_count;
}

daw_mix_error_t daw_mix_automation_lane_get_point(const daw_mix_automation_lane_t *lane,
                                                  size_t index,
                                                  daw_mix_automation_point_t *out) {
    if (lane == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (index >= lane->point_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = lane->points[index];
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_automation_lane_add_point(daw_mix_automation_lane_t *lane,
                                                  const daw_mix_automation_point_t *point) {
    daw_mix_automation_point_t cp;
    daw_mix_error_t err;
    if (lane == NULL || point == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (lane->point_count >= DAW_MIX_MAX_AUTOMATION_POINTS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    err = validate_automation_point(point, &cp);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (lane->point_count > 0u && cp.time_seconds < lane->points[lane->point_count - 1u].time_seconds) {
        return DAW_MIX_ERR_NON_MONOTONIC_TIME;
    }
    if (lane->point_count == lane->point_cap) {
        size_t new_cap = (lane->point_cap == 0u) ? 8u : (lane->point_cap * 2u);
        daw_mix_automation_point_t *grown;
        if (new_cap > DAW_MIX_MAX_AUTOMATION_POINTS) {
            new_cap = DAW_MIX_MAX_AUTOMATION_POINTS;
        }
        grown = (daw_mix_automation_point_t *)checked_calloc(
            new_cap, sizeof(daw_mix_automation_point_t));
        if (grown == NULL) {
            return DAW_MIX_ERR_ALLOC;
        }
        if (lane->points != NULL && lane->point_count > 0u) {
            memcpy(grown, lane->points, lane->point_count * sizeof(daw_mix_automation_point_t));
            zero_bytes_volatile(lane->points, lane->point_cap * sizeof(daw_mix_automation_point_t));
            free(lane->points);
        }
        lane->points = grown;
        lane->point_cap = new_cap;
    }
    lane->points[lane->point_count] = cp;
    lane->point_count += 1u;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_automation_lane_value_at_time(const daw_mix_automation_lane_t *lane,
                                                      double time_seconds,
                                                      double *out) {
    double t = 0.0;
    daw_mix_error_t err;
    if (lane == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = validate_timestamp(time_seconds, &t);
    if (err != DAW_MIX_OK) {
        return err;
    }
    return lane_eval_unbounded_upper(lane, t, out);
}

daw_mix_error_t daw_mix_automation_lane_render_block(const daw_mix_automation_lane_t *lane,
                                                     double start_time_seconds,
                                                     double sample_rate_hz,
                                                     double *out,
                                                     size_t frame_count) {
    double t0 = 0.0;
    double sr = 0.0;
    size_t frames = 0u;
    double *rendered;
    size_t i;
    daw_mix_error_t err;

    if (lane == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    err = daw_mix_validate_frames(frame_count, &frames);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (lane->points != NULL &&
        slices_overlap(lane->points, lane->point_cap * sizeof(daw_mix_automation_point_t),
                       out, frames * sizeof(double))) {
        return DAW_MIX_ERR_ALIASING;
    }
    err = validate_timestamp(start_time_seconds, &t0);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }

    rendered = (double *)checked_calloc(frames, sizeof(double));
    if (rendered == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        double t = t0 + (double)i / sr;
        err = lane_eval_unbounded_upper(lane, t, &rendered[i]);
        if (err != DAW_MIX_OK) {
            zero_bytes_volatile(rendered, frames * sizeof(double));
            free(rendered);
            return err;
        }
    }
    memcpy(out, rendered, frames * sizeof(double));
    zero_bytes_volatile(rendered, frames * sizeof(double));
    free(rendered);
    return DAW_MIX_OK;
}

/* ================================================================== */
/* StudioMixer & Acyclic Bus Routing Graph Implementation             */
/* ================================================================== */

typedef struct {
    double gain_linear;
    int mute;
    int polarity_invert;
    double pan;
    int has_parent;
    size_t parent_bus;
    daw_mix_aux_send_t *sends;
    size_t send_count;
    size_t send_cap;
    daw_mix_safety_limiter_t *limiter;
} daw_mix_bus_t;

struct daw_mix_studio_mixer {
    size_t channels;
    size_t frames;
    double sample_rate_hz;
    size_t bus_count;
    daw_mix_bus_t buses[DAW_MIX_MAX_BUSES];
    daw_mix_channel_strip_t *strips[DAW_MIX_MAX_STRIPS];
    size_t strip_count;
    size_t topo_order[DAW_MIX_MAX_BUSES];
    /* Pre-allocated heap scratch for Kahn topological sort and processing. */
    daw_mix_audio_block_t *bus_blocks[DAW_MIX_MAX_BUSES];
    daw_mix_audio_block_t *scratch;
    size_t kahn_in_deg[DAW_MIX_MAX_BUSES];
    size_t kahn_queue[DAW_MIX_MAX_BUSES];
    size_t kahn_order[DAW_MIX_MAX_BUSES];
    size_t kahn_out_counts[DAW_MIX_MAX_BUSES];
    size_t kahn_out_offsets[DAW_MIX_MAX_BUSES];
    size_t kahn_edges[DAW_MIX_MAX_BUSES + DAW_MIX_MAX_SENDS + 1u];
};

static daw_mix_error_t bus_balance_gains(double pan, double *left_out, double *right_out) {
    double p = 0.0;
    double s = 0.0;
    double c = 0.0;
    daw_mix_error_t err = daw_mix_validate_pan(pan, &p);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (p == 0.0) {
        *left_out = 1.0;
        *right_out = 1.0;
        return DAW_MIX_OK;
    }
    if (p == -1.0) {
        *left_out = 1.0;
        *right_out = 0.0;
        return DAW_MIX_OK;
    }
    if (p == 1.0) {
        *left_out = 0.0;
        *right_out = 1.0;
        return DAW_MIX_OK;
    }
    if (p < 0.0) {
        d_sincos((p + 1.0) * DM_HALF_PI, &s, &c);
        *left_out = 1.0;
        *right_out = flush_denormal_unchecked(d_clamp(s, 0.0, 1.0));
    } else {
        d_sincos(p * DM_HALF_PI, &s, &c);
        *left_out = flush_denormal_unchecked(d_clamp(c, 0.0, 1.0));
        *right_out = 1.0;
    }
    return DAW_MIX_OK;
}

static daw_mix_error_t apply_bus_stage(const daw_mix_bus_t *bus,
                                       const daw_mix_audio_block_t *input,
                                       daw_mix_audio_block_t *output) {
    double left_gain = 1.0;
    double right_gain = 1.0;
    double polarity;
    double ch_gains[DAW_MIX_MAX_CHANNELS];
    size_t ch;
    size_t f;
    daw_mix_error_t err;

    if (bus->mute || bus->gain_linear == 0.0) {
        return daw_mix_audio_block_clear(output);
    }
    err = bus_balance_gains(bus->pan, &left_gain, &right_gain);
    if (err != DAW_MIX_OK) {
        return err;
    }
    polarity = bus->polarity_invert ? -1.0 : 1.0;
    for (ch = 0u; ch < input->channels; ++ch) {
        double pan_mul = (bus->pan == 0.0)
                             ? 1.0
                             : daw_mix_channel_pan_gain(left_gain, right_gain, ch, input->channels);
        double g = polarity * bus->gain_linear * pan_mul;
        if (!d_isfinite(g)) {
            return DAW_MIX_ERR_NON_FINITE_OUTPUT;
        }
        ch_gains[ch] = g;
    }
    for (ch = 0u; ch < input->channels; ++ch) {
        const double *src = &input->samples[ch * input->frames];
        double g = ch_gains[ch];
        for (f = 0u; f < input->frames; ++f) {
            if (!d_isfinite(src[f] * g)) {
                return DAW_MIX_ERR_NON_FINITE_OUTPUT;
            }
        }
    }
    for (ch = 0u; ch < input->channels; ++ch) {
        const double *src = &input->samples[ch * input->frames];
        double *dst = &output->samples[ch * output->frames];
        double g = ch_gains[ch];
        for (f = 0u; f < input->frames; ++f) {
            dst[f] = flush_denormal_unchecked(src[f] * g);
        }
    }
    return DAW_MIX_OK;
}

static int mixer_kahn_toposort(daw_mix_studio_mixer_t *m,
                               size_t mod_bus,
                               int override_parent,
                               int new_has_parent,
                               size_t new_parent,
                               int has_extra_send,
                               size_t extra_send_src,
                               size_t extra_send_dst) {
    size_t n = m->bus_count;
    size_t i;
    size_t j;
    size_t cursor = 0u;
    size_t head = 0u;
    size_t tail = 0u;
    size_t ord_len = 0u;

    for (i = 0u; i < n; ++i) {
        m->kahn_in_deg[i] = 0u;
        m->kahn_out_counts[i] = 0u;
    }

    for (i = 0u; i < n; ++i) {
        int hp = (override_parent && i == mod_bus) ? new_has_parent : m->buses[i].has_parent;
        size_t p = (override_parent && i == mod_bus) ? new_parent : m->buses[i].parent_bus;
        if (hp) {
            if (p >= n || p == i) {
                return 0;
            }
            m->kahn_out_counts[i] += 1u;
            m->kahn_in_deg[p] += 1u;
        }
        for (j = 0u; j < m->buses[i].send_count; ++j) {
            size_t dst = m->buses[i].sends[j].bus_index;
            if (dst >= n || dst == i) {
                return 0;
            }
            m->kahn_out_counts[i] += 1u;
            m->kahn_in_deg[dst] += 1u;
        }
        if (has_extra_send && i == extra_send_src) {
            if (extra_send_dst >= n || extra_send_dst == i) {
                return 0;
            }
            m->kahn_out_counts[i] += 1u;
            m->kahn_in_deg[extra_send_dst] += 1u;
        }
    }

    for (i = 0u; i < n; ++i) {
        m->kahn_out_offsets[i] = cursor;
        cursor += m->kahn_out_counts[i];
        m->kahn_out_counts[i] = 0u;
    }

    for (i = 0u; i < n; ++i) {
        int hp = (override_parent && i == mod_bus) ? new_has_parent : m->buses[i].has_parent;
        size_t p = (override_parent && i == mod_bus) ? new_parent : m->buses[i].parent_bus;
        if (hp) {
            size_t pos = m->kahn_out_offsets[i] + m->kahn_out_counts[i];
            m->kahn_edges[pos] = p;
            m->kahn_out_counts[i] += 1u;
        }
        for (j = 0u; j < m->buses[i].send_count; ++j) {
            size_t dst = m->buses[i].sends[j].bus_index;
            size_t pos = m->kahn_out_offsets[i] + m->kahn_out_counts[i];
            m->kahn_edges[pos] = dst;
            m->kahn_out_counts[i] += 1u;
        }
        if (has_extra_send && i == extra_send_src) {
            size_t pos = m->kahn_out_offsets[i] + m->kahn_out_counts[i];
            m->kahn_edges[pos] = extra_send_dst;
            m->kahn_out_counts[i] += 1u;
        }
    }

    for (i = 0u; i < n; ++i) {
        if (m->kahn_in_deg[i] == 0u) {
            m->kahn_queue[tail++] = i;
        }
    }

    while (head < tail) {
        size_t u = m->kahn_queue[head++];
        size_t start = m->kahn_out_offsets[u];
        size_t cnt = m->kahn_out_counts[u];
        m->kahn_order[ord_len++] = u;
        for (j = 0u; j < cnt; ++j) {
            size_t v = m->kahn_edges[start + j];
            m->kahn_in_deg[v] -= 1u;
            if (m->kahn_in_deg[v] == 0u) {
                m->kahn_queue[tail++] = v;
            }
        }
    }

    return ord_len == n;
}

static daw_mix_error_t mixer_validate_block_geometry(const daw_mix_studio_mixer_t *m,
                                                     const daw_mix_audio_block_t *blk) {
    if (blk->channels != m->channels || blk->frames != m->frames) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (d_abs(blk->sample_rate_hz - m->sample_rate_hz) > DBL_EPSILON) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_create(size_t channels,
                                            size_t frames,
                                            double sample_rate_hz,
                                            size_t bus_count,
                                            daw_mix_studio_mixer_t **out) {
    size_t total = 0u;
    double sr = 0.0;
    size_t i;
    daw_mix_error_t err;
    daw_mix_studio_mixer_t *m;

    if (out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_mix_checked_sample_count(channels, frames, &total);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = daw_mix_validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (bus_count == 0u) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    if (bus_count > DAW_MIX_MAX_BUSES) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }

    m = (daw_mix_studio_mixer_t *)checked_calloc(1u, sizeof(daw_mix_studio_mixer_t));
    if (m == NULL) {
        return DAW_MIX_ERR_ALLOC;
    }
    m->channels = channels;
    m->frames = frames;
    m->sample_rate_hz = sr;
    m->bus_count = bus_count;

    for (i = 0u; i < bus_count; ++i) {
        m->buses[i].gain_linear = 1.0;
        m->buses[i].has_parent = (i == 0u) ? 0 : 1;
        m->buses[i].parent_bus = 0u;
        err = daw_mix_audio_block_create(channels, frames, sr, &m->bus_blocks[i]);
        if (err != DAW_MIX_OK) {
            daw_mix_studio_mixer_destroy(&m);
            return err;
        }
    }
    err = daw_mix_audio_block_create(channels, frames, sr, &m->scratch);
    if (err != DAW_MIX_OK) {
        daw_mix_studio_mixer_destroy(&m);
        return err;
    }

    if (!mixer_kahn_toposort(m, 0u, 0, 0, 0u, 0, 0u, 0u)) {
        daw_mix_studio_mixer_destroy(&m);
        return DAW_MIX_ERR_CYCLE_DETECTED;
    }
    memcpy(m->topo_order, m->kahn_order, bus_count * sizeof(size_t));

    *out = m;
    return DAW_MIX_OK;
}

void daw_mix_studio_mixer_destroy(daw_mix_studio_mixer_t **mixer) {
    size_t i;
    if (mixer == NULL || *mixer == NULL) {
        return;
    }
    for (i = 0u; i < (*mixer)->bus_count; ++i) {
        if ((*mixer)->buses[i].sends != NULL) {
            zero_bytes_volatile((*mixer)->buses[i].sends,
                                (*mixer)->buses[i].send_cap * sizeof(daw_mix_aux_send_t));
            free((*mixer)->buses[i].sends);
        }
        daw_mix_safety_limiter_destroy(&(*mixer)->buses[i].limiter);
        daw_mix_audio_block_destroy(&(*mixer)->bus_blocks[i]);
    }
    for (i = 0u; i < (*mixer)->strip_count; ++i) {
        daw_mix_channel_strip_destroy(&(*mixer)->strips[i]);
    }
    daw_mix_audio_block_destroy(&(*mixer)->scratch);
    zero_bytes_volatile(*mixer, sizeof(daw_mix_studio_mixer_t));
    free(*mixer);
    *mixer = NULL;
}

size_t daw_mix_studio_mixer_channels(const daw_mix_studio_mixer_t *mixer) {
    return mixer == NULL ? 0u : mixer->channels;
}

size_t daw_mix_studio_mixer_frames(const daw_mix_studio_mixer_t *mixer) {
    return mixer == NULL ? 0u : mixer->frames;
}

double daw_mix_studio_mixer_sample_rate_hz(const daw_mix_studio_mixer_t *mixer) {
    return mixer == NULL ? 0.0 : mixer->sample_rate_hz;
}

size_t daw_mix_studio_mixer_bus_count(const daw_mix_studio_mixer_t *mixer) {
    return mixer == NULL ? 0u : mixer->bus_count;
}

size_t daw_mix_studio_mixer_strip_count(const daw_mix_studio_mixer_t *mixer) {
    return mixer == NULL ? 0u : mixer->strip_count;
}

size_t daw_mix_studio_mixer_total_sends(const daw_mix_studio_mixer_t *mixer) {
    size_t total = 0u;
    size_t i;
    if (mixer == NULL) {
        return 0u;
    }
    for (i = 0u; i < mixer->strip_count; ++i) {
        total += mixer->strips[i]->send_count;
    }
    for (i = 0u; i < mixer->bus_count; ++i) {
        total += mixer->buses[i].send_count;
    }
    return total;
}

daw_mix_error_t daw_mix_studio_mixer_get_topo_order(const daw_mix_studio_mixer_t *mixer,
                                                    size_t *out_order,
                                                    size_t capacity,
                                                    size_t *out_count) {
    if (mixer == NULL || out_order == NULL || out_count == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (capacity < mixer->bus_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    memcpy(out_order, mixer->topo_order, mixer->bus_count * sizeof(size_t));
    *out_count = mixer->bus_count;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_add_strip(daw_mix_studio_mixer_t *mixer,
                                               const daw_mix_channel_strip_t *strip,
                                               size_t *out_idx) {
    size_t i;
    size_t new_total_sends = 0u;
    daw_mix_channel_strip_t *copy = NULL;
    daw_mix_error_t err;

    if (mixer == NULL || strip == NULL || out_idx == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (mixer->strip_count >= DAW_MIX_MAX_STRIPS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    if (strip->target_bus >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    for (i = 0u; i < strip->send_count; ++i) {
        if (strip->sends[i].bus_index >= mixer->bus_count) {
            return DAW_MIX_ERR_INVALID_ROUTING;
        }
    }
    if (!checked_add_size(daw_mix_studio_mixer_total_sends(mixer),
                          strip->send_count, &new_total_sends)) {
        return DAW_MIX_ERR_CHECKED_OVERFLOW;
    }
    if (new_total_sends > DAW_MIX_MAX_SENDS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }

    err = daw_mix_channel_strip_create(strip->target_bus, &copy);
    if (err != DAW_MIX_OK) {
        return err;
    }
    copy->gain_linear = strip->gain_linear;
    copy->mute = strip->mute;
    copy->solo = strip->solo;
    copy->polarity_invert = strip->polarity_invert;
    copy->pan = strip->pan;
    for (i = 0u; i < strip->send_count; ++i) {
        err = daw_mix_channel_strip_add_send(copy, &strip->sends[i]);
        if (err != DAW_MIX_OK) {
            daw_mix_channel_strip_destroy(&copy);
            return err;
        }
    }
    *out_idx = mixer->strip_count;
    mixer->strips[mixer->strip_count] = copy;
    mixer->strip_count += 1u;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_gain_linear(const daw_mix_studio_mixer_t *mixer,
                                                       size_t strip_idx,
                                                       double *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->gain_linear;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_is_muted(const daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    int *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->mute;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_is_soloed(const daw_mix_studio_mixer_t *mixer,
                                                     size_t strip_idx,
                                                     int *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->solo;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_is_polarity_inverted(const daw_mix_studio_mixer_t *mixer,
                                                                 size_t strip_idx,
                                                                 int *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->polarity_invert;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_pan(const daw_mix_studio_mixer_t *mixer,
                                               size_t strip_idx,
                                               double *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->pan;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_target_bus(const daw_mix_studio_mixer_t *mixer,
                                                      size_t strip_idx,
                                                      size_t *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->target_bus;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_send_count(const daw_mix_studio_mixer_t *mixer,
                                                      size_t strip_idx,
                                                      size_t *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->strips[strip_idx]->send_count;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_strip_get_send(const daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    size_t send_idx,
                                                    daw_mix_aux_send_t *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    return daw_mix_channel_strip_get_send(mixer->strips[strip_idx], send_idx, out);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_gain_linear(daw_mix_studio_mixer_t *mixer,
                                                           size_t strip_idx,
                                                           double gain) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    return daw_mix_channel_strip_set_gain_linear(mixer->strips[strip_idx], gain);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_gain_db(daw_mix_studio_mixer_t *mixer,
                                                       size_t strip_idx,
                                                       double db) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    return daw_mix_channel_strip_set_gain_db(mixer->strips[strip_idx], db);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_mute(daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    int mute) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    return daw_mix_channel_strip_set_mute(mixer->strips[strip_idx], mute);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_polarity_invert(daw_mix_studio_mixer_t *mixer,
                                                               size_t strip_idx,
                                                               int invert) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    return daw_mix_channel_strip_set_polarity_invert(mixer->strips[strip_idx], invert);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_pan(daw_mix_studio_mixer_t *mixer,
                                                   size_t strip_idx,
                                                   double pan) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    return daw_mix_channel_strip_set_pan(mixer->strips[strip_idx], pan);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_target_bus(daw_mix_studio_mixer_t *mixer,
                                                          size_t strip_idx,
                                                          size_t target_bus) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    if (target_bus >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    return daw_mix_channel_strip_set_target_bus(mixer->strips[strip_idx], target_bus);
}

daw_mix_error_t daw_mix_studio_mixer_add_strip_send(daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    const daw_mix_aux_send_t *send) {
    if (mixer == NULL || send == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    if (send->bus_index >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    if (daw_mix_studio_mixer_total_sends(mixer) >= DAW_MIX_MAX_SENDS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    return daw_mix_channel_strip_add_send(mixer->strips[strip_idx], send);
}

daw_mix_error_t daw_mix_studio_mixer_set_strip_solo(daw_mix_studio_mixer_t *mixer,
                                                    size_t strip_idx,
                                                    int solo,
                                                    daw_mix_solo_mode_t mode) {
    size_t i;
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (!is_valid_solo_mode(mode)) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    if (strip_idx >= mixer->strip_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    if (solo && mode == DAW_MIX_SOLO_EXCLUSIVE) {
        for (i = 0u; i < mixer->strip_count; ++i) {
            mixer->strips[i]->solo = 0;
        }
    }
    mixer->strips[strip_idx]->solo = solo ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_gain_linear(const daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     double *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out = mixer->buses[bus_idx].gain_linear;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_is_muted(const daw_mix_studio_mixer_t *mixer,
                                                  size_t bus_idx,
                                                  int *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out = mixer->buses[bus_idx].mute;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_is_polarity_inverted(const daw_mix_studio_mixer_t *mixer,
                                                               size_t bus_idx,
                                                               int *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out = mixer->buses[bus_idx].polarity_invert;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_pan(const daw_mix_studio_mixer_t *mixer,
                                             size_t bus_idx,
                                             double *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out = mixer->buses[bus_idx].pan;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_parent(const daw_mix_studio_mixer_t *mixer,
                                                size_t bus_idx,
                                                int *out_has_parent,
                                                size_t *out_parent_bus) {
    if (mixer == NULL || out_has_parent == NULL || out_parent_bus == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out_has_parent = mixer->buses[bus_idx].has_parent;
    *out_parent_bus = mixer->buses[bus_idx].parent_bus;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_send_count(const daw_mix_studio_mixer_t *mixer,
                                                    size_t bus_idx,
                                                    size_t *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out = mixer->buses[bus_idx].send_count;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_get_send(const daw_mix_studio_mixer_t *mixer,
                                                  size_t bus_idx,
                                                  size_t send_idx,
                                                  daw_mix_aux_send_t *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    if (send_idx >= mixer->buses[bus_idx].send_count) {
        return DAW_MIX_ERR_OUT_OF_RANGE;
    }
    *out = mixer->buses[bus_idx].sends[send_idx];
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_bus_has_limiter(const daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     int *out) {
    if (mixer == NULL || out == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    *out = (mixer->buses[bus_idx].limiter != NULL) ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_gain_linear(daw_mix_studio_mixer_t *mixer,
                                                         size_t bus_idx,
                                                         double gain) {
    double g = 0.0;
    daw_mix_error_t err;
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    err = daw_mix_validate_gain_linear(gain, &g);
    if (err != DAW_MIX_OK) {
        return err;
    }
    mixer->buses[bus_idx].gain_linear = g;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_gain_db(daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     double db) {
    double g = 0.0;
    daw_mix_error_t err;
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    err = daw_mix_db_to_linear(db, &g);
    if (err != DAW_MIX_OK) {
        return err;
    }
    mixer->buses[bus_idx].gain_linear = g;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_mute(daw_mix_studio_mixer_t *mixer,
                                                  size_t bus_idx,
                                                  int mute) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    mixer->buses[bus_idx].mute = mute ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_polarity_invert(daw_mix_studio_mixer_t *mixer,
                                                             size_t bus_idx,
                                                             int invert) {
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    mixer->buses[bus_idx].polarity_invert = invert ? 1 : 0;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_pan(daw_mix_studio_mixer_t *mixer,
                                                 size_t bus_idx,
                                                 double pan) {
    double p = 0.0;
    daw_mix_error_t err;
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    err = daw_mix_validate_pan(pan, &p);
    if (err != DAW_MIX_OK) {
        return err;
    }
    mixer->buses[bus_idx].pan = p;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_limiter(daw_mix_studio_mixer_t *mixer,
                                                     size_t bus_idx,
                                                     const daw_mix_limiter_config_t *config) {
    daw_mix_safety_limiter_t *lim = NULL;
    daw_mix_error_t err;
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    if (config != NULL) {
        err = daw_mix_safety_limiter_create(mixer->channels, mixer->sample_rate_hz, config, &lim);
        if (err != DAW_MIX_OK) {
            return err;
        }
    }
    daw_mix_safety_limiter_destroy(&mixer->buses[bus_idx].limiter);
    mixer->buses[bus_idx].limiter = lim;
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_set_bus_parent(daw_mix_studio_mixer_t *mixer,
                                                    size_t bus_idx,
                                                    int has_parent,
                                                    size_t parent_bus) {
    int hp = has_parent ? 1 : 0;
    if (mixer == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (bus_idx >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    if (hp) {
        if (parent_bus >= mixer->bus_count) {
            return DAW_MIX_ERR_INVALID_ROUTING;
        }
        if (parent_bus == bus_idx) {
            return DAW_MIX_ERR_CYCLE_DETECTED;
        }
    }
    if (!mixer_kahn_toposort(mixer, bus_idx, 1, hp, parent_bus, 0, 0u, 0u)) {
        return DAW_MIX_ERR_CYCLE_DETECTED;
    }
    mixer->buses[bus_idx].has_parent = hp;
    mixer->buses[bus_idx].parent_bus = hp ? parent_bus : 0u;
    memcpy(mixer->topo_order, mixer->kahn_order, mixer->bus_count * sizeof(size_t));
    return DAW_MIX_OK;
}

daw_mix_error_t daw_mix_studio_mixer_add_bus_send(daw_mix_studio_mixer_t *mixer,
                                                  size_t source_bus,
                                                  const daw_mix_aux_send_t *send) {
    daw_mix_aux_send_t clean;
    daw_mix_error_t err;
    if (mixer == NULL || send == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (source_bus >= mixer->bus_count || send->bus_index >= mixer->bus_count) {
        return DAW_MIX_ERR_INVALID_ROUTING;
    }
    if (daw_mix_studio_mixer_total_sends(mixer) >= DAW_MIX_MAX_SENDS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    err = validate_aux_send(send, &clean);
    if (err != DAW_MIX_OK) {
        return err;
    }
    if (source_bus == clean.bus_index) {
        return DAW_MIX_ERR_CYCLE_DETECTED;
    }
    if (!mixer_kahn_toposort(mixer, 0u, 0, 0, 0u, 1, source_bus, clean.bus_index)) {
        return DAW_MIX_ERR_CYCLE_DETECTED;
    }
    err = send_list_push(&mixer->buses[source_bus].sends,
                         &mixer->buses[source_bus].send_count,
                         &mixer->buses[source_bus].send_cap,
                         &clean);
    if (err != DAW_MIX_OK) {
        return err;
    }
    memcpy(mixer->topo_order, mixer->kahn_order, mixer->bus_count * sizeof(size_t));
    return DAW_MIX_OK;
}

static daw_mix_error_t mixer_run_graph(daw_mix_studio_mixer_t *mixer,
                                       const daw_mix_audio_block_t *const *strip_inputs,
                                       size_t strip_input_count) {
    size_t i;
    size_t j;
    size_t k;
    int any_solo = 0;
    daw_mix_safety_limiter_t *cand_limiters[DAW_MIX_MAX_BUSES];
    daw_mix_error_t err = DAW_MIX_OK;

    if (daw_mix_studio_mixer_total_sends(mixer) > DAW_MIX_MAX_SENDS) {
        return DAW_MIX_ERR_LIMIT_EXCEEDED;
    }
    if (strip_input_count != mixer->strip_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (strip_input_count > 0u && strip_inputs == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }

    for (i = 0u; i < strip_input_count; ++i) {
        const daw_mix_audio_block_t *blk = strip_inputs[i];
        if (blk == NULL) {
            return DAW_MIX_ERR_NULL_POINTER;
        }
        err = mixer_validate_block_geometry(mixer, blk);
        if (err != DAW_MIX_OK) {
            return err;
        }
        for (j = 0u; j < blk->sample_count; ++j) {
            if (!d_isfinite(blk->samples[j])) {
                return DAW_MIX_ERR_NON_FINITE_INPUT;
            }
        }
    }

    for (i = 0u; i < mixer->bus_count; ++i) {
        cand_limiters[i] = NULL;
        (void)daw_mix_audio_block_clear(mixer->bus_blocks[i]);
    }

    for (i = 0u; i < mixer->strip_count; ++i) {
        if (mixer->strips[i]->solo) {
            any_solo = 1;
            break;
        }
    }

    /* 1. Render every channel strip into target bus and pre/post aux sends. */
    for (i = 0u; i < mixer->strip_count; ++i) {
        const daw_mix_channel_strip_t *strip = mixer->strips[i];
        const daw_mix_audio_block_t *input = strip_inputs[i];
        int has_pre = 0;

        if (strip->target_bus >= mixer->bus_count) {
            return DAW_MIX_ERR_INVALID_ROUTING;
        }
        for (j = 0u; j < strip->send_count; ++j) {
            if (strip->sends[j].bus_index >= mixer->bus_count) {
                return DAW_MIX_ERR_INVALID_ROUTING;
            }
            if (strip->sends[j].pre_fader) {
                has_pre = 1;
            }
        }

        if (has_pre) {
            double pol = strip->polarity_invert ? -1.0 : 1.0;
            (void)daw_mix_audio_block_clear(mixer->scratch);
            err = daw_mix_audio_block_accumulate_from(mixer->scratch, input, pol);
            if (err != DAW_MIX_OK) {
                return err;
            }
            for (j = 0u; j < strip->send_count; ++j) {
                const daw_mix_aux_send_t *s = &strip->sends[j];
                if (s->pre_fader && s->level_linear > 0.0) {
                    err = daw_mix_audio_block_accumulate_from(
                        mixer->bus_blocks[s->bus_index], mixer->scratch, s->level_linear);
                    if (err != DAW_MIX_OK) {
                        return err;
                    }
                }
            }
        }

        err = daw_mix_channel_strip_process_into(strip, input, any_solo, mixer->scratch);
        if (err != DAW_MIX_OK) {
            return err;
        }
        err = daw_mix_audio_block_accumulate_from(
            mixer->bus_blocks[strip->target_bus], mixer->scratch, 1.0);
        if (err != DAW_MIX_OK) {
            return err;
        }
        for (j = 0u; j < strip->send_count; ++j) {
            const daw_mix_aux_send_t *s = &strip->sends[j];
            if (!s->pre_fader && s->level_linear > 0.0) {
                err = daw_mix_audio_block_accumulate_from(
                    mixer->bus_blocks[s->bus_index], mixer->scratch, s->level_linear);
                if (err != DAW_MIX_OK) {
                    return err;
                }
            }
        }
    }

    /* Clone active bus limiters so errors never commit partial limiter state. */
    for (i = 0u; i < mixer->bus_count; ++i) {
        if (mixer->buses[i].limiter != NULL) {
            err = safety_limiter_clone(mixer->buses[i].limiter, &cand_limiters[i]);
            if (err != DAW_MIX_OK) {
                for (k = 0u; k < i; ++k) {
                    daw_mix_safety_limiter_destroy(&cand_limiters[k]);
                }
                return err;
            }
        }
    }

    /* 2. Evaluate buses iteratively in Kahn topological order. */
    for (k = 0u; k < mixer->bus_count; ++k) {
        size_t u = mixer->topo_order[k];
        const daw_mix_bus_t *bus = &mixer->buses[u];
        int has_pre = 0;

        for (j = 0u; j < bus->send_count; ++j) {
            if (bus->sends[j].pre_fader) {
                has_pre = 1;
                break;
            }
        }
        if (has_pre) {
            double pol = bus->polarity_invert ? -1.0 : 1.0;
            (void)daw_mix_audio_block_clear(mixer->scratch);
            err = daw_mix_audio_block_accumulate_from(mixer->scratch, mixer->bus_blocks[u], pol);
            if (err != DAW_MIX_OK) {
                goto fail_limiters;
            }
            for (j = 0u; j < bus->send_count; ++j) {
                const daw_mix_aux_send_t *s = &bus->sends[j];
                if (s->pre_fader && s->level_linear > 0.0) {
                    err = daw_mix_audio_block_accumulate_from(
                        mixer->bus_blocks[s->bus_index], mixer->scratch, s->level_linear);
                    if (err != DAW_MIX_OK) {
                        goto fail_limiters;
                    }
                }
            }
        }

        err = apply_bus_stage(bus, mixer->bus_blocks[u], mixer->scratch);
        if (err != DAW_MIX_OK) {
            goto fail_limiters;
        }
        if (cand_limiters[u] != NULL) {
            daw_mix_limiter_telemetry_t tel;
            err = daw_mix_safety_limiter_process_block(cand_limiters[u], mixer->scratch, &tel);
            if (err != DAW_MIX_OK) {
                goto fail_limiters;
            }
        }
        err = daw_mix_audio_block_copy_from(mixer->bus_blocks[u], mixer->scratch);
        if (err != DAW_MIX_OK) {
            goto fail_limiters;
        }

        for (j = 0u; j < bus->send_count; ++j) {
            const daw_mix_aux_send_t *s = &bus->sends[j];
            if (!s->pre_fader && s->level_linear > 0.0) {
                err = daw_mix_audio_block_accumulate_from(
                    mixer->bus_blocks[s->bus_index], mixer->scratch, s->level_linear);
                if (err != DAW_MIX_OK) {
                    goto fail_limiters;
                }
            }
        }

        if (bus->has_parent) {
            err = daw_mix_audio_block_accumulate_from(
                mixer->bus_blocks[bus->parent_bus], mixer->scratch, 1.0);
            if (err != DAW_MIX_OK) {
                goto fail_limiters;
            }
        }
    }

    /* Commit cloned limiter state atomically. */
    for (i = 0u; i < mixer->bus_count; ++i) {
        if (cand_limiters[i] != NULL) {
            daw_mix_safety_limiter_destroy(&mixer->buses[i].limiter);
            mixer->buses[i].limiter = cand_limiters[i];
            cand_limiters[i] = NULL;
        }
    }
    return DAW_MIX_OK;

fail_limiters:
    for (i = 0u; i < mixer->bus_count; ++i) {
        daw_mix_safety_limiter_destroy(&cand_limiters[i]);
    }
    return err;
}

daw_mix_error_t daw_mix_studio_mixer_process(daw_mix_studio_mixer_t *mixer,
                                             const daw_mix_audio_block_t *const *strip_inputs,
                                             size_t strip_input_count,
                                             daw_mix_audio_block_t *out_master) {
    size_t i;
    daw_mix_error_t err;
    if (mixer == NULL || out_master == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (strip_input_count != mixer->strip_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (strip_input_count > 0u && strip_inputs == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < strip_input_count; ++i) {
        if (strip_inputs[i] == NULL) {
            return DAW_MIX_ERR_NULL_POINTER;
        }
        if (strip_inputs[i] == out_master ||
            slices_overlap(strip_inputs[i]->samples,
                           strip_inputs[i]->sample_count * sizeof(double),
                           out_master->samples,
                           out_master->sample_count * sizeof(double))) {
            return DAW_MIX_ERR_ALIASING;
        }
    }
    err = mixer_validate_block_geometry(mixer, out_master);
    if (err != DAW_MIX_OK) {
        return err;
    }
    err = mixer_run_graph(mixer, strip_inputs, strip_input_count);
    if (err != DAW_MIX_OK) {
        return err;
    }
    return daw_mix_audio_block_copy_from(out_master, mixer->bus_blocks[0]);
}

daw_mix_error_t daw_mix_studio_mixer_process_with_bus_outputs(
    daw_mix_studio_mixer_t *mixer,
    const daw_mix_audio_block_t *const *strip_inputs,
    size_t strip_input_count,
    daw_mix_audio_block_t *const *out_bus_blocks,
    size_t out_bus_count) {
    size_t i;
    size_t j;
    daw_mix_error_t err;

    if (mixer == NULL || out_bus_blocks == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }
    if (out_bus_count != mixer->bus_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (strip_input_count != mixer->strip_count) {
        return DAW_MIX_ERR_DIMENSION_MISMATCH;
    }
    if (strip_input_count > 0u && strip_inputs == NULL) {
        return DAW_MIX_ERR_NULL_POINTER;
    }

    for (j = 0u; j < out_bus_count; ++j) {
        if (out_bus_blocks[j] == NULL) {
            return DAW_MIX_ERR_NULL_POINTER;
        }
        err = mixer_validate_block_geometry(mixer, out_bus_blocks[j]);
        if (err != DAW_MIX_OK) {
            return err;
        }
        for (i = j + 1u; i < out_bus_count; ++i) {
            if (out_bus_blocks[j] == out_bus_blocks[i] ||
                slices_overlap(out_bus_blocks[j]->samples,
                               out_bus_blocks[j]->sample_count * sizeof(double),
                               out_bus_blocks[i]->samples,
                               out_bus_blocks[i]->sample_count * sizeof(double))) {
                return DAW_MIX_ERR_ALIASING;
            }
        }
        for (i = 0u; i < strip_input_count; ++i) {
            if (strip_inputs[i] == NULL) {
                return DAW_MIX_ERR_NULL_POINTER;
            }
            if (strip_inputs[i] == out_bus_blocks[j] ||
                slices_overlap(strip_inputs[i]->samples,
                               strip_inputs[i]->sample_count * sizeof(double),
                               out_bus_blocks[j]->samples,
                               out_bus_blocks[j]->sample_count * sizeof(double))) {
                return DAW_MIX_ERR_ALIASING;
            }
        }
    }

    err = mixer_run_graph(mixer, strip_inputs, strip_input_count);
    if (err != DAW_MIX_OK) {
        return err;
    }

    for (j = 0u; j < out_bus_count; ++j) {
        err = daw_mix_audio_block_copy_from(out_bus_blocks[j], mixer->bus_blocks[j]);
        if (err != DAW_MIX_OK) {
            return err;
        }
    }
    return DAW_MIX_OK;
}

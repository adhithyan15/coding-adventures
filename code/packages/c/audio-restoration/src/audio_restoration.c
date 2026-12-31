/*
 * audio_restoration.c — AUD03 Audio Restoration Suite (pure ISO C17).
 * =====================================================================
 *
 * Pure ISO C17 implementation with zero <math.h> / -lm dependencies.
 * All exponentials, logarithms, trigonometric functions, and square roots
 * execute in IEEE-754 double precision with explicit finite checks,
 * bounds-before-FTZ (`1.0e-30`), `-0.0` -> `+0.0` canonicalization, checked
 * `size_t`/`uint64_t` sizing, volatile zero-on-free, heap-allocated working
 * buffers (`-Wframe-larger-than=16384`), and strictly iterative algorithms.
 */
#include "audio_restoration.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Pure ISO IEEE-754 Math & Numeric Hygiene (Zero <math.h> / -lm)     */
/* ================================================================== */

#define AR_PI            3.14159265358979323846264338327950288
#define AR_TWO_PI        6.28318530717958647692528676655900577
#define AR_HALF_PI       1.57079632679489661923132169163975144
#define AR_FRAC_1_SQRT_2 0.70710678118654752440084436210484904
#define AR_SQRT_TWO      1.41421356237309504880168872420969808
#define AR_INV_PIO2      0.63661977236758134307553505349005745
#define AR_PIO2_1        1.57079632673412561417
#define AR_PIO2_2        6.07710050650619224932e-11
#define AR_PIO2_3        2.02226624879595063154e-21
#define AR_LN2           0.69314718055994530941723212145817657
#define AR_LN2_HI        0.69314718036912381649
#define AR_LN2_LO        1.90821492927058770002e-10
#define AR_INV_LN2       1.44269504088896340736
#define AR_LN10          2.30258509299404568401799145468436421
#define AR_INV_LN10      0.43429448190325182765112891891660508

static int d_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double d_abs(double x) {
    if (x == 0.0) {
        return 0.0;
    }
    return x < 0.0 ? -x : x;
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
    {
        /* Direct reduction: exp(x) = 2^k * exp(r). Never routes through
         * 1 + expm1(x), which cancels catastrophically for x <= -36.74. */
        double kf = d_round(x * AR_INV_LN2);
        int k = (int)kf;
        double r = (x - kf * AR_LN2_HI) - kf * AR_LN2_LO;
        double term = 1.0;
        double sum = 1.0;
        int n;
        for (n = 1; n <= 18; ++n) {
            term *= r / (double)n;
            sum += term;
        }
        return scale_pow2(sum, k);
    }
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
    while (m < AR_FRAC_1_SQRT_2) {
        m *= 2.0;
        --k;
    }
    while (m >= AR_SQRT_TWO) {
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
    return 2.0 * sum + (double)k * AR_LN2;
}

static double d_log10(double x) {
    return d_ln(x) * AR_INV_LN10;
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
    return d_exp(x * AR_LN10);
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
        int64_t turns = (int64_t)(x / AR_TWO_PI);
        x -= (double)turns * AR_TWO_PI;
    }
    kf = d_round(x * AR_INV_PIO2);
    k = (int64_t)kf;
    r = ((x - kf * AR_PIO2_1) - kf * AR_PIO2_2) - kf * AR_PIO2_3;
    if (r > AR_HALF_PI) {
        r -= AR_HALF_PI;
        k += 1;
    } else if (r < -AR_HALF_PI) {
        r += AR_HALF_PI;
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

static void secure_zero_bytes(void *p, size_t bytes) {
    if (p != NULL && bytes > 0u) {
        volatile unsigned char *vp = (volatile unsigned char *)p;
        size_t i;
        for (i = 0u; i < bytes; ++i) {
            vp[i] = 0u;
        }
    }
}

static void secure_free(void *p, size_t bytes) {
    if (p != NULL) {
        secure_zero_bytes(p, bytes);
        free(p);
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

static int checked_mul_u64(uint64_t a, uint64_t b, uint64_t *out) {
    if (a != UINT64_C(0) && b > UINT64_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static int slices_overlap(const void *a, size_t a_bytes,
                          const void *b, size_t b_bytes) {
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

static void *alloc_doubles(size_t count) {
    size_t bytes;
    if (count == 0u) {
        return calloc(1u, sizeof(double));
    }
    if (!checked_mul_size(count, sizeof(double), &bytes)) {
        return NULL;
    }
    return calloc(count, sizeof(double));
}

static int is_power_of_two(size_t n) {
    return n != 0u && (n & (n - 1u)) == 0u;
}

/* ================================================================== */
/* Error Strings, WorkBudget & Public Validation Helpers              */
/* ================================================================== */

const char *ar_error_string(ar_error_t err) {
    switch (err) {
        case AR_OK: return "ok";
        case AR_ERR_NON_FINITE_INPUT: return "non-finite input";
        case AR_ERR_OUT_OF_RANGE: return "parameter or sample out of range";
        case AR_ERR_ZERO_DIVISION: return "zero divisor rejected";
        case AR_ERR_ZERO_DIMENSION: return "zero dimension rejected";
        case AR_ERR_LIMIT_EXCEEDED: return "resource or work budget limit exceeded";
        case AR_ERR_CHECKED_OVERFLOW: return "checked arithmetic overflow";
        case AR_ERR_UNSTABLE_FILTER: return "filter failed stability check";
        case AR_ERR_SHAPE_MISMATCH: return "audio buffer shape mismatch";
        case AR_ERR_MISSING_NOISE_PROFILE: return "missing noise profile";
        case AR_ERR_NON_FINITE_OUTPUT: return "non-finite DSP output";
        case AR_ERR_NULL_POINTER: return "null pointer";
        case AR_ERR_ALIASING: return "aliased or overlapping buffers";
        case AR_ERR_ALLOC: return "allocation failed";
        default: return "unknown error";
    }
}

ar_work_budget_t ar_work_budget_init(uint64_t limit) {
    ar_work_budget_t b;
    if (limit > AR_MAX_WORK_BUDGET) {
        limit = AR_MAX_WORK_BUDGET;
    }
    b.remaining = limit;
    b.limit = limit;
    return b;
}

ar_work_budget_t ar_work_budget_default(void) {
    return ar_work_budget_init(AR_MAX_WORK_BUDGET);
}

ar_error_t ar_work_budget_charge(ar_work_budget_t *budget, uint64_t units) {
    if (budget == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (units > budget->remaining) {
        budget->remaining = 0u;
        return AR_ERR_LIMIT_EXCEEDED;
    }
    budget->remaining -= units;
    return AR_OK;
}

double ar_flush_denormal_unchecked(double x) {
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < AR_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

ar_error_t ar_canonicalize_scalar(double x, double *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return AR_ERR_NON_FINITE_INPUT;
    }
    *out = ar_flush_denormal_unchecked(x);
    return AR_OK;
}

ar_error_t ar_canonicalize_sample(double x, double *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return AR_ERR_NON_FINITE_INPUT;
    }
    if (d_abs(x) > AR_MAX_SAMPLE_AMPLITUDE) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = ar_flush_denormal_unchecked(x);
    return AR_OK;
}

ar_error_t ar_validate_finite_range(double value, double lo, double hi, double *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (!d_isfinite(value)) {
        return AR_ERR_NON_FINITE_INPUT;
    }
    if (!d_isfinite(lo) || !d_isfinite(hi)) {
        return AR_ERR_NON_FINITE_INPUT;
    }
    if (!(lo <= hi && value >= lo && value <= hi)) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = ar_flush_denormal_unchecked(value);
    return AR_OK;
}

ar_error_t ar_validate_positive_nonzero(double value, double lo, double hi, double *out) {
    double flushed;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (!d_isfinite(value)) {
        return AR_ERR_NON_FINITE_INPUT;
    }
    if (!d_isfinite(lo) || !d_isfinite(hi)) {
        return AR_ERR_NON_FINITE_INPUT;
    }
    if (value == 0.0) {
        return AR_ERR_ZERO_DIVISION;
    }
    if (!(value > 0.0 && lo <= hi && value >= lo && value <= hi)) {
        return AR_ERR_OUT_OF_RANGE;
    }
    flushed = ar_flush_denormal_unchecked(value);
    if (flushed == 0.0) {
        return AR_ERR_ZERO_DIVISION;
    }
    *out = flushed;
    return AR_OK;
}

ar_error_t ar_validate_sample_rate(double sample_rate_hz, double *out) {
    double sr = 0.0;
    ar_error_t err;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_validate_positive_nonzero(
        sample_rate_hz, AR_MIN_SAMPLE_RATE_HZ, AR_MAX_SAMPLE_RATE_HZ, &sr);
    if (err != AR_OK) {
        return err;
    }
    if (!d_isfinite(1.0 / sr)) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = sr;
    return AR_OK;
}

ar_error_t ar_validate_channels(size_t channels, size_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (channels < AR_MIN_CHANNELS) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (channels > AR_MAX_CHANNELS) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = channels;
    return AR_OK;
}

static ar_error_t finish_output_sample(double x, double *out) {
    if (!d_isfinite(x)) {
        return AR_ERR_NON_FINITE_OUTPUT;
    }
    *out = ar_flush_denormal_unchecked(d_clamp(x, -AR_MAX_SAMPLE_AMPLITUDE, AR_MAX_SAMPLE_AMPLITUDE));
    return AR_OK;
}

static double db_to_linear_clamped(double db) {
    return d_clamp(d_pow10(db / 20.0), 0.0, 1.0);
}

/* Reject a request whose deterministic remaining work cannot fit in the budget
 * BEFORE any staging buffer is allocated. Latches the budget on exhaustion. */
static ar_error_t budget_require(ar_work_budget_t *budget, uint64_t units) {
    if (budget == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (units > budget->remaining) {
        budget->remaining = 0u;
        return AR_ERR_LIMIT_EXCEEDED;
    }
    return AR_OK;
}

static ar_error_t validate_mono_samples_with_budget(const double *samples,
                                                    size_t frames,
                                                    ar_work_budget_t *budget) {
    size_t i;
    ar_error_t err;
    if (budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    err = ar_work_budget_charge(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    for (i = 0u; i < frames; ++i) {
        double dummy = 0.0;
        err = ar_canonicalize_sample(samples[i], &dummy);
        if (err != AR_OK) {
            return err;
        }
    }
    return AR_OK;
}

/* ================================================================== */
/* 15 Exact-Domain Warrant Operations                                 */
/* ================================================================== */

ar_error_t ar_warrant_validate_sample_rate(int64_t rate_hz, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (rate_hz == 0) {
        return AR_ERR_ZERO_DIVISION;
    }
    if (rate_hz < 8000 || rate_hz > 384000) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = rate_hz;
    return AR_OK;
}

ar_error_t ar_warrant_validate_channels(int64_t channels, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (channels == 0) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (channels < 0) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (channels > 16) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = channels;
    return AR_OK;
}

ar_error_t ar_warrant_validate_input_frames(int64_t frames, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames < 0) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (frames > 1048576) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = frames;
    return AR_OK;
}

ar_error_t ar_warrant_validate_fft_size(int64_t fft_size, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (fft_size == 0) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (fft_size < 64) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (fft_size > 8192) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = fft_size;
    return AR_OK;
}

ar_error_t ar_warrant_validate_reduction_cdb(int64_t cdb, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (cdb < 0 || cdb > 4800) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = cdb;
    return AR_OK;
}

ar_error_t ar_warrant_validate_freq_smoothing(int64_t bins, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (bins < 0) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (bins > 15) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = bins;
    return AR_OK;
}

ar_error_t ar_warrant_validate_click_run(int64_t run_len, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (run_len == 0) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (run_len < 0) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (run_len > 128) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = run_len;
    return AR_OK;
}

ar_error_t ar_warrant_validate_clip_run(int64_t run_len, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (run_len == 0) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (run_len < 0) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (run_len > 128) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = run_len;
    return AR_OK;
}

ar_error_t ar_warrant_validate_clip_threshold_milli(int64_t thresh_milli, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (thresh_milli < 100 || thresh_milli > 1000) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = thresh_milli;
    return AR_OK;
}

ar_error_t ar_warrant_validate_hum_harmonics(int64_t harmonics, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (harmonics == 0) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (harmonics < 0) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (harmonics > 10) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = harmonics;
    return AR_OK;
}

ar_error_t ar_warrant_validate_deess_freq_hz(int64_t freq_hz, int64_t rate_hz, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (rate_hz == 0) {
        return AR_ERR_ZERO_DIVISION;
    }
    if (rate_hz < 8000 || rate_hz > 384000) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (freq_hz < 2000 || freq_hz > 12000) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (freq_hz * INT64_C(1000) >= INT64_C(495) * rate_hz) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = freq_hz;
    return AR_OK;
}

ar_error_t ar_warrant_validate_deess_ratio_centi(int64_t ratio_centi, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (ratio_centi == 0) {
        return AR_ERR_ZERO_DIVISION;
    }
    if (ratio_centi < 100 || ratio_centi > 2000) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = ratio_centi;
    return AR_OK;
}

ar_error_t ar_warrant_validate_dc_pole_bps(int64_t r_bps, int64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (r_bps < 9500 || r_bps > 9999) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = r_bps;
    return AR_OK;
}

ar_error_t ar_warrant_charge_work_budget(uint64_t remaining, uint64_t units, uint64_t *out) {
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (units > remaining) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    *out = remaining - units;
    return AR_OK;
}

uint64_t ar_warrant_flush_subnormal_abs(uint64_t abs_scaled, uint64_t threshold) {
    return (abs_scaled < threshold) ? UINT64_C(0) : abs_scaled;
}

/* ================================================================== */
/* Shared DFII-T Biquad & Jury Stability Triangle Verification        */
/* ================================================================== */

typedef struct {
    double b0;
    double b1;
    double b2;
    double a1;
    double a2;
    double max_pole_radius;
} biquad_coeffs_t;

typedef struct {
    double z1;
    double z2;
} biquad_state_t;

static ar_error_t biquad_step(biquad_state_t *st, const biquad_coeffs_t *c, double x, double *out) {
    double y = c->b0 * x + st->z1;
    double nz1 = c->b1 * x - c->a1 * y + st->z2;
    double nz2 = c->b2 * x - c->a2 * y;
    if (!d_isfinite(y) || !d_isfinite(nz1) || !d_isfinite(nz2)) {
        return AR_ERR_NON_FINITE_OUTPUT;
    }
    st->z1 = ar_flush_denormal_unchecked(nz1);
    st->z2 = ar_flush_denormal_unchecked(nz2);
    *out = ar_flush_denormal_unchecked(y);
    return AR_OK;
}

static ar_error_t verify_biquad_poles(double a1, double a2, double *radius_out) {
    double disc;
    double max_radius;
    if (!d_isfinite(a1) || !d_isfinite(a2)) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    if (d_abs(a2) >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    disc = a1 * a1 - 4.0 * a2;
    if (disc < 0.0) {
        if (a2 < 0.0) {
            return AR_ERR_UNSTABLE_FILTER;
        }
        max_radius = d_sqrt(a2);
    } else {
        max_radius = (d_abs(a1) + d_sqrt(disc)) * 0.5;
    }
    if (!d_isfinite(max_radius) || max_radius >= 1.0) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    *radius_out = max_radius;
    return AR_OK;
}

static ar_error_t finalize_biquad(double b0, double b1, double b2,
                                  double a0, double a1, double a2,
                                  biquad_coeffs_t *out) {
    double inv_a0;
    double b0n;
    double b1n;
    double b2n;
    double a1n;
    double a2n;
    double radius = 0.0;
    ar_error_t err;
    if (!d_isfinite(a0) || a0 == 0.0) {
        return AR_ERR_ZERO_DIVISION;
    }
    inv_a0 = 1.0 / a0;
    b0n = b0 * inv_a0;
    b1n = b1 * inv_a0;
    b2n = b2 * inv_a0;
    a1n = a1 * inv_a0;
    a2n = a2 * inv_a0;
    if (!d_isfinite(b0n) || !d_isfinite(b1n) || !d_isfinite(b2n)) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    err = verify_biquad_poles(a1n, a2n, &radius);
    if (err != AR_OK) {
        return err;
    }
    out->b0 = b0n;
    out->b1 = b1n;
    out->b2 = b2n;
    out->a1 = a1n;
    out->a2 = a2n;
    out->max_pole_radius = radius;
    return AR_OK;
}

/* ================================================================== */
/* 1. SpectralDenoiser (Iterative Radix-2 FFT/IFFT + Safe COLA)       */
/* ================================================================== */

struct ar_spectral_denoiser {
    ar_spectral_denoiser_config_t config;
    double gain_floor;
    size_t bins;
    bool has_profile;
    double *window;     /* [fft_size] */
    double *cos_tw;     /* [fft_size / 2] */
    double *sin_tw;     /* [fft_size / 2] */
    size_t *bitrev;     /* [fft_size] */
    double *noise_power;/* [bins] */
    double *prev_gain;  /* [bins] */
    double *prev_gamma; /* [bins] */
};

ar_spectral_denoiser_config_t ar_spectral_denoiser_config_default(void) {
    ar_spectral_denoiser_config_t c;
    c.sample_rate_hz = 48000.0;
    c.fft_size = 2048u;
    c.hop_size = 512u;
    c.reduction_db = 12.0;
    c.sensitivity = 1.0;
    c.freq_smoothing_bins = 3u;
    c.time_smoothing = 0.7;
    return c;
}

static void iterative_heapsort_doubles(double *arr, size_t n) {
    size_t start;
    size_t end;
    if (n < 2u) {
        return;
    }
    /* Build max-heap bottom-up */
    start = n / 2u;
    while (start > 0u) {
        size_t root = start - 1u;
        for (;;) {
            size_t child = 2u * root + 1u;
            size_t swap_idx = root;
            if (child >= n) {
                break;
            }
            if (arr[swap_idx] < arr[child]) {
                swap_idx = child;
            }
            if (child + 1u < n && arr[swap_idx] < arr[child + 1u]) {
                swap_idx = child + 1u;
            }
            if (swap_idx == root) {
                break;
            }
            {
                double tmp = arr[root];
                arr[root] = arr[swap_idx];
                arr[swap_idx] = tmp;
            }
            root = swap_idx;
        }
        start--;
    }
    /* Extract max */
    end = n - 1u;
    while (end > 0u) {
        double tmp = arr[end];
        size_t root = 0u;
        arr[end] = arr[0u];
        arr[0u] = tmp;
        for (;;) {
            size_t child = 2u * root + 1u;
            size_t swap_idx = root;
            if (child >= end) {
                break;
            }
            if (arr[swap_idx] < arr[child]) {
                swap_idx = child;
            }
            if (child + 1u < end && arr[swap_idx] < arr[child + 1u]) {
                swap_idx = child + 1u;
            }
            if (swap_idx == root) {
                break;
            }
            {
                double t = arr[root];
                arr[root] = arr[swap_idx];
                arr[swap_idx] = t;
            }
            root = swap_idx;
        }
        end--;
    }
}

static void radix2_fft_core(const ar_spectral_denoiser_t *d,
                            double *re,
                            double *im,
                            double sign) {
    size_t nf = d->config.fft_size;
    size_t half = 1u;
    while (half < nf) {
        size_t full = half * 2u;
        size_t step = nf / full;
        size_t block;
        for (block = 0u; block < nf; block += full) {
            size_t j;
            for (j = 0u; j < half; ++j) {
                size_t tw_idx = j * step;
                double wr = d->cos_tw[tw_idx];
                double wi = sign * d->sin_tw[tw_idx];
                size_t idx_even = block + j;
                size_t idx_odd = idx_even + half;
                double or_v = re[idx_odd];
                double oi_v = im[idx_odd];
                double tr = wr * or_v - wi * oi_v;
                double ti = wr * oi_v + wi * or_v;
                double er = re[idx_even];
                double ei = im[idx_even];
                re[idx_odd] = er - tr;
                im[idx_odd] = ei - ti;
                re[idx_even] = er + tr;
                im[idx_even] = ei + ti;
            }
        }
        half = full;
    }
}

static ar_error_t rfft_forward(const ar_spectral_denoiser_t *d,
                               const double *time_in,
                               double *fft_re,
                               double *fft_im,
                               double *spec_re,
                               double *spec_im) {
    size_t nf = d->config.fft_size;
    size_t bins = d->bins;
    size_t i;
    for (i = 0u; i < nf; ++i) {
        fft_re[i] = time_in[d->bitrev[i]];
        fft_im[i] = 0.0;
    }
    radix2_fft_core(d, fft_re, fft_im, -1.0);
    for (i = 0u; i < bins; ++i) {
        if (!d_isfinite(fft_re[i]) || !d_isfinite(fft_im[i])) {
            return AR_ERR_NON_FINITE_OUTPUT;
        }
        spec_re[i] = fft_re[i];
        spec_im[i] = fft_im[i];
    }
    return AR_OK;
}

static ar_error_t irfft_backward(const ar_spectral_denoiser_t *d,
                                 const double *spec_re,
                                 const double *spec_im,
                                 double *full_re,
                                 double *full_im,
                                 double *fft_re,
                                 double *fft_im,
                                 double *time_out) {
    size_t nf = d->config.fft_size;
    size_t half = nf / 2u;
    double inv_n = 1.0 / (double)nf;
    size_t k;
    size_t i;

    full_re[0u] = spec_re[0u];
    full_im[0u] = 0.0;
    full_re[half] = spec_re[half];
    full_im[half] = 0.0;
    for (k = 1u; k < half; ++k) {
        full_re[k] = spec_re[k];
        full_im[k] = spec_im[k];
        full_re[nf - k] = spec_re[k];
        full_im[nf - k] = -spec_im[k];
    }
    for (i = 0u; i < nf; ++i) {
        size_t br = d->bitrev[i];
        fft_re[i] = full_re[br];
        fft_im[i] = full_im[br];
    }
    radix2_fft_core(d, fft_re, fft_im, 1.0);
    for (i = 0u; i < nf; ++i) {
        double v = fft_re[i] * inv_n;
        if (!d_isfinite(v)) {
            return AR_ERR_NON_FINITE_OUTPUT;
        }
        time_out[i] = v;
    }
    return AR_OK;
}

ar_error_t ar_spectral_denoiser_create(const ar_spectral_denoiser_config_t *config,
                                       ar_spectral_denoiser_t **out) {
    ar_spectral_denoiser_config_t cfg;
    ar_spectral_denoiser_t *d = NULL;
    double sr = 0.0;
    double red_db = 0.0;
    double sens = 0.0;
    double ts = 0.0;
    size_t min_hop;
    size_t max_hop;
    size_t nf;
    size_t bins;
    size_t half;
    size_t log2n = 0u;
    size_t i;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    cfg = *config;

    err = ar_validate_sample_rate(cfg.sample_rate_hz, &sr);
    if (err != AR_OK) {
        return err;
    }
    if (cfg.fft_size == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (cfg.fft_size < AR_MIN_FFT_SIZE) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (cfg.fft_size > AR_MAX_FFT_SIZE) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (!is_power_of_two(cfg.fft_size)) {
        return AR_ERR_OUT_OF_RANGE;
    }
    min_hop = cfg.fft_size / 8u;
    if (min_hop < 1u) {
        min_hop = 1u;
    }
    max_hop = cfg.fft_size / 2u;
    if (cfg.hop_size == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (cfg.hop_size < min_hop || cfg.hop_size > max_hop) {
        return AR_ERR_OUT_OF_RANGE;
    }
    err = ar_validate_finite_range(cfg.reduction_db, 0.0, AR_MAX_REDUCTION_DB, &red_db);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_finite_range(cfg.sensitivity, 0.1, 20.0, &sens);
    if (err != AR_OK) {
        return err;
    }
    if (cfg.freq_smoothing_bins > AR_MAX_FREQ_SMOOTHING_BINS) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    err = ar_validate_finite_range(cfg.time_smoothing, 0.0, 0.99, &ts);
    if (err != AR_OK) {
        return err;
    }

    nf = cfg.fft_size;
    half = nf / 2u;
    bins = half + 1u;
    {
        size_t tmp = nf;
        while (tmp > 1u) {
            tmp >>= 1u;
            log2n++;
        }
    }

    d = (ar_spectral_denoiser_t *)calloc(1u, sizeof(ar_spectral_denoiser_t));
    if (d == NULL) {
        return AR_ERR_ALLOC;
    }
    d->config.sample_rate_hz = sr;
    d->config.fft_size = nf;
    d->config.hop_size = cfg.hop_size;
    d->config.reduction_db = red_db;
    d->config.sensitivity = sens;
    d->config.freq_smoothing_bins = cfg.freq_smoothing_bins;
    d->config.time_smoothing = ts;
    d->gain_floor = db_to_linear_clamped(-red_db);
    d->bins = bins;
    d->has_profile = false;

    d->window = (double *)alloc_doubles(nf);
    d->cos_tw = (double *)alloc_doubles(half);
    d->sin_tw = (double *)alloc_doubles(half);
    d->bitrev = (size_t *)calloc(nf, sizeof(size_t));
    d->noise_power = (double *)alloc_doubles(bins);
    d->prev_gain = (double *)alloc_doubles(bins);
    d->prev_gamma = (double *)alloc_doubles(bins);

    if (!d->window || !d->cos_tw || !d->sin_tw || !d->bitrev ||
        !d->noise_power || !d->prev_gain || !d->prev_gamma) {
        ar_spectral_denoiser_destroy(&d);
        return AR_ERR_ALLOC;
    }

    {
        double m = (double)(nf - 1u);
        for (i = 0u; i < nf; ++i) {
            double s_v = 0.0;
            double c_v = 1.0;
            d_sincos(AR_TWO_PI * (double)i / m, &s_v, &c_v);
            d->window[i] = 0.5 * (1.0 - c_v);
        }
    }
    for (i = 0u; i < half; ++i) {
        double angle = AR_TWO_PI * (double)i / (double)nf;
        d_sincos(angle, &d->sin_tw[i], &d->cos_tw[i]);
    }
    for (i = 0u; i < nf; ++i) {
        size_t rev = 0u;
        size_t b;
        size_t x = i;
        for (b = 0u; b < log2n; ++b) {
            rev = (rev << 1u) | (x & 1u);
            x >>= 1u;
        }
        d->bitrev[i] = rev;
    }
    for (i = 0u; i < bins; ++i) {
        d->prev_gain[i] = 1.0;
        d->prev_gamma[i] = 1.0;
    }

    *out = d;
    return AR_OK;
}

ar_error_t ar_spectral_denoiser_clone(const ar_spectral_denoiser_t *src,
                                      ar_spectral_denoiser_t **out) {
    ar_spectral_denoiser_t *copy = NULL;
    ar_error_t err;
    size_t nf;
    size_t bins;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_spectral_denoiser_create(&src->config, &copy);
    if (err != AR_OK) {
        return err;
    }
    nf = src->config.fft_size;
    bins = src->bins;
    memcpy(copy->window, src->window, nf * sizeof(double));
    memcpy(copy->cos_tw, src->cos_tw, (nf / 2u) * sizeof(double));
    memcpy(copy->sin_tw, src->sin_tw, (nf / 2u) * sizeof(double));
    memcpy(copy->bitrev, src->bitrev, nf * sizeof(size_t));
    copy->has_profile = src->has_profile;
    if (src->has_profile) {
        memcpy(copy->noise_power, src->noise_power, bins * sizeof(double));
    }
    memcpy(copy->prev_gain, src->prev_gain, bins * sizeof(double));
    memcpy(copy->prev_gamma, src->prev_gamma, bins * sizeof(double));
    *out = copy;
    return AR_OK;
}

void ar_spectral_denoiser_destroy(ar_spectral_denoiser_t **denoiser) {
    ar_spectral_denoiser_t *d;
    size_t nf;
    size_t bins;
    if (denoiser == NULL || *denoiser == NULL) {
        return;
    }
    d = *denoiser;
    nf = d->config.fft_size;
    bins = d->bins;
    secure_free(d->window, nf * sizeof(double));
    secure_free(d->cos_tw, (nf / 2u) * sizeof(double));
    secure_free(d->sin_tw, (nf / 2u) * sizeof(double));
    secure_free(d->bitrev, nf * sizeof(size_t));
    secure_free(d->noise_power, bins * sizeof(double));
    secure_free(d->prev_gain, bins * sizeof(double));
    secure_free(d->prev_gamma, bins * sizeof(double));
    secure_free(d, sizeof(ar_spectral_denoiser_t));
    *denoiser = NULL;
}

ar_error_t ar_spectral_denoiser_config(const ar_spectral_denoiser_t *denoiser,
                                       ar_spectral_denoiser_config_t *out) {
    if (denoiser == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = denoiser->config;
    return AR_OK;
}

bool ar_spectral_denoiser_has_noise_profile(const ar_spectral_denoiser_t *denoiser) {
    return denoiser != NULL && denoiser->has_profile;
}

size_t ar_spectral_denoiser_noise_profile_bins(const ar_spectral_denoiser_t *denoiser) {
    if (denoiser == NULL || !denoiser->has_profile) {
        return 0u;
    }
    return denoiser->bins;
}

ar_error_t ar_spectral_denoiser_copy_noise_profile(const ar_spectral_denoiser_t *denoiser,
                                                   double *out,
                                                   size_t out_len) {
    if (denoiser == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (!denoiser->has_profile) {
        return AR_ERR_MISSING_NOISE_PROFILE;
    }
    if (out_len != denoiser->bins) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    memcpy(out, denoiser->noise_power, denoiser->bins * sizeof(double));
    return AR_OK;
}

ar_error_t ar_spectral_denoiser_reset_temporal_state(ar_spectral_denoiser_t *denoiser) {
    size_t k;
    if (denoiser == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    for (k = 0u; k < denoiser->bins; ++k) {
        denoiser->prev_gain[k] = 1.0;
        denoiser->prev_gamma[k] = 1.0;
    }
    return AR_OK;
}

ar_error_t ar_spectral_denoiser_capture_noise_profile(ar_spectral_denoiser_t *denoiser,
                                                      const double *noise_only,
                                                      size_t frames) {
    ar_work_budget_t budget;
    size_t nf;
    size_t hop;
    size_t bins;
    double *mean_acc = NULL;
    double *sampled = NULL; /* [bins * max_stat_frames] */
    double *staged_profile = NULL;
    double *win_frame = NULL;
    double *fft_re = NULL;
    double *fft_im = NULL;
    double *spec_re = NULL;
    double *spec_im = NULL;
    size_t sampled_count = 0u;
    size_t frame_count = 0u;
    size_t stride_step = 1u;
    size_t row_stride = 1u;
    size_t k;
    ar_error_t err;

    if (denoiser == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (noise_only == NULL) {
        return AR_ERR_NULL_POINTER;
    }

    budget = ar_work_budget_default();
    err = validate_mono_samples_with_budget(noise_only, frames, &budget);
    if (err != AR_OK) {
        return err;
    }

    nf = denoiser->config.fft_size;
    hop = denoiser->config.hop_size;
    bins = denoiser->bins;

    {
        size_t sampled_total = 0u;
        size_t total_windows = 1u;
        if (frames >= nf) {
            total_windows = 1u + (frames - nf) / hop;
        }
        {
            size_t denom0 = hop * AR_MAX_NOISE_STAT_FRAMES;
            size_t stride0 = (denom0 == 0u) ? frames : (frames / denom0);
            if (stride0 < 1u) {
                stride0 = 1u;
            }
            row_stride = (total_windows + stride0 - 1u) / stride0;
            if (row_stride > AR_MAX_NOISE_STAT_FRAMES) {
                row_stride = AR_MAX_NOISE_STAT_FRAMES;
            }
            if (row_stride < 1u) {
                row_stride = 1u;
            }
        }
        {
            uint64_t scan_work = (uint64_t)total_windows * ((uint64_t)nf + (uint64_t)bins) + (uint64_t)bins;
            err = budget_require(&budget, scan_work);
            if (err != AR_OK) {
                return err;
            }
        }
        if (!checked_mul_size(bins, row_stride, &sampled_total)) {
            return AR_ERR_CHECKED_OVERFLOW;
        }
        mean_acc = (double *)alloc_doubles(bins);
        sampled = (double *)alloc_doubles(sampled_total);
        staged_profile = (double *)alloc_doubles(bins);
        win_frame = (double *)alloc_doubles(nf);
        fft_re = (double *)alloc_doubles(nf);
        fft_im = (double *)alloc_doubles(nf);
        spec_re = (double *)alloc_doubles(bins);
        spec_im = (double *)alloc_doubles(bins);
        if (!mean_acc || !sampled || !staged_profile || !win_frame ||
            !fft_re || !fft_im || !spec_re || !spec_im) {
            err = AR_ERR_ALLOC;
            goto cleanup;
        }
    }

    if (frames < nf) {
        err = ar_work_budget_charge(&budget, (uint64_t)nf);
        if (err != AR_OK) {
            goto cleanup;
        }
        for (k = 0u; k < frames; ++k) {
            win_frame[k] = ar_flush_denormal_unchecked(noise_only[k]) * denoiser->window[k];
        }
        err = rfft_forward(denoiser, win_frame, fft_re, fft_im, spec_re, spec_im);
        if (err != AR_OK) {
            goto cleanup;
        }
        for (k = 0u; k < bins; ++k) {
            double p;
            err = ar_work_budget_charge(&budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            p = spec_re[k] * spec_re[k] + spec_im[k] * spec_im[k];
            if (!d_isfinite(p)) {
                err = AR_ERR_NON_FINITE_OUTPUT;
                goto cleanup;
            }
            mean_acc[k] = p;
            sampled[k * row_stride] = p;
        }
        sampled_count = 1u;
        frame_count = 1u;
    } else {
        size_t denom = hop * AR_MAX_NOISE_STAT_FRAMES;
        size_t offset = 0u;
        if (denom == 0u) {
            denom = 1u;
        }
        stride_step = frames / denom;
        if (stride_step < 1u) {
            stride_step = 1u;
        }
        while (offset + nf <= frames) {
            bool keep_for_median;
            err = ar_work_budget_charge(&budget, (uint64_t)nf);
            if (err != AR_OK) {
                goto cleanup;
            }
            for (k = 0u; k < nf; ++k) {
                win_frame[k] = ar_flush_denormal_unchecked(noise_only[offset + k]) * denoiser->window[k];
            }
            err = rfft_forward(denoiser, win_frame, fft_re, fft_im, spec_re, spec_im);
            if (err != AR_OK) {
                goto cleanup;
            }
            keep_for_median = ((frame_count % stride_step) == 0u) &&
                              (sampled_count < AR_MAX_NOISE_STAT_FRAMES);
            for (k = 0u; k < bins; ++k) {
                double p;
                err = ar_work_budget_charge(&budget, 1u);
                if (err != AR_OK) {
                    goto cleanup;
                }
                p = spec_re[k] * spec_re[k] + spec_im[k] * spec_im[k];
                if (!d_isfinite(p)) {
                    err = AR_ERR_NON_FINITE_OUTPUT;
                    goto cleanup;
                }
                mean_acc[k] += p;
                if (keep_for_median) {
                    sampled[k * row_stride + sampled_count] = p;
                }
            }
            if (keep_for_median) {
                sampled_count++;
            }
            frame_count++;
            offset += hop;
        }
    }

    if (frame_count == 0u) {
        err = AR_ERR_ZERO_DIMENSION;
        goto cleanup;
    }

    for (k = 0u; k < bins; ++k) {
        double mean_p;
        double med_p;
        double blended;
        err = ar_work_budget_charge(&budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        mean_p = mean_acc[k] / (double)frame_count;
        if (sampled_count == 0u) {
            med_p = mean_p;
        } else {
            double *row = &sampled[k * row_stride];
            iterative_heapsort_doubles(row, sampled_count);
            if ((sampled_count % 2u) == 1u) {
                med_p = row[sampled_count / 2u];
            } else {
                med_p = 0.5 * (row[sampled_count / 2u - 1u] + row[sampled_count / 2u]);
            }
        }
        blended = ar_flush_denormal_unchecked(0.5 * mean_p + 0.5 * med_p);
        if (!d_isfinite(blended)) {
            err = AR_ERR_NON_FINITE_OUTPUT;
            goto cleanup;
        }
        staged_profile[k] = blended;
    }

    memcpy(denoiser->noise_power, staged_profile, bins * sizeof(double));
    denoiser->has_profile = true;
    (void)ar_spectral_denoiser_reset_temporal_state(denoiser);
    err = AR_OK;

cleanup:
    secure_free(mean_acc, bins * sizeof(double));
    secure_free(sampled, bins * row_stride * sizeof(double));
    secure_free(staged_profile, bins * sizeof(double));
    secure_free(win_frame, nf * sizeof(double));
    secure_free(fft_re, nf * sizeof(double));
    secure_free(fft_im, nf * sizeof(double));
    secure_free(spec_re, bins * sizeof(double));
    secure_free(spec_im, bins * sizeof(double));
    return err;
}

static ar_error_t spectral_denoiser_process_with_budget(ar_spectral_denoiser_t *denoiser,
                                                        double *samples,
                                                        size_t frames,
                                                        ar_work_budget_t *budget) {
    size_t nf;
    size_t hop;
    size_t bins;
    size_t pad;
    size_t two_pad = 0u;
    size_t min_padded = 0u;
    size_t rem;
    size_t extra_tail;
    size_t padded_len = 0u;
    size_t num_frames;
    double *padded = NULL;
    double *ola_buf = NULL;
    double *ola_norm = NULL;
    double *windowed = NULL;
    double *fft_re = NULL;
    double *fft_im = NULL;
    double *full_re = NULL;
    double *full_im = NULL;
    double *spec_re = NULL;
    double *spec_im = NULL;
    double *time_frame = NULL;
    double *raw_gain = NULL;
    double *smoothed_gain = NULL;
    double *staged_prev_gain = NULL;
    double *staged_prev_gamma = NULL;
    double *staged_out = NULL;
    size_t i;
    size_t m;
    ar_error_t err;

    if (denoiser == NULL || budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    if (!denoiser->has_profile) {
        return AR_ERR_MISSING_NOISE_PROFILE;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        return AR_OK;
    }

    nf = denoiser->config.fft_size;
    hop = denoiser->config.hop_size;
    bins = denoiser->bins;
    pad = nf - hop;
    if (!checked_mul_size(2u, pad, &two_pad) ||
        !checked_add_size(frames, two_pad, &min_padded)) {
        return AR_ERR_CHECKED_OVERFLOW;
    }
    rem = (min_padded >= nf) ? ((min_padded - nf) % hop) : 0u;
    extra_tail = (rem == 0u) ? 0u : (hop - rem);
    if (!checked_add_size(min_padded, extra_tail, &padded_len)) {
        return AR_ERR_CHECKED_OVERFLOW;
    }
    num_frames = 1u + (padded_len - nf) / hop;

    err = ar_work_budget_charge(budget, (uint64_t)padded_len);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)num_frames * ((uint64_t)nf + (uint64_t)bins));
    if (err != AR_OK) {
        return err;
    }

    padded = (double *)alloc_doubles(padded_len);
    ola_buf = (double *)alloc_doubles(padded_len);
    ola_norm = (double *)alloc_doubles(padded_len);
    windowed = (double *)alloc_doubles(nf);
    fft_re = (double *)alloc_doubles(nf);
    fft_im = (double *)alloc_doubles(nf);
    full_re = (double *)alloc_doubles(nf);
    full_im = (double *)alloc_doubles(nf);
    spec_re = (double *)alloc_doubles(bins);
    spec_im = (double *)alloc_doubles(bins);
    time_frame = (double *)alloc_doubles(nf);
    raw_gain = (double *)alloc_doubles(bins);
    smoothed_gain = (double *)alloc_doubles(bins);
    staged_prev_gain = (double *)alloc_doubles(bins);
    staged_prev_gamma = (double *)alloc_doubles(bins);
    staged_out = (double *)alloc_doubles(frames);

    if (!padded || !ola_buf || !ola_norm || !windowed || !fft_re || !fft_im ||
        !full_re || !full_im || !spec_re || !spec_im || !time_frame ||
        !raw_gain || !smoothed_gain || !staged_prev_gain || !staged_prev_gamma ||
        !staged_out) {
        err = AR_ERR_ALLOC;
        goto cleanup;
    }

    for (i = 0u; i < frames; ++i) {
        padded[pad + i] = ar_flush_denormal_unchecked(samples[i]);
    }
    memcpy(staged_prev_gain, denoiser->prev_gain, bins * sizeof(double));
    memcpy(staged_prev_gamma, denoiser->prev_gamma, bins * sizeof(double));

    {
        double alpha_t = denoiser->config.time_smoothing;
        size_t smooth_radius = denoiser->config.freq_smoothing_bins;
        double g_min = denoiser->gain_floor;
        double sens = denoiser->config.sensitivity;

        for (m = 0u; m < num_frames; ++m) {
            size_t start = m * hop;
            size_t k;
            err = ar_work_budget_charge(budget, (uint64_t)nf);
            if (err != AR_OK) {
                goto cleanup;
            }
            for (k = 0u; k < nf; ++k) {
                windowed[k] = padded[start + k] * denoiser->window[k];
            }
            err = rfft_forward(denoiser, windowed, fft_re, fft_im, spec_re, spec_im);
            if (err != AR_OK) {
                goto cleanup;
            }

            err = ar_work_budget_charge(budget, (uint64_t)bins);
            if (err != AR_OK) {
                goto cleanup;
            }
            for (k = 0u; k < bins; ++k) {
                double re = spec_re[k];
                double im = spec_im[k];
                double mag_sq = re * re + im * im;
                double noise_k = d_max(denoiser->noise_power[k] * sens, 1.0e-24);
                double gamma = d_min(mag_sq / noise_k, 1.0e12);
                double prior_part = alpha_t * staged_prev_gain[k] * staged_prev_gain[k] * staged_prev_gamma[k];
                double post_part = (1.0 - alpha_t) * d_max(gamma - 1.0, 0.0);
                double xi = prior_part + post_part;
                double wiener = xi / (1.0 + xi);
                raw_gain[k] = d_clamp(wiener, g_min, 1.0);
                staged_prev_gamma[k] = gamma;
            }

            if (smooth_radius == 0u) {
                err = ar_work_budget_charge(budget, (uint64_t)bins);
                if (err != AR_OK) {
                    goto cleanup;
                }
                memcpy(smoothed_gain, raw_gain, bins * sizeof(double));
            } else {
                for (k = 0u; k < bins; ++k) {
                    size_t lo = (k >= smooth_radius) ? (k - smooth_radius) : 0u;
                    size_t hi = (k + smooth_radius < bins) ? (k + smooth_radius) : (bins - 1u);
                    double w_sum = 0.0;
                    double g_sum = 0.0;
                    size_t j;
                    err = ar_work_budget_charge(budget, (uint64_t)(hi - lo + 1u));
                    if (err != AR_OK) {
                        goto cleanup;
                    }
                    for (j = lo; j <= hi; ++j) {
                        size_t dist = (k >= j) ? (k - j) : (j - k);
                        double w = (double)((smooth_radius + 1u) - dist);
                        w_sum += w;
                        g_sum += w * raw_gain[j];
                    }
                    smoothed_gain[k] = d_clamp(g_sum / w_sum, g_min, 1.0);
                }
            }

            err = ar_work_budget_charge(budget, (uint64_t)bins);
            if (err != AR_OK) {
                goto cleanup;
            }
            for (k = 0u; k < bins; ++k) {
                double g = smoothed_gain[k];
                staged_prev_gain[k] = g;
                spec_re[k] *= g;
                spec_im[k] *= g;
            }

            err = irfft_backward(denoiser, spec_re, spec_im, full_re, full_im, fft_re, fft_im, time_frame);
            if (err != AR_OK) {
                goto cleanup;
            }
            err = ar_work_budget_charge(budget, (uint64_t)nf);
            if (err != AR_OK) {
                goto cleanup;
            }
            for (k = 0u; k < nf; ++k) {
                double w = denoiser->window[k];
                ola_buf[start + k] += time_frame[k] * w;
                ola_norm[start + k] += w * w;
            }
        }
    }

    for (i = 0u; i < padded_len; ++i) {
        double val;
        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        val = (ola_norm[i] > AR_COLA_NORM_FLOOR) ? (ola_buf[i] / ola_norm[i]) : ola_buf[i];
        if (i >= pad && i < pad + frames) {
            double out_s = 0.0;
            err = finish_output_sample(val, &out_s);
            if (err != AR_OK) {
                goto cleanup;
            }
            staged_out[i - pad] = out_s;
        } else if (!d_isfinite(val)) {
            err = AR_ERR_NON_FINITE_OUTPUT;
            goto cleanup;
        }
    }

    memcpy(denoiser->prev_gain, staged_prev_gain, bins * sizeof(double));
    memcpy(denoiser->prev_gamma, staged_prev_gamma, bins * sizeof(double));
    memcpy(samples, staged_out, frames * sizeof(double));
    err = AR_OK;

cleanup:
    secure_free(padded, padded_len * sizeof(double));
    secure_free(ola_buf, padded_len * sizeof(double));
    secure_free(ola_norm, padded_len * sizeof(double));
    secure_free(windowed, nf * sizeof(double));
    secure_free(fft_re, nf * sizeof(double));
    secure_free(fft_im, nf * sizeof(double));
    secure_free(full_re, nf * sizeof(double));
    secure_free(full_im, nf * sizeof(double));
    secure_free(spec_re, bins * sizeof(double));
    secure_free(spec_im, bins * sizeof(double));
    secure_free(time_frame, nf * sizeof(double));
    secure_free(raw_gain, bins * sizeof(double));
    secure_free(smoothed_gain, bins * sizeof(double));
    secure_free(staged_prev_gain, bins * sizeof(double));
    secure_free(staged_prev_gamma, bins * sizeof(double));
    secure_free(staged_out, frames * sizeof(double));
    return err;
}

ar_error_t ar_spectral_denoiser_process(ar_spectral_denoiser_t *denoiser,
                                        const double *input,
                                        double *output,
                                        size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (denoiser == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (!denoiser->has_profile) {
        return AR_ERR_MISSING_NOISE_PROFILE;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = spectral_denoiser_process_with_budget(denoiser, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_spectral_denoiser_process_inplace(ar_spectral_denoiser_t *denoiser,
                                                double *samples,
                                                size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return spectral_denoiser_process_with_budget(denoiser, samples, frames, &budget);
}

/* ================================================================== */
/* 2. DeClicker & De-Crackle (O(N) Circular Sliding Window + MAD)     */
/* ================================================================== */

struct ar_declicker {
    ar_declicker_config_t config;
    size_t last_repaired_samples;
};

typedef struct {
    double ring[AR_MAX_CLICK_WINDOW];
    double sorted[AR_MAX_CLICK_WINDOW];
    size_t head;
    size_t count;
    size_t capacity;
} sliding_median_mad_t;

static void smm_init(sliding_median_mad_t *smm, size_t capacity) {
    smm->head = 0u;
    smm->count = 0u;
    smm->capacity = capacity;
}

static size_t smm_lower_bound(const double *arr, size_t len, double val) {
    size_t lo = 0u;
    size_t hi = len;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2u;
        if (arr[mid] < val) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

static void smm_push(sliding_median_mad_t *smm, double val) {
    size_t ins;
    if (smm->count == smm->capacity && smm->capacity > 0u) {
        double old = smm->ring[smm->head];
        size_t rm_idx = smm_lower_bound(smm->sorted, smm->count, old);
        if (rm_idx < smm->count) {
            size_t tail = smm->count - rm_idx - 1u;
            if (tail > 0u) {
                memmove(&smm->sorted[rm_idx], &smm->sorted[rm_idx + 1u], tail * sizeof(double));
            }
            smm->count--;
        }
        smm->ring[smm->head] = val;
        smm->head = (smm->head + 1u) % smm->capacity;
        ins = smm_lower_bound(smm->sorted, smm->count, val);
        if (smm->count > ins) {
            memmove(&smm->sorted[ins + 1u], &smm->sorted[ins], (smm->count - ins) * sizeof(double));
        }
        smm->sorted[ins] = val;
        smm->count++;
    } else if (smm->capacity > 0u) {
        size_t tail_idx = (smm->head + smm->count) % smm->capacity;
        smm->ring[tail_idx] = val;
        ins = smm_lower_bound(smm->sorted, smm->count, val);
        if (smm->count > ins) {
            memmove(&smm->sorted[ins + 1u], &smm->sorted[ins], (smm->count - ins) * sizeof(double));
        }
        smm->sorted[ins] = val;
        smm->count++;
    }
}

static double smm_median(const sliding_median_mad_t *smm) {
    size_t m = smm->count;
    if (m == 0u) {
        return 0.0;
    }
    if ((m % 2u) == 1u) {
        return smm->sorted[m / 2u];
    }
    return 0.5 * (smm->sorted[m / 2u - 1u] + smm->sorted[m / 2u]);
}

static void insertion_sort_small(double *arr, size_t n) {
    size_t i;
    for (i = 1u; i < n; ++i) {
        double key = arr[i];
        size_t j = i;
        while (j > 0u && arr[j - 1u] > key) {
            arr[j] = arr[j - 1u];
            j--;
        }
        arr[j] = key;
    }
}

static double median_of_small(double *arr, size_t m) {
    insertion_sort_small(arr, m);
    if ((m % 2u) == 1u) {
        return arr[m / 2u];
    }
    return 0.5 * (arr[m / 2u - 1u] + arr[m / 2u]);
}

ar_declicker_config_t ar_declicker_config_default(void) {
    ar_declicker_config_t c;
    c.threshold_sigma = 6.0;
    c.mad_floor = 1.0e-4;
    c.window_size = 15u;
    c.max_click_len = 64u;
    c.mode = AR_DECLICK_STANDARD;
    c.crackle_suppression = 0.0;
    return c;
}

ar_declicker_config_t ar_declicker_decrackle_config_default(void) {
    ar_declicker_config_t c;
    c.threshold_sigma = 4.5;
    c.mad_floor = 1.0e-4;
    c.window_size = 7u;
    c.max_click_len = 6u;
    c.mode = AR_DECLICK_DECRACKLE;
    c.crackle_suppression = 0.85;
    return c;
}

ar_error_t ar_declicker_create(const ar_declicker_config_t *config, ar_declicker_t **out) {
    ar_declicker_config_t cfg;
    ar_declicker_t *dc = NULL;
    double sigma = 0.0;
    double mad_floor = 0.0;
    double crackle = 0.0;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    cfg = *config;

    err = ar_validate_finite_range(cfg.threshold_sigma, 2.0, 30.0, &sigma);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_finite_range(cfg.mad_floor, 1.0e-7, 0.1, &mad_floor);
    if (err != AR_OK) {
        return err;
    }
    if (cfg.window_size == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (cfg.window_size < 5u) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (cfg.window_size > AR_MAX_CLICK_WINDOW) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if ((cfg.window_size % 2u) == 0u) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (cfg.max_click_len == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (cfg.max_click_len > AR_MAX_CLICK_RUN) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (cfg.mode != AR_DECLICK_STANDARD && cfg.mode != AR_DECLICK_DECRACKLE) {
        return AR_ERR_OUT_OF_RANGE;
    }
    err = ar_validate_finite_range(cfg.crackle_suppression, 0.0, 1.0, &crackle);
    if (err != AR_OK) {
        return err;
    }

    dc = (ar_declicker_t *)calloc(1u, sizeof(ar_declicker_t));
    if (dc == NULL) {
        return AR_ERR_ALLOC;
    }
    dc->config.threshold_sigma = sigma;
    dc->config.mad_floor = mad_floor;
    dc->config.window_size = cfg.window_size;
    dc->config.max_click_len = cfg.max_click_len;
    dc->config.mode = cfg.mode;
    dc->config.crackle_suppression = crackle;
    dc->last_repaired_samples = 0u;
    *out = dc;
    return AR_OK;
}

ar_error_t ar_declicker_clone(const ar_declicker_t *src, ar_declicker_t **out) {
    ar_declicker_t *copy = NULL;
    ar_error_t err;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_declicker_create(&src->config, &copy);
    if (err != AR_OK) {
        return err;
    }
    copy->last_repaired_samples = src->last_repaired_samples;
    *out = copy;
    return AR_OK;
}

void ar_declicker_destroy(ar_declicker_t **declicker) {
    if (declicker == NULL || *declicker == NULL) {
        return;
    }
    secure_free(*declicker, sizeof(ar_declicker_t));
    *declicker = NULL;
}

ar_error_t ar_declicker_config(const ar_declicker_t *declicker, ar_declicker_config_t *out) {
    if (declicker == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = declicker->config;
    return AR_OK;
}

size_t ar_declicker_last_repaired_samples(const ar_declicker_t *declicker) {
    if (declicker == NULL) {
        return 0u;
    }
    return declicker->last_repaired_samples;
}

/* Marks sample i as repaired; returns 1 only the first time (de-duplicates
 * indices across the Pass-1 click and Pass-2 crackle passes). */
static size_t mark_repaired(unsigned char *mask, size_t i) {
    if (mask[i] != 0u) {
        return 0u;
    }
    mask[i] = 1u;
    return 1u;
}

static ar_error_t declick_pass(double *staged,
                               size_t n,
                               size_t w,
                               double threshold_sigma,
                               double mad_floor,
                               size_t max_click_len,
                               double blend_mix,
                               ar_work_budget_t *budget,
                               unsigned char *repaired_mask,
                               size_t *repaired_out) {
    size_t half = w / 2u;
    size_t eff_w = (w < n) ? w : n;
    sliding_median_mad_t *win_d = NULL;
    unsigned char *flagged = NULL;
    double *src_copy = NULL;
    double *detrended = NULL;
    double *devs = NULL;
    size_t i;
    size_t idx;
    size_t repaired = 0u;
    ar_error_t err = AR_OK;

    win_d = (sliding_median_mad_t *)calloc(1u, sizeof(sliding_median_mad_t));
    flagged = (unsigned char *)calloc(n, sizeof(unsigned char));
    src_copy = (double *)alloc_doubles(n);
    detrended = (double *)alloc_doubles(AR_MAX_CLICK_WINDOW);
    devs = (double *)alloc_doubles(AR_MAX_CLICK_WINDOW);
    if (!win_d || !flagged || !src_copy || !detrended || !devs) {
        err = AR_ERR_ALLOC;
        goto cleanup;
    }

    memcpy(src_copy, staged, n * sizeof(double));
    smm_init(win_d, eff_w);
    for (i = 0u; i < eff_w; ++i) {
        double dval;
        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        dval = (i == 0u) ? (src_copy[1u] - src_copy[0u]) : (src_copy[i] - src_copy[i - 1u]);
        smm_push(win_d, dval);
    }

    err = ar_work_budget_charge(budget, (uint64_t)n);
    if (err != AR_OK) {
        goto cleanup;
    }

    for (i = 0u; i < n; ++i) {
        size_t lo;
        size_t hi;
        size_t m;
        double slope;
        double med;
        double mad;
        double scale;
        size_t j;

        if (n <= w || i <= half) {
            lo = 0u;
            hi = eff_w - 1u;
        } else if (i + half < n) {
            hi = i + half;
            smm_push(win_d, src_copy[hi] - src_copy[hi - 1u]);
            lo = i - half;
        } else {
            lo = n - eff_w;
            hi = n - 1u;
        }

        slope = smm_median(win_d);
        m = hi - lo + 1u;
        err = ar_work_budget_charge(budget, (uint64_t)m);
        if (err != AR_OK) {
            goto cleanup;
        }

        for (j = 0u; j < m; ++j) {
            double offset = (double)(lo + j) - (double)i;
            detrended[j] = src_copy[lo + j] - slope * offset;
        }
        med = median_of_small(detrended, m);
        for (j = 0u; j < m; ++j) {
            devs[j] = d_abs(detrended[j] - med);
        }
        mad = median_of_small(devs, m);
        scale = 1.4826 * mad + mad_floor;
        if (d_abs(src_copy[i] - med) > threshold_sigma * scale) {
            flagged[i] = 1u;
        }
    }

    err = ar_work_budget_charge(budget, (uint64_t)n);
    if (err != AR_OK) {
        goto cleanup;
    }

    idx = 0u;
    while (idx < n) {
        size_t start;
        size_t end;
        size_t run_len;
        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        if (flagged[idx] == 0u) {
            idx++;
            continue;
        }
        start = idx;
        while (idx < n && flagged[idx] != 0u) {
            err = ar_work_budget_charge(budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            idx++;
        }
        end = idx;
        run_len = end - start;
        if (run_len > max_click_len) {
            continue;
        }

        if (start > 0u && end < n) {
            double y0 = src_copy[start - 1u];
            double y1 = src_copy[end];
            double m0 = (start >= 2u && flagged[start - 2u] == 0u) ? (y0 - src_copy[start - 2u]) : 0.0;
            double m1 = (end + 1u < n && flagged[end + 1u] == 0u) ? (src_copy[end + 1u] - y1) : 0.0;
            double l_span = (double)(run_len + 1u);
            double margin = 0.5 * d_abs(y1 - y0) + d_max(d_abs(m0), d_abs(m1));
            double lo_clamp = d_min(y0, y1) - margin;
            double hi_clamp = d_max(y0, y1) + margin;
            size_t k;
            for (k = 0u; k < run_len; ++k) {
                double t = (double)(k + 1u) / l_span;
                double t2 = t * t;
                double t3 = t2 * t;
                double h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                double h10 = t3 - 2.0 * t2 + t;
                double h01 = -2.0 * t3 + 3.0 * t2;
                double h11 = t3 - t2;
                double val = d_clamp(
                    h00 * y0 + h10 * (l_span * m0) + h01 * y1 + h11 * (l_span * m1),
                    lo_clamp, hi_clamp);
                double orig = staged[start + k];
                double blended = orig + blend_mix * (val - orig);
                double clean = 0.0;
                err = ar_work_budget_charge(budget, 1u);
                if (err != AR_OK) {
                    goto cleanup;
                }
                err = finish_output_sample(blended, &clean);
                if (err != AR_OK) {
                    goto cleanup;
                }
                staged[start + k] = clean;
                repaired += mark_repaired(repaired_mask, start + k);
            }
        } else if (end < n) {
            double anchor = src_copy[end];
            size_t k;
            for (k = start; k < end; ++k) {
                double orig = staged[k];
                double blended = orig + blend_mix * (anchor - orig);
                double clean = 0.0;
                err = ar_work_budget_charge(budget, 1u);
                if (err != AR_OK) {
                    goto cleanup;
                }
                err = finish_output_sample(blended, &clean);
                if (err != AR_OK) {
                    goto cleanup;
                }
                staged[k] = clean;
                repaired += mark_repaired(repaired_mask, k);
            }
        } else if (start > 0u) {
            double anchor = src_copy[start - 1u];
            size_t k;
            for (k = start; k < end; ++k) {
                double orig = staged[k];
                double blended = orig + blend_mix * (anchor - orig);
                double clean = 0.0;
                err = ar_work_budget_charge(budget, 1u);
                if (err != AR_OK) {
                    goto cleanup;
                }
                err = finish_output_sample(blended, &clean);
                if (err != AR_OK) {
                    goto cleanup;
                }
                staged[k] = clean;
                repaired += mark_repaired(repaired_mask, k);
            }
        }
    }

    *repaired_out = repaired;
    err = AR_OK;

cleanup:
    secure_free(win_d, sizeof(sliding_median_mad_t));
    secure_free(flagged, n * sizeof(unsigned char));
    secure_free(src_copy, n * sizeof(double));
    secure_free(detrended, AR_MAX_CLICK_WINDOW * sizeof(double));
    secure_free(devs, AR_MAX_CLICK_WINDOW * sizeof(double));
    return err;
}

static ar_error_t declicker_process_with_budget(ar_declicker_t *dc,
                                                double *samples,
                                                size_t frames,
                                                ar_work_budget_t *budget) {
    double *staged = NULL;
    unsigned char *repaired_mask = NULL;
    size_t i;
    size_t repaired = 0u;
    size_t crackle_repaired = 0u;
    ar_error_t err;

    if (dc == NULL || budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        dc->last_repaired_samples = 0u;
        return AR_OK;
    }
    if (frames < 5u) {
        staged = (double *)alloc_doubles(frames);
        if (staged == NULL) {
            return AR_ERR_ALLOC;
        }
        err = ar_work_budget_charge(budget, (uint64_t)frames);
        if (err == AR_OK) {
            for (i = 0u; i < frames; ++i) {
                staged[i] = ar_flush_denormal_unchecked(samples[i]);
            }
            memcpy(samples, staged, frames * sizeof(double));
            dc->last_repaired_samples = 0u;
        }
        secure_free(staged, frames * sizeof(double));
        return err;
    }

    staged = (double *)alloc_doubles(frames);
    repaired_mask = (unsigned char *)calloc(frames, sizeof(unsigned char));
    if (staged == NULL || repaired_mask == NULL) {
        err = AR_ERR_ALLOC;
        goto cleanup;
    }
    for (i = 0u; i < frames; ++i) {
        staged[i] = ar_flush_denormal_unchecked(samples[i]);
    }

    err = declick_pass(
        staged, frames, dc->config.window_size, dc->config.threshold_sigma,
        dc->config.mad_floor, dc->config.max_click_len, 1.0, budget, repaired_mask, &repaired);
    if (err != AR_OK) {
        goto cleanup;
    }

    /* Optional De-Crackle micro-impulse pass */
    if (dc->config.mode == AR_DECLICK_DECRACKLE || dc->config.crackle_suppression > 0.0) {
        double mix = dc->config.crackle_suppression;
        double sigma_micro;
        size_t w_micro = (dc->config.window_size < 7u) ? dc->config.window_size : 7u;
        size_t max_micro_len = (dc->config.max_click_len < 4u) ? dc->config.max_click_len : 4u;
        if (mix <= 0.0) {
            mix = 0.85;
        }
        sigma_micro = d_min(dc->config.threshold_sigma, 3.5 + 1.5 * (1.0 - mix));
        err = declick_pass(
            staged, frames, w_micro, sigma_micro, dc->config.mad_floor,
            max_micro_len, mix, budget, repaired_mask, &crackle_repaired);
        if (err != AR_OK) {
            goto cleanup;
        }
        repaired += crackle_repaired;
    }

    dc->last_repaired_samples = repaired;
    memcpy(samples, staged, frames * sizeof(double));
    err = AR_OK;

cleanup:
    secure_free(repaired_mask, frames * sizeof(unsigned char));
    secure_free(staged, frames * sizeof(double));
    return err;
}

ar_error_t ar_declicker_process(ar_declicker_t *declicker,
                                const double *input,
                                double *output,
                                size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (declicker == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        declicker->last_repaired_samples = 0u;
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = declicker_process_with_budget(declicker, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_declicker_process_inplace(ar_declicker_t *declicker,
                                        double *samples,
                                        size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return declicker_process_with_budget(declicker, samples, frames, &budget);
}

/* ================================================================== */
/* 3. DeClipper                                                       */
/* ================================================================== */

struct ar_declipper {
    ar_declipper_config_t config;
    double post_gain;
    size_t last_repaired_samples;
};

ar_declipper_config_t ar_declipper_config_default(void) {
    ar_declipper_config_t c;
    c.threshold = 0.98;
    c.max_clip_run = AR_MAX_CLIP_RUN;
    c.gain_headroom_db = 0.0;
    return c;
}

ar_error_t ar_declipper_create(const ar_declipper_config_t *config, ar_declipper_t **out) {
    ar_declipper_config_t cfg;
    ar_declipper_t *d = NULL;
    double thresh = 0.0;
    double headroom = 0.0;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    cfg = *config;

    err = ar_validate_finite_range(cfg.threshold, AR_MIN_CLIP_THRESHOLD, AR_MAX_CLIP_THRESHOLD, &thresh);
    if (err != AR_OK) {
        return err;
    }
    if (cfg.max_clip_run == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (cfg.max_clip_run > AR_MAX_CLIP_RUN) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    err = ar_validate_finite_range(cfg.gain_headroom_db, -24.0, 0.0, &headroom);
    if (err != AR_OK) {
        return err;
    }

    d = (ar_declipper_t *)calloc(1u, sizeof(ar_declipper_t));
    if (d == NULL) {
        return AR_ERR_ALLOC;
    }
    d->config.threshold = thresh;
    d->config.max_clip_run = cfg.max_clip_run;
    d->config.gain_headroom_db = headroom;
    d->post_gain = db_to_linear_clamped(headroom);
    d->last_repaired_samples = 0u;
    *out = d;
    return AR_OK;
}

ar_error_t ar_declipper_clone(const ar_declipper_t *src, ar_declipper_t **out) {
    ar_declipper_t *copy = NULL;
    ar_error_t err;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_declipper_create(&src->config, &copy);
    if (err != AR_OK) {
        return err;
    }
    copy->last_repaired_samples = src->last_repaired_samples;
    *out = copy;
    return AR_OK;
}

void ar_declipper_destroy(ar_declipper_t **declipper) {
    if (declipper == NULL || *declipper == NULL) {
        return;
    }
    secure_free(*declipper, sizeof(ar_declipper_t));
    *declipper = NULL;
}

ar_error_t ar_declipper_config(const ar_declipper_t *declipper, ar_declipper_config_t *out) {
    if (declipper == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = declipper->config;
    return AR_OK;
}

size_t ar_declipper_last_repaired_samples(const ar_declipper_t *declipper) {
    if (declipper == NULL) {
        return 0u;
    }
    return declipper->last_repaired_samples;
}

static ar_error_t declipper_process_with_budget(ar_declipper_t *dc,
                                                double *samples,
                                                size_t n,
                                                ar_work_budget_t *budget) {
    double thresh;
    double *staged = NULL;
    size_t repaired = 0u;
    size_t idx = 0u;
    size_t i;
    ar_error_t err;

    if (dc == NULL || budget == NULL || (samples == NULL && n > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    err = validate_mono_samples_with_budget(samples, n, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)n);
    if (err != AR_OK) {
        return err;
    }
    if (n == 0u) {
        dc->last_repaired_samples = 0u;
        return AR_OK;
    }

    thresh = dc->config.threshold;
    err = ar_work_budget_charge(budget, (uint64_t)n);
    if (err != AR_OK) {
        return err;
    }
    staged = (double *)alloc_doubles(n);
    if (staged == NULL) {
        return AR_ERR_ALLOC;
    }
    for (i = 0u; i < n; ++i) {
        staged[i] = ar_flush_denormal_unchecked(samples[i]);
    }

    while (idx < n) {
        double s;
        bool sign_pos;
        size_t start;
        size_t end;
        size_t run_len;
        double y0;
        double y1;
        double m0;
        double m1;
        double l_span;
        double max_delta;
        double run_peak;
        double base_hi;
        size_t k;

        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        s = staged[idx];
        if (d_abs(s) < thresh) {
            idx++;
            continue;
        }
        sign_pos = (s >= 0.0);
        start = idx;
        while (idx < n && d_abs(staged[idx]) >= thresh && (staged[idx] >= 0.0) == sign_pos) {
            err = ar_work_budget_charge(budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            idx++;
        }
        end = idx;
        run_len = end - start;
        if (run_len > dc->config.max_clip_run || start == 0u || end >= n) {
            continue;
        }

        y0 = ar_flush_denormal_unchecked(samples[start - 1u]);
        y1 = ar_flush_denormal_unchecked(samples[end]);
        m0 = (start >= 2u && d_abs(samples[start - 2u]) < thresh)
            ? (y0 - ar_flush_denormal_unchecked(samples[start - 2u]))
            : 0.0;
        m1 = (end + 1u < n && d_abs(samples[end + 1u]) < thresh)
            ? (ar_flush_denormal_unchecked(samples[end + 1u]) - y1)
            : 0.0;

        l_span = (double)(run_len + 1u);
        max_delta = 0.5 * l_span * (d_abs(m0) + d_abs(m1));
        run_peak = thresh;
        for (k = start; k < end; ++k) {
            run_peak = d_max(run_peak, d_abs(staged[k]));
        }
        base_hi = d_max(d_max(d_abs(y0), d_abs(y1)), run_peak) + max_delta;

        for (k = 0u; k < run_len; ++k) {
            double t = (double)(k + 1u) / l_span;
            double t2 = t * t;
            double t3 = t2 * t;
            double h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            double h10 = t3 - 2.0 * t2 + t;
            double h01 = -2.0 * t3 + 3.0 * t2;
            double h11 = t3 - t2;
            double raw;
            double orig;
            double constrained;

            err = ar_work_budget_charge(budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            raw = h00 * y0 + h10 * (l_span * m0) + h01 * y1 + h11 * (l_span * m1);
            orig = staged[start + k];
            if (sign_pos) {
                double floor_v = (m0 > 0.0 && m1 < 0.0) ? orig : -base_hi;
                constrained = d_clamp(raw, floor_v, base_hi);
            } else {
                double ceil_v = (m0 < 0.0 && m1 > 0.0) ? orig : base_hi;
                constrained = d_clamp(raw, -base_hi, ceil_v);
            }
            staged[start + k] = constrained;
            repaired++;
        }
    }

    {
        bool apply_gain = (d_abs(dc->post_gain - 1.0) > 1.0e-15);
        for (i = 0u; i < n; ++i) {
            double out_s = 0.0;
            err = ar_work_budget_charge(budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            err = finish_output_sample(apply_gain ? (staged[i] * dc->post_gain) : staged[i], &out_s);
            if (err != AR_OK) {
                goto cleanup;
            }
            staged[i] = out_s;
        }
    }

    dc->last_repaired_samples = repaired;
    memcpy(samples, staged, n * sizeof(double));
    err = AR_OK;

cleanup:
    secure_free(staged, n * sizeof(double));
    return err;
}

ar_error_t ar_declipper_process(ar_declipper_t *declipper,
                                const double *input,
                                double *output,
                                size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (declipper == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        declipper->last_repaired_samples = 0u;
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = declipper_process_with_budget(declipper, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_declipper_process_inplace(ar_declipper_t *declipper,
                                        double *samples,
                                        size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return declipper_process_with_budget(declipper, samples, frames, &budget);
}

/* ================================================================== */
/* 4. DeHummer (Pole-Checked 50/60 Hz Harmonic Notch Cascade)         */
/* ================================================================== */

typedef struct {
    double freq_hz;
    biquad_coeffs_t coeffs;
    biquad_state_t states[AR_MAX_CHANNELS];
} notch_stage_t;

struct ar_dehummer {
    double sample_rate_hz;
    size_t channels;
    ar_dehummer_config_t config;
    size_t stage_count;
    notch_stage_t *stages; /* [AR_MAX_HUM_HARMONICS] */
};

ar_dehummer_config_t ar_dehummer_config_default(void) {
    ar_dehummer_config_t c;
    c.fundamental = AR_HUM_60HZ;
    c.harmonics = 5u;
    c.q = 30.0;
    return c;
}

ar_error_t ar_dehummer_create(double sample_rate_hz,
                              size_t channels,
                              const ar_dehummer_config_t *config,
                              ar_dehummer_t **out) {
    ar_dehummer_config_t cfg;
    ar_dehummer_t *dh = NULL;
    double sr = 0.0;
    size_t ch = 0u;
    double q = 0.0;
    double f0;
    double nyquist_limit;
    size_t h;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    cfg = *config;

    err = ar_validate_sample_rate(sample_rate_hz, &sr);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_channels(channels, &ch);
    if (err != AR_OK) {
        return err;
    }
    if (cfg.fundamental != AR_HUM_50HZ && cfg.fundamental != AR_HUM_60HZ) {
        return AR_ERR_OUT_OF_RANGE;
    }
    if (cfg.harmonics == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (cfg.harmonics > AR_MAX_HUM_HARMONICS) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    err = ar_validate_positive_nonzero(cfg.q, 1.0, 100.0, &q);
    if (err != AR_OK) {
        return err;
    }

    dh = (ar_dehummer_t *)calloc(1u, sizeof(ar_dehummer_t));
    if (dh == NULL) {
        return AR_ERR_ALLOC;
    }
    dh->stages = (notch_stage_t *)calloc(cfg.harmonics, sizeof(notch_stage_t));
    if (dh->stages == NULL) {
        free(dh);
        return AR_ERR_ALLOC;
    }

    dh->sample_rate_hz = sr;
    dh->channels = ch;
    dh->config = cfg;
    dh->config.q = q;
    dh->stage_count = 0u;

    f0 = (cfg.fundamental == AR_HUM_50HZ) ? 50.0 : 60.0;
    nyquist_limit = AR_NYQUIST_GUARD_RATIO * sr;

    for (h = 1u; h <= cfg.harmonics; ++h) {
        double freq_hz = f0 * (double)h;
        double w0;
        double sin_w0 = 0.0;
        double cos_w0 = 1.0;
        double alpha;
        biquad_coeffs_t coeffs;
        if (freq_hz >= nyquist_limit) {
            break;
        }
        w0 = (AR_TWO_PI * freq_hz) / sr;
        d_sincos(w0, &sin_w0, &cos_w0);
        alpha = sin_w0 / (2.0 * q);
        if (!d_isfinite(alpha) || alpha <= 0.0) {
            ar_dehummer_destroy(&dh);
            return AR_ERR_UNSTABLE_FILTER;
        }
        err = finalize_biquad(
            1.0, -2.0 * cos_w0, 1.0,
            1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha,
            &coeffs);
        if (err != AR_OK) {
            ar_dehummer_destroy(&dh);
            return err;
        }
        dh->stages[dh->stage_count].freq_hz = freq_hz;
        dh->stages[dh->stage_count].coeffs = coeffs;
        dh->stage_count++;
    }

    *out = dh;
    return AR_OK;
}

ar_error_t ar_dehummer_clone(const ar_dehummer_t *src, ar_dehummer_t **out) {
    ar_dehummer_t *copy = NULL;
    ar_error_t err;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_dehummer_create(src->sample_rate_hz, src->channels, &src->config, &copy);
    if (err != AR_OK) {
        return err;
    }
    if (src->stage_count > 0u) {
        memcpy(copy->stages, src->stages, src->stage_count * sizeof(notch_stage_t));
    }
    *out = copy;
    return AR_OK;
}

void ar_dehummer_destroy(ar_dehummer_t **dehummer) {
    ar_dehummer_t *dh;
    if (dehummer == NULL || *dehummer == NULL) {
        return;
    }
    dh = *dehummer;
    secure_free(dh->stages, dh->config.harmonics * sizeof(notch_stage_t));
    secure_free(dh, sizeof(ar_dehummer_t));
    *dehummer = NULL;
}

double ar_dehummer_sample_rate_hz(const ar_dehummer_t *dehummer) {
    return dehummer != NULL ? dehummer->sample_rate_hz : 0.0;
}

size_t ar_dehummer_channels(const ar_dehummer_t *dehummer) {
    return dehummer != NULL ? dehummer->channels : 0u;
}

size_t ar_dehummer_stage_count(const ar_dehummer_t *dehummer) {
    return dehummer != NULL ? dehummer->stage_count : 0u;
}

ar_error_t ar_dehummer_stage_freq_hz(const ar_dehummer_t *dehummer, size_t index, double *out) {
    if (dehummer == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (index >= dehummer->stage_count) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = dehummer->stages[index].freq_hz;
    return AR_OK;
}

ar_error_t ar_dehummer_stage_max_pole_radius(const ar_dehummer_t *dehummer,
                                             size_t index,
                                             double *out) {
    if (dehummer == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (index >= dehummer->stage_count) {
        return AR_ERR_OUT_OF_RANGE;
    }
    *out = dehummer->stages[index].coeffs.max_pole_radius;
    return AR_OK;
}

ar_error_t ar_dehummer_config(const ar_dehummer_t *dehummer, ar_dehummer_config_t *out) {
    if (dehummer == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = dehummer->config;
    return AR_OK;
}

ar_error_t ar_dehummer_reset(ar_dehummer_t *dehummer) {
    size_t s;
    if (dehummer == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    for (s = 0u; s < dehummer->stage_count; ++s) {
        memset(dehummer->stages[s].states, 0, sizeof(dehummer->stages[s].states));
    }
    return AR_OK;
}

static ar_error_t dehummer_process_channel_with_budget(ar_dehummer_t *dh,
                                                       size_t channel_idx,
                                                       double *samples,
                                                       size_t frames,
                                                       ar_work_budget_t *budget) {
    biquad_state_t staged_states[AR_MAX_HUM_HARMONICS];
    double *staged_out = NULL;
    size_t s;
    size_t i;
    ar_error_t err;

    if (dh == NULL || budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= dh->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        return AR_OK;
    }

    staged_out = (double *)alloc_doubles(frames);
    if (staged_out == NULL) {
        return AR_ERR_ALLOC;
    }
    for (s = 0u; s < dh->stage_count; ++s) {
        staged_states[s] = dh->stages[s].states[channel_idx];
    }

    for (i = 0u; i < frames; ++i) {
        double x = ar_flush_denormal_unchecked(samples[i]);
        double out_s = 0.0;
        if (dh->stage_count == 0u) {
            err = ar_work_budget_charge(budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
        } else {
            for (s = 0u; s < dh->stage_count; ++s) {
                err = ar_work_budget_charge(budget, 1u);
                if (err != AR_OK) {
                    goto cleanup;
                }
                err = biquad_step(&staged_states[s], &dh->stages[s].coeffs, x, &x);
                if (err != AR_OK) {
                    goto cleanup;
                }
            }
        }
        err = finish_output_sample(x, &out_s);
        if (err != AR_OK) {
            goto cleanup;
        }
        staged_out[i] = out_s;
    }

    for (s = 0u; s < dh->stage_count; ++s) {
        dh->stages[s].states[channel_idx] = staged_states[s];
    }
    memcpy(samples, staged_out, frames * sizeof(double));
    err = AR_OK;

cleanup:
    secure_zero_bytes(staged_states, sizeof(staged_states));
    secure_free(staged_out, frames * sizeof(double));
    return err;
}

ar_error_t ar_dehummer_process(ar_dehummer_t *dehummer,
                               size_t channel_idx,
                               const double *input,
                               double *output,
                               size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (dehummer == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= dehummer->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = dehummer_process_channel_with_budget(dehummer, channel_idx, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_dehummer_process_inplace(ar_dehummer_t *dehummer,
                                       size_t channel_idx,
                                       double *samples,
                                       size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return dehummer_process_channel_with_budget(dehummer, channel_idx, samples, frames, &budget);
}

/* ================================================================== */
/* 5. DeEsser (LR4 Crossover + RBJ Bandpass + EMA RMS Envelope)       */
/* ================================================================== */

typedef struct {
    biquad_state_t lp1;
    biquad_state_t lp2;
    biquad_state_t hp1;
    biquad_state_t hp2;
    biquad_state_t bp;
    double rms_sq;
    double gain_env;
} deess_channel_state_t;

struct ar_deesser {
    double sample_rate_hz;
    size_t channels;
    ar_deesser_config_t config;
    biquad_coeffs_t lp_coeffs;
    biquad_coeffs_t hp_coeffs;
    biquad_coeffs_t bp_coeffs;
    double attack_coeff;
    double release_coeff;
    double thresh_sq_lin;
    deess_channel_state_t states[AR_MAX_CHANNELS];
};

ar_deesser_config_t ar_deesser_config_default(void) {
    ar_deesser_config_t c;
    c.sibilance_freq_hz = 6000.0;
    c.q = 1.5;
    c.threshold_db = -24.0;
    c.ratio = 4.0;
    c.attack_ms = 2.0;
    c.release_ms = 50.0;
    c.max_reduction_db = 12.0;
    return c;
}

static double time_coeff(double ms, double sr) {
    double samples = (ms * 0.001) * sr;
    if (!d_isfinite(samples) || samples <= 0.0) {
        return 0.0;
    }
    return d_clamp(d_exp(-1.0 / samples), 0.0, 1.0);
}

static ar_error_t design_butterworth_lpf_hpf(double sr,
                                             double freq_hz,
                                             biquad_coeffs_t *lp_out,
                                             biquad_coeffs_t *hp_out) {
    double w0 = (AR_TWO_PI * freq_hz) / sr;
    double sin_w0 = 0.0;
    double cos_w0 = 1.0;
    double alpha;
    ar_error_t err;
    d_sincos(w0, &sin_w0, &cos_w0);
    alpha = sin_w0 / (2.0 * AR_FRAC_1_SQRT_2);
    if (!d_isfinite(alpha) || alpha <= 0.0) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    err = finalize_biquad(
        (1.0 - cos_w0) * 0.5, 1.0 - cos_w0, (1.0 - cos_w0) * 0.5,
        1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha,
        lp_out);
    if (err != AR_OK) {
        return err;
    }
    return finalize_biquad(
        (1.0 + cos_w0) * 0.5, -(1.0 + cos_w0), (1.0 + cos_w0) * 0.5,
        1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha,
        hp_out);
}

static ar_error_t design_bandpass(double sr,
                                  double freq_hz,
                                  double q,
                                  biquad_coeffs_t *bp_out) {
    double w0 = (AR_TWO_PI * freq_hz) / sr;
    double sin_w0 = 0.0;
    double cos_w0 = 1.0;
    double alpha;
    d_sincos(w0, &sin_w0, &cos_w0);
    alpha = sin_w0 / (2.0 * q);
    if (!d_isfinite(alpha) || alpha <= 0.0) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    return finalize_biquad(
        alpha, 0.0, -alpha,
        1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha,
        bp_out);
}

ar_error_t ar_deesser_create(double sample_rate_hz,
                             size_t channels,
                             const ar_deesser_config_t *config,
                             ar_deesser_t **out) {
    ar_deesser_config_t cfg;
    ar_deesser_t *de = NULL;
    double sr = 0.0;
    size_t ch = 0u;
    double sib_freq = 0.0;
    double q = 0.0;
    double thresh_db = 0.0;
    double ratio = 0.0;
    double attack_ms = 0.0;
    double release_ms = 0.0;
    double max_red_db = 0.0;
    double crossover_hz;
    size_t c;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    cfg = *config;

    err = ar_validate_sample_rate(sample_rate_hz, &sr);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_channels(channels, &ch);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_finite_range(cfg.sibilance_freq_hz, AR_MIN_DEESS_FREQ_HZ, AR_MAX_DEESS_FREQ_HZ, &sib_freq);
    if (err != AR_OK) {
        return err;
    }
    if (sib_freq >= AR_NYQUIST_GUARD_RATIO * sr) {
        return AR_ERR_OUT_OF_RANGE;
    }
    err = ar_validate_positive_nonzero(cfg.q, 0.5, 10.0, &q);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_finite_range(cfg.threshold_db, -60.0, 0.0, &thresh_db);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_positive_nonzero(cfg.ratio, AR_MIN_DEESS_RATIO, AR_MAX_DEESS_RATIO, &ratio);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_positive_nonzero(cfg.attack_ms, 0.1, 100.0, &attack_ms);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_positive_nonzero(cfg.release_ms, 5.0, 500.0, &release_ms);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_finite_range(cfg.max_reduction_db, 0.0, 24.0, &max_red_db);
    if (err != AR_OK) {
        return err;
    }

    de = (ar_deesser_t *)calloc(1u, sizeof(ar_deesser_t));
    if (de == NULL) {
        return AR_ERR_ALLOC;
    }

    crossover_hz = d_clamp(sib_freq * 0.65, 1000.0, 0.45 * sr);
    err = design_butterworth_lpf_hpf(sr, crossover_hz, &de->lp_coeffs, &de->hp_coeffs);
    if (err != AR_OK) {
        ar_deesser_destroy(&de);
        return err;
    }
    err = design_bandpass(sr, sib_freq, q, &de->bp_coeffs);
    if (err != AR_OK) {
        ar_deesser_destroy(&de);
        return err;
    }

    de->sample_rate_hz = sr;
    de->channels = ch;
    de->config.sibilance_freq_hz = sib_freq;
    de->config.q = q;
    de->config.threshold_db = thresh_db;
    de->config.ratio = ratio;
    de->config.attack_ms = attack_ms;
    de->config.release_ms = release_ms;
    de->config.max_reduction_db = max_red_db;
    de->attack_coeff = time_coeff(attack_ms, sr);
    de->release_coeff = time_coeff(release_ms, sr);
    de->thresh_sq_lin = d_pow10(thresh_db / 10.0);
    for (c = 0u; c < AR_MAX_CHANNELS; ++c) {
        de->states[c].gain_env = 1.0;
    }

    *out = de;
    return AR_OK;
}

ar_error_t ar_deesser_clone(const ar_deesser_t *src, ar_deesser_t **out) {
    ar_deesser_t *copy = NULL;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    copy = (ar_deesser_t *)calloc(1u, sizeof(ar_deesser_t));
    if (copy == NULL) {
        return AR_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return AR_OK;
}

void ar_deesser_destroy(ar_deesser_t **deesser) {
    if (deesser == NULL || *deesser == NULL) {
        return;
    }
    secure_free(*deesser, sizeof(ar_deesser_t));
    *deesser = NULL;
}

double ar_deesser_sample_rate_hz(const ar_deesser_t *deesser) {
    return deesser != NULL ? deesser->sample_rate_hz : 0.0;
}

size_t ar_deesser_channels(const ar_deesser_t *deesser) {
    return deesser != NULL ? deesser->channels : 0u;
}

double ar_deesser_max_pole_radius(const ar_deesser_t *deesser) {
    if (deesser == NULL) {
        return 0.0;
    }
    return d_max(deesser->lp_coeffs.max_pole_radius,
                 d_max(deesser->hp_coeffs.max_pole_radius,
                       deesser->bp_coeffs.max_pole_radius));
}

ar_error_t ar_deesser_config(const ar_deesser_t *deesser, ar_deesser_config_t *out) {
    if (deesser == NULL || out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = deesser->config;
    return AR_OK;
}

ar_error_t ar_deesser_reset(ar_deesser_t *deesser) {
    size_t c;
    if (deesser == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    memset(deesser->states, 0, sizeof(deesser->states));
    for (c = 0u; c < AR_MAX_CHANNELS; ++c) {
        deesser->states[c].gain_env = 1.0;
    }
    return AR_OK;
}

static ar_error_t deesser_process_channel_with_budget(ar_deesser_t *de,
                                                      size_t channel_idx,
                                                      double *samples,
                                                      size_t frames,
                                                      ar_work_budget_t *budget) {
    deess_channel_state_t st;
    double *staged = NULL;
    double slope;
    double rms_alpha;
    size_t i;
    ar_error_t err;

    if (de == NULL || budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= de->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        return AR_OK;
    }

    staged = (double *)alloc_doubles(frames);
    if (staged == NULL) {
        return AR_ERR_ALLOC;
    }

    st = de->states[channel_idx];
    slope = 1.0 - (1.0 / de->config.ratio);
    rms_alpha = d_min(de->attack_coeff, de->release_coeff);

    for (i = 0u; i < frames; ++i) {
        double x;
        double lo1 = 0.0;
        double lo = 0.0;
        double hi1 = 0.0;
        double hi = 0.0;
        double det = 0.0;
        double det_sq;
        double next_rms_sq;
        double target_gain;
        double env_coeff;
        double out_s = 0.0;

        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        x = ar_flush_denormal_unchecked(samples[i]);

        err = biquad_step(&st.lp1, &de->lp_coeffs, x, &lo1);
        if (err != AR_OK) { goto cleanup; }
        err = biquad_step(&st.lp2, &de->lp_coeffs, lo1, &lo);
        if (err != AR_OK) { goto cleanup; }
        err = biquad_step(&st.hp1, &de->hp_coeffs, x, &hi1);
        if (err != AR_OK) { goto cleanup; }
        err = biquad_step(&st.hp2, &de->hp_coeffs, hi1, &hi);
        if (err != AR_OK) { goto cleanup; }

        err = biquad_step(&st.bp, &de->bp_coeffs, x, &det);
        if (err != AR_OK) { goto cleanup; }
        det_sq = det * det;
        if (!d_isfinite(det_sq)) {
            err = AR_ERR_NON_FINITE_OUTPUT;
            goto cleanup;
        }
        next_rms_sq = ar_flush_denormal_unchecked(
            rms_alpha * st.rms_sq + (1.0 - rms_alpha) * det_sq);
        st.rms_sq = next_rms_sq;

        if (next_rms_sq <= 1.0e-24 || next_rms_sq <= de->thresh_sq_lin) {
            target_gain = 1.0;
        } else {
            double rms_db = 10.0 * d_log10(next_rms_sq);
            double target_gr_db = d_min((rms_db - de->config.threshold_db) * slope,
                                        de->config.max_reduction_db);
            target_gain = db_to_linear_clamped(-target_gr_db);
        }

        env_coeff = (target_gain < st.gain_env) ? de->attack_coeff : de->release_coeff;
        st.gain_env = d_clamp(env_coeff * st.gain_env + (1.0 - env_coeff) * target_gain, 0.0, 1.0);

        err = finish_output_sample(lo + st.gain_env * hi, &out_s);
        if (err != AR_OK) {
            goto cleanup;
        }
        staged[i] = out_s;
    }

    de->states[channel_idx] = st;
    memcpy(samples, staged, frames * sizeof(double));
    err = AR_OK;

cleanup:
    secure_zero_bytes(&st, sizeof(st));
    secure_free(staged, frames * sizeof(double));
    return err;
}

ar_error_t ar_deesser_process(ar_deesser_t *deesser,
                              size_t channel_idx,
                              const double *input,
                              double *output,
                              size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (deesser == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= deesser->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = deesser_process_channel_with_budget(deesser, channel_idx, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_deesser_process_inplace(ar_deesser_t *deesser,
                                      size_t channel_idx,
                                      double *samples,
                                      size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return deesser_process_channel_with_budget(deesser, channel_idx, samples, frames, &budget);
}

/* ================================================================== */
/* 6. DcRemover & Neumaier Mean Subtraction                           */
/* ================================================================== */

typedef struct {
    double x_prev;
    double y_prev;
} dc_channel_state_t;

struct ar_dc_remover {
    double pole_r;
    double gain;
    size_t channels;
    dc_channel_state_t states[AR_MAX_CHANNELS];
};

ar_dc_remover_config_t ar_dc_remover_config_default(void) {
    ar_dc_remover_config_t c;
    c.pole_r = 0.995;
    return c;
}

ar_error_t ar_dc_remover_create(size_t channels,
                                const ar_dc_remover_config_t *config,
                                ar_dc_remover_t **out) {
    size_t ch = 0u;
    double r = 0.0;
    double one_minus_r;
    ar_dc_remover_t *dc = NULL;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }

    err = ar_validate_channels(channels, &ch);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_finite_range(config->pole_r, AR_MIN_DC_POLE_R, AR_MAX_DC_POLE_R, &r);
    if (err != AR_OK) {
        return err;
    }
    one_minus_r = 1.0 - r;
    if (!d_isfinite(one_minus_r) || one_minus_r <= 0.0) {
        return AR_ERR_UNSTABLE_FILTER;
    }

    dc = (ar_dc_remover_t *)calloc(1u, sizeof(ar_dc_remover_t));
    if (dc == NULL) {
        return AR_ERR_ALLOC;
    }
    dc->pole_r = r;
    dc->gain = 0.5 * (1.0 + r);
    dc->channels = ch;
    *out = dc;
    return AR_OK;
}

ar_error_t ar_dc_remover_clone(const ar_dc_remover_t *src, ar_dc_remover_t **out) {
    ar_dc_remover_t *copy = NULL;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    copy = (ar_dc_remover_t *)calloc(1u, sizeof(ar_dc_remover_t));
    if (copy == NULL) {
        return AR_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return AR_OK;
}

void ar_dc_remover_destroy(ar_dc_remover_t **dc_remover) {
    if (dc_remover == NULL || *dc_remover == NULL) {
        return;
    }
    secure_free(*dc_remover, sizeof(ar_dc_remover_t));
    *dc_remover = NULL;
}

double ar_dc_remover_pole_r(const ar_dc_remover_t *dc_remover) {
    return dc_remover != NULL ? dc_remover->pole_r : 0.0;
}

size_t ar_dc_remover_channels(const ar_dc_remover_t *dc_remover) {
    return dc_remover != NULL ? dc_remover->channels : 0u;
}

ar_error_t ar_dc_remover_reset(ar_dc_remover_t *dc_remover) {
    if (dc_remover == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    memset(dc_remover->states, 0, sizeof(dc_remover->states));
    return AR_OK;
}

static ar_error_t dc_remover_process_channel_with_budget(ar_dc_remover_t *dc,
                                                         size_t channel_idx,
                                                         double *samples,
                                                         size_t frames,
                                                         ar_work_budget_t *budget) {
    dc_channel_state_t st;
    double *staged = NULL;
    size_t i;
    ar_error_t err;

    if (dc == NULL || budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= dc->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        return AR_OK;
    }

    staged = (double *)alloc_doubles(frames);
    if (staged == NULL) {
        return AR_ERR_ALLOC;
    }
    st = dc->states[channel_idx];
    for (i = 0u; i < frames; ++i) {
        double x;
        double y_raw;
        double y = 0.0;
        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        x = ar_flush_denormal_unchecked(samples[i]);
        y_raw = dc->gain * (x - st.x_prev) + dc->pole_r * st.y_prev;
        err = finish_output_sample(y_raw, &y);
        if (err != AR_OK) {
            goto cleanup;
        }
        st.x_prev = x;
        st.y_prev = y;
        staged[i] = y;
    }

    dc->states[channel_idx] = st;
    memcpy(samples, staged, frames * sizeof(double));
    err = AR_OK;

cleanup:
    secure_zero_bytes(&st, sizeof(st));
    secure_free(staged, frames * sizeof(double));
    return err;
}

ar_error_t ar_dc_remover_process(ar_dc_remover_t *dc_remover,
                                 size_t channel_idx,
                                 const double *input,
                                 double *output,
                                 size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (dc_remover == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= dc_remover->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = dc_remover_process_channel_with_budget(dc_remover, channel_idx, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_dc_remover_process_inplace(ar_dc_remover_t *dc_remover,
                                         size_t channel_idx,
                                         double *samples,
                                         size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return dc_remover_process_channel_with_budget(dc_remover, channel_idx, samples, frames, &budget);
}

static ar_error_t remove_dc_mean_with_budget(double *samples,
                                             size_t frames,
                                             ar_work_budget_t *budget,
                                             double *mean_out) {
    double sum = 0.0;
    double c = 0.0;
    double total;
    double mean;
    double *staged = NULL;
    size_t i;
    ar_error_t err;

    if (budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        if (mean_out != NULL) {
            *mean_out = 0.0;
        }
        return AR_OK;
    }

    for (i = 0u; i < frames; ++i) {
        double x = 0.0;
        double t;
        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            return err;
        }
        err = ar_canonicalize_sample(samples[i], &x);
        if (err != AR_OK) {
            return err;
        }
        t = sum + x;
        if (d_abs(sum) >= d_abs(x)) {
            c += (sum - t) + x;
        } else {
            c += (x - t) + sum;
        }
        sum = t;
    }

    total = sum + c;
    if (!d_isfinite(total)) {
        return AR_ERR_NON_FINITE_OUTPUT;
    }
    mean = ar_flush_denormal_unchecked(total / (double)frames);
    if (!d_isfinite(mean)) {
        return AR_ERR_NON_FINITE_OUTPUT;
    }

    staged = (double *)alloc_doubles(frames);
    if (staged == NULL) {
        return AR_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        double x = ar_flush_denormal_unchecked(samples[i]);
        double clean = 0.0;
        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        err = finish_output_sample(x - mean, &clean);
        if (err != AR_OK) {
            goto cleanup;
        }
        staged[i] = clean;
    }
    memcpy(samples, staged, frames * sizeof(double));
    if (mean_out != NULL) {
        *mean_out = mean;
    }
    err = AR_OK;

cleanup:
    secure_free(staged, frames * sizeof(double));
    return err;
}

ar_error_t ar_remove_dc_mean_inplace(double *samples, size_t frames, double *mean_out) {
    ar_work_budget_t budget = ar_work_budget_default();
    return remove_dc_mean_with_budget(samples, frames, &budget, mean_out);
}

ar_error_t ar_remove_dc_mean(const double *input,
                             double *output,
                             size_t frames,
                             double *mean_out) {
    double *work = NULL;
    ar_work_budget_t budget;
    ar_error_t err;
    if (frames > 0u && (input == NULL || output == NULL)) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        if (mean_out != NULL) {
            *mean_out = 0.0;
        }
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = remove_dc_mean_with_budget(work, frames, &budget, mean_out);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

/* ================================================================== */
/* 7. PhaseRepair (Polarity, Fractional Delay & All-Pass Rotation)    */
/* ================================================================== */

typedef struct {
    bool invert_polarity;
    size_t int_delay;
    double frac_delay;
    bool use_thiran;
    double thiran_a;
    double thiran_x_prev;
    double thiran_y_prev;
    double lin_x_prev;
    size_t ring_cap;
    size_t ring_pos;
    double *ring;
    size_t allpass_stages;
    biquad_coeffs_t ap_coeffs;
    biquad_state_t ap_states[AR_MAX_PHASE_ALLPASS_STAGES];
} phase_channel_runtime_t;

struct ar_phase_repair {
    double sample_rate_hz;
    size_t channels;
    ar_phase_repair_config_t config;
    phase_channel_runtime_t ch[AR_MAX_CHANNELS];
};

ar_phase_channel_config_t ar_phase_channel_config_default(void) {
    ar_phase_channel_config_t c;
    c.invert_polarity = false;
    c.delay_samples = 0.0;
    c.allpass_freq_hz = 1000.0;
    c.allpass_q = AR_FRAC_1_SQRT_2;
    c.allpass_stages = 0u;
    return c;
}

ar_phase_repair_config_t ar_phase_repair_config_default(void) {
    ar_phase_repair_config_t cfg;
    size_t i;
    for (i = 0u; i < AR_MAX_CHANNELS; ++i) {
        cfg.per_channel[i] = ar_phase_channel_config_default();
    }
    return cfg;
}

static ar_error_t design_allpass_biquad(double sr,
                                        double freq_hz,
                                        double q,
                                        biquad_coeffs_t *ap_out) {
    double w0 = (AR_TWO_PI * freq_hz) / sr;
    double sin_w0 = 0.0;
    double cos_w0 = 1.0;
    double alpha;
    d_sincos(w0, &sin_w0, &cos_w0);
    alpha = sin_w0 / (2.0 * q);
    if (!d_isfinite(alpha) || alpha <= 0.0) {
        return AR_ERR_UNSTABLE_FILTER;
    }
    return finalize_biquad(
        1.0 - alpha, -2.0 * cos_w0, 1.0 + alpha,
        1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha,
        ap_out);
}

ar_error_t ar_phase_repair_create(double sample_rate_hz,
                                  size_t channels,
                                  const ar_phase_repair_config_t *config,
                                  ar_phase_repair_t **out) {
    double sr = 0.0;
    size_t ch = 0u;
    ar_phase_repair_t *pr = NULL;
    size_t i;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return AR_ERR_NULL_POINTER;
    }

    err = ar_validate_sample_rate(sample_rate_hz, &sr);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_channels(channels, &ch);
    if (err != AR_OK) {
        return err;
    }

    pr = (ar_phase_repair_t *)calloc(1u, sizeof(ar_phase_repair_t));
    if (pr == NULL) {
        return AR_ERR_ALLOC;
    }
    pr->sample_rate_hz = sr;
    pr->channels = ch;
    pr->config = *config;

    for (i = 0u; i < ch; ++i) {
        const ar_phase_channel_config_t *cc = &config->per_channel[i];
        phase_channel_runtime_t *rt = &pr->ch[i];
        double delay = 0.0;
        err = ar_validate_finite_range(cc->delay_samples, 0.0, AR_MAX_PHASE_DELAY_SAMPLES, &delay);
        if (err != AR_OK) {
            ar_phase_repair_destroy(&pr);
            return err;
        }
        if (cc->allpass_stages > AR_MAX_PHASE_ALLPASS_STAGES) {
            ar_phase_repair_destroy(&pr);
            return AR_ERR_LIMIT_EXCEEDED;
        }
        rt->invert_polarity = cc->invert_polarity;
        rt->allpass_stages = cc->allpass_stages;
        if (cc->allpass_stages > 0u) {
            double ap_freq = 0.0;
            double ap_q = 0.0;
            err = ar_validate_finite_range(cc->allpass_freq_hz, 20.0, AR_NYQUIST_GUARD_RATIO * sr - 1.0e-6, &ap_freq);
            if (err != AR_OK) {
                ar_phase_repair_destroy(&pr);
                return err;
            }
            err = ar_validate_positive_nonzero(cc->allpass_q, 0.5, 10.0, &ap_q);
            if (err != AR_OK) {
                ar_phase_repair_destroy(&pr);
                return err;
            }
            err = design_allpass_biquad(sr, ap_freq, ap_q, &rt->ap_coeffs);
            if (err != AR_OK) {
                ar_phase_repair_destroy(&pr);
                return err;
            }
            pr->config.per_channel[i].allpass_freq_hz = ap_freq;
            pr->config.per_channel[i].allpass_q = ap_q;
        }

        if (delay > 0.0) {
            size_t int_d = (size_t)d_floor(delay);
            double frac = delay - (double)int_d;
            if (int_d >= 1u && frac < 0.5 && frac > 1.0e-9) {
                int_d -= 1u;
                frac += 1.0;
                rt->int_delay = int_d;
                rt->frac_delay = frac;
                rt->use_thiran = true;
                rt->thiran_a = (1.0 - frac) / (1.0 + frac);
            } else if (frac >= 0.5) {
                rt->int_delay = int_d;
                rt->frac_delay = frac;
                rt->use_thiran = true;
                rt->thiran_a = (1.0 - frac) / (1.0 + frac);
            } else {
                rt->int_delay = int_d;
                rt->frac_delay = frac;
                rt->use_thiran = false;
                rt->thiran_a = 0.0;
            }
            if (rt->int_delay > 0u) {
                rt->ring_cap = rt->int_delay + 1u;
                rt->ring = (double *)alloc_doubles(rt->ring_cap);
                if (rt->ring == NULL) {
                    ar_phase_repair_destroy(&pr);
                    return AR_ERR_ALLOC;
                }
            }
        }
        pr->config.per_channel[i].delay_samples = delay;
    }

    *out = pr;
    return AR_OK;
}

ar_error_t ar_phase_repair_clone(const ar_phase_repair_t *src, ar_phase_repair_t **out) {
    ar_phase_repair_t *copy = NULL;
    size_t i;
    ar_error_t err;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_phase_repair_create(src->sample_rate_hz, src->channels, &src->config, &copy);
    if (err != AR_OK) {
        return err;
    }
    for (i = 0u; i < src->channels; ++i) {
        const phase_channel_runtime_t *s_rt = &src->ch[i];
        phase_channel_runtime_t *d_rt = &copy->ch[i];
        d_rt->thiran_x_prev = s_rt->thiran_x_prev;
        d_rt->thiran_y_prev = s_rt->thiran_y_prev;
        d_rt->lin_x_prev = s_rt->lin_x_prev;
        d_rt->ring_pos = s_rt->ring_pos;
        if (s_rt->ring != NULL && d_rt->ring != NULL && s_rt->ring_cap == d_rt->ring_cap) {
            memcpy(d_rt->ring, s_rt->ring, s_rt->ring_cap * sizeof(double));
        }
        memcpy(d_rt->ap_states, s_rt->ap_states, sizeof(d_rt->ap_states));
    }
    *out = copy;
    return AR_OK;
}

void ar_phase_repair_destroy(ar_phase_repair_t **phase_repair) {
    ar_phase_repair_t *pr;
    size_t i;
    if (phase_repair == NULL || *phase_repair == NULL) {
        return;
    }
    pr = *phase_repair;
    for (i = 0u; i < pr->channels; ++i) {
        secure_free(pr->ch[i].ring, pr->ch[i].ring_cap * sizeof(double));
    }
    secure_free(pr, sizeof(ar_phase_repair_t));
    *phase_repair = NULL;
}

double ar_phase_repair_sample_rate_hz(const ar_phase_repair_t *phase_repair) {
    return phase_repair != NULL ? phase_repair->sample_rate_hz : 0.0;
}

size_t ar_phase_repair_channels(const ar_phase_repair_t *phase_repair) {
    return phase_repair != NULL ? phase_repair->channels : 0u;
}

double ar_phase_repair_max_pole_radius(const ar_phase_repair_t *phase_repair) {
    double max_r = 0.0;
    size_t i;
    if (phase_repair == NULL) {
        return 0.0;
    }
    for (i = 0u; i < phase_repair->channels; ++i) {
        const phase_channel_runtime_t *rt = &phase_repair->ch[i];
        if (rt->allpass_stages > 0u) {
            max_r = d_max(max_r, rt->ap_coeffs.max_pole_radius);
        }
        if (rt->use_thiran) {
            max_r = d_max(max_r, d_abs(rt->thiran_a));
        }
    }
    return max_r;
}

ar_error_t ar_phase_repair_reset(ar_phase_repair_t *phase_repair) {
    size_t i;
    if (phase_repair == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    for (i = 0u; i < phase_repair->channels; ++i) {
        phase_channel_runtime_t *rt = &phase_repair->ch[i];
        rt->thiran_x_prev = 0.0;
        rt->thiran_y_prev = 0.0;
        rt->lin_x_prev = 0.0;
        rt->ring_pos = 0u;
        if (rt->ring != NULL && rt->ring_cap > 0u) {
            memset(rt->ring, 0, rt->ring_cap * sizeof(double));
        }
        memset(rt->ap_states, 0, sizeof(rt->ap_states));
    }
    return AR_OK;
}

static ar_error_t phase_repair_process_channel_with_budget(ar_phase_repair_t *pr,
                                                           size_t channel_idx,
                                                           double *samples,
                                                           size_t frames,
                                                           ar_work_budget_t *budget) {
    phase_channel_runtime_t *rt;
    phase_channel_runtime_t st;
    double *ring_copy = NULL;
    double *staged = NULL;
    size_t i;
    ar_error_t err;

    if (pr == NULL || budget == NULL || (samples == NULL && frames > 0u)) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= pr->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    err = validate_mono_samples_with_budget(samples, frames, budget);
    if (err != AR_OK) {
        return err;
    }
    err = budget_require(budget, (uint64_t)frames);
    if (err != AR_OK) {
        return err;
    }
    if (frames == 0u) {
        return AR_OK;
    }

    rt = &pr->ch[channel_idx];
    st = *rt;
    if (rt->ring != NULL && rt->ring_cap > 0u) {
        ring_copy = (double *)alloc_doubles(rt->ring_cap);
        if (ring_copy == NULL) {
            return AR_ERR_ALLOC;
        }
        memcpy(ring_copy, rt->ring, rt->ring_cap * sizeof(double));
        st.ring = ring_copy;
    } else {
        st.ring = NULL;
    }

    staged = (double *)alloc_doubles(frames);
    if (staged == NULL) {
        err = AR_ERR_ALLOC;
        goto cleanup;
    }

    for (i = 0u; i < frames; ++i) {
        double x = ar_flush_denormal_unchecked(samples[i]);
        double y;
        size_t s;
        double clean = 0.0;

        err = ar_work_budget_charge(budget, 1u);
        if (err != AR_OK) {
            goto cleanup;
        }
        if (st.invert_polarity) {
            x = (x == 0.0) ? 0.0 : -x;
        }

        if (st.ring != NULL && st.int_delay > 0u) {
            size_t read_idx = (st.ring_pos + st.ring_cap - st.int_delay) % st.ring_cap;
            y = st.ring[read_idx];
            st.ring[st.ring_pos] = x;
            st.ring_pos = (st.ring_pos + 1u) % st.ring_cap;
        } else {
            y = x;
        }

        if (st.use_thiran) {
            double ty = st.thiran_a * y + st.thiran_x_prev - st.thiran_a * st.thiran_y_prev;
            if (!d_isfinite(ty)) {
                err = AR_ERR_NON_FINITE_OUTPUT;
                goto cleanup;
            }
            st.thiran_x_prev = y;
            st.thiran_y_prev = ar_flush_denormal_unchecked(ty);
            y = st.thiran_y_prev;
        } else if (st.frac_delay > 0.0) {
            double ly = (1.0 - st.frac_delay) * y + st.frac_delay * st.lin_x_prev;
            st.lin_x_prev = y;
            y = ly;
        }

        for (s = 0u; s < st.allpass_stages; ++s) {
            err = ar_work_budget_charge(budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            err = biquad_step(&st.ap_states[s], &st.ap_coeffs, y, &y);
            if (err != AR_OK) {
                goto cleanup;
            }
        }

        err = finish_output_sample(y, &clean);
        if (err != AR_OK) {
            goto cleanup;
        }
        staged[i] = clean;
    }

    if (rt->ring != NULL && ring_copy != NULL) {
        memcpy(rt->ring, ring_copy, rt->ring_cap * sizeof(double));
    }
    st.ring = rt->ring;
    *rt = st;
    memcpy(samples, staged, frames * sizeof(double));
    err = AR_OK;

cleanup:
    secure_free(ring_copy, rt->ring_cap * sizeof(double));
    secure_free(staged, frames * sizeof(double));
    return err;
}

ar_error_t ar_phase_repair_process(ar_phase_repair_t *phase_repair,
                                   size_t channel_idx,
                                   const double *input,
                                   double *output,
                                   size_t frames) {
    ar_work_budget_t budget;
    double *work = NULL;
    ar_error_t err;
    if (phase_repair == NULL || (frames > 0u && (input == NULL || output == NULL))) {
        return AR_ERR_NULL_POINTER;
    }
    if (channel_idx >= phase_repair->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    if (frames > 0u && slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        return AR_ERR_ALIASING;
    }
    if (frames == 0u) {
        return AR_OK;
    }
    work = (double *)alloc_doubles(frames);
    if (work == NULL) {
        return AR_ERR_ALLOC;
    }
    memcpy(work, input, frames * sizeof(double));
    budget = ar_work_budget_default();
    err = phase_repair_process_channel_with_budget(phase_repair, channel_idx, work, frames, &budget);
    if (err == AR_OK) {
        memcpy(output, work, frames * sizeof(double));
    }
    secure_free(work, frames * sizeof(double));
    return err;
}

ar_error_t ar_phase_repair_process_inplace(ar_phase_repair_t *phase_repair,
                                           size_t channel_idx,
                                           double *samples,
                                           size_t frames) {
    ar_work_budget_t budget = ar_work_budget_default();
    return phase_repair_process_channel_with_budget(phase_repair, channel_idx, samples, frames, &budget);
}

ar_error_t ar_estimate_channel_phase_alignment(const double *reference,
                                               const double *target,
                                               size_t frames,
                                               size_t max_lag,
                                               bool *invert_out,
                                               int64_t *delay_out,
                                               double *correlation_out) {
    ar_work_budget_t budget;
    int64_t lag;
    int64_t best_lag = 0;
    double best_abs_corr = -1.0;
    double best_signed_corr = 0.0;
    ar_error_t err;

    if (invert_out == NULL || delay_out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (frames == 0u) {
        return AR_ERR_ZERO_DIMENSION;
    }
    if (reference == NULL || target == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (max_lag > AR_MAX_PHASE_LAG) {
        return AR_ERR_LIMIT_EXCEEDED;
    }

    budget = ar_work_budget_default();
    err = validate_mono_samples_with_budget(reference, frames, &budget);
    if (err != AR_OK) {
        return err;
    }
    err = validate_mono_samples_with_budget(target, frames, &budget);
    if (err != AR_OK) {
        return err;
    }

    {
        size_t eff_lag = (max_lag < frames) ? max_lag : (frames - 1u);
        int64_t lim = (int64_t)eff_lag;
        /* Deterministic correlation work: sum over lags of (frames - |lag|).
         * Charged up front so an oversized scan fails before burning CPU. */
        uint64_t scan_work = (uint64_t)(2u * eff_lag + 1u) * (uint64_t)frames -
                             (uint64_t)eff_lag * (uint64_t)(eff_lag + 1u);
        err = ar_work_budget_charge(&budget, scan_work);
        if (err != AR_OK) {
            return err;
        }
        for (lag = -lim; lag <= lim; ++lag) {
            size_t start_i = (lag < 0) ? (size_t)(-lag) : 0u;
            size_t end_i = (lag > 0) ? (frames - (size_t)lag) : frames;
            double dot = 0.0;
            double e_ref = 0.0;
            double e_tgt = 0.0;
            size_t i;
            double denom;
            double corr;
            if (end_i <= start_i) {
                continue;
            }
            for (i = start_i; i < end_i; ++i) {
                size_t j = (size_t)((int64_t)i + lag);
                double r = ar_flush_denormal_unchecked(reference[i]);
                double t = ar_flush_denormal_unchecked(target[j]);
                dot += r * t;
                e_ref += r * r;
                e_tgt += t * t;
            }
            denom = d_sqrt(e_ref * e_tgt);
            corr = (denom > 1.0e-24) ? (dot / denom) : 0.0;
            if (d_abs(corr) > best_abs_corr) {
                best_abs_corr = d_abs(corr);
                best_signed_corr = corr;
                best_lag = lag;
            }
        }
    }

    *invert_out = (best_signed_corr < 0.0);
    *delay_out = best_lag;
    if (correlation_out != NULL) {
        *correlation_out = ar_flush_denormal_unchecked(best_signed_corr);
    }
    return AR_OK;
}

/* ================================================================== */
/* 8. Unified RestorationChain                                        */
/* ================================================================== */

typedef enum {
    STAGE_DC_REMOVE = 0,
    STAGE_DE_HUM,
    STAGE_DE_CLICK,
    STAGE_DE_CLIP,
    STAGE_DE_ESS,
    STAGE_DENOISE,
    STAGE_PHASE_REPAIR
} stage_kind_t;

typedef struct {
    stage_kind_t kind;
    ar_dc_remover_t *dc;
    ar_dehummer_t *hum;
    ar_declicker_t *clicks[AR_MAX_CHANNELS];
    ar_declipper_t *clips[AR_MAX_CHANNELS];
    ar_deesser_t *deess;
    ar_spectral_denoiser_t *denoisers[AR_MAX_CHANNELS];
    ar_phase_repair_t *phase;
} chain_stage_t;

struct ar_restoration_chain {
    double sample_rate_hz;
    size_t channels;
    size_t stage_count;
    chain_stage_t stages[AR_MAX_CHAIN_STAGES];
};

static void destroy_chain_stage(chain_stage_t *st, size_t channels) {
    size_t c;
    if (st == NULL) {
        return;
    }
    ar_dc_remover_destroy(&st->dc);
    ar_dehummer_destroy(&st->hum);
    ar_deesser_destroy(&st->deess);
    ar_phase_repair_destroy(&st->phase);
    for (c = 0u; c < channels && c < AR_MAX_CHANNELS; ++c) {
        ar_declicker_destroy(&st->clicks[c]);
        ar_declipper_destroy(&st->clips[c]);
        ar_spectral_denoiser_destroy(&st->denoisers[c]);
    }
    secure_zero_bytes(st, sizeof(*st));
}

static ar_error_t clone_chain_stage(const chain_stage_t *src,
                                    size_t channels,
                                    chain_stage_t *dst) {
    size_t c;
    ar_error_t err = AR_OK;
    memset(dst, 0, sizeof(*dst));
    dst->kind = src->kind;
    switch (src->kind) {
        case STAGE_DC_REMOVE:
            err = ar_dc_remover_clone(src->dc, &dst->dc);
            break;
        case STAGE_DE_HUM:
            err = ar_dehummer_clone(src->hum, &dst->hum);
            break;
        case STAGE_DE_CLICK:
            for (c = 0u; c < channels; ++c) {
                err = ar_declicker_clone(src->clicks[c], &dst->clicks[c]);
                if (err != AR_OK) { break; }
            }
            break;
        case STAGE_DE_CLIP:
            for (c = 0u; c < channels; ++c) {
                err = ar_declipper_clone(src->clips[c], &dst->clips[c]);
                if (err != AR_OK) { break; }
            }
            break;
        case STAGE_DE_ESS:
            err = ar_deesser_clone(src->deess, &dst->deess);
            break;
        case STAGE_DENOISE:
            for (c = 0u; c < channels; ++c) {
                err = ar_spectral_denoiser_clone(src->denoisers[c], &dst->denoisers[c]);
                if (err != AR_OK) { break; }
            }
            break;
        case STAGE_PHASE_REPAIR:
            err = ar_phase_repair_clone(src->phase, &dst->phase);
            break;
        default:
            err = AR_ERR_OUT_OF_RANGE;
            break;
    }
    if (err != AR_OK) {
        destroy_chain_stage(dst, channels);
    }
    return err;
}

ar_error_t ar_restoration_chain_create(double sample_rate_hz,
                                       size_t channels,
                                       ar_restoration_chain_t **out) {
    double sr = 0.0;
    size_t ch = 0u;
    ar_restoration_chain_t *chain = NULL;
    ar_error_t err;

    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = ar_validate_sample_rate(sample_rate_hz, &sr);
    if (err != AR_OK) {
        return err;
    }
    err = ar_validate_channels(channels, &ch);
    if (err != AR_OK) {
        return err;
    }
    chain = (ar_restoration_chain_t *)calloc(1u, sizeof(ar_restoration_chain_t));
    if (chain == NULL) {
        return AR_ERR_ALLOC;
    }
    chain->sample_rate_hz = sr;
    chain->channels = ch;
    chain->stage_count = 0u;
    *out = chain;
    return AR_OK;
}

ar_error_t ar_restoration_chain_clone(const ar_restoration_chain_t *src,
                                      ar_restoration_chain_t **out) {
    ar_restoration_chain_t *copy = NULL;
    size_t s;
    ar_error_t err;
    if (out == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    err = ar_restoration_chain_create(src->sample_rate_hz, src->channels, &copy);
    if (err != AR_OK) {
        return err;
    }
    for (s = 0u; s < src->stage_count; ++s) {
        err = clone_chain_stage(&src->stages[s], src->channels, &copy->stages[s]);
        if (err != AR_OK) {
            ar_restoration_chain_destroy(&copy);
            return err;
        }
        copy->stage_count++;
    }
    *out = copy;
    return AR_OK;
}

void ar_restoration_chain_destroy(ar_restoration_chain_t **chain) {
    ar_restoration_chain_t *ch;
    size_t s;
    if (chain == NULL || *chain == NULL) {
        return;
    }
    ch = *chain;
    for (s = 0u; s < ch->stage_count; ++s) {
        destroy_chain_stage(&ch->stages[s], ch->channels);
    }
    secure_free(ch, sizeof(ar_restoration_chain_t));
    *chain = NULL;
}

double ar_restoration_chain_sample_rate_hz(const ar_restoration_chain_t *chain) {
    return chain != NULL ? chain->sample_rate_hz : 0.0;
}

size_t ar_restoration_chain_channels(const ar_restoration_chain_t *chain) {
    return chain != NULL ? chain->channels : 0u;
}

size_t ar_restoration_chain_stage_count(const ar_restoration_chain_t *chain) {
    return chain != NULL ? chain->stage_count : 0u;
}

static ar_error_t check_stage_capacity(const ar_restoration_chain_t *chain) {
    if (chain == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (chain->stage_count >= AR_MAX_CHAIN_STAGES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_dc_remover(ar_restoration_chain_t *chain,
                                               const ar_dc_remover_config_t *config) {
    chain_stage_t st;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_DC_REMOVE;
    err = ar_dc_remover_create(chain->channels, config, &st.dc);
    if (err != AR_OK) { return err; }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_de_hummer(ar_restoration_chain_t *chain,
                                              const ar_dehummer_config_t *config) {
    chain_stage_t st;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_DE_HUM;
    err = ar_dehummer_create(chain->sample_rate_hz, chain->channels, config, &st.hum);
    if (err != AR_OK) { return err; }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_de_clicker(ar_restoration_chain_t *chain,
                                               const ar_declicker_config_t *config) {
    chain_stage_t st;
    size_t c;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_DE_CLICK;
    for (c = 0u; c < chain->channels; ++c) {
        err = ar_declicker_create(config, &st.clicks[c]);
        if (err != AR_OK) {
            destroy_chain_stage(&st, chain->channels);
            return err;
        }
    }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_de_clipper(ar_restoration_chain_t *chain,
                                               const ar_declipper_config_t *config) {
    chain_stage_t st;
    size_t c;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_DE_CLIP;
    for (c = 0u; c < chain->channels; ++c) {
        err = ar_declipper_create(config, &st.clips[c]);
        if (err != AR_OK) {
            destroy_chain_stage(&st, chain->channels);
            return err;
        }
    }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_de_esser(ar_restoration_chain_t *chain,
                                             const ar_deesser_config_t *config) {
    chain_stage_t st;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_DE_ESS;
    err = ar_deesser_create(chain->sample_rate_hz, chain->channels, config, &st.deess);
    if (err != AR_OK) { return err; }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_spectral_denoiser(ar_restoration_chain_t *chain,
                                                      const ar_spectral_denoiser_t *denoiser) {
    chain_stage_t st;
    size_t c;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    if (denoiser == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (!denoiser->has_profile) {
        return AR_ERR_MISSING_NOISE_PROFILE;
    }
    if (d_abs(denoiser->config.sample_rate_hz - chain->sample_rate_hz) > 1.0e-6) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_DENOISE;
    for (c = 0u; c < chain->channels; ++c) {
        err = ar_spectral_denoiser_clone(denoiser, &st.denoisers[c]);
        if (err != AR_OK) {
            destroy_chain_stage(&st, chain->channels);
            return err;
        }
        (void)ar_spectral_denoiser_reset_temporal_state(st.denoisers[c]);
    }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_add_phase_repair(ar_restoration_chain_t *chain,
                                                 const ar_phase_repair_config_t *config) {
    chain_stage_t st;
    ar_error_t err = check_stage_capacity(chain);
    if (err != AR_OK) { return err; }
    memset(&st, 0, sizeof(st));
    st.kind = STAGE_PHASE_REPAIR;
    err = ar_phase_repair_create(chain->sample_rate_hz, chain->channels, config, &st.phase);
    if (err != AR_OK) { return err; }
    chain->stages[chain->stage_count++] = st;
    return AR_OK;
}

ar_error_t ar_restoration_chain_reset(ar_restoration_chain_t *chain) {
    size_t s;
    size_t c;
    if (chain == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    for (s = 0u; s < chain->stage_count; ++s) {
        chain_stage_t *st = &chain->stages[s];
        switch (st->kind) {
            case STAGE_DC_REMOVE: (void)ar_dc_remover_reset(st->dc); break;
            case STAGE_DE_HUM: (void)ar_dehummer_reset(st->hum); break;
            case STAGE_DE_CLICK:
            case STAGE_DE_CLIP:
                break;
            case STAGE_DE_ESS: (void)ar_deesser_reset(st->deess); break;
            case STAGE_DENOISE:
                for (c = 0u; c < chain->channels; ++c) {
                    (void)ar_spectral_denoiser_reset_temporal_state(st->denoisers[c]);
                }
                break;
            case STAGE_PHASE_REPAIR: (void)ar_phase_repair_reset(st->phase); break;
            default: break;
        }
    }
    return AR_OK;
}

ar_error_t ar_restoration_chain_process_block_with_budget(ar_restoration_chain_t *chain,
                                                          double *const *channels,
                                                          size_t num_channels,
                                                          size_t frames,
                                                          uint64_t budget_limit) {
    ar_work_budget_t budget;
    uint64_t total_samples = 0u;
    size_t c1;
    size_t c2;
    size_t s;
    chain_stage_t staged_stages[AR_MAX_CHAIN_STAGES];
    size_t staged_stage_count = 0u;
    double *staged_bufs[AR_MAX_CHANNELS];
    ar_error_t err = AR_OK;

    if (chain == NULL || channels == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (num_channels != chain->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    for (c1 = 0u; c1 < num_channels; ++c1) {
        if (frames > 0u && channels[c1] == NULL) {
            return AR_ERR_NULL_POINTER;
        }
    }
    for (c1 = 0u; c1 < num_channels; ++c1) {
        for (c2 = c1 + 1u; c2 < num_channels; ++c2) {
            if (frames > 0u && slices_overlap(channels[c1], frames * sizeof(double),
                               channels[c2], frames * sizeof(double))) {
                return AR_ERR_ALIASING;
            }
        }
    }

    budget = ar_work_budget_init(budget_limit);
    if (!checked_mul_u64((uint64_t)num_channels, (uint64_t)frames, &total_samples)) {
        return AR_ERR_CHECKED_OVERFLOW;
    }
    err = ar_work_budget_charge(&budget, total_samples);
    if (err != AR_OK) {
        return err;
    }
    for (c1 = 0u; c1 < num_channels; ++c1) {
        size_t i;
        for (i = 0u; i < frames; ++i) {
            double dummy = 0.0;
            err = ar_canonicalize_sample(channels[c1][i], &dummy);
            if (err != AR_OK) {
                return err;
            }
        }
    }

    err = ar_work_budget_charge(&budget, total_samples);
    if (err != AR_OK) {
        return err;
    }
    /* Deterministic lower bound on stage work (every stage charges at least
     * 1 + frames per channel): reject before allocating any staging buffers. */
    {
        uint64_t stage_work = 0u;
        if (!checked_mul_u64((uint64_t)chain->stage_count, total_samples + (uint64_t)num_channels,
                             &stage_work)) {
            return AR_ERR_CHECKED_OVERFLOW;
        }
        if (stage_work > budget.remaining) {
            budget.remaining = 0u;
            return AR_ERR_LIMIT_EXCEEDED;
        }
    }

    memset(staged_stages, 0, sizeof(staged_stages));
    memset(staged_bufs, 0, sizeof(staged_bufs));

    for (c1 = 0u; c1 < num_channels; ++c1) {
        size_t i;
        staged_bufs[c1] = (double *)alloc_doubles(frames);
        if (staged_bufs[c1] == NULL) {
            err = AR_ERR_ALLOC;
            goto cleanup;
        }
        for (i = 0u; i < frames; ++i) {
            staged_bufs[c1][i] = ar_flush_denormal_unchecked(channels[c1][i]);
        }
    }

    for (s = 0u; s < chain->stage_count; ++s) {
        err = clone_chain_stage(&chain->stages[s], num_channels, &staged_stages[s]);
        if (err != AR_OK) {
            goto cleanup;
        }
        staged_stage_count++;
    }

    for (s = 0u; s < staged_stage_count; ++s) {
        chain_stage_t *st = &staged_stages[s];
        for (c1 = 0u; c1 < num_channels; ++c1) {
            err = ar_work_budget_charge(&budget, 1u);
            if (err != AR_OK) {
                goto cleanup;
            }
            switch (st->kind) {
                case STAGE_DC_REMOVE:
                    err = dc_remover_process_channel_with_budget(
                        st->dc, c1, staged_bufs[c1], frames, &budget);
                    break;
                case STAGE_DE_HUM:
                    err = dehummer_process_channel_with_budget(
                        st->hum, c1, staged_bufs[c1], frames, &budget);
                    break;
                case STAGE_DE_CLICK:
                    err = declicker_process_with_budget(
                        st->clicks[c1], staged_bufs[c1], frames, &budget);
                    break;
                case STAGE_DE_CLIP:
                    err = declipper_process_with_budget(
                        st->clips[c1], staged_bufs[c1], frames, &budget);
                    break;
                case STAGE_DE_ESS:
                    err = deesser_process_channel_with_budget(
                        st->deess, c1, staged_bufs[c1], frames, &budget);
                    break;
                case STAGE_DENOISE:
                    err = spectral_denoiser_process_with_budget(
                        st->denoisers[c1], staged_bufs[c1], frames, &budget);
                    break;
                case STAGE_PHASE_REPAIR:
                    err = phase_repair_process_channel_with_budget(
                        st->phase, c1, staged_bufs[c1], frames, &budget);
                    break;
                default:
                    err = AR_ERR_OUT_OF_RANGE;
                    break;
            }
            if (err != AR_OK) {
                goto cleanup;
            }
        }
    }

    /* Atomic commit: swap staged stages into chain and copy staged buffers out */
    for (s = 0u; s < chain->stage_count; ++s) {
        destroy_chain_stage(&chain->stages[s], num_channels);
        chain->stages[s] = staged_stages[s];
        memset(&staged_stages[s], 0, sizeof(staged_stages[s]));
    }
    staged_stage_count = 0u;

    for (c1 = 0u; c1 < num_channels; ++c1) {
        if (frames > 0u) {
            memcpy(channels[c1], staged_bufs[c1], frames * sizeof(double));
        }
    }
    err = AR_OK;

cleanup:
    for (s = 0u; s < staged_stage_count; ++s) {
        destroy_chain_stage(&staged_stages[s], num_channels);
    }
    for (c1 = 0u; c1 < num_channels; ++c1) {
        secure_free(staged_bufs[c1], frames * sizeof(double));
    }
    return err;
}

ar_error_t ar_restoration_chain_process_block(ar_restoration_chain_t *chain,
                                              double *const *channels,
                                              size_t num_channels,
                                              size_t frames) {
    return ar_restoration_chain_process_block_with_budget(
        chain, channels, num_channels, frames, AR_MAX_WORK_BUDGET);
}

ar_error_t ar_restoration_chain_process(ar_restoration_chain_t *chain,
                                        const double *const *inputs,
                                        double *const *outputs,
                                        size_t num_channels,
                                        size_t frames) {
    double *work_ptrs[AR_MAX_CHANNELS];
    size_t c1;
    size_t c2;
    ar_error_t err = AR_OK;

    if (chain == NULL || inputs == NULL || outputs == NULL) {
        return AR_ERR_NULL_POINTER;
    }
    if (num_channels != chain->channels) {
        return AR_ERR_SHAPE_MISMATCH;
    }
    if (frames > AR_MAX_INPUT_FRAMES) {
        return AR_ERR_LIMIT_EXCEEDED;
    }
    for (c1 = 0u; c1 < num_channels; ++c1) {
        if (frames > 0u && (inputs[c1] == NULL || outputs[c1] == NULL)) {
            return AR_ERR_NULL_POINTER;
        }
    }
    for (c1 = 0u; c1 < num_channels; ++c1) {
        for (c2 = 0u; c2 < num_channels; ++c2) {
            if (slices_overlap(inputs[c1], frames * sizeof(double),
                               outputs[c2], frames * sizeof(double))) {
                return AR_ERR_ALIASING;
            }
            if (c1 < c2 && slices_overlap(outputs[c1], frames * sizeof(double),
                                          outputs[c2], frames * sizeof(double))) {
                return AR_ERR_ALIASING;
            }
        }
    }

    {
        /* Deterministic lower bound on the work the default budget will be charged:
         * reject before allocating any per-channel working copies. */
        uint64_t total_samples = (uint64_t)num_channels * (uint64_t)frames;
        uint64_t need = 2u * total_samples +
                        (uint64_t)chain->stage_count * (total_samples + (uint64_t)num_channels);
        if (need > AR_MAX_WORK_BUDGET) {
            return AR_ERR_LIMIT_EXCEEDED;
        }
    }

    memset(work_ptrs, 0, sizeof(work_ptrs));
    for (c1 = 0u; c1 < num_channels; ++c1) {
        work_ptrs[c1] = (double *)alloc_doubles(frames);
        if (work_ptrs[c1] == NULL) {
            err = AR_ERR_ALLOC;
            goto cleanup;
        }
        if (frames > 0u) {
            memcpy(work_ptrs[c1], inputs[c1], frames * sizeof(double));
        }
    }

    err = ar_restoration_chain_process_block(chain, work_ptrs, num_channels, frames);
    if (err == AR_OK && frames > 0u) {
        for (c1 = 0u; c1 < num_channels; ++c1) {
            memcpy(outputs[c1], work_ptrs[c1], frames * sizeof(double));
        }
    }

cleanup:
    for (c1 = 0u; c1 < num_channels; ++c1) {
        secure_free(work_ptrs[c1], frames * sizeof(double));
    }
    return err;
}

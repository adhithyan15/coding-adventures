/*
 * synth_physical_granular.c — SYN03 Physical Modeling & Granular Synthesis (pure ISO C17).
 * =====================================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, atan2, exp, ln, pow,
 * sqrt, floor, ceil, round) are implemented in pure IEEE-754 double precision.
 */
#include "synth_physical_granular.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define SPG_PI        3.14159265358979323846264338327950288
#define SPG_TWO_PI    6.28318530717958647692528676655900577
#define SPG_PIO2      1.57079632679489661923132169163975144
#define SPG_PIO6      0.52359877559829887307710723054658381
#define SPG_INV_PIO2  0.63661977236758134307553505349005745
#define SPG_LN2       0.69314718055994530941723212145817657
#define SPG_SQRT3     1.73205080756887729352744634150587237
#define SPG_TAN_PI12  0.26794919243112270647255365849412763
#define SPG_LN_1000   6.90775527898213705205397436405309262
#define SPG_MAX_POLE_RADIUS (1.0 - 1.0e-9)

static int spg_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int spg_isfinite_f(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double spg_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static float spg_abs_f(float x) {
    return x < 0.0f ? -x : x;
}

static double spg_canon_zero_d(double x) {
    return x == 0.0 ? 0.0 : x;
}

static double spg_min_d(double a, double b) {
    return a <= b ? a : b;
}

static double spg_max_d(double a, double b) {
    return a >= b ? a : b;
}

static double spg_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double spg_floor(double x) {
    double t;
    if (!spg_isfinite_d(x)) {
        return x;
    }
    if (spg_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x < t) ? (t - 1.0) : t;
}

static double spg_ceil(double x) {
    double t;
    if (!spg_isfinite_d(x)) {
        return x;
    }
    if (spg_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x > t) ? (t + 1.0) : t;
}

static double spg_round(double x) {
    double ax;
    double fl;
    double frac;
    double r;
    if (!spg_isfinite_d(x)) {
        return x;
    }
    ax = spg_abs_d(x);
    if (ax >= 4503599627370496.0) {
        return x;
    }
    fl = spg_floor(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

static double spg_fract(double x) {
    return x - spg_floor(x);
}

static void spg_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!spg_isfinite_d(x) || spg_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (spg_abs_d(x) > 1e6) {
        int64_t turns = (int64_t)(x / SPG_TWO_PI);
        x -= (double)turns * SPG_TWO_PI;
    }

    q_raw = x * SPG_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > SPG_PIO2) {
        r -= SPG_PIO2;
        q += 1;
    } else if (r < -SPG_PIO2) {
        r += SPG_PIO2;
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

static double spg_atan_pos_unit(double x) {
    double u;
    double u2;
    double sum;
    double term;
    int shifted = 0;
    int i;
    if (x <= 0.0) {
        return 0.0;
    }
    if (x > SPG_TAN_PI12) {
        u = (x * SPG_SQRT3 - 1.0) / (x + SPG_SQRT3);
        shifted = 1;
    } else {
        u = x;
    }
    u2 = u * u;
    sum = 0.0;
    term = u;
    for (i = 0; i < 14; ++i) {
        double denom = (double)(2 * i + 1);
        sum += ((i & 1) != 0) ? (-term / denom) : (term / denom);
        term *= u2;
    }
    return shifted ? (SPG_PIO6 + sum) : sum;
}

static double spg_atan(double x) {
    double ax;
    double res;
    if (!spg_isfinite_d(x)) {
        return x > 0.0 ? SPG_PIO2 : -SPG_PIO2;
    }
    if (x == 0.0) {
        return 0.0;
    }
    ax = spg_abs_d(x);
    if (ax > 1.0) {
        res = SPG_PIO2 - spg_atan_pos_unit(1.0 / ax);
    } else {
        res = spg_atan_pos_unit(ax);
    }
    return x < 0.0 ? -res : res;
}

static double spg_atan2(double y, double x) {
    if (!spg_isfinite_d(y) || !spg_isfinite_d(x)) {
        return 0.0;
    }
    if (x > 0.0) {
        return spg_atan(y / x);
    }
    if (x < 0.0) {
        if (y >= 0.0) {
            return spg_atan(y / x) + SPG_PI;
        }
        return spg_atan(y / x) - SPG_PI;
    }
    if (y > 0.0) {
        return SPG_PIO2;
    }
    if (y < 0.0) {
        return -SPG_PIO2;
    }
    return 0.0;
}

static double spg_pow2i(int k) {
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

static double spg_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!spg_isfinite_d(x)) {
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
        double v = (sum * spg_pow2i(1023)) * 2.0;
        return spg_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * spg_pow2i(k);
}

static double spg_ln(double x) {
    static const double SQRT_HALF = 0.70710678118654752440;
    static const double SQRT_TWO  = 1.41421356237309504880;
    double m;
    int k = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;

    if (!spg_isfinite_d(x) || x <= 0.0) {
        return 0.0;
    }
    m = x;
    while (m < SQRT_HALF) {
        m *= 2.0;
        --k;
    }
    while (m >= SQRT_TWO) {
        m *= 0.5;
        ++k;
    }
    u = (m - 1.0) / (m + 1.0);
    u2 = u * u;
    term = u;
    for (i = 0; i < 16; ++i) {
        sum += term / (double)(2 * i + 1);
        term *= u2;
    }
    return 2.0 * sum + (double)k * SPG_LN2;
}

static double spg_pow_pos(double base, double exponent) {
    if (exponent == 0.0 || base == 1.0) {
        return 1.0;
    }
    if (base <= 0.0) {
        return 0.0;
    }
    return spg_exp(exponent * spg_ln(base));
}

static double spg_flush_coeff(double c) {
    if (!spg_isfinite_d(c) || spg_abs_d(c) < SPG_SUBNORMAL_THRESHOLD || c == 0.0) {
        return 0.0;
    }
    return c;
}

static double spg_lowpass_pole_from_hz(double cutoff_hz, double sample_rate_hz) {
    double a = spg_clamp_d(spg_exp(-SPG_TWO_PI * cutoff_hz / sample_rate_hz),
                           0.0, SPG_MAX_BRIDGE_GAIN);
    return spg_flush_coeff(a);
}

/* ================================================================== */
/* Checked Arithmetic, Overlap Checks & Volatile Zero-on-Free         */
/* ================================================================== */

static int checked_add_size(size_t a, size_t b, size_t *out) {
    if (SIZE_MAX - a < b) {
        return 0;
    }
    *out = a + b;
    return 1;
}

static int checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static int size_from_nonneg_double(double val, size_t *out) {
    /* Safe upper bound strictly below SIZE_MAX on 32-bit and 64-bit targets. */
    double max_safe = (sizeof(size_t) >= 8u) ? 9007199254740991.0 : 4294967295.0;
    if (!spg_isfinite_d(val) || val < 0.0 || val > max_safe) {
        return 0;
    }
    *out = (size_t)val;
    return 1;
}

static int buffers_overlap(const void *a, size_t a_bytes,
                           const void *b, size_t b_bytes) {
    uintptr_t pa;
    uintptr_t pb;
    if (a == NULL || b == NULL || a_bytes == 0u || b_bytes == 0u) {
        return 0;
    }
    pa = (uintptr_t)a;
    pb = (uintptr_t)b;
    if (pa == pb) {
        return 1;
    }
    if (pa < pb) {
        return (pb - pa) < (uintptr_t)a_bytes;
    }
    return (pa - pb) < (uintptr_t)b_bytes;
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
    if (count == 0u || !checked_mul_size(count, sizeof(double), &bytes)) {
        return NULL;
    }
    return (double *)calloc(count, sizeof(double));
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

/* ================================================================== */
/* Error & Validation Public Functions                                */
/* ================================================================== */

const char *spg_error_str(spg_error_t err) {
    switch (err) {
        case SPG_OK:                    return "ok";
        case SPG_ERR_NON_FINITE_INPUT:  return "non-finite input";
        case SPG_ERR_OUT_OF_RANGE:      return "parameter out of range";
        case SPG_ERR_ZERO_DIVISION:     return "division by zero";
        case SPG_ERR_ZERO_DIMENSION:    return "zero dimension";
        case SPG_ERR_LIMIT_EXCEEDED:    return "limit exceeded";
        case SPG_ERR_CHECKED_OVERFLOW:  return "checked arithmetic overflow";
        case SPG_ERR_SHAPE_MISMATCH:    return "shape mismatch";
        case SPG_ERR_NON_FINITE_OUTPUT: return "non-finite output";
        case SPG_ERR_NULL_POINTER:      return "null pointer";
        case SPG_ERR_ALLOC:             return "allocation failed";
        default:                        return "unknown error";
    }
}

spg_error_t spg_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!spg_isfinite_d(x)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    *out = spg_flush_coeff(x);
    return SPG_OK;
}

spg_error_t spg_validate_finite(double value) {
    return spg_isfinite_d(value) ? SPG_OK : SPG_ERR_NON_FINITE_INPUT;
}

spg_error_t spg_validate_range(double value, double min_val, double max_val) {
    if (!spg_isfinite_d(value)) {
        return SPG_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    return SPG_OK;
}

spg_error_t spg_validate_sample_rate(double sample_rate_hz) {
    if (!spg_isfinite_d(sample_rate_hz)) {
        return SPG_ERR_NON_FINITE_INPUT;
    }
    if (sample_rate_hz == 0.0) {
        return SPG_ERR_ZERO_DIVISION;
    }
    if (spg_abs_d(sample_rate_hz) < SPG_SUBNORMAL_THRESHOLD) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    if (sample_rate_hz < SPG_MIN_SAMPLE_RATE_HZ || sample_rate_hz > SPG_MAX_SAMPLE_RATE_HZ) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    return SPG_OK;
}

spg_error_t spg_validate_positive_bounded(double value, double min_val, double max_val) {
    if (!spg_isfinite_d(value)) {
        return SPG_ERR_NON_FINITE_INPUT;
    }
    if (value == 0.0) {
        return SPG_ERR_ZERO_DIVISION;
    }
    if (spg_abs_d(value) < SPG_SUBNORMAL_THRESHOLD) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    if (value < min_val || value > max_val) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    return SPG_OK;
}

spg_error_t spg_validate_nyquist_freq(double freq_hz, double sample_rate_hz, double min_hz) {
    double max_hz;
    spg_error_t err = spg_validate_sample_rate(sample_rate_hz);
    if (err != SPG_OK) {
        return err;
    }
    if (!spg_isfinite_d(freq_hz)) {
        return SPG_ERR_NON_FINITE_INPUT;
    }
    if (freq_hz == 0.0) {
        return SPG_ERR_ZERO_DIVISION;
    }
    if (spg_abs_d(freq_hz) < SPG_SUBNORMAL_THRESHOLD) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    max_hz = SPG_NYQUIST_GUARD_RATIO * sample_rate_hz;
    if (freq_hz < min_hz || freq_hz >= max_hz) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    return SPG_OK;
}

spg_error_t spg_validate_bridge_gain(double gain, double *out) {
    spg_error_t err;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_range(gain, -SPG_MAX_BRIDGE_GAIN, SPG_MAX_BRIDGE_GAIN);
    if (err != SPG_OK) {
        return err;
    }
    *out = spg_flush_coeff(gain);
    return SPG_OK;
}

spg_error_t spg_ms_to_samples_checked(double ms, double sample_rate_hz,
                                      size_t max_samples, size_t *out) {
    double raw;
    size_t count = 0u;
    spg_error_t err;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_finite(ms);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_sample_rate(sample_rate_hz);
    if (err != SPG_OK) {
        return err;
    }
    if (ms < 0.0) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    raw = spg_round((ms * 0.001) * sample_rate_hz);
    if (!size_from_nonneg_double(raw, &count)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (count > max_samples) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    *out = count;
    return SPG_OK;
}

spg_error_t spg_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!spg_isfinite_d(x)) {
        return SPG_ERR_NON_FINITE_INPUT;
    }
    if (spg_abs_d(x) > (double)FLT_MAX) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!spg_isfinite_f(f)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    if (f == 0.0f || spg_abs_f(f) < FLT_MIN) {
        f = 0.0f;
    }
    *out = f;
    return SPG_OK;
}

static spg_error_t validate_slice_finite(const double *slice, size_t len) {
    size_t i;
    if (len == 0u) {
        return SPG_OK;
    }
    if (slice == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    for (i = 0u; i < len; ++i) {
        if (!spg_isfinite_d(slice[i])) {
            return SPG_ERR_NON_FINITE_INPUT;
        }
    }
    return SPG_OK;
}

static spg_error_t validate_block_frames(size_t frames) {
    if (frames > SPG_MAX_BLOCK_FRAMES) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    return SPG_OK;
}

static int valid_fractional_mode(spg_fractional_delay_mode_t m) {
    return (m == SPG_FRAC_THIRAN_ALLPASS) || (m == SPG_FRAC_LAGRANGE_CUBIC);
}

/* ================================================================== */
/* Overflow-Safe Interpolation, ScaledSqAccum, SplitMix64             */
/* ================================================================== */

static spg_error_t convex_mix(double a, double b, double t, double *out) {
    double max_abs;
    double mixed;
    if (!spg_isfinite_d(a) || !spg_isfinite_d(b) || !spg_isfinite_d(t)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    if (t <= 0.0) {
        return spg_flush_denormal(a, out);
    }
    if (t >= 1.0) {
        return spg_flush_denormal(b, out);
    }
    max_abs = spg_max_d(spg_abs_d(a), spg_abs_d(b));
    if (max_abs > 1.0e300) {
        double half = (1.0 - t) * (a * 0.5) + t * (b * 0.5);
        double limit = DBL_MAX * 0.5;
        if (half >= limit) {
            mixed = DBL_MAX;
        } else if (half <= -limit) {
            mixed = -DBL_MAX;
        } else {
            mixed = half * 2.0;
        }
    } else {
        mixed = (1.0 - t) * a + t * b;
    }
    return spg_flush_denormal(mixed, out);
}

static spg_error_t eval_4tap_scaled(double ym1, double y0, double y1, double y2,
                                   double w_m1, double w_0, double w_1, double w_2,
                                   double *out) {
    double max_abs = spg_max_d(spg_max_d(spg_abs_d(ym1), spg_abs_d(y0)),
                               spg_max_d(spg_abs_d(y1), spg_abs_d(y2)));
    double val;
    if (max_abs > 1.0e290) {
        double scaled = w_m1 * (ym1 * 0.25) + w_0 * (y0 * 0.25) +
                        w_1 * (y1 * 0.25) + w_2 * (y2 * 0.25);
        double limit = DBL_MAX * 0.25;
        if (scaled >= limit) {
            val = DBL_MAX;
        } else if (scaled <= -limit) {
            val = -DBL_MAX;
        } else {
            val = scaled * 4.0;
        }
    } else {
        val = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2;
    }
    return spg_flush_denormal(val, out);
}

static spg_error_t hermite_interp(double ym1, double y0, double y1, double y2,
                                  double t, double *out) {
    double one_m_t;
    double t2;
    double t3;
    double w_m1;
    double w_0;
    double w_1;
    double w_2;
    if (!spg_isfinite_d(ym1) || !spg_isfinite_d(y0) ||
        !spg_isfinite_d(y1) || !spg_isfinite_d(y2) || !spg_isfinite_d(t)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    one_m_t = 1.0 - t;
    t2 = t * t;
    t3 = t2 * t;
    w_m1 = -0.5 * t * one_m_t * one_m_t;
    w_0 = 1.0 - 2.5 * t2 + 1.5 * t3;
    w_1 = 0.5 * t + 2.0 * t2 - 1.5 * t3;
    w_2 = -0.5 * t2 * one_m_t;
    return eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2, out);
}

static spg_error_t lagrange_cubic_interp(double ym1, double y0, double y1, double y2,
                                          double mu, double *out) {
    double m_m1;
    double m_m2;
    double m_p1;
    double w_m1;
    double w_0;
    double w_1;
    double w_2;
    if (!spg_isfinite_d(ym1) || !spg_isfinite_d(y0) ||
        !spg_isfinite_d(y1) || !spg_isfinite_d(y2) || !spg_isfinite_d(mu)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    m_m1 = mu - 1.0;
    m_m2 = mu - 2.0;
    m_p1 = mu + 1.0;
    w_m1 = (-mu * m_m1 * m_m2) / 6.0;
    w_0 = (m_p1 * m_m1 * m_m2) * 0.5;
    w_1 = (-m_p1 * mu * m_m2) * 0.5;
    w_2 = (m_p1 * mu * m_m1) / 6.0;
    return eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2, out);
}

typedef struct {
    double scale;
    double scaled_sum;
} scaled_sq_accum_t;

static void scaled_sq_add(scaled_sq_accum_t *acc, double weight, double val) {
    double abs_v;
    if (weight <= 0.0 || !spg_isfinite_d(val)) {
        return;
    }
    abs_v = spg_abs_d(val);
    if (abs_v == 0.0) {
        return;
    }
    if (acc->scale == 0.0) {
        acc->scale = abs_v;
        acc->scaled_sum = weight;
    } else if (abs_v <= acc->scale) {
        double ratio = abs_v / acc->scale;
        acc->scaled_sum += weight * ratio * ratio;
    } else {
        double ratio = acc->scale / abs_v;
        acc->scaled_sum = acc->scaled_sum * ratio * ratio + weight;
        acc->scale = abs_v;
    }
}

static double scaled_sq_finish(const scaled_sq_accum_t *acc) {
    double half_prod;
    double total;
    if (acc->scale == 0.0 || acc->scaled_sum <= 0.0) {
        return 0.0;
    }
    half_prod = acc->scale * acc->scaled_sum;
    if (spg_isfinite_d(half_prod)) {
        double prod = acc->scale * half_prod;
        total = spg_isfinite_d(prod) ? prod : DBL_MAX;
    } else {
        total = DBL_MAX;
    }
    return (total < SPG_SUBNORMAL_THRESHOLD) ? 0.0 : total;
}

typedef struct {
    uint64_t state;
} splitmix64_t;

static void splitmix64_init(splitmix64_t *rng, uint64_t seed) {
    rng->state = seed;
}

static uint64_t splitmix64_next_u64(splitmix64_t *rng) {
    uint64_t z;
    rng->state += 0x9e3779b97f4a7c15ULL;
    z = rng->state;
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

static double splitmix64_next_unit(splitmix64_t *rng) {
    uint64_t u = splitmix64_next_u64(rng) >> 11;
    return (double)u / 9007199254740992.0;
}

static double splitmix64_next_bipolar(splitmix64_t *rng) {
    return splitmix64_next_unit(rng) * 2.0 - 1.0;
}

/* ================================================================== */
/* Ring Delay Line & Transactional Staged Delay View                  */
/* ================================================================== */

typedef struct {
    double *buf;
    size_t len;
    size_t write_idx;
    size_t max_delay_samples;
} ring_delay_line_t;

static spg_error_t ring_delay_init(ring_delay_line_t *dl, size_t max_delay_samples) {
    size_t alloc_len = 0u;
    if (max_delay_samples > SPG_MAX_STRING_DELAY_SAMPLES) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_add_size(max_delay_samples, 8u, &alloc_len)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    dl->buf = alloc_doubles(alloc_len);
    if (dl->buf == NULL) {
        return SPG_ERR_ALLOC;
    }
    dl->len = alloc_len;
    dl->write_idx = 0u;
    dl->max_delay_samples = max_delay_samples;
    return SPG_OK;
}

static spg_error_t ring_delay_clone(const ring_delay_line_t *src, ring_delay_line_t *dst) {
    size_t bytes = 0u;
    dst->buf = alloc_doubles(src->len);
    if (dst->buf == NULL) {
        return SPG_ERR_ALLOC;
    }
    if (checked_mul_size(src->len, sizeof(double), &bytes)) {
        memcpy(dst->buf, src->buf, bytes);
    }
    dst->len = src->len;
    dst->write_idx = src->write_idx;
    dst->max_delay_samples = src->max_delay_samples;
    return SPG_OK;
}

static int ring_delay_equals(const ring_delay_line_t *a, const ring_delay_line_t *b) {
    size_t i;
    if (a->len != b->len || a->write_idx != b->write_idx ||
        a->max_delay_samples != b->max_delay_samples) {
        return 0;
    }
    for (i = 0u; i < a->len; ++i) {
        if (a->buf[i] != b->buf[i]) {
            return 0;
        }
    }
    return 1;
}

static void ring_delay_free(ring_delay_line_t *dl) {
    zero_and_free_doubles(&dl->buf, dl->len);
    dl->len = 0u;
    dl->write_idx = 0u;
    dl->max_delay_samples = 0u;
}

static void ring_delay_reset(ring_delay_line_t *dl) {
    size_t i;
    for (i = 0u; i < dl->len; ++i) {
        dl->buf[i] = 0.0;
    }
    dl->write_idx = 0u;
}

static void ring_delay_push(ring_delay_line_t *dl, double sample) {
    dl->buf[dl->write_idx] = spg_flush_coeff(sample);
    dl->write_idx = (dl->write_idx + 1u) % dl->len;
}

static double ring_delay_read_int(const ring_delay_line_t *dl, size_t delay_samples) {
    size_t d;
    size_t idx;
    if (delay_samples == 0u) {
        return 0.0;
    }
    d = delay_samples;
    if (d > dl->max_delay_samples + 4u) {
        d = dl->max_delay_samples + 4u;
    }
    idx = (dl->write_idx + dl->len - (d % dl->len)) % dl->len;
    return dl->buf[idx];
}

static void ring_delay_accumulate_energy(const ring_delay_line_t *dl,
                                         size_t active_window,
                                         scaled_sq_accum_t *acc) {
    size_t count = active_window < dl->max_delay_samples ? active_window : dl->max_delay_samples;
    size_t d;
    for (d = 1u; d <= count; ++d) {
        scaled_sq_add(acc, 1.0, ring_delay_read_int(dl, d));
    }
}

static void ring_delay_commit(ring_delay_line_t *dl, const double *staged, size_t count) {
    size_t i;
    for (i = 0u; i < count; ++i) {
        ring_delay_push(dl, staged[i]);
    }
}

typedef struct {
    const ring_delay_line_t *base;
    double *staged;
    size_t len;
    size_t cap;
} staged_delay_view_t;

static spg_error_t staged_view_init(staged_delay_view_t *v,
                                    const ring_delay_line_t *base,
                                    size_t cap) {
    v->base = base;
    v->staged = NULL;
    v->len = 0u;
    v->cap = cap;
    if (cap > 0u) {
        v->staged = alloc_doubles(cap);
        if (v->staged == NULL) {
            return SPG_ERR_ALLOC;
        }
    }
    return SPG_OK;
}

static void staged_view_free(staged_delay_view_t *v) {
    zero_and_free_doubles(&v->staged, v->cap);
    v->len = 0u;
    v->cap = 0u;
    v->base = NULL;
}

static double staged_view_read_int(const staged_delay_view_t *v, size_t delay_samples) {
    if (delay_samples == 0u) {
        return 0.0;
    }
    if (delay_samples <= v->len) {
        return v->staged[v->len - delay_samples];
    }
    return ring_delay_read_int(v->base, delay_samples - v->len);
}

static spg_error_t staged_view_read_lagrange_cubic(const staged_delay_view_t *v,
                                                   double delay_samples,
                                                   double *out) {
    double max_d = (double)v->base->max_delay_samples;
    double d = spg_clamp_d(delay_samples, 1.0, max_d);
    size_t int_d;
    double mu;
    double ym1, y0, y1, y2;

    if (d < 2.0) {
        y0 = staged_view_read_int(v, 1u);
        y1 = staged_view_read_int(v, 2u);
        return convex_mix(y0, y1, d - 1.0, out);
    }
    int_d = (size_t)spg_floor(d);
    mu = d - (double)int_d;
    if (mu == 0.0) {
        return spg_flush_denormal(staged_view_read_int(v, int_d), out);
    }
    ym1 = staged_view_read_int(v, int_d - 1u);
    y0 = staged_view_read_int(v, int_d);
    y1 = staged_view_read_int(v, int_d + 1u);
    y2 = staged_view_read_int(v, int_d + 2u);
    return lagrange_cubic_interp(ym1, y0, y1, y2, mu, out);
}

static spg_error_t staged_view_push(staged_delay_view_t *v, double sample) {
    double clean = 0.0;
    spg_error_t err = spg_flush_denormal(sample, &clean);
    if (err != SPG_OK) {
        return err;
    }
    if (v->len >= v->cap) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    v->staged[v->len++] = clean;
    return SPG_OK;
}

/* ================================================================== */
/* Shared String / Waveguide Tuning & Pluck Helpers                   */
/* ================================================================== */

typedef struct {
    size_t active_int_delay;
    double frac_delay;
    double thiran_c;
    double total_delay_samples;
} ks_tuning_t;

static spg_error_t resolve_min_freq(double sample_rate_hz,
                                    double initial_freq_hz,
                                    int has_min_frequency_hz,
                                    double min_frequency_hz_in,
                                    double *out_min_freq,
                                    size_t *out_max_delay_samples) {
    double hard_floor = spg_max_d(sample_rate_hz / (double)SPG_MAX_STRING_DELAY_SAMPLES, 1.0e-5);
    double max_hz = SPG_NYQUIST_GUARD_RATIO * sample_rate_hz;
    double min_freq;
    double raw_max;
    size_t max_delay_samples = 0u;
    spg_error_t err = spg_validate_nyquist_freq(initial_freq_hz, sample_rate_hz, hard_floor);
    if (err != SPG_OK) {
        return err;
    }
    if (has_min_frequency_hz) {
        err = spg_validate_nyquist_freq(min_frequency_hz_in, sample_rate_hz, hard_floor);
        if (err != SPG_OK) {
            return err;
        }
        if (min_frequency_hz_in > initial_freq_hz) {
            return SPG_ERR_OUT_OF_RANGE;
        }
        min_freq = min_frequency_hz_in;
    } else {
        double candidate = spg_min_d(10.0, spg_min_d(initial_freq_hz * 0.5, 0.25 * sample_rate_hz));
        candidate = spg_max_d(candidate, hard_floor);
        min_freq = spg_min_d(candidate, max_hz * 0.99);
    }

    raw_max = spg_ceil(sample_rate_hz / min_freq);
    if (!size_from_nonneg_double(raw_max, &max_delay_samples)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (max_delay_samples < 4u) {
        max_delay_samples = 4u;
    }
    if (max_delay_samples > SPG_MAX_STRING_DELAY_SAMPLES) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    *out_min_freq = min_freq;
    *out_max_delay_samples = max_delay_samples;
    return SPG_OK;
}

static spg_error_t resolve_lowpass_pole(double sample_rate_hz,
                                        double brightness,
                                        int has_bridge_cutoff_hz,
                                        double bridge_cutoff_hz,
                                        double *out_lp_pole) {
    spg_error_t err = spg_validate_range(brightness, 0.0, 1.0);
    if (err != SPG_OK) {
        return err;
    }
    if (has_bridge_cutoff_hz) {
        double min_hz = spg_max_d(1.0e-6 * sample_rate_hz, 1.0e-4);
        err = spg_validate_nyquist_freq(bridge_cutoff_hz, sample_rate_hz, min_hz);
        if (err != SPG_OK) {
            return err;
        }
        *out_lp_pole = spg_lowpass_pole_from_hz(bridge_cutoff_hz, sample_rate_hz);
    } else {
        *out_lp_pole = spg_flush_coeff((1.0 - brightness) * 0.90);
    }
    return SPG_OK;
}

static double compute_lowpass_phase_delay(double lp_pole, double omega) {
    if (lp_pole > 0.0 && omega > 1.0e-9) {
        double s = 0.0;
        double c = 1.0;
        double phase;
        spg_sincos(omega, &s, &c);
        phase = spg_atan2(lp_pole * s, 1.0 - lp_pole * c);
        return spg_max_d(phase / omega, 0.0);
    }
    if (lp_pole > 0.0) {
        return lp_pole / (1.0 - lp_pole);
    }
    return 0.0;
}

static ks_tuning_t compute_ks_tuning(double sample_rate_hz,
                                     double freq_hz,
                                     double lp_pole,
                                     size_t max_delay_samples) {
    ks_tuning_t t;
    double period = sample_rate_hz / freq_hz;
    double omega = SPG_TWO_PI * freq_hz / sample_rate_hz;
    double d_lp = compute_lowpass_phase_delay(lp_pole, omega);
    double d_target = spg_clamp_d(period - d_lp, 1.5, (double)max_delay_samples);
    size_t d_int = (size_t)spg_floor(d_target - 0.5);
    double delta;

    if (d_int < 1u) {
        d_int = 1u;
    }
    if (d_int > max_delay_samples) {
        d_int = max_delay_samples;
    }
    delta = spg_clamp_d(d_target - (double)d_int, 0.5, 1.5);
    t.active_int_delay = d_int;
    t.frac_delay = d_target;
    t.thiran_c = spg_flush_coeff((1.0 - delta) / (1.0 + delta));
    t.total_delay_samples = period;
    return t;
}

static spg_error_t build_comb_pluck_burst(size_t len,
                                          double amplitude,
                                          double pick_position,
                                          double delay_samples,
                                          uint64_t seed,
                                          double **out_buf,
                                          size_t *out_len) {
    size_t n = len < 2u ? 2u : len;
    double *raw = NULL;
    double *out = NULL;
    splitmix64_t rng;
    double sum = 0.0;
    double mean;
    size_t pick_delay;
    size_t i;

    raw = alloc_doubles(n);
    out = alloc_doubles(n);
    if (raw == NULL || out == NULL) {
        zero_and_free_doubles(&raw, n);
        zero_and_free_doubles(&out, n);
        return SPG_ERR_ALLOC;
    }

    splitmix64_init(&rng, seed);
    for (i = 0u; i < n; ++i) {
        double v = splitmix64_next_bipolar(&rng);
        raw[i] = v;
        sum += v;
    }
    mean = sum / (double)n;
    for (i = 0u; i < n; ++i) {
        raw[i] -= mean;
    }

    pick_delay = (size_t)spg_round(pick_position * delay_samples);
    if (pick_delay > n) {
        pick_delay = n;
    }
    for (i = 0u; i < n; ++i) {
        double combed = (pick_delay > 0u && pick_delay < n)
            ? 0.5 * (raw[i] - raw[(i + n - pick_delay) % n])
            : raw[i];
        out[i] = spg_flush_coeff(combed * amplitude);
    }

    zero_and_free_doubles(&raw, n);
    *out_buf = out;
    *out_len = n;
    return SPG_OK;
}

/* ================================================================== */
/* 1. Extended Karplus-Strong Plucked String                          */
/* ================================================================== */

struct spg_karplus_strong {
    double sample_rate_hz;
    double min_frequency_hz;
    double current_freq_hz;
    double target_freq_hz;
    double glide_ratio;
    size_t glide_remaining;
    double damping_gain;
    double lp_pole;
    double pick_position;
    spg_fractional_delay_mode_t fractional_mode;
    ring_delay_line_t delay;
    ring_delay_line_t pick_history;
    ks_tuning_t tuning;
    double ap_state;
    double lp_state;
};

spg_karplus_strong_config_t spg_karplus_strong_default_config(void) {
    spg_karplus_strong_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.frequency_hz = 220.0;
    cfg.has_min_frequency_hz = 0;
    cfg.min_frequency_hz = 0.0;
    cfg.damping_gain = 0.996;
    cfg.brightness = 0.5;
    cfg.has_bridge_cutoff_hz = 0;
    cfg.bridge_cutoff_hz = 0.0;
    cfg.pick_position = 0.25;
    cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;
    cfg.glide_ms = 0.0;
    return cfg;
}

spg_error_t spg_karplus_strong_create(double sample_rate_hz,
                                      const spg_karplus_strong_config_t *config,
                                      spg_karplus_strong_t **out) {
    spg_error_t err;
    double min_frequency_hz = 0.0;
    size_t max_delay_samples = 0u;
    double damping_gain = 0.0;
    double lp_pole = 0.0;
    double pick_position = 0.0;
    size_t glide_tmp = 0u;
    spg_karplus_strong_t *ks = NULL;

    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!valid_fractional_mode(config->fractional_mode)) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    err = spg_validate_sample_rate(sample_rate_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = resolve_min_freq(sample_rate_hz, config->frequency_hz,
                           config->has_min_frequency_hz, config->min_frequency_hz,
                           &min_frequency_hz, &max_delay_samples);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_bridge_gain(config->damping_gain, &damping_gain);
    if (err != SPG_OK) {
        return err;
    }
    err = resolve_lowpass_pole(sample_rate_hz, config->brightness,
                               config->has_bridge_cutoff_hz, config->bridge_cutoff_hz,
                               &lp_pole);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(config->pick_position, 0.0, 1.0);
    if (err != SPG_OK) {
        return err;
    }
    pick_position = spg_canon_zero_d(config->pick_position);

    err = spg_ms_to_samples_checked(config->glide_ms, sample_rate_hz, SIZE_MAX, &glide_tmp);
    if (err != SPG_OK) {
        return err;
    }
    if (config->glide_ms > SPG_MAX_GLIDE_MS) {
        return SPG_ERR_OUT_OF_RANGE;
    }

    ks = (spg_karplus_strong_t *)calloc(1u, sizeof(spg_karplus_strong_t));
    if (ks == NULL) {
        return SPG_ERR_ALLOC;
    }
    err = ring_delay_init(&ks->delay, max_delay_samples);
    if (err != SPG_OK) {
        spg_karplus_strong_destroy(&ks);
        return err;
    }
    err = ring_delay_init(&ks->pick_history, max_delay_samples);
    if (err != SPG_OK) {
        spg_karplus_strong_destroy(&ks);
        return err;
    }

    ks->sample_rate_hz = sample_rate_hz;
    ks->min_frequency_hz = min_frequency_hz;
    ks->current_freq_hz = config->frequency_hz;
    ks->target_freq_hz = config->frequency_hz;
    ks->glide_ratio = 1.0;
    ks->glide_remaining = 0u;
    ks->damping_gain = damping_gain;
    ks->lp_pole = lp_pole;
    ks->pick_position = pick_position;
    ks->fractional_mode = config->fractional_mode;
    ks->tuning = compute_ks_tuning(sample_rate_hz, config->frequency_hz, lp_pole, max_delay_samples);
    ks->ap_state = 0.0;
    ks->lp_state = 0.0;
    *out = ks;
    return SPG_OK;
}

spg_error_t spg_karplus_strong_clone(const spg_karplus_strong_t *src,
                                     spg_karplus_strong_t **out) {
    spg_karplus_strong_t *copy;
    spg_error_t err;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    copy = (spg_karplus_strong_t *)calloc(1u, sizeof(spg_karplus_strong_t));
    if (copy == NULL) {
        return SPG_ERR_ALLOC;
    }
    *copy = *src;
    copy->delay.buf = NULL;
    copy->pick_history.buf = NULL;
    err = ring_delay_clone(&src->delay, &copy->delay);
    if (err != SPG_OK) {
        spg_karplus_strong_destroy(&copy);
        return err;
    }
    err = ring_delay_clone(&src->pick_history, &copy->pick_history);
    if (err != SPG_OK) {
        spg_karplus_strong_destroy(&copy);
        return err;
    }
    *out = copy;
    return SPG_OK;
}

int spg_karplus_strong_equals(const spg_karplus_strong_t *a,
                              const spg_karplus_strong_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return a->sample_rate_hz == b->sample_rate_hz &&
           a->min_frequency_hz == b->min_frequency_hz &&
           a->current_freq_hz == b->current_freq_hz &&
           a->target_freq_hz == b->target_freq_hz &&
           a->glide_ratio == b->glide_ratio &&
           a->glide_remaining == b->glide_remaining &&
           a->damping_gain == b->damping_gain &&
           a->lp_pole == b->lp_pole &&
           a->pick_position == b->pick_position &&
           a->fractional_mode == b->fractional_mode &&
           a->tuning.active_int_delay == b->tuning.active_int_delay &&
           a->tuning.frac_delay == b->tuning.frac_delay &&
           a->tuning.thiran_c == b->tuning.thiran_c &&
           a->tuning.total_delay_samples == b->tuning.total_delay_samples &&
           a->ap_state == b->ap_state &&
           a->lp_state == b->lp_state &&
           ring_delay_equals(&a->delay, &b->delay) &&
           ring_delay_equals(&a->pick_history, &b->pick_history);
}

void spg_karplus_strong_destroy(spg_karplus_strong_t **proc) {
    spg_karplus_strong_t *ks;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    ks = *proc;
    ring_delay_free(&ks->delay);
    ring_delay_free(&ks->pick_history);
    secure_zero_bytes(ks, sizeof(*ks));
    free(ks);
    *proc = NULL;
}

spg_error_t spg_karplus_strong_reset(spg_karplus_strong_t *proc) {
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    ring_delay_reset(&proc->delay);
    ring_delay_reset(&proc->pick_history);
    proc->ap_state = 0.0;
    proc->lp_state = 0.0;
    return SPG_OK;
}

double spg_karplus_strong_sample_rate_hz(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}
double spg_karplus_strong_frequency_hz(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->current_freq_hz : 0.0;
}
double spg_karplus_strong_target_frequency_hz(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->target_freq_hz : 0.0;
}
double spg_karplus_strong_min_frequency_hz(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->min_frequency_hz : 0.0;
}
double spg_karplus_strong_bridge_gain(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->damping_gain : 0.0;
}
double spg_karplus_strong_lowpass_pole(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->lp_pole : 0.0;
}
double spg_karplus_strong_thiran_coeff(const spg_karplus_strong_t *proc) {
    return proc != NULL ? proc->tuning.thiran_c : 0.0;
}

spg_error_t spg_karplus_strong_set_frequency(spg_karplus_strong_t *proc,
                                             double freq_hz, double glide_ms) {
    size_t glide_samples = 0u;
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_nyquist_freq(freq_hz, proc->sample_rate_hz, proc->min_frequency_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(glide_ms, 0.0, SPG_MAX_GLIDE_MS);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_ms_to_samples_checked(glide_ms, proc->sample_rate_hz, SIZE_MAX, &glide_samples);
    if (err != SPG_OK) {
        return err;
    }
    proc->target_freq_hz = freq_hz;
    if (glide_samples == 0u) {
        proc->current_freq_hz = freq_hz;
        proc->glide_ratio = 1.0;
        proc->glide_remaining = 0u;
        proc->tuning = compute_ks_tuning(proc->sample_rate_hz, freq_hz, proc->lp_pole,
                                         proc->delay.max_delay_samples);
    } else {
        proc->glide_ratio = spg_pow_pos(freq_hz / proc->current_freq_hz,
                                        1.0 / (double)glide_samples);
        proc->glide_remaining = glide_samples;
    }
    return SPG_OK;
}

spg_error_t spg_karplus_strong_set_pitch_bend_semitones(spg_karplus_strong_t *proc,
                                                        double base_freq_hz,
                                                        double semitones,
                                                        double glide_ms) {
    spg_error_t err;
    double bent;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_nyquist_freq(base_freq_hz, proc->sample_rate_hz, proc->min_frequency_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(semitones, -SPG_MAX_SEMITONE_BEND, SPG_MAX_SEMITONE_BEND);
    if (err != SPG_OK) {
        return err;
    }
    bent = base_freq_hz * spg_pow_pos(2.0, semitones / 12.0);
    if (!spg_isfinite_d(bent)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    return spg_karplus_strong_set_frequency(proc, bent, glide_ms);
}

spg_error_t spg_karplus_strong_set_pick_position(spg_karplus_strong_t *proc,
                                                 double pick_position) {
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_range(pick_position, 0.0, 1.0);
    if (err != SPG_OK) {
        return err;
    }
    proc->pick_position = spg_canon_zero_d(pick_position);
    return SPG_OK;
}

spg_error_t spg_karplus_strong_set_damping_gain(spg_karplus_strong_t *proc,
                                                double damping_gain) {
    double clean = 0.0;
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_bridge_gain(damping_gain, &clean);
    if (err != SPG_OK) {
        return err;
    }
    proc->damping_gain = clean;
    return SPG_OK;
}

spg_error_t spg_karplus_strong_pluck(spg_karplus_strong_t *proc,
                                     double amplitude, uint64_t seed) {
    double *burst = NULL;
    size_t burst_len = 0u;
    size_t i;
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_range(amplitude, -SPG_MAX_PLUCK_AMPLITUDE, SPG_MAX_PLUCK_AMPLITUDE);
    if (err != SPG_OK) {
        return err;
    }
    err = build_comb_pluck_burst(proc->tuning.active_int_delay, amplitude,
                                 proc->pick_position, proc->tuning.total_delay_samples,
                                 seed, &burst, &burst_len);
    if (err != SPG_OK) {
        return err;
    }
    proc->ap_state = 0.0;
    proc->lp_state = 0.0;
    for (i = 0u; i < burst_len; ++i) {
        ring_delay_push(&proc->delay, burst[i]);
    }
    zero_and_free_doubles(&burst, burst_len);
    return SPG_OK;
}

spg_error_t spg_karplus_strong_pluck_with_excitation(spg_karplus_strong_t *proc,
                                                     const double *excitation,
                                                     size_t num_frames) {
    spg_error_t err;
    staged_delay_view_t delay_view;
    staged_delay_view_t pick_view;
    size_t pick_delay;
    size_t i;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    err = validate_slice_finite(excitation, num_frames);
    if (err != SPG_OK) {
        return err;
    }

    err = staged_view_init(&delay_view, &proc->delay, num_frames);
    if (err != SPG_OK) {
        return err;
    }
    err = staged_view_init(&pick_view, &proc->pick_history, num_frames);
    if (err != SPG_OK) {
        staged_view_free(&delay_view);
        return err;
    }

    pick_delay = (size_t)spg_round(proc->pick_position * proc->tuning.total_delay_samples);
    if (pick_delay > proc->delay.max_delay_samples) {
        pick_delay = proc->delay.max_delay_samples;
    }

    for (i = 0u; i < num_frames; ++i) {
        double x = 0.0;
        double combed;
        double prev;
        double next_val = 0.0;
        err = spg_flush_denormal(excitation[i], &x);
        if (err == SPG_OK) {
            err = staged_view_push(&pick_view, x);
        }
        if (err != SPG_OK) {
            staged_view_free(&delay_view);
            staged_view_free(&pick_view);
            return err;
        }
        if (pick_delay > 0u) {
            combed = 0.5 * x - 0.5 * staged_view_read_int(&pick_view, pick_delay + 1u);
        } else {
            combed = x;
        }
        prev = staged_view_read_int(&delay_view, 1u);
        err = spg_flush_denormal(prev + combed, &next_val);
        if (err == SPG_OK) {
            err = staged_view_push(&delay_view, next_val);
        }
        if (err != SPG_OK) {
            staged_view_free(&delay_view);
            staged_view_free(&pick_view);
            return err;
        }
    }

    ring_delay_commit(&proc->delay, delay_view.staged, delay_view.len);
    ring_delay_commit(&proc->pick_history, pick_view.staged, pick_view.len);
    staged_view_free(&delay_view);
    staged_view_free(&pick_view);
    return SPG_OK;
}

static spg_error_t ks_process_staged(spg_karplus_strong_t *proc,
                                     const double *excitation_opt,
                                     const double *freq_curve_opt,
                                     double *output,
                                     size_t frames) {
    spg_error_t err = SPG_OK;
    double *out_staged = NULL;
    staged_delay_view_t delay_view;
    staged_delay_view_t pick_view;
    double ap_state = proc->ap_state;
    double lp_state = proc->lp_state;
    double current_freq_hz = proc->current_freq_hz;
    double target_freq_hz = proc->target_freq_hz;
    size_t glide_remaining = proc->glide_remaining;
    ks_tuning_t tuning = proc->tuning;
    size_t max_d = proc->delay.max_delay_samples;
    size_t i;
    size_t out_bytes = 0u;

    delay_view.staged = NULL;
    delay_view.cap = 0u;
    pick_view.staged = NULL;
    pick_view.cap = 0u;

    out_staged = alloc_doubles(frames);
    if (out_staged == NULL) {
        return SPG_ERR_ALLOC;
    }
    err = staged_view_init(&delay_view, &proc->delay, frames);
    if (err != SPG_OK) {
        zero_and_free_doubles(&out_staged, frames);
        return err;
    }
    err = staged_view_init(&pick_view, &proc->pick_history, frames);
    if (err != SPG_OK) {
        staged_view_free(&delay_view);
        zero_and_free_doubles(&out_staged, frames);
        return err;
    }

    for (i = 0u; i < frames; ++i) {
        double exc_combed = 0.0;
        double y_ap = 0.0;
        double lp_next = 0.0;
        double fb = 0.0;
        double next_in = 0.0;

        if (freq_curve_opt != NULL) {
            current_freq_hz = freq_curve_opt[i];
            target_freq_hz = freq_curve_opt[i];
            glide_remaining = 0u;
            tuning = compute_ks_tuning(proc->sample_rate_hz, current_freq_hz, proc->lp_pole, max_d);
        } else if (glide_remaining > 0u) {
            glide_remaining -= 1u;
            if (glide_remaining == 0u) {
                current_freq_hz = target_freq_hz;
            } else {
                current_freq_hz = spg_clamp_d(current_freq_hz * proc->glide_ratio,
                                              proc->min_frequency_hz,
                                              SPG_NYQUIST_GUARD_RATIO * proc->sample_rate_hz);
            }
            tuning = compute_ks_tuning(proc->sample_rate_hz, current_freq_hz, proc->lp_pole, max_d);
        }

        if (excitation_opt != NULL) {
            double raw_exc = 0.0;
            size_t pick_d;
            err = spg_flush_denormal(excitation_opt[i], &raw_exc);
            if (err == SPG_OK) {
                err = staged_view_push(&pick_view, raw_exc);
            }
            if (err != SPG_OK) {
                goto cleanup_err;
            }
            pick_d = (size_t)spg_round(proc->pick_position * tuning.total_delay_samples);
            if (pick_d > max_d) {
                pick_d = max_d;
            }
            if (pick_d > 0u) {
                err = spg_flush_denormal(
                    0.5 * raw_exc - 0.5 * staged_view_read_int(&pick_view, pick_d + 1u),
                    &exc_combed);
                if (err != SPG_OK) {
                    goto cleanup_err;
                }
            } else {
                exc_combed = raw_exc;
            }
        }

        if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
            double x_d = staged_view_read_int(&delay_view, tuning.active_int_delay);
            double w = 0.0;
            err = spg_flush_denormal(x_d - tuning.thiran_c * ap_state, &w);
            if (err == SPG_OK) {
                err = spg_flush_denormal(tuning.thiran_c * w + ap_state, &y_ap);
            }
            if (err != SPG_OK) {
                goto cleanup_err;
            }
            ap_state = w;
        } else {
            err = staged_view_read_lagrange_cubic(&delay_view, tuning.frac_delay, &y_ap);
            if (err != SPG_OK) {
                goto cleanup_err;
            }
        }

        if (proc->lp_pole > 0.0) {
            err = spg_flush_denormal((1.0 - proc->lp_pole) * y_ap + proc->lp_pole * lp_state,
                                     &lp_next);
            if (err != SPG_OK) {
                goto cleanup_err;
            }
        } else {
            lp_next = y_ap;
        }
        lp_state = lp_next;

        err = spg_flush_denormal(proc->damping_gain * lp_next, &fb);
        if (err == SPG_OK) {
            err = spg_flush_denormal(fb + exc_combed, &next_in);
        }
        if (err == SPG_OK) {
            err = staged_view_push(&delay_view, next_in);
        }
        if (err != SPG_OK) {
            goto cleanup_err;
        }
        out_staged[i] = y_ap;
    }

    ring_delay_commit(&proc->delay, delay_view.staged, delay_view.len);
    ring_delay_commit(&proc->pick_history, pick_view.staged, pick_view.len);
    proc->ap_state = ap_state;
    proc->lp_state = lp_state;
    proc->current_freq_hz = current_freq_hz;
    proc->target_freq_hz = target_freq_hz;
    proc->glide_remaining = glide_remaining;
    if (glide_remaining == 0u) {
        proc->glide_ratio = 1.0;
    }
    proc->tuning = tuning;
    if (checked_mul_size(frames, sizeof(double), &out_bytes)) {
        memcpy(output, out_staged, out_bytes);
    }

cleanup_err:
    staged_view_free(&delay_view);
    staged_view_free(&pick_view);
    zero_and_free_doubles(&out_staged, frames);
    return err;
}

spg_error_t spg_karplus_strong_process_block(spg_karplus_strong_t *proc,
                                             const double *excitation_opt,
                                             double *output,
                                             size_t num_frames) {
    spg_error_t err;
    size_t bytes = 0u;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    if (output == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (excitation_opt != NULL) {
        if (!checked_mul_size(num_frames, sizeof(double), &bytes)) {
            return SPG_ERR_CHECKED_OVERFLOW;
        }
        if (buffers_overlap(excitation_opt, bytes, output, bytes)) {
            return SPG_ERR_SHAPE_MISMATCH;
        }
        err = validate_slice_finite(excitation_opt, num_frames);
        if (err != SPG_OK) {
            return err;
        }
    }
    return ks_process_staged(proc, excitation_opt, NULL, output, num_frames);
}

spg_error_t spg_karplus_strong_process_block_with_freq(spg_karplus_strong_t *proc,
                                                       const double *freq_hz_curve,
                                                       const double *excitation_opt,
                                                       double *output,
                                                       size_t num_frames) {
    spg_error_t err;
    size_t i;
    size_t bytes = 0u;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    if (freq_hz_curve == NULL || output == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(num_frames, sizeof(double), &bytes)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (buffers_overlap(freq_hz_curve, bytes, output, bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    if (excitation_opt != NULL && buffers_overlap(excitation_opt, bytes, output, bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    for (i = 0u; i < num_frames; ++i) {
        err = spg_validate_nyquist_freq(freq_hz_curve[i], proc->sample_rate_hz,
                                        proc->min_frequency_hz);
        if (err != SPG_OK) {
            return err;
        }
    }
    if (excitation_opt != NULL) {
        err = validate_slice_finite(excitation_opt, num_frames);
        if (err != SPG_OK) {
            return err;
        }
    }
    return ks_process_staged(proc, excitation_opt, freq_hz_curve, output, num_frames);
}

double spg_karplus_strong_total_energy_sq(const spg_karplus_strong_t *proc) {
    scaled_sq_accum_t acc;
    size_t active_window;
    if (proc == NULL) {
        return 0.0;
    }
    acc.scale = 0.0;
    acc.scaled_sum = 0.0;
    if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
        active_window = proc->tuning.active_int_delay;
    } else {
        active_window = (size_t)spg_floor(proc->tuning.frac_delay) + 2u;
    }
    ring_delay_accumulate_energy(&proc->delay, active_window, &acc);
    if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
        double w_ap = 1.0 - proc->tuning.thiran_c * proc->tuning.thiran_c;
        scaled_sq_add(&acc, w_ap, proc->ap_state);
    }
    if (proc->lp_pole > 0.0) {
        double w_lp = proc->lp_pole / (1.0 - proc->lp_pole);
        scaled_sq_add(&acc, w_lp, proc->lp_state);
    }
    return scaled_sq_finish(&acc);
}

/* ================================================================== */
/* 2. Bidirectional Digital Waveguide                                 */
/* ================================================================== */

typedef struct {
    size_t right_int;
    size_t left_int;
    double left_frac;
    double d_target;
    double thiran_c;
    double total_delay_samples;
} bi_tuning_t;

static bi_tuning_t compute_bi_tuning(double sample_rate_hz,
                                     double freq_hz,
                                     double lp_pole,
                                     size_t max_half_delay) {
    bi_tuning_t t;
    double period = sample_rate_hz / freq_hz;
    double omega = SPG_TWO_PI * freq_hz / sample_rate_hz;
    double d_lp = compute_lowpass_phase_delay(lp_pole, omega);
    double d_target = spg_clamp_d(period - d_lp, 1.5, (double)(max_half_delay * 2u));
    size_t right_int = (size_t)spg_floor(d_target * 0.5);
    double left_total;
    size_t left_int;
    double delta;

    if (right_int < 1u) {
        right_int = 1u;
    }
    if (right_int > max_half_delay) {
        right_int = max_half_delay;
    }
    left_total = spg_clamp_d(d_target - (double)right_int, 0.5, (double)max_half_delay);
    if (left_total >= 1.5) {
        left_int = (size_t)spg_floor(left_total - 0.5);
        if (left_int > max_half_delay) {
            left_int = max_half_delay;
        }
    } else {
        left_int = 0u;
    }
    delta = spg_clamp_d(left_total - (double)left_int, 0.5, 1.5);
    t.right_int = right_int;
    t.left_int = left_int;
    t.left_frac = left_total;
    t.d_target = d_target;
    t.thiran_c = spg_flush_coeff((1.0 - delta) / (1.0 + delta));
    t.total_delay_samples = period;
    return t;
}

struct spg_bidirectional_waveguide {
    double sample_rate_hz;
    double min_frequency_hz;
    double current_freq_hz;
    double target_freq_hz;
    double glide_ratio;
    size_t glide_remaining;
    double bridge_damping_gain;
    double nut_reflection_gain;
    double lp_pole;
    double pick_position;
    double pickup_position;
    spg_fractional_delay_mode_t fractional_mode;
    ring_delay_line_t right_line;
    ring_delay_line_t left_line;
    ring_delay_line_t pick_history;
    bi_tuning_t tuning;
    double ap_state;
    double lp_state;
};

spg_bidirectional_waveguide_config_t spg_bidirectional_waveguide_default_config(void) {
    spg_bidirectional_waveguide_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.frequency_hz = 220.0;
    cfg.has_min_frequency_hz = 0;
    cfg.min_frequency_hz = 0.0;
    cfg.bridge_damping_gain = 0.995;
    cfg.nut_reflection_gain = -1.0;
    cfg.brightness = 0.6;
    cfg.has_bridge_cutoff_hz = 0;
    cfg.bridge_cutoff_hz = 0.0;
    cfg.pick_position = 0.25;
    cfg.pickup_position = 0.15;
    cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;
    cfg.glide_ms = 0.0;
    return cfg;
}

spg_error_t spg_bidirectional_waveguide_create(
    double sample_rate_hz,
    const spg_bidirectional_waveguide_config_t *config,
    spg_bidirectional_waveguide_t **out) {
    spg_error_t err;
    double min_frequency_hz = 0.0;
    size_t max_total_delay = 0u;
    size_t max_half_delay = 0u;
    double bridge_damping_gain = 0.0;
    double nut_reflection_gain = 0.0;
    double lp_pole = 0.0;
    double pick_position = 0.0;
    double pickup_position = 0.0;
    size_t glide_tmp = 0u;
    spg_bidirectional_waveguide_t *wg = NULL;

    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!valid_fractional_mode(config->fractional_mode)) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    err = spg_validate_sample_rate(sample_rate_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = resolve_min_freq(sample_rate_hz, config->frequency_hz,
                           config->has_min_frequency_hz, config->min_frequency_hz,
                           &min_frequency_hz, &max_total_delay);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_bridge_gain(config->bridge_damping_gain, &bridge_damping_gain);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(config->nut_reflection_gain, -1.0, 1.0);
    if (err != SPG_OK) {
        return err;
    }
    nut_reflection_gain = spg_flush_coeff(config->nut_reflection_gain);

    err = resolve_lowpass_pole(sample_rate_hz, config->brightness,
                               config->has_bridge_cutoff_hz, config->bridge_cutoff_hz,
                               &lp_pole);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(config->pick_position, 0.0, 1.0);
    if (err != SPG_OK) {
        return err;
    }
    pick_position = spg_canon_zero_d(config->pick_position);

    err = spg_validate_range(config->pickup_position, 0.0, 1.0);
    if (err != SPG_OK) {
        return err;
    }
    pickup_position = spg_canon_zero_d(config->pickup_position);

    err = spg_ms_to_samples_checked(config->glide_ms, sample_rate_hz, SIZE_MAX, &glide_tmp);
    if (err != SPG_OK) {
        return err;
    }
    if (config->glide_ms > SPG_MAX_GLIDE_MS) {
        return SPG_ERR_OUT_OF_RANGE;
    }

    max_half_delay = (max_total_delay + 1u) / 2u;
    if (max_half_delay < 4u) {
        max_half_delay = 4u;
    }

    wg = (spg_bidirectional_waveguide_t *)calloc(1u, sizeof(spg_bidirectional_waveguide_t));
    if (wg == NULL) {
        return SPG_ERR_ALLOC;
    }
    err = ring_delay_init(&wg->right_line, max_half_delay);
    if (err != SPG_OK) {
        spg_bidirectional_waveguide_destroy(&wg);
        return err;
    }
    err = ring_delay_init(&wg->left_line, max_half_delay);
    if (err != SPG_OK) {
        spg_bidirectional_waveguide_destroy(&wg);
        return err;
    }
    err = ring_delay_init(&wg->pick_history, max_total_delay);
    if (err != SPG_OK) {
        spg_bidirectional_waveguide_destroy(&wg);
        return err;
    }

    wg->sample_rate_hz = sample_rate_hz;
    wg->min_frequency_hz = min_frequency_hz;
    wg->current_freq_hz = config->frequency_hz;
    wg->target_freq_hz = config->frequency_hz;
    wg->glide_ratio = 1.0;
    wg->glide_remaining = 0u;
    wg->bridge_damping_gain = bridge_damping_gain;
    wg->nut_reflection_gain = nut_reflection_gain;
    wg->lp_pole = lp_pole;
    wg->pick_position = pick_position;
    wg->pickup_position = pickup_position;
    wg->fractional_mode = config->fractional_mode;
    wg->tuning = compute_bi_tuning(sample_rate_hz, config->frequency_hz, lp_pole, max_half_delay);
    wg->ap_state = 0.0;
    wg->lp_state = 0.0;
    *out = wg;
    return SPG_OK;
}

spg_error_t spg_bidirectional_waveguide_clone(const spg_bidirectional_waveguide_t *src,
                                              spg_bidirectional_waveguide_t **out) {
    spg_bidirectional_waveguide_t *copy;
    spg_error_t err;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    copy = (spg_bidirectional_waveguide_t *)calloc(1u, sizeof(spg_bidirectional_waveguide_t));
    if (copy == NULL) {
        return SPG_ERR_ALLOC;
    }
    *copy = *src;
    copy->right_line.buf = NULL;
    copy->left_line.buf = NULL;
    copy->pick_history.buf = NULL;
    err = ring_delay_clone(&src->right_line, &copy->right_line);
    if (err != SPG_OK) {
        spg_bidirectional_waveguide_destroy(&copy);
        return err;
    }
    err = ring_delay_clone(&src->left_line, &copy->left_line);
    if (err != SPG_OK) {
        spg_bidirectional_waveguide_destroy(&copy);
        return err;
    }
    err = ring_delay_clone(&src->pick_history, &copy->pick_history);
    if (err != SPG_OK) {
        spg_bidirectional_waveguide_destroy(&copy);
        return err;
    }
    *out = copy;
    return SPG_OK;
}

int spg_bidirectional_waveguide_equals(const spg_bidirectional_waveguide_t *a,
                                       const spg_bidirectional_waveguide_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return a->sample_rate_hz == b->sample_rate_hz &&
           a->min_frequency_hz == b->min_frequency_hz &&
           a->current_freq_hz == b->current_freq_hz &&
           a->target_freq_hz == b->target_freq_hz &&
           a->glide_ratio == b->glide_ratio &&
           a->glide_remaining == b->glide_remaining &&
           a->bridge_damping_gain == b->bridge_damping_gain &&
           a->nut_reflection_gain == b->nut_reflection_gain &&
           a->lp_pole == b->lp_pole &&
           a->pick_position == b->pick_position &&
           a->pickup_position == b->pickup_position &&
           a->fractional_mode == b->fractional_mode &&
           a->tuning.right_int == b->tuning.right_int &&
           a->tuning.left_int == b->tuning.left_int &&
           a->tuning.left_frac == b->tuning.left_frac &&
           a->tuning.d_target == b->tuning.d_target &&
           a->tuning.thiran_c == b->tuning.thiran_c &&
           a->tuning.total_delay_samples == b->tuning.total_delay_samples &&
           a->ap_state == b->ap_state &&
           a->lp_state == b->lp_state &&
           ring_delay_equals(&a->right_line, &b->right_line) &&
           ring_delay_equals(&a->left_line, &b->left_line) &&
           ring_delay_equals(&a->pick_history, &b->pick_history);
}

void spg_bidirectional_waveguide_destroy(spg_bidirectional_waveguide_t **proc) {
    spg_bidirectional_waveguide_t *wg;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    wg = *proc;
    ring_delay_free(&wg->right_line);
    ring_delay_free(&wg->left_line);
    ring_delay_free(&wg->pick_history);
    secure_zero_bytes(wg, sizeof(*wg));
    free(wg);
    *proc = NULL;
}

spg_error_t spg_bidirectional_waveguide_reset(spg_bidirectional_waveguide_t *proc) {
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    ring_delay_reset(&proc->right_line);
    ring_delay_reset(&proc->left_line);
    ring_delay_reset(&proc->pick_history);
    proc->ap_state = 0.0;
    proc->lp_state = 0.0;
    return SPG_OK;
}

double spg_bidirectional_waveguide_sample_rate_hz(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}
double spg_bidirectional_waveguide_frequency_hz(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->current_freq_hz : 0.0;
}
double spg_bidirectional_waveguide_target_frequency_hz(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->target_freq_hz : 0.0;
}
double spg_bidirectional_waveguide_min_frequency_hz(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->min_frequency_hz : 0.0;
}
double spg_bidirectional_waveguide_bridge_gain(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->bridge_damping_gain : 0.0;
}
double spg_bidirectional_waveguide_nut_reflection_gain(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->nut_reflection_gain : 0.0;
}
double spg_bidirectional_waveguide_lowpass_pole(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->lp_pole : 0.0;
}
double spg_bidirectional_waveguide_thiran_coeff(const spg_bidirectional_waveguide_t *proc) {
    return proc != NULL ? proc->tuning.thiran_c : 0.0;
}

spg_error_t spg_bidirectional_waveguide_set_frequency(spg_bidirectional_waveguide_t *proc,
                                                      double freq_hz, double glide_ms) {
    size_t glide_samples = 0u;
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_nyquist_freq(freq_hz, proc->sample_rate_hz, proc->min_frequency_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(glide_ms, 0.0, SPG_MAX_GLIDE_MS);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_ms_to_samples_checked(glide_ms, proc->sample_rate_hz, SIZE_MAX, &glide_samples);
    if (err != SPG_OK) {
        return err;
    }
    proc->target_freq_hz = freq_hz;
    if (glide_samples == 0u) {
        proc->current_freq_hz = freq_hz;
        proc->glide_ratio = 1.0;
        proc->glide_remaining = 0u;
        proc->tuning = compute_bi_tuning(proc->sample_rate_hz, freq_hz, proc->lp_pole,
                                         proc->right_line.max_delay_samples);
    } else {
        proc->glide_ratio = spg_pow_pos(freq_hz / proc->current_freq_hz,
                                        1.0 / (double)glide_samples);
        proc->glide_remaining = glide_samples;
    }
    return SPG_OK;
}

spg_error_t spg_bidirectional_waveguide_set_pitch_bend_semitones(
    spg_bidirectional_waveguide_t *proc,
    double base_freq_hz,
    double semitones,
    double glide_ms) {
    spg_error_t err;
    double bent;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_nyquist_freq(base_freq_hz, proc->sample_rate_hz, proc->min_frequency_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = spg_validate_range(semitones, -SPG_MAX_SEMITONE_BEND, SPG_MAX_SEMITONE_BEND);
    if (err != SPG_OK) {
        return err;
    }
    bent = base_freq_hz * spg_pow_pos(2.0, semitones / 12.0);
    if (!spg_isfinite_d(bent)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    return spg_bidirectional_waveguide_set_frequency(proc, bent, glide_ms);
}

spg_error_t spg_bidirectional_waveguide_pluck(spg_bidirectional_waveguide_t *proc,
                                              double amplitude, uint64_t seed) {
    size_t r_len;
    size_t l_len;
    size_t total_len;
    double *burst = NULL;
    size_t burst_len = 0u;
    size_t i;
    spg_error_t err;

    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_range(amplitude, -SPG_MAX_PLUCK_AMPLITUDE, SPG_MAX_PLUCK_AMPLITUDE);
    if (err != SPG_OK) {
        return err;
    }
    r_len = proc->tuning.right_int < 1u ? 1u : proc->tuning.right_int;
    l_len = proc->tuning.left_int;
    total_len = r_len + l_len;
    if (total_len < 2u) {
        total_len = 2u;
    }
    err = build_comb_pluck_burst(total_len, 0.5 * amplitude, proc->pick_position,
                                 proc->tuning.total_delay_samples, seed,
                                 &burst, &burst_len);
    if (err != SPG_OK) {
        return err;
    }
    proc->ap_state = 0.0;
    proc->lp_state = 0.0;
    ring_delay_reset(&proc->right_line);
    ring_delay_reset(&proc->left_line);
    for (i = 0u; i < r_len; ++i) {
        ring_delay_push(&proc->right_line, burst[i]);
    }
    for (i = 0u; i < l_len; ++i) {
        ring_delay_push(&proc->left_line, -burst[r_len + i]);
    }
    zero_and_free_doubles(&burst, burst_len);
    return SPG_OK;
}

static spg_error_t wg_process_staged(spg_bidirectional_waveguide_t *proc,
                                     const double *excitation_opt,
                                     const double *freq_curve_opt,
                                     double *output,
                                     size_t frames) {
    spg_error_t err = SPG_OK;
    double *out_staged = NULL;
    staged_delay_view_t right_view;
    staged_delay_view_t left_view;
    staged_delay_view_t pick_view;
    double ap_state = proc->ap_state;
    double lp_state = proc->lp_state;
    double current_freq_hz = proc->current_freq_hz;
    double target_freq_hz = proc->target_freq_hz;
    size_t glide_remaining = proc->glide_remaining;
    bi_tuning_t tuning = proc->tuning;
    size_t max_half = proc->right_line.max_delay_samples;
    size_t max_pick = proc->pick_history.max_delay_samples;
    size_t i;
    size_t out_bytes = 0u;

    right_view.staged = NULL;
    right_view.cap = 0u;
    left_view.staged = NULL;
    left_view.cap = 0u;
    pick_view.staged = NULL;
    pick_view.cap = 0u;

    out_staged = alloc_doubles(frames);
    if (out_staged == NULL) {
        return SPG_ERR_ALLOC;
    }
    err = staged_view_init(&right_view, &proc->right_line, frames);
    if (err != SPG_OK) {
        zero_and_free_doubles(&out_staged, frames);
        return err;
    }
    err = staged_view_init(&left_view, &proc->left_line, frames);
    if (err != SPG_OK) {
        staged_view_free(&right_view);
        zero_and_free_doubles(&out_staged, frames);
        return err;
    }
    err = staged_view_init(&pick_view, &proc->pick_history, frames);
    if (err != SPG_OK) {
        staged_view_free(&left_view);
        staged_view_free(&right_view);
        zero_and_free_doubles(&out_staged, frames);
        return err;
    }

    for (i = 0u; i < frames; ++i) {
        double exc = 0.0;
        double x_r;
        double y_ap = 0.0;
        double lp_next = 0.0;
        double bridge_reflected = 0.0;
        double x_l = 0.0;
        double nut_reflected = 0.0;
        double right_in = 0.0;
        double left_in = 0.0;
        size_t pickup_r_tap;
        double pickup_r;
        double pickup_l;
        double out_sample = 0.0;

        if (freq_curve_opt != NULL) {
            current_freq_hz = freq_curve_opt[i];
            target_freq_hz = freq_curve_opt[i];
            glide_remaining = 0u;
            tuning = compute_bi_tuning(proc->sample_rate_hz, current_freq_hz,
                                       proc->lp_pole, max_half);
        } else if (glide_remaining > 0u) {
            glide_remaining -= 1u;
            if (glide_remaining == 0u) {
                current_freq_hz = target_freq_hz;
            } else {
                current_freq_hz = spg_clamp_d(current_freq_hz * proc->glide_ratio,
                                              proc->min_frequency_hz,
                                              SPG_NYQUIST_GUARD_RATIO * proc->sample_rate_hz);
            }
            tuning = compute_bi_tuning(proc->sample_rate_hz, current_freq_hz,
                                       proc->lp_pole, max_half);
        }

        if (excitation_opt != NULL) {
            double raw_exc = 0.0;
            size_t pick_d;
            err = spg_flush_denormal(excitation_opt[i], &raw_exc);
            if (err == SPG_OK) {
                err = staged_view_push(&pick_view, raw_exc);
            }
            if (err != SPG_OK) {
                goto cleanup_err;
            }
            pick_d = (size_t)spg_round(proc->pick_position * tuning.total_delay_samples);
            if (pick_d > max_pick) {
                pick_d = max_pick;
            }
            if (pick_d > 0u) {
                err = spg_flush_denormal(
                    0.5 * raw_exc - 0.5 * staged_view_read_int(&pick_view, pick_d + 1u),
                    &exc);
                if (err != SPG_OK) {
                    goto cleanup_err;
                }
            } else {
                exc = raw_exc;
            }
        }

        x_r = staged_view_read_int(&right_view, tuning.right_int);
        if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
            double w = 0.0;
            err = spg_flush_denormal(x_r - tuning.thiran_c * ap_state, &w);
            if (err == SPG_OK) {
                err = spg_flush_denormal(tuning.thiran_c * w + ap_state, &y_ap);
            }
            if (err != SPG_OK) {
                goto cleanup_err;
            }
            ap_state = w;
        } else {
            if (tuning.left_int >= 1u) {
                y_ap = x_r;
            } else {
                err = staged_view_read_lagrange_cubic(&right_view, tuning.d_target, &y_ap);
                if (err != SPG_OK) {
                    goto cleanup_err;
                }
            }
        }

        if (proc->lp_pole > 0.0) {
            err = spg_flush_denormal((1.0 - proc->lp_pole) * y_ap + proc->lp_pole * lp_state,
                                     &lp_next);
            if (err != SPG_OK) {
                goto cleanup_err;
            }
        } else {
            lp_next = y_ap;
        }
        lp_state = lp_next;

        err = spg_flush_denormal(-proc->bridge_damping_gain * lp_next, &bridge_reflected);
        if (err != SPG_OK) {
            goto cleanup_err;
        }

        if (tuning.left_int > 0u) {
            if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
                x_l = staged_view_read_int(&left_view, tuning.left_int);
            } else {
                err = staged_view_read_lagrange_cubic(&left_view, tuning.left_frac, &x_l);
                if (err != SPG_OK) {
                    goto cleanup_err;
                }
            }
        } else {
            x_l = bridge_reflected;
        }

        err = spg_flush_denormal(proc->nut_reflection_gain * x_l, &nut_reflected);
        if (err == SPG_OK) {
            err = spg_flush_denormal(nut_reflected + 0.5 * exc, &right_in);
        }
        if (err == SPG_OK) {
            err = spg_flush_denormal(bridge_reflected + 0.5 * exc, &left_in);
        }
        if (err != SPG_OK) {
            goto cleanup_err;
        }

        pickup_r_tap = (size_t)spg_round(proc->pickup_position * (double)tuning.right_int);
        if (pickup_r_tap < 1u) {
            pickup_r_tap = 1u;
        }
        if (pickup_r_tap > tuning.right_int) {
            pickup_r_tap = tuning.right_int;
        }
        pickup_r = staged_view_read_int(&right_view, pickup_r_tap);
        if (tuning.left_int > 0u) {
            size_t l_tap = (size_t)spg_round((1.0 - proc->pickup_position) * (double)tuning.left_int);
            if (l_tap < 1u) {
                l_tap = 1u;
            }
            if (l_tap > tuning.left_int) {
                l_tap = tuning.left_int;
            }
            pickup_l = staged_view_read_int(&left_view, l_tap);
        } else {
            pickup_l = bridge_reflected;
        }
        err = spg_flush_denormal(pickup_r + pickup_l, &out_sample);
        if (err == SPG_OK) {
            err = staged_view_push(&right_view, right_in);
        }
        if (err == SPG_OK) {
            err = staged_view_push(&left_view, tuning.left_int > 0u ? left_in : 0.0);
        }
        if (err != SPG_OK) {
            goto cleanup_err;
        }
        out_staged[i] = out_sample;
    }

    ring_delay_commit(&proc->right_line, right_view.staged, right_view.len);
    ring_delay_commit(&proc->left_line, left_view.staged, left_view.len);
    ring_delay_commit(&proc->pick_history, pick_view.staged, pick_view.len);
    proc->ap_state = ap_state;
    proc->lp_state = lp_state;
    proc->current_freq_hz = current_freq_hz;
    proc->target_freq_hz = target_freq_hz;
    proc->glide_remaining = glide_remaining;
    if (glide_remaining == 0u) {
        proc->glide_ratio = 1.0;
    }
    proc->tuning = tuning;
    if (checked_mul_size(frames, sizeof(double), &out_bytes)) {
        memcpy(output, out_staged, out_bytes);
    }

cleanup_err:
    staged_view_free(&pick_view);
    staged_view_free(&left_view);
    staged_view_free(&right_view);
    zero_and_free_doubles(&out_staged, frames);
    return err;
}

spg_error_t spg_bidirectional_waveguide_process_block(spg_bidirectional_waveguide_t *proc,
                                                      const double *excitation_opt,
                                                      double *output,
                                                      size_t num_frames) {
    spg_error_t err;
    size_t bytes = 0u;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    if (output == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (excitation_opt != NULL) {
        if (!checked_mul_size(num_frames, sizeof(double), &bytes)) {
            return SPG_ERR_CHECKED_OVERFLOW;
        }
        if (buffers_overlap(excitation_opt, bytes, output, bytes)) {
            return SPG_ERR_SHAPE_MISMATCH;
        }
        err = validate_slice_finite(excitation_opt, num_frames);
        if (err != SPG_OK) {
            return err;
        }
    }
    return wg_process_staged(proc, excitation_opt, NULL, output, num_frames);
}

spg_error_t spg_bidirectional_waveguide_process_block_with_freq(
    spg_bidirectional_waveguide_t *proc,
    const double *freq_hz_curve,
    const double *excitation_opt,
    double *output,
    size_t num_frames) {
    spg_error_t err;
    size_t i;
    size_t bytes = 0u;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    if (freq_hz_curve == NULL || output == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(num_frames, sizeof(double), &bytes)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (buffers_overlap(freq_hz_curve, bytes, output, bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    if (excitation_opt != NULL && buffers_overlap(excitation_opt, bytes, output, bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    for (i = 0u; i < num_frames; ++i) {
        err = spg_validate_nyquist_freq(freq_hz_curve[i], proc->sample_rate_hz,
                                        proc->min_frequency_hz);
        if (err != SPG_OK) {
            return err;
        }
    }
    if (excitation_opt != NULL) {
        err = validate_slice_finite(excitation_opt, num_frames);
        if (err != SPG_OK) {
            return err;
        }
    }
    return wg_process_staged(proc, excitation_opt, freq_hz_curve, output, num_frames);
}

double spg_bidirectional_waveguide_total_energy_sq(const spg_bidirectional_waveguide_t *proc) {
    scaled_sq_accum_t acc;
    size_t right_window;
    size_t left_window;
    if (proc == NULL) {
        return 0.0;
    }
    acc.scale = 0.0;
    acc.scaled_sum = 0.0;
    if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
        right_window = proc->tuning.right_int;
    } else if (proc->tuning.left_int > 0u) {
        right_window = proc->tuning.right_int;
    } else {
        right_window = (size_t)spg_floor(proc->tuning.d_target) + 2u;
    }
    ring_delay_accumulate_energy(&proc->right_line, right_window, &acc);

    if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
        left_window = proc->tuning.left_int;
    } else if (proc->tuning.left_int > 0u) {
        left_window = (size_t)spg_floor(proc->tuning.left_frac) + 2u;
    } else {
        left_window = 0u;
    }
    if (left_window > 0u) {
        ring_delay_accumulate_energy(&proc->left_line, left_window, &acc);
    }

    if (proc->fractional_mode == SPG_FRAC_THIRAN_ALLPASS) {
        double w_ap = 1.0 - proc->tuning.thiran_c * proc->tuning.thiran_c;
        scaled_sq_add(&acc, w_ap, proc->ap_state);
    }
    if (proc->lp_pole > 0.0) {
        double w_lp = proc->lp_pole / (1.0 - proc->lp_pole);
        scaled_sq_add(&acc, w_lp, proc->lp_state);
    }
    return scaled_sq_finish(&acc);
}

/* ================================================================== */
/* 3. Modal Body Resonator Bank                                       */
/* ================================================================== */

typedef struct {
    double c;
    double s;
    double r;
    double gain;
    double u;
    double v;
} compiled_mode_t;

struct spg_modal_resonator {
    double sample_rate_hz;
    compiled_mode_t *modes;
    size_t num_modes;
};

spg_modal_mode_t spg_modal_mode_default(void) {
    spg_modal_mode_t m;
    memset(&m, 0, sizeof(m));
    m.freq_hz = 440.0;
    m.decay_seconds = 1.0;
    m.amplitude = 1.0;
    return m;
}

spg_error_t spg_modal_resonator_create(double sample_rate_hz,
                                       const spg_modal_mode_t *modes,
                                       size_t num_modes,
                                       spg_modal_resonator_t **out) {
    spg_error_t err;
    double min_hz;
    compiled_mode_t *compiled = NULL;
    spg_modal_resonator_t *mr = NULL;
    size_t i;

    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = spg_validate_sample_rate(sample_rate_hz);
    if (err != SPG_OK) {
        return err;
    }
    if (num_modes == 0u) {
        return SPG_ERR_ZERO_DIMENSION;
    }
    if (num_modes > SPG_MAX_MODES) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    if (modes == NULL) {
        return SPG_ERR_NULL_POINTER;
    }

    compiled = (compiled_mode_t *)calloc(num_modes, sizeof(compiled_mode_t));
    if (compiled == NULL) {
        return SPG_ERR_ALLOC;
    }

    min_hz = spg_max_d(1.0e-6 * sample_rate_hz, 1.0e-4);
    for (i = 0u; i < num_modes; ++i) {
        double raw_r;
        double r;
        double omega;
        double sn = 0.0;
        double cs = 1.0;
        err = spg_validate_nyquist_freq(modes[i].freq_hz, sample_rate_hz, min_hz);
        if (err == SPG_OK) {
            err = spg_validate_positive_bounded(modes[i].decay_seconds,
                                                SPG_MIN_DECAY_SECONDS,
                                                SPG_MAX_DECAY_SECONDS);
        }
        if (err == SPG_OK) {
            err = spg_validate_range(modes[i].amplitude,
                                     -SPG_MAX_MODE_AMPLITUDE,
                                     SPG_MAX_MODE_AMPLITUDE);
        }
        if (err != SPG_OK) {
            secure_zero_bytes(compiled, num_modes * sizeof(compiled_mode_t));
            free(compiled);
            return err;
        }
        raw_r = spg_min_d(spg_exp(-SPG_LN_1000 / (modes[i].decay_seconds * sample_rate_hz)),
                          SPG_MAX_POLE_RADIUS);
        r = spg_flush_coeff(raw_r);
        omega = SPG_TWO_PI * modes[i].freq_hz / sample_rate_hz;
        spg_sincos(omega, &sn, &cs);
        compiled[i].c = spg_flush_coeff(r * cs);
        compiled[i].s = spg_flush_coeff(r * sn);
        compiled[i].r = r;
        compiled[i].gain = spg_flush_coeff(modes[i].amplitude);
        compiled[i].u = 0.0;
        compiled[i].v = 0.0;
    }

    mr = (spg_modal_resonator_t *)calloc(1u, sizeof(spg_modal_resonator_t));
    if (mr == NULL) {
        secure_zero_bytes(compiled, num_modes * sizeof(compiled_mode_t));
        free(compiled);
        return SPG_ERR_ALLOC;
    }
    mr->sample_rate_hz = sample_rate_hz;
    mr->modes = compiled;
    mr->num_modes = num_modes;
    *out = mr;
    return SPG_OK;
}

spg_error_t spg_modal_resonator_clone(const spg_modal_resonator_t *src,
                                      spg_modal_resonator_t **out) {
    spg_modal_resonator_t *copy;
    size_t bytes = 0u;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    copy = (spg_modal_resonator_t *)calloc(1u, sizeof(spg_modal_resonator_t));
    if (copy == NULL) {
        return SPG_ERR_ALLOC;
    }
    copy->modes = (compiled_mode_t *)calloc(src->num_modes, sizeof(compiled_mode_t));
    if (copy->modes == NULL) {
        secure_zero_bytes(copy, sizeof(*copy));
        free(copy);
        return SPG_ERR_ALLOC;
    }
    if (checked_mul_size(src->num_modes, sizeof(compiled_mode_t), &bytes)) {
        memcpy(copy->modes, src->modes, bytes);
    }
    copy->sample_rate_hz = src->sample_rate_hz;
    copy->num_modes = src->num_modes;
    *out = copy;
    return SPG_OK;
}

int spg_modal_resonator_equals(const spg_modal_resonator_t *a,
                               const spg_modal_resonator_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz || a->num_modes != b->num_modes) {
        return 0;
    }
    for (i = 0u; i < a->num_modes; ++i) {
        if (a->modes[i].c != b->modes[i].c ||
            a->modes[i].s != b->modes[i].s ||
            a->modes[i].r != b->modes[i].r ||
            a->modes[i].gain != b->modes[i].gain ||
            a->modes[i].u != b->modes[i].u ||
            a->modes[i].v != b->modes[i].v) {
            return 0;
        }
    }
    return 1;
}

void spg_modal_resonator_destroy(spg_modal_resonator_t **proc) {
    spg_modal_resonator_t *mr;
    size_t bytes = 0u;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    mr = *proc;
    if (mr->modes != NULL) {
        if (checked_mul_size(mr->num_modes, sizeof(compiled_mode_t), &bytes)) {
            secure_zero_bytes(mr->modes, bytes);
        }
        free(mr->modes);
        mr->modes = NULL;
    }
    secure_zero_bytes(mr, sizeof(*mr));
    free(mr);
    *proc = NULL;
}

spg_error_t spg_modal_resonator_reset(spg_modal_resonator_t *proc) {
    size_t i;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    for (i = 0u; i < proc->num_modes; ++i) {
        proc->modes[i].u = 0.0;
        proc->modes[i].v = 0.0;
    }
    return SPG_OK;
}

double spg_modal_resonator_sample_rate_hz(const spg_modal_resonator_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t spg_modal_resonator_mode_count(const spg_modal_resonator_t *proc) {
    return proc != NULL ? proc->num_modes : 0u;
}

spg_error_t spg_modal_resonator_pole_radii(const spg_modal_resonator_t *proc,
                                           double *out_radii,
                                           size_t capacity) {
    size_t i;
    if (proc == NULL || out_radii == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (capacity < proc->num_modes) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    for (i = 0u; i < proc->num_modes; ++i) {
        out_radii[i] = proc->modes[i].r;
    }
    return SPG_OK;
}

spg_error_t spg_modal_resonator_strike(spg_modal_resonator_t *proc,
                                       double impulse_amplitude) {
    spg_error_t err;
    double *next_u = NULL;
    size_t i;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_range(impulse_amplitude, -SPG_MAX_MODE_AMPLITUDE, SPG_MAX_MODE_AMPLITUDE);
    if (err != SPG_OK) {
        return err;
    }
    next_u = alloc_doubles(proc->num_modes);
    if (next_u == NULL) {
        return SPG_ERR_ALLOC;
    }
    for (i = 0u; i < proc->num_modes; ++i) {
        err = spg_flush_denormal(proc->modes[i].u + proc->modes[i].gain * impulse_amplitude,
                                 &next_u[i]);
        if (err != SPG_OK) {
            zero_and_free_doubles(&next_u, proc->num_modes);
            return err;
        }
    }
    for (i = 0u; i < proc->num_modes; ++i) {
        proc->modes[i].u = next_u[i];
    }
    zero_and_free_doubles(&next_u, proc->num_modes);
    return SPG_OK;
}

spg_error_t spg_modal_resonator_process_block(spg_modal_resonator_t *proc,
                                              const double *input,
                                              double *output,
                                              size_t num_frames) {
    spg_error_t err;
    compiled_mode_t *staged_modes = NULL;
    double *staged_out = NULL;
    size_t mode_bytes = 0u;
    size_t out_bytes = 0u;
    size_t f;
    size_t i;

    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    if (input == NULL || output == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(num_frames, sizeof(double), &out_bytes) ||
        !checked_mul_size(proc->num_modes, sizeof(compiled_mode_t), &mode_bytes)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (buffers_overlap(input, out_bytes, output, out_bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    err = validate_slice_finite(input, num_frames);
    if (err != SPG_OK) {
        return err;
    }

    staged_modes = (compiled_mode_t *)calloc(proc->num_modes, sizeof(compiled_mode_t));
    staged_out = alloc_doubles(num_frames);
    if (staged_modes == NULL || staged_out == NULL) {
        secure_zero_bytes(staged_modes, mode_bytes);
        free(staged_modes);
        zero_and_free_doubles(&staged_out, num_frames);
        return SPG_ERR_ALLOC;
    }
    memcpy(staged_modes, proc->modes, mode_bytes);

    for (f = 0u; f < num_frames; ++f) {
        double x = 0.0;
        double sum = 0.0;
        err = spg_flush_denormal(input[f], &x);
        if (err != SPG_OK) {
            goto cleanup_err;
        }
        for (i = 0u; i < proc->num_modes; ++i) {
            compiled_mode_t *m = &staged_modes[i];
            double max_uv = spg_max_d(spg_abs_d(m->u), spg_abs_d(m->v));
            double rot_u;
            double rot_v;
            double u_next = 0.0;
            double v_next = 0.0;

            if (max_uv > 1.0e300) {
                double us = m->u * 0.25;
                double vs = m->v * 0.25;
                double ru = m->c * us - m->s * vs;
                double rv = m->s * us + m->c * vs;
                double limit = DBL_MAX * 0.25;
                if (!spg_isfinite_d(ru) || !spg_isfinite_d(rv) ||
                    spg_abs_d(ru) > limit || spg_abs_d(rv) > limit) {
                    err = SPG_ERR_NON_FINITE_OUTPUT;
                    goto cleanup_err;
                }
                rot_u = ru * 4.0;
                rot_v = rv * 4.0;
            } else {
                rot_u = m->c * m->u - m->s * m->v;
                rot_v = m->s * m->u + m->c * m->v;
            }

            err = spg_flush_denormal(rot_u + m->gain * x, &u_next);
            if (err == SPG_OK) {
                err = spg_flush_denormal(rot_v, &v_next);
            }
            if (err == SPG_OK) {
                m->u = u_next;
                m->v = v_next;
                err = spg_flush_denormal(sum + u_next, &sum);
            }
            if (err != SPG_OK) {
                goto cleanup_err;
            }
        }
        staged_out[f] = sum;
    }

    memcpy(proc->modes, staged_modes, mode_bytes);
    memcpy(output, staged_out, out_bytes);

cleanup_err:
    secure_zero_bytes(staged_modes, mode_bytes);
    free(staged_modes);
    zero_and_free_doubles(&staged_out, num_frames);
    return err;
}

double spg_modal_resonator_total_energy_sq(const spg_modal_resonator_t *proc) {
    scaled_sq_accum_t acc;
    size_t i;
    if (proc == NULL) {
        return 0.0;
    }
    acc.scale = 0.0;
    acc.scaled_sum = 0.0;
    for (i = 0u; i < proc->num_modes; ++i) {
        scaled_sq_add(&acc, 1.0, proc->modes[i].u);
        scaled_sq_add(&acc, 1.0, proc->modes[i].v);
    }
    return scaled_sq_finish(&acc);
}

/* ================================================================== */
/* 4. Granular Cloud Synthesizer                                      */
/* ================================================================== */

typedef struct {
    double read_pos;
    double pitch_ratio;
    size_t age;
    size_t duration_samples;
    double left_gain;
    double right_gain;
} active_grain_t;

typedef struct {
    double w;
    double s;
    double lg;
    double rg;
} grain_contrib_t;

struct spg_granular_synth {
    double sample_rate_hz;
    double *source;
    size_t source_len;
    spg_granular_config_t config;
    size_t grain_duration_samples;
    active_grain_t *grains;
    size_t num_grains;
    size_t cap_grains;
    splitmix64_t rng;
    double spawn_phase;
};

spg_grain_window_t spg_grain_window_hann(void) {
    spg_grain_window_t w;
    memset(&w, 0, sizeof(w));
    w.type = SPG_WINDOW_HANN;
    w.param = 0.0;
    return w;
}

spg_grain_window_t spg_grain_window_tukey(double alpha) {
    spg_grain_window_t w;
    memset(&w, 0, sizeof(w));
    w.type = SPG_WINDOW_TUKEY;
    w.param = alpha;
    return w;
}

spg_grain_window_t spg_grain_window_gaussian(double sigma) {
    spg_grain_window_t w;
    memset(&w, 0, sizeof(w));
    w.type = SPG_WINDOW_GAUSSIAN;
    w.param = sigma;
    return w;
}

spg_error_t spg_grain_window_validate(const spg_grain_window_t *win) {
    if (win == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    switch (win->type) {
        case SPG_WINDOW_HANN:
            return SPG_OK;
        case SPG_WINDOW_TUKEY:
            return spg_validate_range(win->param, 0.0, 1.0);
        case SPG_WINDOW_GAUSSIAN:
            return spg_validate_positive_bounded(win->param,
                                                 SPG_MIN_GAUSSIAN_SIGMA,
                                                 SPG_MAX_GAUSSIAN_SIGMA);
        default:
            return SPG_ERR_OUT_OF_RANGE;
    }
}

double spg_grain_window_eval(const spg_grain_window_t *win, double u_raw) {
    double u;
    double w = 0.0;
    double sn = 0.0;
    double cs = 1.0;
    if (win == NULL || !spg_isfinite_d(u_raw) || spg_grain_window_validate(win) != SPG_OK) {
        return 0.0;
    }
    u = spg_clamp_d(u_raw, 0.0, 1.0);
    switch (win->type) {
        case SPG_WINDOW_HANN:
            spg_sincos(SPG_TWO_PI * u, &sn, &cs);
            w = 0.5 * (1.0 - cs);
            break;
        case SPG_WINDOW_TUKEY: {
            double alpha = win->param;
            if (alpha <= 0.0) {
                w = 1.0;
            } else if (u < 0.5 * alpha) {
                spg_sincos(SPG_TWO_PI * u / alpha, &sn, &cs);
                w = 0.5 * (1.0 - cs);
            } else if (u <= 1.0 - 0.5 * alpha) {
                w = 1.0;
            } else {
                spg_sincos(SPG_TWO_PI * (1.0 - u) / alpha, &sn, &cs);
                w = 0.5 * (1.0 - cs);
            }
            break;
        }
        case SPG_WINDOW_GAUSSIAN: {
            double z = (u - 0.5) / win->param;
            w = spg_exp(-0.5 * z * z);
            break;
        }
        default:
            w = 0.0;
            break;
    }
    return spg_flush_coeff(spg_clamp_d(w, 0.0, 1.0));
}

spg_granular_config_t spg_granular_default_config(void) {
    spg_granular_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.window = spg_grain_window_hann();
    cfg.interpolation = SPG_INTERP_CUBIC_HERMITE;
    cfg.position = 0.5;
    cfg.grain_duration_ms = 40.0;
    cfg.density_hz = 40.0;
    cfg.pitch_ratio = 1.0;
    cfg.position_spray = 0.05;
    cfg.pitch_spray_semitones = 0.0;
    cfg.pan = 0.0;
    cfg.pan_spray = 0.1;
    cfg.gain = 1.0;
    cfg.max_grains = SPG_MAX_GRAINS;
    cfg.seed = 0x5EEDC10D00000001ULL;
    return cfg;
}

static spg_error_t validate_and_copy_source(const double *source,
                                            size_t source_len,
                                            double **out_buf) {
    spg_error_t err;
    double *clean = NULL;
    size_t i;
    if (source_len == 0u) {
        return SPG_ERR_ZERO_DIMENSION;
    }
    if (source_len > SPG_MAX_SOURCE_SAMPLES) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    if (source == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_slice_finite(source, source_len);
    if (err != SPG_OK) {
        return err;
    }
    clean = alloc_doubles(source_len);
    if (clean == NULL) {
        return SPG_ERR_ALLOC;
    }
    for (i = 0u; i < source_len; ++i) {
        clean[i] = spg_flush_coeff(source[i]);
    }
    *out_buf = clean;
    return SPG_OK;
}

static spg_error_t validate_granular_config(double sample_rate_hz,
                                            const spg_granular_config_t *cfg,
                                            size_t *out_dur_samples,
                                            spg_granular_config_t *out_canon) {
    spg_error_t err;
    double raw_dur;
    size_t dur = 0u;

    if (cfg == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_grain_window_validate(&cfg->window);
    if (err != SPG_OK) {
        return err;
    }
    if (cfg->interpolation != SPG_INTERP_LINEAR &&
        cfg->interpolation != SPG_INTERP_CUBIC_HERMITE) {
        return SPG_ERR_OUT_OF_RANGE;
    }
    err = spg_validate_range(cfg->position, 0.0, 1.0);
    if (err == SPG_OK) {
        err = spg_validate_positive_bounded(cfg->grain_duration_ms,
                                            SPG_MIN_GRAIN_DURATION_MS,
                                            SPG_MAX_GRAIN_DURATION_MS);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(cfg->density_hz, 0.0, SPG_MAX_GRAIN_DENSITY_HZ);
    }
    if (err == SPG_OK) {
        err = spg_validate_positive_bounded(cfg->pitch_ratio,
                                            SPG_MIN_PITCH_RATIO,
                                            SPG_MAX_PITCH_RATIO);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(cfg->position_spray, 0.0, 1.0);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(cfg->pitch_spray_semitones,
                                 0.0, SPG_MAX_PITCH_SPRAY_SEMITONES);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(cfg->pan, -1.0, 1.0);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(cfg->pan_spray, 0.0, 1.0);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(cfg->gain, 0.0, SPG_MAX_GRAIN_GAIN);
    }
    if (err != SPG_OK) {
        return err;
    }
    if (cfg->max_grains == 0u) {
        return SPG_ERR_ZERO_DIMENSION;
    }
    if (cfg->max_grains > SPG_MAX_GRAINS) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }

    raw_dur = spg_round((cfg->grain_duration_ms * 0.001) * sample_rate_hz);
    if (!size_from_nonneg_double(raw_dur, &dur)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (dur < 1u) {
        dur = 1u;
    }
    *out_dur_samples = dur;

    memset(out_canon, 0, sizeof(*out_canon));
    out_canon->window.type = cfg->window.type;
    out_canon->window.param = (cfg->window.type == SPG_WINDOW_HANN)
        ? 0.0
        : spg_canon_zero_d(cfg->window.param);
    out_canon->interpolation = cfg->interpolation;
    out_canon->position = spg_canon_zero_d(cfg->position);
    out_canon->grain_duration_ms = cfg->grain_duration_ms;
    out_canon->density_hz = spg_canon_zero_d(cfg->density_hz);
    out_canon->pitch_ratio = cfg->pitch_ratio;
    out_canon->position_spray = spg_canon_zero_d(cfg->position_spray);
    out_canon->pitch_spray_semitones = spg_canon_zero_d(cfg->pitch_spray_semitones);
    out_canon->pan = spg_canon_zero_d(cfg->pan);
    out_canon->pan_spray = spg_canon_zero_d(cfg->pan_spray);
    out_canon->gain = spg_canon_zero_d(cfg->gain);
    out_canon->max_grains = cfg->max_grains;
    out_canon->seed = cfg->seed;
    return SPG_OK;
}

static void equal_power_pan(double pan, double gain, double *lg, double *rg) {
    double theta = (spg_clamp_d(pan, -1.0, 1.0) + 1.0) * 0.25 * SPG_PI;
    double sn = 0.0;
    double cs = 1.0;
    spg_sincos(theta, &sn, &cs);
    *lg = spg_flush_coeff(gain * cs);
    *rg = spg_flush_coeff(gain * sn);
}

static active_grain_t spawn_grain_from_rng(const spg_granular_config_t *cfg,
                                           size_t source_len,
                                           size_t duration_samples,
                                           splitmix64_t *rng) {
    active_grain_t g;
    double norm_pos = spg_clamp_d(cfg->position + splitmix64_next_bipolar(rng) * cfg->position_spray,
                                  0.0, 1.0);
    double max_idx = (double)(source_len > 0u ? source_len - 1u : 0u);
    double pitch_st = splitmix64_next_bipolar(rng) * cfg->pitch_spray_semitones;
    double grain_pitch = spg_clamp_d(cfg->pitch_ratio * spg_pow_pos(2.0, pitch_st / 12.0),
                                     SPG_MIN_PITCH_RATIO * 0.25,
                                     SPG_MAX_PITCH_RATIO * 4.0);
    double grain_pan = spg_clamp_d(cfg->pan + splitmix64_next_bipolar(rng) * cfg->pan_spray,
                                   -1.0, 1.0);
    g.read_pos = norm_pos * max_idx;
    g.pitch_ratio = grain_pitch;
    g.age = 0u;
    g.duration_samples = duration_samples;
    equal_power_pan(grain_pan, cfg->gain, &g.left_gain, &g.right_gain);
    return g;
}

static spg_error_t read_source_interpolated(const double *source,
                                            size_t source_len,
                                            double pos,
                                            spg_grain_interpolation_t interp,
                                            double *out) {
    size_t last = source_len - 1u;
    double clamped;
    size_t idx;
    double frac;
    size_t idx_p1;
    if (last == 0u) {
        return spg_flush_denormal(source[0], out);
    }
    clamped = spg_clamp_d(pos, 0.0, (double)last);
    idx = (size_t)spg_floor(clamped);
    frac = clamped - (double)idx;
    if (frac == 0.0) {
        return spg_flush_denormal(source[idx], out);
    }
    idx_p1 = (idx + 1u < last) ? (idx + 1u) : last;
    if (interp == SPG_INTERP_LINEAR) {
        return convex_mix(source[idx], source[idx_p1], frac, out);
    } else {
        size_t idx_m1 = idx > 0u ? (idx - 1u) : 0u;
        size_t idx_p2 = (idx + 2u < last) ? (idx + 2u) : last;
        return hermite_interp(source[idx_m1], source[idx], source[idx_p1], source[idx_p2], frac, out);
    }
}

spg_error_t spg_granular_synth_create(double sample_rate_hz,
                                      const double *source,
                                      size_t source_len,
                                      const spg_granular_config_t *config,
                                      spg_granular_synth_t **out) {
    spg_error_t err;
    double *clean_src = NULL;
    size_t dur_samples = 0u;
    spg_granular_config_t canon_cfg;
    spg_granular_synth_t *gs = NULL;

    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = spg_validate_sample_rate(sample_rate_hz);
    if (err != SPG_OK) {
        return err;
    }
    err = validate_and_copy_source(source, source_len, &clean_src);
    if (err != SPG_OK) {
        return err;
    }
    err = validate_granular_config(sample_rate_hz, config, &dur_samples, &canon_cfg);
    if (err != SPG_OK) {
        zero_and_free_doubles(&clean_src, source_len);
        return err;
    }

    gs = (spg_granular_synth_t *)calloc(1u, sizeof(spg_granular_synth_t));
    if (gs == NULL) {
        zero_and_free_doubles(&clean_src, source_len);
        return SPG_ERR_ALLOC;
    }
    gs->grains = (active_grain_t *)calloc(canon_cfg.max_grains, sizeof(active_grain_t));
    if (gs->grains == NULL) {
        zero_and_free_doubles(&clean_src, source_len);
        secure_zero_bytes(gs, sizeof(*gs));
        free(gs);
        return SPG_ERR_ALLOC;
    }

    gs->sample_rate_hz = sample_rate_hz;
    gs->source = clean_src;
    gs->source_len = source_len;
    gs->config = canon_cfg;
    gs->grain_duration_samples = dur_samples;
    gs->num_grains = 0u;
    gs->cap_grains = canon_cfg.max_grains;
    splitmix64_init(&gs->rng, canon_cfg.seed);
    gs->spawn_phase = 1.0;
    *out = gs;
    return SPG_OK;
}

spg_error_t spg_granular_synth_clone(const spg_granular_synth_t *src,
                                     spg_granular_synth_t **out) {
    spg_granular_synth_t *copy;
    size_t src_bytes = 0u;
    size_t grain_bytes = 0u;
    if (out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    copy = (spg_granular_synth_t *)calloc(1u, sizeof(spg_granular_synth_t));
    if (copy == NULL) {
        return SPG_ERR_ALLOC;
    }
    copy->source = alloc_doubles(src->source_len);
    copy->grains = (active_grain_t *)calloc(src->cap_grains, sizeof(active_grain_t));
    if (copy->source == NULL || copy->grains == NULL) {
        zero_and_free_doubles(&copy->source, src->source_len);
        free(copy->grains);
        secure_zero_bytes(copy, sizeof(*copy));
        free(copy);
        return SPG_ERR_ALLOC;
    }
    if (checked_mul_size(src->source_len, sizeof(double), &src_bytes)) {
        memcpy(copy->source, src->source, src_bytes);
    }
    if (checked_mul_size(src->cap_grains, sizeof(active_grain_t), &grain_bytes)) {
        memcpy(copy->grains, src->grains, grain_bytes);
    }
    copy->sample_rate_hz = src->sample_rate_hz;
    copy->source_len = src->source_len;
    copy->config = src->config;
    copy->grain_duration_samples = src->grain_duration_samples;
    copy->num_grains = src->num_grains;
    copy->cap_grains = src->cap_grains;
    copy->rng = src->rng;
    copy->spawn_phase = src->spawn_phase;
    *out = copy;
    return SPG_OK;
}

int spg_granular_synth_equals(const spg_granular_synth_t *a,
                              const spg_granular_synth_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz ||
        a->source_len != b->source_len ||
        a->grain_duration_samples != b->grain_duration_samples ||
        a->num_grains != b->num_grains ||
        a->rng.state != b->rng.state ||
        a->spawn_phase != b->spawn_phase ||
        a->config.window.type != b->config.window.type ||
        a->config.window.param != b->config.window.param ||
        a->config.interpolation != b->config.interpolation ||
        a->config.position != b->config.position ||
        a->config.grain_duration_ms != b->config.grain_duration_ms ||
        a->config.density_hz != b->config.density_hz ||
        a->config.pitch_ratio != b->config.pitch_ratio ||
        a->config.position_spray != b->config.position_spray ||
        a->config.pitch_spray_semitones != b->config.pitch_spray_semitones ||
        a->config.pan != b->config.pan ||
        a->config.pan_spray != b->config.pan_spray ||
        a->config.gain != b->config.gain ||
        a->config.max_grains != b->config.max_grains ||
        a->config.seed != b->config.seed) {
        return 0;
    }
    for (i = 0u; i < a->source_len; ++i) {
        if (a->source[i] != b->source[i]) {
            return 0;
        }
    }
    for (i = 0u; i < a->num_grains; ++i) {
        if (a->grains[i].read_pos != b->grains[i].read_pos ||
            a->grains[i].pitch_ratio != b->grains[i].pitch_ratio ||
            a->grains[i].age != b->grains[i].age ||
            a->grains[i].duration_samples != b->grains[i].duration_samples ||
            a->grains[i].left_gain != b->grains[i].left_gain ||
            a->grains[i].right_gain != b->grains[i].right_gain) {
            return 0;
        }
    }
    return 1;
}

void spg_granular_synth_destroy(spg_granular_synth_t **proc) {
    spg_granular_synth_t *gs;
    size_t grain_bytes = 0u;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    gs = *proc;
    zero_and_free_doubles(&gs->source, gs->source_len);
    if (gs->grains != NULL) {
        if (checked_mul_size(gs->cap_grains, sizeof(active_grain_t), &grain_bytes)) {
            secure_zero_bytes(gs->grains, grain_bytes);
        }
        free(gs->grains);
        gs->grains = NULL;
    }
    secure_zero_bytes(gs, sizeof(*gs));
    free(gs);
    *proc = NULL;
}

spg_error_t spg_granular_synth_reset(spg_granular_synth_t *proc) {
    size_t grain_bytes = 0u;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (proc->grains != NULL && checked_mul_size(proc->cap_grains, sizeof(active_grain_t), &grain_bytes)) {
        secure_zero_bytes(proc->grains, grain_bytes);
    }
    proc->num_grains = 0u;
    splitmix64_init(&proc->rng, proc->config.seed);
    proc->spawn_phase = 1.0;
    return SPG_OK;
}

double spg_granular_synth_sample_rate_hz(const spg_granular_synth_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t spg_granular_synth_source_len(const spg_granular_synth_t *proc) {
    return proc != NULL ? proc->source_len : 0u;
}

size_t spg_granular_synth_active_grain_count(const spg_granular_synth_t *proc) {
    return proc != NULL ? proc->num_grains : 0u;
}

spg_error_t spg_granular_synth_get_config(const spg_granular_synth_t *proc,
                                          spg_granular_config_t *out) {
    if (proc == NULL || out == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    *out = proc->config;
    return SPG_OK;
}

spg_error_t spg_granular_synth_set_source(spg_granular_synth_t *proc,
                                          const double *source,
                                          size_t source_len) {
    double *clean_src = NULL;
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_and_copy_source(source, source_len, &clean_src);
    if (err != SPG_OK) {
        return err;
    }
    zero_and_free_doubles(&proc->source, proc->source_len);
    proc->source = clean_src;
    proc->source_len = source_len;
    proc->num_grains = 0u;
    return SPG_OK;
}

spg_error_t spg_granular_synth_set_config(spg_granular_synth_t *proc,
                                          const spg_granular_config_t *config) {
    size_t dur = 0u;
    spg_granular_config_t canon;
    spg_error_t err;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_granular_config(proc->sample_rate_hz, config, &dur, &canon);
    if (err != SPG_OK) {
        return err;
    }
    if (canon.max_grains > proc->cap_grains) {
        active_grain_t *new_grains = (active_grain_t *)calloc(canon.max_grains, sizeof(active_grain_t));
        size_t copy_bytes = 0u;
        size_t old_bytes = 0u;
        if (new_grains == NULL) {
            return SPG_ERR_ALLOC;
        }
        if (checked_mul_size(proc->num_grains, sizeof(active_grain_t), &copy_bytes)) {
            memcpy(new_grains, proc->grains, copy_bytes);
        }
        if (checked_mul_size(proc->cap_grains, sizeof(active_grain_t), &old_bytes)) {
            secure_zero_bytes(proc->grains, old_bytes);
        }
        free(proc->grains);
        proc->grains = new_grains;
        proc->cap_grains = canon.max_grains;
    }
    proc->config = canon;
    proc->grain_duration_samples = dur;
    if (proc->num_grains > canon.max_grains) {
        proc->num_grains = canon.max_grains;
    }
    return SPG_OK;
}

spg_error_t spg_granular_synth_trigger_grain(spg_granular_synth_t *proc,
                                             double position,
                                             double pitch_ratio,
                                             double pan,
                                             double gain) {
    spg_error_t err;
    active_grain_t g;
    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = spg_validate_range(position, 0.0, 1.0);
    if (err == SPG_OK) {
        err = spg_validate_positive_bounded(pitch_ratio, SPG_MIN_PITCH_RATIO, SPG_MAX_PITCH_RATIO);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(pan, -1.0, 1.0);
    }
    if (err == SPG_OK) {
        err = spg_validate_range(gain, 0.0, SPG_MAX_GRAIN_GAIN);
    }
    if (err != SPG_OK) {
        return err;
    }
    if (proc->num_grains >= proc->config.max_grains) {
        return SPG_ERR_LIMIT_EXCEEDED;
    }
    g.read_pos = position * (double)(proc->source_len > 0u ? proc->source_len - 1u : 0u);
    g.pitch_ratio = pitch_ratio;
    g.age = 0u;
    g.duration_samples = proc->grain_duration_samples;
    equal_power_pan(pan, gain, &g.left_gain, &g.right_gain);
    proc->grains[proc->num_grains++] = g;
    return SPG_OK;
}

static spg_error_t scale_back_extreme(double scaled, double abs_w, double *out) {
    double quarter_max = DBL_MAX * 0.25;
    if (!spg_isfinite_d(scaled)) {
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    if (spg_abs_d(scaled) > quarter_max) {
        if (abs_w <= 1.0 + 1.0e-12) {
            return spg_flush_denormal(scaled >= 0.0 ? DBL_MAX : -DBL_MAX, out);
        }
        return SPG_ERR_NON_FINITE_OUTPUT;
    }
    return spg_flush_denormal(scaled * 4.0, out);
}

spg_error_t spg_granular_synth_render_block(spg_granular_synth_t *proc,
                                            double *left,
                                            double *right,
                                            size_t num_frames) {
    spg_error_t err = SPG_OK;
    active_grain_t *grains = NULL;
    size_t num_grains;
    size_t max_grains;
    grain_contrib_t *contribs = NULL;
    double *out_l = NULL;
    double *out_r = NULL;
    splitmix64_t rng;
    double spawn_phase;
    double phase_inc;
    size_t grain_bytes = 0u;
    size_t contrib_bytes = 0u;
    size_t frame_bytes = 0u;
    size_t f;
    size_t i;

    if (proc == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (num_frames == 0u) {
        return SPG_OK;
    }
    if (left == NULL || right == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(num_frames, sizeof(double), &frame_bytes)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (buffers_overlap(left, frame_bytes, right, frame_bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }

    max_grains = proc->config.max_grains;
    if (!checked_mul_size(max_grains, sizeof(active_grain_t), &grain_bytes) ||
        !checked_mul_size(max_grains, sizeof(grain_contrib_t), &contrib_bytes)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }

    grains = (active_grain_t *)calloc(max_grains, sizeof(active_grain_t));
    contribs = (grain_contrib_t *)calloc(max_grains, sizeof(grain_contrib_t));
    out_l = alloc_doubles(num_frames);
    out_r = alloc_doubles(num_frames);
    if (grains == NULL || contribs == NULL || out_l == NULL || out_r == NULL) {
        secure_zero_bytes(grains, grain_bytes);
        secure_zero_bytes(contribs, contrib_bytes);
        free(grains);
        free(contribs);
        zero_and_free_doubles(&out_l, num_frames);
        zero_and_free_doubles(&out_r, num_frames);
        return SPG_ERR_ALLOC;
    }

    num_grains = proc->num_grains;
    if (num_grains > max_grains) {
        num_grains = max_grains;
    }
    if (num_grains > 0u) {
        memcpy(grains, proc->grains, num_grains * sizeof(active_grain_t));
    }
    rng = proc->rng;
    spawn_phase = proc->spawn_phase;
    phase_inc = proc->config.density_hz / proc->sample_rate_hz;

    for (f = 0u; f < num_frames; ++f) {
        size_t num_contribs = 0u;
        double window_sum = 0.0;
        size_t keep = 0u;
        double norm;
        int any_extreme = 0;
        double sum_l = 0.0;
        double sum_r = 0.0;

        if (proc->config.density_hz > 0.0) {
            size_t spawned = 0u;
            spawn_phase += phase_inc;
            while (spawn_phase >= 1.0 && spawned < max_grains) {
                spawn_phase -= 1.0;
                spawned += 1u;
                if (num_grains < max_grains) {
                    grains[num_grains++] = spawn_grain_from_rng(
                        &proc->config, proc->source_len, proc->grain_duration_samples, &rng);
                } else {
                    spawn_phase = spg_fract(spawn_phase);
                    break;
                }
            }
            if (spawn_phase >= 1.0) {
                spawn_phase = spg_fract(spawn_phase);
            }
        }

        for (i = 0u; i < num_grains; ++i) {
            active_grain_t *g = &grains[i];
            double u = (g->duration_samples > 1u)
                ? ((double)g->age / (double)(g->duration_samples - 1u))
                : 0.5;
            double w = spg_grain_window_eval(&proc->config.window, u);
            if (w > 0.0) {
                double s = 0.0;
                err = read_source_interpolated(proc->source, proc->source_len,
                                               g->read_pos, proc->config.interpolation, &s);
                if (err != SPG_OK) {
                    goto cleanup_err;
                }
                window_sum += w;
                contribs[num_contribs].w = w;
                contribs[num_contribs].s = s;
                contribs[num_contribs].lg = g->left_gain;
                contribs[num_contribs].rg = g->right_gain;
                if (spg_abs_d(s) > 1.0e290) {
                    any_extreme = 1;
                }
                num_contribs += 1u;
            }
            g->age += 1u;
            g->read_pos += g->pitch_ratio;
        }

        for (i = 0u; i < num_grains; ++i) {
            if (grains[i].age < grains[i].duration_samples) {
                grains[keep++] = grains[i];
            }
        }
        num_grains = keep;

        norm = (window_sum > 1.0) ? window_sum : 1.0;
        if (any_extreme) {
            double sl_scaled = 0.0;
            double sr_scaled = 0.0;
            double abs_wl = 0.0;
            double abs_wr = 0.0;
            for (i = 0u; i < num_contribs; ++i) {
                double weight = contribs[i].w / norm;
                double wl = weight * contribs[i].lg;
                double wr = weight * contribs[i].rg;
                abs_wl += spg_abs_d(wl);
                abs_wr += spg_abs_d(wr);
                sl_scaled += wl * (contribs[i].s * 0.25);
                sr_scaled += wr * (contribs[i].s * 0.25);
            }
            err = scale_back_extreme(sl_scaled, abs_wl, &sum_l);
            if (err == SPG_OK) {
                err = scale_back_extreme(sr_scaled, abs_wr, &sum_r);
            }
            if (err != SPG_OK) {
                goto cleanup_err;
            }
        } else {
            for (i = 0u; i < num_contribs; ++i) {
                double weight = contribs[i].w / norm;
                err = spg_flush_denormal(sum_l + (weight * contribs[i].lg) * contribs[i].s, &sum_l);
                if (err == SPG_OK) {
                    err = spg_flush_denormal(sum_r + (weight * contribs[i].rg) * contribs[i].s, &sum_r);
                }
                if (err != SPG_OK) {
                    goto cleanup_err;
                }
            }
        }
        out_l[f] = sum_l;
        out_r[f] = sum_r;
    }

    if (num_grains > 0u) {
        memcpy(proc->grains, grains, num_grains * sizeof(active_grain_t));
    }
    proc->num_grains = num_grains;
    proc->rng = rng;
    proc->spawn_phase = spawn_phase;
    memcpy(left, out_l, frame_bytes);
    memcpy(right, out_r, frame_bytes);

cleanup_err:
    secure_zero_bytes(grains, grain_bytes);
    secure_zero_bytes(contribs, contrib_bytes);
    free(grains);
    free(contribs);
    zero_and_free_doubles(&out_l, num_frames);
    zero_and_free_doubles(&out_r, num_frames);
    return err;
}

spg_error_t spg_granular_synth_render_stereo(spg_granular_synth_t *proc,
                                             double * const *channels,
                                             size_t num_channels,
                                             size_t num_frames) {
    spg_error_t err;
    size_t frame_bytes = 0u;
    if (proc == NULL || channels == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (num_channels != 2u) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    err = validate_block_frames(num_frames);
    if (err != SPG_OK) {
        return err;
    }
    if (channels[0] == NULL || channels[1] == NULL) {
        return SPG_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(num_frames, sizeof(double), &frame_bytes)) {
        return SPG_ERR_CHECKED_OVERFLOW;
    }
    if (buffers_overlap(channels[0], frame_bytes, channels[1], frame_bytes)) {
        return SPG_ERR_SHAPE_MISMATCH;
    }
    return spg_granular_synth_render_block(proc, channels[0], channels[1], num_frames);
}

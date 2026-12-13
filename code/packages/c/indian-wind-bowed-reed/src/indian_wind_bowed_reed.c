/*
 * indian_wind_bowed_reed.c — IND03 Indian Wind, Bowed, and Free-Reed Physical
 * Instrument Models (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, atan2, exp, ln, log2,
 * pow2, tanh, sqrt, floor, ceil, round) are implemented in pure IEEE-754 double
 * precision.
 */
#include "indian_wind_bowed_reed.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define IND03_PI        3.14159265358979323846264338327950288
#define IND03_TWO_PI    6.28318530717958647692528676655900577
#define IND03_PIO2      1.57079632679489661923132169163975144
#define IND03_PIO6      0.52359877559829887307710723054658381
#define IND03_INV_PIO2  0.63661977236758134307553505349005745
#define IND03_LN2       0.69314718055994530941723212145817657
#define IND03_SQRT3     1.73205080756887729352744634150587237
#define IND03_TAN_PI_12 0.26794919243112270647255365849412763

static int ind_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int ind_isfinite_f(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double ind_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static float ind_abs_f(float x) {
    return x < 0.0f ? -x : x;
}

static double ind_min_d(double a, double b) {
    return a <= b ? a : b;
}

static double ind_max_d(double a, double b) {
    return a >= b ? a : b;
}

static double ind_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double ind_flush_unchecked(double x) {
    if (!ind_isfinite_d(x) || x == 0.0 || ind_abs_d(x) < IND03_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static double ind_floor(double x) {
    double t;
    if (!ind_isfinite_d(x)) {
        return x;
    }
    if (ind_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x < t) ? (t - 1.0) : t;
}

static double ind_ceil(double x) {
    double t;
    if (!ind_isfinite_d(x)) {
        return x;
    }
    if (ind_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x > t) ? (t + 1.0) : t;
}

static double ind_round(double x) {
    double ax;
    double fl;
    double frac;
    double r;
    if (!ind_isfinite_d(x)) {
        return x;
    }
    ax = ind_abs_d(x);
    if (ax >= 4503599627370496.0) {
        return x;
    }
    fl = ind_floor(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

static double ind_fract(double x) {
    if (!ind_isfinite_d(x)) {
        return 0.0;
    }
    return x - ind_floor(x);
}

static double ind_sqrt(double x) {
    double scaled;
    double factor;
    double g;
    int i;
    if (x <= 0.0 || !ind_isfinite_d(x)) {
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

static void ind_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!ind_isfinite_d(x) || ind_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (ind_abs_d(x) > 1e6) {
        int64_t turns = (int64_t)(x / IND03_TWO_PI);
        x -= (double)turns * IND03_TWO_PI;
    }

    q_raw = x * IND03_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > IND03_PIO2) {
        r -= IND03_PIO2;
        q += 1;
    } else if (r < -IND03_PIO2) {
        r += IND03_PIO2;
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

static double ind_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    ind_sincos(x, &s, &c);
    return s;
}

static double ind_cos(double x) {
    double s = 0.0;
    double c = 1.0;
    ind_sincos(x, &s, &c);
    return c;
}

static double ind_atan_pos(double z) {
    int inverted = 0;
    double add = 0.0;
    double z2;
    double p;
    double val;

    if (z == 0.0) {
        return 0.0;
    }
    if (z > 1.0) {
        z = 1.0 / z;
        inverted = 1;
    }
    if (z > IND03_TAN_PI_12) {
        z = (z * IND03_SQRT3 - 1.0) / (IND03_SQRT3 + z);
        add = IND03_PIO6;
    }
    z2 = z * z;
    p = -1.0 / 23.0;
    p = (1.0 / 21.0) + z2 * p;
    p = -(1.0 / 19.0) + z2 * p;
    p = (1.0 / 17.0) + z2 * p;
    p = -(1.0 / 15.0) + z2 * p;
    p = (1.0 / 13.0) + z2 * p;
    p = -(1.0 / 11.0) + z2 * p;
    p = (1.0 / 9.0) + z2 * p;
    p = -(1.0 / 7.0) + z2 * p;
    p = (1.0 / 5.0) + z2 * p;
    p = -(1.0 / 3.0) + z2 * p;
    p = 1.0 + z2 * p;
    val = add + z * p;
    return inverted ? (IND03_PIO2 - val) : val;
}

static double ind_atan2(double y, double x) {
    double a;
    if (!ind_isfinite_d(y) || !ind_isfinite_d(x)) {
        return 0.0;
    }
    if (x > 0.0) {
        if (y == 0.0) {
            return 0.0;
        }
        return y >= 0.0 ? ind_atan_pos(y / x) : -ind_atan_pos(-y / x);
    }
    if (x < 0.0) {
        if (y == 0.0) {
            return IND03_PI;
        }
        a = y >= 0.0 ? ind_atan_pos(y / (-x)) : -ind_atan_pos((-y) / (-x));
        return y >= 0.0 ? (IND03_PI - a) : (-IND03_PI - a);
    }
    if (y > 0.0) {
        return IND03_PIO2;
    }
    if (y < 0.0) {
        return -IND03_PIO2;
    }
    return 0.0;
}

static double ind_pow2i(int k) {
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

static double ind_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!ind_isfinite_d(x)) {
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
        double v = (sum * ind_pow2i(1023)) * 2.0;
        return ind_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * ind_pow2i(k);
}

static double ind_ln_norm(double x, int *k_out) {
    static const double SQRT_HALF = 0.70710678118654752440;
    static const double SQRT_TWO  = 1.41421356237309504880;
    double m = x;
    int k = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;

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
    *k_out = k;
    return 2.0 * sum;
}

static double ind_log2(double x) {
    int k = 0;
    double ln_m;
    if (!ind_isfinite_d(x) || x <= 0.0) {
        return 0.0;
    }
    if (x == 1.0) {
        return 0.0;
    }
    ln_m = ind_ln_norm(x, &k);
    return (double)k + ln_m / IND03_LN2;
}

static double ind_pow2(double exponent) {
    double kf;
    int k;
    double frac;
    if (!ind_isfinite_d(exponent)) {
        return 0.0;
    }
    if (exponent == 0.0) {
        return 1.0;
    }
    if (exponent < -1022.0) {
        return 0.0;
    }
    if (exponent > 1023.0) {
        return DBL_MAX;
    }
    kf = ind_round(exponent);
    k = (int)kf;
    frac = exponent - kf;
    return ind_pow2i(k) * ind_exp(frac * IND03_LN2);
}

static double ind_tanh(double x) {
    double ax;
    double t;
    if (!ind_isfinite_d(x)) {
        return x > 0.0 ? 1.0 : -1.0;
    }
    ax = ind_abs_d(x);
    if (ax < 1.0e-4) {
        double x2 = ax * ax;
        t = ax * (1.0 - x2 * (1.0 / 3.0 - x2 * (2.0 / 15.0 - x2 * (17.0 / 315.0))));
    } else if (ax >= 20.0) {
        t = 1.0;
    } else {
        double em2 = ind_exp(-2.0 * ax);
        t = (1.0 - em2) / (1.0 + em2);
    }
    return x < 0.0 ? -t : t;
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

static int ranges_overlap(const void *a, size_t a_bytes, const void *b, size_t b_bytes) {
    uintptr_t pa = (uintptr_t)a;
    uintptr_t pb = (uintptr_t)b;
    if (a_bytes == 0u || b_bytes == 0u) {
        return 0;
    }
    if (pa <= pb) {
        return (pb - pa) < a_bytes;
    }
    return (pa - pb) < b_bytes;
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

/* ================================================================== */
/* Public Error String & Validation Functions                         */
/* ================================================================== */

const char *ind03_error_str(ind03_error_t err) {
    switch (err) {
        case IND03_OK:                        return "ok";
        case IND03_ERR_NON_FINITE_INPUT:      return "non-finite floating-point input";
        case IND03_ERR_SUBNORMAL_INPUT:       return "subnormal positive input below 1e-30";
        case IND03_ERR_ZERO_DIVISION:         return "divisor must be non-zero";
        case IND03_ERR_OUT_OF_RANGE:          return "parameter out of range";
        case IND03_ERR_LIMIT_EXCEEDED:        return "resource limit exceeded";
        case IND03_ERR_INVALID_VOICE_INDEX:   return "voice or slot index out of bounds";
        case IND03_ERR_INVALID_CONFIGURATION: return "invalid instrument configuration";
        case IND03_ERR_NON_FINITE_OUTPUT:     return "internal DSP stage produced non-finite output";
        case IND03_ERR_NULL_POINTER:          return "null pointer";
        case IND03_ERR_CHECKED_OVERFLOW:      return "checked integer arithmetic overflow";
        case IND03_ERR_OVERLAP:               return "overlapping buffer ranges";
        case IND03_ERR_ALLOC:                 return "memory allocation failed";
        default:                              return "unknown error";
    }
}

ind03_error_t ind03_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    *out = ind_flush_unchecked(x);
    return IND03_OK;
}

ind03_error_t ind03_validate_finite(double value) {
    if (!ind_isfinite_d(value)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    return IND03_OK;
}

ind03_error_t ind03_validate_positive_finite(double value) {
    if (!ind_isfinite_d(value)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    if (value <= 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    if (value < IND03_SUBNORMAL_THRESHOLD) {
        return IND03_ERR_SUBNORMAL_INPUT;
    }
    return IND03_OK;
}

ind03_error_t ind03_validate_positive_range_finite(double value, double min_val, double max_val,
                                                   double *out) {
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_positive_finite(value);
    if (err != IND03_OK) {
        return err;
    }
    if (value < min_val || value > max_val) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    *out = value;
    return IND03_OK;
}

ind03_error_t ind03_validate_range_finite(double value, double min_val, double max_val,
                                          double *out) {
    double canon;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(value)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    canon = ind_flush_unchecked(value);
    if (canon < min_val || canon > max_val) {
        return IND03_ERR_SUBNORMAL_INPUT;
    }
    *out = canon;
    return IND03_OK;
}

ind03_error_t ind03_validate_sample_rate(double sample_rate_hz, double *out) {
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(sample_rate_hz)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    if (sample_rate_hz == 0.0) {
        return IND03_ERR_ZERO_DIVISION;
    }
    if (sample_rate_hz > 0.0 && sample_rate_hz < IND03_SUBNORMAL_THRESHOLD) {
        return IND03_ERR_SUBNORMAL_INPUT;
    }
    if (sample_rate_hz < IND03_MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > IND03_MAX_SAMPLE_RATE_HZ) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    *out = ind_flush_unchecked(sample_rate_hz);
    return IND03_OK;
}

double ind03_max_derived_freq_hz(double sample_rate_hz) {
    return ind_min_d(sample_rate_hz * 0.45, IND03_MAX_FREQ_HZ);
}

ind03_error_t ind03_validate_frequency_hz(double freq_hz, double sample_rate_hz, double *out) {
    double sr = 0.0;
    double upper;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    upper = ind03_max_derived_freq_hz(sr);
    return ind03_validate_positive_range_finite(freq_hz, IND03_MIN_FREQ_HZ, upper, out);
}

ind03_error_t ind03_clamp_derived_freq_hz(double freq_hz, double sample_rate_hz, double *out) {
    double sr = 0.0;
    double upper;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    if (!ind_isfinite_d(freq_hz)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    upper = ind_max_d(ind03_max_derived_freq_hz(sr), IND03_MIN_FREQ_HZ);
    *out = ind_clamp_d(freq_hz, IND03_MIN_FREQ_HZ, upper);
    return IND03_OK;
}

ind03_error_t ind03_validate_block_len(size_t len) {
    if (len > IND03_MAX_BLOCK_SAMPLES) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    return IND03_OK;
}

ind03_error_t ind03_validate_pole_radius(double pole, double *out) {
    double ap;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(pole)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    ap = ind_abs_d(pole);
    if (ap >= 1.0 || ap > IND03_MAX_POLE_RADIUS) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    *out = ind_flush_unchecked(pole);
    return IND03_OK;
}

ind03_error_t ind03_validate_bridge_coupling(double k, double *out) {
    double ak;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(k)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    ak = ind_abs_d(k);
    if (ak >= 1.0 || ak > IND03_MAX_BRIDGE_COUPLING) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    *out = ind_flush_unchecked(k);
    return IND03_OK;
}

ind03_error_t ind03_cents_to_ratio(double cents, double *out) {
    double c = 0.0;
    double ratio;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(cents, -12000.0, 12000.0, &c);
    if (err != IND03_OK) {
        return err;
    }
    ratio = ind_pow2(c / 1200.0);
    if (!ind_isfinite_d(ratio)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    *out = ratio;
    return IND03_OK;
}

ind03_error_t ind03_safe_soft_clip(double x, double *out) {
    double y;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    y = ind_tanh(x);
    if (!ind_isfinite_d(y)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    *out = ind_flush_unchecked(y);
    return IND03_OK;
}

ind03_error_t ind03_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    if (ind_abs_d(x) > (double)FLT_MAX) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!ind_isfinite_f(f)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    if (f == 0.0f || ind_abs_f(f) < FLT_MIN) {
        f = 0.0f;
    }
    *out = f;
    return IND03_OK;
}

/* ================================================================== */
/* SplitMix64                                                         */
/* ================================================================== */

void ind03_splitmix64_init(ind03_splitmix64_t *rng, uint64_t seed) {
    if (rng == NULL) {
        return;
    }
    rng->state = seed;
}

uint64_t ind03_splitmix64_next_u64(ind03_splitmix64_t *rng) {
    uint64_t z;
    if (rng == NULL) {
        return 0u;
    }
    rng->state += UINT64_C(0x9e3779b97f4a7c15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}

double ind03_splitmix64_next_unit(ind03_splitmix64_t *rng) {
    uint64_t u = ind03_splitmix64_next_u64(rng);
    return (double)(u >> 11) / 9007199254740992.0;
}

double ind03_splitmix64_next_bipolar(ind03_splitmix64_t *rng) {
    return ind_flush_unchecked(ind03_splitmix64_next_unit(rng) * 2.0 - 1.0);
}

/* ================================================================== */
/* WaveguideDelay                                                     */
/* ================================================================== */

struct ind03_waveguide_delay {
    double *buffer;
    size_t len;
    size_t write_idx;
    size_t max_delay;
};

static ind03_error_t wg_init(struct ind03_waveguide_delay *wg, size_t max_delay_samples) {
    size_t len = 0u;
    size_t bytes = 0u;
    if (wg == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(wg, 0, sizeof(*wg));
    if (max_delay_samples == 0u) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    if (max_delay_samples > IND03_MAX_DELAY_SAMPLES) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_add_size(max_delay_samples, 4u, &len) ||
        !checked_mul_size(len, sizeof(double), &bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    wg->buffer = (double *)calloc(len, sizeof(double));
    if (wg->buffer == NULL) {
        return IND03_ERR_ALLOC;
    }
    wg->len = len;
    wg->write_idx = 0u;
    wg->max_delay = max_delay_samples;
    return IND03_OK;
}

static void wg_fini(struct ind03_waveguide_delay *wg) {
    if (wg == NULL) {
        return;
    }
    if (wg->buffer != NULL) {
        size_t bytes = 0u;
        if (checked_mul_size(wg->len, sizeof(double), &bytes)) {
            secure_zero_bytes(wg->buffer, bytes);
        }
        free(wg->buffer);
        wg->buffer = NULL;
    }
    secure_zero_bytes(wg, sizeof(*wg));
}

static ind03_error_t wg_clone(const struct ind03_waveguide_delay *src,
                              struct ind03_waveguide_delay *dst) {
    size_t bytes = 0u;
    if (src == NULL || dst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(dst, 0, sizeof(*dst));
    if (src->len == 0u || src->buffer == NULL) {
        return IND03_ERR_INVALID_CONFIGURATION;
    }
    if (!checked_mul_size(src->len, sizeof(double), &bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    dst->buffer = (double *)calloc(src->len, sizeof(double));
    if (dst->buffer == NULL) {
        return IND03_ERR_ALLOC;
    }
    memcpy(dst->buffer, src->buffer, bytes);
    dst->len = src->len;
    dst->write_idx = src->write_idx;
    dst->max_delay = src->max_delay;
    return IND03_OK;
}

static int wg_equals(const struct ind03_waveguide_delay *a,
                     const struct ind03_waveguide_delay *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return 0;
    }
    if (a->len != b->len || a->write_idx != b->write_idx || a->max_delay != b->max_delay) {
        return 0;
    }
    for (i = 0u; i < a->len; ++i) {
        if (a->buffer[i] != b->buffer[i]) {
            return 0;
        }
    }
    return 1;
}

static void wg_reset(struct ind03_waveguide_delay *wg) {
    size_t bytes = 0u;
    if (wg == NULL || wg->buffer == NULL) {
        return;
    }
    if (checked_mul_size(wg->len, sizeof(double), &bytes)) {
        memset(wg->buffer, 0, bytes);
    }
    wg->write_idx = 0u;
}

static ind03_error_t wg_read_fractional(const struct ind03_waveguide_delay *wg,
                                        double delay_samples, double *out) {
    double upper;
    double clamped;
    size_t int_part;
    double frac;
    size_t len;
    size_t idx0;
    size_t idx1;
    double s0;
    double s1;
    double val;

    if (wg == NULL || out == NULL || wg->buffer == NULL || wg->len == 0u) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(delay_samples)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    upper = (double)wg->max_delay;
    clamped = ind_clamp_d(delay_samples, 1.0, upper);
    int_part = (size_t)ind_floor(clamped);
    frac = clamped - (double)int_part;
    len = wg->len;
    idx0 = (wg->write_idx + len - int_part) % len;
    idx1 = (idx0 == 0u) ? (len - 1u) : (idx0 - 1u);
    s0 = wg->buffer[idx0];
    s1 = wg->buffer[idx1];
    val = s0 + frac * (s1 - s0);
    if (!ind_isfinite_d(val)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    *out = ind_flush_unchecked(val);
    return IND03_OK;
}

static ind03_error_t wg_push(struct ind03_waveguide_delay *wg, double sample) {
    if (wg == NULL || wg->buffer == NULL || wg->len == 0u) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(sample)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    wg->buffer[wg->write_idx] = ind_flush_unchecked(sample);
    wg->write_idx = (wg->write_idx + 1u) % wg->len;
    return IND03_OK;
}

ind03_error_t ind03_waveguide_delay_create(size_t max_delay_samples,
                                           ind03_waveguide_delay_t **out) {
    ind03_waveguide_delay_t *p;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    p = (ind03_waveguide_delay_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    err = wg_init(p, max_delay_samples);
    if (err != IND03_OK) {
        free(p);
        return err;
    }
    *out = p;
    return IND03_OK;
}

void ind03_waveguide_delay_destroy(ind03_waveguide_delay_t **delay) {
    if (delay == NULL || *delay == NULL) {
        return;
    }
    wg_fini(*delay);
    free(*delay);
    *delay = NULL;
}

ind03_error_t ind03_waveguide_delay_reset(ind03_waveguide_delay_t *delay) {
    if (delay == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    wg_reset(delay);
    return IND03_OK;
}

size_t ind03_waveguide_delay_max_delay(const ind03_waveguide_delay_t *delay) {
    return (delay == NULL) ? 0u : delay->max_delay;
}

ind03_error_t ind03_waveguide_delay_read_fractional(const ind03_waveguide_delay_t *delay,
                                                    double delay_samples, double *out) {
    return wg_read_fractional(delay, delay_samples, out);
}

ind03_error_t ind03_waveguide_delay_push(ind03_waveguide_delay_t *delay, double sample) {
    return wg_push(delay, sample);
}

/* ================================================================== */
/* OnePoleLoss & DcBlocker                                            */
/* ================================================================== */

static ind03_error_t validate_one_pole_loss(const ind03_one_pole_loss_t *loss, double *g_out) {
    double g = 0.0;
    ind03_error_t err;
    err = ind03_validate_pole_radius(loss->g, &g);
    if (err != IND03_OK) {
        return err;
    }
    if (g < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    if (!ind_isfinite_d(loss->state)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    *g_out = g;
    return IND03_OK;
}

ind03_error_t ind03_one_pole_loss_init(ind03_one_pole_loss_t *loss, double g) {
    double vg = 0.0;
    ind03_error_t err;
    if (loss == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_pole_radius(g, &vg);
    if (err != IND03_OK) {
        return err;
    }
    if (vg < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    loss->g = vg;
    loss->state = 0.0;
    return IND03_OK;
}

ind03_error_t ind03_one_pole_loss_set_damping(ind03_one_pole_loss_t *loss, double g) {
    double cur_g = 0.0;
    double vg = 0.0;
    ind03_error_t err;
    if (loss == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_one_pole_loss(loss, &cur_g);
    if (err != IND03_OK) {
        return err;
    }
    (void)cur_g;
    err = ind03_validate_pole_radius(g, &vg);
    if (err != IND03_OK) {
        return err;
    }
    if (vg < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    loss->g = vg;
    return IND03_OK;
}

void ind03_one_pole_loss_reset(ind03_one_pole_loss_t *loss) {
    if (loss != NULL) {
        loss->state = 0.0;
    }
}

ind03_error_t ind03_one_pole_loss_process(ind03_one_pole_loss_t *loss, double x, double *out) {
    double g = 0.0;
    double next;
    double clean;
    ind03_error_t err;
    if (loss == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_one_pole_loss(loss, &g);
    if (err != IND03_OK) {
        return err;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    next = (1.0 - g) * x + g * loss->state;
    if (!ind_isfinite_d(next)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    clean = ind_flush_unchecked(next);
    loss->state = clean;
    *out = clean;
    return IND03_OK;
}

static ind03_error_t validate_dc_blocker(const ind03_dc_blocker_t *dc,
                                         double *r_out, double *gain_out) {
    double vr = 0.0;
    double vg = 0.0;
    ind03_error_t err;
    err = ind03_validate_range_finite(dc->r, 0.95, IND03_MAX_POLE_RADIUS, &vr);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_positive_range_finite(dc->gain, 0.97, 1.0, &vg);
    if (err != IND03_OK) {
        return err;
    }
    if (!ind_isfinite_d(dc->x_prev) || !ind_isfinite_d(dc->y_prev)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    *r_out = vr;
    *gain_out = vg;
    return IND03_OK;
}

ind03_error_t ind03_dc_blocker_init(ind03_dc_blocker_t *dc, double r) {
    double vr = 0.0;
    ind03_error_t err;
    if (dc == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(r, 0.95, IND03_MAX_POLE_RADIUS, &vr);
    if (err != IND03_OK) {
        return err;
    }
    dc->r = vr;
    dc->gain = 0.5 * (1.0 + vr);
    dc->x_prev = 0.0;
    dc->y_prev = 0.0;
    return IND03_OK;
}

void ind03_dc_blocker_reset(ind03_dc_blocker_t *dc) {
    if (dc != NULL) {
        dc->x_prev = 0.0;
        dc->y_prev = 0.0;
    }
}

ind03_error_t ind03_dc_blocker_process(ind03_dc_blocker_t *dc, double x, double *out) {
    double vr = 0.0;
    double vg = 0.0;
    double y;
    ind03_error_t err;
    if (dc == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_dc_blocker(dc, &vr, &vg);
    if (err != IND03_OK) {
        return err;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    y = vg * (x - dc->x_prev) + vr * dc->y_prev;
    if (!ind_isfinite_d(y)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    dc->x_prev = ind_flush_unchecked(x);
    dc->y_prev = ind_flush_unchecked(y);
    *out = dc->y_prev;
    return IND03_OK;
}

/* ================================================================== */
/* FormantSpec, FormantFilter, FormantBank                            */
/* ================================================================== */

ind03_error_t ind03_formant_spec_validate(const ind03_formant_spec_t *spec,
                                          double sample_rate_hz,
                                          ind03_formant_spec_t *out) {
    double sr = 0.0;
    double freq_hz = 0.0;
    double bw_upper;
    double bandwidth_hz = 0.0;
    double gain = 0.0;
    ind03_error_t err;

    if (spec == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(spec->freq_hz, sr, &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    bw_upper = ind_min_d(sr * 0.40, 10000.0);
    err = ind03_validate_positive_range_finite(spec->bandwidth_hz, 5.0, bw_upper, &bandwidth_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(spec->gain, 0.0, 4.0, &gain);
    if (err != IND03_OK) {
        return err;
    }
    out->freq_hz = freq_hz;
    out->bandwidth_hz = bandwidth_hz;
    out->gain = gain;
    return IND03_OK;
}

ind03_error_t ind03_formant_filter_init(ind03_formant_filter_t *flt,
                                        const ind03_formant_spec_t *spec,
                                        double sample_rate_hz) {
    ind03_formant_spec_t vs;
    double r_raw;
    double r = 0.0;
    double w0;
    ind03_error_t err;

    if (flt == NULL || spec == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_formant_spec_validate(spec, sample_rate_hz, &vs);
    if (err != IND03_OK) {
        return err;
    }
    r_raw = ind_exp(-IND03_PI * vs.bandwidth_hz / sample_rate_hz);
    err = ind03_validate_pole_radius(ind_clamp_d(r_raw, 0.0, IND03_MAX_POLE_RADIUS), &r);
    if (err != IND03_OK) {
        return err;
    }
    w0 = IND03_TWO_PI * vs.freq_hz / sample_rate_hz;
    flt->a1 = ind_flush_unchecked(-2.0 * r * ind_cos(w0));
    flt->a2 = ind_flush_unchecked(r * r);
    flt->b0 = ind_flush_unchecked(vs.gain * (1.0 - r));
    flt->x1 = 0.0;
    flt->x2 = 0.0;
    flt->y1 = 0.0;
    flt->y2 = 0.0;
    flt->pole_radius = r;
    return IND03_OK;
}

static ind03_error_t validate_formant_filter(const ind03_formant_filter_t *flt) {
    double r = 0.0;
    double a1 = 0.0;
    double a2 = 0.0;
    double b0 = 0.0;
    double r_max = IND03_MAX_POLE_RADIUS;
    ind03_error_t err;

    err = ind03_validate_positive_range_finite(flt->pole_radius, IND03_SUBNORMAL_THRESHOLD,
                                               r_max, &r);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(flt->a2, 0.0, r_max * r_max, &a2);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(flt->a1, -2.0 * r_max, 2.0 * r_max, &a1);
    if (err != IND03_OK) {
        return err;
    }
    if (ind_abs_d(a1) >= 1.0 + a2 ||
        (r_max * r_max + a2 - ind_abs_d(a1) * r_max) < -1.0e-12) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_range_finite(flt->b0, 0.0, 4.0, &b0);
    if (err != IND03_OK) {
        return err;
    }
    if (!ind_isfinite_d(flt->x1) || !ind_isfinite_d(flt->x2) ||
        !ind_isfinite_d(flt->y1) || !ind_isfinite_d(flt->y2)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    return IND03_OK;
}

double ind03_formant_filter_pole_radius(const ind03_formant_filter_t *flt) {
    if (flt == NULL || validate_formant_filter(flt) != IND03_OK) {
        return 0.0;
    }
    return flt->pole_radius;
}

void ind03_formant_filter_reset(ind03_formant_filter_t *flt) {
    if (flt != NULL) {
        flt->x1 = 0.0;
        flt->x2 = 0.0;
        flt->y1 = 0.0;
        flt->y2 = 0.0;
    }
}

ind03_error_t ind03_formant_filter_process(ind03_formant_filter_t *flt, double x, double *out) {
    double y;
    ind03_error_t err;
    if (flt == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_formant_filter(flt);
    if (err != IND03_OK) {
        return err;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    y = flt->b0 * (x - flt->x2) - flt->a1 * flt->y1 - flt->a2 * flt->y2;
    if (!ind_isfinite_d(y)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    flt->x2 = flt->x1;
    flt->x1 = ind_flush_unchecked(x);
    flt->y2 = flt->y1;
    flt->y1 = ind_flush_unchecked(y);
    *out = flt->y1;
    return IND03_OK;
}

struct ind03_formant_bank {
    ind03_formant_filter_t *filters;
    size_t count;
};

static ind03_error_t fb_init(struct ind03_formant_bank *bank,
                             const ind03_formant_spec_t *specs, size_t count,
                             double sample_rate_hz) {
    double sr = 0.0;
    size_t i;
    ind03_error_t err;

    if (bank == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(bank, 0, sizeof(*bank));
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    if (count > IND03_MAX_FORMANTS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (count == 0u) {
        return IND03_OK;
    }
    if (specs == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    bank->filters = (ind03_formant_filter_t *)calloc(count, sizeof(ind03_formant_filter_t));
    if (bank->filters == NULL) {
        return IND03_ERR_ALLOC;
    }
    bank->count = count;
    for (i = 0u; i < count; ++i) {
        err = ind03_formant_filter_init(&bank->filters[i], &specs[i], sr);
        if (err != IND03_OK) {
            secure_zero_bytes(bank->filters, count * sizeof(ind03_formant_filter_t));
            free(bank->filters);
            bank->filters = NULL;
            bank->count = 0u;
            return err;
        }
    }
    return IND03_OK;
}

static void fb_fini(struct ind03_formant_bank *bank) {
    if (bank == NULL) {
        return;
    }
    if (bank->filters != NULL) {
        size_t bytes = 0u;
        if (checked_mul_size(bank->count, sizeof(ind03_formant_filter_t), &bytes)) {
            secure_zero_bytes(bank->filters, bytes);
        }
        free(bank->filters);
        bank->filters = NULL;
    }
    secure_zero_bytes(bank, sizeof(*bank));
}

static ind03_error_t fb_clone(const struct ind03_formant_bank *src,
                              struct ind03_formant_bank *dst) {
    size_t bytes = 0u;
    if (src == NULL || dst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(dst, 0, sizeof(*dst));
    if (src->count == 0u) {
        return IND03_OK;
    }
    if (src->filters == NULL || !checked_mul_size(src->count, sizeof(ind03_formant_filter_t), &bytes)) {
        return IND03_ERR_INVALID_CONFIGURATION;
    }
    dst->filters = (ind03_formant_filter_t *)calloc(src->count, sizeof(ind03_formant_filter_t));
    if (dst->filters == NULL) {
        return IND03_ERR_ALLOC;
    }
    memcpy(dst->filters, src->filters, bytes);
    dst->count = src->count;
    return IND03_OK;
}

static int fb_equals(const struct ind03_formant_bank *a, const struct ind03_formant_bank *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return 0;
    }
    if (a->count != b->count) {
        return 0;
    }
    for (i = 0u; i < a->count; ++i) {
        const ind03_formant_filter_t *fa = &a->filters[i];
        const ind03_formant_filter_t *fb = &b->filters[i];
        if (fa->a1 != fb->a1 || fa->a2 != fb->a2 || fa->b0 != fb->b0 ||
            fa->x1 != fb->x1 || fa->x2 != fb->x2 ||
            fa->y1 != fb->y1 || fa->y2 != fb->y2 ||
            fa->pole_radius != fb->pole_radius) {
            return 0;
        }
    }
    return 1;
}

static void fb_reset(struct ind03_formant_bank *bank) {
    size_t i;
    if (bank == NULL || bank->filters == NULL) {
        return;
    }
    for (i = 0u; i < bank->count; ++i) {
        ind03_formant_filter_reset(&bank->filters[i]);
    }
}

static ind03_error_t fb_process(struct ind03_formant_bank *bank, double x, double *out) {
    double sum = 0.0;
    double norm;
    double val;
    size_t i;
    ind03_error_t err;

    if (bank == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND03_ERR_NON_FINITE_INPUT;
    }
    if (bank->count == 0u) {
        *out = 0.0;
        return IND03_OK;
    }
    for (i = 0u; i < bank->count; ++i) {
        double fy = 0.0;
        err = ind03_formant_filter_process(&bank->filters[i], x, &fy);
        if (err != IND03_OK) {
            return err;
        }
        sum += fy;
    }
    norm = 1.0 / ind_sqrt((double)bank->count);
    val = sum * norm;
    if (!ind_isfinite_d(val)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    *out = ind_flush_unchecked(val);
    return IND03_OK;
}

ind03_error_t ind03_formant_bank_create(const ind03_formant_spec_t *specs, size_t count,
                                        double sample_rate_hz, ind03_formant_bank_t **out) {
    ind03_formant_bank_t *p;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    p = (ind03_formant_bank_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    err = fb_init(p, specs, count, sample_rate_hz);
    if (err != IND03_OK) {
        free(p);
        return err;
    }
    *out = p;
    return IND03_OK;
}

void ind03_formant_bank_destroy(ind03_formant_bank_t **bank) {
    if (bank == NULL || *bank == NULL) {
        return;
    }
    fb_fini(*bank);
    free(*bank);
    *bank = NULL;
}

size_t ind03_formant_bank_len(const ind03_formant_bank_t *bank) {
    return (bank == NULL) ? 0u : bank->count;
}

void ind03_formant_bank_reset(ind03_formant_bank_t *bank) {
    fb_reset(bank);
}

ind03_error_t ind03_formant_bank_process(ind03_formant_bank_t *bank, double x, double *out) {
    return fb_process(bank, x, out);
}

/* ================================================================== */
/* PitchExpression                                                    */
/* ================================================================== */

static double compute_glide_coeff(double glide_seconds, double sample_rate_hz) {
    double tau_samples;
    if (glide_seconds <= 0.0) {
        return 0.0;
    }
    tau_samples = ind_max_d(glide_seconds * sample_rate_hz, 1.0);
    return ind_clamp_d(ind_exp(-1.0 / tau_samples), 0.0, IND03_MAX_POLE_RADIUS);
}

ind03_error_t ind03_pitch_expression_init(ind03_pitch_expression_t *expr,
                                          double sample_rate_hz,
                                          double base_freq_hz,
                                          double glide_seconds,
                                          double gamaka_rate_hz,
                                          double gamaka_depth_cents) {
    double sr = 0.0;
    double freq = 0.0;
    double glide = 0.0;
    double rate = 0.0;
    double depth = 0.0;
    ind03_error_t err;

    if (expr == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(base_freq_hz, sr, &freq);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(glide_seconds, 0.0, IND03_MAX_GLIDE_SECONDS, &glide);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(gamaka_rate_hz, 0.0, 30.0, &rate);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(gamaka_depth_cents, 0.0, IND03_MAX_ORNAMENT_CENTS, &depth);
    if (err != IND03_OK) {
        return err;
    }

    memset(expr, 0, sizeof(*expr));
    expr->base_freq_hz = freq;
    expr->current_cents = 0.0;
    expr->target_cents = 0.0;
    expr->glide_seconds = glide;
    expr->glide_coeff = compute_glide_coeff(glide, sr);
    expr->gamaka_rate_hz = rate;
    expr->gamaka_depth_cents = depth;
    expr->gamaka_phase = 0.0;
    expr->murki_depth_cents = 0.0;
    expr->murki_total_samples = 0u;
    expr->murki_elapsed_samples = 0u;
    expr->sample_rate_hz = sr;
    return IND03_OK;
}

static ind03_error_t validate_pitch_expression(const ind03_pitch_expression_t *expr,
                                               ind03_pitch_expression_t *out) {
    ind03_pitch_expression_t tmp;
    ind03_error_t err;

    memset(&tmp, 0, sizeof(tmp));
    err = ind03_validate_sample_rate(expr->sample_rate_hz, &tmp.sample_rate_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(expr->base_freq_hz, tmp.sample_rate_hz, &tmp.base_freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(expr->current_cents, -12000.0, 12000.0, &tmp.current_cents);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(expr->target_cents, -IND03_MAX_MEEND_CENTS,
                                      IND03_MAX_MEEND_CENTS, &tmp.target_cents);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(expr->glide_seconds, 0.0, IND03_MAX_GLIDE_SECONDS,
                                      &tmp.glide_seconds);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_pole_radius(expr->glide_coeff, &tmp.glide_coeff);
    if (err != IND03_OK) {
        return err;
    }
    if (tmp.glide_coeff < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_range_finite(expr->gamaka_rate_hz, 0.0, 30.0, &tmp.gamaka_rate_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(expr->gamaka_depth_cents, 0.0, IND03_MAX_ORNAMENT_CENTS,
                                      &tmp.gamaka_depth_cents);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(expr->gamaka_phase, 0.0, 1.0, &tmp.gamaka_phase);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(expr->murki_depth_cents, -IND03_MAX_ORNAMENT_CENTS,
                                      IND03_MAX_ORNAMENT_CENTS, &tmp.murki_depth_cents);
    if (err != IND03_OK) {
        return err;
    }
    if (expr->murki_total_samples > (size_t)IND03_MAX_SAMPLE_RATE_HZ ||
        expr->murki_elapsed_samples > expr->murki_total_samples) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    tmp.murki_total_samples = expr->murki_total_samples;
    tmp.murki_elapsed_samples = expr->murki_elapsed_samples;
    *out = tmp;
    return IND03_OK;
}

ind03_error_t ind03_pitch_expression_target_freq_hz(const ind03_pitch_expression_t *expr,
                                                    double *out) {
    ind03_pitch_expression_t st;
    double ratio = 0.0;
    ind03_error_t err;
    if (expr == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_cents_to_ratio(st.target_cents, &ratio);
    if (err != IND03_OK) {
        return err;
    }
    return ind03_clamp_derived_freq_hz(st.base_freq_hz * ratio, st.sample_rate_hz, out);
}

double ind03_pitch_expression_current_cents(const ind03_pitch_expression_t *expr) {
    ind03_pitch_expression_t st;
    if (expr == NULL || validate_pitch_expression(expr, &st) != IND03_OK) {
        return 0.0;
    }
    return st.current_cents;
}

ind03_error_t ind03_pitch_expression_set_meend_cents(ind03_pitch_expression_t *expr,
                                                     double cents) {
    ind03_pitch_expression_t st;
    double validated = 0.0;
    ind03_error_t err;
    if (expr == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(cents, -IND03_MAX_MEEND_CENTS, IND03_MAX_MEEND_CENTS,
                                      &validated);
    if (err != IND03_OK) {
        return err;
    }
    expr->target_cents = validated;
    return IND03_OK;
}

ind03_error_t ind03_pitch_expression_set_target_frequency(ind03_pitch_expression_t *expr,
                                                          double freq_hz) {
    ind03_pitch_expression_t st;
    double f = 0.0;
    double shift_cents;
    double next_current;
    ind03_error_t err;
    if (expr == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(freq_hz, st.sample_rate_hz, &f);
    if (err != IND03_OK) {
        return err;
    }
    shift_cents = 1200.0 * ind_log2(st.base_freq_hz / f);
    if (!ind_isfinite_d(shift_cents)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    next_current = ind_flush_unchecked(ind_clamp_d(st.current_cents + shift_cents,
                                                   -12000.0, 12000.0));
    expr->base_freq_hz = f;
    expr->current_cents = next_current;
    expr->target_cents = 0.0;
    return IND03_OK;
}

ind03_error_t ind03_pitch_expression_set_glide_seconds(ind03_pitch_expression_t *expr,
                                                       double seconds) {
    ind03_pitch_expression_t st;
    double validated = 0.0;
    ind03_error_t err;
    if (expr == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(seconds, 0.0, IND03_MAX_GLIDE_SECONDS, &validated);
    if (err != IND03_OK) {
        return err;
    }
    expr->glide_seconds = validated;
    expr->glide_coeff = compute_glide_coeff(validated, st.sample_rate_hz);
    return IND03_OK;
}

ind03_error_t ind03_pitch_expression_set_gamaka(ind03_pitch_expression_t *expr,
                                                double rate_hz, double depth_cents) {
    ind03_pitch_expression_t st;
    double rate = 0.0;
    double depth = 0.0;
    ind03_error_t err;
    if (expr == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(rate_hz, 0.0, 30.0, &rate);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(depth_cents, 0.0, IND03_MAX_ORNAMENT_CENTS, &depth);
    if (err != IND03_OK) {
        return err;
    }
    expr->gamaka_rate_hz = rate;
    expr->gamaka_depth_cents = depth;
    return IND03_OK;
}

ind03_error_t ind03_pitch_expression_trigger_murki(ind03_pitch_expression_t *expr,
                                                   double depth_cents,
                                                   double duration_seconds) {
    ind03_pitch_expression_t st;
    double depth = 0.0;
    double dur = 0.0;
    size_t total;
    ind03_error_t err;
    if (expr == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(depth_cents, -IND03_MAX_ORNAMENT_CENTS,
                                      IND03_MAX_ORNAMENT_CENTS, &depth);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_positive_range_finite(duration_seconds, 0.005, 1.0, &dur);
    if (err != IND03_OK) {
        return err;
    }
    total = (size_t)ind_max_d(ind_round(dur * st.sample_rate_hz), 1.0);
    expr->murki_depth_cents = depth;
    expr->murki_total_samples = total;
    expr->murki_elapsed_samples = 0u;
    return IND03_OK;
}

void ind03_pitch_expression_reset(ind03_pitch_expression_t *expr) {
    if (expr == NULL) {
        return;
    }
    expr->current_cents = 0.0;
    expr->target_cents = 0.0;
    expr->gamaka_phase = 0.0;
    expr->murki_depth_cents = 0.0;
    expr->murki_total_samples = 0u;
    expr->murki_elapsed_samples = 0u;
}

ind03_error_t ind03_pitch_expression_next_freq_hz(ind03_pitch_expression_t *expr, double *out) {
    ind03_pitch_expression_t st;
    double next_current_cents;
    double next_gamaka_phase;
    size_t next_murki_elapsed;
    double gamaka_cents = 0.0;
    double murki_cents = 0.0;
    double total_cents;
    double ratio = 0.0;
    double derived_freq = 0.0;
    ind03_error_t err;

    if (expr == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = validate_pitch_expression(expr, &st);
    if (err != IND03_OK) {
        return err;
    }

    if (st.glide_coeff == 0.0) {
        next_current_cents = st.target_cents;
    } else {
        double next = st.target_cents + st.glide_coeff * (st.current_cents - st.target_cents);
        if (!ind_isfinite_d(next)) {
            return IND03_ERR_NON_FINITE_OUTPUT;
        }
        next_current_cents = ind_flush_unchecked(next);
    }

    next_gamaka_phase = st.gamaka_phase;
    if (st.gamaka_rate_hz > 0.0 && st.gamaka_depth_cents > 0.0) {
        double s;
        next_gamaka_phase = ind_fract(st.gamaka_phase + st.gamaka_rate_hz / st.sample_rate_hz);
        s = ind_sin(IND03_TWO_PI * next_gamaka_phase);
        gamaka_cents = ind_flush_unchecked(st.gamaka_depth_cents * s);
    }

    next_murki_elapsed = st.murki_elapsed_samples;
    if (st.murki_elapsed_samples < st.murki_total_samples) {
        double u = (double)st.murki_elapsed_samples / (double)st.murki_total_samples;
        double turn;
        next_murki_elapsed += 1u;
        turn = ind_sin(IND03_TWO_PI * u) * ind_sin(IND03_PI * u);
        murki_cents = ind_flush_unchecked(st.murki_depth_cents * turn);
    }

    total_cents = ind_clamp_d(next_current_cents + gamaka_cents + murki_cents,
                              -12000.0, 12000.0);
    err = ind03_cents_to_ratio(total_cents, &ratio);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_clamp_derived_freq_hz(st.base_freq_hz * ratio, st.sample_rate_hz, &derived_freq);
    if (err != IND03_OK) {
        return err;
    }

    expr->current_cents = next_current_cents;
    expr->gamaka_phase = next_gamaka_phase;
    expr->murki_elapsed_samples = next_murki_elapsed;
    *out = derived_freq;
    return IND03_OK;
}

static int expr_equals(const ind03_pitch_expression_t *a, const ind03_pitch_expression_t *b) {
    return a->base_freq_hz == b->base_freq_hz &&
           a->current_cents == b->current_cents &&
           a->target_cents == b->target_cents &&
           a->glide_seconds == b->glide_seconds &&
           a->glide_coeff == b->glide_coeff &&
           a->gamaka_rate_hz == b->gamaka_rate_hz &&
           a->gamaka_depth_cents == b->gamaka_depth_cents &&
           a->gamaka_phase == b->gamaka_phase &&
           a->murki_depth_cents == b->murki_depth_cents &&
           a->murki_total_samples == b->murki_total_samples &&
           a->murki_elapsed_samples == b->murki_elapsed_samples &&
           a->sample_rate_hz == b->sample_rate_hz;
}

/* ================================================================== */
/* 1. Bansuri                                                         */
/* ================================================================== */

struct ind03_bansuri {
    double sample_rate_hz;
    double breath_pressure;
    double prev_breath_pressure;
    double breath_noise_level;
    double jet_ratio;
    double bore_damping;
    struct ind03_waveguide_delay bore_delay;
    struct ind03_waveguide_delay jet_delay;
    ind03_one_pole_loss_t bore_loss;
    ind03_one_pole_loss_t noise_shaper;
    ind03_dc_blocker_t loop_dc;
    ind03_dc_blocker_t dc_blocker;
    ind03_pitch_expression_t expr;
    ind03_splitmix64_t rng;
    uint64_t seed;
    ind03_bansuri_config_t config;
};

ind03_error_t ind03_bansuri_default_config(double sample_rate_hz, ind03_bansuri_config_t *out) {
    double sr = 0.0;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    out->sample_rate_hz = sr;
    out->base_freq_hz = ind_min_d(329.6275569128699, sr * 0.40);
    out->breath_pressure = 0.65;
    out->breath_noise_level = 0.04;
    out->jet_ratio = 0.48;
    out->bore_damping = 0.35;
    out->meend_glide_seconds = 0.06;
    out->gamaka_rate_hz = 5.5;
    out->gamaka_depth_cents = 12.0;
    out->seed = UINT64_C(0xBA50000100000001);
    return IND03_OK;
}

ind03_error_t ind03_bansuri_config_validate(const ind03_bansuri_config_t *cfg,
                                            ind03_bansuri_config_t *out) {
    ind03_bansuri_config_t tmp;
    ind03_pitch_expression_t expr;
    ind03_error_t err;

    if (cfg == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(&tmp, 0, sizeof(tmp));
    err = ind03_validate_sample_rate(cfg->sample_rate_hz, &tmp.sample_rate_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(cfg->base_freq_hz, tmp.sample_rate_hz, &tmp.base_freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(cfg->breath_pressure, 0.0, 1.5, &tmp.breath_pressure);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(cfg->breath_noise_level, 0.0, 0.5, &tmp.breath_noise_level);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_positive_range_finite(cfg->jet_ratio, 0.1, 0.9, &tmp.jet_ratio);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_pole_radius(cfg->bore_damping, &tmp.bore_damping);
    if (err != IND03_OK) {
        return err;
    }
    if (tmp.bore_damping < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_pitch_expression_init(&expr, tmp.sample_rate_hz, tmp.base_freq_hz,
                                      cfg->meend_glide_seconds, cfg->gamaka_rate_hz,
                                      cfg->gamaka_depth_cents);
    if (err != IND03_OK) {
        return err;
    }
    tmp.meend_glide_seconds = expr.glide_seconds;
    tmp.gamaka_rate_hz = expr.gamaka_rate_hz;
    tmp.gamaka_depth_cents = expr.gamaka_depth_cents;
    tmp.seed = cfg->seed;
    *out = tmp;
    return IND03_OK;
}

ind03_error_t ind03_bansuri_create(const ind03_bansuri_config_t *cfg, ind03_bansuri_t **out) {
    ind03_bansuri_config_t v;
    ind03_bansuri_t *p;
    size_t max_delay;
    double dc_pole;
    ind03_error_t err;

    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = ind03_bansuri_config_validate(cfg, &v);
    if (err != IND03_OK) {
        return err;
    }
    p = (ind03_bansuri_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    max_delay = (size_t)ind_ceil(v.sample_rate_hz / IND03_MIN_FREQ_HZ);
    if (max_delay < 16u) {
        max_delay = 16u;
    }
    err = wg_init(&p->bore_delay, max_delay);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    err = wg_init(&p->jet_delay, max_delay);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    err = ind03_one_pole_loss_init(&p->bore_loss, v.bore_damping);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    err = ind03_one_pole_loss_init(&p->noise_shaper, 0.45);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    dc_pole = ind_clamp_d(ind_exp(-IND03_TWO_PI * 3.0 / v.sample_rate_hz), 0.95,
                          IND03_MAX_POLE_RADIUS);
    err = ind03_dc_blocker_init(&p->loop_dc, dc_pole);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    err = ind03_dc_blocker_init(&p->dc_blocker, dc_pole);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    err = ind03_pitch_expression_init(&p->expr, v.sample_rate_hz, v.base_freq_hz,
                                      v.meend_glide_seconds, v.gamaka_rate_hz,
                                      v.gamaka_depth_cents);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    p->sample_rate_hz = v.sample_rate_hz;
    p->breath_pressure = v.breath_pressure;
    p->prev_breath_pressure = 0.0;
    p->breath_noise_level = v.breath_noise_level;
    p->jet_ratio = v.jet_ratio;
    p->bore_damping = v.bore_damping;
    ind03_splitmix64_init(&p->rng, v.seed);
    p->seed = v.seed;
    p->config = v;
    *out = p;
    return IND03_OK;
}

ind03_error_t ind03_bansuri_clone(const ind03_bansuri_t *src, ind03_bansuri_t **out) {
    ind03_bansuri_t *p;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    p = (ind03_bansuri_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    *p = *src;
    memset(&p->bore_delay, 0, sizeof(p->bore_delay));
    memset(&p->jet_delay, 0, sizeof(p->jet_delay));
    err = wg_clone(&src->bore_delay, &p->bore_delay);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    err = wg_clone(&src->jet_delay, &p->jet_delay);
    if (err != IND03_OK) {
        ind03_bansuri_destroy(&p);
        return err;
    }
    *out = p;
    return IND03_OK;
}

int ind03_bansuri_equals(const ind03_bansuri_t *a, const ind03_bansuri_t *b) {
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz &&
           a->breath_pressure == b->breath_pressure &&
           a->prev_breath_pressure == b->prev_breath_pressure &&
           a->breath_noise_level == b->breath_noise_level &&
           a->jet_ratio == b->jet_ratio &&
           a->bore_damping == b->bore_damping &&
           a->bore_loss.g == b->bore_loss.g &&
           a->bore_loss.state == b->bore_loss.state &&
           a->noise_shaper.g == b->noise_shaper.g &&
           a->noise_shaper.state == b->noise_shaper.state &&
           a->loop_dc.r == b->loop_dc.r &&
           a->loop_dc.x_prev == b->loop_dc.x_prev &&
           a->loop_dc.y_prev == b->loop_dc.y_prev &&
           a->dc_blocker.r == b->dc_blocker.r &&
           a->dc_blocker.x_prev == b->dc_blocker.x_prev &&
           a->dc_blocker.y_prev == b->dc_blocker.y_prev &&
           a->rng.state == b->rng.state &&
           a->seed == b->seed &&
           expr_equals(&a->expr, &b->expr) &&
           wg_equals(&a->bore_delay, &b->bore_delay) &&
           wg_equals(&a->jet_delay, &b->jet_delay);
}

void ind03_bansuri_destroy(ind03_bansuri_t **inst) {
    ind03_bansuri_t *p;
    if (inst == NULL || *inst == NULL) {
        return;
    }
    p = *inst;
    wg_fini(&p->bore_delay);
    wg_fini(&p->jet_delay);
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *inst = NULL;
}

double ind03_bansuri_sample_rate_hz(const ind03_bansuri_t *inst) {
    return (inst == NULL) ? 0.0 : inst->sample_rate_hz;
}

double ind03_bansuri_breath_pressure(const ind03_bansuri_t *inst) {
    return (inst == NULL) ? 0.0 : inst->breath_pressure;
}

ind03_error_t ind03_bansuri_target_frequency_hz(const ind03_bansuri_t *inst, double *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_target_freq_hz(&inst->expr, out);
}

ind03_error_t ind03_bansuri_get_config(const ind03_bansuri_t *inst, ind03_bansuri_config_t *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = inst->config;
    return IND03_OK;
}

ind03_error_t ind03_bansuri_set_breath_pressure(ind03_bansuri_t *inst, double pressure) {
    double p = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(pressure, 0.0, 1.5, &p);
    if (err != IND03_OK) {
        return err;
    }
    inst->breath_pressure = p;
    inst->config.breath_pressure = p;
    return IND03_OK;
}

ind03_error_t ind03_bansuri_set_target_frequency(ind03_bansuri_t *inst, double freq_hz) {
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_set_target_frequency(&inst->expr, freq_hz);
    if (err == IND03_OK) {
        inst->config.base_freq_hz = inst->expr.base_freq_hz;
    }
    return err;
}

ind03_error_t ind03_bansuri_set_meend_cents(ind03_bansuri_t *inst, double cents) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_set_meend_cents(&inst->expr, cents);
}

ind03_error_t ind03_bansuri_set_meend_glide_seconds(ind03_bansuri_t *inst, double seconds) {
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_set_glide_seconds(&inst->expr, seconds);
    if (err == IND03_OK) {
        inst->config.meend_glide_seconds = inst->expr.glide_seconds;
    }
    return err;
}

ind03_error_t ind03_bansuri_set_gamaka(ind03_bansuri_t *inst, double rate_hz,
                                       double depth_cents) {
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_set_gamaka(&inst->expr, rate_hz, depth_cents);
    if (err == IND03_OK) {
        inst->config.gamaka_rate_hz = inst->expr.gamaka_rate_hz;
        inst->config.gamaka_depth_cents = inst->expr.gamaka_depth_cents;
    }
    return err;
}

ind03_error_t ind03_bansuri_trigger_murki(ind03_bansuri_t *inst, double depth_cents,
                                          double duration_seconds) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_trigger_murki(&inst->expr, depth_cents, duration_seconds);
}

void ind03_bansuri_reset(ind03_bansuri_t *inst) {
    if (inst == NULL) {
        return;
    }
    wg_reset(&inst->bore_delay);
    wg_reset(&inst->jet_delay);
    ind03_one_pole_loss_reset(&inst->bore_loss);
    ind03_one_pole_loss_reset(&inst->noise_shaper);
    ind03_dc_blocker_reset(&inst->loop_dc);
    ind03_dc_blocker_reset(&inst->dc_blocker);
    ind03_pitch_expression_reset(&inst->expr);
    ind03_splitmix64_init(&inst->rng, inst->seed);
    inst->prev_breath_pressure = 0.0;
}

ind03_error_t ind03_bansuri_process_sample(ind03_bansuri_t *inst, double *out) {
    double freq_hz = 0.0;
    double w;
    double g;
    double phase_delay;
    double bore_delay_samples;
    double jet_delay_samples;
    double raw_noise;
    double shaped_noise = 0.0;
    double breath_turbulence;
    double bore_raw = 0.0;
    double bore_filtered = 0.0;
    double bore_ac = 0.0;
    double breath_step;
    double jet_drive;
    double jet_delayed = 0.0;
    double jet_gain;
    double scaled_jet;
    double jet_out;
    double bore_in = 0.0;
    double blocked = 0.0;
    ind03_error_t err;

    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_next_freq_hz(&inst->expr, &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    w = IND03_TWO_PI * freq_hz / inst->sample_rate_hz;
    g = inst->bore_damping;
    if (g > 0.0 && w > 0.0) {
        double sw = 0.0;
        double cw = 1.0;
        ind_sincos(w, &sw, &cw);
        phase_delay = ind_atan2(g * sw, 1.0 - g * cw) / w;
    } else {
        phase_delay = 0.0;
    }
    bore_delay_samples = ind_max_d(inst->sample_rate_hz / freq_hz - phase_delay, 2.0);
    jet_delay_samples = ind_max_d(bore_delay_samples * inst->jet_ratio, 1.0);

    raw_noise = ind03_splitmix64_next_bipolar(&inst->rng);
    err = ind03_one_pole_loss_process(&inst->noise_shaper, raw_noise, &shaped_noise);
    if (err != IND03_OK) {
        return err;
    }
    breath_turbulence = inst->breath_pressure * inst->breath_noise_level * shaped_noise;

    err = wg_read_fractional(&inst->bore_delay, bore_delay_samples, &bore_raw);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_one_pole_loss_process(&inst->bore_loss, bore_raw, &bore_filtered);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_dc_blocker_process(&inst->loop_dc, bore_filtered, &bore_ac);
    if (err != IND03_OK) {
        return err;
    }

    breath_step = inst->breath_pressure - inst->prev_breath_pressure;
    inst->prev_breath_pressure = inst->breath_pressure;
    jet_drive = breath_step * 0.35 + breath_turbulence - bore_ac;
    if (!ind_isfinite_d(jet_drive)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }

    err = wg_read_fractional(&inst->jet_delay, jet_delay_samples, &jet_delayed);
    if (err != IND03_OK) {
        return err;
    }
    err = wg_push(&inst->jet_delay, jet_drive);
    if (err != IND03_OK) {
        return err;
    }

    jet_gain = (inst->breath_pressure > 0.05) ? (1.35 + 1.25 * inst->breath_pressure) : 0.0;
    scaled_jet = ind_clamp_d(jet_delayed * jet_gain, -1.05, 1.05);
    jet_out = ind_clamp_d(scaled_jet - scaled_jet * scaled_jet * scaled_jet, -1.0, 1.0);

    err = ind03_safe_soft_clip(0.90 * bore_ac + 0.42 * jet_out, &bore_in);
    if (err != IND03_OK) {
        return err;
    }
    err = wg_push(&inst->bore_delay, bore_in);
    if (err != IND03_OK) {
        return err;
    }

    err = ind03_dc_blocker_process(&inst->dc_blocker, bore_ac + 0.15 * breath_turbulence, &blocked);
    if (err != IND03_OK) {
        return err;
    }
    return ind03_safe_soft_clip(blocked * 1.15, out);
}

ind03_error_t ind03_bansuri_render_block(ind03_bansuri_t *inst, double *output, size_t len) {
    size_t out_bytes = 0u;
    size_t i;
    ind03_error_t err;

    if (inst == NULL || output == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (len > IND03_MAX_BLOCK_SAMPLES) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_mul_size(len, sizeof(double), &out_bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    if (ranges_overlap(output, out_bytes, inst, sizeof(*inst))) {
        return IND03_ERR_OVERLAP;
    }
    for (i = 0u; i < len; ++i) {
        double s = 0.0;
        err = ind03_bansuri_process_sample(inst, &s);
        if (err != IND03_OK) {
            return err;
        }
        output[i] = s;
    }
    return IND03_OK;
}

/* ================================================================== */
/* 2. Shehnai                                                         */
/* ================================================================== */

struct ind03_shehnai {
    double sample_rate_hz;
    double breath_pressure;
    double prev_breath_pressure;
    double reed_stiffness;
    double reed_damping;
    double nasal_mix;
    struct ind03_waveguide_delay bore_delay;
    ind03_one_pole_loss_t bore_loss;
    struct ind03_formant_bank formants;
    ind03_dc_blocker_t loop_dc;
    ind03_dc_blocker_t dc_blocker;
    ind03_pitch_expression_t expr;
    ind03_splitmix64_t rng;
    double prev_bell_wave;
    uint64_t seed;
    ind03_shehnai_config_t config;
};

ind03_error_t ind03_shehnai_default_formants(double sample_rate_hz,
                                             ind03_formant_spec_t *out_specs,
                                             size_t max_specs, size_t *out_count) {
    static const ind03_formant_spec_t candidates[4] = {
        { 580.0,  110.0, 1.15 },
        { 1220.0, 160.0, 1.55 },
        { 2450.0, 240.0, 1.40 },
        { 3400.0, 320.0, 0.95 }
    };
    double sr = 0.0;
    double nyq_safe;
    size_t i;
    size_t n = 0u;
    ind03_error_t err;

    if (out_specs == NULL || out_count == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out_count = 0u;
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    nyq_safe = ind_min_d(sr * 0.42, IND03_MAX_FREQ_HZ);
    for (i = 0u; i < 4u; ++i) {
        if (candidates[i].freq_hz <= nyq_safe) {
            if (n >= max_specs) {
                return IND03_ERR_LIMIT_EXCEEDED;
            }
            out_specs[n++] = candidates[i];
        }
    }
    *out_count = n;
    return IND03_OK;
}

ind03_error_t ind03_shehnai_default_config(double sample_rate_hz, ind03_shehnai_config_t *out) {
    double sr = 0.0;
    size_t n = 0u;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_shehnai_default_formants(sr, out->formants, IND03_MAX_FORMANTS, &n);
    if (err != IND03_OK) {
        return err;
    }
    out->sample_rate_hz = sr;
    out->base_freq_hz = ind_min_d(293.6647679174076, sr * 0.40);
    out->breath_pressure = 0.78;
    out->reed_stiffness = 0.72;
    out->reed_damping = 0.24;
    out->nasal_mix = 0.72;
    out->meend_glide_seconds = 0.05;
    out->gamaka_rate_hz = 6.2;
    out->gamaka_depth_cents = 18.0;
    out->formant_count = n;
    out->seed = UINT64_C(0x5E4A000100000001);
    return IND03_OK;
}

ind03_error_t ind03_shehnai_config_validate(const ind03_shehnai_config_t *cfg,
                                            ind03_shehnai_config_t *out) {
    ind03_shehnai_config_t tmp;
    ind03_pitch_expression_t expr;
    size_t i;
    ind03_error_t err;

    if (cfg == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(&tmp, 0, sizeof(tmp));
    err = ind03_validate_sample_rate(cfg->sample_rate_hz, &tmp.sample_rate_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(cfg->base_freq_hz, tmp.sample_rate_hz, &tmp.base_freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(cfg->breath_pressure, 0.0, 1.5, &tmp.breath_pressure);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_positive_range_finite(cfg->reed_stiffness, 0.05, 1.0, &tmp.reed_stiffness);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_pole_radius(cfg->reed_damping, &tmp.reed_damping);
    if (err != IND03_OK) {
        return err;
    }
    if (tmp.reed_damping < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_range_finite(cfg->nasal_mix, 0.0, 1.0, &tmp.nasal_mix);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_pitch_expression_init(&expr, tmp.sample_rate_hz, tmp.base_freq_hz,
                                      cfg->meend_glide_seconds, cfg->gamaka_rate_hz,
                                      cfg->gamaka_depth_cents);
    if (err != IND03_OK) {
        return err;
    }
    if (cfg->formant_count > IND03_MAX_FORMANTS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    tmp.formant_count = cfg->formant_count;
    for (i = 0u; i < cfg->formant_count; ++i) {
        err = ind03_formant_spec_validate(&cfg->formants[i], tmp.sample_rate_hz, &tmp.formants[i]);
        if (err != IND03_OK) {
            return err;
        }
    }
    tmp.meend_glide_seconds = expr.glide_seconds;
    tmp.gamaka_rate_hz = expr.gamaka_rate_hz;
    tmp.gamaka_depth_cents = expr.gamaka_depth_cents;
    tmp.seed = cfg->seed;
    *out = tmp;
    return IND03_OK;
}

ind03_error_t ind03_shehnai_create(const ind03_shehnai_config_t *cfg, ind03_shehnai_t **out) {
    ind03_shehnai_config_t v;
    ind03_shehnai_t *p;
    size_t max_delay;
    double dc_pole;
    ind03_error_t err;

    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = ind03_shehnai_config_validate(cfg, &v);
    if (err != IND03_OK) {
        return err;
    }
    p = (ind03_shehnai_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    max_delay = (size_t)ind_ceil(v.sample_rate_hz / IND03_MIN_FREQ_HZ);
    if (max_delay < 16u) {
        max_delay = 16u;
    }
    err = wg_init(&p->bore_delay, max_delay);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    err = ind03_one_pole_loss_init(&p->bore_loss, v.reed_damping);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    err = fb_init(&p->formants, v.formants, v.formant_count, v.sample_rate_hz);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    dc_pole = ind_clamp_d(ind_exp(-IND03_TWO_PI * 3.0 / v.sample_rate_hz), 0.95,
                          IND03_MAX_POLE_RADIUS);
    err = ind03_dc_blocker_init(&p->loop_dc, dc_pole);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    err = ind03_dc_blocker_init(&p->dc_blocker, dc_pole);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    err = ind03_pitch_expression_init(&p->expr, v.sample_rate_hz, v.base_freq_hz,
                                      v.meend_glide_seconds, v.gamaka_rate_hz,
                                      v.gamaka_depth_cents);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    p->sample_rate_hz = v.sample_rate_hz;
    p->breath_pressure = v.breath_pressure;
    p->prev_breath_pressure = 0.0;
    p->reed_stiffness = v.reed_stiffness;
    p->reed_damping = v.reed_damping;
    p->nasal_mix = v.nasal_mix;
    ind03_splitmix64_init(&p->rng, v.seed);
    p->prev_bell_wave = 0.0;
    p->seed = v.seed;
    p->config = v;
    *out = p;
    return IND03_OK;
}

ind03_error_t ind03_shehnai_clone(const ind03_shehnai_t *src, ind03_shehnai_t **out) {
    ind03_shehnai_t *p;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    p = (ind03_shehnai_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    *p = *src;
    memset(&p->bore_delay, 0, sizeof(p->bore_delay));
    memset(&p->formants, 0, sizeof(p->formants));
    err = wg_clone(&src->bore_delay, &p->bore_delay);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    err = fb_clone(&src->formants, &p->formants);
    if (err != IND03_OK) {
        ind03_shehnai_destroy(&p);
        return err;
    }
    *out = p;
    return IND03_OK;
}

int ind03_shehnai_equals(const ind03_shehnai_t *a, const ind03_shehnai_t *b) {
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz &&
           a->breath_pressure == b->breath_pressure &&
           a->prev_breath_pressure == b->prev_breath_pressure &&
           a->reed_stiffness == b->reed_stiffness &&
           a->reed_damping == b->reed_damping &&
           a->nasal_mix == b->nasal_mix &&
           a->bore_loss.g == b->bore_loss.g &&
           a->bore_loss.state == b->bore_loss.state &&
           a->loop_dc.r == b->loop_dc.r &&
           a->loop_dc.x_prev == b->loop_dc.x_prev &&
           a->loop_dc.y_prev == b->loop_dc.y_prev &&
           a->dc_blocker.r == b->dc_blocker.r &&
           a->dc_blocker.x_prev == b->dc_blocker.x_prev &&
           a->dc_blocker.y_prev == b->dc_blocker.y_prev &&
           a->rng.state == b->rng.state &&
           a->prev_bell_wave == b->prev_bell_wave &&
           a->seed == b->seed &&
           expr_equals(&a->expr, &b->expr) &&
           wg_equals(&a->bore_delay, &b->bore_delay) &&
           fb_equals(&a->formants, &b->formants);
}

void ind03_shehnai_destroy(ind03_shehnai_t **inst) {
    ind03_shehnai_t *p;
    if (inst == NULL || *inst == NULL) {
        return;
    }
    p = *inst;
    wg_fini(&p->bore_delay);
    fb_fini(&p->formants);
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *inst = NULL;
}

double ind03_shehnai_sample_rate_hz(const ind03_shehnai_t *inst) {
    return (inst == NULL) ? 0.0 : inst->sample_rate_hz;
}

size_t ind03_shehnai_formant_count(const ind03_shehnai_t *inst) {
    return (inst == NULL) ? 0u : inst->formants.count;
}

ind03_error_t ind03_shehnai_target_frequency_hz(const ind03_shehnai_t *inst, double *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_target_freq_hz(&inst->expr, out);
}

ind03_error_t ind03_shehnai_get_config(const ind03_shehnai_t *inst, ind03_shehnai_config_t *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = inst->config;
    return IND03_OK;
}

ind03_error_t ind03_shehnai_set_breath_pressure(ind03_shehnai_t *inst, double pressure) {
    double p = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(pressure, 0.0, 1.5, &p);
    if (err != IND03_OK) {
        return err;
    }
    inst->breath_pressure = p;
    inst->config.breath_pressure = p;
    return IND03_OK;
}

ind03_error_t ind03_shehnai_set_target_frequency(ind03_shehnai_t *inst, double freq_hz) {
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_set_target_frequency(&inst->expr, freq_hz);
    if (err == IND03_OK) {
        inst->config.base_freq_hz = inst->expr.base_freq_hz;
    }
    return err;
}

ind03_error_t ind03_shehnai_set_meend_cents(ind03_shehnai_t *inst, double cents) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_set_meend_cents(&inst->expr, cents);
}

ind03_error_t ind03_shehnai_set_gamaka(ind03_shehnai_t *inst, double rate_hz,
                                       double depth_cents) {
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_set_gamaka(&inst->expr, rate_hz, depth_cents);
    if (err == IND03_OK) {
        inst->config.gamaka_rate_hz = inst->expr.gamaka_rate_hz;
        inst->config.gamaka_depth_cents = inst->expr.gamaka_depth_cents;
    }
    return err;
}

ind03_error_t ind03_shehnai_trigger_murki(ind03_shehnai_t *inst, double depth_cents,
                                          double duration_seconds) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_trigger_murki(&inst->expr, depth_cents, duration_seconds);
}

void ind03_shehnai_reset(ind03_shehnai_t *inst) {
    if (inst == NULL) {
        return;
    }
    wg_reset(&inst->bore_delay);
    ind03_one_pole_loss_reset(&inst->bore_loss);
    fb_reset(&inst->formants);
    ind03_dc_blocker_reset(&inst->loop_dc);
    ind03_dc_blocker_reset(&inst->dc_blocker);
    ind03_pitch_expression_reset(&inst->expr);
    ind03_splitmix64_init(&inst->rng, inst->seed);
    inst->prev_breath_pressure = 0.0;
    inst->prev_bell_wave = 0.0;
}

ind03_error_t ind03_shehnai_process_sample(ind03_shehnai_t *inst, double *out) {
    double freq_hz = 0.0;
    double w;
    double g;
    double phase_delay;
    double delay_samples;
    double bore_raw = 0.0;
    double bore_filtered = 0.0;
    double bore_ac = 0.0;
    double breath_step;
    double noise;
    double reed_gain;
    double drive;
    double x;
    double reed_out;
    double bore_in = 0.0;
    double bell_rad;
    double nasal = 0.0;
    double mixed;
    double blocked = 0.0;
    ind03_error_t err;

    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_next_freq_hz(&inst->expr, &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    w = IND03_TWO_PI * freq_hz / inst->sample_rate_hz;
    g = inst->reed_damping;
    if (g > 0.0 && w > 0.0) {
        double sw = 0.0;
        double cw = 1.0;
        ind_sincos(w, &sw, &cw);
        phase_delay = ind_atan2(g * sw, 1.0 - g * cw) / w;
    } else {
        phase_delay = 0.0;
    }
    delay_samples = ind_max_d(inst->sample_rate_hz / freq_hz - phase_delay, 2.0);

    err = wg_read_fractional(&inst->bore_delay, delay_samples, &bore_raw);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_one_pole_loss_process(&inst->bore_loss, bore_raw, &bore_filtered);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_dc_blocker_process(&inst->loop_dc, bore_filtered, &bore_ac);
    if (err != IND03_OK) {
        return err;
    }

    breath_step = inst->breath_pressure - inst->prev_breath_pressure;
    inst->prev_breath_pressure = inst->breath_pressure;
    noise = ind03_splitmix64_next_bipolar(&inst->rng) * 0.015 * inst->breath_pressure;

    reed_gain = (inst->breath_pressure > 0.05)
                    ? (1.15 + 1.25 * inst->breath_pressure * (0.4 + 0.6 * inst->reed_stiffness))
                    : 0.0;
    drive = bore_ac * reed_gain + breath_step * 0.65 + noise;
    if (!ind_isfinite_d(drive)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }
    x = ind_clamp_d(drive, -1.15, 1.15);
    reed_out = ind_clamp_d(x - 0.22 * x * x - 0.55 * x * x * x, -1.0, 1.0);

    err = ind03_safe_soft_clip(0.86 * bore_ac + 0.48 * reed_out, &bore_in);
    if (err != IND03_OK) {
        return err;
    }
    err = wg_push(&inst->bore_delay, bore_in);
    if (err != IND03_OK) {
        return err;
    }

    bell_rad = 0.72 * bore_ac - 0.42 * inst->prev_bell_wave;
    inst->prev_bell_wave = ind_flush_unchecked(bore_ac);

    err = fb_process(&inst->formants, bell_rad, &nasal);
    if (err != IND03_OK) {
        return err;
    }
    mixed = (1.0 - inst->nasal_mix) * bell_rad + inst->nasal_mix * nasal;
    err = ind03_dc_blocker_process(&inst->dc_blocker, mixed, &blocked);
    if (err != IND03_OK) {
        return err;
    }
    return ind03_safe_soft_clip(blocked * 1.15, out);
}

ind03_error_t ind03_shehnai_render_block(ind03_shehnai_t *inst, double *output, size_t len) {
    size_t out_bytes = 0u;
    size_t i;
    ind03_error_t err;

    if (inst == NULL || output == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (len > IND03_MAX_BLOCK_SAMPLES) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_mul_size(len, sizeof(double), &out_bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    if (ranges_overlap(output, out_bytes, inst, sizeof(*inst))) {
        return IND03_ERR_OVERLAP;
    }
    for (i = 0u; i < len; ++i) {
        double s = 0.0;
        err = ind03_shehnai_process_sample(inst, &s);
        if (err != IND03_OK) {
            return err;
        }
        output[i] = s;
    }
    return IND03_OK;
}

/* ================================================================== */
/* 3. Harmonium                                                       */
/* ================================================================== */

static const double IND03_SHRUTI_22_TABLE[22] = {
    1.0,
    256.0 / 243.0,
    16.0 / 15.0,
    10.0 / 9.0,
    9.0 / 8.0,
    32.0 / 27.0,
    6.0 / 5.0,
    5.0 / 4.0,
    81.0 / 64.0,
    4.0 / 3.0,
    27.0 / 20.0,
    45.0 / 32.0,
    729.0 / 512.0,
    3.0 / 2.0,
    128.0 / 81.0,
    8.0 / 5.0,
    5.0 / 3.0,
    27.0 / 16.0,
    16.0 / 9.0,
    9.0 / 5.0,
    15.0 / 8.0,
    243.0 / 128.0
};

static int is_valid_tuning_system(ind03_tuning_system_t t) {
    return t == IND03_TUNING_TWELVE_TET || t == IND03_TUNING_SHRUTI22;
}

static int is_valid_reed_mode(ind03_reed_bank_mode_t m) {
    return m == IND03_REED_SINGLE || m == IND03_REED_DUAL || m == IND03_REED_TRIPLE;
}

ind03_error_t ind03_shruti_22_ratio(size_t index, double *out) {
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (index >= 22u) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    *out = IND03_SHRUTI_22_TABLE[index];
    return IND03_OK;
}

ind03_error_t ind03_drone_stop_validate(const ind03_drone_stop_t *stop,
                                        ind03_tuning_system_t tuning,
                                        ind03_drone_stop_t *out) {
    ind03_drone_stop_t tmp;
    uint8_t max_deg;
    double gain = 0.0;
    ind03_error_t err;

    if (stop == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (stop != out && ranges_overlap(stop, sizeof(*stop), out, sizeof(*out))) {
        return IND03_ERR_OVERLAP;
    }
    if (!is_valid_tuning_system(tuning)) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    max_deg = (tuning == IND03_TUNING_TWELVE_TET) ? (uint8_t)12u : (uint8_t)22u;
    if (stop->degree >= max_deg) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    if (stop->octave_offset < -3 || stop->octave_offset > 3) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_range_finite(stop->gain, 0.0, 1.0, &gain);
    if (err != IND03_OK) {
        return err;
    }
    memset(&tmp, 0, sizeof(tmp));
    tmp.enabled = stop->enabled ? 1 : 0;
    tmp.degree = stop->degree;
    tmp.octave_offset = stop->octave_offset;
    tmp.gain = gain;
    *out = tmp;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_default_box_formants(double sample_rate_hz,
                                                   ind03_formant_spec_t *out_specs,
                                                   size_t max_specs, size_t *out_count) {
    static const ind03_formant_spec_t specs[4] = {
        { 220.0,  90.0,  0.90 },
        { 490.0,  140.0, 1.25 },
        { 1100.0, 210.0, 1.10 },
        { 2150.0, 320.0, 0.85 }
    };
    double sr = 0.0;
    double nyq_safe;
    size_t i;
    size_t n = 0u;
    ind03_error_t err;

    if (out_specs == NULL || out_count == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out_count = 0u;
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    nyq_safe = ind_min_d(sr * 0.42, IND03_MAX_FREQ_HZ);
    for (i = 0u; i < 4u; ++i) {
        if (specs[i].freq_hz <= nyq_safe) {
            if (n >= max_specs) {
                return IND03_ERR_LIMIT_EXCEEDED;
            }
            out_specs[n++] = specs[i];
        }
    }
    *out_count = n;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_default_config(double sample_rate_hz,
                                             ind03_harmonium_config_t *out) {
    double sr = 0.0;
    size_t n = 0u;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_harmonium_default_box_formants(sr, out->box_formants, IND03_MAX_FORMANTS, &n);
    if (err != IND03_OK) {
        return err;
    }
    out->sample_rate_hz = sr;
    out->sa_freq_hz = ind_min_d(261.6255653005986, sr * 0.40);
    out->tuning = IND03_TUNING_SHRUTI22;
    out->reed_mode = IND03_REED_DUAL;
    out->reed_detune_cents = 4.5;
    out->octave_coupler = 0;
    out->bellows_capacity = 1.0;
    out->bellows_leak_rate = 0.45;
    out->box_formant_count = n;
    out->box_mix = 0.55;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_config_validate(const ind03_harmonium_config_t *cfg,
                                              ind03_harmonium_config_t *out) {
    ind03_harmonium_config_t tmp;
    size_t i;
    ind03_error_t err;

    if (cfg == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(&tmp, 0, sizeof(tmp));
    err = ind03_validate_sample_rate(cfg->sample_rate_hz, &tmp.sample_rate_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(cfg->sa_freq_hz, tmp.sample_rate_hz, &tmp.sa_freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    if (!is_valid_tuning_system(cfg->tuning)) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    if (!is_valid_reed_mode(cfg->reed_mode)) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_range_finite(cfg->reed_detune_cents, 0.0, IND03_MAX_DETUNE_CENTS,
                                      &tmp.reed_detune_cents);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_positive_range_finite(cfg->bellows_capacity, 0.1, 4.0,
                                               &tmp.bellows_capacity);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_positive_range_finite(cfg->bellows_leak_rate, 0.01, 5.0,
                                               &tmp.bellows_leak_rate);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(cfg->box_mix, 0.0, 1.0, &tmp.box_mix);
    if (err != IND03_OK) {
        return err;
    }
    if (cfg->box_formant_count > IND03_MAX_FORMANTS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    tmp.box_formant_count = cfg->box_formant_count;
    for (i = 0u; i < cfg->box_formant_count; ++i) {
        err = ind03_formant_spec_validate(&cfg->box_formants[i], tmp.sample_rate_hz,
                                          &tmp.box_formants[i]);
        if (err != IND03_OK) {
            return err;
        }
    }
    tmp.tuning = cfg->tuning;
    tmp.reed_mode = cfg->reed_mode;
    tmp.octave_coupler = cfg->octave_coupler ? 1 : 0;
    *out = tmp;
    return IND03_OK;
}

typedef struct {
    int active;
    int releasing;
    uint8_t degree;
    int8_t octave_offset;
    double base_freq_hz;
    double velocity;
    double envelope;
    uint64_t age;
    double phases[4];
} harmonium_voice_t;

typedef struct {
    ind03_drone_stop_t stop;
    double freq_hz;
    double phases[3];
} harmonium_drone_t;

struct ind03_harmonium {
    double sample_rate_hz;
    double sa_freq_hz;
    ind03_tuning_system_t tuning;
    ind03_reed_bank_mode_t reed_mode;
    double reed_detune_cents;
    int octave_coupler;
    double bellows_capacity;
    double bellows_leak_rate;
    double bellows_pressure;
    double pump_rate;
    double box_mix;
    harmonium_voice_t voices[IND03_MAX_VOICES];
    harmonium_drone_t drones[IND03_MAX_DRONE_STOPS];
    struct ind03_formant_bank box_formants;
    ind03_dc_blocker_t dc_blocker;
    uint64_t note_counter;
    ind03_harmonium_config_t config;
};

static void voice_init_empty(harmonium_voice_t *v) {
    memset(v, 0, sizeof(*v));
    v->base_freq_hz = 261.6255653005986;
}

static void drone_init_empty(harmonium_drone_t *d) {
    memset(d, 0, sizeof(*d));
    d->freq_hz = 261.6255653005986;
}

ind03_error_t ind03_harmonium_create(const ind03_harmonium_config_t *cfg,
                                     ind03_harmonium_t **out) {
    ind03_harmonium_config_t v;
    ind03_harmonium_t *p;
    size_t i;
    ind03_error_t err;

    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = ind03_harmonium_config_validate(cfg, &v);
    if (err != IND03_OK) {
        return err;
    }
    p = (ind03_harmonium_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    err = fb_init(&p->box_formants, v.box_formants, v.box_formant_count, v.sample_rate_hz);
    if (err != IND03_OK) {
        ind03_harmonium_destroy(&p);
        return err;
    }
    err = ind03_dc_blocker_init(&p->dc_blocker, 0.995);
    if (err != IND03_OK) {
        ind03_harmonium_destroy(&p);
        return err;
    }
    p->sample_rate_hz = v.sample_rate_hz;
    p->sa_freq_hz = v.sa_freq_hz;
    p->tuning = v.tuning;
    p->reed_mode = v.reed_mode;
    p->reed_detune_cents = v.reed_detune_cents;
    p->octave_coupler = v.octave_coupler;
    p->bellows_capacity = v.bellows_capacity;
    p->bellows_leak_rate = v.bellows_leak_rate;
    p->bellows_pressure = 0.0;
    p->pump_rate = 0.0;
    p->box_mix = v.box_mix;
    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        voice_init_empty(&p->voices[i]);
    }
    for (i = 0u; i < IND03_MAX_DRONE_STOPS; ++i) {
        drone_init_empty(&p->drones[i]);
    }
    p->note_counter = 0u;
    p->config = v;
    *out = p;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_clone(const ind03_harmonium_t *src, ind03_harmonium_t **out) {
    ind03_harmonium_t *p;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    p = (ind03_harmonium_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    *p = *src;
    memset(&p->box_formants, 0, sizeof(p->box_formants));
    err = fb_clone(&src->box_formants, &p->box_formants);
    if (err != IND03_OK) {
        ind03_harmonium_destroy(&p);
        return err;
    }
    *out = p;
    return IND03_OK;
}

int ind03_harmonium_equals(const ind03_harmonium_t *a, const ind03_harmonium_t *b) {
    size_t i;
    size_t k;
    if (a == NULL || b == NULL) {
        return 0;
    }
    if (a->sample_rate_hz != b->sample_rate_hz ||
        a->sa_freq_hz != b->sa_freq_hz ||
        a->tuning != b->tuning ||
        a->reed_mode != b->reed_mode ||
        a->reed_detune_cents != b->reed_detune_cents ||
        a->octave_coupler != b->octave_coupler ||
        a->bellows_capacity != b->bellows_capacity ||
        a->bellows_leak_rate != b->bellows_leak_rate ||
        a->bellows_pressure != b->bellows_pressure ||
        a->pump_rate != b->pump_rate ||
        a->box_mix != b->box_mix ||
        a->note_counter != b->note_counter ||
        a->dc_blocker.r != b->dc_blocker.r ||
        a->dc_blocker.x_prev != b->dc_blocker.x_prev ||
        a->dc_blocker.y_prev != b->dc_blocker.y_prev ||
        !fb_equals(&a->box_formants, &b->box_formants)) {
        return 0;
    }
    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        const harmonium_voice_t *va = &a->voices[i];
        const harmonium_voice_t *vb = &b->voices[i];
        if (va->active != vb->active || va->releasing != vb->releasing ||
            va->degree != vb->degree || va->octave_offset != vb->octave_offset ||
            va->base_freq_hz != vb->base_freq_hz || va->velocity != vb->velocity ||
            va->envelope != vb->envelope || va->age != vb->age) {
            return 0;
        }
        for (k = 0u; k < 4u; ++k) {
            if (va->phases[k] != vb->phases[k]) {
                return 0;
            }
        }
    }
    for (i = 0u; i < IND03_MAX_DRONE_STOPS; ++i) {
        const harmonium_drone_t *da = &a->drones[i];
        const harmonium_drone_t *db = &b->drones[i];
        if (da->stop.enabled != db->stop.enabled ||
            da->stop.degree != db->stop.degree ||
            da->stop.octave_offset != db->stop.octave_offset ||
            da->stop.gain != db->stop.gain ||
            da->freq_hz != db->freq_hz) {
            return 0;
        }
        for (k = 0u; k < 3u; ++k) {
            if (da->phases[k] != db->phases[k]) {
                return 0;
            }
        }
    }
    return 1;
}

void ind03_harmonium_destroy(ind03_harmonium_t **inst) {
    ind03_harmonium_t *p;
    if (inst == NULL || *inst == NULL) {
        return;
    }
    p = *inst;
    fb_fini(&p->box_formants);
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *inst = NULL;
}

double ind03_harmonium_sample_rate_hz(const ind03_harmonium_t *inst) {
    return (inst == NULL) ? 0.0 : inst->sample_rate_hz;
}

double ind03_harmonium_bellows_pressure(const ind03_harmonium_t *inst) {
    return (inst == NULL) ? 0.0 : inst->bellows_pressure;
}

ind03_tuning_system_t ind03_harmonium_tuning(const ind03_harmonium_t *inst) {
    return (inst == NULL) ? IND03_TUNING_TWELVE_TET : inst->tuning;
}

ind03_error_t ind03_harmonium_drone_stop(const ind03_harmonium_t *inst, size_t index,
                                         ind03_drone_stop_t *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (index >= IND03_MAX_DRONE_STOPS) {
        return IND03_ERR_INVALID_VOICE_INDEX;
    }
    *out = inst->drones[index].stop;
    return IND03_OK;
}

size_t ind03_harmonium_active_voice_count(const ind03_harmonium_t *inst) {
    size_t count = 0u;
    size_t i;
    if (inst == NULL) {
        return 0u;
    }
    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        if (inst->voices[i].active) {
            ++count;
        }
    }
    return count;
}

ind03_error_t ind03_harmonium_tuning_freq_hz(const ind03_harmonium_t *inst, uint8_t degree,
                                             int8_t octave_offset, double *out) {
    double ratio;
    double oct_mult;
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (octave_offset < -3 || octave_offset > 3) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    if (inst->tuning == IND03_TUNING_TWELVE_TET) {
        if (degree >= (uint8_t)12u) {
            return IND03_ERR_OUT_OF_RANGE;
        }
        ratio = ind_pow2((double)degree / 12.0);
    } else {
        if (degree >= (uint8_t)22u) {
            return IND03_ERR_OUT_OF_RANGE;
        }
        ratio = IND03_SHRUTI_22_TABLE[degree];
    }
    oct_mult = ind_pow2i((int)octave_offset);
    return ind03_clamp_derived_freq_hz(inst->sa_freq_hz * ratio * oct_mult,
                                       inst->sample_rate_hz, out);
}

ind03_error_t ind03_harmonium_get_config(const ind03_harmonium_t *inst,
                                         ind03_harmonium_config_t *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = inst->config;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_set_tuning(ind03_harmonium_t *inst, ind03_tuning_system_t tuning) {
    size_t i;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!is_valid_tuning_system(tuning)) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    inst->tuning = tuning;
    inst->config.tuning = tuning;
    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        double freq_hz = 0.0;
        if (!inst->voices[i].active) {
            continue;
        }
        if (ind03_harmonium_tuning_freq_hz(inst, inst->voices[i].degree,
                                           inst->voices[i].octave_offset, &freq_hz) == IND03_OK) {
            inst->voices[i].base_freq_hz = freq_hz;
        } else {
            inst->voices[i].active = 0;
            inst->voices[i].releasing = 0;
            inst->voices[i].envelope = 0.0;
        }
    }
    for (i = 0u; i < IND03_MAX_DRONE_STOPS; ++i) {
        uint8_t deg = inst->drones[i].stop.degree;
        int8_t oct = inst->drones[i].stop.octave_offset;
        double freq_hz = 0.0;
        if (ind03_harmonium_tuning_freq_hz(inst, deg, oct, &freq_hz) == IND03_OK) {
            inst->drones[i].freq_hz = freq_hz;
        } else {
            inst->drones[i].stop.enabled = 0;
            inst->drones[i].stop.degree = 0u;
            if (ind03_harmonium_tuning_freq_hz(inst, 0u, oct, &freq_hz) == IND03_OK) {
                inst->drones[i].freq_hz = freq_hz;
            } else {
                inst->drones[i].freq_hz = inst->sa_freq_hz;
            }
        }
    }
    return IND03_OK;
}

ind03_error_t ind03_harmonium_set_reed_bank(ind03_harmonium_t *inst,
                                            ind03_reed_bank_mode_t mode,
                                            double detune_cents, int octave_coupler) {
    double detune = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!is_valid_reed_mode(mode)) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_range_finite(detune_cents, 0.0, IND03_MAX_DETUNE_CENTS, &detune);
    if (err != IND03_OK) {
        return err;
    }
    inst->reed_mode = mode;
    inst->reed_detune_cents = detune;
    inst->octave_coupler = octave_coupler ? 1 : 0;
    inst->config.reed_mode = mode;
    inst->config.reed_detune_cents = detune;
    inst->config.octave_coupler = inst->octave_coupler;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_pump_bellows(ind03_harmonium_t *inst, double impulse) {
    double imp = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(impulse, 0.0, 1.5, &imp);
    if (err != IND03_OK) {
        return err;
    }
    inst->bellows_pressure = ind_flush_unchecked(ind_min_d(inst->bellows_pressure + imp, 1.5));
    return IND03_OK;
}

ind03_error_t ind03_harmonium_set_pump_rate(ind03_harmonium_t *inst, double rate) {
    double r = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(rate, 0.0, 4.0, &r);
    if (err != IND03_OK) {
        return err;
    }
    inst->pump_rate = r;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_set_drone_stop(ind03_harmonium_t *inst, size_t index,
                                             const ind03_drone_stop_t *stop) {
    ind03_drone_stop_t validated;
    double freq_hz = 0.0;
    ind03_error_t err;
    if (inst == NULL || stop == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (index >= IND03_MAX_DRONE_STOPS) {
        return IND03_ERR_INVALID_VOICE_INDEX;
    }
    err = ind03_drone_stop_validate(stop, inst->tuning, &validated);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_harmonium_tuning_freq_hz(inst, validated.degree, validated.octave_offset,
                                         &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    inst->drones[index].stop = validated;
    inst->drones[index].freq_hz = freq_hz;
    return IND03_OK;
}

static void harmonium_release_matching(ind03_harmonium_t *inst, uint8_t degree,
                                       int8_t octave_offset) {
    size_t i;
    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        if (inst->voices[i].active &&
            inst->voices[i].degree == degree &&
            inst->voices[i].octave_offset == octave_offset) {
            inst->voices[i].releasing = 1;
        }
    }
}

ind03_error_t ind03_harmonium_note_on(ind03_harmonium_t *inst, uint8_t degree,
                                      int8_t octave_offset, double velocity) {
    double vel = 0.0;
    double freq_hz = 0.0;
    size_t target_idx = IND03_MAX_VOICES;
    size_t i;
    ind03_error_t err;

    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(velocity, 0.0, 1.0, &vel);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_harmonium_tuning_freq_hz(inst, degree, octave_offset, &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    if (vel == 0.0) {
        harmonium_release_matching(inst, degree, octave_offset);
        return IND03_OK;
    }

    inst->note_counter += 1u;

    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        if (inst->voices[i].active &&
            inst->voices[i].degree == degree &&
            inst->voices[i].octave_offset == octave_offset) {
            target_idx = i;
            break;
        }
    }
    if (target_idx == IND03_MAX_VOICES) {
        for (i = 0u; i < IND03_MAX_VOICES; ++i) {
            if (!inst->voices[i].active) {
                target_idx = i;
                break;
            }
        }
    }
    if (target_idx == IND03_MAX_VOICES) {
        uint64_t min_age = inst->voices[0].age;
        target_idx = 0u;
        for (i = 1u; i < IND03_MAX_VOICES; ++i) {
            if (inst->voices[i].age < min_age) {
                min_age = inst->voices[i].age;
                target_idx = i;
            }
        }
    }

    inst->voices[target_idx].active = 1;
    inst->voices[target_idx].releasing = 0;
    inst->voices[target_idx].degree = degree;
    inst->voices[target_idx].octave_offset = octave_offset;
    inst->voices[target_idx].base_freq_hz = freq_hz;
    inst->voices[target_idx].velocity = vel;
    inst->voices[target_idx].age = inst->note_counter;
    return IND03_OK;
}

ind03_error_t ind03_harmonium_note_off(ind03_harmonium_t *inst, uint8_t degree,
                                       int8_t octave_offset) {
    double freq_hz = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_harmonium_tuning_freq_hz(inst, degree, octave_offset, &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    harmonium_release_matching(inst, degree, octave_offset);
    return IND03_OK;
}

void ind03_harmonium_reset(ind03_harmonium_t *inst) {
    size_t i;
    if (inst == NULL) {
        return;
    }
    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        voice_init_empty(&inst->voices[i]);
    }
    for (i = 0u; i < IND03_MAX_DRONE_STOPS; ++i) {
        inst->drones[i].phases[0] = 0.0;
        inst->drones[i].phases[1] = 0.0;
        inst->drones[i].phases[2] = 0.0;
    }
    inst->bellows_pressure = 0.0;
    inst->pump_rate = 0.0;
    fb_reset(&inst->box_formants);
    ind03_dc_blocker_reset(&inst->dc_blocker);
    inst->note_counter = 0u;
}

static double eval_free_reed(double *phase, double freq_hz, double sr, double pressure) {
    double w;
    double s1;
    double s2;
    double s3;
    double brightness;
    double raw;
    *phase = ind_fract(*phase + freq_hz / sr);
    w = IND03_TWO_PI * (*phase);
    s1 = ind_sin(w);
    s2 = ind_sin(2.0 * w);
    s3 = ind_sin(3.0 * w);
    brightness = ind_clamp_d(pressure * 0.75, 0.0, 1.0);
    raw = s1 + 0.40 * brightness * s2 + 0.22 * brightness * s3;
    return ind_flush_unchecked(raw * 0.62);
}

ind03_error_t ind03_harmonium_process_sample(ind03_harmonium_t *inst, double *out) {
    double sr;
    double detune_ratio_pos = 1.0;
    double detune_ratio_neg = 1.0;
    double dual_pos = 1.0;
    double dual_neg = 1.0;
    double active_voices = 0.0;
    double active_drones = 0.0;
    double air_load;
    double drain;
    double next_pressure;
    double p_eff;
    double attack_step;
    double release_step;
    double mix = 0.0;
    double scaled;
    double box_res = 0.0;
    double out_val;
    double blocked = 0.0;
    size_t i;
    ind03_error_t err;

    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    sr = inst->sample_rate_hz;
    err = ind03_cents_to_ratio(inst->reed_detune_cents, &detune_ratio_pos);
    if (err != IND03_OK) { return err; }
    err = ind03_cents_to_ratio(-inst->reed_detune_cents, &detune_ratio_neg);
    if (err != IND03_OK) { return err; }
    err = ind03_cents_to_ratio(0.5 * inst->reed_detune_cents, &dual_pos);
    if (err != IND03_OK) { return err; }
    err = ind03_cents_to_ratio(-0.5 * inst->reed_detune_cents, &dual_neg);
    if (err != IND03_OK) { return err; }

    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        if (inst->voices[i].active) {
            active_voices += 1.0;
        }
    }
    for (i = 0u; i < IND03_MAX_DRONE_STOPS; ++i) {
        if (inst->drones[i].stop.enabled && inst->drones[i].stop.gain > 0.0) {
            active_drones += 1.0;
        }
    }
    air_load = active_voices * 0.09 + active_drones * 0.06;
    drain = (inst->bellows_leak_rate + air_load) * inst->bellows_pressure;
    next_pressure = ind_clamp_d(
        inst->bellows_pressure + (inst->pump_rate - drain) / (sr * inst->bellows_capacity),
        0.0, 1.5);
    inst->bellows_pressure = ind_flush_unchecked(next_pressure);

    p_eff = inst->bellows_pressure;
    attack_step = ind_min_d(1.0 / (0.012 * sr), 1.0);
    release_step = ind_min_d(1.0 / (0.045 * sr), 1.0);

    for (i = 0u; i < IND03_MAX_VOICES; ++i) {
        harmonium_voice_t *v = &inst->voices[i];
        double f0 = 0.0;
        double reed_sum = 0.0;
        double coupled;

        if (!v->active) {
            continue;
        }
        if (v->releasing) {
            v->envelope = ind_flush_unchecked(ind_max_d(v->envelope - release_step, 0.0));
            if (v->envelope == 0.0) {
                v->active = 0;
                v->releasing = 0;
                continue;
            }
        } else {
            v->envelope = ind_min_d(v->envelope + attack_step, 1.0);
        }

        err = ind03_clamp_derived_freq_hz(v->base_freq_hz, sr, &f0);
        if (err != IND03_OK) {
            return err;
        }
        if (inst->reed_mode == IND03_REED_SINGLE) {
            reed_sum = eval_free_reed(&v->phases[0], f0, sr, p_eff);
        } else if (inst->reed_mode == IND03_REED_DUAL) {
            double fp = 0.0;
            double fn_ = 0.0;
            err = ind03_clamp_derived_freq_hz(f0 * dual_pos, sr, &fp);
            if (err != IND03_OK) { return err; }
            err = ind03_clamp_derived_freq_hz(f0 * dual_neg, sr, &fn_);
            if (err != IND03_OK) { return err; }
            reed_sum = 0.5 * (eval_free_reed(&v->phases[0], fp, sr, p_eff) +
                              eval_free_reed(&v->phases[1], fn_, sr, p_eff));
        } else {
            double fp = 0.0;
            double fn_ = 0.0;
            err = ind03_clamp_derived_freq_hz(f0 * detune_ratio_pos, sr, &fp);
            if (err != IND03_OK) { return err; }
            err = ind03_clamp_derived_freq_hz(f0 * detune_ratio_neg, sr, &fn_);
            if (err != IND03_OK) { return err; }
            reed_sum = (eval_free_reed(&v->phases[0], f0, sr, p_eff) +
                        eval_free_reed(&v->phases[1], fp, sr, p_eff) +
                        eval_free_reed(&v->phases[2], fn_, sr, p_eff)) / 3.0;
        }

        if (inst->octave_coupler) {
            double f_sub = 0.0;
            err = ind03_clamp_derived_freq_hz(f0 * 0.5, sr, &f_sub);
            if (err != IND03_OK) { return err; }
            coupled = 0.72 * reed_sum + 0.28 * eval_free_reed(&v->phases[3], f_sub, sr, p_eff);
        } else {
            coupled = reed_sum;
        }

        mix += coupled * v->envelope * v->velocity * p_eff;
    }

    for (i = 0u; i < IND03_MAX_DRONE_STOPS; ++i) {
        harmonium_drone_t *d = &inst->drones[i];
        double f0 = 0.0;
        double f_det = 0.0;
        double d_sig;
        if (!d->stop.enabled || d->stop.gain == 0.0) {
            continue;
        }
        err = ind03_clamp_derived_freq_hz(d->freq_hz, sr, &f0);
        if (err != IND03_OK) { return err; }
        err = ind03_clamp_derived_freq_hz(f0 * dual_pos, sr, &f_det);
        if (err != IND03_OK) { return err; }
        d_sig = 0.5 * (eval_free_reed(&d->phases[0], f0, sr, p_eff) +
                       eval_free_reed(&d->phases[1], f_det, sr, p_eff));
        mix += d_sig * d->stop.gain * p_eff;
    }

    if (!ind_isfinite_d(mix)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }

    scaled = mix * 0.35;
    err = fb_process(&inst->box_formants, scaled, &box_res);
    if (err != IND03_OK) {
        return err;
    }
    out_val = (1.0 - inst->box_mix) * scaled + inst->box_mix * box_res;
    err = ind03_dc_blocker_process(&inst->dc_blocker, out_val, &blocked);
    if (err != IND03_OK) {
        return err;
    }
    return ind03_safe_soft_clip(blocked, out);
}

ind03_error_t ind03_harmonium_render_block(ind03_harmonium_t *inst, double *output, size_t len) {
    size_t out_bytes = 0u;
    size_t i;
    ind03_error_t err;

    if (inst == NULL || output == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (len > IND03_MAX_BLOCK_SAMPLES) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_mul_size(len, sizeof(double), &out_bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    if (ranges_overlap(output, out_bytes, inst, sizeof(*inst))) {
        return IND03_ERR_OVERLAP;
    }
    for (i = 0u; i < len; ++i) {
        double s = 0.0;
        err = ind03_harmonium_process_sample(inst, &s);
        if (err != IND03_OK) {
            return err;
        }
        output[i] = s;
    }
    return IND03_OK;
}

/* ================================================================== */
/* 4. Sarangi                                                         */
/* ================================================================== */

ind03_error_t ind03_taraf_string_config_validate(const ind03_taraf_string_config_t *cfg,
                                                 double sample_rate_hz,
                                                 ind03_taraf_string_config_t *out) {
    double sr = 0.0;
    double freq_hz = 0.0;
    double damping = 0.0;
    double coupling = 0.0;
    ind03_error_t err;

    if (cfg == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_frequency_hz(cfg->freq_hz, sr, &freq_hz);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_pole_radius(cfg->damping, &damping);
    if (err != IND03_OK) {
        return err;
    }
    if (damping < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_bridge_coupling(cfg->coupling, &coupling);
    if (err != IND03_OK) {
        return err;
    }
    out->freq_hz = freq_hz;
    out->damping = damping;
    out->coupling = coupling;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_default_body_formants(double sample_rate_hz,
                                                  ind03_formant_spec_t *out_specs,
                                                  size_t max_specs, size_t *out_count) {
    static const ind03_formant_spec_t specs[4] = {
        { 260.0,  85.0,  1.15 },
        { 540.0,  130.0, 1.35 },
        { 1180.0, 190.0, 1.20 },
        { 2350.0, 280.0, 0.90 }
    };
    double sr = 0.0;
    double nyq_safe;
    size_t i;
    size_t n = 0u;
    ind03_error_t err;

    if (out_specs == NULL || out_count == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out_count = 0u;
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    nyq_safe = ind_min_d(sr * 0.42, IND03_MAX_FREQ_HZ);
    for (i = 0u; i < 4u; ++i) {
        if (specs[i].freq_hz <= nyq_safe) {
            if (n >= max_specs) {
                return IND03_ERR_LIMIT_EXCEEDED;
            }
            out_specs[n++] = specs[i];
        }
    }
    *out_count = n;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_default_config(double sample_rate_hz, ind03_sarangi_config_t *out) {
    static const double ratios[11] = {
        1.0,
        9.0 / 8.0,
        5.0 / 4.0,
        4.0 / 3.0,
        3.0 / 2.0,
        5.0 / 3.0,
        15.0 / 8.0,
        2.0,
        2.0 * (9.0 / 8.0),
        2.0 * (5.0 / 4.0),
        2.0 * (3.0 / 2.0)
    };
    double sr = 0.0;
    double sa;
    double nyq_safe;
    size_t i;
    size_t fb_count = 0u;
    ind03_error_t err;

    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    err = ind03_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND03_OK) {
        return err;
    }
    sa = ind_min_d(261.6255653005986, sr * 0.35);
    nyq_safe = ind_min_d(sr * 0.42, IND03_MAX_FREQ_HZ);

    out->sample_rate_hz = sr;
    out->main_string_freqs_hz[0] = sa;
    out->main_string_freqs_hz[1] = ind_max_d(sa * 0.75, IND03_MIN_FREQ_HZ);
    out->main_string_freqs_hz[2] = ind_max_d(sa * 0.5, IND03_MIN_FREQ_HZ);
    out->active_string = 0u;
    out->bow_force = 0.85;
    out->bow_velocity = 0.42;
    out->bow_position = 0.21;
    out->string_damping = 0.04;
    out->bridge_coupling = 0.65;
    out->meend_glide_seconds = 0.045;
    out->gamaka_rate_hz = 5.8;
    out->gamaka_depth_cents = 14.0;
    out->taraf_count = 11u;
    for (i = 0u; i < 11u; ++i) {
        out->taraf_strings[i].freq_hz = ind_clamp_d(sa * ratios[i], IND03_MIN_FREQ_HZ, nyq_safe);
        out->taraf_strings[i].damping = 0.12;
        out->taraf_strings[i].coupling = 0.75;
    }
    err = ind03_sarangi_default_body_formants(sr, out->body_formants, IND03_MAX_FORMANTS,
                                              &fb_count);
    if (err != IND03_OK) {
        return err;
    }
    out->body_formant_count = fb_count;
    out->seed = UINT64_C(0x5A2A000100000001);
    return IND03_OK;
}

ind03_error_t ind03_sarangi_config_validate(const ind03_sarangi_config_t *cfg,
                                            ind03_sarangi_config_t *out) {
    ind03_sarangi_config_t tmp;
    ind03_pitch_expression_t expr;
    size_t i;
    ind03_error_t err;

    if (cfg == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    memset(&tmp, 0, sizeof(tmp));
    err = ind03_validate_sample_rate(cfg->sample_rate_hz, &tmp.sample_rate_hz);
    if (err != IND03_OK) {
        return err;
    }
    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        err = ind03_validate_frequency_hz(cfg->main_string_freqs_hz[i], tmp.sample_rate_hz,
                                          &tmp.main_string_freqs_hz[i]);
        if (err != IND03_OK) {
            return err;
        }
    }
    if (cfg->active_string >= IND03_MAX_MAIN_STRINGS) {
        return IND03_ERR_INVALID_VOICE_INDEX;
    }
    tmp.active_string = cfg->active_string;

    err = ind03_validate_range_finite(cfg->bow_force, 0.0, 2.0, &tmp.bow_force);
    if (err != IND03_OK) { return err; }
    err = ind03_validate_range_finite(cfg->bow_velocity, -2.0, 2.0, &tmp.bow_velocity);
    if (err != IND03_OK) { return err; }
    err = ind03_validate_range_finite(cfg->bow_position, 0.02, 0.45, &tmp.bow_position);
    if (err != IND03_OK) { return err; }
    err = ind03_validate_pole_radius(cfg->string_damping, &tmp.string_damping);
    if (err != IND03_OK) { return err; }
    if (tmp.string_damping < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    err = ind03_validate_bridge_coupling(cfg->bridge_coupling, &tmp.bridge_coupling);
    if (err != IND03_OK) { return err; }
    if (tmp.bridge_coupling < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }

    err = ind03_pitch_expression_init(&expr, tmp.sample_rate_hz, tmp.main_string_freqs_hz[0],
                                      cfg->meend_glide_seconds, cfg->gamaka_rate_hz,
                                      cfg->gamaka_depth_cents);
    if (err != IND03_OK) {
        return err;
    }
    if (cfg->taraf_count > IND03_MAX_TARAF_STRINGS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    tmp.taraf_count = cfg->taraf_count;
    for (i = 0u; i < cfg->taraf_count; ++i) {
        err = ind03_taraf_string_config_validate(&cfg->taraf_strings[i], tmp.sample_rate_hz,
                                                 &tmp.taraf_strings[i]);
        if (err != IND03_OK) {
            return err;
        }
    }
    if (cfg->body_formant_count > IND03_MAX_FORMANTS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    tmp.body_formant_count = cfg->body_formant_count;
    for (i = 0u; i < cfg->body_formant_count; ++i) {
        err = ind03_formant_spec_validate(&cfg->body_formants[i], tmp.sample_rate_hz,
                                          &tmp.body_formants[i]);
        if (err != IND03_OK) {
            return err;
        }
    }
    tmp.meend_glide_seconds = expr.glide_seconds;
    tmp.gamaka_rate_hz = expr.gamaka_rate_hz;
    tmp.gamaka_depth_cents = expr.gamaka_depth_cents;
    tmp.seed = cfg->seed;
    *out = tmp;
    return IND03_OK;
}

typedef struct {
    struct ind03_waveguide_delay nut_out;
    struct ind03_waveguide_delay nut_in;
    struct ind03_waveguide_delay bridge_out;
    struct ind03_waveguide_delay bridge_in;
    ind03_one_pole_loss_t nut_loss;
    ind03_one_pole_loss_t bridge_loss;
    double g_nut;
    double g_bridge;
    ind03_pitch_expression_t expr;
} sarangi_main_string_t;

typedef struct {
    ind03_taraf_string_config_t config;
    struct ind03_waveguide_delay delay;
    ind03_one_pole_loss_t loss;
    double last_wave;
} sarangi_taraf_string_t;

struct ind03_sarangi {
    double sample_rate_hz;
    size_t active_string;
    double bow_force;
    double bow_velocity;
    double bow_position;
    double bridge_coupling;
    sarangi_main_string_t main_strings[IND03_MAX_MAIN_STRINGS];
    sarangi_taraf_string_t *taraf_strings;
    size_t taraf_count;
    struct ind03_formant_bank body_formants;
    ind03_dc_blocker_t bridge_dc;
    ind03_dc_blocker_t dc_blocker;
    ind03_splitmix64_t rng;
    uint64_t seed;
    ind03_sarangi_config_t config;
};

static ind03_error_t main_string_init(sarangi_main_string_t *ms,
                                      const ind03_sarangi_config_t *cfg,
                                      double base_freq_hz, size_t max_delay) {
    ind03_error_t err;
    memset(ms, 0, sizeof(*ms));
    ms->g_nut = cfg->string_damping;
    ms->g_bridge = ind_min_d(cfg->string_damping * 0.7, IND03_MAX_POLE_RADIUS);
    err = wg_init(&ms->nut_out, max_delay);
    if (err != IND03_OK) { return err; }
    err = wg_init(&ms->nut_in, max_delay);
    if (err != IND03_OK) { return err; }
    err = wg_init(&ms->bridge_out, max_delay);
    if (err != IND03_OK) { return err; }
    err = wg_init(&ms->bridge_in, max_delay);
    if (err != IND03_OK) { return err; }
    err = ind03_one_pole_loss_init(&ms->nut_loss, ms->g_nut);
    if (err != IND03_OK) { return err; }
    err = ind03_one_pole_loss_init(&ms->bridge_loss, ms->g_bridge);
    if (err != IND03_OK) { return err; }
    return ind03_pitch_expression_init(&ms->expr, cfg->sample_rate_hz, base_freq_hz,
                                       cfg->meend_glide_seconds, cfg->gamaka_rate_hz,
                                       cfg->gamaka_depth_cents);
}

static void main_string_fini(sarangi_main_string_t *ms) {
    if (ms == NULL) {
        return;
    }
    wg_fini(&ms->nut_out);
    wg_fini(&ms->nut_in);
    wg_fini(&ms->bridge_out);
    wg_fini(&ms->bridge_in);
    secure_zero_bytes(ms, sizeof(*ms));
}

static ind03_error_t main_string_clone(const sarangi_main_string_t *src,
                                       sarangi_main_string_t *dst) {
    ind03_error_t err;
    *dst = *src;
    memset(&dst->nut_out, 0, sizeof(dst->nut_out));
    memset(&dst->nut_in, 0, sizeof(dst->nut_in));
    memset(&dst->bridge_out, 0, sizeof(dst->bridge_out));
    memset(&dst->bridge_in, 0, sizeof(dst->bridge_in));
    err = wg_clone(&src->nut_out, &dst->nut_out);
    if (err != IND03_OK) { return err; }
    err = wg_clone(&src->nut_in, &dst->nut_in);
    if (err != IND03_OK) { return err; }
    err = wg_clone(&src->bridge_out, &dst->bridge_out);
    if (err != IND03_OK) { return err; }
    return wg_clone(&src->bridge_in, &dst->bridge_in);
}

static int main_string_equals(const sarangi_main_string_t *a, const sarangi_main_string_t *b) {
    return a->g_nut == b->g_nut &&
           a->g_bridge == b->g_bridge &&
           a->nut_loss.g == b->nut_loss.g &&
           a->nut_loss.state == b->nut_loss.state &&
           a->bridge_loss.g == b->bridge_loss.g &&
           a->bridge_loss.state == b->bridge_loss.state &&
           expr_equals(&a->expr, &b->expr) &&
           wg_equals(&a->nut_out, &b->nut_out) &&
           wg_equals(&a->nut_in, &b->nut_in) &&
           wg_equals(&a->bridge_out, &b->bridge_out) &&
           wg_equals(&a->bridge_in, &b->bridge_in);
}

static double main_string_phase_delay(const sarangi_main_string_t *ms, double freq_hz, double sr) {
    double w = IND03_TWO_PI * freq_hz / sr;
    double sw = 0.0;
    double cw = 1.0;
    double d_nut = 0.0;
    double d_bridge = 0.0;
    if (w <= 0.0) {
        return 0.0;
    }
    ind_sincos(w, &sw, &cw);
    if (ms->g_nut > 0.0) {
        d_nut = ind_atan2(ms->g_nut * sw, 1.0 - ms->g_nut * cw) / w;
    }
    if (ms->g_bridge > 0.0) {
        d_bridge = ind_atan2(ms->g_bridge * sw, 1.0 - ms->g_bridge * cw) / w;
    }
    return d_nut + d_bridge;
}

static void main_string_reset(sarangi_main_string_t *ms) {
    wg_reset(&ms->nut_out);
    wg_reset(&ms->nut_in);
    wg_reset(&ms->bridge_out);
    wg_reset(&ms->bridge_in);
    ind03_one_pole_loss_reset(&ms->nut_loss);
    ind03_one_pole_loss_reset(&ms->bridge_loss);
    ind03_pitch_expression_reset(&ms->expr);
}

static void free_taraf_array(sarangi_taraf_string_t *arr, size_t count) {
    size_t i;
    size_t bytes = 0u;
    if (arr == NULL) {
        return;
    }
    for (i = 0u; i < count; ++i) {
        wg_fini(&arr[i].delay);
    }
    if (checked_mul_size(count, sizeof(sarangi_taraf_string_t), &bytes)) {
        secure_zero_bytes(arr, bytes);
    }
    free(arr);
}

static ind03_error_t build_taraf_array(const ind03_taraf_string_config_t *configs,
                                       size_t count, double sample_rate_hz,
                                       size_t max_delay,
                                       sarangi_taraf_string_t **out_arr,
                                       ind03_taraf_string_config_t *out_validated) {
    sarangi_taraf_string_t *arr;
    size_t i;
    ind03_error_t err;

    *out_arr = NULL;
    if (count > IND03_MAX_TARAF_STRINGS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (count == 0u) {
        return IND03_OK;
    }
    if (configs == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    arr = (sarangi_taraf_string_t *)calloc(count, sizeof(sarangi_taraf_string_t));
    if (arr == NULL) {
        return IND03_ERR_ALLOC;
    }
    for (i = 0u; i < count; ++i) {
        ind03_taraf_string_config_t vc;
        size_t t_max;
        err = ind03_taraf_string_config_validate(&configs[i], sample_rate_hz, &vc);
        if (err != IND03_OK) {
            free_taraf_array(arr, count);
            return err;
        }
        t_max = (size_t)ind_ceil(sample_rate_hz / vc.freq_hz) + 8u;
        if (t_max < 16u) {
            t_max = 16u;
        }
        if (t_max > max_delay) {
            t_max = max_delay;
        }
        arr[i].config = vc;
        err = wg_init(&arr[i].delay, t_max);
        if (err != IND03_OK) {
            free_taraf_array(arr, count);
            return err;
        }
        err = ind03_one_pole_loss_init(&arr[i].loss, vc.damping);
        if (err != IND03_OK) {
            free_taraf_array(arr, count);
            return err;
        }
        arr[i].last_wave = 0.0;
        if (out_validated != NULL) {
            out_validated[i] = vc;
        }
    }
    *out_arr = arr;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_create(const ind03_sarangi_config_t *cfg, ind03_sarangi_t **out) {
    ind03_sarangi_config_t v;
    ind03_sarangi_t *p;
    size_t max_delay;
    size_t i;
    ind03_error_t err;

    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = ind03_sarangi_config_validate(cfg, &v);
    if (err != IND03_OK) {
        return err;
    }
    p = (ind03_sarangi_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    max_delay = (size_t)ind_ceil(v.sample_rate_hz / IND03_MIN_FREQ_HZ);
    if (max_delay < 16u) {
        max_delay = 16u;
    }
    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        err = main_string_init(&p->main_strings[i], &v, v.main_string_freqs_hz[i], max_delay);
        if (err != IND03_OK) {
            ind03_sarangi_destroy(&p);
            return err;
        }
    }
    err = build_taraf_array(v.taraf_strings, v.taraf_count, v.sample_rate_hz, max_delay,
                            &p->taraf_strings, NULL);
    if (err != IND03_OK) {
        ind03_sarangi_destroy(&p);
        return err;
    }
    p->taraf_count = v.taraf_count;
    err = fb_init(&p->body_formants, v.body_formants, v.body_formant_count, v.sample_rate_hz);
    if (err != IND03_OK) {
        ind03_sarangi_destroy(&p);
        return err;
    }
    err = ind03_dc_blocker_init(&p->bridge_dc, 0.992);
    if (err != IND03_OK) {
        ind03_sarangi_destroy(&p);
        return err;
    }
    err = ind03_dc_blocker_init(&p->dc_blocker, 0.995);
    if (err != IND03_OK) {
        ind03_sarangi_destroy(&p);
        return err;
    }
    p->sample_rate_hz = v.sample_rate_hz;
    p->active_string = v.active_string;
    p->bow_force = v.bow_force;
    p->bow_velocity = v.bow_velocity;
    p->bow_position = v.bow_position;
    p->bridge_coupling = v.bridge_coupling;
    ind03_splitmix64_init(&p->rng, v.seed);
    p->seed = v.seed;
    p->config = v;
    *out = p;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_clone(const ind03_sarangi_t *src, ind03_sarangi_t **out) {
    ind03_sarangi_t *p;
    size_t i;
    ind03_error_t err;
    if (out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    p = (ind03_sarangi_t *)calloc(1u, sizeof(*p));
    if (p == NULL) {
        return IND03_ERR_ALLOC;
    }
    *p = *src;
    memset(p->main_strings, 0, sizeof(p->main_strings));
    p->taraf_strings = NULL;
    p->taraf_count = 0u;
    memset(&p->body_formants, 0, sizeof(p->body_formants));

    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        err = main_string_clone(&src->main_strings[i], &p->main_strings[i]);
        if (err != IND03_OK) {
            ind03_sarangi_destroy(&p);
            return err;
        }
    }
    if (src->taraf_count > 0u) {
        p->taraf_strings = (sarangi_taraf_string_t *)calloc(src->taraf_count,
                                                            sizeof(sarangi_taraf_string_t));
        if (p->taraf_strings == NULL) {
            ind03_sarangi_destroy(&p);
            return IND03_ERR_ALLOC;
        }
        p->taraf_count = src->taraf_count;
        for (i = 0u; i < src->taraf_count; ++i) {
            p->taraf_strings[i] = src->taraf_strings[i];
            memset(&p->taraf_strings[i].delay, 0, sizeof(p->taraf_strings[i].delay));
            err = wg_clone(&src->taraf_strings[i].delay, &p->taraf_strings[i].delay);
            if (err != IND03_OK) {
                ind03_sarangi_destroy(&p);
                return err;
            }
        }
    }
    err = fb_clone(&src->body_formants, &p->body_formants);
    if (err != IND03_OK) {
        ind03_sarangi_destroy(&p);
        return err;
    }
    *out = p;
    return IND03_OK;
}

int ind03_sarangi_equals(const ind03_sarangi_t *a, const ind03_sarangi_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return 0;
    }
    if (a->sample_rate_hz != b->sample_rate_hz ||
        a->active_string != b->active_string ||
        a->bow_force != b->bow_force ||
        a->bow_velocity != b->bow_velocity ||
        a->bow_position != b->bow_position ||
        a->bridge_coupling != b->bridge_coupling ||
        a->taraf_count != b->taraf_count ||
        a->rng.state != b->rng.state ||
        a->seed != b->seed ||
        a->bridge_dc.r != b->bridge_dc.r ||
        a->bridge_dc.x_prev != b->bridge_dc.x_prev ||
        a->bridge_dc.y_prev != b->bridge_dc.y_prev ||
        a->dc_blocker.r != b->dc_blocker.r ||
        a->dc_blocker.x_prev != b->dc_blocker.x_prev ||
        a->dc_blocker.y_prev != b->dc_blocker.y_prev ||
        !fb_equals(&a->body_formants, &b->body_formants)) {
        return 0;
    }
    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        if (!main_string_equals(&a->main_strings[i], &b->main_strings[i])) {
            return 0;
        }
    }
    for (i = 0u; i < a->taraf_count; ++i) {
        const sarangi_taraf_string_t *ta = &a->taraf_strings[i];
        const sarangi_taraf_string_t *tb = &b->taraf_strings[i];
        if (ta->config.freq_hz != tb->config.freq_hz ||
            ta->config.damping != tb->config.damping ||
            ta->config.coupling != tb->config.coupling ||
            ta->loss.g != tb->loss.g ||
            ta->loss.state != tb->loss.state ||
            ta->last_wave != tb->last_wave ||
            !wg_equals(&ta->delay, &tb->delay)) {
            return 0;
        }
    }
    return 1;
}

void ind03_sarangi_destroy(ind03_sarangi_t **inst) {
    ind03_sarangi_t *p;
    size_t i;
    if (inst == NULL || *inst == NULL) {
        return;
    }
    p = *inst;
    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        main_string_fini(&p->main_strings[i]);
    }
    free_taraf_array(p->taraf_strings, p->taraf_count);
    p->taraf_strings = NULL;
    p->taraf_count = 0u;
    fb_fini(&p->body_formants);
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *inst = NULL;
}

double ind03_sarangi_sample_rate_hz(const ind03_sarangi_t *inst) {
    return (inst == NULL) ? 0.0 : inst->sample_rate_hz;
}

size_t ind03_sarangi_active_string(const ind03_sarangi_t *inst) {
    return (inst == NULL) ? 0u : inst->active_string;
}

size_t ind03_sarangi_taraf_count(const ind03_sarangi_t *inst) {
    return (inst == NULL) ? 0u : inst->taraf_count;
}

double ind03_sarangi_bridge_coupling(const ind03_sarangi_t *inst) {
    return (inst == NULL) ? 0.0 : inst->bridge_coupling;
}

ind03_error_t ind03_sarangi_taraf_wave_amplitude(const ind03_sarangi_t *inst, size_t index,
                                                 double *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (index >= inst->taraf_count) {
        return IND03_ERR_INVALID_VOICE_INDEX;
    }
    *out = ind_abs_d(inst->taraf_strings[index].last_wave);
    return IND03_OK;
}

ind03_error_t ind03_sarangi_get_config(const ind03_sarangi_t *inst, ind03_sarangi_config_t *out) {
    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    *out = inst->config;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_select_main_string(ind03_sarangi_t *inst, size_t index) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (index >= IND03_MAX_MAIN_STRINGS) {
        return IND03_ERR_INVALID_VOICE_INDEX;
    }
    inst->active_string = index;
    inst->config.active_string = index;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_set_bow(ind03_sarangi_t *inst, double force, double velocity) {
    double f = 0.0;
    double v = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(force, 0.0, 2.0, &f);
    if (err != IND03_OK) {
        return err;
    }
    err = ind03_validate_range_finite(velocity, -2.0, 2.0, &v);
    if (err != IND03_OK) {
        return err;
    }
    inst->bow_force = f;
    inst->bow_velocity = v;
    inst->config.bow_force = f;
    inst->config.bow_velocity = v;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_set_bow_position(ind03_sarangi_t *inst, double position) {
    double p = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_range_finite(position, 0.02, 0.45, &p);
    if (err != IND03_OK) {
        return err;
    }
    inst->bow_position = p;
    inst->config.bow_position = p;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_set_bridge_coupling(ind03_sarangi_t *inst, double coupling) {
    double k = 0.0;
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_validate_bridge_coupling(coupling, &k);
    if (err != IND03_OK) {
        return err;
    }
    if (k < 0.0) {
        return IND03_ERR_OUT_OF_RANGE;
    }
    inst->bridge_coupling = k;
    inst->config.bridge_coupling = k;
    return IND03_OK;
}

ind03_error_t ind03_sarangi_set_target_frequency(ind03_sarangi_t *inst, double freq_hz) {
    ind03_error_t err;
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    err = ind03_pitch_expression_set_target_frequency(
        &inst->main_strings[inst->active_string].expr, freq_hz);
    if (err == IND03_OK) {
        inst->config.main_string_freqs_hz[inst->active_string] =
            inst->main_strings[inst->active_string].expr.base_freq_hz;
    }
    return err;
}

ind03_error_t ind03_sarangi_set_meend_cents(ind03_sarangi_t *inst, double cents) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_set_meend_cents(
        &inst->main_strings[inst->active_string].expr, cents);
}

ind03_error_t ind03_sarangi_set_gamaka(ind03_sarangi_t *inst, double rate_hz,
                                       double depth_cents) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_set_gamaka(
        &inst->main_strings[inst->active_string].expr, rate_hz, depth_cents);
}

ind03_error_t ind03_sarangi_trigger_murki(ind03_sarangi_t *inst, double depth_cents,
                                          double duration_seconds) {
    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    return ind03_pitch_expression_trigger_murki(
        &inst->main_strings[inst->active_string].expr, depth_cents, duration_seconds);
}

ind03_error_t ind03_sarangi_set_taraf_strings(ind03_sarangi_t *inst,
                                              const ind03_taraf_string_config_t *configs,
                                              size_t count) {
    sarangi_taraf_string_t *built = NULL;
    ind03_taraf_string_config_t validated[IND03_MAX_TARAF_STRINGS];
    size_t max_delay;
    size_t cfg_bytes = 0u;
    ind03_error_t err;

    if (inst == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (count > IND03_MAX_TARAF_STRINGS) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (count > 0u && configs == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(count, sizeof(ind03_taraf_string_config_t), &cfg_bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    if (count > 0u && ranges_overlap(configs, cfg_bytes, inst, sizeof(*inst))) {
        return IND03_ERR_OVERLAP;
    }
    memset(validated, 0, sizeof(validated));
    max_delay = (size_t)ind_ceil(inst->sample_rate_hz / IND03_MIN_FREQ_HZ);
    if (max_delay < 16u) {
        max_delay = 16u;
    }
    err = build_taraf_array(configs, count, inst->sample_rate_hz, max_delay, &built, validated);
    if (err != IND03_OK) {
        return err;
    }
    free_taraf_array(inst->taraf_strings, inst->taraf_count);
    inst->taraf_strings = built;
    inst->taraf_count = count;
    memset(inst->config.taraf_strings, 0, sizeof(inst->config.taraf_strings));
    if (count > 0u) {
        memcpy(inst->config.taraf_strings, validated, cfg_bytes);
    }
    inst->config.taraf_count = count;
    return IND03_OK;
}

void ind03_sarangi_reset(ind03_sarangi_t *inst) {
    size_t i;
    if (inst == NULL) {
        return;
    }
    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        main_string_reset(&inst->main_strings[i]);
    }
    for (i = 0u; i < inst->taraf_count; ++i) {
        wg_reset(&inst->taraf_strings[i].delay);
        ind03_one_pole_loss_reset(&inst->taraf_strings[i].loss);
        inst->taraf_strings[i].last_wave = 0.0;
    }
    fb_reset(&inst->body_formants);
    ind03_dc_blocker_reset(&inst->bridge_dc);
    ind03_dc_blocker_reset(&inst->dc_blocker);
    ind03_splitmix64_init(&inst->rng, inst->seed);
}

ind03_error_t ind03_sarangi_process_sample(ind03_sarangi_t *inst, double *out) {
    double sr;
    size_t active_idx;
    double bow_pos;
    double bow_force;
    double bow_vel;
    double k_global;
    double from_nut[IND03_MAX_MAIN_STRINGS];
    double from_bridge[IND03_MAX_MAIN_STRINGS];
    double main_bridge_in[IND03_MAX_MAIN_STRINGS];
    double taraf_in[IND03_MAX_TARAF_STRINGS];
    size_t n_taraf;
    double bridge_loss_adm = 10.0;
    double main_adm = 0.08;
    double total_adm;
    double main_drive_raw;
    double main_drive = 0.0;
    double weighted_sum;
    double v_junction;
    double rosin_jitter;
    double taraf_avg = 0.0;
    double bridge_tap;
    double body = 0.0;
    double mixed;
    double blocked = 0.0;
    size_t i;
    ind03_error_t err;

    if (inst == NULL || out == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    sr = inst->sample_rate_hz;
    active_idx = inst->active_string;
    bow_pos = inst->bow_position;
    bow_force = inst->bow_force;
    bow_vel = inst->bow_velocity;
    k_global = inst->bridge_coupling;

    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        sarangi_main_string_t *s = &inst->main_strings[i];
        double freq_hz = 0.0;
        double loss_delay;
        double total_delay;
        double bridge_one_way;
        double nut_one_way;
        double at_nut = 0.0;
        double nut_filtered = 0.0;
        double nut_reflected;
        double at_bridge = 0.0;

        err = ind03_pitch_expression_next_freq_hz(&s->expr, &freq_hz);
        if (err != IND03_OK) { return err; }
        loss_delay = main_string_phase_delay(s, freq_hz, sr);
        total_delay = ind_max_d(sr / freq_hz - loss_delay, 4.0);
        bridge_one_way = ind_max_d(0.5 * total_delay * bow_pos, 1.0);
        nut_one_way = ind_max_d(0.5 * total_delay * (1.0 - bow_pos), 1.0);

        err = wg_read_fractional(&s->nut_in, nut_one_way, &from_nut[i]);
        if (err != IND03_OK) { return err; }
        err = wg_read_fractional(&s->bridge_in, bridge_one_way, &from_bridge[i]);
        if (err != IND03_OK) { return err; }

        err = wg_read_fractional(&s->nut_out, nut_one_way, &at_nut);
        if (err != IND03_OK) { return err; }
        err = ind03_one_pole_loss_process(&s->nut_loss, at_nut, &nut_filtered);
        if (err != IND03_OK) { return err; }
        nut_reflected = -0.994 * nut_filtered;
        err = wg_push(&s->nut_in, nut_reflected);
        if (err != IND03_OK) { return err; }

        err = wg_read_fractional(&s->bridge_out, bridge_one_way, &at_bridge);
        if (err != IND03_OK) { return err; }
        err = ind03_one_pole_loss_process(&s->bridge_loss, at_bridge, &main_bridge_in[i]);
        if (err != IND03_OK) { return err; }
    }

    n_taraf = inst->taraf_count;
    total_adm = bridge_loss_adm + (double)IND03_MAX_MAIN_STRINGS * main_adm;
    main_drive_raw = main_bridge_in[0] + main_bridge_in[1] + main_bridge_in[2];
    err = ind03_dc_blocker_process(&inst->bridge_dc, main_drive_raw, &main_drive);
    if (err != IND03_OK) { return err; }
    weighted_sum = main_adm * main_drive;

    for (i = 0u; i < n_taraf; ++i) {
        sarangi_taraf_string_t *t = &inst->taraf_strings[i];
        double w_t = IND03_TWO_PI * t->config.freq_hz / sr;
        double loss_del = 0.0;
        double del;
        double raw = 0.0;
        double damped = 0.0;
        double y_i;
        double pol;

        if (t->config.damping > 0.0 && w_t > 0.0) {
            double sw = 0.0;
            double cw = 1.0;
            ind_sincos(w_t, &sw, &cw);
            loss_del = ind_atan2(t->config.damping * sw, 1.0 - t->config.damping * cw) / w_t;
        }
        del = ind_clamp_d(sr / t->config.freq_hz - loss_del, 1.0, (double)t->delay.max_delay);
        err = wg_read_fractional(&t->delay, del, &raw);
        if (err != IND03_OK) { return err; }
        err = ind03_one_pole_loss_process(&t->loss, raw, &damped);
        if (err != IND03_OK) { return err; }
        y_i = k_global * ind_abs_d(t->config.coupling) * 0.015;
        pol = (t->config.coupling >= 0.0) ? 1.0 : -1.0;
        taraf_in[i] = damped;
        total_adm += y_i;
        weighted_sum += y_i * (pol * damped);
    }

    v_junction = (2.0 * weighted_sum) / total_adm;
    if (!ind_isfinite_d(v_junction)) {
        return IND03_ERR_NON_FINITE_OUTPUT;
    }

    for (i = 0u; i < n_taraf; ++i) {
        sarangi_taraf_string_t *t = &inst->taraf_strings[i];
        double outgoing;
        if (k_global == 0.0 || t->config.coupling == 0.0) {
            outgoing = 0.996 * taraf_in[i];
        } else {
            double pol = (t->config.coupling >= 0.0) ? 1.0 : -1.0;
            outgoing = ind_flush_unchecked(ind_clamp_d(taraf_in[i] - pol * v_junction, -2.0, 2.0));
        }
        t->last_wave = outgoing;
        err = wg_push(&t->delay, outgoing);
        if (err != IND03_OK) { return err; }
    }

    rosin_jitter = ind03_splitmix64_next_bipolar(&inst->rng) * 0.004 * bow_force;
    for (i = 0u; i < IND03_MAX_MAIN_STRINGS; ++i) {
        sarangi_main_string_t *s = &inst->main_strings[i];
        double v_bridge_reflected = (k_global == 0.0)
                                        ? (-0.992 * main_bridge_in[i])
                                        : ((v_junction - main_bridge_in[i]) * 0.992);
        double clipped_bridge = 0.0;
        double nut_push = 0.0;
        double bridge_push = 0.0;

        err = ind03_safe_soft_clip(v_bridge_reflected, &clipped_bridge);
        if (err != IND03_OK) { return err; }
        err = wg_push(&s->bridge_in, clipped_bridge);
        if (err != IND03_OK) { return err; }

        if (i == active_idx && bow_force > 0.0) {
            double v_h = from_nut[i] + from_bridge[i];
            double v_rel = (bow_vel + rosin_jitter) - v_h;
            double slope;
            double x_bow;
            double x2;
            double x_inv4;
            double bow_refl;
            double v_delta;
            if (!ind_isfinite_d(v_rel)) {
                return IND03_ERR_NON_FINITE_OUTPUT;
            }
            slope = ind_clamp_d(1.15 - 0.42 * bow_force, 0.30, 1.15);
            x_bow = ind_abs_d(v_rel * slope) + 0.68;
            x2 = x_bow * x_bow;
            x_inv4 = 1.0 / (x2 * x2);
            bow_refl = ind_clamp_d(x_inv4, 0.02, 0.98) * (bow_force / (0.18 + bow_force));
            v_delta = bow_refl * v_rel;
            err = ind03_safe_soft_clip(from_bridge[i] + v_delta, &nut_push);
            if (err != IND03_OK) { return err; }
            err = ind03_safe_soft_clip(from_nut[i] + v_delta, &bridge_push);
            if (err != IND03_OK) { return err; }
        } else {
            err = ind03_safe_soft_clip(from_bridge[i], &nut_push);
            if (err != IND03_OK) { return err; }
            err = ind03_safe_soft_clip(from_nut[i], &bridge_push);
            if (err != IND03_OK) { return err; }
        }

        err = wg_push(&s->nut_out, nut_push);
        if (err != IND03_OK) { return err; }
        err = wg_push(&s->bridge_out, bridge_push);
        if (err != IND03_OK) { return err; }
    }

    if (n_taraf > 0u) {
        double sum = 0.0;
        for (i = 0u; i < n_taraf; ++i) {
            sum += inst->taraf_strings[i].last_wave;
        }
        taraf_avg = sum / ind_sqrt((double)n_taraf);
    }
    bridge_tap = 0.72 * main_drive + 0.28 * taraf_avg * k_global;
    err = fb_process(&inst->body_formants, bridge_tap, &body);
    if (err != IND03_OK) { return err; }
    mixed = 0.45 * bridge_tap + 0.55 * body;
    err = ind03_dc_blocker_process(&inst->dc_blocker, mixed, &blocked);
    if (err != IND03_OK) { return err; }
    return ind03_safe_soft_clip(blocked * 1.25, out);
}

ind03_error_t ind03_sarangi_render_block(ind03_sarangi_t *inst, double *output, size_t len) {
    size_t out_bytes = 0u;
    size_t i;
    ind03_error_t err;

    if (inst == NULL || output == NULL) {
        return IND03_ERR_NULL_POINTER;
    }
    if (len > IND03_MAX_BLOCK_SAMPLES) {
        return IND03_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_mul_size(len, sizeof(double), &out_bytes)) {
        return IND03_ERR_CHECKED_OVERFLOW;
    }
    if (ranges_overlap(output, out_bytes, inst, sizeof(*inst))) {
        return IND03_ERR_OVERLAP;
    }
    for (i = 0u; i < len; ++i) {
        double s = 0.0;
        err = ind03_sarangi_process_sample(inst, &s);
        if (err != IND03_OK) {
            return err;
        }
        output[i] = s;
    }
    return IND03_OK;
}

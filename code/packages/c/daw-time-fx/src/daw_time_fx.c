/*
 * daw_time_fx.c — DAW06 Studio Time & Modulation FX (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, tan, exp, ln, pow,
 * tanh, sqrt, floor, ceil, round) are implemented in pure IEEE-754 double
 * precision.
 */
#include "daw_time_fx.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define TFX_PI        3.14159265358979323846264338327950288
#define TFX_TWO_PI    6.28318530717958647692528676655900577
#define TFX_PIO2      1.57079632679489661923132169163975144
#define TFX_INV_PIO2  0.63661977236758134307553505349005745
#define TFX_LN2       0.69314718055994530941723212145817657
#define TFX_LN10      2.30258509299404568401799145468436421
#define TFX_INV_SQRT8 0.35355339059327376220042218105242452

static int tfx_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int tfx_isfinite_f(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double tfx_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static float tfx_abs_f(float x) {
    return x < 0.0f ? -x : x;
}

static double tfx_canon_zero_d(double x) {
    return x == 0.0 ? 0.0 : x;
}

static double tfx_min_d(double a, double b) {
    return a <= b ? a : b;
}

static double tfx_max_d(double a, double b) {
    return a >= b ? a : b;
}

static double tfx_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double tfx_floor(double x) {
    double t;
    if (!tfx_isfinite_d(x)) {
        return x;
    }
    if (tfx_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x < t) ? (t - 1.0) : t;
}

static double tfx_ceil(double x) {
    double t;
    if (!tfx_isfinite_d(x)) {
        return x;
    }
    if (tfx_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x > t) ? (t + 1.0) : t;
}

static double tfx_round(double x) {
    double ax;
    double fl;
    double frac;
    double r;
    if (!tfx_isfinite_d(x)) {
        return x;
    }
    ax = tfx_abs_d(x);
    if (ax >= 4503599627370496.0) {
        return x;
    }
    fl = tfx_floor(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

static double tfx_sqrt(double x) {
    double scaled;
    double factor;
    double g;
    int i;
    if (x <= 0.0 || !tfx_isfinite_d(x)) {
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

static void tfx_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!tfx_isfinite_d(x) || tfx_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (tfx_abs_d(x) > 1e6) {
        int64_t turns = (int64_t)(x / TFX_TWO_PI);
        x -= (double)turns * TFX_TWO_PI;
    }

    q_raw = x * TFX_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > TFX_PIO2) {
        r -= TFX_PIO2;
        q += 1;
    } else if (r < -TFX_PIO2) {
        r += TFX_PIO2;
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

static double tfx_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    tfx_sincos(x, &s, &c);
    return s;
}

static double tfx_tan(double x) {
    double s = 0.0;
    double c = 1.0;
    tfx_sincos(x, &s, &c);
    if (tfx_abs_d(c) < 1e-15) {
        return s >= 0.0 ? 1e308 : -1e308;
    }
    return s / c;
}

static double tfx_pow2i(int k) {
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

static double tfx_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!tfx_isfinite_d(x)) {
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
        double v = (sum * tfx_pow2i(1023)) * 2.0;
        return tfx_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * tfx_pow2i(k);
}

static double tfx_ln(double x) {
    static const double SQRT_HALF = 0.70710678118654752440;
    static const double SQRT_TWO  = 1.41421356237309504880;
    double m;
    int k = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;

    if (!tfx_isfinite_d(x) || x <= 0.0) {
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
    return 2.0 * sum + (double)k * TFX_LN2;
}

static double tfx_pow_pos(double base, double exponent) {
    if (exponent == 0.0 || base == 1.0) {
        return 1.0;
    }
    if (base <= 0.0) {
        return 0.0;
    }
    return tfx_exp(exponent * tfx_ln(base));
}

static double tfx_tanh(double x) {
    double ax;
    double t;
    if (!tfx_isfinite_d(x)) {
        return x > 0.0 ? 1.0 : -1.0;
    }
    ax = tfx_abs_d(x);
    if (ax < 1.0e-4) {
        double x2 = ax * ax;
        t = ax * (1.0 - x2 * (1.0 / 3.0 - x2 * (2.0 / 15.0 - x2 * (17.0 / 315.0))));
    } else if (ax >= 20.0) {
        t = 1.0;
    } else {
        double em2 = tfx_exp(-2.0 * ax);
        t = (1.0 - em2) / (1.0 + em2);
    }
    return x < 0.0 ? -t : t;
}

static double tfx_lowpass_pole(double cutoff_hz, double sample_rate_hz) {
    return tfx_exp(-TFX_TWO_PI * cutoff_hz / sample_rate_hz);
}

static double tfx_advance_phase(double phase, double rate_hz, double sample_rate_hz) {
    double inc;
    double next;
    if (rate_hz <= 0.0) {
        return phase;
    }
    inc = TFX_TWO_PI * rate_hz / sample_rate_hz;
    next = phase + inc;
    if (next >= TFX_TWO_PI) {
        double q = tfx_floor(next / TFX_TWO_PI);
        next -= q * TFX_TWO_PI;
        if (next >= TFX_TWO_PI) {
            next -= TFX_TWO_PI;
        }
        if (next < 0.0) {
            next += TFX_TWO_PI;
        }
    }
    return next;
}

/* ================================================================== */
/* Checked Arithmetic & Volatile Zero-on-Free (CWE-190/401/415/416)   */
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

const char *daw_tfx_error_str(daw_tfx_error_t err) {
    switch (err) {
        case DAW_TFX_OK:                    return "ok";
        case DAW_TFX_ERR_NON_FINITE_INPUT:  return "non-finite input";
        case DAW_TFX_ERR_OUT_OF_RANGE:      return "parameter out of range";
        case DAW_TFX_ERR_ZERO_DIVISION:     return "division by zero";
        case DAW_TFX_ERR_ZERO_DIMENSION:    return "zero dimension";
        case DAW_TFX_ERR_LIMIT_EXCEEDED:    return "limit exceeded";
        case DAW_TFX_ERR_CHECKED_OVERFLOW:  return "checked arithmetic overflow";
        case DAW_TFX_ERR_SHAPE_MISMATCH:    return "shape or channel mismatch";
        case DAW_TFX_ERR_NON_FINITE_OUTPUT: return "non-finite DSP output";
        case DAW_TFX_ERR_NULL_POINTER:      return "null pointer";
        case DAW_TFX_ERR_ALLOC:             return "allocation failed";
        default:                            return "unknown error";
    }
}

daw_tfx_error_t daw_tfx_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (!tfx_isfinite_d(x)) {
        return DAW_TFX_ERR_NON_FINITE_OUTPUT;
    }
    if (tfx_abs_d(x) < DAW_TFX_SUBNORMAL_THRESHOLD) {
        *out = 0.0;
    } else {
        *out = x;
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_validate_finite(double value) {
    return tfx_isfinite_d(value) ? DAW_TFX_OK : DAW_TFX_ERR_NON_FINITE_INPUT;
}

daw_tfx_error_t daw_tfx_validate_range(double value, double min_val, double max_val) {
    if (!tfx_isfinite_d(value)) {
        return DAW_TFX_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_validate_sample_rate(double sample_rate_hz) {
    if (!tfx_isfinite_d(sample_rate_hz)) {
        return DAW_TFX_ERR_NON_FINITE_INPUT;
    }
    if (sample_rate_hz == 0.0) {
        return DAW_TFX_ERR_ZERO_DIVISION;
    }
    if (sample_rate_hz < DAW_TFX_MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > DAW_TFX_MAX_SAMPLE_RATE_HZ) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_validate_channels(size_t channels) {
    if (channels == 0u) {
        return DAW_TFX_ERR_ZERO_DIMENSION;
    }
    if (channels > DAW_TFX_MAX_CHANNELS) {
        return DAW_TFX_ERR_LIMIT_EXCEEDED;
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_validate_feedback(double feedback) {
    return daw_tfx_validate_range(feedback, -DAW_TFX_MAX_FEEDBACK, DAW_TFX_MAX_FEEDBACK);
}

daw_tfx_error_t daw_tfx_validate_nyquist_freq(double freq_hz, double sample_rate_hz) {
    double min_hz;
    double max_hz;
    if (!tfx_isfinite_d(freq_hz)) {
        return DAW_TFX_ERR_NON_FINITE_INPUT;
    }
    if (freq_hz == 0.0) {
        return DAW_TFX_ERR_ZERO_DIVISION;
    }
    min_hz = tfx_max_d(1.0e-6 * sample_rate_hz, 1.0e-4);
    max_hz = DAW_TFX_NYQUIST_GUARD_RATIO * sample_rate_hz;
    if (freq_hz < min_hz || freq_hz >= max_hz) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_validate_positive_bounded(double value, double min_val, double max_val) {
    if (!tfx_isfinite_d(value)) {
        return DAW_TFX_ERR_NON_FINITE_INPUT;
    }
    if (value == 0.0) {
        return DAW_TFX_ERR_ZERO_DIVISION;
    }
    if (value < min_val || value > max_val) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_seconds_to_samples_checked(double seconds, double sample_rate_hz,
                                                   size_t *out) {
    daw_tfx_error_t err;
    double prod;
    double raw;
    size_t count;
    size_t max_allowed;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = 0u;

    err = daw_tfx_validate_finite(seconds);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (seconds < 0.0) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    prod = seconds * sample_rate_hz;
    if (!tfx_isfinite_d(prod)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    raw = tfx_ceil(prod);
    if (!tfx_isfinite_d(raw) || raw >= 4294967296.0) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    count = (size_t)raw;
    max_allowed = (size_t)tfx_ceil(DAW_TFX_MAX_DELAY_SECONDS * DAW_TFX_MAX_SAMPLE_RATE_HZ);
    if (count > max_allowed) {
        return DAW_TFX_ERR_LIMIT_EXCEEDED;
    }
    *out = count;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tfx_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (!tfx_isfinite_d(x)) {
        return DAW_TFX_ERR_NON_FINITE_INPUT;
    }
    if (tfx_abs_d(x) > (double)FLT_MAX) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!tfx_isfinite_f(f)) {
        return DAW_TFX_ERR_NON_FINITE_OUTPUT;
    }
    if (f == 0.0f || tfx_abs_f(f) < FLT_MIN) {
        f = 0.0f;
    }
    *out = f;
    return DAW_TFX_OK;
}

/* ================================================================== */
/* Internal DSP Primitives: Block Validation, Mixing, Hermite, Ring   */
/* ================================================================== */

static daw_tfx_error_t validate_block_channels(double * const *channels,
                                               size_t num_channels,
                                               size_t expected_channels,
                                               size_t num_frames) {
    size_t c;
    size_t j;
    size_t f;
    size_t frame_bytes = 0u;

    if (channels == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (num_channels != expected_channels) {
        return DAW_TFX_ERR_SHAPE_MISMATCH;
    }
    if (num_frames > DAW_TFX_MAX_BLOCK_FRAMES) {
        return DAW_TFX_ERR_LIMIT_EXCEEDED;
    }
    if (num_frames == 0u) {
        return DAW_TFX_OK;
    }

    if (!checked_mul_size(num_frames, sizeof(double), &frame_bytes)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }

    for (c = 0u; c < num_channels; ++c) {
        if (channels[c] == NULL) {
            return DAW_TFX_ERR_NULL_POINTER;
        }
    }

    /* Reject aliased or overlapping mutable channel buffers before reading. */
    for (c = 0u; c < num_channels; ++c) {
        for (j = c + 1u; j < num_channels; ++j) {
            if (channels[c] == channels[j]) {
                return DAW_TFX_ERR_SHAPE_MISMATCH;
            }
#ifdef UINTPTR_MAX
            {
                uintptr_t a = (uintptr_t)channels[c];
                uintptr_t b = (uintptr_t)channels[j];
                if ((a < b && (b - a) < (uintptr_t)frame_bytes) ||
                    (b < a && (a - b) < (uintptr_t)frame_bytes)) {
                    return DAW_TFX_ERR_SHAPE_MISMATCH;
                }
            }
#endif
        }
    }

    for (c = 0u; c < num_channels; ++c) {
        const double *buf = channels[c];
        for (f = 0u; f < num_frames; ++f) {
            if (!tfx_isfinite_d(buf[f])) {
                return DAW_TFX_ERR_NON_FINITE_INPUT;
            }
        }
    }

    return DAW_TFX_OK;
}

static daw_tfx_error_t convex_mix(double a, double b, double t, double *out) {
    double max_abs;
    double mixed;
    if (!tfx_isfinite_d(a) || !tfx_isfinite_d(b) || !tfx_isfinite_d(t)) {
        return DAW_TFX_ERR_NON_FINITE_OUTPUT;
    }
    if (t <= 0.0) {
        return daw_tfx_flush_denormal(a, out);
    }
    if (t >= 1.0) {
        return daw_tfx_flush_denormal(b, out);
    }
    max_abs = tfx_max_d(tfx_abs_d(a), tfx_abs_d(b));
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
    return daw_tfx_flush_denormal(mixed, out);
}

static daw_tfx_error_t hermite_interp(double ym1, double y0, double y1, double y2,
                                      double t, double *out) {
    double one_m_t;
    double t2;
    double t3;
    double w_m1;
    double w_0;
    double w_1;
    double w_2;
    double max_abs;
    double val;

    if (!tfx_isfinite_d(ym1) || !tfx_isfinite_d(y0) ||
        !tfx_isfinite_d(y1) || !tfx_isfinite_d(y2) || !tfx_isfinite_d(t)) {
        return DAW_TFX_ERR_NON_FINITE_OUTPUT;
    }
    one_m_t = 1.0 - t;
    t2 = t * t;
    t3 = t2 * t;
    w_m1 = -0.5 * t * one_m_t * one_m_t;
    w_0  =  1.0 - 2.5 * t2 + 1.5 * t3;
    w_1  =  0.5 * t + 2.0 * t2 - 1.5 * t3;
    w_2  = -0.5 * t2 * one_m_t;

    max_abs = tfx_max_d(tfx_max_d(tfx_abs_d(ym1), tfx_abs_d(y0)),
                        tfx_max_d(tfx_abs_d(y1), tfx_abs_d(y2)));
    if (max_abs > 1.0e290) {
        double scaled = w_m1 * (ym1 * 0.25) + w_0 * (y0 * 0.25) +
                        w_1 * (y1 * 0.25) + w_2 * (y2 * 0.25);
        double max_scaled = DBL_MAX * 0.25;
        if (scaled >= max_scaled) {
            val = DBL_MAX;
        } else if (scaled <= -max_scaled) {
            val = -DBL_MAX;
        } else {
            val = scaled * 4.0;
        }
    } else {
        val = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2;
    }
    return daw_tfx_flush_denormal(val, out);
}

typedef struct {
    double *buf;
    size_t cap;
    size_t write_idx;
    size_t max_delay_samples;
} ring_delay_t;

typedef struct {
    const ring_delay_t *base;
    double *staged;
    size_t staged_len;
    size_t staged_cap;
} staged_delay_view_t;

static daw_tfx_error_t ring_delay_init(ring_delay_t *r, size_t max_delay_samples) {
    size_t cap = 0u;
    if (!checked_add_size(max_delay_samples, 8u, &cap)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    r->buf = alloc_doubles(cap);
    if (r->buf == NULL) {
        r->cap = 0u;
        r->write_idx = 0u;
        r->max_delay_samples = 0u;
        return DAW_TFX_ERR_ALLOC;
    }
    r->cap = cap;
    r->write_idx = 0u;
    r->max_delay_samples = max_delay_samples;
    return DAW_TFX_OK;
}

static daw_tfx_error_t ring_delay_clone(const ring_delay_t *src, ring_delay_t *dst) {
    size_t bytes = 0u;
    dst->buf = alloc_doubles(src->cap);
    if (dst->buf == NULL) {
        dst->cap = 0u;
        dst->write_idx = 0u;
        dst->max_delay_samples = 0u;
        return DAW_TFX_ERR_ALLOC;
    }
    if (checked_mul_size(src->cap, sizeof(double), &bytes)) {
        memcpy(dst->buf, src->buf, bytes);
    }
    dst->cap = src->cap;
    dst->write_idx = src->write_idx;
    dst->max_delay_samples = src->max_delay_samples;
    return DAW_TFX_OK;
}

static int ring_delay_equals(const ring_delay_t *a, const ring_delay_t *b) {
    size_t i;
    if (a->cap != b->cap || a->write_idx != b->write_idx ||
        a->max_delay_samples != b->max_delay_samples) {
        return 0;
    }
    for (i = 0u; i < a->cap; ++i) {
        if (a->buf[i] != b->buf[i]) {
            return 0;
        }
    }
    return 1;
}

static void ring_delay_destroy(ring_delay_t *r) {
    if (r == NULL) {
        return;
    }
    zero_and_free_doubles(&r->buf, r->cap);
    secure_zero_bytes(r, sizeof(*r));
}

static void ring_delay_reset(ring_delay_t *r) {
    size_t i;
    for (i = 0u; i < r->cap; ++i) {
        r->buf[i] = 0.0;
    }
    r->write_idx = 0u;
}

static void ring_delay_commit_staged(ring_delay_t *r, const double *staged, size_t frames) {
    size_t cap = r->cap;
    size_t i;
    if (frames >= cap) {
        size_t offset = frames - cap;
        size_t bytes = 0u;
        if (checked_mul_size(cap, sizeof(double), &bytes)) {
            memcpy(r->buf, staged + offset, bytes);
        }
        r->write_idx = 0u;
    } else {
        for (i = 0u; i < frames; ++i) {
            r->buf[r->write_idx] = staged[i];
            r->write_idx = (r->write_idx + 1u) % cap;
        }
    }
}

static double ring_delay_active_energy_sq(const ring_delay_t *r, size_t active_len) {
    size_t cap = r->cap;
    size_t len = active_len < cap ? active_len : cap;
    double sum = 0.0;
    size_t back;
    for (back = 1u; back <= len; ++back) {
        size_t idx = (r->write_idx + cap - back) % cap;
        double s = r->buf[idx];
        sum += s * s;
    }
    return sum;
}

static double finalize_energy_sq(double total) {
    if (!tfx_isfinite_d(total)) {
        return DBL_MAX;
    }
    if (total < DAW_TFX_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return total;
}

static double staged_read_int(const staged_delay_view_t *view, size_t k) {
    size_t step = view->staged_len;
    if (k <= step) {
        return view->staged[step - k];
    } else {
        size_t cap = view->base->cap;
        size_t back = k - step;
        size_t idx = (view->base->write_idx + cap - (back % cap)) % cap;
        return view->base->buf[idx];
    }
}

static daw_tfx_error_t staged_read_fractional(const staged_delay_view_t *view,
                                              double delay_samples,
                                              int has_current_input,
                                              double current_input,
                                              double *out) {
    double max_d = (double)view->base->max_delay_samples;
    double d = tfx_clamp_d(delay_samples, 0.0, max_d);
    size_t int_d;
    double frac;
    double ym1;
    double y0;
    double y1;
    double y2;

    if (d < 1.0) {
        y1 = staged_read_int(view, 1u);
        if (has_current_input) {
            return convex_mix(current_input, y1, d, out);
        }
        return daw_tfx_flush_denormal(y1, out);
    }
    if (d < 2.0) {
        y0 = staged_read_int(view, 1u);
        y1 = staged_read_int(view, 2u);
        return convex_mix(y0, y1, d - 1.0, out);
    }
    int_d = (size_t)tfx_floor(d);
    frac = d - (double)int_d;
    if (frac == 0.0) {
        return daw_tfx_flush_denormal(staged_read_int(view, int_d), out);
    }
    ym1 = staged_read_int(view, int_d - 1u);
    y0  = staged_read_int(view, int_d);
    y1  = staged_read_int(view, int_d + 1u);
    y2  = staged_read_int(view, int_d + 2u);
    return hermite_interp(ym1, y0, y1, y2, frac, out);
}

static daw_tfx_error_t staged_push(staged_delay_view_t *view, double sample) {
    double clean = 0.0;
    daw_tfx_error_t err = daw_tfx_flush_denormal(sample, &clean);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (view->staged_len >= view->staged_cap) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    view->staged[view->staged_len++] = clean;
    return DAW_TFX_OK;
}

/* ================================================================== */
/* 1. TapeDelay                                                       */
/* ================================================================== */

struct daw_tape_delay {
    double sample_rate_hz;
    size_t channels;
    daw_tape_delay_config_t config;
    double damping_alpha;
    ring_delay_t *lines;
    double *lp_state;
    double lfo_phase;
};

static int is_valid_delay_mode(daw_delay_mode_t m) {
    return m == DAW_DELAY_STEREO || m == DAW_DELAY_PING_PONG;
}

static daw_tfx_error_t validate_tape_config(double sample_rate_hz,
                                            size_t channels,
                                            const daw_tape_delay_config_t *config,
                                            double *damping_alpha_out,
                                            size_t *needed_samples_out) {
    daw_tfx_error_t err;
    double right_s;
    double damping_hz;
    double max_base_s;
    double total_s;
    size_t needed = 0u;

    if (config == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (!is_valid_delay_mode(config->mode)) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    if (config->mode == DAW_DELAY_PING_PONG && channels < 2u) {
        return DAW_TFX_ERR_SHAPE_MISMATCH;
    }
    err = daw_tfx_validate_range(config->delay_seconds, 0.0, DAW_TFX_MAX_DELAY_SECONDS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (config->has_right_delay_seconds) {
        err = daw_tfx_validate_range(config->right_delay_seconds, 0.0, DAW_TFX_MAX_DELAY_SECONDS);
        if (err != DAW_TFX_OK) {
            return err;
        }
        right_s = config->right_delay_seconds;
    } else {
        right_s = config->delay_seconds;
    }
    err = daw_tfx_validate_feedback(config->feedback);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (config->has_damping_hz) {
        err = daw_tfx_validate_nyquist_freq(config->damping_hz, sample_rate_hz);
        if (err != DAW_TFX_OK) {
            return err;
        }
        damping_hz = config->damping_hz;
    } else {
        damping_hz = tfx_min_d(0.35 * sample_rate_hz, 6000.0);
    }
    err = daw_tfx_validate_range(config->wow_flutter_rate_hz, 0.0, DAW_TFX_MAX_LFO_RATE_HZ);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->wow_flutter_depth_ms, 0.0, DAW_TFX_MAX_MOD_DEPTH_MS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->saturation_drive, 0.0, DAW_TFX_MAX_DRIVE);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->mix, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }

    max_base_s = tfx_max_d(config->delay_seconds, right_s);
    total_s = tfx_min_d(max_base_s + config->wow_flutter_depth_ms * 0.001,
                        DAW_TFX_MAX_DELAY_SECONDS);
    err = daw_tfx_seconds_to_samples_checked(total_s, sample_rate_hz, &needed);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (needed < 2u) {
        needed = 2u;
    }
    *needed_samples_out = needed;
    *damping_alpha_out = tfx_lowpass_pole(damping_hz, sample_rate_hz);
    return DAW_TFX_OK;
}

static daw_tfx_error_t tape_saturate(double x, double drive, double *out) {
    double arg;
    double res;
    if (drive < 1.0e-6) {
        return daw_tfx_flush_denormal(x, out);
    }
    arg = drive * x;
    if (tfx_isfinite_d(arg)) {
        res = tfx_tanh(arg) / drive;
    } else {
        res = (x >= 0.0 ? 1.0 : -1.0) / drive;
    }
    return daw_tfx_flush_denormal(res, out);
}

static void canonicalize_tape_config(const daw_tape_delay_config_t *src,
                                     daw_tape_delay_config_t *dst) {
    memset(dst, 0, sizeof(*dst));
    dst->mode = src->mode;
    dst->delay_seconds = tfx_canon_zero_d(src->delay_seconds);
    dst->has_right_delay_seconds = src->has_right_delay_seconds ? 1 : 0;
    dst->right_delay_seconds = dst->has_right_delay_seconds
                               ? tfx_canon_zero_d(src->right_delay_seconds)
                               : 0.0;
    dst->feedback = tfx_canon_zero_d(src->feedback);
    dst->has_damping_hz = src->has_damping_hz ? 1 : 0;
    dst->damping_hz = dst->has_damping_hz
                      ? tfx_canon_zero_d(src->damping_hz)
                      : 0.0;
    dst->wow_flutter_rate_hz = tfx_canon_zero_d(src->wow_flutter_rate_hz);
    dst->wow_flutter_depth_ms = tfx_canon_zero_d(src->wow_flutter_depth_ms);
    dst->saturation_drive = tfx_canon_zero_d(src->saturation_drive);
    dst->mix = tfx_canon_zero_d(src->mix);
}

static int tape_config_equals(const daw_tape_delay_config_t *a,
                              const daw_tape_delay_config_t *b) {
    int a_has_r = a->has_right_delay_seconds ? 1 : 0;
    int b_has_r = b->has_right_delay_seconds ? 1 : 0;
    int a_has_d = a->has_damping_hz ? 1 : 0;
    int b_has_d = b->has_damping_hz ? 1 : 0;
    return a->mode == b->mode &&
           a->delay_seconds == b->delay_seconds &&
           a_has_r == b_has_r &&
           (!a_has_r || a->right_delay_seconds == b->right_delay_seconds) &&
           a->feedback == b->feedback &&
           a_has_d == b_has_d &&
           (!a_has_d || a->damping_hz == b->damping_hz) &&
           a->wow_flutter_rate_hz == b->wow_flutter_rate_hz &&
           a->wow_flutter_depth_ms == b->wow_flutter_depth_ms &&
           a->saturation_drive == b->saturation_drive &&
           a->mix == b->mix;
}

daw_tape_delay_config_t daw_tape_delay_default_config(void) {
    daw_tape_delay_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.mode = DAW_DELAY_STEREO;
    cfg.delay_seconds = 0.25;
    cfg.has_right_delay_seconds = 0;
    cfg.right_delay_seconds = 0.0;
    cfg.feedback = 0.4;
    cfg.has_damping_hz = 0;
    cfg.damping_hz = 0.0;
    cfg.wow_flutter_rate_hz = 0.5;
    cfg.wow_flutter_depth_ms = 0.5;
    cfg.saturation_drive = 1.0;
    cfg.mix = 0.35;
    return cfg;
}

static daw_tfx_error_t tape_delay_alloc_with_cap(double sr, size_t ch, size_t cap_samples,
                                                 const daw_tape_delay_config_t *config,
                                                 double damping_alpha,
                                                 daw_tape_delay_t **out) {
    daw_tape_delay_t *p = (daw_tape_delay_t *)calloc(1u, sizeof(daw_tape_delay_t));
    size_t i;
    daw_tfx_error_t err;

    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = sr;
    p->channels = ch;
    canonicalize_tape_config(config, &p->config);
    p->damping_alpha = damping_alpha;
    p->lfo_phase = 0.0;

    p->lines = (ring_delay_t *)calloc(ch, sizeof(ring_delay_t));
    p->lp_state = alloc_doubles(ch);
    if (p->lines == NULL || p->lp_state == NULL) {
        daw_tape_delay_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    for (i = 0u; i < ch; ++i) {
        err = ring_delay_init(&p->lines[i], cap_samples);
        if (err != DAW_TFX_OK) {
            daw_tape_delay_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tape_delay_create(double sample_rate_hz, size_t channels,
                                      const daw_tape_delay_config_t *config,
                                      daw_tape_delay_t **out) {
    daw_tfx_error_t err;
    double damping_alpha = 0.0;
    size_t needed_samples = 0u;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_channels(channels);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = validate_tape_config(sample_rate_hz, channels, config,
                               &damping_alpha, &needed_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }
    return tape_delay_alloc_with_cap(sample_rate_hz, channels, needed_samples,
                                     config, damping_alpha, out);
}

daw_tfx_error_t daw_tape_delay_create_with_max_delay(double sample_rate_hz, size_t channels,
                                                     double max_delay_seconds,
                                                     const daw_tape_delay_config_t *config,
                                                     daw_tape_delay_t **out) {
    daw_tfx_error_t err;
    double damping_alpha = 0.0;
    size_t needed_samples = 0u;
    size_t cap_samples = 0u;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_channels(channels);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(max_delay_seconds, 0.0, DAW_TFX_MAX_DELAY_SECONDS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = validate_tape_config(sample_rate_hz, channels, config,
                               &damping_alpha, &needed_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_seconds_to_samples_checked(max_delay_seconds, sample_rate_hz, &cap_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (needed_samples > cap_samples) {
        cap_samples = needed_samples;
    }
    return tape_delay_alloc_with_cap(sample_rate_hz, channels, cap_samples,
                                     config, damping_alpha, out);
}

daw_tfx_error_t daw_tape_delay_clone(const daw_tape_delay_t *src, daw_tape_delay_t **out) {
    daw_tape_delay_t *p;
    size_t i;
    size_t lp_bytes = 0u;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }

    p = (daw_tape_delay_t *)calloc(1u, sizeof(daw_tape_delay_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = src->sample_rate_hz;
    p->channels = src->channels;
    canonicalize_tape_config(&src->config, &p->config);
    p->damping_alpha = src->damping_alpha;
    p->lfo_phase = src->lfo_phase;

    p->lines = (ring_delay_t *)calloc(src->channels, sizeof(ring_delay_t));
    p->lp_state = alloc_doubles(src->channels);
    if (p->lines == NULL || p->lp_state == NULL) {
        daw_tape_delay_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    if (checked_mul_size(src->channels, sizeof(double), &lp_bytes)) {
        memcpy(p->lp_state, src->lp_state, lp_bytes);
    }
    for (i = 0u; i < src->channels; ++i) {
        daw_tfx_error_t err = ring_delay_clone(&src->lines[i], &p->lines[i]);
        if (err != DAW_TFX_OK) {
            daw_tape_delay_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

int daw_tape_delay_equals(const daw_tape_delay_t *a, const daw_tape_delay_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz || a->channels != b->channels ||
        a->damping_alpha != b->damping_alpha || a->lfo_phase != b->lfo_phase ||
        !tape_config_equals(&a->config, &b->config)) {
        return 0;
    }
    for (i = 0u; i < a->channels; ++i) {
        if (a->lp_state[i] != b->lp_state[i] ||
            !ring_delay_equals(&a->lines[i], &b->lines[i])) {
            return 0;
        }
    }
    return 1;
}

void daw_tape_delay_destroy(daw_tape_delay_t **proc) {
    daw_tape_delay_t *p;
    size_t i;
    size_t lines_bytes = 0u;

    if (proc == NULL || *proc == NULL) {
        return;
    }
    p = *proc;
    if (p->lines != NULL) {
        for (i = 0u; i < p->channels; ++i) {
            ring_delay_destroy(&p->lines[i]);
        }
        if (checked_mul_size(p->channels, sizeof(ring_delay_t), &lines_bytes)) {
            secure_zero_bytes(p->lines, lines_bytes);
        }
        free(p->lines);
        p->lines = NULL;
    }
    zero_and_free_doubles(&p->lp_state, p->channels);
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *proc = NULL;
}

daw_tfx_error_t daw_tape_delay_set_config(daw_tape_delay_t *proc,
                                          const daw_tape_delay_config_t *config) {
    daw_tfx_error_t err;
    double damping_alpha = 0.0;
    size_t needed_samples = 0u;

    if (proc == NULL || config == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = validate_tape_config(proc->sample_rate_hz, proc->channels, config,
                               &damping_alpha, &needed_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }

    if (needed_samples > proc->lines[0].max_delay_samples) {
        ring_delay_t *new_lines = (ring_delay_t *)calloc(proc->channels, sizeof(ring_delay_t));
        size_t c;
        if (new_lines == NULL) {
            return DAW_TFX_ERR_ALLOC;
        }
        for (c = 0u; c < proc->channels; ++c) {
            size_t keep;
            size_t back;
            err = ring_delay_init(&new_lines[c], needed_samples);
            if (err != DAW_TFX_OK) {
                size_t k;
                for (k = 0u; k < c; ++k) {
                    ring_delay_destroy(&new_lines[k]);
                }
                free(new_lines);
                return err;
            }
            keep = proc->lines[c].cap < new_lines[c].cap ? proc->lines[c].cap : new_lines[c].cap;
            for (back = 1u; back <= keep; ++back) {
                size_t src_idx = (proc->lines[c].write_idx + proc->lines[c].cap - back) %
                                 proc->lines[c].cap;
                size_t dst_idx = (new_lines[c].cap - back) % new_lines[c].cap;
                new_lines[c].buf[dst_idx] = proc->lines[c].buf[src_idx];
            }
        }
        for (c = 0u; c < proc->channels; ++c) {
            ring_delay_destroy(&proc->lines[c]);
        }
        free(proc->lines);
        proc->lines = new_lines;
    }

    canonicalize_tape_config(config, &proc->config);
    proc->damping_alpha = damping_alpha;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_tape_delay_reset(daw_tape_delay_t *proc) {
    size_t i;
    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < proc->channels; ++i) {
        ring_delay_reset(&proc->lines[i]);
        proc->lp_state[i] = 0.0;
    }
    proc->lfo_phase = 0.0;
    return DAW_TFX_OK;
}

double daw_tape_delay_sample_rate_hz(const daw_tape_delay_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t daw_tape_delay_channels(const daw_tape_delay_t *proc) {
    return proc != NULL ? proc->channels : 0u;
}

daw_tfx_error_t daw_tape_delay_get_config(const daw_tape_delay_t *proc,
                                          daw_tape_delay_config_t *out) {
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = proc->config;
    return DAW_TFX_OK;
}

double daw_tape_delay_total_energy_sq(const daw_tape_delay_t *proc) {
    double max_d;
    double base_left_s;
    double base_right_s;
    double mod_samples;
    double a;
    double lp_weight;
    double total = 0.0;
    size_t c;

    if (proc == NULL || proc->channels == 0u) {
        return 0.0;
    }
    max_d = (double)proc->lines[0].max_delay_samples;
    base_left_s = proc->config.delay_seconds;
    base_right_s = proc->config.has_right_delay_seconds ? proc->config.right_delay_seconds
                                                        : base_left_s;
    mod_samples = proc->config.wow_flutter_depth_ms * 0.001 * proc->sample_rate_hz;
    a = proc->damping_alpha;
    lp_weight = (a < 1.0) ? (a / (1.0 - a)) : 0.0;

    for (c = 0u; c < proc->channels; ++c) {
        double base_s = (c % 2u == 0u) ? base_left_s : base_right_s;
        double d_c = tfx_clamp_d(base_s * proc->sample_rate_hz + mod_samples, 1.0, max_d);
        size_t active_window_c;
        double lp;

        if (proc->config.wow_flutter_depth_ms == 0.0 && (d_c - tfx_floor(d_c)) == 0.0) {
            active_window_c = (size_t)d_c;
        } else if (d_c < 2.0) {
            active_window_c = 2u;
        } else {
            active_window_c = (size_t)tfx_floor(d_c) + 2u;
        }
        if (active_window_c > proc->lines[c].cap) {
            active_window_c = proc->lines[c].cap;
        }
        total += ring_delay_active_energy_sq(&proc->lines[c], active_window_c);
        lp = proc->lp_state[c];
        if (lp_weight > 0.0 && lp != 0.0) {
            total += lp_weight * (lp * lp);
        }
    }
    return finalize_energy_sq(total);
}

daw_tfx_error_t daw_tape_delay_process_block(daw_tape_delay_t *proc,
                                             double * const *channels,
                                             size_t num_channels,
                                             size_t num_frames) {
    daw_tfx_error_t err;
    size_t ch;
    size_t total_samples = 0u;
    double *staged_writes = NULL;
    double *staged_out = NULL;
    staged_delay_view_t views[DAW_TFX_MAX_CHANNELS];
    double next_lp[DAW_TFX_MAX_CHANNELS];
    double phase;
    double max_d;
    double base_left_s;
    double base_right_s;
    double depth_samples;
    double a;
    double one_minus_a;
    double drive;
    double fb;
    double mix;
    size_t f;
    size_t c;

    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = validate_block_channels(channels, num_channels, proc->channels, num_frames);
    if (err != DAW_TFX_OK || num_frames == 0u) {
        return err;
    }

    ch = proc->channels;
    if (!checked_mul_size(ch, num_frames, &total_samples)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    staged_writes = alloc_doubles(total_samples);
    staged_out = alloc_doubles(total_samples);
    if (staged_writes == NULL || staged_out == NULL) {
        zero_and_free_doubles(&staged_writes, total_samples);
        zero_and_free_doubles(&staged_out, total_samples);
        return DAW_TFX_ERR_ALLOC;
    }

    for (c = 0u; c < ch; ++c) {
        views[c].base = &proc->lines[c];
        views[c].staged = staged_writes + c * num_frames;
        views[c].staged_len = 0u;
        views[c].staged_cap = num_frames;
        next_lp[c] = proc->lp_state[c];
    }

    phase = proc->lfo_phase;
    max_d = (double)proc->lines[0].max_delay_samples;
    base_left_s = proc->config.delay_seconds;
    base_right_s = proc->config.has_right_delay_seconds ? proc->config.right_delay_seconds
                                                        : base_left_s;
    depth_samples = proc->config.wow_flutter_depth_ms * 0.001 * proc->sample_rate_hz;
    a = proc->damping_alpha;
    one_minus_a = 1.0 - a;
    drive = proc->config.saturation_drive;
    fb = proc->config.feedback;
    mix = proc->config.mix;

    for (f = 0u; f < num_frames; ++f) {
        double lfo_u = 0.5 * (1.0 + tfx_sin(phase));
        double mod_samples = depth_samples * lfo_u;
        double wet_taps[DAW_TFX_MAX_CHANNELS];
        double fb_taps[DAW_TFX_MAX_CHANNELS];

        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            double base_s = (c % 2u == 0u) ? base_left_s : base_right_s;
            double d = tfx_clamp_d(base_s * proc->sample_rate_hz + mod_samples, 0.0, max_d);
            double wet = 0.0;
            double fb_tap = 0.0;

            err = staged_read_fractional(&views[c], d, 1, dry, &wet);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            if (d < 1.0) {
                err = staged_read_fractional(&views[c], 1.0, 0, 0.0, &fb_tap);
                if (err != DAW_TFX_OK) {
                    goto cleanup;
                }
            } else {
                fb_tap = wet;
            }
            wet_taps[c] = wet;
            fb_taps[c] = fb_tap;
        }

        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            size_t src_c = (proc->config.mode == DAW_DELAY_PING_PONG) ? ((c + 1u) % ch) : c;
            double raw_fb = fb_taps[src_c];
            double lp = 0.0;
            double shaped = 0.0;
            double write_sample = 0.0;
            double out_sample = 0.0;

            err = daw_tfx_flush_denormal(one_minus_a * raw_fb + a * next_lp[c], &lp);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            next_lp[c] = lp;

            err = tape_saturate(lp, drive, &shaped);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = daw_tfx_flush_denormal(dry + fb * shaped, &write_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = staged_push(&views[c], write_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = convex_mix(dry, wet_taps[c], mix, &out_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            staged_out[c * num_frames + f] = out_sample;
        }

        phase = tfx_advance_phase(phase, proc->config.wow_flutter_rate_hz, proc->sample_rate_hz);
    }

    for (c = 0u; c < ch; ++c) {
        size_t bytes = 0u;
        ring_delay_commit_staged(&proc->lines[c], views[c].staged, num_frames);
        if (checked_mul_size(num_frames, sizeof(double), &bytes)) {
            memcpy(channels[c], staged_out + c * num_frames, bytes);
        }
        proc->lp_state[c] = next_lp[c];
    }
    proc->lfo_phase = phase;
    err = DAW_TFX_OK;

cleanup:
    zero_and_free_doubles(&staged_writes, total_samples);
    zero_and_free_doubles(&staged_out, total_samples);
    return err;
}

/* ================================================================== */
/* 2. Multi-Voice Chorus                                              */
/* ================================================================== */

struct daw_chorus {
    double sample_rate_hz;
    size_t channels;
    daw_chorus_config_t config;
    ring_delay_t *lines;
    double lfo_phase;
};

static daw_tfx_error_t validate_chorus_config(double sample_rate_hz,
                                              const daw_chorus_config_t *config,
                                              size_t *max_delay_samples_out) {
    daw_tfx_error_t err;
    double total_s;
    size_t max_samples = 0u;

    if (config == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (config->voices == 0u) {
        return DAW_TFX_ERR_ZERO_DIMENSION;
    }
    if (config->voices > DAW_TFX_MAX_VOICES) {
        return DAW_TFX_ERR_LIMIT_EXCEEDED;
    }
    err = daw_tfx_validate_range(config->rate_hz, 0.0, DAW_TFX_MAX_LFO_RATE_HZ);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->base_delay_ms, 0.0, DAW_TFX_MAX_CHORUS_BASE_DELAY_MS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->depth_ms, 0.0, DAW_TFX_MAX_MOD_DEPTH_MS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->phase_spread, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_feedback(config->feedback);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->mix, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }

    total_s = (config->base_delay_ms + config->depth_ms) * 0.001;
    err = daw_tfx_seconds_to_samples_checked(total_s, sample_rate_hz, &max_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (max_samples < 2u) {
        max_samples = 2u;
    }
    *max_delay_samples_out = max_samples;
    return DAW_TFX_OK;
}

static daw_tfx_error_t average_taps(const double *taps, size_t count, double inv_count,
                                    double max_abs, double *out) {
    double acc = 0.0;
    size_t v;
    if (max_abs > 1.0e290) {
        for (v = 0u; v < count; ++v) {
            acc += taps[v] * inv_count;
        }
    } else {
        for (v = 0u; v < count; ++v) {
            acc += taps[v];
        }
        acc *= inv_count;
    }
    return daw_tfx_flush_denormal(acc, out);
}

static void canonicalize_chorus_config(const daw_chorus_config_t *src,
                                       daw_chorus_config_t *dst) {
    memset(dst, 0, sizeof(*dst));
    dst->voices = src->voices;
    dst->rate_hz = tfx_canon_zero_d(src->rate_hz);
    dst->base_delay_ms = tfx_canon_zero_d(src->base_delay_ms);
    dst->depth_ms = tfx_canon_zero_d(src->depth_ms);
    dst->phase_spread = tfx_canon_zero_d(src->phase_spread);
    dst->feedback = tfx_canon_zero_d(src->feedback);
    dst->mix = tfx_canon_zero_d(src->mix);
}

static int chorus_config_equals(const daw_chorus_config_t *a,
                                const daw_chorus_config_t *b) {
    return a->voices == b->voices &&
           a->rate_hz == b->rate_hz &&
           a->base_delay_ms == b->base_delay_ms &&
           a->depth_ms == b->depth_ms &&
           a->phase_spread == b->phase_spread &&
           a->feedback == b->feedback &&
           a->mix == b->mix;
}

daw_chorus_config_t daw_chorus_default_config(void) {
    daw_chorus_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.voices = 4u;
    cfg.rate_hz = 0.8;
    cfg.base_delay_ms = 7.0;
    cfg.depth_ms = 3.5;
    cfg.phase_spread = 1.0;
    cfg.feedback = 0.0;
    cfg.mix = 0.5;
    return cfg;
}

daw_tfx_error_t daw_chorus_create(double sample_rate_hz, size_t channels,
                                  const daw_chorus_config_t *config,
                                  daw_chorus_t **out) {
    daw_tfx_error_t err;
    size_t max_delay_samples = 0u;
    daw_chorus_t *p;
    size_t i;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_channels(channels);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = validate_chorus_config(sample_rate_hz, config, &max_delay_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }

    p = (daw_chorus_t *)calloc(1u, sizeof(daw_chorus_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = sample_rate_hz;
    p->channels = channels;
    canonicalize_chorus_config(config, &p->config);
    p->lfo_phase = 0.0;
    p->lines = (ring_delay_t *)calloc(channels, sizeof(ring_delay_t));
    if (p->lines == NULL) {
        daw_chorus_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    for (i = 0u; i < channels; ++i) {
        err = ring_delay_init(&p->lines[i], max_delay_samples);
        if (err != DAW_TFX_OK) {
            daw_chorus_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_chorus_clone(const daw_chorus_t *src, daw_chorus_t **out) {
    daw_chorus_t *p;
    size_t i;
    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    p = (daw_chorus_t *)calloc(1u, sizeof(daw_chorus_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = src->sample_rate_hz;
    p->channels = src->channels;
    canonicalize_chorus_config(&src->config, &p->config);
    p->lfo_phase = src->lfo_phase;
    p->lines = (ring_delay_t *)calloc(src->channels, sizeof(ring_delay_t));
    if (p->lines == NULL) {
        daw_chorus_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    for (i = 0u; i < src->channels; ++i) {
        daw_tfx_error_t err = ring_delay_clone(&src->lines[i], &p->lines[i]);
        if (err != DAW_TFX_OK) {
            daw_chorus_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

int daw_chorus_equals(const daw_chorus_t *a, const daw_chorus_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz || a->channels != b->channels ||
        a->lfo_phase != b->lfo_phase ||
        !chorus_config_equals(&a->config, &b->config)) {
        return 0;
    }
    for (i = 0u; i < a->channels; ++i) {
        if (!ring_delay_equals(&a->lines[i], &b->lines[i])) {
            return 0;
        }
    }
    return 1;
}

void daw_chorus_destroy(daw_chorus_t **proc) {
    daw_chorus_t *p;
    size_t i;
    size_t bytes = 0u;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    p = *proc;
    if (p->lines != NULL) {
        for (i = 0u; i < p->channels; ++i) {
            ring_delay_destroy(&p->lines[i]);
        }
        if (checked_mul_size(p->channels, sizeof(ring_delay_t), &bytes)) {
            secure_zero_bytes(p->lines, bytes);
        }
        free(p->lines);
        p->lines = NULL;
    }
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *proc = NULL;
}

daw_tfx_error_t daw_chorus_reset(daw_chorus_t *proc) {
    size_t i;
    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < proc->channels; ++i) {
        ring_delay_reset(&proc->lines[i]);
    }
    proc->lfo_phase = 0.0;
    return DAW_TFX_OK;
}

double daw_chorus_sample_rate_hz(const daw_chorus_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t daw_chorus_channels(const daw_chorus_t *proc) {
    return proc != NULL ? proc->channels : 0u;
}

daw_tfx_error_t daw_chorus_get_config(const daw_chorus_t *proc, daw_chorus_config_t *out) {
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = proc->config;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_chorus_process_block(daw_chorus_t *proc,
                                         double * const *channels,
                                         size_t num_channels,
                                         size_t num_frames) {
    daw_tfx_error_t err;
    size_t ch;
    size_t total_samples = 0u;
    double *staged_writes = NULL;
    double *staged_out = NULL;
    staged_delay_view_t views[DAW_TFX_MAX_CHANNELS];
    double phase;
    size_t voices;
    double inv_voices;
    double base_samples;
    double depth_samples;
    double max_d;
    double spread_rad;
    double fb;
    double mix;
    size_t f;
    size_t c;

    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = validate_block_channels(channels, num_channels, proc->channels, num_frames);
    if (err != DAW_TFX_OK || num_frames == 0u) {
        return err;
    }

    ch = proc->channels;
    if (!checked_mul_size(ch, num_frames, &total_samples)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    staged_writes = alloc_doubles(total_samples);
    staged_out = alloc_doubles(total_samples);
    if (staged_writes == NULL || staged_out == NULL) {
        zero_and_free_doubles(&staged_writes, total_samples);
        zero_and_free_doubles(&staged_out, total_samples);
        return DAW_TFX_ERR_ALLOC;
    }

    for (c = 0u; c < ch; ++c) {
        views[c].base = &proc->lines[c];
        views[c].staged = staged_writes + c * num_frames;
        views[c].staged_len = 0u;
        views[c].staged_cap = num_frames;
    }

    phase = proc->lfo_phase;
    voices = proc->config.voices;
    inv_voices = 1.0 / (double)voices;
    base_samples = proc->config.base_delay_ms * 0.001 * proc->sample_rate_hz;
    depth_samples = proc->config.depth_ms * 0.001 * proc->sample_rate_hz;
    max_d = (double)proc->lines[0].max_delay_samples;
    spread_rad = proc->config.phase_spread * TFX_TWO_PI;
    fb = proc->config.feedback;
    mix = proc->config.mix;

    for (f = 0u; f < num_frames; ++f) {
        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            double ch_offset = (ch > 1u) ? ((double)c * 0.5 / (double)ch) : 0.0;
            double taps[DAW_TFX_MAX_VOICES];
            double fb_taps[DAW_TFX_MAX_VOICES];
            double max_abs = 0.0;
            double max_fb_abs = 0.0;
            double wet = 0.0;
            double fb_avg = 0.0;
            double write_sample = 0.0;
            double out_sample = 0.0;
            size_t v;

            for (v = 0u; v < voices; ++v) {
                double voice_phase = phase + spread_rad * (((double)v * inv_voices) + ch_offset);
                double lfo_u = 0.5 * (1.0 + tfx_sin(voice_phase));
                double d = tfx_clamp_d(base_samples + depth_samples * lfo_u, 0.0, max_d);
                double tap = 0.0;
                double fb_tap = 0.0;

                err = staged_read_fractional(&views[c], d, 1, dry, &tap);
                if (err != DAW_TFX_OK) {
                    goto cleanup;
                }
                if (d < 1.0) {
                    err = staged_read_fractional(&views[c], 1.0, 0, 0.0, &fb_tap);
                    if (err != DAW_TFX_OK) {
                        goto cleanup;
                    }
                } else {
                    fb_tap = tap;
                }
                taps[v] = tap;
                fb_taps[v] = fb_tap;
                max_abs = tfx_max_d(max_abs, tfx_abs_d(tap));
                max_fb_abs = tfx_max_d(max_fb_abs, tfx_abs_d(fb_tap));
            }

            err = average_taps(taps, voices, inv_voices, max_abs, &wet);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = average_taps(fb_taps, voices, inv_voices, max_fb_abs, &fb_avg);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = daw_tfx_flush_denormal(dry + fb * fb_avg, &write_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = staged_push(&views[c], write_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = convex_mix(dry, wet, mix, &out_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            staged_out[c * num_frames + f] = out_sample;
        }
        phase = tfx_advance_phase(phase, proc->config.rate_hz, proc->sample_rate_hz);
    }

    for (c = 0u; c < ch; ++c) {
        size_t bytes = 0u;
        ring_delay_commit_staged(&proc->lines[c], views[c].staged, num_frames);
        if (checked_mul_size(num_frames, sizeof(double), &bytes)) {
            memcpy(channels[c], staged_out + c * num_frames, bytes);
        }
    }
    proc->lfo_phase = phase;
    err = DAW_TFX_OK;

cleanup:
    zero_and_free_doubles(&staged_writes, total_samples);
    zero_and_free_doubles(&staged_out, total_samples);
    return err;
}

/* ================================================================== */
/* 3. Through-Zero Flanger                                            */
/* ================================================================== */

struct daw_flanger {
    double sample_rate_hz;
    size_t channels;
    daw_flanger_config_t config;
    ring_delay_t *ref_lines;
    ring_delay_t *mod_lines;
    double lfo_phase;
};

static double flanger_channel_phase(const daw_flanger_t *proc, double base_phase, size_t ch) {
    if (proc->channels > 1u) {
        return base_phase + proc->config.phase_spread * TFX_TWO_PI *
               (double)ch / (double)proc->channels;
    }
    return base_phase;
}

static daw_tfx_error_t validate_flanger_config(double sample_rate_hz,
                                               const daw_flanger_config_t *config,
                                               size_t *max_delay_samples_out) {
    daw_tfx_error_t err;
    double total_s;
    size_t max_samples = 0u;

    if (config == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = daw_tfx_validate_range(config->center_delay_ms, 0.0, DAW_TFX_MAX_FLANGER_DELAY_MS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->depth_ms, 0.0, config->center_delay_ms);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->rate_hz, 0.0, DAW_TFX_MAX_LFO_RATE_HZ);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_feedback(config->feedback);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->phase_spread, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->mix, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }

    total_s = (config->center_delay_ms + config->depth_ms) * 0.001;
    err = daw_tfx_seconds_to_samples_checked(total_s, sample_rate_hz, &max_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (max_samples < 2u) {
        max_samples = 2u;
    }
    *max_delay_samples_out = max_samples;
    return DAW_TFX_OK;
}

static void canonicalize_flanger_config(const daw_flanger_config_t *src,
                                        daw_flanger_config_t *dst) {
    memset(dst, 0, sizeof(*dst));
    dst->center_delay_ms = tfx_canon_zero_d(src->center_delay_ms);
    dst->depth_ms = tfx_canon_zero_d(src->depth_ms);
    dst->rate_hz = tfx_canon_zero_d(src->rate_hz);
    dst->feedback = tfx_canon_zero_d(src->feedback);
    dst->phase_spread = tfx_canon_zero_d(src->phase_spread);
    dst->invert = src->invert ? 1 : 0;
    dst->mix = tfx_canon_zero_d(src->mix);
}

static int flanger_config_equals(const daw_flanger_config_t *a,
                                 const daw_flanger_config_t *b) {
    int a_inv = a->invert ? 1 : 0;
    int b_inv = b->invert ? 1 : 0;
    return a->center_delay_ms == b->center_delay_ms &&
           a->depth_ms == b->depth_ms &&
           a->rate_hz == b->rate_hz &&
           a->feedback == b->feedback &&
           a->phase_spread == b->phase_spread &&
           a_inv == b_inv &&
           a->mix == b->mix;
}

daw_flanger_config_t daw_flanger_default_config(void) {
    daw_flanger_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.center_delay_ms = 3.0;
    cfg.depth_ms = 2.5;
    cfg.rate_hz = 0.35;
    cfg.feedback = 0.25;
    cfg.phase_spread = 0.25;
    cfg.invert = 1;
    cfg.mix = 0.7;
    return cfg;
}

daw_tfx_error_t daw_flanger_create(double sample_rate_hz, size_t channels,
                                   const daw_flanger_config_t *config,
                                   daw_flanger_t **out) {
    daw_tfx_error_t err;
    size_t max_delay_samples = 0u;
    daw_flanger_t *p;
    size_t i;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_channels(channels);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = validate_flanger_config(sample_rate_hz, config, &max_delay_samples);
    if (err != DAW_TFX_OK) {
        return err;
    }

    p = (daw_flanger_t *)calloc(1u, sizeof(daw_flanger_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = sample_rate_hz;
    p->channels = channels;
    canonicalize_flanger_config(config, &p->config);
    p->lfo_phase = 0.0;
    p->ref_lines = (ring_delay_t *)calloc(channels, sizeof(ring_delay_t));
    p->mod_lines = (ring_delay_t *)calloc(channels, sizeof(ring_delay_t));
    if (p->ref_lines == NULL || p->mod_lines == NULL) {
        daw_flanger_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    for (i = 0u; i < channels; ++i) {
        err = ring_delay_init(&p->ref_lines[i], max_delay_samples);
        if (err != DAW_TFX_OK) {
            daw_flanger_destroy(&p);
            return err;
        }
        err = ring_delay_init(&p->mod_lines[i], max_delay_samples);
        if (err != DAW_TFX_OK) {
            daw_flanger_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_flanger_clone(const daw_flanger_t *src, daw_flanger_t **out) {
    daw_flanger_t *p;
    size_t i;
    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    p = (daw_flanger_t *)calloc(1u, sizeof(daw_flanger_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = src->sample_rate_hz;
    p->channels = src->channels;
    canonicalize_flanger_config(&src->config, &p->config);
    p->lfo_phase = src->lfo_phase;
    p->ref_lines = (ring_delay_t *)calloc(src->channels, sizeof(ring_delay_t));
    p->mod_lines = (ring_delay_t *)calloc(src->channels, sizeof(ring_delay_t));
    if (p->ref_lines == NULL || p->mod_lines == NULL) {
        daw_flanger_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    for (i = 0u; i < src->channels; ++i) {
        daw_tfx_error_t err = ring_delay_clone(&src->ref_lines[i], &p->ref_lines[i]);
        if (err != DAW_TFX_OK) {
            daw_flanger_destroy(&p);
            return err;
        }
        err = ring_delay_clone(&src->mod_lines[i], &p->mod_lines[i]);
        if (err != DAW_TFX_OK) {
            daw_flanger_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

int daw_flanger_equals(const daw_flanger_t *a, const daw_flanger_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz || a->channels != b->channels ||
        a->lfo_phase != b->lfo_phase ||
        !flanger_config_equals(&a->config, &b->config)) {
        return 0;
    }
    for (i = 0u; i < a->channels; ++i) {
        if (!ring_delay_equals(&a->ref_lines[i], &b->ref_lines[i]) ||
            !ring_delay_equals(&a->mod_lines[i], &b->mod_lines[i])) {
            return 0;
        }
    }
    return 1;
}

void daw_flanger_destroy(daw_flanger_t **proc) {
    daw_flanger_t *p;
    size_t i;
    size_t bytes = 0u;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    p = *proc;
    if (p->ref_lines != NULL) {
        for (i = 0u; i < p->channels; ++i) {
            ring_delay_destroy(&p->ref_lines[i]);
        }
        if (checked_mul_size(p->channels, sizeof(ring_delay_t), &bytes)) {
            secure_zero_bytes(p->ref_lines, bytes);
        }
        free(p->ref_lines);
        p->ref_lines = NULL;
    }
    if (p->mod_lines != NULL) {
        for (i = 0u; i < p->channels; ++i) {
            ring_delay_destroy(&p->mod_lines[i]);
        }
        if (checked_mul_size(p->channels, sizeof(ring_delay_t), &bytes)) {
            secure_zero_bytes(p->mod_lines, bytes);
        }
        free(p->mod_lines);
        p->mod_lines = NULL;
    }
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *proc = NULL;
}

daw_tfx_error_t daw_flanger_reset(daw_flanger_t *proc) {
    size_t i;
    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < proc->channels; ++i) {
        ring_delay_reset(&proc->ref_lines[i]);
        ring_delay_reset(&proc->mod_lines[i]);
    }
    proc->lfo_phase = 0.0;
    return DAW_TFX_OK;
}

double daw_flanger_sample_rate_hz(const daw_flanger_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t daw_flanger_channels(const daw_flanger_t *proc) {
    return proc != NULL ? proc->channels : 0u;
}

daw_tfx_error_t daw_flanger_get_config(const daw_flanger_t *proc, daw_flanger_config_t *out) {
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = proc->config;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_flanger_current_relative_delay_samples(const daw_flanger_t *proc,
                                                           size_t channel,
                                                           double *out) {
    double ch_phase;
    double depth_samples;
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (channel >= proc->channels) {
        return DAW_TFX_ERR_SHAPE_MISMATCH;
    }
    ch_phase = flanger_channel_phase(proc, proc->lfo_phase, channel);
    depth_samples = proc->config.depth_ms * 0.001 * proc->sample_rate_hz;
    return daw_tfx_flush_denormal(depth_samples * tfx_sin(ch_phase), out);
}

daw_tfx_error_t daw_flanger_process_block(daw_flanger_t *proc,
                                          double * const *channels,
                                          size_t num_channels,
                                          size_t num_frames) {
    daw_tfx_error_t err;
    size_t ch;
    size_t total_samples = 0u;
    double *staged_ref = NULL;
    double *staged_mod = NULL;
    double *staged_out = NULL;
    staged_delay_view_t ref_views[DAW_TFX_MAX_CHANNELS];
    staged_delay_view_t mod_views[DAW_TFX_MAX_CHANNELS];
    double phase;
    double d_ref;
    double depth_samples;
    double max_d;
    double fb;
    double mix;
    double sign;
    size_t f;
    size_t c;

    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = validate_block_channels(channels, num_channels, proc->channels, num_frames);
    if (err != DAW_TFX_OK || num_frames == 0u) {
        return err;
    }

    ch = proc->channels;
    if (!checked_mul_size(ch, num_frames, &total_samples)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    staged_ref = alloc_doubles(total_samples);
    staged_mod = alloc_doubles(total_samples);
    staged_out = alloc_doubles(total_samples);
    if (staged_ref == NULL || staged_mod == NULL || staged_out == NULL) {
        zero_and_free_doubles(&staged_ref, total_samples);
        zero_and_free_doubles(&staged_mod, total_samples);
        zero_and_free_doubles(&staged_out, total_samples);
        return DAW_TFX_ERR_ALLOC;
    }

    for (c = 0u; c < ch; ++c) {
        ref_views[c].base = &proc->ref_lines[c];
        ref_views[c].staged = staged_ref + c * num_frames;
        ref_views[c].staged_len = 0u;
        ref_views[c].staged_cap = num_frames;

        mod_views[c].base = &proc->mod_lines[c];
        mod_views[c].staged = staged_mod + c * num_frames;
        mod_views[c].staged_len = 0u;
        mod_views[c].staged_cap = num_frames;
    }

    phase = proc->lfo_phase;
    d_ref = proc->config.center_delay_ms * 0.001 * proc->sample_rate_hz;
    depth_samples = proc->config.depth_ms * 0.001 * proc->sample_rate_hz;
    max_d = (double)proc->mod_lines[0].max_delay_samples;
    fb = proc->config.feedback;
    mix = proc->config.mix;
    sign = proc->config.invert ? -1.0 : 1.0;

    for (f = 0u; f < num_frames; ++f) {
        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            double ch_phase = flanger_channel_phase(proc, phase, c);
            double d_mod = tfx_clamp_d(d_ref + depth_samples * tfx_sin(ch_phase), 0.0, max_d);
            double ref_tap = 0.0;
            double mod_tap = 0.0;
            double mod_fb_tap = 0.0;
            double mod_write = 0.0;
            double wet = 0.0;
            double out_sample = 0.0;

            err = staged_read_fractional(&ref_views[c], d_ref, 1, dry, &ref_tap);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = staged_read_fractional(&mod_views[c], d_mod, 1, dry, &mod_tap);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            if (d_mod < 1.0) {
                err = staged_read_fractional(&mod_views[c], 1.0, 0, 0.0, &mod_fb_tap);
                if (err != DAW_TFX_OK) {
                    goto cleanup;
                }
            } else {
                mod_fb_tap = mod_tap;
            }

            err = staged_push(&ref_views[c], dry);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = daw_tfx_flush_denormal(dry + fb * mod_fb_tap, &mod_write);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = staged_push(&mod_views[c], mod_write);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = convex_mix(ref_tap, sign * mod_tap, 0.5, &wet);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = convex_mix(dry, wet, mix, &out_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            staged_out[c * num_frames + f] = out_sample;
        }
        phase = tfx_advance_phase(phase, proc->config.rate_hz, proc->sample_rate_hz);
    }

    for (c = 0u; c < ch; ++c) {
        size_t bytes = 0u;
        ring_delay_commit_staged(&proc->ref_lines[c], ref_views[c].staged, num_frames);
        ring_delay_commit_staged(&proc->mod_lines[c], mod_views[c].staged, num_frames);
        if (checked_mul_size(num_frames, sizeof(double), &bytes)) {
            memcpy(channels[c], staged_out + c * num_frames, bytes);
        }
    }
    proc->lfo_phase = phase;
    err = DAW_TFX_OK;

cleanup:
    zero_and_free_doubles(&staged_ref, total_samples);
    zero_and_free_doubles(&staged_mod, total_samples);
    zero_and_free_doubles(&staged_out, total_samples);
    return err;
}

/* ================================================================== */
/* 4. All-Pass Phaser                                                 */
/* ================================================================== */

typedef struct {
    double stages[DAW_TFX_MAX_STAGES];
    double prev_out;
} phaser_ch_state_t;

struct daw_phaser {
    double sample_rate_hz;
    size_t channels;
    daw_phaser_config_t config;
    phaser_ch_state_t *state;
    double lfo_phase;
};

static daw_tfx_error_t validate_phaser_config(double sample_rate_hz,
                                              const daw_phaser_config_t *config) {
    daw_tfx_error_t err;
    if (config == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (config->stages == 0u) {
        return DAW_TFX_ERR_ZERO_DIMENSION;
    }
    if (config->stages > DAW_TFX_MAX_STAGES) {
        return DAW_TFX_ERR_LIMIT_EXCEEDED;
    }
    err = daw_tfx_validate_nyquist_freq(config->min_freq_hz, sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_nyquist_freq(config->max_freq_hz, sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (config->min_freq_hz > config->max_freq_hz) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    err = daw_tfx_validate_range(config->rate_hz, 0.0, DAW_TFX_MAX_LFO_RATE_HZ);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_feedback(config->feedback);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->phase_spread, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }
    return daw_tfx_validate_range(config->mix, 0.0, 1.0);
}

static void canonicalize_phaser_config(const daw_phaser_config_t *src,
                                       daw_phaser_config_t *dst) {
    memset(dst, 0, sizeof(*dst));
    dst->stages = src->stages;
    dst->min_freq_hz = tfx_canon_zero_d(src->min_freq_hz);
    dst->max_freq_hz = tfx_canon_zero_d(src->max_freq_hz);
    dst->rate_hz = tfx_canon_zero_d(src->rate_hz);
    dst->feedback = tfx_canon_zero_d(src->feedback);
    dst->phase_spread = tfx_canon_zero_d(src->phase_spread);
    dst->mix = tfx_canon_zero_d(src->mix);
}

static int phaser_config_equals(const daw_phaser_config_t *a,
                                const daw_phaser_config_t *b) {
    return a->stages == b->stages &&
           a->min_freq_hz == b->min_freq_hz &&
           a->max_freq_hz == b->max_freq_hz &&
           a->rate_hz == b->rate_hz &&
           a->feedback == b->feedback &&
           a->phase_spread == b->phase_spread &&
           a->mix == b->mix;
}

daw_phaser_config_t daw_phaser_default_config(void) {
    daw_phaser_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.stages = 6u;
    cfg.min_freq_hz = 250.0;
    cfg.max_freq_hz = 2400.0;
    cfg.rate_hz = 0.5;
    cfg.feedback = 0.5;
    cfg.phase_spread = 0.25;
    cfg.mix = 0.5;
    return cfg;
}

daw_tfx_error_t daw_phaser_create(double sample_rate_hz, size_t channels,
                                  const daw_phaser_config_t *config,
                                  daw_phaser_t **out) {
    daw_tfx_error_t err;
    daw_phaser_t *p;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_channels(channels);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = validate_phaser_config(sample_rate_hz, config);
    if (err != DAW_TFX_OK) {
        return err;
    }

    p = (daw_phaser_t *)calloc(1u, sizeof(daw_phaser_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = sample_rate_hz;
    p->channels = channels;
    canonicalize_phaser_config(config, &p->config);
    p->lfo_phase = 0.0;
    p->state = (phaser_ch_state_t *)calloc(channels, sizeof(phaser_ch_state_t));
    if (p->state == NULL) {
        daw_phaser_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    *out = p;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_phaser_clone(const daw_phaser_t *src, daw_phaser_t **out) {
    daw_phaser_t *p;
    size_t bytes = 0u;
    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    p = (daw_phaser_t *)calloc(1u, sizeof(daw_phaser_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = src->sample_rate_hz;
    p->channels = src->channels;
    canonicalize_phaser_config(&src->config, &p->config);
    p->lfo_phase = src->lfo_phase;
    p->state = (phaser_ch_state_t *)calloc(src->channels, sizeof(phaser_ch_state_t));
    if (p->state == NULL) {
        daw_phaser_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    if (checked_mul_size(src->channels, sizeof(phaser_ch_state_t), &bytes)) {
        memcpy(p->state, src->state, bytes);
    }
    *out = p;
    return DAW_TFX_OK;
}

int daw_phaser_equals(const daw_phaser_t *a, const daw_phaser_t *b) {
    size_t c;
    size_t s;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz || a->channels != b->channels ||
        a->lfo_phase != b->lfo_phase ||
        !phaser_config_equals(&a->config, &b->config)) {
        return 0;
    }
    for (c = 0u; c < a->channels; ++c) {
        if (a->state[c].prev_out != b->state[c].prev_out) {
            return 0;
        }
        for (s = 0u; s < a->config.stages; ++s) {
            if (a->state[c].stages[s] != b->state[c].stages[s]) {
                return 0;
            }
        }
    }
    return 1;
}

void daw_phaser_destroy(daw_phaser_t **proc) {
    daw_phaser_t *p;
    size_t bytes = 0u;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    p = *proc;
    if (p->state != NULL) {
        if (checked_mul_size(p->channels, sizeof(phaser_ch_state_t), &bytes)) {
            secure_zero_bytes(p->state, bytes);
        }
        free(p->state);
        p->state = NULL;
    }
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *proc = NULL;
}

daw_tfx_error_t daw_phaser_reset(daw_phaser_t *proc) {
    size_t c;
    size_t s;
    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (c = 0u; c < proc->channels; ++c) {
        for (s = 0u; s < DAW_TFX_MAX_STAGES; ++s) {
            proc->state[c].stages[s] = 0.0;
        }
        proc->state[c].prev_out = 0.0;
    }
    proc->lfo_phase = 0.0;
    return DAW_TFX_OK;
}

double daw_phaser_sample_rate_hz(const daw_phaser_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t daw_phaser_channels(const daw_phaser_t *proc) {
    return proc != NULL ? proc->channels : 0u;
}

daw_tfx_error_t daw_phaser_get_config(const daw_phaser_t *proc, daw_phaser_config_t *out) {
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = proc->config;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_phaser_process_block(daw_phaser_t *proc,
                                         double * const *channels,
                                         size_t num_channels,
                                         size_t num_frames) {
    daw_tfx_error_t err;
    size_t ch;
    size_t total_samples = 0u;
    double *staged_out = NULL;
    phaser_ch_state_t next_state[DAW_TFX_MAX_CHANNELS];
    double phase;
    double min_hz;
    double ratio;
    double fb;
    double mix;
    size_t stages;
    size_t f;
    size_t c;

    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = validate_block_channels(channels, num_channels, proc->channels, num_frames);
    if (err != DAW_TFX_OK || num_frames == 0u) {
        return err;
    }

    ch = proc->channels;
    if (!checked_mul_size(ch, num_frames, &total_samples)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }
    staged_out = alloc_doubles(total_samples);
    if (staged_out == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }

    for (c = 0u; c < ch; ++c) {
        next_state[c] = proc->state[c];
    }

    phase = proc->lfo_phase;
    min_hz = proc->config.min_freq_hz;
    ratio = proc->config.max_freq_hz / min_hz;
    fb = proc->config.feedback;
    mix = proc->config.mix;
    stages = proc->config.stages;

    for (f = 0u; f < num_frames; ++f) {
        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            double ch_phase = (ch > 1u)
                ? (phase + proc->config.phase_spread * TFX_TWO_PI * (double)c / (double)ch)
                : phase;
            double lfo_u = 0.5 * (1.0 + tfx_sin(ch_phase));
            double fc = min_hz * tfx_pow_pos(ratio, lfo_u);
            double t = tfx_tan(TFX_PI * fc / proc->sample_rate_hz);
            double a = (t - 1.0) / (t + 1.0);
            double sig = 0.0;
            double out_sample = 0.0;
            size_t s;

            err = daw_tfx_flush_denormal(dry + fb * next_state[c].prev_out, &sig);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            for (s = 0u; s < stages; ++s) {
                double y = 0.0;
                double next_reg = 0.0;
                err = daw_tfx_flush_denormal(a * sig + next_state[c].stages[s], &y);
                if (err != DAW_TFX_OK) {
                    goto cleanup;
                }
                err = daw_tfx_flush_denormal(sig - a * y, &next_reg);
                if (err != DAW_TFX_OK) {
                    goto cleanup;
                }
                next_state[c].stages[s] = next_reg;
                sig = y;
            }
            next_state[c].prev_out = sig;
            err = convex_mix(dry, sig, mix, &out_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            staged_out[c * num_frames + f] = out_sample;
        }
        phase = tfx_advance_phase(phase, proc->config.rate_hz, proc->sample_rate_hz);
    }

    for (c = 0u; c < ch; ++c) {
        size_t bytes = 0u;
        if (checked_mul_size(num_frames, sizeof(double), &bytes)) {
            memcpy(channels[c], staged_out + c * num_frames, bytes);
        }
        proc->state[c] = next_state[c];
    }
    proc->lfo_phase = phase;
    err = DAW_TFX_OK;

cleanup:
    secure_zero_bytes(next_state, sizeof(next_state));
    zero_and_free_doubles(&staged_out, total_samples);
    return err;
}

/* ================================================================== */
/* 5. 8-Channel Unitary FDN Reverb                                    */
/* ================================================================== */

struct daw_fdn_reverb {
    double sample_rate_hz;
    size_t channels;
    daw_fdn_reverb_config_t config;
    size_t delay_lengths[DAW_TFX_FDN_CHANNELS];
    double line_gains[DAW_TFX_FDN_CHANNELS];
    double damping_alpha;
    double pre_delay_samples;
    ring_delay_t *pre_delay_lines;
    ring_delay_t *tank_lines;
    double lp_state[DAW_TFX_FDN_CHANNELS];
};

static int is_valid_fdn_matrix(daw_fdn_matrix_t m) {
    return m == DAW_FDN_HADAMARD || m == DAW_FDN_HOUSEHOLDER;
}

static int is_prime_sz(size_t n) {
    size_t d;
    if (n < 2u) {
        return 0;
    }
    if (n == 2u || n == 3u) {
        return 1;
    }
    if ((n % 2u) == 0u || (n % 3u) == 0u) {
        return 0;
    }
    d = 5u;
    while (d <= n / d) {
        if ((n % d) == 0u || (n % (d + 2u)) == 0u) {
            return 0;
        }
        d += 6u;
    }
    return 1;
}

static size_t next_prime_sz(size_t n) {
    if (n <= 2u) {
        return 2u;
    }
    if ((n % 2u) == 0u) {
        ++n;
    }
    while (!is_prime_sz(n)) {
        n += 2u;
    }
    return n;
}

static void compute_prime_delay_lengths(double sample_rate_hz, double room_size,
                                        size_t out[DAW_TFX_FDN_CHANNELS]) {
    static const size_t REF_PRIMES_48K[DAW_TFX_FDN_CHANNELS] = {
        1103u, 1327u, 1559u, 1801u, 2089u, 2411u, 2777u, 3187u
    };
    double scale = (sample_rate_hz / 48000.0) * room_size;
    size_t min_next = 2u;
    size_t i;

    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        size_t scaled = (size_t)tfx_round((double)REF_PRIMES_48K[i] * scale);
        size_t candidate = next_prime_sz(scaled > min_next ? scaled : min_next);
        out[i] = candidate;
        min_next = candidate + 1u;
    }
}

static daw_tfx_error_t validate_reverb_config(double sample_rate_hz,
                                              const daw_fdn_reverb_config_t *config,
                                              double *damping_hz_out,
                                              size_t *pre_cap_out) {
    daw_tfx_error_t err;
    double damping_hz;
    size_t pre_cap = 0u;

    if (config == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    if (!is_valid_fdn_matrix(config->matrix)) {
        return DAW_TFX_ERR_OUT_OF_RANGE;
    }
    err = daw_tfx_validate_positive_bounded(config->rt60_seconds,
                                            DAW_TFX_MIN_RT60_SECONDS,
                                            DAW_TFX_MAX_RT60_SECONDS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->room_size, DAW_TFX_MIN_ROOM_SIZE, DAW_TFX_MAX_ROOM_SIZE);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (config->has_damping_hz) {
        err = daw_tfx_validate_nyquist_freq(config->damping_hz, sample_rate_hz);
        if (err != DAW_TFX_OK) {
            return err;
        }
        damping_hz = config->damping_hz;
    } else {
        damping_hz = tfx_min_d(0.35 * sample_rate_hz, 6000.0);
    }
    err = daw_tfx_validate_range(config->pre_delay_ms, 0.0, DAW_TFX_MAX_PRE_DELAY_MS);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_range(config->mix, 0.0, 1.0);
    if (err != DAW_TFX_OK) {
        return err;
    }

    err = daw_tfx_seconds_to_samples_checked(config->pre_delay_ms * 0.001,
                                             sample_rate_hz, &pre_cap);
    if (err != DAW_TFX_OK) {
        return err;
    }
    if (pre_cap < 2u) {
        pre_cap = 2u;
    }
    *damping_hz_out = damping_hz;
    *pre_cap_out = pre_cap;
    return DAW_TFX_OK;
}

static daw_tfx_error_t apply_unitary_matrix(daw_fdn_matrix_t matrix,
                                            const double x[DAW_TFX_FDN_CHANNELS],
                                            double out[DAW_TFX_FDN_CHANNELS]) {
    double max_abs = 0.0;
    double scale;
    double work[DAW_TFX_FDN_CHANNELS];
    size_t i;

    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        max_abs = tfx_max_d(max_abs, tfx_abs_d(x[i]));
    }
    scale = (max_abs > 1.0e290) ? 0.125 : 1.0;
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        work[i] = x[i] * scale;
    }

    if (matrix == DAW_FDN_HADAMARD) {
        size_t step = 1u;
        while (step < DAW_TFX_FDN_CHANNELS) {
            i = 0u;
            while (i < DAW_TFX_FDN_CHANNELS) {
                size_t j;
                for (j = i; j < i + step; ++j) {
                    double a = work[j];
                    double b = work[j + step];
                    work[j] = a + b;
                    work[j + step] = a - b;
                }
                i += step * 2u;
            }
            step *= 2u;
        }
        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            work[i] *= TFX_INV_SQRT8;
        }
    } else {
        double sum = 0.0;
        double offset;
        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            sum += work[i];
        }
        offset = 0.25 * sum;
        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            work[i] -= offset;
        }
    }

    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        double rescaled;
        daw_tfx_error_t err;
        if (scale < 1.0) {
            double limit = DBL_MAX * scale;
            if (work[i] >= limit) {
                rescaled = DBL_MAX;
            } else if (work[i] <= -limit) {
                rescaled = -DBL_MAX;
            } else {
                rescaled = work[i] / scale;
            }
        } else {
            rescaled = work[i];
        }
        err = daw_tfx_flush_denormal(rescaled, &out[i]);
        if (err != DAW_TFX_OK) {
            return err;
        }
    }
    return DAW_TFX_OK;
}

static daw_tfx_error_t tap_channel_output(const double damped[DAW_TFX_FDN_CHANNELS],
                                          size_t channel, double *out) {
    double max_abs = 0.0;
    double scale;
    double sum = 0.0;
    double val;
    size_t i;

    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        max_abs = tfx_max_d(max_abs, tfx_abs_d(damped[i]));
    }
    scale = (max_abs > 1.0e290) ? 0.125 : 1.0;
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        unsigned int bit_a = (unsigned int)((i >> (channel % 3u)) & 1u);
        unsigned int bit_b = (channel >= 8u) ? (unsigned int)((i >> 2u) & 1u) : 0u;
        double sign = ((bit_a ^ bit_b) == 0u) ? 1.0 : -1.0;
        sum += sign * (damped[i] * scale) * TFX_INV_SQRT8;
    }
    if (scale < 1.0) {
        double limit = DBL_MAX * scale;
        if (sum >= limit) {
            val = DBL_MAX;
        } else if (sum <= -limit) {
            val = -DBL_MAX;
        } else {
            val = sum / scale;
        }
    } else {
        val = sum;
    }
    return daw_tfx_flush_denormal(val, out);
}

static void canonicalize_reverb_config(const daw_fdn_reverb_config_t *src,
                                       daw_fdn_reverb_config_t *dst) {
    memset(dst, 0, sizeof(*dst));
    dst->matrix = src->matrix;
    dst->rt60_seconds = tfx_canon_zero_d(src->rt60_seconds);
    dst->room_size = tfx_canon_zero_d(src->room_size);
    dst->has_damping_hz = src->has_damping_hz ? 1 : 0;
    dst->damping_hz = dst->has_damping_hz
                      ? tfx_canon_zero_d(src->damping_hz)
                      : 0.0;
    dst->pre_delay_ms = tfx_canon_zero_d(src->pre_delay_ms);
    dst->mix = tfx_canon_zero_d(src->mix);
}

static int reverb_config_equals(const daw_fdn_reverb_config_t *a,
                                const daw_fdn_reverb_config_t *b) {
    int a_has_d = a->has_damping_hz ? 1 : 0;
    int b_has_d = b->has_damping_hz ? 1 : 0;
    return a->matrix == b->matrix &&
           a->rt60_seconds == b->rt60_seconds &&
           a->room_size == b->room_size &&
           a_has_d == b_has_d &&
           (!a_has_d || a->damping_hz == b->damping_hz) &&
           a->pre_delay_ms == b->pre_delay_ms &&
           a->mix == b->mix;
}

daw_fdn_reverb_config_t daw_fdn_reverb_default_config(void) {
    daw_fdn_reverb_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.matrix = DAW_FDN_HADAMARD;
    cfg.rt60_seconds = 1.8;
    cfg.room_size = 1.0;
    cfg.has_damping_hz = 0;
    cfg.damping_hz = 0.0;
    cfg.pre_delay_ms = 12.0;
    cfg.mix = 0.25;
    return cfg;
}

daw_tfx_error_t daw_fdn_reverb_create(double sample_rate_hz, size_t channels,
                                      const daw_fdn_reverb_config_t *config,
                                      daw_fdn_reverb_t **out) {
    daw_tfx_error_t err;
    double damping_hz = 0.0;
    size_t pre_cap = 0u;
    daw_fdn_reverb_t *p;
    size_t i;

    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;

    err = daw_tfx_validate_sample_rate(sample_rate_hz);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = daw_tfx_validate_channels(channels);
    if (err != DAW_TFX_OK) {
        return err;
    }
    err = validate_reverb_config(sample_rate_hz, config, &damping_hz, &pre_cap);
    if (err != DAW_TFX_OK) {
        return err;
    }

    p = (daw_fdn_reverb_t *)calloc(1u, sizeof(daw_fdn_reverb_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = sample_rate_hz;
    p->channels = channels;
    canonicalize_reverb_config(config, &p->config);
    p->damping_alpha = tfx_lowpass_pole(damping_hz, sample_rate_hz);
    p->pre_delay_samples = p->config.pre_delay_ms * 0.001 * sample_rate_hz;

    compute_prime_delay_lengths(sample_rate_hz, config->room_size, p->delay_lengths);
    p->tank_lines = (ring_delay_t *)calloc(DAW_TFX_FDN_CHANNELS, sizeof(ring_delay_t));
    p->pre_delay_lines = (ring_delay_t *)calloc(channels, sizeof(ring_delay_t));
    if (p->tank_lines == NULL || p->pre_delay_lines == NULL) {
        daw_fdn_reverb_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }

    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        size_t d = p->delay_lengths[i];
        double exp_arg = -3.0 * (double)d / (sample_rate_hz * config->rt60_seconds);
        double g_raw = tfx_exp(exp_arg * TFX_LN10);
        if (g_raw > 0.999999) {
            g_raw = 0.999999;
        }
        p->line_gains[i] = (g_raw < DAW_TFX_SUBNORMAL_THRESHOLD) ? 0.0 : g_raw;
        err = ring_delay_init(&p->tank_lines[i], d);
        if (err != DAW_TFX_OK) {
            daw_fdn_reverb_destroy(&p);
            return err;
        }
    }

    for (i = 0u; i < channels; ++i) {
        err = ring_delay_init(&p->pre_delay_lines[i], pre_cap);
        if (err != DAW_TFX_OK) {
            daw_fdn_reverb_destroy(&p);
            return err;
        }
    }

    *out = p;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_fdn_reverb_clone(const daw_fdn_reverb_t *src, daw_fdn_reverb_t **out) {
    daw_fdn_reverb_t *p;
    size_t i;
    if (out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }

    p = (daw_fdn_reverb_t *)calloc(1u, sizeof(daw_fdn_reverb_t));
    if (p == NULL) {
        return DAW_TFX_ERR_ALLOC;
    }
    p->sample_rate_hz = src->sample_rate_hz;
    p->channels = src->channels;
    canonicalize_reverb_config(&src->config, &p->config);
    p->damping_alpha = src->damping_alpha;
    p->pre_delay_samples = src->pre_delay_samples;
    memcpy(p->delay_lengths, src->delay_lengths, sizeof(p->delay_lengths));
    memcpy(p->line_gains, src->line_gains, sizeof(p->line_gains));
    memcpy(p->lp_state, src->lp_state, sizeof(p->lp_state));

    p->tank_lines = (ring_delay_t *)calloc(DAW_TFX_FDN_CHANNELS, sizeof(ring_delay_t));
    p->pre_delay_lines = (ring_delay_t *)calloc(src->channels, sizeof(ring_delay_t));
    if (p->tank_lines == NULL || p->pre_delay_lines == NULL) {
        daw_fdn_reverb_destroy(&p);
        return DAW_TFX_ERR_ALLOC;
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        daw_tfx_error_t err = ring_delay_clone(&src->tank_lines[i], &p->tank_lines[i]);
        if (err != DAW_TFX_OK) {
            daw_fdn_reverb_destroy(&p);
            return err;
        }
    }
    for (i = 0u; i < src->channels; ++i) {
        daw_tfx_error_t err = ring_delay_clone(&src->pre_delay_lines[i], &p->pre_delay_lines[i]);
        if (err != DAW_TFX_OK) {
            daw_fdn_reverb_destroy(&p);
            return err;
        }
    }
    *out = p;
    return DAW_TFX_OK;
}

int daw_fdn_reverb_equals(const daw_fdn_reverb_t *a, const daw_fdn_reverb_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (a->sample_rate_hz != b->sample_rate_hz || a->channels != b->channels ||
        a->damping_alpha != b->damping_alpha || a->pre_delay_samples != b->pre_delay_samples ||
        !reverb_config_equals(&a->config, &b->config)) {
        return 0;
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        if (a->delay_lengths[i] != b->delay_lengths[i] ||
            a->line_gains[i] != b->line_gains[i] ||
            a->lp_state[i] != b->lp_state[i] ||
            !ring_delay_equals(&a->tank_lines[i], &b->tank_lines[i])) {
            return 0;
        }
    }
    for (i = 0u; i < a->channels; ++i) {
        if (!ring_delay_equals(&a->pre_delay_lines[i], &b->pre_delay_lines[i])) {
            return 0;
        }
    }
    return 1;
}

void daw_fdn_reverb_destroy(daw_fdn_reverb_t **proc) {
    daw_fdn_reverb_t *p;
    size_t i;
    size_t bytes = 0u;
    if (proc == NULL || *proc == NULL) {
        return;
    }
    p = *proc;
    if (p->pre_delay_lines != NULL) {
        for (i = 0u; i < p->channels; ++i) {
            ring_delay_destroy(&p->pre_delay_lines[i]);
        }
        if (checked_mul_size(p->channels, sizeof(ring_delay_t), &bytes)) {
            secure_zero_bytes(p->pre_delay_lines, bytes);
        }
        free(p->pre_delay_lines);
        p->pre_delay_lines = NULL;
    }
    if (p->tank_lines != NULL) {
        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            ring_delay_destroy(&p->tank_lines[i]);
        }
        secure_zero_bytes(p->tank_lines, DAW_TFX_FDN_CHANNELS * sizeof(ring_delay_t));
        free(p->tank_lines);
        p->tank_lines = NULL;
    }
    secure_zero_bytes(p, sizeof(*p));
    free(p);
    *proc = NULL;
}

daw_tfx_error_t daw_fdn_reverb_reset(daw_fdn_reverb_t *proc) {
    size_t i;
    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < proc->channels; ++i) {
        ring_delay_reset(&proc->pre_delay_lines[i]);
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        ring_delay_reset(&proc->tank_lines[i]);
        proc->lp_state[i] = 0.0;
    }
    return DAW_TFX_OK;
}

double daw_fdn_reverb_sample_rate_hz(const daw_fdn_reverb_t *proc) {
    return proc != NULL ? proc->sample_rate_hz : 0.0;
}

size_t daw_fdn_reverb_channels(const daw_fdn_reverb_t *proc) {
    return proc != NULL ? proc->channels : 0u;
}

daw_tfx_error_t daw_fdn_reverb_get_config(const daw_fdn_reverb_t *proc,
                                          daw_fdn_reverb_config_t *out) {
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    *out = proc->config;
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_fdn_reverb_delay_lengths(const daw_fdn_reverb_t *proc,
                                             size_t out[DAW_TFX_FDN_CHANNELS]) {
    size_t i;
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        out[i] = proc->delay_lengths[i];
    }
    return DAW_TFX_OK;
}

daw_tfx_error_t daw_fdn_reverb_line_gains(const daw_fdn_reverb_t *proc,
                                          double out[DAW_TFX_FDN_CHANNELS]) {
    size_t i;
    if (proc == NULL || out == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        out[i] = proc->line_gains[i];
    }
    return DAW_TFX_OK;
}

double daw_fdn_reverb_tank_energy(const daw_fdn_reverb_t *proc) {
    double lp_weight;
    double total = 0.0;
    size_t i;
    if (proc == NULL) {
        return 0.0;
    }
    lp_weight = (proc->damping_alpha < 1.0)
        ? (proc->damping_alpha / (1.0 - proc->damping_alpha))
        : 0.0;
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        double lp = proc->lp_state[i];
        total += ring_delay_active_energy_sq(&proc->tank_lines[i], proc->delay_lengths[i]);
        if (lp_weight > 0.0 && lp != 0.0) {
            total += lp_weight * (lp * lp);
        }
    }
    return finalize_energy_sq(total);
}

daw_tfx_error_t daw_fdn_reverb_process_block(daw_fdn_reverb_t *proc,
                                             double * const *channels,
                                             size_t num_channels,
                                             size_t num_frames) {
    daw_tfx_error_t err;
    size_t ch;
    size_t total_ch_samples = 0u;
    size_t total_tank_samples = 0u;
    double *staged_pre = NULL;
    double *staged_tank = NULL;
    double *staged_out = NULL;
    staged_delay_view_t pre_views[DAW_TFX_MAX_CHANNELS];
    staged_delay_view_t tank_views[DAW_TFX_FDN_CHANNELS];
    double next_lp[DAW_TFX_FDN_CHANNELS];
    double a;
    double one_minus_a;
    double mix;
    double inv_sqrt_ch;
    size_t f;
    size_t c;
    size_t i;

    if (proc == NULL) {
        return DAW_TFX_ERR_NULL_POINTER;
    }
    err = validate_block_channels(channels, num_channels, proc->channels, num_frames);
    if (err != DAW_TFX_OK || num_frames == 0u) {
        return err;
    }

    ch = proc->channels;
    if (!checked_mul_size(ch, num_frames, &total_ch_samples) ||
        !checked_mul_size(DAW_TFX_FDN_CHANNELS, num_frames, &total_tank_samples)) {
        return DAW_TFX_ERR_CHECKED_OVERFLOW;
    }

    staged_pre = alloc_doubles(total_ch_samples);
    staged_tank = alloc_doubles(total_tank_samples);
    staged_out = alloc_doubles(total_ch_samples);
    if (staged_pre == NULL || staged_tank == NULL || staged_out == NULL) {
        zero_and_free_doubles(&staged_pre, total_ch_samples);
        zero_and_free_doubles(&staged_tank, total_tank_samples);
        zero_and_free_doubles(&staged_out, total_ch_samples);
        return DAW_TFX_ERR_ALLOC;
    }

    for (c = 0u; c < ch; ++c) {
        pre_views[c].base = &proc->pre_delay_lines[c];
        pre_views[c].staged = staged_pre + c * num_frames;
        pre_views[c].staged_len = 0u;
        pre_views[c].staged_cap = num_frames;
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        tank_views[i].base = &proc->tank_lines[i];
        tank_views[i].staged = staged_tank + i * num_frames;
        tank_views[i].staged_len = 0u;
        tank_views[i].staged_cap = num_frames;
        next_lp[i] = proc->lp_state[i];
    }

    a = proc->damping_alpha;
    one_minus_a = 1.0 - a;
    mix = proc->config.mix;
    inv_sqrt_ch = 1.0 / tfx_sqrt((double)ch);

    for (f = 0u; f < num_frames; ++f) {
        double inject[DAW_TFX_FDN_CHANNELS];
        double damped[DAW_TFX_FDN_CHANNELS];
        double scattered[DAW_TFX_FDN_CHANNELS];

        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            inject[i] = 0.0;
        }

        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            double delayed_in = 0.0;
            double spread;

            err = staged_read_fractional(&pre_views[c], proc->pre_delay_samples,
                                         1, dry, &delayed_in);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = staged_push(&pre_views[c], dry);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            spread = delayed_in * inv_sqrt_ch;
            for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
                double sign = (((i >> (c % 3u)) & 1u) == 0u) ? 1.0 : -1.0;
                inject[i] += sign * spread * TFX_INV_SQRT8;
            }
        }

        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            double x_i = staged_read_int(&tank_views[i], proc->delay_lengths[i]);
            double w_i = proc->line_gains[i] * x_i;
            double y_i = 0.0;
            err = daw_tfx_flush_denormal(one_minus_a * w_i + a * next_lp[i], &y_i);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            next_lp[i] = y_i;
            damped[i] = y_i;
        }

        err = apply_unitary_matrix(proc->config.matrix, damped, scattered);
        if (err != DAW_TFX_OK) {
            goto cleanup;
        }

        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            err = staged_push(&tank_views[i], inject[i] + scattered[i]);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
        }

        for (c = 0u; c < ch; ++c) {
            double dry = channels[c][f];
            double wet = 0.0;
            double out_sample = 0.0;
            err = tap_channel_output(damped, c, &wet);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            err = convex_mix(dry, wet, mix, &out_sample);
            if (err != DAW_TFX_OK) {
                goto cleanup;
            }
            staged_out[c * num_frames + f] = out_sample;
        }
    }

    for (c = 0u; c < ch; ++c) {
        size_t bytes = 0u;
        ring_delay_commit_staged(&proc->pre_delay_lines[c], pre_views[c].staged, num_frames);
        if (checked_mul_size(num_frames, sizeof(double), &bytes)) {
            memcpy(channels[c], staged_out + c * num_frames, bytes);
        }
    }
    for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
        ring_delay_commit_staged(&proc->tank_lines[i], tank_views[i].staged, num_frames);
        proc->lp_state[i] = next_lp[i];
    }
    err = DAW_TFX_OK;

cleanup:
    secure_zero_bytes(next_lp, sizeof(next_lp));
    zero_and_free_doubles(&staged_pre, total_ch_samples);
    zero_and_free_doubles(&staged_tank, total_tank_samples);
    zero_and_free_doubles(&staged_out, total_ch_samples);
    return err;
}

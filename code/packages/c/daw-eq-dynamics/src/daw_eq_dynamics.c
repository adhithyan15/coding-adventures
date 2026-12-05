/*
 * daw_eq_dynamics.c — DAW05 Studio EQ, Dynamics & ITU-R BS.1770 Loudness Meter
 * (pure ISO C17, zero <math.h> / -lm).
 */
#include "daw_eq_dynamics.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Mathematical Constants & Pure IEEE-754 Helpers (Zero <math.h>)     */
/* ================================================================== */

#define DAW_PI       3.14159265358979323846264338327950288
#define DAW_TWO_PI   6.28318530717958647692528676655900577
#define DAW_INV_PIO2 0.63661977236758134307553505349005745
#define DAW_LN2HI    0.693147180369123816490
#define DAW_LN2LO    1.90821492927058770002e-10
#define DAW_LN10     2.30258509299404568401799145468436421
#define DAW_LOG2E    1.44269504088896340735992468100189214
#define DAW_LOG10E   0.434294481903251827651128918916605082

static uint64_t daw_bits_of(double x) {
    uint64_t b = 0u;
    memcpy(&b, &x, sizeof(b));
    return b;
}

static double daw_double_of(uint64_t b) {
    double x = 0.0;
    memcpy(&x, &b, sizeof(x));
    return x;
}

static int daw_isfinite_d(double x) {
    return ((daw_bits_of(x) >> 52) & UINT64_C(0x7FF)) != UINT64_C(0x7FF);
}

static int daw_isfinite_f(float x) {
    uint32_t b = 0u;
    memcpy(&b, &x, sizeof(b));
    return ((b >> 23) & UINT32_C(0xFF)) != UINT32_C(0xFF);
}

static int daw_isnan_d(double x) {
    return x != x;
}

static int daw_isinf_d(double x) {
    uint64_t b = daw_bits_of(x);
    if (((b >> 52) & UINT64_C(0x7FF)) == UINT64_C(0x7FF) &&
        (b & UINT64_C(0xFFFFFFFFFFFFF)) == UINT64_C(0)) {
        return (b >> 63) ? -1 : 1;
    }
    return 0;
}

static double daw_inf_d(void) {
    return daw_double_of(UINT64_C(0x7FF0000000000000));
}

static double daw_nan_d(void) {
    return daw_double_of(UINT64_C(0x7FF8000000000000));
}

static double daw_fabs(double x) {
    return daw_double_of(daw_bits_of(x) & UINT64_C(0x7FFFFFFFFFFFFFFF));
}

static double daw_fmax(double a, double b) {
    if (daw_isnan_d(a)) return b;
    if (daw_isnan_d(b)) return a;
    return (a > b) ? a : b;
}

static double daw_fmin(double a, double b) {
    if (daw_isnan_d(a)) return b;
    if (daw_isnan_d(b)) return a;
    return (a < b) ? a : b;
}

static double daw_clamp(double x, double lo, double hi) {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

static double daw_trunc(double x) {
    if (!daw_isfinite_d(x)) return x;
    if (daw_fabs(x) >= 4503599627370496.0) return x;
    return (double)(long long)x;
}

static double daw_floor(double x) {
    double t = daw_trunc(x);
    if (!daw_isfinite_d(x)) return x;
    return (t > x) ? (t - 1.0) : t;
}

static double daw_round(double x) {
    double t;
    double f;
    if (!daw_isfinite_d(x)) return x;
    t = daw_trunc(x);
    f = x - t;
    if (f >= 0.5) return t + 1.0;
    if (f <= -0.5) return t - 1.0;
    return t;
}

static double daw_two_pow(int n) {
    return daw_double_of(((uint64_t)(n + 1023)) << 52);
}

static double daw_ldexp(double x, int n) {
    if (x == 0.0 || !daw_isfinite_d(x)) return x;
    while (n > 512) {
        x *= daw_two_pow(512);
        n -= 512;
        if (daw_isinf_d(x) != 0) return x;
    }
    while (n < -512) {
        x *= daw_two_pow(-512);
        n += 512;
        if (x == 0.0) return x;
    }
    return x * daw_two_pow(n);
}

static double daw_frexp(double x, int *out_exp) {
    uint64_t b;
    int e;
    if (x == 0.0 || !daw_isfinite_d(x)) {
        *out_exp = 0;
        return x;
    }
    b = daw_bits_of(x);
    e = (int)((b >> 52) & UINT64_C(0x7FF));
    if (e == 0) {
        x *= 18014398509481984.0; /* 2^54 */
        b = daw_bits_of(x);
        e = (int)((b >> 52) & UINT64_C(0x7FF)) - 54;
    }
    *out_exp = e - 1022;
    b = (b & ~((uint64_t)0x7FFu << 52)) | ((uint64_t)1022u << 52);
    return daw_double_of(b);
}

static double daw_sqrt(double x) {
    int e = 0;
    double f;
    double y;
    int i;
    if (daw_isnan_d(x)) return x;
    if (x < 0.0) return daw_nan_d();
    if (x == 0.0 || daw_isinf_d(x) == 1) return x;
    f = daw_frexp(x, &e);
    if ((e & 1) != 0) {
        f *= 2.0;
        e -= 1;
    }
    y = daw_ldexp(0.5 + 0.5 * f, e / 2);
    for (i = 0; i < 6; ++i) {
        y = 0.5 * (y + x / y);
    }
    return y;
}

static void daw_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!daw_isfinite_d(x)) {
        *sin_out = daw_nan_d();
        *cos_out = daw_nan_d();
        return;
    }
    if (daw_fabs(x) > 1.0e6) {
        int64_t turns = (int64_t)(x / DAW_TWO_PI);
        x -= (double)turns * DAW_TWO_PI;
    }
    q_raw = x * DAW_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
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
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0: *sin_out = s;  *cos_out = c;  break;
        case 1: *sin_out = c;  *cos_out = -s; break;
        case 2: *sin_out = -s; *cos_out = -c; break;
        default: *sin_out = -c; *cos_out = s; break;
    }
}

static double daw_tan(double x) {
    double s = 0.0;
    double c = 0.0;
    daw_sincos(x, &s, &c);
    if (!daw_isfinite_d(s) || !daw_isfinite_d(c)) return daw_nan_d();
    if (daw_fabs(c) < 1.0e-15) return daw_inf_d();
    return s / c;
}

static double daw_exp(double x) {
    double kd;
    int k;
    double r;
    double p;
    int i;
    if (daw_isnan_d(x)) return x;
    if (x > 709.782712893384) return daw_inf_d();
    if (x < -745.133219101941) return 0.0;
    kd = daw_round(x * DAW_LOG2E);
    k = (int)kd;
    r = (x - kd * DAW_LN2HI) - kd * DAW_LN2LO;
    p = 1.0;
    for (i = 14; i >= 1; --i) {
        p = 1.0 + r * p / (double)i;
    }
    return daw_ldexp(p, k);
}

static double daw_log(double x) {
    int e = 0;
    double f;
    double s;
    double z;
    double poly;
    double ed;
    int k;
    if (daw_isnan_d(x)) return x;
    if (x < 0.0) return daw_nan_d();
    if (x == 0.0) return -daw_inf_d();
    if (daw_isinf_d(x) == 1) return x;
    f = daw_frexp(x, &e);
    if (f < 0.7071067811865476) {
        f *= 2.0;
        e -= 1;
    }
    s = (f - 1.0) / (f + 1.0);
    z = s * s;
    poly = 0.0;
    for (k = 13; k >= 0; --k) {
        poly = poly * z + 1.0 / (2.0 * (double)k + 1.0);
    }
    ed = (double)e;
    return (ed * DAW_LN2HI + 2.0 * s * poly) + ed * DAW_LN2LO;
}

static double daw_log10(double x) {
    return daw_log(x) * DAW_LOG10E;
}

static double daw_pow10(double x) {
    if (x == 0.0) return 1.0;
    return daw_exp(x * DAW_LN10);
}

static double daw_pow_pos(double base, double exponent) {
    if (exponent == 0.0 || base == 1.0) return 1.0;
    if (base <= 0.0 || !daw_isfinite_d(base) || !daw_isfinite_d(exponent)) return daw_nan_d();
    return daw_exp(exponent * daw_log(base));
}

/* ================================================================== */
/* Checked Memory, Volatile Zeroing & Pointer Aliasing Helpers        */
/* ================================================================== */

static int daw_checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) return 0;
    *out = a * b;
    return 1;
}

static void daw_secure_zero(void *p, size_t bytes) {
    if (p != NULL && bytes > 0u) {
        volatile unsigned char *vp = (volatile unsigned char *)p;
        size_t i;
        for (i = 0u; i < bytes; ++i) {
            vp[i] = 0u;
        }
    }
}

static void daw_secure_free(void *p, size_t bytes) {
    if (p != NULL) {
        daw_secure_zero(p, bytes);
        free(p);
    }
}

static void *daw_calloc_checked(size_t count, size_t elem_size) {
    size_t total = 0u;
    if (count == 0u || elem_size == 0u) return NULL;
    if (!daw_checked_mul_size(count, elem_size, &total)) return NULL;
    return calloc(count, elem_size);
}

static int daw_ptrs_overlap(const void *a, const void *b, size_t frames) {
    if (a == b) return 1;
#ifdef UINTPTR_MAX
    if (frames > 0u && a != NULL && b != NULL) {
        size_t span = 0u;
        uintptr_t ua = (uintptr_t)a;
        uintptr_t ub = (uintptr_t)b;
        if (!daw_checked_mul_size(frames, sizeof(double), &span)) return 1;
        if (ua < ub) return (ub - ua) < (uintptr_t)span;
        return (ua - ub) < (uintptr_t)span;
    }
#else
    (void)frames;
#endif
    return 0;
}

/* ================================================================== */
/* FTZ, Validation & Block Check Helpers                              */
/* ================================================================== */

static double flush_denormal_unchecked(double x) {
    if (!daw_isfinite_d(x) || x == 0.0 || daw_fabs(x) < DAW_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

const char *daw_error_str(daw_error_t err) {
    switch (err) {
        case DAW_OK: return "ok";
        case DAW_ERR_NON_FINITE_INPUT: return "non-finite input (NaN/Inf)";
        case DAW_ERR_OUT_OF_RANGE: return "parameter out of range";
        case DAW_ERR_ZERO_DIVISION: return "zero divisor rejected";
        case DAW_ERR_ZERO_DIMENSION: return "zero dimension rejected";
        case DAW_ERR_LIMIT_EXCEEDED: return "resource cap exceeded";
        case DAW_ERR_CHECKED_OVERFLOW: return "checked integer overflow";
        case DAW_ERR_UNSTABLE_FILTER: return "filter failed pole stability check";
        case DAW_ERR_SHAPE_MISMATCH: return "audio buffer shape or aliasing mismatch";
        case DAW_ERR_NON_FINITE_OUTPUT: return "DSP output became non-finite";
        case DAW_ERR_NULL_POINTER: return "null pointer rejected";
        case DAW_ERR_ALLOC: return "heap allocation failed";
        default: return "unknown error";
    }
}

daw_error_t daw_flush_denormal(double x, double *out) {
    if (out == NULL) return DAW_ERR_NULL_POINTER;
    if (!daw_isfinite_d(x)) return DAW_ERR_NON_FINITE_OUTPUT;
    *out = flush_denormal_unchecked(x);
    return DAW_OK;
}

daw_error_t daw_narrow_float(double x, float *out) {
    float f;
    if (out == NULL) return DAW_ERR_NULL_POINTER;
    if (!daw_isfinite_d(x)) return DAW_ERR_NON_FINITE_INPUT;
    if (daw_fabs(x) > (double)FLT_MAX) return DAW_ERR_OUT_OF_RANGE;
    if (x == 0.0 || daw_fabs(x) < DAW_SUBNORMAL_THRESHOLD) {
        *out = 0.0f;
        return DAW_OK;
    }
    f = (float)x;
    if (!daw_isfinite_f(f)) return DAW_ERR_NON_FINITE_OUTPUT;
    if (f == 0.0f || (f > -FLT_MIN && f < FLT_MIN)) {
        *out = 0.0f;
        return DAW_OK;
    }
    *out = f;
    return DAW_OK;
}

static daw_error_t validate_finite(double value, double *out) {
    if (!daw_isfinite_d(value)) return DAW_ERR_NON_FINITE_INPUT;
    *out = value;
    return DAW_OK;
}

static daw_error_t validate_range(double value, double lo, double hi, double *out) {
    double v = 0.0;
    daw_error_t err = validate_finite(value, &v);
    if (err != DAW_OK) return err;
    if (v < lo || v > hi) return DAW_ERR_OUT_OF_RANGE;
    *out = flush_denormal_unchecked(v);
    return DAW_OK;
}

static daw_error_t validate_positive_nonzero(double value, double lo, double hi, double *out) {
    double v = 0.0;
    daw_error_t err = validate_finite(value, &v);
    if (err != DAW_OK) return err;
    if (v == 0.0) return DAW_ERR_ZERO_DIVISION;
    if (v < DAW_SUBNORMAL_THRESHOLD || v < lo || v > hi) return DAW_ERR_OUT_OF_RANGE;
    *out = v;
    return DAW_OK;
}

static daw_error_t validate_sample_rate(double sample_rate_hz, double *out) {
    double rate = 0.0;
    daw_error_t err = validate_positive_nonzero(
        sample_rate_hz, DAW_MIN_SAMPLE_RATE_HZ, DAW_MAX_SAMPLE_RATE_HZ, &rate);
    if (err != DAW_OK) return err;
    if (!daw_isfinite_d(1.0 / rate)) return DAW_ERR_OUT_OF_RANGE;
    *out = rate;
    return DAW_OK;
}

static daw_error_t validate_loudness_sample_rate(double sample_rate_hz, double *out) {
    return validate_positive_nonzero(
        sample_rate_hz, DAW_MIN_LOUDNESS_SAMPLE_RATE_HZ, DAW_MAX_SAMPLE_RATE_HZ, out);
}

static daw_error_t validate_channels(size_t channels, size_t *out) {
    if (channels == 0u) return DAW_ERR_ZERO_DIMENSION;
    if (channels > DAW_MAX_CHANNELS) return DAW_ERR_LIMIT_EXCEEDED;
    *out = channels;
    return DAW_OK;
}

daw_error_t daw_ms_to_samples(double ms, double max_ms, double sample_rate_hz, size_t *out) {
    double validated_ms = 0.0;
    double rate = 0.0;
    double raw;
    double rounded;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    if (!daw_isfinite_d(max_ms) || max_ms < 0.0) return DAW_ERR_OUT_OF_RANGE;
    err = validate_range(ms, 0.0, max_ms, &validated_ms);
    if (err != DAW_OK) return err;
    err = validate_sample_rate(sample_rate_hz, &rate);
    if (err != DAW_OK) return err;
    if (validated_ms == 0.0) {
        *out = 0u;
        return DAW_OK;
    }
    raw = (validated_ms * 0.001) * rate;
    if (!daw_isfinite_d(raw) || raw < 0.0) return DAW_ERR_CHECKED_OVERFLOW;
    rounded = daw_round(raw);
    if (!daw_isfinite_d(rounded) || rounded < 0.0 || rounded > (double)SIZE_MAX) {
        return DAW_ERR_CHECKED_OVERFLOW;
    }
    *out = (size_t)rounded;
    return DAW_OK;
}

static double time_constant_coeff(double ms, double sample_rate_hz) {
    double samples;
    if (ms <= 0.0) return 0.0;
    samples = (ms * 0.001) * sample_rate_hz;
    if (samples <= 0.0 || !daw_isfinite_d(samples)) return 0.0;
    return daw_clamp(daw_exp(-1.0 / samples), 0.0, 1.0);
}

daw_error_t daw_db_to_linear(double db, double *out) {
    double d = 0.0;
    double lin;
    daw_error_t err;
    if (out == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_finite(db, &d);
    if (err != DAW_OK) return err;
    lin = daw_pow10(d / 20.0);
    if (!daw_isfinite_d(lin)) return DAW_ERR_OUT_OF_RANGE;
    *out = flush_denormal_unchecked(lin);
    return DAW_OK;
}

daw_error_t daw_linear_to_db_floored(double amp, double floor_db, double *out) {
    double db;
    double clean_floor;
    if (out == NULL) return DAW_ERR_NULL_POINTER;
    if (!daw_isfinite_d(amp) || !daw_isfinite_d(floor_db)) return DAW_ERR_NON_FINITE_INPUT;
    clean_floor = flush_denormal_unchecked(floor_db);
    if (amp <= 0.0) {
        *out = clean_floor;
        return DAW_OK;
    }
    db = 20.0 * daw_log10(amp);
    if (!daw_isfinite_d(db)) return DAW_ERR_NON_FINITE_OUTPUT;
    *out = flush_denormal_unchecked(daw_fmax(db, clean_floor));
    return DAW_OK;
}

static daw_error_t validate_mutable_audio_block(size_t expected_channels,
                                                double *const *channels,
                                                size_t channel_count,
                                                size_t frames) {
    size_t c, c2, f;
    if (channel_count != expected_channels) return DAW_ERR_SHAPE_MISMATCH;
    if (frames > DAW_MAX_BLOCK_FRAMES) return DAW_ERR_LIMIT_EXCEEDED;
    if (channels == NULL) return DAW_ERR_NULL_POINTER;
    if (frames == 0u) return DAW_OK;
    for (c = 0u; c < channel_count; ++c) {
        if (channels[c] == NULL) return DAW_ERR_NULL_POINTER;
    }
    for (c = 0u; c < channel_count; ++c) {
        for (c2 = c + 1u; c2 < channel_count; ++c2) {
            if (daw_ptrs_overlap(channels[c], channels[c2], frames)) {
                return DAW_ERR_SHAPE_MISMATCH;
            }
        }
    }
    for (c = 0u; c < channel_count; ++c) {
        for (f = 0u; f < frames; ++f) {
            if (!daw_isfinite_d(channels[c][f])) return DAW_ERR_NON_FINITE_INPUT;
        }
    }
    return DAW_OK;
}

static daw_error_t validate_readonly_audio_block(size_t expected_channels,
                                                 const double *const *channels,
                                                 size_t channel_count,
                                                 size_t frames) {
    size_t c, f;
    if (channel_count != expected_channels) return DAW_ERR_SHAPE_MISMATCH;
    if (frames > DAW_MAX_BLOCK_FRAMES) return DAW_ERR_LIMIT_EXCEEDED;
    if (channels == NULL) return DAW_ERR_NULL_POINTER;
    if (frames == 0u) return DAW_OK;
    for (c = 0u; c < channel_count; ++c) {
        if (channels[c] == NULL) return DAW_ERR_NULL_POINTER;
        for (f = 0u; f < frames; ++f) {
            if (!daw_isfinite_d(channels[c][f])) return DAW_ERR_NON_FINITE_INPUT;
        }
    }
    return DAW_OK;
}

static daw_error_t validate_sidechain_block(size_t main_channels,
                                            double *const *main_bufs,
                                            size_t frames,
                                            const double *const *sidechain,
                                            size_t sidechain_channels) {
    size_t s, c, f;
    if (sidechain == NULL) {
        return (sidechain_channels == 0u) ? DAW_OK : DAW_ERR_NULL_POINTER;
    }
    if (sidechain_channels == 0u ||
        (sidechain_channels != 1u && sidechain_channels != main_channels)) {
        return DAW_ERR_SHAPE_MISMATCH;
    }
    if (frames == 0u) return DAW_OK;
    for (s = 0u; s < sidechain_channels; ++s) {
        if (sidechain[s] == NULL) return DAW_ERR_NULL_POINTER;
        for (c = 0u; c < main_channels; ++c) {
            if (daw_ptrs_overlap(main_bufs[c], sidechain[s], frames)) {
                return DAW_ERR_SHAPE_MISMATCH;
            }
        }
    }
    for (s = 0u; s < sidechain_channels; ++s) {
        for (f = 0u; f < frames; ++f) {
            if (!daw_isfinite_d(sidechain[s][f])) return DAW_ERR_NON_FINITE_INPUT;
        }
    }
    return DAW_OK;
}

/* ================================================================== */
/* Scaled Accumulators & 4x Polyphase True-Peak                       */
/* ================================================================== */

typedef struct {
    double scale;
    double scaled_sum_sq;
} daw_scaled_sq_accum_t;

typedef struct {
    double scale;
    double scaled_val;
} daw_scaled_power_t;

static void sq_accum_add_sample(daw_scaled_sq_accum_t *acc, double x) {
    double a = daw_fabs(x);
    if (a == 0.0) return;
    if (acc->scale == 0.0) {
        acc->scale = a;
        acc->scaled_sum_sq = 1.0;
    } else if (a > acc->scale) {
        double ratio = acc->scale / a;
        acc->scaled_sum_sq = acc->scaled_sum_sq * (ratio * ratio) + 1.0;
        acc->scale = a;
    } else {
        double ratio = a / acc->scale;
        acc->scaled_sum_sq += ratio * ratio;
    }
}

static daw_error_t sq_accum_mean_rms(const daw_scaled_sq_accum_t *acc, uint64_t count, double *out) {
    double val;
    if (count == 0u || acc->scale <= 0.0 || acc->scaled_sum_sq <= 0.0) {
        *out = 0.0;
        return DAW_OK;
    }
    val = acc->scale * daw_sqrt(acc->scaled_sum_sq / (double)count);
    if (!daw_isfinite_d(val)) return DAW_ERR_NON_FINITE_OUTPUT;
    *out = flush_denormal_unchecked(val);
    return DAW_OK;
}

static daw_scaled_power_t sq_accum_mean_power(const daw_scaled_sq_accum_t *acc, size_t count) {
    daw_scaled_power_t p;
    if (count == 0u || acc->scale <= 0.0 || acc->scaled_sum_sq <= 0.0) {
        p.scale = 0.0;
        p.scaled_val = 0.0;
        return p;
    }
    p.scale = acc->scale;
    p.scaled_val = acc->scaled_sum_sq / (double)count;
    return p;
}

static void scaled_power_add_weighted(daw_scaled_power_t *dst, daw_scaled_power_t other, double weight) {
    if (weight <= 0.0 || other.scale <= 0.0 || other.scaled_val <= 0.0) return;
    if (dst->scale == 0.0) {
        dst->scale = other.scale;
        dst->scaled_val = weight * other.scaled_val;
    } else if (other.scale > dst->scale) {
        double r = dst->scale / other.scale;
        dst->scaled_val = dst->scaled_val * (r * r) + weight * other.scaled_val;
        dst->scale = other.scale;
    } else {
        double r = other.scale / dst->scale;
        dst->scaled_val += weight * other.scaled_val * (r * r);
    }
}

static daw_scaled_power_t scaled_power_div_count(daw_scaled_power_t p, uint64_t count) {
    daw_scaled_power_t out;
    if (count == 0u || p.scale <= 0.0 || p.scaled_val <= 0.0) {
        out.scale = 0.0;
        out.scaled_val = 0.0;
        return out;
    }
    out.scale = p.scale;
    out.scaled_val = p.scaled_val / (double)count;
    return out;
}

static daw_error_t scaled_power_ema_step(daw_scaled_power_t *self,
                                         double coeff,
                                         daw_scaled_power_t sample,
                                         double *out_level) {
    double new_scale = daw_fmax(self->scale, sample.scale);
    double r_prev, r_in, next_scaled, level;
    if (new_scale <= 0.0) {
        self->scale = 0.0;
        self->scaled_val = 0.0;
        *out_level = 0.0;
        return DAW_OK;
    }
    r_prev = self->scale / new_scale;
    r_in = sample.scale / new_scale;
    next_scaled = coeff * self->scaled_val * (r_prev * r_prev) +
                  (1.0 - coeff) * sample.scaled_val * (r_in * r_in);
    if (!daw_isfinite_d(next_scaled)) return DAW_ERR_NON_FINITE_OUTPUT;
    level = new_scale * daw_sqrt(daw_fmax(next_scaled, 0.0));
    if (!daw_isfinite_d(level)) return DAW_ERR_NON_FINITE_OUTPUT;
    if (level == 0.0 || level < DAW_SUBNORMAL_THRESHOLD) {
        self->scale = 0.0;
        self->scaled_val = 0.0;
        *out_level = 0.0;
    } else {
        self->scale = level;
        self->scaled_val = 1.0;
        *out_level = level;
    }
    return DAW_OK;
}

static daw_error_t scaled_power_to_lufs(daw_scaled_power_t p, int *has_val, double *out_lufs) {
    double log10_power, lufs;
    if (p.scale <= 0.0 || p.scaled_val <= 0.0) {
        *has_val = 0;
        *out_lufs = 0.0;
        return DAW_OK;
    }
    log10_power = 2.0 * daw_log10(p.scale) + daw_log10(p.scaled_val);
    lufs = -0.691 + 10.0 * log10_power;
    if (!daw_isfinite_d(lufs)) return DAW_ERR_NON_FINITE_OUTPUT;
    *has_val = 1;
    *out_lufs = lufs;
    return DAW_OK;
}

static const double DAW_TRUE_PEAK_PHASES[3][4] = {
    {-0.0703125, 0.8671875, 0.2265625, -0.0234375},
    {-0.0625,    0.5625,    0.5625,    -0.0625},
    {-0.0234375, 0.2265625, 0.8671875, -0.0703125}
};

static daw_error_t eval_polyphase_window(const double w[4], double *out_peak) {
    double scale = daw_fmax(daw_fmax(daw_fabs(w[0]), daw_fabs(w[1])),
                            daw_fmax(daw_fabs(w[2]), daw_fabs(w[3])));
    double denom, x0, x1, x2, x3, peak = 0.0;
    size_t p;
    if (scale == 0.0) {
        *out_peak = 0.0;
        return DAW_OK;
    }
    denom = (scale > 1.0e150) ? scale : 1.0;
    x0 = w[0] / denom; x1 = w[1] / denom; x2 = w[2] / denom; x3 = w[3] / denom;
    for (p = 0u; p < 3u; ++p) {
        const double *c = DAW_TRUE_PEAK_PHASES[p];
        double interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
        double ia;
        if (!daw_isfinite_d(interp)) return DAW_ERR_NON_FINITE_OUTPUT;
        ia = daw_fabs(interp);
        if (ia > peak) peak = ia;
    }
    *out_peak = peak;
    return DAW_OK;
}

static double eval_polyphase_window_saturating(const double w[4]) {
    double scale = daw_fmax(daw_fmax(daw_fabs(w[0]), daw_fabs(w[1])),
                            daw_fmax(daw_fabs(w[2]), daw_fabs(w[3])));
    double denom, x0, x1, x2, x3, peak = 0.0;
    size_t p;
    if (scale == 0.0) return 0.0;
    denom = (scale > 1.0e150) ? scale : 1.0;
    x0 = w[0] / denom; x1 = w[1] / denom; x2 = w[2] / denom; x3 = w[3] / denom;
    for (p = 0u; p < 3u; ++p) {
        const double *c = DAW_TRUE_PEAK_PHASES[p];
        double interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
        double ia = daw_isfinite_d(interp) ? daw_fabs(interp) : DBL_MAX;
        if (ia > peak) peak = ia;
    }
    return peak;
}

daw_error_t daw_measure_true_peak(const double *const *channels,
                                  size_t channel_count,
                                  size_t frames,
                                  double *out) {
    daw_error_t err;
    double peak = 0.0;
    size_t c, i;
    if (out == NULL) return DAW_ERR_NULL_POINTER;
    if (channel_count == 0u) return DAW_ERR_ZERO_DIMENSION;
    if (channel_count > DAW_MAX_CHANNELS) return DAW_ERR_LIMIT_EXCEEDED;
    err = validate_readonly_audio_block(channel_count, channels, channel_count, frames);
    if (err != DAW_OK) return err;

    for (c = 0u; c < channel_count; ++c) {
        const double *ch = channels[c];
        for (i = 0u; i < frames; ++i) {
            double a = daw_fabs(ch[i]);
            if (a > peak) peak = a;
        }
        if (frames >= 2u) {
            for (i = 0u; i < frames; ++i) {
                double w[4];
                double tp = 0.0;
                w[0] = (i == 0u) ? 0.0 : ch[i - 1u];
                w[1] = ch[i];
                w[2] = (i + 1u < frames) ? ch[i + 1u] : 0.0;
                w[3] = (i + 2u < frames) ? ch[i + 2u] : 0.0;
                err = eval_polyphase_window(w, &tp);
                if (err != DAW_OK) return err;
                if (tp > peak) peak = tp;
            }
        }
    }
    *out = flush_denormal_unchecked(peak);
    return DAW_OK;
}

/* ================================================================== */
/* 1. 8-Band Parametric EQ                                            */
/* ================================================================== */

typedef struct {
    double b0, b1, b2, a1, a2, max_pole_radius;
} daw_biquad_coeffs_t;

typedef struct {
    double a1, a2, a3, m0, m1, m2, max_pole_radius;
} daw_svf_coeffs_t;

typedef struct {
    daw_eq_topology_t topology;
    union {
        daw_svf_coeffs_t svf;
        daw_biquad_coeffs_t biquad;
    } u;
} daw_designed_coeffs_t;

typedef struct {
    double z1;
    double z2;
} daw_band_ch_state_t;

typedef struct {
    daw_eq_band_t config;
    daw_designed_coeffs_t coeffs;
    daw_band_ch_state_t *states;
} daw_band_slot_t;

struct daw_parametric_eq {
    double sample_rate_hz;
    size_t channels;
    size_t band_count;
    daw_band_slot_t *bands;
};

static int is_valid_band_type(daw_eq_band_type_t bt) {
    return bt == DAW_EQ_HPF || bt == DAW_EQ_LPF || bt == DAW_EQ_BANDPASS ||
           bt == DAW_EQ_NOTCH || bt == DAW_EQ_PEAKING ||
           bt == DAW_EQ_LOW_SHELF || bt == DAW_EQ_HIGH_SHELF;
}

static int is_valid_topology(daw_eq_topology_t t) {
    return t == DAW_EQ_ZDF_SVF || t == DAW_EQ_BIQUAD_DF2T;
}

daw_eq_band_t daw_eq_band_default(void) {
    daw_eq_band_t b;
    b.enabled = 1;
    b.band_type = DAW_EQ_PEAKING;
    b.topology = DAW_EQ_ZDF_SVF;
    b.freq_hz = 1000.0;
    b.q = 0.70710678118654752440;
    b.gain_db = 0.0;
    return b;
}

static daw_error_t verify_biquad_poles(double a1, double a2, double *out_radius) {
    double disc, max_radius;
    if (!daw_isfinite_d(a1) || !daw_isfinite_d(a2)) return DAW_ERR_UNSTABLE_FILTER;
    if (daw_fabs(a2) >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0) {
        return DAW_ERR_UNSTABLE_FILTER;
    }
    disc = a1 * a1 - 4.0 * a2;
    if (disc < 0.0) {
        if (a2 < 0.0) return DAW_ERR_UNSTABLE_FILTER;
        max_radius = daw_sqrt(a2);
    } else {
        max_radius = (daw_fabs(a1) + daw_sqrt(disc)) * 0.5;
    }
    if (!daw_isfinite_d(max_radius) || max_radius >= 1.0) return DAW_ERR_UNSTABLE_FILTER;
    *out_radius = max_radius;
    return DAW_OK;
}

static daw_error_t design_svf(double fs,
                              daw_eq_band_type_t band_type,
                              double freq_hz,
                              double q,
                              double gain_db,
                              daw_designed_coeffs_t *out) {
    double g0 = daw_tan(DAW_PI * freq_hz / fs);
    double amp = daw_pow10(gain_db / 40.0);
    double g = g0;
    double k = 1.0 / q;
    double m0 = 0.0, m1 = 0.0, m2 = 0.0;
    double d0, a1, a2, a3, a1_eq, a2_eq, max_radius = 0.0;
    daw_error_t err;

    if (!daw_isfinite_d(g0) || g0 <= 0.0 || !daw_isfinite_d(amp) || amp <= 0.0) {
        return DAW_ERR_UNSTABLE_FILTER;
    }
    switch (band_type) {
        case DAW_EQ_LPF:        m0 = 0.0; m1 = 0.0; m2 = 1.0; break;
        case DAW_EQ_HPF:        m0 = 1.0; m1 = -k; m2 = -1.0; break;
        case DAW_EQ_BANDPASS:   m0 = 0.0; m1 = k; m2 = 0.0; break;
        case DAW_EQ_NOTCH:      m0 = 1.0; m1 = -k; m2 = 0.0; break;
        case DAW_EQ_PEAKING:
            k = 1.0 / (q * amp);
            m0 = 1.0; m1 = k * (amp * amp - 1.0); m2 = 0.0;
            break;
        case DAW_EQ_LOW_SHELF:
            g = g0 / daw_sqrt(amp);
            m0 = 1.0; m1 = k * (amp - 1.0); m2 = amp * amp - 1.0;
            break;
        case DAW_EQ_HIGH_SHELF:
            g = g0 * daw_sqrt(amp);
            m0 = amp * amp; m1 = k * (1.0 - amp) * amp; m2 = 1.0 - amp * amp;
            break;
        default: return DAW_ERR_OUT_OF_RANGE;
    }

    d0 = 1.0 + g * (g + k);
    if (!daw_isfinite_d(d0) || d0 <= 0.0) return DAW_ERR_UNSTABLE_FILTER;
    a1 = 1.0 / d0;
    a2 = g * a1;
    a3 = g * a2;
    a1_eq = (2.0 * (g * g - 1.0)) / d0;
    a2_eq = (1.0 - k * g + g * g) / d0;
    err = verify_biquad_poles(a1_eq, a2_eq, &max_radius);
    if (err != DAW_OK) return err;

    out->topology = DAW_EQ_ZDF_SVF;
    out->u.svf.a1 = a1; out->u.svf.a2 = a2; out->u.svf.a3 = a3;
    out->u.svf.m0 = m0; out->u.svf.m1 = m1; out->u.svf.m2 = m2;
    out->u.svf.max_pole_radius = max_radius;
    return DAW_OK;
}

static daw_error_t design_biquad(double fs,
                                 daw_eq_band_type_t band_type,
                                 double freq_hz,
                                 double q,
                                 double gain_db,
                                 daw_designed_coeffs_t *out) {
    double w0 = (2.0 * DAW_PI * freq_hz) / fs;
    double sin_w0 = 0.0, cos_w0 = 0.0;
    double alpha, amp;
    double b0 = 0.0, b1 = 0.0, b2 = 0.0, a0 = 1.0, a1 = 0.0, a2 = 0.0;
    double inv_a0, b0n, b1n, b2n, a1n, a2n, max_radius = 0.0;
    daw_error_t err;

    daw_sincos(w0, &sin_w0, &cos_w0);
    alpha = sin_w0 / (2.0 * q);
    amp = daw_pow10(gain_db / 40.0);
    if (!daw_isfinite_d(alpha) || !daw_isfinite_d(amp) || amp <= 0.0) {
        return DAW_ERR_UNSTABLE_FILTER;
    }

    switch (band_type) {
        case DAW_EQ_LPF:
            b0 = (1.0 - cos_w0) * 0.5; b1 = 1.0 - cos_w0; b2 = b0;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case DAW_EQ_HPF:
            b0 = (1.0 + cos_w0) * 0.5; b1 = -(1.0 + cos_w0); b2 = b0;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case DAW_EQ_BANDPASS:
            b0 = alpha; b1 = 0.0; b2 = -alpha;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case DAW_EQ_NOTCH:
            b0 = 1.0; b1 = -2.0 * cos_w0; b2 = 1.0;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case DAW_EQ_PEAKING:
            b0 = 1.0 + alpha * amp; b1 = -2.0 * cos_w0; b2 = 1.0 - alpha * amp;
            a0 = 1.0 + alpha / amp; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha / amp;
            break;
        case DAW_EQ_LOW_SHELF: {
            double tsa = 2.0 * daw_sqrt(amp) * alpha;
            b0 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 + tsa);
            b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos_w0);
            b2 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 - tsa);
            a0 = (amp + 1.0) + (amp - 1.0) * cos_w0 + tsa;
            a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cos_w0);
            a2 = (amp + 1.0) + (amp - 1.0) * cos_w0 - tsa;
            break;
        }
        case DAW_EQ_HIGH_SHELF: {
            double tsa = 2.0 * daw_sqrt(amp) * alpha;
            b0 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 + tsa);
            b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos_w0);
            b2 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 - tsa);
            a0 = (amp + 1.0) - (amp - 1.0) * cos_w0 + tsa;
            a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cos_w0);
            a2 = (amp + 1.0) - (amp - 1.0) * cos_w0 - tsa;
            break;
        }
        default: return DAW_ERR_OUT_OF_RANGE;
    }

    if (!daw_isfinite_d(a0) || a0 == 0.0) return DAW_ERR_ZERO_DIVISION;
    inv_a0 = 1.0 / a0;
    b0n = b0 * inv_a0; b1n = b1 * inv_a0; b2n = b2 * inv_a0;
    a1n = a1 * inv_a0; a2n = a2 * inv_a0;
    if (!daw_isfinite_d(b0n) || !daw_isfinite_d(b1n) || !daw_isfinite_d(b2n)) {
        return DAW_ERR_UNSTABLE_FILTER;
    }
    err = verify_biquad_poles(a1n, a2n, &max_radius);
    if (err != DAW_OK) return err;

    out->topology = DAW_EQ_BIQUAD_DF2T;
    out->u.biquad.b0 = b0n; out->u.biquad.b1 = b1n; out->u.biquad.b2 = b2n;
    out->u.biquad.a1 = a1n; out->u.biquad.a2 = a2n;
    out->u.biquad.max_pole_radius = max_radius;
    return DAW_OK;
}

static daw_error_t design_band_coeffs(double sample_rate_hz,
                                      const daw_eq_band_t *band,
                                      daw_eq_band_t *clean_band,
                                      daw_designed_coeffs_t *out_coeffs) {
    double freq = 0.0, q = 0.0, gain_db = 0.0;
    double nyquist_limit = DAW_NYQUIST_GUARD_RATIO * sample_rate_hz;
    daw_error_t err;

    if (band == NULL) return DAW_ERR_NULL_POINTER;
    if (!is_valid_band_type(band->band_type) || !is_valid_topology(band->topology)) {
        return DAW_ERR_OUT_OF_RANGE;
    }
    err = validate_finite(band->freq_hz, &freq);
    if (err != DAW_OK) return err;
    if (freq <= 0.0 || freq < DAW_SUBNORMAL_THRESHOLD || freq >= nyquist_limit) {
        return DAW_ERR_OUT_OF_RANGE;
    }
    err = validate_positive_nonzero(band->q, DAW_MIN_Q, DAW_MAX_Q, &q);
    if (err != DAW_OK) return err;
    err = validate_range(band->gain_db, DAW_MIN_EQ_GAIN_DB, DAW_MAX_EQ_GAIN_DB, &gain_db);
    if (err != DAW_OK) return err;

    *clean_band = *band;
    clean_band->enabled = band->enabled ? 1 : 0;
    clean_band->freq_hz = freq;
    clean_band->q = q;
    clean_band->gain_db = gain_db;

    if (band->topology == DAW_EQ_ZDF_SVF) {
        return design_svf(sample_rate_hz, band->band_type, freq, q, gain_db, out_coeffs);
    }
    return design_biquad(sample_rate_hz, band->band_type, freq, q, gain_db, out_coeffs);
}

static void free_band_slots(daw_band_slot_t *slots, size_t count, size_t channels) {
    size_t i;
    if (slots == NULL) return;
    for (i = 0u; i < count; ++i) {
        daw_secure_free(slots[i].states, channels * sizeof(daw_band_ch_state_t));
        slots[i].states = NULL;
    }
    daw_secure_free(slots, count * sizeof(daw_band_slot_t));
}

static daw_error_t build_band_slots(double sample_rate_hz,
                                    size_t channels,
                                    const daw_eq_band_t *bands,
                                    size_t band_count,
                                    daw_band_slot_t **out_slots) {
    daw_band_slot_t *slots = NULL;
    size_t i;
    daw_error_t err;

    *out_slots = NULL;
    if (band_count > DAW_MAX_EQ_BANDS) return DAW_ERR_LIMIT_EXCEEDED;
    if (band_count == 0u) return DAW_OK;
    if (bands == NULL) return DAW_ERR_NULL_POINTER;
    slots = (daw_band_slot_t *)daw_calloc_checked(band_count, sizeof(daw_band_slot_t));
    if (slots == NULL) return DAW_ERR_ALLOC;
    for (i = 0u; i < band_count; ++i) {
        err = design_band_coeffs(sample_rate_hz, &bands[i], &slots[i].config, &slots[i].coeffs);
        if (err != DAW_OK) {
            free_band_slots(slots, band_count, channels);
            return err;
        }
        slots[i].states = (daw_band_ch_state_t *)daw_calloc_checked(
            channels, sizeof(daw_band_ch_state_t));
        if (slots[i].states == NULL) {
            free_band_slots(slots, band_count, channels);
            return DAW_ERR_ALLOC;
        }
    }
    *out_slots = slots;
    return DAW_OK;
}

static daw_error_t band_process_sample(int enabled,
                                       const daw_designed_coeffs_t *coeffs,
                                       daw_band_ch_state_t *st,
                                       double x,
                                       double *out_y) {
    if (!enabled) {
        *out_y = x;
        return DAW_OK;
    }
    if (coeffs->topology == DAW_EQ_ZDF_SVF) {
        const daw_svf_coeffs_t *c = &coeffs->u.svf;
        double v3 = x - st->z2;
        double v1 = c->a1 * st->z1 + c->a2 * v3;
        double v2 = st->z2 + c->a2 * st->z1 + c->a3 * v3;
        double next_ic1 = 2.0 * v1 - st->z1;
        double next_ic2 = 2.0 * v2 - st->z2;
        double out = c->m0 * x + c->m1 * v1 + c->m2 * v2;
        if (!daw_isfinite_d(next_ic1) || !daw_isfinite_d(next_ic2) || !daw_isfinite_d(out)) {
            return DAW_ERR_NON_FINITE_OUTPUT;
        }
        st->z1 = flush_denormal_unchecked(next_ic1);
        st->z2 = flush_denormal_unchecked(next_ic2);
        *out_y = flush_denormal_unchecked(out);
        return DAW_OK;
    } else {
        const daw_biquad_coeffs_t *c = &coeffs->u.biquad;
        double out = c->b0 * x + st->z1;
        double next_s1 = c->b1 * x - c->a1 * out + st->z2;
        double next_s2 = c->b2 * x - c->a2 * out;
        if (!daw_isfinite_d(out) || !daw_isfinite_d(next_s1) || !daw_isfinite_d(next_s2)) {
            return DAW_ERR_NON_FINITE_OUTPUT;
        }
        st->z1 = flush_denormal_unchecked(next_s1);
        st->z2 = flush_denormal_unchecked(next_s2);
        *out_y = flush_denormal_unchecked(out);
        return DAW_OK;
    }
}

daw_error_t daw_parametric_eq_create(double sample_rate_hz,
                                     size_t channels,
                                     const daw_eq_band_t *bands,
                                     size_t band_count,
                                     daw_parametric_eq_t **out) {
    double sr = 0.0;
    size_t ch = 0u;
    daw_band_slot_t *slots = NULL;
    daw_parametric_eq_t *eq = NULL;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    *out = NULL;
    err = validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_OK) return err;
    err = validate_channels(channels, &ch);
    if (err != DAW_OK) return err;
    err = build_band_slots(sr, ch, bands, band_count, &slots);
    if (err != DAW_OK) return err;
    eq = (daw_parametric_eq_t *)daw_calloc_checked(1u, sizeof(daw_parametric_eq_t));
    if (eq == NULL) {
        free_band_slots(slots, band_count, ch);
        return DAW_ERR_ALLOC;
    }
    eq->sample_rate_hz = sr;
    eq->channels = ch;
    eq->band_count = band_count;
    eq->bands = slots;
    *out = eq;
    return DAW_OK;
}

void daw_parametric_eq_destroy(daw_parametric_eq_t **eq) {
    daw_parametric_eq_t *p;
    if (eq == NULL || *eq == NULL) return;
    p = *eq;
    free_band_slots(p->bands, p->band_count, p->channels);
    p->bands = NULL;
    daw_secure_free(p, sizeof(daw_parametric_eq_t));
    *eq = NULL;
}

double daw_parametric_eq_sample_rate(const daw_parametric_eq_t *eq) {
    return (eq != NULL) ? eq->sample_rate_hz : 0.0;
}

size_t daw_parametric_eq_channels(const daw_parametric_eq_t *eq) {
    return (eq != NULL) ? eq->channels : 0u;
}

size_t daw_parametric_eq_band_count(const daw_parametric_eq_t *eq) {
    return (eq != NULL) ? eq->band_count : 0u;
}

daw_error_t daw_parametric_eq_band(const daw_parametric_eq_t *eq, size_t index, daw_eq_band_t *out) {
    if (eq == NULL || out == NULL) return DAW_ERR_NULL_POINTER;
    if (index >= eq->band_count) return DAW_ERR_OUT_OF_RANGE;
    *out = eq->bands[index].config;
    return DAW_OK;
}

daw_error_t daw_parametric_eq_band_max_pole_radius(const daw_parametric_eq_t *eq,
                                                   size_t index,
                                                   double *out) {
    if (eq == NULL || out == NULL) return DAW_ERR_NULL_POINTER;
    if (index >= eq->band_count) return DAW_ERR_OUT_OF_RANGE;
    if (eq->bands[index].coeffs.topology == DAW_EQ_ZDF_SVF) {
        *out = eq->bands[index].coeffs.u.svf.max_pole_radius;
    } else {
        *out = eq->bands[index].coeffs.u.biquad.max_pole_radius;
    }
    return DAW_OK;
}

daw_error_t daw_parametric_eq_set_bands(daw_parametric_eq_t *eq,
                                        const daw_eq_band_t *bands,
                                        size_t band_count) {
    daw_band_slot_t *new_slots = NULL;
    daw_error_t err;
    if (eq == NULL) return DAW_ERR_NULL_POINTER;
    err = build_band_slots(eq->sample_rate_hz, eq->channels, bands, band_count, &new_slots);
    if (err != DAW_OK) return err;
    free_band_slots(eq->bands, eq->band_count, eq->channels);
    eq->bands = new_slots;
    eq->band_count = band_count;
    return DAW_OK;
}

daw_error_t daw_parametric_eq_set_band(daw_parametric_eq_t *eq,
                                       size_t index,
                                       const daw_eq_band_t *band) {
    daw_eq_band_t clean_band;
    daw_designed_coeffs_t coeffs;
    daw_error_t err;
    if (eq == NULL || band == NULL) return DAW_ERR_NULL_POINTER;
    if (index >= eq->band_count) return DAW_ERR_OUT_OF_RANGE;
    err = design_band_coeffs(eq->sample_rate_hz, band, &clean_band, &coeffs);
    if (err != DAW_OK) return err;
    eq->bands[index].config = clean_band;
    eq->bands[index].coeffs = coeffs;
    return DAW_OK;
}

void daw_parametric_eq_reset(daw_parametric_eq_t *eq) {
    size_t i;
    if (eq == NULL) return;
    for (i = 0u; i < eq->band_count; ++i) {
        daw_secure_zero(eq->bands[i].states, eq->channels * sizeof(daw_band_ch_state_t));
    }
}

daw_error_t daw_parametric_eq_process_sample(daw_parametric_eq_t *eq,
                                             size_t ch,
                                             double sample,
                                             double *out) {
    double x = 0.0;
    daw_band_ch_state_t staged[DAW_MAX_EQ_BANDS];
    size_t i;
    daw_error_t err;
    if (eq == NULL || out == NULL) return DAW_ERR_NULL_POINTER;
    if (ch >= eq->channels) return DAW_ERR_SHAPE_MISMATCH;
    err = validate_finite(sample, &x);
    if (err != DAW_OK) return err;
    x = flush_denormal_unchecked(x);
    for (i = 0u; i < eq->band_count; ++i) {
        staged[i] = eq->bands[i].states[ch];
        err = band_process_sample(
            eq->bands[i].config.enabled, &eq->bands[i].coeffs, &staged[i], x, &x);
        if (err != DAW_OK) return err;
    }
    for (i = 0u; i < eq->band_count; ++i) {
        eq->bands[i].states[ch] = staged[i];
    }
    *out = flush_denormal_unchecked(x);
    return DAW_OK;
}

daw_error_t daw_parametric_eq_process_block(daw_parametric_eq_t *eq,
                                            double *const *channels,
                                            size_t channel_count,
                                            size_t frames) {
    daw_error_t err;
    size_t c, f, b;
    double *staged_out = NULL;
    daw_band_ch_state_t *staged_states = NULL;
    size_t out_count = 0u, state_count = 0u;

    if (eq == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_mutable_audio_block(eq->channels, channels, channel_count, frames);
    if (err != DAW_OK) return err;
    if (frames == 0u) return DAW_OK;

    if (!daw_checked_mul_size(eq->channels, frames, &out_count)) return DAW_ERR_CHECKED_OVERFLOW;
    staged_out = (double *)daw_calloc_checked(out_count, sizeof(double));
    if (staged_out == NULL) return DAW_ERR_ALLOC;

    if (eq->band_count > 0u) {
        if (!daw_checked_mul_size(eq->band_count, eq->channels, &state_count)) {
            daw_secure_free(staged_out, out_count * sizeof(double));
            return DAW_ERR_CHECKED_OVERFLOW;
        }
        staged_states = (daw_band_ch_state_t *)daw_calloc_checked(
            state_count, sizeof(daw_band_ch_state_t));
        if (staged_states == NULL) {
            daw_secure_free(staged_out, out_count * sizeof(double));
            return DAW_ERR_ALLOC;
        }
        for (b = 0u; b < eq->band_count; ++b) {
            memcpy(&staged_states[b * eq->channels],
                   eq->bands[b].states,
                   eq->channels * sizeof(daw_band_ch_state_t));
        }
    }

    for (c = 0u; c < eq->channels; ++c) {
        double *dst_row = &staged_out[c * frames];
        for (f = 0u; f < frames; ++f) {
            double x = flush_denormal_unchecked(channels[c][f]);
            for (b = 0u; b < eq->band_count; ++b) {
                err = band_process_sample(
                    eq->bands[b].config.enabled,
                    &eq->bands[b].coeffs,
                    &staged_states[b * eq->channels + c],
                    x,
                    &x);
                if (err != DAW_OK) {
                    daw_secure_free(staged_states, state_count * sizeof(daw_band_ch_state_t));
                    daw_secure_free(staged_out, out_count * sizeof(double));
                    return err;
                }
            }
            dst_row[f] = flush_denormal_unchecked(x);
        }
    }

    for (b = 0u; b < eq->band_count; ++b) {
        memcpy(eq->bands[b].states,
               &staged_states[b * eq->channels],
               eq->channels * sizeof(daw_band_ch_state_t));
    }
    for (c = 0u; c < eq->channels; ++c) {
        memcpy(channels[c], &staged_out[c * frames], frames * sizeof(double));
    }
    daw_secure_free(staged_states, state_count * sizeof(daw_band_ch_state_t));
    daw_secure_free(staged_out, out_count * sizeof(double));
    return DAW_OK;
}

/* ================================================================== */
/* 2. VCA / RMS Compressor                                            */
/* ================================================================== */

struct daw_compressor {
    double sample_rate_hz;
    size_t channels;
    daw_compressor_config_t config;
    double attack_coeff;
    double release_coeff;
    double rms_coeff;
    double makeup_linear;
    size_t lookahead_frames;
    double *delay_lines;
    size_t delay_pos;
    double *gr_db;
    daw_scaled_power_t *rms_power;
};

static int is_valid_detection_mode(daw_detection_mode_t m) {
    return m == DAW_DETECT_PEAK || m == DAW_DETECT_RMS;
}

daw_compressor_config_t daw_compressor_config_default(void) {
    daw_compressor_config_t c;
    c.mode = DAW_DETECT_PEAK;
    c.threshold_db = -18.0;
    c.ratio = 4.0;
    c.knee_db = 6.0;
    c.attack_ms = 10.0;
    c.release_ms = 100.0;
    c.makeup_db = 0.0;
    c.lookahead_ms = 0.0;
    c.rms_window_ms = 10.0;
    c.link_channels = 1;
    return c;
}

typedef struct {
    daw_compressor_config_t config;
    double attack_coeff;
    double release_coeff;
    double rms_coeff;
    double makeup_linear;
    size_t lookahead_frames;
} validated_compressor_t;

static daw_error_t validate_compressor_config(double sample_rate_hz,
                                              const daw_compressor_config_t *in,
                                              validated_compressor_t *out) {
    daw_compressor_config_t c;
    daw_error_t err;
    if (in == NULL) return DAW_ERR_NULL_POINTER;
    if (!is_valid_detection_mode(in->mode)) return DAW_ERR_OUT_OF_RANGE;
    c = *in;
    c.link_channels = in->link_channels ? 1 : 0;

    err = validate_range(in->threshold_db, DAW_MIN_THRESHOLD_DB, DAW_MAX_THRESHOLD_DB, &c.threshold_db);
    if (err != DAW_OK) return err;
    err = validate_positive_nonzero(in->ratio, DAW_MIN_RATIO, DAW_MAX_RATIO, &c.ratio);
    if (err != DAW_OK) return err;
    err = validate_range(in->knee_db, DAW_MIN_KNEE_DB, DAW_MAX_KNEE_DB, &c.knee_db);
    if (err != DAW_OK) return err;
    err = validate_range(in->attack_ms, 0.0, DAW_MAX_ATTACK_MS, &c.attack_ms);
    if (err != DAW_OK) return err;
    err = validate_range(in->release_ms, 0.0, DAW_MAX_RELEASE_MS, &c.release_ms);
    if (err != DAW_OK) return err;
    err = validate_range(in->makeup_db, DAW_MIN_MAKEUP_DB, DAW_MAX_MAKEUP_DB, &c.makeup_db);
    if (err != DAW_OK) return err;
    err = validate_range(in->lookahead_ms, 0.0, DAW_MAX_LOOKAHEAD_MS, &c.lookahead_ms);
    if (err != DAW_OK) return err;
    err = validate_positive_nonzero(in->rms_window_ms, DAW_MIN_RMS_WINDOW_MS, DAW_MAX_RMS_WINDOW_MS, &c.rms_window_ms);
    if (err != DAW_OK) return err;

    err = daw_ms_to_samples(c.lookahead_ms, DAW_MAX_LOOKAHEAD_MS, sample_rate_hz, &out->lookahead_frames);
    if (err != DAW_OK) return err;
    out->attack_coeff = time_constant_coeff(c.attack_ms, sample_rate_hz);
    out->release_coeff = time_constant_coeff(c.release_ms, sample_rate_hz);
    out->rms_coeff = time_constant_coeff(c.rms_window_ms, sample_rate_hz);
    err = daw_db_to_linear(c.makeup_db, &out->makeup_linear);
    if (err != DAW_OK) return err;
    out->config = c;
    return DAW_OK;
}

static daw_error_t soft_knee_gain_reduction_db(double level_linear,
                                               double threshold_db,
                                               double ratio,
                                               double knee_db,
                                               double *out_gr) {
    double x_db, diff, inv_ratio_minus_one, gr;
    if (!daw_isfinite_d(level_linear)) return DAW_ERR_NON_FINITE_OUTPUT;
    if (level_linear <= 0.0) {
        *out_gr = 0.0;
        return DAW_OK;
    }
    x_db = daw_fmax(20.0 * daw_log10(level_linear), -240.0);
    diff = x_db - threshold_db;
    inv_ratio_minus_one = (1.0 / ratio) - 1.0;

    if (knee_db <= 0.0) {
        gr = (diff > 0.0) ? (inv_ratio_minus_one * diff) : 0.0;
    } else {
        double half_knee = 0.5 * knee_db;
        if (diff <= -half_knee) {
            gr = 0.0;
        } else if (diff >= half_knee) {
            gr = inv_ratio_minus_one * diff;
        } else {
            double d = diff + half_knee;
            gr = inv_ratio_minus_one * (d * d) / (2.0 * knee_db);
        }
    }
    if (!daw_isfinite_d(gr)) return DAW_ERR_NON_FINITE_OUTPUT;
    *out_gr = flush_denormal_unchecked(daw_fmin(gr, 0.0));
    return DAW_OK;
}

daw_error_t daw_compressor_create(double sample_rate_hz,
                                  size_t channels,
                                  const daw_compressor_config_t *config,
                                  daw_compressor_t **out) {
    double sr = 0.0;
    size_t ch = 0u, delay_count = 0u;
    validated_compressor_t vc;
    daw_compressor_t *comp = NULL;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    *out = NULL;

    err = validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_OK) return err;
    err = validate_channels(channels, &ch);
    if (err != DAW_OK) return err;
    err = validate_compressor_config(sr, config, &vc);
    if (err != DAW_OK) return err;

    comp = (daw_compressor_t *)daw_calloc_checked(1u, sizeof(daw_compressor_t));
    if (comp == NULL) return DAW_ERR_ALLOC;

    if (vc.lookahead_frames > 0u) {
        if (!daw_checked_mul_size(ch, vc.lookahead_frames, &delay_count)) {
            daw_secure_free(comp, sizeof(daw_compressor_t));
            return DAW_ERR_CHECKED_OVERFLOW;
        }
        comp->delay_lines = (double *)daw_calloc_checked(delay_count, sizeof(double));
        if (comp->delay_lines == NULL) {
            daw_secure_free(comp, sizeof(daw_compressor_t));
            return DAW_ERR_ALLOC;
        }
    }
    comp->gr_db = (double *)daw_calloc_checked(ch, sizeof(double));
    comp->rms_power = (daw_scaled_power_t *)daw_calloc_checked(ch, sizeof(daw_scaled_power_t));
    if (comp->gr_db == NULL || comp->rms_power == NULL) {
        daw_secure_free(comp->delay_lines, delay_count * sizeof(double));
        daw_secure_free(comp->gr_db, ch * sizeof(double));
        daw_secure_free(comp->rms_power, ch * sizeof(daw_scaled_power_t));
        daw_secure_free(comp, sizeof(daw_compressor_t));
        return DAW_ERR_ALLOC;
    }

    comp->sample_rate_hz = sr;
    comp->channels = ch;
    comp->config = vc.config;
    comp->attack_coeff = vc.attack_coeff;
    comp->release_coeff = vc.release_coeff;
    comp->rms_coeff = vc.rms_coeff;
    comp->makeup_linear = vc.makeup_linear;
    comp->lookahead_frames = vc.lookahead_frames;
    comp->delay_pos = 0u;
    *out = comp;
    return DAW_OK;
}

void daw_compressor_destroy(daw_compressor_t **comp) {
    daw_compressor_t *p;
    size_t delay_count = 0u;
    if (comp == NULL || *comp == NULL) return;
    p = *comp;
    if (p->lookahead_frames > 0u && daw_checked_mul_size(p->channels, p->lookahead_frames, &delay_count)) {
        daw_secure_free(p->delay_lines, delay_count * sizeof(double));
    } else {
        free(p->delay_lines);
    }
    daw_secure_free(p->gr_db, p->channels * sizeof(double));
    daw_secure_free(p->rms_power, p->channels * sizeof(daw_scaled_power_t));
    daw_secure_free(p, sizeof(daw_compressor_t));
    *comp = NULL;
}

double daw_compressor_sample_rate(const daw_compressor_t *comp) {
    return (comp != NULL) ? comp->sample_rate_hz : 0.0;
}

size_t daw_compressor_channels(const daw_compressor_t *comp) {
    return (comp != NULL) ? comp->channels : 0u;
}

size_t daw_compressor_lookahead_frames(const daw_compressor_t *comp) {
    return (comp != NULL) ? comp->lookahead_frames : 0u;
}

daw_error_t daw_compressor_config(const daw_compressor_t *comp, daw_compressor_config_t *out) {
    if (comp == NULL || out == NULL) return DAW_ERR_NULL_POINTER;
    *out = comp->config;
    return DAW_OK;
}

daw_error_t daw_compressor_set_config(daw_compressor_t *comp, const daw_compressor_config_t *config) {
    validated_compressor_t vc;
    daw_error_t err;
    if (comp == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_compressor_config(comp->sample_rate_hz, config, &vc);
    if (err != DAW_OK) return err;
    if (vc.lookahead_frames != comp->lookahead_frames) {
        double *new_delay = NULL;
        size_t old_count = 0u, new_count = 0u;
        if (vc.lookahead_frames > 0u) {
            if (!daw_checked_mul_size(comp->channels, vc.lookahead_frames, &new_count)) {
                return DAW_ERR_CHECKED_OVERFLOW;
            }
            new_delay = (double *)daw_calloc_checked(new_count, sizeof(double));
            if (new_delay == NULL) return DAW_ERR_ALLOC;
        }
        if (comp->lookahead_frames > 0u &&
            daw_checked_mul_size(comp->channels, comp->lookahead_frames, &old_count)) {
            daw_secure_free(comp->delay_lines, old_count * sizeof(double));
        } else {
            free(comp->delay_lines);
        }
        comp->delay_lines = new_delay;
        comp->delay_pos = 0u;
    }
    comp->config = vc.config;
    comp->attack_coeff = vc.attack_coeff;
    comp->release_coeff = vc.release_coeff;
    comp->rms_coeff = vc.rms_coeff;
    comp->makeup_linear = vc.makeup_linear;
    comp->lookahead_frames = vc.lookahead_frames;
    return DAW_OK;
}

void daw_compressor_reset(daw_compressor_t *comp) {
    size_t delay_count = 0u;
    if (comp == NULL) return;
    if (comp->lookahead_frames > 0u &&
        daw_checked_mul_size(comp->channels, comp->lookahead_frames, &delay_count)) {
        daw_secure_zero(comp->delay_lines, delay_count * sizeof(double));
    }
    comp->delay_pos = 0u;
    daw_secure_zero(comp->gr_db, comp->channels * sizeof(double));
    daw_secure_zero(comp->rms_power, comp->channels * sizeof(daw_scaled_power_t));
}

static double comp_push_pop_delay(double *delay_lines,
                                  size_t lookahead_frames,
                                  size_t delay_pos,
                                  size_t ch,
                                  double sample) {
    if (lookahead_frames == 0u) return sample;
    {
        double *line = &delay_lines[ch * lookahead_frames];
        double delayed = line[delay_pos];
        line[delay_pos] = sample;
        return delayed;
    }
}

daw_error_t daw_compressor_process_block(daw_compressor_t *comp,
                                         double *const *channels,
                                         size_t channel_count,
                                         size_t frames,
                                         const double *const *sidechain,
                                         size_t sidechain_channels,
                                         daw_compressor_telemetry_t *out_tel) {
    daw_error_t err;
    size_t out_count = 0u, delay_count = 0u, staged_delay_pos, f, c;
    double *staged_out = NULL, *staged_delay = NULL, *staged_gr = NULL;
    daw_scaled_power_t *staged_rms = NULL;
    double max_gr_db = 0.0, peak_det_amp = 0.0;

    if (comp == NULL || out_tel == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_mutable_audio_block(comp->channels, channels, channel_count, frames);
    if (err != DAW_OK) return err;
    err = validate_sidechain_block(comp->channels, channels, frames, sidechain, sidechain_channels);
    if (err != DAW_OK) return err;

    if (frames == 0u) {
        out_tel->max_gain_reduction_db = 0.0;
        out_tel->peak_detector_db = DAW_MIN_GAIN_DB;
        return DAW_OK;
    }

    if (!daw_checked_mul_size(comp->channels, frames, &out_count)) return DAW_ERR_CHECKED_OVERFLOW;
    staged_out = (double *)daw_calloc_checked(out_count, sizeof(double));
    staged_gr = (double *)daw_calloc_checked(comp->channels, sizeof(double));
    staged_rms = (daw_scaled_power_t *)daw_calloc_checked(comp->channels, sizeof(daw_scaled_power_t));
    if (staged_out == NULL || staged_gr == NULL || staged_rms == NULL) {
        daw_secure_free(staged_out, out_count * sizeof(double));
        daw_secure_free(staged_gr, comp->channels * sizeof(double));
        daw_secure_free(staged_rms, comp->channels * sizeof(daw_scaled_power_t));
        return DAW_ERR_ALLOC;
    }

    if (comp->lookahead_frames > 0u) {
        if (!daw_checked_mul_size(comp->channels, comp->lookahead_frames, &delay_count)) {
            daw_secure_free(staged_out, out_count * sizeof(double));
            daw_secure_free(staged_gr, comp->channels * sizeof(double));
            daw_secure_free(staged_rms, comp->channels * sizeof(daw_scaled_power_t));
            return DAW_ERR_CHECKED_OVERFLOW;
        }
        staged_delay = (double *)daw_calloc_checked(delay_count, sizeof(double));
        if (staged_delay == NULL) {
            daw_secure_free(staged_out, out_count * sizeof(double));
            daw_secure_free(staged_gr, comp->channels * sizeof(double));
            daw_secure_free(staged_rms, comp->channels * sizeof(daw_scaled_power_t));
            return DAW_ERR_ALLOC;
        }
        memcpy(staged_delay, comp->delay_lines, delay_count * sizeof(double));
    }

    for (c = 0u; c < comp->channels; ++c) {
        memcpy(&staged_out[c * frames], channels[c], frames * sizeof(double));
    }
    memcpy(staged_gr, comp->gr_db, comp->channels * sizeof(double));
    memcpy(staged_rms, comp->rms_power, comp->channels * sizeof(daw_scaled_power_t));
    staged_delay_pos = comp->delay_pos;

    for (f = 0u; f < frames; ++f) {
        if (comp->config.link_channels) {
            double sc_amp = 0.0, det_level = 0.0, target_gr = 0.0, coeff, gr, lin_gain = 0.0;
            daw_scaled_sq_accum_t frame_sq = {0.0, 0.0};
            size_t sc_count = (sidechain != NULL) ? sidechain_channels : comp->channels;

            for (c = 0u; c < sc_count; ++c) {
                double s = (sidechain != NULL)
                               ? flush_denormal_unchecked(sidechain[c][f])
                               : flush_denormal_unchecked(staged_out[c * frames + f]);
                double a = daw_fabs(s);
                if (a > sc_amp) sc_amp = a;
                sq_accum_add_sample(&frame_sq, s);
            }
            if (comp->config.mode == DAW_DETECT_PEAK) {
                det_level = sc_amp;
            } else {
                daw_scaled_power_t mean_pwr = sq_accum_mean_power(&frame_sq, sc_count);
                err = scaled_power_ema_step(&staged_rms[0], comp->rms_coeff, mean_pwr, &det_level);
                if (err != DAW_OK) goto fail_cleanup;
            }
            if (det_level > peak_det_amp) peak_det_amp = det_level;

            err = soft_knee_gain_reduction_db(
                det_level, comp->config.threshold_db, comp->config.ratio, comp->config.knee_db, &target_gr);
            if (err != DAW_OK) goto fail_cleanup;

            coeff = (target_gr < staged_gr[0]) ? comp->attack_coeff : comp->release_coeff;
            gr = daw_fmin(flush_denormal_unchecked(coeff * staged_gr[0] + (1.0 - coeff) * target_gr), 0.0);
            staged_gr[0] = gr;
            if (gr < max_gr_db) max_gr_db = gr;

            err = daw_db_to_linear(gr, &lin_gain);
            if (err != DAW_OK) goto fail_cleanup;
            lin_gain *= comp->makeup_linear;
            if (!daw_isfinite_d(lin_gain)) {
                err = DAW_ERR_NON_FINITE_OUTPUT;
                goto fail_cleanup;
            }

            for (c = 0u; c < comp->channels; ++c) {
                double in_s = flush_denormal_unchecked(staged_out[c * frames + f]);
                double dry = comp_push_pop_delay(
                    staged_delay, comp->lookahead_frames, staged_delay_pos, c, in_s);
                double out_s = dry * lin_gain;
                if (!daw_isfinite_d(out_s)) {
                    err = DAW_ERR_NON_FINITE_OUTPUT;
                    goto fail_cleanup;
                }
                staged_out[c * frames + f] = flush_denormal_unchecked(out_s);
            }
        } else {
            for (c = 0u; c < comp->channels; ++c) {
                double in_s = flush_denormal_unchecked(staged_out[c * frames + f]);
                double sc_s = (sidechain != NULL)
                                  ? flush_denormal_unchecked(sidechain[(sidechain_channels == 1u) ? 0u : c][f])
                                  : in_s;
                double det_level = 0.0, target_gr = 0.0, coeff, gr, lin_gain = 0.0, dry, out_s;

                if (comp->config.mode == DAW_DETECT_PEAK) {
                    det_level = daw_fabs(sc_s);
                } else {
                    daw_scaled_sq_accum_t frame_sq = {0.0, 0.0};
                    daw_scaled_power_t mean_pwr;
                    sq_accum_add_sample(&frame_sq, sc_s);
                    mean_pwr = sq_accum_mean_power(&frame_sq, 1u);
                    err = scaled_power_ema_step(&staged_rms[c], comp->rms_coeff, mean_pwr, &det_level);
                    if (err != DAW_OK) goto fail_cleanup;
                }
                if (det_level > peak_det_amp) peak_det_amp = det_level;

                err = soft_knee_gain_reduction_db(
                    det_level, comp->config.threshold_db, comp->config.ratio, comp->config.knee_db, &target_gr);
                if (err != DAW_OK) goto fail_cleanup;

                coeff = (target_gr < staged_gr[c]) ? comp->attack_coeff : comp->release_coeff;
                gr = daw_fmin(flush_denormal_unchecked(coeff * staged_gr[c] + (1.0 - coeff) * target_gr), 0.0);
                staged_gr[c] = gr;
                if (gr < max_gr_db) max_gr_db = gr;

                err = daw_db_to_linear(gr, &lin_gain);
                if (err != DAW_OK) goto fail_cleanup;
                lin_gain *= comp->makeup_linear;
                if (!daw_isfinite_d(lin_gain)) {
                    err = DAW_ERR_NON_FINITE_OUTPUT;
                    goto fail_cleanup;
                }
                dry = comp_push_pop_delay(
                    staged_delay, comp->lookahead_frames, staged_delay_pos, c, in_s);
                out_s = dry * lin_gain;
                if (!daw_isfinite_d(out_s)) {
                    err = DAW_ERR_NON_FINITE_OUTPUT;
                    goto fail_cleanup;
                }
                staged_out[c * frames + f] = flush_denormal_unchecked(out_s);
            }
        }
        if (comp->lookahead_frames > 0u) {
            staged_delay_pos = (staged_delay_pos + 1u) % comp->lookahead_frames;
        }
    }

    err = daw_linear_to_db_floored(peak_det_amp, DAW_MIN_GAIN_DB, &out_tel->peak_detector_db);
    if (err != DAW_OK) goto fail_cleanup;
    out_tel->max_gain_reduction_db = flush_denormal_unchecked(max_gr_db);

    if (comp->lookahead_frames > 0u) {
        memcpy(comp->delay_lines, staged_delay, delay_count * sizeof(double));
        comp->delay_pos = staged_delay_pos;
    }
    memcpy(comp->gr_db, staged_gr, comp->channels * sizeof(double));
    memcpy(comp->rms_power, staged_rms, comp->channels * sizeof(daw_scaled_power_t));
    for (c = 0u; c < comp->channels; ++c) {
        memcpy(channels[c], &staged_out[c * frames], frames * sizeof(double));
    }
    err = DAW_OK;

fail_cleanup:
    daw_secure_free(staged_delay, delay_count * sizeof(double));
    daw_secure_free(staged_gr, comp->channels * sizeof(double));
    daw_secure_free(staged_rms, comp->channels * sizeof(daw_scaled_power_t));
    daw_secure_free(staged_out, out_count * sizeof(double));
    return err;
}

/* ================================================================== */
/* 3. Brickwall Lookahead True-Peak Limiter                           */
/* ================================================================== */

typedef struct {
    uint64_t idx;
    double gain;
} daw_gain_entry_t;

typedef struct {
    daw_gain_entry_t *buf;
    size_t cap;
    size_t head;
    size_t len;
} daw_gain_deque_t;

typedef struct {
    double h[3];
} daw_tp_hist_t;

struct daw_lookahead_limiter {
    double sample_rate_hz;
    size_t channels;
    daw_limiter_config_t config;
    double ceiling_linear;
    size_t lookahead_frames;
    double release_coeff;
    double *delay_lines;
    size_t delay_pos;
    daw_tp_hist_t *in_tp_hist;
    daw_tp_hist_t *out_tp_hist;
    size_t window_slots;
    daw_gain_deque_t *gain_windows;
    double *gain_envelopes;
    uint64_t sample_counter;
};

daw_limiter_config_t daw_limiter_config_default(void) {
    daw_limiter_config_t c;
    c.ceiling_db = -1.0;
    c.lookahead_ms = 5.0;
    c.release_ms = 50.0;
    c.link_channels = 1;
    return c;
}

typedef struct {
    daw_limiter_config_t config;
    double ceiling_linear;
    size_t lookahead_frames;
    double release_coeff;
} validated_limiter_t;

static daw_error_t validate_limiter_config(double sample_rate_hz,
                                           const daw_limiter_config_t *in,
                                           validated_limiter_t *out) {
    daw_limiter_config_t c;
    daw_error_t err;
    if (in == NULL) return DAW_ERR_NULL_POINTER;
    c = *in;
    c.link_channels = in->link_channels ? 1 : 0;

    err = validate_range(in->ceiling_db, DAW_MIN_CEILING_DB, DAW_MAX_CEILING_DB, &c.ceiling_db);
    if (err != DAW_OK) return err;
    err = validate_range(in->lookahead_ms, 0.0, DAW_MAX_LOOKAHEAD_MS, &c.lookahead_ms);
    if (err != DAW_OK) return err;
    err = validate_range(in->release_ms, 0.0, DAW_MAX_RELEASE_MS, &c.release_ms);
    if (err != DAW_OK) return err;

    err = daw_db_to_linear(c.ceiling_db, &out->ceiling_linear);
    if (err != DAW_OK) return err;
    if (!(0.0 < out->ceiling_linear && out->ceiling_linear <= 1.0)) return DAW_ERR_OUT_OF_RANGE;
    err = daw_ms_to_samples(c.lookahead_ms, DAW_MAX_LOOKAHEAD_MS, sample_rate_hz, &out->lookahead_frames);
    if (err != DAW_OK) return err;
    out->release_coeff = time_constant_coeff(c.release_ms, sample_rate_hz);
    out->config = c;
    return DAW_OK;
}

static double push_sliding_min(daw_gain_deque_t *w,
                               uint64_t sample_idx,
                               size_t lookahead_frames,
                               double req_gain) {
    uint64_t start;
    if (lookahead_frames == 0u) return req_gain;
    while (w->len > 0u) {
        size_t back_pos = (w->head + w->len - 1u) % w->cap;
        if (w->buf[back_pos].gain >= req_gain) {
            w->len -= 1u;
        } else {
            break;
        }
    }
    {
        size_t ins_pos = (w->head + w->len) % w->cap;
        w->buf[ins_pos].idx = sample_idx;
        w->buf[ins_pos].gain = req_gain;
        w->len += 1u;
    }
    start = (sample_idx >= (uint64_t)lookahead_frames)
                ? (sample_idx - (uint64_t)lookahead_frames)
                : 0u;
    while (w->len > 0u) {
        if (w->buf[w->head].idx < start) {
            w->head = (w->head + 1u) % w->cap;
            w->len -= 1u;
        } else {
            break;
        }
    }
    return (w->len > 0u) ? w->buf[w->head].gain : 1.0;
}

static double update_limiter_envelope(double *envelope, double target_gain, double release_coeff) {
    if (target_gain <= *envelope) {
        *envelope = target_gain;
    } else {
        *envelope = daw_fmin(target_gain + release_coeff * (*envelope - target_gain), 1.0);
    }
    *envelope = daw_clamp(*envelope, 0.0, 1.0);
    return *envelope;
}

static double constrain_true_peak_gain(double a, double b, double ceiling) {
    double raw;
    if (b == 0.0) return 1.0;
    if (daw_fabs(a) > ceiling) return 0.0;
    raw = (b > 0.0) ? ((ceiling - a) / b) : ((-ceiling - a) / b);
    if (daw_isfinite_d(raw)) return daw_clamp(raw, 0.0, 1.0);
    return 1.0;
}

static double closed_form_channel_gain(double u,
                                       const daw_tp_hist_t *out_hist,
                                       double ceiling,
                                       size_t frame_idx,
                                       double initial_gain) {
    double abs_u = daw_fabs(u);
    double g, h0 = out_hist->h[0], h1 = out_hist->h[1], h2 = out_hist->h[2];
    size_t p;
    if (abs_u == 0.0) return initial_gain;
    g = daw_fmin(initial_gain, daw_clamp(ceiling / abs_u, 0.0, 1.0));
    for (p = 0u; p < 3u; ++p) {
        const double *c = DAW_TRUE_PEAK_PHASES[p];
        g = daw_fmin(g, constrain_true_peak_gain(c[0] * h0 + c[1] * h1 + c[2] * h2, c[3] * u, ceiling));
        g = daw_fmin(g, constrain_true_peak_gain(c[0] * h1 + c[1] * h2, c[2] * u, ceiling));
        g = daw_fmin(g, constrain_true_peak_gain(c[0] * h2, c[1] * u, ceiling));
        if (frame_idx == 1u) {
            g = daw_fmin(g, constrain_true_peak_gain(c[1] * h2, c[2] * u, ceiling));
        } else if (frame_idx == 2u) {
            g = daw_fmin(g, constrain_true_peak_gain(c[1] * h1 + c[2] * h2, c[3] * u, ceiling));
        }
    }
    return daw_clamp(g, 0.0, 1.0);
}

static void free_gain_windows(daw_gain_deque_t *windows, size_t count) {
    size_t i;
    if (windows == NULL) return;
    for (i = 0u; i < count; ++i) {
        daw_secure_free(windows[i].buf, windows[i].cap * sizeof(daw_gain_entry_t));
        windows[i].buf = NULL;
    }
    daw_secure_free(windows, count * sizeof(daw_gain_deque_t));
}

daw_error_t daw_limiter_create(double sample_rate_hz,
                               size_t channels,
                               const daw_limiter_config_t *config,
                               daw_lookahead_limiter_t **out) {
    double sr = 0.0;
    size_t ch = 0u, delay_count = 0u, cap, i;
    validated_limiter_t vl;
    daw_lookahead_limiter_t *lim = NULL;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    *out = NULL;
    err = validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_OK) return err;
    err = validate_channels(channels, &ch);
    if (err != DAW_OK) return err;
    err = validate_limiter_config(sr, config, &vl);
    if (err != DAW_OK) return err;

    lim = (daw_lookahead_limiter_t *)daw_calloc_checked(1u, sizeof(daw_lookahead_limiter_t));
    if (lim == NULL) return DAW_ERR_ALLOC;

    if (vl.lookahead_frames > 0u) {
        if (!daw_checked_mul_size(ch, vl.lookahead_frames, &delay_count)) {
            daw_secure_free(lim, sizeof(daw_lookahead_limiter_t));
            return DAW_ERR_CHECKED_OVERFLOW;
        }
        lim->delay_lines = (double *)daw_calloc_checked(delay_count, sizeof(double));
        if (lim->delay_lines == NULL) {
            daw_secure_free(lim, sizeof(daw_lookahead_limiter_t));
            return DAW_ERR_ALLOC;
        }
    }

    lim->window_slots = vl.config.link_channels ? 1u : ch;
    cap = vl.lookahead_frames + 1u;
    lim->in_tp_hist = (daw_tp_hist_t *)daw_calloc_checked(ch, sizeof(daw_tp_hist_t));
    lim->out_tp_hist = (daw_tp_hist_t *)daw_calloc_checked(ch, sizeof(daw_tp_hist_t));
    lim->gain_windows = (daw_gain_deque_t *)daw_calloc_checked(
        lim->window_slots, sizeof(daw_gain_deque_t));
    lim->gain_envelopes = (double *)daw_calloc_checked(lim->window_slots, sizeof(double));
    if (lim->in_tp_hist == NULL || lim->out_tp_hist == NULL ||
        lim->gain_windows == NULL || lim->gain_envelopes == NULL) {
        goto fail_alloc;
    }

    for (i = 0u; i < lim->window_slots; ++i) {
        lim->gain_windows[i].cap = cap;
        lim->gain_windows[i].buf = (daw_gain_entry_t *)daw_calloc_checked(
            cap, sizeof(daw_gain_entry_t));
        if (lim->gain_windows[i].buf == NULL) goto fail_alloc;
        lim->gain_envelopes[i] = 1.0;
    }

    lim->sample_rate_hz = sr;
    lim->channels = ch;
    lim->config = vl.config;
    lim->ceiling_linear = vl.ceiling_linear;
    lim->lookahead_frames = vl.lookahead_frames;
    lim->release_coeff = vl.release_coeff;
    lim->delay_pos = 0u;
    lim->sample_counter = 0u;
    *out = lim;
    return DAW_OK;

fail_alloc:
    daw_secure_free(lim->delay_lines, delay_count * sizeof(double));
    daw_secure_free(lim->in_tp_hist, ch * sizeof(daw_tp_hist_t));
    daw_secure_free(lim->out_tp_hist, ch * sizeof(daw_tp_hist_t));
    free_gain_windows(lim->gain_windows, lim->window_slots);
    daw_secure_free(lim->gain_envelopes, lim->window_slots * sizeof(double));
    daw_secure_free(lim, sizeof(daw_lookahead_limiter_t));
    return DAW_ERR_ALLOC;
}

void daw_limiter_destroy(daw_lookahead_limiter_t **lim) {
    daw_lookahead_limiter_t *p;
    size_t delay_count = 0u;
    if (lim == NULL || *lim == NULL) return;
    p = *lim;
    if (p->lookahead_frames > 0u && daw_checked_mul_size(p->channels, p->lookahead_frames, &delay_count)) {
        daw_secure_free(p->delay_lines, delay_count * sizeof(double));
    } else {
        free(p->delay_lines);
    }
    daw_secure_free(p->in_tp_hist, p->channels * sizeof(daw_tp_hist_t));
    daw_secure_free(p->out_tp_hist, p->channels * sizeof(daw_tp_hist_t));
    free_gain_windows(p->gain_windows, p->window_slots);
    daw_secure_free(p->gain_envelopes, p->window_slots * sizeof(double));
    daw_secure_free(p, sizeof(daw_lookahead_limiter_t));
    *lim = NULL;
}

double daw_limiter_sample_rate(const daw_lookahead_limiter_t *lim) {
    return (lim != NULL) ? lim->sample_rate_hz : 0.0;
}

size_t daw_limiter_channels(const daw_lookahead_limiter_t *lim) {
    return (lim != NULL) ? lim->channels : 0u;
}

double daw_limiter_ceiling_linear(const daw_lookahead_limiter_t *lim) {
    return (lim != NULL) ? lim->ceiling_linear : 0.0;
}

size_t daw_limiter_lookahead_frames(const daw_lookahead_limiter_t *lim) {
    return (lim != NULL) ? lim->lookahead_frames : 0u;
}

daw_error_t daw_limiter_config(const daw_lookahead_limiter_t *lim, daw_limiter_config_t *out) {
    if (lim == NULL || out == NULL) return DAW_ERR_NULL_POINTER;
    *out = lim->config;
    return DAW_OK;
}

void daw_limiter_reset(daw_lookahead_limiter_t *lim) {
    size_t delay_count = 0u, i;
    if (lim == NULL) return;
    if (lim->lookahead_frames > 0u &&
        daw_checked_mul_size(lim->channels, lim->lookahead_frames, &delay_count)) {
        daw_secure_zero(lim->delay_lines, delay_count * sizeof(double));
    }
    lim->delay_pos = 0u;
    daw_secure_zero(lim->in_tp_hist, lim->channels * sizeof(daw_tp_hist_t));
    daw_secure_zero(lim->out_tp_hist, lim->channels * sizeof(daw_tp_hist_t));
    for (i = 0u; i < lim->window_slots; ++i) {
        daw_secure_zero(lim->gain_windows[i].buf, lim->gain_windows[i].cap * sizeof(daw_gain_entry_t));
        lim->gain_windows[i].head = 0u;
        lim->gain_windows[i].len = 0u;
        lim->gain_envelopes[i] = 1.0;
    }
    lim->sample_counter = 0u;
}

daw_error_t daw_limiter_process_block(daw_lookahead_limiter_t *lim,
                                      double *const *channels,
                                      size_t channel_count,
                                      size_t frames,
                                      daw_limiter_telemetry_t *out_tel) {
    daw_error_t err;
    size_t out_count = 0u, delay_count = 0u, staged_delay_pos, num_ch, f, c;
    uint64_t staged_counter;
    double *staged_out = NULL, *staged_delay = NULL, *staged_envs = NULL;
    daw_tp_hist_t *staged_in_hist = NULL, *staged_out_hist = NULL;
    daw_gain_deque_t *staged_windows = NULL;
    double input_true_peak = 0.0, output_peak = 0.0, min_gain_applied = 1.0, ceiling;
    size_t limited_samples = 0u;

    if (lim == NULL || out_tel == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_mutable_audio_block(lim->channels, channels, channel_count, frames);
    if (err != DAW_OK) return err;

    if (frames == 0u) {
        out_tel->input_true_peak = 0.0;
        out_tel->output_peak = 0.0;
        out_tel->min_gain_applied = 1.0;
        out_tel->limited_samples = 0u;
        return DAW_OK;
    }

    ceiling = lim->ceiling_linear;
    num_ch = lim->channels;
    if (!daw_checked_mul_size(num_ch, frames, &out_count)) return DAW_ERR_CHECKED_OVERFLOW;
    staged_out = (double *)daw_calloc_checked(out_count, sizeof(double));
    staged_in_hist = (daw_tp_hist_t *)daw_calloc_checked(num_ch, sizeof(daw_tp_hist_t));
    staged_out_hist = (daw_tp_hist_t *)daw_calloc_checked(num_ch, sizeof(daw_tp_hist_t));
    staged_windows = (daw_gain_deque_t *)daw_calloc_checked(lim->window_slots, sizeof(daw_gain_deque_t));
    staged_envs = (double *)daw_calloc_checked(lim->window_slots, sizeof(double));
    if (staged_out == NULL || staged_in_hist == NULL || staged_out_hist == NULL ||
        staged_windows == NULL || staged_envs == NULL) {
        goto fail_alloc;
    }
    for (c = 0u; c < lim->window_slots; ++c) {
        size_t cap = lim->gain_windows[c].cap;
        staged_windows[c].cap = cap;
        staged_windows[c].head = lim->gain_windows[c].head;
        staged_windows[c].len = lim->gain_windows[c].len;
        staged_windows[c].buf = (daw_gain_entry_t *)daw_calloc_checked(cap, sizeof(daw_gain_entry_t));
        if (staged_windows[c].buf == NULL) goto fail_alloc;
        memcpy(staged_windows[c].buf, lim->gain_windows[c].buf, cap * sizeof(daw_gain_entry_t));
    }
    if (lim->lookahead_frames > 0u) {
        if (!daw_checked_mul_size(num_ch, lim->lookahead_frames, &delay_count)) goto fail_alloc;
        staged_delay = (double *)daw_calloc_checked(delay_count, sizeof(double));
        if (staged_delay == NULL) goto fail_alloc;
        memcpy(staged_delay, lim->delay_lines, delay_count * sizeof(double));
    }

    for (c = 0u; c < num_ch; ++c) {
        memcpy(&staged_out[c * frames], channels[c], frames * sizeof(double));
    }
    memcpy(staged_in_hist, lim->in_tp_hist, num_ch * sizeof(daw_tp_hist_t));
    memcpy(staged_out_hist, lim->out_tp_hist, num_ch * sizeof(daw_tp_hist_t));
    memcpy(staged_envs, lim->gain_envelopes, lim->window_slots * sizeof(double));
    staged_delay_pos = lim->delay_pos;
    staged_counter = lim->sample_counter;

    for (f = 0u; f < frames; ++f) {
        double ch_tp[DAW_MAX_CHANNELS];
        double out_samples[DAW_MAX_CHANNELS];
        double frame_tp = 0.0;

        for (c = 0u; c < num_ch; ++c) {
            double s = flush_denormal_unchecked(staged_out[c * frames + f]);
            double h0 = staged_in_hist[c].h[0], h1 = staged_in_hist[c].h[1], h2 = staged_in_hist[c].h[2];
            double tp = daw_fabs(s);
            double w1[4], w2[4];
            w1[0] = h0; w1[1] = h1; w1[2] = h2; w1[3] = s;
            w2[0] = h1; w2[1] = h2; w2[2] = s;  w2[3] = 0.0;
            tp = daw_fmax(tp, eval_polyphase_window_saturating(w1));
            tp = daw_fmax(tp, eval_polyphase_window_saturating(w2));
            if (f == 1u) {
                double wb[4];
                wb[0] = 0.0; wb[1] = h2; wb[2] = s; wb[3] = 0.0;
                tp = daw_fmax(tp, eval_polyphase_window_saturating(wb));
            } else if (f == 2u) {
                double wb[4];
                wb[0] = 0.0; wb[1] = h1; wb[2] = h2; wb[3] = s;
                tp = daw_fmax(tp, eval_polyphase_window_saturating(wb));
            }
            staged_in_hist[c].h[0] = h1; staged_in_hist[c].h[1] = h2; staged_in_hist[c].h[2] = s;
            ch_tp[c] = tp;
            if (tp > frame_tp) frame_tp = tp;

            if (lim->lookahead_frames > 0u) {
                double *line = &staged_delay[c * lim->lookahead_frames];
                out_samples[c] = line[staged_delay_pos];
                line[staged_delay_pos] = s;
            } else {
                out_samples[c] = s;
            }
        }
        if (frame_tp > input_true_peak) input_true_peak = frame_tp;

        if (lim->config.link_channels) {
            double req_gain = (frame_tp > ceiling) ? daw_clamp(ceiling / frame_tp, 0.0, 1.0) : 1.0;
            double target_gain = push_sliding_min(
                &staged_windows[0], staged_counter, lim->lookahead_frames, req_gain);
            double env = update_limiter_envelope(&staged_envs[0], target_gain, lim->release_coeff);
            double g_frame = env;
            for (c = 0u; c < num_ch; ++c) {
                double g_c = closed_form_channel_gain(
                    out_samples[c], &staged_out_hist[c], ceiling, f, g_frame);
                if (g_c < g_frame) g_frame = g_c;
            }
            g_frame = daw_clamp(g_frame, 0.0, 1.0);
            if (g_frame < min_gain_applied) min_gain_applied = g_frame;
            for (c = 0u; c < num_ch; ++c) {
                double u = out_samples[c], scaled, clean, a;
                if (g_frame < 1.0 && daw_fabs(u) > 0.0) limited_samples += 1u;
                scaled = daw_clamp(u * g_frame, -ceiling, ceiling);
                clean = flush_denormal_unchecked(scaled);
                staged_out[c * frames + f] = clean;
                staged_out_hist[c].h[0] = staged_out_hist[c].h[1];
                staged_out_hist[c].h[1] = staged_out_hist[c].h[2];
                staged_out_hist[c].h[2] = clean;
                a = daw_fabs(clean);
                if (a > output_peak) output_peak = a;
            }
        } else {
            for (c = 0u; c < num_ch; ++c) {
                double u = out_samples[c];
                double req_gain = (ch_tp[c] > ceiling) ? daw_clamp(ceiling / ch_tp[c], 0.0, 1.0) : 1.0;
                double target_gain = push_sliding_min(
                    &staged_windows[c], staged_counter, lim->lookahead_frames, req_gain);
                double env = update_limiter_envelope(&staged_envs[c], target_gain, lim->release_coeff);
                double g_ch = daw_clamp(
                    closed_form_channel_gain(u, &staged_out_hist[c], ceiling, f, env), 0.0, 1.0);
                double scaled, clean, a;
                if (g_ch < min_gain_applied) min_gain_applied = g_ch;
                if (g_ch < 1.0 && daw_fabs(u) > 0.0) limited_samples += 1u;
                scaled = daw_clamp(u * g_ch, -ceiling, ceiling);
                clean = flush_denormal_unchecked(scaled);
                staged_out[c * frames + f] = clean;
                staged_out_hist[c].h[0] = staged_out_hist[c].h[1];
                staged_out_hist[c].h[1] = staged_out_hist[c].h[2];
                staged_out_hist[c].h[2] = clean;
                a = daw_fabs(clean);
                if (a > output_peak) output_peak = a;
            }
        }
        if (lim->lookahead_frames > 0u) {
            staged_delay_pos = (staged_delay_pos + 1u) % lim->lookahead_frames;
        }
        if (staged_counter < UINT64_MAX) staged_counter += 1u;
    }

    if (lim->lookahead_frames > 0u) {
        memcpy(lim->delay_lines, staged_delay, delay_count * sizeof(double));
        lim->delay_pos = staged_delay_pos;
    }
    memcpy(lim->in_tp_hist, staged_in_hist, num_ch * sizeof(daw_tp_hist_t));
    memcpy(lim->out_tp_hist, staged_out_hist, num_ch * sizeof(daw_tp_hist_t));
    for (c = 0u; c < lim->window_slots; ++c) {
        size_t cap = lim->gain_windows[c].cap;
        memcpy(lim->gain_windows[c].buf, staged_windows[c].buf, cap * sizeof(daw_gain_entry_t));
        lim->gain_windows[c].head = staged_windows[c].head;
        lim->gain_windows[c].len = staged_windows[c].len;
    }
    memcpy(lim->gain_envelopes, staged_envs, lim->window_slots * sizeof(double));
    lim->sample_counter = staged_counter;
    for (c = 0u; c < num_ch; ++c) {
        memcpy(channels[c], &staged_out[c * frames], frames * sizeof(double));
    }

    out_tel->input_true_peak = flush_denormal_unchecked(input_true_peak);
    out_tel->output_peak = flush_denormal_unchecked(output_peak);
    out_tel->min_gain_applied = flush_denormal_unchecked(min_gain_applied);
    out_tel->limited_samples = limited_samples;
    err = DAW_OK;
    goto ok_cleanup;

fail_alloc:
    err = DAW_ERR_ALLOC;

ok_cleanup:
    daw_secure_free(staged_delay, delay_count * sizeof(double));
    daw_secure_free(staged_in_hist, num_ch * sizeof(daw_tp_hist_t));
    daw_secure_free(staged_out_hist, num_ch * sizeof(daw_tp_hist_t));
    free_gain_windows(staged_windows, lim->window_slots);
    daw_secure_free(staged_envs, lim->window_slots * sizeof(double));
    daw_secure_free(staged_out, out_count * sizeof(double));
    return err;
}

/* ================================================================== */
/* 4. Noise Gate / Downward Expander                                  */
/* ================================================================== */

typedef struct {
    daw_gate_state_t state;
    size_t hold_remaining;
    double gain_db;
} daw_gate_channel_t;

struct daw_noise_gate {
    double sample_rate_hz;
    size_t channels;
    daw_gate_config_t config;
    double close_threshold_db;
    double attack_coeff;
    double release_coeff;
    size_t hold_samples;
    daw_gate_channel_t *detectors;
};

daw_gate_config_t daw_gate_config_default(void) {
    daw_gate_config_t c;
    c.threshold_db = -40.0;
    c.ratio = 10.0;
    c.hysteresis_db = 4.0;
    c.attack_ms = 1.0;
    c.hold_ms = 50.0;
    c.release_ms = 100.0;
    c.floor_db = -80.0;
    c.link_channels = 1;
    return c;
}

typedef struct {
    daw_gate_config_t config;
    double close_threshold_db;
    double attack_coeff;
    double release_coeff;
    size_t hold_samples;
} validated_gate_t;

static daw_error_t validate_gate_config(double sample_rate_hz,
                                        const daw_gate_config_t *in,
                                        validated_gate_t *out) {
    daw_gate_config_t c;
    daw_error_t err;
    if (in == NULL) return DAW_ERR_NULL_POINTER;
    c = *in;
    c.link_channels = in->link_channels ? 1 : 0;

    err = validate_range(in->threshold_db, DAW_MIN_THRESHOLD_DB, 0.0, &c.threshold_db);
    if (err != DAW_OK) return err;
    err = validate_positive_nonzero(in->ratio, DAW_MIN_RATIO, DAW_MAX_RATIO, &c.ratio);
    if (err != DAW_OK) return err;
    err = validate_range(in->hysteresis_db, DAW_MIN_HYSTERESIS_DB, DAW_MAX_HYSTERESIS_DB, &c.hysteresis_db);
    if (err != DAW_OK) return err;
    err = validate_range(in->attack_ms, 0.0, DAW_MAX_ATTACK_MS, &c.attack_ms);
    if (err != DAW_OK) return err;
    err = validate_range(in->hold_ms, 0.0, DAW_MAX_HOLD_MS, &c.hold_ms);
    if (err != DAW_OK) return err;
    err = validate_range(in->release_ms, 0.0, DAW_MAX_RELEASE_MS, &c.release_ms);
    if (err != DAW_OK) return err;
    err = validate_range(in->floor_db, DAW_MIN_GATE_FLOOR_DB, DAW_MAX_GATE_FLOOR_DB, &c.floor_db);
    if (err != DAW_OK) return err;

    out->close_threshold_db = c.threshold_db - c.hysteresis_db;
    out->attack_coeff = time_constant_coeff(c.attack_ms, sample_rate_hz);
    out->release_coeff = time_constant_coeff(c.release_ms, sample_rate_hz);
    err = daw_ms_to_samples(c.hold_ms, DAW_MAX_HOLD_MS, sample_rate_hz, &out->hold_samples);
    if (err != DAW_OK) return err;
    out->config = c;
    return DAW_OK;
}

static double expander_gain_db(double level_db, double threshold_db, double ratio, double floor_db) {
    double diff = level_db - threshold_db;
    if (diff >= 0.0) return 0.0;
    return daw_clamp((ratio - 1.0) * diff, floor_db, 0.0);
}

static daw_error_t gate_step_detector(const daw_noise_gate_t *gate,
                                      daw_gate_channel_t *det,
                                      double amp,
                                      double *out_gain_db) {
    double level_db, target_gain_db = 0.0, coeff, next_gain;
    level_db = (amp <= 0.0) ? -240.0 : daw_fmax(20.0 * daw_log10(amp), -240.0);
    if (!daw_isfinite_d(level_db)) return DAW_ERR_NON_FINITE_OUTPUT;

    switch (det->state) {
        case DAW_GATE_OPEN:
            if (level_db >= gate->close_threshold_db) {
                det->hold_remaining = gate->hold_samples;
                target_gain_db = 0.0;
            } else if (det->hold_remaining > 0u) {
                det->state = DAW_GATE_HOLD;
                det->hold_remaining -= 1u;
                target_gain_db = 0.0;
            } else {
                det->state = DAW_GATE_CLOSED;
                target_gain_db = expander_gain_db(
                    level_db, gate->close_threshold_db, gate->config.ratio, gate->config.floor_db);
            }
            break;
        case DAW_GATE_HOLD:
            if (level_db >= gate->close_threshold_db) {
                det->state = DAW_GATE_OPEN;
                det->hold_remaining = gate->hold_samples;
                target_gain_db = 0.0;
            } else if (det->hold_remaining > 0u) {
                det->hold_remaining -= 1u;
                target_gain_db = 0.0;
            } else {
                det->state = DAW_GATE_CLOSED;
                target_gain_db = expander_gain_db(
                    level_db, gate->close_threshold_db, gate->config.ratio, gate->config.floor_db);
            }
            break;
        case DAW_GATE_CLOSED:
        default:
            if (level_db >= gate->config.threshold_db) {
                det->state = DAW_GATE_OPEN;
                det->hold_remaining = gate->hold_samples;
                target_gain_db = 0.0;
            } else {
                target_gain_db = expander_gain_db(
                    level_db, gate->config.threshold_db, gate->config.ratio, gate->config.floor_db);
            }
            break;
    }

    coeff = (target_gain_db > det->gain_db) ? gate->attack_coeff : gate->release_coeff;
    next_gain = daw_clamp(
        flush_denormal_unchecked(coeff * det->gain_db + (1.0 - coeff) * target_gain_db),
        gate->config.floor_db,
        0.0);
    det->gain_db = next_gain;
    *out_gain_db = next_gain;
    return DAW_OK;
}

daw_error_t daw_gate_create(double sample_rate_hz,
                            size_t channels,
                            const daw_gate_config_t *config,
                            daw_noise_gate_t **out) {
    double sr = 0.0;
    size_t ch = 0u, i;
    validated_gate_t vg;
    daw_noise_gate_t *gate = NULL;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    *out = NULL;
    err = validate_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_OK) return err;
    err = validate_channels(channels, &ch);
    if (err != DAW_OK) return err;
    err = validate_gate_config(sr, config, &vg);
    if (err != DAW_OK) return err;

    gate = (daw_noise_gate_t *)daw_calloc_checked(1u, sizeof(daw_noise_gate_t));
    if (gate == NULL) return DAW_ERR_ALLOC;
    gate->detectors = (daw_gate_channel_t *)daw_calloc_checked(ch, sizeof(daw_gate_channel_t));
    if (gate->detectors == NULL) {
        daw_secure_free(gate, sizeof(daw_noise_gate_t));
        return DAW_ERR_ALLOC;
    }
    for (i = 0u; i < ch; ++i) {
        gate->detectors[i].state = DAW_GATE_CLOSED;
        gate->detectors[i].hold_remaining = 0u;
        gate->detectors[i].gain_db = vg.config.floor_db;
    }
    gate->sample_rate_hz = sr;
    gate->channels = ch;
    gate->config = vg.config;
    gate->close_threshold_db = vg.close_threshold_db;
    gate->attack_coeff = vg.attack_coeff;
    gate->release_coeff = vg.release_coeff;
    gate->hold_samples = vg.hold_samples;
    *out = gate;
    return DAW_OK;
}

void daw_gate_destroy(daw_noise_gate_t **gate) {
    daw_noise_gate_t *p;
    if (gate == NULL || *gate == NULL) return;
    p = *gate;
    daw_secure_free(p->detectors, p->channels * sizeof(daw_gate_channel_t));
    daw_secure_free(p, sizeof(daw_noise_gate_t));
    *gate = NULL;
}

double daw_gate_sample_rate(const daw_noise_gate_t *gate) {
    return (gate != NULL) ? gate->sample_rate_hz : 0.0;
}

size_t daw_gate_channels(const daw_noise_gate_t *gate) {
    return (gate != NULL) ? gate->channels : 0u;
}

double daw_gate_close_threshold_db(const daw_noise_gate_t *gate) {
    return (gate != NULL) ? gate->close_threshold_db : 0.0;
}

daw_gate_state_t daw_gate_state(const daw_noise_gate_t *gate) {
    return (gate != NULL && gate->detectors != NULL) ? gate->detectors[0].state : DAW_GATE_CLOSED;
}

daw_error_t daw_gate_config(const daw_noise_gate_t *gate, daw_gate_config_t *out) {
    if (gate == NULL || out == NULL) return DAW_ERR_NULL_POINTER;
    *out = gate->config;
    return DAW_OK;
}

daw_error_t daw_gate_set_config(daw_noise_gate_t *gate, const daw_gate_config_t *config) {
    validated_gate_t vg;
    size_t i;
    daw_error_t err;
    if (gate == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_gate_config(gate->sample_rate_hz, config, &vg);
    if (err != DAW_OK) return err;
    gate->config = vg.config;
    gate->close_threshold_db = vg.close_threshold_db;
    gate->attack_coeff = vg.attack_coeff;
    gate->release_coeff = vg.release_coeff;
    gate->hold_samples = vg.hold_samples;
    for (i = 0u; i < gate->channels; ++i) {
        gate->detectors[i].gain_db = daw_clamp(gate->detectors[i].gain_db, gate->config.floor_db, 0.0);
        if (gate->detectors[i].hold_remaining > gate->hold_samples) {
            gate->detectors[i].hold_remaining = gate->hold_samples;
        }
    }
    return DAW_OK;
}

void daw_gate_reset(daw_noise_gate_t *gate) {
    size_t i;
    if (gate == NULL) return;
    for (i = 0u; i < gate->channels; ++i) {
        gate->detectors[i].state = DAW_GATE_CLOSED;
        gate->detectors[i].hold_remaining = 0u;
        gate->detectors[i].gain_db = gate->config.floor_db;
    }
}

daw_error_t daw_gate_process_block(daw_noise_gate_t *gate,
                                   double *const *channels,
                                   size_t channel_count,
                                   size_t frames,
                                   const double *const *sidechain,
                                   size_t sidechain_channels,
                                   daw_gate_telemetry_t *out_tel) {
    daw_error_t err;
    size_t out_count = 0u, f, c;
    double *staged_out = NULL;
    daw_gate_channel_t *staged_det = NULL;
    double min_gain_db = 0.0, peak_det_amp = 0.0;

    if (gate == NULL || out_tel == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_mutable_audio_block(gate->channels, channels, channel_count, frames);
    if (err != DAW_OK) return err;
    err = validate_sidechain_block(gate->channels, channels, frames, sidechain, sidechain_channels);
    if (err != DAW_OK) return err;

    if (frames == 0u) {
        out_tel->state = gate->detectors[0].state;
        out_tel->min_gain_db = 0.0;
        out_tel->peak_detector_db = DAW_MIN_GAIN_DB;
        return DAW_OK;
    }

    if (!daw_checked_mul_size(gate->channels, frames, &out_count)) return DAW_ERR_CHECKED_OVERFLOW;
    staged_out = (double *)daw_calloc_checked(out_count, sizeof(double));
    staged_det = (daw_gate_channel_t *)daw_calloc_checked(gate->channels, sizeof(daw_gate_channel_t));
    if (staged_out == NULL || staged_det == NULL) {
        daw_secure_free(staged_out, out_count * sizeof(double));
        daw_secure_free(staged_det, gate->channels * sizeof(daw_gate_channel_t));
        return DAW_ERR_ALLOC;
    }

    for (c = 0u; c < gate->channels; ++c) {
        memcpy(&staged_out[c * frames], channels[c], frames * sizeof(double));
    }
    memcpy(staged_det, gate->detectors, gate->channels * sizeof(daw_gate_channel_t));

    for (f = 0u; f < frames; ++f) {
        if (gate->config.link_channels) {
            double amp = 0.0, gain_db = 0.0, lin_gain = 0.0;
            size_t sc_count = (sidechain != NULL) ? sidechain_channels : gate->channels;
            for (c = 0u; c < sc_count; ++c) {
                double s = (sidechain != NULL)
                               ? flush_denormal_unchecked(sidechain[c][f])
                               : flush_denormal_unchecked(staged_out[c * frames + f]);
                double a = daw_fabs(s);
                if (a > amp) amp = a;
            }
            if (amp > peak_det_amp) peak_det_amp = amp;
            err = gate_step_detector(gate, &staged_det[0], amp, &gain_db);
            if (err != DAW_OK) goto fail_cleanup;
            if (gain_db < min_gain_db) min_gain_db = gain_db;
            err = daw_db_to_linear(gain_db, &lin_gain);
            if (err != DAW_OK) goto fail_cleanup;
            for (c = 0u; c < gate->channels; ++c) {
                double in_s = flush_denormal_unchecked(staged_out[c * frames + f]);
                double out_s = in_s * lin_gain;
                if (!daw_isfinite_d(out_s)) {
                    err = DAW_ERR_NON_FINITE_OUTPUT;
                    goto fail_cleanup;
                }
                staged_out[c * frames + f] = flush_denormal_unchecked(out_s);
            }
        } else {
            for (c = 0u; c < gate->channels; ++c) {
                double in_s = flush_denormal_unchecked(staged_out[c * frames + f]);
                double sc_s = (sidechain != NULL)
                                  ? flush_denormal_unchecked(sidechain[(sidechain_channels == 1u) ? 0u : c][f])
                                  : in_s;
                double amp = daw_fabs(sc_s), gain_db = 0.0, lin_gain = 0.0, out_s;
                if (amp > peak_det_amp) peak_det_amp = amp;
                err = gate_step_detector(gate, &staged_det[c], amp, &gain_db);
                if (err != DAW_OK) goto fail_cleanup;
                if (gain_db < min_gain_db) min_gain_db = gain_db;
                err = daw_db_to_linear(gain_db, &lin_gain);
                if (err != DAW_OK) goto fail_cleanup;
                out_s = in_s * lin_gain;
                if (!daw_isfinite_d(out_s)) {
                    err = DAW_ERR_NON_FINITE_OUTPUT;
                    goto fail_cleanup;
                }
                staged_out[c * frames + f] = flush_denormal_unchecked(out_s);
            }
        }
    }

    err = daw_linear_to_db_floored(peak_det_amp, DAW_MIN_GAIN_DB, &out_tel->peak_detector_db);
    if (err != DAW_OK) goto fail_cleanup;
    out_tel->state = staged_det[0].state;
    out_tel->min_gain_db = flush_denormal_unchecked(min_gain_db);

    memcpy(gate->detectors, staged_det, gate->channels * sizeof(daw_gate_channel_t));
    for (c = 0u; c < gate->channels; ++c) {
        memcpy(channels[c], &staged_out[c * frames], frames * sizeof(double));
    }
    err = DAW_OK;

fail_cleanup:
    daw_secure_free(staged_det, gate->channels * sizeof(daw_gate_channel_t));
    daw_secure_free(staged_out, out_count * sizeof(double));
    return err;
}

/* ================================================================== */
/* 5. ITU-R BS.1770-4 Loudness & 4x Polyphase True-Peak Meter         */
/* ================================================================== */

#define DAW_ABSOLUTE_GATE_LUFS     (-70.0)
#define DAW_RELATIVE_GATE_OFFSET   (-10.0)
#define DAW_SHORT_TERM_SUBBLOCKS   30u
#define DAW_MOMENTARY_SUBBLOCKS    4u
#define DAW_HIST_MIN_LUFS          (-120.0)
#define DAW_HIST_MAX_LUFS          20.0
#define DAW_HIST_BIN_WIDTH_LU      0.01
#define DAW_HIST_NUM_BINS          14000u

typedef struct {
    double b0, b1, b2, a1, a2;
} daw_kweight_biquad_t;

typedef struct {
    double z[2];
} daw_kweight_state_t;

typedef struct {
    uint64_t count;
    daw_scaled_power_t power_sum;
} daw_hist_bin_t;

struct daw_loudness_meter {
    double sample_rate_hz;
    size_t channels;
    double *channel_weights;
    daw_kweight_biquad_t stage1;
    daw_kweight_biquad_t stage2;
    daw_kweight_state_t *stage1_state;
    daw_kweight_state_t *stage2_state;
    size_t hop_frames;
    daw_scaled_sq_accum_t *hop_accum_sq;
    size_t hop_pos;
    daw_scaled_power_t *subblocks;
    size_t subblock_head;
    uint64_t subblock_count;
    daw_hist_bin_t *hist;
    uint64_t total_frames;
    daw_scaled_sq_accum_t total_unweighted_sq;
    double sample_peak;
    double true_peak;
    daw_tp_hist_t *tp_hist;
};

static daw_error_t kweight_step(const daw_kweight_biquad_t *bq,
                                double x,
                                daw_kweight_state_t *s,
                                double *out_y) {
    double y = bq->b0 * x + s->z[0];
    double s0_next = bq->b1 * x - bq->a1 * y + s->z[1];
    double s1_next = bq->b2 * x - bq->a2 * y;
    if (!daw_isfinite_d(y) || !daw_isfinite_d(s0_next) || !daw_isfinite_d(s1_next)) {
        return DAW_ERR_NON_FINITE_OUTPUT;
    }
    s->z[0] = flush_denormal_unchecked(s0_next);
    s->z[1] = flush_denormal_unchecked(s1_next);
    *out_y = flush_denormal_unchecked(y);
    return DAW_OK;
}

static daw_error_t design_k_weighting(double fs,
                                      daw_kweight_biquad_t *s1,
                                      daw_kweight_biquad_t *s2) {
    double r1 = 0.0, r2 = 0.0;
    daw_error_t err;

    if (daw_fabs(fs - 48000.0) <= 1.0e-6) {
        s1->b0 = 1.53512485958697; s1->b1 = -2.69169618940638; s1->b2 = 1.19839281085285;
        s1->a1 = -1.69065929318241; s1->a2 = 0.73248077421585;

        s2->b0 = 1.0; s2->b1 = -2.0; s2->b2 = 1.0;
        s2->a1 = -1.99004745483398; s2->a2 = 0.99007225036621;
    } else {
        double f0_1 = 1681.974450955533, db_gain = 3.999843853973347, q1 = 0.7071752369554196;
        double vh = daw_pow10(db_gain / 20.0);
        double vb = daw_pow_pos(vh, 0.4996667741545416);
        double k1 = daw_tan(DAW_PI * f0_1 / fs);
        double d1 = 1.0 + k1 / q1 + k1 * k1;

        double f0_2 = 38.13547087602444, q2 = 0.5003270373238773;
        double k2 = daw_tan(DAW_PI * f0_2 / fs);
        double d2 = 1.0 + k2 / q2 + k2 * k2;

        s1->b0 = (vh + vb * k1 / q1 + k1 * k1) / d1;
        s1->b1 = 2.0 * (k1 * k1 - vh) / d1;
        s1->b2 = (vh - vb * k1 / q1 + k1 * k1) / d1;
        s1->a1 = 2.0 * (k1 * k1 - 1.0) / d1;
        s1->a2 = (1.0 - k1 / q1 + k1 * k1) / d1;

        s2->b0 = 1.0; s2->b1 = -2.0; s2->b2 = 1.0;
        s2->a1 = 2.0 * (k2 * k2 - 1.0) / d2;
        s2->a2 = (1.0 - k2 / q2 + k2 * k2) / d2;
    }

    err = verify_biquad_poles(s1->a1, s1->a2, &r1);
    if (err != DAW_OK) return err;
    err = verify_biquad_poles(s2->a1, s2->a2, &r2);
    if (err != DAW_OK) return err;
    return DAW_OK;
}

static size_t lufs_to_bin(double lufs) {
    double scaled;
    size_t idx;
    if (lufs <= DAW_HIST_MIN_LUFS) return 0u;
    if (lufs >= DAW_HIST_MAX_LUFS) return DAW_HIST_NUM_BINS - 1u;
    scaled = daw_floor((lufs - DAW_HIST_MIN_LUFS) / DAW_HIST_BIN_WIDTH_LU);
    if (scaled < 0.0) return 0u;
    idx = (size_t)scaled;
    return (idx >= DAW_HIST_NUM_BINS) ? (DAW_HIST_NUM_BINS - 1u) : idx;
}

static daw_error_t power_to_lufs_floored(daw_scaled_power_t power, double *out_lufs) {
    int has_val = 0;
    double lufs = 0.0;
    daw_error_t err = scaled_power_to_lufs(power, &has_val, &lufs);
    if (err != DAW_OK) return err;
    if (!has_val) {
        *out_lufs = DAW_MIN_GAIN_DB;
        return DAW_OK;
    }
    *out_lufs = flush_denormal_unchecked(daw_fmax(lufs, DAW_MIN_GAIN_DB));
    return DAW_OK;
}

static daw_scaled_power_t completed_window_mean(const daw_loudness_meter_t *m, size_t max_subblocks) {
    size_t count = (m->subblock_count < (uint64_t)max_subblocks)
                       ? (size_t)m->subblock_count
                       : max_subblocks;
    daw_scaled_power_t sum = {0.0, 0.0};
    size_t k;
    if (count == 0u) return sum;
    for (k = 1u; k <= count; ++k) {
        size_t idx = (m->subblock_head + DAW_SHORT_TERM_SUBBLOCKS - k) % DAW_SHORT_TERM_SUBBLOCKS;
        scaled_power_add_weighted(&sum, m->subblocks[idx], 1.0);
    }
    return scaled_power_div_count(sum, (uint64_t)count);
}

static daw_scaled_power_t window_mean_power(const daw_loudness_meter_t *m, size_t max_subblocks) {
    daw_scaled_power_t weighted = {0.0, 0.0};
    size_t c;
    if (m->subblock_count > 0u) return completed_window_mean(m, max_subblocks);
    if (m->hop_pos == 0u) return weighted;
    for (c = 0u; c < m->channels; ++c) {
        daw_scaled_power_t ch_mean = sq_accum_mean_power(&m->hop_accum_sq[c], m->hop_pos);
        scaled_power_add_weighted(&weighted, ch_mean, m->channel_weights[c]);
    }
    return weighted;
}

static daw_error_t meter_commit_hop(daw_loudness_meter_t *m) {
    daw_scaled_power_t weighted = {0.0, 0.0};
    size_t c;
    for (c = 0u; c < m->channels; ++c) {
        daw_scaled_power_t ch_mean = sq_accum_mean_power(&m->hop_accum_sq[c], m->hop_frames);
        scaled_power_add_weighted(&weighted, ch_mean, m->channel_weights[c]);
    }
    m->subblocks[m->subblock_head] = weighted;
    m->subblock_head = (m->subblock_head + 1u) % DAW_SHORT_TERM_SUBBLOCKS;
    if (m->subblock_count < UINT64_MAX) m->subblock_count += 1u;
    for (c = 0u; c < m->channels; ++c) {
        m->hop_accum_sq[c].scale = 0.0;
        m->hop_accum_sq[c].scaled_sum_sq = 0.0;
    }
    m->hop_pos = 0u;

    if (m->subblock_count >= (uint64_t)DAW_MOMENTARY_SUBBLOCKS) {
        daw_scaled_power_t block_power = completed_window_mean(m, DAW_MOMENTARY_SUBBLOCKS);
        int has_val = 0;
        double lufs = 0.0;
        daw_error_t err = scaled_power_to_lufs(block_power, &has_val, &lufs);
        if (err != DAW_OK) return err;
        if (has_val && lufs > DAW_ABSOLUTE_GATE_LUFS) {
            size_t bin = lufs_to_bin(lufs);
            if (m->hist[bin].count < UINT64_MAX) m->hist[bin].count += 1u;
            scaled_power_add_weighted(&m->hist[bin].power_sum, block_power, 1.0);
        }
    }
    return DAW_OK;
}

static daw_error_t compute_integrated_lufs(const daw_loudness_meter_t *m, double *out_lufs) {
    uint64_t abs_count = 0u, rel_count = 0u;
    daw_scaled_power_t abs_power_sum = {0.0, 0.0}, rel_power_sum = {0.0, 0.0}, abs_mean;
    int has_abs = 0;
    double abs_lufs = 0.0, rel_threshold;
    size_t i;
    daw_error_t err;

    for (i = 0u; i < DAW_HIST_NUM_BINS; ++i) {
        if (m->hist[i].count > 0u) {
            abs_count = (UINT64_MAX - abs_count >= m->hist[i].count)
                            ? (abs_count + m->hist[i].count)
                            : UINT64_MAX;
            scaled_power_add_weighted(&abs_power_sum, m->hist[i].power_sum, 1.0);
        }
    }
    abs_mean = scaled_power_div_count(abs_power_sum, abs_count);
    err = scaled_power_to_lufs(abs_mean, &has_abs, &abs_lufs);
    if (err != DAW_OK) return err;
    if (!has_abs) {
        *out_lufs = DAW_MIN_GAIN_DB;
        return DAW_OK;
    }

    rel_threshold = abs_lufs + DAW_RELATIVE_GATE_OFFSET;
    for (i = 0u; i < DAW_HIST_NUM_BINS; ++i) {
        if (m->hist[i].count > 0u) {
            int has_bin = 0;
            double bin_lufs = 0.0;
            err = scaled_power_to_lufs(
                scaled_power_div_count(m->hist[i].power_sum, m->hist[i].count),
                &has_bin,
                &bin_lufs);
            if (err != DAW_OK) return err;
            if (has_bin && bin_lufs > rel_threshold) {
                rel_count = (UINT64_MAX - rel_count >= m->hist[i].count)
                                ? (rel_count + m->hist[i].count)
                                : UINT64_MAX;
                scaled_power_add_weighted(&rel_power_sum, m->hist[i].power_sum, 1.0);
            }
        }
    }
    if (rel_count == 0u) {
        *out_lufs = DAW_MIN_GAIN_DB;
        return DAW_OK;
    }
    return power_to_lufs_floored(scaled_power_div_count(rel_power_sum, rel_count), out_lufs);
}

static daw_loudness_meter_t *alloc_meter_skeleton(size_t ch) {
    daw_loudness_meter_t *m = (daw_loudness_meter_t *)daw_calloc_checked(
        1u, sizeof(daw_loudness_meter_t));
    if (m == NULL) return NULL;
    m->channels = ch;
    m->channel_weights = (double *)daw_calloc_checked(ch, sizeof(double));
    m->stage1_state = (daw_kweight_state_t *)daw_calloc_checked(ch, sizeof(daw_kweight_state_t));
    m->stage2_state = (daw_kweight_state_t *)daw_calloc_checked(ch, sizeof(daw_kweight_state_t));
    m->hop_accum_sq = (daw_scaled_sq_accum_t *)daw_calloc_checked(ch, sizeof(daw_scaled_sq_accum_t));
    m->subblocks = (daw_scaled_power_t *)daw_calloc_checked(
        DAW_SHORT_TERM_SUBBLOCKS, sizeof(daw_scaled_power_t));
    m->hist = (daw_hist_bin_t *)daw_calloc_checked(DAW_HIST_NUM_BINS, sizeof(daw_hist_bin_t));
    m->tp_hist = (daw_tp_hist_t *)daw_calloc_checked(ch, sizeof(daw_tp_hist_t));

    if (m->channel_weights == NULL || m->stage1_state == NULL || m->stage2_state == NULL ||
        m->hop_accum_sq == NULL || m->subblocks == NULL || m->hist == NULL || m->tp_hist == NULL) {
        daw_loudness_meter_destroy(&m);
        return NULL;
    }
    return m;
}

daw_error_t daw_loudness_meter_create_with_weights(double sample_rate_hz,
                                                   const double *channel_weights,
                                                   size_t channels,
                                                   daw_loudness_meter_t **out) {
    double sr = 0.0, hop_f;
    size_t ch = 0u, c;
    daw_kweight_biquad_t s1, s2;
    daw_loudness_meter_t *m = NULL;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    *out = NULL;
    err = validate_loudness_sample_rate(sample_rate_hz, &sr);
    if (err != DAW_OK) return err;
    err = validate_channels(channels, &ch);
    if (err != DAW_OK) return err;
    if (channel_weights == NULL) return DAW_ERR_NULL_POINTER;

    for (c = 0u; c < ch; ++c) {
        double wf = 0.0;
        err = validate_range(channel_weights[c], 0.0, 16.0, &wf);
        if (err != DAW_OK) return err;
    }
    err = design_k_weighting(sr, &s1, &s2);
    if (err != DAW_OK) return err;

    m = alloc_meter_skeleton(ch);
    if (m == NULL) return DAW_ERR_ALLOC;
    for (c = 0u; c < ch; ++c) {
        m->channel_weights[c] = flush_denormal_unchecked(channel_weights[c]);
    }
    hop_f = daw_round(0.1 * sr);
    m->hop_frames = (hop_f >= 1.0) ? (size_t)hop_f : 1u;
    m->sample_rate_hz = sr;
    m->stage1 = s1;
    m->stage2 = s2;
    *out = m;
    return DAW_OK;
}

daw_error_t daw_loudness_meter_create(double sample_rate_hz,
                                      size_t channels,
                                      daw_loudness_meter_t **out) {
    double weights[DAW_MAX_CHANNELS];
    size_t ch = 0u, c;
    daw_error_t err;

    if (out == NULL) return DAW_ERR_NULL_POINTER;
    *out = NULL;
    err = validate_channels(channels, &ch);
    if (err != DAW_OK) {
        double sr_tmp = 0.0;
        daw_error_t sr_err = validate_loudness_sample_rate(sample_rate_hz, &sr_tmp);
        if (sr_err != DAW_OK) return sr_err;
        return err;
    }
    for (c = 0u; c < ch; ++c) weights[c] = 1.0;
    if (ch == 4u) {
        weights[2] = DAW_SURROUND_WEIGHT;
        weights[3] = DAW_SURROUND_WEIGHT;
    } else if (ch == 5u) {
        weights[3] = DAW_SURROUND_WEIGHT;
        weights[4] = DAW_SURROUND_WEIGHT;
    } else if (ch >= 6u) {
        weights[3] = 0.0;
        weights[4] = DAW_SURROUND_WEIGHT;
        weights[5] = DAW_SURROUND_WEIGHT;
    }
    return daw_loudness_meter_create_with_weights(sample_rate_hz, weights, ch, out);
}

void daw_loudness_meter_destroy(daw_loudness_meter_t **meter) {
    daw_loudness_meter_t *p;
    if (meter == NULL || *meter == NULL) return;
    p = *meter;
    daw_secure_free(p->channel_weights, p->channels * sizeof(double));
    daw_secure_free(p->stage1_state, p->channels * sizeof(daw_kweight_state_t));
    daw_secure_free(p->stage2_state, p->channels * sizeof(daw_kweight_state_t));
    daw_secure_free(p->hop_accum_sq, p->channels * sizeof(daw_scaled_sq_accum_t));
    daw_secure_free(p->subblocks, DAW_SHORT_TERM_SUBBLOCKS * sizeof(daw_scaled_power_t));
    daw_secure_free(p->hist, DAW_HIST_NUM_BINS * sizeof(daw_hist_bin_t));
    daw_secure_free(p->tp_hist, p->channels * sizeof(daw_tp_hist_t));
    daw_secure_free(p, sizeof(daw_loudness_meter_t));
    *meter = NULL;
}

double daw_loudness_meter_sample_rate(const daw_loudness_meter_t *meter) {
    return (meter != NULL) ? meter->sample_rate_hz : 0.0;
}

size_t daw_loudness_meter_channels(const daw_loudness_meter_t *meter) {
    return (meter != NULL) ? meter->channels : 0u;
}

size_t daw_loudness_meter_hop_frames(const daw_loudness_meter_t *meter) {
    return (meter != NULL) ? meter->hop_frames : 0u;
}

daw_error_t daw_loudness_meter_channel_weights(const daw_loudness_meter_t *meter,
                                               double *out_weights,
                                               size_t capacity) {
    if (meter == NULL || out_weights == NULL) return DAW_ERR_NULL_POINTER;
    if (capacity < meter->channels) return DAW_ERR_SHAPE_MISMATCH;
    memcpy(out_weights, meter->channel_weights, meter->channels * sizeof(double));
    return DAW_OK;
}

void daw_loudness_meter_reset(daw_loudness_meter_t *meter) {
    if (meter == NULL) return;
    daw_secure_zero(meter->stage1_state, meter->channels * sizeof(daw_kweight_state_t));
    daw_secure_zero(meter->stage2_state, meter->channels * sizeof(daw_kweight_state_t));
    daw_secure_zero(meter->hop_accum_sq, meter->channels * sizeof(daw_scaled_sq_accum_t));
    meter->hop_pos = 0u;
    daw_secure_zero(meter->subblocks, DAW_SHORT_TERM_SUBBLOCKS * sizeof(daw_scaled_power_t));
    meter->subblock_head = 0u;
    meter->subblock_count = 0u;
    daw_secure_zero(meter->hist, DAW_HIST_NUM_BINS * sizeof(daw_hist_bin_t));
    meter->total_frames = 0u;
    meter->total_unweighted_sq.scale = 0.0;
    meter->total_unweighted_sq.scaled_sum_sq = 0.0;
    meter->sample_peak = 0.0;
    meter->true_peak = 0.0;
    daw_secure_zero(meter->tp_hist, meter->channels * sizeof(daw_tp_hist_t));
}

daw_error_t daw_loudness_meter_snapshot(const daw_loudness_meter_t *meter,
                                        daw_loudness_snapshot_t *out_snap) {
    daw_scaled_power_t mom_p, st_p;
    double momentary_lufs = 0.0, short_term_lufs = 0.0, integrated_lufs = 0.0;
    uint64_t total_samples;
    double rms_linear = 0.0, rms_dbfs = 0.0, true_peak, clean_tp, tp_dbfs = 0.0;
    size_t c;
    daw_error_t err;

    if (meter == NULL || out_snap == NULL) return DAW_ERR_NULL_POINTER;

    mom_p = window_mean_power(meter, DAW_MOMENTARY_SUBBLOCKS);
    st_p = window_mean_power(meter, DAW_SHORT_TERM_SUBBLOCKS);
    err = power_to_lufs_floored(mom_p, &momentary_lufs);
    if (err != DAW_OK) return err;
    err = power_to_lufs_floored(st_p, &short_term_lufs);
    if (err != DAW_OK) return err;
    err = compute_integrated_lufs(meter, &integrated_lufs);
    if (err != DAW_OK) return err;

    total_samples = (meter->total_frames <= UINT64_MAX / (uint64_t)meter->channels)
                        ? (meter->total_frames * (uint64_t)meter->channels)
                        : UINT64_MAX;
    err = sq_accum_mean_rms(&meter->total_unweighted_sq, total_samples, &rms_linear);
    if (err != DAW_OK) return err;

    true_peak = meter->true_peak;
    if (meter->total_frames >= 2u) {
        for (c = 0u; c < meter->channels; ++c) {
            double w1[4], w2[4], tp1 = 0.0, tp2 = 0.0;
            w1[0] = meter->tp_hist[c].h[0]; w1[1] = meter->tp_hist[c].h[1];
            w1[2] = meter->tp_hist[c].h[2]; w1[3] = 0.0;
            w2[0] = meter->tp_hist[c].h[1]; w2[1] = meter->tp_hist[c].h[2];
            w2[2] = 0.0; w2[3] = 0.0;
            err = eval_polyphase_window(w1, &tp1);
            if (err != DAW_OK) return err;
            err = eval_polyphase_window(w2, &tp2);
            if (err != DAW_OK) return err;
            if (tp1 > true_peak) true_peak = tp1;
            if (tp2 > true_peak) true_peak = tp2;
        }
    }
    clean_tp = flush_denormal_unchecked(true_peak);
    err = daw_linear_to_db_floored(rms_linear, DAW_MIN_GAIN_DB, &rms_dbfs);
    if (err != DAW_OK) return err;
    err = daw_linear_to_db_floored(clean_tp, DAW_MIN_GAIN_DB, &tp_dbfs);
    if (err != DAW_OK) return err;

    out_snap->momentary_lufs = momentary_lufs;
    out_snap->short_term_lufs = short_term_lufs;
    out_snap->integrated_lufs = integrated_lufs;
    out_snap->rms_linear = rms_linear;
    out_snap->rms_dbfs = rms_dbfs;
    out_snap->sample_peak = flush_denormal_unchecked(meter->sample_peak);
    out_snap->true_peak = clean_tp;
    out_snap->true_peak_dbfs = tp_dbfs;
    return DAW_OK;
}

static daw_loudness_meter_t *clone_meter(const daw_loudness_meter_t *src) {
    daw_loudness_meter_t *dst = alloc_meter_skeleton(src->channels);
    if (dst == NULL) return NULL;
    dst->sample_rate_hz = src->sample_rate_hz;
    memcpy(dst->channel_weights, src->channel_weights, src->channels * sizeof(double));
    dst->stage1 = src->stage1;
    dst->stage2 = src->stage2;
    memcpy(dst->stage1_state, src->stage1_state, src->channels * sizeof(daw_kweight_state_t));
    memcpy(dst->stage2_state, src->stage2_state, src->channels * sizeof(daw_kweight_state_t));
    dst->hop_frames = src->hop_frames;
    memcpy(dst->hop_accum_sq, src->hop_accum_sq, src->channels * sizeof(daw_scaled_sq_accum_t));
    dst->hop_pos = src->hop_pos;
    memcpy(dst->subblocks, src->subblocks, DAW_SHORT_TERM_SUBBLOCKS * sizeof(daw_scaled_power_t));
    dst->subblock_head = src->subblock_head;
    dst->subblock_count = src->subblock_count;
    memcpy(dst->hist, src->hist, DAW_HIST_NUM_BINS * sizeof(daw_hist_bin_t));
    dst->total_frames = src->total_frames;
    dst->total_unweighted_sq = src->total_unweighted_sq;
    dst->sample_peak = src->sample_peak;
    dst->true_peak = src->true_peak;
    memcpy(dst->tp_hist, src->tp_hist, src->channels * sizeof(daw_tp_hist_t));
    return dst;
}

static void swap_meter_contents(daw_loudness_meter_t *a, daw_loudness_meter_t *b) {
    daw_loudness_meter_t tmp = *a;
    *a = *b;
    *b = tmp;
}

daw_error_t daw_loudness_meter_process_block(daw_loudness_meter_t *meter,
                                             const double *const *channels,
                                             size_t channel_count,
                                             size_t frames,
                                             daw_loudness_snapshot_t *out_snap) {
    daw_error_t err;
    daw_loudness_meter_t *trial = NULL;
    size_t f, c;

    if (meter == NULL || out_snap == NULL) return DAW_ERR_NULL_POINTER;
    err = validate_readonly_audio_block(meter->channels, channels, channel_count, frames);
    if (err != DAW_OK) return err;
    if (frames == 0u) return daw_loudness_meter_snapshot(meter, out_snap);

    trial = clone_meter(meter);
    if (trial == NULL) return DAW_ERR_ALLOC;

    for (f = 0u; f < frames; ++f) {
        for (c = 0u; c < trial->channels; ++c) {
            double s = flush_denormal_unchecked(channels[c][f]);
            double abs_s = daw_fabs(s);
            double h0 = trial->tp_hist[c].h[0], h1 = trial->tp_hist[c].h[1], h2 = trial->tp_hist[c].h[2];
            double k1 = 0.0, k2 = 0.0;

            if (abs_s > trial->sample_peak) trial->sample_peak = abs_s;
            if (abs_s > trial->true_peak) trial->true_peak = abs_s;

            if (trial->total_frames >= 2u) {
                double w[4];
                double tp = 0.0;
                w[0] = h0; w[1] = h1; w[2] = h2; w[3] = s;
                err = eval_polyphase_window(w, &tp);
                if (err != DAW_OK) {
                    daw_loudness_meter_destroy(&trial);
                    return err;
                }
                if (tp > trial->true_peak) trial->true_peak = tp;
            }
            trial->tp_hist[c].h[0] = h1; trial->tp_hist[c].h[1] = h2; trial->tp_hist[c].h[2] = s;

            sq_accum_add_sample(&trial->total_unweighted_sq, s);
            err = kweight_step(&trial->stage1, s, &trial->stage1_state[c], &k1);
            if (err != DAW_OK) {
                daw_loudness_meter_destroy(&trial);
                return err;
            }
            err = kweight_step(&trial->stage2, k1, &trial->stage2_state[c], &k2);
            if (err != DAW_OK) {
                daw_loudness_meter_destroy(&trial);
                return err;
            }
            sq_accum_add_sample(&trial->hop_accum_sq[c], k2);
        }

        if (trial->total_frames < UINT64_MAX) trial->total_frames += 1u;
        trial->hop_pos += 1u;
        if (trial->hop_pos == trial->hop_frames) {
            err = meter_commit_hop(trial);
            if (err != DAW_OK) {
                daw_loudness_meter_destroy(&trial);
                return err;
            }
        }
    }

    err = daw_loudness_meter_snapshot(trial, out_snap);
    if (err != DAW_OK) {
        daw_loudness_meter_destroy(&trial);
        return err;
    }
    swap_meter_contents(meter, trial);
    daw_loudness_meter_destroy(&trial);
    return DAW_OK;
}

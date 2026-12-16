/*
 * indian_percussion.c — IND04 Indian Percussion & Deterministic Bol/Tala Engine (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, exp, sqrt, round)
 * and tanh soft saturation are implemented in pure IEEE-754 double precision.
 *
 * Security & Real-Time Contract:
 * - Zero regexes (CWE-1333), zero recursion (CWE-674), zero heap allocation
 *   during process_sample / render_block / trigger.
 * - Large arrays (ModalBank modes, BolSequence events, TalaRenderer schedule,
 *   parser AST/work stacks) are heap-allocated to keep stack frames tiny.
 * - All constructors initialize `*out = NULL` first and clean up on error.
 * - All `*_destroy` functions volatile-zero buffers and set `*ptr = NULL`.
 */
#include "indian_percussion.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define IND_PI       3.14159265358979323846264338327950288
#define IND_TWO_PI   6.28318530717958647692528676655900577
#define IND_PIO2     1.57079632679489661923132169163975144
#define IND_INV_PIO2 0.63661977236758134307553505349005745
#define IND_LN2      0.69314718055994530941723212145817657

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

static double ind_floor_d(double x) {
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

static double ind_round_d(double x) {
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
    fl = ind_floor_d(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

static double ind_sqrt_d(double x) {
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

static void ind_sincos_d(double x, double *sin_out, double *cos_out) {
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
        int64_t turns = (int64_t)(x / IND_TWO_PI);
        x -= (double)turns * IND_TWO_PI;
    }

    q_raw = x * IND_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > IND_PIO2) {
        r -= IND_PIO2;
        q += 1;
    } else if (r < -IND_PIO2) {
        r += IND_PIO2;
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

static double ind_sin_d(double x) {
    double s = 0.0;
    double c = 1.0;
    ind_sincos_d(x, &s, &c);
    return s;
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

static double ind_exp_d(double x) {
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

static double ind_tanh_d(double x) {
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
        double em2 = ind_exp_d(-2.0 * ax);
        t = (1.0 - em2) / (1.0 + em2);
    }
    return x < 0.0 ? -t : t;
}

/* ================================================================== */
/* Checked Arithmetic, Overlap Checks & Volatile Zero-on-Free         */
/* ================================================================== */

static int checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static int ptr_ranges_overlap(const void *a, size_t a_bytes,
                              const void *b, size_t b_bytes) {
    uintptr_t ua;
    uintptr_t ub;
    uintptr_t ea;
    uintptr_t eb;
    if (a == NULL || b == NULL || a_bytes == 0u || b_bytes == 0u) {
        return 0;
    }
    ua = (uintptr_t)a;
    ub = (uintptr_t)b;
    ea = (ua <= UINTPTR_MAX - a_bytes) ? (ua + a_bytes) : UINTPTR_MAX;
    eb = (ub <= UINTPTR_MAX - b_bytes) ? (ub + b_bytes) : UINTPTR_MAX;
    return (ua < eb) && (ub < ea);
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

static void zero_and_free(void *ptr_to_ptr, size_t byte_len) {
    void **pp = (void **)ptr_to_ptr;
    if (pp == NULL || *pp == NULL) {
        return;
    }
    if (byte_len > 0u) {
        secure_zero_bytes(*pp, byte_len);
    }
    free(*pp);
    *pp = NULL;
}

static double flush_denormal_unchecked(double x) {
    if (!ind_isfinite_d(x) || x == 0.0 || ind_abs_d(x) < IND_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static float flush_denormal_unchecked_f32(float x) {
    if (!ind_isfinite_f(x) || x == 0.0f || ind_abs_f(x) < 1.0e-30f ||
        ind_abs_f(x) < FLT_MIN) {
        return 0.0f;
    }
    return x;
}

static int d_bits_equal(double a, double b) {
    uint64_t ua = 0u;
    uint64_t ub = 0u;
    memcpy(&ua, &a, sizeof(ua));
    memcpy(&ub, &b, sizeof(ub));
    return ua == ub;
}

/* ================================================================== */
/* Public Validation, FTZ & Narrowing Functions                       */
/* ================================================================== */

const char *ind_error_str(ind_err_t err) {
    switch (err) {
        case IND_OK:                    return "ok";
        case IND_ERR_NON_FINITE_INPUT:  return "non-finite floating-point input";
        case IND_ERR_SUBNORMAL_INPUT:   return "subnormal positive input below threshold";
        case IND_ERR_ZERO_DIVISION:     return "divisor must be non-zero";
        case IND_ERR_OUT_OF_RANGE:      return "parameter out of range";
        case IND_ERR_LIMIT_EXCEEDED:    return "resource limit exceeded";
        case IND_ERR_SYNTAX_ERROR:      return "bol syntax error";
        case IND_ERR_INVALID_CONFIG:    return "invalid configuration";
        case IND_ERR_NON_FINITE_OUTPUT: return "percussion DSP stage produced non-finite output";
        case IND_ERR_NULL_POINTER:      return "null pointer";
        case IND_ERR_ALLOC:             return "allocation failed";
        case IND_ERR_CHECKED_OVERFLOW:  return "checked arithmetic overflow";
        default:                        return "unknown error";
    }
}

ind_err_t ind_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(x);
    return IND_OK;
}

ind_err_t ind_flush_denormal_f32(float x, float *out) {
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_f(x)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked_f32(x);
    return IND_OK;
}

ind_err_t ind_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    if (ind_abs_d(x) > (double)FLT_MAX) {
        return IND_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!ind_isfinite_f(f)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked_f32(f);
    return IND_OK;
}

ind_err_t ind_validate_finite(double value) {
    if (!ind_isfinite_d(value)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    return IND_OK;
}

ind_err_t ind_validate_positive_range_finite(double value, double min_val, double max_val,
                                             double *out) {
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(value)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    if (value == 0.0) {
        return IND_ERR_ZERO_DIVISION;
    }
    if (value < 0.0) {
        return IND_ERR_OUT_OF_RANGE;
    }
    if (value < IND_SUBNORMAL_THRESHOLD) {
        return IND_ERR_SUBNORMAL_INPUT;
    }
    if (value < min_val || value > max_val) {
        return IND_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(value);
    return IND_OK;
}

ind_err_t ind_validate_range_finite(double value, double min_val, double max_val,
                                    double *out) {
    double canon;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(value)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return IND_ERR_OUT_OF_RANGE;
    }
    canon = flush_denormal_unchecked(value);
    if (canon < min_val || canon > max_val) {
        return IND_ERR_SUBNORMAL_INPUT;
    }
    *out = canon;
    return IND_OK;
}

ind_err_t ind_validate_unit(double value, double *out) {
    return ind_validate_range_finite(value, 0.0, 1.0, out);
}

ind_err_t ind_validate_sample_rate(double sample_rate_hz, double *out) {
    return ind_validate_positive_range_finite(
        sample_rate_hz, IND_MIN_SAMPLE_RATE_HZ, IND_MAX_SAMPLE_RATE_HZ, out);
}

ind_err_t ind_validate_tempo_bpm(double tempo_bpm, double *out) {
    return ind_validate_positive_range_finite(
        tempo_bpm, IND_MIN_TEMPO_BPM, IND_MAX_TEMPO_BPM, out);
}

ind_err_t ind_max_derived_freq_hz(double sample_rate_hz, double *out) {
    double sr = 0.0;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) {
        return err;
    }
    *out = ind_min_d(sr * 0.45, IND_MAX_FREQ_HZ);
    return IND_OK;
}

ind_err_t ind_validate_frequency_hz(double freq_hz, double sample_rate_hz, double *out) {
    double sr = 0.0;
    double upper = 0.0;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) {
        return err;
    }
    upper = ind_min_d(sr * 0.45, IND_MAX_FREQ_HZ);
    return ind_validate_positive_range_finite(freq_hz, IND_MIN_FREQ_HZ, upper, out);
}

ind_err_t ind_clamp_derived_freq_hz(double freq_hz, double sample_rate_hz, double *out) {
    double sr = 0.0;
    double upper = 0.0;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) {
        return err;
    }
    if (!ind_isfinite_d(freq_hz)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    upper = ind_max_d(ind_min_d(sr * 0.45, IND_MAX_FREQ_HZ), IND_MIN_FREQ_HZ);
    *out = ind_clamp_d(freq_hz, IND_MIN_FREQ_HZ, upper);
    return IND_OK;
}

ind_err_t ind_validate_block_len(size_t len) {
    if (len > IND_MAX_BLOCK_SAMPLES) {
        return IND_ERR_LIMIT_EXCEEDED;
    }
    return IND_OK;
}

ind_err_t ind_validate_mode_count(size_t count) {
    if (count == 0u) {
        return IND_ERR_OUT_OF_RANGE;
    }
    if (count > IND_MAX_MODES) {
        return IND_ERR_LIMIT_EXCEEDED;
    }
    return IND_OK;
}

ind_err_t ind_validate_pole_radius(double pole, double *out) {
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(pole)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    if (ind_abs_d(pole) >= 1.0 || ind_abs_d(pole) > IND_MAX_POLE_RADIUS) {
        return IND_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(pole);
    return IND_OK;
}

ind_err_t ind_validate_coupling(double k, double *out) {
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(k)) {
        return IND_ERR_NON_FINITE_INPUT;
    }
    if (ind_abs_d(k) >= 1.0 || ind_abs_d(k) > IND_MAX_COUPLING) {
        return IND_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(k);
    return IND_OK;
}

ind_err_t ind_cents_to_ratio(double cents, double *out) {
    double c = 0.0;
    double ratio;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_range_finite(cents, -12000.0, 12000.0, &c);
    if (err != IND_OK) {
        return err;
    }
    ratio = (c == 0.0) ? 1.0 : ind_exp_d(IND_LN2 * (c / 1200.0));
    if (!ind_isfinite_d(ratio)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = ratio;
    return IND_OK;
}

ind_err_t ind_safe_soft_clip(double x, double *out) {
    double y;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (!ind_isfinite_d(x)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    y = ind_tanh_d(x);
    if (!ind_isfinite_d(y)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(y);
    return IND_OK;
}

/* ================================================================== */
/* SplitMix64 PRNG                                                    */
/* ================================================================== */

void ind_splitmix64_init(ind_splitmix64_t *rng, uint64_t seed) {
    if (rng == NULL) {
        return;
    }
    memset(rng, 0, sizeof(*rng));
    rng->state = seed;
}

uint64_t ind_splitmix64_next_u64(ind_splitmix64_t *rng) {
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

double ind_splitmix64_next_bipolar(ind_splitmix64_t *rng) {
    uint64_t r;
    double unit;
    if (rng == NULL) {
        return 0.0;
    }
    r = ind_splitmix64_next_u64(rng);
    unit = (double)(r >> 11u) / 9007199254740992.0;
    return flush_denormal_unchecked(unit * 2.0 - 1.0);
}

/* ================================================================== */
/* Internal Resonator, Bank, Cavity & Excitation Structures           */
/* ================================================================== */

struct ind_modal_resonator {
    double base_freq_hz;
    double current_freq_hz;
    double base_decay_seconds;
    double pole_radius;
    double cos_w;
    double sin_w;
    double gain;
    double weight;
    double u;
    double v;
};

static ind_err_t compute_pole_radius(double sr, double decay_seconds, double *out) {
    double raw = ind_clamp_d(ind_exp_d(-1.0 / (decay_seconds * sr)), 0.0, IND_MAX_POLE_RADIUS);
    return ind_validate_pole_radius(raw, out);
}

static ind_err_t modal_resonator_init_internal(struct ind_modal_resonator *res,
                                             double sample_rate_hz,
                                             double freq_hz,
                                             double decay_seconds,
                                             double gain) {
    double sr = 0.0;
    double valid_freq = 0.0;
    double decay = 0.0;
    double g = 0.0;
    double pole = 0.0;
    double omega;
    double s = 0.0;
    double c = 1.0;
    ind_err_t err;

    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(freq_hz, sr, &valid_freq);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(decay_seconds, 1.0e-4, IND_MAX_DECAY_SECONDS, &decay);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(gain, 0.0, 4.0, &g);
    if (err != IND_OK) { return err; }
    err = compute_pole_radius(sr, decay, &pole);
    if (err != IND_OK) { return err; }

    omega = IND_TWO_PI * valid_freq / sr;
    ind_sincos_d(omega, &s, &c);

    memset(res, 0, sizeof(*res));
    res->base_freq_hz = valid_freq;
    res->current_freq_hz = valid_freq;
    res->base_decay_seconds = decay;
    res->pole_radius = pole;
    res->cos_w = c;
    res->sin_w = s;
    res->gain = g;
    res->weight = 1.0;
    res->u = 0.0;
    res->v = 0.0;
    return IND_OK;
}

static ind_err_t modal_resonator_modulate_internal(struct ind_modal_resonator *res,
                                                 double sample_rate_hz,
                                                 double freq_ratio,
                                                 double decay_scale) {
    double sr = 0.0;
    double ratio = 0.0;
    double d_scale = 0.0;
    double target_freq = 0.0;
    double target_decay = 0.0;
    double new_pole = 0.0;
    double omega;
    double s = 0.0;
    double c = 1.0;
    ind_err_t err;

    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(freq_ratio, 0.1, 16.0, &ratio);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(decay_scale, 0.01, 10.0, &d_scale);
    if (err != IND_OK) { return err; }
    err = ind_clamp_derived_freq_hz(res->base_freq_hz * ratio, sr, &target_freq);
    if (err != IND_OK) { return err; }
    target_decay = ind_clamp_d(res->base_decay_seconds * d_scale, 1.0e-4, IND_MAX_DECAY_SECONDS);
    err = compute_pole_radius(sr, target_decay, &new_pole);
    if (err != IND_OK) { return err; }

    omega = IND_TWO_PI * target_freq / sr;
    ind_sincos_d(omega, &s, &c);
    res->current_freq_hz = target_freq;
    res->pole_radius = new_pole;
    res->cos_w = c;
    res->sin_w = s;
    return IND_OK;
}

static ind_err_t modal_resonator_process_coupled_internal(struct ind_modal_resonator *res,
                                                        double impulse_drive,
                                                        double continuous_drive,
                                                        double *out) {
    double g;
    double cont_scale;
    double u_next;
    double v_next;
    if (!ind_isfinite_d(impulse_drive) || !ind_isfinite_d(continuous_drive)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    g = res->gain * res->weight;
    cont_scale = g * (1.0 - res->pole_radius);
    u_next = res->pole_radius * (res->cos_w * res->u - res->sin_w * res->v)
             + g * impulse_drive
             + cont_scale * continuous_drive;
    v_next = res->pole_radius * (res->sin_w * res->u + res->cos_w * res->v);
    if (!ind_isfinite_d(u_next) || !ind_isfinite_d(v_next)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    res->u = flush_denormal_unchecked(u_next);
    res->v = flush_denormal_unchecked(v_next);
    *out = res->u;
    return IND_OK;
}

static int modal_resonator_equals_internal(const struct ind_modal_resonator *a,
                                           const struct ind_modal_resonator *b) {
    return d_bits_equal(a->base_freq_hz, b->base_freq_hz)
        && d_bits_equal(a->current_freq_hz, b->current_freq_hz)
        && d_bits_equal(a->base_decay_seconds, b->base_decay_seconds)
        && d_bits_equal(a->pole_radius, b->pole_radius)
        && d_bits_equal(a->cos_w, b->cos_w)
        && d_bits_equal(a->sin_w, b->sin_w)
        && d_bits_equal(a->gain, b->gain)
        && d_bits_equal(a->weight, b->weight)
        && d_bits_equal(a->u, b->u)
        && d_bits_equal(a->v, b->v);
}

ind_mode_spec_t ind_mode_spec_default(void) {
    ind_mode_spec_t spec;
    memset(&spec, 0, sizeof(spec));
    spec.ratio = 1.0;
    spec.gain = 1.0;
    spec.decay_seconds = 0.25;
    return spec;
}

ind_err_t ind_mode_spec_validate(const ind_mode_spec_t *in, ind_mode_spec_t *out) {
    ind_mode_spec_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_positive_range_finite(in->ratio, 0.05, 64.0, &clean.ratio);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(in->gain, 0.0, 4.0, &clean.gain);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(in->decay_seconds, 1.0e-4, IND_MAX_DECAY_SECONDS,
                                             &clean.decay_seconds);
    if (err != IND_OK) { return err; }
    *out = clean;
    return IND_OK;
}

ind_err_t ind_modal_resonator_create(double sample_rate_hz, double freq_hz,
                                     double decay_seconds, double gain,
                                     ind_modal_resonator_t **out) {
    struct ind_modal_resonator *res;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    res = (struct ind_modal_resonator *)calloc(1u, sizeof(*res));
    if (res == NULL) {
        return IND_ERR_ALLOC;
    }
    err = modal_resonator_init_internal(res, sample_rate_hz, freq_hz, decay_seconds, gain);
    if (err != IND_OK) {
        zero_and_free(&res, sizeof(*res));
        return err;
    }
    *out = res;
    return IND_OK;
}

ind_err_t ind_modal_resonator_clone(const ind_modal_resonator_t *src,
                                    ind_modal_resonator_t **out) {
    struct ind_modal_resonator *copy;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_modal_resonator *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return IND_OK;
}

int ind_modal_resonator_equals(const ind_modal_resonator_t *a,
                               const ind_modal_resonator_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return modal_resonator_equals_internal(a, b);
}

void ind_modal_resonator_destroy(ind_modal_resonator_t **res) {
    if (res == NULL || *res == NULL) {
        return;
    }
    zero_and_free(res, sizeof(**res));
}

ind_err_t ind_modal_resonator_modulate(ind_modal_resonator_t *res, double sample_rate_hz,
                                       double freq_ratio, double decay_scale) {
    if (res == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return modal_resonator_modulate_internal(res, sample_rate_hz, freq_ratio, decay_scale);
}

ind_err_t ind_modal_resonator_set_weight(ind_modal_resonator_t *res, double weight) {
    double w = 0.0;
    ind_err_t err;
    if (res == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_range_finite(weight, 0.0, 4.0, &w);
    if (err != IND_OK) {
        return err;
    }
    res->weight = w;
    return IND_OK;
}

double ind_modal_resonator_pole_radius(const ind_modal_resonator_t *res) {
    return res == NULL ? 0.0 : res->pole_radius;
}

double ind_modal_resonator_current_freq_hz(const ind_modal_resonator_t *res) {
    return res == NULL ? 0.0 : res->current_freq_hz;
}

ind_err_t ind_modal_resonator_reset(ind_modal_resonator_t *res) {
    if (res == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    res->u = 0.0;
    res->v = 0.0;
    return IND_OK;
}

ind_err_t ind_modal_resonator_process_coupled(ind_modal_resonator_t *res,
                                              double impulse_drive,
                                              double continuous_drive,
                                              double *out) {
    if (res == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return modal_resonator_process_coupled_internal(res, impulse_drive, continuous_drive, out);
}

ind_err_t ind_modal_resonator_process(ind_modal_resonator_t *res, double drive, double *out) {
    return ind_modal_resonator_process_coupled(res, drive, 0.0, out);
}

/* ------------------------------------------------------------------ */
/* ModalBank (heap-allocated modes array, zero hot-path alloc)        */
/* ------------------------------------------------------------------ */

struct ind_modal_bank {
    double sample_rate_hz;
    size_t len;
    struct ind_modal_resonator *modes;
};

static ind_err_t modal_bank_init_from_specs(struct ind_modal_bank *bank,
                                            double sample_rate_hz,
                                            double fundamental_hz,
                                            const ind_mode_spec_t *specs,
                                            size_t num_specs) {
    double sr = 0.0;
    double f0 = 0.0;
    size_t i;
    size_t bytes = 0u;
    struct ind_modal_resonator *modes;
    ind_err_t err;

    if (specs == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(fundamental_hz, sr, &f0);
    if (err != IND_OK) { return err; }
    err = ind_validate_mode_count(num_specs);
    if (err != IND_OK) { return err; }
    if (!checked_mul_size(num_specs, sizeof(*modes), &bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    modes = (struct ind_modal_resonator *)calloc(num_specs, sizeof(*modes));
    if (modes == NULL) {
        return IND_ERR_ALLOC;
    }
    for (i = 0u; i < num_specs; ++i) {
        ind_mode_spec_t clean;
        double mode_hz = 0.0;
        err = ind_mode_spec_validate(&specs[i], &clean);
        if (err != IND_OK) {
            zero_and_free(&modes, bytes);
            return err;
        }
        err = ind_clamp_derived_freq_hz(f0 * clean.ratio, sr, &mode_hz);
        if (err != IND_OK) {
            zero_and_free(&modes, bytes);
            return err;
        }
        err = modal_resonator_init_internal(&modes[i], sr, mode_hz, clean.decay_seconds,
                                            clean.gain);
        if (err != IND_OK) {
            zero_and_free(&modes, bytes);
            return err;
        }
    }
    bank->sample_rate_hz = sr;
    bank->len = num_specs;
    bank->modes = modes;
    return IND_OK;
}

static void modal_bank_cleanup_internal(struct ind_modal_bank *bank) {
    size_t bytes = 0u;
    if (bank == NULL) {
        return;
    }
    if (bank->modes != NULL && checked_mul_size(bank->len, sizeof(*bank->modes), &bytes)) {
        zero_and_free(&bank->modes, bytes);
    } else {
        free(bank->modes);
        bank->modes = NULL;
    }
    bank->len = 0u;
    bank->sample_rate_hz = 0.0;
}

static ind_err_t modal_bank_clone_internal(const struct ind_modal_bank *src,
                                           struct ind_modal_bank *dst) {
    size_t bytes = 0u;
    struct ind_modal_resonator *modes;
    if (src->len == 0u || src->modes == NULL) {
        return IND_ERR_INVALID_CONFIG;
    }
    if (!checked_mul_size(src->len, sizeof(*modes), &bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    modes = (struct ind_modal_resonator *)calloc(src->len, sizeof(*modes));
    if (modes == NULL) {
        return IND_ERR_ALLOC;
    }
    memcpy(modes, src->modes, bytes);
    dst->sample_rate_hz = src->sample_rate_hz;
    dst->len = src->len;
    dst->modes = modes;
    return IND_OK;
}

static int modal_bank_equals_internal(const struct ind_modal_bank *a,
                                      const struct ind_modal_bank *b) {
    size_t i;
    if (!d_bits_equal(a->sample_rate_hz, b->sample_rate_hz) || a->len != b->len) {
        return 0;
    }
    for (i = 0u; i < a->len; ++i) {
        if (!modal_resonator_equals_internal(&a->modes[i], &b->modes[i])) {
            return 0;
        }
    }
    return 1;
}

static void modal_bank_reset_internal(struct ind_modal_bank *bank) {
    size_t i;
    for (i = 0u; i < bank->len; ++i) {
        bank->modes[i].u = 0.0;
        bank->modes[i].v = 0.0;
    }
}

static double modal_bank_max_pole_internal(const struct ind_modal_bank *bank) {
    double m = 0.0;
    size_t i;
    for (i = 0u; i < bank->len; ++i) {
        m = ind_max_d(m, bank->modes[i].pole_radius);
    }
    return m;
}

static ind_err_t modal_bank_modulate_internal(struct ind_modal_bank *bank,
                                              double ratio,
                                              double decay_scale) {
    double r = 0.0;
    double ds = 0.0;
    size_t i;
    ind_err_t err;

    err = ind_validate_positive_range_finite(ratio, 0.1, 16.0, &r);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(decay_scale, 0.01, 10.0, &ds);
    if (err != IND_OK) { return err; }

    for (i = 0u; i < bank->len; ++i) {
        double f_chk = 0.0;
        err = ind_clamp_derived_freq_hz(bank->modes[i].base_freq_hz * r, bank->sample_rate_hz,
                                        &f_chk);
        if (err != IND_OK) { return err; }
    }
    for (i = 0u; i < bank->len; ++i) {
        err = modal_resonator_modulate_internal(&bank->modes[i], bank->sample_rate_hz, r, ds);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

static ind_err_t modal_bank_configure_stroke_internal(struct ind_modal_bank *bank,
                                                      const double *weights,
                                                      size_t num_weights,
                                                      double decay_scale) {
    double clean_weights[IND_MAX_MODES];
    double ds = 0.0;
    size_t i;
    ind_err_t err;

    if (weights == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (num_weights != bank->len || num_weights > IND_MAX_MODES) {
        return IND_ERR_INVALID_CONFIG;
    }
    err = ind_validate_positive_range_finite(decay_scale, 0.01, 10.0, &ds);
    if (err != IND_OK) {
        return err;
    }
    for (i = 0u; i < num_weights; ++i) {
        err = ind_validate_range_finite(weights[i], 0.0, 4.0, &clean_weights[i]);
        if (err != IND_OK) {
            return err;
        }
    }
    /* All inputs validated cleanly before mutating bank->modes. */
    for (i = 0u; i < num_weights; ++i) {
        bank->modes[i].weight = clean_weights[i];
        err = modal_resonator_modulate_internal(&bank->modes[i], bank->sample_rate_hz, 1.0, ds);
        if (err != IND_OK) {
            return err;
        }
    }
    return IND_OK;
}

static ind_err_t modal_bank_process_coupled_internal(struct ind_modal_bank *bank,
                                                     double impulse_drive,
                                                     double continuous_drive,
                                                     double *out) {
    double sum = 0.0;
    size_t i;
    ind_err_t err;
    if (!ind_isfinite_d(impulse_drive) || !ind_isfinite_d(continuous_drive)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    for (i = 0u; i < bank->len; ++i) {
        double sample = 0.0;
        err = modal_resonator_process_coupled_internal(&bank->modes[i], impulse_drive,
                                                       continuous_drive, &sample);
        if (err != IND_OK) {
            return err;
        }
        sum += sample;
    }
    if (!ind_isfinite_d(sum)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(sum);
    return IND_OK;
}

ind_err_t ind_modal_bank_create(double sample_rate_hz, double fundamental_hz,
                                const ind_mode_spec_t *specs, size_t num_specs,
                                ind_modal_bank_t **out) {
    struct ind_modal_bank *bank;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (specs == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    bank = (struct ind_modal_bank *)calloc(1u, sizeof(*bank));
    if (bank == NULL) {
        return IND_ERR_ALLOC;
    }
    err = modal_bank_init_from_specs(bank, sample_rate_hz, fundamental_hz, specs, num_specs);
    if (err != IND_OK) {
        zero_and_free(&bank, sizeof(*bank));
        return err;
    }
    *out = bank;
    return IND_OK;
}

ind_err_t ind_modal_bank_clone(const ind_modal_bank_t *src, ind_modal_bank_t **out) {
    struct ind_modal_bank *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_modal_bank *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    err = modal_bank_clone_internal(src, copy);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_modal_bank_equals(const ind_modal_bank_t *a, const ind_modal_bank_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return modal_bank_equals_internal(a, b);
}

void ind_modal_bank_destroy(ind_modal_bank_t **bank) {
    if (bank == NULL || *bank == NULL) {
        return;
    }
    modal_bank_cleanup_internal(*bank);
    zero_and_free(bank, sizeof(**bank));
}

double ind_modal_bank_sample_rate_hz(const ind_modal_bank_t *bank) {
    return bank == NULL ? 0.0 : bank->sample_rate_hz;
}

size_t ind_modal_bank_len(const ind_modal_bank_t *bank) {
    return bank == NULL ? 0u : bank->len;
}

ind_err_t ind_modal_bank_mode_pole_radius(const ind_modal_bank_t *bank, size_t index,
                                          double *out) {
    if (bank == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (index >= bank->len) {
        return IND_ERR_OUT_OF_RANGE;
    }
    *out = bank->modes[index].pole_radius;
    return IND_OK;
}

ind_err_t ind_modal_bank_mode_freq_hz(const ind_modal_bank_t *bank, size_t index,
                                      double *out) {
    if (bank == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (index >= bank->len) {
        return IND_ERR_OUT_OF_RANGE;
    }
    *out = bank->modes[index].current_freq_hz;
    return IND_OK;
}

ind_err_t ind_modal_bank_reset(ind_modal_bank_t *bank) {
    if (bank == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    modal_bank_reset_internal(bank);
    return IND_OK;
}

ind_err_t ind_modal_bank_apply_modulation(ind_modal_bank_t *bank, double bend_cents,
                                          double decay_scale) {
    double clamped_cents = 0.0;
    double d_scale = 0.0;
    double ratio = 1.0;
    ind_err_t err;

    if (bank == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_range_finite(bend_cents, -IND_MAX_BEND_CENTS, IND_MAX_BEND_CENTS,
                                    &clamped_cents);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(decay_scale, 0.01, 10.0, &d_scale);
    if (err != IND_OK) { return err; }
    err = ind_cents_to_ratio(clamped_cents, &ratio);
    if (err != IND_OK) { return err; }
    return modal_bank_modulate_internal(bank, ratio, d_scale);
}

ind_err_t ind_modal_bank_configure_stroke(ind_modal_bank_t *bank, const double *weights,
                                          size_t num_weights, double decay_scale) {
    if (bank == NULL || weights == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return modal_bank_configure_stroke_internal(bank, weights, num_weights, decay_scale);
}

ind_err_t ind_modal_bank_process_sample_coupled(ind_modal_bank_t *bank, double impulse_drive,
                                                double continuous_drive, double *out) {
    if (bank == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return modal_bank_process_coupled_internal(bank, impulse_drive, continuous_drive, out);
}

ind_err_t ind_modal_bank_process_sample(ind_modal_bank_t *bank, double drive, double *out) {
    return ind_modal_bank_process_sample_coupled(bank, drive, 0.0, out);
}

/* ------------------------------------------------------------------ */
/* HelmholtzCavity                                                    */
/* ------------------------------------------------------------------ */

struct ind_helmholtz_cavity {
    double sample_rate_hz;
    struct ind_modal_resonator resonator;
    double coupling;
    double radiation_gain;
    double last_pressure;
};

static ind_err_t helmholtz_init_internal(struct ind_helmholtz_cavity *cav,
                                         double sample_rate_hz,
                                         double cavity_freq_hz,
                                         double decay_seconds,
                                         double coupling,
                                         double radiation_gain) {
    double sr = 0.0;
    double f = 0.0;
    double k = 0.0;
    double rad = 0.0;
    struct ind_modal_resonator res;
    ind_err_t err;

    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(cavity_freq_hz, sr, &f);
    if (err != IND_OK) { return err; }
    err = ind_validate_coupling(coupling, &k);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(radiation_gain, 0.0, 2.0, &rad);
    if (err != IND_OK) { return err; }
    err = modal_resonator_init_internal(&res, sr, f, decay_seconds, 1.0);
    if (err != IND_OK) { return err; }

    memset(cav, 0, sizeof(*cav));
    cav->sample_rate_hz = sr;
    cav->resonator = res;
    cav->coupling = k;
    cav->radiation_gain = rad;
    cav->last_pressure = 0.0;
    return IND_OK;
}

static double helmholtz_feedback_internal(const struct ind_helmholtz_cavity *cav) {
    return flush_denormal_unchecked(cav->last_pressure * cav->coupling * 0.28);
}

static ind_err_t helmholtz_process_coupled_internal(struct ind_helmholtz_cavity *cav,
                                                    double impulse_drive,
                                                    double membrane_disp,
                                                    double *out) {
    double cont;
    double imp;
    double p = 0.0;
    double res_out;
    ind_err_t err;
    if (!ind_isfinite_d(impulse_drive) || !ind_isfinite_d(membrane_disp)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    cont = membrane_disp * cav->coupling * 0.42;
    imp = impulse_drive * cav->coupling * 0.55;
    err = modal_resonator_process_coupled_internal(&cav->resonator, imp, cont, &p);
    if (err != IND_OK) { return err; }
    cav->last_pressure = flush_denormal_unchecked(p);
    res_out = cav->last_pressure * cav->radiation_gain;
    if (!ind_isfinite_d(res_out)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(res_out);
    return IND_OK;
}

static void helmholtz_reset_internal(struct ind_helmholtz_cavity *cav) {
    cav->resonator.u = 0.0;
    cav->resonator.v = 0.0;
    cav->last_pressure = 0.0;
}

static int helmholtz_equals_internal(const struct ind_helmholtz_cavity *a,
                                     const struct ind_helmholtz_cavity *b) {
    return d_bits_equal(a->sample_rate_hz, b->sample_rate_hz)
        && modal_resonator_equals_internal(&a->resonator, &b->resonator)
        && d_bits_equal(a->coupling, b->coupling)
        && d_bits_equal(a->radiation_gain, b->radiation_gain)
        && d_bits_equal(a->last_pressure, b->last_pressure);
}

ind_err_t ind_helmholtz_cavity_create(double sample_rate_hz, double cavity_freq_hz,
                                      double decay_seconds, double coupling,
                                      double radiation_gain,
                                      ind_helmholtz_cavity_t **out) {
    struct ind_helmholtz_cavity *cav;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    cav = (struct ind_helmholtz_cavity *)calloc(1u, sizeof(*cav));
    if (cav == NULL) {
        return IND_ERR_ALLOC;
    }
    err = helmholtz_init_internal(cav, sample_rate_hz, cavity_freq_hz, decay_seconds,
                                  coupling, radiation_gain);
    if (err != IND_OK) {
        zero_and_free(&cav, sizeof(*cav));
        return err;
    }
    *out = cav;
    return IND_OK;
}

ind_err_t ind_helmholtz_cavity_clone(const ind_helmholtz_cavity_t *src,
                                     ind_helmholtz_cavity_t **out) {
    struct ind_helmholtz_cavity *copy;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_helmholtz_cavity *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return IND_OK;
}

int ind_helmholtz_cavity_equals(const ind_helmholtz_cavity_t *a,
                                const ind_helmholtz_cavity_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return helmholtz_equals_internal(a, b);
}

void ind_helmholtz_cavity_destroy(ind_helmholtz_cavity_t **cav) {
    if (cav == NULL || *cav == NULL) {
        return;
    }
    zero_and_free(cav, sizeof(**cav));
}

double ind_helmholtz_cavity_membrane_feedback(const ind_helmholtz_cavity_t *cav) {
    return cav == NULL ? 0.0 : helmholtz_feedback_internal(cav);
}

double ind_helmholtz_cavity_pole_radius(const ind_helmholtz_cavity_t *cav) {
    return cav == NULL ? 0.0 : cav->resonator.pole_radius;
}

double ind_helmholtz_cavity_current_freq_hz(const ind_helmholtz_cavity_t *cav) {
    return cav == NULL ? 0.0 : cav->resonator.current_freq_hz;
}

ind_err_t ind_helmholtz_cavity_modulate(ind_helmholtz_cavity_t *cav, double freq_ratio,
                                        double decay_scale) {
    if (cav == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return modal_resonator_modulate_internal(&cav->resonator, cav->sample_rate_hz,
                                             freq_ratio, decay_scale);
}

ind_err_t ind_helmholtz_cavity_process_sample(ind_helmholtz_cavity_t *cav,
                                              double membrane_disp, double *out) {
    return ind_helmholtz_cavity_process_coupled(cav, 0.0, membrane_disp, out);
}

ind_err_t ind_helmholtz_cavity_process_coupled(ind_helmholtz_cavity_t *cav,
                                               double impulse_drive,
                                               double membrane_disp, double *out) {
    if (cav == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return helmholtz_process_coupled_internal(cav, impulse_drive, membrane_disp, out);
}

ind_err_t ind_helmholtz_cavity_reset(ind_helmholtz_cavity_t *cav) {
    if (cav == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    helmholtz_reset_internal(cav);
    return IND_OK;
}

/* ------------------------------------------------------------------ */
/* StrikeExcitation                                                   */
/* ------------------------------------------------------------------ */

typedef struct {
    double sample_rate_hz;
    size_t pulse_total;
    size_t pulse_pos;
    double pulse_amp;
    double noise_env;
    double noise_decay_mul;
    double noise_amp;
    double noise_lp_state;
    double noise_lp_alpha;
    double bend_env;
    double bend_decay_mul;
    double bend_start_cents;
    double bend_end_cents;
    ind_splitmix64_t rng;
} ind_strike_exc_t;

static double compute_noise_lp_alpha(double sr, double cutoff_hz) {
    return ind_clamp_d(1.0 - ind_exp_d(-(2.0 * IND_PI) * cutoff_hz / sr), 1.0e-6, 1.0);
}

static ind_err_t strike_exc_init(ind_strike_exc_t *exc, double sample_rate_hz, uint64_t seed) {
    double sr = 0.0;
    ind_err_t err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    memset(exc, 0, sizeof(*exc));
    exc->sample_rate_hz = sr;
    exc->noise_decay_mul = 0.99;
    exc->noise_lp_state = 0.0;
    exc->noise_lp_alpha = compute_noise_lp_alpha(sr, 2200.0);
    exc->bend_decay_mul = 0.999;
    ind_splitmix64_init(&exc->rng, seed);
    return IND_OK;
}

static ind_err_t strike_exc_set_noise_cutoff_hz(ind_strike_exc_t *exc, double cutoff_hz) {
    double valid_hz = 0.0;
    ind_err_t err = ind_validate_frequency_hz(cutoff_hz, exc->sample_rate_hz, &valid_hz);
    if (err != IND_OK) { return err; }
    exc->noise_lp_alpha = compute_noise_lp_alpha(exc->sample_rate_hz, valid_hz);
    return IND_OK;
}

static ind_err_t strike_exc_trigger(ind_strike_exc_t *exc,
                                    double velocity,
                                    double pulse_ms,
                                    double noise_amp,
                                    double noise_decay_ms,
                                    double bend_start_cents,
                                    double bend_end_cents,
                                    double bend_decay_ms) {
    double vel = 0.0;
    double p_ms = 0.0;
    double n_amp = 0.0;
    double n_ms = 0.0;
    double b_start = 0.0;
    double b_end = 0.0;
    double b_ms = 0.0;
    double p_samples_f;
    size_t p_samples;
    double n_samples;
    double n_mul;
    double b_mul;
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(pulse_ms, 0.1, 40.0, &p_ms);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(noise_amp, 0.0, 2.0, &n_amp);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(noise_decay_ms, 0.1, 500.0, &n_ms);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(bend_start_cents, -IND_MAX_BEND_CENTS, IND_MAX_BEND_CENTS,
                                    &b_start);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(bend_end_cents, -IND_MAX_BEND_CENTS, IND_MAX_BEND_CENTS,
                                    &b_end);
    if (err != IND_OK) { return err; }
    err = ind_validate_positive_range_finite(bend_decay_ms, 1.0, 2000.0, &b_ms);
    if (err != IND_OK) { return err; }

    p_samples_f = ind_clamp_d(ind_round_d((p_ms * 0.001) * exc->sample_rate_hz), 1.0, 2048.0);
    p_samples = (size_t)p_samples_f;
    n_samples = ind_max_d(n_ms * 0.001 * exc->sample_rate_hz, 1.0);
    n_mul = ind_clamp_d(ind_exp_d(-1.0 / n_samples), 0.0, IND_MAX_POLE_RADIUS);
    b_mul = ind_clamp_d(ind_exp_d(-1.0 / (b_ms * 0.001 * exc->sample_rate_hz)), 0.0,
                        IND_MAX_POLE_RADIUS);

    exc->pulse_total = p_samples;
    exc->pulse_pos = 0u;
    exc->pulse_amp = flush_denormal_unchecked(vel * (IND_PIO2 / (double)p_samples) * 0.45);
    exc->noise_env = flush_denormal_unchecked(vel);
    exc->noise_decay_mul = n_mul;
    exc->noise_amp = flush_denormal_unchecked(n_amp * (1.0 / ind_sqrt_d(n_samples)) * 0.85);
    exc->bend_env = 1.0;
    exc->bend_decay_mul = b_mul;
    exc->bend_start_cents = b_start;
    exc->bend_end_cents = b_end;
    return IND_OK;
}

static void strike_exc_reset(ind_strike_exc_t *exc) {
    exc->pulse_total = 0u;
    exc->pulse_pos = 0u;
    exc->pulse_amp = 0.0;
    exc->noise_env = 0.0;
    exc->noise_lp_state = 0.0;
    exc->bend_env = 0.0;
}

static ind_err_t strike_exc_next_step(ind_strike_exc_t *exc, double *drive_out,
                                      double *bend_cents_out) {
    double drive = 0.0;
    double bend_cents;
    if (exc->pulse_pos < exc->pulse_total && exc->pulse_total > 0u) {
        double phase = ((double)exc->pulse_pos + 0.5) / (double)exc->pulse_total;
        drive += exc->pulse_amp * ind_sin_d(IND_PI * phase);
        exc->pulse_pos += 1u;
    }
    if (exc->noise_env > 0.0 || exc->noise_lp_state != 0.0) {
        double raw_noise = 0.0;
        double filtered;
        if (exc->noise_env > 0.0) {
            raw_noise = exc->noise_env * exc->noise_amp * ind_splitmix64_next_bipolar(&exc->rng);
            exc->noise_env = flush_denormal_unchecked(exc->noise_env * exc->noise_decay_mul);
        }
        filtered = exc->noise_lp_state + exc->noise_lp_alpha * (raw_noise - exc->noise_lp_state);
        exc->noise_lp_state = flush_denormal_unchecked(filtered);
        drive += exc->noise_lp_state;
    }
    if (exc->bend_env > 0.0) {
        double c = exc->bend_end_cents
                   + (exc->bend_start_cents - exc->bend_end_cents) * exc->bend_env;
        exc->bend_env = flush_denormal_unchecked(exc->bend_env * exc->bend_decay_mul);
        bend_cents = flush_denormal_unchecked(c);
    } else {
        bend_cents = exc->bend_end_cents;
    }
    if (!ind_isfinite_d(drive) || !ind_isfinite_d(bend_cents)) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    *drive_out = flush_denormal_unchecked(drive);
    *bend_cents_out = bend_cents;
    return IND_OK;
}

static int strike_exc_equals(const ind_strike_exc_t *a, const ind_strike_exc_t *b) {
    return d_bits_equal(a->sample_rate_hz, b->sample_rate_hz)
        && a->pulse_total == b->pulse_total
        && a->pulse_pos == b->pulse_pos
        && d_bits_equal(a->pulse_amp, b->pulse_amp)
        && d_bits_equal(a->noise_env, b->noise_env)
        && d_bits_equal(a->noise_decay_mul, b->noise_decay_mul)
        && d_bits_equal(a->noise_amp, b->noise_amp)
        && d_bits_equal(a->noise_lp_state, b->noise_lp_state)
        && d_bits_equal(a->noise_lp_alpha, b->noise_lp_alpha)
        && d_bits_equal(a->bend_env, b->bend_env)
        && d_bits_equal(a->bend_decay_mul, b->bend_decay_mul)
        && d_bits_equal(a->bend_start_cents, b->bend_start_cents)
        && d_bits_equal(a->bend_end_cents, b->bend_end_cents)
        && a->rng.state == b->rng.state;
}

/* ================================================================== */
/* Modal Spec Tables                                                  */
/* ================================================================== */

static const ind_mode_spec_t DAYAN_MODE_SPECS[7] = {
    {1.00, 1.00, 0.38},
    {2.00, 0.72, 0.28},
    {3.00, 0.32, 0.13},
    {4.00, 0.11, 0.055},
    {5.00, 0.04, 0.028},
    {1.59, 0.13, 0.032},
    {2.92, 0.06, 0.020}
};

static const ind_mode_spec_t BAYAN_MODE_SPECS[5] = {
    {1.00, 1.60, 0.52},
    {1.58, 0.28, 0.18},
    {2.00, 0.18, 0.12},
    {2.68, 0.06, 0.045},
    {3.45, 0.03, 0.022}
};

static const ind_mode_spec_t BARREL_TREBLE_SPECS[7] = {
    {1.00, 1.05, 0.46},
    {2.00, 0.90, 0.38},
    {3.00, 0.65, 0.28},
    {4.00, 0.42, 0.20},
    {5.00, 0.25, 0.14},
    {1.52, 0.48, 0.30},
    {2.51, 0.34, 0.18}
};

static const ind_mode_spec_t BARREL_BASS_SPECS[5] = {
    {1.00, 1.25, 0.60},
    {1.48, 0.58, 0.34},
    {2.02, 0.46, 0.25},
    {2.75, 0.26, 0.13},
    {3.60, 0.15, 0.08}
};

static const ind_mode_spec_t GHATAM_SHELL_SPECS[6] = {
    {1.00, 0.85, 0.24},
    {2.76, 0.95, 0.20},
    {4.18, 0.72, 0.16},
    {5.92, 0.55, 0.12},
    {7.64, 0.38, 0.09},
    {9.35, 0.24, 0.06}
};

static const ind_mode_spec_t KANJIRA_MEMBRANE_SPECS[5] = {
    {1.00, 1.15, 0.32},
    {1.59, 0.72, 0.22},
    {2.14, 0.50, 0.16},
    {2.65, 0.34, 0.11},
    {3.16, 0.22, 0.07}
};

static const ind_mode_spec_t KANJIRA_JINGLE_SPECS[4] = {
    {2.10, 0.65, 0.09},
    {2.92, 0.72, 0.075},
    {3.81, 0.60, 0.06},
    {4.73, 0.48, 0.048}
};

static const ind_mode_spec_t DHOLAK_TREBLE_SPECS[5] = {
    {1.00, 1.00, 0.32},
    {1.72, 0.85, 0.24},
    {2.38, 0.62, 0.18},
    {3.12, 0.42, 0.12},
    {4.05, 0.24, 0.08}
};

static const ind_mode_spec_t DHOLAK_BASS_SPECS[4] = {
    {1.00, 1.20, 0.46},
    {1.56, 0.55, 0.26},
    {2.12, 0.38, 0.16},
    {2.88, 0.20, 0.09}
};

/* ================================================================== */
/* 1. Tabla (Dayan, Bayan, Compound Strokes)                          */
/* ================================================================== */

ind_tabla_stroke_t ind_tabla_stroke_dayan(ind_dayan_stroke_t ds) {
    ind_tabla_stroke_t s;
    memset(&s, 0, sizeof(s));
    s.kind = IND_TABLA_STROKE_DAYAN;
    s.dayan = ds;
    s.bayan = IND_BAYAN_GE;
    return s;
}

ind_tabla_stroke_t ind_tabla_stroke_bayan(ind_bayan_stroke_t bs) {
    ind_tabla_stroke_t s;
    memset(&s, 0, sizeof(s));
    s.kind = IND_TABLA_STROKE_BAYAN;
    s.dayan = IND_DAYAN_NA;
    s.bayan = bs;
    return s;
}

ind_tabla_stroke_t ind_tabla_stroke_compound(ind_tabla_stroke_kind_t kind) {
    ind_tabla_stroke_t s;
    memset(&s, 0, sizeof(s));
    s.kind = kind;
    s.dayan = IND_DAYAN_NA;
    s.bayan = IND_BAYAN_GE;
    return s;
}

ind_dayan_config_t ind_dayan_default_config(void) {
    ind_dayan_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.fundamental_hz = 293.66;
    cfg.syahi_harmonics = 0.85;
    cfg.damping = 0.25;
    cfg.seed = UINT64_C(0x1D040001);
    return cfg;
}

ind_bayan_config_t ind_bayan_default_config(void) {
    ind_bayan_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.fundamental_hz = 82.41;
    cfg.cavity_hz = 96.0;
    cfg.cavity_coupling = 0.55;
    cfg.heel_pressure = 0.25;
    cfg.damping = 0.18;
    cfg.seed = UINT64_C(0x1D040002);
    return cfg;
}

ind_tabla_config_t ind_tabla_default_config(void) {
    ind_tabla_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.dayan = ind_dayan_default_config();
    cfg.bayan = ind_bayan_default_config();
    cfg.dayan_level = 0.72;
    cfg.bayan_level = 1.25;
    return cfg;
}

ind_err_t ind_dayan_validate_config(double sample_rate_hz, const ind_dayan_config_t *in,
                                    ind_dayan_config_t *out) {
    double sr = 0.0;
    ind_dayan_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->fundamental_hz, sr, &clean.fundamental_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->syahi_harmonics, &clean.syahi_harmonics);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

ind_err_t ind_bayan_validate_config(double sample_rate_hz, const ind_bayan_config_t *in,
                                    ind_bayan_config_t *out) {
    double sr = 0.0;
    ind_bayan_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->fundamental_hz, sr, &clean.fundamental_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->cavity_hz, sr, &clean.cavity_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_coupling(in->cavity_coupling, &clean.cavity_coupling);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->heel_pressure, &clean.heel_pressure);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

ind_err_t ind_tabla_validate_config(double sample_rate_hz, const ind_tabla_config_t *in,
                                    ind_tabla_config_t *out) {
    double sr = 0.0;
    ind_tabla_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_dayan_validate_config(sr, &in->dayan, &clean.dayan);
    if (err != IND_OK) { return err; }
    err = ind_bayan_validate_config(sr, &in->bayan, &clean.bayan);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(in->dayan_level, 0.0, 2.0, &clean.dayan_level);
    if (err != IND_OK) { return err; }
    err = ind_validate_range_finite(in->bayan_level, 0.0, 2.0, &clean.bayan_level);
    if (err != IND_OK) { return err; }
    *out = clean;
    return IND_OK;
}

/* Dayan */
struct ind_dayan {
    ind_dayan_config_t config;
    struct ind_modal_bank bank;
    ind_strike_exc_t excitation;
    double stroke_decay_scale;
    double last_bend_cents;
    int bend_dirty;
};

static int dayan_config_equals(const ind_dayan_config_t *a, const ind_dayan_config_t *b) {
    return d_bits_equal(a->fundamental_hz, b->fundamental_hz)
        && d_bits_equal(a->syahi_harmonics, b->syahi_harmonics)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t dayan_init_internal(struct ind_dayan *d, double sample_rate_hz,
                                     const ind_dayan_config_t *config) {
    double sr = 0.0;
    ind_dayan_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_dayan_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(d, 0, sizeof(*d));
    err = modal_bank_init_from_specs(&d->bank, sr, cfg.fundamental_hz, DAYAN_MODE_SPECS, 7u);
    if (err != IND_OK) { return err; }
    err = strike_exc_init(&d->excitation, sr, cfg.seed);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&d->bank);
        return err;
    }
    err = strike_exc_set_noise_cutoff_hz(&d->excitation, 2200.0);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&d->bank);
        return err;
    }
    d->config = cfg;
    d->stroke_decay_scale = 1.0;
    d->last_bend_cents = 0.0;
    d->bend_dirty = 0;
    return IND_OK;
}

static void dayan_cleanup_internal(struct ind_dayan *d) {
    modal_bank_cleanup_internal(&d->bank);
    secure_zero_bytes(d, sizeof(*d));
}

static ind_err_t dayan_trigger_internal(struct ind_dayan *d, ind_dayan_stroke_t stroke,
                                        double velocity) {
    double vel = 0.0;
    double h;
    double damp_factor;
    double weights[7];
    double stroke_decay;
    double pulse_ms;
    double noise_amp;
    double noise_ms;
    double b_start;
    double b_end;
    double b_ms;
    double decay_scale;
    ind_strike_exc_t next_exc;
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }

    h = d->config.syahi_harmonics;
    damp_factor = 1.15 - 0.70 * d->config.damping;

    switch (stroke) {
        case IND_DAYAN_NA:
        case IND_DAYAN_TA:
            weights[0] = 0.48; weights[1] = 1.05 * h + 0.15; weights[2] = 0.50 * h;
            weights[3] = 0.18 * h; weights[4] = 0.07 * h; weights[5] = 0.20; weights[6] = 0.10;
            stroke_decay = 0.85; pulse_ms = 2.4; noise_amp = 0.16; noise_ms = 5.0;
            b_start = 35.0; b_end = 0.0; b_ms = 18.0;
            break;
        case IND_DAYAN_TIN:
            weights[0] = 0.95; weights[1] = 1.05 * h + 0.1; weights[2] = 0.68 * h;
            weights[3] = 0.35 * h; weights[4] = 0.18 * h; weights[5] = 0.25; weights[6] = 0.14;
            stroke_decay = 1.25; pulse_ms = 3.0; noise_amp = 0.11; noise_ms = 7.0;
            b_start = 35.0; b_end = 0.0; b_ms = 18.0;
            break;
        case IND_DAYAN_TUN:
            weights[0] = 1.30; weights[1] = 0.45 * h; weights[2] = 0.22 * h;
            weights[3] = 0.10 * h; weights[4] = 0.05 * h; weights[5] = 0.12; weights[6] = 0.06;
            stroke_decay = 1.45; pulse_ms = 3.2; noise_amp = 0.08; noise_ms = 6.0;
            b_start = 0.0; b_end = 0.0; b_ms = 20.0;
            break;
        case IND_DAYAN_TE:
        case IND_DAYAN_TI:
            weights[0] = 0.32; weights[1] = 0.22; weights[2] = 0.14;
            weights[3] = 0.08; weights[4] = 0.04; weights[5] = 0.62; weights[6] = 0.48;
            stroke_decay = 0.14; pulse_ms = 1.1; noise_amp = 0.55; noise_ms = 3.5;
            b_start = 0.0; b_end = 0.0; b_ms = 20.0;
            break;
        case IND_DAYAN_RE:
            weights[0] = 0.26; weights[1] = 0.28; weights[2] = 0.16;
            weights[3] = 0.09; weights[4] = 0.05; weights[5] = 0.50; weights[6] = 0.38;
            stroke_decay = 0.18; pulse_ms = 1.2; noise_amp = 0.48; noise_ms = 3.8;
            b_start = 0.0; b_end = 0.0; b_ms = 20.0;
            break;
        default:
            return IND_ERR_OUT_OF_RANGE;
    }

    decay_scale = ind_clamp_d(stroke_decay * damp_factor, 0.02, 8.0);
    next_exc = d->excitation;
    err = strike_exc_trigger(&next_exc, vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
    if (err != IND_OK) { return err; }
    err = modal_bank_configure_stroke_internal(&d->bank, weights, 7u, decay_scale);
    if (err != IND_OK) { return err; }
    d->excitation = next_exc;
    d->stroke_decay_scale = decay_scale;
    d->bend_dirty = 1;
    return IND_OK;
}

static ind_err_t dayan_process_sample_internal(struct ind_dayan *d, double *out) {
    double drive = 0.0;
    double contour_cents = 0.0;
    double target_cents;
    double bank_out = 0.0;
    ind_err_t err;
    err = strike_exc_next_step(&d->excitation, &drive, &contour_cents);
    if (err != IND_OK) { return err; }
    target_cents = flush_denormal_unchecked(ind_clamp_d(contour_cents, -1200.0, 1200.0));
    if (d->bend_dirty || ind_abs_d(target_cents - d->last_bend_cents) > 0.25) {
        double ratio = 1.0;
        err = ind_cents_to_ratio(target_cents, &ratio);
        if (err != IND_OK) { return err; }
        err = modal_bank_modulate_internal(&d->bank, ratio, d->stroke_decay_scale);
        if (err != IND_OK) { return err; }
        d->last_bend_cents = target_cents;
        d->bend_dirty = 0;
    }
    err = modal_bank_process_coupled_internal(&d->bank, drive, 0.0, &bank_out);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip(bank_out * 0.72, out);
}

ind_err_t ind_dayan_create(double sample_rate_hz, const ind_dayan_config_t *config,
                           ind_dayan_t **out) {
    struct ind_dayan *drum;
    ind_dayan_config_t def;
    const ind_dayan_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_dayan_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_dayan *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = dayan_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_dayan_clone(const ind_dayan_t *src, ind_dayan_t **out) {
    struct ind_dayan *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_dayan *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    copy->bank.modes = NULL;
    err = modal_bank_clone_internal(&src->bank, &copy->bank);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_dayan_equals(const ind_dayan_t *a, const ind_dayan_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return dayan_config_equals(&a->config, &b->config)
        && modal_bank_equals_internal(&a->bank, &b->bank)
        && strike_exc_equals(&a->excitation, &b->excitation)
        && d_bits_equal(a->stroke_decay_scale, b->stroke_decay_scale)
        && d_bits_equal(a->last_bend_cents, b->last_bend_cents)
        && a->bend_dirty == b->bend_dirty;
}

void ind_dayan_destroy(ind_dayan_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    dayan_cleanup_internal(*drum);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_dayan_trigger(ind_dayan_t *drum, ind_dayan_stroke_t stroke, double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return dayan_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_dayan_reset(ind_dayan_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    modal_bank_reset_internal(&drum->bank);
    strike_exc_reset(&drum->excitation);
    drum->stroke_decay_scale = 1.0;
    drum->last_bend_cents = 0.0;
    drum->bend_dirty = 0;
    return IND_OK;
}

double ind_dayan_sample_rate_hz(const ind_dayan_t *drum) {
    return drum == NULL ? 0.0 : drum->bank.sample_rate_hz;
}

double ind_dayan_max_pole_radius(const ind_dayan_t *drum) {
    return drum == NULL ? 0.0 : modal_bank_max_pole_internal(&drum->bank);
}

ind_err_t ind_dayan_process_sample(ind_dayan_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return dayan_process_sample_internal(drum, out);
}

ind_err_t ind_dayan_render_block(ind_dayan_t *drum, double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = dayan_process_sample_internal(drum, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* Bayan */
struct ind_bayan {
    ind_bayan_config_t config;
    struct ind_modal_bank bank;
    struct ind_helmholtz_cavity cavity;
    ind_strike_exc_t excitation;
    double stroke_decay_scale;
    double last_bend_cents;
    int bend_dirty;
};

static int bayan_config_equals(const ind_bayan_config_t *a, const ind_bayan_config_t *b) {
    return d_bits_equal(a->fundamental_hz, b->fundamental_hz)
        && d_bits_equal(a->cavity_hz, b->cavity_hz)
        && d_bits_equal(a->cavity_coupling, b->cavity_coupling)
        && d_bits_equal(a->heel_pressure, b->heel_pressure)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t bayan_init_internal(struct ind_bayan *b, double sample_rate_hz,
                                     const ind_bayan_config_t *config) {
    double sr = 0.0;
    ind_bayan_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_bayan_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(b, 0, sizeof(*b));
    err = modal_bank_init_from_specs(&b->bank, sr, cfg.fundamental_hz, BAYAN_MODE_SPECS, 5u);
    if (err != IND_OK) { return err; }
    err = helmholtz_init_internal(&b->cavity, sr, cfg.cavity_hz, 0.42, cfg.cavity_coupling, 0.65);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&b->bank);
        return err;
    }
    err = strike_exc_init(&b->excitation, sr, cfg.seed);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&b->bank);
        secure_zero_bytes(b, sizeof(*b));
        return err;
    }
    err = strike_exc_set_noise_cutoff_hz(&b->excitation, 700.0);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&b->bank);
        secure_zero_bytes(b, sizeof(*b));
        return err;
    }
    b->config = cfg;
    b->stroke_decay_scale = 1.0;
    b->last_bend_cents = 0.0;
    b->bend_dirty = 0;
    return IND_OK;
}

static void bayan_cleanup_internal(struct ind_bayan *b) {
    modal_bank_cleanup_internal(&b->bank);
    secure_zero_bytes(b, sizeof(*b));
}

static ind_err_t bayan_trigger_internal(struct ind_bayan *b, ind_bayan_stroke_t stroke,
                                        double velocity) {
    double vel = 0.0;
    double damp_factor;
    double weights[5];
    double stroke_decay;
    double pulse_ms;
    double noise_amp;
    double noise_ms;
    double b_start;
    double b_end;
    double b_ms;
    double decay_scale;
    ind_strike_exc_t next_exc;
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }

    damp_factor = 1.15 - 0.65 * b->config.damping;

    switch (stroke) {
        case IND_BAYAN_GE:
            weights[0] = 1.20; weights[1] = 0.52; weights[2] = 0.45;
            weights[3] = 0.20; weights[4] = 0.10;
            stroke_decay = 1.15; pulse_ms = 8.0; noise_amp = 0.08; noise_ms = 7.0;
            b_start = -110.0; b_end = 170.0; b_ms = 140.0;
            break;
        case IND_BAYAN_GHE:
            weights[0] = 1.35; weights[1] = 0.62; weights[2] = 0.52;
            weights[3] = 0.25; weights[4] = 0.14;
            stroke_decay = 1.28; pulse_ms = 8.8; noise_amp = 0.10; noise_ms = 8.0;
            b_start = -110.0; b_end = 170.0; b_ms = 140.0;
            break;
        case IND_BAYAN_KE:
        case IND_BAYAN_KA:
            weights[0] = 0.24; weights[1] = 0.18; weights[2] = 0.16;
            weights[3] = 0.42; weights[4] = 0.35;
            stroke_decay = 0.12; pulse_ms = 1.6; noise_amp = 0.65; noise_ms = 5.0;
            b_start = 0.0; b_end = 0.0; b_ms = 15.0;
            break;
        case IND_BAYAN_KAT:
            weights[0] = 0.30; weights[1] = 0.36; weights[2] = 0.28;
            weights[3] = 0.55; weights[4] = 0.42;
            stroke_decay = 0.20; pulse_ms = 1.4; noise_amp = 0.58; noise_ms = 4.5;
            b_start = 60.0; b_end = 0.0; b_ms = 25.0;
            break;
        default:
            return IND_ERR_OUT_OF_RANGE;
    }

    decay_scale = ind_clamp_d(stroke_decay * damp_factor, 0.02, 8.0);
    next_exc = b->excitation;
    err = strike_exc_trigger(&next_exc, vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
    if (err != IND_OK) { return err; }
    err = modal_bank_configure_stroke_internal(&b->bank, weights, 5u, decay_scale);
    if (err != IND_OK) { return err; }
    b->excitation = next_exc;
    b->stroke_decay_scale = decay_scale;
    b->bend_dirty = 1;
    return IND_OK;
}

static ind_err_t bayan_process_sample_internal(struct ind_bayan *b, double *out) {
    double drive = 0.0;
    double contour_cents = 0.0;
    double heel_cents;
    double target_cents;
    double mem = 0.0;
    double cav = 0.0;
    ind_err_t err;

    err = strike_exc_next_step(&b->excitation, &drive, &contour_cents);
    if (err != IND_OK) { return err; }
    heel_cents = b->config.heel_pressure * 260.0;
    target_cents = flush_denormal_unchecked(
        ind_clamp_d(contour_cents + heel_cents, -1200.0, 1200.0));
    if (b->bend_dirty || ind_abs_d(target_cents - b->last_bend_cents) > 0.25) {
        double ratio = 1.0;
        err = ind_cents_to_ratio(target_cents, &ratio);
        if (err != IND_OK) { return err; }
        err = modal_bank_modulate_internal(&b->bank, ratio, b->stroke_decay_scale);
        if (err != IND_OK) { return err; }
        err = modal_resonator_modulate_internal(&b->cavity.resonator, b->cavity.sample_rate_hz,
                                                ind_sqrt_d(ratio), 1.0);
        if (err != IND_OK) { return err; }
        b->last_bend_cents = target_cents;
        b->bend_dirty = 0;
    }
    err = modal_bank_process_coupled_internal(&b->bank, drive,
                                              helmholtz_feedback_internal(&b->cavity), &mem);
    if (err != IND_OK) { return err; }
    err = helmholtz_process_coupled_internal(&b->cavity, 0.0, mem, &cav);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip((mem + cav) * 0.92, out);
}

ind_err_t ind_bayan_create(double sample_rate_hz, const ind_bayan_config_t *config,
                           ind_bayan_t **out) {
    struct ind_bayan *drum;
    ind_bayan_config_t def;
    const ind_bayan_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_bayan_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_bayan *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = bayan_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_bayan_clone(const ind_bayan_t *src, ind_bayan_t **out) {
    struct ind_bayan *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_bayan *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    copy->bank.modes = NULL;
    err = modal_bank_clone_internal(&src->bank, &copy->bank);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_bayan_equals(const ind_bayan_t *a, const ind_bayan_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return bayan_config_equals(&a->config, &b->config)
        && modal_bank_equals_internal(&a->bank, &b->bank)
        && helmholtz_equals_internal(&a->cavity, &b->cavity)
        && strike_exc_equals(&a->excitation, &b->excitation)
        && d_bits_equal(a->stroke_decay_scale, b->stroke_decay_scale)
        && d_bits_equal(a->last_bend_cents, b->last_bend_cents)
        && a->bend_dirty == b->bend_dirty;
}

void ind_bayan_destroy(ind_bayan_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    bayan_cleanup_internal(*drum);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_bayan_set_heel_pressure(ind_bayan_t *drum, double heel_pressure) {
    double p = 0.0;
    ind_err_t err;
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_unit(heel_pressure, &p);
    if (err != IND_OK) { return err; }
    drum->config.heel_pressure = p;
    drum->bend_dirty = 1;
    return IND_OK;
}

ind_err_t ind_bayan_trigger(ind_bayan_t *drum, ind_bayan_stroke_t stroke, double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return bayan_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_bayan_reset(ind_bayan_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    modal_bank_reset_internal(&drum->bank);
    helmholtz_reset_internal(&drum->cavity);
    strike_exc_reset(&drum->excitation);
    drum->stroke_decay_scale = 1.0;
    drum->last_bend_cents = 0.0;
    drum->bend_dirty = 0;
    return IND_OK;
}

double ind_bayan_sample_rate_hz(const ind_bayan_t *drum) {
    return drum == NULL ? 0.0 : drum->bank.sample_rate_hz;
}

double ind_bayan_max_pole_radius(const ind_bayan_t *drum) {
    if (drum == NULL) {
        return 0.0;
    }
    return ind_max_d(modal_bank_max_pole_internal(&drum->bank),
                     drum->cavity.resonator.pole_radius);
}

ind_err_t ind_bayan_process_sample(ind_bayan_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return bayan_process_sample_internal(drum, out);
}

ind_err_t ind_bayan_render_block(ind_bayan_t *drum, double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = bayan_process_sample_internal(drum, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* Tabla */
typedef struct {
    size_t remaining_samples;
    ind_tabla_stroke_t stroke;
    double velocity;
    int active;
} ind_micro_tap_t;

struct ind_tabla {
    double sample_rate_hz;
    struct ind_dayan dayan;
    struct ind_bayan bayan;
    double dayan_level;
    double bayan_level;
    ind_micro_tap_t micro_taps[4];
};

static ind_err_t tabla_init_internal(struct ind_tabla *t, double sample_rate_hz,
                                     const ind_tabla_config_t *config) {
    double sr = 0.0;
    ind_tabla_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_tabla_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(t, 0, sizeof(*t));
    err = dayan_init_internal(&t->dayan, sr, &cfg.dayan);
    if (err != IND_OK) { return err; }
    err = bayan_init_internal(&t->bayan, sr, &cfg.bayan);
    if (err != IND_OK) {
        dayan_cleanup_internal(&t->dayan);
        return err;
    }
    t->sample_rate_hz = sr;
    t->dayan_level = cfg.dayan_level;
    t->bayan_level = cfg.bayan_level;
    return IND_OK;
}

static void tabla_cleanup_internal(struct ind_tabla *t) {
    dayan_cleanup_internal(&t->dayan);
    bayan_cleanup_internal(&t->bayan);
    secure_zero_bytes(t, sizeof(*t));
}

static ind_err_t tabla_clone_internal(const struct ind_tabla *src, struct ind_tabla *dst) {
    ind_err_t err;
    *dst = *src;
    dst->dayan.bank.modes = NULL;
    dst->bayan.bank.modes = NULL;
    err = modal_bank_clone_internal(&src->dayan.bank, &dst->dayan.bank);
    if (err != IND_OK) {
        secure_zero_bytes(dst, sizeof(*dst));
        return err;
    }
    err = modal_bank_clone_internal(&src->bayan.bank, &dst->bayan.bank);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&dst->dayan.bank);
        secure_zero_bytes(dst, sizeof(*dst));
        return err;
    }
    return IND_OK;
}

static int tabla_equals_internal(const struct ind_tabla *a, const struct ind_tabla *b) {
    size_t i;
    if (!d_bits_equal(a->sample_rate_hz, b->sample_rate_hz)
        || !d_bits_equal(a->dayan_level, b->dayan_level)
        || !d_bits_equal(a->bayan_level, b->bayan_level)
        || !ind_dayan_equals(&a->dayan, &b->dayan)
        || !ind_bayan_equals(&a->bayan, &b->bayan)) {
        return 0;
    }
    for (i = 0u; i < 4u; ++i) {
        if (a->micro_taps[i].remaining_samples != b->micro_taps[i].remaining_samples
            || a->micro_taps[i].stroke.kind != b->micro_taps[i].stroke.kind
            || a->micro_taps[i].stroke.dayan != b->micro_taps[i].stroke.dayan
            || a->micro_taps[i].stroke.bayan != b->micro_taps[i].stroke.bayan
            || !d_bits_equal(a->micro_taps[i].velocity, b->micro_taps[i].velocity)
            || a->micro_taps[i].active != b->micro_taps[i].active) {
            return 0;
        }
    }
    return 1;
}

static ind_err_t tabla_trigger_internal(struct ind_tabla *t, ind_tabla_stroke_t stroke,
                                        double velocity) {
    double vel = 0.0;
    ind_micro_tap_t next_taps[4];
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    memset(next_taps, 0, sizeof(next_taps));

    switch (stroke.kind) {
        case IND_TABLA_STROKE_DAYAN:
            err = dayan_trigger_internal(&t->dayan, stroke.dayan, vel);
            if (err != IND_OK) { return err; }
            break;
        case IND_TABLA_STROKE_BAYAN:
            err = bayan_trigger_internal(&t->bayan, stroke.bayan, vel);
            if (err != IND_OK) { return err; }
            break;
        case IND_TABLA_STROKE_DHA: {
            /* Validate both strokes before mutating state; dayan/bayan triggers validate
               velocity and enum, which are both valid here. */
            err = dayan_trigger_internal(&t->dayan, IND_DAYAN_NA, vel);
            if (err != IND_OK) { return err; }
            err = bayan_trigger_internal(&t->bayan, IND_BAYAN_GE, vel);
            if (err != IND_OK) { return err; }
            break;
        }
        case IND_TABLA_STROKE_DHIN: {
            err = dayan_trigger_internal(&t->dayan, IND_DAYAN_TIN, vel);
            if (err != IND_OK) { return err; }
            err = bayan_trigger_internal(&t->bayan, IND_BAYAN_GE, vel);
            if (err != IND_OK) { return err; }
            break;
        }
        case IND_TABLA_STROKE_TIT: {
            double delay_f = ind_round_d(0.045 * t->sample_rate_hz);
            size_t delay = (delay_f >= 1.0) ? (size_t)delay_f : 1u;
            err = dayan_trigger_internal(&t->dayan, IND_DAYAN_TE, vel);
            if (err != IND_OK) { return err; }
            next_taps[0].remaining_samples = delay;
            next_taps[0].stroke = ind_tabla_stroke_dayan(IND_DAYAN_RE);
            next_taps[0].velocity = vel * 0.82;
            next_taps[0].active = 1;
            break;
        }
        case IND_TABLA_STROKE_TIRAKIT: {
            double step_f = ind_round_d(0.032 * t->sample_rate_hz);
            size_t step = (step_f >= 1.0) ? (size_t)step_f : 1u;
            err = dayan_trigger_internal(&t->dayan, IND_DAYAN_TI, vel);
            if (err != IND_OK) { return err; }
            next_taps[0].remaining_samples = step;
            next_taps[0].stroke = ind_tabla_stroke_dayan(IND_DAYAN_RE);
            next_taps[0].velocity = vel * 0.80;
            next_taps[0].active = 1;

            next_taps[1].remaining_samples = step * 2u;
            next_taps[1].stroke = ind_tabla_stroke_bayan(IND_BAYAN_KE);
            next_taps[1].velocity = vel * 0.85;
            next_taps[1].active = 1;

            next_taps[2].remaining_samples = step * 3u;
            next_taps[2].stroke = ind_tabla_stroke_dayan(IND_DAYAN_TA);
            next_taps[2].velocity = vel * 0.90;
            next_taps[2].active = 1;
            break;
        }
        default:
            return IND_ERR_OUT_OF_RANGE;
    }

    memcpy(t->micro_taps, next_taps, sizeof(next_taps));
    return IND_OK;
}

static void tabla_reset_internal(struct ind_tabla *t) {
    ind_dayan_reset(&t->dayan);
    ind_bayan_reset(&t->bayan);
    memset(t->micro_taps, 0, sizeof(t->micro_taps));
}

static ind_err_t tabla_process_sample_internal(struct ind_tabla *t, double *out) {
    size_t i;
    double d = 0.0;
    double b = 0.0;
    ind_err_t err;

    for (i = 0u; i < 4u; ++i) {
        if (t->micro_taps[i].active) {
            if (t->micro_taps[i].remaining_samples <= 1u) {
                t->micro_taps[i].active = 0;
                if (t->micro_taps[i].stroke.kind == IND_TABLA_STROKE_DAYAN) {
                    err = dayan_trigger_internal(&t->dayan, t->micro_taps[i].stroke.dayan,
                                                 t->micro_taps[i].velocity);
                    if (err != IND_OK) { return err; }
                } else if (t->micro_taps[i].stroke.kind == IND_TABLA_STROKE_BAYAN) {
                    err = bayan_trigger_internal(&t->bayan, t->micro_taps[i].stroke.bayan,
                                                 t->micro_taps[i].velocity);
                    if (err != IND_OK) { return err; }
                }
            } else {
                t->micro_taps[i].remaining_samples -= 1u;
            }
        }
    }

    err = dayan_process_sample_internal(&t->dayan, &d);
    if (err != IND_OK) { return err; }
    err = bayan_process_sample_internal(&t->bayan, &b);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip(d * t->dayan_level + b * t->bayan_level, out);
}

ind_err_t ind_tabla_create(double sample_rate_hz, const ind_tabla_config_t *config,
                           ind_tabla_t **out) {
    struct ind_tabla *drum;
    ind_tabla_config_t def;
    const ind_tabla_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_tabla_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_tabla *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = tabla_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_tabla_clone(const ind_tabla_t *src, ind_tabla_t **out) {
    struct ind_tabla *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_tabla *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    err = tabla_clone_internal(src, copy);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_tabla_equals(const ind_tabla_t *a, const ind_tabla_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return tabla_equals_internal(a, b);
}

void ind_tabla_destroy(ind_tabla_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    tabla_cleanup_internal(*drum);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_tabla_set_heel_pressure(ind_tabla_t *drum, double heel_pressure) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return ind_bayan_set_heel_pressure(&drum->bayan, heel_pressure);
}

ind_err_t ind_tabla_trigger(ind_tabla_t *drum, ind_tabla_stroke_t stroke, double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return tabla_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_tabla_reset(ind_tabla_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    tabla_reset_internal(drum);
    return IND_OK;
}

double ind_tabla_sample_rate_hz(const ind_tabla_t *drum) {
    return drum == NULL ? 0.0 : drum->sample_rate_hz;
}

double ind_tabla_max_pole_radius(const ind_tabla_t *drum) {
    if (drum == NULL) {
        return 0.0;
    }
    return ind_max_d(ind_dayan_max_pole_radius(&drum->dayan),
                     ind_bayan_max_pole_radius(&drum->bayan));
}

ind_err_t ind_tabla_process_sample(ind_tabla_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return tabla_process_sample_internal(drum, out);
}

ind_err_t ind_tabla_render_block(ind_tabla_t *drum, double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = tabla_process_sample_internal(drum, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* ================================================================== */
/* Shared Double-Headed Barrel Drum Core (Mridangam & Pakhawaj)       */
/* ================================================================== */

typedef struct {
    struct ind_modal_bank treble_bank;
    struct ind_modal_bank bass_bank;
    struct ind_helmholtz_cavity cavity;
    ind_strike_exc_t treble_exc;
    ind_strike_exc_t bass_exc;
    double gumki_pressure;
    double last_bass_bend_cents;
    int bend_dirty;
} ind_barrel_core_t;

static ind_err_t barrel_core_init(ind_barrel_core_t *core,
                                  double sr,
                                  double treble_hz,
                                  double bass_hz,
                                  double cavity_hz,
                                  double cavity_coupling,
                                  double gumki_pressure,
                                  uint64_t seed) {
    ind_err_t err;
    memset(core, 0, sizeof(*core));
    err = modal_bank_init_from_specs(&core->treble_bank, sr, treble_hz, BARREL_TREBLE_SPECS, 7u);
    if (err != IND_OK) { return err; }
    err = modal_bank_init_from_specs(&core->bass_bank, sr, bass_hz, BARREL_BASS_SPECS, 5u);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&core->treble_bank);
        return err;
    }
    err = helmholtz_init_internal(&core->cavity, sr, cavity_hz, 0.45, cavity_coupling, 0.55);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&core->treble_bank);
        modal_bank_cleanup_internal(&core->bass_bank);
        return err;
    }
    err = strike_exc_init(&core->treble_exc, sr, seed);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&core->treble_bank);
        modal_bank_cleanup_internal(&core->bass_bank);
        secure_zero_bytes(core, sizeof(*core));
        return err;
    }
    err = strike_exc_init(&core->bass_exc, sr, seed ^ UINT64_C(0x9E3779B97F4A7C15));
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&core->treble_bank);
        modal_bank_cleanup_internal(&core->bass_bank);
        secure_zero_bytes(core, sizeof(*core));
        return err;
    }
    core->gumki_pressure = gumki_pressure;
    core->last_bass_bend_cents = 0.0;
    core->bend_dirty = 0;
    return IND_OK;
}

static void barrel_core_cleanup(ind_barrel_core_t *core) {
    modal_bank_cleanup_internal(&core->treble_bank);
    modal_bank_cleanup_internal(&core->bass_bank);
    secure_zero_bytes(core, sizeof(*core));
}

static ind_err_t barrel_core_clone(const ind_barrel_core_t *src, ind_barrel_core_t *dst) {
    ind_err_t err;
    *dst = *src;
    dst->treble_bank.modes = NULL;
    dst->bass_bank.modes = NULL;
    err = modal_bank_clone_internal(&src->treble_bank, &dst->treble_bank);
    if (err != IND_OK) {
        secure_zero_bytes(dst, sizeof(*dst));
        return err;
    }
    err = modal_bank_clone_internal(&src->bass_bank, &dst->bass_bank);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&dst->treble_bank);
        secure_zero_bytes(dst, sizeof(*dst));
        return err;
    }
    return IND_OK;
}

static int barrel_core_equals(const ind_barrel_core_t *a, const ind_barrel_core_t *b) {
    return modal_bank_equals_internal(&a->treble_bank, &b->treble_bank)
        && modal_bank_equals_internal(&a->bass_bank, &b->bass_bank)
        && helmholtz_equals_internal(&a->cavity, &b->cavity)
        && strike_exc_equals(&a->treble_exc, &b->treble_exc)
        && strike_exc_equals(&a->bass_exc, &b->bass_exc)
        && d_bits_equal(a->gumki_pressure, b->gumki_pressure)
        && d_bits_equal(a->last_bass_bend_cents, b->last_bass_bend_cents)
        && a->bend_dirty == b->bend_dirty;
}

static void barrel_core_reset(ind_barrel_core_t *core) {
    modal_bank_reset_internal(&core->treble_bank);
    modal_bank_reset_internal(&core->bass_bank);
    helmholtz_reset_internal(&core->cavity);
    strike_exc_reset(&core->treble_exc);
    strike_exc_reset(&core->bass_exc);
    core->last_bass_bend_cents = 0.0;
    core->bend_dirty = 0;
}

static double barrel_core_max_pole(const ind_barrel_core_t *core) {
    double t = modal_bank_max_pole_internal(&core->treble_bank);
    double b = modal_bank_max_pole_internal(&core->bass_bank);
    return ind_max_d(t, ind_max_d(b, core->cavity.resonator.pole_radius));
}

static ind_err_t barrel_core_trigger_treble(ind_barrel_core_t *core, double velocity,
                                            const double *weights, double decay_scale,
                                            double pulse_ms, double noise_amp, double noise_ms) {
    ind_strike_exc_t next_exc = core->treble_exc;
    ind_err_t err;
    err = strike_exc_trigger(&next_exc, velocity, pulse_ms, noise_amp, noise_ms, 0.0, 0.0, 20.0);
    if (err != IND_OK) { return err; }
    err = modal_bank_configure_stroke_internal(&core->treble_bank, weights, 7u, decay_scale);
    if (err != IND_OK) { return err; }
    core->treble_exc = next_exc;
    return IND_OK;
}

static ind_err_t barrel_core_trigger_bass(ind_barrel_core_t *core, double velocity,
                                          const double *weights, double decay_scale,
                                          double pulse_ms, double noise_amp, double noise_ms,
                                          double b_start, double b_end, double b_ms) {
    ind_strike_exc_t next_exc = core->bass_exc;
    ind_err_t err;
    err = strike_exc_trigger(&next_exc, velocity, pulse_ms, noise_amp, noise_ms,
                             b_start, b_end, b_ms);
    if (err != IND_OK) { return err; }
    err = modal_bank_configure_stroke_internal(&core->bass_bank, weights, 5u, decay_scale);
    if (err != IND_OK) { return err; }
    core->bass_exc = next_exc;
    core->bend_dirty = 1;
    return IND_OK;
}

static ind_err_t barrel_core_process_sample(ind_barrel_core_t *core, double treble_mix,
                                            double bass_mix, double *out) {
    double t_drive = 0.0;
    double b_drive = 0.0;
    double unused_cents = 0.0;
    double contour_cents = 0.0;
    double target_cents;
    double fb;
    double t_out = 0.0;
    double b_out = 0.0;
    double cav_out = 0.0;
    ind_err_t err;

    err = strike_exc_next_step(&core->treble_exc, &t_drive, &unused_cents);
    if (err != IND_OK) { return err; }
    err = strike_exc_next_step(&core->bass_exc, &b_drive, &contour_cents);
    if (err != IND_OK) { return err; }

    target_cents = flush_denormal_unchecked(
        ind_clamp_d(contour_cents + core->gumki_pressure * 140.0, -1200.0, 1200.0));
    if (core->bend_dirty || ind_abs_d(target_cents - core->last_bass_bend_cents) > 0.25) {
        double ratio = 1.0;
        err = ind_cents_to_ratio(target_cents, &ratio);
        if (err != IND_OK) { return err; }
        err = modal_bank_modulate_internal(&core->bass_bank, ratio, 1.0);
        if (err != IND_OK) { return err; }
        err = modal_resonator_modulate_internal(&core->cavity.resonator,
                                                core->cavity.sample_rate_hz,
                                                ind_sqrt_d(ratio), 1.0);
        if (err != IND_OK) { return err; }
        core->last_bass_bend_cents = target_cents;
        core->bend_dirty = 0;
    }

    fb = helmholtz_feedback_internal(&core->cavity);
    err = modal_bank_process_coupled_internal(&core->treble_bank, t_drive, fb * 0.25, &t_out);
    if (err != IND_OK) { return err; }
    err = modal_bank_process_coupled_internal(&core->bass_bank, b_drive, fb, &b_out);
    if (err != IND_OK) { return err; }
    err = helmholtz_process_coupled_internal(&core->cavity, 0.0, b_out + t_out * 0.2, &cav_out);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip(t_out * treble_mix + (b_out + cav_out) * bass_mix, out);
}

/* ================================================================== */
/* 2. Mridangam                                                       */
/* ================================================================== */

ind_mridangam_config_t ind_mridangam_default_config(void) {
    ind_mridangam_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.treble_hz = 261.63;
    cfg.bass_hz = 87.31;
    cfg.cavity_hz = 118.0;
    cfg.cavity_coupling = 0.45;
    cfg.gumki_pressure = 0.30;
    cfg.damping = 0.22;
    cfg.seed = UINT64_C(0x1D040010);
    return cfg;
}

ind_err_t ind_mridangam_validate_config(double sample_rate_hz,
                                        const ind_mridangam_config_t *in,
                                        ind_mridangam_config_t *out) {
    double sr = 0.0;
    ind_mridangam_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->treble_hz, sr, &clean.treble_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->bass_hz, sr, &clean.bass_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->cavity_hz, sr, &clean.cavity_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_coupling(in->cavity_coupling, &clean.cavity_coupling);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->gumki_pressure, &clean.gumki_pressure);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

struct ind_mridangam {
    ind_mridangam_config_t config;
    ind_barrel_core_t core;
};

static int mridangam_config_equals(const ind_mridangam_config_t *a,
                                   const ind_mridangam_config_t *b) {
    return d_bits_equal(a->treble_hz, b->treble_hz)
        && d_bits_equal(a->bass_hz, b->bass_hz)
        && d_bits_equal(a->cavity_hz, b->cavity_hz)
        && d_bits_equal(a->cavity_coupling, b->cavity_coupling)
        && d_bits_equal(a->gumki_pressure, b->gumki_pressure)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t mridangam_init_internal(struct ind_mridangam *m, double sample_rate_hz,
                                         const ind_mridangam_config_t *config) {
    double sr = 0.0;
    ind_mridangam_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_mridangam_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(m, 0, sizeof(*m));
    err = barrel_core_init(&m->core, sr, cfg.treble_hz, cfg.bass_hz, cfg.cavity_hz,
                           cfg.cavity_coupling, cfg.gumki_pressure, cfg.seed);
    if (err != IND_OK) { return err; }
    m->config = cfg;
    return IND_OK;
}

static ind_err_t mridangam_trigger_internal(struct ind_mridangam *m,
                                            ind_mridangam_stroke_t stroke,
                                            double velocity) {
    double vel = 0.0;
    double damp;
    ind_err_t err;
    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    damp = 1.15 - 0.65 * m->config.damping;

    switch (stroke) {
        case IND_MRIDANGAM_THA: {
            static const double w[5] = {0.45, 0.38, 0.30, 0.55, 0.40};
            return barrel_core_trigger_bass(&m->core, vel, w, ind_clamp_d(0.14 * damp, 0.02, 8.0),
                                            2.0, 0.68, 5.5, 0.0, 0.0, 20.0);
        }
        case IND_MRIDANGAM_THOM: {
            static const double w[5] = {1.30, 0.60, 0.45, 0.22, 0.10};
            return barrel_core_trigger_bass(&m->core, vel, w, ind_clamp_d(1.25 * damp, 0.02, 8.0),
                                            5.2, 0.18, 9.0, 280.0, 0.0, 140.0);
        }
        case IND_MRIDANGAM_GUMKI: {
            static const double w[5] = {1.35, 0.65, 0.48, 0.24, 0.12};
            double sweep = 220.0 + m->config.gumki_pressure * 480.0;
            return barrel_core_trigger_bass(&m->core, vel, w, ind_clamp_d(1.30 * damp, 0.02, 8.0),
                                            5.0, 0.16, 8.5, -160.0, sweep, 160.0);
        }
        case IND_MRIDANGAM_NAM: {
            static const double w[7] = {0.35, 1.25, 1.00, 0.55, 0.28, 0.30, 0.20};
            return barrel_core_trigger_treble(&m->core, vel, w, ind_clamp_d(0.95 * damp, 0.02, 8.0),
                                              1.5, 0.34, 5.0);
        }
        case IND_MRIDANGAM_CHAPU: {
            static const double w[7] = {0.30, 1.15, 0.85, 0.45, 0.25, 1.10, 0.72};
            return barrel_core_trigger_treble(&m->core, vel, w, ind_clamp_d(1.35 * damp, 0.02, 8.0),
                                              1.6, 0.26, 5.5);
        }
        case IND_MRIDANGAM_DHIN: {
            static const double tw[7] = {0.95, 1.05, 0.75, 0.40, 0.20, 0.32, 0.18};
            static const double bw[5] = {1.25, 0.58, 0.42, 0.20, 0.10};
            err = barrel_core_trigger_treble(&m->core, vel, tw, ind_clamp_d(1.15 * damp, 0.02, 8.0),
                                             1.8, 0.28, 5.5);
            if (err != IND_OK) { return err; }
            return barrel_core_trigger_bass(&m->core, vel, bw, ind_clamp_d(1.20 * damp, 0.02, 8.0),
                                            5.0, 0.18, 8.5, 240.0, 0.0, 130.0);
        }
        case IND_MRIDANGAM_KI:
        case IND_MRIDANGAM_TA: {
            static const double w[7] = {0.30, 0.26, 0.18, 0.10, 0.05, 0.48, 0.36};
            return barrel_core_trigger_treble(&m->core, vel, w, ind_clamp_d(0.16 * damp, 0.02, 8.0),
                                              1.2, 0.56, 4.0);
        }
        default:
            return IND_ERR_OUT_OF_RANGE;
    }
}

ind_err_t ind_mridangam_create(double sample_rate_hz, const ind_mridangam_config_t *config,
                               ind_mridangam_t **out) {
    struct ind_mridangam *drum;
    ind_mridangam_config_t def;
    const ind_mridangam_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_mridangam_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_mridangam *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = mridangam_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_mridangam_clone(const ind_mridangam_t *src, ind_mridangam_t **out) {
    struct ind_mridangam *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_mridangam *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    copy->config = src->config;
    err = barrel_core_clone(&src->core, &copy->core);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_mridangam_equals(const ind_mridangam_t *a, const ind_mridangam_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return mridangam_config_equals(&a->config, &b->config)
        && barrel_core_equals(&a->core, &b->core);
}

void ind_mridangam_destroy(ind_mridangam_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    barrel_core_cleanup(&(*drum)->core);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_mridangam_set_gumki_pressure(ind_mridangam_t *drum, double pressure) {
    double p = 0.0;
    ind_err_t err;
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_unit(pressure, &p);
    if (err != IND_OK) { return err; }
    drum->config.gumki_pressure = p;
    drum->core.gumki_pressure = p;
    drum->core.bend_dirty = 1;
    return IND_OK;
}

ind_err_t ind_mridangam_trigger(ind_mridangam_t *drum, ind_mridangam_stroke_t stroke,
                                double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return mridangam_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_mridangam_reset(ind_mridangam_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    barrel_core_reset(&drum->core);
    return IND_OK;
}

double ind_mridangam_sample_rate_hz(const ind_mridangam_t *drum) {
    return drum == NULL ? 0.0 : drum->core.treble_bank.sample_rate_hz;
}

double ind_mridangam_max_pole_radius(const ind_mridangam_t *drum) {
    return drum == NULL ? 0.0 : barrel_core_max_pole(&drum->core);
}

ind_err_t ind_mridangam_process_sample(ind_mridangam_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return barrel_core_process_sample(&drum->core, 0.85, 0.90, out);
}

ind_err_t ind_mridangam_render_block(ind_mridangam_t *drum, double *output,
                                     size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = barrel_core_process_sample(&drum->core, 0.85, 0.90, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* ================================================================== */
/* 3. Pakhawaj                                                        */
/* ================================================================== */

ind_pakhawaj_config_t ind_pakhawaj_default_config(void) {
    ind_pakhawaj_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.dayan_hz = 174.61;
    cfg.bayan_hz = 65.41;
    cfg.cavity_hz = 96.0;
    cfg.cavity_coupling = 0.50;
    cfg.gumki_pressure = 0.25;
    cfg.damping = 0.20;
    cfg.seed = UINT64_C(0x1D040020);
    return cfg;
}

ind_err_t ind_pakhawaj_validate_config(double sample_rate_hz,
                                       const ind_pakhawaj_config_t *in,
                                       ind_pakhawaj_config_t *out) {
    double sr = 0.0;
    ind_pakhawaj_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->dayan_hz, sr, &clean.dayan_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->bayan_hz, sr, &clean.bayan_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->cavity_hz, sr, &clean.cavity_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_coupling(in->cavity_coupling, &clean.cavity_coupling);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->gumki_pressure, &clean.gumki_pressure);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

struct ind_pakhawaj {
    ind_pakhawaj_config_t config;
    ind_barrel_core_t core;
};

static int pakhawaj_config_equals(const ind_pakhawaj_config_t *a,
                                  const ind_pakhawaj_config_t *b) {
    return d_bits_equal(a->dayan_hz, b->dayan_hz)
        && d_bits_equal(a->bayan_hz, b->bayan_hz)
        && d_bits_equal(a->cavity_hz, b->cavity_hz)
        && d_bits_equal(a->cavity_coupling, b->cavity_coupling)
        && d_bits_equal(a->gumki_pressure, b->gumki_pressure)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t pakhawaj_init_internal(struct ind_pakhawaj *p, double sample_rate_hz,
                                        const ind_pakhawaj_config_t *config) {
    double sr = 0.0;
    ind_pakhawaj_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_pakhawaj_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(p, 0, sizeof(*p));
    err = barrel_core_init(&p->core, sr, cfg.dayan_hz, cfg.bayan_hz, cfg.cavity_hz,
                           cfg.cavity_coupling, cfg.gumki_pressure, cfg.seed);
    if (err != IND_OK) { return err; }
    p->config = cfg;
    return IND_OK;
}

static ind_err_t pakhawaj_trigger_internal(struct ind_pakhawaj *p,
                                           ind_pakhawaj_stroke_t stroke,
                                           double velocity) {
    double vel = 0.0;
    double damp;
    ind_err_t err;
    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    damp = 1.15 - 0.65 * p->config.damping;

    switch (stroke) {
        case IND_PAKHAWAJ_TA:
        case IND_PAKHAWAJ_NA: {
            static const double w[7] = {0.32, 1.25, 0.98, 0.52, 0.25, 0.35, 0.22};
            return barrel_core_trigger_treble(&p->core, vel, w, ind_clamp_d(1.05 * damp, 0.02, 8.0),
                                              1.8, 0.35, 6.0);
        }
        case IND_PAKHAWAJ_THOM:
        case IND_PAKHAWAJ_GE: {
            static const double w[5] = {1.35, 0.62, 0.48, 0.24, 0.12};
            return barrel_core_trigger_bass(&p->core, vel, w, ind_clamp_d(1.35 * damp, 0.02, 8.0),
                                            5.8, 0.20, 10.0, 310.0, 0.0, 160.0);
        }
        case IND_PAKHAWAJ_DHA:
        case IND_PAKHAWAJ_DHIN: {
            static const double dhin_w[7] = {1.05, 1.00, 0.72, 0.38, 0.18, 0.24, 0.14};
            static const double dha_w[7]  = {0.38, 1.22, 0.95, 0.50, 0.24, 0.34, 0.20};
            static const double bw[5]     = {1.35, 0.60, 0.45, 0.22, 0.11};
            const double *tw = (stroke == IND_PAKHAWAJ_DHIN) ? dhin_w : dha_w;
            err = barrel_core_trigger_treble(&p->core, vel, tw, ind_clamp_d(1.15 * damp, 0.02, 8.0),
                                             1.9, 0.32, 6.0);
            if (err != IND_OK) { return err; }
            return barrel_core_trigger_bass(&p->core, vel, bw, ind_clamp_d(1.32 * damp, 0.02, 8.0),
                                            5.6, 0.20, 10.0, 290.0, 0.0, 155.0);
        }
        case IND_PAKHAWAJ_KAT: {
            static const double w[5] = {0.40, 0.45, 0.38, 0.58, 0.44};
            return barrel_core_trigger_bass(&p->core, vel, w, ind_clamp_d(0.18 * damp, 0.02, 8.0),
                                            1.8, 0.72, 5.0, 50.0, 0.0, 25.0);
        }
        case IND_PAKHAWAJ_TI:
        case IND_PAKHAWAJ_RA:
        case IND_PAKHAWAJ_KI: {
            static const double w[7] = {0.34, 0.28, 0.18, 0.10, 0.05, 0.52, 0.40};
            return barrel_core_trigger_treble(&p->core, vel, w, ind_clamp_d(0.17 * damp, 0.02, 8.0),
                                              1.3, 0.58, 4.2);
        }
        default:
            return IND_ERR_OUT_OF_RANGE;
    }
}

ind_err_t ind_pakhawaj_create(double sample_rate_hz, const ind_pakhawaj_config_t *config,
                              ind_pakhawaj_t **out) {
    struct ind_pakhawaj *drum;
    ind_pakhawaj_config_t def;
    const ind_pakhawaj_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_pakhawaj_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_pakhawaj *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = pakhawaj_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_pakhawaj_clone(const ind_pakhawaj_t *src, ind_pakhawaj_t **out) {
    struct ind_pakhawaj *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_pakhawaj *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    copy->config = src->config;
    err = barrel_core_clone(&src->core, &copy->core);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_pakhawaj_equals(const ind_pakhawaj_t *a, const ind_pakhawaj_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return pakhawaj_config_equals(&a->config, &b->config)
        && barrel_core_equals(&a->core, &b->core);
}

void ind_pakhawaj_destroy(ind_pakhawaj_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    barrel_core_cleanup(&(*drum)->core);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_pakhawaj_set_gumki_pressure(ind_pakhawaj_t *drum, double pressure) {
    double p = 0.0;
    ind_err_t err;
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_unit(pressure, &p);
    if (err != IND_OK) { return err; }
    drum->config.gumki_pressure = p;
    drum->core.gumki_pressure = p;
    drum->core.bend_dirty = 1;
    return IND_OK;
}

ind_err_t ind_pakhawaj_trigger(ind_pakhawaj_t *drum, ind_pakhawaj_stroke_t stroke,
                               double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return pakhawaj_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_pakhawaj_reset(ind_pakhawaj_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    barrel_core_reset(&drum->core);
    return IND_OK;
}

double ind_pakhawaj_sample_rate_hz(const ind_pakhawaj_t *drum) {
    return drum == NULL ? 0.0 : drum->core.treble_bank.sample_rate_hz;
}

double ind_pakhawaj_max_pole_radius(const ind_pakhawaj_t *drum) {
    return drum == NULL ? 0.0 : barrel_core_max_pole(&drum->core);
}

ind_err_t ind_pakhawaj_process_sample(ind_pakhawaj_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return barrel_core_process_sample(&drum->core, 0.84, 0.95, out);
}

ind_err_t ind_pakhawaj_render_block(ind_pakhawaj_t *drum, double *output,
                                    size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = barrel_core_process_sample(&drum->core, 0.84, 0.95, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* ================================================================== */
/* 4. Ghatam                                                          */
/* ================================================================== */

ind_ghatam_config_t ind_ghatam_default_config(void) {
    ind_ghatam_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.shell_hz = 392.0;
    cfg.cavity_hz = 110.0;
    cfg.cavity_coupling = 0.52;
    cfg.gumki_pressure = 0.25;
    cfg.damping = 0.18;
    cfg.seed = UINT64_C(0x1D040030);
    return cfg;
}

ind_err_t ind_ghatam_validate_config(double sample_rate_hz, const ind_ghatam_config_t *in,
                                     ind_ghatam_config_t *out) {
    double sr = 0.0;
    ind_ghatam_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->shell_hz, sr, &clean.shell_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->cavity_hz, sr, &clean.cavity_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_coupling(in->cavity_coupling, &clean.cavity_coupling);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->gumki_pressure, &clean.gumki_pressure);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

struct ind_ghatam {
    ind_ghatam_config_t config;
    struct ind_modal_bank shell;
    struct ind_helmholtz_cavity cavity;
    ind_strike_exc_t excitation;
    double last_cavity_bend_cents;
    int bend_dirty;
};

static int ghatam_config_equals(const ind_ghatam_config_t *a, const ind_ghatam_config_t *b) {
    return d_bits_equal(a->shell_hz, b->shell_hz)
        && d_bits_equal(a->cavity_hz, b->cavity_hz)
        && d_bits_equal(a->cavity_coupling, b->cavity_coupling)
        && d_bits_equal(a->gumki_pressure, b->gumki_pressure)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t ghatam_init_internal(struct ind_ghatam *g, double sample_rate_hz,
                                      const ind_ghatam_config_t *config) {
    double sr = 0.0;
    ind_ghatam_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_ghatam_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(g, 0, sizeof(*g));
    err = modal_bank_init_from_specs(&g->shell, sr, cfg.shell_hz, GHATAM_SHELL_SPECS, 6u);
    if (err != IND_OK) { return err; }
    err = helmholtz_init_internal(&g->cavity, sr, cfg.cavity_hz, 0.36, cfg.cavity_coupling, 0.92);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&g->shell);
        return err;
    }
    err = strike_exc_init(&g->excitation, sr, cfg.seed);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&g->shell);
        secure_zero_bytes(g, sizeof(*g));
        return err;
    }
    g->config = cfg;
    g->last_cavity_bend_cents = 0.0;
    g->bend_dirty = 0;
    return IND_OK;
}

static void ghatam_cleanup_internal(struct ind_ghatam *g) {
    modal_bank_cleanup_internal(&g->shell);
    secure_zero_bytes(g, sizeof(*g));
}

static ind_err_t ghatam_trigger_internal(struct ind_ghatam *g, ind_ghatam_stroke_t stroke,
                                         double velocity) {
    double vel = 0.0;
    double damp;
    double base_gumki;
    double weights[6];
    double decay_scale;
    double pulse_ms;
    double noise_amp;
    double noise_ms;
    double b_start;
    double b_end;
    double b_ms;
    ind_strike_exc_t next_exc;
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    damp = 1.15 - 0.60 * g->config.damping;
    base_gumki = -g->config.gumki_pressure * 450.0;

    switch (stroke) {
        case IND_GHATAM_THA:
            weights[0] = 1.20; weights[1] = 0.65; weights[2] = 0.45;
            weights[3] = 0.25; weights[4] = 0.14; weights[5] = 0.08;
            decay_scale = 0.95; pulse_ms = 3.2; noise_amp = 0.26; noise_ms = 5.0;
            b_start = base_gumki + 90.0; b_end = base_gumki; b_ms = 70.0;
            break;
        case IND_GHATAM_KI:
            weights[0] = 0.32; weights[1] = 0.95; weights[2] = 1.15;
            weights[3] = 0.95; weights[4] = 0.72; weights[5] = 0.52;
            decay_scale = 0.35; pulse_ms = 0.65; noise_amp = 0.48; noise_ms = 2.8;
            b_start = base_gumki; b_end = base_gumki; b_ms = 20.0;
            break;
        case IND_GHATAM_TA:
            weights[0] = 0.50; weights[1] = 1.15; weights[2] = 0.95;
            weights[3] = 0.68; weights[4] = 0.45; weights[5] = 0.28;
            decay_scale = 0.55; pulse_ms = 0.85; noise_amp = 0.38; noise_ms = 3.2;
            b_start = base_gumki; b_end = base_gumki; b_ms = 25.0;
            break;
        case IND_GHATAM_NAM:
            weights[0] = 0.95; weights[1] = 1.05; weights[2] = 0.80;
            weights[3] = 0.48; weights[4] = 0.26; weights[5] = 0.14;
            decay_scale = 1.15; pulse_ms = 1.4; noise_amp = 0.22; noise_ms = 4.0;
            b_start = base_gumki; b_end = base_gumki; b_ms = 30.0;
            break;
        case IND_GHATAM_GUMKI:
            weights[0] = 1.25; weights[1] = 0.75; weights[2] = 0.50;
            weights[3] = 0.30; weights[4] = 0.16; weights[5] = 0.08;
            decay_scale = 1.25; pulse_ms = 3.6; noise_amp = 0.20; noise_ms = 6.0;
            b_start = -380.0;
            b_end = 260.0 * (1.0 - 0.5 * g->config.gumki_pressure);
            b_ms = 150.0;
            break;
        default:
            return IND_ERR_OUT_OF_RANGE;
    }

    next_exc = g->excitation;
    err = strike_exc_trigger(&next_exc, vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
    if (err != IND_OK) { return err; }
    err = modal_bank_configure_stroke_internal(&g->shell, weights, 6u,
                                               ind_clamp_d(decay_scale * damp, 0.02, 8.0));
    if (err != IND_OK) { return err; }
    g->excitation = next_exc;
    g->bend_dirty = 1;
    return IND_OK;
}

static ind_err_t ghatam_process_sample_internal(struct ind_ghatam *g, double *out) {
    double drive = 0.0;
    double contour_cents = 0.0;
    double cav_cents;
    double mem = 0.0;
    double cav = 0.0;
    ind_err_t err;

    err = strike_exc_next_step(&g->excitation, &drive, &contour_cents);
    if (err != IND_OK) { return err; }
    cav_cents = flush_denormal_unchecked(
        ind_clamp_d(contour_cents - g->config.gumki_pressure * 220.0, -1200.0, 1200.0));
    if (g->bend_dirty || ind_abs_d(cav_cents - g->last_cavity_bend_cents) > 0.25) {
        double ratio = 1.0;
        err = ind_cents_to_ratio(cav_cents, &ratio);
        if (err != IND_OK) { return err; }
        err = modal_resonator_modulate_internal(&g->cavity.resonator, g->cavity.sample_rate_hz,
                                                ratio, 1.0);
        if (err != IND_OK) { return err; }
        g->last_cavity_bend_cents = cav_cents;
        g->bend_dirty = 0;
    }
    err = modal_bank_process_coupled_internal(&g->shell, drive,
                                              helmholtz_feedback_internal(&g->cavity), &mem);
    if (err != IND_OK) { return err; }
    err = helmholtz_process_coupled_internal(&g->cavity, drive * 0.45, mem, &cav);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip((mem * 0.72 + cav * 0.95) * 0.88, out);
}

ind_err_t ind_ghatam_create(double sample_rate_hz, const ind_ghatam_config_t *config,
                            ind_ghatam_t **out) {
    struct ind_ghatam *drum;
    ind_ghatam_config_t def;
    const ind_ghatam_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_ghatam_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_ghatam *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = ghatam_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_ghatam_clone(const ind_ghatam_t *src, ind_ghatam_t **out) {
    struct ind_ghatam *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_ghatam *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    copy->shell.modes = NULL;
    err = modal_bank_clone_internal(&src->shell, &copy->shell);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_ghatam_equals(const ind_ghatam_t *a, const ind_ghatam_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return ghatam_config_equals(&a->config, &b->config)
        && modal_bank_equals_internal(&a->shell, &b->shell)
        && helmholtz_equals_internal(&a->cavity, &b->cavity)
        && strike_exc_equals(&a->excitation, &b->excitation)
        && d_bits_equal(a->last_cavity_bend_cents, b->last_cavity_bend_cents)
        && a->bend_dirty == b->bend_dirty;
}

void ind_ghatam_destroy(ind_ghatam_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    ghatam_cleanup_internal(*drum);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_ghatam_set_gumki_pressure(ind_ghatam_t *drum, double pressure) {
    double p = 0.0;
    ind_err_t err;
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_unit(pressure, &p);
    if (err != IND_OK) { return err; }
    drum->config.gumki_pressure = p;
    drum->bend_dirty = 1;
    return IND_OK;
}

ind_err_t ind_ghatam_trigger(ind_ghatam_t *drum, ind_ghatam_stroke_t stroke,
                             double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return ghatam_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_ghatam_reset(ind_ghatam_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    modal_bank_reset_internal(&drum->shell);
    helmholtz_reset_internal(&drum->cavity);
    strike_exc_reset(&drum->excitation);
    drum->last_cavity_bend_cents = 0.0;
    drum->bend_dirty = 0;
    return IND_OK;
}

double ind_ghatam_sample_rate_hz(const ind_ghatam_t *drum) {
    return drum == NULL ? 0.0 : drum->shell.sample_rate_hz;
}

double ind_ghatam_max_pole_radius(const ind_ghatam_t *drum) {
    if (drum == NULL) {
        return 0.0;
    }
    return ind_max_d(modal_bank_max_pole_internal(&drum->shell),
                     drum->cavity.resonator.pole_radius);
}

ind_err_t ind_ghatam_process_sample(ind_ghatam_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return ghatam_process_sample_internal(drum, out);
}

ind_err_t ind_ghatam_render_block(ind_ghatam_t *drum, double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = ghatam_process_sample_internal(drum, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* ================================================================== */
/* 5. Kanjira                                                         */
/* ================================================================== */

ind_kanjira_config_t ind_kanjira_default_config(void) {
    ind_kanjira_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.fundamental_hz = 110.0;
    cfg.pitch_bend = 0.25;
    cfg.jingle_mix = 0.55;
    cfg.damping = 0.22;
    cfg.seed = UINT64_C(0x1D040040);
    return cfg;
}

ind_err_t ind_kanjira_validate_config(double sample_rate_hz,
                                      const ind_kanjira_config_t *in,
                                      ind_kanjira_config_t *out) {
    double sr = 0.0;
    ind_kanjira_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->fundamental_hz, sr, &clean.fundamental_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->pitch_bend, &clean.pitch_bend);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->jingle_mix, &clean.jingle_mix);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

struct ind_kanjira {
    ind_kanjira_config_t config;
    struct ind_modal_bank membrane;
    struct ind_modal_bank jingles;
    ind_strike_exc_t excitation;
    ind_splitmix64_t jingle_rng;
    double jingle_burst_env;
    double jingle_burst_decay;
    double last_bend_cents;
    int bend_dirty;
};

static int kanjira_config_equals(const ind_kanjira_config_t *a,
                                 const ind_kanjira_config_t *b) {
    return d_bits_equal(a->fundamental_hz, b->fundamental_hz)
        && d_bits_equal(a->pitch_bend, b->pitch_bend)
        && d_bits_equal(a->jingle_mix, b->jingle_mix)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t kanjira_init_internal(struct ind_kanjira *k, double sample_rate_hz,
                                       const ind_kanjira_config_t *config) {
    double sr = 0.0;
    ind_kanjira_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_kanjira_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(k, 0, sizeof(*k));
    err = modal_bank_init_from_specs(&k->membrane, sr, cfg.fundamental_hz,
                                     KANJIRA_MEMBRANE_SPECS, 5u);
    if (err != IND_OK) { return err; }
    err = modal_bank_init_from_specs(&k->jingles, sr, 2000.0, KANJIRA_JINGLE_SPECS, 4u);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&k->membrane);
        return err;
    }
    err = strike_exc_init(&k->excitation, sr, cfg.seed);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&k->membrane);
        modal_bank_cleanup_internal(&k->jingles);
        return err;
    }
    k->config = cfg;
    ind_splitmix64_init(&k->jingle_rng, cfg.seed ^ UINT64_C(0xA5A55A5A12345678));
    k->jingle_burst_env = 0.0;
    k->jingle_burst_decay = ind_clamp_d(ind_exp_d(-1.0 / (0.045 * sr)), 0.0, 0.9999);
    k->last_bend_cents = 0.0;
    k->bend_dirty = 0;
    return IND_OK;
}

static void kanjira_cleanup_internal(struct ind_kanjira *k) {
    modal_bank_cleanup_internal(&k->membrane);
    modal_bank_cleanup_internal(&k->jingles);
    secure_zero_bytes(k, sizeof(*k));
}

static ind_err_t kanjira_trigger_internal(struct ind_kanjira *k, ind_kanjira_stroke_t stroke,
                                          double velocity) {
    double vel = 0.0;
    double damp;
    double bend_base;
    double weights[5];
    double decay_scale;
    double pulse_ms;
    double noise_amp;
    double noise_ms;
    double b_start;
    double b_end;
    double b_ms;
    double j_burst;
    double burst_norm;
    ind_strike_exc_t next_exc;
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    damp = 1.15 - 0.65 * k->config.damping;
    bend_base = k->config.pitch_bend * 600.0;

    switch (stroke) {
        case IND_KANJIRA_THA:
            weights[0] = 1.25; weights[1] = 0.70; weights[2] = 0.45;
            weights[3] = 0.25; weights[4] = 0.14;
            decay_scale = 1.15; pulse_ms = 3.8; noise_amp = 0.22; noise_ms = 7.5;
            b_start = bend_base + 180.0; b_end = bend_base; b_ms = 110.0; j_burst = 0.85;
            break;
        case IND_KANJIRA_GUMKI:
            weights[0] = 1.30; weights[1] = 0.72; weights[2] = 0.48;
            weights[3] = 0.28; weights[4] = 0.15;
            decay_scale = 1.25; pulse_ms = 4.0; noise_amp = 0.20; noise_ms = 8.0;
            b_start = bend_base - 150.0; b_end = bend_base + 480.0; b_ms = 140.0; j_burst = 0.95;
            break;
        case IND_KANJIRA_NAM:
            weights[0] = 0.95; weights[1] = 0.90; weights[2] = 0.62;
            weights[3] = 0.35; weights[4] = 0.20;
            decay_scale = 0.85; pulse_ms = 1.6; noise_amp = 0.34; noise_ms = 5.0;
            b_start = bend_base; b_end = bend_base; b_ms = 30.0; j_burst = 0.70;
            break;
        case IND_KANJIRA_TA:
        case IND_KANJIRA_KI:
            weights[0] = 0.45; weights[1] = 0.52; weights[2] = 0.40;
            weights[3] = 0.30; weights[4] = 0.22;
            decay_scale = 0.22; pulse_ms = 1.0; noise_amp = 0.55; noise_ms = 4.0;
            b_start = bend_base + 80.0; b_end = bend_base; b_ms = 25.0; j_burst = 1.00;
            break;
        default:
            return IND_ERR_OUT_OF_RANGE;
    }

    next_exc = k->excitation;
    err = strike_exc_trigger(&next_exc, vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
    if (err != IND_OK) { return err; }
    err = modal_bank_configure_stroke_internal(&k->membrane, weights, 5u,
                                               ind_clamp_d(decay_scale * damp, 0.02, 8.0));
    if (err != IND_OK) { return err; }
    k->excitation = next_exc;
    burst_norm = ind_sqrt_d(ind_max_d(1.0 - k->jingle_burst_decay, 1.0e-5));
    k->jingle_burst_env = flush_denormal_unchecked(vel * j_burst * burst_norm * 1.4);
    k->bend_dirty = 1;
    return IND_OK;
}

static ind_err_t kanjira_process_sample_internal(struct ind_kanjira *k, double *out) {
    double drive = 0.0;
    double contour_cents = 0.0;
    double target_cents;
    double mem_out = 0.0;
    double jingle_imp = 0.0;
    double jingle_out = 0.0;
    ind_err_t err;

    err = strike_exc_next_step(&k->excitation, &drive, &contour_cents);
    if (err != IND_OK) { return err; }
    target_cents = flush_denormal_unchecked(
        ind_clamp_d(contour_cents + k->config.pitch_bend * 220.0, -1200.0, 1200.0));
    if (k->bend_dirty || ind_abs_d(target_cents - k->last_bend_cents) > 0.25) {
        double ratio = 1.0;
        err = ind_cents_to_ratio(target_cents, &ratio);
        if (err != IND_OK) { return err; }
        err = modal_bank_modulate_internal(&k->membrane, ratio, 1.0);
        if (err != IND_OK) { return err; }
        k->last_bend_cents = target_cents;
        k->bend_dirty = 0;
    }
    err = modal_bank_process_coupled_internal(&k->membrane, drive, 0.0, &mem_out);
    if (err != IND_OK) { return err; }
    if (k->jingle_burst_env > 0.0) {
        jingle_imp = k->jingle_burst_env * ind_splitmix64_next_bipolar(&k->jingle_rng);
        k->jingle_burst_env = flush_denormal_unchecked(
            k->jingle_burst_env * k->jingle_burst_decay);
    }
    err = modal_bank_process_coupled_internal(&k->jingles, jingle_imp, mem_out * 0.25, &jingle_out);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip(mem_out * 0.85 + jingle_out * k->config.jingle_mix * 0.45, out);
}

ind_err_t ind_kanjira_create(double sample_rate_hz, const ind_kanjira_config_t *config,
                             ind_kanjira_t **out) {
    struct ind_kanjira *drum;
    ind_kanjira_config_t def;
    const ind_kanjira_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_kanjira_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_kanjira *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = kanjira_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_kanjira_clone(const ind_kanjira_t *src, ind_kanjira_t **out) {
    struct ind_kanjira *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_kanjira *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    copy->membrane.modes = NULL;
    copy->jingles.modes = NULL;
    err = modal_bank_clone_internal(&src->membrane, &copy->membrane);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    err = modal_bank_clone_internal(&src->jingles, &copy->jingles);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&copy->membrane);
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_kanjira_equals(const ind_kanjira_t *a, const ind_kanjira_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return kanjira_config_equals(&a->config, &b->config)
        && modal_bank_equals_internal(&a->membrane, &b->membrane)
        && modal_bank_equals_internal(&a->jingles, &b->jingles)
        && strike_exc_equals(&a->excitation, &b->excitation)
        && a->jingle_rng.state == b->jingle_rng.state
        && d_bits_equal(a->jingle_burst_env, b->jingle_burst_env)
        && d_bits_equal(a->jingle_burst_decay, b->jingle_burst_decay)
        && d_bits_equal(a->last_bend_cents, b->last_bend_cents)
        && a->bend_dirty == b->bend_dirty;
}

void ind_kanjira_destroy(ind_kanjira_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    kanjira_cleanup_internal(*drum);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_kanjira_set_pitch_bend(ind_kanjira_t *drum, double pitch_bend) {
    double b = 0.0;
    ind_err_t err;
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_unit(pitch_bend, &b);
    if (err != IND_OK) { return err; }
    drum->config.pitch_bend = b;
    drum->bend_dirty = 1;
    return IND_OK;
}

ind_err_t ind_kanjira_trigger(ind_kanjira_t *drum, ind_kanjira_stroke_t stroke,
                              double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return kanjira_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_kanjira_reset(ind_kanjira_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    modal_bank_reset_internal(&drum->membrane);
    modal_bank_reset_internal(&drum->jingles);
    strike_exc_reset(&drum->excitation);
    drum->jingle_burst_env = 0.0;
    drum->last_bend_cents = 0.0;
    drum->bend_dirty = 0;
    return IND_OK;
}

double ind_kanjira_sample_rate_hz(const ind_kanjira_t *drum) {
    return drum == NULL ? 0.0 : drum->membrane.sample_rate_hz;
}

double ind_kanjira_max_pole_radius(const ind_kanjira_t *drum) {
    if (drum == NULL) {
        return 0.0;
    }
    return ind_max_d(modal_bank_max_pole_internal(&drum->membrane),
                     modal_bank_max_pole_internal(&drum->jingles));
}

ind_err_t ind_kanjira_process_sample(ind_kanjira_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return kanjira_process_sample_internal(drum, out);
}

ind_err_t ind_kanjira_render_block(ind_kanjira_t *drum, double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = kanjira_process_sample_internal(drum, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* ================================================================== */
/* 6. Dholak                                                          */
/* ================================================================== */

ind_dholak_config_t ind_dholak_default_config(void) {
    ind_dholak_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.chaati_hz = 329.63;
    cfg.dugga_hz = 110.0;
    cfg.cavity_hz = 145.0;
    cfg.cavity_coupling = 0.42;
    cfg.bass_bend = 0.30;
    cfg.damping = 0.24;
    cfg.seed = UINT64_C(0x1D040050);
    return cfg;
}

ind_err_t ind_dholak_validate_config(double sample_rate_hz, const ind_dholak_config_t *in,
                                     ind_dholak_config_t *out) {
    double sr = 0.0;
    ind_dholak_config_t clean;
    ind_err_t err;
    if (in == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->chaati_hz, sr, &clean.chaati_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->dugga_hz, sr, &clean.dugga_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_frequency_hz(in->cavity_hz, sr, &clean.cavity_hz);
    if (err != IND_OK) { return err; }
    err = ind_validate_coupling(in->cavity_coupling, &clean.cavity_coupling);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->bass_bend, &clean.bass_bend);
    if (err != IND_OK) { return err; }
    err = ind_validate_unit(in->damping, &clean.damping);
    if (err != IND_OK) { return err; }
    clean.seed = in->seed;
    *out = clean;
    return IND_OK;
}

struct ind_dholak {
    ind_dholak_config_t config;
    struct ind_modal_bank chaati;
    struct ind_modal_bank dugga;
    struct ind_helmholtz_cavity cavity;
    ind_strike_exc_t chaati_exc;
    ind_strike_exc_t dugga_exc;
    double last_dugga_bend_cents;
    int bend_dirty;
};

static int dholak_config_equals(const ind_dholak_config_t *a, const ind_dholak_config_t *b) {
    return d_bits_equal(a->chaati_hz, b->chaati_hz)
        && d_bits_equal(a->dugga_hz, b->dugga_hz)
        && d_bits_equal(a->cavity_hz, b->cavity_hz)
        && d_bits_equal(a->cavity_coupling, b->cavity_coupling)
        && d_bits_equal(a->bass_bend, b->bass_bend)
        && d_bits_equal(a->damping, b->damping)
        && a->seed == b->seed;
}

static ind_err_t dholak_init_internal(struct ind_dholak *d, double sample_rate_hz,
                                      const ind_dholak_config_t *config) {
    double sr = 0.0;
    ind_dholak_config_t cfg;
    ind_err_t err;
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_dholak_validate_config(sr, config, &cfg);
    if (err != IND_OK) { return err; }
    memset(d, 0, sizeof(*d));
    err = modal_bank_init_from_specs(&d->chaati, sr, cfg.chaati_hz, DHOLAK_TREBLE_SPECS, 5u);
    if (err != IND_OK) { return err; }
    err = modal_bank_init_from_specs(&d->dugga, sr, cfg.dugga_hz, DHOLAK_BASS_SPECS, 4u);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&d->chaati);
        return err;
    }
    err = helmholtz_init_internal(&d->cavity, sr, cfg.cavity_hz, 0.38, cfg.cavity_coupling, 0.60);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&d->chaati);
        modal_bank_cleanup_internal(&d->dugga);
        return err;
    }
    err = strike_exc_init(&d->chaati_exc, sr, cfg.seed);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&d->chaati);
        modal_bank_cleanup_internal(&d->dugga);
        secure_zero_bytes(d, sizeof(*d));
        return err;
    }
    err = strike_exc_init(&d->dugga_exc, sr, cfg.seed ^ UINT64_C(0x517CC1B727220A95));
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&d->chaati);
        modal_bank_cleanup_internal(&d->dugga);
        secure_zero_bytes(d, sizeof(*d));
        return err;
    }
    d->config = cfg;
    d->last_dugga_bend_cents = 0.0;
    d->bend_dirty = 0;
    return IND_OK;
}

static void dholak_cleanup_internal(struct ind_dholak *d) {
    modal_bank_cleanup_internal(&d->chaati);
    modal_bank_cleanup_internal(&d->dugga);
    secure_zero_bytes(d, sizeof(*d));
}

static ind_err_t dholak_trigger_internal(struct ind_dholak *d, ind_dholak_stroke_t stroke,
                                         double velocity) {
    double vel = 0.0;
    double damp;
    double bend_hi;
    ind_strike_exc_t next_cexc = d->chaati_exc;
    ind_strike_exc_t next_dexc = d->dugga_exc;
    ind_err_t err;

    err = ind_validate_unit(velocity, &vel);
    if (err != IND_OK) { return err; }
    damp = 1.15 - 0.65 * d->config.damping;
    bend_hi = d->config.bass_bend * 420.0;

    switch (stroke) {
        case IND_DHOLAK_NA:
        case IND_DHOLAK_TA: {
            static const double w[5] = {0.30, 1.25, 0.95, 0.55, 0.30};
            err = strike_exc_trigger(&next_cexc, vel, 1.2, 0.48, 4.5, 0.0, 0.0, 20.0);
            if (err != IND_OK) { return err; }
            err = modal_bank_configure_stroke_internal(&d->chaati, w, 5u,
                                                       ind_clamp_d(0.85 * damp, 0.02, 8.0));
            if (err != IND_OK) { return err; }
            d->chaati_exc = next_cexc;
            break;
        }
        case IND_DHOLAK_TIN: {
            static const double w[5] = {1.05, 1.00, 0.65, 0.35, 0.18};
            err = strike_exc_trigger(&next_cexc, vel, 1.6, 0.32, 5.5, 0.0, 0.0, 20.0);
            if (err != IND_OK) { return err; }
            err = modal_bank_configure_stroke_internal(&d->chaati, w, 5u,
                                                       ind_clamp_d(1.10 * damp, 0.02, 8.0));
            if (err != IND_OK) { return err; }
            d->chaati_exc = next_cexc;
            break;
        }
        case IND_DHOLAK_GE: {
            static const double w[4] = {1.30, 0.60, 0.38, 0.18};
            err = strike_exc_trigger(&next_dexc, vel, 4.4, 0.22, 8.0,
                                     bend_hi + 160.0, bend_hi * 0.4, 110.0);
            if (err != IND_OK) { return err; }
            err = modal_bank_configure_stroke_internal(&d->dugga, w, 4u,
                                                       ind_clamp_d(1.15 * damp, 0.02, 8.0));
            if (err != IND_OK) { return err; }
            d->dugga_exc = next_dexc;
            break;
        }
        case IND_DHOLAK_KE: {
            static const double w[4] = {0.32, 0.30, 0.45, 0.40};
            err = strike_exc_trigger(&next_dexc, vel, 1.5, 0.70, 4.8, 0.0, 0.0, 20.0);
            if (err != IND_OK) { return err; }
            err = modal_bank_configure_stroke_internal(&d->dugga, w, 4u,
                                                       ind_clamp_d(0.14 * damp, 0.02, 8.0));
            if (err != IND_OK) { return err; }
            d->dugga_exc = next_dexc;
            break;
        }
        case IND_DHOLAK_DHA:
        case IND_DHOLAK_DHIN: {
            static const double dhin_cw[5] = {1.00, 1.00, 0.65, 0.35, 0.18};
            static const double dha_cw[5]  = {0.35, 1.22, 0.92, 0.52, 0.28};
            static const double dw[4]      = {1.28, 0.58, 0.36, 0.18};
            const double *cw = (stroke == IND_DHOLAK_DHIN) ? dhin_cw : dha_cw;
            err = strike_exc_trigger(&next_cexc, vel, 1.4, 0.40, 5.0, 0.0, 0.0, 20.0);
            if (err != IND_OK) { return err; }
            err = strike_exc_trigger(&next_dexc, vel, 4.2, 0.22, 8.0,
                                     bend_hi + 140.0, bend_hi * 0.4, 105.0);
            if (err != IND_OK) { return err; }
            err = modal_bank_configure_stroke_internal(&d->chaati, cw, 5u,
                                                       ind_clamp_d(1.00 * damp, 0.02, 8.0));
            if (err != IND_OK) { return err; }
            err = modal_bank_configure_stroke_internal(&d->dugga, dw, 4u,
                                                       ind_clamp_d(1.12 * damp, 0.02, 8.0));
            if (err != IND_OK) { return err; }
            d->chaati_exc = next_cexc;
            d->dugga_exc = next_dexc;
            break;
        }
        default:
            return IND_ERR_OUT_OF_RANGE;
    }

    d->bend_dirty = 1;
    return IND_OK;
}

static ind_err_t dholak_process_sample_internal(struct ind_dholak *d, double *out) {
    double c_drive = 0.0;
    double unused_cents = 0.0;
    double d_drive = 0.0;
    double contour_cents = 0.0;
    double target_cents;
    double fb;
    double c_out = 0.0;
    double d_out = 0.0;
    double cav_out = 0.0;
    ind_err_t err;

    err = strike_exc_next_step(&d->chaati_exc, &c_drive, &unused_cents);
    if (err != IND_OK) { return err; }
    err = strike_exc_next_step(&d->dugga_exc, &d_drive, &contour_cents);
    if (err != IND_OK) { return err; }

    target_cents = flush_denormal_unchecked(
        ind_clamp_d(contour_cents + d->config.bass_bend * 120.0, -1200.0, 1200.0));
    if (d->bend_dirty || ind_abs_d(target_cents - d->last_dugga_bend_cents) > 0.25) {
        double ratio = 1.0;
        err = ind_cents_to_ratio(target_cents, &ratio);
        if (err != IND_OK) { return err; }
        err = modal_bank_modulate_internal(&d->dugga, ratio, 1.0);
        if (err != IND_OK) { return err; }
        err = modal_resonator_modulate_internal(&d->cavity.resonator, d->cavity.sample_rate_hz,
                                                ind_sqrt_d(ratio), 1.0);
        if (err != IND_OK) { return err; }
        d->last_dugga_bend_cents = target_cents;
        d->bend_dirty = 0;
    }
    fb = helmholtz_feedback_internal(&d->cavity);
    err = modal_bank_process_coupled_internal(&d->chaati, c_drive, fb * 0.2, &c_out);
    if (err != IND_OK) { return err; }
    err = modal_bank_process_coupled_internal(&d->dugga, d_drive, fb, &d_out);
    if (err != IND_OK) { return err; }
    err = helmholtz_process_coupled_internal(&d->cavity, 0.0, d_out + c_out * 0.15, &cav_out);
    if (err != IND_OK) { return err; }
    return ind_safe_soft_clip(c_out * 0.85 + (d_out + cav_out) * 0.90, out);
}

ind_err_t ind_dholak_create(double sample_rate_hz, const ind_dholak_config_t *config,
                            ind_dholak_t **out) {
    struct ind_dholak *drum;
    ind_dholak_config_t def;
    const ind_dholak_config_t *cfg_ptr;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    def = ind_dholak_default_config();
    cfg_ptr = (config != NULL) ? config : &def;
    drum = (struct ind_dholak *)calloc(1u, sizeof(*drum));
    if (drum == NULL) {
        return IND_ERR_ALLOC;
    }
    err = dholak_init_internal(drum, sample_rate_hz, cfg_ptr);
    if (err != IND_OK) {
        zero_and_free(&drum, sizeof(*drum));
        return err;
    }
    *out = drum;
    return IND_OK;
}

ind_err_t ind_dholak_clone(const ind_dholak_t *src, ind_dholak_t **out) {
    struct ind_dholak *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_dholak *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    *copy = *src;
    copy->chaati.modes = NULL;
    copy->dugga.modes = NULL;
    err = modal_bank_clone_internal(&src->chaati, &copy->chaati);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    err = modal_bank_clone_internal(&src->dugga, &copy->dugga);
    if (err != IND_OK) {
        modal_bank_cleanup_internal(&copy->chaati);
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_dholak_equals(const ind_dholak_t *a, const ind_dholak_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return dholak_config_equals(&a->config, &b->config)
        && modal_bank_equals_internal(&a->chaati, &b->chaati)
        && modal_bank_equals_internal(&a->dugga, &b->dugga)
        && helmholtz_equals_internal(&a->cavity, &b->cavity)
        && strike_exc_equals(&a->chaati_exc, &b->chaati_exc)
        && strike_exc_equals(&a->dugga_exc, &b->dugga_exc)
        && d_bits_equal(a->last_dugga_bend_cents, b->last_dugga_bend_cents)
        && a->bend_dirty == b->bend_dirty;
}

void ind_dholak_destroy(ind_dholak_t **drum) {
    if (drum == NULL || *drum == NULL) {
        return;
    }
    dholak_cleanup_internal(*drum);
    zero_and_free(drum, sizeof(**drum));
}

ind_err_t ind_dholak_set_bass_bend(ind_dholak_t *drum, double bass_bend) {
    double b = 0.0;
    ind_err_t err;
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_unit(bass_bend, &b);
    if (err != IND_OK) { return err; }
    drum->config.bass_bend = b;
    drum->bend_dirty = 1;
    return IND_OK;
}

ind_err_t ind_dholak_trigger(ind_dholak_t *drum, ind_dholak_stroke_t stroke,
                             double velocity) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return dholak_trigger_internal(drum, stroke, velocity);
}

ind_err_t ind_dholak_reset(ind_dholak_t *drum) {
    if (drum == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    modal_bank_reset_internal(&drum->chaati);
    modal_bank_reset_internal(&drum->dugga);
    helmholtz_reset_internal(&drum->cavity);
    strike_exc_reset(&drum->chaati_exc);
    strike_exc_reset(&drum->dugga_exc);
    drum->last_dugga_bend_cents = 0.0;
    drum->bend_dirty = 0;
    return IND_OK;
}

double ind_dholak_sample_rate_hz(const ind_dholak_t *drum) {
    return drum == NULL ? 0.0 : drum->chaati.sample_rate_hz;
}

double ind_dholak_max_pole_radius(const ind_dholak_t *drum) {
    double c;
    double du;
    if (drum == NULL) {
        return 0.0;
    }
    c = modal_bank_max_pole_internal(&drum->chaati);
    du = modal_bank_max_pole_internal(&drum->dugga);
    return ind_max_d(c, ind_max_d(du, drum->cavity.resonator.pole_radius));
}

ind_err_t ind_dholak_process_sample(ind_dholak_t *drum, double *out) {
    if (drum == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return dholak_process_sample_internal(drum, out);
}

ind_err_t ind_dholak_render_block(ind_dholak_t *drum, double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (drum == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(drum, sizeof(*drum), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = dholak_process_sample_internal(drum, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

/* ================================================================== */
/* 7. Zero-Regex Iterative Bol Parser & Tala Renderer                 */
/* ================================================================== */

static int ascii_eq_ci(const char *buf, size_t len, const char *lit) {
    size_t i;
    for (i = 0u; i < len; ++i) {
        unsigned char c = (unsigned char)buf[i];
        unsigned char l = (unsigned char)lit[i];
        if (l == '\0') {
            return 0;
        }
        if (c >= (unsigned char)'A' && c <= (unsigned char)'Z') {
            c = (unsigned char)(c + ((unsigned char)'a' - (unsigned char)'A'));
        }
        if (c != l) {
            return 0;
        }
    }
    return lit[len] == '\0';
}

static int is_ascii_ws(unsigned char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static int is_ascii_ctrl(unsigned char c) {
    return (c < 0x20u) || (c == 0x7Fu);
}

ind_err_t ind_bol_parse_token(const char *token, size_t token_len, ind_bol_t *out) {
    size_t i;
    if (token == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (token_len == 0u) {
        return IND_ERR_SYNTAX_ERROR;
    }
    if (token_len > IND_MAX_BOL_BYTES) {
        return IND_ERR_LIMIT_EXCEEDED;
    }
    for (i = 0u; i < token_len; ++i) {
        if ((unsigned char)token[i] >= 0x80u) {
            return IND_ERR_SYNTAX_ERROR;
        }
    }
    if (token_len == 1u && (token[0] == '-' || token[0] == '.')) {
        *out = IND_BOL_REST;
        return IND_OK;
    }
    if (ascii_eq_ci(token, token_len, "dha"))     { *out = IND_BOL_DHA; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "dhin"))    { *out = IND_BOL_DHIN; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "tin"))     { *out = IND_BOL_TIN; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ta"))      { *out = IND_BOL_TA; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "na"))      { *out = IND_BOL_NA; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "tun"))     { *out = IND_BOL_TUN; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "te"))      { *out = IND_BOL_TE; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ti"))      { *out = IND_BOL_TI; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "re"))      { *out = IND_BOL_RE; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ge"))      { *out = IND_BOL_GE; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ghe"))     { *out = IND_BOL_GHE; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ke"))      { *out = IND_BOL_KE; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ka"))      { *out = IND_BOL_KA; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "kat"))     { *out = IND_BOL_KAT; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "tit"))     { *out = IND_BOL_TIT; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "tirakit")) { *out = IND_BOL_TIRAKIT; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "tha"))     { *out = IND_BOL_THA; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "thom"))    { *out = IND_BOL_THOM; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "nam"))     { *out = IND_BOL_NAM; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "chapu"))   { *out = IND_BOL_CHAPU; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "gumki"))   { *out = IND_BOL_GUMKI; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ki"))      { *out = IND_BOL_KI; return IND_OK; }
    if (ascii_eq_ci(token, token_len, "ra"))      { *out = IND_BOL_RA; return IND_OK; }
    return IND_ERR_SYNTAX_ERROR;
}

struct ind_bol_sequence {
    ind_bol_event_t *events;
    size_t len;
    double total_beats;
};

typedef struct {
    int is_group;
    ind_bol_t bol;
    int vibhag_start;
    size_t first_child;
    size_t last_child;
    size_t prev_sibling;
    size_t child_count;
} ind_parse_node_t;

typedef struct {
    size_t node_idx;
    double beat_offset;
    double beat_duration;
} ind_work_item_t;

typedef struct {
    ind_parse_node_t *nodes;
    size_t node_len;
    size_t node_cap;
    size_t stack[IND_MAX_GROUP_DEPTH + 1u];
    size_t stack_len;
    ind_work_item_t *work;
    size_t work_len;
    size_t work_cap;
} ind_parse_arena_t;

static void parse_arena_destroy(ind_parse_arena_t *a) {
    size_t nb = 0u;
    size_t wb = 0u;
    if (a->nodes != NULL && checked_mul_size(a->node_cap, sizeof(*a->nodes), &nb)) {
        zero_and_free(&a->nodes, nb);
    } else {
        free(a->nodes);
        a->nodes = NULL;
    }
    if (a->work != NULL && checked_mul_size(a->work_cap, sizeof(*a->work), &wb)) {
        zero_and_free(&a->work, wb);
    } else {
        free(a->work);
        a->work = NULL;
    }
    secure_zero_bytes(a, sizeof(*a));
}

static ind_err_t parse_arena_alloc_node(ind_parse_arena_t *a, size_t *out_idx) {
    if (a->node_len == a->node_cap) {
        size_t new_cap;
        size_t new_bytes = 0u;
        size_t old_bytes = 0u;
        ind_parse_node_t *grown;
        if (a->node_cap >= (size_t)16384u) {
            return IND_ERR_LIMIT_EXCEEDED;
        }
        new_cap = (a->node_cap == 0u) ? 64u : (a->node_cap * 2u);
        if (new_cap > (size_t)16384u) {
            new_cap = 16384u;
        }
        if (!checked_mul_size(new_cap, sizeof(*grown), &new_bytes)) {
            return IND_ERR_CHECKED_OVERFLOW;
        }
        grown = (ind_parse_node_t *)calloc(new_cap, sizeof(*grown));
        if (grown == NULL) {
            return IND_ERR_ALLOC;
        }
        if (a->nodes != NULL && checked_mul_size(a->node_len, sizeof(*grown), &old_bytes)) {
            memcpy(grown, a->nodes, old_bytes);
            zero_and_free(&a->nodes, old_bytes);
        }
        a->nodes = grown;
        a->node_cap = new_cap;
    }
    *out_idx = a->node_len;
    memset(&a->nodes[*out_idx], 0, sizeof(a->nodes[*out_idx]));
    a->nodes[*out_idx].first_child = SIZE_MAX;
    a->nodes[*out_idx].last_child = SIZE_MAX;
    a->nodes[*out_idx].prev_sibling = SIZE_MAX;
    a->node_len += 1u;
    return IND_OK;
}

static void parse_arena_append_child(ind_parse_arena_t *a, size_t parent_idx, size_t child_idx) {
    ind_parse_node_t *p = &a->nodes[parent_idx];
    ind_parse_node_t *c = &a->nodes[child_idx];
    c->prev_sibling = p->last_child;
    if (p->first_child == SIZE_MAX) {
        p->first_child = child_idx;
    }
    p->last_child = child_idx;
    p->child_count += 1u;
}

static ind_err_t parse_arena_push_work(ind_parse_arena_t *a, size_t node_idx,
                                       double beat_offset, double beat_duration) {
    if (a->work_len == a->work_cap) {
        size_t new_cap;
        size_t new_bytes = 0u;
        size_t old_bytes = 0u;
        ind_work_item_t *grown;
        if (a->work_cap >= (size_t)16384u) {
            return IND_ERR_LIMIT_EXCEEDED;
        }
        new_cap = (a->work_cap == 0u) ? 64u : (a->work_cap * 2u);
        if (new_cap > (size_t)16384u) {
            new_cap = 16384u;
        }
        if (!checked_mul_size(new_cap, sizeof(*grown), &new_bytes)) {
            return IND_ERR_CHECKED_OVERFLOW;
        }
        grown = (ind_work_item_t *)calloc(new_cap, sizeof(*grown));
        if (grown == NULL) {
            return IND_ERR_ALLOC;
        }
        if (a->work != NULL && checked_mul_size(a->work_len, sizeof(*grown), &old_bytes)) {
            memcpy(grown, a->work, old_bytes);
            zero_and_free(&a->work, old_bytes);
        }
        a->work = grown;
        a->work_cap = new_cap;
    }
    a->work[a->work_len].node_idx = node_idx;
    a->work[a->work_len].beat_offset = beat_offset;
    a->work[a->work_len].beat_duration = beat_duration;
    a->work_len += 1u;
    return IND_OK;
}

static ind_err_t parse_bols_internal(const char *input, size_t input_len,
                                     struct ind_bol_sequence *out_seq) {
    ind_parse_arena_t *arena;
    size_t root_idx = 0u;
    size_t token_count = 0u;
    int next_vibhag = 0;
    size_t i = 0u;
    size_t total_events = 0u;
    ind_bol_event_t *events = NULL;
    size_t idx;
    size_t child;
    ind_err_t err;

    if (input == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (input_len > IND_MAX_BOL_BYTES) {
        return IND_ERR_LIMIT_EXCEEDED;
    }

    arena = (ind_parse_arena_t *)calloc(1u, sizeof(*arena));
    if (arena == NULL) {
        return IND_ERR_ALLOC;
    }

    err = parse_arena_alloc_node(arena, &root_idx);
    if (err != IND_OK) {
        parse_arena_destroy(arena);
        zero_and_free(&arena, sizeof(*arena));
        return err;
    }
    arena->nodes[root_idx].is_group = 1;
    arena->stack[0] = root_idx;
    arena->stack_len = 1u;

    while (i < input_len) {
        unsigned char b = (unsigned char)input[i];
        if (is_ascii_ws(b) || b == ',') {
            i += 1u;
            continue;
        }
        if (b == '|') {
            next_vibhag = 1;
            i += 1u;
            continue;
        }
        if (b == '[') {
            size_t grp_idx = 0u;
            if (arena->stack_len > IND_MAX_GROUP_DEPTH) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return IND_ERR_LIMIT_EXCEEDED;
            }
            err = parse_arena_alloc_node(arena, &grp_idx);
            if (err != IND_OK) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return err;
            }
            arena->nodes[grp_idx].is_group = 1;
            arena->stack[arena->stack_len] = grp_idx;
            arena->stack_len += 1u;
            i += 1u;
            continue;
        }
        if (b == ']') {
            size_t grp_idx;
            size_t parent_idx;
            if (arena->stack_len <= 1u) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return IND_ERR_SYNTAX_ERROR;
            }
            grp_idx = arena->stack[arena->stack_len - 1u];
            arena->stack_len -= 1u;
            if (arena->nodes[grp_idx].child_count == 0u) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return IND_ERR_SYNTAX_ERROR;
            }
            if (arena->nodes[grp_idx].child_count > IND_MAX_SUBDIV) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return IND_ERR_LIMIT_EXCEEDED;
            }
            parent_idx = arena->stack[arena->stack_len - 1u];
            parse_arena_append_child(arena, parent_idx, grp_idx);
            i += 1u;
            continue;
        }

        {
            size_t start = i;
            ind_bol_t bol = IND_BOL_REST;
            size_t leaf_idx = 0u;
            size_t parent_idx;
            while (i < input_len) {
                unsigned char c = (unsigned char)input[i];
                if (is_ascii_ws(c) || c == ',' || c == '|' || c == '[' || c == ']') {
                    break;
                }
                if (c >= 0x80u || is_ascii_ctrl(c)) {
                    parse_arena_destroy(arena);
                    zero_and_free(&arena, sizeof(*arena));
                    return IND_ERR_SYNTAX_ERROR;
                }
                i += 1u;
            }
            token_count += 1u;
            if (token_count > IND_MAX_BOL_TOKENS) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return IND_ERR_LIMIT_EXCEEDED;
            }
            err = ind_bol_parse_token(input + start, i - start, &bol);
            if (err != IND_OK) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return err;
            }
            err = parse_arena_alloc_node(arena, &leaf_idx);
            if (err != IND_OK) {
                parse_arena_destroy(arena);
                zero_and_free(&arena, sizeof(*arena));
                return err;
            }
            arena->nodes[leaf_idx].is_group = 0;
            arena->nodes[leaf_idx].bol = bol;
            arena->nodes[leaf_idx].vibhag_start = next_vibhag;
            parent_idx = arena->stack[arena->stack_len - 1u];
            parse_arena_append_child(arena, parent_idx, leaf_idx);
            next_vibhag = 0;
        }
    }

    if (arena->stack_len != 1u) {
        parse_arena_destroy(arena);
        zero_and_free(&arena, sizeof(*arena));
        return IND_ERR_SYNTAX_ERROR;
    }

    if (token_count > 0u) {
        size_t ev_bytes = 0u;
        if (!checked_mul_size(token_count, sizeof(*events), &ev_bytes)) {
            parse_arena_destroy(arena);
            zero_and_free(&arena, sizeof(*arena));
            return IND_ERR_CHECKED_OVERFLOW;
        }
        events = (ind_bol_event_t *)calloc(token_count, sizeof(*events));
        if (events == NULL) {
            parse_arena_destroy(arena);
            zero_and_free(&arena, sizeof(*arena));
            return IND_ERR_ALLOC;
        }
    }

    idx = arena->nodes[root_idx].child_count;
    child = arena->nodes[root_idx].last_child;
    while (child != SIZE_MAX) {
        idx -= 1u;
        err = parse_arena_push_work(arena, child, (double)idx, 1.0);
        if (err != IND_OK) {
            if (events != NULL) {
                zero_and_free(&events, token_count * sizeof(*events));
            }
            parse_arena_destroy(arena);
            zero_and_free(&arena, sizeof(*arena));
            return err;
        }
        child = arena->nodes[child].prev_sibling;
    }

    while (arena->work_len > 0u) {
        ind_work_item_t item = arena->work[arena->work_len - 1u];
        const ind_parse_node_t *node = &arena->nodes[item.node_idx];
        arena->work_len -= 1u;
        if (!node->is_group) {
            double vel = (node->bol == IND_BOL_REST)
                             ? 0.0
                             : ((node->vibhag_start || item.beat_offset == 0.0) ? 0.94 : 0.80);
            events[total_events].bol = node->bol;
            events[total_events].beat_offset = item.beat_offset;
            events[total_events].beat_duration = item.beat_duration;
            events[total_events].velocity = vel;
            events[total_events].vibhag_start = node->vibhag_start;
            total_events += 1u;
        } else {
            size_t count = node->child_count;
            double sub_dur = item.beat_duration / (double)count;
            size_t sub_idx = count;
            size_t gc = node->last_child;
            while (gc != SIZE_MAX) {
                double sub_start;
                sub_idx -= 1u;
                sub_start = item.beat_offset + (double)sub_idx * sub_dur;
                err = parse_arena_push_work(arena, gc, sub_start, sub_dur);
                if (err != IND_OK) {
                    if (events != NULL) {
                        zero_and_free(&events, token_count * sizeof(*events));
                    }
                    parse_arena_destroy(arena);
                    zero_and_free(&arena, sizeof(*arena));
                    return err;
                }
                gc = arena->nodes[gc].prev_sibling;
            }
        }
    }

    out_seq->events = events;
    out_seq->len = total_events;
    out_seq->total_beats = (double)arena->nodes[root_idx].child_count;

    parse_arena_destroy(arena);
    zero_and_free(&arena, sizeof(*arena));
    return IND_OK;
}

static void bol_sequence_cleanup_internal(struct ind_bol_sequence *seq) {
    size_t bytes = 0u;
    if (seq->events != NULL && checked_mul_size(seq->len, sizeof(*seq->events), &bytes)) {
        zero_and_free(&seq->events, bytes);
    } else {
        free(seq->events);
        seq->events = NULL;
    }
    seq->len = 0u;
    seq->total_beats = 0.0;
}

static ind_err_t bol_sequence_clone_internal(const struct ind_bol_sequence *src,
                                             struct ind_bol_sequence *dst) {
    size_t bytes = 0u;
    dst->events = NULL;
    dst->len = src->len;
    dst->total_beats = src->total_beats;
    if (src->len > 0u) {
        if (src->events == NULL) {
            return IND_ERR_INVALID_CONFIG;
        }
        if (!checked_mul_size(src->len, sizeof(*dst->events), &bytes)) {
            return IND_ERR_CHECKED_OVERFLOW;
        }
        dst->events = (ind_bol_event_t *)calloc(src->len, sizeof(*dst->events));
        if (dst->events == NULL) {
            return IND_ERR_ALLOC;
        }
        memcpy(dst->events, src->events, bytes);
    }
    return IND_OK;
}

static int bol_sequence_equals_internal(const struct ind_bol_sequence *a,
                                        const struct ind_bol_sequence *b) {
    size_t i;
    if (a->len != b->len || !d_bits_equal(a->total_beats, b->total_beats)) {
        return 0;
    }
    for (i = 0u; i < a->len; ++i) {
        if (a->events[i].bol != b->events[i].bol
            || !d_bits_equal(a->events[i].beat_offset, b->events[i].beat_offset)
            || !d_bits_equal(a->events[i].beat_duration, b->events[i].beat_duration)
            || !d_bits_equal(a->events[i].velocity, b->events[i].velocity)
            || a->events[i].vibhag_start != b->events[i].vibhag_start) {
            return 0;
        }
    }
    return 1;
}

static ind_err_t bounded_cstr_len(const char *str, size_t *out_len) {
    const void *nul;
    if (str == NULL || out_len == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    nul = memchr(str, '\0', IND_MAX_BOL_BYTES + 1u);
    if (nul == NULL) {
        return IND_ERR_LIMIT_EXCEEDED;
    }
    *out_len = (size_t)((const char *)nul - str);
    return IND_OK;
}

ind_err_t ind_parse_bols(const char *input, size_t input_len, ind_bol_sequence_t **out) {
    struct ind_bol_sequence *seq;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (input == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (input_len > IND_MAX_BOL_BYTES) {
        return IND_ERR_LIMIT_EXCEEDED;
    }
    seq = (struct ind_bol_sequence *)calloc(1u, sizeof(*seq));
    if (seq == NULL) {
        return IND_ERR_ALLOC;
    }
    err = parse_bols_internal(input, input_len, seq);
    if (err != IND_OK) {
        zero_and_free(&seq, sizeof(*seq));
        return err;
    }
    *out = seq;
    return IND_OK;
}

ind_err_t ind_parse_bols_cstr(const char *input, ind_bol_sequence_t **out) {
    size_t len = 0u;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = bounded_cstr_len(input, &len);
    if (err != IND_OK) {
        return err;
    }
    return ind_parse_bols(input, len, out);
}

ind_err_t ind_bol_sequence_clone(const ind_bol_sequence_t *src, ind_bol_sequence_t **out) {
    struct ind_bol_sequence *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_bol_sequence *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    err = bol_sequence_clone_internal(src, copy);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    *out = copy;
    return IND_OK;
}

int ind_bol_sequence_equals(const ind_bol_sequence_t *a, const ind_bol_sequence_t *b) {
    if (a == NULL || b == NULL) {
        return a == b;
    }
    return bol_sequence_equals_internal(a, b);
}

void ind_bol_sequence_destroy(ind_bol_sequence_t **seq) {
    if (seq == NULL || *seq == NULL) {
        return;
    }
    bol_sequence_cleanup_internal(*seq);
    zero_and_free(seq, sizeof(**seq));
}

size_t ind_bol_sequence_len(const ind_bol_sequence_t *seq) {
    return seq == NULL ? 0u : seq->len;
}

double ind_bol_sequence_total_beats(const ind_bol_sequence_t *seq) {
    return seq == NULL ? 0.0 : seq->total_beats;
}

ind_err_t ind_bol_sequence_get(const ind_bol_sequence_t *seq, size_t index,
                               ind_bol_event_t *out) {
    if (seq == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    if (index >= seq->len) {
        return IND_ERR_OUT_OF_RANGE;
    }
    *out = seq->events[index];
    return IND_OK;
}

/* ================================================================== */
/* Bol -> Instrument Stroke Mapping & TalaRenderer                    */
/* ================================================================== */

static ind_tabla_stroke_t map_bol_tabla(ind_bol_t bol) {
    switch (bol) {
        case IND_BOL_DHA:     return ind_tabla_stroke_compound(IND_TABLA_STROKE_DHA);
        case IND_BOL_DHIN:    return ind_tabla_stroke_compound(IND_TABLA_STROKE_DHIN);
        case IND_BOL_TIN:     return ind_tabla_stroke_dayan(IND_DAYAN_TIN);
        case IND_BOL_TA:      return ind_tabla_stroke_dayan(IND_DAYAN_TA);
        case IND_BOL_NA:
        case IND_BOL_NAM:
        case IND_BOL_CHAPU:   return ind_tabla_stroke_dayan(IND_DAYAN_NA);
        case IND_BOL_TUN:     return ind_tabla_stroke_dayan(IND_DAYAN_TUN);
        case IND_BOL_TE:      return ind_tabla_stroke_dayan(IND_DAYAN_TE);
        case IND_BOL_TI:      return ind_tabla_stroke_dayan(IND_DAYAN_TI);
        case IND_BOL_RE:
        case IND_BOL_RA:      return ind_tabla_stroke_dayan(IND_DAYAN_RE);
        case IND_BOL_GE:
        case IND_BOL_GUMKI:   return ind_tabla_stroke_bayan(IND_BAYAN_GE);
        case IND_BOL_GHE:
        case IND_BOL_THOM:    return ind_tabla_stroke_bayan(IND_BAYAN_GHE);
        case IND_BOL_KE:
        case IND_BOL_KI:
        case IND_BOL_THA:     return ind_tabla_stroke_bayan(IND_BAYAN_KE);
        case IND_BOL_KA:      return ind_tabla_stroke_bayan(IND_BAYAN_KA);
        case IND_BOL_KAT:     return ind_tabla_stroke_bayan(IND_BAYAN_KAT);
        case IND_BOL_TIT:     return ind_tabla_stroke_compound(IND_TABLA_STROKE_TIT);
        case IND_BOL_TIRAKIT: return ind_tabla_stroke_compound(IND_TABLA_STROKE_TIRAKIT);
        case IND_BOL_REST:
        default:              return ind_tabla_stroke_dayan(IND_DAYAN_RE);
    }
}

static ind_mridangam_stroke_t map_bol_mridangam(ind_bol_t bol) {
    switch (bol) {
        case IND_BOL_THA:
        case IND_BOL_KE:
        case IND_BOL_KA:
        case IND_BOL_KAT:   return IND_MRIDANGAM_THA;
        case IND_BOL_THOM:
        case IND_BOL_GE:
        case IND_BOL_GHE:   return IND_MRIDANGAM_THOM;
        case IND_BOL_NAM:
        case IND_BOL_NA:
        case IND_BOL_TUN:   return IND_MRIDANGAM_NAM;
        case IND_BOL_DHIN:
        case IND_BOL_DHA:   return IND_MRIDANGAM_DHIN;
        case IND_BOL_CHAPU:
        case IND_BOL_TIN:   return IND_MRIDANGAM_CHAPU;
        case IND_BOL_GUMKI: return IND_MRIDANGAM_GUMKI;
        case IND_BOL_KI:
        case IND_BOL_TI:
        case IND_BOL_TE:    return IND_MRIDANGAM_KI;
        case IND_BOL_TA:
        case IND_BOL_RE:
        case IND_BOL_RA:
        case IND_BOL_TIT:
        case IND_BOL_TIRAKIT:
        case IND_BOL_REST:
        default:            return IND_MRIDANGAM_TA;
    }
}

static ind_pakhawaj_stroke_t map_bol_pakhawaj(ind_bol_t bol) {
    switch (bol) {
        case IND_BOL_TA:
        case IND_BOL_TIN:
        case IND_BOL_TUN:   return IND_PAKHAWAJ_TA;
        case IND_BOL_NA:
        case IND_BOL_NAM:
        case IND_BOL_CHAPU: return IND_PAKHAWAJ_NA;
        case IND_BOL_DHIN:  return IND_PAKHAWAJ_DHIN;
        case IND_BOL_DHA:   return IND_PAKHAWAJ_DHA;
        case IND_BOL_KAT:
        case IND_BOL_KE:
        case IND_BOL_KA:
        case IND_BOL_THA:   return IND_PAKHAWAJ_KAT;
        case IND_BOL_THOM:
        case IND_BOL_GUMKI: return IND_PAKHAWAJ_THOM;
        case IND_BOL_GE:
        case IND_BOL_GHE:   return IND_PAKHAWAJ_GE;
        case IND_BOL_TI:
        case IND_BOL_TE:
        case IND_BOL_TIT:
        case IND_BOL_TIRAKIT: return IND_PAKHAWAJ_TI;
        case IND_BOL_RA:
        case IND_BOL_RE:    return IND_PAKHAWAJ_RA;
        case IND_BOL_KI:
        case IND_BOL_REST:
        default:            return IND_PAKHAWAJ_KI;
    }
}

static ind_ghatam_stroke_t map_bol_ghatam(ind_bol_t bol) {
    switch (bol) {
        case IND_BOL_THA:
        case IND_BOL_GE:
        case IND_BOL_GHE:
        case IND_BOL_THOM:
        case IND_BOL_DHA:   return IND_GHATAM_THA;
        case IND_BOL_KI:
        case IND_BOL_KE:
        case IND_BOL_KA:
        case IND_BOL_TI:
        case IND_BOL_TE:
        case IND_BOL_RE:
        case IND_BOL_RA:
        case IND_BOL_KAT:   return IND_GHATAM_KI;
        case IND_BOL_TA:
        case IND_BOL_NA:
        case IND_BOL_TIT:
        case IND_BOL_TIRAKIT: return IND_GHATAM_TA;
        case IND_BOL_NAM:
        case IND_BOL_TIN:
        case IND_BOL_TUN:
        case IND_BOL_CHAPU: return IND_GHATAM_NAM;
        case IND_BOL_GUMKI:
        case IND_BOL_DHIN:
        case IND_BOL_REST:
        default:            return IND_GHATAM_GUMKI;
    }
}

static ind_kanjira_stroke_t map_bol_kanjira(ind_bol_t bol) {
    switch (bol) {
        case IND_BOL_TA:
        case IND_BOL_NA:
        case IND_BOL_TIT:
        case IND_BOL_TIRAKIT: return IND_KANJIRA_TA;
        case IND_BOL_THA:
        case IND_BOL_GE:
        case IND_BOL_GHE:
        case IND_BOL_THOM:
        case IND_BOL_DHA:
        case IND_BOL_DHIN:  return IND_KANJIRA_THA;
        case IND_BOL_KI:
        case IND_BOL_KE:
        case IND_BOL_KA:
        case IND_BOL_TI:
        case IND_BOL_TE:
        case IND_BOL_RE:
        case IND_BOL_RA:
        case IND_BOL_KAT:   return IND_KANJIRA_KI;
        case IND_BOL_NAM:
        case IND_BOL_TIN:
        case IND_BOL_TUN:
        case IND_BOL_CHAPU: return IND_KANJIRA_NAM;
        case IND_BOL_GUMKI:
        case IND_BOL_REST:
        default:            return IND_KANJIRA_GUMKI;
    }
}

static ind_dholak_stroke_t map_bol_dholak(ind_bol_t bol) {
    switch (bol) {
        case IND_BOL_NA:
        case IND_BOL_NAM:
        case IND_BOL_CHAPU: return IND_DHOLAK_NA;
        case IND_BOL_TA:
        case IND_BOL_TE:
        case IND_BOL_TI:
        case IND_BOL_RE:
        case IND_BOL_RA:
        case IND_BOL_TIT:
        case IND_BOL_TIRAKIT: return IND_DHOLAK_TA;
        case IND_BOL_TIN:
        case IND_BOL_TUN:   return IND_DHOLAK_TIN;
        case IND_BOL_GE:
        case IND_BOL_GHE:
        case IND_BOL_THOM:
        case IND_BOL_GUMKI: return IND_DHOLAK_GE;
        case IND_BOL_DHA:   return IND_DHOLAK_DHA;
        case IND_BOL_DHIN:  return IND_DHOLAK_DHIN;
        case IND_BOL_KE:
        case IND_BOL_KA:
        case IND_BOL_KAT:
        case IND_BOL_THA:
        case IND_BOL_KI:
        case IND_BOL_REST:
        default:            return IND_DHOLAK_KE;
    }
}

typedef struct {
    uint64_t sample_offset;
    ind_bol_t bol;
    double velocity;
} ind_scheduled_stroke_t;

struct ind_tala_renderer {
    double sample_rate_hz;
    double tempo_bpm;
    int looping;
    struct ind_bol_sequence sequence;
    ind_scheduled_stroke_t *schedule;
    size_t schedule_len;
    size_t schedule_cap;
    uint64_t cycle_samples;
    uint64_t sample_pos;
    size_t event_cursor;
    ind_instrument_kind_t inst_kind;
    union {
        struct ind_tabla tabla;
        struct ind_mridangam mridangam;
        struct ind_pakhawaj pakhawaj;
        struct ind_ghatam ghatam;
        struct ind_kanjira kanjira;
        struct ind_dholak dholak;
    } inst;
};

static ind_err_t inst_create_internal(struct ind_tala_renderer *r,
                                      double sr,
                                      ind_instrument_kind_t kind,
                                      const void *opt_config) {
    r->inst_kind = kind;
    switch (kind) {
        case IND_INST_TABLA: {
            ind_tabla_config_t def = ind_tabla_default_config();
            const ind_tabla_config_t *cfg = opt_config ? (const ind_tabla_config_t *)opt_config : &def;
            return tabla_init_internal(&r->inst.tabla, sr, cfg);
        }
        case IND_INST_MRIDANGAM: {
            ind_mridangam_config_t def = ind_mridangam_default_config();
            const ind_mridangam_config_t *cfg = opt_config ? (const ind_mridangam_config_t *)opt_config : &def;
            return mridangam_init_internal(&r->inst.mridangam, sr, cfg);
        }
        case IND_INST_PAKHAWAJ: {
            ind_pakhawaj_config_t def = ind_pakhawaj_default_config();
            const ind_pakhawaj_config_t *cfg = opt_config ? (const ind_pakhawaj_config_t *)opt_config : &def;
            return pakhawaj_init_internal(&r->inst.pakhawaj, sr, cfg);
        }
        case IND_INST_GHATAM: {
            ind_ghatam_config_t def = ind_ghatam_default_config();
            const ind_ghatam_config_t *cfg = opt_config ? (const ind_ghatam_config_t *)opt_config : &def;
            return ghatam_init_internal(&r->inst.ghatam, sr, cfg);
        }
        case IND_INST_KANJIRA: {
            ind_kanjira_config_t def = ind_kanjira_default_config();
            const ind_kanjira_config_t *cfg = opt_config ? (const ind_kanjira_config_t *)opt_config : &def;
            return kanjira_init_internal(&r->inst.kanjira, sr, cfg);
        }
        case IND_INST_DHOLAK: {
            ind_dholak_config_t def = ind_dholak_default_config();
            const ind_dholak_config_t *cfg = opt_config ? (const ind_dholak_config_t *)opt_config : &def;
            return dholak_init_internal(&r->inst.dholak, sr, cfg);
        }
        default:
            return IND_ERR_OUT_OF_RANGE;
    }
}

static void inst_cleanup_internal(struct ind_tala_renderer *r) {
    switch (r->inst_kind) {
        case IND_INST_TABLA:     tabla_cleanup_internal(&r->inst.tabla); break;
        case IND_INST_MRIDANGAM: barrel_core_cleanup(&r->inst.mridangam.core); break;
        case IND_INST_PAKHAWAJ:  barrel_core_cleanup(&r->inst.pakhawaj.core); break;
        case IND_INST_GHATAM:    ghatam_cleanup_internal(&r->inst.ghatam); break;
        case IND_INST_KANJIRA:   kanjira_cleanup_internal(&r->inst.kanjira); break;
        case IND_INST_DHOLAK:    dholak_cleanup_internal(&r->inst.dholak); break;
        default: break;
    }
}

static ind_err_t inst_clone_internal(const struct ind_tala_renderer *src,
                                     struct ind_tala_renderer *dst) {
    dst->inst_kind = src->inst_kind;
    switch (src->inst_kind) {
        case IND_INST_TABLA:
            return tabla_clone_internal(&src->inst.tabla, &dst->inst.tabla);
        case IND_INST_MRIDANGAM:
            dst->inst.mridangam.config = src->inst.mridangam.config;
            return barrel_core_clone(&src->inst.mridangam.core, &dst->inst.mridangam.core);
        case IND_INST_PAKHAWAJ:
            dst->inst.pakhawaj.config = src->inst.pakhawaj.config;
            return barrel_core_clone(&src->inst.pakhawaj.core, &dst->inst.pakhawaj.core);
        case IND_INST_GHATAM:
            dst->inst.ghatam = src->inst.ghatam;
            dst->inst.ghatam.shell.modes = NULL;
            return modal_bank_clone_internal(&src->inst.ghatam.shell, &dst->inst.ghatam.shell);
        case IND_INST_KANJIRA: {
            ind_err_t err;
            dst->inst.kanjira = src->inst.kanjira;
            dst->inst.kanjira.membrane.modes = NULL;
            dst->inst.kanjira.jingles.modes = NULL;
            err = modal_bank_clone_internal(&src->inst.kanjira.membrane,
                                            &dst->inst.kanjira.membrane);
            if (err != IND_OK) { return err; }
            err = modal_bank_clone_internal(&src->inst.kanjira.jingles,
                                            &dst->inst.kanjira.jingles);
            if (err != IND_OK) {
                modal_bank_cleanup_internal(&dst->inst.kanjira.membrane);
                return err;
            }
            return IND_OK;
        }
        case IND_INST_DHOLAK: {
            ind_err_t err;
            dst->inst.dholak = src->inst.dholak;
            dst->inst.dholak.chaati.modes = NULL;
            dst->inst.dholak.dugga.modes = NULL;
            err = modal_bank_clone_internal(&src->inst.dholak.chaati, &dst->inst.dholak.chaati);
            if (err != IND_OK) { return err; }
            err = modal_bank_clone_internal(&src->inst.dholak.dugga, &dst->inst.dholak.dugga);
            if (err != IND_OK) {
                modal_bank_cleanup_internal(&dst->inst.dholak.chaati);
                return err;
            }
            return IND_OK;
        }
        default:
            return IND_ERR_INVALID_CONFIG;
    }
}

static int inst_equals_internal(const struct ind_tala_renderer *a,
                                const struct ind_tala_renderer *b) {
    if (a->inst_kind != b->inst_kind) {
        return 0;
    }
    switch (a->inst_kind) {
        case IND_INST_TABLA:     return tabla_equals_internal(&a->inst.tabla, &b->inst.tabla);
        case IND_INST_MRIDANGAM: return ind_mridangam_equals(&a->inst.mridangam, &b->inst.mridangam);
        case IND_INST_PAKHAWAJ:  return ind_pakhawaj_equals(&a->inst.pakhawaj, &b->inst.pakhawaj);
        case IND_INST_GHATAM:    return ind_ghatam_equals(&a->inst.ghatam, &b->inst.ghatam);
        case IND_INST_KANJIRA:   return ind_kanjira_equals(&a->inst.kanjira, &b->inst.kanjira);
        case IND_INST_DHOLAK:    return ind_dholak_equals(&a->inst.dholak, &b->inst.dholak);
        default:                 return 0;
    }
}

static void inst_reset_internal(struct ind_tala_renderer *r) {
    switch (r->inst_kind) {
        case IND_INST_TABLA:     tabla_reset_internal(&r->inst.tabla); break;
        case IND_INST_MRIDANGAM: barrel_core_reset(&r->inst.mridangam.core); break;
        case IND_INST_PAKHAWAJ:  barrel_core_reset(&r->inst.pakhawaj.core); break;
        case IND_INST_GHATAM:    (void)ind_ghatam_reset(&r->inst.ghatam); break;
        case IND_INST_KANJIRA:   (void)ind_kanjira_reset(&r->inst.kanjira); break;
        case IND_INST_DHOLAK:    (void)ind_dholak_reset(&r->inst.dholak); break;
        default: break;
    }
}

static double inst_max_pole_internal(const struct ind_tala_renderer *r) {
    switch (r->inst_kind) {
        case IND_INST_TABLA:     return ind_tabla_max_pole_radius(&r->inst.tabla);
        case IND_INST_MRIDANGAM: return barrel_core_max_pole(&r->inst.mridangam.core);
        case IND_INST_PAKHAWAJ:  return barrel_core_max_pole(&r->inst.pakhawaj.core);
        case IND_INST_GHATAM:    return ind_ghatam_max_pole_radius(&r->inst.ghatam);
        case IND_INST_KANJIRA:   return ind_kanjira_max_pole_radius(&r->inst.kanjira);
        case IND_INST_DHOLAK:    return ind_dholak_max_pole_radius(&r->inst.dholak);
        default:                 return 0.0;
    }
}

static ind_err_t inst_trigger_bol_internal(struct ind_tala_renderer *r, ind_bol_t bol,
                                           double velocity) {
    if (bol == IND_BOL_REST) {
        return IND_OK;
    }
    switch (r->inst_kind) {
        case IND_INST_TABLA:
            return tabla_trigger_internal(&r->inst.tabla, map_bol_tabla(bol), velocity);
        case IND_INST_MRIDANGAM:
            return mridangam_trigger_internal(&r->inst.mridangam, map_bol_mridangam(bol), velocity);
        case IND_INST_PAKHAWAJ:
            return pakhawaj_trigger_internal(&r->inst.pakhawaj, map_bol_pakhawaj(bol), velocity);
        case IND_INST_GHATAM:
            return ghatam_trigger_internal(&r->inst.ghatam, map_bol_ghatam(bol), velocity);
        case IND_INST_KANJIRA:
            return kanjira_trigger_internal(&r->inst.kanjira, map_bol_kanjira(bol), velocity);
        case IND_INST_DHOLAK:
            return dholak_trigger_internal(&r->inst.dholak, map_bol_dholak(bol), velocity);
        default:
            return IND_ERR_INVALID_CONFIG;
    }
}

static ind_err_t inst_process_sample_internal(struct ind_tala_renderer *r, double *out) {
    switch (r->inst_kind) {
        case IND_INST_TABLA:     return tabla_process_sample_internal(&r->inst.tabla, out);
        case IND_INST_MRIDANGAM: return barrel_core_process_sample(&r->inst.mridangam.core, 0.85, 0.90, out);
        case IND_INST_PAKHAWAJ:  return barrel_core_process_sample(&r->inst.pakhawaj.core, 0.84, 0.95, out);
        case IND_INST_GHATAM:    return ghatam_process_sample_internal(&r->inst.ghatam, out);
        case IND_INST_KANJIRA:   return kanjira_process_sample_internal(&r->inst.kanjira, out);
        case IND_INST_DHOLAK:    return dholak_process_sample_internal(&r->inst.dholak, out);
        default:                 return IND_ERR_INVALID_CONFIG;
    }
}

static ind_err_t compile_schedule_internal(double sr, double bpm,
                                           const struct ind_bol_sequence *seq,
                                           ind_scheduled_stroke_t **out_sched,
                                           size_t *out_len,
                                           size_t *out_cap,
                                           uint64_t *out_cycle_samples) {
    double samples_per_beat;
    double cycle_f;
    uint64_t cycle_samples;
    ind_scheduled_stroke_t *sched = NULL;
    size_t sched_len = 0u;
    size_t sched_cap = 0u;
    size_t i;

    *out_sched = NULL;
    *out_len = 0u;
    *out_cap = 0u;
    *out_cycle_samples = 0u;

    samples_per_beat = (sr * 60.0) / bpm;
    if (!ind_isfinite_d(samples_per_beat) || samples_per_beat <= 0.0) {
        return IND_ERR_NON_FINITE_OUTPUT;
    }
    cycle_f = ind_round_d(seq->total_beats * samples_per_beat);
    if (!ind_isfinite_d(cycle_f) || cycle_f < 0.0 || cycle_f > 9.0e18) {
        return IND_ERR_OUT_OF_RANGE;
    }
    cycle_samples = (uint64_t)cycle_f;

    if (seq->len > 0u) {
        size_t bytes = 0u;
        if (!checked_mul_size(seq->len, sizeof(*sched), &bytes)) {
            return IND_ERR_CHECKED_OVERFLOW;
        }
        sched = (ind_scheduled_stroke_t *)calloc(seq->len, sizeof(*sched));
        if (sched == NULL) {
            return IND_ERR_ALLOC;
        }
        sched_cap = seq->len;
        for (i = 0u; i < seq->len; ++i) {
            const ind_bol_event_t *ev = &seq->events[i];
            double offset_f;
            uint64_t sample_offset;
            if (ev->bol == IND_BOL_REST) {
                continue;
            }
            offset_f = ind_round_d(ev->beat_offset * samples_per_beat);
            if (!ind_isfinite_d(offset_f) || offset_f < 0.0 || offset_f > 9.0e18) {
                zero_and_free(&sched, bytes);
                return IND_ERR_NON_FINITE_OUTPUT;
            }
            sample_offset = (uint64_t)offset_f;
            if (cycle_samples > 0u && ev->beat_offset < seq->total_beats &&
                sample_offset >= cycle_samples) {
                sample_offset = cycle_samples - 1u;
            }
            sched[sched_len].sample_offset = sample_offset;
            sched[sched_len].bol = ev->bol;
            sched[sched_len].velocity = ev->velocity;
            sched_len += 1u;
        }
    }

    *out_sched = sched;
    *out_len = sched_len;
    *out_cap = sched_cap;
    *out_cycle_samples = cycle_samples;
    return IND_OK;
}

static void free_schedule(ind_scheduled_stroke_t **sched, size_t alloc_cap_len) {
    size_t bytes = 0u;
    if (sched == NULL || *sched == NULL) {
        return;
    }
    if (alloc_cap_len > 0u && checked_mul_size(alloc_cap_len, sizeof(**sched), &bytes)) {
        zero_and_free(sched, bytes);
    } else {
        free(*sched);
        *sched = NULL;
    }
}

ind_err_t ind_tala_renderer_create(double sample_rate_hz, double tempo_bpm,
                                   const char *bol_notation, size_t bol_len,
                                   int looping, ind_instrument_kind_t kind,
                                   const void *opt_config,
                                   ind_tala_renderer_t **out) {
    double sr = 0.0;
    double bpm = 0.0;
    struct ind_tala_renderer *r;
    ind_err_t err;

    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (bol_notation == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_sample_rate(sample_rate_hz, &sr);
    if (err != IND_OK) { return err; }
    err = ind_validate_tempo_bpm(tempo_bpm, &bpm);
    if (err != IND_OK) { return err; }

    r = (struct ind_tala_renderer *)calloc(1u, sizeof(*r));
    if (r == NULL) {
        return IND_ERR_ALLOC;
    }

    err = inst_create_internal(r, sr, kind, opt_config);
    if (err != IND_OK) {
        zero_and_free(&r, sizeof(*r));
        return err;
    }

    err = parse_bols_internal(bol_notation, bol_len, &r->sequence);
    if (err != IND_OK) {
        inst_cleanup_internal(r);
        zero_and_free(&r, sizeof(*r));
        return err;
    }

    err = compile_schedule_internal(sr, bpm, &r->sequence, &r->schedule, &r->schedule_len,
                                    &r->schedule_cap, &r->cycle_samples);
    if (err != IND_OK) {
        bol_sequence_cleanup_internal(&r->sequence);
        inst_cleanup_internal(r);
        zero_and_free(&r, sizeof(*r));
        return err;
    }

    r->sample_rate_hz = sr;
    r->tempo_bpm = bpm;
    r->looping = looping ? 1 : 0;
    r->sample_pos = 0u;
    r->event_cursor = 0u;
    *out = r;
    return IND_OK;
}

ind_err_t ind_tala_renderer_create_cstr(double sample_rate_hz, double tempo_bpm,
                                        const char *bol_notation, int looping,
                                        ind_instrument_kind_t kind,
                                        const void *opt_config,
                                        ind_tala_renderer_t **out) {
    size_t len = 0u;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = bounded_cstr_len(bol_notation, &len);
    if (err != IND_OK) {
        return err;
    }
    return ind_tala_renderer_create(sample_rate_hz, tempo_bpm, bol_notation, len,
                                    looping, kind, opt_config, out);
}

ind_err_t ind_tala_renderer_clone(const ind_tala_renderer_t *src,
                                  ind_tala_renderer_t **out) {
    struct ind_tala_renderer *copy;
    ind_err_t err;
    if (out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    copy = (struct ind_tala_renderer *)calloc(1u, sizeof(*copy));
    if (copy == NULL) {
        return IND_ERR_ALLOC;
    }
    copy->sample_rate_hz = src->sample_rate_hz;
    copy->tempo_bpm = src->tempo_bpm;
    copy->looping = src->looping;
    copy->cycle_samples = src->cycle_samples;
    copy->sample_pos = src->sample_pos;
    copy->event_cursor = src->event_cursor;

    err = inst_clone_internal(src, copy);
    if (err != IND_OK) {
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    err = bol_sequence_clone_internal(&src->sequence, &copy->sequence);
    if (err != IND_OK) {
        inst_cleanup_internal(copy);
        zero_and_free(&copy, sizeof(*copy));
        return err;
    }
    if (src->schedule_len > 0u) {
        size_t bytes = 0u;
        if (!checked_mul_size(src->schedule_len, sizeof(*copy->schedule), &bytes)) {
            bol_sequence_cleanup_internal(&copy->sequence);
            inst_cleanup_internal(copy);
            zero_and_free(&copy, sizeof(*copy));
            return IND_ERR_CHECKED_OVERFLOW;
        }
        copy->schedule = (ind_scheduled_stroke_t *)calloc(src->schedule_len,
                                                          sizeof(*copy->schedule));
        if (copy->schedule == NULL) {
            bol_sequence_cleanup_internal(&copy->sequence);
            inst_cleanup_internal(copy);
            zero_and_free(&copy, sizeof(*copy));
            return IND_ERR_ALLOC;
        }
        memcpy(copy->schedule, src->schedule, bytes);
        copy->schedule_len = src->schedule_len;
        copy->schedule_cap = src->schedule_len;
    }
    *out = copy;
    return IND_OK;
}

int ind_tala_renderer_equals(const ind_tala_renderer_t *a,
                             const ind_tala_renderer_t *b) {
    size_t i;
    if (a == NULL || b == NULL) {
        return a == b;
    }
    if (!d_bits_equal(a->sample_rate_hz, b->sample_rate_hz)
        || !d_bits_equal(a->tempo_bpm, b->tempo_bpm)
        || a->looping != b->looping
        || a->schedule_len != b->schedule_len
        || a->cycle_samples != b->cycle_samples
        || a->sample_pos != b->sample_pos
        || a->event_cursor != b->event_cursor
        || !bol_sequence_equals_internal(&a->sequence, &b->sequence)
        || !inst_equals_internal(a, b)) {
        return 0;
    }
    for (i = 0u; i < a->schedule_len; ++i) {
        if (a->schedule[i].sample_offset != b->schedule[i].sample_offset
            || a->schedule[i].bol != b->schedule[i].bol
            || !d_bits_equal(a->schedule[i].velocity, b->schedule[i].velocity)) {
            return 0;
        }
    }
    return 1;
}

void ind_tala_renderer_destroy(ind_tala_renderer_t **renderer) {
    struct ind_tala_renderer *r;
    if (renderer == NULL || *renderer == NULL) {
        return;
    }
    r = *renderer;
    free_schedule(&r->schedule, r->schedule_cap);
    r->schedule_len = 0u;
    r->schedule_cap = 0u;
    bol_sequence_cleanup_internal(&r->sequence);
    inst_cleanup_internal(r);
    zero_and_free(renderer, sizeof(**renderer));
}

ind_err_t ind_tala_renderer_load_bols(ind_tala_renderer_t *renderer,
                                      const char *bol_notation, size_t bol_len) {
    struct ind_bol_sequence next_seq;
    ind_scheduled_stroke_t *next_sched = NULL;
    size_t next_sched_len = 0u;
    size_t next_sched_cap = 0u;
    uint64_t next_cycle = 0u;
    ind_err_t err;

    if (renderer == NULL || bol_notation == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    memset(&next_seq, 0, sizeof(next_seq));
    err = parse_bols_internal(bol_notation, bol_len, &next_seq);
    if (err != IND_OK) {
        return err;
    }
    err = compile_schedule_internal(renderer->sample_rate_hz, renderer->tempo_bpm,
                                    &next_seq, &next_sched, &next_sched_len,
                                    &next_sched_cap, &next_cycle);
    if (err != IND_OK) {
        bol_sequence_cleanup_internal(&next_seq);
        return err;
    }

    free_schedule(&renderer->schedule, renderer->schedule_cap);
    bol_sequence_cleanup_internal(&renderer->sequence);

    renderer->sequence = next_seq;
    renderer->schedule = next_sched;
    renderer->schedule_len = next_sched_len;
    renderer->schedule_cap = next_sched_cap;
    renderer->cycle_samples = next_cycle;
    renderer->sample_pos = 0u;
    renderer->event_cursor = 0u;
    inst_reset_internal(renderer);
    return IND_OK;
}

ind_err_t ind_tala_renderer_load_bols_cstr(ind_tala_renderer_t *renderer,
                                           const char *bol_notation) {
    size_t len = 0u;
    ind_err_t err;
    if (renderer == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = bounded_cstr_len(bol_notation, &len);
    if (err != IND_OK) {
        return err;
    }
    return ind_tala_renderer_load_bols(renderer, bol_notation, len);
}

ind_err_t ind_tala_renderer_set_tempo_bpm(ind_tala_renderer_t *renderer,
                                          double tempo_bpm) {
    double bpm = 0.0;
    ind_scheduled_stroke_t *next_sched = NULL;
    size_t next_sched_len = 0u;
    size_t next_sched_cap = 0u;
    uint64_t next_cycle = 0u;
    ind_err_t err;

    if (renderer == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_tempo_bpm(tempo_bpm, &bpm);
    if (err != IND_OK) { return err; }
    err = compile_schedule_internal(renderer->sample_rate_hz, bpm, &renderer->sequence,
                                    &next_sched, &next_sched_len, &next_sched_cap,
                                    &next_cycle);
    if (err != IND_OK) { return err; }

    free_schedule(&renderer->schedule, renderer->schedule_cap);
    renderer->tempo_bpm = bpm;
    renderer->schedule = next_sched;
    renderer->schedule_len = next_sched_len;
    renderer->schedule_cap = next_sched_cap;
    renderer->cycle_samples = next_cycle;
    renderer->sample_pos = 0u;
    renderer->event_cursor = 0u;
    return IND_OK;
}

double ind_tala_renderer_tempo_bpm(const ind_tala_renderer_t *renderer) {
    return renderer == NULL ? 0.0 : renderer->tempo_bpm;
}

double ind_tala_renderer_sample_rate_hz(const ind_tala_renderer_t *renderer) {
    return renderer == NULL ? 0.0 : renderer->sample_rate_hz;
}

uint64_t ind_tala_renderer_cycle_samples(const ind_tala_renderer_t *renderer) {
    return renderer == NULL ? 0u : renderer->cycle_samples;
}

const ind_bol_sequence_t *ind_tala_renderer_sequence(const ind_tala_renderer_t *renderer) {
    return renderer == NULL ? NULL : &renderer->sequence;
}

double ind_tala_renderer_max_pole_radius(const ind_tala_renderer_t *renderer) {
    return renderer == NULL ? 0.0 : inst_max_pole_internal(renderer);
}

ind_err_t ind_tala_renderer_reset(ind_tala_renderer_t *renderer) {
    if (renderer == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    renderer->sample_pos = 0u;
    renderer->event_cursor = 0u;
    inst_reset_internal(renderer);
    return IND_OK;
}

static ind_err_t tala_renderer_process_sample_internal(struct ind_tala_renderer *r,
                                                       double *out) {
    double sample = 0.0;
    ind_err_t err;

    while (r->event_cursor < r->schedule_len) {
        ind_scheduled_stroke_t ev = r->schedule[r->event_cursor];
        if (ev.sample_offset <= r->sample_pos) {
            if (ev.sample_offset == r->sample_pos) {
                err = inst_trigger_bol_internal(r, ev.bol, ev.velocity);
                if (err != IND_OK) { return err; }
            }
            r->event_cursor += 1u;
        } else {
            break;
        }
    }

    err = inst_process_sample_internal(r, &sample);
    if (err != IND_OK) { return err; }

    if (r->sample_pos < UINT64_MAX) {
        r->sample_pos += 1u;
    }
    if (r->looping && r->cycle_samples > 0u && r->sample_pos >= r->cycle_samples) {
        r->sample_pos = 0u;
        r->event_cursor = 0u;
    }
    *out = sample;
    return IND_OK;
}

ind_err_t ind_tala_renderer_process_sample(ind_tala_renderer_t *renderer, double *out) {
    if (renderer == NULL || out == NULL) {
        return IND_ERR_NULL_POINTER;
    }
    return tala_renderer_process_sample_internal(renderer, out);
}

ind_err_t ind_tala_renderer_render_block(ind_tala_renderer_t *renderer,
                                         double *output, size_t num_samples) {
    size_t i;
    size_t out_bytes = 0u;
    ind_err_t err;
    if (renderer == NULL || (num_samples > 0u && output == NULL)) {
        return IND_ERR_NULL_POINTER;
    }
    err = ind_validate_block_len(num_samples);
    if (err != IND_OK) { return err; }
    if (num_samples == 0u) {
        return IND_OK;
    }
    if (!checked_mul_size(num_samples, sizeof(double), &out_bytes)) {
        return IND_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(renderer, sizeof(*renderer), output, out_bytes)) {
        return IND_ERR_INVALID_CONFIG;
    }
    for (i = 0u; i < num_samples; ++i) {
        err = tala_renderer_process_sample_internal(renderer, &output[i]);
        if (err != IND_OK) { return err; }
    }
    return IND_OK;
}

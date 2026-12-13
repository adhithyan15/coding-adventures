/*
 * indian_plucked_drone.c — IND02 Indian Plucked & Drone Instruments (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, sincos, exp, exp2,
 * ln, sqrt, floor, ceil, round) are implemented in pure IEEE-754 double
 * precision.
 */
#include "indian_plucked_drone.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define IPD_PI        3.14159265358979323846264338327950288
#define IPD_TWO_PI    6.28318530717958647692528676655900577
#define IPD_PIO2      1.57079632679489661923132169163975144
#define IPD_INV_PIO2  0.63661977236758134307553505349005745
#define IPD_LN2       0.69314718055994530941723212145817657

static int ipd_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int ipd_isfinite_f(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double ipd_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static float ipd_abs_f(float x) {
    return x < 0.0f ? -x : x;
}

static double ipd_min_d(double a, double b) {
    return a <= b ? a : b;
}

static double ipd_max_d(double a, double b) {
    return a >= b ? a : b;
}

static double ipd_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double ipd_flush_unchecked(double x) {
    if (!ipd_isfinite_d(x) || x == 0.0 || ipd_abs_d(x) < IPD_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

static double ipd_floor(double x) {
    double t;
    if (!ipd_isfinite_d(x)) {
        return x;
    }
    if (ipd_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x < t) ? (t - 1.0) : t;
}

static double ipd_ceil(double x) {
    double t;
    if (!ipd_isfinite_d(x)) {
        return x;
    }
    if (ipd_abs_d(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x > t) ? (t + 1.0) : t;
}

static double ipd_round(double x) {
    double ax;
    double fl;
    double frac;
    double r;
    if (!ipd_isfinite_d(x)) {
        return x;
    }
    ax = ipd_abs_d(x);
    if (ax >= 4503599627370496.0) {
        return x;
    }
    fl = ipd_floor(ax);
    frac = ax - fl;
    r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

static double ipd_sqrt(double x) {
    double scaled;
    double factor;
    double g;
    int i;
    if (x <= 0.0 || !ipd_isfinite_d(x)) {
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

static void ipd_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!ipd_isfinite_d(x) || ipd_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (ipd_abs_d(x) > 1e6) {
        int64_t turns = (int64_t)(x / IPD_TWO_PI);
        x -= (double)turns * IPD_TWO_PI;
    }

    q_raw = x * IPD_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > IPD_PIO2) {
        r -= IPD_PIO2;
        q += 1;
    } else if (r < -IPD_PIO2) {
        r += IPD_PIO2;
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

static double ipd_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    ipd_sincos(x, &s, &c);
    return s;
}

static double ipd_cos(double x) {
    double s = 0.0;
    double c = 1.0;
    ipd_sincos(x, &s, &c);
    return c;
}

static double ipd_pow2i(int k) {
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

static double ipd_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!ipd_isfinite_d(x)) {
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
        double v = (sum * ipd_pow2i(1023)) * 2.0;
        return ipd_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * ipd_pow2i(k);
}

static double ipd_exp2(double x) {
    int k;
    double r;
    double arg;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!ipd_isfinite_d(x)) {
        return x;
    }
    if (x == 0.0) {
        return 1.0;
    }
    if (x < -1075.0) {
        return 0.0;
    }
    if (x >= 1024.0) {
        return DBL_MAX;
    }
    k = (int)(x >= 0.0 ? ipd_floor(x + 0.5) : ipd_ceil(x - 0.5));
    r = x - (double)k;
    arg = r * IPD_LN2;
    for (i = 1; i <= 18; ++i) {
        term *= arg / (double)i;
        sum += term;
    }
    if (k >= 1024) {
        return DBL_MAX;
    }
    return sum * ipd_pow2i(k);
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

static int ptr_ranges_overlap(const void *a, size_t len_a,
                              const void *b, size_t len_b) {
    if (len_a == 0u || len_b == 0u) {
        return 0;
    }
    if (a == b) {
        return 1;
    }
#ifdef UINTPTR_MAX
    {
        uintptr_t pa = (uintptr_t)a;
        uintptr_t pb = (uintptr_t)b;
        if (pa < pb) {
            return (pb - pa) < (uintptr_t)len_a;
        }
        return (pa - pb) < (uintptr_t)len_b;
    }
#else
    return 0;
#endif
}

static ipd_error_t check_no_overlap(const void *a, const void *b, size_t byte_len) {
    return ptr_ranges_overlap(a, byte_len, b, byte_len) ? IPD_ERR_OVERLAP : IPD_OK;
}

/* ================================================================== */
/* Error & Validation Public Functions                                */
/* ================================================================== */

const char *ipd_error_str(ipd_error_t err) {
    switch (err) {
        case IPD_OK:                    return "ok";
        case IPD_ERR_NON_FINITE_INPUT:  return "non-finite input";
        case IPD_ERR_OUT_OF_RANGE:      return "parameter out of range";
        case IPD_ERR_ZERO_DIVISION:     return "division by zero";
        case IPD_ERR_LIMIT_EXCEEDED:    return "limit exceeded";
        case IPD_ERR_EMPTY_INPUT:       return "empty input";
        case IPD_ERR_LENGTH_MISMATCH:   return "length mismatch";
        case IPD_ERR_NON_FINITE_OUTPUT: return "non-finite output";
        case IPD_ERR_NULL_POINTER:      return "null pointer";
        case IPD_ERR_ALLOC:             return "allocation failed";
        case IPD_ERR_CHECKED_OVERFLOW:  return "checked arithmetic overflow";
        case IPD_ERR_OVERLAP:           return "overlapping buffers";
        default:                        return "unknown error";
    }
}

void ipd_splitmix64_init(ipd_splitmix64_t *rng, uint64_t seed) {
    if (rng == NULL) {
        return;
    }
    rng->state = seed;
}

uint64_t ipd_splitmix64_next_u64(ipd_splitmix64_t *rng) {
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

double ipd_splitmix64_next_unit(ipd_splitmix64_t *rng) {
    uint64_t u = ipd_splitmix64_next_u64(rng);
    return (double)(u >> 11u) / 9007199254740992.0;
}

double ipd_splitmix64_next_bipolar(ipd_splitmix64_t *rng) {
    return ipd_splitmix64_next_unit(rng) * 2.0 - 1.0;
}

ipd_error_t ipd_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!ipd_isfinite_d(x)) {
        return IPD_ERR_NON_FINITE_OUTPUT;
    }
    *out = ipd_flush_unchecked(x);
    return IPD_OK;
}

ipd_error_t ipd_validate_finite(double value) {
    return ipd_isfinite_d(value) ? IPD_OK : IPD_ERR_NON_FINITE_INPUT;
}

ipd_error_t ipd_validate_sample_rate(double sample_rate_hz) {
    if (!ipd_isfinite_d(sample_rate_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (sample_rate_hz == 0.0) {
        return IPD_ERR_ZERO_DIVISION;
    }
    if (sample_rate_hz < IPD_MIN_SAMPLE_RATE_HZ || sample_rate_hz > IPD_MAX_SAMPLE_RATE_HZ) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    return IPD_OK;
}

ipd_error_t ipd_validate_frequency(double freq_hz, double sample_rate_hz) {
    double nyquist_cap;
    if (!ipd_isfinite_d(freq_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (freq_hz == 0.0) {
        return IPD_ERR_ZERO_DIVISION;
    }
    nyquist_cap = ipd_min_d(sample_rate_hz * 0.45, IPD_MAX_STRING_FREQ_HZ);
    if (freq_hz < IPD_MIN_STRING_FREQ_HZ || freq_hz > nyquist_cap) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    return IPD_OK;
}

ipd_error_t ipd_validate_unit_interval(double value, double *out) {
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!ipd_isfinite_d(value)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (value < 0.0 || value > 1.0) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    *out = ipd_flush_unchecked(value);
    return IPD_OK;
}

ipd_error_t ipd_validate_range(double value, double min_val, double max_val, double *out) {
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!ipd_isfinite_d(value)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    *out = ipd_flush_unchecked(value);
    return IPD_OK;
}

ipd_error_t ipd_validate_positive_bounded(double value, double max_val, double *out) {
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!ipd_isfinite_d(value)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (value == 0.0) {
        return IPD_ERR_ZERO_DIVISION;
    }
    if (value < IPD_SUBNORMAL_THRESHOLD || value > max_val) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    *out = value;
    return IPD_OK;
}

ipd_error_t ipd_validate_bridge_admittance(double k, double *out) {
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!ipd_isfinite_d(k)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (ipd_abs_d(k) >= 1.0) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    *out = ipd_flush_unchecked(k);
    return IPD_OK;
}

ipd_error_t ipd_validate_meend_cents(double cents, double *out) {
    return ipd_validate_range(cents, 0.0, IPD_MAX_MEEND_CENTS, out);
}

ipd_error_t ipd_validate_block_len(size_t len) {
    if (len > IPD_MAX_BLOCK_SAMPLES) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    return IPD_OK;
}

ipd_error_t ipd_validate_taraf_count(size_t count) {
    if (count > IPD_MAX_TARAF_STRINGS) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    return IPD_OK;
}

ipd_error_t ipd_validate_string_count(size_t count) {
    if (count == 0u) {
        return IPD_ERR_EMPTY_INPUT;
    }
    if (count > IPD_MAX_STRINGS) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    return IPD_OK;
}

ipd_error_t ipd_validate_mode_count(size_t count) {
    if (count > IPD_MAX_MODES) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    return IPD_OK;
}

ipd_error_t ipd_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!ipd_isfinite_d(x)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (ipd_abs_d(x) > (double)FLT_MAX) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!ipd_isfinite_f(f)) {
        return IPD_ERR_NON_FINITE_OUTPUT;
    }
    if (f == 0.0f || ipd_abs_f(f) < FLT_MIN) {
        f = 0.0f;
    }
    *out = f;
    return IPD_OK;
}

/* ================================================================== */
/* 1. Passive Jawari Curved Bridge & Jiva Thread                      */
/* ================================================================== */

struct ipd_jawari {
    ipd_jawari_config_t config;
    double envelope;
    double lp_state;
    double ap_state;
    double prev_in;
};

ipd_jawari_config_t ipd_jawari_default_config(void) {
    ipd_jawari_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.curvature = 0.65;
    cfg.grazing_threshold = 0.15;
    cfg.jiva_thread = 0.0;
    cfg.brightness = 0.72;
    cfg.formant_sweep_depth = 0.55;
    return cfg;
}

ipd_jawari_config_t ipd_jawari_tanpura_config(void) {
    ipd_jawari_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.curvature = 0.85;
    cfg.grazing_threshold = 0.10;
    cfg.jiva_thread = 0.72;
    cfg.brightness = 0.78;
    cfg.formant_sweep_depth = 0.80;
    return cfg;
}

ipd_jawari_config_t ipd_jawari_sitar_config(void) {
    ipd_jawari_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.curvature = 0.75;
    cfg.grazing_threshold = 0.14;
    cfg.jiva_thread = 0.10;
    cfg.brightness = 0.80;
    cfg.formant_sweep_depth = 0.65;
    return cfg;
}

ipd_jawari_config_t ipd_jawari_sarod_config(void) {
    ipd_jawari_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.curvature = 0.30;
    cfg.grazing_threshold = 0.22;
    cfg.jiva_thread = 0.0;
    cfg.brightness = 0.45;
    cfg.formant_sweep_depth = 0.25;
    return cfg;
}

ipd_jawari_config_t ipd_jawari_veena_config(void) {
    ipd_jawari_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.curvature = 0.58;
    cfg.grazing_threshold = 0.16;
    cfg.jiva_thread = 0.18;
    cfg.brightness = 0.65;
    cfg.formant_sweep_depth = 0.50;
    return cfg;
}

ipd_error_t ipd_jawari_validate_config(const ipd_jawari_config_t *cfg,
                                       ipd_jawari_config_t *out) {
    ipd_jawari_config_t clean;
    ipd_error_t err;
    if (cfg == NULL || out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));

    if (!ipd_isfinite_d(cfg->grazing_threshold)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    if (cfg->grazing_threshold == 0.0) {
        return IPD_ERR_ZERO_DIVISION;
    }
    err = ipd_validate_range(cfg->grazing_threshold, 1.0e-6, 1.0, &clean.grazing_threshold);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->curvature, &clean.curvature);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->jiva_thread, &clean.jiva_thread);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->brightness, &clean.brightness);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->formant_sweep_depth, &clean.formant_sweep_depth);
    if (err != IPD_OK) {
        return err;
    }
    *out = clean;
    return IPD_OK;
}

static void jawari_init_from_validated(ipd_jawari_t *b, const ipd_jawari_config_t *clean) {
    memset(b, 0, sizeof(*b));
    b->config = *clean;
    b->envelope = 0.0;
    b->lp_state = 0.0;
    b->ap_state = 0.0;
    b->prev_in = 0.0;
}

static void jawari_reset_internal(ipd_jawari_t *b) {
    b->envelope = 0.0;
    b->lp_state = 0.0;
    b->ap_state = 0.0;
    b->prev_in = 0.0;
}

static double jawari_effective_reflection_gain_internal(const ipd_jawari_t *b, double incoming) {
    double x = ipd_flush_unchecked(incoming);
    double mag = ipd_abs_d(x);
    double contact = mag / (b->config.grazing_threshold + mag);
    double asym_gain = (x < 0.0)
        ? (1.0 - b->config.curvature * 0.42 * contact)
        : (1.0 - b->config.curvature * 0.10 * contact);
    double dist = ipd_abs_d(x + b->config.grazing_threshold)
                  / (b->config.grazing_threshold + 1.0e-6);
    double buzz_gate = ipd_exp(-dist * dist * 6.0);
    double jiva_atten = 1.0 - 0.08 * b->config.jiva_thread * buzz_gate;
    return ipd_clamp_d(asym_gain * jiva_atten, 0.0, 1.0);
}

static void jawari_reflect_internal(ipd_jawari_t *b, double incoming,
                                    double *refl_out, double *bridge_out) {
    double x = ipd_clamp_d(ipd_flush_unchecked(incoming), -4.0, 4.0);
    double r;
    double grazed;
    double lp_pole;
    double damped;
    double env_norm;
    double theta;
    double sin_t = 0.0;
    double cos_t = 1.0;
    double ap_out;
    double b_out;

    b->envelope = ipd_flush_unchecked(0.996 * b->envelope + 0.004 * ipd_abs_d(x));
    r = jawari_effective_reflection_gain_internal(b, x);
    grazed = r * x;

    lp_pole = 0.04 + 0.56 * (1.0 - b->config.brightness);
    damped = (1.0 - lp_pole) * grazed + lp_pole * b->lp_state;
    b->lp_state = ipd_flush_unchecked(damped);

    env_norm = b->envelope / (0.20 + b->envelope);
    theta = 0.05 + b->config.formant_sweep_depth * 0.22 * env_norm;
    ipd_sincos(theta, &sin_t, &cos_t);
    ap_out = sin_t * damped + cos_t * b->ap_state;
    b->ap_state = ipd_flush_unchecked(cos_t * damped - sin_t * b->ap_state);

    if (b->config.jiva_thread > 0.0 && b->envelope > 1.0e-5) {
        double dist = ipd_abs_d(x + b->config.grazing_threshold)
                      / (b->config.grazing_threshold + 1.0e-6);
        double buzz_gate = ipd_exp(-dist * dist * 6.0);
        double slope = ipd_clamp_d(x - b->prev_in, -0.8, 0.8);
        double micro_impulse = 0.24 * b->config.jiva_thread * buzz_gate * slope
                               * (b->envelope / (0.08 + b->envelope));
        b_out = ap_out * (1.0 - 0.12 * b->config.jiva_thread * buzz_gate) + micro_impulse;
    } else {
        b_out = ap_out;
    }

    b->prev_in = x;
    *refl_out = ipd_flush_unchecked(ap_out);
    *bridge_out = ipd_flush_unchecked(b_out);
}

static double jawari_nominal_group_delay_internal(const ipd_jawari_t *b) {
    double lp_pole = 0.04 + 0.56 * (1.0 - b->config.brightness);
    double lp_delay = lp_pole / (1.0 - lp_pole);
    double env_norm = b->envelope / (0.20 + b->envelope);
    double theta = 0.05 + b->config.formant_sweep_depth * 0.22 * env_norm;
    double sin_t = ipd_sin(theta);
    double ap_delay = (1.0 - sin_t) / (1.0 + sin_t);
    return lp_delay + ap_delay;
}

ipd_error_t ipd_jawari_create(const ipd_jawari_config_t *cfg, ipd_jawari_t **out) {
    ipd_jawari_config_t clean;
    ipd_error_t err;
    ipd_jawari_t *b;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = ipd_jawari_validate_config(cfg, &clean);
    if (err != IPD_OK) {
        return err;
    }
    b = (ipd_jawari_t *)calloc(1u, sizeof(ipd_jawari_t));
    if (b == NULL) {
        return IPD_ERR_ALLOC;
    }
    jawari_init_from_validated(b, &clean);
    *out = b;
    return IPD_OK;
}

ipd_error_t ipd_jawari_clone(const ipd_jawari_t *src, ipd_jawari_t **out) {
    ipd_jawari_t *b;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    b = (ipd_jawari_t *)calloc(1u, sizeof(ipd_jawari_t));
    if (b == NULL) {
        return IPD_ERR_ALLOC;
    }
    *b = *src;
    *out = b;
    return IPD_OK;
}

int ipd_jawari_equals(const ipd_jawari_t *a, const ipd_jawari_t *b) {
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->config.curvature == b->config.curvature &&
           a->config.grazing_threshold == b->config.grazing_threshold &&
           a->config.jiva_thread == b->config.jiva_thread &&
           a->config.brightness == b->config.brightness &&
           a->config.formant_sweep_depth == b->config.formant_sweep_depth &&
           a->envelope == b->envelope &&
           a->lp_state == b->lp_state &&
           a->ap_state == b->ap_state &&
           a->prev_in == b->prev_in;
}

void ipd_jawari_destroy(ipd_jawari_t **bridge) {
    if (bridge == NULL || *bridge == NULL) {
        return;
    }
    secure_zero_bytes(*bridge, sizeof(ipd_jawari_t));
    free(*bridge);
    *bridge = NULL;
}

ipd_error_t ipd_jawari_get_config(const ipd_jawari_t *bridge, ipd_jawari_config_t *out) {
    if (bridge == NULL || out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    *out = bridge->config;
    return IPD_OK;
}

ipd_error_t ipd_jawari_set_config(ipd_jawari_t *bridge, const ipd_jawari_config_t *cfg) {
    ipd_jawari_config_t clean;
    ipd_error_t err;
    if (bridge == NULL || cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_jawari_validate_config(cfg, &clean);
    if (err != IPD_OK) {
        return err;
    }
    bridge->config = clean;
    return IPD_OK;
}

ipd_error_t ipd_jawari_reset(ipd_jawari_t *bridge) {
    if (bridge == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    jawari_reset_internal(bridge);
    return IPD_OK;
}

double ipd_jawari_effective_reflection_gain(const ipd_jawari_t *bridge, double incoming) {
    if (bridge == NULL) {
        return 0.0;
    }
    return jawari_effective_reflection_gain_internal(bridge, incoming);
}

ipd_error_t ipd_jawari_reflect(ipd_jawari_t *bridge, double incoming,
                               double *reflected_out, double *bridge_out) {
    double r = 0.0;
    double b = 0.0;
    if (bridge == NULL || reflected_out == NULL || bridge_out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (ptr_ranges_overlap(reflected_out, sizeof(double), bridge_out, sizeof(double)) ||
        ptr_ranges_overlap(bridge, sizeof(*bridge), reflected_out, sizeof(double)) ||
        ptr_ranges_overlap(bridge, sizeof(*bridge), bridge_out, sizeof(double))) {
        return IPD_ERR_OVERLAP;
    }
    jawari_reflect_internal(bridge, incoming, &r, &b);
    *reflected_out = r;
    *bridge_out = b;
    return IPD_OK;
}

double ipd_jawari_envelope(const ipd_jawari_t *bridge) {
    return bridge != NULL ? bridge->envelope : 0.0;
}

double ipd_jawari_nominal_group_delay_samples(const ipd_jawari_t *bridge) {
    return bridge != NULL ? jawari_nominal_group_delay_internal(bridge) : 0.0;
}

/* ================================================================== */
/* 2. Continuous Fractional-Delay Plucked Waveguide                   */
/* ================================================================== */

struct ipd_plucked_string {
    double sample_rate_hz;
    double *delay_line;
    size_t delay_len;
    size_t write_idx;
    double base_freq_hz;
    double current_freq_hz;
    double target_freq_hz;
    double freq_smooth_coeff;
    double target_bend_cents;
    double current_bend_cents;
    double bend_smooth_coeff;
    double decay;
    double damping;
    double pluck_pos;
    double lp_state;
    double dc_x1;
    double dc_y1;
    int has_jawari;
    ipd_jawari_t jawari;
    ipd_splitmix64_t rng;
};

ipd_string_params_t ipd_string_params_melody(double freq_hz) {
    ipd_string_params_t p;
    memset(&p, 0, sizeof(p));
    p.freq_hz = freq_hz;
    p.decay = 0.9965;
    p.damping = 0.25;
    p.pluck_pos = 0.14;
    p.bend_smoothing_seconds = 0.012;
    p.has_jawari = 1;
    p.jawari = ipd_jawari_sitar_config();
    return p;
}

static ipd_error_t validate_string_params(double sample_rate_hz,
                                          const ipd_string_params_t *params,
                                          ipd_string_params_t *clean_out) {
    ipd_string_params_t clean;
    ipd_error_t err;
    if (params == NULL || clean_out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(&clean, 0, sizeof(clean));

    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_frequency(params->freq_hz, sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    clean.freq_hz = params->freq_hz;
    err = ipd_validate_range(params->decay, 0.5, 0.9999, &clean.decay);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(params->damping, 0.0, 0.98, &clean.damping);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(params->pluck_pos, 0.02, 0.5, &clean.pluck_pos);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(params->bend_smoothing_seconds, 0.0, IPD_MAX_CONTROL_SECONDS,
                             &clean.bend_smoothing_seconds);
    if (err != IPD_OK) {
        return err;
    }
    clean.has_jawari = params->has_jawari ? 1 : 0;
    if (clean.has_jawari) {
        err = ipd_jawari_validate_config(&params->jawari, &clean.jawari);
        if (err != IPD_OK) {
            return err;
        }
    }
    *clean_out = clean;
    return IPD_OK;
}

static double smoothing_coeff(double sample_rate_hz, double time_seconds) {
    double samples;
    if (time_seconds <= 0.0) {
        return 0.0;
    }
    samples = time_seconds * sample_rate_hz;
    if (samples <= 1.0) {
        return 0.0;
    }
    return ipd_flush_unchecked(ipd_exp(-1.0 / samples));
}

static ipd_error_t plucked_string_init(ipd_plucked_string_t *s,
                                       double sample_rate_hz,
                                       const ipd_string_params_t *params,
                                       uint64_t seed) {
    ipd_string_params_t clean;
    ipd_error_t err;
    size_t max_delay;
    double *buf;
    double coeff;

    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(s, 0, sizeof(*s));

    err = validate_string_params(sample_rate_hz, params, &clean);
    if (err != IPD_OK) {
        return err;
    }
    max_delay = (size_t)ipd_ceil(sample_rate_hz / IPD_MIN_STRING_FREQ_HZ) + 8u;
    if (max_delay > IPD_MAX_DELAY_SAMPLES) {
        max_delay = IPD_MAX_DELAY_SAMPLES;
    }
    buf = alloc_doubles(max_delay);
    if (buf == NULL) {
        return IPD_ERR_ALLOC;
    }

    coeff = smoothing_coeff(sample_rate_hz, clean.bend_smoothing_seconds);
    s->sample_rate_hz = sample_rate_hz;
    s->delay_line = buf;
    s->delay_len = max_delay;
    s->write_idx = 0u;
    s->base_freq_hz = clean.freq_hz;
    s->current_freq_hz = clean.freq_hz;
    s->target_freq_hz = clean.freq_hz;
    s->freq_smooth_coeff = coeff;
    s->target_bend_cents = 0.0;
    s->current_bend_cents = 0.0;
    s->bend_smooth_coeff = coeff;
    s->decay = clean.decay;
    s->damping = clean.damping;
    s->pluck_pos = clean.pluck_pos;
    s->lp_state = 0.0;
    s->dc_x1 = 0.0;
    s->dc_y1 = 0.0;
    s->has_jawari = clean.has_jawari;
    if (clean.has_jawari) {
        jawari_init_from_validated(&s->jawari, &clean.jawari);
    }
    ipd_splitmix64_init(&s->rng, seed);
    return IPD_OK;
}

static void plucked_string_deinit(ipd_plucked_string_t *s) {
    if (s == NULL) {
        return;
    }
    zero_and_free_doubles(&s->delay_line, s->delay_len);
    secure_zero_bytes(s, sizeof(*s));
}

static ipd_error_t plucked_string_copy_into(const ipd_plucked_string_t *src,
                                            ipd_plucked_string_t *dst) {
    size_t bytes = 0u;
    double *buf;
    if (src == NULL || dst == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(dst, 0, sizeof(*dst));
    buf = alloc_doubles(src->delay_len);
    if (buf == NULL) {
        return IPD_ERR_ALLOC;
    }
    if (!checked_mul_size(src->delay_len, sizeof(double), &bytes)) {
        zero_and_free_doubles(&buf, src->delay_len);
        return IPD_ERR_CHECKED_OVERFLOW;
    }
    memcpy(buf, src->delay_line, bytes);
    *dst = *src;
    dst->delay_line = buf;
    return IPD_OK;
}

static double plucked_string_effective_freq_internal(const ipd_plucked_string_t *s) {
    double raw = s->current_freq_hz * ipd_exp2(s->current_bend_cents / 1200.0);
    return ipd_clamp_d(raw, IPD_MIN_STRING_FREQ_HZ, s->sample_rate_hz * 0.45);
}

static double plucked_string_current_delay_internal(const ipd_plucked_string_t *s) {
    double max_usable = (double)(s->delay_len >= 3u ? s->delay_len - 3u : 0u);
    double raw_delay = s->sample_rate_hz / plucked_string_effective_freq_internal(s);
    double lp_group_delay = s->damping / ipd_max_d(1.0 - s->damping, 0.02);
    double jawari_group_delay = s->has_jawari
        ? jawari_nominal_group_delay_internal(&s->jawari)
        : 0.0;
    double total_filter_delay = ipd_min_d(lp_group_delay + jawari_group_delay, raw_delay * 0.35);
    return ipd_clamp_d(raw_delay - total_filter_delay, 2.0, max_usable);
}

static ipd_error_t plucked_string_pluck_internal(ipd_plucked_string_t *s,
                                                 double velocity,
                                                 int has_pluck_pos,
                                                 double pluck_pos_override,
                                                 int has_brightness,
                                                 double brightness_override) {
    double vel = 0.0;
    double pos = s->pluck_pos;
    double bright = 0.78;
    ipd_error_t err;
    size_t len;
    double d_cur;
    size_t period;
    double comb_f;
    size_t comb_delay;
    double lp_alpha;
    double lp = 0.0;
    double prev_noise = 0.0;
    size_t i;

    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    if (has_pluck_pos) {
        err = ipd_validate_range(pluck_pos_override, 0.02, 0.5, &pos);
        if (err != IPD_OK) {
            return err;
        }
    }
    if (has_brightness) {
        err = ipd_validate_unit_interval(brightness_override, &bright);
        if (err != IPD_OK) {
            return err;
        }
    }
    if (vel == 0.0) {
        return IPD_OK;
    }

    len = s->delay_len;
    d_cur = ipd_round(plucked_string_current_delay_internal(s));
    period = (size_t)d_cur;
    if (period < 4u) {
        period = 4u;
    }
    if (period > len - 2u) {
        period = len - 2u;
    }
    comb_f = ipd_round((double)period * pos);
    if (comb_f < 1.0) {
        comb_delay = 1u;
    } else if (comb_f > (double)(period - 1u)) {
        comb_delay = period - 1u;
    } else {
        comb_delay = (size_t)comb_f;
    }

    lp_alpha = 0.08 + 0.75 * (1.0 - bright);
    for (i = 0u; i < period; ++i) {
        double n = ipd_splitmix64_next_bipolar(&s->rng);
        double win;
        double raw;
        size_t idx;
        double existing;
        double comb_sub = 0.0;
        double combined;
        double bounded;

        lp = (1.0 - lp_alpha) * n + lp_alpha * lp;
        win = ipd_sin(IPD_PI * ((double)i + 0.5) / (double)period);
        raw = vel * (0.75 * lp + 0.25 * (lp - prev_noise)) * (0.35 + 0.65 * win);
        prev_noise = lp;

        idx = (s->write_idx + len - period + i) % len;
        existing = s->delay_line[idx];
        if (i >= comb_delay) {
            size_t ci = (s->write_idx + len - period + i - comb_delay) % len;
            comb_sub = 0.45 * s->delay_line[ci];
        }
        combined = existing + raw - comb_sub;
        bounded = combined / (1.0 + 0.25 * ipd_abs_d(combined));
        s->delay_line[idx] = ipd_flush_unchecked(ipd_clamp_d(bounded, -1.0, 1.0));
    }
    return IPD_OK;
}

static void plucked_string_inject_transient_internal(ipd_plucked_string_t *s, double impulse) {
    double x = ipd_clamp_d(ipd_flush_unchecked(impulse), -1.0, 1.0);
    size_t len;
    size_t idx;
    double combined;
    if (x == 0.0) {
        return;
    }
    len = s->delay_len;
    idx = (s->write_idx + len - 1u) % len;
    combined = ipd_clamp_d(s->delay_line[idx] + x, -1.0, 1.0);
    s->delay_line[idx] = ipd_flush_unchecked(combined);
}

static void plucked_string_reset_internal(ipd_plucked_string_t *s) {
    size_t i;
    for (i = 0u; i < s->delay_len; ++i) {
        s->delay_line[i] = 0.0;
    }
    s->write_idx = 0u;
    s->lp_state = 0.0;
    s->dc_x1 = 0.0;
    s->dc_y1 = 0.0;
    s->current_freq_hz = s->target_freq_hz;
    s->current_bend_cents = s->target_bend_cents;
    if (s->has_jawari) {
        jawari_reset_internal(&s->jawari);
    }
}

static double plucked_string_energy_internal(const ipd_plucked_string_t *s) {
    double sum = 0.0;
    size_t i;
    for (i = 0u; i < s->delay_len; ++i) {
        double v = s->delay_line[i];
        sum += v * v;
    }
    return ipd_flush_unchecked(sum);
}

static void plucked_string_tick_internal(ipd_plucked_string_t *s,
                                         double external_input,
                                         double *bridge_out,
                                         double *audio_out) {
    size_t len;
    double delay;
    size_t int_delay;
    double frac;
    size_t idx0;
    size_t idx1;
    double delayed;
    double lp;
    double loop_wave;
    double reflected;
    double bridge_tap;
    double ext;
    double next_write;
    double dc_out;

    if (s->bend_smooth_coeff > 0.0) {
        s->current_bend_cents = ipd_flush_unchecked(
            s->target_bend_cents
            + s->bend_smooth_coeff * (s->current_bend_cents - s->target_bend_cents));
    }
    if (s->freq_smooth_coeff > 0.0) {
        s->current_freq_hz = ipd_flush_unchecked(
            s->target_freq_hz
            + s->freq_smooth_coeff * (s->current_freq_hz - s->target_freq_hz));
    }

    len = s->delay_len;
    delay = plucked_string_current_delay_internal(s);
    int_delay = (size_t)ipd_floor(delay);
    frac = delay - (double)int_delay;

    idx0 = (s->write_idx + len - int_delay) % len;
    idx1 = (idx0 + len - 1u) % len;
    delayed = (1.0 - frac) * s->delay_line[idx0] + frac * s->delay_line[idx1];

    lp = (1.0 - s->damping) * delayed + s->damping * s->lp_state;
    s->lp_state = ipd_flush_unchecked(lp);
    loop_wave = ipd_flush_unchecked(lp * s->decay);

    if (s->has_jawari) {
        jawari_reflect_internal(&s->jawari, loop_wave, &reflected, &bridge_tap);
    } else {
        reflected = loop_wave;
        bridge_tap = loop_wave;
    }

    ext = ipd_clamp_d(ipd_flush_unchecked(external_input), -1.0, 1.0);
    next_write = ipd_flush_unchecked(ipd_clamp_d(reflected + ext, -2.0, 2.0));
    s->delay_line[s->write_idx] = next_write;
    s->write_idx = (s->write_idx + 1u) % len;

    dc_out = bridge_tap - s->dc_x1 + 0.995 * s->dc_y1;
    s->dc_x1 = bridge_tap;
    s->dc_y1 = ipd_flush_unchecked(dc_out);

    *bridge_out = ipd_flush_unchecked(bridge_tap);
    *audio_out = ipd_flush_unchecked(s->dc_y1);
}

static double plucked_string_process_internal(ipd_plucked_string_t *s) {
    double b = 0.0;
    double a = 0.0;
    plucked_string_tick_internal(s, 0.0, &b, &a);
    return a;
}

ipd_error_t ipd_plucked_string_create(double sample_rate_hz,
                                      const ipd_string_params_t *params,
                                      uint64_t seed,
                                      ipd_plucked_string_t **out) {
    ipd_plucked_string_t *s;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (params == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    s = (ipd_plucked_string_t *)calloc(1u, sizeof(ipd_plucked_string_t));
    if (s == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = plucked_string_init(s, sample_rate_hz, params, seed);
    if (err != IPD_OK) {
        free(s);
        return err;
    }
    *out = s;
    return IPD_OK;
}

ipd_error_t ipd_plucked_string_clone(const ipd_plucked_string_t *src,
                                     ipd_plucked_string_t **out) {
    ipd_plucked_string_t *s;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    s = (ipd_plucked_string_t *)calloc(1u, sizeof(ipd_plucked_string_t));
    if (s == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = plucked_string_copy_into(src, s);
    if (err != IPD_OK) {
        free(s);
        return err;
    }
    *out = s;
    return IPD_OK;
}

void ipd_plucked_string_destroy(ipd_plucked_string_t **s) {
    if (s == NULL || *s == NULL) {
        return;
    }
    plucked_string_deinit(*s);
    free(*s);
    *s = NULL;
}

double ipd_plucked_string_sample_rate_hz(const ipd_plucked_string_t *s) {
    return s != NULL ? s->sample_rate_hz : 0.0;
}

double ipd_plucked_string_base_freq_hz(const ipd_plucked_string_t *s) {
    return s != NULL ? s->base_freq_hz : 0.0;
}

double ipd_plucked_string_effective_freq_hz(const ipd_plucked_string_t *s) {
    return s != NULL ? plucked_string_effective_freq_internal(s) : 0.0;
}

double ipd_plucked_string_current_delay_samples(const ipd_plucked_string_t *s) {
    return s != NULL ? plucked_string_current_delay_internal(s) : 0.0;
}

double ipd_plucked_string_current_bend_cents(const ipd_plucked_string_t *s) {
    return s != NULL ? s->current_bend_cents : 0.0;
}

ipd_error_t ipd_plucked_string_set_pitch_bend_cents_bounded(ipd_plucked_string_t *s,
                                                            double cents,
                                                            double min_cents,
                                                            double max_cents) {
    double c = 0.0;
    ipd_error_t err;
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_range(cents, min_cents, max_cents, &c);
    if (err != IPD_OK) {
        return err;
    }
    s->target_bend_cents = c;
    if (s->bend_smooth_coeff == 0.0) {
        s->current_bend_cents = c;
    }
    return IPD_OK;
}

ipd_error_t ipd_plucked_string_set_pitch_bend_immediate_bounded(ipd_plucked_string_t *s,
                                                                double cents,
                                                                double min_cents,
                                                                double max_cents) {
    double c = 0.0;
    ipd_error_t err;
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_range(cents, min_cents, max_cents, &c);
    if (err != IPD_OK) {
        return err;
    }
    s->target_bend_cents = c;
    s->current_bend_cents = c;
    return IPD_OK;
}

ipd_error_t ipd_plucked_string_set_target_frequency(ipd_plucked_string_t *s,
                                                    double freq_hz,
                                                    double glide_seconds) {
    double glide = 0.0;
    ipd_error_t err;
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_frequency(freq_hz, s->sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(glide_seconds, 0.0, IPD_MAX_CONTROL_SECONDS, &glide);
    if (err != IPD_OK) {
        return err;
    }
    s->base_freq_hz = freq_hz;
    s->target_freq_hz = freq_hz;
    s->freq_smooth_coeff = smoothing_coeff(s->sample_rate_hz, glide);
    if (s->freq_smooth_coeff == 0.0) {
        s->current_freq_hz = freq_hz;
    }
    return IPD_OK;
}

ipd_error_t ipd_plucked_string_set_decay_and_damping(ipd_plucked_string_t *s,
                                                     double decay,
                                                     double damping) {
    double dec = 0.0;
    double damp = 0.0;
    ipd_error_t err;
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_range(decay, 0.5, 0.9999, &dec);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(damping, 0.0, 0.98, &damp);
    if (err != IPD_OK) {
        return err;
    }
    s->decay = dec;
    s->damping = damp;
    return IPD_OK;
}

ipd_jawari_t *ipd_plucked_string_jawari_mut(ipd_plucked_string_t *s) {
    if (s == NULL || !s->has_jawari) {
        return NULL;
    }
    return &s->jawari;
}

const ipd_jawari_t *ipd_plucked_string_jawari(const ipd_plucked_string_t *s) {
    if (s == NULL || !s->has_jawari) {
        return NULL;
    }
    return &s->jawari;
}

ipd_error_t ipd_plucked_string_pluck(ipd_plucked_string_t *s,
                                     double velocity,
                                     int has_pluck_pos,
                                     double pluck_pos_override,
                                     int has_brightness,
                                     double brightness_override) {
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    return plucked_string_pluck_internal(s, velocity, has_pluck_pos, pluck_pos_override,
                                         has_brightness, brightness_override);
}

ipd_error_t ipd_plucked_string_inject_transient(ipd_plucked_string_t *s, double impulse) {
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    plucked_string_inject_transient_internal(s, impulse);
    return IPD_OK;
}

ipd_error_t ipd_plucked_string_reset(ipd_plucked_string_t *s) {
    if (s == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    plucked_string_reset_internal(s);
    return IPD_OK;
}

double ipd_plucked_string_energy(const ipd_plucked_string_t *s) {
    return s != NULL ? plucked_string_energy_internal(s) : 0.0;
}

ipd_error_t ipd_plucked_string_tick_with_excitation(ipd_plucked_string_t *s,
                                                    double external_input,
                                                    double *bridge_out,
                                                    double *audio_out) {
    double b = 0.0;
    double a = 0.0;
    if (s == NULL || bridge_out == NULL || audio_out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (ptr_ranges_overlap(bridge_out, sizeof(double), audio_out, sizeof(double)) ||
        ptr_ranges_overlap(s, sizeof(*s), bridge_out, sizeof(double)) ||
        ptr_ranges_overlap(s, sizeof(*s), audio_out, sizeof(double))) {
        return IPD_ERR_OVERLAP;
    }
    plucked_string_tick_internal(s, external_input, &b, &a);
    *bridge_out = b;
    *audio_out = a;
    return IPD_OK;
}

double ipd_plucked_string_process_sample(ipd_plucked_string_t *s) {
    return s != NULL ? plucked_string_process_internal(s) : 0.0;
}

ipd_error_t ipd_plucked_string_render_block(ipd_plucked_string_t *s,
                                            double *output,
                                            size_t len) {
    size_t i;
    ipd_error_t err;
    if (s == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = plucked_string_process_internal(s);
    }
    return IPD_OK;
}

/* ================================================================== */
/* 3. Sympathetic Taraf String Bank                                   */
/* ================================================================== */

struct ipd_taraf_bank {
    ipd_plucked_string_t *strings;
    size_t count;
    double bridge_admittance;
    double output_gain;
    double norm_scale;
    double energies[IPD_MAX_TARAF_STRINGS];
};

ipd_taraf_config_t ipd_taraf_default_config(void) {
    ipd_taraf_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.frequencies_hz = NULL;
    cfg.num_frequencies = 0u;
    cfg.bridge_admittance = 0.08;
    cfg.decay = 0.9988;
    cfg.damping = 0.24;
    cfg.output_gain = 0.40;
    return cfg;
}

static ipd_error_t fill_taraf_ratios(double sa_hz,
                                     const double *ratios,
                                     size_t count,
                                     double *freq_buf,
                                     size_t freq_cap,
                                     double admittance,
                                     double decay,
                                     double damping,
                                     double output_gain,
                                     ipd_taraf_config_t *out) {
    size_t i;
    size_t buf_bytes = 0u;
    if (freq_buf == NULL || out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (freq_cap < count) {
        return IPD_ERR_LENGTH_MISMATCH;
    }
    if (!checked_mul_size(count, sizeof(double), &buf_bytes)) {
        return IPD_ERR_CHECKED_OVERFLOW;
    }
    if (ptr_ranges_overlap(freq_buf, buf_bytes, out, sizeof(*out))) {
        return IPD_ERR_OVERLAP;
    }
    if (!ipd_isfinite_d(sa_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    for (i = 0u; i < count; ++i) {
        freq_buf[i] = sa_hz * ratios[i];
    }
    memset(out, 0, sizeof(*out));
    out->frequencies_hz = freq_buf;
    out->num_frequencies = count;
    out->bridge_admittance = admittance;
    out->decay = decay;
    out->damping = damping;
    out->output_gain = output_gain;
    return IPD_OK;
}

ipd_error_t ipd_taraf_sitar_yaman_11_config(double sa_hz,
                                            double *freq_buf,
                                            size_t freq_cap,
                                            ipd_taraf_config_t *out) {
    static const double RATIOS[11] = {
        15.0 / 16.0, 1.0, 9.0 / 8.0, 5.0 / 4.0, 45.0 / 32.0,
        3.0 / 2.0, 5.0 / 3.0, 15.0 / 8.0, 2.0, 9.0 / 4.0, 5.0 / 2.0
    };
    return fill_taraf_ratios(sa_hz, RATIOS, 11u, freq_buf, freq_cap,
                             0.08, 0.9988, 0.24, 0.40, out);
}

ipd_error_t ipd_taraf_sitar_bhairav_13_config(double sa_hz,
                                              double *freq_buf,
                                              size_t freq_cap,
                                              ipd_taraf_config_t *out) {
    static const double RATIOS[13] = {
        5.0 / 6.0, 15.0 / 16.0, 1.0, 16.0 / 15.0, 5.0 / 4.0,
        4.0 / 3.0, 3.0 / 2.0, 8.0 / 5.0, 15.0 / 8.0, 2.0,
        32.0 / 15.0, 5.0 / 2.0, 8.0 / 3.0
    };
    return fill_taraf_ratios(sa_hz, RATIOS, 13u, freq_buf, freq_cap,
                             0.08, 0.9988, 0.24, 0.40, out);
}

ipd_error_t ipd_taraf_sarod_15_config(double sa_hz,
                                        double *freq_buf,
                                        size_t freq_cap,
                                        ipd_taraf_config_t *out) {
    static const double RATIOS[15] = {
        3.0 / 4.0, 5.0 / 6.0, 15.0 / 16.0, 1.0, 9.0 / 8.0,
        6.0 / 5.0, 5.0 / 4.0, 4.0 / 3.0, 45.0 / 32.0, 3.0 / 2.0,
        8.0 / 5.0, 5.0 / 3.0, 9.0 / 5.0, 15.0 / 8.0, 2.0
    };
    return fill_taraf_ratios(sa_hz, RATIOS, 15u, freq_buf, freq_cap,
                             0.075, 0.9982, 0.18, 0.35, out);
}

static ipd_error_t taraf_bank_init(ipd_taraf_bank_t *bank,
                                   double sample_rate_hz,
                                   const ipd_taraf_config_t *cfg,
                                   uint64_t seed) {
    ipd_error_t err;
    double admittance = 0.0;
    double decay = 0.0;
    double damping = 0.0;
    double output_gain = 0.0;
    size_t count;
    size_t i;

    if (bank == NULL || cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(bank, 0, sizeof(*bank));

    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_taraf_count(cfg->num_frequencies);
    if (err != IPD_OK) {
        return err;
    }
    count = cfg->num_frequencies;
    if (count > 0u && cfg->frequencies_hz == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    for (i = 0u; i < count; ++i) {
        err = ipd_validate_frequency(cfg->frequencies_hz[i], sample_rate_hz);
        if (err != IPD_OK) {
            return err;
        }
    }
    err = ipd_validate_bridge_admittance(cfg->bridge_admittance, &admittance);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(cfg->decay, 0.9, 0.9999, &decay);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(cfg->damping, 0.0, 0.95, &damping);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->output_gain, &output_gain);
    if (err != IPD_OK) {
        return err;
    }

    if (count > 0u) {
        bank->strings = (ipd_plucked_string_t *)calloc(count, sizeof(ipd_plucked_string_t));
        if (bank->strings == NULL) {
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < count; ++i) {
            ipd_string_params_t p;
            memset(&p, 0, sizeof(p));
            p.freq_hz = cfg->frequencies_hz[i];
            p.decay = decay;
            p.damping = damping;
            p.pluck_pos = 0.12;
            p.bend_smoothing_seconds = 0.0;
            p.has_jawari = 0;
            err = plucked_string_init(
                &bank->strings[i],
                sample_rate_hz,
                &p,
                seed ^ (((uint64_t)i + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
            if (err != IPD_OK) {
                size_t k;
                for (k = 0u; k < i; ++k) {
                    plucked_string_deinit(&bank->strings[k]);
                }
                free(bank->strings);
                bank->strings = NULL;
                return err;
            }
        }
    }

    bank->count = count;
    bank->bridge_admittance = admittance;
    bank->output_gain = output_gain;
    bank->norm_scale = (count == 0u) ? 0.0 : (1.0 / ipd_sqrt((double)count));
    return IPD_OK;
}

static void taraf_bank_deinit(ipd_taraf_bank_t *bank) {
    size_t i;
    if (bank == NULL) {
        return;
    }
    if (bank->strings != NULL) {
        for (i = 0u; i < bank->count; ++i) {
            plucked_string_deinit(&bank->strings[i]);
        }
        free(bank->strings);
        bank->strings = NULL;
    }
    secure_zero_bytes(bank, sizeof(*bank));
}

static ipd_error_t taraf_bank_copy_into(const ipd_taraf_bank_t *src, ipd_taraf_bank_t *dst) {
    size_t i;
    ipd_error_t err;
    if (src == NULL || dst == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(dst, 0, sizeof(*dst));
    dst->count = src->count;
    dst->bridge_admittance = src->bridge_admittance;
    dst->output_gain = src->output_gain;
    dst->norm_scale = src->norm_scale;
    memcpy(dst->energies, src->energies, sizeof(dst->energies));
    if (src->count > 0u) {
        dst->strings = (ipd_plucked_string_t *)calloc(src->count, sizeof(ipd_plucked_string_t));
        if (dst->strings == NULL) {
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < src->count; ++i) {
            err = plucked_string_copy_into(&src->strings[i], &dst->strings[i]);
            if (err != IPD_OK) {
                size_t k;
                for (k = 0u; k < i; ++k) {
                    plucked_string_deinit(&dst->strings[k]);
                }
                free(dst->strings);
                dst->strings = NULL;
                return err;
            }
        }
    }
    return IPD_OK;
}

static void taraf_bank_reset_internal(ipd_taraf_bank_t *bank) {
    size_t i;
    for (i = 0u; i < bank->count; ++i) {
        plucked_string_reset_internal(&bank->strings[i]);
    }
    for (i = 0u; i < IPD_MAX_TARAF_STRINGS; ++i) {
        bank->energies[i] = 0.0;
    }
}

static double taraf_bank_process_internal(ipd_taraf_bank_t *bank, double bridge_velocity) {
    double drive;
    double sum = 0.0;
    size_t i;
    if (bank->count == 0u) {
        return 0.0;
    }
    drive = ipd_flush_unchecked(bank->bridge_admittance * bridge_velocity);
    for (i = 0u; i < bank->count; ++i) {
        double bt = 0.0;
        double out = 0.0;
        plucked_string_tick_internal(&bank->strings[i], drive, &bt, &out);
        bank->energies[i] = ipd_flush_unchecked(0.995 * bank->energies[i] + 0.005 * out * out);
        sum += out;
    }
    return ipd_flush_unchecked(sum * bank->norm_scale * bank->output_gain);
}

ipd_error_t ipd_taraf_bank_create(double sample_rate_hz,
                                  const ipd_taraf_config_t *cfg,
                                  uint64_t seed,
                                  ipd_taraf_bank_t **out) {
    ipd_taraf_bank_t *bank;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    bank = (ipd_taraf_bank_t *)calloc(1u, sizeof(ipd_taraf_bank_t));
    if (bank == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = taraf_bank_init(bank, sample_rate_hz, cfg, seed);
    if (err != IPD_OK) {
        free(bank);
        return err;
    }
    *out = bank;
    return IPD_OK;
}

ipd_error_t ipd_taraf_bank_clone(const ipd_taraf_bank_t *src, ipd_taraf_bank_t **out) {
    ipd_taraf_bank_t *bank;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    bank = (ipd_taraf_bank_t *)calloc(1u, sizeof(ipd_taraf_bank_t));
    if (bank == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = taraf_bank_copy_into(src, bank);
    if (err != IPD_OK) {
        free(bank);
        return err;
    }
    *out = bank;
    return IPD_OK;
}

void ipd_taraf_bank_destroy(ipd_taraf_bank_t **bank) {
    if (bank == NULL || *bank == NULL) {
        return;
    }
    taraf_bank_deinit(*bank);
    free(*bank);
    *bank = NULL;
}

size_t ipd_taraf_bank_len(const ipd_taraf_bank_t *bank) {
    return bank != NULL ? bank->count : 0u;
}

int ipd_taraf_bank_is_empty(const ipd_taraf_bank_t *bank) {
    return bank == NULL || bank->count == 0u;
}

double ipd_taraf_bank_bridge_admittance(const ipd_taraf_bank_t *bank) {
    return bank != NULL ? bank->bridge_admittance : 0.0;
}

ipd_error_t ipd_taraf_bank_set_bridge_admittance(ipd_taraf_bank_t *bank, double k) {
    double clean = 0.0;
    ipd_error_t err;
    if (bank == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_bridge_admittance(k, &clean);
    if (err != IPD_OK) {
        return err;
    }
    bank->bridge_admittance = clean;
    return IPD_OK;
}

ipd_error_t ipd_taraf_bank_pluck_string(ipd_taraf_bank_t *bank, size_t index, double velocity) {
    if (bank == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (index >= bank->count) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    return plucked_string_pluck_internal(&bank->strings[index], velocity, 0, 0.0, 0, 0.0);
}

ipd_error_t ipd_taraf_bank_reset(ipd_taraf_bank_t *bank) {
    if (bank == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    taraf_bank_reset_internal(bank);
    return IPD_OK;
}

ipd_error_t ipd_taraf_bank_string_energy(const ipd_taraf_bank_t *bank, size_t index, double *out) {
    if (bank == NULL || out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (index >= bank->count) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    *out = bank->energies[index];
    return IPD_OK;
}

ipd_error_t ipd_taraf_bank_delay_line_energy(const ipd_taraf_bank_t *bank, size_t index, double *out) {
    if (bank == NULL || out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (index >= bank->count) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    *out = plucked_string_energy_internal(&bank->strings[index]);
    return IPD_OK;
}

double ipd_taraf_bank_process_sample(ipd_taraf_bank_t *bank, double bridge_velocity) {
    return bank != NULL ? taraf_bank_process_internal(bank, bridge_velocity) : 0.0;
}

ipd_error_t ipd_taraf_bank_render_block(ipd_taraf_bank_t *bank,
                                        const double *bridge_velocities,
                                        double *output,
                                        size_t len) {
    size_t i;
    size_t bytes = 0u;
    ipd_error_t err;
    if (bank == NULL || bridge_velocities == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    if (!checked_mul_size(len, sizeof(double), &bytes)) {
        return IPD_ERR_CHECKED_OVERFLOW;
    }
    err = check_no_overlap(bridge_velocities, output, bytes);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        if (!ipd_isfinite_d(bridge_velocities[i])) {
            return IPD_ERR_NON_FINITE_INPUT;
        }
    }
    for (i = 0u; i < len; ++i) {
        output[i] = taraf_bank_process_internal(bank, bridge_velocities[i]);
    }
    return IPD_OK;
}

/* ================================================================== */
/* 4. Modal Body Resonator                                            */
/* ================================================================== */

typedef struct {
    double cos_w;
    double sin_w;
    double radius;
    double input_scale;
    double u;
    double v;
} ipd_coupled_mode_t;

struct ipd_modal_body {
    ipd_coupled_mode_t *modes;
    size_t num_modes;
    double dry_mix;
    double wet_mix;
    double norm_scale;
};

static ipd_error_t coupled_mode_init(ipd_coupled_mode_t *m,
                                     double sample_rate_hz,
                                     const ipd_modal_spec_t *spec) {
    double radius = 0.0;
    double gain = 0.0;
    double w;
    double sin_w = 0.0;
    double cos_w = 1.0;
    ipd_error_t err;

    err = ipd_validate_frequency(spec->freq_hz, sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(spec->decay_radius, 0.01, 0.9995, &radius);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(spec->gain, &gain);
    if (err != IPD_OK) {
        return err;
    }

    w = IPD_TWO_PI * spec->freq_hz / sample_rate_hz;
    ipd_sincos(w, &sin_w, &cos_w);
    m->cos_w = cos_w;
    m->sin_w = sin_w;
    m->radius = radius;
    m->input_scale = gain * (1.0 - radius);
    m->u = 0.0;
    m->v = 0.0;
    return IPD_OK;
}

static double coupled_mode_tick(ipd_coupled_mode_t *m, double x) {
    double rot_u = m->cos_w * m->u - m->sin_w * m->v;
    double rot_v = m->sin_w * m->u + m->cos_w * m->v;
    m->u = ipd_flush_unchecked(m->radius * rot_u + m->input_scale * x);
    m->v = ipd_flush_unchecked(m->radius * rot_v);
    return m->u;
}

static ipd_error_t modal_body_init(ipd_modal_body_t *body,
                                   double sample_rate_hz,
                                   const ipd_modal_spec_t *specs,
                                   size_t num_modes,
                                   double dry_mix,
                                   double wet_mix) {
    ipd_error_t err;
    double dry = 0.0;
    double wet = 0.0;
    size_t i;

    if (body == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(body, 0, sizeof(*body));

    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_mode_count(num_modes);
    if (err != IPD_OK) {
        return err;
    }
    if (num_modes > 0u && specs == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_unit_interval(dry_mix, &dry);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(wet_mix, &wet);
    if (err != IPD_OK) {
        return err;
    }

    if (num_modes > 0u) {
        body->modes = (ipd_coupled_mode_t *)calloc(num_modes, sizeof(ipd_coupled_mode_t));
        if (body->modes == NULL) {
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < num_modes; ++i) {
            err = coupled_mode_init(&body->modes[i], sample_rate_hz, &specs[i]);
            if (err != IPD_OK) {
                size_t bytes = 0u;
                if (checked_mul_size(num_modes, sizeof(ipd_coupled_mode_t), &bytes)) {
                    secure_zero_bytes(body->modes, bytes);
                }
                free(body->modes);
                body->modes = NULL;
                return err;
            }
        }
    }
    body->num_modes = num_modes;
    body->dry_mix = dry;
    body->wet_mix = wet;
    body->norm_scale = (num_modes == 0u) ? 0.0 : (1.0 / ipd_sqrt((double)num_modes));
    return IPD_OK;
}

static void modal_body_deinit(ipd_modal_body_t *body) {
    size_t bytes = 0u;
    if (body == NULL) {
        return;
    }
    if (body->modes != NULL) {
        if (body->num_modes > 0u &&
            checked_mul_size(body->num_modes, sizeof(ipd_coupled_mode_t), &bytes)) {
            secure_zero_bytes(body->modes, bytes);
        }
        free(body->modes);
        body->modes = NULL;
    }
    secure_zero_bytes(body, sizeof(*body));
}

static ipd_error_t modal_body_copy_into(const ipd_modal_body_t *src, ipd_modal_body_t *dst) {
    size_t bytes = 0u;
    if (src == NULL || dst == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    memset(dst, 0, sizeof(*dst));
    dst->num_modes = src->num_modes;
    dst->dry_mix = src->dry_mix;
    dst->wet_mix = src->wet_mix;
    dst->norm_scale = src->norm_scale;
    if (src->num_modes > 0u) {
        if (!checked_mul_size(src->num_modes, sizeof(ipd_coupled_mode_t), &bytes)) {
            return IPD_ERR_CHECKED_OVERFLOW;
        }
        dst->modes = (ipd_coupled_mode_t *)calloc(src->num_modes, sizeof(ipd_coupled_mode_t));
        if (dst->modes == NULL) {
            return IPD_ERR_ALLOC;
        }
        memcpy(dst->modes, src->modes, bytes);
    }
    return IPD_OK;
}

static void modal_body_reset_internal(ipd_modal_body_t *body) {
    size_t i;
    for (i = 0u; i < body->num_modes; ++i) {
        body->modes[i].u = 0.0;
        body->modes[i].v = 0.0;
    }
}

static double modal_body_process_internal(ipd_modal_body_t *body, double input) {
    double x = ipd_clamp_d(ipd_flush_unchecked(input), -4.0, 4.0);
    double sum = 0.0;
    double wet;
    size_t i;
    for (i = 0u; i < body->num_modes; ++i) {
        sum += coupled_mode_tick(&body->modes[i], x);
    }
    wet = sum * body->norm_scale * body->wet_mix;
    return ipd_flush_unchecked(body->dry_mix * x + wet);
}

static size_t filter_specs_to_sr(double sr,
                                 const ipd_modal_spec_t *raw,
                                 size_t raw_count,
                                 ipd_modal_spec_t out[IPD_MAX_MODES]) {
    double max_f = sr * 0.42;
    size_t out_count = 0u;
    size_t i;
    for (i = 0u; i < raw_count && out_count < IPD_MAX_MODES; ++i) {
        if (raw[i].freq_hz >= 25.0 && raw[i].freq_hz <= max_f) {
            out[out_count++] = raw[i];
        }
    }
    return out_count;
}

static ipd_error_t modal_body_init_preset(ipd_modal_body_t *body,
                                          double sample_rate_hz,
                                          const ipd_modal_spec_t *raw,
                                          size_t raw_count,
                                          double dry_mix,
                                          double wet_mix) {
    ipd_modal_spec_t specs[IPD_MAX_MODES];
    size_t n;
    ipd_error_t err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    memset(specs, 0, sizeof(specs));
    n = filter_specs_to_sr(sample_rate_hz, raw, raw_count, specs);
    return modal_body_init(body, sample_rate_hz, specs, n, dry_mix, wet_mix);
}

static ipd_error_t modal_body_init_tanpura_tumbi(ipd_modal_body_t *body,
                                                 double sample_rate_hz,
                                                 double wet_mix) {
    static const ipd_modal_spec_t RAW[6] = {
        {115.0, 0.992, 0.55},
        {195.0, 0.990, 0.50},
        {285.0, 0.986, 0.42},
        {430.0, 0.980, 0.35},
        {680.0, 0.972, 0.25},
        {1120.0, 0.960, 0.18}
    };
    return modal_body_init_preset(body, sample_rate_hz, RAW, 6u, 0.72, wet_mix);
}

static ipd_error_t modal_body_init_sitar_tumba(ipd_modal_body_t *body,
                                               double sample_rate_hz,
                                               double wet_mix) {
    static const ipd_modal_spec_t RAW[6] = {
        {135.0, 0.990, 0.48},
        {245.0, 0.988, 0.50},
        {390.0, 0.983, 0.42},
        {640.0, 0.978, 0.32},
        {980.0, 0.970, 0.24},
        {1520.0, 0.962, 0.18}
    };
    return modal_body_init_preset(body, sample_rate_hz, RAW, 6u, 0.76, wet_mix);
}

static ipd_error_t modal_body_init_sarod_chamra(ipd_modal_body_t *body,
                                                double sample_rate_hz,
                                                double wet_mix) {
    static const ipd_modal_spec_t RAW[5] = {
        {145.0, 0.986, 0.58},
        {235.0, 0.982, 0.52},
        {340.0, 0.976, 0.40},
        {510.0, 0.968, 0.28},
        {760.0, 0.955, 0.16}
    };
    return modal_body_init_preset(body, sample_rate_hz, RAW, 5u, 0.74, wet_mix);
}

static int is_valid_veena_variant(ipd_veena_variant_t v) {
    return v == IPD_VEENA_RUDRA || v == IPD_VEENA_SARASWATI;
}

static ipd_error_t modal_body_init_veena_tumbi(ipd_modal_body_t *body,
                                               double sample_rate_hz,
                                               ipd_veena_variant_t variant,
                                               double wet_mix) {
    static const ipd_modal_spec_t RUDRA[7] = {
        {98.0, 0.994, 0.65},
        {165.0, 0.992, 0.58},
        {260.0, 0.988, 0.46},
        {385.0, 0.982, 0.34},
        {570.0, 0.975, 0.24},
        {890.0, 0.965, 0.16},
        {1320.0, 0.955, 0.12}
    };
    static const ipd_modal_spec_t SARASWATI[7] = {
        {122.0, 0.992, 0.58},
        {210.0, 0.989, 0.52},
        {330.0, 0.984, 0.44},
        {510.0, 0.978, 0.34},
        {790.0, 0.970, 0.24},
        {1240.0, 0.960, 0.16},
        {1850.0, 0.950, 0.11}
    };
    if (!is_valid_veena_variant(variant)) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    if (variant == IPD_VEENA_RUDRA) {
        return modal_body_init_preset(body, sample_rate_hz, RUDRA, 7u, 0.70, wet_mix);
    }
    return modal_body_init_preset(body, sample_rate_hz, SARASWATI, 7u, 0.70, wet_mix);
}

static ipd_error_t modal_body_init_santoor_box(ipd_modal_body_t *body,
                                               double sample_rate_hz,
                                               double wet_mix) {
    static const ipd_modal_spec_t RAW[6] = {
        {240.0, 0.982, 0.42},
        {420.0, 0.978, 0.46},
        {690.0, 0.972, 0.42},
        {1080.0, 0.965, 0.34},
        {1640.0, 0.955, 0.25},
        {2420.0, 0.945, 0.18}
    };
    return modal_body_init_preset(body, sample_rate_hz, RAW, 6u, 0.78, wet_mix);
}

ipd_error_t ipd_modal_body_create(double sample_rate_hz,
                                  const ipd_modal_spec_t *specs,
                                  size_t num_modes,
                                  double dry_mix,
                                  double wet_mix,
                                  ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_init(body, sample_rate_hz, specs, num_modes, dry_mix, wet_mix);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

ipd_error_t ipd_modal_body_tanpura_tumbi(double sample_rate_hz,
                                         double wet_mix,
                                         ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_init_tanpura_tumbi(body, sample_rate_hz, wet_mix);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

ipd_error_t ipd_modal_body_sitar_tumba(double sample_rate_hz,
                                       double wet_mix,
                                       ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_init_sitar_tumba(body, sample_rate_hz, wet_mix);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

ipd_error_t ipd_modal_body_sarod_chamra(double sample_rate_hz,
                                        double wet_mix,
                                        ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_init_sarod_chamra(body, sample_rate_hz, wet_mix);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

ipd_error_t ipd_modal_body_veena_tumbi(double sample_rate_hz,
                                       ipd_veena_variant_t variant,
                                       double wet_mix,
                                       ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_init_veena_tumbi(body, sample_rate_hz, variant, wet_mix);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

ipd_error_t ipd_modal_body_santoor_box(double sample_rate_hz,
                                       double wet_mix,
                                       ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_init_santoor_box(body, sample_rate_hz, wet_mix);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

ipd_error_t ipd_modal_body_clone(const ipd_modal_body_t *src, ipd_modal_body_t **out) {
    ipd_modal_body_t *body;
    ipd_error_t err;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    body = (ipd_modal_body_t *)calloc(1u, sizeof(ipd_modal_body_t));
    if (body == NULL) {
        return IPD_ERR_ALLOC;
    }
    err = modal_body_copy_into(src, body);
    if (err != IPD_OK) {
        free(body);
        return err;
    }
    *out = body;
    return IPD_OK;
}

void ipd_modal_body_destroy(ipd_modal_body_t **body) {
    if (body == NULL || *body == NULL) {
        return;
    }
    modal_body_deinit(*body);
    free(*body);
    *body = NULL;
}

size_t ipd_modal_body_mode_count(const ipd_modal_body_t *body) {
    return body != NULL ? body->num_modes : 0u;
}

ipd_error_t ipd_modal_body_reset(ipd_modal_body_t *body) {
    if (body == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    modal_body_reset_internal(body);
    return IPD_OK;
}

double ipd_modal_body_process_sample(ipd_modal_body_t *body, double input) {
    return body != NULL ? modal_body_process_internal(body, input) : 0.0;
}

/* ================================================================== */
/* 5. Tanpura Drone Synthesizer                                       */
/* ================================================================== */

struct ipd_tanpura {
    double sample_rate_hz;
    ipd_plucked_string_t *strings;
    size_t string_count;
    ipd_modal_body_t body;
    uint64_t pluck_interval_samples;
    uint64_t samples_until_next_pluck;
    size_t next_string_index;
    double pluck_velocity;
    int auto_cycle;
    double norm_scale;
    ipd_splitmix64_t rng;
};

static int is_valid_tanpura_tuning(ipd_tanpura_tuning_t t) {
    return t == IPD_TANPURA_PA_SA_SA_SA ||
           t == IPD_TANPURA_MA_SA_SA_SA ||
           t == IPD_TANPURA_NI_SA_SA_SA ||
           t == IPD_TANPURA_FIVE_STRING_PA_SA_SA_SA ||
           t == IPD_TANPURA_CUSTOM;
}

ipd_tanpura_config_t ipd_tanpura_default_config(double sa_hz, ipd_tanpura_tuning_t tuning) {
    ipd_tanpura_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.sa_hz = sa_hz;
    cfg.tuning = tuning;
    cfg.custom_freqs_hz = NULL;
    cfg.num_custom_freqs = 0u;
    cfg.pluck_interval_seconds = 0.70;
    cfg.pluck_velocity = 0.78;
    cfg.jawari = ipd_jawari_tanpura_config();
    cfg.body_resonance = 0.40;
    cfg.seed = UINT64_C(0x7A4B0001);
    return cfg;
}

ipd_error_t ipd_tanpura_create(double sample_rate_hz,
                               const ipd_tanpura_config_t *cfg,
                               ipd_tanpura_t **out) {
    ipd_error_t err;
    double freqs[IPD_MAX_STRINGS];
    size_t num_strings = 0u;
    double interval = 0.0;
    double vel = 0.0;
    ipd_jawari_config_t jawari;
    double body_res = 0.0;
    double max_freq;
    ipd_tanpura_t *synth;
    size_t i;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!is_valid_tanpura_tuning(cfg->tuning)) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_frequency(cfg->sa_hz, sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }

    memset(freqs, 0, sizeof(freqs));
    switch (cfg->tuning) {
        case IPD_TANPURA_PA_SA_SA_SA:
            num_strings = 4u;
            freqs[0] = cfg->sa_hz * 0.75;
            freqs[1] = cfg->sa_hz;
            freqs[2] = cfg->sa_hz;
            freqs[3] = cfg->sa_hz * 0.5;
            break;
        case IPD_TANPURA_MA_SA_SA_SA:
            num_strings = 4u;
            freqs[0] = cfg->sa_hz * (2.0 / 3.0);
            freqs[1] = cfg->sa_hz;
            freqs[2] = cfg->sa_hz;
            freqs[3] = cfg->sa_hz * 0.5;
            break;
        case IPD_TANPURA_NI_SA_SA_SA:
            num_strings = 4u;
            freqs[0] = cfg->sa_hz * (15.0 / 16.0);
            freqs[1] = cfg->sa_hz;
            freqs[2] = cfg->sa_hz;
            freqs[3] = cfg->sa_hz * 0.5;
            break;
        case IPD_TANPURA_FIVE_STRING_PA_SA_SA_SA:
            num_strings = 5u;
            freqs[0] = cfg->sa_hz * 0.75;
            freqs[1] = cfg->sa_hz;
            freqs[2] = cfg->sa_hz;
            freqs[3] = cfg->sa_hz * (15.0 / 16.0);
            freqs[4] = cfg->sa_hz * 0.5;
            break;
        case IPD_TANPURA_CUSTOM:
            err = ipd_validate_string_count(cfg->num_custom_freqs);
            if (err != IPD_OK) {
                return err;
            }
            if (cfg->custom_freqs_hz == NULL) {
                return IPD_ERR_NULL_POINTER;
            }
            num_strings = cfg->num_custom_freqs;
            for (i = 0u; i < num_strings; ++i) {
                freqs[i] = cfg->custom_freqs_hz[i];
            }
            break;
        default:
            return IPD_ERR_OUT_OF_RANGE;
    }

    for (i = 0u; i < num_strings; ++i) {
        err = ipd_validate_frequency(freqs[i], sample_rate_hz);
        if (err != IPD_OK) {
            return err;
        }
    }
    err = ipd_validate_range(cfg->pluck_interval_seconds, 0.05, IPD_MAX_CONTROL_SECONDS, &interval);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->pluck_velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_jawari_validate_config(&cfg->jawari, &jawari);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->body_resonance, &body_res);
    if (err != IPD_OK) {
        return err;
    }

    synth = (ipd_tanpura_t *)calloc(1u, sizeof(ipd_tanpura_t));
    if (synth == NULL) {
        return IPD_ERR_ALLOC;
    }
    synth->strings = (ipd_plucked_string_t *)calloc(num_strings, sizeof(ipd_plucked_string_t));
    if (synth->strings == NULL) {
        free(synth);
        return IPD_ERR_ALLOC;
    }
    synth->string_count = num_strings;

    max_freq = ipd_min_d(sample_rate_hz * 0.45, IPD_MAX_STRING_FREQ_HZ);
    for (i = 0u; i < num_strings; ++i) {
        double detune_ratio = (num_strings >= 4u && i == 2u) ? 1.0007 : 1.0;
        double f_eff = ipd_clamp_d(freqs[i] * detune_ratio, IPD_MIN_STRING_FREQ_HZ, max_freq);
        ipd_string_params_t p;
        memset(&p, 0, sizeof(p));
        p.freq_hz = f_eff;
        p.decay = 0.9986;
        p.damping = 0.14;
        p.pluck_pos = 0.11;
        p.bend_smoothing_seconds = 0.0;
        p.has_jawari = 1;
        p.jawari = jawari;
        err = plucked_string_init(
            &synth->strings[i],
            sample_rate_hz,
            &p,
            cfg->seed ^ (((uint64_t)i + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
        if (err != IPD_OK) {
            synth->string_count = i;
            ipd_tanpura_destroy(&synth);
            return err;
        }
    }

    err = modal_body_init_tanpura_tumbi(&synth->body, sample_rate_hz, body_res);
    if (err != IPD_OK) {
        ipd_tanpura_destroy(&synth);
        return err;
    }

    synth->sample_rate_hz = sample_rate_hz;
    synth->pluck_interval_samples = (uint64_t)ipd_max_d(ipd_round(interval * sample_rate_hz), 1.0);
    synth->samples_until_next_pluck = 0u;
    synth->next_string_index = 0u;
    synth->pluck_velocity = vel;
    synth->auto_cycle = 1;
    synth->norm_scale = 1.0 / ipd_sqrt((double)num_strings);
    ipd_splitmix64_init(&synth->rng, cfg->seed ^ UINT64_C(0xCAFEBABE));

    *out = synth;
    return IPD_OK;
}

ipd_error_t ipd_tanpura_clone(const ipd_tanpura_t *src, ipd_tanpura_t **out) {
    ipd_tanpura_t *dst;
    ipd_error_t err;
    size_t i;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    dst = (ipd_tanpura_t *)calloc(1u, sizeof(ipd_tanpura_t));
    if (dst == NULL) {
        return IPD_ERR_ALLOC;
    }
    dst->strings = (ipd_plucked_string_t *)calloc(src->string_count, sizeof(ipd_plucked_string_t));
    if (dst->strings == NULL) {
        free(dst);
        return IPD_ERR_ALLOC;
    }
    for (i = 0u; i < src->string_count; ++i) {
        err = plucked_string_copy_into(&src->strings[i], &dst->strings[i]);
        if (err != IPD_OK) {
            dst->string_count = i;
            ipd_tanpura_destroy(&dst);
            return err;
        }
    }
    dst->string_count = src->string_count;
    err = modal_body_copy_into(&src->body, &dst->body);
    if (err != IPD_OK) {
        ipd_tanpura_destroy(&dst);
        return err;
    }
    dst->sample_rate_hz = src->sample_rate_hz;
    dst->pluck_interval_samples = src->pluck_interval_samples;
    dst->samples_until_next_pluck = src->samples_until_next_pluck;
    dst->next_string_index = src->next_string_index;
    dst->pluck_velocity = src->pluck_velocity;
    dst->auto_cycle = src->auto_cycle;
    dst->norm_scale = src->norm_scale;
    dst->rng = src->rng;
    *out = dst;
    return IPD_OK;
}

void ipd_tanpura_destroy(ipd_tanpura_t **synth) {
    size_t i;
    if (synth == NULL || *synth == NULL) {
        return;
    }
    if ((*synth)->strings != NULL) {
        for (i = 0u; i < (*synth)->string_count; ++i) {
            plucked_string_deinit(&(*synth)->strings[i]);
        }
        free((*synth)->strings);
        (*synth)->strings = NULL;
    }
    modal_body_deinit(&(*synth)->body);
    secure_zero_bytes(*synth, sizeof(ipd_tanpura_t));
    free(*synth);
    *synth = NULL;
}

size_t ipd_tanpura_string_count(const ipd_tanpura_t *synth) {
    return synth != NULL ? synth->string_count : 0u;
}

size_t ipd_tanpura_next_string_index(const ipd_tanpura_t *synth) {
    return synth != NULL ? synth->next_string_index : 0u;
}

ipd_error_t ipd_tanpura_set_auto_cycle(ipd_tanpura_t *synth, int enabled) {
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    synth->auto_cycle = enabled ? 1 : 0;
    return IPD_OK;
}

ipd_error_t ipd_tanpura_trigger_next_pluck(ipd_tanpura_t *synth, size_t *index_out) {
    size_t idx;
    double micro_var;
    double vel;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    idx = synth->next_string_index;
    micro_var = 0.92 + 0.08 * ipd_splitmix64_next_unit(&synth->rng);
    vel = ipd_clamp_d(synth->pluck_velocity * micro_var, 0.0, 1.0);
    err = plucked_string_pluck_internal(&synth->strings[idx], vel, 0, 0.0, 1, 0.75);
    if (err != IPD_OK) {
        return err;
    }
    synth->next_string_index = (idx + 1u) % synth->string_count;
    if (index_out != NULL) {
        *index_out = idx;
    }
    return IPD_OK;
}

double ipd_tanpura_total_string_energy(const ipd_tanpura_t *synth) {
    double sum = 0.0;
    size_t i;
    if (synth == NULL) {
        return 0.0;
    }
    for (i = 0u; i < synth->string_count; ++i) {
        sum += plucked_string_energy_internal(&synth->strings[i]);
    }
    return sum;
}

ipd_error_t ipd_tanpura_reset(ipd_tanpura_t *synth) {
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    for (i = 0u; i < synth->string_count; ++i) {
        plucked_string_reset_internal(&synth->strings[i]);
    }
    modal_body_reset_internal(&synth->body);
    synth->samples_until_next_pluck = 0u;
    synth->next_string_index = 0u;
    return IPD_OK;
}

double ipd_tanpura_process_sample(ipd_tanpura_t *synth) {
    double sum = 0.0;
    double mix;
    size_t i;
    if (synth == NULL) {
        return 0.0;
    }
    if (synth->auto_cycle) {
        if (synth->samples_until_next_pluck == 0u) {
            (void)ipd_tanpura_trigger_next_pluck(synth, NULL);
            synth->samples_until_next_pluck = synth->pluck_interval_samples;
        } else {
            synth->samples_until_next_pluck -= 1u;
        }
    }
    for (i = 0u; i < synth->string_count; ++i) {
        sum += plucked_string_process_internal(&synth->strings[i]);
    }
    mix = sum * synth->norm_scale * 0.9;
    return ipd_clamp_d(modal_body_process_internal(&synth->body, mix), -1.0, 1.0);
}

ipd_error_t ipd_tanpura_render_block(ipd_tanpura_t *synth, double *output, size_t len) {
    size_t i;
    ipd_error_t err;
    if (synth == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = ipd_tanpura_process_sample(synth);
    }
    return IPD_OK;
}

double ipd_tanpura_sample_rate_hz(const ipd_tanpura_t *synth) {
    return synth != NULL ? synth->sample_rate_hz : 0.0;
}

/* ================================================================== */
/* 6. Sitar Synthesizer                                               */
/* ================================================================== */

struct ipd_sitar {
    double sample_rate_hz;
    ipd_plucked_string_t baj;
    ipd_plucked_string_t *chikari;
    size_t num_chikari;
    ipd_taraf_bank_t taraf;
    ipd_modal_body_t body;
};

ipd_sitar_config_t ipd_sitar_default_config(void) {
    ipd_sitar_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.sa_hz = 261.63;
    cfg.baj_freq_hz = 261.63;
    cfg.chikari_freqs_hz = NULL;
    cfg.num_chikari = 0u;
    cfg.taraf = ipd_taraf_default_config();
    cfg.jawari = ipd_jawari_sitar_config();
    cfg.body_resonance = 0.34;
    cfg.seed = UINT64_C(0x517A0011);
    return cfg;
}

ipd_error_t ipd_sitar_create(double sample_rate_hz,
                             const ipd_sitar_config_t *cfg,
                             ipd_sitar_t **out) {
    ipd_error_t err;
    size_t total = 0u;
    ipd_jawari_config_t jawari;
    double body_res = 0.0;
    ipd_sitar_t *synth;
    ipd_string_params_t baj_p;
    size_t i;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_frequency(cfg->sa_hz, sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_taraf_count(cfg->taraf.num_frequencies);
    if (err != IPD_OK) {
        return err;
    }
    if (cfg->num_chikari > 0u && cfg->chikari_freqs_hz == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!checked_add_size(1u, cfg->num_chikari, &total) ||
        !checked_add_size(total, cfg->taraf.num_frequencies, &total)) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    err = ipd_validate_string_count(total);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_jawari_validate_config(&cfg->jawari, &jawari);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->body_resonance, &body_res);
    if (err != IPD_OK) {
        return err;
    }

    synth = (ipd_sitar_t *)calloc(1u, sizeof(ipd_sitar_t));
    if (synth == NULL) {
        return IPD_ERR_ALLOC;
    }
    synth->sample_rate_hz = sample_rate_hz;

    memset(&baj_p, 0, sizeof(baj_p));
    baj_p.freq_hz = cfg->baj_freq_hz;
    baj_p.decay = 0.9968;
    baj_p.damping = 0.20;
    baj_p.pluck_pos = 0.14;
    baj_p.bend_smoothing_seconds = 0.010;
    baj_p.has_jawari = 1;
    baj_p.jawari = jawari;
    err = plucked_string_init(&synth->baj, sample_rate_hz, &baj_p, cfg->seed);
    if (err != IPD_OK) {
        free(synth);
        return err;
    }

    if (cfg->num_chikari > 0u) {
        synth->chikari = (ipd_plucked_string_t *)calloc(cfg->num_chikari,
                                                         sizeof(ipd_plucked_string_t));
        if (synth->chikari == NULL) {
            ipd_sitar_destroy(&synth);
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < cfg->num_chikari; ++i) {
            ipd_string_params_t cp;
            memset(&cp, 0, sizeof(cp));
            cp.freq_hz = cfg->chikari_freqs_hz[i];
            cp.decay = 0.9942;
            cp.damping = 0.22;
            cp.pluck_pos = 0.15;
            cp.bend_smoothing_seconds = 0.0;
            cp.has_jawari = 1;
            cp.jawari = jawari;
            err = plucked_string_init(
                &synth->chikari[i],
                sample_rate_hz,
                &cp,
                cfg->seed ^ (((uint64_t)i + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
            if (err != IPD_OK) {
                synth->num_chikari = i;
                ipd_sitar_destroy(&synth);
                return err;
            }
        }
        synth->num_chikari = cfg->num_chikari;
    }

    err = taraf_bank_init(&synth->taraf, sample_rate_hz, &cfg->taraf,
                          cfg->seed ^ UINT64_C(0x517AFFFF));
    if (err != IPD_OK) {
        ipd_sitar_destroy(&synth);
        return err;
    }

    err = modal_body_init_sitar_tumba(&synth->body, sample_rate_hz, body_res);
    if (err != IPD_OK) {
        ipd_sitar_destroy(&synth);
        return err;
    }

    *out = synth;
    return IPD_OK;
}

ipd_error_t ipd_sitar_create_yaman_11(double sample_rate_hz, double sa_hz, ipd_sitar_t **out) {
    double chikari[3];
    double taraf_freqs[11];
    ipd_sitar_config_t cfg;
    ipd_error_t err;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (!ipd_isfinite_d(sa_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }

    cfg = ipd_sitar_default_config();
    cfg.sa_hz = sa_hz;
    cfg.baj_freq_hz = sa_hz;
    chikari[0] = sa_hz * 2.0;
    chikari[1] = sa_hz * 3.0;
    chikari[2] = sa_hz * 4.0;
    cfg.chikari_freqs_hz = chikari;
    cfg.num_chikari = 3u;
    err = ipd_taraf_sitar_yaman_11_config(sa_hz, taraf_freqs, 11u, &cfg.taraf);
    if (err != IPD_OK) {
        return err;
    }
    cfg.jawari = ipd_jawari_sitar_config();
    cfg.body_resonance = 0.34;
    cfg.seed = UINT64_C(0x517A0011);
    return ipd_sitar_create(sample_rate_hz, &cfg, out);
}

ipd_error_t ipd_sitar_create_bhairav_13(double sample_rate_hz, double sa_hz, ipd_sitar_t **out) {
    double chikari[2];
    double taraf_freqs[13];
    ipd_sitar_config_t cfg;
    ipd_error_t err;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (!ipd_isfinite_d(sa_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }

    cfg = ipd_sitar_default_config();
    cfg.sa_hz = sa_hz;
    cfg.baj_freq_hz = sa_hz;
    chikari[0] = sa_hz * 2.0;
    chikari[1] = sa_hz * 3.0;
    cfg.chikari_freqs_hz = chikari;
    cfg.num_chikari = 2u;
    err = ipd_taraf_sitar_bhairav_13_config(sa_hz, taraf_freqs, 13u, &cfg.taraf);
    if (err != IPD_OK) {
        return err;
    }
    cfg.jawari = ipd_jawari_sitar_config();
    cfg.body_resonance = 0.34;
    cfg.seed = UINT64_C(0x517A0013);
    return ipd_sitar_create(sample_rate_hz, &cfg, out);
}

ipd_error_t ipd_sitar_clone(const ipd_sitar_t *src, ipd_sitar_t **out) {
    ipd_sitar_t *dst;
    ipd_error_t err;
    size_t i;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    dst = (ipd_sitar_t *)calloc(1u, sizeof(ipd_sitar_t));
    if (dst == NULL) {
        return IPD_ERR_ALLOC;
    }
    dst->sample_rate_hz = src->sample_rate_hz;
    err = plucked_string_copy_into(&src->baj, &dst->baj);
    if (err != IPD_OK) {
        free(dst);
        return err;
    }
    if (src->num_chikari > 0u) {
        dst->chikari = (ipd_plucked_string_t *)calloc(src->num_chikari,
                                                       sizeof(ipd_plucked_string_t));
        if (dst->chikari == NULL) {
            ipd_sitar_destroy(&dst);
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < src->num_chikari; ++i) {
            err = plucked_string_copy_into(&src->chikari[i], &dst->chikari[i]);
            if (err != IPD_OK) {
                dst->num_chikari = i;
                ipd_sitar_destroy(&dst);
                return err;
            }
        }
        dst->num_chikari = src->num_chikari;
    }
    err = taraf_bank_copy_into(&src->taraf, &dst->taraf);
    if (err != IPD_OK) {
        ipd_sitar_destroy(&dst);
        return err;
    }
    err = modal_body_copy_into(&src->body, &dst->body);
    if (err != IPD_OK) {
        ipd_sitar_destroy(&dst);
        return err;
    }
    *out = dst;
    return IPD_OK;
}

void ipd_sitar_destroy(ipd_sitar_t **synth) {
    size_t i;
    if (synth == NULL || *synth == NULL) {
        return;
    }
    plucked_string_deinit(&(*synth)->baj);
    if ((*synth)->chikari != NULL) {
        for (i = 0u; i < (*synth)->num_chikari; ++i) {
            plucked_string_deinit(&(*synth)->chikari[i]);
        }
        free((*synth)->chikari);
        (*synth)->chikari = NULL;
    }
    taraf_bank_deinit(&(*synth)->taraf);
    modal_body_deinit(&(*synth)->body);
    secure_zero_bytes(*synth, sizeof(ipd_sitar_t));
    free(*synth);
    *synth = NULL;
}

ipd_error_t ipd_sitar_pluck_baj(ipd_sitar_t *synth,
                                double freq_hz,
                                double velocity,
                                double pluck_pos) {
    double vel = 0.0;
    double pos = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_frequency(freq_hz, synth->sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(pluck_pos, 0.02, 0.5, &pos);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_plucked_string_set_target_frequency(&synth->baj, freq_hz, 0.0);
    if (err != IPD_OK) {
        return err;
    }
    return plucked_string_pluck_internal(&synth->baj, vel, 1, pos, 1, 0.84);
}

ipd_error_t ipd_sitar_set_meend_cents(ipd_sitar_t *synth, double cents) {
    double c = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_meend_cents(cents, &c);
    if (err != IPD_OK) {
        return err;
    }
    return ipd_plucked_string_set_pitch_bend_cents_bounded(&synth->baj, c, 0.0, 700.0);
}

ipd_error_t ipd_sitar_strum_chikari(ipd_sitar_t *synth, double velocity) {
    double vel = 0.0;
    ipd_error_t err;
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < synth->num_chikari; ++i) {
        err = plucked_string_pluck_internal(&synth->chikari[i], vel * 0.72, 0, 0.0, 1, 0.76);
        if (err != IPD_OK) {
            return err;
        }
    }
    return IPD_OK;
}

ipd_error_t ipd_sitar_pluck_chikari(ipd_sitar_t *synth, size_t index, double velocity) {
    double vel = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    if (index >= synth->num_chikari) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    return plucked_string_pluck_internal(&synth->chikari[index], vel, 0, 0.0, 1, 0.76);
}

double ipd_sitar_baj_effective_freq_hz(const ipd_sitar_t *synth) {
    return synth != NULL ? plucked_string_effective_freq_internal(&synth->baj) : 0.0;
}

double ipd_sitar_baj_delay_samples(const ipd_sitar_t *synth) {
    return synth != NULL ? plucked_string_current_delay_internal(&synth->baj) : 0.0;
}

size_t ipd_sitar_total_strings(const ipd_sitar_t *synth) {
    return synth != NULL ? (1u + synth->num_chikari + synth->taraf.count) : 0u;
}

const ipd_taraf_bank_t *ipd_sitar_taraf(const ipd_sitar_t *synth) {
    return synth != NULL ? &synth->taraf : NULL;
}

ipd_taraf_bank_t *ipd_sitar_taraf_mut(ipd_sitar_t *synth) {
    return synth != NULL ? &synth->taraf : NULL;
}

ipd_error_t ipd_sitar_reset(ipd_sitar_t *synth) {
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    plucked_string_reset_internal(&synth->baj);
    for (i = 0u; i < synth->num_chikari; ++i) {
        plucked_string_reset_internal(&synth->chikari[i]);
    }
    taraf_bank_reset_internal(&synth->taraf);
    modal_body_reset_internal(&synth->body);
    return IPD_OK;
}

double ipd_sitar_process_sample(ipd_sitar_t *synth) {
    double baj_bridge = 0.0;
    double baj_audio = 0.0;
    double chikari_sum = 0.0;
    double taraf_out;
    double mix;
    size_t i;
    if (synth == NULL) {
        return 0.0;
    }
    plucked_string_tick_internal(&synth->baj, 0.0, &baj_bridge, &baj_audio);
    for (i = 0u; i < synth->num_chikari; ++i) {
        chikari_sum += plucked_string_process_internal(&synth->chikari[i]);
    }
    taraf_out = taraf_bank_process_internal(&synth->taraf, baj_audio);
    mix = baj_audio * 0.72 + chikari_sum * 0.16 + taraf_out * 0.42;
    return ipd_clamp_d(modal_body_process_internal(&synth->body, mix), -1.0, 1.0);
}

ipd_error_t ipd_sitar_render_block(ipd_sitar_t *synth, double *output, size_t len) {
    size_t i;
    ipd_error_t err;
    if (synth == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = ipd_sitar_process_sample(synth);
    }
    return IPD_OK;
}

ipd_error_t ipd_sitar_render_block_with_meend(ipd_sitar_t *synth,
                                              const double *meend_cents_curve,
                                              double *output,
                                              size_t len) {
    size_t i;
    size_t bytes = 0u;
    double c = 0.0;
    ipd_error_t err;
    if (synth == NULL || meend_cents_curve == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    if (!checked_mul_size(len, sizeof(double), &bytes)) {
        return IPD_ERR_CHECKED_OVERFLOW;
    }
    err = check_no_overlap(meend_cents_curve, output, bytes);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        err = ipd_validate_meend_cents(meend_cents_curve[i], &c);
        if (err != IPD_OK) {
            return err;
        }
    }
    for (i = 0u; i < len; ++i) {
        (void)ipd_plucked_string_set_pitch_bend_immediate_bounded(
            &synth->baj, meend_cents_curve[i], 0.0, 700.0);
        output[i] = ipd_sitar_process_sample(synth);
    }
    return IPD_OK;
}

double ipd_sitar_sample_rate_hz(const ipd_sitar_t *synth) {
    return synth != NULL ? synth->sample_rate_hz : 0.0;
}

/* ================================================================== */
/* 7. Sarod Synthesizer                                               */
/* ================================================================== */

struct ipd_sarod {
    double sample_rate_hz;
    ipd_plucked_string_t baj;
    ipd_plucked_string_t *chikari;
    size_t num_chikari;
    ipd_taraf_bank_t taraf;
    ipd_modal_body_t body;
    double warmth_lp;
    double warmth_coeff;
    double java_crispness;
    double java_env;
    double java_decay;
};

ipd_sarod_config_t ipd_sarod_default_config(void) {
    ipd_sarod_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.sa_hz = 196.0;
    cfg.baj_freq_hz = 196.0;
    cfg.chikari_freqs_hz = NULL;
    cfg.num_chikari = 0u;
    cfg.taraf = ipd_taraf_default_config();
    cfg.jawari = ipd_jawari_sarod_config();
    cfg.java_crispness = 0.72;
    cfg.body_resonance = 0.42;
    cfg.seed = UINT64_C(0x5A20D001);
    return cfg;
}

ipd_error_t ipd_sarod_create(double sample_rate_hz,
                             const ipd_sarod_config_t *cfg,
                             ipd_sarod_t **out) {
    ipd_error_t err;
    size_t total = 0u;
    double java_crispness = 0.0;
    double body_res = 0.0;
    ipd_jawari_config_t jawari;
    ipd_sarod_t *synth;
    ipd_string_params_t baj_p;
    double cutoff;
    size_t i;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_frequency(cfg->sa_hz, sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_taraf_count(cfg->taraf.num_frequencies);
    if (err != IPD_OK) {
        return err;
    }
    if (cfg->num_chikari > 0u && cfg->chikari_freqs_hz == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!checked_add_size(1u, cfg->num_chikari, &total) ||
        !checked_add_size(total, cfg->taraf.num_frequencies, &total)) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    err = ipd_validate_string_count(total);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->java_crispness, &java_crispness);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->body_resonance, &body_res);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_jawari_validate_config(&cfg->jawari, &jawari);
    if (err != IPD_OK) {
        return err;
    }

    synth = (ipd_sarod_t *)calloc(1u, sizeof(ipd_sarod_t));
    if (synth == NULL) {
        return IPD_ERR_ALLOC;
    }
    synth->sample_rate_hz = sample_rate_hz;

    memset(&baj_p, 0, sizeof(baj_p));
    baj_p.freq_hz = cfg->baj_freq_hz;
    baj_p.decay = 0.9958;
    baj_p.damping = 0.34;
    baj_p.pluck_pos = 0.12;
    baj_p.bend_smoothing_seconds = 0.015;
    baj_p.has_jawari = 1;
    baj_p.jawari = jawari;
    err = plucked_string_init(&synth->baj, sample_rate_hz, &baj_p, cfg->seed);
    if (err != IPD_OK) {
        free(synth);
        return err;
    }

    if (cfg->num_chikari > 0u) {
        synth->chikari = (ipd_plucked_string_t *)calloc(cfg->num_chikari,
                                                         sizeof(ipd_plucked_string_t));
        if (synth->chikari == NULL) {
            ipd_sarod_destroy(&synth);
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < cfg->num_chikari; ++i) {
            ipd_string_params_t cp;
            memset(&cp, 0, sizeof(cp));
            cp.freq_hz = cfg->chikari_freqs_hz[i];
            cp.decay = 0.9935;
            cp.damping = 0.28;
            cp.pluck_pos = 0.16;
            cp.bend_smoothing_seconds = 0.0;
            cp.has_jawari = 1;
            cp.jawari = jawari;
            err = plucked_string_init(
                &synth->chikari[i],
                sample_rate_hz,
                &cp,
                cfg->seed ^ (((uint64_t)i + UINT64_C(10)) * UINT64_C(0x517cc1b7)));
            if (err != IPD_OK) {
                synth->num_chikari = i;
                ipd_sarod_destroy(&synth);
                return err;
            }
        }
        synth->num_chikari = cfg->num_chikari;
    }

    err = taraf_bank_init(&synth->taraf, sample_rate_hz, &cfg->taraf,
                          cfg->seed ^ UINT64_C(0xA5A51234));
    if (err != IPD_OK) {
        ipd_sarod_destroy(&synth);
        return err;
    }

    err = modal_body_init_sarod_chamra(&synth->body, sample_rate_hz, body_res);
    if (err != IPD_OK) {
        ipd_sarod_destroy(&synth);
        return err;
    }

    cutoff = ipd_min_d(2800.0, sample_rate_hz * 0.4);
    synth->warmth_lp = 0.0;
    synth->warmth_coeff = ipd_exp(-IPD_TWO_PI * cutoff / sample_rate_hz);
    synth->java_crispness = java_crispness;
    synth->java_env = 0.0;
    synth->java_decay = ipd_exp(-1.0 / (0.004 * sample_rate_hz));

    *out = synth;
    return IPD_OK;
}

ipd_error_t ipd_sarod_create_default(double sample_rate_hz, double sa_hz, ipd_sarod_t **out) {
    double chikari[2];
    double taraf_freqs[15];
    ipd_sarod_config_t cfg;
    ipd_error_t err;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (!ipd_isfinite_d(sa_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }

    cfg = ipd_sarod_default_config();
    cfg.sa_hz = sa_hz;
    cfg.baj_freq_hz = sa_hz;
    chikari[0] = sa_hz * 2.0;
    chikari[1] = sa_hz * 3.0;
    cfg.chikari_freqs_hz = chikari;
    cfg.num_chikari = 2u;
    err = ipd_taraf_sarod_15_config(sa_hz, taraf_freqs, 15u, &cfg.taraf);
    if (err != IPD_OK) {
        return err;
    }
    return ipd_sarod_create(sample_rate_hz, &cfg, out);
}

ipd_error_t ipd_sarod_clone(const ipd_sarod_t *src, ipd_sarod_t **out) {
    ipd_sarod_t *dst;
    ipd_error_t err;
    size_t i;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    dst = (ipd_sarod_t *)calloc(1u, sizeof(ipd_sarod_t));
    if (dst == NULL) {
        return IPD_ERR_ALLOC;
    }
    dst->sample_rate_hz = src->sample_rate_hz;
    err = plucked_string_copy_into(&src->baj, &dst->baj);
    if (err != IPD_OK) {
        free(dst);
        return err;
    }
    if (src->num_chikari > 0u) {
        dst->chikari = (ipd_plucked_string_t *)calloc(src->num_chikari,
                                                       sizeof(ipd_plucked_string_t));
        if (dst->chikari == NULL) {
            ipd_sarod_destroy(&dst);
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < src->num_chikari; ++i) {
            err = plucked_string_copy_into(&src->chikari[i], &dst->chikari[i]);
            if (err != IPD_OK) {
                dst->num_chikari = i;
                ipd_sarod_destroy(&dst);
                return err;
            }
        }
        dst->num_chikari = src->num_chikari;
    }
    err = taraf_bank_copy_into(&src->taraf, &dst->taraf);
    if (err != IPD_OK) {
        ipd_sarod_destroy(&dst);
        return err;
    }
    err = modal_body_copy_into(&src->body, &dst->body);
    if (err != IPD_OK) {
        ipd_sarod_destroy(&dst);
        return err;
    }
    dst->warmth_lp = src->warmth_lp;
    dst->warmth_coeff = src->warmth_coeff;
    dst->java_crispness = src->java_crispness;
    dst->java_env = src->java_env;
    dst->java_decay = src->java_decay;
    *out = dst;
    return IPD_OK;
}

void ipd_sarod_destroy(ipd_sarod_t **synth) {
    size_t i;
    if (synth == NULL || *synth == NULL) {
        return;
    }
    plucked_string_deinit(&(*synth)->baj);
    if ((*synth)->chikari != NULL) {
        for (i = 0u; i < (*synth)->num_chikari; ++i) {
            plucked_string_deinit(&(*synth)->chikari[i]);
        }
        free((*synth)->chikari);
        (*synth)->chikari = NULL;
    }
    taraf_bank_deinit(&(*synth)->taraf);
    modal_body_deinit(&(*synth)->body);
    secure_zero_bytes(*synth, sizeof(ipd_sarod_t));
    free(*synth);
    *synth = NULL;
}

ipd_error_t ipd_sarod_pluck_baj(ipd_sarod_t *synth,
                                double freq_hz,
                                double velocity,
                                double glide_seconds) {
    double vel = 0.0;
    double glide = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_frequency(freq_hz, synth->sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(glide_seconds, 0.0, IPD_MAX_CONTROL_SECONDS, &glide);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_plucked_string_set_target_frequency(&synth->baj, freq_hz, glide);
    if (err != IPD_OK) {
        return err;
    }
    err = plucked_string_pluck_internal(&synth->baj, vel, 0, 0.0, 1, 0.68);
    if (err != IPD_OK) {
        return err;
    }
    plucked_string_inject_transient_internal(&synth->baj, 0.28 * vel * synth->java_crispness);
    synth->java_env = ipd_min_d(synth->java_env + 0.35 * vel * synth->java_crispness, 0.6);
    return IPD_OK;
}

ipd_error_t ipd_sarod_glide_to(ipd_sarod_t *synth, double freq_hz, double glide_seconds) {
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    return ipd_plucked_string_set_target_frequency(&synth->baj, freq_hz, glide_seconds);
}

ipd_error_t ipd_sarod_set_meend_cents(ipd_sarod_t *synth, double cents) {
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    return ipd_plucked_string_set_pitch_bend_cents_bounded(&synth->baj, cents, -700.0, 700.0);
}

ipd_error_t ipd_sarod_strum_chikari(ipd_sarod_t *synth, double velocity) {
    double vel = 0.0;
    ipd_error_t err;
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < synth->num_chikari; ++i) {
        err = plucked_string_pluck_internal(&synth->chikari[i], vel * 0.75, 0, 0.0, 1, 0.62);
        if (err != IPD_OK) {
            return err;
        }
    }
    return IPD_OK;
}

double ipd_sarod_baj_effective_freq_hz(const ipd_sarod_t *synth) {
    return synth != NULL ? plucked_string_effective_freq_internal(&synth->baj) : 0.0;
}

const ipd_taraf_bank_t *ipd_sarod_taraf(const ipd_sarod_t *synth) {
    return synth != NULL ? &synth->taraf : NULL;
}

ipd_taraf_bank_t *ipd_sarod_taraf_mut(ipd_sarod_t *synth) {
    return synth != NULL ? &synth->taraf : NULL;
}

ipd_error_t ipd_sarod_reset(ipd_sarod_t *synth) {
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    plucked_string_reset_internal(&synth->baj);
    for (i = 0u; i < synth->num_chikari; ++i) {
        plucked_string_reset_internal(&synth->chikari[i]);
    }
    taraf_bank_reset_internal(&synth->taraf);
    modal_body_reset_internal(&synth->body);
    synth->warmth_lp = 0.0;
    synth->java_env = 0.0;
    return IPD_OK;
}

double ipd_sarod_process_sample(ipd_sarod_t *synth) {
    double baj_bridge = 0.0;
    double baj_audio = 0.0;
    double chikari_sum = 0.0;
    double taraf_out;
    double java_click;
    double raw_mix;
    double body_out;
    size_t i;
    if (synth == NULL) {
        return 0.0;
    }
    plucked_string_tick_internal(&synth->baj, 0.0, &baj_bridge, &baj_audio);
    for (i = 0u; i < synth->num_chikari; ++i) {
        chikari_sum += plucked_string_process_internal(&synth->chikari[i]);
    }
    taraf_out = taraf_bank_process_internal(&synth->taraf, baj_audio);
    java_click = synth->java_env * 0.18;
    synth->java_env = ipd_flush_unchecked(synth->java_env * synth->java_decay);
    raw_mix = baj_audio * 0.72 + chikari_sum * 0.20 + taraf_out * 0.35 + java_click;
    body_out = modal_body_process_internal(&synth->body, raw_mix);
    synth->warmth_lp = ipd_flush_unchecked(
        (1.0 - synth->warmth_coeff) * body_out + synth->warmth_coeff * synth->warmth_lp);
    return ipd_clamp_d(synth->warmth_lp, -1.0, 1.0);
}

ipd_error_t ipd_sarod_render_block(ipd_sarod_t *synth, double *output, size_t len) {
    size_t i;
    ipd_error_t err;
    if (synth == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = ipd_sarod_process_sample(synth);
    }
    return IPD_OK;
}

double ipd_sarod_sample_rate_hz(const ipd_sarod_t *synth) {
    return synth != NULL ? synth->sample_rate_hz : 0.0;
}

/* ================================================================== */
/* 8. Rudra / Saraswati Veena Synthesizer                             */
/* ================================================================== */

struct ipd_veena {
    double sample_rate_hz;
    ipd_veena_variant_t variant;
    ipd_plucked_string_t melody;
    ipd_plucked_string_t *tala;
    size_t num_tala;
    ipd_modal_body_t body;
    double gamaka_rate_hz;
    double gamaka_depth_cents;
    double gamaka_phase;
    double base_bend_cents;
};

ipd_veena_config_t ipd_veena_default_config(ipd_veena_variant_t variant, double sa_hz) {
    ipd_veena_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.variant = variant;
    cfg.sa_hz = sa_hz;
    cfg.melody_freq_hz = sa_hz;
    cfg.tala_freqs_hz = NULL;
    cfg.num_tala = 0u;
    cfg.jawari = ipd_jawari_veena_config();
    cfg.gamaka_rate_hz = 4.5;
    cfg.gamaka_depth_cents = 45.0;
    cfg.body_resonance = 0.55;
    cfg.seed = UINT64_C(0xBEE4A001);
    return cfg;
}

ipd_error_t ipd_veena_create(double sample_rate_hz,
                             const ipd_veena_config_t *cfg,
                             ipd_veena_t **out) {
    ipd_error_t err;
    size_t total = 0u;
    double gamaka_rate = 0.0;
    double gamaka_depth = 0.0;
    double body_res = 0.0;
    ipd_jawari_config_t jawari;
    ipd_veena_t *synth;
    ipd_string_params_t mp;
    size_t i;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!is_valid_veena_variant(cfg->variant)) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_frequency(cfg->sa_hz, sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    if (cfg->num_tala > 0u && cfg->tala_freqs_hz == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    if (!checked_add_size(1u, cfg->num_tala, &total)) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }
    err = ipd_validate_string_count(total);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(cfg->gamaka_rate_hz, 0.0, 25.0, &gamaka_rate);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(cfg->gamaka_depth_cents, 0.0, 700.0, &gamaka_depth);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->body_resonance, &body_res);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_jawari_validate_config(&cfg->jawari, &jawari);
    if (err != IPD_OK) {
        return err;
    }

    synth = (ipd_veena_t *)calloc(1u, sizeof(ipd_veena_t));
    if (synth == NULL) {
        return IPD_ERR_ALLOC;
    }
    synth->sample_rate_hz = sample_rate_hz;
    synth->variant = cfg->variant;

    memset(&mp, 0, sizeof(mp));
    mp.freq_hz = cfg->melody_freq_hz;
    mp.decay = 0.9972;
    mp.damping = 0.24;
    mp.pluck_pos = 0.18;
    mp.bend_smoothing_seconds = 0.0;
    mp.has_jawari = 1;
    mp.jawari = jawari;
    err = plucked_string_init(&synth->melody, sample_rate_hz, &mp, cfg->seed);
    if (err != IPD_OK) {
        free(synth);
        return err;
    }

    if (cfg->num_tala > 0u) {
        synth->tala = (ipd_plucked_string_t *)calloc(cfg->num_tala, sizeof(ipd_plucked_string_t));
        if (synth->tala == NULL) {
            ipd_veena_destroy(&synth);
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < cfg->num_tala; ++i) {
            ipd_string_params_t tp;
            memset(&tp, 0, sizeof(tp));
            tp.freq_hz = cfg->tala_freqs_hz[i];
            tp.decay = 0.9960;
            tp.damping = 0.26;
            tp.pluck_pos = 0.16;
            tp.bend_smoothing_seconds = 0.0;
            tp.has_jawari = 1;
            tp.jawari = jawari;
            err = plucked_string_init(
                &synth->tala[i],
                sample_rate_hz,
                &tp,
                cfg->seed ^ (((uint64_t)i + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
            if (err != IPD_OK) {
                synth->num_tala = i;
                ipd_veena_destroy(&synth);
                return err;
            }
        }
        synth->num_tala = cfg->num_tala;
    }

    err = modal_body_init_veena_tumbi(&synth->body, sample_rate_hz, cfg->variant, body_res);
    if (err != IPD_OK) {
        ipd_veena_destroy(&synth);
        return err;
    }

    synth->gamaka_rate_hz = gamaka_rate;
    synth->gamaka_depth_cents = gamaka_depth;
    synth->gamaka_phase = 0.0;
    synth->base_bend_cents = 0.0;
    *out = synth;
    return IPD_OK;
}

ipd_error_t ipd_veena_create_default(double sample_rate_hz,
                                     ipd_veena_variant_t variant,
                                     double sa_hz,
                                     ipd_veena_t **out) {
    double tala[3];
    ipd_veena_config_t cfg;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (!ipd_isfinite_d(sa_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    cfg = ipd_veena_default_config(variant, sa_hz);
    tala[0] = sa_hz * 1.5;
    tala[1] = sa_hz * 2.0;
    tala[2] = sa_hz;
    cfg.tala_freqs_hz = tala;
    cfg.num_tala = 3u;
    return ipd_veena_create(sample_rate_hz, &cfg, out);
}

ipd_error_t ipd_veena_clone(const ipd_veena_t *src, ipd_veena_t **out) {
    ipd_veena_t *dst;
    ipd_error_t err;
    size_t i;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    dst = (ipd_veena_t *)calloc(1u, sizeof(ipd_veena_t));
    if (dst == NULL) {
        return IPD_ERR_ALLOC;
    }
    dst->sample_rate_hz = src->sample_rate_hz;
    dst->variant = src->variant;
    err = plucked_string_copy_into(&src->melody, &dst->melody);
    if (err != IPD_OK) {
        free(dst);
        return err;
    }
    if (src->num_tala > 0u) {
        dst->tala = (ipd_plucked_string_t *)calloc(src->num_tala, sizeof(ipd_plucked_string_t));
        if (dst->tala == NULL) {
            ipd_veena_destroy(&dst);
            return IPD_ERR_ALLOC;
        }
        for (i = 0u; i < src->num_tala; ++i) {
            err = plucked_string_copy_into(&src->tala[i], &dst->tala[i]);
            if (err != IPD_OK) {
                dst->num_tala = i;
                ipd_veena_destroy(&dst);
                return err;
            }
        }
        dst->num_tala = src->num_tala;
    }
    err = modal_body_copy_into(&src->body, &dst->body);
    if (err != IPD_OK) {
        ipd_veena_destroy(&dst);
        return err;
    }
    dst->gamaka_rate_hz = src->gamaka_rate_hz;
    dst->gamaka_depth_cents = src->gamaka_depth_cents;
    dst->gamaka_phase = src->gamaka_phase;
    dst->base_bend_cents = src->base_bend_cents;
    *out = dst;
    return IPD_OK;
}

void ipd_veena_destroy(ipd_veena_t **synth) {
    size_t i;
    if (synth == NULL || *synth == NULL) {
        return;
    }
    plucked_string_deinit(&(*synth)->melody);
    if ((*synth)->tala != NULL) {
        for (i = 0u; i < (*synth)->num_tala; ++i) {
            plucked_string_deinit(&(*synth)->tala[i]);
        }
        free((*synth)->tala);
        (*synth)->tala = NULL;
    }
    modal_body_deinit(&(*synth)->body);
    secure_zero_bytes(*synth, sizeof(ipd_veena_t));
    free(*synth);
    *synth = NULL;
}

ipd_veena_variant_t ipd_veena_variant(const ipd_veena_t *synth) {
    return synth != NULL ? synth->variant : IPD_VEENA_RUDRA;
}

ipd_error_t ipd_veena_set_gamaka(ipd_veena_t *synth, double rate_hz, double depth_cents) {
    double rate = 0.0;
    double depth = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_range(rate_hz, 0.0, 25.0, &rate);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(depth_cents, 0.0, 700.0, &depth);
    if (err != IPD_OK) {
        return err;
    }
    synth->gamaka_rate_hz = rate;
    synth->gamaka_depth_cents = depth;
    return IPD_OK;
}

ipd_error_t ipd_veena_set_base_deflection_cents(ipd_veena_t *synth, double cents) {
    double c = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_range(cents, 0.0, 700.0, &c);
    if (err != IPD_OK) {
        return err;
    }
    synth->base_bend_cents = c;
    return IPD_OK;
}

ipd_error_t ipd_veena_pluck_melody(ipd_veena_t *synth, double freq_hz, double velocity) {
    double vel = 0.0;
    ipd_error_t err;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_frequency(freq_hz, synth->sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_plucked_string_set_target_frequency(&synth->melody, freq_hz, 0.0);
    if (err != IPD_OK) {
        return err;
    }
    return plucked_string_pluck_internal(&synth->melody, vel, 0, 0.0, 1, 0.70);
}

ipd_error_t ipd_veena_strum_tala(ipd_veena_t *synth, double velocity) {
    double vel = 0.0;
    ipd_error_t err;
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < synth->num_tala; ++i) {
        err = plucked_string_pluck_internal(&synth->tala[i], vel * 0.7, 0, 0.0, 1, 0.60);
        if (err != IPD_OK) {
            return err;
        }
    }
    return IPD_OK;
}

double ipd_veena_effective_melody_freq_hz(const ipd_veena_t *synth) {
    return synth != NULL ? plucked_string_effective_freq_internal(&synth->melody) : 0.0;
}

size_t ipd_veena_body_mode_count(const ipd_veena_t *synth) {
    return synth != NULL ? synth->body.num_modes : 0u;
}

ipd_error_t ipd_veena_reset(ipd_veena_t *synth) {
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    plucked_string_reset_internal(&synth->melody);
    for (i = 0u; i < synth->num_tala; ++i) {
        plucked_string_reset_internal(&synth->tala[i]);
    }
    modal_body_reset_internal(&synth->body);
    synth->gamaka_phase = 0.0;
    return IPD_OK;
}

double ipd_veena_process_sample(ipd_veena_t *synth) {
    double lfo;
    double total_cents;
    double melody_out;
    double tala_sum = 0.0;
    double mix;
    size_t i;
    if (synth == NULL) {
        return 0.0;
    }
    lfo = 0.5 * (1.0 - ipd_cos(IPD_TWO_PI * synth->gamaka_phase));
    total_cents = ipd_clamp_d(synth->base_bend_cents + synth->gamaka_depth_cents * lfo, 0.0, 700.0);
    (void)ipd_plucked_string_set_pitch_bend_immediate_bounded(
        &synth->melody, total_cents, 0.0, 700.0);
    synth->gamaka_phase += synth->gamaka_rate_hz / synth->sample_rate_hz;
    if (synth->gamaka_phase >= 1.0) {
        synth->gamaka_phase -= ipd_floor(synth->gamaka_phase);
    }
    melody_out = plucked_string_process_internal(&synth->melody);
    for (i = 0u; i < synth->num_tala; ++i) {
        tala_sum += plucked_string_process_internal(&synth->tala[i]);
    }
    mix = melody_out * 0.78 + tala_sum * 0.18;
    return ipd_clamp_d(modal_body_process_internal(&synth->body, mix), -1.0, 1.0);
}

ipd_error_t ipd_veena_render_block(ipd_veena_t *synth, double *output, size_t len) {
    size_t i;
    ipd_error_t err;
    if (synth == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = ipd_veena_process_sample(synth);
    }
    return IPD_OK;
}

double ipd_veena_sample_rate_hz(const ipd_veena_t *synth) {
    return synth != NULL ? synth->sample_rate_hz : 0.0;
}

/* ================================================================== */
/* 9. Santoor Hammered Box-Zither Synthesizer                         */
/* ================================================================== */

typedef struct {
    size_t start_idx;
    size_t count;
    int has_pending_bounce;
    size_t pending_bounce_samples;
    double pending_bounce_velocity;
} ipd_course_slot_t;

struct ipd_santoor {
    double sample_rate_hz;
    ipd_plucked_string_t *strings;
    size_t total_strings;
    ipd_course_slot_t *courses;
    size_t num_courses;
    ipd_modal_body_t body;
    size_t dual_strike_samples;
    double dual_strike_ratio;
    double norm_scale;
};

ipd_santoor_config_t ipd_santoor_default_config(void) {
    ipd_santoor_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.courses = NULL;
    cfg.num_courses = 0u;
    cfg.dual_strike_delay_seconds = 0.0028;
    cfg.dual_strike_ratio = 0.48;
    cfg.body_resonance = 0.36;
    cfg.seed = UINT64_C(0x5A470001);
    return cfg;
}

ipd_error_t ipd_santoor_create(double sample_rate_hz,
                               const ipd_santoor_config_t *cfg,
                               ipd_santoor_t **out) {
    ipd_error_t err;
    double dual_delay = 0.0;
    double dual_ratio = 0.0;
    double body_res = 0.0;
    size_t total_strings = 0u;
    ipd_santoor_course_t validated[IPD_MAX_STRINGS];
    ipd_santoor_t *synth;
    double max_freq;
    size_t c_idx;
    size_t str_cursor = 0u;
    uint64_t seed_counter = 1u;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (cfg == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_sample_rate(sample_rate_hz);
    if (err != IPD_OK) {
        return err;
    }
    if (cfg->num_courses == 0u) {
        return IPD_ERR_EMPTY_INPUT;
    }
    if (cfg->courses == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_range(cfg->dual_strike_delay_seconds, 0.0005, 0.02, &dual_delay);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_range(cfg->dual_strike_ratio, 0.0, 0.8, &dual_ratio);
    if (err != IPD_OK) {
        return err;
    }
    err = ipd_validate_unit_interval(cfg->body_resonance, &body_res);
    if (err != IPD_OK) {
        return err;
    }
    if (cfg->num_courses > IPD_MAX_STRINGS) {
        return IPD_ERR_LIMIT_EXCEEDED;
    }

    memset(validated, 0, sizeof(validated));
    for (c_idx = 0u; c_idx < cfg->num_courses; ++c_idx) {
        const ipd_santoor_course_t *c = &cfg->courses[c_idx];
        double detune = 0.0;
        if (c->strings_in_course == 0u || c->strings_in_course > 4u) {
            return IPD_ERR_OUT_OF_RANGE;
        }
        err = ipd_validate_frequency(c->freq_hz, sample_rate_hz);
        if (err != IPD_OK) {
            return err;
        }
        err = ipd_validate_range(c->detune_cents, 0.0, 25.0, &detune);
        if (err != IPD_OK) {
            return err;
        }
        if (!checked_add_size(total_strings, c->strings_in_course, &total_strings)) {
            return IPD_ERR_LIMIT_EXCEEDED;
        }
        validated[c_idx].freq_hz = c->freq_hz;
        validated[c_idx].strings_in_course = c->strings_in_course;
        validated[c_idx].detune_cents = detune;
    }
    err = ipd_validate_string_count(total_strings);
    if (err != IPD_OK) {
        return err;
    }

    synth = (ipd_santoor_t *)calloc(1u, sizeof(ipd_santoor_t));
    if (synth == NULL) {
        return IPD_ERR_ALLOC;
    }
    synth->strings = (ipd_plucked_string_t *)calloc(total_strings, sizeof(ipd_plucked_string_t));
    synth->courses = (ipd_course_slot_t *)calloc(cfg->num_courses, sizeof(ipd_course_slot_t));
    if (synth->strings == NULL || synth->courses == NULL) {
        free(synth->strings);
        free(synth->courses);
        free(synth);
        return IPD_ERR_ALLOC;
    }

    max_freq = ipd_min_d(sample_rate_hz * 0.45, IPD_MAX_STRING_FREQ_HZ);
    for (c_idx = 0u; c_idx < cfg->num_courses; ++c_idx) {
        const ipd_santoor_course_t *vc = &validated[c_idx];
        size_t n = vc->strings_in_course;
        size_t start = str_cursor;
        size_t i;
        for (i = 0u; i < n; ++i) {
            double offset_cents = 0.0;
            double f;
            ipd_string_params_t sp;
            if (n > 1u) {
                double norm = (double)i / (double)(n - 1u) * 2.0 - 1.0;
                offset_cents = norm * vc->detune_cents;
            }
            f = ipd_clamp_d(vc->freq_hz * ipd_exp2(offset_cents / 1200.0),
                            IPD_MIN_STRING_FREQ_HZ, max_freq);
            memset(&sp, 0, sizeof(sp));
            sp.freq_hz = f;
            sp.decay = 0.9922;
            sp.damping = 0.08;
            sp.pluck_pos = 0.22;
            sp.bend_smoothing_seconds = 0.0;
            sp.has_jawari = 0;
            err = plucked_string_init(
                &synth->strings[str_cursor],
                sample_rate_hz,
                &sp,
                cfg->seed ^ (seed_counter * UINT64_C(0x9e3779b9)));
            if (err != IPD_OK) {
                synth->total_strings = str_cursor;
                synth->num_courses = cfg->num_courses;
                ipd_santoor_destroy(&synth);
                return err;
            }
            ++str_cursor;
            ++seed_counter;
        }
        synth->courses[c_idx].start_idx = start;
        synth->courses[c_idx].count = n;
        synth->courses[c_idx].has_pending_bounce = 0;
        synth->courses[c_idx].pending_bounce_samples = 0u;
        synth->courses[c_idx].pending_bounce_velocity = 0.0;
    }

    synth->total_strings = total_strings;
    synth->num_courses = cfg->num_courses;
    err = modal_body_init_santoor_box(&synth->body, sample_rate_hz, body_res);
    if (err != IPD_OK) {
        ipd_santoor_destroy(&synth);
        return err;
    }

    synth->sample_rate_hz = sample_rate_hz;
    synth->dual_strike_samples = (size_t)ipd_max_d(ipd_round(dual_delay * sample_rate_hz), 1.0);
    synth->dual_strike_ratio = dual_ratio;
    synth->norm_scale = 1.0 / ipd_max_d(ipd_sqrt((double)total_strings), 1.0);
    *out = synth;
    return IPD_OK;
}

ipd_error_t ipd_santoor_create_standard_10(double sample_rate_hz,
                                           double sa_hz,
                                           ipd_santoor_t **out) {
    static const double RATIOS[10] = {
        1.0, 9.0 / 8.0, 5.0 / 4.0, 4.0 / 3.0, 3.0 / 2.0,
        5.0 / 3.0, 15.0 / 8.0, 2.0, 9.0 / 4.0, 5.0 / 2.0
    };
    ipd_santoor_course_t courses[10];
    ipd_santoor_config_t cfg;
    size_t i;

    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (!ipd_isfinite_d(sa_hz)) {
        return IPD_ERR_NON_FINITE_INPUT;
    }
    memset(courses, 0, sizeof(courses));
    for (i = 0u; i < 10u; ++i) {
        courses[i].freq_hz = sa_hz * RATIOS[i];
        courses[i].strings_in_course = 3u;
        courses[i].detune_cents = 3.0;
    }
    cfg = ipd_santoor_default_config();
    cfg.courses = courses;
    cfg.num_courses = 10u;
    return ipd_santoor_create(sample_rate_hz, &cfg, out);
}

ipd_error_t ipd_santoor_clone(const ipd_santoor_t *src, ipd_santoor_t **out) {
    ipd_santoor_t *dst;
    ipd_error_t err;
    size_t i;
    size_t cbytes = 0u;
    if (out == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    dst = (ipd_santoor_t *)calloc(1u, sizeof(ipd_santoor_t));
    if (dst == NULL) {
        return IPD_ERR_ALLOC;
    }
    dst->strings = (ipd_plucked_string_t *)calloc(src->total_strings,
                                                   sizeof(ipd_plucked_string_t));
    dst->courses = (ipd_course_slot_t *)calloc(src->num_courses, sizeof(ipd_course_slot_t));
    if (dst->strings == NULL || dst->courses == NULL) {
        free(dst->strings);
        free(dst->courses);
        free(dst);
        return IPD_ERR_ALLOC;
    }
    for (i = 0u; i < src->total_strings; ++i) {
        err = plucked_string_copy_into(&src->strings[i], &dst->strings[i]);
        if (err != IPD_OK) {
            dst->total_strings = i;
            ipd_santoor_destroy(&dst);
            return err;
        }
    }
    dst->total_strings = src->total_strings;
    dst->num_courses = src->num_courses;
    if (checked_mul_size(src->num_courses, sizeof(ipd_course_slot_t), &cbytes)) {
        memcpy(dst->courses, src->courses, cbytes);
    }
    err = modal_body_copy_into(&src->body, &dst->body);
    if (err != IPD_OK) {
        ipd_santoor_destroy(&dst);
        return err;
    }
    dst->sample_rate_hz = src->sample_rate_hz;
    dst->dual_strike_samples = src->dual_strike_samples;
    dst->dual_strike_ratio = src->dual_strike_ratio;
    dst->norm_scale = src->norm_scale;
    *out = dst;
    return IPD_OK;
}

void ipd_santoor_destroy(ipd_santoor_t **synth) {
    size_t i;
    size_t cbytes = 0u;
    if (synth == NULL || *synth == NULL) {
        return;
    }
    if ((*synth)->strings != NULL) {
        for (i = 0u; i < (*synth)->total_strings; ++i) {
            plucked_string_deinit(&(*synth)->strings[i]);
        }
        free((*synth)->strings);
        (*synth)->strings = NULL;
    }
    if ((*synth)->courses != NULL) {
        if (checked_mul_size((*synth)->num_courses, sizeof(ipd_course_slot_t), &cbytes)) {
            secure_zero_bytes((*synth)->courses, cbytes);
        }
        free((*synth)->courses);
        (*synth)->courses = NULL;
    }
    modal_body_deinit(&(*synth)->body);
    secure_zero_bytes(*synth, sizeof(ipd_santoor_t));
    free(*synth);
    *synth = NULL;
}

size_t ipd_santoor_course_count(const ipd_santoor_t *synth) {
    return synth != NULL ? synth->num_courses : 0u;
}

size_t ipd_santoor_total_strings(const ipd_santoor_t *synth) {
    return synth != NULL ? synth->total_strings : 0u;
}

ipd_error_t ipd_santoor_strike_course(ipd_santoor_t *synth,
                                      size_t course_index,
                                      double velocity) {
    double vel = 0.0;
    ipd_error_t err;
    ipd_course_slot_t *slot;
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_unit_interval(velocity, &vel);
    if (err != IPD_OK) {
        return err;
    }
    if (course_index >= synth->num_courses) {
        return IPD_ERR_OUT_OF_RANGE;
    }
    slot = &synth->courses[course_index];
    for (i = 0u; i < slot->count; ++i) {
        ipd_plucked_string_t *s = &synth->strings[slot->start_idx + i];
        err = plucked_string_pluck_internal(s, vel, 1, 0.24, 1, 0.92);
        if (err != IPD_OK) {
            return err;
        }
        plucked_string_inject_transient_internal(s, 0.22 * vel);
    }
    if (synth->dual_strike_ratio > 0.0 && vel > 0.0) {
        slot->has_pending_bounce = 1;
        slot->pending_bounce_samples = synth->dual_strike_samples;
        slot->pending_bounce_velocity = vel * synth->dual_strike_ratio;
    }
    return IPD_OK;
}

ipd_error_t ipd_santoor_reset(ipd_santoor_t *synth) {
    size_t i;
    if (synth == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    for (i = 0u; i < synth->total_strings; ++i) {
        plucked_string_reset_internal(&synth->strings[i]);
    }
    for (i = 0u; i < synth->num_courses; ++i) {
        synth->courses[i].has_pending_bounce = 0;
        synth->courses[i].pending_bounce_samples = 0u;
        synth->courses[i].pending_bounce_velocity = 0.0;
    }
    modal_body_reset_internal(&synth->body);
    return IPD_OK;
}

double ipd_santoor_process_sample(ipd_santoor_t *synth) {
    size_t c;
    size_t i;
    double sum = 0.0;
    double mixed;
    if (synth == NULL) {
        return 0.0;
    }
    for (c = 0u; c < synth->num_courses; ++c) {
        ipd_course_slot_t *slot = &synth->courses[c];
        if (slot->has_pending_bounce) {
            if (slot->pending_bounce_samples == 0u) {
                double bvel = slot->pending_bounce_velocity;
                for (i = 0u; i < slot->count; ++i) {
                    (void)plucked_string_pluck_internal(
                        &synth->strings[slot->start_idx + i], bvel, 1, 0.18, 1, 0.95);
                }
                slot->has_pending_bounce = 0;
            } else {
                slot->pending_bounce_samples -= 1u;
            }
        }
    }
    for (i = 0u; i < synth->total_strings; ++i) {
        sum += plucked_string_process_internal(&synth->strings[i]);
    }
    mixed = sum * synth->norm_scale * 1.6;
    return ipd_clamp_d(modal_body_process_internal(&synth->body, mixed), -1.0, 1.0);
}

ipd_error_t ipd_santoor_render_block(ipd_santoor_t *synth, double *output, size_t len) {
    size_t i;
    ipd_error_t err;
    if (synth == NULL || output == NULL) {
        return IPD_ERR_NULL_POINTER;
    }
    err = ipd_validate_block_len(len);
    if (err != IPD_OK) {
        return err;
    }
    for (i = 0u; i < len; ++i) {
        output[i] = ipd_santoor_process_sample(synth);
    }
    return IPD_OK;
}

double ipd_santoor_sample_rate_hz(const ipd_santoor_t *synth) {
    return synth != NULL ? synth->sample_rate_hz : 0.0;
}

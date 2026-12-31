/*
 * audio_time_pitch.c — AUD02 Time-Stretching, Pitch-Shifting & Time-Warping (pure ISO C17).
 * ===========================================================================================
 *
 * Self-contained pure ISO C17 implementation (zero <math.h> / -lm, zero external
 * runtime dependencies). Implements:
 * - Self-contained IEEE-754 double-precision math (`sqrt`, `hypot`, `exp`, `ln`,
 *   `sin`/`cos`, `atan`/`atan2`, `floor`, `ceil`, `round`, `wrap_pi`).
 * - Checked arithmetic, `WorkBudget` enforcement (`ATP_MAX_WORK_BUDGET`), FTZ
 *   (`1.0e-30`), `-0.0 -> +0.0` canonicalization, and volatile zero-on-free.
 * - All 11 exact-domain `int64_t`/`uint64_t` Warrant operations.
 * - `O(1)` amortized circular ring buffer (`atp_ring_t`) preventing `O(N^2)` DoS.
 * - Iterative radix-2 Cooley-Tukey FFT/IFFT (`CWE-674` zero recursion).
 * - `atp_wsola_t` per-channel WSOLA time-stretcher with periodic Hann COLA & NCC.
 * - `atp_vocoder_t` STFT Phase-Locked Phase Vocoder with Laroche & Dolson
 *   identity phase-locking, spectral-flux transient phase reset, 16-tap
 *   Hann-windowed sinc resampling, and cepstral-liftering formant preservation.
 * - `atp_processor_t`, canonical 16-bit PCM WAV export, `atp_measure_peak_frequency_hz`,
 *   `atp_varispeed_t`, and piecewise-linear Beat-Sync & Tempo-Ramp warping.
 */
#include "audio_time_pitch.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Pure ISO IEEE-754 Double Math & Numeric Hygiene (Zero <math.h>)    */
/* ================================================================== */

#define ATP_PI           3.14159265358979323846264338327950288
#define ATP_TWO_PI       6.28318530717958647692528676655900577
#define ATP_HALF_PI      1.57079632679489661923132169163975144
#define ATP_FRAC_PI_6    0.52359877559829887307710723054658381
#define ATP_TAN_PI_12    0.26794919243112270647255365849412763
#define ATP_SQRT3        1.73205080756887729352744634150587237
#define ATP_FRAC_1_SQRT2 0.70710678118654752440084436210484904
#define ATP_SQRT_TWO     1.41421356237309504880168872420969808
#define ATP_INV_PIO2     0.63661977236758134307553505349005745
#define ATP_PIO2_1       1.57079632673412561417
#define ATP_PIO2_2       6.07710050650619224932e-11
#define ATP_PIO2_3       2.02226624879595063154e-21
#define ATP_LN2          0.69314718055994530941723212145817657
#define ATP_LN2_HI       0.69314718036912381649
#define ATP_LN2_LO       1.90821492927058770002e-10
#define ATP_INV_LN2      1.44269504088896340736

#define ATP_SINC_HALF_TAPS   ((size_t)8u)
#define ATP_MAX_PV_STRETCH   (ATP_MAX_TIME_RATIO * 4.0)
#define ATP_COLA_NORM_FLOOR  1.0e-3
#define ATP_MAX_ALLOC_BYTES  ((size_t)268435456u)

static int d_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double d_abs(double x) {
    if (x == 0.0) {
        return 0.0;
    }
    return x < 0.0 ? -x : x;
}

static int d_is_subnormal(double x) {
    return d_isfinite(x) && (x != 0.0) && (d_abs(x) < DBL_MIN);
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
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < ATP_SUBNORMAL_THRESHOLD) {
        return 0.0;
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

static double d_ceil(double x) {
    double f = d_floor(x);
    if (!d_isfinite(x)) {
        return x;
    }
    if (f < x) {
        return f + 1.0;
    }
    return f == 0.0 ? 0.0 : f;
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
        /* Direct 2^k * exp(r) reduction: no 1.0 + expm1 cancellation (F9). */
        double kf = d_round(x * ATP_INV_LN2);
        int k = (int)kf;
        double r = (x - kf * ATP_LN2_HI) - kf * ATP_LN2_LO;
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

static double d_pow2(double x) {
    if (!d_isfinite(x)) {
        return x;
    }
    if (x == 0.0) {
        return 1.0;
    }
    return d_exp(x * ATP_LN2);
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
    while (m < ATP_FRAC_1_SQRT2) {
        m *= 2.0;
        --k;
    }
    while (m >= ATP_SQRT_TWO) {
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
    return 2.0 * sum + (double)k * ATP_LN2;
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

static double d_hypot(double x, double y) {
    double ax = d_abs(x);
    double ay = d_abs(y);
    double hi;
    double lo;
    double ratio;
    if (!d_isfinite(ax) || !d_isfinite(ay)) {
        return DBL_MAX;
    }
    hi = ax > ay ? ax : ay;
    lo = ax < ay ? ax : ay;
    if (hi == 0.0) {
        return 0.0;
    }
    ratio = lo / hi;
    return hi * d_sqrt(1.0 + ratio * ratio);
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
        int64_t turns = (int64_t)(x / ATP_TWO_PI);
        x -= (double)turns * ATP_TWO_PI;
    }
    kf = d_round(x * ATP_INV_PIO2);
    k = (int64_t)kf;
    r = ((x - kf * ATP_PIO2_1) - kf * ATP_PIO2_2) - kf * ATP_PIO2_3;
    if (r > ATP_HALF_PI) {
        r -= ATP_HALF_PI;
        k += 1;
    } else if (r < -ATP_HALF_PI) {
        r += ATP_HALF_PI;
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

static double d_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    d_sincos(x, &s, &c);
    return s;
}

static double d_cos(double x) {
    double s = 0.0;
    double c = 1.0;
    d_sincos(x, &s, &c);
    return c;
}

static double d_atan(double x) {
    int neg = 0;
    int inv = 0;
    int shifted = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;
    if (!d_isfinite(x)) {
        return 0.0;
    }
    if (x == 0.0) {
        return 0.0;
    }
    u = x;
    if (u < 0.0) {
        neg = 1;
        u = -u;
    }
    if (u > 1.0) {
        inv = 1;
        u = 1.0 / u;
    }
    if (u > ATP_TAN_PI_12) {
        shifted = 1;
        u = (u * ATP_SQRT3 - 1.0) / (u + ATP_SQRT3);
    }
    u2 = u * u;
    term = u;
    for (i = 0; i < 14; ++i) {
        double add = term / (double)(2 * i + 1);
        sum = (i & 1) ? (sum - add) : (sum + add);
        term *= u2;
    }
    if (shifted) {
        sum += ATP_FRAC_PI_6;
    }
    if (inv) {
        sum = ATP_HALF_PI - sum;
    }
    return neg ? -sum : sum;
}

static double d_atan2(double y, double x) {
    double ax = d_abs(x);
    double ay = d_abs(y);
    double angle;
    if (!d_isfinite(x) || !d_isfinite(y)) {
        return 0.0;
    }
    if (ax == 0.0 && ay == 0.0) {
        return 0.0;
    }
    if (ax == 0.0 || ay > 1.0e15 * ax) {
        return y >= 0.0 ? ATP_HALF_PI : -ATP_HALF_PI;
    }
    angle = d_atan(y / x);
    if (x < 0.0) {
        if (y >= 0.0) {
            return angle + ATP_PI;
        }
        return angle - ATP_PI;
    }
    return angle;
}

static double wrap_pi(double angle) {
    double a = angle + ATP_PI;
    double q = d_floor(a / ATP_TWO_PI);
    double r = a - q * ATP_TWO_PI;
    if (r < 0.0) {
        r += ATP_TWO_PI;
    } else if (r >= ATP_TWO_PI) {
        r -= ATP_TWO_PI;
    }
    r -= ATP_PI;
    if (r == -ATP_PI) {
        r = ATP_PI;
    }
    return r;
}

/* ================================================================== */
/* Checked Arithmetic, Memory Hygiene & Error Strings                 */
/* ================================================================== */

void atp_volatile_zero(void *ptr, size_t len_bytes) {
    volatile unsigned char *vp;
    size_t i;
    if (ptr == NULL || len_bytes == 0u) {
        return;
    }
    vp = (volatile unsigned char *)ptr;
    for (i = 0u; i < len_bytes; ++i) {
        vp[i] = 0u;
    }
}

const char *atp_error_str(atp_error_t err) {
    switch (err) {
        case ATP_OK: return "ok";
        case ATP_ERR_NON_FINITE_INPUT: return "non-finite input";
        case ATP_ERR_SUBNORMAL_INPUT: return "subnormal input";
        case ATP_ERR_OUT_OF_RANGE: return "parameter or sample out of range";
        case ATP_ERR_ZERO_DIVISION: return "zero divisor";
        case ATP_ERR_ZERO_DIMENSION: return "zero dimension";
        case ATP_ERR_INVALID_PARAMETER: return "invalid parameter";
        case ATP_ERR_LIMIT_EXCEEDED: return "limit exceeded";
        case ATP_ERR_CHECKED_OVERFLOW: return "checked arithmetic overflow";
        case ATP_ERR_SHAPE_MISMATCH: return "audio buffer shape mismatch";
        case ATP_ERR_NON_FINITE_OUTPUT: return "non-finite DSP output";
        case ATP_ERR_PCM_EXPORT_ERROR: return "PCM WAV export failed";
        case ATP_ERR_NULL_POINTER: return "null pointer";
        case ATP_ERR_ALIASING: return "aliased buffers";
        case ATP_ERR_ALLOC: return "allocation failed";
        default: return "unknown error";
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
    if (a != 0u && b > UINT64_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static int checked_add_u64(uint64_t a, uint64_t b, uint64_t *out) {
    if (UINT64_MAX - a < b) {
        return 0;
    }
    *out = a + b;
    return 1;
}

static void *checked_calloc(size_t count, size_t elem_size) {
    size_t total = 0u;
    size_t n = count == 0u ? 1u : count;
    if (!checked_mul_size(n, elem_size, &total) || total > ATP_MAX_ALLOC_BYTES) {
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

static int is_power_of_two_size(size_t n) {
    return n != 0u && (n & (n - 1u)) == 0u;
}

static int is_valid_window(atp_window_type_t w) {
    return w == ATP_WINDOW_RECTANGULAR ||
           w == ATP_WINDOW_HAMMING ||
           w == ATP_WINDOW_HANN ||
           w == ATP_WINDOW_BLACKMAN;
}

static int is_valid_mode(atp_mode_t m) {
    return m == ATP_MODE_WSOLA || m == ATP_MODE_PHASE_VOCODER;
}

static size_t size_min(size_t a, size_t b) {
    return a < b ? a : b;
}

static size_t size_max(size_t a, size_t b) {
    return a > b ? a : b;
}

static size_t size_abs_diff(size_t a, size_t b) {
    return a >= b ? (a - b) : (b - a);
}

void atp_buffer_free(atp_buffer_t *buf) {
    if (buf == NULL) {
        return;
    }
    if (buf->samples != NULL && buf->len > 0u) {
        atp_volatile_zero(buf->samples, buf->len * sizeof(double));
    }
    free(buf->samples);
    buf->samples = NULL;
    buf->len = 0u;
    buf->frames = 0u;
    buf->channels = 0u;
}

void atp_wav_bytes_free(atp_wav_bytes_t *wav) {
    if (wav == NULL) {
        return;
    }
    if (wav->data != NULL && wav->len > 0u) {
        atp_volatile_zero(wav->data, wav->len);
    }
    free(wav->data);
    wav->data = NULL;
    wav->len = 0u;
}

/* ================================================================== */
/* WorkBudget & Validation                                            */
/* ================================================================== */

atp_error_t atp_work_budget_init(atp_work_budget_t *budget, uint64_t limit) {
    if (budget == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (limit > ATP_MAX_WORK_BUDGET) {
        budget->remaining = 0u;
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    budget->remaining = limit;
    return ATP_OK;
}

atp_error_t atp_work_budget_default(atp_work_budget_t *budget) {
    return atp_work_budget_init(budget, ATP_MAX_WORK_BUDGET);
}

uint64_t atp_work_budget_remaining(const atp_work_budget_t *budget) {
    if (budget == NULL) {
        return 0u;
    }
    return budget->remaining;
}

atp_error_t atp_work_budget_charge(atp_work_budget_t *budget, uint64_t cost) {
    if (budget == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (cost > budget->remaining) {
        budget->remaining = 0u; /* latch: an exhausted budget stays exhausted */
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    budget->remaining -= cost;
    return ATP_OK;
}

/* Deterministic pre-check: fail (and latch) BEFORE any large allocation. */
static atp_error_t budget_precheck(atp_work_budget_t *budget, uint64_t cost) {
    if (budget == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (cost > budget->remaining) {
        budget->remaining = 0u;
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    return ATP_OK;
}

atp_error_t atp_validate_finite_non_subnormal(double value, double *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (!d_isfinite(value)) {
        return ATP_ERR_NON_FINITE_INPUT;
    }
    if (d_is_subnormal(value)) {
        return ATP_ERR_SUBNORMAL_INPUT;
    }
    *out = (value == 0.0) ? 0.0 : value;
    return ATP_OK;
}

atp_error_t atp_validate_sample_rate(double sample_rate_hz, double *out) {
    double rate = 0.0;
    atp_error_t err;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_finite_non_subnormal(sample_rate_hz, &rate);
    if (err != ATP_OK) {
        return err;
    }
    if (rate == 0.0) {
        return ATP_ERR_ZERO_DIVISION;
    }
    if (rate < ATP_MIN_SAMPLE_RATE_HZ || rate > ATP_MAX_SAMPLE_RATE_HZ) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = rate;
    return ATP_OK;
}

atp_error_t atp_validate_channels(size_t channels, size_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (channels == 0u) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (channels > ATP_MAX_CHANNELS) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out = channels;
    return ATP_OK;
}

atp_error_t atp_validate_time_ratio(double ratio, double *out) {
    double r = 0.0;
    atp_error_t err;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_finite_non_subnormal(ratio, &r);
    if (err != ATP_OK) {
        return err;
    }
    if (r == 0.0) {
        return ATP_ERR_ZERO_DIVISION;
    }
    if (r < ATP_MIN_TIME_RATIO || r > ATP_MAX_TIME_RATIO) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = r;
    return ATP_OK;
}

atp_error_t atp_validate_pitch_semitones(double semitones, double *out) {
    double s = 0.0;
    atp_error_t err;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_finite_non_subnormal(semitones, &s);
    if (err != ATP_OK) {
        return err;
    }
    if (s < ATP_MIN_PITCH_SEMITONES || s > ATP_MAX_PITCH_SEMITONES) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = s;
    return ATP_OK;
}

atp_error_t atp_validate_frame_size(size_t frame_size, size_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (frame_size == 0u) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (frame_size > ATP_MAX_FRAME_SIZE) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (frame_size < ATP_MIN_FRAME_SIZE) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    if (!is_power_of_two_size(frame_size)) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    *out = frame_size;
    return ATP_OK;
}

atp_error_t atp_validate_search_window(size_t search_window, size_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (search_window > ATP_MAX_SEARCH_WINDOW) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out = search_window;
    return ATP_OK;
}

atp_error_t atp_validate_transient_threshold(double threshold, double *out) {
    double t = 0.0;
    atp_error_t err;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_finite_non_subnormal(threshold, &t);
    if (err != ATP_OK) {
        return err;
    }
    if (t < ATP_MIN_TRANSIENT_THRESHOLD || t > ATP_MAX_TRANSIENT_THRESHOLD) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = t;
    return ATP_OK;
}

static atp_error_t checked_projected_frames(size_t frames,
                                            double scale,
                                            double max_scale,
                                            size_t max_frames,
                                            size_t *out) {
    uint64_t in_u64;
    uint64_t max_scale_ceil;
    uint64_t worst;
    double scaled_f;
    uint64_t out_u64;
    if (!d_isfinite(scale) || d_is_subnormal(scale) || scale <= 0.0 || scale > max_scale) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    if (frames > max_frames) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    in_u64 = (uint64_t)frames;
    max_scale_ceil = (uint64_t)d_ceil(max_scale);
    if (!checked_mul_u64(in_u64, max_scale_ceil, &worst)) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    scaled_f = (double)in_u64 * scale;
    if (!d_isfinite(scaled_f) || scaled_f < 0.0 || scaled_f > 18446744073709551615.0) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    out_u64 = (uint64_t)d_ceil(scaled_f);
    if (out_u64 > (uint64_t)ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (out_u64 > (uint64_t)SIZE_MAX) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    *out = (size_t)out_u64;
    return ATP_OK;
}

atp_error_t atp_checked_output_frames(size_t input_frames, double ratio, size_t *out) {
    double r = 0.0;
    atp_error_t err;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_time_ratio(ratio, &r);
    if (err != ATP_OK) {
        return err;
    }
    return checked_projected_frames(input_frames, r, ATP_MAX_TIME_RATIO, ATP_MAX_INPUT_FRAMES, out);
}

atp_error_t atp_checked_output_frames_u64(uint64_t input_frames,
                                          uint64_t ratio_milli,
                                          uint64_t *out) {
    uint64_t prod = 0u;
    uint64_t sum = 0u;
    uint64_t ceil_div;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (ratio_milli == 0u) {
        return ATP_ERR_ZERO_DIVISION;
    }
    if (ratio_milli < 250u || ratio_milli > 4000u) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    if (input_frames > (uint64_t)ATP_MAX_INPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (!checked_mul_u64(input_frames, ratio_milli, &prod) ||
        !checked_add_u64(prod, 999u, &sum)) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    ceil_div = sum / 1000u;
    if (ceil_div > (uint64_t)ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out = ceil_div;
    return ATP_OK;
}

atp_error_t atp_checked_interleaved_len(size_t frames, size_t channels, size_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (!checked_mul_size(frames, channels, out)) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    return ATP_OK;
}

atp_error_t atp_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return ATP_ERR_NON_FINITE_OUTPUT;
    }
    *out = flush_denormal_unchecked(x);
    return ATP_OK;
}

atp_error_t atp_canonicalize_input_sample(double x, double *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return ATP_ERR_NON_FINITE_INPUT;
    }
    if (d_abs(x) > ATP_MAX_SAMPLE_AMPLITUDE) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = flush_denormal_unchecked(x);
    return ATP_OK;
}

atp_error_t atp_canonicalize_output_sample(double x, double *out) {
    double bounded;
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (!d_isfinite(x)) {
        return ATP_ERR_NON_FINITE_OUTPUT;
    }
    bounded = d_clamp(x, -ATP_MAX_SAMPLE_AMPLITUDE, ATP_MAX_SAMPLE_AMPLITUDE);
    *out = flush_denormal_unchecked(bounded);
    return ATP_OK;
}

/* ================================================================== */
/* All 11 Exact-Domain Warrant Operations                             */
/* ================================================================== */

atp_error_t atp_warrant_validate_sample_rate(int64_t rate_hz, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (rate_hz == 0) {
        return ATP_ERR_ZERO_DIVISION;
    }
    if (rate_hz < 8000 || rate_hz > 384000) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = rate_hz;
    return ATP_OK;
}

atp_error_t atp_warrant_validate_channels(int64_t channels, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (channels == 0) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (channels > 16) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (channels < 0) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = channels;
    return ATP_OK;
}

atp_error_t atp_warrant_validate_time_ratio_milli(int64_t ratio_milli, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (ratio_milli == 0) {
        return ATP_ERR_ZERO_DIVISION;
    }
    if (ratio_milli < 250 || ratio_milli > 4000) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = ratio_milli;
    return ATP_OK;
}

atp_error_t atp_warrant_validate_pitch_milli(int64_t semitones_milli, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (semitones_milli < -24000 || semitones_milli > 24000) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = semitones_milli;
    return ATP_OK;
}

atp_error_t atp_warrant_validate_frame_size(int64_t frame_size, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (frame_size == 0) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (frame_size > 8192) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (frame_size < 64) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    *out = frame_size;
    return ATP_OK;
}

atp_error_t atp_warrant_validate_search_window(int64_t window, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (window < 0) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    if (window > 1024) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out = window;
    return ATP_OK;
}

atp_error_t atp_warrant_validate_input_frames(int64_t frames, int64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (frames < 0) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    if (frames > 1048576) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out = frames;
    return ATP_OK;
}

atp_error_t atp_warrant_checked_output_frames(uint64_t input_frames,
                                                  uint64_t ratio_milli,
                                                  uint64_t *out) {
    return atp_checked_output_frames_u64(input_frames, ratio_milli, out);
}

atp_error_t atp_warrant_charge_work_budget(uint64_t remaining,
                                               uint64_t cost,
                                               uint64_t *out) {
    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (cost > remaining) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out = remaining - cost;
    return ATP_OK;
}

int64_t atp_warrant_clamp_sample_micro(int64_t sample_micro) {
    if (sample_micro > 1000000) {
        return 1000000;
    }
    if (sample_micro < -1000000) {
        return -1000000;
    }
    return sample_micro;
}

uint64_t atp_warrant_flush_subnormal_abs(uint64_t abs_scaled, uint64_t threshold) {
    return abs_scaled < threshold ? UINT64_C(0) : abs_scaled;
}

/* ================================================================== */
/* Internal Growable Array & Circular Ring Buffer (`O(1)` pop_front)  */
/* ================================================================== */

typedef struct {
    double *data;
    size_t len;
    size_t cap;
} atp_vec_t;

static void vec_init(atp_vec_t *v) {
    v->data = NULL;
    v->len = 0u;
    v->cap = 0u;
}

static void vec_free(atp_vec_t *v) {
    if (v == NULL) {
        return;
    }
    if (v->data != NULL && v->cap > 0u) {
        atp_volatile_zero(v->data, v->cap * sizeof(double));
    }
    free(v->data);
    v->data = NULL;
    v->len = 0u;
    v->cap = 0u;
}

static int vec_reserve(atp_vec_t *v, size_t needed) {
    size_t new_cap;
    size_t bytes = 0u;
    double *p;
    if (needed <= v->cap) {
        return 1;
    }
    new_cap = v->cap == 0u ? 256u : v->cap;
    while (new_cap < needed) {
        if (!checked_mul_size(new_cap, 2u, &new_cap)) {
            new_cap = needed;
            break;
        }
    }
    if (!checked_mul_size(new_cap, sizeof(double), &bytes) || bytes > ATP_MAX_ALLOC_BYTES) {
        return 0;
    }
    p = (double *)realloc(v->data, bytes);
    if (p == NULL) {
        return 0;
    }
    v->data = p;
    v->cap = new_cap;
    return 1;
}

static int vec_push(atp_vec_t *v, double val) {
    if (!vec_reserve(v, v->len + 1u)) {
        return 0;
    }
    v->data[v->len++] = val;
    return 1;
}

typedef struct {
    double *data;
    size_t cap;
    size_t head;
    size_t len;
} atp_ring_t;

static void ring_init(atp_ring_t *r) {
    r->data = NULL;
    r->cap = 0u;
    r->head = 0u;
    r->len = 0u;
}

static void ring_free(atp_ring_t *r) {
    if (r == NULL) {
        return;
    }
    if (r->data != NULL && r->cap > 0u) {
        atp_volatile_zero(r->data, r->cap * sizeof(double));
    }
    free(r->data);
    r->data = NULL;
    r->cap = 0u;
    r->head = 0u;
    r->len = 0u;
}

static void ring_clear(atp_ring_t *r) {
    r->head = 0u;
    r->len = 0u;
}

static double ring_at(const atp_ring_t *r, size_t idx) {
    size_t pos = r->head + idx;
    if (pos >= r->cap) {
        pos -= r->cap;
    }
    return r->data[pos];
}

static int ring_reserve(atp_ring_t *r, size_t needed) {
    size_t new_cap;
    double *new_buf;
    size_t i;
    if (needed <= r->cap) {
        return 1;
    }
    new_cap = r->cap == 0u ? 1024u : r->cap;
    while (new_cap < needed) {
        size_t doubled = 0u;
        if (!checked_mul_size(new_cap, 2u, &doubled)) {
            new_cap = needed;
            break;
        }
        new_cap = doubled;
    }
    if (new_cap < needed) {
        new_cap = needed;
    }
    new_buf = (double *)checked_calloc(new_cap, sizeof(double));
    if (new_buf == NULL) {
        return 0;
    }
    for (i = 0u; i < r->len; ++i) {
        new_buf[i] = ring_at(r, i);
    }
    if (r->data != NULL && r->cap > 0u) {
        atp_volatile_zero(r->data, r->cap * sizeof(double));
    }
    free(r->data);
    r->data = new_buf;
    r->cap = new_cap;
    r->head = 0u;
    return 1;
}

static int ring_push_back(atp_ring_t *r, double val) {
    size_t tail;
    if (r->len == r->cap) {
        if (!ring_reserve(r, r->len + 1u)) {
            return 0;
        }
    }
    tail = r->head + r->len;
    if (tail >= r->cap) {
        tail -= r->cap;
    }
    r->data[tail] = val;
    r->len += 1u;
    return 1;
}

static void ring_pop_front_n(atp_ring_t *r, size_t n) {
    size_t drop = size_min(n, r->len);
    if (drop == 0u) {
        return;
    }
    r->head = (r->head + drop) % r->cap;
    r->len -= drop;
    if (r->len == 0u) {
        r->head = 0u;
    }
}

static int ring_extend_zeros(atp_ring_t *r, size_t count) {
    size_t needed = 0u;
    size_t i;
    if (!checked_add_size(r->len, count, &needed) || !ring_reserve(r, needed)) {
        return 0;
    }
    for (i = 0u; i < count; ++i) {
        if (!ring_push_back(r, 0.0)) {
            return 0;
        }
    }
    return 1;
}

static int ring_clone(atp_ring_t *dst, const atp_ring_t *src) {
    size_t i;
    size_t cap = src->len > 0u ? src->len : 64u;
    ring_init(dst);
    dst->data = (double *)checked_calloc(cap, sizeof(double));
    if (dst->data == NULL) {
        return 0;
    }
    dst->cap = cap;
    dst->head = 0u;
    dst->len = src->len;
    for (i = 0u; i < src->len; ++i) {
        dst->data[i] = ring_at(src, i);
    }
    return 1;
}

/* ================================================================== */
/* Shared Interleave / Deinterleave & Config Default Helpers          */
/* ================================================================== */

static atp_error_t deinterleave_and_validate(const double *input,
                                             size_t input_len,
                                             size_t channels,
                                             atp_work_budget_t *budget,
                                             atp_vec_t *planar,
                                             size_t *out_frames) {
    size_t frames;
    size_t f;
    size_t c;
    atp_error_t err;
    if (channels == 0u) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (input_len > 0u && input == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (input_len % channels != 0u) {
        return ATP_ERR_SHAPE_MISMATCH;
    }
    frames = input_len / channels;
    if (frames > ATP_MAX_INPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (channels > ATP_MAX_CHANNELS) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    /* Linear scan cost is deterministic: frames + frames * channels. */
    err = budget_precheck(budget, (uint64_t)frames * ((uint64_t)channels + 1u));
    if (err != ATP_OK) {
        return err;
    }
    for (c = 0u; c < channels; ++c) {
        vec_init(&planar[c]);
        if (frames > 0u && !vec_reserve(&planar[c], frames)) {
            for (f = 0u; f <= c; ++f) {
                vec_free(&planar[f]);
            }
            return ATP_ERR_ALLOC;
        }
    }
    for (f = 0u; f < frames; ++f) {
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) {
            for (c = 0u; c < channels; ++c) {
                vec_free(&planar[c]);
            }
            return err;
        }
        for (c = 0u; c < channels; ++c) {
            double s = 0.0;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) {
                for (f = 0u; f < channels; ++f) {
                    vec_free(&planar[f]);
                }
                return err;
            }
            err = atp_canonicalize_input_sample(input[f * channels + c], &s);
            if (err != ATP_OK) {
                for (f = 0u; f < channels; ++f) {
                    vec_free(&planar[f]);
                }
                return err;
            }
            planar[c].data[planar[c].len++] = s;
        }
    }
    *out_frames = frames;
    return ATP_OK;
}

static atp_error_t interleave_canonical_output(const atp_vec_t *planar,
                                               size_t frames,
                                               size_t channels,
                                               atp_work_budget_t *budget,
                                               atp_buffer_t *out_buf) {
    size_t total_samples = 0u;
    double *samples = NULL;
    size_t f;
    size_t c;
    atp_error_t err;

    if (out_buf == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (frames > ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    err = atp_checked_interleaved_len(frames, channels, &total_samples);
    if (err != ATP_OK) {
        return err;
    }
    if (total_samples == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = channels;
        return ATP_OK;
    }
    samples = (double *)checked_calloc(total_samples, sizeof(double));
    if (samples == NULL) {
        return ATP_ERR_ALLOC;
    }
    for (f = 0u; f < frames; ++f) {
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) {
            atp_volatile_zero(samples, total_samples * sizeof(double));
            free(samples);
            return err;
        }
        for (c = 0u; c < channels; ++c) {
            double v = 0.0;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) {
                atp_volatile_zero(samples, total_samples * sizeof(double));
                free(samples);
                return err;
            }
            if (f >= planar[c].len) {
                atp_volatile_zero(samples, total_samples * sizeof(double));
                free(samples);
                return ATP_ERR_SHAPE_MISMATCH;
            }
            err = atp_canonicalize_output_sample(planar[c].data[f], &v);
            if (err != ATP_OK) {
                atp_volatile_zero(samples, total_samples * sizeof(double));
                free(samples);
                return err;
            }
            samples[f * channels + c] = v;
        }
    }
    out_buf->samples = samples;
    out_buf->len = total_samples;
    out_buf->frames = frames;
    out_buf->channels = channels;
    return ATP_OK;
}

atp_wsola_config_t atp_wsola_config_default(void) {
    atp_wsola_config_t cfg;
    cfg.sample_rate_hz = 48000.0;
    cfg.channels = 1u;
    cfg.time_ratio = 1.0;
    cfg.frame_size = 1024u;
    cfg.search_window = 256u;
    return cfg;
}

atp_vocoder_config_t atp_vocoder_config_default(void) {
    atp_vocoder_config_t cfg;
    cfg.sample_rate_hz = 48000.0;
    cfg.channels = 1u;
    cfg.time_ratio = 1.0;
    cfg.pitch_semitones = 0.0;
    cfg.frame_size = 1024u;
    cfg.window = ATP_WINDOW_HANN;
    cfg.phase_locking = true;
    cfg.transient_reset = true;
    cfg.transient_threshold = 2.5;
    cfg.preserve_formants = false;
    cfg.formant_lifter_order = 0u;
    return cfg;
}

atp_config_t atp_config_default(void) {
    atp_config_t cfg;
    cfg.mode = ATP_MODE_WSOLA;
    cfg.sample_rate_hz = 48000.0;
    cfg.channels = 1u;
    cfg.time_ratio = 1.0;
    cfg.pitch_semitones = 0.0;
    cfg.frame_size = 1024u;
    cfg.search_window = 256u;
    cfg.window = ATP_WINDOW_HANN;
    cfg.phase_locking = true;
    cfg.transient_reset = true;
    cfg.transient_threshold = 2.5;
    cfg.preserve_formants = false;
    cfg.formant_lifter_order = 0u;
    return cfg;
}

atp_varispeed_config_t atp_varispeed_config_default(void) {
    atp_varispeed_config_t cfg;
    cfg.sample_rate_hz = 48000.0;
    cfg.channels = 1u;
    cfg.speed_ratio = 1.0;
    return cfg;
}

atp_tempo_ramp_config_t atp_tempo_ramp_config_default(void) {
    atp_tempo_ramp_config_t cfg;
    cfg.mode = ATP_MODE_WSOLA;
    cfg.sample_rate_hz = 48000.0;
    cfg.channels = 1u;
    cfg.start_time_ratio = 1.0;
    cfg.end_time_ratio = 1.0;
    cfg.pitch_semitones = 0.0;
    cfg.frame_size = 1024u;
    cfg.search_window = 256u;
    cfg.window = ATP_WINDOW_HANN;
    cfg.phase_locking = true;
    cfg.transient_reset = true;
    cfg.transient_threshold = 2.5;
    cfg.preserve_formants = false;
    cfg.formant_lifter_order = 0u;
    return cfg;
}

/* ================================================================== */
/* Self-Contained Iterative Radix-2 FFT / IFFT                        */
/* ================================================================== */

typedef struct {
    size_t n;
    double *cos_tbl;
    double *sin_tbl;
} atp_fft_plan_t;

static void fft_plan_free(atp_fft_plan_t *plan) {
    if (plan == NULL) {
        return;
    }
    if (plan->cos_tbl != NULL && plan->n > 0u) {
        atp_volatile_zero(plan->cos_tbl, (plan->n / 2u) * sizeof(double));
    }
    if (plan->sin_tbl != NULL && plan->n > 0u) {
        atp_volatile_zero(plan->sin_tbl, (plan->n / 2u) * sizeof(double));
    }
    free(plan->cos_tbl);
    free(plan->sin_tbl);
    plan->cos_tbl = NULL;
    plan->sin_tbl = NULL;
    plan->n = 0u;
}

static atp_error_t fft_plan_init(atp_fft_plan_t *plan, size_t n) {
    size_t half;
    size_t k;
    double nf;
    if (plan == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    plan->n = 0u;
    plan->cos_tbl = NULL;
    plan->sin_tbl = NULL;
    if (n == 0u) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (n > ATP_MAX_FRAME_SIZE) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (!is_power_of_two_size(n) || n < 2u) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    half = n / 2u;
    plan->cos_tbl = (double *)checked_calloc(half, sizeof(double));
    plan->sin_tbl = (double *)checked_calloc(half, sizeof(double));
    if (plan->cos_tbl == NULL || plan->sin_tbl == NULL) {
        fft_plan_free(plan);
        return ATP_ERR_ALLOC;
    }
    nf = (double)n;
    for (k = 0u; k < half; ++k) {
        double angle = ATP_TWO_PI * (double)k / nf;
        d_sincos(angle, &plan->sin_tbl[k], &plan->cos_tbl[k]);
    }
    plan->n = n;
    return ATP_OK;
}

/* Deterministic charge count of fft_exec_inplace for a valid power-of-two n. */
static uint64_t fft_exec_cost(size_t n, int inverse) {
    uint64_t stages = 0u;
    size_t m;
    for (m = n; m > 1u; m >>= 1u) {
        ++stages;
    }
    return ((uint64_t)n - 1u) + ((uint64_t)n - 1u) + ((uint64_t)n / 2u) * stages +
           (inverse ? (uint64_t)n : 0u);
}

static atp_error_t fft_exec_inplace(const atp_fft_plan_t *plan,
                                    double *re,
                                    double *im,
                                    int inverse,
                                    atp_work_budget_t *budget) {
    size_t n = plan->n;
    size_t i;
    size_t j = 0u;
    size_t len;
    atp_error_t err;

    for (i = 1u; i < n; ++i) {
        size_t bit = n >> 1u;
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) {
            return err;
        }
        while ((j & bit) != 0u) {
            j ^= bit;
            bit >>= 1u;
        }
        j ^= bit;
        if (i < j) {
            double tr = re[i];
            double ti = im[i];
            re[i] = re[j];
            im[i] = im[j];
            re[j] = tr;
            im[j] = ti;
        }
    }

    for (len = 2u; len <= n; len <<= 1u) {
        size_t half = len >> 1u;
        size_t stride = n / len;
        for (i = 0u; i < n; i += len) {
            size_t k;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) {
                return err;
            }
            for (k = 0u; k < half; ++k) {
                size_t idx = k * stride;
                double w_re = plan->cos_tbl[idx];
                double w_im = inverse ? plan->sin_tbl[idx] : -plan->sin_tbl[idx];
                size_t p = i + k;
                size_t q = p + half;
                double u_re = re[p];
                double u_im = im[p];
                double t_re = re[q] * w_re - im[q] * w_im;
                double t_im = re[q] * w_im + im[q] * w_re;
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) {
                    return err;
                }
                re[p] = u_re + t_re;
                im[p] = u_im + t_im;
                re[q] = u_re - t_re;
                im[q] = u_im - t_im;
            }
        }
    }

    if (inverse) {
        double inv_n = 1.0 / (double)n;
        for (i = 0u; i < n; ++i) {
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) {
                return err;
            }
            re[i] *= inv_n;
            im[i] *= inv_n;
        }
    }

    for (i = 0u; i < n; ++i) {
        if (!d_isfinite(re[i]) || !d_isfinite(im[i])) {
            return ATP_ERR_NON_FINITE_OUTPUT;
        }
    }
    return ATP_OK;
}

static atp_error_t fft_public_common(size_t n,
                                     const double *in_re,
                                     const double *in_im,
                                     double *out_re,
                                     double *out_im,
                                     int inverse,
                                     atp_work_budget_t *budget) {
    atp_fft_plan_t plan;
    size_t i;
    size_t bytes = 0u;
    uint64_t cost;
    atp_error_t err;

    if (in_re == NULL || out_re == NULL || out_im == NULL || budget == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    /* Shape checks (no allocation yet). */
    if (n == 0u) {
        return ATP_ERR_ZERO_DIMENSION;
    }
    if (n > ATP_MAX_FRAME_SIZE) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (!is_power_of_two_size(n) || n < 2u) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    /* Reject EVERY input/output overlap (including exact in-place). */
    bytes = n * sizeof(double);
    if (slices_overlap(in_re, bytes, out_re, bytes) ||
        slices_overlap(in_re, bytes, out_im, bytes) ||
        slices_overlap(in_im, bytes, out_re, bytes) ||
        slices_overlap(in_im, bytes, out_im, bytes) ||
        slices_overlap(out_re, bytes, out_im, bytes)) {
        return ATP_ERR_ALIASING;
    }
    /* Deterministic work: copy n + bit-reversal (n-1) + group charges (n-1)
     * + butterflies (n/2 * log2 n) + inverse scaling (n). */
    cost = (uint64_t)n + fft_exec_cost(n, inverse);
    err = budget_precheck(budget, cost);
    if (err != ATP_OK) {
        return err;
    }
    err = fft_plan_init(&plan, n);
    if (err != ATP_OK) {
        return err;
    }
    for (i = 0u; i < n; ++i) {
        double r_val = in_re[i];
        double i_val = in_im != NULL ? in_im[i] : 0.0;
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) {
            fft_plan_free(&plan);
            return err;
        }
        if (!d_isfinite(r_val) || !d_isfinite(i_val)) {
            fft_plan_free(&plan);
            return ATP_ERR_NON_FINITE_INPUT;
        }
        out_re[i] = r_val;
        out_im[i] = i_val;
    }
    err = fft_exec_inplace(&plan, out_re, out_im, inverse, budget);
    fft_plan_free(&plan);
    return err;
}

atp_error_t atp_fft_forward(size_t n,
                            const double *in_re,
                            const double *in_im,
                            double *out_re,
                            double *out_im,
                            atp_work_budget_t *budget) {
    return fft_public_common(n, in_re, in_im, out_re, out_im, 0, budget);
}

atp_error_t atp_fft_inverse(size_t n,
                            const double *in_re,
                            const double *in_im,
                            double *out_re,
                            double *out_im,
                            atp_work_budget_t *budget) {
    return fft_public_common(n, in_re, in_im, out_re, out_im, 1, budget);
}

/* ================================================================== */
/* Windowing & Piecewise-Linear Warp Schedule Helpers                 */
/* ================================================================== */

static void fill_periodic_window(atp_window_type_t wtype, size_t n, double *win) {
    double nf = (double)n;
    size_t i;
    for (i = 0u; i < n; ++i) {
        double x = (double)i;
        switch (wtype) {
            case ATP_WINDOW_RECTANGULAR:
                win[i] = 1.0;
                break;
            case ATP_WINDOW_HAMMING:
                win[i] = 0.54 - 0.46 * d_cos(ATP_TWO_PI * x / nf);
                break;
            case ATP_WINDOW_HANN:
                win[i] = 0.5 * (1.0 - d_cos(ATP_TWO_PI * x / nf));
                break;
            case ATP_WINDOW_BLACKMAN:
            default:
                win[i] = 0.42 - 0.5 * d_cos(ATP_TWO_PI * x / nf) +
                         0.08 * d_cos(2.0 * ATP_TWO_PI * x / nf);
                break;
        }
    }
}

static atp_error_t validate_warp_anchors(const atp_warp_anchor_t *anchors,
                                         size_t count,
                                         size_t input_frames,
                                         size_t *out_target_frames) {
    size_t i;
    double last_out_f;
    uint64_t target_u64;
    if (anchors == NULL || out_target_frames == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (count < 2u) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    if (count > ATP_MAX_WARP_ANCHORS) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (input_frames > ATP_MAX_INPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    if (!d_isfinite(anchors[0].input_frame) || !d_isfinite(anchors[0].output_frame)) {
        return ATP_ERR_NON_FINITE_INPUT;
    }
    if (d_is_subnormal(anchors[0].input_frame) || d_is_subnormal(anchors[0].output_frame)) {
        return ATP_ERR_SUBNORMAL_INPUT;
    }
    if (anchors[0].input_frame != 0.0 || anchors[0].output_frame != 0.0) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    for (i = 1u; i < count; ++i) {
        double din;
        double dout;
        double ratio;
        if (!d_isfinite(anchors[i].input_frame) || !d_isfinite(anchors[i].output_frame)) {
            return ATP_ERR_NON_FINITE_INPUT;
        }
        if (d_is_subnormal(anchors[i].input_frame) || d_is_subnormal(anchors[i].output_frame)) {
            return ATP_ERR_SUBNORMAL_INPUT;
        }
        din = anchors[i].input_frame - anchors[i - 1u].input_frame;
        dout = anchors[i].output_frame - anchors[i - 1u].output_frame;
        if (din <= 0.0 || dout <= 0.0) {
            return ATP_ERR_INVALID_PARAMETER;
        }
        ratio = dout / din;
        if (!d_isfinite(ratio) || d_is_subnormal(ratio)) {
            return ATP_ERR_OUT_OF_RANGE;
        }
        if (ratio < ATP_MIN_TIME_RATIO || ratio > ATP_MAX_TIME_RATIO) {
            return ATP_ERR_OUT_OF_RANGE;
        }
    }
    if (d_abs(anchors[count - 1u].input_frame - (double)input_frames) > 1.0e-6) {
        return ATP_ERR_SHAPE_MISMATCH;
    }
    last_out_f = anchors[count - 1u].output_frame;
    if (last_out_f < 0.0 || last_out_f > (double)ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    target_u64 = (uint64_t)d_round(last_out_f);
    if (target_u64 > (uint64_t)ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    *out_target_frames = (size_t)target_u64;
    return ATP_OK;
}

static double warp_invert_out_to_in(const atp_warp_anchor_t *anchors,
                                    size_t count,
                                    double out_pos) {
    size_t lo = 0u;
    size_t hi = count - 1u;
    double dout;
    double t;
    if (out_pos <= 0.0) {
        return 0.0;
    }
    if (out_pos >= anchors[hi].output_frame) {
        double last_din = anchors[hi].input_frame - anchors[hi - 1u].input_frame;
        double last_dout = anchors[hi].output_frame - anchors[hi - 1u].output_frame;
        double extra = out_pos - anchors[hi].output_frame;
        return anchors[hi].input_frame + extra * (last_din / last_dout);
    }
    while (lo + 1u < hi) {
        size_t mid = lo + (hi - lo) / 2u;
        if (anchors[mid].output_frame <= out_pos) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    dout = anchors[lo + 1u].output_frame - anchors[lo].output_frame;
    if (dout <= 0.0) {
        return anchors[lo].input_frame;
    }
    t = (out_pos - anchors[lo].output_frame) / dout;
    return anchors[lo].input_frame + t * (anchors[lo + 1u].input_frame - anchors[lo].input_frame);
}

/* ================================================================== */
/* Shared 16-Tap Hann-Windowed Anti-Aliased Sinc Resampler            */
/* ================================================================== */

static atp_error_t resample_ring_sinc(atp_ring_t *buf,
                                      uint64_t *buf_base,
                                      double *resample_pos,
                                      double step_ratio,
                                      int is_flush,
                                      int has_max_emit,
                                      size_t max_emit,
                                      atp_work_budget_t *budget,
                                      atp_vec_t *out) {
    double fc;
    atp_error_t err;
    size_t limit = has_max_emit ? max_emit : SIZE_MAX;

    if (d_abs(step_ratio - 1.0) <= 1.0e-12) {
        uint64_t target_base = (uint64_t)d_round(d_max(*resample_pos, 0.0));
        size_t take;
        size_t i;
        if (target_base > *buf_base) {
            uint64_t diff = target_base - *buf_base;
            size_t skip = diff < (uint64_t)buf->len ? (size_t)diff : buf->len;
            if (skip > 0u) {
                err = atp_work_budget_charge(budget, (uint64_t)skip);
                if (err != ATP_OK) {
                    return err;
                }
                ring_pop_front_n(buf, skip);
                *buf_base += (uint64_t)skip;
            }
        }
        if (*buf_base < target_base) {
            return ATP_OK;
        }
        take = has_max_emit ? size_min(buf->len, max_emit) : buf->len;
        if (!vec_reserve(out, out->len + take)) {
            return ATP_ERR_ALLOC;
        }
        for (i = 0u; i < take; ++i) {
            double s = ring_at(buf, 0u);
            double c = 0.0;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) {
                return err;
            }
            ring_pop_front_n(buf, 1u);
            err = atp_canonicalize_output_sample(s, &c);
            if (err != ATP_OK) {
                return err;
            }
            out->data[out->len++] = c;
        }
        *buf_base += (uint64_t)take;
        *resample_pos = (double)(*buf_base);
        return ATP_OK;
    }

    fc = d_min(1.0 / step_ratio, 1.0);
    while (out->len < limit) {
        double pos = *resample_pos;
        uint64_t center_global = (uint64_t)d_floor(d_max(pos, 0.0));
        double frac = pos - (double)center_global;
        uint64_t right_needed = center_global + (uint64_t)ATP_SINC_HALF_TAPS;
        uint64_t avail_end = *buf_base + (uint64_t)buf->len;
        double acc = 0.0;
        double weight_sum = 0.0;
        int k;
        double val;
        double canon = 0.0;
        uint64_t keep_floor;
        uint64_t keep_from;

        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) {
            return err;
        }
        if (right_needed >= avail_end && !is_flush) {
            break;
        }

        for (k = -(int)ATP_SINC_HALF_TAPS + 1; k <= (int)ATP_SINC_HALF_TAPS; ++k) {
            double sample = 0.0;
            double x;
            double win;
            double sinc;
            double w;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) {
                return err;
            }
            if (k >= 0) {
                uint64_t idx_u = center_global + (uint64_t)k;
                if (idx_u >= *buf_base && idx_u < avail_end) {
                    sample = ring_at(buf, (size_t)(idx_u - *buf_base));
                }
            } else {
                uint64_t back = (uint64_t)(-k);
                if (center_global >= back) {
                    uint64_t idx_u = center_global - back;
                    if (idx_u >= *buf_base && idx_u < avail_end) {
                        sample = ring_at(buf, (size_t)(idx_u - *buf_base));
                    }
                }
            }
            x = (double)k - frac;
            if (d_abs(x) >= (double)ATP_SINC_HALF_TAPS) {
                win = 0.0;
            } else {
                win = 0.5 * (1.0 + d_cos(ATP_PI * x / (double)ATP_SINC_HALF_TAPS));
            }
            if (d_abs(x) < 1.0e-12) {
                sinc = fc;
            } else {
                sinc = d_sin(ATP_PI * fc * x) / (ATP_PI * x);
            }
            w = sinc * win;
            acc += sample * w;
            weight_sum += w;
        }

        val = d_abs(weight_sum) > 1.0e-12 ? (acc / weight_sum) : 0.0;
        err = atp_canonicalize_output_sample(val, &canon);
        if (err != ATP_OK) {
            return err;
        }
        if (!vec_push(out, canon)) {
            return ATP_ERR_ALLOC;
        }
        *resample_pos += step_ratio;

        keep_floor = (uint64_t)d_floor(d_max(*resample_pos, 0.0));
        keep_from = keep_floor > (uint64_t)ATP_SINC_HALF_TAPS
                        ? (keep_floor - (uint64_t)ATP_SINC_HALF_TAPS)
                        : 0u;
        if (keep_from > *buf_base) {
            uint64_t diff = keep_from - *buf_base;
            size_t drop = diff < (uint64_t)buf->len ? (size_t)diff : buf->len;
            if (drop > 0u) {
                err = atp_work_budget_charge(budget, (uint64_t)drop);
                if (err != ATP_OK) {
                    return err;
                }
                ring_pop_front_n(buf, drop);
                *buf_base += (uint64_t)drop;
            }
        }
    }
    return ATP_OK;
}

/* ================================================================== */
/* WSOLA Time-Stretcher Implementation                                */
/* ================================================================== */

typedef struct {
    atp_ring_t in_buf;
    uint64_t in_base;
    double next_a_pos;
    double *ola_buf;
    double *ola_norm;
    double *ref_overlap;
    bool initialized;
} wsola_channel_t;

struct atp_wsola {
    atp_wsola_config_t config;
    double *window;
    wsola_channel_t *channels_state;
    uint64_t total_in_frames;
    uint64_t total_out_frames;
    double target_out_frames_f;
};

static atp_error_t validate_wsola_config(const atp_wsola_config_t *in,
                                         atp_wsola_config_t *out) {
    atp_error_t err;
    if (in == NULL || out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_sample_rate(in->sample_rate_hz, &out->sample_rate_hz);
    if (err != ATP_OK) return err;
    err = atp_validate_channels(in->channels, &out->channels);
    if (err != ATP_OK) return err;
    err = atp_validate_time_ratio(in->time_ratio, &out->time_ratio);
    if (err != ATP_OK) return err;
    err = atp_validate_frame_size(in->frame_size, &out->frame_size);
    if (err != ATP_OK) return err;
    err = atp_validate_search_window(in->search_window, &out->search_window);
    return err;
}

static void wsola_channel_free(wsola_channel_t *ch, size_t frame_size) {
    size_t hs = frame_size / 2u;
    if (ch == NULL) {
        return;
    }
    ring_free(&ch->in_buf);
    if (ch->ola_buf != NULL) {
        atp_volatile_zero(ch->ola_buf, frame_size * sizeof(double));
    }
    if (ch->ola_norm != NULL) {
        atp_volatile_zero(ch->ola_norm, frame_size * sizeof(double));
    }
    if (ch->ref_overlap != NULL) {
        atp_volatile_zero(ch->ref_overlap, hs * sizeof(double));
    }
    free(ch->ola_buf);
    free(ch->ola_norm);
    free(ch->ref_overlap);
    ch->ola_buf = NULL;
    ch->ola_norm = NULL;
    ch->ref_overlap = NULL;
    ch->in_base = 0u;
    ch->next_a_pos = 0.0;
    ch->initialized = false;
}

static void wsola_channel_reset(wsola_channel_t *ch, size_t frame_size) {
    size_t hs = frame_size / 2u;
    ring_clear(&ch->in_buf);
    ch->in_base = 0u;
    ch->next_a_pos = 0.0;
    if (ch->ola_buf != NULL) {
        memset(ch->ola_buf, 0, frame_size * sizeof(double));
    }
    if (ch->ola_norm != NULL) {
        memset(ch->ola_norm, 0, frame_size * sizeof(double));
    }
    if (ch->ref_overlap != NULL) {
        memset(ch->ref_overlap, 0, hs * sizeof(double));
    }
    ch->initialized = false;
}

static int wsola_channel_init(wsola_channel_t *ch, size_t frame_size) {
    size_t hs = frame_size / 2u;
    ring_init(&ch->in_buf);
    ch->in_base = 0u;
    ch->next_a_pos = 0.0;
    ch->initialized = false;
    ch->ola_buf = (double *)checked_calloc(frame_size, sizeof(double));
    ch->ola_norm = (double *)checked_calloc(frame_size, sizeof(double));
    ch->ref_overlap = (double *)checked_calloc(hs, sizeof(double));
    if (ch->ola_buf == NULL || ch->ola_norm == NULL || ch->ref_overlap == NULL) {
        wsola_channel_free(ch, frame_size);
        return 0;
    }
    return 1;
}

static int wsola_channel_clone(wsola_channel_t *dst,
                               const wsola_channel_t *src,
                               size_t frame_size) {
    size_t hs = frame_size / 2u;
    if (!wsola_channel_init(dst, frame_size)) {
        return 0;
    }
    ring_free(&dst->in_buf);
    if (!ring_clone(&dst->in_buf, &src->in_buf)) {
        wsola_channel_free(dst, frame_size);
        return 0;
    }
    dst->in_base = src->in_base;
    dst->next_a_pos = src->next_a_pos;
    dst->initialized = src->initialized;
    memcpy(dst->ola_buf, src->ola_buf, frame_size * sizeof(double));
    memcpy(dst->ola_norm, src->ola_norm, frame_size * sizeof(double));
    memcpy(dst->ref_overlap, src->ref_overlap, hs * sizeof(double));
    return 1;
}

static void wsola_free_states(wsola_channel_t *states, size_t count, size_t frame_size) {
    size_t c;
    if (states == NULL) {
        return;
    }
    for (c = 0u; c < count; ++c) {
        wsola_channel_free(&states[c], frame_size);
    }
    atp_volatile_zero(states, count * sizeof(wsola_channel_t));
    free(states);
}

static atp_error_t wsola_trim_consumed(wsola_channel_t *state,
                                       size_t search_window,
                                       atp_work_budget_t *budget) {
    uint64_t pos_floor = (uint64_t)d_floor(d_max(state->next_a_pos, 0.0));
    uint64_t keep_from = pos_floor > (uint64_t)search_window
                             ? (pos_floor - (uint64_t)search_window)
                             : 0u;
    if (keep_from > state->in_base) {
        uint64_t diff = keep_from - state->in_base;
        size_t drop_count = diff < (uint64_t)state->in_buf.len ? (size_t)diff : state->in_buf.len;
        if (drop_count > 0u) {
            atp_error_t err = atp_work_budget_charge(budget, (uint64_t)drop_count);
            if (err != ATP_OK) {
                return err;
            }
            ring_pop_front_n(&state->in_buf, drop_count);
            state->in_base += (uint64_t)drop_count;
        }
    }
    return ATP_OK;
}

static atp_error_t run_wsola_channel_hops(wsola_channel_t *state,
                                          const double *window,
                                          size_t frame_size,
                                          size_t search_window,
                                          double time_ratio,
                                          int allow_edge_search,
                                          const atp_warp_anchor_t *warp_anchors,
                                          size_t warp_count,
                                          uint64_t *warp_out_cursor,
                                          atp_work_budget_t *budget,
                                          atp_vec_t *emitted) {
    size_t hs = frame_size / 2u;
    double ha_f = (double)hs / time_ratio;
    atp_error_t err;

    for (;;) {
        uint64_t a_nom_global;
        size_t a_nom_local;
        size_t required_end;
        size_t max_valid_start;
        size_t min_cand;
        size_t max_cand;
        double e_ref = 0.0;
        size_t best_cand;
        double best_score;
        size_t best_dist;
        size_t cand;
        size_t i;

        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) {
            return err;
        }
        a_nom_global = (uint64_t)d_round(d_max(state->next_a_pos, 0.0));
        if (a_nom_global < state->in_base) {
            break;
        }
        if ((a_nom_global - state->in_base) > (uint64_t)SIZE_MAX) {
            return ATP_ERR_CHECKED_OVERFLOW;
        }
        a_nom_local = (size_t)(a_nom_global - state->in_base);

        if (allow_edge_search) {
            if (!checked_add_size(a_nom_local, frame_size, &required_end)) {
                return ATP_ERR_CHECKED_OVERFLOW;
            }
        } else {
            size_t t = 0u;
            if (!checked_add_size(a_nom_local, search_window, &t) ||
                !checked_add_size(t, frame_size, &required_end)) {
                return ATP_ERR_CHECKED_OVERFLOW;
            }
        }
        if (state->in_buf.len < required_end) {
            break;
        }

        if (!state->initialized) {
            if (!vec_reserve(emitted, emitted->len + hs)) {
                return ATP_ERR_ALLOC;
            }
            for (i = 0u; i < hs; ++i) {
                double c = 0.0;
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                err = atp_canonicalize_output_sample(ring_at(&state->in_buf, i), &c);
                if (err != ATP_OK) return err;
                emitted->data[emitted->len++] = c;
            }
            for (i = 0u; i < hs; ++i) {
                size_t idx = hs + i;
                double s;
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                s = ring_at(&state->in_buf, idx);
                state->ola_buf[i] = s * window[idx];
                state->ola_norm[i] = window[idx];
                state->ref_overlap[i] = s;
            }
            for (i = hs; i < frame_size; ++i) {
                state->ola_buf[i] = 0.0;
                state->ola_norm[i] = 0.0;
            }
            state->initialized = true;
            if (warp_anchors != NULL && warp_out_cursor != NULL) {
                *warp_out_cursor += (uint64_t)hs;
                state->next_a_pos = warp_invert_out_to_in(
                    warp_anchors, warp_count, (double)(*warp_out_cursor));
            } else {
                state->next_a_pos += ha_f;
            }
            err = wsola_trim_consumed(state, search_window, budget);
            if (err != ATP_OK) return err;
            continue;
        }

        max_valid_start = state->in_buf.len - frame_size;
        min_cand = a_nom_local > search_window ? (a_nom_local - search_window) : 0u;
        {
            size_t sum_cand = 0u;
            if (!checked_add_size(a_nom_local, search_window, &sum_cand)) {
                sum_cand = max_valid_start;
            }
            max_cand = size_min(sum_cand, max_valid_start);
        }
        if (min_cand > max_cand) {
            break;
        }

        for (i = 0u; i < hs; ++i) {
            double r = state->ref_overlap[i];
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            e_ref += r * r;
        }

        best_cand = a_nom_local;
        if (best_cand < min_cand) best_cand = min_cand;
        if (best_cand > max_cand) best_cand = max_cand;
        best_score = -DBL_MAX;
        best_dist = SIZE_MAX;

        for (cand = min_cand; cand <= max_cand; ++cand) {
            double num = 0.0;
            double e_cand = 0.0;
            double score;
            size_t dist;
            size_t k;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;

            for (k = 0u; k < hs; ++k) {
                double c_val = ring_at(&state->in_buf, cand + k);
                double r_val = state->ref_overlap[k];
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                num += c_val * r_val;
                e_cand += c_val * c_val;
            }
            if (e_ref <= 1.0e-24 && e_cand <= 1.0e-24) {
                score = 1.0;
            } else {
                double prod = e_cand * e_ref;
                double denom = d_isfinite(prod) && prod > 0.0 ? d_sqrt(prod) : 0.0;
                if (denom <= 1.0e-24 || !d_isfinite(denom)) {
                    score = 0.0;
                } else {
                    score = num / denom;
                }
            }
            dist = size_abs_diff(cand, a_nom_local);
            if (score > best_score + 1.0e-12 ||
                (d_abs(score - best_score) <= 1.0e-12 && dist < best_dist)) {
                best_score = score;
                best_cand = cand;
                best_dist = dist;
            }
        }

        for (i = 0u; i < frame_size; ++i) {
            double w = window[i];
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            state->ola_buf[i] += ring_at(&state->in_buf, best_cand + i) * w;
            state->ola_norm[i] += w;
        }

        if (!vec_reserve(emitted, emitted->len + hs)) {
            return ATP_ERR_ALLOC;
        }
        for (i = 0u; i < hs; ++i) {
            double val;
            double canon = 0.0;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            val = state->ola_norm[i] > 1.0e-12
                      ? (state->ola_buf[i] / state->ola_norm[i])
                      : state->ola_buf[i];
            err = atp_canonicalize_output_sample(flush_denormal_unchecked(val), &canon);
            if (err != ATP_OK) return err;
            emitted->data[emitted->len++] = canon;
        }

        for (i = 0u; i < hs; ++i) {
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            state->ola_buf[i] = state->ola_buf[i + hs];
            state->ola_norm[i] = state->ola_norm[i + hs];
            state->ola_buf[i + hs] = 0.0;
            state->ola_norm[i + hs] = 0.0;
        }

        for (i = 0u; i < hs; ++i) {
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            state->ref_overlap[i] = ring_at(&state->in_buf, best_cand + hs + i);
        }

        if (warp_anchors != NULL && warp_out_cursor != NULL) {
            *warp_out_cursor += (uint64_t)hs;
            state->next_a_pos = warp_invert_out_to_in(
                warp_anchors, warp_count, (double)(*warp_out_cursor));
        } else {
            state->next_a_pos += ha_f;
        }
        err = wsola_trim_consumed(state, search_window, budget);
        if (err != ATP_OK) return err;
    }

    return ATP_OK;
}

atp_error_t atp_wsola_create(const atp_wsola_config_t *config, atp_wsola_t **out) {
    atp_wsola_config_t validated;
    atp_wsola_t *w;
    size_t c;
    atp_error_t err;

    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = validate_wsola_config(config, &validated);
    if (err != ATP_OK) {
        return err;
    }
    w = (atp_wsola_t *)checked_calloc(1u, sizeof(atp_wsola_t));
    if (w == NULL) {
        return ATP_ERR_ALLOC;
    }
    w->config = validated;
    w->window = (double *)checked_calloc(validated.frame_size, sizeof(double));
    w->channels_state = (wsola_channel_t *)checked_calloc(
        validated.channels, sizeof(wsola_channel_t));
    if (w->window == NULL || w->channels_state == NULL) {
        atp_wsola_destroy(&w);
        return ATP_ERR_ALLOC;
    }
    fill_periodic_window(ATP_WINDOW_HANN, validated.frame_size, w->window);
    for (c = 0u; c < validated.channels; ++c) {
        if (!wsola_channel_init(&w->channels_state[c], validated.frame_size)) {
            wsola_free_states(w->channels_state, c, validated.frame_size);
            w->channels_state = NULL;
            atp_wsola_destroy(&w);
            return ATP_ERR_ALLOC;
        }
    }
    *out = w;
    return ATP_OK;
}

void atp_wsola_destroy(atp_wsola_t **wsola) {
    atp_wsola_t *w;
    if (wsola == NULL || *wsola == NULL) {
        return;
    }
    w = *wsola;
    if (w->channels_state != NULL) {
        wsola_free_states(w->channels_state, w->config.channels, w->config.frame_size);
        w->channels_state = NULL;
    }
    if (w->window != NULL) {
        atp_volatile_zero(w->window, w->config.frame_size * sizeof(double));
        free(w->window);
        w->window = NULL;
    }
    atp_volatile_zero(w, sizeof(*w));
    free(w);
    *wsola = NULL;
}

atp_error_t atp_wsola_config(const atp_wsola_t *wsola, atp_wsola_config_t *out) {
    if (wsola == NULL || out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    *out = wsola->config;
    return ATP_OK;
}

uint64_t atp_wsola_total_in_frames(const atp_wsola_t *wsola) {
    if (wsola == NULL) {
        return 0u;
    }
    return wsola->total_in_frames;
}

uint64_t atp_wsola_total_out_frames(const atp_wsola_t *wsola) {
    if (wsola == NULL) {
        return 0u;
    }
    return wsola->total_out_frames;
}

atp_error_t atp_wsola_set_time_ratio(atp_wsola_t *wsola, double ratio) {
    double r = 0.0;
    double unconsumed_in;
    atp_error_t err;
    if (wsola == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_time_ratio(ratio, &r);
    if (err != ATP_OK) {
        return err;
    }
    unconsumed_in = (double)wsola->total_in_frames - wsola->channels_state[0].next_a_pos;
    wsola->target_out_frames_f = (double)wsola->total_out_frames + unconsumed_in * r;
    wsola->config.time_ratio = r;
    return ATP_OK;
}

atp_error_t atp_wsola_reset(atp_wsola_t *wsola) {
    size_t c;
    if (wsola == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    for (c = 0u; c < wsola->config.channels; ++c) {
        wsola_channel_reset(&wsola->channels_state[c], wsola->config.frame_size);
    }
    wsola->total_in_frames = 0u;
    wsola->total_out_frames = 0u;
    wsola->target_out_frames_f = 0.0;
    return ATP_OK;
}

atp_error_t atp_wsola_process(atp_wsola_t *wsola,
                              const double *input,
                              size_t input_len,
                              atp_buffer_t *out_buf) {
    size_t ch_count;
    size_t input_frames = 0u;
    size_t est_out = 0u;
    size_t buffered_before;
    size_t projected_buf = 0u;
    atp_work_budget_t budget;
    atp_vec_t planar[ATP_MAX_CHANNELS];
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    wsola_channel_t *next_states = NULL;
    size_t c;
    size_t f;
    size_t out_frames;
    atp_error_t err;

    memset(planar, 0, sizeof(planar));
    memset(ch_outputs, 0, sizeof(ch_outputs));

    if (wsola == NULL || out_buf == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    ch_count = wsola->config.channels;
    if (input_len > 0u && input == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (input_len % ch_count != 0u) {
        return ATP_ERR_SHAPE_MISMATCH;
    }
    input_frames = input_len / ch_count;
    err = atp_checked_output_frames(input_frames, wsola->config.time_ratio, &est_out);
    if (err != ATP_OK) {
        return err;
    }
    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = ch_count;
        return ATP_OK;
    }

    buffered_before = wsola->channels_state[0].in_buf.len;
    if (!checked_add_size(buffered_before, input_frames, &projected_buf)) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    if (projected_buf > ATP_MAX_BUFFERED_INPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    err = checked_projected_frames(projected_buf,
                                   wsola->config.time_ratio,
                                   ATP_MAX_TIME_RATIO,
                                   ATP_MAX_BUFFERED_INPUT_FRAMES,
                                   &est_out);
    if (err != ATP_OK) {
        return err;
    }

    atp_work_budget_default(&budget);
    err = deinterleave_and_validate(input, input_len, ch_count, &budget, planar, &input_frames);
    if (err != ATP_OK) {
        return err;
    }

    for (c = 0u; c < ch_count; ++c) {
        vec_init(&ch_outputs[c]);
    }
    next_states = (wsola_channel_t *)checked_calloc(ch_count, sizeof(wsola_channel_t));
    if (next_states == NULL) {
        for (c = 0u; c < ch_count; ++c) vec_free(&planar[c]);
        return ATP_ERR_ALLOC;
    }

    for (c = 0u; c < ch_count; ++c) {
        if (!wsola_channel_clone(&next_states[c], &wsola->channels_state[c], wsola->config.frame_size)) {
            wsola_free_states(next_states, c, wsola->config.frame_size);
            for (f = 0u; f < ch_count; ++f) {
                vec_free(&planar[f]);
                vec_free(&ch_outputs[f]);
            }
            return ATP_ERR_ALLOC;
        }
    }

    for (c = 0u; c < ch_count; ++c) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto fail;
        if (!ring_reserve(&next_states[c].in_buf, next_states[c].in_buf.len + planar[c].len)) {
            err = ATP_ERR_ALLOC;
            goto fail;
        }
        for (f = 0u; f < planar[c].len; ++f) {
            if (!ring_push_back(&next_states[c].in_buf, planar[c].data[f])) {
                err = ATP_ERR_ALLOC;
                goto fail;
            }
        }
        err = run_wsola_channel_hops(&next_states[c],
                                     wsola->window,
                                     wsola->config.frame_size,
                                     wsola->config.search_window,
                                     wsola->config.time_ratio,
                                     0,
                                     NULL,
                                     0u,
                                     NULL,
                                     &budget,
                                     &ch_outputs[c]);
        if (err != ATP_OK) goto fail;
    }

    out_frames = ch_outputs[0].len;
    for (c = 1u; c < ch_count; ++c) {
        if (ch_outputs[c].len != out_frames) {
            err = ATP_ERR_SHAPE_MISMATCH;
            goto fail;
        }
    }

    err = interleave_canonical_output(ch_outputs, out_frames, ch_count, &budget, out_buf);
    if (err != ATP_OK) goto fail;

    /* Commit atomically */
    wsola_free_states(wsola->channels_state, ch_count, wsola->config.frame_size);
    wsola->channels_state = next_states;
    wsola->total_in_frames += (uint64_t)input_frames;
    wsola->target_out_frames_f += (double)input_frames * wsola->config.time_ratio;
    wsola->total_out_frames += (uint64_t)out_frames;

    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return ATP_OK;

fail:
    wsola_free_states(next_states, ch_count, wsola->config.frame_size);
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return err;
}

atp_error_t atp_wsola_flush(atp_wsola_t *wsola, atp_buffer_t *out_buf) {
    uint64_t target_total;
    uint64_t remaining_u64;
    size_t remaining_frames;
    size_t ch_count;
    size_t frame_size;
    size_t hs;
    size_t search_window;
    atp_work_budget_t budget;
    wsola_channel_t *next_states = NULL;
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    size_t c;
    atp_error_t err;

    memset(ch_outputs, 0, sizeof(ch_outputs));

    if (wsola == NULL || out_buf == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    ch_count = wsola->config.channels;
    if (wsola->total_in_frames == 0u && wsola->channels_state[0].in_buf.len == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = ch_count;
        return ATP_OK;
    }

    target_total = (uint64_t)d_round(d_max(wsola->target_out_frames_f, 0.0));
    remaining_u64 = target_total > wsola->total_out_frames
                        ? (target_total - wsola->total_out_frames)
                        : 0u;
    if (remaining_u64 > (uint64_t)ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    remaining_frames = (size_t)remaining_u64;
    frame_size = wsola->config.frame_size;
    hs = frame_size / 2u;
    search_window = wsola->config.search_window;

    atp_work_budget_default(&budget);
    for (c = 0u; c < ch_count; ++c) {
        vec_init(&ch_outputs[c]);
    }
    next_states = (wsola_channel_t *)checked_calloc(ch_count, sizeof(wsola_channel_t));
    if (next_states == NULL) {
        return ATP_ERR_ALLOC;
    }
    for (c = 0u; c < ch_count; ++c) {
        if (!wsola_channel_clone(&next_states[c], &wsola->channels_state[c], frame_size)) {
            wsola_free_states(next_states, c, frame_size);
            return ATP_ERR_ALLOC;
        }
    }

    for (c = 0u; c < ch_count; ++c) {
        wsola_channel_t *state = &next_states[c];
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto fail;

        err = run_wsola_channel_hops(state,
                                     wsola->window,
                                     frame_size,
                                     search_window,
                                     wsola->config.time_ratio,
                                     1,
                                     NULL,
                                     0u,
                                     NULL,
                                     &budget,
                                     &ch_outputs[c]);
        if (err != ATP_OK) goto fail;

        while (ch_outputs[c].len < remaining_frames) {
            uint64_t a_nom_global;
            size_t a_nom_local;
            size_t needed = 0u;
            size_t t = 0u;
            size_t before_len;
            err = atp_work_budget_charge(&budget, 1u);
            if (err != ATP_OK) goto fail;

            a_nom_global = (uint64_t)d_round(d_max(state->next_a_pos, 0.0));
            a_nom_local = a_nom_global > state->in_base
                              ? (size_t)(a_nom_global - state->in_base)
                              : 0u;
            if (!checked_add_size(a_nom_local, search_window, &t) ||
                !checked_add_size(t, frame_size, &needed)) {
                err = ATP_ERR_CHECKED_OVERFLOW;
                goto fail;
            }
            if (state->in_buf.len < needed) {
                size_t pad = needed - state->in_buf.len;
                err = atp_work_budget_charge(&budget, (uint64_t)pad);
                if (err != ATP_OK) goto fail;
                if (!ring_extend_zeros(&state->in_buf, pad)) {
                    err = ATP_ERR_ALLOC;
                    goto fail;
                }
            }
            before_len = ch_outputs[c].len;
            err = run_wsola_channel_hops(state,
                                         wsola->window,
                                         frame_size,
                                         search_window,
                                         wsola->config.time_ratio,
                                         1,
                                         NULL,
                                         0u,
                                         NULL,
                                         &budget,
                                         &ch_outputs[c]);
            if (err != ATP_OK) goto fail;
            if (ch_outputs[c].len == before_len) {
                size_t need = remaining_frames - ch_outputs[c].len;
                size_t take = size_min(need, hs);
                size_t i;
                for (i = 0u; i < take; ++i) {
                    double sample;
                    double canon = 0.0;
                    err = atp_work_budget_charge(&budget, 1u);
                    if (err != ATP_OK) goto fail;
                    sample = state->ola_norm[i] > 1.0e-12
                                 ? (state->ola_buf[i] / state->ola_norm[i])
                                 : state->ola_buf[i];
                    err = atp_canonicalize_output_sample(sample, &canon);
                    if (err != ATP_OK) goto fail;
                    if (!vec_push(&ch_outputs[c], canon)) {
                        err = ATP_ERR_ALLOC;
                        goto fail;
                    }
                }
                while (ch_outputs[c].len < remaining_frames) {
                    err = atp_work_budget_charge(&budget, 1u);
                    if (err != ATP_OK) goto fail;
                    if (!vec_push(&ch_outputs[c], 0.0)) {
                        err = ATP_ERR_ALLOC;
                        goto fail;
                    }
                }
                break;
            }
        }
        if (ch_outputs[c].len > remaining_frames) {
            ch_outputs[c].len = remaining_frames;
        }
    }

    err = interleave_canonical_output(ch_outputs, remaining_frames, ch_count, &budget, out_buf);
    if (err != ATP_OK) goto fail;

    for (c = 0u; c < ch_count; ++c) {
        wsola_channel_reset(&next_states[c], frame_size);
    }
    wsola_free_states(wsola->channels_state, ch_count, frame_size);
    wsola->channels_state = next_states;
    wsola->total_in_frames = 0u;
    wsola->total_out_frames = 0u;
    wsola->target_out_frames_f = 0.0;

    for (c = 0u; c < ch_count; ++c) {
        vec_free(&ch_outputs[c]);
    }
    return ATP_OK;

fail:
    wsola_free_states(next_states, ch_count, frame_size);
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&ch_outputs[c]);
    }
    return err;
}

atp_error_t atp_wsola_render_offline(const atp_wsola_config_t *config,
                                     const double *input,
                                     size_t input_len,
                                     atp_buffer_t *out_buf) {
    atp_wsola_config_t validated;
    size_t input_frames;
    size_t est = 0u;
    atp_wsola_t *w = NULL;
    atp_buffer_t part1 = {NULL, 0u, 0u, 0u};
    atp_buffer_t part2 = {NULL, 0u, 0u, 0u};
    size_t total_len = 0u;
    double *combined = NULL;
    atp_error_t err;

    if (config == NULL || out_buf == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = validate_wsola_config(config, &validated);
    if (err != ATP_OK) {
        return err;
    }
    if (input_len > 0u && input == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    if (input_len % validated.channels != 0u) {
        return ATP_ERR_SHAPE_MISMATCH;
    }
    input_frames = input_len / validated.channels;
    err = atp_checked_output_frames(input_frames, validated.time_ratio, &est);
    if (err != ATP_OK) {
        return err;
    }
    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = validated.channels;
        return ATP_OK;
    }
    err = atp_wsola_create(&validated, &w);
    if (err != ATP_OK) {
        return err;
    }
    err = atp_wsola_process(w, input, input_len, &part1);
    if (err != ATP_OK) {
        atp_wsola_destroy(&w);
        return err;
    }
    err = atp_wsola_flush(w, &part2);
    atp_wsola_destroy(&w);
    if (err != ATP_OK) {
        atp_buffer_free(&part1);
        return err;
    }
    if (!checked_add_size(part1.len, part2.len, &total_len)) {
        atp_buffer_free(&part1);
        atp_buffer_free(&part2);
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    if (total_len == 0u) {
        atp_buffer_free(&part1);
        atp_buffer_free(&part2);
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = validated.channels;
        return ATP_OK;
    }
    combined = (double *)checked_calloc(total_len, sizeof(double));
    if (combined == NULL) {
        atp_buffer_free(&part1);
        atp_buffer_free(&part2);
        return ATP_ERR_ALLOC;
    }
    if (part1.len > 0u) {
        memcpy(combined, part1.samples, part1.len * sizeof(double));
    }
    if (part2.len > 0u) {
        memcpy(combined + part1.len, part2.samples, part2.len * sizeof(double));
    }
    out_buf->samples = combined;
    out_buf->len = total_len;
    out_buf->frames = part1.frames + part2.frames;
    out_buf->channels = validated.channels;
    atp_buffer_free(&part1);
    atp_buffer_free(&part2);
    return ATP_OK;
}

/* ================================================================== */
/* Phase-Locked Phase Vocoder + Formant Preservation Implementation   */
/* ================================================================== */

typedef struct {
    atp_ring_t in_buf;
    uint64_t in_base;
    double next_a_pos;
    uint64_t prev_a_pos;
    double next_s_pos;
    uint64_t prev_s_pos;
    double *ola_buf;
    double *ola_norm;
    double *prev_phase;
    double *prev_synth_phase;
    double *prev_mag;
    double flux_ema;
    bool initialized;
    atp_ring_t pv_out_buf;
    uint64_t pv_out_base;
    double resample_pos;
} vocoder_channel_t;

typedef struct {
    double *fft_re;
    double *fft_im;
    double *mag;
    double *phase;
    double *synth_phase;
    unsigned char *is_peak;
    size_t *nearest_peak;
    double *env;
} vocoder_scratch_t;

struct atp_vocoder {
    atp_vocoder_config_t config;
    double *window;
    atp_fft_plan_t fft;
    vocoder_scratch_t scratch;
    vocoder_channel_t *channels_state;
    uint64_t total_in_frames;
    uint64_t total_out_frames;
    double target_out_frames_f;
    double target_pv_frames_f;
};

static atp_error_t validate_vocoder_config(const atp_vocoder_config_t *in,
                                           atp_vocoder_config_t *out) {
    atp_error_t err;
    if (in == NULL || out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = atp_validate_sample_rate(in->sample_rate_hz, &out->sample_rate_hz);
    if (err != ATP_OK) return err;
    err = atp_validate_channels(in->channels, &out->channels);
    if (err != ATP_OK) return err;
    err = atp_validate_time_ratio(in->time_ratio, &out->time_ratio);
    if (err != ATP_OK) return err;
    err = atp_validate_pitch_semitones(in->pitch_semitones, &out->pitch_semitones);
    if (err != ATP_OK) return err;
    err = atp_validate_frame_size(in->frame_size, &out->frame_size);
    if (err != ATP_OK) return err;
    if (!is_valid_window(in->window)) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    err = atp_validate_transient_threshold(in->transient_threshold, &out->transient_threshold);
    if (err != ATP_OK) return err;
    if (in->formant_lifter_order > out->frame_size / 4u) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    out->window = in->window;
    out->phase_locking = in->phase_locking;
    out->transient_reset = in->transient_reset;
    out->preserve_formants = in->preserve_formants;
    out->formant_lifter_order = in->formant_lifter_order;
    return ATP_OK;
}

static void vocoder_scratch_free(vocoder_scratch_t *s, size_t frame_size) {
    size_t bins = frame_size / 2u + 1u;
    if (s == NULL) return;
    if (s->fft_re) atp_volatile_zero(s->fft_re, frame_size * sizeof(double));
    if (s->fft_im) atp_volatile_zero(s->fft_im, frame_size * sizeof(double));
    if (s->mag) atp_volatile_zero(s->mag, bins * sizeof(double));
    if (s->phase) atp_volatile_zero(s->phase, bins * sizeof(double));
    if (s->synth_phase) atp_volatile_zero(s->synth_phase, bins * sizeof(double));
    if (s->is_peak) atp_volatile_zero(s->is_peak, bins);
    if (s->nearest_peak) atp_volatile_zero(s->nearest_peak, bins * sizeof(size_t));
    if (s->env) atp_volatile_zero(s->env, bins * sizeof(double));
    free(s->fft_re);
    free(s->fft_im);
    free(s->mag);
    free(s->phase);
    free(s->synth_phase);
    free(s->is_peak);
    free(s->nearest_peak);
    free(s->env);
    memset(s, 0, sizeof(*s));
}

static int vocoder_scratch_init(vocoder_scratch_t *s, size_t frame_size) {
    size_t bins = frame_size / 2u + 1u;
    memset(s, 0, sizeof(*s));
    s->fft_re = (double *)checked_calloc(frame_size, sizeof(double));
    s->fft_im = (double *)checked_calloc(frame_size, sizeof(double));
    s->mag = (double *)checked_calloc(bins, sizeof(double));
    s->phase = (double *)checked_calloc(bins, sizeof(double));
    s->synth_phase = (double *)checked_calloc(bins, sizeof(double));
    s->is_peak = (unsigned char *)checked_calloc(bins, sizeof(unsigned char));
    s->nearest_peak = (size_t *)checked_calloc(bins, sizeof(size_t));
    s->env = (double *)checked_calloc(bins, sizeof(double));
    if (!s->fft_re || !s->fft_im || !s->mag || !s->phase ||
        !s->synth_phase || !s->is_peak || !s->nearest_peak || !s->env) {
        vocoder_scratch_free(s, frame_size);
        return 0;
    }
    return 1;
}

static void vocoder_channel_free(vocoder_channel_t *ch, size_t frame_size) {
    size_t bins = frame_size / 2u + 1u;
    if (ch == NULL) return;
    ring_free(&ch->in_buf);
    ring_free(&ch->pv_out_buf);
    if (ch->ola_buf) atp_volatile_zero(ch->ola_buf, frame_size * 2u * sizeof(double));
    if (ch->ola_norm) atp_volatile_zero(ch->ola_norm, frame_size * 2u * sizeof(double));
    if (ch->prev_phase) atp_volatile_zero(ch->prev_phase, bins * sizeof(double));
    if (ch->prev_synth_phase) atp_volatile_zero(ch->prev_synth_phase, bins * sizeof(double));
    if (ch->prev_mag) atp_volatile_zero(ch->prev_mag, bins * sizeof(double));
    free(ch->ola_buf);
    free(ch->ola_norm);
    free(ch->prev_phase);
    free(ch->prev_synth_phase);
    free(ch->prev_mag);
    memset(ch, 0, sizeof(*ch));
}

static void vocoder_channel_reset(vocoder_channel_t *ch, size_t frame_size) {
    size_t bins = frame_size / 2u + 1u;
    ring_clear(&ch->in_buf);
    ring_clear(&ch->pv_out_buf);
    ch->in_base = 0u;
    ch->next_a_pos = 0.0;
    ch->prev_a_pos = 0u;
    ch->next_s_pos = 0.0;
    ch->prev_s_pos = 0u;
    ch->flux_ema = 0.0;
    ch->initialized = false;
    ch->pv_out_base = 0u;
    ch->resample_pos = 0.0;
    memset(ch->ola_buf, 0, frame_size * 2u * sizeof(double));
    memset(ch->ola_norm, 0, frame_size * 2u * sizeof(double));
    memset(ch->prev_phase, 0, bins * sizeof(double));
    memset(ch->prev_synth_phase, 0, bins * sizeof(double));
    memset(ch->prev_mag, 0, bins * sizeof(double));
}

static int vocoder_channel_init(vocoder_channel_t *ch, size_t frame_size) {
    size_t bins = frame_size / 2u + 1u;
    memset(ch, 0, sizeof(*ch));
    ring_init(&ch->in_buf);
    ring_init(&ch->pv_out_buf);
    ch->ola_buf = (double *)checked_calloc(frame_size * 2u, sizeof(double));
    ch->ola_norm = (double *)checked_calloc(frame_size * 2u, sizeof(double));
    ch->prev_phase = (double *)checked_calloc(bins, sizeof(double));
    ch->prev_synth_phase = (double *)checked_calloc(bins, sizeof(double));
    ch->prev_mag = (double *)checked_calloc(bins, sizeof(double));
    if (!ch->ola_buf || !ch->ola_norm || !ch->prev_phase ||
        !ch->prev_synth_phase || !ch->prev_mag) {
        vocoder_channel_free(ch, frame_size);
        return 0;
    }
    return 1;
}

static int vocoder_channel_clone(vocoder_channel_t *dst,
                                 const vocoder_channel_t *src,
                                 size_t frame_size) {
    size_t bins = frame_size / 2u + 1u;
    if (!vocoder_channel_init(dst, frame_size)) {
        return 0;
    }
    ring_free(&dst->in_buf);
    ring_free(&dst->pv_out_buf);
    if (!ring_clone(&dst->in_buf, &src->in_buf) ||
        !ring_clone(&dst->pv_out_buf, &src->pv_out_buf)) {
        vocoder_channel_free(dst, frame_size);
        return 0;
    }
    dst->in_base = src->in_base;
    dst->next_a_pos = src->next_a_pos;
    dst->prev_a_pos = src->prev_a_pos;
    dst->next_s_pos = src->next_s_pos;
    dst->prev_s_pos = src->prev_s_pos;
    dst->flux_ema = src->flux_ema;
    dst->initialized = src->initialized;
    dst->pv_out_base = src->pv_out_base;
    dst->resample_pos = src->resample_pos;
    memcpy(dst->ola_buf, src->ola_buf, frame_size * 2u * sizeof(double));
    memcpy(dst->ola_norm, src->ola_norm, frame_size * 2u * sizeof(double));
    memcpy(dst->prev_phase, src->prev_phase, bins * sizeof(double));
    memcpy(dst->prev_synth_phase, src->prev_synth_phase, bins * sizeof(double));
    memcpy(dst->prev_mag, src->prev_mag, bins * sizeof(double));
    return 1;
}

static void vocoder_free_states(vocoder_channel_t *states, size_t count, size_t frame_size) {
    size_t c;
    if (states == NULL) return;
    for (c = 0u; c < count; ++c) {
        vocoder_channel_free(&states[c], frame_size);
    }
    atp_volatile_zero(states, count * sizeof(vocoder_channel_t));
    free(states);
}

/* Cepstral liftering spectral envelope estimation & formant preservation. */
static atp_error_t apply_formant_preservation(const atp_fft_plan_t *fft,
                                              vocoder_scratch_t *sc,
                                              const atp_vocoder_config_t *cfg,
                                              double pitch_factor,
                                              atp_work_budget_t *budget) {
    size_t n = cfg->frame_size;
    size_t bins = n / 2u + 1u;
    size_t lifter;
    size_t k;
    atp_error_t err;

    if (!cfg->preserve_formants || d_abs(pitch_factor - 1.0) <= 1.0e-12) {
        return ATP_OK;
    }

    if (cfg->formant_lifter_order > 0u) {
        lifter = size_min(cfg->formant_lifter_order, n / 4u);
    } else {
        double auto_l = d_round(cfg->sample_rate_hz * 0.0025);
        size_t l_sz = auto_l > 0.0 ? (size_t)auto_l : 4u;
        lifter = size_min(size_max(l_sz, 4u), n / 8u);
    }

    /* 1. Even-symmetric log-magnitude spectrum */
    for (k = 0u; k < bins; ++k) {
        double m = sc->mag[k] > 1.0e-12 ? sc->mag[k] : 1.0e-12;
        double lm = d_ln(m);
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) return err;
        sc->fft_re[k] = lm;
        sc->fft_im[k] = 0.0;
        if (k > 0u && k + 1u < bins) {
            sc->fft_re[n - k] = lm;
            sc->fft_im[n - k] = 0.0;
        }
    }

    /* 2. Inverse FFT -> real cepstrum */
    err = fft_exec_inplace(fft, sc->fft_re, sc->fft_im, 1, budget);
    if (err != ATP_OK) return err;

    /* 3. Smooth raised-cosine low-time cepstral liftering */
    sc->fft_im[0] = 0.0;
    for (k = 1u; k <= n / 2u; ++k) {
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) return err;
        if (k <= lifter) {
            double w = 0.5 * (1.0 + d_cos(ATP_PI * (double)k / (double)(lifter + 1u)));
            sc->fft_re[k] *= w;
            sc->fft_im[k] = 0.0;
            if (k < n / 2u) {
                sc->fft_re[n - k] *= w;
                sc->fft_im[n - k] = 0.0;
            }
        } else {
            sc->fft_re[k] = 0.0;
            sc->fft_im[k] = 0.0;
            if (k < n / 2u) {
                sc->fft_re[n - k] = 0.0;
                sc->fft_im[n - k] = 0.0;
            }
        }
    }

    /* 4. Forward FFT -> smooth log-spectral envelope */
    err = fft_exec_inplace(fft, sc->fft_re, sc->fft_im, 0, budget);
    if (err != ATP_OK) return err;

    for (k = 0u; k < bins; ++k) {
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) return err;
        sc->env[k] = d_exp(d_clamp(sc->fft_re[k], -40.0, 40.0));
    }

    /* 5. Warp magnitudes by E(k * pitch_factor) / E(k) */
    for (k = 0u; k < bins; ++k) {
        double target_k = (double)k * pitch_factor;
        double env_target;
        double env_curr;
        double gain;
        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) return err;
        if (target_k >= (double)(bins - 1u)) {
            env_target = sc->env[bins - 1u];
        } else {
            size_t idx = (size_t)d_floor(target_k);
            double frac = target_k - (double)idx;
            env_target = sc->env[idx] * (1.0 - frac) + sc->env[idx + 1u] * frac;
        }
        env_curr = sc->env[k] > 1.0e-12 ? sc->env[k] : 1.0e-12;
        gain = d_clamp(env_target / env_curr, 0.0625, 16.0);
        sc->mag[k] *= gain;
    }
    return ATP_OK;
}

static atp_error_t run_pv_channel_hops(vocoder_channel_t *state,
                                       const double *window,
                                       const atp_fft_plan_t *fft,
                                       vocoder_scratch_t *sc,
                                       const atp_vocoder_config_t *cfg,
                                       double pv_stretch,
                                       double pitch_factor,
                                       const atp_warp_anchor_t *warp_anchors,
                                       size_t warp_count,
                                       atp_work_budget_t *budget) {
    size_t frame_size = cfg->frame_size;
    size_t bins = frame_size / 2u + 1u;
    size_t base_hop = (frame_size / 4u) > 0u ? (frame_size / 4u) : 1u;
    double ha_f;
    double hs_f;
    atp_error_t err;

    if (pv_stretch >= 1.0) {
        ha_f = (double)base_hop / pv_stretch;
        hs_f = (double)base_hop;
    } else {
        ha_f = (double)base_hop;
        hs_f = (double)base_hop * pv_stretch;
    }

    for (;;) {
        uint64_t a_curr;
        size_t a_local;
        size_t end_local = 0u;
        uint64_t s_curr;
        size_t hs_actual;
        size_t ha_actual;
        double pos_flux = 0.0;
        double total_mag = 0.0;
        bool is_transient;
        size_t projected_pv = 0u;
        size_t i;
        size_t k;

        err = atp_work_budget_charge(budget, 1u);
        if (err != ATP_OK) return err;

        a_curr = (uint64_t)d_round(d_max(state->next_a_pos, 0.0));
        if (a_curr < state->in_base) {
            break;
        }
        if ((a_curr - state->in_base) > (uint64_t)SIZE_MAX) {
            return ATP_ERR_CHECKED_OVERFLOW;
        }
        a_local = (size_t)(a_curr - state->in_base);
        if (!checked_add_size(a_local, frame_size, &end_local)) {
            return ATP_ERR_CHECKED_OVERFLOW;
        }
        if (end_local > state->in_buf.len) {
            break;
        }

        s_curr = (uint64_t)d_round(d_max(state->next_s_pos, 0.0));
        if (!state->initialized) {
            hs_actual = 0u;
            ha_actual = 0u;
        } else {
            uint64_t ds = s_curr > state->prev_s_pos ? (s_curr - state->prev_s_pos) : 0u;
            uint64_t da = a_curr > state->prev_a_pos ? (a_curr - state->prev_a_pos) : 0u;
            hs_actual = ds < (uint64_t)(frame_size / 2u) ? (size_t)ds : (frame_size / 2u);
            ha_actual = da < (uint64_t)SIZE_MAX ? (size_t)da : SIZE_MAX;
        }

        /* 1. Window + forward iterative radix-2 FFT */
        for (i = 0u; i < frame_size; ++i) {
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            sc->fft_re[i] = ring_at(&state->in_buf, a_local + i) * window[i];
            sc->fft_im[i] = 0.0;
        }
        err = fft_exec_inplace(fft, sc->fft_re, sc->fft_im, 0, budget);
        if (err != ATP_OK) return err;

        /* 2. Polar decomposition + positive spectral flux */
        for (k = 0u; k < bins; ++k) {
            double re = sc->fft_re[k];
            double im = sc->fft_im[k];
            double m;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            if (!d_isfinite(re) || !d_isfinite(im)) {
                return ATP_ERR_NON_FINITE_OUTPUT;
            }
            m = d_hypot(re, im);
            sc->mag[k] = m;
            sc->phase[k] = d_atan2(im, re);
            total_mag += m;
            if (state->initialized && m > state->prev_mag[k]) {
                pos_flux += m - state->prev_mag[k];
            }
        }

        /* 3. Transient detection & phase advancement / identity phase-locking */
        if (!state->initialized) {
            state->flux_ema = pos_flux;
            is_transient = false;
        } else {
            double baseline = d_max(state->flux_ema, 1.0e-6);
            is_transient = cfg->transient_reset &&
                           total_mag > 1.0e-6 &&
                           pos_flux > cfg->transient_threshold * baseline;
            state->flux_ema = 0.85 * state->flux_ema + 0.15 * pos_flux;
        }

        if (!state->initialized || is_transient) {
            for (k = 0u; k < bins; ++k) {
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                sc->synth_phase[k] = sc->phase[k];
            }
        } else if (cfg->phase_locking) {
            size_t last_peak = 0u;
            size_t next_peak = bins - 1u;
            double nf = (double)frame_size;

            for (k = 0u; k < bins; ++k) {
                int left_ok = (k == 0u) || (sc->mag[k] >= sc->mag[k - 1u]);
                int right_ok = (k + 1u == bins) || (sc->mag[k] >= sc->mag[k + 1u]);
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                sc->is_peak[k] = (unsigned char)((left_ok && right_ok) ? 1 : 0);
            }
            for (k = 0u; k < bins; ++k) {
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                if (sc->is_peak[k]) {
                    last_peak = k;
                }
                sc->nearest_peak[k] = last_peak;
            }
            for (k = bins; k-- > 0u;) {
                size_t lp;
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                if (sc->is_peak[k]) {
                    next_peak = k;
                }
                lp = sc->nearest_peak[k];
                if (!sc->is_peak[lp] ||
                    (sc->is_peak[next_peak] && size_abs_diff(next_peak, k) < size_abs_diff(k, lp))) {
                    sc->nearest_peak[k] = next_peak;
                }
            }
            for (k = 0u; k < bins; ++k) {
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                if (sc->is_peak[k]) {
                    double omega_k = ATP_TWO_PI * (double)k / nf;
                    double inst_freq;
                    if (ha_actual > 0u) {
                        double ha_f64 = (double)ha_actual;
                        double expected = omega_k * ha_f64;
                        double dphi = wrap_pi(sc->phase[k] - state->prev_phase[k] - expected);
                        inst_freq = omega_k + dphi / ha_f64;
                    } else {
                        inst_freq = omega_k;
                    }
                    sc->synth_phase[k] = wrap_pi(
                        state->prev_synth_phase[k] + inst_freq * (double)hs_actual);
                }
            }
            for (k = 0u; k < bins; ++k) {
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                if (!sc->is_peak[k]) {
                    size_t p = sc->nearest_peak[k];
                    sc->synth_phase[k] = wrap_pi(
                        sc->synth_phase[p] + (sc->phase[k] - sc->phase[p]));
                }
            }
        } else {
            double nf = (double)frame_size;
            for (k = 0u; k < bins; ++k) {
                double omega_k = ATP_TWO_PI * (double)k / nf;
                double inst_freq;
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                if (ha_actual > 0u) {
                    double ha_f64 = (double)ha_actual;
                    double expected = omega_k * ha_f64;
                    double dphi = wrap_pi(sc->phase[k] - state->prev_phase[k] - expected);
                    inst_freq = omega_k + dphi / ha_f64;
                } else {
                    inst_freq = omega_k;
                }
                sc->synth_phase[k] = wrap_pi(
                    state->prev_synth_phase[k] + inst_freq * (double)hs_actual);
            }
        }

        /* Save unwarped analysis magnitudes for next hop's spectral flux */
        memcpy(state->prev_mag, sc->mag, bins * sizeof(double));

        /* 3b. Optional formant preservation via cepstral liftering */
        err = apply_formant_preservation(fft, sc, cfg, pitch_factor, budget);
        if (err != ATP_OK) return err;

        /* 4. Reconstruct conjugate-symmetric complex spectrum & run IFFT */
        for (k = 0u; k < bins; ++k) {
            double m = sc->mag[k];
            double s_sin = 0.0;
            double s_cos = 1.0;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            d_sincos(sc->synth_phase[k], &s_sin, &s_cos);
            if (k == 0u || (frame_size % 2u == 0u && k + 1u == bins)) {
                sc->fft_re[k] = m * s_cos;
                sc->fft_im[k] = 0.0;
            } else {
                sc->fft_re[k] = m * s_cos;
                sc->fft_im[k] = m * s_sin;
                sc->fft_re[frame_size - k] = m * s_cos;
                sc->fft_im[frame_size - k] = -(m * s_sin);
            }
        }
        err = fft_exec_inplace(fft, sc->fft_re, sc->fft_im, 1, budget);
        if (err != ATP_OK) return err;

        /* 5. Synthesis windowing + OLA */
        for (i = 0u; i < frame_size; ++i) {
            double s = sc->fft_re[i];
            double w = window[i];
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            if (!d_isfinite(s)) {
                return ATP_ERR_NON_FINITE_OUTPUT;
            }
            state->ola_buf[hs_actual + i] += s * w;
            state->ola_norm[hs_actual + i] += w * w;
        }

        /* 6. Emit finalized hs_actual samples & shift OLA buffer */
        if (!checked_add_size(state->pv_out_buf.len, hs_actual, &projected_pv) ||
            projected_pv > ATP_MAX_OUTPUT_FRAMES + 64u) {
            return ATP_ERR_LIMIT_EXCEEDED;
        }
        if (!ring_reserve(&state->pv_out_buf, projected_pv)) {
            return ATP_ERR_ALLOC;
        }
        for (i = 0u; i < hs_actual; ++i) {
            double v;
            err = atp_work_budget_charge(budget, 1u);
            if (err != ATP_OK) return err;
            v = state->ola_norm[i] > ATP_COLA_NORM_FLOOR
                    ? (state->ola_buf[i] / state->ola_norm[i])
                    : state->ola_buf[i];
            if (!ring_push_back(&state->pv_out_buf, flush_denormal_unchecked(v))) {
                return ATP_ERR_ALLOC;
            }
        }
        if (hs_actual > 0u) {
            size_t total_ola = frame_size * 2u;
            for (i = 0u; i < total_ola - hs_actual; ++i) {
                err = atp_work_budget_charge(budget, 1u);
                if (err != ATP_OK) return err;
                state->ola_buf[i] = state->ola_buf[i + hs_actual];
                state->ola_norm[i] = state->ola_norm[i + hs_actual];
            }
            for (i = total_ola - hs_actual; i < total_ola; ++i) {
                state->ola_buf[i] = 0.0;
                state->ola_norm[i] = 0.0;
            }
        }

        memcpy(state->prev_phase, sc->phase, bins * sizeof(double));
        memcpy(state->prev_synth_phase, sc->synth_phase, bins * sizeof(double));
        state->prev_a_pos = a_curr;
        state->prev_s_pos = s_curr;

        if (warp_anchors != NULL) {
            double next_s = state->next_s_pos + (double)base_hop;
            double out_s = next_s / pitch_factor;
            state->next_s_pos = next_s;
            state->next_a_pos = warp_invert_out_to_in(warp_anchors, warp_count, out_s);
        } else {
            state->next_a_pos += ha_f;
            state->next_s_pos += hs_f;
        }
        state->initialized = true;

        {
            uint64_t keep_from = (uint64_t)d_floor(d_max(state->next_a_pos, 0.0));
            if (keep_from > state->in_base) {
                uint64_t diff = keep_from - state->in_base;
                size_t drop = diff < (uint64_t)state->in_buf.len ? (size_t)diff : state->in_buf.len;
                if (drop > 0u) {
                    err = atp_work_budget_charge(budget, (uint64_t)drop);
                    if (err != ATP_OK) return err;
                    ring_pop_front_n(&state->in_buf, drop);
                    state->in_base += (uint64_t)drop;
                }
            }
        }
    }

    return ATP_OK;
}

static double vocoder_pitch_factor(const atp_vocoder_config_t *cfg) {
    return d_pow2(cfg->pitch_semitones / 12.0);
}

static void vocoder_reprice_targets(atp_vocoder_t *v, double new_ratio, double new_semitones) {
    const vocoder_channel_t *s0 = &v->channels_state[0];
    double new_pf = d_pow2(new_semitones / 12.0);
    double new_pv_stretch = new_ratio * new_pf;
    double unconsumed_in = (double)v->total_in_frames - s0->next_a_pos;
    double emitted_pv_end = (double)s0->pv_out_base + (double)s0->pv_out_buf.len;
    double staged_pv_end = s0->initialized ? d_max(emitted_pv_end, s0->next_s_pos) : emitted_pv_end;
    double unconsumed_pv = d_max(staged_pv_end - s0->resample_pos, 0.0);
    v->target_pv_frames_f = staged_pv_end + unconsumed_in * new_pv_stretch;
    v->target_out_frames_f =
        (double)v->total_out_frames + (unconsumed_pv / new_pf) + unconsumed_in * new_ratio;
}

atp_error_t atp_vocoder_create(const atp_vocoder_config_t *config, atp_vocoder_t **out) {
    atp_vocoder_config_t validated;
    atp_vocoder_t *v;
    size_t c;
    atp_error_t err;

    if (out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (config == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    err = validate_vocoder_config(config, &validated);
    if (err != ATP_OK) {
        return err;
    }
    v = (atp_vocoder_t *)checked_calloc(1u, sizeof(atp_vocoder_t));
    if (v == NULL) {
        return ATP_ERR_ALLOC;
    }
    v->config = validated;
    v->window = (double *)checked_calloc(validated.frame_size, sizeof(double));
    v->channels_state = (vocoder_channel_t *)checked_calloc(
        validated.channels, sizeof(vocoder_channel_t));
    if (v->window == NULL || v->channels_state == NULL) {
        atp_vocoder_destroy(&v);
        return ATP_ERR_ALLOC;
    }
    err = fft_plan_init(&v->fft, validated.frame_size);
    if (err != ATP_OK) {
        atp_vocoder_destroy(&v);
        return err;
    }
    if (!vocoder_scratch_init(&v->scratch, validated.frame_size)) {
        atp_vocoder_destroy(&v);
        return ATP_ERR_ALLOC;
    }
    fill_periodic_window(validated.window, validated.frame_size, v->window);
    for (c = 0u; c < validated.channels; ++c) {
        if (!vocoder_channel_init(&v->channels_state[c], validated.frame_size)) {
            vocoder_free_states(v->channels_state, c, validated.frame_size);
            v->channels_state = NULL;
            atp_vocoder_destroy(&v);
            return ATP_ERR_ALLOC;
        }
    }
    *out = v;
    return ATP_OK;
}

void atp_vocoder_destroy(atp_vocoder_t **vocoder) {
    atp_vocoder_t *v;
    if (vocoder == NULL || *vocoder == NULL) {
        return;
    }
    v = *vocoder;
    if (v->channels_state != NULL) {
        vocoder_free_states(v->channels_state, v->config.channels, v->config.frame_size);
        v->channels_state = NULL;
    }
    vocoder_scratch_free(&v->scratch, v->config.frame_size);
    fft_plan_free(&v->fft);
    if (v->window != NULL) {
        atp_volatile_zero(v->window, v->config.frame_size * sizeof(double));
        free(v->window);
        v->window = NULL;
    }
    atp_volatile_zero(v, sizeof(*v));
    free(v);
    *vocoder = NULL;
}

atp_error_t atp_vocoder_config(const atp_vocoder_t *vocoder, atp_vocoder_config_t *out) {
    if (vocoder == NULL || out == NULL) {
        return ATP_ERR_NULL_POINTER;
    }
    *out = vocoder->config;
    return ATP_OK;
}

uint64_t atp_vocoder_total_in_frames(const atp_vocoder_t *vocoder) {
    if (vocoder == NULL) return 0u;
    return vocoder->total_in_frames;
}

uint64_t atp_vocoder_total_out_frames(const atp_vocoder_t *vocoder) {
    if (vocoder == NULL) return 0u;
    return vocoder->total_out_frames;
}

atp_error_t atp_vocoder_set_time_ratio(atp_vocoder_t *vocoder, double ratio) {
    double r = 0.0;
    atp_error_t err;
    if (vocoder == NULL) return ATP_ERR_NULL_POINTER;
    err = atp_validate_time_ratio(ratio, &r);
    if (err != ATP_OK) return err;
    vocoder_reprice_targets(vocoder, r, vocoder->config.pitch_semitones);
    vocoder->config.time_ratio = r;
    return ATP_OK;
}

atp_error_t atp_vocoder_set_pitch_semitones(atp_vocoder_t *vocoder, double semitones) {
    double p = 0.0;
    atp_error_t err;
    if (vocoder == NULL) return ATP_ERR_NULL_POINTER;
    err = atp_validate_pitch_semitones(semitones, &p);
    if (err != ATP_OK) return err;
    vocoder_reprice_targets(vocoder, vocoder->config.time_ratio, p);
    vocoder->config.pitch_semitones = p;
    return ATP_OK;
}

atp_error_t atp_vocoder_set_preserve_formants(atp_vocoder_t *vocoder,
                                              bool preserve,
                                              size_t lifter_order) {
    if (vocoder == NULL) return ATP_ERR_NULL_POINTER;
    if (lifter_order > vocoder->config.frame_size / 4u) {
        return ATP_ERR_OUT_OF_RANGE;
    }
    vocoder->config.preserve_formants = preserve;
    vocoder->config.formant_lifter_order = lifter_order;
    return ATP_OK;
}

atp_error_t atp_vocoder_reset(atp_vocoder_t *vocoder) {
    size_t c;
    if (vocoder == NULL) return ATP_ERR_NULL_POINTER;
    for (c = 0u; c < vocoder->config.channels; ++c) {
        vocoder_channel_reset(&vocoder->channels_state[c], vocoder->config.frame_size);
    }
    vocoder->total_in_frames = 0u;
    vocoder->total_out_frames = 0u;
    vocoder->target_out_frames_f = 0.0;
    vocoder->target_pv_frames_f = 0.0;
    return ATP_OK;
}

atp_error_t atp_vocoder_process(atp_vocoder_t *vocoder,
                                const double *input,
                                size_t input_len,
                                atp_buffer_t *out_buf) {
    size_t ch_count;
    size_t input_frames;
    size_t est_out = 0u;
    double pitch_factor;
    double pv_stretch;
    size_t buffered_before;
    size_t projected_buf = 0u;
    atp_work_budget_t budget;
    atp_vec_t planar[ATP_MAX_CHANNELS];
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    vocoder_channel_t *next_states = NULL;
    size_t c;
    size_t f;
    size_t out_frames;
    atp_error_t err;

    memset(planar, 0, sizeof(planar));
    memset(ch_outputs, 0, sizeof(ch_outputs));

    if (vocoder == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    ch_count = vocoder->config.channels;
    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % ch_count != 0u) return ATP_ERR_SHAPE_MISMATCH;

    input_frames = input_len / ch_count;
    err = atp_checked_output_frames(input_frames, vocoder->config.time_ratio, &est_out);
    if (err != ATP_OK) return err;

    pitch_factor = vocoder_pitch_factor(&vocoder->config);
    pv_stretch = vocoder->config.time_ratio * pitch_factor;
    err = checked_projected_frames(input_frames, pv_stretch, ATP_MAX_PV_STRETCH, ATP_MAX_INPUT_FRAMES, &est_out);
    if (err != ATP_OK) return err;

    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = ch_count;
        return ATP_OK;
    }

    buffered_before = vocoder->channels_state[0].in_buf.len;
    if (!checked_add_size(buffered_before, input_frames, &projected_buf)) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    if (projected_buf > ATP_MAX_BUFFERED_INPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    err = checked_projected_frames(projected_buf,
                                   vocoder->config.time_ratio,
                                   ATP_MAX_TIME_RATIO,
                                   ATP_MAX_BUFFERED_INPUT_FRAMES,
                                   &est_out);
    if (err != ATP_OK) return err;
    err = checked_projected_frames(projected_buf,
                                   pv_stretch,
                                   ATP_MAX_PV_STRETCH,
                                   ATP_MAX_BUFFERED_INPUT_FRAMES,
                                   &est_out);
    if (err != ATP_OK) return err;

    atp_work_budget_default(&budget);
    err = deinterleave_and_validate(input, input_len, ch_count, &budget, planar, &input_frames);
    if (err != ATP_OK) return err;

    for (c = 0u; c < ch_count; ++c) {
        vec_init(&ch_outputs[c]);
    }
    next_states = (vocoder_channel_t *)checked_calloc(ch_count, sizeof(vocoder_channel_t));
    if (next_states == NULL) {
        for (c = 0u; c < ch_count; ++c) vec_free(&planar[c]);
        return ATP_ERR_ALLOC;
    }
    for (c = 0u; c < ch_count; ++c) {
        if (!vocoder_channel_clone(&next_states[c], &vocoder->channels_state[c], vocoder->config.frame_size)) {
            vocoder_free_states(next_states, c, vocoder->config.frame_size);
            for (f = 0u; f < ch_count; ++f) {
                vec_free(&planar[f]);
                vec_free(&ch_outputs[f]);
            }
            return ATP_ERR_ALLOC;
        }
    }

    for (c = 0u; c < ch_count; ++c) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto fail;
        if (!ring_reserve(&next_states[c].in_buf, next_states[c].in_buf.len + planar[c].len)) {
            err = ATP_ERR_ALLOC;
            goto fail;
        }
        for (f = 0u; f < planar[c].len; ++f) {
            if (!ring_push_back(&next_states[c].in_buf, planar[c].data[f])) {
                err = ATP_ERR_ALLOC;
                goto fail;
            }
        }
        err = run_pv_channel_hops(&next_states[c],
                                  vocoder->window,
                                  &vocoder->fft,
                                  &vocoder->scratch,
                                  &vocoder->config,
                                  pv_stretch,
                                  pitch_factor,
                                  NULL,
                                  0u,
                                  &budget);
        if (err != ATP_OK) goto fail;

        err = resample_ring_sinc(&next_states[c].pv_out_buf,
                                 &next_states[c].pv_out_base,
                                 &next_states[c].resample_pos,
                                 pitch_factor,
                                 0,
                                 0,
                                 0u,
                                 &budget,
                                 &ch_outputs[c]);
        if (err != ATP_OK) goto fail;
    }

    out_frames = ch_outputs[0].len;
    for (c = 1u; c < ch_count; ++c) {
        if (ch_outputs[c].len != out_frames) {
            err = ATP_ERR_SHAPE_MISMATCH;
            goto fail;
        }
    }

    err = interleave_canonical_output(ch_outputs, out_frames, ch_count, &budget, out_buf);
    if (err != ATP_OK) goto fail;

    vocoder_free_states(vocoder->channels_state, ch_count, vocoder->config.frame_size);
    vocoder->channels_state = next_states;
    vocoder->total_in_frames += (uint64_t)input_frames;
    vocoder->target_out_frames_f += (double)input_frames * vocoder->config.time_ratio;
    vocoder->target_pv_frames_f += (double)input_frames * pv_stretch;
    vocoder->total_out_frames += (uint64_t)out_frames;

    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return ATP_OK;

fail:
    vocoder_free_states(next_states, ch_count, vocoder->config.frame_size);
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return err;
}

atp_error_t atp_vocoder_flush(atp_vocoder_t *vocoder, atp_buffer_t *out_buf) {
    uint64_t target_total;
    uint64_t remaining_u64;
    size_t remaining_frames;
    double pitch_factor;
    double pv_stretch;
    uint64_t target_pv_total;
    uint64_t needed_pv_total;
    size_t ch_count;
    size_t frame_size;
    atp_work_budget_t budget;
    vocoder_channel_t *next_states = NULL;
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    size_t c;
    atp_error_t err;

    memset(ch_outputs, 0, sizeof(ch_outputs));

    if (vocoder == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    ch_count = vocoder->config.channels;
    if (vocoder->total_in_frames == 0u && vocoder->channels_state[0].in_buf.len == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = ch_count;
        return ATP_OK;
    }

    target_total = (uint64_t)d_round(d_max(vocoder->target_out_frames_f, 0.0));
    remaining_u64 = target_total > vocoder->total_out_frames
                        ? (target_total - vocoder->total_out_frames)
                        : 0u;
    if (remaining_u64 > (uint64_t)ATP_MAX_OUTPUT_FRAMES) {
        return ATP_ERR_LIMIT_EXCEEDED;
    }
    remaining_frames = (size_t)remaining_u64;

    pitch_factor = vocoder_pitch_factor(&vocoder->config);
    pv_stretch = vocoder->config.time_ratio * pitch_factor;
    target_pv_total = (uint64_t)d_round(d_max(vocoder->target_pv_frames_f, 0.0));
    needed_pv_total = target_pv_total + (uint64_t)ATP_SINC_HALF_TAPS + 16u;
    frame_size = vocoder->config.frame_size;

    atp_work_budget_default(&budget);
    for (c = 0u; c < ch_count; ++c) {
        vec_init(&ch_outputs[c]);
    }
    next_states = (vocoder_channel_t *)checked_calloc(ch_count, sizeof(vocoder_channel_t));
    if (next_states == NULL) return ATP_ERR_ALLOC;

    for (c = 0u; c < ch_count; ++c) {
        if (!vocoder_channel_clone(&next_states[c], &vocoder->channels_state[c], frame_size)) {
            vocoder_free_states(next_states, c, frame_size);
            return ATP_ERR_ALLOC;
        }
    }

    for (c = 0u; c < ch_count; ++c) {
        vocoder_channel_t *state = &next_states[c];
        uint64_t remaining_pv = needed_pv_total > state->pv_out_base
                                    ? (needed_pv_total - state->pv_out_base)
                                    : 0u;
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto fail;

        if (remaining_pv > (uint64_t)ATP_MAX_OUTPUT_FRAMES + 64u) {
            err = ATP_ERR_LIMIT_EXCEEDED;
            goto fail;
        }

        while (state->pv_out_base + (uint64_t)state->pv_out_buf.len < needed_pv_total) {
            uint64_t a_nom_global;
            size_t a_nom_local;
            size_t min_len = 0u;
            size_t before;
            err = atp_work_budget_charge(&budget, 1u);
            if (err != ATP_OK) goto fail;

            a_nom_global = (uint64_t)d_round(d_max(state->next_a_pos, 0.0));
            a_nom_local = a_nom_global > state->in_base
                              ? (size_t)(a_nom_global - state->in_base)
                              : 0u;
            if (!checked_add_size(a_nom_local, frame_size, &min_len)) {
                err = ATP_ERR_CHECKED_OVERFLOW;
                goto fail;
            }
            if (state->in_buf.len < min_len) {
                size_t pad = min_len - state->in_buf.len;
                err = atp_work_budget_charge(&budget, (uint64_t)pad);
                if (err != ATP_OK) goto fail;
                if (!ring_extend_zeros(&state->in_buf, pad)) {
                    err = ATP_ERR_ALLOC;
                    goto fail;
                }
            }
            before = state->pv_out_buf.len;
            err = run_pv_channel_hops(state,
                                      vocoder->window,
                                      &vocoder->fft,
                                      &vocoder->scratch,
                                      &vocoder->config,
                                      pv_stretch,
                                      pitch_factor,
                                      NULL,
                                      0u,
                                      &budget);
            if (err != ATP_OK) goto fail;
            if (state->pv_out_buf.len == before) {
                uint64_t avail = state->pv_out_base + (uint64_t)state->pv_out_buf.len;
                size_t missing = needed_pv_total > avail ? (size_t)(needed_pv_total - avail) : 0u;
                size_t take = size_min(missing, frame_size);
                size_t i;
                for (i = 0u; i < take; ++i) {
                    double v;
                    err = atp_work_budget_charge(&budget, 1u);
                    if (err != ATP_OK) goto fail;
                    v = state->ola_norm[i] > ATP_COLA_NORM_FLOOR
                            ? (state->ola_buf[i] / state->ola_norm[i])
                            : state->ola_buf[i];
                    if (!ring_push_back(&state->pv_out_buf, flush_denormal_unchecked(v))) {
                        err = ATP_ERR_ALLOC;
                        goto fail;
                    }
                }
                if (take < missing) {
                    size_t pad = missing - take;
                    err = atp_work_budget_charge(&budget, (uint64_t)pad);
                    if (err != ATP_OK) goto fail;
                    if (!ring_extend_zeros(&state->pv_out_buf, pad)) {
                        err = ATP_ERR_ALLOC;
                        goto fail;
                    }
                }
                break;
            }
        }

        err = resample_ring_sinc(&state->pv_out_buf,
                                 &state->pv_out_base,
                                 &state->resample_pos,
                                 pitch_factor,
                                 1,
                                 1,
                                 remaining_frames,
                                 &budget,
                                 &ch_outputs[c]);
        if (err != ATP_OK) goto fail;
        if (ch_outputs[c].len > remaining_frames) {
            ch_outputs[c].len = remaining_frames;
        }
    }

    err = interleave_canonical_output(ch_outputs, remaining_frames, ch_count, &budget, out_buf);
    if (err != ATP_OK) goto fail;

    for (c = 0u; c < ch_count; ++c) {
        vocoder_channel_reset(&next_states[c], frame_size);
    }
    vocoder_free_states(vocoder->channels_state, ch_count, frame_size);
    vocoder->channels_state = next_states;
    vocoder->total_in_frames = 0u;
    vocoder->total_out_frames = 0u;
    vocoder->target_out_frames_f = 0.0;
    vocoder->target_pv_frames_f = 0.0;

    for (c = 0u; c < ch_count; ++c) {
        vec_free(&ch_outputs[c]);
    }
    return ATP_OK;

fail:
    vocoder_free_states(next_states, ch_count, frame_size);
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&ch_outputs[c]);
    }
    return err;
}

atp_error_t atp_vocoder_render_offline(const atp_vocoder_config_t *config,
                                       const double *input,
                                       size_t input_len,
                                       atp_buffer_t *out_buf) {
    atp_vocoder_config_t validated;
    size_t input_frames;
    size_t est = 0u;
    double pf;
    atp_vocoder_t *v = NULL;
    atp_buffer_t part1 = {NULL, 0u, 0u, 0u};
    atp_buffer_t part2 = {NULL, 0u, 0u, 0u};
    size_t total_len = 0u;
    double *combined = NULL;
    atp_error_t err;

    if (config == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_vocoder_config(config, &validated);
    if (err != ATP_OK) return err;
    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % validated.channels != 0u) return ATP_ERR_SHAPE_MISMATCH;

    input_frames = input_len / validated.channels;
    err = atp_checked_output_frames(input_frames, validated.time_ratio, &est);
    if (err != ATP_OK) return err;
    pf = d_pow2(validated.pitch_semitones / 12.0);
    err = checked_projected_frames(input_frames, validated.time_ratio * pf, ATP_MAX_PV_STRETCH, ATP_MAX_INPUT_FRAMES, &est);
    if (err != ATP_OK) return err;

    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = validated.channels;
        return ATP_OK;
    }

    err = atp_vocoder_create(&validated, &v);
    if (err != ATP_OK) return err;
    err = atp_vocoder_process(v, input, input_len, &part1);
    if (err != ATP_OK) {
        atp_vocoder_destroy(&v);
        return err;
    }
    err = atp_vocoder_flush(v, &part2);
    atp_vocoder_destroy(&v);
    if (err != ATP_OK) {
        atp_buffer_free(&part1);
        return err;
    }
    if (!checked_add_size(part1.len, part2.len, &total_len)) {
        atp_buffer_free(&part1);
        atp_buffer_free(&part2);
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    if (total_len == 0u) {
        atp_buffer_free(&part1);
        atp_buffer_free(&part2);
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = validated.channels;
        return ATP_OK;
    }
    combined = (double *)checked_calloc(total_len, sizeof(double));
    if (combined == NULL) {
        atp_buffer_free(&part1);
        atp_buffer_free(&part2);
        return ATP_ERR_ALLOC;
    }
    if (part1.len > 0u) memcpy(combined, part1.samples, part1.len * sizeof(double));
    if (part2.len > 0u) memcpy(combined + part1.len, part2.samples, part2.len * sizeof(double));
    out_buf->samples = combined;
    out_buf->len = total_len;
    out_buf->frames = part1.frames + part2.frames;
    out_buf->channels = validated.channels;
    atp_buffer_free(&part1);
    atp_buffer_free(&part2);
    return ATP_OK;
}

/* ================================================================== */
/* Unified Processor, WAV Export & Spectral Peak Frequency            */
/* ================================================================== */

struct atp_processor {
    atp_mode_t mode;
    atp_wsola_t *wsola;
    atp_vocoder_t *vocoder;
};

static atp_error_t validate_unified_config(const atp_config_t *in, atp_config_t *out) {
    atp_error_t err;
    if (in == NULL || out == NULL) return ATP_ERR_NULL_POINTER;
    if (!is_valid_mode(in->mode)) return ATP_ERR_INVALID_PARAMETER;
    err = atp_validate_sample_rate(in->sample_rate_hz, &out->sample_rate_hz);
    if (err != ATP_OK) return err;
    err = atp_validate_channels(in->channels, &out->channels);
    if (err != ATP_OK) return err;
    err = atp_validate_time_ratio(in->time_ratio, &out->time_ratio);
    if (err != ATP_OK) return err;
    err = atp_validate_pitch_semitones(in->pitch_semitones, &out->pitch_semitones);
    if (err != ATP_OK) return err;
    err = atp_validate_frame_size(in->frame_size, &out->frame_size);
    if (err != ATP_OK) return err;
    err = atp_validate_search_window(in->search_window, &out->search_window);
    if (err != ATP_OK) return err;
    if (!is_valid_window(in->window)) return ATP_ERR_INVALID_PARAMETER;
    err = atp_validate_transient_threshold(in->transient_threshold, &out->transient_threshold);
    if (err != ATP_OK) return err;
    if (in->formant_lifter_order > out->frame_size / 4u) return ATP_ERR_OUT_OF_RANGE;
    if (in->mode == ATP_MODE_WSOLA && out->pitch_semitones != 0.0) {
        return ATP_ERR_INVALID_PARAMETER;
    }
    out->mode = in->mode;
    out->window = in->window;
    out->phase_locking = in->phase_locking;
    out->transient_reset = in->transient_reset;
    out->preserve_formants = in->preserve_formants;
    out->formant_lifter_order = in->formant_lifter_order;
    return ATP_OK;
}

atp_error_t atp_processor_create(const atp_config_t *config, atp_processor_t **out) {
    atp_config_t v;
    atp_processor_t *p;
    atp_error_t err;

    if (out == NULL) return ATP_ERR_NULL_POINTER;
    *out = NULL;
    if (config == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_unified_config(config, &v);
    if (err != ATP_OK) return err;

    p = (atp_processor_t *)checked_calloc(1u, sizeof(atp_processor_t));
    if (p == NULL) return ATP_ERR_ALLOC;
    p->mode = v.mode;
    if (v.mode == ATP_MODE_WSOLA) {
        atp_wsola_config_t wc;
        wc.sample_rate_hz = v.sample_rate_hz;
        wc.channels = v.channels;
        wc.time_ratio = v.time_ratio;
        wc.frame_size = v.frame_size;
        wc.search_window = v.search_window;
        err = atp_wsola_create(&wc, &p->wsola);
    } else {
        atp_vocoder_config_t vc;
        vc.sample_rate_hz = v.sample_rate_hz;
        vc.channels = v.channels;
        vc.time_ratio = v.time_ratio;
        vc.pitch_semitones = v.pitch_semitones;
        vc.frame_size = v.frame_size;
        vc.window = v.window;
        vc.phase_locking = v.phase_locking;
        vc.transient_reset = v.transient_reset;
        vc.transient_threshold = v.transient_threshold;
        vc.preserve_formants = v.preserve_formants;
        vc.formant_lifter_order = v.formant_lifter_order;
        err = atp_vocoder_create(&vc, &p->vocoder);
    }
    if (err != ATP_OK) {
        atp_processor_destroy(&p);
        return err;
    }
    *out = p;
    return ATP_OK;
}

void atp_processor_destroy(atp_processor_t **proc) {
    atp_processor_t *p;
    if (proc == NULL || *proc == NULL) return;
    p = *proc;
    atp_wsola_destroy(&p->wsola);
    atp_vocoder_destroy(&p->vocoder);
    atp_volatile_zero(p, sizeof(*p));
    free(p);
    *proc = NULL;
}

atp_error_t atp_processor_mode(const atp_processor_t *proc, atp_mode_t *out) {
    if (proc == NULL || out == NULL) return ATP_ERR_NULL_POINTER;
    *out = proc->mode;
    return ATP_OK;
}

uint64_t atp_processor_total_in_frames(const atp_processor_t *proc) {
    if (proc == NULL) return 0u;
    return proc->mode == ATP_MODE_WSOLA
               ? atp_wsola_total_in_frames(proc->wsola)
               : atp_vocoder_total_in_frames(proc->vocoder);
}

uint64_t atp_processor_total_out_frames(const atp_processor_t *proc) {
    if (proc == NULL) return 0u;
    return proc->mode == ATP_MODE_WSOLA
               ? atp_wsola_total_out_frames(proc->wsola)
               : atp_vocoder_total_out_frames(proc->vocoder);
}

atp_error_t atp_processor_reset(atp_processor_t *proc) {
    if (proc == NULL) return ATP_ERR_NULL_POINTER;
    return proc->mode == ATP_MODE_WSOLA
               ? atp_wsola_reset(proc->wsola)
               : atp_vocoder_reset(proc->vocoder);
}

atp_error_t atp_processor_process(atp_processor_t *proc,
                                  const double *input,
                                  size_t input_len,
                                  atp_buffer_t *out_buf) {
    if (proc == NULL) return ATP_ERR_NULL_POINTER;
    return proc->mode == ATP_MODE_WSOLA
               ? atp_wsola_process(proc->wsola, input, input_len, out_buf)
               : atp_vocoder_process(proc->vocoder, input, input_len, out_buf);
}

atp_error_t atp_processor_flush(atp_processor_t *proc, atp_buffer_t *out_buf) {
    if (proc == NULL) return ATP_ERR_NULL_POINTER;
    return proc->mode == ATP_MODE_WSOLA
               ? atp_wsola_flush(proc->wsola, out_buf)
               : atp_vocoder_flush(proc->vocoder, out_buf);
}

atp_error_t atp_processor_render_offline(const atp_config_t *config,
                                         const double *input,
                                         size_t input_len,
                                         atp_buffer_t *out_buf) {
    atp_config_t v;
    atp_error_t err;
    if (config == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_unified_config(config, &v);
    if (err != ATP_OK) return err;
    if (v.mode == ATP_MODE_WSOLA) {
        atp_wsola_config_t wc;
        wc.sample_rate_hz = v.sample_rate_hz;
        wc.channels = v.channels;
        wc.time_ratio = v.time_ratio;
        wc.frame_size = v.frame_size;
        wc.search_window = v.search_window;
        return atp_wsola_render_offline(&wc, input, input_len, out_buf);
    } else {
        atp_vocoder_config_t vc;
        vc.sample_rate_hz = v.sample_rate_hz;
        vc.channels = v.channels;
        vc.time_ratio = v.time_ratio;
        vc.pitch_semitones = v.pitch_semitones;
        vc.frame_size = v.frame_size;
        vc.window = v.window;
        vc.phase_locking = v.phase_locking;
        vc.transient_reset = v.transient_reset;
        vc.transient_threshold = v.transient_threshold;
        vc.preserve_formants = v.preserve_formants;
        vc.formant_lifter_order = v.formant_lifter_order;
        return atp_vocoder_render_offline(&vc, input, input_len, out_buf);
    }
}

static void write_u16_le(uint8_t *dst, uint16_t v) {
    dst[0] = (uint8_t)(v & 0xFFu);
    dst[1] = (uint8_t)((v >> 8u) & 0xFFu);
}

static void write_u32_le(uint8_t *dst, uint32_t v) {
    dst[0] = (uint8_t)(v & 0xFFu);
    dst[1] = (uint8_t)((v >> 8u) & 0xFFu);
    dst[2] = (uint8_t)((v >> 16u) & 0xFFu);
    dst[3] = (uint8_t)((v >> 24u) & 0xFFu);
}

static int16_t float_to_pcm16(double x) {
    double r;
    if (!d_isfinite(x)) return 0;
    if (x >= 1.0) return 32767;
    if (x <= -1.0) return -32768;
    if (x >= 0.0) {
        r = d_round(x * 32767.0);
        if (r >= 32767.0) return 32767;
        return (int16_t)r;
    }
    r = d_round(x * 32768.0);
    if (r <= -32768.0) return -32768;
    return (int16_t)r;
}

atp_error_t atp_processor_render_offline_wav(const atp_config_t *config,
                                             const double *input,
                                             size_t input_len,
                                             atp_wav_bytes_t *out_wav) {
    atp_config_t v;
    size_t input_frames;
    double sr_round;
    uint32_t sr_u32;
    uint16_t ch_u16;
    size_t est_out_frames = 0u;
    size_t est_total_samples = 0u;
    double est_duration;
    uint64_t data_bytes_u64 = 0u;
    uint64_t wav_bytes_u64 = 0u;
    uint32_t block_align;
    uint32_t byte_rate;
    atp_buffer_t rendered = {NULL, 0u, 0u, 0u};
    uint64_t actual_data_bytes = 0u;
    uint64_t actual_wav_bytes = 0u;
    uint8_t *buf = NULL;
    size_t i;
    atp_error_t err;

    if (out_wav == NULL) return ATP_ERR_NULL_POINTER;
    out_wav->data = NULL;
    out_wav->len = 0u;
    if (config == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_unified_config(config, &v);
    if (err != ATP_OK) return err;
    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % v.channels != 0u) return ATP_ERR_SHAPE_MISMATCH;

    input_frames = input_len / v.channels;
    if (input_frames == 0u) return ATP_ERR_PCM_EXPORT_ERROR;
    if (v.channels > ATP_WAV_MAX_CHANNELS) return ATP_ERR_PCM_EXPORT_ERROR;

    sr_round = d_round(v.sample_rate_hz);
    if (d_abs(v.sample_rate_hz - sr_round) > 1.0e-9 ||
        sr_round < 8000.0 || sr_round > ATP_WAV_MAX_SAMPLE_RATE_HZ) {
        return ATP_ERR_PCM_EXPORT_ERROR;
    }
    sr_u32 = (uint32_t)sr_round;
    ch_u16 = (uint16_t)v.channels;

    err = atp_checked_output_frames(input_frames, v.time_ratio, &est_out_frames);
    if (err != ATP_OK) return err;
    err = atp_checked_interleaved_len(est_out_frames, v.channels, &est_total_samples);
    if (err != ATP_OK) return err;
    if (est_total_samples > ATP_WAV_MAX_SAMPLES) return ATP_ERR_PCM_EXPORT_ERROR;

    est_duration = (double)est_total_samples / v.sample_rate_hz;
    if (!d_isfinite(est_duration) || est_duration > ATP_WAV_MAX_DURATION_SEC) {
        return ATP_ERR_PCM_EXPORT_ERROR;
    }
    if (!checked_mul_u64((uint64_t)est_total_samples, 2u, &data_bytes_u64) ||
        !checked_add_u64(data_bytes_u64, (uint64_t)ATP_WAV_HEADER_BYTES, &wav_bytes_u64) ||
        wav_bytes_u64 > (uint64_t)ATP_WAV_MAX_BYTES) {
        return ATP_ERR_PCM_EXPORT_ERROR;
    }

    err = atp_processor_render_offline(&v, input, input_len, &rendered);
    if (err != ATP_OK) return err;

    if (rendered.len > ATP_WAV_MAX_SAMPLES ||
        !checked_mul_u64((uint64_t)rendered.len, 2u, &actual_data_bytes) ||
        !checked_add_u64(actual_data_bytes, (uint64_t)ATP_WAV_HEADER_BYTES, &actual_wav_bytes) ||
        actual_wav_bytes > (uint64_t)ATP_WAV_MAX_BYTES ||
        actual_data_bytes > (uint64_t)UINT32_MAX - 36u) {
        atp_buffer_free(&rendered);
        return ATP_ERR_PCM_EXPORT_ERROR;
    }

    buf = (uint8_t *)checked_calloc((size_t)actual_wav_bytes, 1u);
    if (buf == NULL) {
        atp_buffer_free(&rendered);
        return ATP_ERR_ALLOC;
    }

    block_align = (uint32_t)ch_u16 * 2u;
    byte_rate = sr_u32 * block_align;

    memcpy(buf + 0, "RIFF", 4u);
    write_u32_le(buf + 4, (uint32_t)(36u + actual_data_bytes));
    memcpy(buf + 8, "WAVE", 4u);
    memcpy(buf + 12, "fmt ", 4u);
    write_u32_le(buf + 16, 16u);
    write_u16_le(buf + 20, 1u);
    write_u16_le(buf + 22, ch_u16);
    write_u32_le(buf + 24, sr_u32);
    write_u32_le(buf + 28, byte_rate);
    write_u16_le(buf + 32, (uint16_t)block_align);
    write_u16_le(buf + 34, 16u);
    memcpy(buf + 36, "data", 4u);
    write_u32_le(buf + 40, (uint32_t)actual_data_bytes);

    for (i = 0u; i < rendered.len; ++i) {
        int16_t s = float_to_pcm16(rendered.samples[i]);
        write_u16_le(buf + ATP_WAV_HEADER_BYTES + i * 2u, (uint16_t)s);
    }

    atp_buffer_free(&rendered);
    out_wav->data = buf;
    out_wav->len = (size_t)actual_wav_bytes;
    return ATP_OK;
}

atp_error_t atp_measure_peak_frequency_hz(const double *signal,
                                          size_t len,
                                          double sample_rate_hz,
                                          size_t n_fft,
                                          double *out_freq_hz) {
    double sr = 0.0;
    size_t nf = 0u;
    size_t hop;
    size_t bins;
    atp_work_budget_t budget;
    double *canon = NULL;
    double *win = NULL;
    double *re = NULL;
    double *im = NULL;
    double *avg_mag = NULL;
    atp_fft_plan_t plan;
    size_t pos;
    size_t num_frames = 0u;
    size_t i;
    size_t k;
    size_t peak_bin = 0u;
    double peak_val = -1.0;
    double refined_bin;
    atp_error_t err;

    if (signal == NULL || out_freq_hz == NULL) return ATP_ERR_NULL_POINTER;
    err = atp_validate_sample_rate(sample_rate_hz, &sr);
    if (err != ATP_OK) return err;
    err = atp_validate_frame_size(n_fft, &nf);
    if (err != ATP_OK) return err;
    if (len > ATP_MAX_INPUT_FRAMES) return ATP_ERR_LIMIT_EXCEEDED;
    if (len < nf) return ATP_ERR_INVALID_PARAMETER;

    atp_work_budget_default(&budget);
    bins = nf / 2u + 1u;
    hop = (nf / 2u) > 0u ? (nf / 2u) : 1u;
    {
        /* Deterministic cost: canonicalise len + per-frame (1 + nf + fft + bins) + peak scan. */
        uint64_t frames_u = (uint64_t)((len - nf) / hop) + 1u;
        uint64_t per_frame = 1u + (uint64_t)nf + fft_exec_cost(nf, 0) + (uint64_t)bins;
        uint64_t total = (uint64_t)len + frames_u * per_frame + (uint64_t)bins;
        err = budget_precheck(&budget, total);
        if (err != ATP_OK) return err;
    }

    memset(&plan, 0, sizeof(plan));
    canon = (double *)checked_calloc(len, sizeof(double));
    win = (double *)checked_calloc(nf, sizeof(double));
    re = (double *)checked_calloc(nf, sizeof(double));
    im = (double *)checked_calloc(nf, sizeof(double));
    avg_mag = (double *)checked_calloc(bins, sizeof(double));
    if (!canon || !win || !re || !im || !avg_mag) {
        err = ATP_ERR_ALLOC;
        goto cleanup;
    }
    err = fft_plan_init(&plan, nf);
    if (err != ATP_OK) goto cleanup;
    fill_periodic_window(ATP_WINDOW_HANN, nf, win);

    for (i = 0u; i < len; ++i) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto cleanup;
        err = atp_canonicalize_input_sample(signal[i], &canon[i]);
        if (err != ATP_OK) goto cleanup;
    }

    for (pos = 0u; pos + nf <= len; pos += hop) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto cleanup;
        for (i = 0u; i < nf; ++i) {
            err = atp_work_budget_charge(&budget, 1u);
            if (err != ATP_OK) goto cleanup;
            re[i] = canon[pos + i] * win[i];
            im[i] = 0.0;
        }
        err = fft_exec_inplace(&plan, re, im, 0, &budget);
        if (err != ATP_OK) goto cleanup;
        for (k = 0u; k < bins; ++k) {
            err = atp_work_budget_charge(&budget, 1u);
            if (err != ATP_OK) goto cleanup;
            avg_mag[k] += d_hypot(re[k], im[k]);
        }
        num_frames += 1u;
    }
    if (num_frames == 0u) {
        err = ATP_ERR_INVALID_PARAMETER;
        goto cleanup;
    }

    for (k = 0u; k < bins; ++k) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto cleanup;
        if (avg_mag[k] > peak_val) {
            peak_val = avg_mag[k];
            peak_bin = k;
        }
    }

    if (peak_bin > 0u && peak_bin + 1u < bins) {
        double alpha = avg_mag[peak_bin - 1u];
        double beta = avg_mag[peak_bin];
        double gamma = avg_mag[peak_bin + 1u];
        double denom = alpha - 2.0 * beta + gamma;
        if (d_abs(denom) > 1.0e-18) {
            double delta = d_clamp(0.5 * (alpha - gamma) / denom, -0.5, 0.5);
            refined_bin = (double)peak_bin + delta;
        } else {
            refined_bin = (double)peak_bin;
        }
    } else {
        refined_bin = (double)peak_bin;
    }

    *out_freq_hz = refined_bin * sr / (double)nf;
    err = ATP_OK;

cleanup:
    fft_plan_free(&plan);
    if (canon) { atp_volatile_zero(canon, len * sizeof(double)); free(canon); }
    if (win) { atp_volatile_zero(win, nf * sizeof(double)); free(win); }
    if (re) { atp_volatile_zero(re, nf * sizeof(double)); free(re); }
    if (im) { atp_volatile_zero(im, nf * sizeof(double)); free(im); }
    if (avg_mag) { atp_volatile_zero(avg_mag, bins * sizeof(double)); free(avg_mag); }
    return err;
}

/* ================================================================== */
/* Varispeed Resampler Implementation                                 */
/* ================================================================== */

typedef struct {
    atp_ring_t buf;
    uint64_t base;
    double pos;
} varispeed_channel_t;

struct atp_varispeed {
    atp_varispeed_config_t config;
    varispeed_channel_t *channels_state;
    uint64_t total_in_frames;
    uint64_t total_out_frames;
    double target_out_frames_f;
};

static atp_error_t validate_varispeed_config(const atp_varispeed_config_t *in,
                                             atp_varispeed_config_t *out) {
    atp_error_t err;
    if (in == NULL || out == NULL) return ATP_ERR_NULL_POINTER;
    err = atp_validate_sample_rate(in->sample_rate_hz, &out->sample_rate_hz);
    if (err != ATP_OK) return err;
    err = atp_validate_channels(in->channels, &out->channels);
    if (err != ATP_OK) return err;
    err = atp_validate_time_ratio(in->speed_ratio, &out->speed_ratio);
    return err;
}

static void varispeed_free_states(varispeed_channel_t *states, size_t count) {
    size_t c;
    if (states == NULL) return;
    for (c = 0u; c < count; ++c) {
        ring_free(&states[c].buf);
    }
    atp_volatile_zero(states, count * sizeof(varispeed_channel_t));
    free(states);
}

atp_error_t atp_varispeed_create(const atp_varispeed_config_t *config,
                                 atp_varispeed_t **out) {
    atp_varispeed_config_t v;
    atp_varispeed_t *vs;
    size_t c;
    atp_error_t err;

    if (out == NULL) return ATP_ERR_NULL_POINTER;
    *out = NULL;
    if (config == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_varispeed_config(config, &v);
    if (err != ATP_OK) return err;

    vs = (atp_varispeed_t *)checked_calloc(1u, sizeof(atp_varispeed_t));
    if (vs == NULL) return ATP_ERR_ALLOC;
    vs->config = v;
    vs->channels_state = (varispeed_channel_t *)checked_calloc(
        v.channels, sizeof(varispeed_channel_t));
    if (vs->channels_state == NULL) {
        atp_varispeed_destroy(&vs);
        return ATP_ERR_ALLOC;
    }
    for (c = 0u; c < v.channels; ++c) {
        ring_init(&vs->channels_state[c].buf);
    }
    *out = vs;
    return ATP_OK;
}

void atp_varispeed_destroy(atp_varispeed_t **vs) {
    atp_varispeed_t *p;
    if (vs == NULL || *vs == NULL) return;
    p = *vs;
    if (p->channels_state != NULL) {
        varispeed_free_states(p->channels_state, p->config.channels);
        p->channels_state = NULL;
    }
    atp_volatile_zero(p, sizeof(*p));
    free(p);
    *vs = NULL;
}

atp_error_t atp_varispeed_config(const atp_varispeed_t *vs, atp_varispeed_config_t *out) {
    if (vs == NULL || out == NULL) return ATP_ERR_NULL_POINTER;
    *out = vs->config;
    return ATP_OK;
}

uint64_t atp_varispeed_total_in_frames(const atp_varispeed_t *vs) {
    if (vs == NULL) return 0u;
    return vs->total_in_frames;
}

uint64_t atp_varispeed_total_out_frames(const atp_varispeed_t *vs) {
    if (vs == NULL) return 0u;
    return vs->total_out_frames;
}

atp_error_t atp_varispeed_set_speed_ratio(atp_varispeed_t *vs, double speed_ratio) {
    double r = 0.0;
    double unconsumed_in;
    atp_error_t err;
    if (vs == NULL) return ATP_ERR_NULL_POINTER;
    err = atp_validate_time_ratio(speed_ratio, &r);
    if (err != ATP_OK) return err;
    unconsumed_in = d_max((double)vs->total_in_frames - vs->channels_state[0].pos, 0.0);
    vs->target_out_frames_f = (double)vs->total_out_frames + (unconsumed_in / r);
    vs->config.speed_ratio = r;
    return ATP_OK;
}

atp_error_t atp_varispeed_reset(atp_varispeed_t *vs) {
    size_t c;
    if (vs == NULL) return ATP_ERR_NULL_POINTER;
    for (c = 0u; c < vs->config.channels; ++c) {
        ring_clear(&vs->channels_state[c].buf);
        vs->channels_state[c].base = 0u;
        vs->channels_state[c].pos = 0.0;
    }
    vs->total_in_frames = 0u;
    vs->total_out_frames = 0u;
    vs->target_out_frames_f = 0.0;
    return ATP_OK;
}

atp_error_t atp_varispeed_process(atp_varispeed_t *vs,
                                  const double *input,
                                  size_t input_len,
                                  atp_buffer_t *out_buf) {
    size_t ch_count;
    size_t input_frames;
    size_t est_out = 0u;
    size_t buffered_before;
    size_t projected_buf = 0u;
    atp_work_budget_t budget;
    atp_vec_t planar[ATP_MAX_CHANNELS];
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    varispeed_channel_t *next_states = NULL;
    size_t c;
    size_t f;
    size_t out_frames;
    atp_error_t err;

    memset(planar, 0, sizeof(planar));
    memset(ch_outputs, 0, sizeof(ch_outputs));

    if (vs == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    ch_count = vs->config.channels;
    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % ch_count != 0u) return ATP_ERR_SHAPE_MISMATCH;

    input_frames = input_len / ch_count;
    err = atp_checked_output_frames(input_frames, 1.0 / vs->config.speed_ratio, &est_out);
    if (err != ATP_OK) return err;
    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = ch_count;
        return ATP_OK;
    }

    buffered_before = vs->channels_state[0].buf.len;
    if (!checked_add_size(buffered_before, input_frames, &projected_buf)) {
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    if (projected_buf > ATP_MAX_BUFFERED_INPUT_FRAMES) return ATP_ERR_LIMIT_EXCEEDED;
    err = checked_projected_frames(projected_buf,
                                   1.0 / vs->config.speed_ratio,
                                   ATP_MAX_TIME_RATIO,
                                   ATP_MAX_BUFFERED_INPUT_FRAMES,
                                   &est_out);
    if (err != ATP_OK) return err;

    atp_work_budget_default(&budget);
    err = deinterleave_and_validate(input, input_len, ch_count, &budget, planar, &input_frames);
    if (err != ATP_OK) return err;

    for (c = 0u; c < ch_count; ++c) vec_init(&ch_outputs[c]);
    next_states = (varispeed_channel_t *)checked_calloc(ch_count, sizeof(varispeed_channel_t));
    if (next_states == NULL) {
        for (c = 0u; c < ch_count; ++c) vec_free(&planar[c]);
        return ATP_ERR_ALLOC;
    }
    for (c = 0u; c < ch_count; ++c) {
        if (!ring_clone(&next_states[c].buf, &vs->channels_state[c].buf)) {
            varispeed_free_states(next_states, c);
            for (f = 0u; f < ch_count; ++f) {
                vec_free(&planar[f]);
                vec_free(&ch_outputs[f]);
            }
            return ATP_ERR_ALLOC;
        }
        next_states[c].base = vs->channels_state[c].base;
        next_states[c].pos = vs->channels_state[c].pos;
    }

    for (c = 0u; c < ch_count; ++c) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto fail;
        if (!ring_reserve(&next_states[c].buf, next_states[c].buf.len + planar[c].len)) {
            err = ATP_ERR_ALLOC;
            goto fail;
        }
        for (f = 0u; f < planar[c].len; ++f) {
            if (!ring_push_back(&next_states[c].buf, planar[c].data[f])) {
                err = ATP_ERR_ALLOC;
                goto fail;
            }
        }
        err = resample_ring_sinc(&next_states[c].buf,
                                 &next_states[c].base,
                                 &next_states[c].pos,
                                 vs->config.speed_ratio,
                                 0,
                                 0,
                                 0u,
                                 &budget,
                                 &ch_outputs[c]);
        if (err != ATP_OK) goto fail;
    }

    out_frames = ch_outputs[0].len;
    for (c = 1u; c < ch_count; ++c) {
        if (ch_outputs[c].len != out_frames) {
            err = ATP_ERR_SHAPE_MISMATCH;
            goto fail;
        }
    }

    err = interleave_canonical_output(ch_outputs, out_frames, ch_count, &budget, out_buf);
    if (err != ATP_OK) goto fail;

    varispeed_free_states(vs->channels_state, ch_count);
    vs->channels_state = next_states;
    vs->total_in_frames += (uint64_t)input_frames;
    vs->target_out_frames_f += (double)input_frames / vs->config.speed_ratio;
    vs->total_out_frames += (uint64_t)out_frames;

    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return ATP_OK;

fail:
    varispeed_free_states(next_states, ch_count);
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return err;
}

atp_error_t atp_varispeed_flush(atp_varispeed_t *vs, atp_buffer_t *out_buf) {
    uint64_t target_total;
    uint64_t remaining_u64;
    size_t remaining_frames;
    size_t ch_count;
    atp_work_budget_t budget;
    varispeed_channel_t *next_states = NULL;
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    size_t c;
    atp_error_t err;

    memset(ch_outputs, 0, sizeof(ch_outputs));

    if (vs == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    ch_count = vs->config.channels;
    if (vs->total_in_frames == 0u && vs->channels_state[0].buf.len == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = ch_count;
        return ATP_OK;
    }

    target_total = (uint64_t)d_round(d_max(vs->target_out_frames_f, 0.0));
    remaining_u64 = target_total > vs->total_out_frames
                        ? (target_total - vs->total_out_frames)
                        : 0u;
    if (remaining_u64 > (uint64_t)ATP_MAX_OUTPUT_FRAMES) return ATP_ERR_LIMIT_EXCEEDED;
    remaining_frames = (size_t)remaining_u64;

    atp_work_budget_default(&budget);
    for (c = 0u; c < ch_count; ++c) vec_init(&ch_outputs[c]);
    next_states = (varispeed_channel_t *)checked_calloc(ch_count, sizeof(varispeed_channel_t));
    if (next_states == NULL) return ATP_ERR_ALLOC;

    for (c = 0u; c < ch_count; ++c) {
        if (!ring_clone(&next_states[c].buf, &vs->channels_state[c].buf)) {
            varispeed_free_states(next_states, c);
            return ATP_ERR_ALLOC;
        }
        next_states[c].base = vs->channels_state[c].base;
        next_states[c].pos = vs->channels_state[c].pos;
    }

    for (c = 0u; c < ch_count; ++c) {
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto fail;
        err = resample_ring_sinc(&next_states[c].buf,
                                 &next_states[c].base,
                                 &next_states[c].pos,
                                 vs->config.speed_ratio,
                                 1,
                                 1,
                                 remaining_frames,
                                 &budget,
                                 &ch_outputs[c]);
        if (err != ATP_OK) goto fail;
        if (ch_outputs[c].len > remaining_frames) {
            ch_outputs[c].len = remaining_frames;
        }
    }

    err = interleave_canonical_output(ch_outputs, remaining_frames, ch_count, &budget, out_buf);
    if (err != ATP_OK) goto fail;

    for (c = 0u; c < ch_count; ++c) {
        ring_clear(&next_states[c].buf);
        next_states[c].base = 0u;
        next_states[c].pos = 0.0;
    }
    varispeed_free_states(vs->channels_state, ch_count);
    vs->channels_state = next_states;
    vs->total_in_frames = 0u;
    vs->total_out_frames = 0u;
    vs->target_out_frames_f = 0.0;

    for (c = 0u; c < ch_count; ++c) vec_free(&ch_outputs[c]);
    return ATP_OK;

fail:
    varispeed_free_states(next_states, ch_count);
    for (c = 0u; c < ch_count; ++c) vec_free(&ch_outputs[c]);
    return err;
}

atp_error_t atp_varispeed_render_offline(const atp_varispeed_config_t *config,
                                         const double *input,
                                         size_t input_len,
                                         atp_buffer_t *out_buf) {
    atp_varispeed_config_t v;
    size_t input_frames;
    size_t est = 0u;
    atp_varispeed_t *vs = NULL;
    atp_buffer_t p1 = {NULL, 0u, 0u, 0u};
    atp_buffer_t p2 = {NULL, 0u, 0u, 0u};
    size_t total_len = 0u;
    double *combined = NULL;
    atp_error_t err;

    if (config == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_varispeed_config(config, &v);
    if (err != ATP_OK) return err;
    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % v.channels != 0u) return ATP_ERR_SHAPE_MISMATCH;

    input_frames = input_len / v.channels;
    err = atp_checked_output_frames(input_frames, 1.0 / v.speed_ratio, &est);
    if (err != ATP_OK) return err;
    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = v.channels;
        return ATP_OK;
    }

    err = atp_varispeed_create(&v, &vs);
    if (err != ATP_OK) return err;
    err = atp_varispeed_process(vs, input, input_len, &p1);
    if (err != ATP_OK) {
        atp_varispeed_destroy(&vs);
        return err;
    }
    err = atp_varispeed_flush(vs, &p2);
    atp_varispeed_destroy(&vs);
    if (err != ATP_OK) {
        atp_buffer_free(&p1);
        return err;
    }
    if (!checked_add_size(p1.len, p2.len, &total_len)) {
        atp_buffer_free(&p1);
        atp_buffer_free(&p2);
        return ATP_ERR_CHECKED_OVERFLOW;
    }
    if (total_len == 0u) {
        atp_buffer_free(&p1);
        atp_buffer_free(&p2);
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = v.channels;
        return ATP_OK;
    }
    combined = (double *)checked_calloc(total_len, sizeof(double));
    if (combined == NULL) {
        atp_buffer_free(&p1);
        atp_buffer_free(&p2);
        return ATP_ERR_ALLOC;
    }
    if (p1.len > 0u) memcpy(combined, p1.samples, p1.len * sizeof(double));
    if (p2.len > 0u) memcpy(combined + p1.len, p2.samples, p2.len * sizeof(double));
    out_buf->samples = combined;
    out_buf->len = total_len;
    out_buf->frames = p1.frames + p2.frames;
    out_buf->channels = v.channels;
    atp_buffer_free(&p1);
    atp_buffer_free(&p2);
    return ATP_OK;
}

/* ================================================================== */
/* Beat-Sync Warp & Tempo-Ramp Implementation                         */
/* ================================================================== */

/* Largest-magnitude-preserving 1-ULP step for a strictly positive finite double. */
static double positive_double_step(double x, int up) {
    uint64_t bits;
    memcpy(&bits, &x, sizeof(bits));
    bits = up ? bits + 1u : bits - 1u;
    memcpy(&x, &bits, sizeof(bits));
    return x;
}

/* Next ramp anchor output position: clamp the segment's dout into
 * [din * MIN_TIME_RATIO, din * MAX_TIME_RATIO] and nudge one ULP inward
 * whenever (next - prev) / din still rounds outside [MIN, MAX], so that
 * internally generated anchors always satisfy validate_warp_anchors. */
static double ramp_next_out(double prev_out, double din, double raw_next_out) {
    double dout = d_clamp(raw_next_out - prev_out, din * ATP_MIN_TIME_RATIO, din * ATP_MAX_TIME_RATIO);
    double next = prev_out + dout;
    int guard;
    for (guard = 0; guard < 8; ++guard) {
        double ratio;
        if (next > (double)ATP_MAX_OUTPUT_FRAMES) {
            next = (double)ATP_MAX_OUTPUT_FRAMES;
        }
        ratio = (next - prev_out) / din;
        if (ratio > ATP_MAX_TIME_RATIO) {
            next = positive_double_step(next, 0);
        } else if (ratio < ATP_MIN_TIME_RATIO) {
            next = positive_double_step(next, 1);
        } else {
            break;
        }
    }
    return next;
}

atp_error_t atp_build_bpm_ramp_anchors(size_t input_frames,
                                       double source_bpm,
                                       double start_bpm,
                                       double end_bpm,
                                       atp_warp_anchor_t *out_anchors,
                                       size_t max_anchors,
                                       size_t *out_count) {
    double sb = 0.0;
    double b0 = 0.0;
    double b1 = 0.0;
    double r0;
    double r1;
    size_t segs;
    size_t i;
    double acc_out = 0.0;
    double prev_in = 0.0;
    atp_error_t err;

    if (out_anchors == NULL || out_count == NULL) return ATP_ERR_NULL_POINTER;
    if (input_frames == 0u) return ATP_ERR_ZERO_DIMENSION;
    if (input_frames > ATP_MAX_INPUT_FRAMES) return ATP_ERR_LIMIT_EXCEEDED;

    err = atp_validate_finite_non_subnormal(source_bpm, &sb);
    if (err != ATP_OK) return err;
    err = atp_validate_finite_non_subnormal(start_bpm, &b0);
    if (err != ATP_OK) return err;
    err = atp_validate_finite_non_subnormal(end_bpm, &b1);
    if (err != ATP_OK) return err;
    if (sb == 0.0 || b0 == 0.0 || b1 == 0.0) return ATP_ERR_ZERO_DIVISION;
    if (sb < 0.0 || b0 < 0.0 || b1 < 0.0) return ATP_ERR_OUT_OF_RANGE;

    err = atp_validate_time_ratio(sb / b0, &r0);
    if (err != ATP_OK) return err;
    err = atp_validate_time_ratio(sb / b1, &r1);
    if (err != ATP_OK) return err;

    if (max_anchors < 2u) return ATP_ERR_INVALID_PARAMETER;
    segs = size_min(64u, max_anchors - 1u);
    if (segs > input_frames) segs = input_frames;
    if (segs == 0u) segs = 1u;

    out_anchors[0].input_frame = 0.0;
    out_anchors[0].output_frame = 0.0;
    for (i = 1u; i <= segs; ++i) {
        double frac_mid = ((double)i - 0.5) / (double)segs;
        double bpm_mid = b0 + (b1 - b0) * frac_mid;
        double r_mid = sb / bpm_mid;
        double in_pos = (i == segs) ? (double)input_frames : ((double)input_frames * (double)i / (double)segs);
        double din = in_pos - prev_in;
        double next_out = ramp_next_out(acc_out, din, acc_out + din * r_mid);
        acc_out = next_out;
        prev_in = in_pos;
        out_anchors[i].input_frame = in_pos;
        out_anchors[i].output_frame = acc_out;
    }
    *out_count = segs + 1u;
    return ATP_OK;
}

static atp_error_t render_beat_sync_wsola(const atp_config_t *v,
                                          const double *input,
                                          size_t input_len,
                                          const atp_warp_anchor_t *anchors,
                                          size_t anchor_count,
                                          size_t target_out_frames,
                                          atp_buffer_t *out_buf) {
    atp_work_budget_t budget;
    atp_vec_t planar[ATP_MAX_CHANNELS];
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    double *window = NULL;
    wsola_channel_t *states = NULL;
    size_t input_frames = 0u;
    size_t ch_count = v->channels;
    size_t frame_size = v->frame_size;
    size_t hs = frame_size / 2u;
    size_t search_window = v->search_window;
    size_t c;
    size_t f;
    atp_error_t err;

    atp_work_budget_default(&budget);
    err = deinterleave_and_validate(input, input_len, ch_count, &budget, planar, &input_frames);
    if (err != ATP_OK) return err;

    for (c = 0u; c < ch_count; ++c) vec_init(&ch_outputs[c]);
    window = (double *)checked_calloc(frame_size, sizeof(double));
    states = (wsola_channel_t *)checked_calloc(ch_count, sizeof(wsola_channel_t));
    if (!window || !states) {
        err = ATP_ERR_ALLOC;
        goto cleanup;
    }
    fill_periodic_window(ATP_WINDOW_HANN, frame_size, window);
    for (c = 0u; c < ch_count; ++c) {
        if (!wsola_channel_init(&states[c], frame_size)) {
            wsola_free_states(states, c, frame_size);
            states = NULL;
            err = ATP_ERR_ALLOC;
            goto cleanup;
        }
    }

    for (c = 0u; c < ch_count; ++c) {
        uint64_t out_cursor = 0u;
        wsola_channel_t *st = &states[c];
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto cleanup;

        if (!ring_reserve(&st->in_buf, planar[c].len + frame_size + search_window)) {
            err = ATP_ERR_ALLOC;
            goto cleanup;
        }
        for (f = 0u; f < planar[c].len; ++f) {
            if (!ring_push_back(&st->in_buf, planar[c].data[f])) {
                err = ATP_ERR_ALLOC;
                goto cleanup;
            }
        }
        err = run_wsola_channel_hops(st, window, frame_size, search_window,
                                     1.0, 0, anchors, anchor_count, &out_cursor,
                                     &budget, &ch_outputs[c]);
        if (err != ATP_OK) goto cleanup;

        while (ch_outputs[c].len < target_out_frames) {
            uint64_t a_nom_global = (uint64_t)d_round(d_max(st->next_a_pos, 0.0));
            size_t a_nom_local = a_nom_global > st->in_base ? (size_t)(a_nom_global - st->in_base) : 0u;
            size_t needed = a_nom_local + search_window + frame_size;
            size_t before = ch_outputs[c].len;
            err = atp_work_budget_charge(&budget, 1u);
            if (err != ATP_OK) goto cleanup;
            if (st->in_buf.len < needed) {
                size_t pad = needed - st->in_buf.len;
                err = atp_work_budget_charge(&budget, (uint64_t)pad);
                if (err != ATP_OK) goto cleanup;
                if (!ring_extend_zeros(&st->in_buf, pad)) {
                    err = ATP_ERR_ALLOC;
                    goto cleanup;
                }
            }
            err = run_wsola_channel_hops(st, window, frame_size, search_window,
                                         1.0, 1, anchors, anchor_count, &out_cursor,
                                         &budget, &ch_outputs[c]);
            if (err != ATP_OK) goto cleanup;
            if (ch_outputs[c].len == before) {
                size_t need = target_out_frames - ch_outputs[c].len;
                size_t take = size_min(need, hs);
                size_t i;
                for (i = 0u; i < take; ++i) {
                    double sample = st->ola_norm[i] > 1.0e-12
                                        ? (st->ola_buf[i] / st->ola_norm[i])
                                        : st->ola_buf[i];
                    double canon = 0.0;
                    err = atp_work_budget_charge(&budget, 1u);
                    if (err != ATP_OK) goto cleanup;
                    err = atp_canonicalize_output_sample(sample, &canon);
                    if (err != ATP_OK) goto cleanup;
                    if (!vec_push(&ch_outputs[c], canon)) { err = ATP_ERR_ALLOC; goto cleanup; }
                }
                while (ch_outputs[c].len < target_out_frames) {
                    err = atp_work_budget_charge(&budget, 1u);
                    if (err != ATP_OK) goto cleanup;
                    if (!vec_push(&ch_outputs[c], 0.0)) { err = ATP_ERR_ALLOC; goto cleanup; }
                }
                break;
            }
        }
        if (ch_outputs[c].len > target_out_frames) {
            ch_outputs[c].len = target_out_frames;
        }
    }

    err = interleave_canonical_output(ch_outputs, target_out_frames, ch_count, &budget, out_buf);

cleanup:
    if (states) wsola_free_states(states, ch_count, frame_size);
    if (window) { atp_volatile_zero(window, frame_size * sizeof(double)); free(window); }
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return err;
}

static atp_error_t render_beat_sync_vocoder(const atp_config_t *v,
                                            const double *input,
                                            size_t input_len,
                                            const atp_warp_anchor_t *anchors,
                                            size_t anchor_count,
                                            size_t target_out_frames,
                                            atp_buffer_t *out_buf) {
    atp_work_budget_t budget;
    atp_vec_t planar[ATP_MAX_CHANNELS];
    atp_vec_t ch_outputs[ATP_MAX_CHANNELS];
    atp_vocoder_config_t vc;
    double *window = NULL;
    atp_fft_plan_t fft;
    vocoder_scratch_t sc;
    vocoder_channel_t *states = NULL;
    double pitch_factor;
    uint64_t target_pv_total;
    uint64_t needed_pv_total;
    size_t input_frames = 0u;
    size_t ch_count = v->channels;
    size_t frame_size = v->frame_size;
    size_t c;
    size_t f;
    atp_error_t err;

    vc.sample_rate_hz = v->sample_rate_hz;
    vc.channels = v->channels;
    vc.time_ratio = 1.0;
    vc.pitch_semitones = v->pitch_semitones;
    vc.frame_size = v->frame_size;
    vc.window = v->window;
    vc.phase_locking = v->phase_locking;
    vc.transient_reset = v->transient_reset;
    vc.transient_threshold = v->transient_threshold;
    vc.preserve_formants = v->preserve_formants;
    vc.formant_lifter_order = v->formant_lifter_order;

    pitch_factor = d_pow2(vc.pitch_semitones / 12.0);
    {
        double pv_f = (double)target_out_frames * pitch_factor;
        if (!d_isfinite(pv_f) || pv_f > (double)ATP_MAX_OUTPUT_FRAMES) {
            return ATP_ERR_LIMIT_EXCEEDED;
        }
        target_pv_total = (uint64_t)d_round(d_max(pv_f, 0.0));
        needed_pv_total = target_pv_total + (uint64_t)ATP_SINC_HALF_TAPS + 16u;
    }

    atp_work_budget_default(&budget);
    err = deinterleave_and_validate(input, input_len, ch_count, &budget, planar, &input_frames);
    if (err != ATP_OK) return err;

    memset(&fft, 0, sizeof(fft));
    memset(&sc, 0, sizeof(sc));
    for (c = 0u; c < ch_count; ++c) vec_init(&ch_outputs[c]);
    window = (double *)checked_calloc(frame_size, sizeof(double));
    states = (vocoder_channel_t *)checked_calloc(ch_count, sizeof(vocoder_channel_t));
    if (!window || !states) { err = ATP_ERR_ALLOC; goto cleanup; }
    err = fft_plan_init(&fft, frame_size);
    if (err != ATP_OK) goto cleanup;
    if (!vocoder_scratch_init(&sc, frame_size)) { err = ATP_ERR_ALLOC; goto cleanup; }
    fill_periodic_window(vc.window, frame_size, window);
    for (c = 0u; c < ch_count; ++c) {
        if (!vocoder_channel_init(&states[c], frame_size)) {
            vocoder_free_states(states, c, frame_size);
            states = NULL;
            err = ATP_ERR_ALLOC;
            goto cleanup;
        }
    }

    for (c = 0u; c < ch_count; ++c) {
        vocoder_channel_t *st = &states[c];
        err = atp_work_budget_charge(&budget, 1u);
        if (err != ATP_OK) goto cleanup;
        if (!ring_reserve(&st->in_buf, planar[c].len + frame_size)) {
            err = ATP_ERR_ALLOC;
            goto cleanup;
        }
        for (f = 0u; f < planar[c].len; ++f) {
            if (!ring_push_back(&st->in_buf, planar[c].data[f])) {
                err = ATP_ERR_ALLOC;
                goto cleanup;
            }
        }
        err = run_pv_channel_hops(st, window, &fft, &sc, &vc,
                                  1.0, pitch_factor, anchors, anchor_count, &budget);
        if (err != ATP_OK) goto cleanup;

        while (st->pv_out_base + (uint64_t)st->pv_out_buf.len < needed_pv_total) {
            uint64_t a_nom_global = (uint64_t)d_round(d_max(st->next_a_pos, 0.0));
            size_t a_nom_local = a_nom_global > st->in_base ? (size_t)(a_nom_global - st->in_base) : 0u;
            size_t min_len = a_nom_local + frame_size;
            size_t before;
            err = atp_work_budget_charge(&budget, 1u);
            if (err != ATP_OK) goto cleanup;
            if (st->in_buf.len < min_len) {
                size_t pad = min_len - st->in_buf.len;
                err = atp_work_budget_charge(&budget, (uint64_t)pad);
                if (err != ATP_OK) goto cleanup;
                if (!ring_extend_zeros(&st->in_buf, pad)) { err = ATP_ERR_ALLOC; goto cleanup; }
            }
            before = st->pv_out_buf.len;
            err = run_pv_channel_hops(st, window, &fft, &sc, &vc,
                                      1.0, pitch_factor, anchors, anchor_count, &budget);
            if (err != ATP_OK) goto cleanup;
            if (st->pv_out_buf.len == before) {
                uint64_t avail = st->pv_out_base + (uint64_t)st->pv_out_buf.len;
                size_t missing = needed_pv_total > avail ? (size_t)(needed_pv_total - avail) : 0u;
                size_t take = size_min(missing, frame_size);
                size_t i;
                for (i = 0u; i < take; ++i) {
                    double val = st->ola_norm[i] > ATP_COLA_NORM_FLOOR
                                     ? (st->ola_buf[i] / st->ola_norm[i])
                                     : st->ola_buf[i];
                    err = atp_work_budget_charge(&budget, 1u);
                    if (err != ATP_OK) goto cleanup;
                    if (!ring_push_back(&st->pv_out_buf, flush_denormal_unchecked(val))) {
                        err = ATP_ERR_ALLOC;
                        goto cleanup;
                    }
                }
                if (take < missing) {
                    err = atp_work_budget_charge(&budget, (uint64_t)(missing - take));
                    if (err != ATP_OK) goto cleanup;
                }
                if (take < missing && !ring_extend_zeros(&st->pv_out_buf, missing - take)) {
                    err = ATP_ERR_ALLOC;
                    goto cleanup;
                }
                break;
            }
        }
        err = resample_ring_sinc(&st->pv_out_buf, &st->pv_out_base, &st->resample_pos,
                                 pitch_factor, 1, 1, target_out_frames, &budget, &ch_outputs[c]);
        if (err != ATP_OK) goto cleanup;
        if (ch_outputs[c].len > target_out_frames) {
            ch_outputs[c].len = target_out_frames;
        }
    }

    err = interleave_canonical_output(ch_outputs, target_out_frames, ch_count, &budget, out_buf);

cleanup:
    if (states) vocoder_free_states(states, ch_count, frame_size);
    vocoder_scratch_free(&sc, frame_size);
    fft_plan_free(&fft);
    if (window) { atp_volatile_zero(window, frame_size * sizeof(double)); free(window); }
    for (c = 0u; c < ch_count; ++c) {
        vec_free(&planar[c]);
        vec_free(&ch_outputs[c]);
    }
    return err;
}

atp_error_t atp_render_beat_sync(const atp_config_t *config,
                                 const double *input,
                                 size_t input_len,
                                 const atp_warp_anchor_t *anchors,
                                 size_t anchor_count,
                                 atp_buffer_t *out_buf) {
    atp_config_t v;
    size_t input_frames;
    size_t target_out_frames = 0u;
    atp_error_t err;

    if (config == NULL || anchors == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    err = validate_unified_config(config, &v);
    if (err != ATP_OK) return err;
    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % v.channels != 0u) return ATP_ERR_SHAPE_MISMATCH;

    input_frames = input_len / v.channels;
    if (input_frames == 0u) return ATP_ERR_ZERO_DIMENSION;
    err = validate_warp_anchors(anchors, anchor_count, input_frames, &target_out_frames);
    if (err != ATP_OK) return err;

    if (v.mode == ATP_MODE_WSOLA) {
        return render_beat_sync_wsola(&v, input, input_len, anchors, anchor_count, target_out_frames, out_buf);
    }
    return render_beat_sync_vocoder(&v, input, input_len, anchors, anchor_count, target_out_frames, out_buf);
}

atp_error_t atp_render_tempo_ramp(const atp_tempo_ramp_config_t *config,
                                  const double *input,
                                  size_t input_len,
                                  atp_buffer_t *out_buf) {
    atp_config_t base;
    double r0 = 0.0;
    double r1 = 0.0;
    size_t input_frames;
    size_t segs;
    size_t i;
    atp_warp_anchor_t *anchors = NULL;
    atp_error_t err;

    if (config == NULL || out_buf == NULL) return ATP_ERR_NULL_POINTER;
    err = atp_validate_time_ratio(config->start_time_ratio, &r0);
    if (err != ATP_OK) return err;
    err = atp_validate_time_ratio(config->end_time_ratio, &r1);
    if (err != ATP_OK) return err;

    base.mode = config->mode;
    base.sample_rate_hz = config->sample_rate_hz;
    base.channels = config->channels;
    base.time_ratio = 1.0;
    base.pitch_semitones = config->pitch_semitones;
    base.frame_size = config->frame_size;
    base.search_window = config->search_window;
    base.window = config->window;
    base.phase_locking = config->phase_locking;
    base.transient_reset = config->transient_reset;
    base.transient_threshold = config->transient_threshold;
    base.preserve_formants = config->preserve_formants;
    base.formant_lifter_order = config->formant_lifter_order;

    {
        atp_config_t validated;
        err = validate_unified_config(&base, &validated);
        if (err != ATP_OK) return err;
        base = validated;
    }

    if (input_len > 0u && input == NULL) return ATP_ERR_NULL_POINTER;
    if (input_len % base.channels != 0u) return ATP_ERR_SHAPE_MISMATCH;
    input_frames = input_len / base.channels;
    if (input_frames > ATP_MAX_INPUT_FRAMES) return ATP_ERR_LIMIT_EXCEEDED;
    if (input_frames == 0u) {
        out_buf->samples = NULL;
        out_buf->len = 0u;
        out_buf->frames = 0u;
        out_buf->channels = base.channels;
        return ATP_OK;
    }

    segs = size_min(64u, input_frames);
    anchors = (atp_warp_anchor_t *)checked_calloc(segs + 1u, sizeof(atp_warp_anchor_t));
    if (anchors == NULL) return ATP_ERR_ALLOC;

    anchors[0].input_frame = 0.0;
    anchors[0].output_frame = 0.0;
    for (i = 1u; i <= segs; ++i) {
        double u = (i == segs) ? (double)input_frames : ((double)input_frames * (double)i / (double)segs);
        double out_u = r0 * u + 0.5 * (r1 - r0) * (u * u / (double)input_frames);
        out_u = ramp_next_out(anchors[i - 1u].output_frame, u - anchors[i - 1u].input_frame, out_u);
        anchors[i].input_frame = u;
        anchors[i].output_frame = out_u;
    }

    err = atp_render_beat_sync(&base, input, input_len, anchors, segs + 1u, out_buf);
    atp_volatile_zero(anchors, (segs + 1u) * sizeof(atp_warp_anchor_t));
    free(anchors);
    return err;
}

/*
 * synth_subtractive.c — SYN01 Polyphonic Subtractive Synthesizer (pure ISO C17).
 * ===========================================================================
 *
 * Self-contained pure ISO C17 implementation with zero <math.h> or -lm
 * dependencies. All transcendental functions (sin, cos, tan, exp, pow2, tanh)
 * are implemented in pure IEEE-754 double precision.
 *
 * Zero-CVE Family-1..4 Architecture:
 * - Pre-flight NULL, enum, bounds, and uintptr_t byte-range overlap checks
 *   before any element scan or state mutation.
 * - `memset` zero-init in all `*_default_config()`, config canonicalization,
 *   and field-by-field structural equality (zero `memcmp` over padding).
 * - Heap-allocated voice banks and staging buffers keeping stack frames well
 *   under 16 KiB (`-Wframe-larger-than=16384`).
 * - Volatile zero-on-free (`syn_secure_zero`) across destroy() and temporary
 *   staging buffers with idempotent `*ptr = NULL`.
 */
#include "synth_subtractive.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Constants & Pure IEEE-754 Math Helpers (Zero <math.h> / -lm)       */
/* ================================================================== */

#define SYN_PI          3.14159265358979323846264338327950288
#define SYN_TWO_PI      6.28318530717958647692528676655900577
#define SYN_PIO2        1.57079632679489661923132169163975144
#define SYN_INV_PIO2    0.63661977236758134307553505349005745
#define SYN_LN2         0.69314718055994530941723212145817657
#define SYN_LN1000      6.90775527898213705205397436405309262
#define SYN_FRAC_1_SQRT2 0.70710678118654752440084436210484904
#define SYN_ENV_IDLE_EPS 1.0e-6

static int syn_isfinite_d(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int syn_isfinite_f(float x) {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

static double syn_abs_d(double x) {
    return x < 0.0 ? -x : x;
}

static float syn_abs_f(float x) {
    return x < 0.0f ? -x : x;
}

static double syn_canon_zero_d(double x) {
    return x == 0.0 ? 0.0 : x;
}

static double syn_min_d(double a, double b) {
    return a <= b ? a : b;
}

static double syn_max_d(double a, double b) {
    return a >= b ? a : b;
}

static double syn_clamp_d(double x, double lo, double hi) {
    if (x < lo) {
        return lo;
    }
    if (x > hi) {
        return hi;
    }
    return x;
}

static double syn_pow2i(int k) {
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

static double syn_exp(double x) {
    static const double INV_LN2 = 1.44269504088896340736;
    static const double C1 = 0.693359375;
    static const double C2 = -2.1219444005469058277e-4;
    double kf;
    int k;
    double r;
    double term = 1.0;
    double sum = 1.0;
    int i;

    if (!syn_isfinite_d(x)) {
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
        double v = (sum * syn_pow2i(1023)) * 2.0;
        return syn_isfinite_d(v) ? v : DBL_MAX;
    }
    return sum * syn_pow2i(k);
}

static double syn_pow2(double exponent) {
    if (exponent == 0.0) {
        return 1.0;
    }
    return syn_exp(exponent * SYN_LN2);
}

static void syn_sincos(double x, double *sin_out, double *cos_out) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (!syn_isfinite_d(x) || syn_abs_d(x) > 9.0e15) {
        *sin_out = 0.0;
        *cos_out = 1.0;
        return;
    }
    if (syn_abs_d(x) > 1e6) {
        int64_t turns = (int64_t)(x / SYN_TWO_PI);
        x -= (double)turns * SYN_TWO_PI;
    }

    q_raw = x * SYN_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > SYN_PIO2) {
        r -= SYN_PIO2;
        q += 1;
    } else if (r < -SYN_PIO2) {
        r += SYN_PIO2;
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

static double syn_sin(double x) {
    double s = 0.0;
    double c = 1.0;
    syn_sincos(x, &s, &c);
    return s;
}

static double syn_tan(double x) {
    double s = 0.0;
    double c = 1.0;
    syn_sincos(x, &s, &c);
    if (syn_abs_d(c) < 1e-15) {
        return s >= 0.0 ? 1e308 : -1e308;
    }
    return s / c;
}

static double syn_tanh(double x) {
    double ax;
    double t;
    if (!syn_isfinite_d(x)) {
        return x > 0.0 ? 1.0 : -1.0;
    }
    ax = syn_abs_d(x);
    if (ax < 1.0e-4) {
        double x2 = ax * ax;
        t = ax * (1.0 - x2 * (1.0 / 3.0 - x2 * (2.0 / 15.0 - x2 * (17.0 / 315.0))));
    } else if (ax >= 20.0) {
        t = 1.0;
    } else {
        double em2 = syn_exp(-2.0 * ax);
        t = (1.0 - em2) / (1.0 + em2);
    }
    return x < 0.0 ? -t : t;
}

/* ================================================================== */
/* Checked Arithmetic, Overlap Checks & Volatile Zeroing              */
/* ================================================================== */

static int syn_checked_mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0u && b > SIZE_MAX / a) {
        return 0;
    }
    *out = a * b;
    return 1;
}

static void syn_secure_zero(void *ptr, size_t len) {
    volatile unsigned char *p = (volatile unsigned char *)ptr;
    size_t i;
    if (p == NULL) {
        return;
    }
    for (i = 0u; i < len; ++i) {
        p[i] = 0u;
    }
}

static int syn_buffers_overlap(const double *a, const double *b, size_t frames) {
    size_t bytes = 0u;
    uintptr_t a0;
    uintptr_t a1;
    uintptr_t b0;
    uintptr_t b1;

    if (frames == 0u || a == NULL || b == NULL) {
        return 0;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return 1;
    }
    a0 = (uintptr_t)a;
    b0 = (uintptr_t)b;
    if (a0 == b0) {
        return 1;
    }
    if (bytes > UINTPTR_MAX - a0 || bytes > UINTPTR_MAX - b0) {
        return 1;
    }
    a1 = a0 + bytes;
    b1 = b0 + bytes;
    return (a0 < b1) && (b0 < a1);
}

static double syn_flush_coeff(double c) {
    if (!syn_isfinite_d(c) || syn_abs_d(c) < SYN_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return c;
}

static double syn_finalize_energy_sq(double sum) {
    if (sum != sum) {
        return 0.0;
    }
    if (!syn_isfinite_d(sum)) {
        return DBL_MAX;
    }
    if (sum < SYN_SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return sum;
}

static double syn_safe_tanh(double x) {
    double t;
    if (!syn_isfinite_d(x)) {
        return 0.0;
    }
    if (syn_abs_d(x) >= 40.0) {
        return x >= 0.0 ? 1.0 : -1.0;
    }
    t = syn_tanh(x);
    return syn_abs_d(t) < SYN_SUBNORMAL_THRESHOLD ? 0.0 : t;
}

static syn_error_t syn_safe_tanh_scaled(double x, double gain, double *out) {
    double threshold;
    double val;
    if (!syn_isfinite_d(x)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (!syn_isfinite_d(gain) || gain < 0.0) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    if (gain == 0.0 || x == 0.0) {
        *out = 0.0;
        return SYN_OK;
    }
    threshold = 40.0 / gain;
    if (syn_abs_d(x) >= threshold) {
        val = x >= 0.0 ? 1.0 : -1.0;
    } else {
        val = syn_tanh(x * gain);
    }
    return syn_flush_denormal(val, out);
}

static double syn_midi_note_to_hz(uint8_t note, double semitone_offset, double sr) {
    double semi = ((double)note - 69.0) + semitone_offset;
    double raw_hz = 440.0 * syn_pow2(semi / 12.0);
    double max_hz = SYN_OSC_NYQUIST_RATIO * sr;
    if (!syn_isfinite_d(raw_hz)) {
        return max_hz;
    }
    return syn_clamp_d(raw_hz, SYN_MIN_OSC_FREQ_HZ, max_hz);
}

/* ================================================================== */
/* Public Error & Validation Helpers                                  */
/* ================================================================== */

const char *syn_error_str(syn_error_t err) {
    switch (err) {
        case SYN_OK:                    return "ok";
        case SYN_ERR_NON_FINITE_INPUT:  return "non-finite input";
        case SYN_ERR_OUT_OF_RANGE:      return "parameter out of range";
        case SYN_ERR_ZERO_DIVISION:     return "division by zero";
        case SYN_ERR_ZERO_DIMENSION:    return "zero dimension";
        case SYN_ERR_LIMIT_EXCEEDED:    return "resource limit exceeded";
        case SYN_ERR_CHECKED_OVERFLOW:  return "checked integer overflow";
        case SYN_ERR_SHAPE_MISMATCH:    return "buffer or shape mismatch";
        case SYN_ERR_NON_FINITE_OUTPUT: return "non-finite output";
        case SYN_ERR_NULL_POINTER:      return "null pointer";
        case SYN_ERR_ALIASING:          return "aliased or overlapping buffers";
        case SYN_ERR_ALLOC:             return "allocation failed";
        default:                        return "unknown error";
    }
}

syn_error_t syn_flush_denormal(double x, double *out) {
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_isfinite_d(x)) {
        return SYN_ERR_NON_FINITE_OUTPUT;
    }
    *out = (syn_abs_d(x) < SYN_SUBNORMAL_THRESHOLD) ? 0.0 : x;
    return SYN_OK;
}

syn_error_t syn_validate_finite(double value) {
    return syn_isfinite_d(value) ? SYN_OK : SYN_ERR_NON_FINITE_INPUT;
}

syn_error_t syn_validate_range(double value, double min_val, double max_val) {
    if (!syn_isfinite_d(value)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (value < min_val || value > max_val) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    return SYN_OK;
}

syn_error_t syn_validate_positive_nonzero(double value, double min_val, double max_val) {
    if (!syn_isfinite_d(value)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (value == 0.0) {
        return SYN_ERR_ZERO_DIVISION;
    }
    if (value < SYN_SUBNORMAL_THRESHOLD || value < min_val || value > max_val) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    return SYN_OK;
}

syn_error_t syn_validate_sample_rate(double sample_rate_hz) {
    if (!syn_isfinite_d(sample_rate_hz)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (sample_rate_hz == 0.0) {
        return SYN_ERR_ZERO_DIVISION;
    }
    if (sample_rate_hz < SYN_MIN_SAMPLE_RATE_HZ || sample_rate_hz > SYN_MAX_SAMPLE_RATE_HZ) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    return SYN_OK;
}

syn_error_t syn_validate_block_frames(size_t frames) {
    if (frames > SYN_MAX_BLOCK_FRAMES) {
        return SYN_ERR_LIMIT_EXCEEDED;
    }
    return SYN_OK;
}

syn_error_t syn_validate_unison(size_t unison) {
    if (unison == 0u) {
        return SYN_ERR_ZERO_DIMENSION;
    }
    if (unison > SYN_MAX_UNISON) {
        return SYN_ERR_LIMIT_EXCEEDED;
    }
    return SYN_OK;
}

syn_error_t syn_validate_voices(size_t voices) {
    if (voices == 0u) {
        return SYN_ERR_ZERO_DIMENSION;
    }
    if (voices > SYN_MAX_VOICES) {
        return SYN_ERR_LIMIT_EXCEEDED;
    }
    return SYN_OK;
}

syn_error_t syn_validate_osc_frequency(double freq_hz, double sample_rate_hz) {
    syn_error_t err = syn_validate_sample_rate(sample_rate_hz);
    double max_hz;
    if (err != SYN_OK) {
        return err;
    }
    if (!syn_isfinite_d(freq_hz)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (freq_hz == 0.0) {
        return SYN_ERR_ZERO_DIVISION;
    }
    max_hz = SYN_OSC_NYQUIST_RATIO * sample_rate_hz;
    if (freq_hz < SYN_MIN_OSC_FREQ_HZ || freq_hz > max_hz) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    return SYN_OK;
}

syn_error_t syn_validate_filter_cutoff(double cutoff_hz, double sample_rate_hz) {
    syn_error_t err = syn_validate_sample_rate(sample_rate_hz);
    double max_hz;
    if (err != SYN_OK) {
        return err;
    }
    if (!syn_isfinite_d(cutoff_hz)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (cutoff_hz == 0.0) {
        return SYN_ERR_ZERO_DIVISION;
    }
    max_hz = SYN_FILTER_NYQUIST_RATIO * sample_rate_hz;
    if (max_hz < SYN_MIN_CUTOFF_HZ || cutoff_hz < SYN_MIN_CUTOFF_HZ || cutoff_hz > max_hz) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    return SYN_OK;
}

syn_error_t syn_validate_unit(double value) {
    return syn_validate_range(value, 0.0, 1.0);
}

syn_error_t syn_validate_midi_channel(uint8_t channel) {
    return (channel <= SYN_MAX_MIDI_CHANNEL) ? SYN_OK : SYN_ERR_OUT_OF_RANGE;
}

syn_error_t syn_validate_midi_note(uint8_t note) {
    return (note <= SYN_MAX_MIDI_NOTE) ? SYN_OK : SYN_ERR_OUT_OF_RANGE;
}

syn_error_t syn_narrow_f32(double x, float *out) {
    float f;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_isfinite_d(x)) {
        return SYN_ERR_NON_FINITE_INPUT;
    }
    if (syn_abs_d(x) > (double)FLT_MAX) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    f = (float)x;
    if (!syn_isfinite_f(f)) {
        return SYN_ERR_NON_FINITE_OUTPUT;
    }
    if (f == 0.0f || syn_abs_f(f) < FLT_MIN) {
        f = 0.0f;
    }
    *out = f;
    return SYN_OK;
}

/* ================================================================== */
/* SplitMix64 PRNG                                                    */
/* ================================================================== */

void syn_splitmix64_init(syn_splitmix64_t *rng, uint64_t seed) {
    if (rng == NULL) {
        return;
    }
    rng->state = seed;
}

uint64_t syn_splitmix64_next_u64(syn_splitmix64_t *rng) {
    uint64_t z;
    if (rng == NULL) {
        return 0u;
    }
    rng->state += 0x9E3779B97F4A7C15ULL;
    z = rng->state;
    z = (z ^ (z >> 30u)) * 0xBF58476D1CE4E5B9ULL;
    z = (z ^ (z >> 27u)) * 0x94D049BB133111EBULL;
    return z ^ (z >> 31u);
}

double syn_splitmix64_next_unit(syn_splitmix64_t *rng) {
    static const double SCALE = 1.0 / (double)(1ULL << 53u);
    uint64_t bits = syn_splitmix64_next_u64(rng) >> 11u;
    return syn_flush_coeff((double)bits * SCALE);
}

double syn_splitmix64_next_bipolar(syn_splitmix64_t *rng) {
    return syn_flush_coeff(2.0 * syn_splitmix64_next_unit(rng) - 1.0);
}

/* ================================================================== */
/* Enum Domain Validators                                             */
/* ================================================================== */

static int syn_valid_osc_waveform(syn_osc_waveform_t wf) {
    return (wf >= SYN_OSC_SAW && wf <= SYN_OSC_NOISE);
}

static int syn_valid_filter_mode(syn_filter_mode_t mode) {
    return (mode >= SYN_FILTER_LOWPASS && mode <= SYN_FILTER_NOTCH);
}

static int syn_valid_lfo_waveform(syn_lfo_waveform_t wf) {
    return (wf >= SYN_LFO_SINE && wf <= SYN_LFO_SAMPLE_AND_HOLD);
}

static int syn_valid_steal_policy(syn_steal_policy_t pol) {
    return (pol >= SYN_STEAL_OLDEST && pol <= SYN_STEAL_HIGHEST);
}

static int syn_valid_filter_kind(syn_filter_kind_t kind) {
    return (kind == SYN_FILTER_KIND_ZDF_SVF || kind == SYN_FILTER_KIND_LADDER);
}

/* ================================================================== */
/* 1. PolyBLEP / PolyBLAMP Unison Oscillator                          */
/* ================================================================== */

typedef struct {
    double phase;
    double sub_phase;
    double freq_ratio;
    double left_gain;
    double right_gain;
    syn_splitmix64_t rng;
} syn_unison_voice_t;

struct syn_osc {
    double sample_rate_hz;
    syn_osc_config_t config;
    syn_unison_voice_t voices[SYN_MAX_UNISON];
};

static double syn_poly_blep(double t, double dt) {
    if (dt <= 0.0 || dt >= 0.5) {
        return 0.0;
    }
    if (t < dt) {
        double x = t / dt;
        return x + x - x * x - 1.0;
    }
    if (t > 1.0 - dt) {
        double x = (t - 1.0) / dt;
        return x * x + x + x + 1.0;
    }
    return 0.0;
}

static double syn_poly_blamp(double t, double dt) {
    if (dt <= 0.0 || dt >= 0.5) {
        return 0.0;
    }
    if (t < dt) {
        double x = 1.0 - (t / dt);
        return (dt / 6.0) * x * x * x;
    }
    if (t > 1.0 - dt) {
        double x = 1.0 - ((1.0 - t) / dt);
        return (dt / 6.0) * x * x * x;
    }
    return 0.0;
}

static double syn_eval_waveform(syn_osc_waveform_t waveform, double phase,
                                double sub_phase, double dt, double duty_cycle,
                                syn_splitmix64_t *rng) {
    switch (waveform) {
        case SYN_OSC_SAW:
            return (2.0 * phase - 1.0) - syn_poly_blep(phase, dt);
        case SYN_OSC_SQUARE: {
            double naive = (phase < duty_cycle) ? 1.0 : -1.0;
            double falling = (phase >= duty_cycle) ? (phase - duty_cycle)
                                                   : (phase + 1.0 - duty_cycle);
            return naive + syn_poly_blep(phase, dt) - syn_poly_blep(falling, dt);
        }
        case SYN_OSC_TRIANGLE: {
            double naive;
            double p_top = (phase >= 0.25) ? (phase - 0.25) : (phase + 0.75);
            double p_bot = (phase >= 0.75) ? (phase - 0.75) : (phase + 0.25);
            if (phase < 0.25) {
                naive = 4.0 * phase;
            } else if (phase < 0.75) {
                naive = 2.0 - 4.0 * phase;
            } else {
                naive = 4.0 * phase - 4.0;
            }
            return naive - 8.0 * syn_poly_blamp(p_top, dt) + 8.0 * syn_poly_blamp(p_bot, dt);
        }
        case SYN_OSC_SINE:
            return syn_sin(SYN_TWO_PI * phase);
        case SYN_OSC_SUB_OSC: {
            double sub_dt = 0.5 * dt;
            double naive = (sub_phase < 0.5) ? 1.0 : -1.0;
            double falling = (sub_phase >= 0.5) ? (sub_phase - 0.5) : (sub_phase + 0.5);
            return naive + syn_poly_blep(sub_phase, sub_dt) - syn_poly_blep(falling, sub_dt);
        }
        case SYN_OSC_NOISE:
        default:
            return syn_splitmix64_next_bipolar(rng);
    }
}

static void syn_osc_canon_config(syn_osc_config_t *cfg) {
    cfg->freq_hz = syn_canon_zero_d(cfg->freq_hz);
    cfg->duty_cycle = syn_canon_zero_d(cfg->duty_cycle);
    cfg->detune_cents = syn_canon_zero_d(cfg->detune_cents);
    cfg->stereo_spread = syn_canon_zero_d(cfg->stereo_spread);
}

static syn_error_t syn_osc_validate_config(double sr, const syn_osc_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_osc_waveform(cfg->waveform)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_osc_frequency(cfg->freq_hz, sr);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(cfg->duty_cycle, SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unison(cfg->unison_voices);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(cfg->detune_cents, 0.0, SYN_MAX_DETUNE_CENTS);
    if (err != SYN_OK) {
        return err;
    }
    return syn_validate_unit(cfg->stereo_spread);
}

static void syn_osc_rebuild_unison(syn_osc_t *osc) {
    size_t n = osc->config.unison_voices;
    size_t i;
    for (i = 0u; i < SYN_MAX_UNISON; ++i) {
        if (i >= n) {
            osc->voices[i].freq_ratio = 1.0;
            osc->voices[i].left_gain = 0.0;
            osc->voices[i].right_gain = 0.0;
            continue;
        }
        if (n == 1u) {
            osc->voices[i].freq_ratio = 1.0;
            osc->voices[i].left_gain = SYN_FRAC_1_SQRT2;
            osc->voices[i].right_gain = SYN_FRAC_1_SQRT2;
        } else {
            double pos = (2.0 * (double)i / (double)(n - 1u)) - 1.0;
            double cents = pos * (osc->config.detune_cents * 0.5);
            double ratio = syn_pow2(cents / 1200.0);
            double pan = pos * osc->config.stereo_spread;
            double theta = (pan + 1.0) * 0.25 * SYN_PI;
            double s = 0.0;
            double c = 1.0;
            syn_sincos(theta, &s, &c);
            osc->voices[i].freq_ratio = syn_flush_coeff(ratio);
            osc->voices[i].left_gain = syn_flush_coeff(c);
            osc->voices[i].right_gain = syn_flush_coeff(s);
        }
    }
}

static void syn_osc_init_in_place(syn_osc_t *osc, double sr, const syn_osc_config_t *cfg) {
    memset(osc, 0, sizeof(*osc));
    osc->sample_rate_hz = sr;
    osc->config = *cfg;
    syn_osc_canon_config(&osc->config);
    syn_osc_rebuild_unison(osc);
    syn_osc_reset(osc);
}

static void syn_osc_render_frame_modulated(syn_osc_t *osc, double freq_hz, double duty_cycle,
                                           double *out_l, double *out_r) {
    size_t n = osc->config.unison_voices;
    double inv_n = 1.0 / (double)n;
    double max_hz = SYN_OSC_NYQUIST_RATIO * osc->sample_rate_hz;
    double inv_sr = 1.0 / osc->sample_rate_hz;
    syn_osc_waveform_t wf = osc->config.waveform;
    double safe_freq = syn_isfinite_d(freq_hz) ? freq_hz : osc->config.freq_hz;
    double safe_duty = syn_clamp_d(
        syn_isfinite_d(duty_cycle) ? duty_cycle : osc->config.duty_cycle,
        SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);
    double sum_l = 0.0;
    double sum_r = 0.0;
    size_t i;

    for (i = 0u; i < n; ++i) {
        syn_unison_voice_t *v = &osc->voices[i];
        double voice_freq = syn_clamp_d(safe_freq * v->freq_ratio, SYN_MIN_OSC_FREQ_HZ, max_hz);
        double dt = syn_flush_coeff(voice_freq * inv_sr);
        double sample = syn_eval_waveform(wf, v->phase, v->sub_phase, dt, safe_duty, &v->rng);
        double next_phase;
        double next_sub;

        sum_l += sample * v->left_gain;
        sum_r += sample * v->right_gain;

        next_phase = v->phase + dt;
        if (next_phase >= 1.0) {
            next_phase -= 1.0;
        }
        v->phase = next_phase;

        next_sub = v->sub_phase + 0.5 * dt;
        if (next_sub >= 1.0) {
            next_sub -= 1.0;
        }
        v->sub_phase = next_sub;
    }

    *out_l = syn_flush_coeff(sum_l * inv_n);
    *out_r = syn_flush_coeff(sum_r * inv_n);
}

syn_osc_config_t syn_osc_default_config(void) {
    syn_osc_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.waveform = SYN_OSC_SAW;
    cfg.freq_hz = 440.0;
    cfg.duty_cycle = 0.5;
    cfg.unison_voices = 1u;
    cfg.detune_cents = 0.0;
    cfg.stereo_spread = 0.5;
    cfg.seed = 0x504F4C59424C4550ULL;
    return cfg;
}

syn_error_t syn_osc_create(double sample_rate_hz, const syn_osc_config_t *config,
                           syn_osc_t **out) {
    syn_error_t err;
    syn_osc_t *osc;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_osc_validate_config(sample_rate_hz, config);
    if (err != SYN_OK) {
        return err;
    }
    osc = (syn_osc_t *)calloc(1u, sizeof(syn_osc_t));
    if (osc == NULL) {
        return SYN_ERR_ALLOC;
    }
    syn_osc_init_in_place(osc, sample_rate_hz, config);
    *out = osc;
    return SYN_OK;
}

syn_error_t syn_osc_clone(const syn_osc_t *src, syn_osc_t **out) {
    syn_osc_t *copy;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_osc_t *)calloc(1u, sizeof(syn_osc_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return SYN_OK;
}

int syn_osc_equals(const syn_osc_t *a, const syn_osc_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz
        && a->config.waveform == b->config.waveform
        && a->config.freq_hz == b->config.freq_hz
        && a->config.duty_cycle == b->config.duty_cycle
        && a->config.unison_voices == b->config.unison_voices
        && a->config.detune_cents == b->config.detune_cents
        && a->config.stereo_spread == b->config.stereo_spread
        && a->config.seed == b->config.seed;
}

void syn_osc_destroy(syn_osc_t **osc) {
    if (osc == NULL || *osc == NULL) {
        return;
    }
    syn_secure_zero(*osc, sizeof(**osc));
    free(*osc);
    *osc = NULL;
}

void syn_osc_reset(syn_osc_t *osc) {
    size_t count;
    size_t i;
    if (osc == NULL) {
        return;
    }
    count = osc->config.unison_voices;
    for (i = 0u; i < SYN_MAX_UNISON; ++i) {
        double init_phase = (count > 1u && i < count) ? ((double)i / (double)count) : 0.0;
        uint64_t voice_seed = osc->config.seed + ((uint64_t)i * 0x9E3779B97F4A7C15ULL);
        osc->voices[i].phase = init_phase;
        osc->voices[i].sub_phase = 0.5 * init_phase;
        syn_splitmix64_init(&osc->voices[i].rng, voice_seed);
    }
}

double syn_osc_sample_rate_hz(const syn_osc_t *osc) {
    return (osc != NULL) ? osc->sample_rate_hz : 0.0;
}

syn_error_t syn_osc_get_config(const syn_osc_t *osc, syn_osc_config_t *out) {
    if (osc == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    *out = osc->config;
    return SYN_OK;
}

syn_error_t syn_osc_set_frequency(syn_osc_t *osc, double freq_hz) {
    syn_error_t err;
    if (osc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_osc_frequency(freq_hz, osc->sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    osc->config.freq_hz = syn_canon_zero_d(freq_hz);
    return SYN_OK;
}

syn_error_t syn_osc_set_duty_cycle(syn_osc_t *osc, double duty_cycle) {
    syn_error_t err;
    if (osc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_range(duty_cycle, SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);
    if (err != SYN_OK) {
        return err;
    }
    osc->config.duty_cycle = syn_canon_zero_d(duty_cycle);
    return SYN_OK;
}

syn_error_t syn_osc_set_waveform(syn_osc_t *osc, syn_osc_waveform_t waveform) {
    if (osc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_osc_waveform(waveform)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    osc->config.waveform = waveform;
    return SYN_OK;
}

syn_error_t syn_osc_set_unison(syn_osc_t *osc, size_t unison_voices,
                               double detune_cents, double stereo_spread) {
    syn_error_t err;
    if (osc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_unison(unison_voices);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(detune_cents, 0.0, SYN_MAX_DETUNE_CENTS);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(stereo_spread);
    if (err != SYN_OK) {
        return err;
    }
    osc->config.unison_voices = unison_voices;
    osc->config.detune_cents = syn_canon_zero_d(detune_cents);
    osc->config.stereo_spread = syn_canon_zero_d(stereo_spread);
    syn_osc_rebuild_unison(osc);
    return SYN_OK;
}

syn_error_t syn_osc_next_stereo_sample(syn_osc_t *osc, double *out_left, double *out_right) {
    double l = 0.0;
    double r = 0.0;
    syn_error_t err;
    if (osc == NULL || out_left == NULL || out_right == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (syn_buffers_overlap(out_left, out_right, 1u)) {
        return SYN_ERR_ALIASING;
    }
    syn_osc_render_frame_modulated(osc, osc->config.freq_hz, osc->config.duty_cycle, &l, &r);
    err = syn_flush_denormal(l, &l);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_flush_denormal(r, &r);
    if (err != SYN_OK) {
        return err;
    }
    *out_left = l;
    *out_right = r;
    return SYN_OK;
}

syn_error_t syn_osc_next_sample(syn_osc_t *osc, double *out_sample) {
    double l = 0.0;
    double r = 0.0;
    syn_error_t err;
    if (osc == NULL || out_sample == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_osc_next_stereo_sample(osc, &l, &r);
    if (err != SYN_OK) {
        return err;
    }
    return syn_flush_denormal((l + r) * SYN_FRAC_1_SQRT2, out_sample);
}

syn_error_t syn_osc_process_block(syn_osc_t *osc, double *out, size_t frames) {
    syn_error_t err;
    syn_osc_t *staged = NULL;
    double *buf = NULL;
    size_t bytes = 0u;
    size_t i;

    if (osc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    err = syn_osc_clone(osc, &staged);
    if (err != SYN_OK) {
        return err;
    }
    buf = (double *)calloc(frames, sizeof(double));
    if (buf == NULL) {
        syn_osc_destroy(&staged);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        err = syn_osc_next_sample(staged, &buf[i]);
        if (err != SYN_OK) {
            syn_secure_zero(buf, bytes);
            free(buf);
            syn_osc_destroy(&staged);
            return err;
        }
    }
    *osc = *staged;
    memcpy(out, buf, bytes);
    syn_secure_zero(buf, bytes);
    free(buf);
    syn_osc_destroy(&staged);
    return SYN_OK;
}

syn_error_t syn_osc_render_stereo_block(syn_osc_t *osc, double *left, double *right,
                                        size_t frames) {
    syn_error_t err;
    syn_osc_t *staged = NULL;
    double *out_l = NULL;
    double *out_r = NULL;
    size_t bytes = 0u;
    size_t i;

    if (osc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (left == NULL || right == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (syn_buffers_overlap(left, right, frames)) {
        return SYN_ERR_ALIASING;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    err = syn_osc_clone(osc, &staged);
    if (err != SYN_OK) {
        return err;
    }
    out_l = (double *)calloc(frames, sizeof(double));
    out_r = (double *)calloc(frames, sizeof(double));
    if (out_l == NULL || out_r == NULL) {
        syn_secure_zero(out_l, bytes);
        syn_secure_zero(out_r, bytes);
        free(out_l);
        free(out_r);
        syn_osc_destroy(&staged);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        err = syn_osc_next_stereo_sample(staged, &out_l[i], &out_r[i]);
        if (err != SYN_OK) {
            syn_secure_zero(out_l, bytes);
            syn_secure_zero(out_r, bytes);
            free(out_l);
            free(out_r);
            syn_osc_destroy(&staged);
            return err;
        }
    }
    *osc = *staged;
    memcpy(left, out_l, bytes);
    memcpy(right, out_r, bytes);
    syn_secure_zero(out_l, bytes);
    syn_secure_zero(out_r, bytes);
    free(out_l);
    free(out_r);
    syn_osc_destroy(&staged);
    return SYN_OK;
}

/* ================================================================== */
/* 2A. Resonant ZDF State Variable Filter                             */
/* ================================================================== */

struct syn_svf {
    double sample_rate_hz;
    syn_svf_config_t config;
    double g;
    double k;
    double a1;
    double a2;
    double a3;
    double ic1eq;
    double ic2eq;
};

static void syn_svf_canon_config(syn_svf_config_t *cfg) {
    cfg->cutoff_hz = syn_canon_zero_d(cfg->cutoff_hz);
    cfg->resonance = syn_canon_zero_d(cfg->resonance);
    cfg->drive = syn_canon_zero_d(cfg->drive);
}

static void syn_svf_recompute_coeffs(syn_svf_t *svf) {
    double g = syn_tan(SYN_PI * svf->config.cutoff_hz / svf->sample_rate_hz);
    double k = 2.0 * (1.0 - svf->config.resonance);
    double a1 = 1.0 / (1.0 + g * (g + k));
    double a2 = g * a1;
    double a3 = g * a2;
    svf->g = syn_flush_coeff(g);
    svf->k = syn_flush_coeff(k);
    svf->a1 = syn_flush_coeff(a1);
    svf->a2 = syn_flush_coeff(a2);
    svf->a3 = syn_flush_coeff(a3);
}

static void syn_svf_set_cutoff_clamped(syn_svf_t *svf, double cutoff_hz) {
    double max_hz = syn_max_d(SYN_FILTER_NYQUIST_RATIO * svf->sample_rate_hz, SYN_MIN_CUTOFF_HZ);
    double fc = syn_isfinite_d(cutoff_hz)
        ? syn_clamp_d(cutoff_hz, SYN_MIN_CUTOFF_HZ, max_hz)
        : svf->config.cutoff_hz;
    if (syn_abs_d(fc - svf->config.cutoff_hz) > 1.0e-9) {
        svf->config.cutoff_hz = fc;
        syn_svf_recompute_coeffs(svf);
    }
}

static syn_error_t syn_svf_validate_config(double sr, const syn_svf_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_filter_mode(cfg->mode)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_filter_cutoff(cfg->cutoff_hz, sr);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(cfg->resonance, 0.0, SYN_MAX_SVF_RESONANCE);
    if (err != SYN_OK) {
        return err;
    }
    return syn_validate_range(cfg->drive, SYN_MIN_FILTER_DRIVE, SYN_MAX_FILTER_DRIVE);
}

static void syn_svf_init_in_place(syn_svf_t *svf, double sr, const syn_svf_config_t *cfg) {
    memset(svf, 0, sizeof(*svf));
    svf->sample_rate_hz = sr;
    svf->config = *cfg;
    syn_svf_canon_config(&svf->config);
    syn_svf_recompute_coeffs(svf);
}

syn_svf_config_t syn_svf_default_config(void) {
    syn_svf_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.mode = SYN_FILTER_LOWPASS;
    cfg.cutoff_hz = 1000.0;
    cfg.resonance = 0.25;
    cfg.drive = 1.0;
    return cfg;
}

syn_error_t syn_svf_create(double sample_rate_hz, const syn_svf_config_t *config,
                           syn_svf_t **out) {
    syn_error_t err;
    syn_svf_t *svf;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_svf_validate_config(sample_rate_hz, config);
    if (err != SYN_OK) {
        return err;
    }
    svf = (syn_svf_t *)calloc(1u, sizeof(syn_svf_t));
    if (svf == NULL) {
        return SYN_ERR_ALLOC;
    }
    syn_svf_init_in_place(svf, sample_rate_hz, config);
    *out = svf;
    return SYN_OK;
}

syn_error_t syn_svf_clone(const syn_svf_t *src, syn_svf_t **out) {
    syn_svf_t *copy;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_svf_t *)calloc(1u, sizeof(syn_svf_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return SYN_OK;
}

int syn_svf_equals(const syn_svf_t *a, const syn_svf_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz
        && a->config.mode == b->config.mode
        && a->config.cutoff_hz == b->config.cutoff_hz
        && a->config.resonance == b->config.resonance
        && a->config.drive == b->config.drive;
}

void syn_svf_destroy(syn_svf_t **svf) {
    if (svf == NULL || *svf == NULL) {
        return;
    }
    syn_secure_zero(*svf, sizeof(**svf));
    free(*svf);
    *svf = NULL;
}

void syn_svf_reset(syn_svf_t *svf) {
    if (svf == NULL) {
        return;
    }
    svf->ic1eq = 0.0;
    svf->ic2eq = 0.0;
}

double syn_svf_sample_rate_hz(const syn_svf_t *svf) {
    return (svf != NULL) ? svf->sample_rate_hz : 0.0;
}

double syn_svf_g_coeff(const syn_svf_t *svf) {
    return (svf != NULL) ? svf->g : 0.0;
}

double syn_svf_total_energy_sq(const syn_svf_t *svf) {
    if (svf == NULL) {
        return 0.0;
    }
    return syn_finalize_energy_sq(svf->ic1eq * svf->ic1eq + svf->ic2eq * svf->ic2eq);
}

syn_error_t syn_svf_get_config(const syn_svf_t *svf, syn_svf_config_t *out) {
    if (svf == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    *out = svf->config;
    return SYN_OK;
}

syn_error_t syn_svf_set_params(syn_svf_t *svf, double cutoff_hz, double resonance,
                               double drive) {
    syn_error_t err;
    if (svf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_filter_cutoff(cutoff_hz, svf->sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(resonance, 0.0, SYN_MAX_SVF_RESONANCE);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(drive, SYN_MIN_FILTER_DRIVE, SYN_MAX_FILTER_DRIVE);
    if (err != SYN_OK) {
        return err;
    }
    svf->config.cutoff_hz = syn_canon_zero_d(cutoff_hz);
    svf->config.resonance = syn_canon_zero_d(resonance);
    svf->config.drive = syn_canon_zero_d(drive);
    syn_svf_recompute_coeffs(svf);
    return SYN_OK;
}

syn_error_t syn_svf_set_cutoff(syn_svf_t *svf, double cutoff_hz) {
    syn_error_t err;
    if (svf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_filter_cutoff(cutoff_hz, svf->sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    svf->config.cutoff_hz = syn_canon_zero_d(cutoff_hz);
    syn_svf_recompute_coeffs(svf);
    return SYN_OK;
}

syn_error_t syn_svf_set_mode(syn_svf_t *svf, syn_filter_mode_t mode) {
    if (svf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_filter_mode(mode)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    svf->config.mode = mode;
    return SYN_OK;
}

syn_error_t syn_svf_process_sample(syn_svf_t *svf, double x, double *out) {
    double x_in = 0.0;
    double v3;
    double v1;
    double v2;
    double next_ic1 = 0.0;
    double next_ic2 = 0.0;
    double y;
    syn_error_t err;

    if (svf == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_safe_tanh_scaled(x, svf->config.drive, &x_in);
    if (err != SYN_OK) {
        return err;
    }
    v3 = x_in - svf->ic2eq;
    v1 = svf->a1 * svf->ic1eq + svf->a2 * v3;
    v2 = svf->ic2eq + svf->a2 * svf->ic1eq + svf->a3 * v3;

    err = syn_flush_denormal(2.0 * v1 - svf->ic1eq, &next_ic1);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_flush_denormal(2.0 * v2 - svf->ic2eq, &next_ic2);
    if (err != SYN_OK) {
        return err;
    }
    svf->ic1eq = next_ic1;
    svf->ic2eq = next_ic2;

    switch (svf->config.mode) {
        case SYN_FILTER_LOWPASS:  y = v2; break;
        case SYN_FILTER_BANDPASS: y = v1; break;
        case SYN_FILTER_HIGHPASS: y = x_in - svf->k * v1 - v2; break;
        case SYN_FILTER_NOTCH:
        default:                  y = x_in - svf->k * v1; break;
    }
    return syn_flush_denormal(y, out);
}

syn_error_t syn_svf_process_block(syn_svf_t *svf, const double *input, double *output,
                                  size_t frames) {
    syn_error_t err;
    syn_svf_t *staged = NULL;
    double *buf = NULL;
    size_t bytes = 0u;
    size_t i;

    if (svf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (input == NULL || output == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (syn_buffers_overlap(input, output, frames)) {
        return SYN_ERR_ALIASING;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    err = syn_svf_clone(svf, &staged);
    if (err != SYN_OK) {
        return err;
    }
    buf = (double *)calloc(frames, sizeof(double));
    if (buf == NULL) {
        syn_svf_destroy(&staged);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        err = syn_svf_process_sample(staged, input[i], &buf[i]);
        if (err != SYN_OK) {
            syn_secure_zero(buf, bytes);
            free(buf);
            syn_svf_destroy(&staged);
            return err;
        }
    }
    *svf = *staged;
    memcpy(output, buf, bytes);
    syn_secure_zero(buf, bytes);
    free(buf);
    syn_svf_destroy(&staged);
    return SYN_OK;
}

syn_error_t syn_svf_process_block_in_place(syn_svf_t *svf, double *buf, size_t frames) {
    syn_error_t err;
    syn_svf_t *staged = NULL;
    double *out = NULL;
    size_t bytes = 0u;
    size_t i;

    if (svf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (buf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    err = syn_svf_clone(svf, &staged);
    if (err != SYN_OK) {
        return err;
    }
    out = (double *)calloc(frames, sizeof(double));
    if (out == NULL) {
        syn_svf_destroy(&staged);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        err = syn_svf_process_sample(staged, buf[i], &out[i]);
        if (err != SYN_OK) {
            syn_secure_zero(out, bytes);
            free(out);
            syn_svf_destroy(&staged);
            return err;
        }
    }
    *svf = *staged;
    memcpy(buf, out, bytes);
    syn_secure_zero(out, bytes);
    free(out);
    syn_svf_destroy(&staged);
    return SYN_OK;
}

/* ================================================================== */
/* 2B. 24 dB/oct 4-Pole ZDF Nonlinear Ladder Filter                   */
/* ================================================================== */

struct syn_ladder {
    double sample_rate_hz;
    syn_ladder_config_t config;
    double g;
    double big_g;
    double h;
    double k;
    double s[4];
};

static void syn_ladder_canon_config(syn_ladder_config_t *cfg) {
    cfg->cutoff_hz = syn_canon_zero_d(cfg->cutoff_hz);
    cfg->resonance = syn_canon_zero_d(cfg->resonance);
    cfg->drive = syn_canon_zero_d(cfg->drive);
}

static void syn_ladder_recompute_coeffs(syn_ladder_t *ladder) {
    double g = syn_tan(SYN_PI * ladder->config.cutoff_hz / ladder->sample_rate_hz);
    double h = 1.0 / (1.0 + g);
    double big_g = g * h;
    double k = 4.0 * ladder->config.resonance;
    ladder->g = syn_flush_coeff(g);
    ladder->big_g = syn_flush_coeff(big_g);
    ladder->h = syn_flush_coeff(h);
    ladder->k = syn_flush_coeff(k);
}

static void syn_ladder_set_cutoff_clamped(syn_ladder_t *ladder, double cutoff_hz) {
    double max_hz = syn_max_d(SYN_FILTER_NYQUIST_RATIO * ladder->sample_rate_hz, SYN_MIN_CUTOFF_HZ);
    double fc = syn_isfinite_d(cutoff_hz)
        ? syn_clamp_d(cutoff_hz, SYN_MIN_CUTOFF_HZ, max_hz)
        : ladder->config.cutoff_hz;
    if (syn_abs_d(fc - ladder->config.cutoff_hz) > 1.0e-9) {
        ladder->config.cutoff_hz = fc;
        syn_ladder_recompute_coeffs(ladder);
    }
}

static syn_error_t syn_ladder_validate_config(double sr, const syn_ladder_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_filter_mode(cfg->mode)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_filter_cutoff(cfg->cutoff_hz, sr);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(cfg->resonance, 0.0, SYN_MAX_LADDER_RESONANCE);
    if (err != SYN_OK) {
        return err;
    }
    return syn_validate_range(cfg->drive, SYN_MIN_FILTER_DRIVE, SYN_MAX_FILTER_DRIVE);
}

static void syn_ladder_init_in_place(syn_ladder_t *ladder, double sr,
                                     const syn_ladder_config_t *cfg) {
    memset(ladder, 0, sizeof(*ladder));
    ladder->sample_rate_hz = sr;
    ladder->config = *cfg;
    syn_ladder_canon_config(&ladder->config);
    syn_ladder_recompute_coeffs(ladder);
}

syn_ladder_config_t syn_ladder_default_config(void) {
    syn_ladder_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.mode = SYN_FILTER_LOWPASS;
    cfg.cutoff_hz = 1000.0;
    cfg.resonance = 0.25;
    cfg.drive = 1.0;
    return cfg;
}

syn_error_t syn_ladder_create(double sample_rate_hz, const syn_ladder_config_t *config,
                              syn_ladder_t **out) {
    syn_error_t err;
    syn_ladder_t *ladder;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_ladder_validate_config(sample_rate_hz, config);
    if (err != SYN_OK) {
        return err;
    }
    ladder = (syn_ladder_t *)calloc(1u, sizeof(syn_ladder_t));
    if (ladder == NULL) {
        return SYN_ERR_ALLOC;
    }
    syn_ladder_init_in_place(ladder, sample_rate_hz, config);
    *out = ladder;
    return SYN_OK;
}

syn_error_t syn_ladder_clone(const syn_ladder_t *src, syn_ladder_t **out) {
    syn_ladder_t *copy;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_ladder_t *)calloc(1u, sizeof(syn_ladder_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return SYN_OK;
}

int syn_ladder_equals(const syn_ladder_t *a, const syn_ladder_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz
        && a->config.mode == b->config.mode
        && a->config.cutoff_hz == b->config.cutoff_hz
        && a->config.resonance == b->config.resonance
        && a->config.drive == b->config.drive;
}

void syn_ladder_destroy(syn_ladder_t **ladder) {
    if (ladder == NULL || *ladder == NULL) {
        return;
    }
    syn_secure_zero(*ladder, sizeof(**ladder));
    free(*ladder);
    *ladder = NULL;
}

void syn_ladder_reset(syn_ladder_t *ladder) {
    if (ladder == NULL) {
        return;
    }
    ladder->s[0] = 0.0;
    ladder->s[1] = 0.0;
    ladder->s[2] = 0.0;
    ladder->s[3] = 0.0;
}

double syn_ladder_sample_rate_hz(const syn_ladder_t *ladder) {
    return (ladder != NULL) ? ladder->sample_rate_hz : 0.0;
}

double syn_ladder_g_coeff(const syn_ladder_t *ladder) {
    return (ladder != NULL) ? ladder->g : 0.0;
}

double syn_ladder_total_energy_sq(const syn_ladder_t *ladder) {
    double sum;
    if (ladder == NULL) {
        return 0.0;
    }
    sum = ladder->s[0] * ladder->s[0]
        + ladder->s[1] * ladder->s[1]
        + ladder->s[2] * ladder->s[2]
        + ladder->s[3] * ladder->s[3];
    return syn_finalize_energy_sq(sum);
}

syn_error_t syn_ladder_get_config(const syn_ladder_t *ladder, syn_ladder_config_t *out) {
    if (ladder == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    *out = ladder->config;
    return SYN_OK;
}

syn_error_t syn_ladder_set_params(syn_ladder_t *ladder, double cutoff_hz, double resonance,
                                  double drive) {
    syn_error_t err;
    if (ladder == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_filter_cutoff(cutoff_hz, ladder->sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(resonance, 0.0, SYN_MAX_LADDER_RESONANCE);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(drive, SYN_MIN_FILTER_DRIVE, SYN_MAX_FILTER_DRIVE);
    if (err != SYN_OK) {
        return err;
    }
    ladder->config.cutoff_hz = syn_canon_zero_d(cutoff_hz);
    ladder->config.resonance = syn_canon_zero_d(resonance);
    ladder->config.drive = syn_canon_zero_d(drive);
    syn_ladder_recompute_coeffs(ladder);
    return SYN_OK;
}

syn_error_t syn_ladder_set_cutoff(syn_ladder_t *ladder, double cutoff_hz) {
    syn_error_t err;
    if (ladder == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_filter_cutoff(cutoff_hz, ladder->sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    ladder->config.cutoff_hz = syn_canon_zero_d(cutoff_hz);
    syn_ladder_recompute_coeffs(ladder);
    return SYN_OK;
}

syn_error_t syn_ladder_set_mode(syn_ladder_t *ladder, syn_filter_mode_t mode) {
    if (ladder == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_filter_mode(mode)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    ladder->config.mode = mode;
    return SYN_OK;
}

syn_error_t syn_ladder_process_sample(syn_ladder_t *ladder, double x, double *out) {
    double x_in = 0.0;
    double g1;
    double g2;
    double g3;
    double g4;
    double s_sum;
    double u0;
    double u0_sat;
    double v1;
    double y1;
    double v2;
    double y2;
    double v3;
    double y3;
    double v4;
    double y4;
    double ns0 = 0.0;
    double ns1 = 0.0;
    double ns2 = 0.0;
    double ns3 = 0.0;
    double val;
    syn_error_t err;

    if (ladder == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_safe_tanh_scaled(x, ladder->config.drive, &x_in);
    if (err != SYN_OK) {
        return err;
    }

    g1 = ladder->big_g;
    g2 = g1 * g1;
    g3 = g2 * g1;
    g4 = g2 * g2;

    s_sum = ladder->h * (g3 * ladder->s[0] + g2 * ladder->s[1] + g1 * ladder->s[2] + ladder->s[3]);
    u0 = (x_in - ladder->k * s_sum) / (1.0 + ladder->k * g4);
    u0_sat = 2.0 * syn_safe_tanh(0.5 * u0);

    v1 = (u0_sat - ladder->s[0]) * g1;
    y1 = v1 + ladder->s[0];
    err = syn_flush_denormal(y1 + v1, &ns0);
    if (err != SYN_OK) {
        return err;
    }

    v2 = (y1 - ladder->s[1]) * g1;
    y2 = v2 + ladder->s[1];
    err = syn_flush_denormal(y2 + v2, &ns1);
    if (err != SYN_OK) {
        return err;
    }

    v3 = (y2 - ladder->s[2]) * g1;
    y3 = v3 + ladder->s[2];
    err = syn_flush_denormal(y3 + v3, &ns2);
    if (err != SYN_OK) {
        return err;
    }

    v4 = (y3 - ladder->s[3]) * g1;
    y4 = v4 + ladder->s[3];
    err = syn_flush_denormal(y4 + v4, &ns3);
    if (err != SYN_OK) {
        return err;
    }

    ladder->s[0] = ns0;
    ladder->s[1] = ns1;
    ladder->s[2] = ns2;
    ladder->s[3] = ns3;

    switch (ladder->config.mode) {
        case SYN_FILTER_LOWPASS:  val = y4; break;
        case SYN_FILTER_HIGHPASS: val = u0_sat - 4.0 * y1 + 6.0 * y2 - 4.0 * y3 + y4; break;
        case SYN_FILTER_BANDPASS: val = 4.0 * (y2 - 2.0 * y3 + y4); break;
        case SYN_FILTER_NOTCH:
        default:                  val = u0_sat - 4.0 * y1 + 8.0 * y2 - 8.0 * y3 + 4.0 * y4; break;
    }
    return syn_flush_denormal(val, out);
}

syn_error_t syn_ladder_process_block(syn_ladder_t *ladder, const double *input,
                                     double *output, size_t frames) {
    syn_error_t err;
    syn_ladder_t *staged = NULL;
    double *buf = NULL;
    size_t bytes = 0u;
    size_t i;

    if (ladder == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (input == NULL || output == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (syn_buffers_overlap(input, output, frames)) {
        return SYN_ERR_ALIASING;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    err = syn_ladder_clone(ladder, &staged);
    if (err != SYN_OK) {
        return err;
    }
    buf = (double *)calloc(frames, sizeof(double));
    if (buf == NULL) {
        syn_ladder_destroy(&staged);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        err = syn_ladder_process_sample(staged, input[i], &buf[i]);
        if (err != SYN_OK) {
            syn_secure_zero(buf, bytes);
            free(buf);
            syn_ladder_destroy(&staged);
            return err;
        }
    }
    *ladder = *staged;
    memcpy(output, buf, bytes);
    syn_secure_zero(buf, bytes);
    free(buf);
    syn_ladder_destroy(&staged);
    return SYN_OK;
}

syn_error_t syn_ladder_process_block_in_place(syn_ladder_t *ladder, double *buf,
                                              size_t frames) {
    syn_error_t err;
    syn_ladder_t *staged = NULL;
    double *out = NULL;
    size_t bytes = 0u;
    size_t i;

    if (ladder == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (buf == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }
    err = syn_ladder_clone(ladder, &staged);
    if (err != SYN_OK) {
        return err;
    }
    out = (double *)calloc(frames, sizeof(double));
    if (out == NULL) {
        syn_ladder_destroy(&staged);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < frames; ++i) {
        err = syn_ladder_process_sample(staged, buf[i], &out[i]);
        if (err != SYN_OK) {
            syn_secure_zero(out, bytes);
            free(out);
            syn_ladder_destroy(&staged);
            return err;
        }
    }
    *ladder = *staged;
    memcpy(buf, out, bytes);
    syn_secure_zero(out, bytes);
    free(out);
    syn_ladder_destroy(&staged);
    return SYN_OK;
}

/* ================================================================== */
/* 3A. ADSR Envelope                                                  */
/* ================================================================== */

struct syn_adsr {
    double sample_rate_hz;
    syn_adsr_config_t config;
    syn_adsr_stage_t stage;
    double level;
    double attack_rate;
    double decay_coeff;
    double release_coeff;
};

static void syn_adsr_canon_config(syn_adsr_config_t *cfg) {
    cfg->attack_seconds = syn_canon_zero_d(cfg->attack_seconds);
    cfg->decay_seconds = syn_canon_zero_d(cfg->decay_seconds);
    cfg->sustain_level = syn_canon_zero_d(cfg->sustain_level);
    cfg->release_seconds = syn_canon_zero_d(cfg->release_seconds);
}

static syn_error_t syn_adsr_validate_config(const syn_adsr_config_t *cfg) {
    syn_error_t err;
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_range(cfg->attack_seconds, 0.0, SYN_MAX_ADSR_SECONDS);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(cfg->decay_seconds, 0.0, SYN_MAX_ADSR_SECONDS);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(cfg->sustain_level);
    if (err != SYN_OK) {
        return err;
    }
    return syn_validate_range(cfg->release_seconds, 0.0, SYN_MAX_ADSR_SECONDS);
}

static void syn_adsr_recompute_coeffs(syn_adsr_t *env) {
    double attack_samples = env->config.attack_seconds * env->sample_rate_hz;
    double decay_samples = env->config.decay_seconds * env->sample_rate_hz;
    double release_samples = env->config.release_seconds * env->sample_rate_hz;

    env->attack_rate = (attack_samples <= 1.0)
        ? 1.0
        : syn_flush_coeff(1.0 / attack_samples);

    if (decay_samples <= 1.0e-12) {
        env->decay_coeff = 0.0;
    } else {
        double tau = env->config.decay_seconds / SYN_LN1000;
        env->decay_coeff = syn_flush_coeff(syn_exp(-1.0 / (tau * env->sample_rate_hz)));
    }

    if (release_samples <= 1.0e-12) {
        env->release_coeff = 0.0;
    } else {
        double tau = env->config.release_seconds / SYN_LN1000;
        env->release_coeff = syn_flush_coeff(syn_exp(-1.0 / (tau * env->sample_rate_hz)));
    }
}

static void syn_adsr_enter_decay_or_sustain(syn_adsr_t *env) {
    if (env->decay_coeff == 0.0) {
        env->level = syn_flush_coeff(env->config.sustain_level);
        env->stage = SYN_ADSR_SUSTAIN;
    } else {
        env->stage = SYN_ADSR_DECAY;
    }
}

static void syn_adsr_init_in_place(syn_adsr_t *env, double sr, const syn_adsr_config_t *cfg) {
    memset(env, 0, sizeof(*env));
    env->sample_rate_hz = sr;
    env->config = *cfg;
    syn_adsr_canon_config(&env->config);
    env->stage = SYN_ADSR_IDLE;
    env->level = 0.0;
    syn_adsr_recompute_coeffs(env);
}

syn_adsr_config_t syn_adsr_default_config(void) {
    syn_adsr_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.attack_seconds = 0.005;
    cfg.decay_seconds = 0.15;
    cfg.sustain_level = 0.7;
    cfg.release_seconds = 0.25;
    return cfg;
}

syn_error_t syn_adsr_create(double sample_rate_hz, const syn_adsr_config_t *config,
                            syn_adsr_t **out) {
    syn_error_t err;
    syn_adsr_t *env;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_adsr_validate_config(config);
    if (err != SYN_OK) {
        return err;
    }
    env = (syn_adsr_t *)calloc(1u, sizeof(syn_adsr_t));
    if (env == NULL) {
        return SYN_ERR_ALLOC;
    }
    syn_adsr_init_in_place(env, sample_rate_hz, config);
    *out = env;
    return SYN_OK;
}

syn_error_t syn_adsr_clone(const syn_adsr_t *src, syn_adsr_t **out) {
    syn_adsr_t *copy;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_adsr_t *)calloc(1u, sizeof(syn_adsr_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return SYN_OK;
}

int syn_adsr_equals(const syn_adsr_t *a, const syn_adsr_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz
        && a->config.attack_seconds == b->config.attack_seconds
        && a->config.decay_seconds == b->config.decay_seconds
        && a->config.sustain_level == b->config.sustain_level
        && a->config.release_seconds == b->config.release_seconds;
}

void syn_adsr_destroy(syn_adsr_t **env) {
    if (env == NULL || *env == NULL) {
        return;
    }
    syn_secure_zero(*env, sizeof(**env));
    free(*env);
    *env = NULL;
}

syn_error_t syn_adsr_set_config(syn_adsr_t *env, const syn_adsr_config_t *config) {
    syn_error_t err;
    if (env == NULL || config == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_adsr_validate_config(config);
    if (err != SYN_OK) {
        return err;
    }
    env->config = *config;
    syn_adsr_canon_config(&env->config);
    syn_adsr_recompute_coeffs(env);
    return SYN_OK;
}

void syn_adsr_trigger(syn_adsr_t *env, int reset_level) {
    if (env == NULL) {
        return;
    }
    if (reset_level) {
        env->level = 0.0;
    }
    if (env->attack_rate >= 1.0) {
        env->level = 1.0;
        syn_adsr_enter_decay_or_sustain(env);
    } else {
        env->stage = SYN_ADSR_ATTACK;
    }
}

void syn_adsr_release(syn_adsr_t *env) {
    if (env == NULL || env->stage == SYN_ADSR_IDLE) {
        return;
    }
    if (env->release_coeff == 0.0 || env->level <= SYN_ENV_IDLE_EPS) {
        env->level = 0.0;
        env->stage = SYN_ADSR_IDLE;
    } else {
        env->stage = SYN_ADSR_RELEASE;
    }
}

void syn_adsr_reset(syn_adsr_t *env) {
    if (env == NULL) {
        return;
    }
    env->stage = SYN_ADSR_IDLE;
    env->level = 0.0;
}

syn_adsr_stage_t syn_adsr_stage(const syn_adsr_t *env) {
    return (env != NULL) ? env->stage : SYN_ADSR_IDLE;
}

int syn_adsr_is_idle(const syn_adsr_t *env) {
    return (env == NULL) || (env->stage == SYN_ADSR_IDLE);
}

double syn_adsr_level(const syn_adsr_t *env) {
    return (env != NULL) ? env->level : 0.0;
}

double syn_adsr_next_sample(syn_adsr_t *env) {
    if (env == NULL) {
        return 0.0;
    }
    switch (env->stage) {
        case SYN_ADSR_IDLE:
            env->level = 0.0;
            break;
        case SYN_ADSR_ATTACK: {
            double next = env->level + env->attack_rate;
            if (next >= 1.0) {
                env->level = 1.0;
                syn_adsr_enter_decay_or_sustain(env);
            } else {
                env->level = syn_flush_coeff(next);
            }
            break;
        }
        case SYN_ADSR_DECAY: {
            double target = env->config.sustain_level;
            double next = target + env->decay_coeff * (env->level - target);
            if (syn_abs_d(next - target) <= SYN_ENV_IDLE_EPS) {
                env->level = syn_flush_coeff(target);
                env->stage = SYN_ADSR_SUSTAIN;
            } else {
                env->level = syn_flush_coeff(syn_clamp_d(next, 0.0, 1.0));
            }
            break;
        }
        case SYN_ADSR_SUSTAIN:
            env->level = syn_flush_coeff(env->config.sustain_level);
            break;
        case SYN_ADSR_RELEASE: {
            double next = env->release_coeff * env->level;
            if (next <= SYN_ENV_IDLE_EPS) {
                env->level = 0.0;
                env->stage = SYN_ADSR_IDLE;
            } else {
                env->level = syn_flush_coeff(next);
            }
            break;
        }
        default:
            env->level = 0.0;
            env->stage = SYN_ADSR_IDLE;
            break;
    }
    return env->level;
}

/* ================================================================== */
/* 3B. Deterministic LFO                                              */
/* ================================================================== */

struct syn_lfo {
    double sample_rate_hz;
    syn_lfo_config_t config;
    double phase;
    double dt;
    syn_splitmix64_t rng;
    double held_sample;
};

static void syn_lfo_canon_config(syn_lfo_config_t *cfg) {
    cfg->rate_hz = syn_canon_zero_d(cfg->rate_hz);
    cfg->bipolar = cfg->bipolar ? 1 : 0;
}

static syn_error_t syn_lfo_validate_config(const syn_lfo_config_t *cfg) {
    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_lfo_waveform(cfg->waveform)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    return syn_validate_range(cfg->rate_hz, 0.0, SYN_MAX_LFO_RATE_HZ);
}

static void syn_lfo_init_in_place(syn_lfo_t *lfo, double sr, const syn_lfo_config_t *cfg) {
    memset(lfo, 0, sizeof(*lfo));
    lfo->sample_rate_hz = sr;
    lfo->config = *cfg;
    syn_lfo_canon_config(&lfo->config);
    lfo->phase = 0.0;
    lfo->dt = syn_flush_coeff(lfo->config.rate_hz / sr);
    syn_splitmix64_init(&lfo->rng, lfo->config.seed);
    lfo->held_sample = syn_splitmix64_next_bipolar(&lfo->rng);
}

syn_lfo_config_t syn_lfo_default_config(void) {
    syn_lfo_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.waveform = SYN_LFO_SINE;
    cfg.rate_hz = 2.0;
    cfg.bipolar = 1;
    cfg.seed = 0x4C464F5F53594E31ULL;
    return cfg;
}

syn_error_t syn_lfo_create(double sample_rate_hz, const syn_lfo_config_t *config,
                           syn_lfo_t **out) {
    syn_error_t err;
    syn_lfo_t *lfo;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_lfo_validate_config(config);
    if (err != SYN_OK) {
        return err;
    }
    lfo = (syn_lfo_t *)calloc(1u, sizeof(syn_lfo_t));
    if (lfo == NULL) {
        return SYN_ERR_ALLOC;
    }
    syn_lfo_init_in_place(lfo, sample_rate_hz, config);
    *out = lfo;
    return SYN_OK;
}

syn_error_t syn_lfo_clone(const syn_lfo_t *src, syn_lfo_t **out) {
    syn_lfo_t *copy;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_lfo_t *)calloc(1u, sizeof(syn_lfo_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    *copy = *src;
    *out = copy;
    return SYN_OK;
}

int syn_lfo_equals(const syn_lfo_t *a, const syn_lfo_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz
        && a->config.waveform == b->config.waveform
        && a->config.rate_hz == b->config.rate_hz
        && a->config.bipolar == b->config.bipolar
        && a->config.seed == b->config.seed;
}

void syn_lfo_destroy(syn_lfo_t **lfo) {
    if (lfo == NULL || *lfo == NULL) {
        return;
    }
    syn_secure_zero(*lfo, sizeof(**lfo));
    free(*lfo);
    *lfo = NULL;
}

void syn_lfo_reset(syn_lfo_t *lfo) {
    if (lfo == NULL) {
        return;
    }
    lfo->phase = 0.0;
    syn_splitmix64_init(&lfo->rng, lfo->config.seed);
    lfo->held_sample = syn_splitmix64_next_bipolar(&lfo->rng);
}

syn_error_t syn_lfo_set_config(syn_lfo_t *lfo, const syn_lfo_config_t *config) {
    syn_error_t err;
    if (lfo == NULL || config == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_lfo_validate_config(config);
    if (err != SYN_OK) {
        return err;
    }
    lfo->config = *config;
    syn_lfo_canon_config(&lfo->config);
    lfo->dt = syn_flush_coeff(lfo->config.rate_hz / lfo->sample_rate_hz);
    return SYN_OK;
}

double syn_lfo_next_sample(syn_lfo_t *lfo) {
    double p;
    double bipolar;
    double out;
    double next_phase;
    if (lfo == NULL) {
        return 0.0;
    }
    p = lfo->phase;
    switch (lfo->config.waveform) {
        case SYN_LFO_SINE:
            bipolar = syn_sin(SYN_TWO_PI * p);
            break;
        case SYN_LFO_TRIANGLE:
            if (p < 0.25) {
                bipolar = 4.0 * p;
            } else if (p < 0.75) {
                bipolar = 2.0 - 4.0 * p;
            } else {
                bipolar = 4.0 * p - 4.0;
            }
            break;
        case SYN_LFO_SAW:
            bipolar = 2.0 * p - 1.0;
            break;
        case SYN_LFO_SQUARE:
            bipolar = (p < 0.5) ? 1.0 : -1.0;
            break;
        case SYN_LFO_SAMPLE_AND_HOLD:
        default:
            bipolar = lfo->held_sample;
            break;
    }

    out = lfo->config.bipolar ? bipolar : (0.5 * (bipolar + 1.0));
    next_phase = p + lfo->dt;
    if (next_phase >= 1.0) {
        next_phase -= 1.0;
        if (lfo->config.waveform == SYN_LFO_SAMPLE_AND_HOLD) {
            lfo->held_sample = syn_splitmix64_next_bipolar(&lfo->rng);
        }
    }
    lfo->phase = next_phase;
    return syn_flush_coeff(out);
}

/* ================================================================== */
/* 4. Polyphonic Voice Allocator & MPE Expression                     */
/* ================================================================== */

struct syn_voice_alloc {
    size_t max_voices;
    syn_steal_policy_t steal_policy;
    syn_voice_slot_t *slots;
    uint64_t next_age;
    double channel_bend[16];
    double channel_aftertouch[16];
    double channel_cc74[16];
};

static syn_voice_slot_t syn_default_voice_slot(void) {
    syn_voice_slot_t s;
    memset(&s, 0, sizeof(s));
    s.note = 60u;
    return s;
}

static void syn_voice_alloc_assign_slot(syn_voice_alloc_t *alloc, size_t idx,
                                        uint8_t channel, uint8_t note,
                                        double velocity, uint64_t age) {
    size_t ch = (size_t)channel;
    syn_voice_slot_t *slot = &alloc->slots[idx];
    slot->active = 1;
    slot->held = 1;
    slot->channel = channel;
    slot->note = note;
    slot->velocity = syn_flush_coeff(velocity);
    slot->aftertouch = alloc->channel_aftertouch[ch];
    slot->cc74 = alloc->channel_cc74[ch];
    slot->pitch_bend_semitones = alloc->channel_bend[ch];
    slot->age = age;
}

static size_t syn_voice_alloc_select_victim(const syn_voice_alloc_t *alloc) {
    size_t best_idx = 0u;
    size_t i;
    for (i = 1u; i < alloc->max_voices; ++i) {
        const syn_voice_slot_t *cand = &alloc->slots[i];
        const syn_voice_slot_t *best = &alloc->slots[best_idx];
        int better = 0;
        switch (alloc->steal_policy) {
            case SYN_STEAL_OLDEST:
                better = (cand->age < best->age);
                break;
            case SYN_STEAL_QUIETEST:
                better = (cand->amp_level != best->amp_level)
                    ? (cand->amp_level < best->amp_level)
                    : (cand->age < best->age);
                break;
            case SYN_STEAL_LOWEST:
                better = (cand->note != best->note)
                    ? (cand->note < best->note)
                    : (cand->age < best->age);
                break;
            case SYN_STEAL_HIGHEST:
            default:
                better = (cand->note != best->note)
                    ? (cand->note > best->note)
                    : (cand->age < best->age);
                break;
        }
        if (better) {
            best_idx = i;
        }
    }
    return best_idx;
}

syn_error_t syn_voice_alloc_create(size_t max_voices, syn_steal_policy_t steal_policy,
                                   syn_voice_alloc_t **out) {
    syn_error_t err;
    syn_voice_alloc_t *alloc;
    size_t i;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_voices(max_voices);
    if (err != SYN_OK) {
        return err;
    }
    if (!syn_valid_steal_policy(steal_policy)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    alloc = (syn_voice_alloc_t *)calloc(1u, sizeof(syn_voice_alloc_t));
    if (alloc == NULL) {
        return SYN_ERR_ALLOC;
    }
    alloc->slots = (syn_voice_slot_t *)calloc(max_voices, sizeof(syn_voice_slot_t));
    if (alloc->slots == NULL) {
        syn_secure_zero(alloc, sizeof(*alloc));
        free(alloc);
        return SYN_ERR_ALLOC;
    }
    alloc->max_voices = max_voices;
    alloc->steal_policy = steal_policy;
    alloc->next_age = 1u;
    for (i = 0u; i < max_voices; ++i) {
        alloc->slots[i] = syn_default_voice_slot();
    }
    *out = alloc;
    return SYN_OK;
}

syn_error_t syn_voice_alloc_clone(const syn_voice_alloc_t *src, syn_voice_alloc_t **out) {
    syn_voice_alloc_t *copy;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_voice_alloc_t *)calloc(1u, sizeof(syn_voice_alloc_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    copy->slots = (syn_voice_slot_t *)calloc(src->max_voices, sizeof(syn_voice_slot_t));
    if (copy->slots == NULL) {
        syn_secure_zero(copy, sizeof(*copy));
        free(copy);
        return SYN_ERR_ALLOC;
    }
    copy->max_voices = src->max_voices;
    copy->steal_policy = src->steal_policy;
    copy->next_age = src->next_age;
    memcpy(copy->channel_bend, src->channel_bend, sizeof(copy->channel_bend));
    memcpy(copy->channel_aftertouch, src->channel_aftertouch, sizeof(copy->channel_aftertouch));
    memcpy(copy->channel_cc74, src->channel_cc74, sizeof(copy->channel_cc74));
    memcpy(copy->slots, src->slots, src->max_voices * sizeof(syn_voice_slot_t));
    *out = copy;
    return SYN_OK;
}

void syn_voice_alloc_destroy(syn_voice_alloc_t **alloc) {
    if (alloc == NULL || *alloc == NULL) {
        return;
    }
    if ((*alloc)->slots != NULL) {
        syn_secure_zero((*alloc)->slots, (*alloc)->max_voices * sizeof(syn_voice_slot_t));
        free((*alloc)->slots);
    }
    syn_secure_zero(*alloc, sizeof(**alloc));
    free(*alloc);
    *alloc = NULL;
}

size_t syn_voice_alloc_max_voices(const syn_voice_alloc_t *alloc) {
    return (alloc != NULL) ? alloc->max_voices : 0u;
}

syn_steal_policy_t syn_voice_alloc_steal_policy(const syn_voice_alloc_t *alloc) {
    return (alloc != NULL) ? alloc->steal_policy : SYN_STEAL_OLDEST;
}

syn_error_t syn_voice_alloc_set_steal_policy(syn_voice_alloc_t *alloc,
                                             syn_steal_policy_t policy) {
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (!syn_valid_steal_policy(policy)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    alloc->steal_policy = policy;
    return SYN_OK;
}

size_t syn_voice_alloc_active_count(const syn_voice_alloc_t *alloc) {
    size_t count = 0u;
    size_t i;
    if (alloc == NULL) {
        return 0u;
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].active) {
            ++count;
        }
    }
    return count;
}

syn_error_t syn_voice_alloc_slot_at(const syn_voice_alloc_t *alloc, size_t slot_idx,
                                    syn_voice_slot_t *out_slot) {
    if (alloc == NULL || out_slot == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (slot_idx >= alloc->max_voices) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    *out_slot = alloc->slots[slot_idx];
    return SYN_OK;
}

void syn_voice_alloc_reset(syn_voice_alloc_t *alloc) {
    size_t i;
    if (alloc == NULL) {
        return;
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        alloc->slots[i] = syn_default_voice_slot();
    }
    alloc->next_age = 1u;
    memset(alloc->channel_bend, 0, sizeof(alloc->channel_bend));
    memset(alloc->channel_aftertouch, 0, sizeof(alloc->channel_aftertouch));
    memset(alloc->channel_cc74, 0, sizeof(alloc->channel_cc74));
}

syn_error_t syn_voice_alloc_allocate(syn_voice_alloc_t *alloc, uint8_t channel,
                                     uint8_t note, double velocity,
                                     size_t *out_slot_idx, int *out_was_stolen) {
    syn_error_t err;
    uint64_t age;
    size_t i;
    size_t victim;

    if (alloc == NULL || out_slot_idx == NULL || out_was_stolen == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_midi_note(note);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(velocity);
    if (err != SYN_OK) {
        return err;
    }
    if (velocity == 0.0) {
        return SYN_ERR_OUT_OF_RANGE;
    }

    age = alloc->next_age;
    alloc->next_age += 1u;

    for (i = 0u; i < alloc->max_voices; ++i) {
        const syn_voice_slot_t *s = &alloc->slots[i];
        if (s->active && s->held && s->channel == channel && s->note == note) {
            syn_voice_alloc_assign_slot(alloc, i, channel, note, velocity, age);
            *out_slot_idx = i;
            *out_was_stolen = 0;
            return SYN_OK;
        }
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (!alloc->slots[i].active) {
            syn_voice_alloc_assign_slot(alloc, i, channel, note, velocity, age);
            *out_slot_idx = i;
            *out_was_stolen = 0;
            return SYN_OK;
        }
    }
    victim = syn_voice_alloc_select_victim(alloc);
    syn_voice_alloc_assign_slot(alloc, victim, channel, note, velocity, age);
    *out_slot_idx = victim;
    *out_was_stolen = 1;
    return SYN_OK;
}

syn_error_t syn_voice_alloc_release(syn_voice_alloc_t *alloc, uint8_t channel,
                                    uint8_t note, size_t *out_slots, size_t out_cap,
                                    size_t *out_count) {
    syn_error_t err;
    size_t count = 0u;
    size_t i;

    if (alloc == NULL || out_count == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (out_cap > 0u && out_slots == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_midi_note(note);
    if (err != SYN_OK) {
        return err;
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        syn_voice_slot_t *s = &alloc->slots[i];
        if (s->active && s->held && s->channel == channel && s->note == note) {
            s->held = 0;
            if (count < out_cap) {
                out_slots[count] = i;
            }
            ++count;
        }
    }
    *out_count = count;
    return SYN_OK;
}

syn_error_t syn_voice_alloc_release_all(syn_voice_alloc_t *alloc, size_t *out_slots,
                                        size_t out_cap, size_t *out_count) {
    size_t count = 0u;
    size_t i;
    if (alloc == NULL || out_count == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (out_cap > 0u && out_slots == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    for (i = 0u; i < alloc->max_voices; ++i) {
        syn_voice_slot_t *s = &alloc->slots[i];
        if (s->active && s->held) {
            s->held = 0;
            if (count < out_cap) {
                out_slots[count] = i;
            }
            ++count;
        }
    }
    *out_count = count;
    return SYN_OK;
}

syn_error_t syn_voice_alloc_set_amp_level(syn_voice_alloc_t *alloc, size_t slot,
                                          double level) {
    syn_error_t err;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (slot >= alloc->max_voices) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_unit(level);
    if (err != SYN_OK) {
        return err;
    }
    alloc->slots[slot].amp_level = syn_flush_coeff(level);
    return SYN_OK;
}

void syn_voice_alloc_mark_idle(syn_voice_alloc_t *alloc, size_t slot) {
    if (alloc == NULL || slot >= alloc->max_voices) {
        return;
    }
    alloc->slots[slot].active = 0;
    alloc->slots[slot].held = 0;
    alloc->slots[slot].amp_level = 0.0;
}

syn_error_t syn_voice_alloc_set_channel_pitch_bend(syn_voice_alloc_t *alloc,
                                                   uint8_t channel, double semitones) {
    syn_error_t err;
    double bend;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_range(semitones, -SYN_MAX_PITCH_BEND_SEMITONES, SYN_MAX_PITCH_BEND_SEMITONES);
    if (err != SYN_OK) {
        return err;
    }
    bend = syn_flush_coeff(semitones);
    alloc->channel_bend[(size_t)channel] = bend;
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].active && alloc->slots[i].channel == channel) {
            alloc->slots[i].pitch_bend_semitones = bend;
        }
    }
    return SYN_OK;
}

syn_error_t syn_voice_alloc_set_channel_aftertouch(syn_voice_alloc_t *alloc,
                                                   uint8_t channel, double value) {
    syn_error_t err;
    double at;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(value);
    if (err != SYN_OK) {
        return err;
    }
    at = syn_flush_coeff(value);
    alloc->channel_aftertouch[(size_t)channel] = at;
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].active && alloc->slots[i].channel == channel) {
            alloc->slots[i].aftertouch = at;
        }
    }
    return SYN_OK;
}

syn_error_t syn_voice_alloc_set_note_aftertouch(syn_voice_alloc_t *alloc,
                                                uint8_t channel, uint8_t note,
                                                double value) {
    syn_error_t err;
    double at;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_midi_note(note);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(value);
    if (err != SYN_OK) {
        return err;
    }
    at = syn_flush_coeff(value);
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].active && alloc->slots[i].channel == channel && alloc->slots[i].note == note) {
            alloc->slots[i].aftertouch = at;
        }
    }
    return SYN_OK;
}

syn_error_t syn_voice_alloc_set_channel_cc74(syn_voice_alloc_t *alloc, uint8_t channel,
                                             double value) {
    syn_error_t err;
    double cc;
    size_t i;
    if (alloc == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(value);
    if (err != SYN_OK) {
        return err;
    }
    cc = syn_flush_coeff(value);
    alloc->channel_cc74[(size_t)channel] = cc;
    for (i = 0u; i < alloc->max_voices; ++i) {
        if (alloc->slots[i].active && alloc->slots[i].channel == channel) {
            alloc->slots[i].cc74 = cc;
        }
    }
    return SYN_OK;
}

/* ================================================================== */
/* 5. Complete Polyphonic Subtractive Synthesizer                     */
/* ================================================================== */

typedef struct {
    syn_osc_t osc1;
    syn_osc_t osc2;
    syn_svf_t svf_l;
    syn_svf_t svf_r;
    syn_ladder_t ladder_l;
    syn_ladder_t ladder_r;
    syn_adsr_t amp_env;
    syn_adsr_t filter_env;
    syn_lfo_t lfo;
} syn_synth_voice_t;

struct syn_synth {
    double sample_rate_hz;
    syn_synth_config_t config;
    syn_voice_alloc_t *allocator;
    syn_synth_voice_t *voices;
};

static void syn_synth_voice_init(syn_synth_voice_t *v, double sr,
                                 const syn_synth_config_t *cfg, size_t slot_idx) {
    uint64_t voice_seed = cfg->seed + ((uint64_t)slot_idx * 0x9E3779B97F4A7C15ULL);
    double base_freq = syn_min_d(440.0, 0.45 * sr);
    syn_osc_config_t o1 = syn_osc_default_config();
    syn_osc_config_t o2 = syn_osc_default_config();
    syn_svf_config_t svf_cfg = syn_svf_default_config();
    syn_ladder_config_t lad_cfg = syn_ladder_default_config();
    syn_lfo_config_t lfo_cfg = cfg->lfo_config;

    o1.waveform = cfg->osc1_waveform;
    o1.freq_hz = base_freq;
    o1.duty_cycle = cfg->osc1_duty_cycle;
    o1.unison_voices = cfg->unison_voices;
    o1.detune_cents = cfg->unison_detune_cents;
    o1.stereo_spread = cfg->unison_stereo_spread;
    o1.seed = voice_seed;

    o2.waveform = cfg->osc2_waveform;
    o2.freq_hz = base_freq;
    o2.duty_cycle = cfg->osc2_duty_cycle;
    o2.unison_voices = cfg->unison_voices;
    o2.detune_cents = cfg->unison_detune_cents;
    o2.stereo_spread = cfg->unison_stereo_spread;
    o2.seed = voice_seed ^ 0xA5A55A5A12345678ULL;

    svf_cfg.mode = cfg->filter_mode;
    svf_cfg.cutoff_hz = cfg->filter_cutoff_hz;
    svf_cfg.resonance = syn_min_d(cfg->filter_resonance, SYN_MAX_SVF_RESONANCE);
    svf_cfg.drive = cfg->filter_drive;

    lad_cfg.mode = cfg->filter_mode;
    lad_cfg.cutoff_hz = cfg->filter_cutoff_hz;
    lad_cfg.resonance = syn_min_d(cfg->filter_resonance, SYN_MAX_LADDER_RESONANCE);
    lad_cfg.drive = cfg->filter_drive;

    lfo_cfg.seed = voice_seed ^ 0x4C464F0000000001ULL;

    syn_osc_init_in_place(&v->osc1, sr, &o1);
    syn_osc_init_in_place(&v->osc2, sr, &o2);
    syn_svf_init_in_place(&v->svf_l, sr, &svf_cfg);
    syn_svf_init_in_place(&v->svf_r, sr, &svf_cfg);
    syn_ladder_init_in_place(&v->ladder_l, sr, &lad_cfg);
    syn_ladder_init_in_place(&v->ladder_r, sr, &lad_cfg);
    syn_adsr_init_in_place(&v->amp_env, sr, &cfg->amp_adsr);
    syn_adsr_init_in_place(&v->filter_env, sr, &cfg->filter_adsr);
    syn_lfo_init_in_place(&v->lfo, sr, &lfo_cfg);
}

static void syn_synth_voice_trigger(syn_synth_voice_t *v, int was_stolen) {
    if (!was_stolen) {
        syn_osc_reset(&v->osc1);
        syn_osc_reset(&v->osc2);
        syn_svf_reset(&v->svf_l);
        syn_svf_reset(&v->svf_r);
        syn_ladder_reset(&v->ladder_l);
        syn_ladder_reset(&v->ladder_r);
        syn_lfo_reset(&v->lfo);
    }
    syn_adsr_trigger(&v->amp_env, !was_stolen);
    syn_adsr_trigger(&v->filter_env, !was_stolen);
}

static void syn_synth_voice_release(syn_synth_voice_t *v) {
    syn_adsr_release(&v->amp_env);
    syn_adsr_release(&v->filter_env);
}

static void syn_synth_voice_reset(syn_synth_voice_t *v) {
    syn_osc_reset(&v->osc1);
    syn_osc_reset(&v->osc2);
    syn_svf_reset(&v->svf_l);
    syn_svf_reset(&v->svf_r);
    syn_ladder_reset(&v->ladder_l);
    syn_ladder_reset(&v->ladder_r);
    syn_adsr_reset(&v->amp_env);
    syn_adsr_reset(&v->filter_env);
    syn_lfo_reset(&v->lfo);
}

static void syn_synth_canon_config(syn_synth_config_t *cfg) {
    cfg->osc1_duty_cycle = syn_canon_zero_d(cfg->osc1_duty_cycle);
    cfg->osc1_level = syn_canon_zero_d(cfg->osc1_level);
    cfg->osc2_duty_cycle = syn_canon_zero_d(cfg->osc2_duty_cycle);
    cfg->osc2_detune_semitones = syn_canon_zero_d(cfg->osc2_detune_semitones);
    cfg->osc2_level = syn_canon_zero_d(cfg->osc2_level);
    cfg->unison_detune_cents = syn_canon_zero_d(cfg->unison_detune_cents);
    cfg->unison_stereo_spread = syn_canon_zero_d(cfg->unison_stereo_spread);
    cfg->filter_cutoff_hz = syn_canon_zero_d(cfg->filter_cutoff_hz);
    cfg->filter_resonance = syn_canon_zero_d(cfg->filter_resonance);
    cfg->filter_drive = syn_canon_zero_d(cfg->filter_drive);
    cfg->filter_env_depth_octaves = syn_canon_zero_d(cfg->filter_env_depth_octaves);
    cfg->filter_key_track = syn_canon_zero_d(cfg->filter_key_track);
    syn_adsr_canon_config(&cfg->amp_adsr);
    syn_adsr_canon_config(&cfg->filter_adsr);
    syn_lfo_canon_config(&cfg->lfo_config);
    cfg->lfo_pitch_depth_semitones = syn_canon_zero_d(cfg->lfo_pitch_depth_semitones);
    cfg->lfo_cutoff_depth_octaves = syn_canon_zero_d(cfg->lfo_cutoff_depth_octaves);
    cfg->lfo_pwm_depth = syn_canon_zero_d(cfg->lfo_pwm_depth);
    cfg->cc74_cutoff_octaves = syn_canon_zero_d(cfg->cc74_cutoff_octaves);
    cfg->aftertouch_cutoff_octaves = syn_canon_zero_d(cfg->aftertouch_cutoff_octaves);
    cfg->aftertouch_lfo_depth = syn_canon_zero_d(cfg->aftertouch_lfo_depth);
    cfg->master_gain = syn_canon_zero_d(cfg->master_gain);
}

static syn_error_t syn_synth_validate_config(double sr, const syn_synth_config_t *cfg) {
    syn_error_t err;
    double max_res;

    if (cfg == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_voices(cfg->max_voices);
    if (err != SYN_OK) { return err; }
    if (!syn_valid_steal_policy(cfg->steal_policy)
        || !syn_valid_osc_waveform(cfg->osc1_waveform)
        || !syn_valid_osc_waveform(cfg->osc2_waveform)
        || !syn_valid_filter_kind(cfg->filter_kind)
        || !syn_valid_filter_mode(cfg->filter_mode)) {
        return SYN_ERR_OUT_OF_RANGE;
    }
    err = syn_validate_range(cfg->osc1_duty_cycle, SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->osc1_level);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->osc2_duty_cycle, SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->osc2_detune_semitones, -SYN_MAX_OSC_DETUNE_SEMITONES, SYN_MAX_OSC_DETUNE_SEMITONES);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->osc2_level);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unison(cfg->unison_voices);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->unison_detune_cents, 0.0, SYN_MAX_DETUNE_CENTS);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->unison_stereo_spread);
    if (err != SYN_OK) { return err; }
    err = syn_validate_filter_cutoff(cfg->filter_cutoff_hz, sr);
    if (err != SYN_OK) { return err; }
    max_res = (cfg->filter_kind == SYN_FILTER_KIND_ZDF_SVF) ? SYN_MAX_SVF_RESONANCE : SYN_MAX_LADDER_RESONANCE;
    err = syn_validate_range(cfg->filter_resonance, 0.0, max_res);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->filter_drive, SYN_MIN_FILTER_DRIVE, SYN_MAX_FILTER_DRIVE);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->filter_env_depth_octaves, -SYN_MAX_ENV_DEPTH_OCTAVES, SYN_MAX_ENV_DEPTH_OCTAVES);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->filter_key_track);
    if (err != SYN_OK) { return err; }
    err = syn_adsr_validate_config(&cfg->amp_adsr);
    if (err != SYN_OK) { return err; }
    err = syn_adsr_validate_config(&cfg->filter_adsr);
    if (err != SYN_OK) { return err; }
    err = syn_lfo_validate_config(&cfg->lfo_config);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->lfo_pitch_depth_semitones, -SYN_MAX_OSC_DETUNE_SEMITONES, SYN_MAX_OSC_DETUNE_SEMITONES);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->lfo_cutoff_depth_octaves, -SYN_MAX_ENV_DEPTH_OCTAVES, SYN_MAX_ENV_DEPTH_OCTAVES);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->lfo_pwm_depth, 0.0, 0.45);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->cc74_cutoff_octaves, -SYN_MAX_ENV_DEPTH_OCTAVES, SYN_MAX_ENV_DEPTH_OCTAVES);
    if (err != SYN_OK) { return err; }
    err = syn_validate_range(cfg->aftertouch_cutoff_octaves, -SYN_MAX_ENV_DEPTH_OCTAVES, SYN_MAX_ENV_DEPTH_OCTAVES);
    if (err != SYN_OK) { return err; }
    err = syn_validate_unit(cfg->aftertouch_lfo_depth);
    if (err != SYN_OK) { return err; }
    return syn_validate_range(cfg->master_gain, 0.0, SYN_MAX_MASTER_GAIN);
}

syn_synth_config_t syn_synth_default_config(void) {
    syn_synth_config_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    cfg.max_voices = 16u;
    cfg.steal_policy = SYN_STEAL_OLDEST;
    cfg.osc1_waveform = SYN_OSC_SAW;
    cfg.osc1_duty_cycle = 0.5;
    cfg.osc1_level = 0.8;
    cfg.osc2_waveform = SYN_OSC_SQUARE;
    cfg.osc2_duty_cycle = 0.5;
    cfg.osc2_detune_semitones = 0.0;
    cfg.osc2_level = 0.4;
    cfg.unison_voices = 1u;
    cfg.unison_detune_cents = 10.0;
    cfg.unison_stereo_spread = 0.5;
    cfg.filter_kind = SYN_FILTER_KIND_LADDER;
    cfg.filter_mode = SYN_FILTER_LOWPASS;
    cfg.filter_cutoff_hz = 2000.0;
    cfg.filter_resonance = 0.25;
    cfg.filter_drive = 1.0;
    cfg.filter_env_depth_octaves = 2.0;
    cfg.filter_key_track = 0.0;
    cfg.amp_adsr = syn_adsr_default_config();
    cfg.filter_adsr = syn_adsr_default_config();
    cfg.lfo_config = syn_lfo_default_config();
    cfg.lfo_pitch_depth_semitones = 0.0;
    cfg.lfo_cutoff_depth_octaves = 0.0;
    cfg.lfo_pwm_depth = 0.0;
    cfg.cc74_cutoff_octaves = 2.0;
    cfg.aftertouch_cutoff_octaves = 1.5;
    cfg.aftertouch_lfo_depth = 0.0;
    cfg.master_gain = 0.5;
    cfg.seed = 0x53594E3031000001ULL;
    return cfg;
}

syn_error_t syn_synth_create(double sample_rate_hz, const syn_synth_config_t *config,
                             syn_synth_t **out) {
    syn_error_t err;
    syn_synth_t *synth;
    size_t i;

    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    err = syn_validate_sample_rate(sample_rate_hz);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_synth_validate_config(sample_rate_hz, config);
    if (err != SYN_OK) {
        return err;
    }
    synth = (syn_synth_t *)calloc(1u, sizeof(syn_synth_t));
    if (synth == NULL) {
        return SYN_ERR_ALLOC;
    }
    synth->sample_rate_hz = sample_rate_hz;
    synth->config = *config;
    syn_synth_canon_config(&synth->config);

    err = syn_voice_alloc_create(synth->config.max_voices, synth->config.steal_policy,
                                 &synth->allocator);
    if (err != SYN_OK) {
        syn_secure_zero(synth, sizeof(*synth));
        free(synth);
        return err;
    }
    synth->voices = (syn_synth_voice_t *)calloc(synth->config.max_voices,
                                                sizeof(syn_synth_voice_t));
    if (synth->voices == NULL) {
        syn_voice_alloc_destroy(&synth->allocator);
        syn_secure_zero(synth, sizeof(*synth));
        free(synth);
        return SYN_ERR_ALLOC;
    }
    for (i = 0u; i < synth->config.max_voices; ++i) {
        syn_synth_voice_init(&synth->voices[i], sample_rate_hz, &synth->config, i);
    }
    *out = synth;
    return SYN_OK;
}

syn_error_t syn_synth_clone(const syn_synth_t *src, syn_synth_t **out) {
    syn_synth_t *copy;
    syn_error_t err;
    if (out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    *out = NULL;
    if (src == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    copy = (syn_synth_t *)calloc(1u, sizeof(syn_synth_t));
    if (copy == NULL) {
        return SYN_ERR_ALLOC;
    }
    copy->sample_rate_hz = src->sample_rate_hz;
    copy->config = src->config;
    err = syn_voice_alloc_clone(src->allocator, &copy->allocator);
    if (err != SYN_OK) {
        syn_secure_zero(copy, sizeof(*copy));
        free(copy);
        return err;
    }
    copy->voices = (syn_synth_voice_t *)calloc(src->config.max_voices,
                                               sizeof(syn_synth_voice_t));
    if (copy->voices == NULL) {
        syn_voice_alloc_destroy(&copy->allocator);
        syn_secure_zero(copy, sizeof(*copy));
        free(copy);
        return SYN_ERR_ALLOC;
    }
    memcpy(copy->voices, src->voices, src->config.max_voices * sizeof(syn_synth_voice_t));
    *out = copy;
    return SYN_OK;
}

int syn_synth_equals(const syn_synth_t *a, const syn_synth_t *b) {
    if (a == b) {
        return 1;
    }
    if (a == NULL || b == NULL) {
        return 0;
    }
    return a->sample_rate_hz == b->sample_rate_hz
        && a->config.max_voices == b->config.max_voices
        && a->config.steal_policy == b->config.steal_policy
        && a->config.osc1_waveform == b->config.osc1_waveform
        && a->config.osc1_duty_cycle == b->config.osc1_duty_cycle
        && a->config.osc1_level == b->config.osc1_level
        && a->config.osc2_waveform == b->config.osc2_waveform
        && a->config.osc2_duty_cycle == b->config.osc2_duty_cycle
        && a->config.osc2_detune_semitones == b->config.osc2_detune_semitones
        && a->config.osc2_level == b->config.osc2_level
        && a->config.unison_voices == b->config.unison_voices
        && a->config.unison_detune_cents == b->config.unison_detune_cents
        && a->config.unison_stereo_spread == b->config.unison_stereo_spread
        && a->config.filter_kind == b->config.filter_kind
        && a->config.filter_mode == b->config.filter_mode
        && a->config.filter_cutoff_hz == b->config.filter_cutoff_hz
        && a->config.filter_resonance == b->config.filter_resonance
        && a->config.filter_drive == b->config.filter_drive
        && a->config.filter_env_depth_octaves == b->config.filter_env_depth_octaves
        && a->config.filter_key_track == b->config.filter_key_track
        && a->config.amp_adsr.attack_seconds == b->config.amp_adsr.attack_seconds
        && a->config.amp_adsr.decay_seconds == b->config.amp_adsr.decay_seconds
        && a->config.amp_adsr.sustain_level == b->config.amp_adsr.sustain_level
        && a->config.amp_adsr.release_seconds == b->config.amp_adsr.release_seconds
        && a->config.filter_adsr.attack_seconds == b->config.filter_adsr.attack_seconds
        && a->config.filter_adsr.decay_seconds == b->config.filter_adsr.decay_seconds
        && a->config.filter_adsr.sustain_level == b->config.filter_adsr.sustain_level
        && a->config.filter_adsr.release_seconds == b->config.filter_adsr.release_seconds
        && a->config.lfo_config.waveform == b->config.lfo_config.waveform
        && a->config.lfo_config.rate_hz == b->config.lfo_config.rate_hz
        && a->config.lfo_config.bipolar == b->config.lfo_config.bipolar
        && a->config.lfo_config.seed == b->config.lfo_config.seed
        && a->config.lfo_pitch_depth_semitones == b->config.lfo_pitch_depth_semitones
        && a->config.lfo_cutoff_depth_octaves == b->config.lfo_cutoff_depth_octaves
        && a->config.lfo_pwm_depth == b->config.lfo_pwm_depth
        && a->config.cc74_cutoff_octaves == b->config.cc74_cutoff_octaves
        && a->config.aftertouch_cutoff_octaves == b->config.aftertouch_cutoff_octaves
        && a->config.aftertouch_lfo_depth == b->config.aftertouch_lfo_depth
        && a->config.master_gain == b->config.master_gain
        && a->config.seed == b->config.seed;
}

void syn_synth_destroy(syn_synth_t **synth) {
    if (synth == NULL || *synth == NULL) {
        return;
    }
    if ((*synth)->voices != NULL) {
        syn_secure_zero((*synth)->voices,
                        (*synth)->config.max_voices * sizeof(syn_synth_voice_t));
        free((*synth)->voices);
    }
    syn_voice_alloc_destroy(&(*synth)->allocator);
    syn_secure_zero(*synth, sizeof(**synth));
    free(*synth);
    *synth = NULL;
}

double syn_synth_sample_rate_hz(const syn_synth_t *synth) {
    return (synth != NULL) ? synth->sample_rate_hz : 0.0;
}

syn_error_t syn_synth_get_config(const syn_synth_t *synth, syn_synth_config_t *out) {
    if (synth == NULL || out == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    memset(out, 0, sizeof(*out));
    *out = synth->config;
    return SYN_OK;
}

size_t syn_synth_active_voices(const syn_synth_t *synth) {
    return (synth != NULL) ? syn_voice_alloc_active_count(synth->allocator) : 0u;
}

syn_error_t syn_synth_voice_slot_at(const syn_synth_t *synth, size_t slot_idx,
                                    syn_voice_slot_t *out_slot) {
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    return syn_voice_alloc_slot_at(synth->allocator, slot_idx, out_slot);
}

void syn_synth_reset(syn_synth_t *synth) {
    size_t i;
    if (synth == NULL) {
        return;
    }
    syn_voice_alloc_reset(synth->allocator);
    for (i = 0u; i < synth->config.max_voices; ++i) {
        syn_synth_voice_reset(&synth->voices[i]);
    }
}

syn_error_t syn_synth_note_on(syn_synth_t *synth, uint8_t channel, uint8_t note,
                              double velocity) {
    syn_error_t err;
    size_t slot_idx = 0u;
    int was_stolen = 0;

    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_midi_channel(channel);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_midi_note(note);
    if (err != SYN_OK) {
        return err;
    }
    err = syn_validate_unit(velocity);
    if (err != SYN_OK) {
        return err;
    }
    if (velocity == 0.0) {
        return syn_synth_note_off(synth, channel, note);
    }
    err = syn_voice_alloc_allocate(synth->allocator, channel, note, velocity,
                                   &slot_idx, &was_stolen);
    if (err != SYN_OK) {
        return err;
    }
    syn_synth_voice_trigger(&synth->voices[slot_idx], was_stolen);
    return syn_voice_alloc_set_amp_level(synth->allocator, slot_idx,
                                         syn_adsr_level(&synth->voices[slot_idx].amp_env));
}

syn_error_t syn_synth_note_off(syn_synth_t *synth, uint8_t channel, uint8_t note) {
    size_t released[SYN_MAX_VOICES];
    size_t count = 0u;
    size_t i;
    syn_error_t err;

    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_voice_alloc_release(synth->allocator, channel, note,
                                  released, SYN_MAX_VOICES, &count);
    if (err != SYN_OK) {
        return err;
    }
    for (i = 0u; i < count && i < SYN_MAX_VOICES; ++i) {
        syn_synth_voice_release(&synth->voices[released[i]]);
    }
    return SYN_OK;
}

void syn_synth_all_notes_off(syn_synth_t *synth) {
    size_t released[SYN_MAX_VOICES];
    size_t count = 0u;
    size_t i;
    if (synth == NULL) {
        return;
    }
    if (syn_voice_alloc_release_all(synth->allocator, released, SYN_MAX_VOICES, &count) == SYN_OK) {
        for (i = 0u; i < count && i < SYN_MAX_VOICES; ++i) {
            syn_synth_voice_release(&synth->voices[released[i]]);
        }
    }
}

syn_error_t syn_synth_set_pitch_bend(syn_synth_t *synth, uint8_t channel,
                                     double semitones) {
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    return syn_voice_alloc_set_channel_pitch_bend(synth->allocator, channel, semitones);
}

syn_error_t syn_synth_set_aftertouch(syn_synth_t *synth, uint8_t channel, double value) {
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    return syn_voice_alloc_set_channel_aftertouch(synth->allocator, channel, value);
}

syn_error_t syn_synth_set_note_aftertouch(syn_synth_t *synth, uint8_t channel,
                                          uint8_t note, double value) {
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    return syn_voice_alloc_set_note_aftertouch(synth->allocator, channel, note, value);
}

syn_error_t syn_synth_set_cc74(syn_synth_t *synth, uint8_t channel, double value) {
    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    return syn_voice_alloc_set_channel_cc74(synth->allocator, channel, value);
}

syn_error_t syn_synth_render_block(syn_synth_t *synth, double *left, double *right,
                                   size_t frames) {
    syn_error_t err;
    syn_synth_t *staged = NULL;
    double *out_l = NULL;
    double *out_r = NULL;
    size_t bytes = 0u;
    double max_cutoff;
    size_t max_voices;
    size_t frame;

    if (synth == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    err = syn_validate_block_frames(frames);
    if (err != SYN_OK) {
        return err;
    }
    if (frames == 0u) {
        return SYN_OK;
    }
    if (left == NULL || right == NULL) {
        return SYN_ERR_NULL_POINTER;
    }
    if (syn_buffers_overlap(left, right, frames)) {
        return SYN_ERR_ALIASING;
    }
    if (!syn_checked_mul_size(frames, sizeof(double), &bytes)) {
        return SYN_ERR_CHECKED_OVERFLOW;
    }

    err = syn_synth_clone(synth, &staged);
    if (err != SYN_OK) {
        return err;
    }
    out_l = (double *)calloc(frames, sizeof(double));
    out_r = (double *)calloc(frames, sizeof(double));
    if (out_l == NULL || out_r == NULL) {
        syn_secure_zero(out_l, bytes);
        syn_secure_zero(out_r, bytes);
        free(out_l);
        free(out_r);
        syn_synth_destroy(&staged);
        return SYN_ERR_ALLOC;
    }

    max_cutoff = syn_max_d(SYN_FILTER_NYQUIST_RATIO * staged->sample_rate_hz, SYN_MIN_CUTOFF_HZ);
    max_voices = staged->config.max_voices;

    for (frame = 0u; frame < frames; ++frame) {
        double mix_l = 0.0;
        double mix_r = 0.0;
        size_t slot_idx;
        double fl = 0.0;
        double fr = 0.0;

        for (slot_idx = 0u; slot_idx < max_voices; ++slot_idx) {
            syn_voice_slot_t slot = staged->allocator->slots[slot_idx];
            syn_synth_voice_t *v;
            double amp_val;
            double filt_env_val;
            double lfo_val;
            double lfo_depth_scale;
            double pitch_mod_semi;
            double f1;
            double f2;
            double duty1;
            double duty2;
            double o1_l = 0.0;
            double o1_r = 0.0;
            double o2_l = 0.0;
            double o2_r = 0.0;
            double osc_l;
            double osc_r;
            double octaves;
            double eff_cutoff;
            double flt_l = 0.0;
            double flt_r = 0.0;
            double voice_gain;

            if (!slot.active) {
                continue;
            }
            v = &staged->voices[slot_idx];
            amp_val = syn_adsr_next_sample(&v->amp_env);
            if (syn_adsr_is_idle(&v->amp_env)) {
                syn_voice_alloc_mark_idle(staged->allocator, slot_idx);
                continue;
            }
            err = syn_voice_alloc_set_amp_level(staged->allocator, slot_idx, amp_val);
            if (err != SYN_OK) {
                goto fail_cleanup;
            }

            filt_env_val = syn_adsr_next_sample(&v->filter_env);
            lfo_val = syn_lfo_next_sample(&v->lfo);
            lfo_depth_scale = 1.0 + slot.aftertouch * staged->config.aftertouch_lfo_depth;

            pitch_mod_semi = slot.pitch_bend_semitones
                + lfo_val * staged->config.lfo_pitch_depth_semitones * lfo_depth_scale;
            f1 = syn_midi_note_to_hz(slot.note, pitch_mod_semi, staged->sample_rate_hz);
            f2 = syn_midi_note_to_hz(slot.note,
                                     pitch_mod_semi + staged->config.osc2_detune_semitones,
                                     staged->sample_rate_hz);

            duty1 = syn_clamp_d(staged->config.osc1_duty_cycle + lfo_val * staged->config.lfo_pwm_depth,
                                SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);
            duty2 = syn_clamp_d(staged->config.osc2_duty_cycle + lfo_val * staged->config.lfo_pwm_depth,
                                SYN_MIN_DUTY_CYCLE, SYN_MAX_DUTY_CYCLE);

            syn_osc_render_frame_modulated(&v->osc1, f1, duty1, &o1_l, &o1_r);
            syn_osc_render_frame_modulated(&v->osc2, f2, duty2, &o2_l, &o2_r);

            osc_l = staged->config.osc1_level * o1_l + staged->config.osc2_level * o2_l;
            osc_r = staged->config.osc1_level * o1_r + staged->config.osc2_level * o2_r;

            octaves = filt_env_val * staged->config.filter_env_depth_octaves
                + slot.cc74 * staged->config.cc74_cutoff_octaves
                + slot.aftertouch * staged->config.aftertouch_cutoff_octaves
                + lfo_val * staged->config.lfo_cutoff_depth_octaves * lfo_depth_scale
                + staged->config.filter_key_track * (((double)slot.note - 60.0) / 12.0);
            if (syn_isfinite_d(octaves)) {
                double p = syn_pow2(syn_clamp_d(octaves, -16.0, 16.0));
                eff_cutoff = syn_clamp_d(staged->config.filter_cutoff_hz * p,
                                         SYN_MIN_CUTOFF_HZ, max_cutoff);
            } else {
                eff_cutoff = staged->config.filter_cutoff_hz;
            }

            if (staged->config.filter_kind == SYN_FILTER_KIND_ZDF_SVF) {
                syn_svf_set_cutoff_clamped(&v->svf_l, eff_cutoff);
                syn_svf_set_cutoff_clamped(&v->svf_r, eff_cutoff);
                err = syn_svf_process_sample(&v->svf_l, osc_l, &flt_l);
                if (err != SYN_OK) { goto fail_cleanup; }
                err = syn_svf_process_sample(&v->svf_r, osc_r, &flt_r);
                if (err != SYN_OK) { goto fail_cleanup; }
            } else {
                syn_ladder_set_cutoff_clamped(&v->ladder_l, eff_cutoff);
                syn_ladder_set_cutoff_clamped(&v->ladder_r, eff_cutoff);
                err = syn_ladder_process_sample(&v->ladder_l, osc_l, &flt_l);
                if (err != SYN_OK) { goto fail_cleanup; }
                err = syn_ladder_process_sample(&v->ladder_r, osc_r, &flt_r);
                if (err != SYN_OK) { goto fail_cleanup; }
            }

            voice_gain = amp_val * slot.velocity;
            mix_l += flt_l * voice_gain;
            mix_r += flt_r * voice_gain;
        }

        err = syn_flush_denormal(mix_l * staged->config.master_gain, &fl);
        if (err != SYN_OK) { goto fail_cleanup; }
        err = syn_flush_denormal(mix_r * staged->config.master_gain, &fr);
        if (err != SYN_OK) { goto fail_cleanup; }
        out_l[frame] = fl;
        out_r[frame] = fr;
    }

    /* Commit staged allocator and voice bank back into synth */
    {
        syn_voice_alloc_t *old_alloc = synth->allocator;
        syn_synth_voice_t *old_voices = synth->voices;
        synth->allocator = staged->allocator;
        synth->voices = staged->voices;
        staged->allocator = old_alloc;
        staged->voices = old_voices;
    }
    memcpy(left, out_l, bytes);
    memcpy(right, out_r, bytes);
    syn_secure_zero(out_l, bytes);
    syn_secure_zero(out_r, bytes);
    free(out_l);
    free(out_r);
    syn_synth_destroy(&staged);
    return SYN_OK;

fail_cleanup:
    syn_secure_zero(out_l, bytes);
    syn_secure_zero(out_r, bytes);
    free(out_l);
    free(out_r);
    syn_synth_destroy(&staged);
    return err;
}

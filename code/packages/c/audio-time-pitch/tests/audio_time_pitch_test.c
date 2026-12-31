/*
 * audio_time_pitch_test.c — Unit, Hostile-Input, Boundary, Memory-Safety & PBT
 * Suite for `c/audio-time-pitch` (`AUD02`).
 *
 * Pure ISO C17 using `iso_test.h` (zero external dependencies, zero <math.h>).
 */
#include "audio_time_pitch.h"
#include "iso_test.h"

#include <float.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Local Test Helpers (Self-Contained IEEE-754 Sine & SplitMix64)     */
/* ================================================================== */

#define TEST_PI 3.14159265358979323846264338327950288
#define TEST_TWO_PI 6.28318530717958647692528676655900577

static double t_abs(double x) {
    return x < 0.0 ? -x : x;
}

static uint64_t dbl_bits(double x) {
    uint64_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static double t_sin(double x) {
    /* Reduce x into [-pi, pi] then 11-term Taylor polynomial */
    double turns = (double)(int64_t)(x / TEST_TWO_PI);
    double r = x - turns * TEST_TWO_PI;
    double r2;
    double term;
    double sum;
    int n;
    while (r > TEST_PI) r -= TEST_TWO_PI;
    while (r < -TEST_PI) r += TEST_TWO_PI;
    r2 = r * r;
    term = r;
    sum = r;
    for (n = 1; n <= 12; ++n) {
        term *= -r2 / (double)((2 * n) * (2 * n + 1));
        sum += term;
    }
    return sum;
}

static double t_cos(double x) {
    return t_sin(x + 0.5 * TEST_PI);
}

static double t_exp_neg(double x) {
    /* Compute exp(-x) = 1 / exp(x) for x >= 0 (all positive terms, zero cancellation) */
    double term = 1.0;
    double sum = 1.0;
    int n;
    if (x <= 0.0) return 1.0;
    if (x > 60.0) return 0.0;
    for (n = 1; n <= 80; ++n) {
        term *= x / (double)n;
        sum += term;
        if (term < 1.0e-16 * sum) break;
    }
    return 1.0 / sum;
}

static double t_pow2(double x) {
    /* Rough 2^x via exp(x * ln2) for small |x| <= 2 in tests */
    double ax = x * 0.69314718055994530942;
    double term = 1.0;
    double sum = 1.0;
    int n;
    for (n = 1; n <= 24; ++n) {
        term *= ax / (double)n;
        sum += term;
    }
    return sum;
}

typedef struct {
    uint64_t state;
} splitmix64_t;

static uint64_t sm64_next(splitmix64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9E3779B97F4A7C15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
    return z ^ (z >> 31);
}

static uint64_t sm64_bounded(splitmix64_t *rng, uint64_t bound) {
    return sm64_next(rng) % bound;
}

static double sm64_unit(splitmix64_t *rng) {
    return (double)(sm64_next(rng) >> 11) / 9007199254740992.0;
}

static double *alloc_sine(double freq_hz, double sr, size_t frames, double amp) {
    double *buf = (double *)calloc(frames, sizeof(double));
    size_t i;
    if (buf == NULL) return NULL;
    for (i = 0u; i < frames; ++i) {
        buf[i] = amp * t_sin(TEST_TWO_PI * freq_hz * (double)i / sr);
    }
    return buf;
}

static int is_hygienic(double v) {
    int finite_ok = (v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX);
    int ftz_ok = (v == 0.0) || (t_abs(v) >= ATP_SUBNORMAL_THRESHOLD);
    int amp_ok = t_abs(v) <= ATP_MAX_SAMPLE_AMPLITUDE;
    int no_neg_zero = dbl_bits(v) != dbl_bits(-0.0);
    return finite_ok && ftz_ok && amp_ok && no_neg_zero;
}

static double make_from_bits(uint64_t bits) {
    double d;
    memcpy(&d, &bits, sizeof(d));
    return d;
}

static double make_pos_inf(void) {
    return make_from_bits(UINT64_C(0x7FF0000000000000));
}

static double make_neg_inf(void) {
    return make_from_bits(UINT64_C(0xFFF0000000000000));
}

static double make_nan(void) {
    return make_from_bits(UINT64_C(0x7FF8000000000000));
}

/* ================================================================== */
/* Test 1: All 11 Warrant Ops & Hostile Scalar / Domain Boundaries    */
/* ================================================================== */

static void test_warrant_and_hostile_scalars(void) {
    double non_finites[3];
    double subnormals[2];
    size_t i;
    double out_d = 0.0;
    size_t out_sz = 0u;
    int64_t out_i64 = 0;
    uint64_t out_u64 = 0u;

    non_finites[0] = make_nan();
    non_finites[1] = make_pos_inf();
    non_finites[2] = make_neg_inf();
    subnormals[0] = DBL_MIN / 2.0;
    subnormals[1] = -DBL_MIN / 4.0;

    for (i = 0u; i < 3u; ++i) {
        double bad = non_finites[i];
        ISO_CHECK_EQ_INT(atp_validate_sample_rate(bad, &out_d), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_validate_time_ratio(bad, &out_d), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(bad, &out_d), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_validate_transient_threshold(bad, &out_d), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_checked_output_frames(1024u, bad, &out_sz), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_flush_denormal(bad, &out_d), ATP_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(atp_canonicalize_input_sample(bad, &out_d), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_canonicalize_output_sample(bad, &out_d), ATP_ERR_NON_FINITE_OUTPUT);
    }

    for (i = 0u; i < 2u; ++i) {
        double sub = subnormals[i];
        ISO_CHECK_EQ_INT(atp_validate_sample_rate(sub, &out_d), ATP_ERR_SUBNORMAL_INPUT);
        ISO_CHECK_EQ_INT(atp_validate_time_ratio(sub, &out_d), ATP_ERR_SUBNORMAL_INPUT);
        ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(sub, &out_d), ATP_ERR_SUBNORMAL_INPUT);
        ISO_CHECK_EQ_INT(atp_validate_transient_threshold(sub, &out_d), ATP_ERR_SUBNORMAL_INPUT);
        ISO_CHECK_EQ_INT(atp_checked_output_frames(SIZE_MAX, sub, &out_sz), ATP_ERR_SUBNORMAL_INPUT);
    }

    /* Exact boundaries (lo-1, lo, hi, hi+1) */
    ISO_CHECK_EQ_INT(atp_validate_channels(0u, &out_sz), ATP_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(atp_validate_channels(ATP_MIN_CHANNELS, &out_sz), ATP_OK);
    ISO_CHECK_EQ_UINT(out_sz, ATP_MIN_CHANNELS);
    ISO_CHECK_EQ_INT(atp_validate_channels(ATP_MAX_CHANNELS, &out_sz), ATP_OK);
    ISO_CHECK_EQ_UINT(out_sz, ATP_MAX_CHANNELS);
    ISO_CHECK_EQ_INT(atp_validate_channels(ATP_MAX_CHANNELS + 1u, &out_sz), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_validate_sample_rate(0.0, &out_d), ATP_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(atp_validate_sample_rate(ATP_MIN_SAMPLE_RATE_HZ - 1.0, &out_d), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_validate_sample_rate(ATP_MIN_SAMPLE_RATE_HZ, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_sample_rate(ATP_MAX_SAMPLE_RATE_HZ, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_sample_rate(ATP_MAX_SAMPLE_RATE_HZ + 1.0, &out_d), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_validate_time_ratio(0.0, &out_d), ATP_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(atp_validate_time_ratio(ATP_MIN_TIME_RATIO - 1.0e-6, &out_d), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_validate_time_ratio(ATP_MIN_TIME_RATIO, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_time_ratio(ATP_MAX_TIME_RATIO, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_time_ratio(ATP_MAX_TIME_RATIO + 1.0e-6, &out_d), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(ATP_MIN_PITCH_SEMITONES - 1.0e-6, &out_d), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(ATP_MIN_PITCH_SEMITONES, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(0.0, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(ATP_MAX_PITCH_SEMITONES, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_pitch_semitones(ATP_MAX_PITCH_SEMITONES + 1.0e-6, &out_d), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_validate_frame_size(0u, &out_sz), ATP_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(atp_validate_frame_size(ATP_MIN_FRAME_SIZE - 1u, &out_sz), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_validate_frame_size(ATP_MIN_FRAME_SIZE, &out_sz), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_frame_size(ATP_MIN_FRAME_SIZE + 1u, &out_sz), ATP_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(atp_validate_frame_size(ATP_MAX_FRAME_SIZE, &out_sz), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_frame_size(ATP_MAX_FRAME_SIZE + 1u, &out_sz), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_validate_search_window(0u, &out_sz), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_search_window(ATP_MAX_SEARCH_WINDOW, &out_sz), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_search_window(ATP_MAX_SEARCH_WINDOW + 1u, &out_sz), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_validate_transient_threshold(ATP_MIN_TRANSIENT_THRESHOLD - 0.01, &out_d), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_validate_transient_threshold(ATP_MIN_TRANSIENT_THRESHOLD, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_transient_threshold(ATP_MAX_TRANSIENT_THRESHOLD, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_validate_transient_threshold(ATP_MAX_TRANSIENT_THRESHOLD + 0.01, &out_d), ATP_ERR_OUT_OF_RANGE);

    /* Amplitude bounds & FTZ */
    ISO_CHECK_EQ_INT(atp_canonicalize_input_sample(ATP_MAX_SAMPLE_AMPLITUDE, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_canonicalize_input_sample(-ATP_MAX_SAMPLE_AMPLITUDE, &out_d), ATP_OK);
    ISO_CHECK_EQ_INT(atp_canonicalize_input_sample(ATP_MAX_SAMPLE_AMPLITUDE + 1.0, &out_d), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_canonicalize_input_sample(-ATP_MAX_SAMPLE_AMPLITUDE - 1.0, &out_d), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_canonicalize_output_sample(ATP_MAX_SAMPLE_AMPLITUDE * 3.0, &out_d), ATP_OK);
    ISO_CHECK_EQ_DBL(out_d, ATP_MAX_SAMPLE_AMPLITUDE, 0.0);
    ISO_CHECK_EQ_INT(atp_canonicalize_output_sample(-ATP_MAX_SAMPLE_AMPLITUDE * 3.0, &out_d), ATP_OK);
    ISO_CHECK_EQ_DBL(out_d, -ATP_MAX_SAMPLE_AMPLITUDE, 0.0);

    ISO_CHECK_EQ_INT(atp_canonicalize_input_sample(-0.0, &out_d), ATP_OK);
    ISO_CHECK(dbl_bits(out_d) == dbl_bits(0.0));
    ISO_CHECK_EQ_INT(atp_canonicalize_output_sample(-0.0, &out_d), ATP_OK);
    ISO_CHECK(dbl_bits(out_d) == dbl_bits(0.0));
    ISO_CHECK_EQ_INT(atp_canonicalize_output_sample(ATP_SUBNORMAL_THRESHOLD * 0.5, &out_d), ATP_OK);
    ISO_CHECK(dbl_bits(out_d) == dbl_bits(0.0));

    /* All 11 Warrant examples */
    ISO_CHECK_EQ_INT(atp_warrant_validate_sample_rate(48000, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 48000);
    ISO_CHECK_EQ_INT(atp_warrant_validate_sample_rate(0, &out_i64), ATP_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(atp_warrant_validate_sample_rate(384001, &out_i64), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_warrant_validate_sample_rate(7999, &out_i64), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_warrant_validate_channels(2, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 2);
    ISO_CHECK_EQ_INT(atp_warrant_validate_channels(0, &out_i64), ATP_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(atp_warrant_validate_channels(17, &out_i64), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_warrant_validate_time_ratio_milli(2000, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 2000);
    ISO_CHECK_EQ_INT(atp_warrant_validate_time_ratio_milli(0, &out_i64), ATP_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(atp_warrant_validate_time_ratio_milli(249, &out_i64), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_warrant_validate_time_ratio_milli(4001, &out_i64), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_warrant_validate_pitch_milli(12000, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 12000);
    ISO_CHECK_EQ_INT(atp_warrant_validate_pitch_milli(-24000, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == -24000);
    ISO_CHECK_EQ_INT(atp_warrant_validate_pitch_milli(24001, &out_i64), ATP_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(atp_warrant_validate_frame_size(1024, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 1024);
    ISO_CHECK_EQ_INT(atp_warrant_validate_frame_size(0, &out_i64), ATP_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(atp_warrant_validate_frame_size(8193, &out_i64), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_warrant_validate_search_window(256, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 256);
    ISO_CHECK_EQ_INT(atp_warrant_validate_search_window(1025, &out_i64), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_warrant_validate_input_frames(1048576, &out_i64), ATP_OK);
    ISO_CHECK(out_i64 == 1048576);
    ISO_CHECK_EQ_INT(atp_warrant_validate_input_frames(1048577, &out_i64), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(atp_warrant_checked_output_frames(48000u, 2000u, &out_u64), ATP_OK);
    ISO_CHECK(out_u64 == 96000u);
    ISO_CHECK_EQ_INT(atp_warrant_checked_output_frames(48000u, 0u, &out_u64), ATP_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(atp_warrant_checked_output_frames(1048576u, 4001u, &out_u64), ATP_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(atp_warrant_checked_output_frames(ATP_MAX_INPUT_FRAMES, 4000u, &out_u64), ATP_OK);
    ISO_CHECK(out_u64 == ATP_MAX_OUTPUT_FRAMES);

    ISO_CHECK_EQ_INT(atp_warrant_charge_work_budget(1000u, 250u, &out_u64), ATP_OK);
    ISO_CHECK(out_u64 == 750u);
    ISO_CHECK_EQ_INT(atp_warrant_charge_work_budget(100u, 101u, &out_u64), ATP_ERR_LIMIT_EXCEEDED);

    ISO_CHECK(atp_warrant_clamp_sample_micro(2000000) == 1000000);
    ISO_CHECK(atp_warrant_clamp_sample_micro(-2000000) == -1000000);
    ISO_CHECK(atp_warrant_flush_subnormal_abs(5u, 10u) == 0u);
    ISO_CHECK(atp_warrant_flush_subnormal_abs(0u, 10u) == 0u);

    ISO_CHECK_EQ_INT(atp_checked_interleaved_len(SIZE_MAX, 2u, &out_sz), ATP_ERR_CHECKED_OVERFLOW);
}

/* ================================================================== */
/* Test 2: Self-Contained Radix-2 Iterative FFT/IFFT & Aliasing       */
/* ================================================================== */

static void test_fft_roundtrip_and_aliasing(void) {
    enum { N = 256 };
    double *in_re = (double *)calloc(N, sizeof(double));
    double *in_im = (double *)calloc(N, sizeof(double));
    double *spec_re = (double *)calloc(N, sizeof(double));
    double *spec_im = (double *)calloc(N, sizeof(double));
    double *rec_re = (double *)calloc(N, sizeof(double));
    double *rec_im = (double *)calloc(N, sizeof(double));
    atp_work_budget_t budget;
    size_t i;
    double energy_in = 0.0;
    double energy_spec = 0.0;

    ISO_CHECK(in_re != NULL && spec_re != NULL && rec_re != NULL);
    for (i = 0u; i < N; ++i) {
        in_re[i] = 0.7 * t_sin(TEST_TWO_PI * 7.0 * (double)i / (double)N) +
                   0.3 * t_cos(TEST_TWO_PI * 23.0 * (double)i / (double)N);
        in_im[i] = 0.0;
        energy_in += in_re[i] * in_re[i];
    }

    atp_work_budget_default(&budget);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, in_re, in_im, spec_re, spec_im, &budget), ATP_OK);

    for (i = 0u; i < N; ++i) {
        energy_spec += spec_re[i] * spec_re[i] + spec_im[i] * spec_im[i];
    }
    /* Parseval theorem: sum |X[k]|^2 == N * sum |x[n]|^2 */
    ISO_CHECK_EQ_DBL(energy_spec, (double)N * energy_in, 1.0e-8);

    ISO_CHECK_EQ_INT(atp_fft_inverse(N, spec_re, spec_im, rec_re, rec_im, &budget), ATP_OK);
    for (i = 0u; i < N; ++i) {
        ISO_CHECK_EQ_DBL(rec_re[i], in_re[i], 1.0e-11);
        ISO_CHECK_EQ_DBL(rec_im[i], 0.0, 1.0e-11);
    }

    /* Aliasing rejection & NULL rejection */
    ISO_CHECK_EQ_INT(atp_fft_forward(N, in_re, in_im, in_re, in_re, &budget), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, NULL, in_im, spec_re, spec_im, &budget), ATP_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(atp_fft_forward(100u, in_re, in_im, spec_re, spec_im, &budget), ATP_ERR_INVALID_PARAMETER);

    free(in_re);
    free(in_im);
    free(spec_re);
    free(spec_im);
    free(rec_re);
    free(rec_im);
}

/* ================================================================== */
/* Test 3: WSOLA Stretch, Budget Exhaustion, Rollback & Streaming     */
/* ================================================================== */

static void test_wsola_and_hostile_rollback(void) {
    double sr = 48000.0;
    size_t frames = 24000u;
    double *input = alloc_sine(440.0, sr, frames, 0.5);
    atp_config_t cfg = atp_config_default();
    atp_buffer_t out = {NULL, 0u, 0u, 0u};
    double measured = 0.0;

    ISO_CHECK(input != NULL);
    cfg.mode = ATP_MODE_WSOLA;
    cfg.sample_rate_hz = sr;
    cfg.channels = 1u;
    cfg.time_ratio = 2.0;
    cfg.frame_size = 1024u;
    cfg.search_window = 256u;

    ISO_CHECK_EQ_INT(atp_processor_render_offline(&cfg, input, frames, &out), ATP_OK);
    ISO_CHECK_EQ_UINT(out.frames, 2u * frames);
    ISO_CHECK_EQ_INT(
        atp_measure_peak_frequency_hz(out.samples + 2048u, out.frames - 4096u, sr, 4096u, &measured),
        ATP_OK);
    ISO_CHECK(t_abs(measured - 440.0) <= 5.0);
    atp_buffer_free(&out);
    atp_buffer_free(&out); /* idempotent double free */
    free(input);

    /* Work-budget exhaustion check (4 ch, frame_size=4096, search=1024, ratio=4.0, 16384 frames) */
    {
        size_t heavy_len = 16384u * 4u;
        double *heavy_in = (double *)calloc(heavy_len, sizeof(double));
        atp_config_t hcfg = atp_config_default();
        size_t i;
        ISO_CHECK(heavy_in != NULL);
        for (i = 0u; i < heavy_len; ++i) heavy_in[i] = 0.1;
        hcfg.mode = ATP_MODE_WSOLA;
        hcfg.channels = 4u;
        hcfg.time_ratio = 4.0;
        hcfg.frame_size = 4096u;
        hcfg.search_window = ATP_MAX_SEARCH_WINDOW;
        ISO_CHECK_EQ_INT(atp_processor_render_offline(&hcfg, heavy_in, heavy_len, &out), ATP_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(out.samples == NULL);
        free(heavy_in);
    }

    /* Atomic rollback + destroy idempotency */
    {
        atp_wsola_config_t wcfg = atp_wsola_config_default();
        atp_wsola_t *w1 = NULL;
        atp_wsola_t *w2 = NULL;
        double *warm = (double *)calloc(1200u * 2u, sizeof(double));
        double *poison = (double *)calloc(512u * 2u, sizeof(double));
        double *tail = (double *)calloc(800u * 2u, sizeof(double));
        atp_buffer_t b1 = {NULL, 0u, 0u, 0u};
        atp_buffer_t b2 = {NULL, 0u, 0u, 0u};
        atp_buffer_t f1 = {NULL, 0u, 0u, 0u};
        atp_buffer_t f2 = {NULL, 0u, 0u, 0u};
        size_t i;

        wcfg.channels = 2u;
        wcfg.time_ratio = 1.5;
        wcfg.frame_size = 512u;
        wcfg.search_window = 128u;
        ISO_CHECK_EQ_INT(atp_wsola_create(&wcfg, &w1), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_create(&wcfg, &w2), ATP_OK);

        for (i = 0u; i < 1200u * 2u; ++i) warm[i] = t_sin(0.01 * (double)i);
        for (i = 0u; i < 512u * 2u; ++i) poison[i] = 0.1;
        poison[900] = make_nan();
        for (i = 0u; i < 800u * 2u; ++i) tail[i] = t_cos(0.02 * (double)i);

        ISO_CHECK_EQ_INT(atp_wsola_process(w1, warm, 1200u * 2u, &b1), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_process(w2, warm, 1200u * 2u, &b2), ATP_OK);
        atp_buffer_free(&b1);
        atp_buffer_free(&b2);

        ISO_CHECK_EQ_INT(atp_wsola_process(w1, tail, 3u, &b1), ATP_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(atp_wsola_process(w1, poison, 512u * 2u, &b1), ATP_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(atp_wsola_set_time_ratio(w1, 10.0), ATP_ERR_OUT_OF_RANGE);
        ISO_CHECK(atp_wsola_total_in_frames(w1) == atp_wsola_total_in_frames(w2));
        ISO_CHECK(atp_wsola_total_out_frames(w1) == atp_wsola_total_out_frames(w2));

        ISO_CHECK_EQ_INT(atp_wsola_process(w1, tail, 800u * 2u, &b1), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_process(w2, tail, 800u * 2u, &b2), ATP_OK);
        ISO_CHECK_EQ_UINT(b1.len, b2.len);
        ISO_CHECK_MEM_EQ(b1.samples, b2.samples, b1.len * sizeof(double));
        atp_buffer_free(&b1);
        atp_buffer_free(&b2);

        ISO_CHECK_EQ_INT(atp_wsola_flush(w1, &f1), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_flush(w2, &f2), ATP_OK);
        ISO_CHECK_EQ_UINT(f1.len, f2.len);
        ISO_CHECK_MEM_EQ(f1.samples, f2.samples, f1.len * sizeof(double));
        atp_buffer_free(&f1);
        atp_buffer_free(&f2);

        atp_wsola_destroy(&w1);
        ISO_CHECK(w1 == NULL);
        atp_wsola_destroy(&w1); /* idempotent double destroy */
        atp_wsola_destroy(NULL);
        atp_wsola_destroy(&w2);
        free(warm);
        free(poison);
        free(tail);
    }

    /* Mid-stream ratio switching continuity */
    {
        atp_wsola_config_t wcfg = atp_wsola_config_default();
        atp_wsola_t *w = NULL;
        double *buf1 = (double *)calloc(2000u, sizeof(double));
        double *buf2 = (double *)calloc(600u, sizeof(double));
        atp_buffer_t o1 = {NULL, 0u, 0u, 0u};
        atp_buffer_t o2 = {NULL, 0u, 0u, 0u};
        atp_buffer_t o3 = {NULL, 0u, 0u, 0u};
        size_t i;

        for (i = 0u; i < 2000u; ++i) buf1[i] = 0.3;
        for (i = 0u; i < 600u; ++i) buf2[i] = 0.3;
        wcfg.time_ratio = 4.0;
        wcfg.frame_size = 2048u;
        wcfg.search_window = 256u;
        ISO_CHECK_EQ_INT(atp_wsola_create(&wcfg, &w), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_process(w, buf1, 2000u, &o1), ATP_OK);
        ISO_CHECK_EQ_UINT(o1.len, 0u);
        ISO_CHECK_EQ_INT(atp_wsola_set_time_ratio(w, 0.25), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_process(w, buf2, 600u, &o2), ATP_OK);
        ISO_CHECK_EQ_INT(atp_wsola_flush(w, &o3), ATP_OK);
        ISO_CHECK_EQ_UINT(o2.len, 1024u);
        ISO_CHECK_EQ_UINT(o3.len, 0u);

        atp_buffer_free(&o1);
        atp_buffer_free(&o2);
        atp_buffer_free(&o3);
        atp_wsola_destroy(&w);
        free(buf1);
        free(buf2);
    }
}

/* ================================================================== */
/* Test 4: Phase Vocoder, Formant Preservation & Blackman Prefix      */
/* ================================================================== */

static void test_phase_vocoder_and_formants(void) {
    double sr = 48000.0;
    size_t frames = 24000u;
    double *tone = alloc_sine(440.0, sr, frames, 0.5);
    atp_config_t cfg = atp_config_default();
    atp_buffer_t out = {NULL, 0u, 0u, 0u};
    double measured = 0.0;

    ISO_CHECK(tone != NULL);
    cfg.mode = ATP_MODE_PHASE_VOCODER;
    cfg.sample_rate_hz = sr;
    cfg.channels = 1u;
    cfg.time_ratio = 1.0;
    cfg.pitch_semitones = 12.0;
    cfg.frame_size = 2048u;

    ISO_CHECK_EQ_INT(atp_processor_render_offline(&cfg, tone, frames, &out), ATP_OK);
    ISO_CHECK_EQ_UINT(out.frames, frames);
    ISO_CHECK_EQ_INT(
        atp_measure_peak_frequency_hz(out.samples + 4096u, out.frames - 8192u, sr, 4096u, &measured),
        ATP_OK);
    ISO_CHECK(t_abs(measured - 880.0) <= 8.0);
    atp_buffer_free(&out);
    free(tone);

    /* Blackman silent prefix check */
    {
        size_t n = 16384u;
        double *sig = (double *)calloc(n, sizeof(double));
        atp_vocoder_config_t vc = atp_vocoder_config_default();
        size_t i;
        ISO_CHECK(sig != NULL);
        for (i = 1024u; i < n; ++i) {
            sig[i] = 0.8 * t_sin(TEST_TWO_PI * 440.0 * (double)i / sr);
        }
        vc.frame_size = 8192u;
        vc.window = ATP_WINDOW_BLACKMAN;
        ISO_CHECK_EQ_INT(atp_vocoder_render_offline(&vc, sig, n, &out), ATP_OK);
        ISO_CHECK_EQ_UINT(out.frames, n);
        for (i = 0u; i < 512u; ++i) {
            ISO_CHECK(t_abs(out.samples[i]) < 1.0e-4);
        }
        atp_buffer_free(&out);
        free(sig);
    }

    /* Formant preservation mode check:
     * Build harmonic series at F0=200 Hz (harmonics at 200, 400, 600, 800, 1000, 1200 Hz)
     * with a strong formant resonance centered at 800 Hz.
     * Shift pitch by +12 semitones (F0 -> 400 Hz, harmonics at 400, 800, 1200, 1600, 2000 Hz).
     * Without formant preservation, peak moves to ~1600 Hz (2 * 800 Hz).
     * With formant preservation, the 800 Hz formant boosts the 800 Hz harmonic above 1600 Hz!
     */
    {
        size_t n = 24000u;
        double *vowel = (double *)calloc(n, sizeof(double));
        atp_vocoder_config_t vc_no = atp_vocoder_config_default();
        atp_vocoder_config_t vc_yes = atp_vocoder_config_default();
        atp_buffer_t out_no = {NULL, 0u, 0u, 0u};
        atp_buffer_t out_yes = {NULL, 0u, 0u, 0u};
        double peak_no = 0.0;
        double peak_yes = 0.0;
        size_t i;
        int h;

        ISO_CHECK(vowel != NULL);
        for (i = 0u; i < n; ++i) {
            double s = 0.0;
            for (h = 1; h <= 8; ++h) {
                double f = 200.0 * (double)h;
                double d = (f - 800.0) / 140.0;
                double env = t_exp_neg(0.5 * d * d);
                s += 0.25 * env * t_sin(TEST_TWO_PI * f * (double)i / sr);
            }
            vowel[i] = s;
        }

        vc_no.pitch_semitones = 12.0;
        vc_no.frame_size = 2048u;
        vc_no.preserve_formants = false;
        ISO_CHECK_EQ_INT(atp_vocoder_render_offline(&vc_no, vowel, n, &out_no), ATP_OK);
        ISO_CHECK_EQ_INT(
            atp_measure_peak_frequency_hz(out_no.samples + 3072u, out_no.frames - 6144u, sr, 4096u, &peak_no),
            ATP_OK);

        vc_yes = vc_no;
        vc_yes.preserve_formants = true;
        vc_yes.formant_lifter_order = 0u; /* automatic ~2.5 ms quefrency lifter */
        ISO_CHECK_EQ_INT(atp_vocoder_render_offline(&vc_yes, vowel, n, &out_yes), ATP_OK);
        ISO_CHECK_EQ_INT(
            atp_measure_peak_frequency_hz(out_yes.samples + 3072u, out_yes.frames - 6144u, sr, 4096u, &peak_yes),
            ATP_OK);

        ISO_CHECK(t_abs(peak_no - 1600.0) <= 30.0);
        ISO_CHECK(t_abs(peak_yes - 800.0) <= 30.0);

        atp_buffer_free(&out_no);
        atp_buffer_free(&out_yes);
        free(vowel);
    }

    /* Transient detection preserves impulse energy */
    {
        size_t n = 8192u;
        double *imp = (double *)calloc(n, sizeof(double));
        atp_vocoder_config_t vc = atp_vocoder_config_default();
        double peak = 0.0;
        size_t i;
        ISO_CHECK(imp != NULL);
        for (i = 4096u; i < 4160u; ++i) {
            imp[i] = 0.9 * t_exp_neg((double)(i - 4096u) / 16.0);
        }
        vc.time_ratio = 1.5;
        vc.frame_size = 512u;
        vc.phase_locking = true;
        vc.transient_reset = true;
        vc.transient_threshold = 2.0;
        ISO_CHECK_EQ_INT(atp_vocoder_render_offline(&vc, imp, n, &out), ATP_OK);
        ISO_CHECK_EQ_UINT(out.frames, 12288u);
        for (i = 0u; i < out.len; ++i) {
            if (t_abs(out.samples[i]) > peak) peak = t_abs(out.samples[i]);
        }
        ISO_CHECK(peak > 0.25);
        atp_buffer_free(&out);
        free(imp);
    }

    /* Mid-stream pitch != 0 -> pitch == 0 lookbehind safety & long multichunk flush */
    {
        atp_vocoder_config_t vc = atp_vocoder_config_default();
        atp_vocoder_t *pv = NULL;
        double *ramp1 = (double *)calloc(2000u, sizeof(double));
        double *ramp2 = (double *)calloc(2000u, sizeof(double));
        atp_buffer_t p1 = {NULL, 0u, 0u, 0u};
        atp_buffer_t p2 = {NULL, 0u, 0u, 0u};
        atp_buffer_t p3 = {NULL, 0u, 0u, 0u};
        size_t i;
        for (i = 0u; i < 2000u; ++i) {
            ramp1[i] = (double)i * 1.0e-4;
            ramp2[i] = (double)(i + 2000u) * 1.0e-4;
        }
        vc.pitch_semitones = 0.001;
        vc.frame_size = 512u;
        ISO_CHECK_EQ_INT(atp_vocoder_create(&vc, &pv), ATP_OK);
        ISO_CHECK_EQ_INT(atp_vocoder_process(pv, ramp1, 2000u, &p1), ATP_OK);
        ISO_CHECK_EQ_INT(atp_vocoder_set_pitch_semitones(pv, 0.0), ATP_OK);
        ISO_CHECK_EQ_INT(atp_vocoder_process(pv, ramp2, 2000u, &p2), ATP_OK);
        ISO_CHECK_EQ_INT(atp_vocoder_flush(pv, &p3), ATP_OK);
        ISO_CHECK(p1.len > 0u && p2.len > 0u);
        ISO_CHECK(p2.samples[0] > p1.samples[p1.len - 1u]);
        ISO_CHECK_EQ_UINT(p1.frames + p2.frames + p3.frames, 4000u);
        atp_buffer_free(&p1);
        atp_buffer_free(&p2);
        atp_buffer_free(&p3);
        atp_vocoder_destroy(&pv);
        free(ramp1);
        free(ramp2);
    }

    /* 16-channel streaming WSOLA + projected output cap check */
    {
        size_t ch = ATP_MAX_CHANNELS;
        size_t n_frames = 2048u;
        double *multi = (double *)calloc(n_frames * ch, sizeof(double));
        atp_wsola_config_t wcfg = atp_wsola_config_default();
        atp_wsola_t *w = NULL;
        size_t total_out = 0u;
        size_t idx = 0u;
        size_t f;
        size_t c;
        for (f = 0u; f < n_frames; ++f) {
            for (c = 0u; c < ch; ++c) {
                multi[f * ch + c] = 0.25 * t_sin(TEST_TWO_PI * (220.0 + 20.0 * (double)c) * (double)f / sr);
            }
        }
        wcfg.channels = ch;
        wcfg.time_ratio = 1.5;
        wcfg.frame_size = 512u;
        wcfg.search_window = 128u;
        ISO_CHECK_EQ_INT(atp_wsola_create(&wcfg, &w), ATP_OK);
        while (idx < n_frames) {
            size_t chunk = 500u;
            atp_buffer_t part = {NULL, 0u, 0u, 0u};
            if (idx + chunk > n_frames) chunk = n_frames - idx;
            ISO_CHECK_EQ_INT(atp_wsola_process(w, multi + idx * ch, chunk * ch, &part), ATP_OK);
            for (f = 0u; f < part.len; ++f) ISO_CHECK(is_hygienic(part.samples[f]));
            total_out += part.frames;
            atp_buffer_free(&part);
            idx += chunk;
        }
        {
            atp_buffer_t tail = {NULL, 0u, 0u, 0u};
            ISO_CHECK_EQ_INT(atp_wsola_flush(w, &tail), ATP_OK);
            for (f = 0u; f < tail.len; ++f) ISO_CHECK(is_hygienic(tail.samples[f]));
            total_out += tail.frames;
            atp_buffer_free(&tail);
        }
        ISO_CHECK_EQ_UINT(total_out, 3072u);
        atp_wsola_destroy(&w);
        free(multi);
    }
}

/* ================================================================== */
/* Test 5: WAV Export, Varispeed Resampling, Beat-Sync & Tempo Ramp   */
/* ================================================================== */

static void test_wav_varispeed_and_warp(void) {
    double sr = 48000.0;

    /* 1. Canonical 16-bit PCM RIFF/WAVE export + pre-validation */
    {
        double *sine = alloc_sine(440.0, sr, 4800u, 0.4);
        atp_config_t cfg = atp_config_default();
        atp_wav_bytes_t wav = {NULL, 0u};
        cfg.time_ratio = 1.25;
        cfg.frame_size = 512u;
        cfg.search_window = 128u;
        ISO_CHECK_EQ_INT(atp_processor_render_offline_wav(&cfg, sine, 4800u, &wav), ATP_OK);
        ISO_CHECK(wav.len == 44u + 6000u * 2u);
        ISO_CHECK_MEM_EQ(wav.data, "RIFF", 4u);
        ISO_CHECK_MEM_EQ(wav.data + 8, "WAVE", 4u);
        ISO_CHECK_MEM_EQ(wav.data + 12, "fmt ", 4u);
        ISO_CHECK_MEM_EQ(wav.data + 36, "data", 4u);
        atp_wav_bytes_free(&wav);
        atp_wav_bytes_free(&wav); /* idempotent */

        /* Empty rejected upfront */
        ISO_CHECK_EQ_INT(atp_processor_render_offline_wav(&cfg, sine, 0u, &wav), ATP_ERR_PCM_EXPORT_ERROR);
        free(sine);
    }

    /* 2. Varispeed resampling: 2.0x speed -> half frames & 880 Hz; 0.5x -> double frames & 220 Hz */
    {
        size_t frames = 24000u;
        double *sine = alloc_sine(440.0, sr, frames, 0.5);
        atp_varispeed_config_t vs_cfg = atp_varispeed_config_default();
        atp_buffer_t out_fast = {NULL, 0u, 0u, 0u};
        atp_buffer_t out_slow = {NULL, 0u, 0u, 0u};
        double freq = 0.0;

        vs_cfg.speed_ratio = 2.0;
        ISO_CHECK_EQ_INT(atp_varispeed_render_offline(&vs_cfg, sine, frames, &out_fast), ATP_OK);
        ISO_CHECK_EQ_UINT(out_fast.frames, frames / 2u);
        ISO_CHECK_EQ_INT(
            atp_measure_peak_frequency_hz(out_fast.samples + 1024u, out_fast.frames - 2048u, sr, 4096u, &freq),
            ATP_OK);
        ISO_CHECK(t_abs(freq - 880.0) <= 6.0);

        vs_cfg.speed_ratio = 0.5;
        ISO_CHECK_EQ_INT(atp_varispeed_render_offline(&vs_cfg, sine, frames, &out_slow), ATP_OK);
        ISO_CHECK_EQ_UINT(out_slow.frames, frames * 2u);
        ISO_CHECK_EQ_INT(
            atp_measure_peak_frequency_hz(out_slow.samples + 2048u, out_slow.frames - 4096u, sr, 4096u, &freq),
            ATP_OK);
        ISO_CHECK(t_abs(freq - 220.0) <= 6.0);

        /* Streaming varispeed check */
        {
            atp_varispeed_t *vs = NULL;
            atp_buffer_t p1 = {NULL, 0u, 0u, 0u};
            atp_buffer_t p2 = {NULL, 0u, 0u, 0u};
            atp_buffer_t fl = {NULL, 0u, 0u, 0u};
            vs_cfg.speed_ratio = 1.5;
            ISO_CHECK_EQ_INT(atp_varispeed_create(&vs_cfg, &vs), ATP_OK);
            ISO_CHECK_EQ_INT(atp_varispeed_process(vs, sine, 10000u, &p1), ATP_OK);
            ISO_CHECK_EQ_INT(atp_varispeed_process(vs, sine + 10000u, frames - 10000u, &p2), ATP_OK);
            ISO_CHECK_EQ_INT(atp_varispeed_flush(vs, &fl), ATP_OK);
            ISO_CHECK_EQ_UINT(p1.frames + p2.frames + fl.frames, 16000u);
            atp_buffer_free(&p1);
            atp_buffer_free(&p2);
            atp_buffer_free(&fl);
            atp_varispeed_destroy(&vs);
            ISO_CHECK(vs == NULL);
        }

        atp_buffer_free(&out_fast);
        atp_buffer_free(&out_slow);
        free(sine);
    }

    /* 3. Beat-Sync Warp & Tempo Ramp (WSOLA + PhaseVocoder) */
    {
        size_t frames = 24000u;
        double *sine = alloc_sine(440.0, sr, frames, 0.5);
        atp_warp_anchor_t anchors[4];
        atp_config_t cfg = atp_config_default();
        atp_tempo_ramp_config_t rcfg = atp_tempo_ramp_config_default();
        atp_buffer_t out_wsola = {NULL, 0u, 0u, 0u};
        atp_buffer_t out_pv = {NULL, 0u, 0u, 0u};
        atp_buffer_t out_ramp = {NULL, 0u, 0u, 0u};
        double freq = 0.0;

        anchors[0].input_frame = 0.0;     anchors[0].output_frame = 0.0;
        anchors[1].input_frame = 8000.0;  anchors[1].output_frame = 4000.0;   /* 0.5x */
        anchors[2].input_frame = 16000.0; anchors[2].output_frame = 20000.0;  /* 2.0x */
        anchors[3].input_frame = 24000.0; anchors[3].output_frame = 28000.0;  /* 1.0x */

        cfg.mode = ATP_MODE_WSOLA;
        cfg.frame_size = 512u;
        cfg.search_window = 128u;
        ISO_CHECK_EQ_INT(atp_render_beat_sync(&cfg, sine, frames, anchors, 4u, &out_wsola), ATP_OK);
        ISO_CHECK_EQ_UINT(out_wsola.frames, 28000u);
        ISO_CHECK_EQ_INT(
            atp_measure_peak_frequency_hz(out_wsola.samples + 4096u, out_wsola.frames - 8192u, sr, 4096u, &freq),
            ATP_OK);
        ISO_CHECK(t_abs(freq - 440.0) <= 8.0);

        cfg.mode = ATP_MODE_PHASE_VOCODER;
        cfg.frame_size = 1024u;
        ISO_CHECK_EQ_INT(atp_render_beat_sync(&cfg, sine, frames, anchors, 4u, &out_pv), ATP_OK);
        ISO_CHECK_EQ_UINT(out_pv.frames, 28000u);
        ISO_CHECK_EQ_INT(
            atp_measure_peak_frequency_hz(out_pv.samples + 4096u, out_pv.frames - 8192u, sr, 4096u, &freq),
            ATP_OK);
        ISO_CHECK(t_abs(freq - 440.0) <= 8.0);

        /* Tempo ramp 0.5x -> 1.5x over 24000 frames => average ratio 1.0 => 24000 frames */
        rcfg.mode = ATP_MODE_WSOLA;
        rcfg.start_time_ratio = 0.5;
        rcfg.end_time_ratio = 1.5;
        rcfg.frame_size = 512u;
        rcfg.search_window = 128u;
        ISO_CHECK_EQ_INT(atp_render_tempo_ramp(&rcfg, sine, frames, &out_ramp), ATP_OK);
        ISO_CHECK_EQ_UINT(out_ramp.frames, 24000u);

        /* BPM ramp builder + hostile anchor rejection */
        {
            atp_warp_anchor_t bpm_anchors[65];
            size_t count = 0u;
            ISO_CHECK_EQ_INT(
                atp_build_bpm_ramp_anchors(frames, 120.0, 120.0, 60.0, bpm_anchors, 65u, &count),
                ATP_OK);
            ISO_CHECK(count == 65u);
            anchors[2].output_frame = 2000.0; /* non-monotonic! */
            ISO_CHECK_EQ_INT(
                atp_render_beat_sync(&cfg, sine, frames, anchors, 4u, &out_pv),
                ATP_ERR_INVALID_PARAMETER);
        }

        atp_buffer_free(&out_wsola);
        atp_buffer_free(&out_pv);
        atp_buffer_free(&out_ramp);
        free(sine);
    }
}

/* ================================================================== */
/* Test 6: Deterministic SplitMix64 PBT                               */
/* ================================================================== */

static void test_pbt_warrant_and_streaming(void) {
    splitmix64_t rng;
    int iter;
    static const size_t frame_sizes[4] = {128u, 256u, 512u, 1024u};

    rng.state = UINT64_C(0xA0D2000100020003);

    for (iter = 0; iter < 2000; ++iter) {
        uint64_t frames;
        uint64_t ratio_milli;
        uint64_t actual = 0u;
        atp_error_t err;

        switch (sm64_bounded(&rng, 6u)) {
            case 0u: frames = 0u; break;
            case 1u: frames = ATP_MAX_INPUT_FRAMES; break;
            case 2u: frames = (uint64_t)ATP_MAX_INPUT_FRAMES + 1u; break;
            case 3u: frames = UINT64_MAX; break;
            default: frames = sm64_bounded(&rng, (uint64_t)ATP_MAX_INPUT_FRAMES + 500u); break;
        }
        switch (sm64_bounded(&rng, 6u)) {
            case 0u: ratio_milli = 0u; break;
            case 1u: ratio_milli = 249u; break;
            case 2u: ratio_milli = 250u; break;
            case 3u: ratio_milli = 4000u; break;
            case 4u: ratio_milli = 4001u; break;
            default: ratio_milli = 250u + sm64_bounded(&rng, 3751u); break;
        }
        err = atp_warrant_checked_output_frames(frames, ratio_milli, &actual);
        if (ratio_milli == 0u) {
            ISO_CHECK_EQ_INT(err, ATP_ERR_ZERO_DIVISION);
        } else if (ratio_milli < 250u || ratio_milli > 4000u) {
            ISO_CHECK_EQ_INT(err, ATP_ERR_OUT_OF_RANGE);
        } else if (frames > (uint64_t)ATP_MAX_INPUT_FRAMES) {
            ISO_CHECK_EQ_INT(err, ATP_ERR_LIMIT_EXCEEDED);
        } else {
            uint64_t expected = (frames * ratio_milli + 999u) / 1000u;
            ISO_CHECK_EQ_INT(err, ATP_OK);
            ISO_CHECK(actual == expected);
        }

        /* WorkBudget oracle */
        {
            uint64_t rem = sm64_bounded(&rng, ATP_MAX_WORK_BUDGET + 1u);
            uint64_t cost = sm64_bounded(&rng, ATP_MAX_WORK_BUDGET + 1u);
            uint64_t out_rem = 0u;
            atp_error_t berr = atp_warrant_charge_work_budget(rem, cost, &out_rem);
            if (cost > rem) {
                ISO_CHECK_EQ_INT(berr, ATP_ERR_LIMIT_EXCEEDED);
            } else {
                ISO_CHECK_EQ_INT(berr, ATP_OK);
                ISO_CHECK(out_rem == (rem - cost));
            }
        }

        /* Output sample clamp & FTZ hygiene */
        {
            double amp = -2.0e6 + sm64_unit(&rng) * 4.0e6;
            double clamped = 0.0;
            ISO_CHECK_EQ_INT(atp_canonicalize_output_sample(amp, &clamped), ATP_OK);
            ISO_CHECK(is_hygienic(clamped));
        }
    }

    /* Streaming vs offline WSOLA PBT (15 iterations) */
    for (iter = 0; iter < 15; ++iter) {
        double sr = 24000.0 + sm64_unit(&rng) * 24000.0;
        size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
        double time_ratio = 0.25 + sm64_unit(&rng) * 3.75;
        size_t fs = frame_sizes[sm64_bounded(&rng, 4u)];
        size_t sw = (size_t)sm64_bounded(&rng, 257u);
        size_t in_frames = 512u + (size_t)sm64_bounded(&rng, 1500u);
        double *input = (double *)calloc(in_frames * ch, sizeof(double));
        double freq = 220.0 + sm64_unit(&rng) * 440.0;
        atp_wsola_config_t wcfg;
        atp_buffer_t offline = {NULL, 0u, 0u, 0u};
        atp_wsola_t *streamer = NULL;
        double *streamed = NULL;
        size_t streamed_len = 0u;
        size_t idx = 0u;
        size_t f;
        size_t c;

        for (f = 0u; f < in_frames; ++f) {
            for (c = 0u; c < ch; ++c) {
                double ph = TEST_TWO_PI * freq * (double)f / sr + (double)c * 0.2;
                input[f * ch + c] = 0.5 * t_sin(ph);
            }
        }
        wcfg.sample_rate_hz = sr;
        wcfg.channels = ch;
        wcfg.time_ratio = time_ratio;
        wcfg.frame_size = fs;
        wcfg.search_window = sw;

        ISO_CHECK_EQ_INT(atp_wsola_render_offline(&wcfg, input, in_frames * ch, &offline), ATP_OK);
        streamed = (double *)calloc(offline.len + 1u, sizeof(double));
        ISO_CHECK_EQ_INT(atp_wsola_create(&wcfg, &streamer), ATP_OK);
        while (idx < in_frames) {
            size_t chunk = 1u + (size_t)sm64_bounded(&rng, 400u);
            atp_buffer_t part = {NULL, 0u, 0u, 0u};
            if (idx + chunk > in_frames) chunk = in_frames - idx;
            ISO_CHECK_EQ_INT(atp_wsola_process(streamer, input + idx * ch, chunk * ch, &part), ATP_OK);
            if (part.len > 0u) {
                memcpy(streamed + streamed_len, part.samples, part.len * sizeof(double));
                streamed_len += part.len;
            }
            atp_buffer_free(&part);
            idx += chunk;
        }
        {
            atp_buffer_t tail = {NULL, 0u, 0u, 0u};
            ISO_CHECK_EQ_INT(atp_wsola_flush(streamer, &tail), ATP_OK);
            if (tail.len > 0u) {
                memcpy(streamed + streamed_len, tail.samples, tail.len * sizeof(double));
                streamed_len += tail.len;
            }
            atp_buffer_free(&tail);
        }
        ISO_CHECK_EQ_UINT(streamed_len, offline.len);
        for (f = 0u; f < offline.len; ++f) {
            ISO_CHECK(is_hygienic(offline.samples[f]));
            ISO_CHECK(t_abs(offline.samples[f] - streamed[f]) <= 1.0e-11);
        }
        atp_wsola_destroy(&streamer);
        atp_buffer_free(&offline);
        free(streamed);
        free(input);
    }

    /* Phase Vocoder pitch accuracy across [-12, -5, 0, 7, 12] */
    {
        static const double semis[5] = {-12.0, -5.0, 0.0, 7.0, 12.0};
        double sr = 48000.0;
        size_t in_frames = 24000u;
        double *tone = alloc_sine(440.0, sr, in_frames, 0.5);
        int s_idx;
        for (s_idx = 0; s_idx < 5; ++s_idx) {
            atp_vocoder_config_t vc = atp_vocoder_config_default();
            atp_buffer_t out = {NULL, 0u, 0u, 0u};
            double expected = 440.0 * t_pow2(semis[s_idx] / 12.0);
            double measured = 0.0;
            vc.pitch_semitones = semis[s_idx];
            vc.frame_size = 2048u;
            ISO_CHECK_EQ_INT(atp_vocoder_render_offline(&vc, tone, in_frames, &out), ATP_OK);
            ISO_CHECK_EQ_UINT(out.frames, in_frames);
            ISO_CHECK_EQ_INT(
                atp_measure_peak_frequency_hz(out.samples + 3072u, out.frames - 6144u, sr, 4096u, &measured),
                ATP_OK);
            ISO_CHECK(t_abs(measured - expected) <= 10.0);
            atp_buffer_free(&out);
        }
        free(tone);
    }
}

/* ================================================================== */
/* Test 7: Round-1 Audit Regressions (F6 / F8 / F9 / F10)             */
/* ================================================================== */

static void test_audit_f6_fft_aliasing(void) {
    enum { N = 64 };
    double a[N];
    double b[N];
    double c[N];
    double d[N];
    double snap[N];
    atp_work_budget_t wb;
    size_t i;

    for (i = 0u; i < N; ++i) {
        a[i] = 100.0 + (double)i;
        b[i] = 0.5 * (double)i;
        c[i] = 0.0;
        d[i] = 0.0;
    }
    memcpy(snap, a, sizeof(a));
    a[2] = make_nan(); /* poison: old code overwrote the const input before validating */
    snap[2] = a[2];

    atp_work_budget_default(&wb);
    /* Every in/out and out/out overlap pair is rejected, including exact in-place. */
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, NULL, c, a, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, NULL, a, d, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, b, b, d, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, b, c, b, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, b, c, c, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_inverse(N, a, b, a, d, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_inverse(N, a, b, c, a, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_EQ_INT(atp_fft_inverse(N, a, b, b, c, &wb), ATP_ERR_ALIASING);
    /* Partial (offset) overlap too. */
    ISO_CHECK_EQ_INT(atp_fft_forward(N / 2, a, b, a + 8, d, &wb), ATP_ERR_ALIASING);
    ISO_CHECK_MEM_EQ(a, snap, sizeof(a));
    /* Aliasing rejection happens before any work is charged. */
    ISO_CHECK_EQ_UINT(atp_work_budget_remaining(&wb), ATP_MAX_WORK_BUDGET);

    /* Shape errors are reported (and do not touch outputs). */
    ISO_CHECK_EQ_INT(atp_fft_forward(0u, a, b, c, d, &wb), ATP_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(atp_fft_forward(ATP_MAX_FRAME_SIZE * 2u, a, b, c, d, &wb), ATP_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(atp_fft_forward(48u, a, b, c, d, &wb), ATP_ERR_INVALID_PARAMETER);

    /* Upfront budget pre-check: too-small budget fails before any output is written. */
    for (i = 0u; i < N; ++i) {
        a[i] = 1.0 + (double)i;
    }
    atp_work_budget_init(&wb, 80u);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, NULL, c, d, &wb), ATP_ERR_LIMIT_EXCEEDED);
    for (i = 0u; i < N; ++i) {
        ISO_CHECK(c[i] == 0.0 && d[i] == 0.0);
    }
    ISO_CHECK_EQ_UINT(atp_work_budget_remaining(&wb), 0u);
    /* Valid, disjoint buffers still succeed. */
    atp_work_budget_default(&wb);
    ISO_CHECK_EQ_INT(atp_fft_forward(N, a, NULL, c, d, &wb), ATP_OK);
}

static void test_audit_f8_budget(void) {
    atp_work_budget_t wb;
    atp_config_t cfg = atp_config_default();
    atp_warp_anchor_t anchors[2];
    atp_buffer_t out = {NULL, 0u, 0u, 0u};
    double *input;
    size_t frames = 300000u;

    /* Exhaustion latches. */
    ISO_CHECK_EQ_INT(atp_work_budget_init(&wb, 10u), ATP_OK);
    ISO_CHECK_EQ_INT(atp_work_budget_charge(&wb, 25u), ATP_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_UINT(atp_work_budget_remaining(&wb), 0u);
    ISO_CHECK_EQ_INT(atp_work_budget_charge(&wb, 5u), ATP_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(atp_work_budget_charge(&wb, 0u), ATP_OK);
    /* Pure warrant op stays non-latching. */
    {
        uint64_t rem = 0u;
        ISO_CHECK_EQ_INT(atp_warrant_charge_work_budget(10u, 25u, &rem), ATP_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(atp_warrant_charge_work_budget(10u, 5u, &rem), ATP_OK);
        ISO_CHECK_EQ_UINT(rem, 5u);
    }
    /* init above the global cap is rejected and fails closed. */
    ISO_CHECK_EQ_INT(atp_work_budget_init(&wb, UINT64_MAX), ATP_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_UINT(atp_work_budget_remaining(&wb), 0u);
    ISO_CHECK_EQ_INT(atp_work_budget_init(&wb, ATP_MAX_WORK_BUDGET + 1u), ATP_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(atp_work_budget_init(&wb, ATP_MAX_WORK_BUDGET), ATP_OK);
    ISO_CHECK_EQ_UINT(atp_work_budget_remaining(&wb), ATP_MAX_WORK_BUDGET);
    ISO_CHECK_EQ_INT(atp_work_budget_init(NULL, 1u), ATP_ERR_NULL_POINTER);

    /* Beat-sync phase-vocoder upfront cap is MAX_OUTPUT_FRAMES (not 4x). */
    input = (double *)calloc(frames, sizeof(double));
    ISO_CHECK(input != NULL);
    if (input != NULL) {
        cfg.mode = ATP_MODE_PHASE_VOCODER;
        cfg.pitch_semitones = 24.0;
        anchors[0].input_frame = 0.0;
        anchors[0].output_frame = 0.0;
        anchors[1].input_frame = (double)frames;
        anchors[1].output_frame = 1100000.0;
        ISO_CHECK_EQ_INT(atp_render_beat_sync(&cfg, input, frames, anchors, 2u, &out), ATP_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(out.samples == NULL);
        atp_buffer_free(&out);
        free(input);
    }
}

static void test_audit_f9_ramp_boundaries(void) {
    size_t frames;
    static const double bpm_ends[2] = {30.0, 30.0};
    for (frames = 3u; frames <= 300u; frames += 1u) {
        atp_tempo_ramp_config_t rc = atp_tempo_ramp_config_default();
        atp_config_t cfg = atp_config_default();
        atp_warp_anchor_t anchors[65];
        size_t count = 0u;
        size_t a;
        double *input = (double *)calloc(frames, sizeof(double));
        atp_buffer_t out = {NULL, 0u, 0u, 0u};

        ISO_CHECK(input != NULL);
        if (input == NULL) {
            return;
        }
        rc.frame_size = 64u;
        rc.search_window = 16u;
        rc.start_time_ratio = 4.0 - 1.0e-15;
        rc.end_time_ratio = 4.0;
        ISO_CHECK_EQ_INT(atp_render_tempo_ramp(&rc, input, frames, &out), ATP_OK);
        atp_buffer_free(&out);

        cfg.frame_size = 64u;
        cfg.search_window = 16u;
        ISO_CHECK_EQ_INT(atp_build_bpm_ramp_anchors(frames, 120.0, 30.0 + 1.0e-14, bpm_ends[0],
                                                    anchors, 65u, &count), ATP_OK);
        ISO_CHECK(count >= 2u);
        for (a = 1u; a < count && a < 65u; ++a) {
            double din = anchors[a].input_frame - anchors[a - 1u].input_frame;
            double ratio = (anchors[a].output_frame - anchors[a - 1u].output_frame) / din;
            ISO_CHECK(ratio >= ATP_MIN_TIME_RATIO && ratio <= ATP_MAX_TIME_RATIO);
            ISO_CHECK(anchors[a].output_frame <= (double)ATP_MAX_OUTPUT_FRAMES);
        }
        ISO_CHECK_EQ_INT(atp_render_beat_sync(&cfg, input, frames, anchors, count, &out), ATP_OK);
        atp_buffer_free(&out);
        free(input);
    }
}

static void test_audit_f10_out_pointer_hygiene(void) {
    static int sentinel_obj = 0;
    atp_wsola_t *w = (atp_wsola_t *)(void *)&sentinel_obj;
    atp_vocoder_t *v = (atp_vocoder_t *)(void *)&sentinel_obj;
    atp_processor_t *p = (atp_processor_t *)(void *)&sentinel_obj;
    atp_varispeed_t *vs = (atp_varispeed_t *)(void *)&sentinel_obj;
    atp_wav_bytes_t wav;
    static uint8_t wav_sentinel[4];
    double samples[2] = {0.0, 0.0};

    ISO_CHECK_EQ_INT(atp_wsola_create(NULL, &w), ATP_ERR_NULL_POINTER);
    ISO_CHECK(w == NULL);
    ISO_CHECK_EQ_INT(atp_vocoder_create(NULL, &v), ATP_ERR_NULL_POINTER);
    ISO_CHECK(v == NULL);
    ISO_CHECK_EQ_INT(atp_processor_create(NULL, &p), ATP_ERR_NULL_POINTER);
    ISO_CHECK(p == NULL);
    ISO_CHECK_EQ_INT(atp_varispeed_create(NULL, &vs), ATP_ERR_NULL_POINTER);
    ISO_CHECK(vs == NULL);
    wav.data = wav_sentinel;
    wav.len = 4u;
    ISO_CHECK_EQ_INT(atp_processor_render_offline_wav(NULL, samples, 2u, &wav), ATP_ERR_NULL_POINTER);
    ISO_CHECK(wav.data == NULL && wav.len == 0u);
    {
        atp_wsola_config_t wc = atp_wsola_config_default();
        ISO_CHECK_EQ_INT(atp_wsola_create(&wc, NULL), ATP_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(atp_wsola_create(NULL, NULL), ATP_ERR_NULL_POINTER);
    }

    /* Constructed non-finites are really NaN / +-Inf. */
    ISO_CHECK(make_nan() != make_nan());
    ISO_CHECK(make_pos_inf() > DBL_MAX);
    ISO_CHECK(make_neg_inf() < -DBL_MAX);
}

int main(void) {
    test_warrant_and_hostile_scalars();
    test_fft_roundtrip_and_aliasing();
    test_wsola_and_hostile_rollback();
    test_phase_vocoder_and_formants();
    test_wav_varispeed_and_warp();
    test_pbt_warrant_and_streaming();
    test_audit_f6_fft_aliasing();
    test_audit_f8_budget();
    test_audit_f9_ramp_boundaries();
    test_audit_f10_out_pointer_hygiene();
    return ISO_TEST_RESULT();
}

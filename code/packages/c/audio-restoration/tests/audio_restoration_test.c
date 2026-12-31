/*
 * audio_restoration_test.c — Unit, Hostile-Input, Exact-Heap-Boundary, Warrant,
 *                            Throughput, and SplitMix64 PBT Tests (pure ISO C17).
 * =============================================================================
 */
#include "audio_restoration.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Local Helpers (Zero <math.h>, Heap-Safe, Strict -Wconversion)      */
/* ================================================================== */

#define T_PI 3.14159265358979323846264338327950288

static double t_abs(double x) {
    return x < 0.0 ? -x : x;
}

static double t_sin(double x) {
    double two_pi = 2.0 * T_PI;
    double r;
    double r2;
    double term;
    double sum;
    int n;
    int64_t turns = (int64_t)(x / two_pi);
    r = x - (double)turns * two_pi;
    if (r > T_PI) { r -= two_pi; }
    if (r < -T_PI) { r += two_pi; }
    r2 = r * r;
    term = r;
    sum = r;
    for (n = 1; n <= 14; ++n) {
        term *= -r2 / (double)((2 * n) * (2 * n + 1));
        sum += term;
    }
    return sum;
}

static double t_cos(double x) {
    return t_sin(x + 0.5 * T_PI);
}

static double t_sqrt(double x) {
    double g;
    int i;
    if (x <= 0.0) {
        return 0.0;
    }
    g = x >= 1.0 ? x : 1.0;
    for (i = 0; i < 32; ++i) {
        g = 0.5 * (g + x / g);
    }
    return g;
}

static int is_pos_zero_bits(double x) {
    double pz = 0.0;
    return memcmp(&x, &pz, sizeof(double)) == 0;
}

/* IEEE-754 binary64 special values built from exact bit patterns (no division,
 * so nothing traps under -fsanitize=float-divide-by-zero). */
static double make_from_bits(uint64_t bits) {
    double d;
    memcpy(&d, &bits, sizeof(d));
    return d;
}

static double make_nan(void) {
    return make_from_bits(UINT64_C(0x7FF8000000000000));
}

static double make_pos_inf(void) {
    return make_from_bits(UINT64_C(0x7FF0000000000000));
}

static double make_neg_inf(void) {
    return make_from_bits(UINT64_C(0xFFF0000000000000));
}

static double make_neg_zero(void) {
    volatile double n = -1.0;
    volatile double z = 0.0;
    return n * z;
}

typedef struct {
    uint64_t state;
} splitmix64_t;

static uint64_t sm_next(splitmix64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9E3779B97F4A7C15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
    return z ^ (z >> 31);
}

static uint64_t sm_bounded(splitmix64_t *rng, uint64_t n) {
    uint64_t threshold = (UINT64_C(0) - n) % n;
    for (;;) {
        uint64_t x = sm_next(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static double sm_unit(splitmix64_t *rng) {
    return (double)(sm_next(rng) >> 11) / 9007199254740992.0;
}

static double sm_bipolar(splitmix64_t *rng) {
    return sm_unit(rng) * 2.0 - 1.0;
}

static void assert_hygienic_slice(const double *xs, size_t n) {
    double neg_z = make_neg_zero();
    size_t i;
    for (i = 0u; i < n; ++i) {
        double v = xs[i];
        ISO_CHECK((v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX));
        ISO_CHECK(t_abs(v) <= AR_MAX_SAMPLE_AMPLITUDE);
        ISO_CHECK(v == 0.0 || t_abs(v) >= AR_SUBNORMAL_THRESHOLD);
        ISO_CHECK(memcmp(&v, &neg_z, sizeof(double)) != 0);
    }
}

static double *exact_alloc_doubles(size_t n) {
    double *p = (double *)malloc(n > 0u ? n * sizeof(double) : 1u);
    ISO_CHECK(p != NULL);
    return p;
}

/* ================================================================== */
/* 1. Warrant Operations Tests (All 15 Ops)                           */
/* ================================================================== */

static void test_warrant_ops(void) {
    int64_t iv = 0;
    uint64_t uv = 0u;
    uint64_t rem;

    ISO_CHECK_EQ_INT(ar_warrant_validate_sample_rate(48000, &iv), AR_OK);
    ISO_CHECK_EQ_INT((int)iv, 48000);
    ISO_CHECK_EQ_INT(ar_warrant_validate_sample_rate(0, &iv), AR_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_sample_rate(7999, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_sample_rate(384001, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_channels(2, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_channels(0, &iv), AR_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_channels(17, &iv), AR_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(ar_warrant_validate_channels(-1, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_input_frames(0, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_input_frames(1048576, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_input_frames(1048577, &iv), AR_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(ar_warrant_validate_input_frames(-1, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_fft_size(2048, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_fft_size(0, &iv), AR_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_fft_size(63, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_fft_size(8193, &iv), AR_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(ar_warrant_validate_reduction_cdb(2400, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_reduction_cdb(-1, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_reduction_cdb(4801, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_freq_smoothing(15, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_freq_smoothing(-1, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_freq_smoothing(16, &iv), AR_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(ar_warrant_validate_click_run(128, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_click_run(0, &iv), AR_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_click_run(129, &iv), AR_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(ar_warrant_validate_clip_run(128, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_clip_run(0, &iv), AR_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_clip_run(129, &iv), AR_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(ar_warrant_validate_clip_threshold_milli(950, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_clip_threshold_milli(99, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_clip_threshold_milli(1001, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_hum_harmonics(10, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_hum_harmonics(0, &iv), AR_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_hum_harmonics(11, &iv), AR_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_freq_hz(6000, 48000, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_freq_hz(6000, 8000, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_freq_hz(6000, 0, &iv), AR_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_freq_hz(1999, 48000, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_ratio_centi(400, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_ratio_centi(0, &iv), AR_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_ratio_centi(99, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_deess_ratio_centi(2001, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_validate_dc_pole_bps(9950, &iv), AR_OK);
    ISO_CHECK_EQ_INT(ar_warrant_validate_dc_pole_bps(9499, &iv), AR_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ar_warrant_validate_dc_pole_bps(10000, &iv), AR_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(ar_warrant_charge_work_budget(100u, 25u, &uv), AR_OK);
    ISO_CHECK_EQ_UINT(uv, 75u);
    ISO_CHECK_EQ_INT(ar_warrant_charge_work_budget(10u, 11u, &uv), AR_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_UINT(ar_warrant_flush_subnormal_abs(5u, 10u), 0u);
    ISO_CHECK_EQ_UINT(ar_warrant_flush_subnormal_abs(10u, 10u), 10u);
    ISO_CHECK_EQ_UINT(ar_warrant_flush_subnormal_abs(0u, 0u), 0u);

    /* Monotonicity check over [0, 32] */
    for (rem = 0u; rem <= 32u; rem += 8u) {
        uint64_t u;
        for (u = 0u; u <= 32u; u += 8u) {
            ar_error_t e = ar_warrant_charge_work_budget(rem, u, &uv);
            if (u > rem) {
                ISO_CHECK_EQ_INT(e, AR_ERR_LIMIT_EXCEEDED);
            } else {
                ISO_CHECK_EQ_INT(e, AR_OK);
                ISO_CHECK_EQ_UINT(uv, rem - u);
            }
        }
    }
}

/* ================================================================== */
/* 2. Core Unit Tests (AUD03 Parity + De-Crackle + Phase Repair)      */
/* ================================================================== */

static void test_dc_remover_and_mean_subtraction(void) {
    double sr = 48000.0;
    size_t n = 4096u;
    double *sig = exact_alloc_doubles(n);
    double *centered = exact_alloc_doubles(n);
    double *filtered = exact_alloc_doubles(n);
    ar_dc_remover_t *dc = NULL;
    ar_dc_remover_config_t cfg = ar_dc_remover_config_default();
    double mean_sub = 0.0;
    double sum_after = 0.0;
    double tail_sum = 0.0;
    size_t i;

    for (i = 0u; i < n; ++i) {
        sig[i] = 0.35 + 0.4 * t_sin(2.0 * T_PI * 440.0 * (double)i / sr);
    }

    ISO_CHECK_EQ_INT(ar_remove_dc_mean(sig, centered, n, &mean_sub), AR_OK);
    for (i = 0u; i < n; ++i) {
        sum_after += centered[i];
    }
    ISO_CHECK(t_abs(sum_after / (double)n) < 1.0e-12);
    ISO_CHECK(t_abs(mean_sub - 0.35) < 1.0e-2);

    ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, &cfg, &dc), AR_OK);
    ISO_CHECK_EQ_INT(ar_dc_remover_process(dc, 0u, sig, filtered, n), AR_OK);
    for (i = n / 2u; i < n; ++i) {
        tail_sum += filtered[i];
    }
    ISO_CHECK(t_abs(tail_sum / (double)(n / 2u)) < 0.01);

    ar_dc_remover_destroy(&dc);
    ISO_CHECK(dc == NULL);
    ar_dc_remover_destroy(&dc); /* idempotent */
    free(sig);
    free(centered);
    free(filtered);
}

static void test_dehummer_60hz_and_50hz(void) {
    double sr = 48000.0;
    size_t n = 16384u;
    double *sig = exact_alloc_doubles(n);
    double *clean_ref = exact_alloc_doubles(n);
    double *out = exact_alloc_doubles(n);
    ar_dehummer_config_t cfg = ar_dehummer_config_default();
    ar_dehummer_t *hum = NULL;
    double err_before = 0.0;
    double err_after = 0.0;
    size_t i;

    cfg.fundamental = AR_HUM_60HZ;
    cfg.harmonics = 5u;
    cfg.q = 20.0;

    for (i = 0u; i < n; ++i) {
        double t = (double)i / sr;
        double ref = 0.5 * t_sin(2.0 * T_PI * 1000.0 * t);
        clean_ref[i] = ref;
        sig[i] = 0.3 * t_sin(2.0 * T_PI * 60.0 * t) +
                 0.2 * t_sin(2.0 * T_PI * 120.0 * t) + ref;
    }

    ISO_CHECK_EQ_INT(ar_dehummer_create(sr, 1u, &cfg, &hum), AR_OK);
    ISO_CHECK_EQ_UINT(ar_dehummer_stage_count(hum), 5u);
    for (i = 0u; i < ar_dehummer_stage_count(hum); ++i) {
        double r = 1.0;
        ISO_CHECK_EQ_INT(ar_dehummer_stage_max_pole_radius(hum, i, &r), AR_OK);
        ISO_CHECK(r < 1.0);
    }

    ISO_CHECK_EQ_INT(ar_dehummer_process(hum, 0u, sig, out, n), AR_OK);
    for (i = n / 2u; i < n; ++i) {
        double db = sig[i] - clean_ref[i];
        double da = out[i] - clean_ref[i];
        err_before += db * db;
        err_after += da * da;
    }
    ISO_CHECK(err_after < err_before * 0.02);

    ar_dehummer_destroy(&hum);
    free(sig);
    free(clean_ref);
    free(out);
}

static void test_declicker_and_decrackle(void) {
    double sr = 48000.0;
    size_t n = 1024u;
    double *clean = exact_alloc_doubles(n);
    double *clicked = exact_alloc_doubles(n);
    double *repaired = exact_alloc_doubles(n);
    double *crackled = exact_alloc_doubles(n);
    double *decrackled = exact_alloc_doubles(n);
    ar_declicker_config_t cfg = ar_declicker_config_default();
    ar_declicker_config_t decrackle_cfg = ar_declicker_decrackle_config_default();
    ar_declicker_t *dc = NULL;
    ar_declicker_t *dcr = NULL;
    double mse_before = 0.0;
    double mse_after = 0.0;
    size_t i;

    for (i = 0u; i < n; ++i) {
        clean[i] = 0.4 * t_sin(2.0 * T_PI * 440.0 * (double)i / sr);
        clicked[i] = clean[i];
        crackled[i] = clean[i];
    }
    clicked[200u] = 0.95;
    clicked[500u] = -0.98;
    clicked[501u] = -0.97;
    clicked[502u] = -0.96;

    ISO_CHECK_EQ_INT(ar_declicker_create(&cfg, &dc), AR_OK);
    ISO_CHECK_EQ_INT(ar_declicker_process(dc, clicked, repaired, n), AR_OK);
    ISO_CHECK(ar_declicker_last_repaired_samples(dc) >= 4u);
    ISO_CHECK(t_abs(repaired[200u] - clean[200u]) < 0.02);
    ISO_CHECK(t_abs(repaired[501u] - clean[501u]) < 0.02);
    ISO_CHECK(t_abs(repaired[700u] - clean[700u]) < 1.0e-12);

    /* Dense micro-impulses (crackle) every 16 samples */
    for (i = 32u; i < n - 32u; i += 16u) {
        crackled[i] += ((i % 32u) == 0u) ? 0.12 : -0.11;
    }
    ISO_CHECK_EQ_INT(ar_declicker_create(&decrackle_cfg, &dcr), AR_OK);
    ISO_CHECK_EQ_INT(ar_declicker_process(dcr, crackled, decrackled, n), AR_OK);
    ISO_CHECK(ar_declicker_last_repaired_samples(dcr) > 20u);
    for (i = 0u; i < n; ++i) {
        double eb = crackled[i] - clean[i];
        double ea = decrackled[i] - clean[i];
        mse_before += eb * eb;
        mse_after += ea * ea;
    }
    ISO_CHECK(mse_after < mse_before * 0.2);

    /* Window=5 and Window=65 clean sine preservation */
    cfg.window_size = 5u;
    cfg.max_click_len = AR_MAX_CLICK_RUN;
    ar_declicker_destroy(&dc);
    ISO_CHECK_EQ_INT(ar_declicker_create(&cfg, &dc), AR_OK);
    ISO_CHECK_EQ_INT(ar_declicker_process(dc, clean, repaired, n), AR_OK);
    ISO_CHECK_EQ_UINT(ar_declicker_last_repaired_samples(dc), 0u);

    cfg.window_size = AR_MAX_CLICK_WINDOW;
    ar_declicker_destroy(&dc);
    ISO_CHECK_EQ_INT(ar_declicker_create(&cfg, &dc), AR_OK);
    ISO_CHECK_EQ_INT(ar_declicker_process(dc, clean, repaired, n), AR_OK);
    ISO_CHECK_EQ_UINT(ar_declicker_last_repaired_samples(dc), 0u);

    ar_declicker_destroy(&dc);
    ar_declicker_destroy(&dcr);
    free(clean);
    free(clicked);
    free(repaired);
    free(crackled);
    free(decrackled);
}

static void test_declipper(void) {
    double sr = 48000.0;
    size_t n = 1024u;
    double *unclipped = exact_alloc_doubles(n);
    double *clipped = exact_alloc_doubles(n);
    double *restored = exact_alloc_doubles(n);
    ar_declipper_config_t cfg = ar_declipper_config_default();
    ar_declipper_t *dc = NULL;
    double mse_clipped = 0.0;
    double mse_restored = 0.0;
    size_t i;

    for (i = 0u; i < n; ++i) {
        double v = 1.2 * t_sin(2.0 * T_PI * 220.0 * (double)i / sr);
        unclipped[i] = v;
        if (v > 0.85) { v = 0.85; }
        if (v < -0.85) { v = -0.85; }
        clipped[i] = v;
    }

    cfg.threshold = 0.85;
    cfg.max_clip_run = 128u;
    cfg.gain_headroom_db = 0.0;
    ISO_CHECK_EQ_INT(ar_declipper_create(&cfg, &dc), AR_OK);
    ISO_CHECK_EQ_INT(ar_declipper_process(dc, clipped, restored, n), AR_OK);
    ISO_CHECK(ar_declipper_last_repaired_samples(dc) > 0u);

    for (i = 0u; i < n; ++i) {
        double ec = clipped[i] - unclipped[i];
        double er = restored[i] - unclipped[i];
        mse_clipped += ec * ec;
        mse_restored += er * er;
    }
    ISO_CHECK(mse_restored < mse_clipped * 0.5);

    ar_declipper_destroy(&dc);
    free(unclipped);
    free(clipped);
    free(restored);
}

static void test_deesser(void) {
    double sr = 48000.0;
    size_t n = 4096u;
    double *low_tone = exact_alloc_doubles(n);
    double *out_low = exact_alloc_doubles(n);
    double *sibilant = exact_alloc_doubles(n);
    double *out_sib = exact_alloc_doubles(n);
    ar_deesser_config_t cfg = ar_deesser_config_default();
    ar_deesser_t *de = NULL;
    double sum_li = 0.0, sum_lo = 0.0;
    double sum_si = 0.0, sum_so = 0.0;
    size_t i;

    cfg.sibilance_freq_hz = 6500.0;
    cfg.threshold_db = -24.0;
    cfg.ratio = 8.0;
    cfg.attack_ms = 1.0;
    cfg.release_ms = 30.0;
    ISO_CHECK_EQ_INT(ar_deesser_create(sr, 1u, &cfg, &de), AR_OK);
    ISO_CHECK(ar_deesser_max_pole_radius(de) < 1.0);

    for (i = 0u; i < n; ++i) {
        low_tone[i] = 0.5 * t_sin(2.0 * T_PI * 200.0 * (double)i / sr);
        sibilant[i] = 0.5 * t_sin(2.0 * T_PI * 6500.0 * (double)i / sr);
    }

    ISO_CHECK_EQ_INT(ar_deesser_process(de, 0u, low_tone, out_low, n), AR_OK);
    for (i = n / 2u; i < n; ++i) {
        sum_li += low_tone[i] * low_tone[i];
        sum_lo += out_low[i] * out_low[i];
    }
    ISO_CHECK(t_abs(t_sqrt(sum_li / (double)(n / 2u)) - t_sqrt(sum_lo / (double)(n / 2u))) < 0.01);

    ISO_CHECK_EQ_INT(ar_deesser_reset(de), AR_OK);
    ISO_CHECK_EQ_INT(ar_deesser_process(de, 0u, sibilant, out_sib, n), AR_OK);
    for (i = n / 2u; i < n; ++i) {
        sum_si += sibilant[i] * sibilant[i];
        sum_so += out_sib[i] * out_sib[i];
    }
    ISO_CHECK(t_sqrt(sum_so / (double)(n / 2u)) < t_sqrt(sum_si / (double)(n / 2u)) * 0.45);

    ar_deesser_destroy(&de);
    free(low_tone);
    free(out_low);
    free(sibilant);
    free(out_sib);
}

static void test_spectral_denoiser_and_cola(void) {
    double sr = 48000.0;
    size_t n = 16384u;
    uint64_t state = UINT64_C(0x123456789ABCDEF0);
    double *noise = exact_alloc_doubles(n);
    double *noisy_tone = exact_alloc_doubles(n);
    double *clean_tone = exact_alloc_doubles(n);
    double *out = exact_alloc_doubles(n);
    double *silent_prefix = exact_alloc_doubles(1024u + 4096u);
    double *edge_out = exact_alloc_doubles(1024u + 4096u);
    ar_spectral_denoiser_config_t cfg = ar_spectral_denoiser_config_default();
    ar_spectral_denoiser_t *den = NULL;
    double mse_in = 0.0;
    double mse_out = 0.0;
    double max_edge = 0.0;
    size_t i;

    for (i = 0u; i < n; ++i) {
        state = state * UINT64_C(6364136223846793005) + UINT64_C(1);
        noise[i] = (((double)(state >> 33) / 2147483648.0) - 0.5) * 0.06;
        clean_tone[i] = 0.5 * t_sin(2.0 * T_PI * 1000.0 * (double)i / sr);
        noisy_tone[i] = noise[i] + clean_tone[i];
    }

    cfg.sample_rate_hz = sr;
    cfg.fft_size = 1024u;
    cfg.hop_size = 256u;
    cfg.reduction_db = 24.0;
    cfg.sensitivity = 1.5;
    cfg.freq_smoothing_bins = 3u;
    cfg.time_smoothing = 0.7;

    ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&cfg, &den), AR_OK);
    ISO_CHECK(!ar_spectral_denoiser_has_noise_profile(den));
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise, n), AR_OK);
    ISO_CHECK(ar_spectral_denoiser_has_noise_profile(den));
    ISO_CHECK_EQ_UINT(ar_spectral_denoiser_noise_profile_bins(den), 513u);

    ISO_CHECK_EQ_INT(ar_spectral_denoiser_process(den, noisy_tone, out, n), AR_OK);
    for (i = 1024u; i < n - 1024u; ++i) {
        double ei = noisy_tone[i] - clean_tone[i];
        double eo = out[i] - clean_tone[i];
        mse_in += ei * ei;
        mse_out += eo * eo;
    }
    ISO_CHECK(mse_out < mse_in * 0.35);

    /* Silent-edge roundoff check */
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_reset_temporal_state(den), AR_OK);
    memset(silent_prefix, 0, 1024u * sizeof(double));
    memcpy(silent_prefix + 1024u, noisy_tone, 4096u * sizeof(double));
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_process(den, silent_prefix, edge_out, 5120u), AR_OK);
    for (i = 0u; i < 512u; ++i) {
        double av = t_abs(edge_out[i]);
        if (av > max_edge) { max_edge = av; }
    }
    ISO_CHECK(max_edge < 1.0e-5);

    /* Short noise profile (< fft_size) */
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise, 128u), AR_OK);

    ar_spectral_denoiser_destroy(&den);
    free(noise);
    free(noisy_tone);
    free(clean_tone);
    free(out);
    free(silent_prefix);
    free(edge_out);
}

static void test_phase_repair_and_alignment(void) {
    double sr = 48000.0;
    size_t n = 1024u;
    double *ref = exact_alloc_doubles(n);
    double *misaligned = exact_alloc_doubles(n);
    double *repaired = exact_alloc_doubles(n);
    double *ap_in = exact_alloc_doubles(n);
    double *ap_out = exact_alloc_doubles(n);
    ar_phase_repair_config_t cfg = ar_phase_repair_config_default();
    ar_phase_repair_t *pr = NULL;
    bool inv = false;
    int64_t lag = 0;
    double corr = 0.0;
    double max_diff = 0.0;
    double e_in = 0.0;
    double e_out = 0.0;
    size_t i;

    for (i = 0u; i < n; ++i) {
        double t = (double)i / sr;
        ref[i] = 0.6 * t_sin(2.0 * T_PI * 300.0 * t) + 0.3 * t_cos(2.0 * T_PI * 750.0 * t);
    }
    /* Create target channel inverted & delayed by 4 samples: target[i] = -ref[i - 4] */
    for (i = 0u; i < n; ++i) {
        misaligned[i] = (i >= 4u) ? (-ref[i - 4u]) : 0.0;
    }

    ISO_CHECK_EQ_INT(
        ar_estimate_channel_phase_alignment(ref, misaligned, n, 16u, &inv, &lag, &corr),
        AR_OK);
    ISO_CHECK(inv);
    ISO_CHECK_EQ_INT((int)lag, 4);
    ISO_CHECK(corr < -0.95);

    /* Repair channel 1 by inverting polarity & delaying channel 0 by 4 samples */
    cfg.per_channel[0u].delay_samples = 4.0;
    cfg.per_channel[1u].invert_polarity = true;
    ISO_CHECK_EQ_INT(ar_phase_repair_create(sr, 2u, &cfg, &pr), AR_OK);

    ISO_CHECK_EQ_INT(ar_phase_repair_process(pr, 0u, ref, repaired, n), AR_OK);
    ISO_CHECK_EQ_INT(ar_phase_repair_process_inplace(pr, 1u, misaligned, n), AR_OK);
    for (i = 8u; i < n; ++i) {
        double d = t_abs(repaired[i] - misaligned[i]);
        if (d > max_diff) { max_diff = d; }
    }
    ISO_CHECK(max_diff < 1.0e-12);
    ar_phase_repair_destroy(&pr);

    /* Fractional Thiran delay + Pole-checked all-pass phase rotation preserves energy */
    cfg = ar_phase_repair_config_default();
    cfg.per_channel[0u].delay_samples = 3.25;
    cfg.per_channel[0u].allpass_freq_hz = 1200.0;
    cfg.per_channel[0u].allpass_q = 1.0;
    cfg.per_channel[0u].allpass_stages = 2u;
    ISO_CHECK_EQ_INT(ar_phase_repair_create(sr, 1u, &cfg, &pr), AR_OK);
    ISO_CHECK(ar_phase_repair_max_pole_radius(pr) < 1.0);

    for (i = 0u; i < n; ++i) {
        ap_in[i] = 0.5 * t_sin(2.0 * T_PI * 1200.0 * (double)i / sr);
    }
    ISO_CHECK_EQ_INT(ar_phase_repair_process(pr, 0u, ap_in, ap_out, n), AR_OK);
    assert_hygienic_slice(ap_out, n);
    for (i = n / 2u; i < n; ++i) {
        e_in += ap_in[i] * ap_in[i];
        e_out += ap_out[i] * ap_out[i];
    }
    ISO_CHECK(t_abs(e_out - e_in) / e_in < 0.02);

    ar_phase_repair_destroy(&pr);
    free(ref);
    free(misaligned);
    free(repaired);
    free(ap_in);
    free(ap_out);
}

static void test_restoration_chain_composition(void) {
    double sr = 48000.0;
    size_t n = 2048u;
    double *noise = exact_alloc_doubles(1024u);
    double *left = exact_alloc_doubles(n);
    double *right = exact_alloc_doubles(n);
    double *out_l = exact_alloc_doubles(n);
    double *out_r = exact_alloc_doubles(n);
    const double *in_ptrs[2];
    double *out_ptrs[2];
    ar_spectral_denoiser_config_t den_cfg = ar_spectral_denoiser_config_default();
    ar_spectral_denoiser_t *den = NULL;
    ar_restoration_chain_t *chain = NULL;
    ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
    ar_dehummer_config_t hum_cfg = ar_dehummer_config_default();
    ar_declicker_config_t click_cfg = ar_declicker_config_default();
    ar_declipper_config_t clip_cfg = ar_declipper_config_default();
    ar_deesser_config_t deess_cfg = ar_deesser_config_default();
    ar_phase_repair_config_t phase_cfg = ar_phase_repair_config_default();
    size_t i;

    for (i = 0u; i < 1024u; ++i) {
        noise[i] = 0.001;
    }
    for (i = 0u; i < n; ++i) {
        left[i] = 0.25;
        right[i] = -0.25;
    }

    den_cfg.fft_size = 512u;
    den_cfg.hop_size = 128u;
    den_cfg.reduction_db = 12.0;
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_OK);
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise, 1024u), AR_OK);

    ISO_CHECK_EQ_INT(ar_restoration_chain_create(sr, 2u, &chain), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(chain, &dc_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_hummer(chain, &hum_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clicker(chain, &click_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clipper(chain, &clip_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_esser(chain, &deess_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_spectral_denoiser(chain, den), AR_OK);
    phase_cfg.per_channel[1u].invert_polarity = true;
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_phase_repair(chain, &phase_cfg), AR_OK);
    ISO_CHECK_EQ_UINT(ar_restoration_chain_stage_count(chain), 7u);

    in_ptrs[0u] = left;
    in_ptrs[1u] = right;
    out_ptrs[0u] = out_l;
    out_ptrs[1u] = out_r;
    ISO_CHECK_EQ_INT(ar_restoration_chain_process(chain, in_ptrs, out_ptrs, 2u, n), AR_OK);
    assert_hygienic_slice(out_l, n);
    assert_hygienic_slice(out_r, n);

    ar_spectral_denoiser_destroy(&den);
    ar_restoration_chain_destroy(&chain);
    free(noise);
    free(left);
    free(right);
    free(out_l);
    free(out_r);
}

/* ================================================================== */
/* 3. Hostile Inputs, CWE Hardening, Aliasing, Exact Heap Boundaries  */
/* ================================================================== */

static void test_hostile_cwe20_and_cwe369(void) {
    double non_finites[3];
    double too_loud[2];
    double tinies[5];
    size_t i;

    non_finites[0] = make_nan();
    non_finites[1] = make_pos_inf();
    non_finites[2] = make_neg_inf();

    for (i = 0u; i < 3u; ++i) {
        double bad = non_finites[i];
        double out_v = 0.0;
        ar_dc_remover_t *dc = NULL;
        ar_dehummer_t *hum = NULL;
        ar_declicker_t *click = NULL;
        ar_declipper_t *clip = NULL;
        ar_deesser_t *deess = NULL;
        ar_spectral_denoiser_t *den = NULL;
        ar_phase_repair_t *pr = NULL;
        ar_dc_remover_config_t dc_cfg = { bad };
        ar_dehummer_config_t hum_cfg = ar_dehummer_config_default();
        ar_declicker_config_t click_cfg = ar_declicker_config_default();
        ar_declipper_config_t clip_cfg = ar_declipper_config_default();
        ar_deesser_config_t deess_cfg = ar_deesser_config_default();
        ar_spectral_denoiser_config_t den_cfg = ar_spectral_denoiser_config_default();
        ar_phase_repair_config_t pr_cfg = ar_phase_repair_config_default();
        double bad_arr[2];
        double out_arr[2];

        ISO_CHECK_EQ_INT(ar_canonicalize_sample(bad, &out_v), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, &dc_cfg, &dc), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_dehummer_create(bad, 1u, &hum_cfg, &hum), AR_ERR_NON_FINITE_INPUT);
        hum_cfg.q = bad;
        ISO_CHECK_EQ_INT(ar_dehummer_create(48000.0, 1u, &hum_cfg, &hum), AR_ERR_NON_FINITE_INPUT);
        click_cfg.threshold_sigma = bad;
        ISO_CHECK_EQ_INT(ar_declicker_create(&click_cfg, &click), AR_ERR_NON_FINITE_INPUT);
        clip_cfg.threshold = bad;
        ISO_CHECK_EQ_INT(ar_declipper_create(&clip_cfg, &clip), AR_ERR_NON_FINITE_INPUT);
        deess_cfg.sibilance_freq_hz = bad;
        ISO_CHECK_EQ_INT(ar_deesser_create(48000.0, 1u, &deess_cfg, &deess), AR_ERR_NON_FINITE_INPUT);
        den_cfg.reduction_db = bad;
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_ERR_NON_FINITE_INPUT);
        pr_cfg.per_channel[0].delay_samples = bad;
        ISO_CHECK_EQ_INT(ar_phase_repair_create(48000.0, 1u, &pr_cfg, &pr), AR_ERR_NON_FINITE_INPUT);

        bad_arr[0] = 0.1;
        bad_arr[1] = bad;
        ISO_CHECK_EQ_INT(ar_remove_dc_mean(bad_arr, out_arr, 2u, NULL), AR_ERR_NON_FINITE_INPUT);
    }

    too_loud[0] = 0.5;
    too_loud[1] = AR_MAX_SAMPLE_AMPLITUDE * 1.000001;
    {
        double dummy_out[2];
        double out_v = 0.0;
        ar_dc_remover_t *dc = NULL;
        ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
        ISO_CHECK_EQ_INT(ar_canonicalize_sample(too_loud[1], &out_v), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_remove_dc_mean(too_loud, dummy_out, 2u, NULL), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, &dc_cfg, &dc), AR_OK);
        ISO_CHECK_EQ_INT(ar_dc_remover_process(dc, 0u, too_loud, dummy_out, 2u), AR_ERR_OUT_OF_RANGE);
        ar_dc_remover_destroy(&dc);
    }

    tinies[0] = make_neg_zero();
    tinies[1] = 1.0e-31;
    tinies[2] = -1.0e-31;
    tinies[3] = 5.0e-324;
    tinies[4] = -5.0e-324;
    for (i = 0u; i < 5u; ++i) {
        double clean = 1.0;
        ISO_CHECK_EQ_INT(ar_canonicalize_sample(tinies[i], &clean), AR_OK);
        ISO_CHECK(clean == 0.0);
        ISO_CHECK(is_pos_zero_bits(clean));
    }

    /* Zero divisors & zero dimensions */
    {
        ar_dehummer_config_t hum_cfg = ar_dehummer_config_default();
        ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
        ar_declicker_config_t click_cfg = ar_declicker_config_default();
        ar_declipper_config_t clip_cfg = ar_declipper_config_default();
        ar_deesser_config_t deess_cfg = ar_deesser_config_default();
        ar_spectral_denoiser_config_t den_cfg = ar_spectral_denoiser_config_default();
        ar_dehummer_t *hum = NULL;
        ar_dc_remover_t *dc = NULL;
        ar_declicker_t *click = NULL;
        ar_declipper_t *clip = NULL;
        ar_deesser_t *deess = NULL;
        ar_spectral_denoiser_t *den = NULL;
        double buf1[128];

        ISO_CHECK_EQ_INT(ar_dehummer_create(0.0, 1u, &hum_cfg, &hum), AR_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ar_dc_remover_create(0u, &dc_cfg, &dc), AR_ERR_ZERO_DIMENSION);
        hum_cfg.harmonics = 0u;
        ISO_CHECK_EQ_INT(ar_dehummer_create(48000.0, 1u, &hum_cfg, &hum), AR_ERR_ZERO_DIMENSION);
        hum_cfg.harmonics = 5u;
        hum_cfg.q = 0.0;
        ISO_CHECK_EQ_INT(ar_dehummer_create(48000.0, 1u, &hum_cfg, &hum), AR_ERR_ZERO_DIVISION);

        click_cfg.max_click_len = 0u;
        ISO_CHECK_EQ_INT(ar_declicker_create(&click_cfg, &click), AR_ERR_ZERO_DIMENSION);
        click_cfg.max_click_len = 64u;
        click_cfg.window_size = 0u;
        ISO_CHECK_EQ_INT(ar_declicker_create(&click_cfg, &click), AR_ERR_ZERO_DIMENSION);
        click_cfg.window_size = 16u; /* even */
        ISO_CHECK_EQ_INT(ar_declicker_create(&click_cfg, &click), AR_ERR_OUT_OF_RANGE);

        clip_cfg.max_clip_run = 0u;
        ISO_CHECK_EQ_INT(ar_declipper_create(&clip_cfg, &clip), AR_ERR_ZERO_DIMENSION);

        deess_cfg.ratio = 0.0;
        ISO_CHECK_EQ_INT(ar_deesser_create(48000.0, 1u, &deess_cfg, &deess), AR_ERR_ZERO_DIVISION);
        deess_cfg = ar_deesser_config_default();
        ISO_CHECK_EQ_INT(ar_deesser_create(8000.0, 1u, &deess_cfg, &deess), AR_ERR_OUT_OF_RANGE);

        den_cfg.fft_size = 1000u;
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_ERR_OUT_OF_RANGE);
        den_cfg = ar_spectral_denoiser_config_default();
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_OK);
        memset(buf1, 0, sizeof(buf1));
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, buf1, 0u), AR_ERR_ZERO_DIMENSION);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_process_inplace(den, buf1, 128u), AR_ERR_MISSING_NOISE_PROFILE);
        ar_spectral_denoiser_destroy(&den);
    }
}

static void test_cwe400_limits_aliasing_and_atomic_rollback(void) {
    ar_restoration_chain_t *chain = NULL;
    ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
    ar_declipper_config_t clip_cfg = ar_declipper_config_default();
    size_t i;

    ISO_CHECK_EQ_INT(ar_restoration_chain_create(48000.0, AR_MAX_CHANNELS + 1u, &chain), AR_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(ar_restoration_chain_create(48000.0, 2u, &chain), AR_OK);
    for (i = 0u; i < AR_MAX_CHAIN_STAGES; ++i) {
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(chain, &dc_cfg), AR_OK);
    }
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(chain, &dc_cfg), AR_ERR_LIMIT_EXCEEDED);

    /* Aliasing rejection in chain & single processors */
    {
        double *buf = exact_alloc_doubles(256u);
        double *ptrs[2];
        for (i = 0u; i < 256u; ++i) { buf[i] = 0.25; }
        ptrs[0] = buf;
        ptrs[1] = buf; /* aliased channels */
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block(chain, ptrs, 2u, 256u), AR_ERR_ALIASING);
        ISO_CHECK_EQ_INT(ar_remove_dc_mean(buf, buf, 256u, NULL), AR_ERR_ALIASING);
        free(buf);
    }

    /* Tight budget rollback + mid-block NaN rollback */
    {
        ar_restoration_chain_t *c2 = NULL;
        double *ch0 = exact_alloc_doubles(1024u);
        double *ch1 = exact_alloc_doubles(1024u);
        double *orig0 = exact_alloc_doubles(1024u);
        double *orig1 = exact_alloc_doubles(1024u);
        double *ptrs[2];

        for (i = 0u; i < 1024u; ++i) {
            ch0[i] = 0.5;
            ch1[i] = -0.25;
            orig0[i] = ch0[i];
            orig1[i] = ch1[i];
        }
        ptrs[0] = ch0;
        ptrs[1] = ch1;

        ISO_CHECK_EQ_INT(ar_restoration_chain_create(48000.0, 2u, &c2), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(c2, &dc_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clipper(c2, &clip_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block_with_budget(c2, ptrs, 2u, 1024u, 500u),
                         AR_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_MEM_EQ(ch0, orig0, 1024u * sizeof(double));
        ISO_CHECK_MEM_EQ(ch1, orig1, 1024u * sizeof(double));

        ch1[1023u] = make_nan();
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block(c2, ptrs, 2u, 1024u), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_MEM_EQ(ch0, orig0, 1024u * sizeof(double));
        ISO_CHECK_MEM_EQ(ch1, orig1, 1023u * sizeof(double));

        ar_restoration_chain_destroy(&c2);
        free(ch0);
        free(ch1);
        free(orig0);
        free(orig1);
    }

    /* MAX_INPUT_FRAMES + 1 rejected before scanning */
    {
        double small_dummy[4] = {0.0, 0.0, 0.0, 0.0};
        double out_dummy[4];
        ISO_CHECK_EQ_INT(ar_remove_dc_mean(small_dummy, out_dummy, AR_MAX_INPUT_FRAMES + 1u, NULL),
                         AR_ERR_LIMIT_EXCEEDED);
    }

    ar_restoration_chain_destroy(&chain);
}

static void test_exact_heap_boundary_sizes(void) {
    static const size_t sizes[10] = {0u, 1u, 4u, 5u, 15u, 64u, 65u, 128u, 129u, 256u};
    size_t s_idx;

    for (s_idx = 0u; s_idx < 10u; ++s_idx) {
        size_t n = sizes[s_idx];
        double *in = exact_alloc_doubles(n);
        double *out = exact_alloc_doubles(n);
        ar_dc_remover_t *dc = NULL;
        ar_dehummer_t *hum = NULL;
        ar_declicker_t *click = NULL;
        ar_declipper_t *clip = NULL;
        ar_deesser_t *deess = NULL;
        ar_phase_repair_t *pr = NULL;
        ar_spectral_denoiser_t *den = NULL;
        ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
        ar_dehummer_config_t hum_cfg = ar_dehummer_config_default();
        ar_declicker_config_t click_cfg = ar_declicker_decrackle_config_default();
        ar_declipper_config_t clip_cfg = ar_declipper_config_default();
        ar_deesser_config_t deess_cfg = ar_deesser_config_default();
        ar_phase_repair_config_t pr_cfg = ar_phase_repair_config_default();
        ar_spectral_denoiser_config_t den_cfg = ar_spectral_denoiser_config_default();
        double noise_seed[64];
        size_t i;

        for (i = 0u; i < n; ++i) {
            in[i] = 0.5 * t_sin(0.1 * (double)i);
        }
        if (n >= 10u) {
            in[0u] = 0.99;
            in[n - 1u] = -0.99;
        }
        for (i = 0u; i < 64u; ++i) {
            noise_seed[i] = 0.01;
        }

        pr_cfg.per_channel[0u].delay_samples = 2.5;
        pr_cfg.per_channel[0u].allpass_stages = 1u;
        den_cfg.fft_size = 64u;
        den_cfg.hop_size = 16u;

        ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, &dc_cfg, &dc), AR_OK);
        ISO_CHECK_EQ_INT(ar_dehummer_create(48000.0, 1u, &hum_cfg, &hum), AR_OK);
        ISO_CHECK_EQ_INT(ar_declicker_create(&click_cfg, &click), AR_OK);
        ISO_CHECK_EQ_INT(ar_declipper_create(&clip_cfg, &clip), AR_OK);
        ISO_CHECK_EQ_INT(ar_deesser_create(48000.0, 1u, &deess_cfg, &deess), AR_OK);
        ISO_CHECK_EQ_INT(ar_phase_repair_create(48000.0, 1u, &pr_cfg, &pr), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise_seed, 64u), AR_OK);

        ISO_CHECK_EQ_INT(ar_dc_remover_process(dc, 0u, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);
        ISO_CHECK_EQ_INT(ar_dehummer_process(hum, 0u, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);
        ISO_CHECK_EQ_INT(ar_declicker_process(click, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);
        ISO_CHECK_EQ_INT(ar_declipper_process(clip, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);
        ISO_CHECK_EQ_INT(ar_deesser_process(deess, 0u, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);
        ISO_CHECK_EQ_INT(ar_phase_repair_process(pr, 0u, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_process(den, in, out, n), AR_OK);
        assert_hygienic_slice(out, n);

        ar_dc_remover_destroy(&dc);
        ar_dehummer_destroy(&hum);
        ar_declicker_destroy(&click);
        ar_declipper_destroy(&clip);
        ar_deesser_destroy(&deess);
        ar_phase_repair_destroy(&pr);
        ar_spectral_denoiser_destroy(&den);
        free(in);
        free(out);
    }
}

/* ================================================================== */
/* 4. Max-Frames (1,048,576) O(N) Throughput & Stability              */
/* ================================================================== */

static void test_max_input_frames_full_chain(void) {
    double sr = 48000.0;
    size_t n = AR_MAX_INPUT_FRAMES; /* 1,048,576 */
    double *sig = exact_alloc_doubles(n);
    double *noise = exact_alloc_doubles(2048u);
    double *ptrs[1];
    ar_spectral_denoiser_config_t den_cfg = ar_spectral_denoiser_config_default();
    ar_spectral_denoiser_t *den = NULL;
    ar_restoration_chain_t *chain = NULL;
    ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
    ar_dehummer_config_t hum_cfg = ar_dehummer_config_default();
    ar_declicker_config_t click_cfg = ar_declicker_config_default();
    ar_declipper_config_t clip_cfg = ar_declipper_config_default();
    ar_deesser_config_t deess_cfg = ar_deesser_config_default();
    size_t i;

    for (i = 0u; i < 2048u; ++i) {
        noise[i] = 0.002;
    }
    for (i = 0u; i < n; ++i) {
        double t = (double)i / sr;
        double s = 0.05 + 0.4 * t_sin(2.0 * T_PI * 440.0 * t) + 0.1 * t_sin(2.0 * T_PI * 60.0 * t);
        if ((i % 8192u) == 100u) {
            s = 0.99;
        }
        sig[i] = s;
    }

    den_cfg.fft_size = 1024u;
    den_cfg.hop_size = 256u;
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_OK);
    ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise, 2048u), AR_OK);

    ISO_CHECK_EQ_INT(ar_restoration_chain_create(sr, 1u, &chain), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(chain, &dc_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_hummer(chain, &hum_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clicker(chain, &click_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clipper(chain, &clip_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_esser(chain, &deess_cfg), AR_OK);
    ISO_CHECK_EQ_INT(ar_restoration_chain_add_spectral_denoiser(chain, den), AR_OK);

    ptrs[0] = sig;
    ISO_CHECK_EQ_INT(ar_restoration_chain_process_block(chain, ptrs, 1u, n), AR_OK);
    assert_hygienic_slice(sig, 1024u);
    assert_hygienic_slice(sig + (n - 1024u), 1024u);

    ar_spectral_denoiser_destroy(&den);
    ar_restoration_chain_destroy(&chain);
    free(sig);
    free(noise);
}

/* ================================================================== */
/* 5. Deterministic SplitMix64 PBT                                    */
/* ================================================================== */

static void test_pbt_poles_hygiene_and_chain_equivalence(void) {
    splitmix64_t rng = { UINT64_C(0xA0D3000111112222) };
    int trial;

    /* 1. Pole stability across 100 randomized configs */
    for (trial = 0; trial < 100; ++trial) {
        double sr = 8000.0 + sm_unit(&rng) * 376000.0;
        size_t ch = 1u + (size_t)sm_bounded(&rng, 8u);
        ar_dehummer_config_t hum_cfg;
        ar_dehummer_t *hum = NULL;
        double max_valid_sib;
        size_t i;

        hum_cfg.fundamental = (sm_bounded(&rng, 2u) == 0u) ? AR_HUM_50HZ : AR_HUM_60HZ;
        hum_cfg.harmonics = 1u + (size_t)sm_bounded(&rng, AR_MAX_HUM_HARMONICS);
        hum_cfg.q = 1.0 + sm_unit(&rng) * 99.0;
        ISO_CHECK_EQ_INT(ar_dehummer_create(sr, ch, &hum_cfg, &hum), AR_OK);
        for (i = 0u; i < ar_dehummer_stage_count(hum); ++i) {
            double r = 1.0;
            ISO_CHECK_EQ_INT(ar_dehummer_stage_max_pole_radius(hum, i, &r), AR_OK);
            ISO_CHECK(r < 1.0);
        }
        ar_dehummer_destroy(&hum);

        max_valid_sib = 0.49 * sr;
        if (max_valid_sib > 12000.0) { max_valid_sib = 12000.0; }
        if (max_valid_sib > 2050.0) {
            ar_deesser_config_t de_cfg;
            ar_deesser_t *de = NULL;
            ar_phase_repair_config_t pr_cfg = ar_phase_repair_config_default();
            ar_phase_repair_t *pr = NULL;
            de_cfg.sibilance_freq_hz = 2000.0 + sm_unit(&rng) * (max_valid_sib - 2000.0);
            de_cfg.q = 0.5 + sm_unit(&rng) * 9.5;
            de_cfg.threshold_db = -60.0 + sm_unit(&rng) * 60.0;
            de_cfg.ratio = 1.0 + sm_unit(&rng) * 19.0;
            de_cfg.attack_ms = 0.1 + sm_unit(&rng) * 99.9;
            de_cfg.release_ms = 5.0 + sm_unit(&rng) * 495.0;
            de_cfg.max_reduction_db = sm_unit(&rng) * 24.0;
            ISO_CHECK_EQ_INT(ar_deesser_create(sr, ch, &de_cfg, &de), AR_OK);
            ISO_CHECK(ar_deesser_max_pole_radius(de) < 1.0);
            ar_deesser_destroy(&de);

            pr_cfg.per_channel[0].delay_samples = sm_unit(&rng) * 64.0;
            pr_cfg.per_channel[0].allpass_freq_hz = de_cfg.sibilance_freq_hz;
            pr_cfg.per_channel[0].allpass_q = de_cfg.q;
            pr_cfg.per_channel[0].allpass_stages = 1u + (size_t)sm_bounded(&rng, 4u);
            ISO_CHECK_EQ_INT(ar_phase_repair_create(sr, ch, &pr_cfg, &pr), AR_OK);
            ISO_CHECK(ar_phase_repair_max_pole_radius(pr) < 1.0);
            ar_phase_repair_destroy(&pr);
        }
    }

    /* 2. Denoiser 0.0 dB bypass + Chain vs sequential equivalence */
    for (trial = 0; trial < 8; ++trial) {
        size_t n = 1024u + (size_t)sm_bounded(&rng, 1024u);
        double *sig = exact_alloc_doubles(n);
        double *out = exact_alloc_doubles(n);
        double *noise = exact_alloc_doubles(512u);
        ar_spectral_denoiser_config_t cfg = ar_spectral_denoiser_config_default();
        ar_spectral_denoiser_t *den = NULL;
        size_t i;

        for (i = 0u; i < n; ++i) { sig[i] = sm_bipolar(&rng) * 0.8; }
        for (i = 0u; i < 512u; ++i) { noise[i] = 0.05; }
        cfg.fft_size = 256u;
        cfg.hop_size = 64u;
        cfg.reduction_db = 0.0;
        cfg.freq_smoothing_bins = 0u;
        cfg.time_smoothing = 0.5;
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&cfg, &den), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise, 512u), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_process(den, sig, out, n), AR_OK);
        for (i = 0u; i < n; ++i) {
            ISO_CHECK(t_abs(out[i] - sig[i]) < 1.0e-11);
        }
        ar_spectral_denoiser_destroy(&den);
        free(sig);
        free(out);
        free(noise);
    }

    for (trial = 0; trial < 10; ++trial) {
        double sr = 48000.0;
        size_t ch = 1u + (size_t)sm_bounded(&rng, 4u);
        size_t frames = 512u + (size_t)sm_bounded(&rng, 512u);
        double *inputs[4];
        double *chain_bufs[4];
        double *noise = exact_alloc_doubles(512u);
        ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
        ar_dehummer_config_t hum_cfg = ar_dehummer_config_default();
        ar_declicker_config_t click_cfg = ar_declicker_config_default();
        ar_declipper_config_t clip_cfg = ar_declipper_config_default();
        ar_deesser_config_t deess_cfg = ar_deesser_config_default();
        ar_spectral_denoiser_config_t den_cfg = ar_spectral_denoiser_config_default();
        ar_spectral_denoiser_t *den = NULL;
        ar_restoration_chain_t *chain = NULL;
        size_t c;
        size_t i;

        clip_cfg.threshold = 0.75;
        den_cfg.fft_size = 256u;
        den_cfg.hop_size = 64u;
        den_cfg.reduction_db = 12.0;
        for (i = 0u; i < 512u; ++i) { noise[i] = 0.01; }
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&den_cfg, &den), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, noise, 512u), AR_OK);

        ISO_CHECK_EQ_INT(ar_restoration_chain_create(sr, ch, &chain), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(chain, &dc_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_hummer(chain, &hum_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clicker(chain, &click_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_clipper(chain, &clip_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_de_esser(chain, &deess_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_spectral_denoiser(chain, den), AR_OK);

        for (c = 0u; c < ch; ++c) {
            inputs[c] = exact_alloc_doubles(frames);
            chain_bufs[c] = exact_alloc_doubles(frames);
            for (i = 0u; i < frames; ++i) {
                double v = sm_bipolar(&rng) * 0.9;
                inputs[c][i] = v;
                chain_bufs[c][i] = v;
            }
        }

        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block(chain, chain_bufs, ch, frames), AR_OK);

        for (c = 0u; c < ch; ++c) {
            double *seq = exact_alloc_doubles(frames);
            ar_dc_remover_t *dc = NULL;
            ar_dehummer_t *hum = NULL;
            ar_declicker_t *click = NULL;
            ar_declipper_t *clip = NULL;
            ar_deesser_t *deess = NULL;
            ar_spectral_denoiser_t *ch_den = NULL;
            memcpy(seq, inputs[c], frames * sizeof(double));
            ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, &dc_cfg, &dc), AR_OK);
            ISO_CHECK_EQ_INT(ar_dehummer_create(sr, 1u, &hum_cfg, &hum), AR_OK);
            ISO_CHECK_EQ_INT(ar_declicker_create(&click_cfg, &click), AR_OK);
            ISO_CHECK_EQ_INT(ar_declipper_create(&clip_cfg, &clip), AR_OK);
            ISO_CHECK_EQ_INT(ar_deesser_create(sr, 1u, &deess_cfg, &deess), AR_OK);
            ISO_CHECK_EQ_INT(ar_spectral_denoiser_clone(den, &ch_den), AR_OK);

            ISO_CHECK_EQ_INT(ar_dc_remover_process_inplace(dc, 0u, seq, frames), AR_OK);
            ISO_CHECK_EQ_INT(ar_dehummer_process_inplace(hum, 0u, seq, frames), AR_OK);
            ISO_CHECK_EQ_INT(ar_declicker_process_inplace(click, seq, frames), AR_OK);
            ISO_CHECK_EQ_INT(ar_declipper_process_inplace(clip, seq, frames), AR_OK);
            ISO_CHECK_EQ_INT(ar_deesser_process_inplace(deess, 0u, seq, frames), AR_OK);
            ISO_CHECK_EQ_INT(ar_spectral_denoiser_process_inplace(ch_den, seq, frames), AR_OK);

            ISO_CHECK_MEM_EQ(chain_bufs[c], seq, frames * sizeof(double));

            ar_dc_remover_destroy(&dc);
            ar_dehummer_destroy(&hum);
            ar_declicker_destroy(&click);
            ar_declipper_destroy(&clip);
            ar_deesser_destroy(&deess);
            ar_spectral_denoiser_destroy(&ch_den);
            free(seq);
            free(inputs[c]);
            free(chain_bufs[c]);
        }

        ar_spectral_denoiser_destroy(&den);
        ar_restoration_chain_destroy(&chain);
        free(noise);
    }
}

static void test_aud03_round1_regressions(void) {
    /* F1: NULL out-pointer must not be dereferenced */
    {
        ISO_CHECK_EQ_INT(ar_validate_sample_rate(48000.0, NULL), AR_ERR_NULL_POINTER);
    }

    /* F7: finite-range / positive-nonzero bound validation */
    {
        double out = -123.0;
        ISO_CHECK_EQ_INT(ar_validate_finite_range(999999.0, make_nan(), make_nan(), &out), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(5.0, make_nan(), 10.0, &out), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(5.0, 0.0, make_pos_inf(), &out), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(5.0, make_neg_inf(), 10.0, &out), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(5.0, 10.0, 0.0, &out), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(11.0, 0.0, 10.0, &out), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(-1.0e-31, 0.0, 10.0, &out), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_validate_finite_range(1.0e-31, 0.0, 10.0, &out), AR_OK);
        ISO_CHECK(is_pos_zero_bits(out));
        ISO_CHECK_EQ_INT(ar_validate_positive_nonzero(1.0e-31, 0.0, 1.0, &out), AR_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ar_validate_positive_nonzero(0.0, 0.0, 1.0, &out), AR_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ar_validate_positive_nonzero(-0.5, -1.0, 1.0, &out), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_validate_positive_nonzero(0.5, make_nan(), 1.0, &out), AR_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ar_validate_positive_nonzero(0.5, 1.0, 0.0, &out), AR_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ar_validate_positive_nonzero(0.5, 0.0, 1.0, &out), AR_OK);
        ISO_CHECK_EQ_DBL(out, 0.5, 0.0);
    }

    /* F8: WorkBudget latches on exhaustion and caps the limit */
    {
        ar_work_budget_t b = ar_work_budget_init(10u);
        uint64_t warrant_out = 0u;
        ar_work_budget_t big = ar_work_budget_init(AR_MAX_WORK_BUDGET + 1u);
        ISO_CHECK_EQ_INT(ar_work_budget_charge(&b, 11u), AR_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_UINT(b.remaining, 0u);
        ISO_CHECK_EQ_INT(ar_work_budget_charge(&b, 5u), AR_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(ar_work_budget_charge(&b, 0u), AR_OK);
        ISO_CHECK(big.limit == AR_MAX_WORK_BUDGET);
        ISO_CHECK(big.remaining == AR_MAX_WORK_BUDGET);
        /* The pure Warrant op stays pure: no latching. */
        ISO_CHECK_EQ_INT(ar_warrant_charge_work_budget(10u, 5u, &warrant_out), AR_OK);
        ISO_CHECK_EQ_UINT(warrant_out, 5u);
    }

    /* F8: preconditions are checked before any multi-MiB allocation (observable as
     * the right error code with huge frame counts and tiny / absent buffers). */
    {
        size_t frames = AR_MAX_INPUT_FRAMES;
        double *buf = exact_alloc_doubles(frames);
        double *out_buf = exact_alloc_doubles(frames);
        ar_spectral_denoiser_config_t dcfg = ar_spectral_denoiser_config_default();
        ar_spectral_denoiser_t *den = NULL;
        ar_dehummer_config_t hcfg = ar_dehummer_config_default();
        ar_dehummer_t *hum = NULL;
        bool inv = false;
        int64_t delay = 0;
        size_t i;
        for (i = 0u; i < frames; ++i) { buf[i] = 0.25; }

        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&dcfg, &den), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_process(den, buf, out_buf, frames), AR_ERR_MISSING_NOISE_PROFILE);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_process_inplace(den, buf, frames), AR_ERR_MISSING_NOISE_PROFILE);
        /* capture on a short clip works and does not need a 512-row stat matrix */
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, buf, 1u), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, buf, 3000u), AR_OK);
        ISO_CHECK(ar_spectral_denoiser_has_noise_profile(den));

        ISO_CHECK_EQ_INT(ar_dehummer_create(48000.0, 2u, &hcfg, &hum), AR_OK);
        ISO_CHECK_EQ_INT(ar_dehummer_process(hum, 2u, buf, out_buf, frames), AR_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(ar_dehummer_process(hum, 99u, buf, out_buf, frames), AR_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(ar_dehummer_process_inplace(hum, 99u, buf, frames), AR_ERR_SHAPE_MISMATCH);

        /* Correlation scan far beyond the budget is rejected up front. */
        ISO_CHECK_EQ_INT(ar_estimate_channel_phase_alignment(
                             buf, out_buf, frames, AR_MAX_PHASE_LAG, &inv, &delay, NULL),
                         AR_ERR_LIMIT_EXCEEDED);

        ar_dehummer_destroy(&hum);
        ar_spectral_denoiser_destroy(&den);
        free(buf);
        free(out_buf);
    }

    /* F8: chain block with an exhausted budget fails before staging allocation */
    {
        ar_restoration_chain_t *chain = NULL;
        ar_dc_remover_config_t dc_cfg = ar_dc_remover_config_default();
        double a[8] = {0.1, 0.2, 0.3, 0.4, 0.1, 0.2, 0.3, 0.4};
        double *chs[1];
        double snapshot[8];
        chs[0] = a;
        memcpy(snapshot, a, sizeof(a));
        ISO_CHECK_EQ_INT(ar_restoration_chain_create(48000.0, 1u, &chain), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_add_dc_remover(chain, &dc_cfg), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block_with_budget(chain, chs, 1u, 8u, 0u), AR_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block_with_budget(chain, chs, 1u, 8u, 17u), AR_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_MEM_EQ(a, snapshot, sizeof(a));
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block_with_budget(chain, chs, 1u, 8u, AR_MAX_WORK_BUDGET * 4u), AR_OK);
        ar_restoration_chain_destroy(&chain);
    }

    /* F10: create/clone clear *out before validating config/src */
    {
        ar_declicker_t *stale_dc = (ar_declicker_t *)(void *)&stale_dc;
        ar_deesser_t *stale_de = (ar_deesser_t *)(void *)&stale_de;
        ar_dc_remover_t *stale_dr = (ar_dc_remover_t *)(void *)&stale_dr;
        ar_dehummer_t *stale_dh = (ar_dehummer_t *)(void *)&stale_dh;
        ar_declipper_t *stale_cl = (ar_declipper_t *)(void *)&stale_cl;
        ar_phase_repair_t *stale_pr = (ar_phase_repair_t *)(void *)&stale_pr;
        ar_spectral_denoiser_t *stale_sd = (ar_spectral_denoiser_t *)(void *)&stale_sd;
        ar_restoration_chain_t *stale_ch = (ar_restoration_chain_t *)(void *)&stale_ch;
        ISO_CHECK_EQ_INT(ar_declicker_clone(NULL, &stale_dc), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_dc == NULL);
        ISO_CHECK_EQ_INT(ar_deesser_clone(NULL, &stale_de), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_de == NULL);
        ISO_CHECK_EQ_INT(ar_dc_remover_clone(NULL, &stale_dr), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_dr == NULL);
        ISO_CHECK_EQ_INT(ar_dehummer_clone(NULL, &stale_dh), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_dh == NULL);
        ISO_CHECK_EQ_INT(ar_declipper_clone(NULL, &stale_cl), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_cl == NULL);
        ISO_CHECK_EQ_INT(ar_phase_repair_clone(NULL, &stale_pr), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_pr == NULL);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_clone(NULL, &stale_sd), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_sd == NULL);
        ISO_CHECK_EQ_INT(ar_restoration_chain_clone(NULL, &stale_ch), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_ch == NULL);
        stale_dc = (ar_declicker_t *)(void *)&stale_dc;
        ISO_CHECK_EQ_INT(ar_declicker_create(NULL, &stale_dc), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_dc == NULL);
        stale_de = (ar_deesser_t *)(void *)&stale_de;
        ISO_CHECK_EQ_INT(ar_deesser_create(48000.0, 1u, NULL, &stale_de), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_de == NULL);
        stale_dr = (ar_dc_remover_t *)(void *)&stale_dr;
        ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, NULL, &stale_dr), AR_ERR_NULL_POINTER);
        ISO_CHECK(stale_dr == NULL);
        ISO_CHECK_EQ_INT(ar_declicker_create(NULL, NULL), AR_ERR_NULL_POINTER);
    }

    /* F10: (NULL, 0) empty slices are accepted consistently */
    {
        ar_declicker_config_t cc = ar_declicker_config_default();
        ar_declicker_t *click = NULL;
        ar_dc_remover_config_t dcc = ar_dc_remover_config_default();
        ar_dc_remover_t *dcr = NULL;
        ar_dehummer_config_t hc = ar_dehummer_config_default();
        ar_dehummer_t *hum = NULL;
        ar_deesser_config_t ec = ar_deesser_config_default();
        ar_deesser_t *ess = NULL;
        ar_phase_repair_config_t pc = ar_phase_repair_config_default();
        ar_phase_repair_t *pr = NULL;
        ar_declipper_config_t kc = ar_declipper_config_default();
        ar_declipper_t *clip = NULL;
        ar_spectral_denoiser_config_t sc = ar_spectral_denoiser_config_default();
        ar_spectral_denoiser_t *den = NULL;
        ar_restoration_chain_t *chain = NULL;
        double mean = 1.0;
        bool inv = false;
        int64_t delay = 0;
        double *no_channels[1] = {NULL};
        const double *no_in[1] = {NULL};

        ISO_CHECK_EQ_INT(ar_declicker_create(&cc, &click), AR_OK);
        ISO_CHECK_EQ_INT(ar_declicker_process(click, NULL, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_declicker_process_inplace(click, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_dc_remover_create(1u, &dcc, &dcr), AR_OK);
        ISO_CHECK_EQ_INT(ar_dc_remover_process(dcr, 0u, NULL, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_dc_remover_process_inplace(dcr, 0u, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_dc_remover_process_inplace(dcr, 1u, NULL, 0u), AR_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(ar_dehummer_create(48000.0, 1u, &hc, &hum), AR_OK);
        ISO_CHECK_EQ_INT(ar_dehummer_process(hum, 0u, NULL, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_dehummer_process_inplace(hum, 0u, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_deesser_create(48000.0, 1u, &ec, &ess), AR_OK);
        ISO_CHECK_EQ_INT(ar_deesser_process(ess, 0u, NULL, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_deesser_process_inplace(ess, 0u, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_phase_repair_create(48000.0, 1u, &pc, &pr), AR_OK);
        ISO_CHECK_EQ_INT(ar_phase_repair_process(pr, 0u, NULL, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_phase_repair_process_inplace(pr, 0u, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_declipper_create(&kc, &clip), AR_OK);
        ISO_CHECK_EQ_INT(ar_declipper_process(clip, NULL, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_declipper_process_inplace(clip, NULL, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_create(&sc, &den), AR_OK);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_process(den, NULL, NULL, 0u), AR_ERR_MISSING_NOISE_PROFILE);
        ISO_CHECK_EQ_INT(ar_spectral_denoiser_capture_noise_profile(den, NULL, 0u), AR_ERR_ZERO_DIMENSION);
        ISO_CHECK_EQ_INT(ar_remove_dc_mean_inplace(NULL, 0u, &mean), AR_OK);
        ISO_CHECK_EQ_DBL(mean, 0.0, 0.0);
        mean = 1.0;
        ISO_CHECK_EQ_INT(ar_remove_dc_mean(NULL, NULL, 0u, &mean), AR_OK);
        ISO_CHECK_EQ_DBL(mean, 0.0, 0.0);
        ISO_CHECK_EQ_INT(ar_estimate_channel_phase_alignment(NULL, NULL, 0u, 4u, &inv, &delay, NULL), AR_ERR_ZERO_DIMENSION);
        ISO_CHECK_EQ_INT(ar_restoration_chain_create(48000.0, 1u, &chain), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_process_block(chain, no_channels, 1u, 0u), AR_OK);
        ISO_CHECK_EQ_INT(ar_restoration_chain_process(chain, no_in, no_channels, 1u, 0u), AR_OK);

        ar_restoration_chain_destroy(&chain);
        ar_spectral_denoiser_destroy(&den);
        ar_declipper_destroy(&clip);
        ar_phase_repair_destroy(&pr);
        ar_deesser_destroy(&ess);
        ar_dehummer_destroy(&hum);
        ar_dc_remover_destroy(&dcr);
        ar_declicker_destroy(&click);
    }

    /* F10: De-Crackle repaired-sample count never exceeds the frame count */
    {
        size_t n = 256u;
        double *x = exact_alloc_doubles(n);
        ar_declicker_config_t cfg = ar_declicker_decrackle_config_default();
        ar_declicker_t *dc = NULL;
        size_t i;
        for (i = 0u; i < n; ++i) {
            x[i] = 0.3 * t_sin(2.0 * T_PI * 440.0 * (double)i / 48000.0);
        }
        for (i = 8u; i < n - 8u; i += 3u) {
            x[i] += ((i % 2u) == 0u) ? 0.5 : -0.5;
        }
        ISO_CHECK_EQ_INT(ar_declicker_create(&cfg, &dc), AR_OK);
        ISO_CHECK_EQ_INT(ar_declicker_process_inplace(dc, x, n), AR_OK);
        ISO_CHECK(ar_declicker_last_repaired_samples(dc) <= n);
        ar_declicker_destroy(&dc);
        free(x);
    }
}
int main(void) {
    test_warrant_ops();
    test_dc_remover_and_mean_subtraction();
    test_dehummer_60hz_and_50hz();
    test_declicker_and_decrackle();
    test_declipper();
    test_deesser();
    test_spectral_denoiser_and_cola();
    test_phase_repair_and_alignment();
    test_restoration_chain_composition();
    test_hostile_cwe20_and_cwe369();
    test_cwe400_limits_aliasing_and_atomic_rollback();
    test_exact_heap_boundary_sizes();
    test_max_input_frames_full_chain();
    test_pbt_poles_hygiene_and_chain_equivalence();
    test_aud03_round1_regressions();
    return ISO_TEST_RESULT();
}

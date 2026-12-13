/*
 * indian_wind_bowed_reed_test.c — Comprehensive C17 tests for IND03
 * (hostile inputs, Zero-CVE, exact-allocation boundaries, sustained 8..384 kHz
 * oscillation, physical accuracy, and SplitMix64 PBT).
 */
#include "indian_wind_bowed_reed.h"
#include "iso_test.h"

#include <float.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define TEST_PI 3.14159265358979323846264338327950288

static double bits_to_double(uint64_t bits) {
    double d = 0.0;
    memcpy(&d, &bits, sizeof(d));
    return d;
}

static uint64_t double_to_bits(double d) {
    uint64_t bits = 0u;
    memcpy(&bits, &d, sizeof(bits));
    return bits;
}

static uint32_t float_to_bits(float f) {
    uint32_t bits = 0u;
    memcpy(&bits, &f, sizeof(bits));
    return bits;
}

static double test_abs(double x) { return x < 0.0 ? -x : x; }

static double test_sqrt(double x) {
    double s = x, f = 1.0, g;
    int i;
    if (x <= 0.0) return 0.0;
    while (s < 0.25) { s *= 4.0; f *= 0.5; }
    while (s >= 4.0) { s *= 0.25; f *= 2.0; }
    g = s >= 1.0 ? s : 1.0;
    for (i = 0; i < 16; ++i) g = 0.5 * (g + s / g);
    return g * f;
}

static void test_sincos(double x, double *so, double *co) {
    double inv_pio2 = 0.63661977236758134307553505349005745;
    double pio2 = 1.57079632679489661923132169163975144;
    double two_pi = 6.28318530717958647692528676655900577;
    double q_raw, r, z, s, c;
    int64_t q;
    int quad;
    if (test_abs(x) > 1e6) {
        int64_t turns = (int64_t)(x / two_pi);
        x -= (double)turns * two_pi;
    }
    q_raw = x * inv_pio2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * 1.57079632673412561417) - (double)q * 6.07710050650619224932e-11;
    if (r > pio2) { r -= pio2; q += 1; }
    else if (r < -pio2) { r += pio2; q -= 1; }
    z = r * r;
    s = r + r * z * (-1.0 / 6.0 + z * (1.0 / 120.0 + z * (-1.0 / 5040.0 + z * (1.0 / 362880.0 - z / 39916800.0))));
    c = 1.0 - 0.5 * z + z * z * (1.0 / 24.0 + z * (-1.0 / 720.0 + z * (1.0 / 40320.0 - z / 3628800.0)));
    quad = (int)(q & 3);
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0: *so = s; *co = c; break;
        case 1: *so = c; *co = -s; break;
        case 2: *so = -s; *co = -c; break;
        default: *so = -c; *co = s; break;
    }
}

static double test_log2(double x) {
    double m = x;
    int k = 0;
    double u, u2, term, sum = 0.0;
    int i;
    while (m < 0.70710678118654752440) { m *= 2.0; --k; }
    while (m >= 1.41421356237309504880) { m *= 0.5; ++k; }
    u = (m - 1.0) / (m + 1.0);
    u2 = u * u;
    term = u;
    for (i = 0; i < 16; ++i) {
        sum += term / (double)(2 * i + 1);
        term *= u2;
    }
    return (double)k + (2.0 * sum) / 0.69314718055994530941723212145817657;
}

static void assert_audio_hygienic(const double *buf, size_t n) {
    size_t i;
    uint64_t neg_zero_bits = UINT64_C(0x8000000000000000);
    for (i = 0u; i < n; ++i) {
        double s = buf[i];
        int finite = (s == s) && ((s - s) == 0.0) && (s <= DBL_MAX) && (s >= -DBL_MAX);
        ISO_CHECK(finite);
        if (finite) {
            ISO_CHECK(s >= -1.0 && s <= 1.0);
            ISO_CHECK(s == 0.0 || test_abs(s) >= IND03_SUBNORMAL_THRESHOLD);
            ISO_CHECK(double_to_bits(s) != neg_zero_bits);
        }
    }
}

static double dft_magnitude_at(const double *samples, size_t n, double freq_hz, double sr) {
    double re = 0.0, im = 0.0;
    double step = 2.0 * TEST_PI * freq_hz / sr;
    size_t i;
    for (i = 0u; i < n; ++i) {
        double s_ang = 0.0, c_ang = 1.0;
        test_sincos(step * (double)i, &s_ang, &c_ang);
        re += samples[i] * c_ang;
        im -= samples[i] * s_ang;
    }
    return test_sqrt(re * re + im * im) / (double)n;
}

static void peak_freq_in_band(const double *samples, size_t n, double sr,
                               double f_min, double f_max, size_t steps,
                               double *best_f_out, double *best_mag_out) {
    double best_f = f_min;
    double best_mag = -1.0;
    size_t i;
    for (i = 0u; i <= steps; ++i) {
        double f = f_min + (f_max - f_min) * ((double)i / (double)steps);
        double mag = dft_magnitude_at(samples, n, f, sr);
        if (mag > best_mag) {
            best_mag = mag;
            best_f = f;
        }
    }
    *best_f_out = best_f;
    *best_mag_out = best_mag;
}

static uint64_t rng_bounded(ind03_splitmix64_t *rng, uint64_t n) {
    uint64_t threshold = (0u - n) % n;
    for (;;) {
        uint64_t x = ind03_splitmix64_next_u64(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static void test_constants_and_splitmix_golden(void) {
    ind03_splitmix64_t rng;
    double ratio = 0.0;
    volatile double v_min_sr = IND03_MIN_SAMPLE_RATE_HZ;
    volatile double v_max_sr = IND03_MAX_SAMPLE_RATE_HZ;
    volatile double v_min_f = IND03_MIN_FREQ_HZ;
    volatile double v_max_f = IND03_MAX_FREQ_HZ;
    volatile double v_ftz = IND03_SUBNORMAL_THRESHOLD;
    volatile double v_pole = IND03_MAX_POLE_RADIUS;
    volatile double v_k = IND03_MAX_BRIDGE_COUPLING;

    ISO_CHECK(v_min_sr == 8000.0);
    ISO_CHECK(v_max_sr == 384000.0);
    ISO_CHECK(v_min_f == 20.0);
    ISO_CHECK(v_max_f == 20000.0);
    ISO_CHECK_EQ_UINT(IND03_MAX_TARAF_STRINGS, 36u);
    ISO_CHECK_EQ_UINT(IND03_MAX_VOICES, 32u);
    ISO_CHECK_EQ_UINT(IND03_MAX_BLOCK_SAMPLES, 4096u);
    ISO_CHECK_EQ_UINT(IND03_MAX_FORMANTS, 16u);
    ISO_CHECK_EQ_UINT(IND03_MAX_MAIN_STRINGS, 3u);
    ISO_CHECK_EQ_UINT(IND03_MAX_DRONE_STOPS, 4u);
    ISO_CHECK_EQ_UINT(IND03_MAX_DELAY_SAMPLES, 24576u);
    ISO_CHECK(v_ftz == 1.0e-30);
    ISO_CHECK(v_pole == 0.9999);
    ISO_CHECK(v_k == 0.98);

    ind03_splitmix64_init(&rng, 0u);
    ISO_CHECK(ind03_splitmix64_next_u64(&rng) == UINT64_C(16294208416658607535));
    ISO_CHECK(ind03_splitmix64_next_u64(&rng) == UINT64_C(7960286522194355700));
    ISO_CHECK(ind03_splitmix64_next_u64(&rng) == UINT64_C(487617019471545679));

    ISO_CHECK_EQ_INT(ind03_cents_to_ratio(1200.0, &ratio), IND03_OK);
    ISO_CHECK(test_abs(ratio - 2.0) < 1e-12);
    ISO_CHECK_EQ_INT(ind03_cents_to_ratio(-1200.0, &ratio), IND03_OK);
    ISO_CHECK(test_abs(ratio - 0.5) < 1e-12);
}

static void test_hostile_non_finites_subnormals_and_bounds(void) {
    double non_finites[3];
    double tiny = 1.0e-35;
    double neg_zero = bits_to_double(UINT64_C(0x8000000000000000));
    double out_d = 0.0;
    float out_f = 0.0f;
    size_t i;

    non_finites[0] = bits_to_double(UINT64_C(0x7FF8000000000000)); /* NaN */
    non_finites[1] = bits_to_double(UINT64_C(0x7FF0000000000000)); /* +Inf */
    non_finites[2] = bits_to_double(UINT64_C(0xFFF0000000000000)); /* -Inf */

    for (i = 0u; i < 3u; ++i) {
        double bad = non_finites[i];
        ind03_bansuri_config_t b_cfg;
        ind03_bansuri_t *b = NULL;
        ind03_shehnai_config_t s_cfg;
        ind03_shehnai_t *s = NULL;
        ind03_harmonium_config_t h_cfg;
        ind03_harmonium_t *h = NULL;
        ind03_sarangi_config_t sar_cfg;
        ind03_sarangi_t *sar = NULL;

        ISO_CHECK_EQ_INT(ind03_flush_denormal(bad, &out_d), IND03_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(ind03_safe_soft_clip(bad, &out_d), IND03_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(ind03_clamp_derived_freq_hz(bad, 48000.0, &out_d), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ind03_clamp_derived_freq_hz(440.0, bad, &out_d), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ind03_validate_sample_rate(bad, &out_d), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ind03_validate_pole_radius(bad, &out_d), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ind03_validate_bridge_coupling(bad, &out_d), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ind03_narrow_f32(bad, &out_f), IND03_ERR_NON_FINITE_INPUT);

        ISO_CHECK_EQ_INT(ind03_bansuri_default_config(48000.0, &b_cfg), IND03_OK);
        b_cfg.breath_pressure = bad;
        ISO_CHECK_EQ_INT(ind03_bansuri_create(&b_cfg, &b), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK(b == NULL);

        ISO_CHECK_EQ_INT(ind03_shehnai_default_config(48000.0, &s_cfg), IND03_OK);
        s_cfg.reed_stiffness = bad;
        ISO_CHECK_EQ_INT(ind03_shehnai_create(&s_cfg, &s), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK(s == NULL);

        ISO_CHECK_EQ_INT(ind03_harmonium_default_config(48000.0, &h_cfg), IND03_OK);
        h_cfg.bellows_capacity = bad;
        ISO_CHECK_EQ_INT(ind03_harmonium_create(&h_cfg, &h), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK(h == NULL);

        ISO_CHECK_EQ_INT(ind03_sarangi_default_config(48000.0, &sar_cfg), IND03_OK);
        sar_cfg.bow_force = bad;
        ISO_CHECK_EQ_INT(ind03_sarangi_create(&sar_cfg, &sar), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK(sar == NULL);
    }

    /* narrow_f32 checks */
    ISO_CHECK_EQ_INT(ind03_narrow_f32(DBL_MAX, &out_f), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_narrow_f32(-DBL_MAX, &out_f), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_narrow_f32(neg_zero, &out_f), IND03_OK);
    ISO_CHECK_EQ_UINT(float_to_bits(out_f), 0u);
    ISO_CHECK_EQ_INT(ind03_narrow_f32(1.0e-42, &out_f), IND03_OK);
    ISO_CHECK_EQ_UINT(float_to_bits(out_f), 0u);

    /* Subnormal rejection in positive validators */
    ISO_CHECK_EQ_INT(ind03_validate_sample_rate(0.0, &out_d), IND03_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(ind03_validate_sample_rate(tiny, &out_d), IND03_ERR_SUBNORMAL_INPUT);

    {
        ind03_bansuri_config_t b_cfg, out_b;
        ind03_shehnai_config_t s_cfg, out_s;
        ind03_sarangi_config_t sar_cfg, out_sar;
        ind03_formant_spec_t f_spec, f_out;

        ind03_bansuri_default_config(48000.0, &b_cfg);
        b_cfg.base_freq_hz = tiny;
        ISO_CHECK_EQ_INT(ind03_bansuri_config_validate(&b_cfg, &out_b), IND03_ERR_SUBNORMAL_INPUT);

        ind03_shehnai_default_config(48000.0, &s_cfg);
        s_cfg.reed_stiffness = tiny;
        ISO_CHECK_EQ_INT(ind03_shehnai_config_validate(&s_cfg, &out_s), IND03_ERR_SUBNORMAL_INPUT);

        f_spec.freq_hz = tiny;
        f_spec.bandwidth_hz = 100.0;
        f_spec.gain = 1.0;
        ISO_CHECK_EQ_INT(ind03_formant_spec_validate(&f_spec, 48000.0, &f_out), IND03_ERR_SUBNORMAL_INPUT);

        /* Canonicalize -0.0 and < 1e-30 to +0.0 */
        ind03_bansuri_default_config(48000.0, &b_cfg);
        b_cfg.breath_pressure = neg_zero;
        b_cfg.breath_noise_level = tiny;
        b_cfg.bore_damping = neg_zero;
        b_cfg.meend_glide_seconds = tiny;
        b_cfg.gamaka_rate_hz = neg_zero;
        b_cfg.gamaka_depth_cents = tiny;
        ISO_CHECK_EQ_INT(ind03_bansuri_config_validate(&b_cfg, &out_b), IND03_OK);
        ISO_CHECK(double_to_bits(out_b.breath_pressure) == 0u);
        ISO_CHECK(double_to_bits(out_b.breath_noise_level) == 0u);
        ISO_CHECK(double_to_bits(out_b.bore_damping) == 0u);
        ISO_CHECK(double_to_bits(out_b.meend_glide_seconds) == 0u);
        ISO_CHECK(double_to_bits(out_b.gamaka_rate_hz) == 0u);
        ISO_CHECK(double_to_bits(out_b.gamaka_depth_cents) == 0u);

        ind03_sarangi_default_config(48000.0, &sar_cfg);
        sar_cfg.bow_velocity = neg_zero;
        sar_cfg.bridge_coupling = tiny;
        sar_cfg.taraf_strings[0].coupling = -tiny;
        ISO_CHECK_EQ_INT(ind03_sarangi_config_validate(&sar_cfg, &out_sar), IND03_OK);
        ISO_CHECK(double_to_bits(out_sar.bow_velocity) == 0u);
        ISO_CHECK(double_to_bits(out_sar.bridge_coupling) == 0u);
        ISO_CHECK(double_to_bits(out_sar.taraf_strings[0].coupling) == 0u);
    }

    /* Strict bounds, passive poles, CWE-400 limits */
    ISO_CHECK_EQ_INT(ind03_validate_sample_rate(7999.99, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_sample_rate(384000.01, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_sample_rate(8000.0, &out_d), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_validate_sample_rate(384000.0, &out_d), IND03_OK);

    ISO_CHECK_EQ_INT(ind03_validate_pole_radius(1.0, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_pole_radius(-1.0, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_pole_radius(IND03_MAX_POLE_RADIUS + 0.00005, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_bridge_coupling(1.0, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_bridge_coupling(-1.0, &out_d), IND03_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind03_validate_bridge_coupling(IND03_MAX_BRIDGE_COUPLING + 0.001, &out_d), IND03_ERR_OUT_OF_RANGE);

    {
        ind03_formant_spec_t specs[IND03_MAX_FORMANTS + 1u];
        ind03_formant_bank_t *fb = NULL;
        for (i = 0u; i < IND03_MAX_FORMANTS + 1u; ++i) {
            specs[i].freq_hz = 400.0;
            specs[i].bandwidth_hz = 100.0;
            specs[i].gain = 1.0;
        }
        ISO_CHECK_EQ_INT(ind03_formant_bank_create(specs, IND03_MAX_FORMANTS + 1u, 48000.0, &fb),
                         IND03_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(fb == NULL);
    }

    {
        ind03_sarangi_config_t sar_cfg;
        ind03_sarangi_t *sar = NULL;
        ind03_sarangi_default_config(48000.0, &sar_cfg);
        sar_cfg.taraf_count = IND03_MAX_TARAF_STRINGS + 1u;
        ISO_CHECK_EQ_INT(ind03_sarangi_create(&sar_cfg, &sar), IND03_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(sar == NULL);
    }

    /* Enum domain validation */
    {
        ind03_harmonium_config_t h_cfg;
        ind03_harmonium_t *h = NULL;
        ind03_harmonium_default_config(48000.0, &h_cfg);
        h_cfg.tuning = (ind03_tuning_system_t)99;
        ISO_CHECK_EQ_INT(ind03_harmonium_create(&h_cfg, &h), IND03_ERR_OUT_OF_RANGE);
        ind03_harmonium_default_config(48000.0, &h_cfg);
        h_cfg.reed_mode = (ind03_reed_bank_mode_t)99;
        ISO_CHECK_EQ_INT(ind03_harmonium_create(&h_cfg, &h), IND03_ERR_OUT_OF_RANGE);
    }

    /* Derived frequency clamping */
    ISO_CHECK_EQ_INT(ind03_clamp_derived_freq_hz(50000.0, 8000.0, &out_d), IND03_OK);
    ISO_CHECK(out_d == 3600.0);
    ISO_CHECK_EQ_INT(ind03_clamp_derived_freq_hz(2.0, 8000.0, &out_d), IND03_OK);
    ISO_CHECK(out_d == IND03_MIN_FREQ_HZ);
    ISO_CHECK_EQ_INT(ind03_clamp_derived_freq_hz(50000.0, 192000.0, &out_d), IND03_OK);
    ISO_CHECK(out_d == IND03_MAX_FREQ_HZ);
}

static void test_exact_allocation_boundaries_and_null_guards(void) {
    ind03_bansuri_config_t b_cfg;
    ind03_shehnai_config_t s_cfg;
    ind03_harmonium_config_t h_cfg;
    ind03_sarangi_config_t sar_cfg;
    ind03_bansuri_t *b = NULL;
    ind03_shehnai_t *s = NULL;
    ind03_harmonium_t *h = NULL;
    ind03_sarangi_t *sar = NULL;
    double *exact_1_out = (double *)malloc(1u * sizeof(double));
    ind03_formant_spec_t *exact_1_spec = (ind03_formant_spec_t *)malloc(1u * sizeof(ind03_formant_spec_t));
    ind03_taraf_string_config_t *exact_1_taraf =
        (ind03_taraf_string_config_t *)malloc(1u * sizeof(ind03_taraf_string_config_t));
    ind03_formant_bank_t *fb = NULL;
    double *oversized = (double *)calloc(IND03_MAX_BLOCK_SAMPLES + 1u, sizeof(double));

    ISO_CHECK(exact_1_out != NULL && exact_1_spec != NULL && exact_1_taraf != NULL && oversized != NULL);
    exact_1_out[0] = 0.0;
    exact_1_spec[0].freq_hz = 600.0;
    exact_1_spec[0].bandwidth_hz = 100.0;
    exact_1_spec[0].gain = 1.0;
    exact_1_taraf[0].freq_hz = 261.63;
    exact_1_taraf[0].damping = 0.1;
    exact_1_taraf[0].coupling = 0.7;

    ind03_bansuri_default_config(48000.0, &b_cfg);
    ind03_shehnai_default_config(48000.0, &s_cfg);
    ind03_harmonium_default_config(48000.0, &h_cfg);
    ind03_sarangi_default_config(48000.0, &sar_cfg);

    ISO_CHECK_EQ_INT(ind03_bansuri_create(&b_cfg, &b), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_shehnai_create(&s_cfg, &s), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_harmonium_create(&h_cfg, &h), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_sarangi_create(&sar_cfg, &sar), IND03_OK);

    /* Exact 1-element heap boundary tests (ASan detects any OOB read/write) */
    ISO_CHECK_EQ_INT(ind03_formant_bank_create(exact_1_spec, 1u, 48000.0, &fb), IND03_OK);
    ISO_CHECK_EQ_UINT(ind03_formant_bank_len(fb), 1u);
    ind03_formant_bank_destroy(&fb);
    ind03_formant_bank_destroy(&fb);
    ISO_CHECK(fb == NULL);

    /* Oversized count must fail BEFORE scanning exact_1_spec */
    ISO_CHECK_EQ_INT(ind03_formant_bank_create(exact_1_spec, IND03_MAX_FORMANTS + 1u, 48000.0, &fb),
                     IND03_ERR_LIMIT_EXCEEDED);
    ISO_CHECK(fb == NULL);

    ISO_CHECK_EQ_INT(ind03_sarangi_set_taraf_strings(sar, exact_1_taraf, 1u), IND03_OK);
    ISO_CHECK_EQ_UINT(ind03_sarangi_taraf_count(sar), 1u);
    ISO_CHECK_EQ_INT(ind03_sarangi_set_taraf_strings(sar, exact_1_taraf, IND03_MAX_TARAF_STRINGS + 1u),
                     IND03_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_UINT(ind03_sarangi_taraf_count(sar), 1u);

    ISO_CHECK_EQ_INT(ind03_bansuri_render_block(b, exact_1_out, 1u), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_shehnai_render_block(s, exact_1_out, 1u), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_harmonium_render_block(h, exact_1_out, 1u), IND03_OK);
    ISO_CHECK_EQ_INT(ind03_sarangi_render_block(sar, exact_1_out, 1u), IND03_OK);

    /* Null & limit checks before indexing */
    ISO_CHECK_EQ_INT(ind03_bansuri_render_block(b, NULL, 0u), IND03_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(ind03_bansuri_render_block(b, exact_1_out, IND03_MAX_BLOCK_SAMPLES + 1u),
                     IND03_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(ind03_shehnai_render_block(s, oversized, IND03_MAX_BLOCK_SAMPLES + 1u),
                     IND03_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(ind03_harmonium_render_block(h, oversized, IND03_MAX_BLOCK_SAMPLES + 1u),
                     IND03_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(ind03_sarangi_render_block(sar, oversized, IND03_MAX_BLOCK_SAMPLES + 1u),
                     IND03_ERR_LIMIT_EXCEEDED);

    /* Idempotent destroy */
    ind03_bansuri_destroy(&b);
    ind03_bansuri_destroy(&b);
    ISO_CHECK(b == NULL);
    ind03_shehnai_destroy(&s);
    ind03_shehnai_destroy(&s);
    ISO_CHECK(s == NULL);
    ind03_harmonium_destroy(&h);
    ind03_harmonium_destroy(&h);
    ISO_CHECK(h == NULL);
    ind03_sarangi_destroy(&sar);
    ind03_sarangi_destroy(&sar);
    ISO_CHECK(sar == NULL);

    free(exact_1_out);
    free(exact_1_spec);
    free(exact_1_taraf);
    free(oversized);
}

static void test_transactional_rollback_and_dc_filters(void) {
    double nan_v = bits_to_double(UINT64_C(0x7FF8000000000000));
    double inf_v = bits_to_double(UINT64_C(0x7FF0000000000000));
    double *out1 = (double *)calloc(256u, sizeof(double));
    double *out2 = (double *)calloc(256u, sizeof(double));
    size_t i;

    /* Bansuri rollback */
    {
        ind03_bansuri_config_t cfg;
        ind03_bansuri_t *b1 = NULL, *b2 = NULL;
        ind03_bansuri_default_config(48000.0, &cfg);
        ind03_bansuri_create(&cfg, &b1);
        ind03_bansuri_create(&cfg, &b2);
        ISO_CHECK(ind03_bansuri_set_breath_pressure(b1, nan_v) != IND03_OK);
        ISO_CHECK(ind03_bansuri_set_target_frequency(b1, 50000.0) != IND03_OK);
        ISO_CHECK(ind03_bansuri_set_meend_cents(b1, 10000.0) != IND03_OK);
        ISO_CHECK(ind03_bansuri_set_gamaka(b1, -1.0, 10.0) != IND03_OK);
        ISO_CHECK(ind03_bansuri_trigger_murki(b1, 10.0, 1.0e-35) != IND03_OK);
        ISO_CHECK(ind03_bansuri_equals(b1, b2) == 1);
        ind03_bansuri_render_block(b1, out1, 256u);
        ind03_bansuri_render_block(b2, out2, 256u);
        for (i = 0u; i < 256u; ++i) ISO_CHECK(out1[i] == out2[i]);
        ind03_bansuri_destroy(&b1);
        ind03_bansuri_destroy(&b2);
    }

    /* Harmonium rollback */
    {
        ind03_harmonium_config_t cfg;
        ind03_harmonium_t *h1 = NULL, *h2 = NULL;
        ind03_drone_stop_t ds;
        ind03_harmonium_default_config(48000.0, &cfg);
        ind03_harmonium_create(&cfg, &h1);
        ind03_harmonium_create(&cfg, &h2);
        ind03_harmonium_pump_bellows(h1, 0.9);
        ind03_harmonium_pump_bellows(h2, 0.9);
        ISO_CHECK(ind03_harmonium_note_on(h1, 22u, 0, 0.8) != IND03_OK);
        ISO_CHECK(ind03_harmonium_note_on(h1, 0u, 0, inf_v) != IND03_OK);
        ISO_CHECK(ind03_harmonium_set_reed_bank(h1, IND03_REED_TRIPLE, 100.0, 1) != IND03_OK);
        ds.enabled = 1; ds.degree = 0u; ds.octave_offset = 0; ds.gain = 0.5;
        ISO_CHECK(ind03_harmonium_set_drone_stop(h1, IND03_MAX_DRONE_STOPS, &ds) != IND03_OK);
        ISO_CHECK(ind03_harmonium_equals(h1, h2) == 1);
        ind03_harmonium_render_block(h1, out1, 256u);
        ind03_harmonium_render_block(h2, out2, 256u);
        for (i = 0u; i < 256u; ++i) ISO_CHECK(out1[i] == out2[i]);
        ind03_harmonium_destroy(&h1);
        ind03_harmonium_destroy(&h2);
    }

    /* Sarangi rollback */
    {
        ind03_sarangi_config_t cfg;
        ind03_sarangi_t *s1 = NULL, *s2 = NULL;
        ind03_taraf_string_config_t too_many[IND03_MAX_TARAF_STRINGS + 1u];
        ind03_sarangi_default_config(48000.0, &cfg);
        ind03_sarangi_create(&cfg, &s1);
        ind03_sarangi_create(&cfg, &s2);
        ISO_CHECK(ind03_sarangi_select_main_string(s1, 3u) != IND03_OK);
        ISO_CHECK(ind03_sarangi_set_bow(s1, 0.5, nan_v) != IND03_OK);
        ISO_CHECK(ind03_sarangi_set_bridge_coupling(s1, 1.0) != IND03_OK);
        for (i = 0u; i < IND03_MAX_TARAF_STRINGS + 1u; ++i) {
            too_many[i].freq_hz = 220.0;
            too_many[i].damping = 0.1;
            too_many[i].coupling = 0.5;
        }
        ISO_CHECK(ind03_sarangi_set_taraf_strings(s1, too_many, IND03_MAX_TARAF_STRINGS + 1u) != IND03_OK);
        ISO_CHECK(ind03_sarangi_equals(s1, s2) == 1);
        ind03_sarangi_render_block(s1, out1, 256u);
        ind03_sarangi_render_block(s2, out2, 256u);
        for (i = 0u; i < 256u; ++i) ISO_CHECK(out1[i] == out2[i]);
        ind03_sarangi_destroy(&s1);
        ind03_sarangi_destroy(&s2);
    }

    /* DC-preserving OnePoleLoss & zero-DC FormantFilter */
    {
        ind03_one_pole_loss_t loss;
        ind03_formant_spec_t spec;
        ind03_formant_filter_t flt;
        double y = 0.0, fy = 0.0;
        ISO_CHECK_EQ_INT(ind03_one_pole_loss_init(&loss, 0.9), IND03_OK);
        for (i = 0u; i < 500u; ++i) ind03_one_pole_loss_process(&loss, 0.5, &y);
        ISO_CHECK(test_abs(y - 0.5) < 1e-10);

        spec.freq_hz = 1000.0; spec.bandwidth_hz = 120.0; spec.gain = 1.5;
        ISO_CHECK_EQ_INT(ind03_formant_filter_init(&flt, &spec, 48000.0), IND03_OK);
        ISO_CHECK(ind03_formant_filter_pole_radius(&flt) < 1.0);
        for (i = 0u; i < 6000u; ++i) ind03_formant_filter_process(&flt, 0.5, &fy);
        ISO_CHECK(test_abs(fy) < 1e-12);
    }

    free(out1);
    free(out2);
}

static void test_instruments_musical_and_physical_behavior(void) {
    double *buf1 = (double *)calloc(IND03_MAX_BLOCK_SAMPLES, sizeof(double));
    double *buf2 = (double *)calloc(IND03_MAX_BLOCK_SAMPLES, sizeof(double));
    size_t i;

    /* 1. Bansuri oscillation, meend, murki, clone & reset determinism */
    {
        ind03_bansuri_config_t cfg;
        ind03_bansuri_t *b1 = NULL, *b2 = NULL;
        double e = 0.0, target = 0.0;
        ind03_bansuri_default_config(48000.0, &cfg);
        ind03_bansuri_create(&cfg, &b1);
        ind03_bansuri_render_block(b1, buf1, 1024u);
        assert_audio_hygienic(buf1, 1024u);
        for (i = 0u; i < 1024u; ++i) e += buf1[i] * buf1[i];
        ISO_CHECK(e > 0.1);

        ind03_bansuri_set_meend_cents(b1, 200.0);
        ind03_bansuri_trigger_murki(b1, 150.0, 0.04);
        ind03_bansuri_render_block(b1, buf1, 1024u);
        assert_audio_hygienic(buf1, 1024u);
        ind03_bansuri_target_frequency_hz(b1, &target);
        ISO_CHECK(target > 360.0 && target < 380.0);

        ind03_bansuri_clone(b1, &b2);
        ISO_CHECK(ind03_bansuri_equals(b1, b2) == 1);
        ind03_bansuri_render_block(b1, buf1, 256u);
        ind03_bansuri_render_block(b2, buf2, 256u);
        for (i = 0u; i < 256u; ++i) ISO_CHECK(buf1[i] == buf2[i]);

        ind03_bansuri_reset(b1);
        ind03_bansuri_reset(b2);
        ISO_CHECK(ind03_bansuri_equals(b1, b2) == 1);
        ind03_bansuri_destroy(&b1);
        ind03_bansuri_destroy(&b2);
    }

    /* 2. Shehnai */
    {
        ind03_shehnai_config_t cfg;
        ind03_shehnai_t *s = NULL;
        double e = 0.0;
        ind03_shehnai_default_config(48000.0, &cfg);
        ind03_shehnai_create(&cfg, &s);
        ISO_CHECK_EQ_UINT(ind03_shehnai_formant_count(s), 4u);
        ind03_shehnai_render_block(s, buf1, 2048u);
        ind03_shehnai_render_block(s, buf1, 2048u);
        assert_audio_hygienic(buf1, 2048u);
        for (i = 0u; i < 2048u; ++i) e += buf1[i] * buf1[i];
        ISO_CHECK(e > 0.1);
        ISO_CHECK_EQ_INT(ind03_shehnai_set_target_frequency(s, 392.0), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_shehnai_set_gamaka(s, 7.0, 25.0), IND03_OK);
        ind03_shehnai_render_block(s, buf1, 2048u);
        assert_audio_hygienic(buf1, 2048u);
        ind03_shehnai_destroy(&s);
    }

    /* 3. Harmonium 22-Shruti vs 12-TET, bellows decay, polyphony & set_tuning pruning */
    {
        ind03_harmonium_config_t cfg;
        ind03_harmonium_t *h = NULL;
        double f_shruti = 0.0, f_tet = 0.0, p1 = 0.0;
        ind03_drone_stop_t ds;
        int oct;
        uint8_t deg;

        ind03_harmonium_default_config(48000.0, &cfg);
        ind03_harmonium_create(&cfg, &h);
        ind03_harmonium_tuning_freq_hz(h, 7u, 0, &f_shruti);
        ind03_harmonium_set_tuning(h, IND03_TUNING_TWELVE_TET);
        ind03_harmonium_tuning_freq_hz(h, 4u, 0, &f_tet);
        ISO_CHECK(test_abs(f_shruti * 4.0 / 5.0 - 261.6255653005986) < 1e-6);
        ISO_CHECK(test_abs(f_tet - f_shruti) > 1.5);

        ind03_harmonium_set_tuning(h, IND03_TUNING_SHRUTI22);
        ind03_harmonium_pump_bellows(h, 1.0);
        ind03_harmonium_note_on(h, 0u, 0, 0.9);
        ind03_harmonium_note_on(h, 13u, 0, 0.8);
        ds.enabled = 1; ds.degree = 0u; ds.octave_offset = -1; ds.gain = 0.5;
        ind03_harmonium_set_drone_stop(h, 0u, &ds);
        ind03_harmonium_render_block(h, buf1, 512u);
        assert_audio_hygienic(buf1, 512u);
        p1 = ind03_harmonium_bellows_pressure(h);
        ISO_CHECK(p1 > 0.5 && p1 < 1.0);
        for (i = 0u; i < 20u; ++i) {
            ind03_harmonium_render_block(h, buf2, IND03_MAX_BLOCK_SAMPLES);
            assert_audio_hygienic(buf2, IND03_MAX_BLOCK_SAMPLES);
        }
        ISO_CHECK(ind03_harmonium_bellows_pressure(h) < p1 * 0.4);

        /* Polyphony cap & set_tuning pruning */
        ind03_harmonium_reset(h);
        ind03_harmonium_set_pump_rate(h, 2.0);
        ind03_harmonium_pump_bellows(h, 1.0);
        for (oct = -1; oct <= 1; ++oct) {
            for (deg = 0u; deg < 22u; ++deg) {
                ind03_harmonium_note_on(h, deg, (int8_t)oct, 0.8);
            }
        }
        ISO_CHECK_EQ_UINT(ind03_harmonium_active_voice_count(h), IND03_MAX_VOICES);

        ind03_harmonium_reset(h);
        ind03_harmonium_pump_bellows(h, 1.0);
        ind03_harmonium_note_on(h, 7u, 0, 0.8);
        ind03_harmonium_note_on(h, 21u, 0, 0.9);
        ds.enabled = 1; ds.degree = 21u; ds.octave_offset = 0; ds.gain = 0.8;
        ind03_harmonium_set_drone_stop(h, 0u, &ds);
        ds.degree = 7u; ds.gain = 0.6;
        ind03_harmonium_set_drone_stop(h, 1u, &ds);
        ind03_harmonium_set_tuning(h, IND03_TUNING_TWELVE_TET);
        ISO_CHECK_EQ_UINT(ind03_harmonium_active_voice_count(h), 1u);
        ind03_harmonium_drone_stop(h, 0u, &ds);
        ISO_CHECK(ds.enabled == 0 && ds.degree < 12u);
        ind03_harmonium_drone_stop(h, 1u, &ds);
        ISO_CHECK(ds.enabled == 1 && ds.degree == 7u);
        ind03_harmonium_destroy(&h);
    }

    /* 4. Sarangi sympathetic taraf resonance & passive decay */
    {
        ind03_sarangi_config_t cfg;
        ind03_sarangi_t *sar = NULL;
        double match_acc = 0.0, mismatch_acc = 0.0;
        double rms_a = 0.0, rms_b = 0.0;
        size_t iter;

        ind03_sarangi_default_config(48000.0, &cfg);
        cfg.gamaka_depth_cents = 0.0;
        cfg.taraf_count = 2u;
        cfg.taraf_strings[0].freq_hz = cfg.main_string_freqs_hz[0];
        cfg.taraf_strings[0].damping = 0.05;
        cfg.taraf_strings[0].coupling = 0.85;
        cfg.taraf_strings[1].freq_hz = 371.0;
        cfg.taraf_strings[1].damping = 0.05;
        cfg.taraf_strings[1].coupling = 0.85;
        ind03_sarangi_create(&cfg, &sar);

        for (iter = 0u; iter < 16u; ++iter) {
            for (i = 0u; i < 2048u; ++i) {
                double amp = 0.0;
                ind03_sarangi_process_sample(sar, &buf1[i]);
                if (iter >= 12u) {
                    ind03_sarangi_taraf_wave_amplitude(sar, 0u, &amp);
                    match_acc += amp;
                    ind03_sarangi_taraf_wave_amplitude(sar, 1u, &amp);
                    mismatch_acc += amp;
                }
            }
            assert_audio_hygienic(buf1, 2048u);
        }
        ISO_CHECK(match_acc > mismatch_acc * 4.0);

        ind03_sarangi_set_bow(sar, 0.0, 0.0);
        ind03_sarangi_render_block(sar, buf1, 2048u);
        for (i = 0u; i < 8u; ++i) {
            ind03_sarangi_render_block(sar, buf2, 2048u);
        }
        for (i = 0u; i < 2048u; ++i) {
            rms_a += buf1[i] * buf1[i];
            rms_b += buf2[i] * buf2[i];
        }
        ISO_CHECK(rms_b < rms_a);
        ind03_sarangi_destroy(&sar);
    }

    free(buf1);
    free(buf2);
}

static void test_sustained_oscillation_8_to_384_khz(void) {
    static const double rates[6] = {8000.0, 44100.0, 48000.0, 96000.0, 192000.0, 384000.0};
    double *tmp = (double *)calloc(IND03_MAX_BLOCK_SAMPLES, sizeof(double));
    double *meas = (double *)calloc(IND03_MAX_BLOCK_SAMPLES * 4u, sizeof(double));
    size_t r_idx;

    for (r_idx = 0u; r_idx < 6u; ++r_idx) {
        double sr = rates[r_idx];
        size_t warmup_samples = (size_t)(sr * 0.55);
        size_t measure_blocks = (sr > 96000.0) ? 4u : 1u;
        size_t measure_len = IND03_MAX_BLOCK_SAMPLES * measure_blocks;
        size_t rem, i;

        /* 1. Bansuri sustained oscillation & pitch accuracy */
        {
            ind03_bansuri_config_t b_cfg;
            ind03_bansuri_t *b = NULL;
            double sum_sq = 0.0, rms, peak_f = 0.0, peak_mag = 0.0, cents;
            ind03_bansuri_default_config(sr, &b_cfg);
            b_cfg.breath_noise_level = 0.0;
            b_cfg.gamaka_depth_cents = 0.0;
            ind03_bansuri_create(&b_cfg, &b);

            rem = warmup_samples;
            while (rem > 0u) {
                size_t n = rem < IND03_MAX_BLOCK_SAMPLES ? rem : IND03_MAX_BLOCK_SAMPLES;
                ind03_bansuri_render_block(b, tmp, n);
                rem -= n;
            }
            for (i = 0u; i < measure_blocks; ++i) {
                ind03_bansuri_render_block(b, meas + i * IND03_MAX_BLOCK_SAMPLES, IND03_MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas, measure_len);
            for (i = 0u; i < measure_len; ++i) sum_sq += meas[i] * meas[i];
            rms = test_sqrt(sum_sq / (double)measure_len);
            ISO_CHECK(rms > 0.05);
            peak_freq_in_band(meas, measure_len, sr, b_cfg.base_freq_hz * 0.7,
                              b_cfg.base_freq_hz * 1.3, 120u, &peak_f, &peak_mag);
            cents = test_abs(1200.0 * test_log2(peak_f / b_cfg.base_freq_hz));
            ISO_CHECK(cents <= 30.0);
            ind03_bansuri_destroy(&b);
        }

        /* 2. Shehnai sustained oscillation & pitch accuracy */
        {
            ind03_shehnai_config_t s_cfg;
            ind03_shehnai_t *s = NULL;
            double sum_sq = 0.0, rms, peak_f = 0.0, peak_mag = 0.0, cents;
            ind03_shehnai_default_config(sr, &s_cfg);
            s_cfg.gamaka_depth_cents = 0.0;
            ind03_shehnai_create(&s_cfg, &s);

            rem = warmup_samples;
            while (rem > 0u) {
                size_t n = rem < IND03_MAX_BLOCK_SAMPLES ? rem : IND03_MAX_BLOCK_SAMPLES;
                ind03_shehnai_render_block(s, tmp, n);
                rem -= n;
            }
            for (i = 0u; i < measure_blocks; ++i) {
                ind03_shehnai_render_block(s, meas + i * IND03_MAX_BLOCK_SAMPLES, IND03_MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas, measure_len);
            for (i = 0u; i < measure_len; ++i) sum_sq += meas[i] * meas[i];
            rms = test_sqrt(sum_sq / (double)measure_len);
            ISO_CHECK(rms > 0.05);
            peak_freq_in_band(meas, measure_len, sr, s_cfg.base_freq_hz * 0.7,
                              s_cfg.base_freq_hz * 1.3, 120u, &peak_f, &peak_mag);
            cents = test_abs(1200.0 * test_log2(peak_f / s_cfg.base_freq_hz));
            ISO_CHECK(cents <= 30.0);
            ind03_shehnai_destroy(&s);
        }

        /* 3. Sarangi sustained oscillation across 8..=384 kHz + f0 dominance over 2*f0 */
        {
            ind03_sarangi_config_t sar_cfg;
            ind03_sarangi_t *sar = NULL;
            double f0, sum_sq = 0.0, rms, mag_f0, mag_2f0, peak_f = 0.0, peak_mag = 0.0, cents;
            ind03_sarangi_default_config(sr, &sar_cfg);
            sar_cfg.gamaka_depth_cents = 0.0;
            f0 = sar_cfg.main_string_freqs_hz[0];
            ind03_sarangi_create(&sar_cfg, &sar);

            rem = warmup_samples;
            while (rem > 0u) {
                size_t n = rem < IND03_MAX_BLOCK_SAMPLES ? rem : IND03_MAX_BLOCK_SAMPLES;
                ind03_sarangi_render_block(sar, tmp, n);
                rem -= n;
            }
            for (i = 0u; i < measure_blocks; ++i) {
                ind03_sarangi_render_block(sar, meas + i * IND03_MAX_BLOCK_SAMPLES, IND03_MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas, measure_len);
            for (i = 0u; i < measure_len; ++i) sum_sq += meas[i] * meas[i];
            rms = test_sqrt(sum_sq / (double)measure_len);
            ISO_CHECK(rms > 0.01);
            mag_f0 = dft_magnitude_at(meas, measure_len, f0, sr);
            mag_2f0 = dft_magnitude_at(meas, measure_len, 2.0 * f0, sr);
            ISO_CHECK(mag_f0 > mag_2f0);
            peak_freq_in_band(meas, measure_len, sr, f0 * 0.7, f0 * 1.3, 120u, &peak_f, &peak_mag);
            cents = test_abs(1200.0 * test_log2(peak_f / f0));
            ISO_CHECK(cents <= 25.0);
            ind03_sarangi_destroy(&sar);
        }

        /* 4. Harmonium sustained oscillation & pitch accuracy across 8..=384 kHz */
        {
            ind03_harmonium_config_t h_cfg;
            ind03_harmonium_t *h = NULL;
            double f0, sum_sq = 0.0, rms, peak_f = 0.0, peak_mag = 0.0, cents;
            ind03_harmonium_default_config(sr, &h_cfg);
            f0 = h_cfg.sa_freq_hz;
            ISO_CHECK_EQ_INT(ind03_harmonium_create(&h_cfg, &h), IND03_OK);
            ISO_CHECK_EQ_INT(ind03_harmonium_set_pump_rate(h, 2.0), IND03_OK);
            ISO_CHECK_EQ_INT(ind03_harmonium_pump_bellows(h, 1.0), IND03_OK);
            ISO_CHECK_EQ_INT(ind03_harmonium_note_on(h, 0u, 0, 0.9), IND03_OK);

            rem = warmup_samples;
            while (rem > 0u) {
                size_t n = rem < IND03_MAX_BLOCK_SAMPLES ? rem : IND03_MAX_BLOCK_SAMPLES;
                ind03_harmonium_render_block(h, tmp, n);
                rem -= n;
            }
            for (i = 0u; i < measure_blocks; ++i) {
                ind03_harmonium_render_block(h, meas + i * IND03_MAX_BLOCK_SAMPLES, IND03_MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas, measure_len);
            for (i = 0u; i < measure_len; ++i) sum_sq += meas[i] * meas[i];
            rms = test_sqrt(sum_sq / (double)measure_len);
            ISO_CHECK(rms > 0.05);
            peak_freq_in_band(meas, measure_len, sr, f0 * 0.7, f0 * 1.3, 120u, &peak_f, &peak_mag);
            cents = test_abs(1200.0 * test_log2(peak_f / f0));
            ISO_CHECK(cents <= 30.0);
            ind03_harmonium_destroy(&h);
        }
    }

    free(tmp);
    free(meas);
}

static void test_pbt_randomized_instruments(void) {
    static const double sample_rates[6] = {8000.0, 22050.0, 44100.0, 48000.0, 96000.0, 192000.0};
    ind03_splitmix64_t rng;
    double *buf1 = (double *)calloc(2048u, sizeof(double));
    double *buf2 = (double *)calloc(2048u, sizeof(double));
    int iter;
    size_t i;

    ind03_splitmix64_init(&rng, UINT64_C(0x13D0000100020003));
    for (iter = 0; iter < 25; ++iter) {
        double sr = sample_rates[rng_bounded(&rng, 6u)];
        double max_f = sr * 0.35 < 2000.0 ? sr * 0.35 : 2000.0;
        double freq = 110.0 + ind03_splitmix64_next_unit(&rng) * (max_f - 110.0);

        ind03_bansuri_config_t b_cfg;
        ind03_bansuri_t *b1 = NULL, *b2 = NULL;
        double bend = (ind03_splitmix64_next_unit(&rng) - 0.5) * 800.0;
        ind03_bansuri_default_config(sr, &b_cfg);
        b_cfg.base_freq_hz = freq;
        b_cfg.breath_pressure = 0.2 + ind03_splitmix64_next_unit(&rng) * 1.1;
        b_cfg.breath_noise_level = ind03_splitmix64_next_unit(&rng) * 0.25;
        b_cfg.bore_damping = ind03_splitmix64_next_unit(&rng) * 0.9;
        b_cfg.seed = ind03_splitmix64_next_u64(&rng);
        ISO_CHECK_EQ_INT(ind03_bansuri_create(&b_cfg, &b1), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_bansuri_create(&b_cfg, &b2), IND03_OK);
        ind03_bansuri_set_meend_cents(b1, bend);
        ind03_bansuri_set_meend_cents(b2, bend);
        ind03_bansuri_render_block(b1, buf1, 256u);
        ind03_bansuri_render_block(b2, buf2, 256u);
        for (i = 0u; i < 256u; ++i) ISO_CHECK(buf1[i] == buf2[i]);
        assert_audio_hygienic(buf1, 256u);
        ind03_bansuri_destroy(&b1);
        ind03_bansuri_destroy(&b2);

        ind03_shehnai_config_t s_cfg;
        ind03_shehnai_t *s1 = NULL, *s2 = NULL;
        ind03_shehnai_default_config(sr, &s_cfg);
        s_cfg.base_freq_hz = freq;
        s_cfg.breath_pressure = 0.3 + ind03_splitmix64_next_unit(&rng) * 1.0;
        s_cfg.reed_stiffness = 0.1 + ind03_splitmix64_next_unit(&rng) * 0.8;
        s_cfg.nasal_mix = ind03_splitmix64_next_unit(&rng);
        s_cfg.seed = ind03_splitmix64_next_u64(&rng);
        ISO_CHECK_EQ_INT(ind03_shehnai_create(&s_cfg, &s1), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_shehnai_create(&s_cfg, &s2), IND03_OK);
        ind03_shehnai_set_meend_cents(s1, bend * 0.75);
        ind03_shehnai_set_meend_cents(s2, bend * 0.75);
        ind03_shehnai_render_block(s1, buf1, 256u);
        ind03_shehnai_render_block(s2, buf2, 256u);
        for (i = 0u; i < 256u; ++i) ISO_CHECK(buf1[i] == buf2[i]);
        assert_audio_hygienic(buf1, 256u);
        ind03_shehnai_destroy(&s1);
        ind03_shehnai_destroy(&s2);
    }

    /* Harmonium & Sarangi PBT */
    for (iter = 0; iter < 20; ++iter) {
        double sr = 16000.0 + ind03_splitmix64_next_unit(&rng) * 80000.0;
        ind03_harmonium_config_t h_cfg;
        ind03_harmonium_t *h = NULL;
        ind03_sarangi_config_t sar_cfg;
        ind03_sarangi_t *sar = NULL;
        size_t n_taraf, notes;
        double max_tf, e_early = 0.0, e_late = 0.0;

        ind03_harmonium_default_config(sr, &h_cfg);
        h_cfg.tuning = (rng_bounded(&rng, 2u) == 0u) ? IND03_TUNING_SHRUTI22 : IND03_TUNING_TWELVE_TET;
        h_cfg.reed_mode = (ind03_reed_bank_mode_t)rng_bounded(&rng, 3u);
        h_cfg.reed_detune_cents = ind03_splitmix64_next_unit(&rng) * 15.0;
        h_cfg.octave_coupler = (rng_bounded(&rng, 2u) == 1u) ? 1 : 0;
        ISO_CHECK_EQ_INT(ind03_harmonium_create(&h_cfg, &h), IND03_OK);
        ind03_harmonium_set_pump_rate(h, ind03_splitmix64_next_unit(&rng) * 2.5);
        ind03_harmonium_pump_bellows(h, 0.3 + ind03_splitmix64_next_unit(&rng) * 0.9);
        notes = 1u + (size_t)rng_bounded(&rng, 40u);
        for (i = 0u; i < notes; ++i) {
            uint8_t max_deg = (h_cfg.tuning == IND03_TUNING_SHRUTI22) ? 22u : 12u;
            uint8_t deg = (uint8_t)rng_bounded(&rng, max_deg);
            int8_t oct = (int8_t)((int)rng_bounded(&rng, 3u) - 1);
            double vel = 0.1 + ind03_splitmix64_next_unit(&rng) * 0.9;
            ISO_CHECK_EQ_INT(ind03_harmonium_note_on(h, deg, oct, vel), IND03_OK);
            ISO_CHECK(ind03_harmonium_active_voice_count(h) <= IND03_MAX_VOICES);
        }
        ind03_harmonium_render_block(h, buf1, 512u);
        assert_audio_hygienic(buf1, 512u);
        ind03_harmonium_destroy(&h);

        ind03_sarangi_default_config(sr, &sar_cfg);
        n_taraf = (size_t)rng_bounded(&rng, IND03_MAX_TARAF_STRINGS + 1u);
        max_tf = sr * 0.40 < 4000.0 ? sr * 0.40 : 4000.0;
        sar_cfg.taraf_count = n_taraf;
        for (i = 0u; i < n_taraf; ++i) {
            sar_cfg.taraf_strings[i].freq_hz = 80.0 + ind03_splitmix64_next_unit(&rng) * (max_tf - 80.0);
            sar_cfg.taraf_strings[i].damping = 0.02 + ind03_splitmix64_next_unit(&rng) * 0.5;
            sar_cfg.taraf_strings[i].coupling = (ind03_splitmix64_next_unit(&rng) * 2.0 - 1.0) * 0.95;
        }
        sar_cfg.bow_force = 0.2 + ind03_splitmix64_next_unit(&rng) * 1.4;
        sar_cfg.bow_velocity = (ind03_splitmix64_next_unit(&rng) * 2.0 - 1.0) * 1.2;
        sar_cfg.bridge_coupling = ind03_splitmix64_next_unit(&rng) * 0.95;
        ISO_CHECK_EQ_INT(ind03_sarangi_create(&sar_cfg, &sar), IND03_OK);
        ISO_CHECK_EQ_UINT(ind03_sarangi_taraf_count(sar), n_taraf);
        ind03_sarangi_render_block(sar, buf1, 256u);
        assert_audio_hygienic(buf1, 256u);

        ind03_sarangi_set_bow(sar, 0.0, 0.0);
        ind03_sarangi_render_block(sar, buf1, 256u);
        ind03_sarangi_render_block(sar, buf1, 2048u);
        assert_audio_hygienic(buf1, 2048u);
        for (i = 0u; i < 16u; ++i) {
            ind03_sarangi_render_block(sar, buf2, 2048u);
            assert_audio_hygienic(buf2, 2048u);
        }
        for (i = 0u; i < 2048u; ++i) {
            e_early += buf1[i] * buf1[i];
            e_late += buf2[i] * buf2[i];
        }
        ISO_CHECK(e_late <= e_early + 1e-12);
        ind03_sarangi_destroy(&sar);
    }

    free(buf1);
    free(buf2);
}

static void test_struct_invariants_atomicity_and_drone_stop_overlap(void) {
    double nan_v = bits_to_double(UINT64_C(0x7FF8000000000000));
    double inf_v = bits_to_double(UINT64_C(0x7FF0000000000000));
    double y = 123.0;

    /* 1. Filter invariant validation & NON_FINITE_INPUT on NaN/Inf */
    {
        ind03_one_pole_loss_t loss;
        ind03_dc_blocker_t dc;
        ind03_formant_spec_t fspec = { 800.0, 100.0, 1.0 };
        ind03_formant_filter_t flt;
        ind03_formant_bank_t *bank = NULL;

        ISO_CHECK_EQ_INT(ind03_one_pole_loss_init(&loss, 0.5), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_one_pole_loss_process(&loss, nan_v, &y), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(ind03_one_pole_loss_process(&loss, inf_v, &y), IND03_ERR_NON_FINITE_INPUT);
        loss.g = 1.05;
        ISO_CHECK_EQ_INT(ind03_one_pole_loss_process(&loss, 0.25, &y), IND03_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ind03_one_pole_loss_set_damping(&loss, 0.5), IND03_ERR_OUT_OF_RANGE);
        loss.g = 0.5;
        loss.state = nan_v;
        ISO_CHECK_EQ_INT(ind03_one_pole_loss_process(&loss, 0.25, &y), IND03_ERR_NON_FINITE_INPUT);
        ISO_CHECK(y == 123.0);

        memset(&dc, 0, sizeof(dc));
        ISO_CHECK_EQ_INT(ind03_dc_blocker_process(&dc, 0.5, &y), IND03_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ind03_dc_blocker_init(&dc, 0.995), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_dc_blocker_process(&dc, nan_v, &y), IND03_ERR_NON_FINITE_INPUT);
        dc.r = 1.01;
        ISO_CHECK_EQ_INT(ind03_dc_blocker_process(&dc, 0.5, &y), IND03_ERR_OUT_OF_RANGE);

        memset(&flt, 0, sizeof(flt));
        ISO_CHECK_EQ_INT(ind03_formant_filter_process(&flt, 0.5, &y), IND03_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ind03_formant_filter_init(&flt, &fspec, 48000.0), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_formant_filter_process(&flt, nan_v, &y), IND03_ERR_NON_FINITE_INPUT);
        flt.a1 = -3.0;
        ISO_CHECK_EQ_INT(ind03_formant_filter_process(&flt, 0.5, &y), IND03_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ind03_formant_filter_init(&flt, &fspec, 48000.0), IND03_OK);
        flt.pole_radius = 1.0;
        ISO_CHECK_EQ_INT(ind03_formant_filter_process(&flt, 0.5, &y), IND03_ERR_OUT_OF_RANGE);

        ISO_CHECK_EQ_INT(ind03_formant_bank_create(&fspec, 1u, 48000.0, &bank), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_formant_bank_process(bank, nan_v, &y), IND03_ERR_NON_FINITE_INPUT);
        ind03_formant_bank_destroy(&bank);
        ISO_CHECK(y == 123.0);
    }

    /* 2. PitchExpression invariants, CWE-681 guard & fail-closed atomicity */
    {
        ind03_pitch_expression_t expr;
        double f_out = 999.0;

        memset(&expr, 0, sizeof(expr));
        ISO_CHECK_EQ_INT(ind03_pitch_expression_set_glide_seconds(&expr, 0.1), IND03_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ind03_pitch_expression_trigger_murki(&expr, 50.0, 0.1), IND03_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ind03_pitch_expression_next_freq_hz(&expr, &f_out), IND03_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ind03_pitch_expression_set_target_frequency(&expr, 440.0), IND03_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ind03_pitch_expression_target_freq_hz(&expr, &f_out), IND03_ERR_ZERO_DIVISION);

        ISO_CHECK_EQ_INT(ind03_pitch_expression_init(&expr, 48000.0, 220.0, 0.05, 5.0, 10.0), IND03_OK);
        expr.sample_rate_hz = DBL_MAX;
        ISO_CHECK_EQ_INT(ind03_pitch_expression_trigger_murki(&expr, 50.0, 0.1), IND03_ERR_OUT_OF_RANGE);

        ISO_CHECK_EQ_INT(ind03_pitch_expression_init(&expr, 48000.0, 220.0, 0.0, 5.0, 10.0), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_pitch_expression_set_meend_cents(&expr, 100.0), IND03_OK);
        ISO_CHECK_EQ_INT(ind03_pitch_expression_trigger_murki(&expr, 50.0, 0.1), IND03_OK);
        expr.sample_rate_hz = 0.0;
        ISO_CHECK_EQ_INT(ind03_pitch_expression_next_freq_hz(&expr, &f_out), IND03_ERR_ZERO_DIVISION);
        ISO_CHECK(expr.current_cents == 0.0);
        ISO_CHECK(expr.gamaka_phase == 0.0);
        ISO_CHECK_EQ_UINT(expr.murki_elapsed_samples, 0u);
        ISO_CHECK(f_out == 999.0);

        ISO_CHECK_EQ_INT(ind03_pitch_expression_init(&expr, 48000.0, 220.0, 0.05, 5.0, 10.0), IND03_OK);
        expr.base_freq_hz = 0.0;
        ISO_CHECK_EQ_INT(ind03_pitch_expression_set_target_frequency(&expr, 440.0), IND03_ERR_OUT_OF_RANGE);
        expr.base_freq_hz = 220.0;
        expr.current_cents = nan_v;
        ISO_CHECK_EQ_INT(ind03_pitch_expression_set_target_frequency(&expr, 440.0), IND03_ERR_NON_FINITE_INPUT);
    }

    /* 3. ind03_drone_stop_validate in-place aliasing & partial overlap */
    {
        ind03_drone_stop_t s;
        union {
            ind03_drone_stop_t stops[2];
            double align_d[8];
        } overlap_buf;

        memset(&s, 0, sizeof(s));
        s.enabled = 1;
        s.degree = 13u;
        s.octave_offset = -1;
        s.gain = 0.5;
        ISO_CHECK_EQ_INT(ind03_drone_stop_validate(&s, IND03_TUNING_SHRUTI22, &s), IND03_OK);
        ISO_CHECK(s.enabled == 1);
        ISO_CHECK(s.degree == 13u);
        ISO_CHECK(s.octave_offset == -1);
        ISO_CHECK(s.gain == 0.5);

        memset(&overlap_buf, 0, sizeof(overlap_buf));
        overlap_buf.stops[0].enabled = 1;
        overlap_buf.stops[0].degree = 7u;
        overlap_buf.stops[0].octave_offset = 0;
        overlap_buf.stops[0].gain = 0.75;
        {
            const ind03_drone_stop_t *in_p = &overlap_buf.stops[0];
            ind03_drone_stop_t *partial_out = (ind03_drone_stop_t *)(void *)&overlap_buf.align_d[1];
            volatile size_t stop_sz = sizeof(ind03_drone_stop_t);
            ISO_CHECK(stop_sz > sizeof(double));
            ISO_CHECK_EQ_INT(ind03_drone_stop_validate(in_p, IND03_TUNING_SHRUTI22, partial_out),
                             IND03_ERR_OVERLAP);
        }
    }
}

int main(void) {
    test_constants_and_splitmix_golden();
    test_hostile_non_finites_subnormals_and_bounds();
    test_exact_allocation_boundaries_and_null_guards();
    test_transactional_rollback_and_dc_filters();
    test_instruments_musical_and_physical_behavior();
    test_sustained_oscillation_8_to_384_khz();
    test_pbt_randomized_instruments();
    test_struct_invariants_atomicity_and_drone_stop_overlap();
    return ISO_TEST_RESULT();
}

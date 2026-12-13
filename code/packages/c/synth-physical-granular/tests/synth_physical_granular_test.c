/*
 * synth_physical_granular_test.c — Pure ISO C17 tests for synth-physical-granular (SYN03).
 *
 * Covers:
 * - Unit tests matching Rust lib.rs (KS Thiran passivity, pick comb, BiWG meend, Modal decay, Granular windows)
 * - Hostile input & Zero-CVE tests (CWE-20/119/125/190/369/400/401/415/416/476/674/681/787/908)
 * - Exact-size malloc(1 * ...) boundary tests & uintptr_t buffer overlap rejection
 * - Transactional error atomicity & regression tests
 * - SplitMix64 property-based tests matching Rust test_pbt.rs
 */
#include "iso_test.h"
#include "synth_physical_granular.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Portable IEEE-754 Bit Helpers & Test Math (Zero <math.h> / UB)     */
/* ================================================================== */

#define TEST_PI     3.14159265358979323846264338327950288
#define TEST_TWO_PI 6.28318530717958647692528676655900577
#define TEST_PIO2   1.57079632679489661923132169163975144

static double dbl_from_bits(uint64_t bits) {
    double d = 0.0;
    memcpy(&d, &bits, sizeof(d));
    return d;
}

static uint64_t dbl_to_bits(double d) {
    uint64_t bits = 0ULL;
    memcpy(&bits, &d, sizeof(bits));
    return bits;
}

static double test_nan(void)     { return dbl_from_bits(0x7FF8000000000000ULL); }
static double test_pos_inf(void) { return dbl_from_bits(0x7FF0000000000000ULL); }
static double test_neg_inf(void) { return dbl_from_bits(0xFFF0000000000000ULL); }
static double test_neg_zero(void){ return dbl_from_bits(0x8000000000000000ULL); }

static int test_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double test_abs(double x) {
    return x < 0.0 ? -x : x;
}

static void assert_hygienic(double v) {
    ISO_CHECK(test_isfinite(v));
    ISO_CHECK(v == 0.0 || test_abs(v) >= SPG_SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != 0x8000000000000000ULL);
}

static double test_sqrt(double x) {
    double scaled;
    double factor;
    double g;
    int i;
    if (x <= 0.0 || !test_isfinite(x)) {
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

static void test_sincos(double x, double *sin_out, double *cos_out) {
    static const double INV_PIO2 = 0.63661977236758134307553505349005745;
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (test_abs(x) > 1e6) {
        int64_t turns = (int64_t)(x / TEST_TWO_PI);
        x -= (double)turns * TEST_TWO_PI;
    }
    q_raw = x * INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > TEST_PIO2) {
        r -= TEST_PIO2;
        q += 1;
    } else if (r < -TEST_PIO2) {
        r += TEST_PIO2;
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

static double dft_mag(const double *sig, size_t len, double freq, double sr) {
    double re = 0.0;
    double im = 0.0;
    size_t n;
    for (n = 0u; n < len; ++n) {
        double ang = TEST_TWO_PI * freq * (double)n / sr;
        double sn = 0.0;
        double cs = 1.0;
        test_sincos(ang, &sn, &cs);
        re += sig[n] * cs;
        im -= sig[n] * sn;
    }
    return test_sqrt(re * re + im * im);
}

typedef struct {
    uint64_t state;
} test_rng_t;

static void rng_init(test_rng_t *r, uint64_t seed) {
    r->state = seed;
}

static uint64_t rng_next_u64(test_rng_t *r) {
    uint64_t z;
    r->state += 0x9e3779b97f4a7c15ULL;
    z = r->state;
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

static uint64_t rng_bounded(test_rng_t *r, uint64_t n) {
    uint64_t threshold = (0ULL - n) % n;
    for (;;) {
        uint64_t x = rng_next_u64(r);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static double rng_unit(test_rng_t *r) {
    return (double)(rng_next_u64(r) >> 11) / 9007199254740992.0;
}

static double rng_bipolar(test_rng_t *r) {
    return rng_unit(r) * 2.0 - 1.0;
}

/* ================================================================== */
/* 1. Core Unit Tests (Parity with Rust lib.rs)                       */
/* ================================================================== */

static void test_karplus_strong_thiran_passivity_and_tuning(void) {
    double sr = 48000.0;
    spg_karplus_strong_config_t cfg = spg_karplus_strong_default_config();
    spg_karplus_strong_t *ks = NULL;
    double prev_e;
    double *tail = NULL;
    double final_e;
    int step;

    cfg.frequency_hz = 440.0;
    cfg.damping_gain = 0.996;
    cfg.brightness = 0.5;
    cfg.pick_position = 0.25;
    cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;

    ISO_CHECK_EQ_INT(spg_karplus_strong_create(sr, &cfg, &ks), SPG_OK);
    ISO_CHECK(ks != NULL);
    ISO_CHECK(test_abs(spg_karplus_strong_thiran_coeff(ks)) < 1.0);
    ISO_CHECK(test_abs(spg_karplus_strong_bridge_gain(ks)) < 1.0);
    ISO_CHECK_EQ_INT(spg_karplus_strong_pluck(ks, 1.0, 0xCAFEBABEULL), SPG_OK);

    prev_e = spg_karplus_strong_total_energy_sq(ks);
    ISO_CHECK(prev_e > 0.0);
    for (step = 0; step < 32; ++step) {
        double out = 0.0;
        double next_e;
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, &out, 1u), SPG_OK);
        next_e = spg_karplus_strong_total_energy_sq(ks);
        ISO_CHECK(next_e <= prev_e + 1.0e-12);
        prev_e = next_e;
    }
    tail = (double *)calloc(4000u, sizeof(double));
    ISO_CHECK(tail != NULL);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, tail, 4000u), SPG_OK);
    final_e = spg_karplus_strong_total_energy_sq(ks);
    ISO_CHECK(final_e < prev_e);
    free(tail);
    spg_karplus_strong_destroy(&ks);
    ISO_CHECK(ks == NULL);
    spg_karplus_strong_destroy(&ks); /* idempotent */
}

static void test_karplus_strong_pick_comb_notches_h2(void) {
    double sr = 48000.0;
    double f0 = 240.0;
    spg_karplus_strong_config_t cfg = spg_karplus_strong_default_config();
    spg_karplus_strong_t *ks = NULL;
    double *buf = (double *)calloc(2000u, sizeof(double));
    double fund;
    double h2;

    ISO_CHECK(buf != NULL);
    cfg.frequency_hz = f0;
    cfg.damping_gain = 0.999;
    cfg.brightness = 1.0;
    cfg.pick_position = 0.5;
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(sr, &cfg, &ks), SPG_OK);
    ISO_CHECK_EQ_INT(spg_karplus_strong_pluck(ks, 1.0, 42ULL), SPG_OK);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, buf, 2000u), SPG_OK);

    fund = dft_mag(buf, 2000u, f0, sr);
    h2 = dft_mag(buf, 2000u, 2.0 * f0, sr);
    ISO_CHECK(fund > 1.0);
    ISO_CHECK(h2 < fund * 0.25);

    free(buf);
    spg_karplus_strong_destroy(&ks);
}

static void test_bidirectional_waveguide_passivity_and_meend(void) {
    double sr = 48000.0;
    spg_bidirectional_waveguide_config_t cfg = spg_bidirectional_waveguide_default_config();
    spg_bidirectional_waveguide_t *wg = NULL;
    double prev_e;
    double *glide_buf = (double *)calloc(1200u, sizeof(double));
    double expected_freq;
    int step;
    size_t i;

    ISO_CHECK(glide_buf != NULL);
    cfg.frequency_hz = 220.0;
    cfg.bridge_damping_gain = 0.995;
    cfg.nut_reflection_gain = -1.0;
    cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &cfg, &wg), SPG_OK);
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_pluck(wg, 1.0, 0x12345678ULL), SPG_OK);

    prev_e = spg_bidirectional_waveguide_total_energy_sq(wg);
    ISO_CHECK(prev_e > 0.0);
    for (step = 0; step < 48; ++step) {
        double out = 0.0;
        double next_e;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, NULL, &out, 1u), SPG_OK);
        next_e = spg_bidirectional_waveguide_total_energy_sq(wg);
        ISO_CHECK(next_e <= prev_e + 1.0e-12);
        prev_e = next_e;
    }

    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_set_pitch_bend_semitones(wg, 220.0, 7.0, 25.0),
                     SPG_OK);
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, NULL, glide_buf, 1200u), SPG_OK);
    /* 220 * 2^(7/12) = 329.6275569128699... */
    expected_freq = 329.62755691286992;
    ISO_CHECK_EQ_DBL(spg_bidirectional_waveguide_frequency_hz(wg), expected_freq, 1.0e-6);
    for (i = 0u; i < 1200u; ++i) {
        assert_hygienic(glide_buf[i]);
    }

    free(glide_buf);
    spg_bidirectional_waveguide_destroy(&wg);
}

static void test_modal_resonator_strict_decay(void) {
    double sr = 48000.0;
    spg_modal_mode_t modes[3];
    spg_modal_resonator_t *modal = NULL;
    double radii[3] = { 0.0, 0.0, 0.0 };
    double prev_e;
    int step;
    size_t i;

    modes[0].freq_hz = 220.0;  modes[0].decay_seconds = 0.8; modes[0].amplitude = 0.8;
    modes[1].freq_hz = 587.0;  modes[1].decay_seconds = 0.4; modes[1].amplitude = 0.5;
    modes[2].freq_hz = 1240.0; modes[2].decay_seconds = 0.2; modes[2].amplitude = 0.3;

    ISO_CHECK_EQ_INT(spg_modal_resonator_create(sr, modes, 3u, &modal), SPG_OK);
    ISO_CHECK_EQ_INT(spg_modal_resonator_pole_radii(modal, radii, 3u), SPG_OK);
    for (i = 0u; i < 3u; ++i) {
        ISO_CHECK(radii[i] < 1.0);
        ISO_CHECK(radii[i] >= SPG_SUBNORMAL_THRESHOLD);
    }
    ISO_CHECK_EQ_INT(spg_modal_resonator_strike(modal, 1.0), SPG_OK);
    prev_e = spg_modal_resonator_total_energy_sq(modal);
    ISO_CHECK(prev_e > 0.0);
    for (step = 0; step < 200; ++step) {
        double z = 0.0;
        double out = 0.0;
        double next_e;
        ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(modal, &z, &out, 1u), SPG_OK);
        next_e = spg_modal_resonator_total_energy_sq(modal);
        ISO_CHECK(next_e < prev_e);
        prev_e = next_e;
    }
    spg_modal_resonator_destroy(&modal);
}

static void test_granular_windows_determinism_and_overlap(void) {
    double sr = 48000.0;
    double *src = (double *)calloc(4800u, sizeof(double));
    double *l1 = (double *)calloc(2048u, sizeof(double));
    double *r1 = (double *)calloc(2048u, sizeof(double));
    double *l2 = (double *)calloc(2048u, sizeof(double));
    double *r2 = (double *)calloc(2048u, sizeof(double));
    spg_grain_window_t windows[3];
    size_t i;
    int w;

    ISO_CHECK(src != NULL && l1 != NULL && r1 != NULL && l2 != NULL && r2 != NULL);
    for (i = 0u; i < 4800u; ++i) {
        double sn = 0.0;
        double cs = 1.0;
        test_sincos(TEST_TWO_PI * 330.0 * (double)i / sr, &sn, &cs);
        src[i] = sn;
    }

    windows[0] = spg_grain_window_hann();
    windows[1] = spg_grain_window_tukey(0.5);
    windows[2] = spg_grain_window_gaussian(0.25);

    for (w = 0; w < 3; ++w) {
        spg_granular_config_t cfg = spg_granular_default_config();
        spg_granular_synth_t *g1 = NULL;
        spg_granular_synth_t *g2 = NULL;
        int any_loud = 0;

        cfg.window = windows[w];
        cfg.interpolation = SPG_INTERP_CUBIC_HERMITE;
        cfg.density_hz = 200.0;
        cfg.grain_duration_ms = 40.0;
        cfg.position_spray = 0.15;
        cfg.pitch_spray_semitones = 3.0;
        cfg.pan_spray = 0.5;
        cfg.gain = 1.0;
        cfg.seed = 0xDEADBEEFULL;

        ISO_CHECK_EQ_INT(spg_granular_synth_create(sr, src, 4800u, &cfg, &g1), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_create(sr, src, 4800u, &cfg, &g2), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(g1, l1, r1, 2048u), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(g2, l2, r2, 2048u), SPG_OK);

        for (i = 0u; i < 2048u; ++i) {
            ISO_CHECK(l1[i] == l2[i]);
            ISO_CHECK(r1[i] == r2[i]);
            if (test_abs(l1[i]) > 0.05) {
                any_loud = 1;
            }
            ISO_CHECK(test_abs(l1[i]) <= 1.05);
            ISO_CHECK(test_abs(r1[i]) <= 1.05);
        }
        ISO_CHECK(any_loud);

        spg_granular_synth_destroy(&g1);
        spg_granular_synth_destroy(&g2);
    }

    free(src);
    free(l1);
    free(r1);
    free(l2);
    free(r2);
}

/* ================================================================== */
/* 2. Hostile Inputs & Zero-CVE Hardening Tests                       */
/* ================================================================== */

static void test_hostile_cwe20_non_finite_and_invalid_enums(void) {
    double non_finites[3];
    double valid_src[4] = { 0.1, -0.2, 0.3, -0.4 };
    int i;

    non_finites[0] = test_nan();
    non_finites[1] = test_pos_inf();
    non_finites[2] = test_neg_inf();

    for (i = 0; i < 3; ++i) {
        double bad = non_finites[i];
        double out_d = 0.0;
        size_t out_sz = 0u;
        spg_karplus_strong_config_t ks_cfg = spg_karplus_strong_default_config();
        spg_karplus_strong_t *ks = NULL;
        spg_bidirectional_waveguide_config_t wg_cfg = spg_bidirectional_waveguide_default_config();
        spg_bidirectional_waveguide_t *wg = NULL;
        spg_modal_mode_t m = spg_modal_mode_default();
        spg_modal_resonator_t *mr = NULL;
        spg_granular_config_t g_cfg = spg_granular_default_config();
        spg_granular_synth_t *gs = NULL;
        double bad_src[2];

        ISO_CHECK_EQ_INT(spg_flush_denormal(bad, &out_d), SPG_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(spg_ms_to_samples_checked(bad, 48000.0, 1024u, &out_sz),
                         SPG_ERR_NON_FINITE_INPUT);

        ISO_CHECK_EQ_INT(spg_karplus_strong_create(bad, &ks_cfg, &ks), SPG_ERR_NON_FINITE_INPUT);
        ISO_CHECK(ks == NULL);

        ks_cfg.frequency_hz = bad;
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_NON_FINITE_INPUT);
        ks_cfg = spg_karplus_strong_default_config();
        ks_cfg.damping_gain = bad;
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_NON_FINITE_INPUT);

        wg_cfg.bridge_damping_gain = bad;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(48000.0, &wg_cfg, &wg),
                         SPG_ERR_NON_FINITE_INPUT);

        m.freq_hz = bad;
        ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, &m, 1u, &mr),
                         SPG_ERR_NON_FINITE_INPUT);
        m = spg_modal_mode_default();
        m.decay_seconds = bad;
        ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, &m, 1u, &mr),
                         SPG_ERR_NON_FINITE_INPUT);

        bad_src[0] = bad;
        bad_src[1] = 0.0;
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, bad_src, 2u, &g_cfg, &gs),
                         SPG_ERR_NON_FINITE_INPUT);

        g_cfg.window = spg_grain_window_tukey(bad);
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, valid_src, 4u, &g_cfg, &gs),
                         SPG_ERR_NON_FINITE_INPUT);
        g_cfg.window = spg_grain_window_gaussian(bad);
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, valid_src, 4u, &g_cfg, &gs),
                         SPG_ERR_NON_FINITE_INPUT);
    }

    /* Invalid enum domain checks */
    {
        spg_karplus_strong_config_t ks_cfg = spg_karplus_strong_default_config();
        spg_karplus_strong_t *ks = NULL;
        spg_bidirectional_waveguide_config_t wg_cfg = spg_bidirectional_waveguide_default_config();
        spg_bidirectional_waveguide_t *wg = NULL;
        spg_granular_config_t g_cfg = spg_granular_default_config();
        spg_granular_synth_t *gs = NULL;

        ks_cfg.fractional_mode = (spg_fractional_delay_mode_t)99;
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_OUT_OF_RANGE);

        wg_cfg.fractional_mode = (spg_fractional_delay_mode_t)-1;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(48000.0, &wg_cfg, &wg),
                         SPG_ERR_OUT_OF_RANGE);

        g_cfg.window.type = (spg_grain_window_type_t)7;
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, valid_src, 4u, &g_cfg, &gs),
                         SPG_ERR_OUT_OF_RANGE);

        g_cfg = spg_granular_default_config();
        g_cfg.interpolation = (spg_grain_interpolation_t)42;
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, valid_src, 4u, &g_cfg, &gs),
                         SPG_ERR_OUT_OF_RANGE);
    }

    /* Subnormals < 1e-30 rejected in positive validators; bounds checked before FTZ */
    ISO_CHECK_EQ_INT(spg_validate_sample_rate(1.0e-31), SPG_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(spg_validate_positive_bounded(1.0e-31, 0.0, 10.0), SPG_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(spg_validate_nyquist_freq(1.0e-31, 48000.0, 0.0), SPG_ERR_OUT_OF_RANGE);
    {
        double bg = 0.0;
        ISO_CHECK_EQ_INT(spg_validate_bridge_gain(1.0, &bg), SPG_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(spg_validate_bridge_gain(1.0e-31, &bg), SPG_OK);
        ISO_CHECK(bg == 0.0);
        ISO_CHECK(dbl_to_bits(bg) == 0ULL);
    }
}

static void test_hostile_cwe369_zero_division_and_zero_dimension(void) {
    spg_karplus_strong_config_t ks_cfg = spg_karplus_strong_default_config();
    spg_karplus_strong_t *ks = NULL;
    spg_bidirectional_waveguide_config_t wg_cfg = spg_bidirectional_waveguide_default_config();
    spg_bidirectional_waveguide_t *wg = NULL;
    spg_modal_mode_t m = spg_modal_mode_default();
    spg_modal_resonator_t *mr = NULL;
    spg_granular_config_t g_cfg = spg_granular_default_config();
    spg_granular_synth_t *gs = NULL;
    double src[1] = { 0.5 };

    ISO_CHECK_EQ_INT(spg_karplus_strong_create(0.0, &ks_cfg, &ks), SPG_ERR_ZERO_DIVISION);
    ks_cfg.frequency_hz = 0.0;
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_ZERO_DIVISION);

    wg_cfg.has_bridge_cutoff_hz = 1;
    wg_cfg.bridge_cutoff_hz = 0.0;
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(48000.0, &wg_cfg, &wg),
                     SPG_ERR_ZERO_DIVISION);

    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, &m, 0u, &mr), SPG_ERR_ZERO_DIMENSION);
    m.freq_hz = 0.0;
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, &m, 1u, &mr), SPG_ERR_ZERO_DIVISION);
    m = spg_modal_mode_default();
    m.decay_seconds = 0.0;
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, &m, 1u, &mr), SPG_ERR_ZERO_DIVISION);

    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src, 0u, &g_cfg, &gs),
                     SPG_ERR_ZERO_DIMENSION);
    g_cfg.max_grains = 0u;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src, 1u, &g_cfg, &gs),
                     SPG_ERR_ZERO_DIMENSION);
    g_cfg = spg_granular_default_config();
    g_cfg.grain_duration_ms = 0.0;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src, 1u, &g_cfg, &gs),
                     SPG_ERR_ZERO_DIVISION);
    g_cfg = spg_granular_default_config();
    g_cfg.pitch_ratio = 0.0;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src, 1u, &g_cfg, &gs),
                     SPG_ERR_ZERO_DIVISION);
    g_cfg = spg_granular_default_config();
    g_cfg.window = spg_grain_window_gaussian(0.0);
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src, 1u, &g_cfg, &gs),
                     SPG_ERR_ZERO_DIVISION);
}

static void test_hostile_cwe400_limits_nyquist_and_bridge_stability(void) {
    spg_karplus_strong_config_t ks_cfg = spg_karplus_strong_default_config();
    spg_karplus_strong_t *ks = NULL;
    spg_bidirectional_waveguide_config_t wg_cfg = spg_bidirectional_waveguide_default_config();
    spg_bidirectional_waveguide_t *wg = NULL;
    spg_modal_mode_t modes[SPG_MAX_MODES + 1u];
    spg_modal_resonator_t *mr = NULL;
    spg_granular_config_t g_cfg = spg_granular_default_config();
    spg_granular_synth_t *gs = NULL;
    double src1[1] = { 0.1 };
    double src2[2] = { 0.2, -0.2 };
    double unity_vals[4] = { 1.0, -1.0, SPG_MAX_BRIDGE_GAIN + 1.0e-5, -SPG_MAX_BRIDGE_GAIN - 1.0e-5 };
    double dummy_out[1] = { 0.0 };
    size_t i;

    ISO_CHECK_EQ_INT(spg_karplus_strong_create(SPG_MAX_SAMPLE_RATE_HZ + 1.0, &ks_cfg, &ks),
                     SPG_ERR_OUT_OF_RANGE);
    ks_cfg.frequency_hz = 48000.0 * SPG_NYQUIST_GUARD_RATIO;
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_OUT_OF_RANGE);

    for (i = 0u; i < 4u; ++i) {
        ks_cfg = spg_karplus_strong_default_config();
        ks_cfg.damping_gain = unity_vals[i];
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_OUT_OF_RANGE);

        wg_cfg = spg_bidirectional_waveguide_default_config();
        wg_cfg.bridge_damping_gain = unity_vals[i];
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(48000.0, &wg_cfg, &wg),
                         SPG_ERR_OUT_OF_RANGE);
    }

    ks_cfg = spg_karplus_strong_default_config();
    ks_cfg.glide_ms = SPG_MAX_GLIDE_MS + 1.0;
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_ERR_OUT_OF_RANGE);

    for (i = 0u; i < SPG_MAX_MODES + 1u; ++i) {
        modes[i] = spg_modal_mode_default();
    }
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, modes, SPG_MAX_MODES + 1u, &mr),
                     SPG_ERR_LIMIT_EXCEEDED);
    modes[0].freq_hz = 48000.0 * SPG_NYQUIST_GUARD_RATIO;
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, modes, 1u, &mr), SPG_ERR_OUT_OF_RANGE);
    modes[0] = spg_modal_mode_default();
    modes[0].decay_seconds = SPG_MAX_DECAY_SECONDS + 1.0;
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, modes, 1u, &mr), SPG_ERR_OUT_OF_RANGE);

    g_cfg.max_grains = SPG_MAX_GRAINS + 1u;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src1, 1u, &g_cfg, &gs),
                     SPG_ERR_LIMIT_EXCEEDED);
    g_cfg = spg_granular_default_config();
    g_cfg.grain_duration_ms = SPG_MAX_GRAIN_DURATION_MS + 1.0;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src1, 1u, &g_cfg, &gs),
                     SPG_ERR_OUT_OF_RANGE);
    g_cfg = spg_granular_default_config();
    g_cfg.density_hz = SPG_MAX_GRAIN_DENSITY_HZ + 1.0;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src1, 1u, &g_cfg, &gs),
                     SPG_ERR_OUT_OF_RANGE);
    g_cfg = spg_granular_default_config();
    g_cfg.pitch_ratio = SPG_MAX_PITCH_RATIO + 1.0;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src1, 1u, &g_cfg, &gs),
                     SPG_ERR_OUT_OF_RANGE);

    /* MAX_SOURCE_SAMPLES + 1 rejected before reading source */
    g_cfg = spg_granular_default_config();
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src1, SPG_MAX_SOURCE_SAMPLES + 1u, &g_cfg, &gs),
                     SPG_ERR_LIMIT_EXCEEDED);

    /* trigger_grain cap */
    g_cfg.density_hz = 0.0;
    g_cfg.max_grains = 2u;
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src2, 2u, &g_cfg, &gs), SPG_OK);
    ISO_CHECK_EQ_INT(spg_granular_synth_trigger_grain(gs, 0.5, 1.0, 0.0, 1.0), SPG_OK);
    ISO_CHECK_EQ_INT(spg_granular_synth_trigger_grain(gs, 0.5, 1.0, 0.0, 1.0), SPG_OK);
    ISO_CHECK_EQ_INT(spg_granular_synth_trigger_grain(gs, 0.5, 1.0, 0.0, 1.0),
                     SPG_ERR_LIMIT_EXCEEDED);
    spg_granular_synth_destroy(&gs);

    /* MAX_BLOCK_FRAMES + 1 rejected before dereferencing output */
    ks_cfg = spg_karplus_strong_default_config();
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_OK);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, dummy_out, SPG_MAX_BLOCK_FRAMES + 1u),
                     SPG_ERR_LIMIT_EXCEEDED);
    spg_karplus_strong_destroy(&ks);
}

static void test_hostile_cwe476_null_overlap_and_exact_malloc_bounds(void) {
    spg_karplus_strong_config_t ks_cfg = spg_karplus_strong_default_config();
    spg_karplus_strong_t *ks = NULL;
    spg_bidirectional_waveguide_config_t wg_cfg = spg_bidirectional_waveguide_default_config();
    spg_bidirectional_waveguide_t *wg = NULL;
    spg_modal_mode_t *heap_mode = (spg_modal_mode_t *)malloc(1u * sizeof(spg_modal_mode_t));
    spg_modal_resonator_t *mr = NULL;
    spg_granular_config_t g_cfg = spg_granular_default_config();
    spg_granular_synth_t *gs = NULL;
    double *heap_src = (double *)malloc(1u * sizeof(double));
    double *heap_in = (double *)malloc(1u * sizeof(double));
    double *heap_out = (double *)malloc(1u * sizeof(double));
    double *heap_l = (double *)malloc(1u * sizeof(double));
    double *heap_r = (double *)malloc(1u * sizeof(double));
    double *heap_curve = (double *)malloc(1u * sizeof(double));
    double *heap_radii = (double *)malloc(1u * sizeof(double));
    double overlap_buf[4] = { 0.1, 0.2, 0.3, 0.4 };
    double *stereo_same[2];

    ISO_CHECK(heap_mode && heap_src && heap_in && heap_out && heap_l && heap_r && heap_curve && heap_radii);
    *heap_mode = spg_modal_mode_default();
    *heap_src = 0.25;
    *heap_in = 0.5;
    *heap_out = 0.0;
    *heap_l = 0.0;
    *heap_r = 0.0;
    *heap_curve = 220.0;
    *heap_radii = 0.0;

    /* NULL pointer guards */
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, NULL), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, NULL, &ks), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(NULL, NULL, heap_out, 1u), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, NULL, 1u, &mr), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, NULL, 1u, &g_cfg, &gs), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, heap_src, 1u, NULL, &gs), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_flush_denormal(0.0, NULL), SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_narrow_f32(0.0, NULL), SPG_ERR_NULL_POINTER);

    /* Exact-size 1-element malloc boundary tests (ASan OOB verification) */
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_OK);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, heap_in, heap_out, 1u), SPG_OK);
    assert_hygienic(*heap_out);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block_with_freq(ks, heap_curve, heap_in, heap_out, 1u),
                     SPG_OK);
    assert_hygienic(*heap_out);

    /* Overlap rejection on KS */
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, overlap_buf, overlap_buf, 2u),
                     SPG_ERR_SHAPE_MISMATCH);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, overlap_buf, overlap_buf + 1, 2u),
                     SPG_ERR_SHAPE_MISMATCH);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block_with_freq(ks, overlap_buf, NULL, overlap_buf, 2u),
                     SPG_ERR_SHAPE_MISMATCH);

    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(48000.0, &wg_cfg, &wg), SPG_OK);
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, heap_in, heap_out, 1u), SPG_OK);
    assert_hygienic(*heap_out);
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, overlap_buf, overlap_buf, 2u),
                     SPG_ERR_SHAPE_MISMATCH);

    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, heap_mode, 1u, &mr), SPG_OK);
    ISO_CHECK_EQ_INT(spg_modal_resonator_pole_radii(mr, heap_radii, 1u), SPG_OK);
    ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, heap_in, heap_out, 1u), SPG_OK);
    assert_hygienic(*heap_out);
    ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, overlap_buf, overlap_buf, 2u),
                     SPG_ERR_SHAPE_MISMATCH);

    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, heap_src, 1u, &g_cfg, &gs), SPG_OK);
    ISO_CHECK_EQ_INT(spg_granular_synth_render_block(gs, heap_l, heap_r, 1u), SPG_OK);
    assert_hygienic(*heap_l);
    assert_hygienic(*heap_r);
    ISO_CHECK_EQ_INT(spg_granular_synth_render_block(gs, overlap_buf, overlap_buf, 2u),
                     SPG_ERR_SHAPE_MISMATCH);
    ISO_CHECK_EQ_INT(spg_granular_synth_render_block(gs, overlap_buf, overlap_buf + 1, 2u),
                     SPG_ERR_SHAPE_MISMATCH);
    stereo_same[0] = overlap_buf;
    stereo_same[1] = overlap_buf;
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_same, 2u, 2u),
                     SPG_ERR_SHAPE_MISMATCH);

    spg_karplus_strong_destroy(&ks);
    spg_bidirectional_waveguide_destroy(&wg);
    spg_modal_resonator_destroy(&mr);
    spg_granular_synth_destroy(&gs);
    free(heap_mode);
    free(heap_src);
    free(heap_in);
    free(heap_out);
    free(heap_l);
    free(heap_r);
    free(heap_curve);
    free(heap_radii);
}

static void test_hostile_cwe190_681_extreme_samples_and_narrow_f32(void) {
    spg_modal_mode_t modes[2];
    spg_modal_resonator_t *mr = NULL;
    double radii[2] = { 0.0, 0.0 };
    double extreme_src[4] = { DBL_MAX, -DBL_MAX, DBL_MAX, -DBL_MAX };
    spg_grain_interpolation_t interps[2] = { SPG_INTERP_CUBIC_HERMITE, SPG_INTERP_LINEAR };
    double *l = (double *)calloc(128u, sizeof(double));
    double *r = (double *)calloc(128u, sizeof(double));
    spg_karplus_strong_config_t ks_cfg = spg_karplus_strong_default_config();
    spg_karplus_strong_t *ks = NULL;
    double exc200[4] = { 1.0e200, 0.0, 0.0, 0.0 };
    double tiny_exc[4];
    double out[4] = { 0.0, 0.0, 0.0, 0.0 };
    float f32 = 0.0f;
    size_t out_sz = 0u;
    size_t i;
    int k;

    modes[0].freq_hz = 0.2;  modes[0].decay_seconds = 0.001;  modes[0].amplitude = 1.0;
    modes[1].freq_hz = 0.25; modes[1].decay_seconds = 0.0097; modes[1].amplitude = 1.0e-31;
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(SPG_MIN_SAMPLE_RATE_HZ, modes, 2u, &mr), SPG_OK);
    ISO_CHECK_EQ_INT(spg_modal_resonator_pole_radii(mr, radii, 2u), SPG_OK);
    for (i = 0u; i < 2u; ++i) {
        ISO_CHECK(radii[i] < 1.0);
        ISO_CHECK(radii[i] == 0.0 || radii[i] >= SPG_SUBNORMAL_THRESHOLD);
    }
    spg_modal_resonator_destroy(&mr);

    for (k = 0; k < 2; ++k) {
        spg_granular_config_t g_cfg = spg_granular_default_config();
        spg_granular_synth_t *gs = NULL;
        g_cfg.interpolation = interps[k];
        g_cfg.gain = 0.5;
        g_cfg.density_hz = 500.0;
        g_cfg.grain_duration_ms = 10.0;
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, extreme_src, 4u, &g_cfg, &gs), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(gs, l, r, 128u), SPG_OK);
        for (i = 0u; i < 128u; ++i) {
            assert_hygienic(l[i]);
            assert_hygienic(r[i]);
        }
        spg_granular_synth_destroy(&gs);
    }
    free(l);
    free(r);

    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_OK);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, exc200, out, 4u), SPG_OK);
    ISO_CHECK(test_isfinite(spg_karplus_strong_total_energy_sq(ks)));
    ISO_CHECK(spg_karplus_strong_total_energy_sq(ks) >= SPG_SUBNORMAL_THRESHOLD);
    spg_karplus_strong_destroy(&ks);

    modes[0] = spg_modal_mode_default();
    ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, modes, 1u, &mr), SPG_OK);
    ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, exc200, out, 4u), SPG_OK);
    ISO_CHECK(test_isfinite(spg_modal_resonator_total_energy_sq(mr)));
    spg_modal_resonator_destroy(&mr);

    tiny_exc[0] = 1.0e-20;
    tiny_exc[1] = -1.0e-310;
    tiny_exc[2] = test_neg_zero();
    tiny_exc[3] = 1.0e-25;
    ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &ks_cfg, &ks), SPG_OK);
    ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, tiny_exc, out, 4u), SPG_OK);
    for (i = 0u; i < 4u; ++i) {
        assert_hygienic(out[i]);
    }
    assert_hygienic(spg_karplus_strong_total_energy_sq(ks));
    spg_karplus_strong_destroy(&ks);

    ISO_CHECK_EQ_INT(spg_ms_to_samples_checked(1.0e305, 48000.0, SIZE_MAX, &out_sz),
                     SPG_ERR_CHECKED_OVERFLOW);

    /* narrow_f32 checks */
    ISO_CHECK_EQ_INT(spg_narrow_f32((double)FLT_MAX * 2.0, &f32), SPG_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(spg_narrow_f32(test_neg_zero(), &f32), SPG_OK);
    ISO_CHECK(f32 == 0.0f);
    {
        uint32_t fbits = 0u;
        memcpy(&fbits, &f32, sizeof(fbits));
        ISO_CHECK(fbits == 0u);
    }
    ISO_CHECK_EQ_INT(spg_narrow_f32(1.0e-40, &f32), SPG_OK);
    ISO_CHECK(f32 == 0.0f);
}

static void test_hostile_transactional_atomicity(void) {
    double sentinel[4] = { 42.25, -17.5, 99.125, -3.5 };
    double out[4];
    double clean_a[16];
    double clean_b[16];
    size_t i;

    /* 1. KarplusStrongString */
    {
        spg_karplus_strong_config_t cfg = spg_karplus_strong_default_config();
        spg_karplus_strong_t *ks = NULL;
        spg_karplus_strong_t *ks_snap = NULL;
        double bad_exc[4];
        double bad_curve[4] = { 440.0, 440.0, 24000.0, 440.0 };

        cfg.fractional_mode = SPG_FRAC_LAGRANGE_CUBIC;
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &cfg, &ks), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_pluck(ks, 0.5, 77ULL), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_clone(ks, &ks_snap), SPG_OK);

        memcpy(out, sentinel, sizeof(sentinel));
        bad_exc[0] = 0.1; bad_exc[1] = 0.2; bad_exc[2] = test_nan(); bad_exc[3] = 0.4;
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, bad_exc, out, 4u),
                         SPG_ERR_NON_FINITE_INPUT);
        ISO_CHECK_MEM_EQ(out, sentinel, sizeof(sentinel));
        ISO_CHECK(spg_karplus_strong_equals(ks, ks_snap));

        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block_with_freq(ks, bad_curve, NULL, out, 4u),
                         SPG_ERR_OUT_OF_RANGE);
        ISO_CHECK_MEM_EQ(out, sentinel, sizeof(sentinel));

        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, clean_a, 16u), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks_snap, NULL, clean_b, 16u), SPG_OK);
        ISO_CHECK_MEM_EQ(clean_a, clean_b, sizeof(clean_a));
        spg_karplus_strong_destroy(&ks);
        spg_karplus_strong_destroy(&ks_snap);
    }

    /* 2. BidirectionalWaveguide */
    {
        spg_bidirectional_waveguide_config_t cfg = spg_bidirectional_waveguide_default_config();
        spg_bidirectional_waveguide_t *wg = NULL;
        spg_bidirectional_waveguide_t *wg_snap = NULL;
        double bad_exc[4];

        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(48000.0, &cfg, &wg), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_pluck(wg, 0.5, 99ULL), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_clone(wg, &wg_snap), SPG_OK);

        memcpy(out, sentinel, sizeof(sentinel));
        bad_exc[0] = 0.1; bad_exc[1] = test_pos_inf(); bad_exc[2] = 0.0; bad_exc[3] = 0.0;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, bad_exc, out, 4u),
                         SPG_ERR_NON_FINITE_INPUT);
        ISO_CHECK_MEM_EQ(out, sentinel, sizeof(sentinel));
        ISO_CHECK(spg_bidirectional_waveguide_equals(wg, wg_snap));

        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, NULL, clean_a, 16u), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg_snap, NULL, clean_b, 16u), SPG_OK);
        ISO_CHECK_MEM_EQ(clean_a, clean_b, sizeof(clean_a));
        spg_bidirectional_waveguide_destroy(&wg);
        spg_bidirectional_waveguide_destroy(&wg_snap);
    }

    /* 3. ModalResonator */
    {
        spg_modal_mode_t mode;
        spg_modal_resonator_t *mr = NULL;
        spg_modal_resonator_t *mr_snap = NULL;
        double bad_in[4];
        double ok_in[16];

        mode.freq_hz = 440.0; mode.decay_seconds = 1.0; mode.amplitude = 2.0;
        ISO_CHECK_EQ_INT(spg_modal_resonator_create(48000.0, &mode, 1u, &mr), SPG_OK);
        ISO_CHECK_EQ_INT(spg_modal_resonator_strike(mr, 0.5), SPG_OK);
        ISO_CHECK_EQ_INT(spg_modal_resonator_clone(mr, &mr_snap), SPG_OK);

        memcpy(out, sentinel, sizeof(sentinel));
        bad_in[0] = 0.25; bad_in[1] = DBL_MAX; bad_in[2] = 0.0; bad_in[3] = 0.0;
        ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, bad_in, out, 4u),
                         SPG_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_MEM_EQ(out, sentinel, sizeof(sentinel));
        ISO_CHECK(spg_modal_resonator_equals(mr, mr_snap));

        for (i = 0u; i < 16u; ++i) {
            ok_in[i] = 0.1;
        }
        ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, ok_in, clean_a, 16u), SPG_OK);
        ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr_snap, ok_in, clean_b, 16u), SPG_OK);
        ISO_CHECK_MEM_EQ(clean_a, clean_b, sizeof(clean_a));
        spg_modal_resonator_destroy(&mr);
        spg_modal_resonator_destroy(&mr_snap);
    }

    /* 4. GranularSynth */
    {
        double max_src[4] = { DBL_MAX, DBL_MAX, DBL_MAX, DBL_MAX };
        spg_granular_config_t cfg = spg_granular_default_config();
        spg_granular_synth_t *gs = NULL;
        spg_granular_synth_t *gs_snap = NULL;
        double sentinel8[8] = { 42.25, -17.5, 99.125, -3.5, 11.0, -22.0, 33.0, -44.0 };
        double l_buf[8];
        double r_buf[8];

        cfg.grain_duration_ms = 0.2;
        cfg.gain = 2.0;
        cfg.pan = 0.0;
        cfg.pan_spray = 0.0;
        cfg.density_hz = 1000.0;
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, max_src, 4u, &cfg, &gs), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_clone(gs, &gs_snap), SPG_OK);
        memcpy(l_buf, sentinel8, sizeof(sentinel8));
        memcpy(r_buf, sentinel8, sizeof(sentinel8));
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(gs, l_buf, r_buf, 8u),
                         SPG_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_MEM_EQ(l_buf, sentinel8, sizeof(sentinel8));
        ISO_CHECK_MEM_EQ(r_buf, sentinel8, sizeof(sentinel8));
        ISO_CHECK(spg_granular_synth_equals(gs, gs_snap));
        spg_granular_synth_destroy(&gs);
        spg_granular_synth_destroy(&gs_snap);
    }
}

static void test_regression_lagrange_20k_pick_comb_and_11_grain_overlap(void) {
    double sr = 48000.0;
    double *exc_20k = (double *)calloc(512u, sizeof(double));
    double *out_20k = (double *)calloc(512u, sizeof(double));
    double *out_20k_t = (double *)calloc(512u, sizeof(double));
    double *exc_pulse = (double *)calloc(512u, sizeof(double));
    double *out_p1 = (double *)calloc(512u, sizeof(double));
    double *out_p5 = (double *)calloc(512u, sizeof(double));
    double *pluck_p1 = (double *)calloc(2000u, sizeof(double));
    double *pluck_p5 = (double *)calloc(2000u, sizeof(double));
    spg_bidirectional_waveguide_config_t cfg = spg_bidirectional_waveguide_default_config();
    spg_bidirectional_waveguide_t *wg = NULL;
    double e20k;
    double edc;
    int any_neg = 0;
    size_t i;

    ISO_CHECK(exc_20k && out_20k && out_20k_t && exc_pulse && out_p1 && out_p5 && pluck_p1 && pluck_p5);
    exc_20k[0] = 1.0;
    exc_20k[1] = -0.5;
    cfg.frequency_hz = 20000.0;
    cfg.bridge_damping_gain = 0.995;
    cfg.brightness = 1.0;
    cfg.fractional_mode = SPG_FRAC_LAGRANGE_CUBIC;
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &cfg, &wg), SPG_OK);
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, exc_20k, out_20k, 512u), SPG_OK);
    e20k = dft_mag(out_20k, 24u, 20000.0, sr);
    edc = dft_mag(out_20k, 24u, 0.0, sr);
    ISO_CHECK(e20k > edc * 2.0 && e20k > 0.5);
    for (i = 0u; i < 16u; ++i) {
        if (out_20k[i] < -0.05) {
            any_neg = 1;
        }
    }
    ISO_CHECK(any_neg);
    spg_bidirectional_waveguide_destroy(&wg);

    cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &cfg, &wg), SPG_OK);
    ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, exc_20k, out_20k_t, 512u), SPG_OK);
    e20k = dft_mag(out_20k_t + 64, 512u - 64u, 20000.0, sr);
    edc = dft_mag(out_20k_t + 64, 512u - 64u, 0.0, sr);
    ISO_CHECK(e20k > edc * 2.0 && e20k > 1.0);
    spg_bidirectional_waveguide_destroy(&wg);

    /* pick_position differentiation & H2 check */
    {
        spg_bidirectional_waveguide_t *wg1 = NULL;
        spg_bidirectional_waveguide_t *wg5 = NULL;
        spg_bidirectional_waveguide_config_t c1 = spg_bidirectional_waveguide_default_config();
        spg_bidirectional_waveguide_config_t c5 = spg_bidirectional_waveguide_default_config();
        int differs = 0;
        double h1_p1, h2_p1, h1_p5, h2_p5;

        exc_pulse[0] = 1.0;
        c1.frequency_hz = 240.0; c1.pick_position = 0.13; c1.pickup_position = 0.17;
        c5.frequency_hz = 240.0; c5.pick_position = 0.5;  c5.pickup_position = 0.17;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &c1, &wg1), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &c5, &wg5), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg1, exc_pulse, out_p1, 512u), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg5, exc_pulse, out_p5, 512u), SPG_OK);
        for (i = 0u; i < 512u; ++i) {
            if (out_p1[i] != out_p5[i]) {
                differs = 1;
                break;
            }
        }
        ISO_CHECK(differs);

        spg_bidirectional_waveguide_reset(wg1);
        spg_bidirectional_waveguide_pluck(wg1, 1.0, 42ULL);
        spg_bidirectional_waveguide_process_block(wg1, NULL, pluck_p1, 2000u);
        h1_p1 = dft_mag(pluck_p1, 2000u, 240.0, sr);
        h2_p1 = dft_mag(pluck_p1, 2000u, 480.0, sr);
        ISO_CHECK(h2_p1 > h1_p1 * 0.25);

        spg_bidirectional_waveguide_reset(wg5);
        spg_bidirectional_waveguide_pluck(wg5, 1.0, 42ULL);
        spg_bidirectional_waveguide_process_block(wg5, NULL, pluck_p5, 2000u);
        h1_p5 = dft_mag(pluck_p5, 2000u, 240.0, sr);
        h2_p5 = dft_mag(pluck_p5, 2000u, 480.0, sr);
        ISO_CHECK(h2_p5 < h1_p5 * 0.15);

        spg_bidirectional_waveguide_destroy(&wg1);
        spg_bidirectional_waveguide_destroy(&wg5);
    }

    /* Extreme pick comb [-DBL_MAX, 0, DBL_MAX, 0] and 11-grain unity overlap */
    {
        double ext_exc[4] = { -DBL_MAX, 0.0, DBL_MAX, 0.0 };
        double ext_out[4] = { 0.0, 0.0, 0.0, 0.0 };
        spg_karplus_strong_config_t ksc = spg_karplus_strong_default_config();
        spg_karplus_strong_t *ks = NULL;
        spg_bidirectional_waveguide_config_t wgc = spg_bidirectional_waveguide_default_config();
        spg_bidirectional_waveguide_t *wge = NULL;
        double max_src[4] = { DBL_MAX, DBL_MAX, DBL_MAX, DBL_MAX };
        spg_granular_config_t gc = spg_granular_default_config();
        spg_granular_synth_t *gs = NULL;
        double l16[16], r16[16];

        ksc.frequency_hz = 25.0; ksc.damping_gain = 0.0; ksc.pick_position = 0.5;
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(100.0, &ksc, &ks), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, ext_exc, ext_out, 4u), SPG_OK);
        for (i = 0u; i < 4u; ++i) {
            assert_hygienic(ext_out[i]);
        }
        ISO_CHECK_EQ_INT(spg_karplus_strong_pluck_with_excitation(ks, ext_exc, 4u), SPG_OK);
        spg_karplus_strong_destroy(&ks);

        wgc.frequency_hz = 25.0; wgc.bridge_damping_gain = 0.0; wgc.pick_position = 0.5;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(100.0, &wgc, &wge), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wge, ext_exc, ext_out, 4u), SPG_OK);
        for (i = 0u; i < 4u; ++i) {
            assert_hygienic(ext_out[i]);
        }
        spg_bidirectional_waveguide_destroy(&wge);

        gc.window = spg_grain_window_tukey(0.0);
        gc.density_hz = 0.0;
        gc.gain = 1.0;
        gc.pan = -1.0;
        gc.max_grains = 16u;
        ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, max_src, 4u, &gc, &gs), SPG_OK);
        for (i = 0u; i < 11u; ++i) {
            ISO_CHECK_EQ_INT(spg_granular_synth_trigger_grain(gs, 0.5, 1.0, -1.0, 1.0), SPG_OK);
        }
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(gs, l16, r16, 16u), SPG_OK);
        for (i = 0u; i < 16u; ++i) {
            assert_hygienic(l16[i]);
            assert_hygienic(r16[i]);
            ISO_CHECK(l16[i] == DBL_MAX);
        }
        spg_granular_synth_destroy(&gs);
    }

    free(exc_20k);
    free(out_20k);
    free(out_20k_t);
    free(exc_pulse);
    free(out_p1);
    free(out_p5);
    free(pluck_p1);
    free(pluck_p5);
}

static void test_regression_round1_window_eval_and_render_stereo(void) {
    double non_finites[3];
    spg_grain_window_t w;
    double src[4] = { 0.1, -0.2, 0.3, -0.4 };
    spg_granular_config_t cfg = spg_granular_default_config();
    spg_granular_synth_t *gs = NULL;
    double *stereo_nulls[2] = { NULL, NULL };
    double buf_l[4] = { 1.0, 2.0, 3.0, 4.0 };
    double buf_r[4] = { 5.0, 6.0, 7.0, 8.0 };
    double *stereo_one_null_l[2];
    double *stereo_one_null_r[2];
    double *stereo_valid[2];
    double *stereo_overlap[2];
    int i;

    non_finites[0] = test_nan();
    non_finites[1] = test_pos_inf();
    non_finites[2] = test_neg_inf();

    /* Invalid window parameters and non-finite u_raw must return +0.0 without div-by-zero */
    w = spg_grain_window_gaussian(0.0);
    ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
    w = spg_grain_window_gaussian(SPG_MIN_GAUSSIAN_SIGMA * 0.5);
    ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
    w = spg_grain_window_gaussian(SPG_MAX_GAUSSIAN_SIGMA + 0.5);
    ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
    w = spg_grain_window_tukey(-0.1);
    ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
    w = spg_grain_window_tukey(1.5);
    ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
    w.type = (spg_grain_window_type_t)99;
    w.param = 0.25;
    ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);

    for (i = 0; i < 3; ++i) {
        double bad = non_finites[i];
        w = spg_grain_window_hann();
        ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, bad)) == 0ULL);
        w = spg_grain_window_tukey(0.5);
        ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, bad)) == 0ULL);
        w = spg_grain_window_tukey(bad);
        ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
        w = spg_grain_window_gaussian(0.25);
        ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, bad)) == 0ULL);
        w = spg_grain_window_gaussian(bad);
        ISO_CHECK(dbl_to_bits(spg_grain_window_eval(&w, 0.5)) == 0ULL);
    }

    /* render_stereo structural validation order before dereference/dispatch */
    ISO_CHECK_EQ_INT(spg_granular_synth_create(48000.0, src, 4u, &cfg, &gs), SPG_OK);
    ISO_CHECK_EQ_INT(
        spg_granular_synth_render_stereo(gs, stereo_nulls, 2u, SPG_MAX_BLOCK_FRAMES + 1u),
        SPG_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_nulls, 1u, 0u),
                     SPG_ERR_SHAPE_MISMATCH);
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_nulls, 2u, 0u),
                     SPG_ERR_NULL_POINTER);

    stereo_one_null_l[0] = NULL;
    stereo_one_null_l[1] = buf_r;
    stereo_one_null_r[0] = buf_l;
    stereo_one_null_r[1] = NULL;
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_one_null_l, 2u, 0u),
                     SPG_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_one_null_r, 2u, 0u),
                     SPG_ERR_NULL_POINTER);

    stereo_overlap[0] = buf_l;
    stereo_overlap[1] = buf_l + 1;
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_overlap, 2u, 2u),
                     SPG_ERR_SHAPE_MISMATCH);

    stereo_valid[0] = buf_l;
    stereo_valid[1] = buf_r;
    ISO_CHECK_EQ_INT(spg_granular_synth_render_stereo(gs, stereo_valid, 2u, 0u), SPG_OK);
    ISO_CHECK(buf_l[0] == 1.0 && buf_r[0] == 5.0);

    spg_granular_synth_destroy(&gs);
}

/* ================================================================== */
/* 3. Property-Based Tests (SplitMix64)                               */
/* ================================================================== */

static void test_pbt_karplus_strong_thiran_passivity(void) {
    test_rng_t rng;
    int trial;
    rng_init(&rng, 0x5E03000100020003ULL);
    for (trial = 0; trial < 40; ++trial) {
        double sr = 8000.0 + rng_unit(&rng) * 88000.0;
        double freq = 50.0 + rng_unit(&rng) * (0.20 * sr);
        double damping = rng_bipolar(&rng) * 0.998;
        spg_karplus_strong_config_t cfg = spg_karplus_strong_default_config();
        spg_karplus_strong_t *ks = NULL;
        double prev_e;
        int step;

        if (damping < -0.998) damping = -0.998;
        if (damping > 0.998) damping = 0.998;
        cfg.frequency_hz = freq;
        cfg.damping_gain = damping;
        cfg.brightness = rng_unit(&rng);
        cfg.pick_position = rng_unit(&rng);
        cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;

        ISO_CHECK_EQ_INT(spg_karplus_strong_create(sr, &cfg, &ks), SPG_OK);
        ISO_CHECK(test_abs(spg_karplus_strong_thiran_coeff(ks)) < 1.0);
        ISO_CHECK(test_abs(spg_karplus_strong_bridge_gain(ks)) < 1.0);
        ISO_CHECK_EQ_INT(spg_karplus_strong_pluck(ks, 0.8, rng_next_u64(&rng)), SPG_OK);

        prev_e = spg_karplus_strong_total_energy_sq(ks);
        assert_hygienic(prev_e);
        for (step = 0; step < 24; ++step) {
            double out = 0.0;
            double next_e;
            ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, &out, 1u), SPG_OK);
            assert_hygienic(out);
            next_e = spg_karplus_strong_total_energy_sq(ks);
            assert_hygienic(next_e);
            ISO_CHECK(next_e <= prev_e + 1.0e-12);
            prev_e = next_e;
        }
        spg_karplus_strong_destroy(&ks);
    }
}

static void test_pbt_bidirectional_waveguide_passivity_and_meend(void) {
    test_rng_t rng;
    int trial;
    rng_init(&rng, 0x5E03111122223333ULL);
    for (trial = 0; trial < 32; ++trial) {
        double sr = 16000.0 + rng_unit(&rng) * 80000.0;
        double f0 = 80.0 + rng_unit(&rng) * 800.0;
        double f1 = 80.0 + rng_unit(&rng) * 800.0;
        spg_bidirectional_waveguide_config_t cfg = spg_bidirectional_waveguide_default_config();
        spg_bidirectional_waveguide_t *wg = NULL;
        spg_bidirectional_waveguide_t *wg_lag = NULL;
        double prev_e;
        size_t frames;
        double *curve = NULL;
        double *out = NULL;
        size_t i;
        int step;

        cfg.frequency_hz = f0;
        cfg.bridge_damping_gain = 0.9 + rng_unit(&rng) * 0.095;
        cfg.nut_reflection_gain = -(0.8 + rng_unit(&rng) * 0.2);
        cfg.brightness = rng_unit(&rng);
        cfg.pick_position = rng_unit(&rng);
        cfg.pickup_position = rng_unit(&rng);
        cfg.fractional_mode = SPG_FRAC_THIRAN_ALLPASS;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &cfg, &wg), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_pluck(wg, 0.9, rng_next_u64(&rng)), SPG_OK);
        prev_e = spg_bidirectional_waveguide_total_energy_sq(wg);
        for (step = 0; step < 16; ++step) {
            double s = 0.0;
            double next_e;
            ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block(wg, NULL, &s, 1u), SPG_OK);
            assert_hygienic(s);
            next_e = spg_bidirectional_waveguide_total_energy_sq(wg);
            ISO_CHECK(next_e <= prev_e + 1.0e-12);
            prev_e = next_e;
        }
        spg_bidirectional_waveguide_destroy(&wg);

        cfg = spg_bidirectional_waveguide_default_config();
        cfg.frequency_hz = f0;
        cfg.fractional_mode = SPG_FRAC_LAGRANGE_CUBIC;
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_create(sr, &cfg, &wg_lag), SPG_OK);
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_pluck(wg_lag, 0.75, rng_next_u64(&rng)), SPG_OK);
        frames = 64u + (size_t)rng_bounded(&rng, 128ULL);
        curve = (double *)calloc(frames, sizeof(double));
        out = (double *)calloc(frames, sizeof(double));
        ISO_CHECK(curve != NULL && out != NULL);
        for (i = 0u; i < frames; ++i) {
            curve[i] = f0 + (f1 - f0) * ((double)i / (double)frames);
        }
        ISO_CHECK_EQ_INT(spg_bidirectional_waveguide_process_block_with_freq(wg_lag, curve, NULL, out, frames),
                         SPG_OK);
        for (i = 0u; i < frames; ++i) {
            assert_hygienic(out[i]);
        }
        free(curve);
        free(out);
        spg_bidirectional_waveguide_destroy(&wg_lag);
    }
}

static void test_pbt_modal_resonator_decay_and_poles(void) {
    test_rng_t rng;
    int trial;
    rng_init(&rng, 0x5E03444455556666ULL);
    for (trial = 0; trial < 32; ++trial) {
        double sr = 1.0 + rng_unit(&rng) * 191999.0;
        size_t count = 1u + (size_t)rng_bounded(&rng, (uint64_t)SPG_MAX_MODES);
        double min_hz = (1.0e-6 * sr > 1.0e-4) ? (1.0e-6 * sr) : 1.0e-4;
        double max_hz = 0.49 * sr;
        spg_modal_mode_t modes[SPG_MAX_MODES];
        double radii[SPG_MAX_MODES];
        spg_modal_resonator_t *mr = NULL;
        size_t frames;
        double *input = NULL;
        double *out = NULL;
        double prev_e;
        size_t i;
        int step;

        for (i = 0u; i < count; ++i) {
            modes[i].freq_hz = min_hz + rng_unit(&rng) * (max_hz - min_hz);
            modes[i].decay_seconds = 0.005 + rng_unit(&rng) * 5.0;
            modes[i].amplitude = rng_bipolar(&rng) * 2.0;
        }
        ISO_CHECK_EQ_INT(spg_modal_resonator_create(sr, modes, count, &mr), SPG_OK);
        ISO_CHECK_EQ_INT(spg_modal_resonator_pole_radii(mr, radii, count), SPG_OK);
        for (i = 0u; i < count; ++i) {
            ISO_CHECK(radii[i] < 1.0);
            ISO_CHECK(radii[i] == 0.0 || radii[i] >= SPG_SUBNORMAL_THRESHOLD);
        }

        frames = 16u + (size_t)rng_bounded(&rng, 64ULL);
        input = (double *)calloc(frames, sizeof(double));
        out = (double *)calloc(frames, sizeof(double));
        ISO_CHECK(input != NULL && out != NULL);
        for (i = 0u; i < frames; ++i) {
            input[i] = rng_bipolar(&rng);
        }
        ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, input, out, frames), SPG_OK);
        for (i = 0u; i < frames; ++i) {
            assert_hygienic(out[i]);
        }
        prev_e = spg_modal_resonator_total_energy_sq(mr);
        assert_hygienic(prev_e);
        for (step = 0; step < 12; ++step) {
            double z = 0.0;
            double zout = 0.0;
            double next_e;
            ISO_CHECK_EQ_INT(spg_modal_resonator_process_block(mr, &z, &zout, 1u), SPG_OK);
            assert_hygienic(zout);
            next_e = spg_modal_resonator_total_energy_sq(mr);
            assert_hygienic(next_e);
            ISO_CHECK(next_e <= prev_e + 1.0e-12);
            prev_e = next_e;
        }
        free(input);
        free(out);
        spg_modal_resonator_destroy(&mr);
    }
}

static void test_pbt_granular_determinism_and_hygiene(void) {
    test_rng_t rng;
    int trial;
    rng_init(&rng, 0x5E03777788889999ULL);
    for (trial = 0; trial < 24; ++trial) {
        double sr = 8000.0 + rng_unit(&rng) * 88000.0;
        size_t src_len = 32u + (size_t)rng_bounded(&rng, 1024ULL);
        double *src = (double *)calloc(src_len, sizeof(double));
        spg_granular_config_t cfg = spg_granular_default_config();
        spg_granular_synth_t *g1 = NULL;
        spg_granular_synth_t *g2 = NULL;
        size_t frames = 32u + (size_t)rng_bounded(&rng, 256ULL);
        double *l1 = (double *)calloc(frames, sizeof(double));
        double *r1 = (double *)calloc(frames, sizeof(double));
        double *l2 = (double *)calloc(frames, sizeof(double));
        double *r2 = (double *)calloc(frames, sizeof(double));
        uint64_t wsel = rng_bounded(&rng, 3ULL);
        size_t i;

        ISO_CHECK(src && l1 && r1 && l2 && r2);
        for (i = 0u; i < src_len; ++i) {
            src[i] = rng_bipolar(&rng);
        }
        if (wsel == 0ULL) {
            cfg.window = spg_grain_window_hann();
        } else if (wsel == 1ULL) {
            cfg.window = spg_grain_window_tukey(rng_unit(&rng));
        } else {
            cfg.window = spg_grain_window_gaussian(0.05 + rng_unit(&rng) * 0.95);
        }
        cfg.interpolation = (rng_bounded(&rng, 2ULL) == 0ULL)
            ? SPG_INTERP_LINEAR
            : SPG_INTERP_CUBIC_HERMITE;
        cfg.position = rng_unit(&rng);
        cfg.grain_duration_ms = 1.0 + rng_unit(&rng) * 80.0;
        cfg.density_hz = rng_unit(&rng) * 800.0;
        cfg.pitch_ratio = 0.25 + rng_unit(&rng) * 3.75;
        cfg.position_spray = rng_unit(&rng);
        cfg.pitch_spray_semitones = rng_unit(&rng) * 12.0;
        cfg.pan = rng_bipolar(&rng);
        cfg.pan_spray = rng_unit(&rng);
        cfg.gain = rng_unit(&rng) * 2.0;
        cfg.max_grains = 1u + (size_t)rng_bounded(&rng, (uint64_t)SPG_MAX_GRAINS);
        cfg.seed = rng_next_u64(&rng);

        ISO_CHECK_EQ_INT(spg_granular_synth_create(sr, src, src_len, &cfg, &g1), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_create(sr, src, src_len, &cfg, &g2), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(g1, l1, r1, frames), SPG_OK);
        ISO_CHECK_EQ_INT(spg_granular_synth_render_block(g2, l2, r2, frames), SPG_OK);

        ISO_CHECK(spg_granular_synth_active_grain_count(g1) <= cfg.max_grains);
        ISO_CHECK(spg_granular_synth_active_grain_count(g1) <= SPG_MAX_GRAINS);
        for (i = 0u; i < frames; ++i) {
            ISO_CHECK(l1[i] == l2[i]);
            ISO_CHECK(r1[i] == r2[i]);
            assert_hygienic(l1[i]);
            assert_hygienic(r1[i]);
        }

        free(src);
        free(l1);
        free(r1);
        free(l2);
        free(r2);
        spg_granular_synth_destroy(&g1);
        spg_granular_synth_destroy(&g2);
    }
}

static void test_pbt_transactional_rollback_equivalence(void) {
    test_rng_t rng;
    int trial;
    rng_init(&rng, 0x5E03AAAABBBBCCCCULL);
    for (trial = 0; trial < 20; ++trial) {
        spg_karplus_strong_config_t cfg = spg_karplus_strong_default_config();
        spg_karplus_strong_t *ks = NULL;
        spg_karplus_strong_t *ks_expected = NULL;
        size_t warm = 1u + (size_t)rng_bounded(&rng, 64ULL);
        double *warm_buf = (double *)calloc(warm, sizeof(double));
        double bad_exc[8];
        double out[8];
        size_t bad_idx = (size_t)rng_bounded(&rng, 8ULL);
        double a[32], b[32];
        size_t i;

        ISO_CHECK(warm_buf != NULL);
        ISO_CHECK_EQ_INT(spg_karplus_strong_create(48000.0, &cfg, &ks), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_pluck(ks, 0.7, rng_next_u64(&rng)), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, warm_buf, warm), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_clone(ks, &ks_expected), SPG_OK);

        for (i = 0u; i < 8u; ++i) {
            bad_exc[i] = 0.1;
            out[i] = 123.456;
        }
        bad_exc[bad_idx] = test_nan();
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, bad_exc, out, 8u),
                         SPG_ERR_NON_FINITE_INPUT);
        for (i = 0u; i < 8u; ++i) {
            ISO_CHECK(out[i] == 123.456);
        }
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks, NULL, a, 32u), SPG_OK);
        ISO_CHECK_EQ_INT(spg_karplus_strong_process_block(ks_expected, NULL, b, 32u), SPG_OK);
        ISO_CHECK_MEM_EQ(a, b, sizeof(a));

        free(warm_buf);
        spg_karplus_strong_destroy(&ks);
        spg_karplus_strong_destroy(&ks_expected);
    }
}

int main(void) {
    printf("synth-physical-granular (C17) tests\n");

    test_karplus_strong_thiran_passivity_and_tuning();
    test_karplus_strong_pick_comb_notches_h2();
    test_bidirectional_waveguide_passivity_and_meend();
    test_modal_resonator_strict_decay();
    test_granular_windows_determinism_and_overlap();

    test_hostile_cwe20_non_finite_and_invalid_enums();
    test_hostile_cwe369_zero_division_and_zero_dimension();
    test_hostile_cwe400_limits_nyquist_and_bridge_stability();
    test_hostile_cwe476_null_overlap_and_exact_malloc_bounds();
    test_hostile_cwe190_681_extreme_samples_and_narrow_f32();
    test_hostile_transactional_atomicity();
    test_regression_lagrange_20k_pick_comb_and_11_grain_overlap();
    test_regression_round1_window_eval_and_render_stereo();

    test_pbt_karplus_strong_thiran_passivity();
    test_pbt_bidirectional_waveguide_passivity_and_meend();
    test_pbt_modal_resonator_decay_and_poles();
    test_pbt_granular_determinism_and_hygiene();
    test_pbt_transactional_rollback_equivalence();

    return ISO_TEST_RESULT();
}

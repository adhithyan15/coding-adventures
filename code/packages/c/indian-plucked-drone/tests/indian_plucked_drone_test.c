/*
 * indian_plucked_drone_test.c — unit, invariant, hostile-input (CWE-20/119/125/
 * 190/369/400/401/415/416/476/674/681/787/908), exact-size malloc(1 * ...)
 * boundary, and SplitMix64 PBT tests for c/indian-plucked-drone (pure ISO C17).
 */
#include "indian_plucked_drone.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define TEST_PI 3.14159265358979323846264338327950288

/* ================================================================== */
/* Pure ISO C17 Test Helpers (No <math.h>, Small Stack Frames)        */
/* ================================================================== */

static double t_abs(double x) { return x < 0.0 ? -x : x; }

static uint64_t dbl_to_bits(double x) {
    uint64_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static uint32_t f32_to_bits(float x) {
    uint32_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static double bits_to_dbl(uint64_t u) {
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static int t_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double t_sin(double x) {
    static const double TWO_PI = 6.28318530717958647693;
    static const double INV_PIO2 = 0.63661977236758134308;
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;
    if (t_abs(x) > 1e6) {
        int64_t turns = (int64_t)(x / TWO_PI);
        x -= (double)turns * TWO_PI;
    }
    q = (int64_t)(x * INV_PIO2 + (x >= 0.0 ? 0.5 : -0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    z = r * r;
    s = r * (1.0 - z / 6.0 * (1.0 - z / 20.0 * (1.0 - z / 42.0 *
        (1.0 - z / 72.0 * (1.0 - z / 110.0 * (1.0 - z / 156.0))))));
    c = 1.0 - 0.5 * z * (1.0 - z / 12.0 * (1.0 - z / 30.0 *
        (1.0 - z / 56.0 * (1.0 - z / 90.0 * (1.0 - z / 132.0)))));
    quad = (int)(q & 3);
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0:  return s;
        case 1:  return c;
        case 2:  return -s;
        default: return -c;
    }
}

static double t_sqrt(double x) {
    double scaled = x;
    double factor = 1.0;
    double g;
    int i;
    if (x <= 0.0 || !t_isfinite(x)) return 0.0;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
    g = scaled >= 1.0 ? scaled : 1.0;
    for (i = 0; i < 16; ++i) g = 0.5 * (g + scaled / g);
    return g * factor;
}

static double t_log2(double x) {
    static const double SQRT_HALF = 0.70710678118654752440;
    static const double SQRT_TWO  = 1.41421356237309504880;
    static const double LN2       = 0.69314718055994530942;
    double m = x;
    int k = 0;
    double u;
    double u2;
    double term;
    double sum = 0.0;
    int i;
    if (x <= 0.0 || !t_isfinite(x)) return 0.0;
    while (m < SQRT_HALF) { m *= 2.0; --k; }
    while (m >= SQRT_TWO) { m *= 0.5; ++k; }
    u = (m - 1.0) / (m + 1.0);
    u2 = u * u;
    term = u;
    for (i = 0; i < 16; ++i) {
        sum += term / (double)(2 * i + 1);
        term *= u2;
    }
    return (2.0 * sum) / LN2 + (double)k;
}

static double t_exp2(double x) {
    static const double LN2 = 0.69314718055994530942;
    int k = (int)(x >= 0.0 ? (x + 0.5) : (x - 0.5));
    double r = x - (double)k;
    double arg = r * LN2;
    double term = 1.0;
    double sum = 1.0;
    double scale = 1.0;
    int i;
    for (i = 1; i <= 18; ++i) {
        term *= arg / (double)i;
        sum += term;
    }
    if (k >= 0) {
        for (i = 0; i < k; ++i) scale *= 2.0;
    } else {
        for (i = 0; i < -k; ++i) scale *= 0.5;
    }
    return sum * scale;
}

static double calc_rms(const double *xs, size_t n) {
    double sum = 0.0;
    size_t i;
    for (i = 0u; i < n; ++i) sum += xs[i] * xs[i];
    return t_sqrt(sum / (double)n);
}

static void check_hygienic(double v) {
    ISO_CHECK(t_isfinite(v));
    ISO_CHECK(v >= -1.0 && v <= 1.0);
    ISO_CHECK(v == 0.0 || t_abs(v) >= IPD_SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(-0.0));
}

/* ================================================================== */
/* 1. Unit & Physical Invariant Tests                                 */
/* ================================================================== */

static void test_jawari_invariants(void) {
    ipd_jawari_config_t configs[5];
    size_t c_idx;
    configs[0] = ipd_jawari_default_config();
    configs[1] = ipd_jawari_tanpura_config();
    configs[2] = ipd_jawari_sitar_config();
    configs[3] = ipd_jawari_sarod_config();
    configs[4] = ipd_jawari_veena_config();

    for (c_idx = 0u; c_idx < 5u; ++c_idx) {
        ipd_jawari_t *b = NULL;
        int i;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&configs[c_idx], &b), IPD_OK);
        ISO_CHECK(b != NULL);
        for (i = -200; i <= 200; ++i) {
            double r = ipd_jawari_effective_reflection_gain(b, (double)i * 0.01);
            ISO_CHECK(r >= 0.0 && r <= 1.0);
        }
        ipd_jawari_destroy(&b);
        ISO_CHECK(b == NULL);
        ipd_jawari_destroy(&b); /* idempotent */
    }

    /* Zero input decays to exact zero without self-oscillation */
    {
        ipd_jawari_config_t tcfg = ipd_jawari_tanpura_config();
        ipd_jawari_t *b = NULL;
        double refl = 0.0;
        double out = 0.0;
        int i;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&tcfg, &b), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, 0.8, &refl, &out), IPD_OK);
        for (i = 0; i < 65000; ++i) {
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, 0.0, &refl, &out), IPD_OK);
            ISO_CHECK(t_isfinite(refl) && t_isfinite(out));
        }
        ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, 0.0, &refl, &out), IPD_OK);
        ISO_CHECK(refl == 0.0 && out == 0.0);
        ipd_jawari_destroy(&b);
    }

    /* Unit impulse reflected energy strictly bounded */
    {
        ipd_jawari_config_t tcfg = ipd_jawari_tanpura_config();
        ipd_jawari_t *b = NULL;
        double refl = 0.0;
        double out = 0.0;
        double energy = 0.0;
        int i;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&tcfg, &b), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, 1.0, &refl, &out), IPD_OK);
        energy += refl * refl;
        for (i = 0; i < 2000; ++i) {
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, 0.0, &refl, &out), IPD_OK);
            energy += refl * refl;
        }
        ISO_CHECK(energy <= 1.0 + 1e-12);
        ipd_jawari_destroy(&b);
    }

    /* DC-preserving lattice allpass: +0.5 DC converges to +0.5 */
    {
        ipd_jawari_config_t cfg = ipd_jawari_default_config();
        ipd_jawari_t *b = NULL;
        double refl = 0.0;
        double out = 0.0;
        int i;
        cfg.curvature = 0.0;
        cfg.jiva_thread = 0.0;
        cfg.brightness = 1.0;
        cfg.formant_sweep_depth = 0.5;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&cfg, &b), IPD_OK);
        for (i = 0; i < 512; ++i) {
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, 0.5, &refl, &out), IPD_OK);
        }
        ISO_CHECK_EQ_DBL(refl, 0.5, 1e-3);
        ipd_jawari_destroy(&b);
    }
}

static void test_waveguide_and_high_sr_pitch(void) {
    /* Unplucked string emits exact zero */
    {
        ipd_string_params_t p = ipd_string_params_melody(220.0);
        ipd_plucked_string_t *s = NULL;
        double *buf = (double *)calloc(512u, sizeof(double));
        size_t i;
        ISO_CHECK(buf != NULL);
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, &p, 0x1234u, &s), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_plucked_string_render_block(s, buf, 512u), IPD_OK);
        for (i = 0u; i < 512u; ++i) {
            ISO_CHECK(buf[i] == 0.0);
        }
        ipd_plucked_string_destroy(&s);
        free(buf);
    }

    /* Plucked string decays monotonically in tail */
    {
        ipd_string_params_t p = ipd_string_params_melody(261.63);
        ipd_plucked_string_t *s = NULL;
        double *first = (double *)calloc(2048u, sizeof(double));
        double *mid = (double *)calloc(2048u, sizeof(double));
        double *tail = (double *)calloc(2048u, sizeof(double));
        int k;
        double r_first, r_mid, r_tail;
        ISO_CHECK(first != NULL && mid != NULL && tail != NULL);
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, &p, 0x5678u, &s), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_plucked_string_pluck(s, 0.9, 0, 0.0, 0, 0.0), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_plucked_string_render_block(s, first, 2048u), IPD_OK);
        for (k = 0; k < 10; ++k) ISO_CHECK_EQ_INT(ipd_plucked_string_render_block(s, mid, 2048u), IPD_OK);
        for (k = 0; k < 30; ++k) ISO_CHECK_EQ_INT(ipd_plucked_string_render_block(s, tail, 2048u), IPD_OK);
        r_first = calc_rms(first, 2048u);
        r_mid = calc_rms(mid, 2048u);
        r_tail = calc_rms(tail, 2048u);
        ISO_CHECK(r_first > 0.01);
        ISO_CHECK(r_mid < r_first);
        ISO_CHECK(r_tail < r_mid);
        ipd_plucked_string_destroy(&s);
        free(first);
        free(mid);
        free(tail);
    }

    /* Continuous meend smoothly changes delay without steps */
    {
        ipd_string_params_t p = ipd_string_params_melody(261.63);
        ipd_plucked_string_t *s = NULL;
        double prev_delay;
        int step;
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, &p, 0x9999u, &s), IPD_OK);
        prev_delay = ipd_plucked_string_current_delay_samples(s);
        for (step = 1; step <= 70; ++step) {
            double d;
            ISO_CHECK_EQ_INT(
                ipd_plucked_string_set_pitch_bend_immediate_bounded(
                    s, (double)step * 10.0, 0.0, 700.0),
                IPD_OK);
            d = ipd_plucked_string_current_delay_samples(s);
            ISO_CHECK(d < prev_delay);
            ISO_CHECK((prev_delay - d) < 2.0);
            prev_delay = d;
        }
        ipd_plucked_string_destroy(&s);
    }

    /* High sample-rate low-pitch strings with tanpura jawari must not octave-collapse */
    {
        static const double SRS[3] = {48000.0, 192000.0, 384000.0};
        static const double HZ[3] = {20.0, 55.0, 65.41};
        size_t idx;
        for (idx = 0u; idx < 3u; ++idx) {
            double sr = SRS[idx];
            double target_hz = HZ[idx];
            ipd_string_params_t p;
            ipd_plucked_string_t *s = NULL;
            size_t total = (size_t)(sr * 0.5);
            double *buf = (double *)calloc(total, sizeof(double));
            size_t i;
            size_t skip = total / 4u;
            size_t expected_lag = (size_t)(sr / target_hz + 0.5);
            size_t min_lag = (expected_lag / 2u) > 4u ? (expected_lag / 2u) : 4u;
            size_t max_lag = (expected_lag * 3u / 2u) < (total - skip - 1u)
                             ? (expected_lag * 3u / 2u) : (total - skip - 1u);
            size_t best_lag = expected_lag;
            double best_corr = -1e300;
            size_t lag;
            double est_hz;
            double cents_err;

            ISO_CHECK(buf != NULL);
            memset(&p, 0, sizeof(p));
            p.freq_hz = target_hz;
            p.decay = 0.9985;
            p.damping = 0.14;
            p.pluck_pos = 0.12;
            p.bend_smoothing_seconds = 0.0;
            p.has_jawari = 1;
            p.jawari = ipd_jawari_tanpura_config();

            ISO_CHECK_EQ_INT(ipd_plucked_string_create(sr, &p, 0x7777u, &s), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_plucked_string_pluck(s, 0.8, 0, 0.0, 0, 0.0), IPD_OK);
            for (i = 0u; i < total; ++i) {
                buf[i] = ipd_plucked_string_process_sample(s);
            }
            for (lag = min_lag; lag <= max_lag; ++lag) {
                double corr = 0.0;
                for (i = skip; i < total - lag; ++i) {
                    corr += buf[i] * buf[i + lag];
                }
                if (corr > best_corr) {
                    best_corr = corr;
                    best_lag = lag;
                }
            }
            est_hz = sr / (double)best_lag;
            cents_err = 1200.0 * t_abs(t_log2(est_hz / target_hz));
            ISO_CHECK(cents_err < 120.0);
            ipd_plucked_string_destroy(&s);
            free(buf);
        }
    }
}

static void test_instruments_and_taraf(void) {
    /* Taraf selective resonance */
    {
        double freqs[3] = {220.0, 311.13, 440.0};
        ipd_taraf_config_t cfg = ipd_taraf_default_config();
        ipd_taraf_bank_t *bank = NULL;
        size_t n;
        double e_match = 0.0;
        double e_mismatch = 0.0;
        cfg.frequencies_hz = freqs;
        cfg.num_frequencies = 3u;
        cfg.bridge_admittance = 0.08;
        cfg.decay = 0.9985;
        cfg.damping = 0.10;
        cfg.output_gain = 0.5;
        ISO_CHECK_EQ_INT(ipd_taraf_bank_create(48000.0, &cfg, 0x1020u, &bank), IPD_OK);
        for (n = 0u; n < 19200u; ++n) {
            double t = (double)n / 48000.0;
            double drive = 0.25 * t_sin(2.0 * TEST_PI * 220.0 * t);
            (void)ipd_taraf_bank_process_sample(bank, drive);
        }
        ISO_CHECK_EQ_INT(ipd_taraf_bank_delay_line_energy(bank, 0u, &e_match), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_taraf_bank_delay_line_energy(bank, 1u, &e_mismatch), IPD_OK);
        ISO_CHECK(e_match > e_mismatch * 10.0);
        ipd_taraf_bank_destroy(&bank);
    }

    /* Tanpura 4-string & 5-string cycles */
    {
        static const ipd_tanpura_tuning_t TUNINGS[4] = {
            IPD_TANPURA_PA_SA_SA_SA,
            IPD_TANPURA_MA_SA_SA_SA,
            IPD_TANPURA_NI_SA_SA_SA,
            IPD_TANPURA_FIVE_STRING_PA_SA_SA_SA
        };
        double *buf = (double *)calloc(4096u, sizeof(double));
        size_t ti;
        ISO_CHECK(buf != NULL);
        for (ti = 0u; ti < 4u; ++ti) {
            ipd_tanpura_config_t cfg = ipd_tanpura_default_config(130.81, TUNINGS[ti]);
            ipd_tanpura_t *t = NULL;
            size_t expected = (TUNINGS[ti] == IPD_TANPURA_FIVE_STRING_PA_SA_SA_SA) ? 5u : 4u;
            int active = 0;
            size_t i;
            double e_before, e_after;
            int k;
            cfg.pluck_interval_seconds = 0.06;
            ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &cfg, &t), IPD_OK);
            ISO_CHECK_EQ_UINT(ipd_tanpura_string_count(t), expected);
            ISO_CHECK_EQ_INT(ipd_tanpura_render_block(t, buf, 4096u), IPD_OK);
            for (i = 0u; i < 4096u; ++i) {
                if (t_abs(buf[i]) > 1e-3) active = 1;
            }
            ISO_CHECK(active);
            ISO_CHECK(ipd_tanpura_next_string_index(t) > 0u);
            ISO_CHECK_EQ_INT(ipd_tanpura_set_auto_cycle(t, 0), IPD_OK);
            e_before = ipd_tanpura_total_string_energy(t);
            for (k = 0; k < 8; ++k) {
                ISO_CHECK_EQ_INT(ipd_tanpura_render_block(t, buf, 4096u), IPD_OK);
            }
            e_after = ipd_tanpura_total_string_energy(t);
            ISO_CHECK(e_after < e_before);
            ipd_tanpura_destroy(&t);
        }
        free(buf);
    }

    /* Sitar yaman_11 sympathetic resonance + bhairav_13 meend + clone */
    {
        double sa = 261.63;
        ipd_sitar_t *sitar = NULL;
        ipd_sitar_t *cloned = NULL;
        double *buf = (double *)calloc(4096u, sizeof(double));
        double *curve = (double *)calloc(256u, sizeof(double));
        double *out = (double *)calloc(256u, sizeof(double));
        double e_sa = 0.0, e_ma = 0.0;
        int k;
        size_t i;
        ISO_CHECK(buf != NULL && curve != NULL && out != NULL);
        ISO_CHECK_EQ_INT(ipd_sitar_create_yaman_11(48000.0, sa, &sitar), IPD_OK);
        ISO_CHECK_EQ_UINT(ipd_taraf_bank_len(ipd_sitar_taraf(sitar)), 11u);
        ISO_CHECK_EQ_INT(ipd_sitar_pluck_baj(sitar, sa, 0.95, 0.14), IPD_OK);
        for (k = 0; k < 4; ++k) ISO_CHECK_EQ_INT(ipd_sitar_render_block(sitar, buf, 4096u), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_taraf_bank_delay_line_energy(ipd_sitar_taraf(sitar), 1u, &e_sa), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_taraf_bank_delay_line_energy(ipd_sitar_taraf(sitar), 4u, &e_ma), IPD_OK);
        ISO_CHECK(e_sa > e_ma * 4.0);

        ISO_CHECK_EQ_INT(ipd_sitar_clone(sitar, &cloned), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_render_block(sitar, buf, 512u), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_render_block(cloned, out, 256u), IPD_OK);
        for (i = 0u; i < 256u; ++i) {
            ISO_CHECK(dbl_to_bits(buf[i]) == dbl_to_bits(out[i]));
        }
        ipd_sitar_destroy(&cloned);
        ipd_sitar_destroy(&sitar);

        ISO_CHECK_EQ_INT(ipd_sitar_create_bhairav_13(48000.0, sa, &sitar), IPD_OK);
        ISO_CHECK_EQ_UINT(ipd_taraf_bank_len(ipd_sitar_taraf(sitar)), 13u);
        ISO_CHECK_EQ_INT(ipd_sitar_pluck_baj(sitar, sa, 0.85, 0.14), IPD_OK);
        for (i = 0u; i < 256u; ++i) curve[i] = ((double)i / 255.0) * 700.0;
        ISO_CHECK_EQ_INT(ipd_sitar_render_block_with_meend(sitar, curve, out, 256u), IPD_OK);
        ISO_CHECK_EQ_DBL(ipd_sitar_baj_effective_freq_hz(sitar),
                         sa * t_exp2(700.0 / 1200.0), 0.5);
        ipd_sitar_destroy(&sitar);
        free(buf);
        free(curve);
        free(out);
    }

    /* Sarod, Veena, Santoor */
    {
        ipd_sarod_t *sarod = NULL;
        ipd_veena_t *veena = NULL;
        ipd_santoor_t *santoor = NULL;
        double *buf = (double *)calloc(4096u, sizeof(double));
        double *early = (double *)calloc(512u, sizeof(double));
        double f0, f1;
        size_t i;
        int active = 0;
        int k;
        ISO_CHECK(buf != NULL && early != NULL);

        ISO_CHECK_EQ_INT(ipd_sarod_create_default(48000.0, 196.0, &sarod), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sarod_pluck_baj(sarod, 196.0, 0.85, 0.0), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sarod_glide_to(sarod, 293.66, 0.05), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sarod_render_block(sarod, buf, 1024u), IPD_OK);
        for (i = 0u; i < 1024u; ++i) {
            if (t_abs(buf[i]) > 1e-3) active = 1;
        }
        ISO_CHECK(active);
        ISO_CHECK(ipd_sarod_baj_effective_freq_hz(sarod) > 210.0);
        ipd_sarod_destroy(&sarod);

        ISO_CHECK_EQ_INT(ipd_veena_create_default(48000.0, IPD_VEENA_RUDRA, 130.81, &veena), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_veena_set_gamaka(veena, 5.0, 150.0), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_veena_pluck_melody(veena, 130.81, 0.9), IPD_OK);
        f0 = ipd_veena_effective_melody_freq_hz(veena);
        ISO_CHECK_EQ_INT(ipd_veena_render_block(veena, buf, 2400u), IPD_OK);
        f1 = ipd_veena_effective_melody_freq_hz(veena);
        ISO_CHECK(f1 > f0);
        ISO_CHECK(ipd_veena_body_mode_count(veena) > 0u &&
                  ipd_veena_body_mode_count(veena) <= IPD_MAX_MODES);
        ipd_veena_destroy(&veena);

        ISO_CHECK_EQ_INT(ipd_santoor_create_standard_10(48000.0, 261.63, &santoor), IPD_OK);
        ISO_CHECK_EQ_UINT(ipd_santoor_course_count(santoor), 10u);
        ISO_CHECK_EQ_UINT(ipd_santoor_total_strings(santoor), 30u);
        ISO_CHECK_EQ_INT(ipd_santoor_strike_course(santoor, 0u, 0.9), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_santoor_render_block(santoor, early, 512u), IPD_OK);
        for (k = 0; k < 8; ++k) {
            ISO_CHECK_EQ_INT(ipd_santoor_render_block(santoor, buf, 4096u), IPD_OK);
        }
        ISO_CHECK(calc_rms(early, 512u) > 0.005);
        ISO_CHECK(calc_rms(buf, 4096u) < calc_rms(early, 512u));
        ipd_santoor_destroy(&santoor);
        free(buf);
        free(early);
    }
}

/* ================================================================== */
/* 2. Hostile Inputs, CWE Coverage & Exact-Size Boundary Tests        */
/* ================================================================== */

static void test_hostile_and_boundaries(void) {
    double bad_vals[3];
    size_t bi;
    bad_vals[0] = bits_to_dbl(UINT64_C(0x7FF8000000000000)); /* NaN */
    bad_vals[1] = bits_to_dbl(UINT64_C(0x7FF0000000000000)); /* +Inf */
    bad_vals[2] = bits_to_dbl(UINT64_C(0xFFF0000000000000)); /* -Inf */

    /* CWE-476: NULL pointers */
    {
        ipd_jawari_t *j = NULL;
        ipd_plucked_string_t *ps = NULL;
        ipd_taraf_bank_t *tb = NULL;
        ipd_modal_body_t *mb = NULL;
        ipd_tanpura_t *tp = NULL;
        ipd_sitar_t *st = NULL;
        ipd_sarod_t *sr = NULL;
        ipd_veena_t *vn = NULL;
        ipd_santoor_t *sn = NULL;
        double d = 0.0;
        float f = 0.0f;
        ISO_CHECK_EQ_INT(ipd_flush_denormal(0.0, NULL), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_narrow_f32(0.0, NULL), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_jawari_create(NULL, &j), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_jawari_create(NULL, NULL), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, NULL, 1u, &ps), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_taraf_bank_create(48000.0, NULL, 1u, &tb), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_modal_body_create(48000.0, NULL, 1u, 0.5, 0.5, &mb), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, NULL, &tp), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_sitar_create(48000.0, NULL, &st), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_sarod_create(48000.0, NULL, &sr), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_veena_create(48000.0, NULL, &vn), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_santoor_create(48000.0, NULL, &sn), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_jawari_reflect(NULL, 0.0, &d, &d), IPD_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ipd_narrow_f32(1.0, &f), IPD_OK);
        ISO_CHECK(f == 1.0f);
    }

    /* CWE-20: Non-finite inputs */
    for (bi = 0u; bi < 3u; ++bi) {
        double bad = bad_vals[bi];
        double out = 0.0;
        ipd_string_params_t sp = ipd_string_params_melody(bad);
        ipd_plucked_string_t *ps = NULL;
        ipd_jawari_config_t jc = ipd_jawari_default_config();
        ipd_jawari_t *jb = NULL;
        ipd_tanpura_config_t tc = ipd_tanpura_default_config(130.81, IPD_TANPURA_PA_SA_SA_SA);
        ipd_tanpura_t *tp = NULL;

        ISO_CHECK_EQ_INT(ipd_flush_denormal(bad, &out), IPD_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(bad, &sp, 1u, &ps), IPD_ERR_NON_FINITE_INPUT);
        sp = ipd_string_params_melody(220.0);
        sp.freq_hz = bad;
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, &sp, 1u, &ps), IPD_ERR_NON_FINITE_INPUT);

        jc.curvature = bad;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&jc, &jb), IPD_ERR_NON_FINITE_INPUT);
        jc = ipd_jawari_default_config();
        jc.grazing_threshold = bad;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&jc, &jb), IPD_ERR_NON_FINITE_INPUT);

        tc.pluck_interval_seconds = bad;
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &tc, &tp), IPD_ERR_NON_FINITE_INPUT);
    }

    /* CWE-369: Zero division & empty inputs & invalid enums */
    {
        ipd_string_params_t sp = ipd_string_params_melody(220.0);
        ipd_plucked_string_t *ps = NULL;
        ipd_jawari_config_t jc = ipd_jawari_default_config();
        ipd_jawari_t *jb = NULL;
        ipd_tanpura_config_t tc = ipd_tanpura_default_config(130.81, IPD_TANPURA_CUSTOM);
        ipd_tanpura_t *tp = NULL;
        ipd_santoor_config_t sc = ipd_santoor_default_config();
        ipd_santoor_t *sn = NULL;
        ipd_veena_t *vn = NULL;

        ISO_CHECK_EQ_INT(ipd_plucked_string_create(0.0, &sp, 1u, &ps), IPD_ERR_ZERO_DIVISION);
        sp.freq_hz = 0.0;
        ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, &sp, 1u, &ps), IPD_ERR_ZERO_DIVISION);
        jc.grazing_threshold = 0.0;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&jc, &jb), IPD_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &tc, &tp), IPD_ERR_EMPTY_INPUT);
        ISO_CHECK_EQ_INT(ipd_santoor_create(48000.0, &sc, &sn), IPD_ERR_EMPTY_INPUT);

        /* Invalid enum domains rejected */
        tc = ipd_tanpura_default_config(130.81, (ipd_tanpura_tuning_t)99);
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &tc, &tp), IPD_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ipd_veena_create_default(48000.0, (ipd_veena_variant_t)99, 130.81, &vn),
                         IPD_ERR_OUT_OF_RANGE);
    }

    /* CWE-400: Resource limits & CWE-190/191 overflow checks */
    {
        double *freqs33 = (double *)calloc(33u, sizeof(double));
        ipd_modal_spec_t *modes33 = (ipd_modal_spec_t *)calloc(33u, sizeof(ipd_modal_spec_t));
        ipd_santoor_course_t *courses11 = (ipd_santoor_course_t *)calloc(11u, sizeof(ipd_santoor_course_t));
        double *huge = (double *)calloc(IPD_MAX_BLOCK_SAMPLES + 1u, sizeof(double));
        ipd_taraf_config_t tf = ipd_taraf_default_config();
        ipd_taraf_bank_t *tb = NULL;
        ipd_tanpura_config_t tc = ipd_tanpura_default_config(130.81, IPD_TANPURA_CUSTOM);
        ipd_tanpura_t *tp = NULL;
        ipd_modal_body_t *mb = NULL;
        ipd_santoor_config_t sc = ipd_santoor_default_config();
        ipd_santoor_t *sn = NULL;
        ipd_sitar_t *st = NULL;
        ipd_sarod_t *sr = NULL;
        ipd_veena_t *vn = NULL;
        size_t i;

        ISO_CHECK(freqs33 != NULL && modes33 != NULL && courses11 != NULL && huge != NULL);
        for (i = 0u; i < 33u; ++i) {
            freqs33[i] = 220.0;
            modes33[i].freq_hz = 200.0;
            modes33[i].decay_radius = 0.98;
            modes33[i].gain = 0.3;
        }
        for (i = 0u; i < 11u; ++i) {
            courses11[i].freq_hz = 261.63;
            courses11[i].strings_in_course = 3u;
            courses11[i].detune_cents = 2.0;
        }

        tf.frequencies_hz = freqs33;
        tf.num_frequencies = IPD_MAX_TARAF_STRINGS + 1u;
        ISO_CHECK_EQ_INT(ipd_taraf_bank_create(48000.0, &tf, 1u, &tb), IPD_ERR_LIMIT_EXCEEDED);

        tc.custom_freqs_hz = freqs33;
        tc.num_custom_freqs = IPD_MAX_STRINGS + 1u;
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &tc, &tp), IPD_ERR_LIMIT_EXCEEDED);

        sc.courses = courses11;
        sc.num_courses = 11u;
        ISO_CHECK_EQ_INT(ipd_santoor_create(48000.0, &sc, &sn), IPD_ERR_LIMIT_EXCEEDED);

        ISO_CHECK_EQ_INT(ipd_modal_body_create(48000.0, modes33, IPD_MAX_MODES + 1u, 0.5, 0.5, &mb),
                         IPD_ERR_LIMIT_EXCEEDED);

        tc = ipd_tanpura_default_config(130.81, IPD_TANPURA_PA_SA_SA_SA);
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &tc, &tp), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_create_yaman_11(48000.0, 261.63, &st), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sarod_create_default(48000.0, 196.0, &sr), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_veena_create_default(48000.0, IPD_VEENA_SARASWATI, 174.61, &vn), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_santoor_create_standard_10(48000.0, 261.63, &sn), IPD_OK);

        ISO_CHECK_EQ_INT(ipd_tanpura_render_block(tp, huge, IPD_MAX_BLOCK_SAMPLES + 1u), IPD_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(ipd_sitar_render_block(st, huge, IPD_MAX_BLOCK_SAMPLES + 1u), IPD_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(ipd_sarod_render_block(sr, huge, IPD_MAX_BLOCK_SAMPLES + 1u), IPD_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(ipd_veena_render_block(vn, huge, IPD_MAX_BLOCK_SAMPLES + 1u), IPD_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(ipd_santoor_render_block(sn, huge, IPD_MAX_BLOCK_SAMPLES + 1u), IPD_ERR_LIMIT_EXCEEDED);

        ipd_tanpura_destroy(&tp);
        ipd_sitar_destroy(&st);
        ipd_sarod_destroy(&sr);
        ipd_veena_destroy(&vn);
        ipd_santoor_destroy(&sn);
        free(freqs33);
        free(modes33);
        free(courses11);
        free(huge);
    }

    /* CWE-119/125/787: Exact-size malloc(1 * ...) heap boundary & pointer overlap checks */
    {
        double *one_freq = (double *)malloc(1u * sizeof(double));
        double *one_in = (double *)malloc(1u * sizeof(double));
        double *one_out = (double *)malloc(1u * sizeof(double));
        double *one_curve = (double *)malloc(1u * sizeof(double));
        ipd_modal_spec_t *one_mode = (ipd_modal_spec_t *)malloc(1u * sizeof(ipd_modal_spec_t));
        ipd_santoor_course_t *one_course = (ipd_santoor_course_t *)malloc(1u * sizeof(ipd_santoor_course_t));
        ipd_taraf_config_t tf = ipd_taraf_default_config();
        ipd_taraf_bank_t *tb = NULL;
        ipd_modal_body_t *mb = NULL;
        ipd_santoor_config_t sc = ipd_santoor_default_config();
        ipd_santoor_t *sn = NULL;
        ipd_sitar_config_t stc = ipd_sitar_default_config();
        ipd_sitar_t *st = NULL;
        double *overlap_buf = (double *)calloc(16u, sizeof(double));

        ISO_CHECK(one_freq && one_in && one_out && one_curve && one_mode && one_course && overlap_buf);
        *one_freq = 261.63;
        *one_in = 0.25;
        *one_out = 0.0;
        *one_curve = 350.0;
        one_mode->freq_hz = 220.0;
        one_mode->decay_radius = 0.98;
        one_mode->gain = 0.4;
        one_course->freq_hz = 261.63;
        one_course->strings_in_course = 1u;
        one_course->detune_cents = 0.0;

        tf.frequencies_hz = one_freq;
        tf.num_frequencies = 1u;
        ISO_CHECK_EQ_INT(ipd_taraf_bank_create(48000.0, &tf, 1u, &tb), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_taraf_bank_render_block(tb, one_in, one_out, 1u), IPD_OK);
        /* Overlapping buffers must be rejected */
        ISO_CHECK_EQ_INT(ipd_taraf_bank_render_block(tb, overlap_buf, overlap_buf + 2, 8u), IPD_ERR_OVERLAP);
        ISO_CHECK_EQ_INT(ipd_taraf_bank_pluck_string(tb, 1u, 0.5), IPD_ERR_OUT_OF_RANGE);
        ipd_taraf_bank_destroy(&tb);

        ISO_CHECK_EQ_INT(ipd_modal_body_create(48000.0, one_mode, 1u, 0.7, 0.3, &mb), IPD_OK);
        ISO_CHECK(t_isfinite(ipd_modal_body_process_sample(mb, 0.5)));
        ipd_modal_body_destroy(&mb);

        sc.courses = one_course;
        sc.num_courses = 1u;
        ISO_CHECK_EQ_INT(ipd_santoor_create(48000.0, &sc, &sn), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_santoor_strike_course(sn, 0u, 0.8), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_santoor_strike_course(sn, 1u, 0.8), IPD_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ipd_santoor_render_block(sn, one_out, 1u), IPD_OK);
        ipd_santoor_destroy(&sn);

        stc.chikari_freqs_hz = one_freq;
        stc.num_chikari = 1u;
        stc.taraf = tf;
        ISO_CHECK_EQ_INT(ipd_sitar_create(48000.0, &stc, &st), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_pluck_chikari(st, 1u, 0.5), IPD_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(ipd_sitar_render_block_with_meend(st, one_curve, one_out, 1u), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_render_block_with_meend(st, overlap_buf + 2, overlap_buf, 8u), IPD_ERR_OVERLAP);
        ipd_sitar_destroy(&st);

        free(one_freq);
        free(one_in);
        free(one_out);
        free(one_curve);
        free(one_mode);
        free(one_course);
        free(overlap_buf);

        {
            union {
                double freqs[15];
                ipd_taraf_config_t cfg;
            } u;
            double *taraf_buf = (double *)calloc(32u, sizeof(double));
            size_t cfg_doubles = (sizeof(ipd_taraf_config_t) + sizeof(double) - 1u) / sizeof(double);
            ipd_taraf_config_t *alias_cfg = NULL;
            ISO_CHECK(taraf_buf != NULL);
            memset(&u, 0, sizeof(u));
            u.freqs[0] = 123.45;
            ISO_CHECK_EQ_INT(ipd_taraf_sitar_yaman_11_config(261.63, u.freqs, 11u, &u.cfg), IPD_ERR_OVERLAP);
            ISO_CHECK(u.freqs[0] == 123.45);
            ISO_CHECK_EQ_INT(ipd_taraf_sitar_bhairav_13_config(261.63, u.freqs, 13u, &u.cfg), IPD_ERR_OVERLAP);
            ISO_CHECK(u.freqs[0] == 123.45);
            ISO_CHECK_EQ_INT(ipd_taraf_sarod_15_config(196.0, u.freqs, 15u, &u.cfg), IPD_ERR_OVERLAP);
            ISO_CHECK(u.freqs[0] == 123.45);

            alias_cfg = (ipd_taraf_config_t *)(void *)(taraf_buf + 2u);
            ISO_CHECK_EQ_INT(ipd_taraf_sitar_yaman_11_config(261.63, taraf_buf, 11u, alias_cfg), IPD_ERR_OVERLAP);
            alias_cfg = (ipd_taraf_config_t *)(void *)taraf_buf;
            ISO_CHECK_EQ_INT(ipd_taraf_sarod_15_config(196.0, taraf_buf + 1u, 15u, alias_cfg), IPD_ERR_OVERLAP);

            ISO_CHECK_EQ_INT(ipd_taraf_sarod_15_config(196.0, taraf_buf + cfg_doubles, 15u, alias_cfg), IPD_OK);
            ISO_CHECK_EQ_UINT(alias_cfg->num_frequencies, 15u);
            free(taraf_buf);
        }

        {
            ipd_jawari_config_t jc = ipd_jawari_tanpura_config();
            ipd_jawari_t *jb = NULL;
            ipd_string_params_t sp = ipd_string_params_melody(220.0);
            ipd_plucked_string_t *ps = NULL;
            double refl = 1.25;
            double br = 2.5;
            double aud = 3.75;
            double env_before;
            double energy_before;

            ISO_CHECK_EQ_INT(ipd_jawari_create(&jc, &jb), IPD_OK);
            env_before = ipd_jawari_envelope(jb);
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(jb, 0.5, &refl, &refl), IPD_ERR_OVERLAP);
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(jb, 0.5, (double *)(void *)jb, &br), IPD_ERR_OVERLAP);
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(jb, 0.5, &refl, (double *)(void *)jb), IPD_ERR_OVERLAP);
            ISO_CHECK_EQ_INT(ipd_jawari_reflect(jb, 0.5, (double *)(void *)((char *)jb + sizeof(double)), &br),
                             IPD_ERR_OVERLAP);
            ISO_CHECK(refl == 1.25 && br == 2.5 && ipd_jawari_envelope(jb) == env_before);
            ipd_jawari_destroy(&jb);

            ISO_CHECK_EQ_INT(ipd_plucked_string_create(48000.0, &sp, 1u, &ps), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_plucked_string_pluck(ps, 0.8, 0, 0.0, 0, 0.0), IPD_OK);
            energy_before = ipd_plucked_string_energy(ps);
            ISO_CHECK_EQ_INT(ipd_plucked_string_tick_with_excitation(ps, 0.1, &br, &br), IPD_ERR_OVERLAP);
            ISO_CHECK_EQ_INT(ipd_plucked_string_tick_with_excitation(ps, 0.1, (double *)(void *)ps, &aud),
                             IPD_ERR_OVERLAP);
            ISO_CHECK_EQ_INT(ipd_plucked_string_tick_with_excitation(ps, 0.1, &br, (double *)(void *)ps),
                             IPD_ERR_OVERLAP);
            ISO_CHECK_EQ_INT(ipd_plucked_string_tick_with_excitation(
                ps, 0.1, (double *)(void *)((char *)ps + sizeof(double)), &aud), IPD_ERR_OVERLAP);
            ISO_CHECK(br == 2.5 && aud == 3.75 && ipd_plucked_string_energy(ps) == energy_before);
            ipd_plucked_string_destroy(&ps);
        }
    }

    /* CWE-681 + FTZ + CWE-20 positive subnormal rejection */
    {
        double tiny = bits_to_dbl(UINT64_C(1)); /* ~5e-324 */
        double out = 0.0;
        float f32 = 0.0f;
        double f = 261.63;
        ipd_jawari_config_t jc = ipd_jawari_default_config();
        ipd_jawari_t *jb = NULL;
        ipd_taraf_config_t tf = ipd_taraf_default_config();
        ipd_taraf_bank_t *tb = NULL;

        ISO_CHECK_EQ_INT(ipd_flush_denormal(-0.0, &out), IPD_OK);
        ISO_CHECK(dbl_to_bits(out) == dbl_to_bits(0.0));
        ISO_CHECK_EQ_INT(ipd_flush_denormal(1.0e-35, &out), IPD_OK);
        ISO_CHECK(dbl_to_bits(out) == dbl_to_bits(0.0));
        ISO_CHECK_EQ_INT(ipd_flush_denormal(-1.0e-35, &out), IPD_OK);
        ISO_CHECK(dbl_to_bits(out) == dbl_to_bits(0.0));

        ISO_CHECK_EQ_INT(ipd_validate_positive_bounded(tiny, 1.0, &out), IPD_ERR_OUT_OF_RANGE);
        jc.grazing_threshold = tiny;
        ISO_CHECK_EQ_INT(ipd_jawari_create(&jc, &jb), IPD_ERR_OUT_OF_RANGE);

        tf.frequencies_hz = &f;
        tf.num_frequencies = 1u;
        tf.bridge_admittance = -0.0;
        tf.output_gain = tiny;
        ISO_CHECK_EQ_INT(ipd_taraf_bank_create(48000.0, &tf, 1u, &tb), IPD_OK);
        ISO_CHECK(dbl_to_bits(ipd_taraf_bank_bridge_admittance(tb)) == dbl_to_bits(0.0));
        ipd_taraf_bank_destroy(&tb);

        ISO_CHECK_EQ_INT(ipd_narrow_f32(-0.0, &f32), IPD_OK);
        ISO_CHECK(f32_to_bits(f32) == f32_to_bits(0.0f));
        ISO_CHECK_EQ_INT(ipd_narrow_f32(1.0e-42, &f32), IPD_OK);
        ISO_CHECK(f32_to_bits(f32) == f32_to_bits(0.0f));
        ISO_CHECK_EQ_INT(ipd_narrow_f32((double)FLT_MAX * 2.0, &f32), IPD_ERR_OUT_OF_RANGE);
    }

    /* Transactional atomicity on Sitar and Veena errors */
    {
        ipd_sitar_t *sa = NULL;
        ipd_sitar_t *sb = NULL;
        double *poison = (double *)calloc(128u, sizeof(double));
        double *out = (double *)calloc(128u, sizeof(double));
        double *ba = (double *)calloc(512u, sizeof(double));
        double *bb = (double *)calloc(512u, sizeof(double));
        size_t i;
        double orig_freq;

        ISO_CHECK(poison && out && ba && bb);
        ISO_CHECK_EQ_INT(ipd_sitar_create_yaman_11(48000.0, 261.63, &sa), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_pluck_baj(sa, 261.63, 0.9, 0.14), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_clone(sa, &sb), IPD_OK);
        orig_freq = ipd_sitar_baj_effective_freq_hz(sa);
        ISO_CHECK_EQ_INT(ipd_sitar_pluck_baj(sa, 440.0, 0.8, 0.99), IPD_ERR_OUT_OF_RANGE);
        ISO_CHECK(ipd_sitar_baj_effective_freq_hz(sa) == orig_freq);

        for (i = 0u; i < 128u; ++i) {
            poison[i] = 150.0;
            out[i] = 5.0;
        }
        poison[99] = bad_vals[0];
        ISO_CHECK_EQ_INT(ipd_sitar_render_block_with_meend(sa, poison, out, 128u), IPD_ERR_NON_FINITE_INPUT);
        for (i = 0u; i < 128u; ++i) ISO_CHECK(out[i] == 5.0);

        ISO_CHECK_EQ_INT(ipd_sitar_render_block(sa, ba, 512u), IPD_OK);
        ISO_CHECK_EQ_INT(ipd_sitar_render_block(sb, bb, 512u), IPD_OK);
        for (i = 0u; i < 512u; ++i) ISO_CHECK(dbl_to_bits(ba[i]) == dbl_to_bits(bb[i]));

        ipd_sitar_destroy(&sa);
        ipd_sitar_destroy(&sb);
        free(poison);
        free(out);
        free(ba);
        free(bb);
    }

    /* Boundary detuned frequencies in Tanpura & Santoor */
    {
        double max_freqs[4] = {
            IPD_MAX_STRING_FREQ_HZ, IPD_MAX_STRING_FREQ_HZ,
            IPD_MAX_STRING_FREQ_HZ, IPD_MAX_STRING_FREQ_HZ
        };
        ipd_tanpura_config_t tc = ipd_tanpura_default_config(440.0, IPD_TANPURA_CUSTOM);
        ipd_tanpura_t *tp = NULL;
        ipd_santoor_course_t courses[2];
        ipd_santoor_config_t sc = ipd_santoor_default_config();
        ipd_santoor_t *sn = NULL;

        tc.custom_freqs_hz = max_freqs;
        tc.num_custom_freqs = 4u;
        ISO_CHECK_EQ_INT(ipd_tanpura_create(48000.0, &tc, &tp), IPD_OK);
        ISO_CHECK_EQ_UINT(ipd_tanpura_string_count(tp), 4u);
        ipd_tanpura_destroy(&tp);

        courses[0].freq_hz = IPD_MIN_STRING_FREQ_HZ;
        courses[0].strings_in_course = 3u;
        courses[0].detune_cents = 15.0;
        courses[1].freq_hz = IPD_MAX_STRING_FREQ_HZ;
        courses[1].strings_in_course = 3u;
        courses[1].detune_cents = 15.0;
        sc.courses = courses;
        sc.num_courses = 2u;
        ISO_CHECK_EQ_INT(ipd_santoor_create(48000.0, &sc, &sn), IPD_OK);
        ISO_CHECK_EQ_UINT(ipd_santoor_total_strings(sn), 6u);
        ipd_santoor_destroy(&sn);
    }
}

/* ================================================================== */
/* 3. SplitMix64 Property-Based Tests                                 */
/* ================================================================== */

static void test_pbt(void) {
    /* Jawari strict passivity and energy bound */
    {
        ipd_splitmix64_t rng;
        int iter;
        ipd_splitmix64_init(&rng, UINT64_C(0x14D020010001));
        for (iter = 0; iter < 100; ++iter) {
            ipd_jawari_config_t cfg = ipd_jawari_default_config();
            ipd_jawari_t *b = NULL;
            double in_energy = 0.0;
            double refl_energy = 0.0;
            int step;
            cfg.curvature = ipd_splitmix64_next_unit(&rng);
            cfg.grazing_threshold = 0.01 + ipd_splitmix64_next_unit(&rng) * 0.99;
            cfg.jiva_thread = ipd_splitmix64_next_unit(&rng);
            cfg.brightness = ipd_splitmix64_next_unit(&rng);
            cfg.formant_sweep_depth = ipd_splitmix64_next_unit(&rng);
            ISO_CHECK_EQ_INT(ipd_jawari_create(&cfg, &b), IPD_OK);
            for (step = 0; step < 256; ++step) {
                double x = (step < 64) ? (ipd_splitmix64_next_bipolar(&rng) * 0.9) : 0.0;
                double gain = ipd_jawari_effective_reflection_gain(b, x);
                double refl = 0.0;
                double out = 0.0;
                ISO_CHECK(gain >= 0.0 && gain <= 1.0);
                ISO_CHECK_EQ_INT(ipd_jawari_reflect(b, x, &refl, &out), IPD_OK);
                ISO_CHECK(t_isfinite(refl) && t_isfinite(out));
                ISO_CHECK(dbl_to_bits(refl) != dbl_to_bits(-0.0));
                ISO_CHECK(dbl_to_bits(out) != dbl_to_bits(-0.0));
                in_energy += x * x;
                refl_energy += refl * refl;
            }
            ISO_CHECK(refl_energy <= in_energy + 1e-10);
            ipd_jawari_destroy(&b);
        }
    }

    /* All 5 instruments across 7 sample rates */
    {
        static const double RATES[7] = {
            8000.0, 22050.0, 44100.0, 48000.0, 96000.0, 192000.0, 384000.0
        };
        static const ipd_tanpura_tuning_t TUNINGS[4] = {
            IPD_TANPURA_PA_SA_SA_SA,
            IPD_TANPURA_MA_SA_SA_SA,
            IPD_TANPURA_NI_SA_SA_SA,
            IPD_TANPURA_FIVE_STRING_PA_SA_SA_SA
        };
        ipd_splitmix64_t rng;
        double *b1 = (double *)calloc(IPD_MAX_BLOCK_SAMPLES, sizeof(double));
        double *b2 = (double *)calloc(IPD_MAX_BLOCK_SAMPLES, sizeof(double));
        size_t iter;
        ISO_CHECK(b1 != NULL && b2 != NULL);
        ipd_splitmix64_init(&rng, UINT64_C(0x14D020025555));

        for (iter = 0u; iter < 14u; ++iter) {
            double sr = RATES[iter % 7u];
            double sa = 110.0 + ipd_splitmix64_next_unit(&rng) * 180.0;
            uint64_t seed = ipd_splitmix64_next_u64(&rng);
            size_t block_len = 128u + (size_t)(ipd_splitmix64_next_u64(&rng) % (IPD_MAX_BLOCK_SAMPLES - 128u));
            ipd_tanpura_config_t tc = ipd_tanpura_default_config(sa, TUNINGS[iter % 4u]);
            ipd_tanpura_t *t1 = NULL;
            ipd_tanpura_t *t2 = NULL;
            ipd_sitar_t *st = NULL;
            ipd_sarod_t *sd = NULL;
            ipd_veena_t *vn = NULL;
            ipd_santoor_t *sn = NULL;
            size_t i;

            tc.seed = seed;
            ISO_CHECK_EQ_INT(ipd_tanpura_create(sr, &tc, &t1), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_tanpura_create(sr, &tc, &t2), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_tanpura_render_block(t1, b1, block_len), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_tanpura_render_block(t2, b2, block_len), IPD_OK);
            for (i = 0u; i < block_len; ++i) {
                ISO_CHECK(dbl_to_bits(b1[i]) == dbl_to_bits(b2[i]));
                check_hygienic(b1[i]);
            }
            ipd_tanpura_destroy(&t1);
            ipd_tanpura_destroy(&t2);

            ISO_CHECK_EQ_INT(ipd_sitar_create_yaman_11(sr, sa, &st), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sitar_pluck_baj(st, sa * (1.0 + ipd_splitmix64_next_unit(&rng) * 0.5),
                                                 0.4 + ipd_splitmix64_next_unit(&rng) * 0.6, 0.12), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sitar_set_meend_cents(st, ipd_splitmix64_next_unit(&rng) * 700.0), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sitar_strum_chikari(st, 0.6), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sitar_render_block(st, b1, block_len), IPD_OK);
            for (i = 0u; i < block_len; ++i) check_hygienic(b1[i]);
            ipd_sitar_destroy(&st);

            ISO_CHECK_EQ_INT(ipd_sarod_create_default(sr, sa, &sd), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sarod_pluck_baj(sd, sa * 1.25, 0.8, 0.02), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sarod_set_meend_cents(sd, ipd_splitmix64_next_bipolar(&rng) * 700.0), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_sarod_render_block(sd, b1, block_len), IPD_OK);
            for (i = 0u; i < block_len; ++i) check_hygienic(b1[i]);
            ipd_sarod_destroy(&sd);

            ISO_CHECK_EQ_INT(ipd_veena_create_default(
                sr, (iter % 2u == 0u) ? IPD_VEENA_RUDRA : IPD_VEENA_SARASWATI, sa, &vn), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_veena_set_gamaka(vn, ipd_splitmix64_next_unit(&rng) * 12.0,
                                                  ipd_splitmix64_next_unit(&rng) * 300.0), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_veena_pluck_melody(vn, sa, 0.85), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_veena_render_block(vn, b1, block_len), IPD_OK);
            for (i = 0u; i < block_len; ++i) check_hygienic(b1[i]);
            ipd_veena_destroy(&vn);

            ISO_CHECK_EQ_INT(ipd_santoor_create_standard_10(sr, sa, &sn), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_santoor_strike_course(
                sn, (size_t)(ipd_splitmix64_next_u64(&rng) % ipd_santoor_course_count(sn)), 0.85), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_santoor_render_block(sn, b1, block_len), IPD_OK);
            for (i = 0u; i < block_len; ++i) check_hygienic(b1[i]);
            ipd_santoor_destroy(&sn);
        }

        free(b1);
        free(b2);
    }

    /* Taraf selective resonance across random tonics */
    {
        ipd_splitmix64_t rng;
        int iter;
        ipd_splitmix64_init(&rng, UINT64_C(0x14D030037777));
        for (iter = 0; iter < 12; ++iter) {
            double sa = 180.0 + ipd_splitmix64_next_unit(&rng) * 140.0;
            double freqs[2];
            ipd_taraf_config_t cfg = ipd_taraf_default_config();
            ipd_taraf_bank_t *bank = NULL;
            size_t n;
            double e_sa = 0.0, e_off = 0.0;
            freqs[0] = sa;
            freqs[1] = sa * 1.41421356237309504880;
            cfg.frequencies_hz = freqs;
            cfg.num_frequencies = 2u;
            cfg.bridge_admittance = 0.08;
            cfg.decay = 0.9985;
            cfg.damping = 0.10;
            cfg.output_gain = 0.45;
            ISO_CHECK_EQ_INT(ipd_taraf_bank_create(48000.0, &cfg, ipd_splitmix64_next_u64(&rng), &bank),
                             IPD_OK);
            for (n = 0u; n < 12000u; ++n) {
                double t = (double)n / 48000.0;
                double drive = 0.20 * t_sin(2.0 * TEST_PI * sa * t);
                double out = ipd_taraf_bank_process_sample(bank, drive);
                check_hygienic(out);
            }
            ISO_CHECK_EQ_INT(ipd_taraf_bank_delay_line_energy(bank, 0u, &e_sa), IPD_OK);
            ISO_CHECK_EQ_INT(ipd_taraf_bank_delay_line_energy(bank, 1u, &e_off), IPD_OK);
            ISO_CHECK(e_sa > e_off * 8.0);
            ipd_taraf_bank_destroy(&bank);
        }
    }
}

int main(void) {
    test_jawari_invariants();
    test_waveguide_and_high_sr_pitch();
    test_instruments_and_taraf();
    test_hostile_and_boundaries();
    test_pbt();
    return ISO_TEST_RESULT();
}

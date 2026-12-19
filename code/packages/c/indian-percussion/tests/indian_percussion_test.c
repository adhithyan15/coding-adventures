/*
 * indian_percussion_test.c — unit, invariant, hostile-input (CWE-20/119/125/
 * 190/369/400/401/415/416/476/674/681/787/908/1333), exact-size malloc
 * boundary, and SplitMix64 PBT tests for c/indian-percussion (pure ISO C17).
 */
#include "indian_percussion.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Test Helpers (No <math.h>)                                         */
/* ================================================================== */

static double td_abs(double x) { return x < 0.0 ? -x : x; }

static double td_floor(double x) {
    double t;
    if (!((x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX))) {
        return x;
    }
    if (td_abs(x) >= 4503599627370496.0) {
        return x;
    }
    t = (double)(int64_t)x;
    return (x < t) ? (t - 1.0) : t;
}

static double td_ceil(double x) {
    double f = td_floor(x);
    return (x > f) ? (f + 1.0) : f;
}

static double td_cos(double x) {
    static const double TD_TWO_PI = 6.28318530717958647692528676655900577;
    static const double TD_PIO2 = 1.57079632679489661923132169163975144;
    static const double TD_INV_PIO2 = 0.63661977236758134307553505349005745;
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;

    if (td_abs(x) > 1.0e6) {
        int64_t turns = (int64_t)(x / TD_TWO_PI);
        x -= (double)turns * TD_TWO_PI;
    }
    q_raw = x * TD_INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > TD_PIO2) {
        r -= TD_PIO2;
        q += 1;
    } else if (r < -TD_PIO2) {
        r += TD_PIO2;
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
        case 0:  return c;
        case 1:  return -s;
        case 2:  return -c;
        default: return s;
    }
}

static double goertzel_power(const double *samples, size_t n, double sr, double freq_hz) {
    static const double TD_TAU = 6.28318530717958647692528676655900577;
    double omega = TD_TAU * freq_hz / sr;
    double coeff = 2.0 * td_cos(omega);
    double s_prev = 0.0;
    double s_prev2 = 0.0;
    size_t i;
    for (i = 0u; i < n; ++i) {
        double s = samples[i] + coeff * s_prev - s_prev2;
        s_prev2 = s_prev;
        s_prev = s;
    }
    return s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2;
}

static double band_energy(const double *samples, size_t n_samples, double sr,
                          double lo_hz, double hi_hz) {
    double n = (double)n_samples;
    double k_lo_f = td_ceil(lo_hz * n / sr);
    double k_hi_f = td_floor(hi_hz * n / sr);
    size_t k_start = (k_lo_f >= 1.0) ? (size_t)k_lo_f : 1u;
    size_t k_end = (k_hi_f >= (double)k_start) ? (size_t)k_hi_f : k_start;
    double total = 0.0;
    size_t k;
    for (k = k_start; k <= k_end; ++k) {
        total += goertzel_power(samples, n_samples, sr, ((double)k) * sr / n);
    }
    return total;
}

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

static int td_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static double make_nan(void) {
    uint64_t u = UINT64_C(0x7FF8000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_inf(void) {
    uint64_t u = UINT64_C(0x7FF0000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_neg_inf(void) {
    uint64_t u = UINT64_C(0xFFF0000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_neg_zero(void) {
    uint64_t u = UINT64_C(0x8000000000000000);
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double calc_energy(const double *buf, size_t n) {
    double sum = 0.0;
    size_t i;
    for (i = 0u; i < n; ++i) {
        sum += buf[i] * buf[i];
    }
    return sum;
}

static void assert_audio_hygienic(const double *buf, size_t n) {
    size_t i;
    uint64_t neg_zero_bits = dbl_to_bits(make_neg_zero());
    for (i = 0u; i < n; ++i) {
        double s = buf[i];
        ISO_CHECK(td_isfinite(s));
        ISO_CHECK(s >= -1.0 && s <= 1.0);
        ISO_CHECK(s == 0.0 || td_abs(s) >= IND_SUBNORMAL_THRESHOLD);
        ISO_CHECK(dbl_to_bits(s) != neg_zero_bits);
    }
}

static uint64_t pbt_bounded(ind_splitmix64_t *rng, uint64_t n) {
    uint64_t threshold = (UINT64_C(0) - n) % n;
    for (;;) {
        uint64_t x = ind_splitmix64_next_u64(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static double pbt_unit(ind_splitmix64_t *rng) {
    return (double)(ind_splitmix64_next_u64(rng) >> 11u) / 9007199254740992.0;
}

/* ================================================================== */
/* 1. Core Unit & Synthesis Parity Tests                              */
/* ================================================================== */

static void test_tabla_dayan_strokes(void) {
    double sr = 48000.0;
    ind_dayan_t *na_drum = NULL;
    ind_dayan_t *te_drum = NULL;
    ind_dayan_t *tun_drum = NULL;
    double *na_buf = (double *)calloc(2400u, sizeof(double));
    double *te_buf = (double *)calloc(2400u, sizeof(double));
    double *tun_buf = (double *)calloc(2400u, sizeof(double));
    double tail_te;
    double tail_tun;

    ISO_CHECK(na_buf != NULL && te_buf != NULL && tun_buf != NULL);
    ISO_CHECK_EQ_INT(ind_dayan_create(sr, NULL, &na_drum), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_create(sr, NULL, &te_drum), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_create(sr, NULL, &tun_drum), IND_OK);

    ISO_CHECK_EQ_INT(ind_dayan_trigger(na_drum, IND_DAYAN_NA, 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_trigger(te_drum, IND_DAYAN_TE, 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_trigger(tun_drum, IND_DAYAN_TUN, 0.9), IND_OK);

    ISO_CHECK_EQ_INT(ind_dayan_render_block(na_drum, na_buf, 2400u), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_render_block(te_drum, te_buf, 2400u), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_render_block(tun_drum, tun_buf, 2400u), IND_OK);

    assert_audio_hygienic(na_buf, 2400u);
    assert_audio_hygienic(te_buf, 2400u);
    assert_audio_hygienic(tun_buf, 2400u);

    tail_te = calc_energy(te_buf + 1200u, 1200u);
    tail_tun = calc_energy(tun_buf + 1200u, 1200u);
    ISO_CHECK(tail_tun > tail_te * 4.0);
    ISO_CHECK(calc_energy(na_buf, 2400u) > 1.0);
    ISO_CHECK(ind_dayan_max_pole_radius(na_drum) < 1.0);

    ind_dayan_destroy(&na_drum);
    ind_dayan_destroy(&te_drum);
    ind_dayan_destroy(&tun_drum);
    ISO_CHECK(na_drum == NULL);
    free(na_buf);
    free(te_buf);
    free(tun_buf);
}

static void test_tabla_bayan_and_compound_strokes(void) {
    double sr = 48000.0;
    ind_bayan_config_t lo_cfg = ind_bayan_default_config();
    ind_bayan_config_t hi_cfg = ind_bayan_default_config();
    ind_bayan_t *bayan_lo = NULL;
    ind_bayan_t *bayan_hi = NULL;
    ind_tabla_t *tabla = NULL;
    double *lo_buf = (double *)calloc(2048u, sizeof(double));
    double *hi_buf = (double *)calloc(2048u, sizeof(double));
    double *block = (double *)calloc(2048u, sizeof(double));
    double diff = 0.0;
    size_t i;
    ind_tabla_stroke_t strokes[6];

    lo_cfg.heel_pressure = 0.0;
    hi_cfg.heel_pressure = 0.95;

    ISO_CHECK_EQ_INT(ind_bayan_create(sr, &lo_cfg, &bayan_lo), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_create(sr, &hi_cfg, &bayan_hi), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_trigger(bayan_lo, IND_BAYAN_GE, 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_trigger(bayan_hi, IND_BAYAN_GE, 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan_lo, lo_buf, 2048u), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan_hi, hi_buf, 2048u), IND_OK);

    assert_audio_hygienic(lo_buf, 2048u);
    assert_audio_hygienic(hi_buf, 2048u);
    for (i = 0u; i < 2048u; ++i) {
        diff += td_abs(lo_buf[i] - hi_buf[i]);
    }
    ISO_CHECK(diff > 5.0);

    ISO_CHECK_EQ_INT(ind_tabla_create(sr, NULL, &tabla), IND_OK);
    strokes[0] = ind_tabla_stroke_compound(IND_TABLA_STROKE_DHA);
    strokes[1] = ind_tabla_stroke_compound(IND_TABLA_STROKE_DHIN);
    strokes[2] = ind_tabla_stroke_compound(IND_TABLA_STROKE_TIT);
    strokes[3] = ind_tabla_stroke_compound(IND_TABLA_STROKE_TIRAKIT);
    strokes[4] = ind_tabla_stroke_dayan(IND_DAYAN_TIN);
    strokes[5] = ind_tabla_stroke_bayan(IND_BAYAN_KAT);

    for (i = 0u; i < 6u; ++i) {
        ISO_CHECK_EQ_INT(ind_tabla_trigger(tabla, strokes[i], 0.85), IND_OK);
        ISO_CHECK_EQ_INT(ind_tabla_render_block(tabla, block, 2048u), IND_OK);
        ISO_CHECK(calc_energy(block, 2048u) > 0.1);
        assert_audio_hygienic(block, 2048u);
    }
    ISO_CHECK(ind_tabla_max_pole_radius(tabla) < 1.0);

    ind_bayan_destroy(&bayan_lo);
    ind_bayan_destroy(&bayan_hi);
    ind_tabla_destroy(&tabla);
    free(lo_buf);
    free(hi_buf);
    free(block);
}

static void test_barrel_pot_frame_drums(void) {
    double sr = 44100.0;
    double *buf = (double *)calloc(1024u, sizeof(double));
    ind_mridangam_t *m = NULL;
    ind_pakhawaj_t *p = NULL;
    ind_ghatam_t *g = NULL;
    ind_kanjira_t *k = NULL;
    ind_dholak_t *d = NULL;
    size_t i;

    ISO_CHECK_EQ_INT(ind_mridangam_create(sr, NULL, &m), IND_OK);
    for (i = 0u; i < 8u; ++i) {
        ISO_CHECK_EQ_INT(ind_mridangam_trigger(m, (ind_mridangam_stroke_t)i, 0.85), IND_OK);
        ISO_CHECK_EQ_INT(ind_mridangam_render_block(m, buf, 1024u), IND_OK);
        ISO_CHECK(calc_energy(buf, 1024u) > 0.05);
        assert_audio_hygienic(buf, 1024u);
    }
    ISO_CHECK(ind_mridangam_max_pole_radius(m) < 1.0);

    ISO_CHECK_EQ_INT(ind_pakhawaj_create(sr, NULL, &p), IND_OK);
    for (i = 0u; i < 10u; ++i) {
        ISO_CHECK_EQ_INT(ind_pakhawaj_trigger(p, (ind_pakhawaj_stroke_t)i, 0.85), IND_OK);
        ISO_CHECK_EQ_INT(ind_pakhawaj_render_block(p, buf, 1024u), IND_OK);
        ISO_CHECK(calc_energy(buf, 1024u) > 0.05);
        assert_audio_hygienic(buf, 1024u);
    }
    ISO_CHECK(ind_pakhawaj_max_pole_radius(p) < 1.0);

    ISO_CHECK_EQ_INT(ind_ghatam_create(sr, NULL, &g), IND_OK);
    for (i = 0u; i < 5u; ++i) {
        ISO_CHECK_EQ_INT(ind_ghatam_trigger(g, (ind_ghatam_stroke_t)i, 0.85), IND_OK);
        ISO_CHECK_EQ_INT(ind_ghatam_render_block(g, buf, 1024u), IND_OK);
        ISO_CHECK(calc_energy(buf, 1024u) > 0.05);
        assert_audio_hygienic(buf, 1024u);
    }
    ISO_CHECK(ind_ghatam_max_pole_radius(g) < 1.0);

    ISO_CHECK_EQ_INT(ind_kanjira_create(sr, NULL, &k), IND_OK);
    for (i = 0u; i < 5u; ++i) {
        ISO_CHECK_EQ_INT(ind_kanjira_trigger(k, (ind_kanjira_stroke_t)i, 0.85), IND_OK);
        ISO_CHECK_EQ_INT(ind_kanjira_render_block(k, buf, 1024u), IND_OK);
        ISO_CHECK(calc_energy(buf, 1024u) > 0.05);
        assert_audio_hygienic(buf, 1024u);
    }
    ISO_CHECK(ind_kanjira_max_pole_radius(k) < 1.0);

    ISO_CHECK_EQ_INT(ind_dholak_create(sr, NULL, &d), IND_OK);
    for (i = 0u; i < 7u; ++i) {
        ISO_CHECK_EQ_INT(ind_dholak_trigger(d, (ind_dholak_stroke_t)i, 0.85), IND_OK);
        ISO_CHECK_EQ_INT(ind_dholak_render_block(d, buf, 1024u), IND_OK);
        ISO_CHECK(calc_energy(buf, 1024u) > 0.05);
        assert_audio_hygienic(buf, 1024u);
    }
    ISO_CHECK(ind_dholak_max_pole_radius(d) < 1.0);

    ind_mridangam_destroy(&m);
    ind_pakhawaj_destroy(&p);
    ind_ghatam_destroy(&g);
    ind_kanjira_destroy(&k);
    ind_dholak_destroy(&d);
    free(buf);
}

static void test_bol_parser_and_tala_renderer(void) {
    const char *expr = "Dha Dhin Dhin Dha | Dha Tin Tin Ta | [Ti Ra Ki Ta] - Ta Ki Ta";
    ind_bol_sequence_t *seq = NULL;
    ind_bol_event_t ev;
    double sr = 48000.0;
    ind_tala_renderer_t *r1 = NULL;
    ind_tala_renderer_t *r2 = NULL;
    double *out1 = (double *)calloc(4096u, sizeof(double));
    double *out2 = (double *)calloc(4096u, sizeof(double));
    size_t i;

    ISO_CHECK_EQ_INT(ind_parse_bols_cstr(expr, &seq), IND_OK);
    ISO_CHECK_EQ_DBL(ind_bol_sequence_total_beats(seq), 13.0, 1e-12);
    ISO_CHECK_EQ_UINT(ind_bol_sequence_len(seq), 16u);

    ISO_CHECK_EQ_INT(ind_bol_sequence_get(seq, 4u, &ev), IND_OK);
    ISO_CHECK_EQ_INT(ev.vibhag_start, 1);

    ISO_CHECK_EQ_INT(ind_bol_sequence_get(seq, 8u, &ev), IND_OK);
    ISO_CHECK_EQ_DBL(ev.beat_duration, 0.25, 1e-12);

    ISO_CHECK_EQ_INT(ind_bol_sequence_get(seq, 9u, &ev), IND_OK);
    ISO_CHECK_EQ_DBL(ev.beat_offset, 8.25, 1e-12);

    ISO_CHECK_EQ_INT(ind_bol_sequence_get(seq, 12u, &ev), IND_OK);
    ISO_CHECK_EQ_INT(ev.bol, IND_BOL_REST);

    ISO_CHECK_EQ_INT(
        ind_tala_renderer_create_cstr(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta",
                                      1, IND_INST_TABLA, NULL, &r1),
        IND_OK);
    ISO_CHECK_EQ_INT(
        ind_tala_renderer_create_cstr(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta",
                                      1, IND_INST_TABLA, NULL, &r2),
        IND_OK);

    ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(r1, out1, 4096u), IND_OK);
    ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(r2, out2, 4096u), IND_OK);
    for (i = 0u; i < 4096u; ++i) {
        ISO_CHECK(dbl_to_bits(out1[i]) == dbl_to_bits(out2[i]));
    }
    ISO_CHECK(calc_energy(out1, 4096u) > 1.0);

    for (i = 0u; i < 80u; ++i) {
        ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(r1, out1, 4096u), IND_OK);
        assert_audio_hygienic(out1, 4096u);
    }

    ind_bol_sequence_destroy(&seq);
    ind_tala_renderer_destroy(&r1);
    ind_tala_renderer_destroy(&r2);
    free(out1);
    free(out2);
}

static void test_empty_bol_sequence_silence(void) {
    ind_bol_sequence_t *seq = NULL;
    ind_tala_renderer_t *renderer = NULL;
    double *buf = (double *)calloc(512u, sizeof(double));
    size_t i;

    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("   |   ", &seq), IND_OK);
    ISO_CHECK_EQ_DBL(ind_bol_sequence_total_beats(seq), 0.0, 1e-12);
    ISO_CHECK_EQ_UINT(ind_bol_sequence_len(seq), 0u);

    for (i = 0u; i < 512u; ++i) {
        buf[i] = 1.0;
    }
    ISO_CHECK_EQ_INT(
        ind_tala_renderer_create_cstr(48000.0, 100.0, "", 1, IND_INST_GHATAM, NULL, &renderer),
        IND_OK);
    ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(renderer, buf, 512u), IND_OK);
    for (i = 0u; i < 512u; ++i) {
        ISO_CHECK(dbl_to_bits(buf[i]) == 0u);
    }

    ind_bol_sequence_destroy(&seq);
    ind_tala_renderer_destroy(&renderer);
    free(buf);
}

/* ================================================================== */
/* 2. Hostile Inputs & Zero-CVE Security Tests                        */
/* ================================================================== */

static void test_hostile_non_finite_and_subnormal(void) {
    double bads[3];
    double sub = 1.0e-35;
    double out = 0.0;
    float out_f = 0.0f;
    size_t i;

    bads[0] = make_nan();
    bads[1] = make_inf();
    bads[2] = make_neg_inf();

    for (i = 0u; i < 3u; ++i) {
        double bad = bads[i];
        ind_dayan_t *d = NULL;
        ind_bayan_t *b = NULL;
        ind_mridangam_t *m = NULL;
        ind_pakhawaj_t *p = NULL;
        ind_ghatam_t *g = NULL;
        ind_kanjira_t *k = NULL;
        ind_dholak_t *dh = NULL;
        ind_dayan_config_t d_cfg = ind_dayan_default_config();
        ind_bayan_config_t b_cfg = ind_bayan_default_config();
        ind_mridangam_config_t m_cfg = ind_mridangam_default_config();
        ind_pakhawaj_config_t p_cfg = ind_pakhawaj_default_config();
        ind_ghatam_config_t g_cfg = ind_ghatam_default_config();
        ind_kanjira_config_t k_cfg = ind_kanjira_default_config();
        ind_dholak_config_t dh_cfg = ind_dholak_default_config();

        ISO_CHECK_EQ_INT(ind_flush_denormal(bad, &out), IND_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(ind_safe_soft_clip(bad, &out), IND_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(ind_narrow_f32(bad, &out_f), IND_ERR_NON_FINITE_INPUT);

        ISO_CHECK_EQ_INT(ind_dayan_create(bad, NULL, &d), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(d == NULL);

        d_cfg.fundamental_hz = bad;
        ISO_CHECK_EQ_INT(ind_dayan_create(48000.0, &d_cfg, &d), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(d == NULL);

        b_cfg.heel_pressure = bad;
        ISO_CHECK_EQ_INT(ind_bayan_create(48000.0, &b_cfg, &b), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(b == NULL);

        m_cfg.gumki_pressure = bad;
        ISO_CHECK_EQ_INT(ind_mridangam_create(48000.0, &m_cfg, &m), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(m == NULL);

        p_cfg.cavity_coupling = bad;
        ISO_CHECK_EQ_INT(ind_pakhawaj_create(48000.0, &p_cfg, &p), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(p == NULL);

        g_cfg.shell_hz = bad;
        ISO_CHECK_EQ_INT(ind_ghatam_create(48000.0, &g_cfg, &g), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(g == NULL);

        k_cfg.jingle_mix = bad;
        ISO_CHECK_EQ_INT(ind_kanjira_create(48000.0, &k_cfg, &k), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(k == NULL);

        dh_cfg.bass_bend = bad;
        ISO_CHECK_EQ_INT(ind_dholak_create(48000.0, &dh_cfg, &dh), IND_ERR_NON_FINITE_INPUT);
        ISO_CHECK(dh == NULL);
    }

    /* Positive validators reject subnormals < IND_SUBNORMAL_THRESHOLD */
    {
        ind_dayan_t *d = NULL;
        ind_dayan_config_t d_cfg = ind_dayan_default_config();
        ind_modal_resonator_t *res = NULL;
        ind_tala_renderer_t *tr = NULL;

        ISO_CHECK_EQ_INT(ind_dayan_create(sub, NULL, &d), IND_ERR_SUBNORMAL_INPUT);
        d_cfg.fundamental_hz = sub;
        ISO_CHECK_EQ_INT(ind_dayan_create(48000.0, &d_cfg, &d), IND_ERR_SUBNORMAL_INPUT);
        ISO_CHECK_EQ_INT(ind_modal_resonator_create(48000.0, 220.0, sub, 1.0, &res),
                         IND_ERR_SUBNORMAL_INPUT);
        ISO_CHECK(res == NULL);
        ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(48000.0, sub, "Dha", 0,
                                                       IND_INST_TABLA, NULL, &tr),
                         IND_ERR_SUBNORMAL_INPUT);
        ISO_CHECK(tr == NULL);
    }

    /* CWE-681 narrowing bounds & FTZ */
    ISO_CHECK_EQ_INT(ind_narrow_f32((double)FLT_MAX * 2.0, &out_f), IND_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind_narrow_f32(-0.0, &out_f), IND_OK);
    ISO_CHECK_EQ_UINT(f32_to_bits(out_f), 0u);
    ISO_CHECK_EQ_INT(ind_narrow_f32(1.0e-35, &out_f), IND_OK);
    ISO_CHECK_EQ_UINT(f32_to_bits(out_f), 0u);
}

static void test_hostile_canonicalize_neg_zero_and_padding(void) {
    double neg_zero = make_neg_zero();
    double tiny_neg = -1.0e-35;
    double tiny_pos = 1.0e-35;
    double out = 0.0;
    ind_dayan_config_t d_in;
    ind_dayan_config_t d_out;
    ind_bayan_config_t b_in;
    ind_bayan_config_t b_out;
    ind_mode_spec_t m_in;
    ind_mode_spec_t m_out;
    ind_dayan_t *d1 = NULL;
    ind_dayan_t *d2 = NULL;

    /* Fill structs with 0xAA garbage padding before assigning fields (CWE-908) */
    memset(&d_in, 0xAA, sizeof(d_in));
    d_in.fundamental_hz = 293.66;
    d_in.syahi_harmonics = neg_zero;
    d_in.damping = tiny_pos;
    d_in.seed = 1u;
    ISO_CHECK_EQ_INT(ind_dayan_validate_config(48000.0, &d_in, &d_out), IND_OK);
    ISO_CHECK(dbl_to_bits(d_out.syahi_harmonics) == 0u);
    ISO_CHECK(dbl_to_bits(d_out.damping) == 0u);

    /* Ensure two Dayan instances with dirty padding in input configs compare equal */
    memset(&d_in, 0x55, sizeof(d_in));
    d_in.fundamental_hz = 293.66;
    d_in.syahi_harmonics = 0.0;
    d_in.damping = 0.0;
    d_in.seed = 1u;
    ISO_CHECK_EQ_INT(ind_dayan_create(48000.0, &d_out, &d1), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_create(48000.0, &d_in, &d2), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_equals(d1, d2), 1);
    ind_dayan_destroy(&d1);
    ind_dayan_destroy(&d2);

    b_in = ind_bayan_default_config();
    b_in.cavity_coupling = neg_zero;
    b_in.heel_pressure = tiny_pos;
    b_in.damping = neg_zero;
    ISO_CHECK_EQ_INT(ind_bayan_validate_config(48000.0, &b_in, &b_out), IND_OK);
    ISO_CHECK(dbl_to_bits(b_out.cavity_coupling) == 0u);
    ISO_CHECK(dbl_to_bits(b_out.heel_pressure) == 0u);
    ISO_CHECK(dbl_to_bits(b_out.damping) == 0u);

    m_in.ratio = 1.0;
    m_in.gain = neg_zero;
    m_in.decay_seconds = 0.25;
    ISO_CHECK_EQ_INT(ind_mode_spec_validate(&m_in, &m_out), IND_OK);
    ISO_CHECK(dbl_to_bits(m_out.gain) == 0u);

    ISO_CHECK_EQ_INT(ind_flush_denormal(neg_zero, &out), IND_OK);
    ISO_CHECK(dbl_to_bits(out) == 0u);
    ISO_CHECK_EQ_INT(ind_flush_denormal(tiny_neg, &out), IND_OK);
    ISO_CHECK(dbl_to_bits(out) == 0u);
    ISO_CHECK_EQ_INT(ind_flush_denormal(tiny_pos, &out), IND_OK);
    ISO_CHECK(dbl_to_bits(out) == 0u);
}

static void test_hostile_cwe_369_and_poles_and_caps(void) {
    ind_dayan_t *d = NULL;
    ind_tala_renderer_t *tr = NULL;
    ind_modal_resonator_t *res = NULL;
    ind_helmholtz_cavity_t *cav = NULL;
    ind_modal_bank_t *bank = NULL;
    double out = 0.0;
    double bad_poles[6];
    double bad_ks[5];
    size_t i;

    ISO_CHECK_EQ_INT(ind_dayan_create(0.0, NULL, &d), IND_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(ind_dayan_create(IND_MIN_SAMPLE_RATE_HZ - 1.0, NULL, &d),
                     IND_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(48000.0, 0.0, "Dha", 0,
                                                   IND_INST_TABLA, NULL, &tr),
                     IND_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(48000.0, IND_MIN_TEMPO_BPM - 0.5, "Dha", 0,
                                                   IND_INST_TABLA, NULL, &tr),
                     IND_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(48000.0, IND_MAX_TEMPO_BPM + 0.5, "Dha", 0,
                                                   IND_INST_TABLA, NULL, &tr),
                     IND_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(ind_modal_resonator_create(48000.0, 220.0, 0.0, 1.0, &res),
                     IND_ERR_ZERO_DIVISION);

    bad_poles[0] = 1.0; bad_poles[1] = -1.0; bad_poles[2] = 0.99995;
    bad_poles[3] = -0.99995; bad_poles[4] = 2.0; bad_poles[5] = make_nan();
    for (i = 0u; i < 6u; ++i) {
        ISO_CHECK(ind_validate_pole_radius(bad_poles[i], &out) != IND_OK);
    }

    bad_ks[0] = 0.99; bad_ks[1] = -0.99; bad_ks[2] = 1.0; bad_ks[3] = -1.0; bad_ks[4] = make_inf();
    for (i = 0u; i < 5u; ++i) {
        ISO_CHECK(ind_validate_coupling(bad_ks[i], &out) != IND_OK);
    }
    ISO_CHECK(ind_helmholtz_cavity_create(48000.0, 120.0, 0.3, 0.99, 0.5, &cav) != IND_OK);
    ISO_CHECK(cav == NULL);

    ISO_CHECK_EQ_INT(ind_clamp_derived_freq_hz(5.0, 48000.0, &out), IND_OK);
    ISO_CHECK_EQ_DBL(out, IND_MIN_FREQ_HZ, 1e-12);
    ISO_CHECK_EQ_INT(ind_clamp_derived_freq_hz(9000.0, 8000.0, &out), IND_OK);
    ISO_CHECK_EQ_DBL(out, 3600.0, 1e-12);
    ISO_CHECK_EQ_INT(ind_clamp_derived_freq_hz(25000.0, 192000.0, &out), IND_OK);
    ISO_CHECK_EQ_DBL(out, 20000.0, 1e-12);

    {
        ind_mode_spec_t spec;
        double f = 0.0;
        double p = 0.0;
        spec.ratio = 50.0;
        spec.gain = 1.0;
        spec.decay_seconds = 10.0;
        ISO_CHECK_EQ_INT(ind_modal_bank_create(8000.0, 1000.0, &spec, 1u, &bank), IND_OK);
        ISO_CHECK_EQ_INT(ind_modal_bank_mode_freq_hz(bank, 0u, &f), IND_OK);
        ISO_CHECK_EQ_DBL(f, 3600.0, 1e-12);
        ISO_CHECK_EQ_INT(ind_modal_bank_mode_pole_radius(bank, 0u, &p), IND_OK);
        ISO_CHECK(p < 1.0);
        ind_modal_bank_destroy(&bank);
    }
}

static void test_hostile_caps_and_bol_syntax(void) {
    ind_tabla_t *tabla = NULL;
    ind_tala_renderer_t *renderer = NULL;
    double *big_block = (double *)calloc(IND_MAX_BLOCK_SAMPLES + 1u, sizeof(double));
    ind_mode_spec_t *too_many_modes = (ind_mode_spec_t *)calloc(IND_MAX_MODES + 1u, sizeof(ind_mode_spec_t));
    ind_modal_bank_t *bank = NULL;
    ind_bol_sequence_t *seq = NULL;
    size_t i;

    ISO_CHECK_EQ_INT(ind_tabla_create(48000.0, NULL, &tabla), IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_render_block(tabla, big_block, IND_MAX_BLOCK_SAMPLES + 1u),
                     IND_ERR_LIMIT_EXCEEDED);

    ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(48000.0, 120.0, "Dha Dhin", 1,
                                                   IND_INST_TABLA, NULL, &renderer),
                     IND_OK);
    ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(renderer, big_block, IND_MAX_BLOCK_SAMPLES + 1u),
                     IND_ERR_LIMIT_EXCEEDED);

    for (i = 0u; i < IND_MAX_MODES + 1u; ++i) {
        too_many_modes[i].ratio = 1.0;
        too_many_modes[i].gain = 0.5;
        too_many_modes[i].decay_seconds = 0.2;
    }
    ISO_CHECK_EQ_INT(ind_modal_bank_create(48000.0, 200.0, too_many_modes, IND_MAX_MODES + 1u, &bank),
                     IND_ERR_LIMIT_EXCEEDED);
    ISO_CHECK(bank == NULL);

    /* Exact-size MAX_BOL_BYTES and MAX_BOL_BYTES + 1 */
    {
        char *ok_buf = (char *)malloc(IND_MAX_BOL_BYTES);
        char *over_buf = (char *)malloc(IND_MAX_BOL_BYTES + 1u);
        for (i = 0u; i < IND_MAX_BOL_BYTES; ++i) {
            ok_buf[i] = (i % 4u == 0u) ? 'T' : ((i % 4u == 1u) ? 'a' : ' ');
        }
        /* Wait: 16384 / 4 = 4096 tokens > 2048! Test MAX_BOL_BYTES with spaces + 1 token */
        memset(ok_buf, ' ', IND_MAX_BOL_BYTES);
        ok_buf[0] = 'D'; ok_buf[1] = 'h'; ok_buf[2] = 'a';
        ISO_CHECK_EQ_INT(ind_parse_bols(ok_buf, IND_MAX_BOL_BYTES, &seq), IND_OK);
        ISO_CHECK_EQ_UINT(ind_bol_sequence_len(seq), 1u);
        ind_bol_sequence_destroy(&seq);

        memset(over_buf, ' ', IND_MAX_BOL_BYTES + 1u);
        ISO_CHECK_EQ_INT(ind_parse_bols(over_buf, IND_MAX_BOL_BYTES + 1u, &seq),
                         IND_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(seq == NULL);
        free(ok_buf);
        free(over_buf);
    }

    /* > MAX_BOL_TOKENS within byte cap */
    {
        size_t len = (IND_MAX_BOL_TOKENS + 1u) * 2u;
        char *tok_buf = (char *)malloc(len);
        for (i = 0u; i < IND_MAX_BOL_TOKENS + 1u; ++i) {
            tok_buf[i * 2u] = '-';
            tok_buf[i * 2u + 1u] = ' ';
        }
        ISO_CHECK_EQ_INT(ind_parse_bols(tok_buf, len, &seq), IND_ERR_LIMIT_EXCEEDED);
        free(tok_buf);
    }

    /* > MAX_SUBDIV */
    {
        char sub_buf[128];
        size_t pos = 0u;
        sub_buf[pos++] = '[';
        for (i = 0u; i < IND_MAX_SUBDIV + 1u; ++i) {
            sub_buf[pos++] = 'T';
            sub_buf[pos++] = 'a';
            sub_buf[pos++] = ' ';
        }
        sub_buf[pos++] = ']';
        ISO_CHECK_EQ_INT(ind_parse_bols(sub_buf, pos, &seq), IND_ERR_LIMIT_EXCEEDED);
    }

    /* Depth 4 allowed, Depth 5 rejected */
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("[[[[Dha]]]]", &seq), IND_OK);
    ind_bol_sequence_destroy(&seq);
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("[[[[[Dha]]]]]", &seq), IND_ERR_LIMIT_EXCEEDED);

    /* Malformed syntax */
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("[Dha Dhin", &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("Dha ]", &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("[]", &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("Dha | []", &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("Dha UnknownSyllable", &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols_cstr("Dha \x07", &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols("Dha\0Dhin", 8u, &seq), IND_ERR_SYNTAX_ERROR);
    ISO_CHECK_EQ_INT(ind_parse_bols("Dha \xE0\xA4\xA7", 7u, &seq), IND_ERR_SYNTAX_ERROR);

    ind_tabla_destroy(&tabla);
    ind_tala_renderer_destroy(&renderer);
    free(big_block);
    free(too_many_modes);
}

static void test_hostile_transactional_atomicity_and_null_guards(void) {
    double sr = 48000.0;
    double nan_v = make_nan();
    double inf_v = make_inf();
    double ninf_v = make_neg_inf();

    /* Tabla atomicity */
    {
        ind_tabla_t *t = NULL;
        ind_tabla_t *snap = NULL;
        ISO_CHECK_EQ_INT(ind_tabla_create(sr, NULL, &t), IND_OK);
        ISO_CHECK_EQ_INT(ind_tabla_trigger(t, ind_tabla_stroke_compound(IND_TABLA_STROKE_DHA), 0.8), IND_OK);
        ISO_CHECK_EQ_INT(ind_tabla_clone(t, &snap), IND_OK);
        ISO_CHECK(ind_tabla_trigger(t, ind_tabla_stroke_compound(IND_TABLA_STROKE_DHIN), nan_v) != IND_OK);
        ISO_CHECK(ind_tabla_trigger(t, ind_tabla_stroke_compound(IND_TABLA_STROKE_DHIN), 1.5) != IND_OK);
        ISO_CHECK(ind_tabla_set_heel_pressure(t, -0.1) != IND_OK);
        ISO_CHECK(ind_tabla_trigger(t, ind_tabla_stroke_compound((ind_tabla_stroke_kind_t)99), 0.5) != IND_OK);
        ISO_CHECK_EQ_INT(ind_tabla_equals(t, snap), 1);
        ind_tabla_destroy(&t);
        ind_tabla_destroy(&snap);
    }

    /* Mridangam, Pakhawaj, Ghatam, Kanjira, Dholak atomicity */
    {
        ind_mridangam_t *m = NULL;
        ind_mridangam_t *ms = NULL;
        ind_pakhawaj_t *p = NULL;
        ind_pakhawaj_t *ps = NULL;
        ind_ghatam_t *g = NULL;
        ind_ghatam_t *gs = NULL;
        ind_kanjira_t *k = NULL;
        ind_kanjira_t *ks = NULL;
        ind_dholak_t *dh = NULL;
        ind_dholak_t *dhs = NULL;

        ISO_CHECK_EQ_INT(ind_mridangam_create(sr, NULL, &m), IND_OK);
        ISO_CHECK_EQ_INT(ind_mridangam_trigger(m, IND_MRIDANGAM_THOM, 0.8), IND_OK);
        ISO_CHECK_EQ_INT(ind_mridangam_clone(m, &ms), IND_OK);
        ISO_CHECK(ind_mridangam_set_gumki_pressure(m, 1.2) != IND_OK);
        ISO_CHECK(ind_mridangam_trigger(m, IND_MRIDANGAM_CHAPU, nan_v) != IND_OK);
        ISO_CHECK_EQ_INT(ind_mridangam_equals(m, ms), 1);

        ISO_CHECK_EQ_INT(ind_pakhawaj_create(sr, NULL, &p), IND_OK);
        ISO_CHECK_EQ_INT(ind_pakhawaj_trigger(p, IND_PAKHAWAJ_DHA, 0.8), IND_OK);
        ISO_CHECK_EQ_INT(ind_pakhawaj_clone(p, &ps), IND_OK);
        ISO_CHECK(ind_pakhawaj_set_gumki_pressure(p, -0.01) != IND_OK);
        ISO_CHECK(ind_pakhawaj_trigger(p, IND_PAKHAWAJ_KAT, ninf_v) != IND_OK);
        ISO_CHECK_EQ_INT(ind_pakhawaj_equals(p, ps), 1);

        ISO_CHECK_EQ_INT(ind_ghatam_create(sr, NULL, &g), IND_OK);
        ISO_CHECK_EQ_INT(ind_ghatam_trigger(g, IND_GHATAM_GUMKI, 0.8), IND_OK);
        ISO_CHECK_EQ_INT(ind_ghatam_clone(g, &gs), IND_OK);
        ISO_CHECK(ind_ghatam_set_gumki_pressure(g, nan_v) != IND_OK);
        ISO_CHECK(ind_ghatam_trigger(g, IND_GHATAM_KI, 1.1) != IND_OK);
        ISO_CHECK_EQ_INT(ind_ghatam_equals(g, gs), 1);

        ISO_CHECK_EQ_INT(ind_kanjira_create(sr, NULL, &k), IND_OK);
        ISO_CHECK_EQ_INT(ind_kanjira_trigger(k, IND_KANJIRA_THA, 0.8), IND_OK);
        ISO_CHECK_EQ_INT(ind_kanjira_clone(k, &ks), IND_OK);
        ISO_CHECK(ind_kanjira_set_pitch_bend(k, 2.0) != IND_OK);
        ISO_CHECK(ind_kanjira_trigger(k, IND_KANJIRA_NAM, -1.0) != IND_OK);
        ISO_CHECK_EQ_INT(ind_kanjira_equals(k, ks), 1);

        ISO_CHECK_EQ_INT(ind_dholak_create(sr, NULL, &dh), IND_OK);
        ISO_CHECK_EQ_INT(ind_dholak_trigger(dh, IND_DHOLAK_DHA, 0.8), IND_OK);
        ISO_CHECK_EQ_INT(ind_dholak_clone(dh, &dhs), IND_OK);
        ISO_CHECK(ind_dholak_set_bass_bend(dh, -0.5) != IND_OK);
        ISO_CHECK(ind_dholak_trigger(dh, IND_DHOLAK_GE, inf_v) != IND_OK);
        ISO_CHECK_EQ_INT(ind_dholak_equals(dh, dhs), 1);

        ind_mridangam_destroy(&m); ind_mridangam_destroy(&ms);
        ind_pakhawaj_destroy(&p);  ind_pakhawaj_destroy(&ps);
        ind_ghatam_destroy(&g);    ind_ghatam_destroy(&gs);
        ind_kanjira_destroy(&k);   ind_kanjira_destroy(&ks);
        ind_dholak_destroy(&dh);   ind_dholak_destroy(&dhs);
    }

    /* TalaRenderer atomicity + NULL guards + idempotent destroy */
    {
        ind_tala_renderer_t *tala = NULL;
        ind_tala_renderer_t *t_snap = NULL;
        double buf[256];
        double *big = (double *)calloc(IND_MAX_BLOCK_SAMPLES + 1u, sizeof(double));
        ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(sr, 120.0, "Dha Dhin Dhin Dha", 1,
                                                       IND_INST_TABLA, NULL, &tala),
                         IND_OK);
        ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(tala, buf, 256u), IND_OK);
        ISO_CHECK_EQ_INT(ind_tala_renderer_clone(tala, &t_snap), IND_OK);
        ISO_CHECK(ind_tala_renderer_load_bols_cstr(tala, "Dha [Unclosed") != IND_OK);
        ISO_CHECK(ind_tala_renderer_set_tempo_bpm(tala, 900.0) != IND_OK);
        ISO_CHECK(ind_tala_renderer_render_block(tala, big, IND_MAX_BLOCK_SAMPLES + 1u) != IND_OK);
        ISO_CHECK_EQ_INT(ind_tala_renderer_equals(tala, t_snap), 1);

        ISO_CHECK_EQ_INT(ind_tala_renderer_process_sample(NULL, buf), IND_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ind_tala_renderer_process_sample(tala, NULL), IND_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(tala, NULL, 4u), IND_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(tala, NULL, 0u), IND_OK);

        ind_tala_renderer_destroy(&tala);
        ind_tala_renderer_destroy(&tala);
        ind_tala_renderer_destroy(NULL);
        ind_tala_renderer_destroy(&t_snap);
        free(big);
    }

    /* Regression: rest-only & mixed-rest TalaRenderer clone/load_bols/set_tempo_bpm/destroy
     * (CWE-787/122) + ind_bol_parse_token token_len > IND_MAX_BOL_BYTES pre-scan bound */
    {
        const char *patterns[2] = {"- - -", "Dha - - -"};
        size_t p;
        char *tiny = (char *)malloc(1u);
        ind_bol_t parsed_bol = IND_BOL_REST;

        tiny[0] = 'D';
        ISO_CHECK_EQ_INT(ind_bol_parse_token(tiny, IND_MAX_BOL_BYTES + 1u, &parsed_bol),
                         IND_ERR_LIMIT_EXCEEDED);
        free(tiny);

        for (p = 0u; p < 2u; ++p) {
            ind_tala_renderer_t *orig = NULL;
            ind_tala_renderer_t *clone_a = NULL;
            ind_tala_renderer_t *clone_b = NULL;
            ind_tala_renderer_t *clone_c = NULL;
            double out[128];

            ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(sr, 120.0, patterns[p], 1,
                                                           IND_INST_TABLA, NULL, &orig),
                             IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(orig, out, 128u), IND_OK);
            assert_audio_hygienic(out, 128u);

            ISO_CHECK_EQ_INT(ind_tala_renderer_clone(orig, &clone_a), IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_equals(orig, clone_a), 1);
            ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(clone_a, out, 128u), IND_OK);
            assert_audio_hygienic(out, 128u);

            ISO_CHECK_EQ_INT(ind_tala_renderer_clone(orig, &clone_b), IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_set_tempo_bpm(clone_b, 90.0), IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(clone_b, out, 128u), IND_OK);
            assert_audio_hygienic(out, 128u);

            ISO_CHECK_EQ_INT(ind_tala_renderer_clone(orig, &clone_c), IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_load_bols_cstr(clone_c, ". - Dhin ."), IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_set_tempo_bpm(clone_c, 150.0), IND_OK);
            ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(clone_c, out, 128u), IND_OK);
            assert_audio_hygienic(out, 128u);

            ind_tala_renderer_destroy(&clone_c);
            ind_tala_renderer_destroy(&clone_b);
            ind_tala_renderer_destroy(&clone_a);
            ind_tala_renderer_destroy(&orig);
        }
    }
}

static void test_hostile_late_subdivision_and_live_bend(void) {
    const char *deep_late =
        "[- - - - - - - - - - - - - - - "
        "[- - - - - - - - - - - - - - - "
        "[- - - - - - - - - - - - - - - Dha]]]";
    ind_tala_renderer_t *renderer = NULL;
    double *cycle = (double *)calloc(1200u, sizeof(double));
    double peak = 0.0;
    size_t i;

    ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(8000.0, 400.0, deep_late, 0,
                                                   IND_INST_TABLA, NULL, &renderer),
                     IND_OK);
    ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(renderer, cycle, 1200u), IND_OK);
    for (i = 0u; i < 1200u; ++i) {
        double a = td_abs(cycle[i]);
        if (a > peak) { peak = a; }
    }
    ISO_CHECK(peak > 0.002);
    ind_tala_renderer_destroy(&renderer);
    free(cycle);

    /* Live heel pressure modulation without retriggering */
    {
        ind_bayan_t *bayan_a = NULL;
        ind_bayan_t *bayan_b = NULL;
        double warm[256];
        double out_a[512];
        double out_b[512];
        double diff = 0.0;

        ISO_CHECK_EQ_INT(ind_bayan_create(48000.0, NULL, &bayan_a), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_create(48000.0, NULL, &bayan_b), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_trigger(bayan_a, IND_BAYAN_GE, 0.9), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_trigger(bayan_b, IND_BAYAN_GE, 0.9), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan_a, warm, 256u), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan_b, warm, 256u), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_set_heel_pressure(bayan_b, 0.95), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan_a, out_a, 512u), IND_OK);
        ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan_b, out_b, 512u), IND_OK);
        for (i = 0u; i < 512u; ++i) {
            diff += td_abs(out_a[i] - out_b[i]);
        }
        ISO_CHECK(diff > 0.5);
        ind_bayan_destroy(&bayan_a);
        ind_bayan_destroy(&bayan_b);
    }
}

static void test_exact_heap_boundaries_and_error_cleanup(void) {
    /* Exact 1-element heap allocations (ASan catches any 1-byte OOB) */
    double *one_sample = (double *)malloc(1u * sizeof(double));
    ind_mode_spec_t *one_spec = (ind_mode_spec_t *)malloc(1u * sizeof(ind_mode_spec_t));
    double *one_weight = (double *)malloc(1u * sizeof(double));
    ind_modal_bank_t *bank = NULL;
    ind_tabla_t *tabla = NULL;
    ind_mridangam_t *mrid = NULL;
    ind_pakhawaj_t *pakh = NULL;
    ind_ghatam_t *ghat = NULL;
    ind_kanjira_t *kanj = NULL;
    ind_dholak_t *dhol = NULL;
    ind_tala_renderer_t *tala = NULL;

    one_spec[0] = ind_mode_spec_default();
    one_weight[0] = 0.75;
    ISO_CHECK_EQ_INT(ind_modal_bank_create(48000.0, 220.0, one_spec, 1u, &bank), IND_OK);
    ISO_CHECK_EQ_INT(ind_modal_bank_configure_stroke(bank, one_weight, 1u, 1.0), IND_OK);
    ISO_CHECK_EQ_INT(ind_modal_bank_process_sample(bank, 0.5, one_sample), IND_OK);
    ISO_CHECK(td_isfinite(one_sample[0]));
    ind_modal_bank_destroy(&bank);

    ISO_CHECK_EQ_INT(ind_tabla_create(48000.0, NULL, &tabla), IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_trigger(tabla, ind_tabla_stroke_compound(IND_TABLA_STROKE_DHA), 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_render_block(tabla, one_sample, 1u), IND_OK);
    assert_audio_hygienic(one_sample, 1u);

    ISO_CHECK_EQ_INT(ind_mridangam_create(48000.0, NULL, &mrid), IND_OK);
    ISO_CHECK_EQ_INT(ind_mridangam_render_block(mrid, one_sample, 1u), IND_OK);

    ISO_CHECK_EQ_INT(ind_pakhawaj_create(48000.0, NULL, &pakh), IND_OK);
    ISO_CHECK_EQ_INT(ind_pakhawaj_render_block(pakh, one_sample, 1u), IND_OK);

    ISO_CHECK_EQ_INT(ind_ghatam_create(48000.0, NULL, &ghat), IND_OK);
    ISO_CHECK_EQ_INT(ind_ghatam_render_block(ghat, one_sample, 1u), IND_OK);

    ISO_CHECK_EQ_INT(ind_kanjira_create(48000.0, NULL, &kanj), IND_OK);
    ISO_CHECK_EQ_INT(ind_kanjira_render_block(kanj, one_sample, 1u), IND_OK);

    ISO_CHECK_EQ_INT(ind_dholak_create(48000.0, NULL, &dhol), IND_OK);
    ISO_CHECK_EQ_INT(ind_dholak_render_block(dhol, one_sample, 1u), IND_OK);

    ISO_CHECK_EQ_INT(ind_tala_renderer_create_cstr(48000.0, 120.0, "Dha", 1,
                                                   IND_INST_TABLA, NULL, &tala),
                     IND_OK);
    ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(tala, one_sample, 1u), IND_OK);

    /* Partial-alloc failure cleanup paths (CWE-401) */
    {
        ind_mode_spec_t bad_specs[2];
        ind_tabla_config_t bad_tcfg = ind_tabla_default_config();
        ind_tala_renderer_t *bad_tr = NULL;
        bad_specs[0] = ind_mode_spec_default();
        bad_specs[1] = ind_mode_spec_default();
        bad_specs[1].ratio = make_nan();
        ISO_CHECK(ind_modal_bank_create(48000.0, 220.0, bad_specs, 2u, &bank) != IND_OK);
        ISO_CHECK(bank == NULL);

        bad_tcfg.bayan.cavity_coupling = 0.999;
        ISO_CHECK(ind_tabla_create(48000.0, &bad_tcfg, &tabla) != IND_OK);

        ISO_CHECK(ind_tala_renderer_create_cstr(48000.0, 120.0, "Dha [Bad", 1,
                                                IND_INST_KANJIRA, NULL, &bad_tr) != IND_OK);
        ISO_CHECK(bad_tr == NULL);
    }

    ind_tabla_destroy(&tabla);
    ind_mridangam_destroy(&mrid);
    ind_pakhawaj_destroy(&pakh);
    ind_ghatam_destroy(&ghat);
    ind_kanjira_destroy(&kanj);
    ind_dholak_destroy(&dhol);
    ind_tala_renderer_destroy(&tala);
    free(one_sample);
    free(one_spec);
    free(one_weight);
}

/* ================================================================== */
/* 3. SplitMix64 Property-Based Tests                                 */
/* ================================================================== */

static void test_pbt_all_instruments(void) {
    ind_splitmix64_t rng;
    ind_tabla_stroke_t t_strokes[4];
    double *b1 = (double *)calloc(512u, sizeof(double));
    double *b2 = (double *)calloc(512u, sizeof(double));
    int iter;

    ind_splitmix64_init(&rng, UINT64_C(0x1D04BEEFCAFE0001));
    t_strokes[0] = ind_tabla_stroke_compound(IND_TABLA_STROKE_DHA);
    t_strokes[1] = ind_tabla_stroke_compound(IND_TABLA_STROKE_DHIN);
    t_strokes[2] = ind_tabla_stroke_compound(IND_TABLA_STROKE_TIT);
    t_strokes[3] = ind_tabla_stroke_compound(IND_TABLA_STROKE_TIRAKIT);

    for (iter = 0; iter < 40; ++iter) {
        double sr = 8000.0 + pbt_unit(&rng) * 184000.0;
        double max_f = (sr * 0.30 < 1200.0) ? (sr * 0.30) : 1200.0;
        double span = (max_f - 120.0 > 40.0) ? (max_f - 120.0) : 40.0;
        double f_treble = 120.0 + pbt_unit(&rng) * span;
        double f_bass = 45.0 + pbt_unit(&rng) * 100.0;
        uint64_t seed = ind_splitmix64_next_u64(&rng);
        double vel = 0.1 + pbt_unit(&rng) * 0.9;
        size_t i;

        /* Tabla determinism + bounds */
        {
            ind_tabla_config_t cfg = ind_tabla_default_config();
            ind_tabla_t *t1 = NULL;
            ind_tabla_t *t2 = NULL;
            ind_tabla_stroke_t ts = t_strokes[(size_t)pbt_bounded(&rng, 4u)];
            cfg.dayan.fundamental_hz = f_treble;
            cfg.dayan.syahi_harmonics = pbt_unit(&rng);
            cfg.dayan.damping = pbt_unit(&rng);
            cfg.dayan.seed = seed;
            cfg.bayan.fundamental_hz = f_bass;
            cfg.bayan.cavity_hz = f_bass * 1.35;
            cfg.bayan.cavity_coupling = pbt_unit(&rng) * 0.85;
            cfg.bayan.heel_pressure = pbt_unit(&rng);
            cfg.bayan.damping = pbt_unit(&rng);
            cfg.bayan.seed = seed ^ 1u;
            cfg.dayan_level = 0.5 + pbt_unit(&rng);
            cfg.bayan_level = 0.5 + pbt_unit(&rng);

            ISO_CHECK_EQ_INT(ind_tabla_create(sr, &cfg, &t1), IND_OK);
            ISO_CHECK_EQ_INT(ind_tabla_create(sr, &cfg, &t2), IND_OK);
            ISO_CHECK_EQ_INT(ind_tabla_trigger(t1, ts, vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_tabla_trigger(t2, ts, vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_tabla_render_block(t1, b1, 512u), IND_OK);
            ISO_CHECK_EQ_INT(ind_tabla_render_block(t2, b2, 512u), IND_OK);
            for (i = 0u; i < 512u; ++i) {
                ISO_CHECK(dbl_to_bits(b1[i]) == dbl_to_bits(b2[i]));
            }
            assert_audio_hygienic(b1, 512u);
            ISO_CHECK(ind_tabla_max_pole_radius(t1) < 1.0);
            ind_tabla_destroy(&t1);
            ind_tabla_destroy(&t2);
        }

        /* Mridangam */
        {
            ind_mridangam_config_t cfg = ind_mridangam_default_config();
            ind_mridangam_t *m = NULL;
            cfg.treble_hz = f_treble;
            cfg.bass_hz = f_bass;
            cfg.cavity_hz = f_bass * 1.3;
            cfg.cavity_coupling = pbt_unit(&rng) * 0.85;
            cfg.gumki_pressure = pbt_unit(&rng);
            cfg.damping = pbt_unit(&rng);
            cfg.seed = seed;
            ISO_CHECK_EQ_INT(ind_mridangam_create(sr, &cfg, &m), IND_OK);
            ISO_CHECK_EQ_INT(ind_mridangam_trigger(m, (ind_mridangam_stroke_t)pbt_bounded(&rng, 8u), vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_mridangam_render_block(m, b1, 512u), IND_OK);
            assert_audio_hygienic(b1, 512u);
            ISO_CHECK(ind_mridangam_max_pole_radius(m) < 1.0);
            ind_mridangam_destroy(&m);
        }

        /* Pakhawaj */
        {
            ind_pakhawaj_config_t cfg = ind_pakhawaj_default_config();
            ind_pakhawaj_t *p = NULL;
            cfg.dayan_hz = f_treble * 0.7;
            cfg.bayan_hz = f_bass;
            cfg.cavity_hz = f_bass * 1.3;
            cfg.cavity_coupling = pbt_unit(&rng) * 0.85;
            cfg.gumki_pressure = pbt_unit(&rng);
            cfg.damping = pbt_unit(&rng);
            cfg.seed = seed;
            ISO_CHECK_EQ_INT(ind_pakhawaj_create(sr, &cfg, &p), IND_OK);
            ISO_CHECK_EQ_INT(ind_pakhawaj_trigger(p, (ind_pakhawaj_stroke_t)pbt_bounded(&rng, 10u), vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_pakhawaj_render_block(p, b1, 512u), IND_OK);
            assert_audio_hygienic(b1, 512u);
            ISO_CHECK(ind_pakhawaj_max_pole_radius(p) < 1.0);
            ind_pakhawaj_destroy(&p);
        }

        /* Ghatam */
        {
            ind_ghatam_config_t cfg = ind_ghatam_default_config();
            ind_ghatam_t *g = NULL;
            cfg.shell_hz = f_treble;
            cfg.cavity_hz = f_bass;
            cfg.cavity_coupling = pbt_unit(&rng) * 0.85;
            cfg.gumki_pressure = pbt_unit(&rng);
            cfg.damping = pbt_unit(&rng);
            cfg.seed = seed;
            ISO_CHECK_EQ_INT(ind_ghatam_create(sr, &cfg, &g), IND_OK);
            ISO_CHECK_EQ_INT(ind_ghatam_trigger(g, (ind_ghatam_stroke_t)pbt_bounded(&rng, 5u), vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_ghatam_render_block(g, b1, 512u), IND_OK);
            assert_audio_hygienic(b1, 512u);
            ISO_CHECK(ind_ghatam_max_pole_radius(g) < 1.0);
            ind_ghatam_destroy(&g);
        }

        /* Kanjira */
        {
            ind_kanjira_config_t cfg = ind_kanjira_default_config();
            ind_kanjira_t *k = NULL;
            cfg.fundamental_hz = f_bass;
            cfg.pitch_bend = pbt_unit(&rng);
            cfg.jingle_mix = pbt_unit(&rng);
            cfg.damping = pbt_unit(&rng);
            cfg.seed = seed;
            ISO_CHECK_EQ_INT(ind_kanjira_create(sr, &cfg, &k), IND_OK);
            ISO_CHECK_EQ_INT(ind_kanjira_trigger(k, (ind_kanjira_stroke_t)pbt_bounded(&rng, 5u), vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_kanjira_render_block(k, b1, 512u), IND_OK);
            assert_audio_hygienic(b1, 512u);
            ISO_CHECK(ind_kanjira_max_pole_radius(k) < 1.0);
            ind_kanjira_destroy(&k);
        }

        /* Dholak */
        {
            ind_dholak_config_t cfg = ind_dholak_default_config();
            ind_dholak_t *d = NULL;
            cfg.chaati_hz = f_treble;
            cfg.dugga_hz = f_bass;
            cfg.cavity_hz = f_bass * 1.3;
            cfg.cavity_coupling = pbt_unit(&rng) * 0.85;
            cfg.bass_bend = pbt_unit(&rng);
            cfg.damping = pbt_unit(&rng);
            cfg.seed = seed;
            ISO_CHECK_EQ_INT(ind_dholak_create(sr, &cfg, &d), IND_OK);
            ISO_CHECK_EQ_INT(ind_dholak_trigger(d, (ind_dholak_stroke_t)pbt_bounded(&rng, 7u), vel), IND_OK);
            ISO_CHECK_EQ_INT(ind_dholak_render_block(d, b1, 512u), IND_OK);
            assert_audio_hygienic(b1, 512u);
            ISO_CHECK(ind_dholak_max_pole_radius(d) < 1.0);
            ind_dholak_destroy(&d);
        }
    }

    free(b1);
    free(b2);
}

static void test_pbt_bol_and_tala(void) {
    static const char *syllables[22] = {
        "Dha", "Dhin", "Tin", "Ta", "Na", "Tun", "Te", "Ti", "Re", "Ge", "Ke",
        "Kat", "Tit", "Tirakit", "Tha", "Thom", "Nam", "Chapu", "Gumki", "Ki", "Ra", "-"
    };
    ind_splitmix64_t rng;
    char *expr = (char *)malloc(2048u);
    double *block = (double *)calloc(1024u, sizeof(double));
    int iter;

    ind_splitmix64_init(&rng, UINT64_C(0x1D04123456789ABC));

    for (iter = 0; iter < 40; ++iter) {
        size_t pos = 0u;
        size_t beats = (size_t)(4u + pbt_bounded(&rng, 12u));
        size_t b;
        ind_bol_sequence_t *seq = NULL;
        double prev_off = -1.0;
        size_t i;
        double sr;
        double tempo;
        ind_tala_renderer_t *renderer = NULL;

        for (b = 0u; b < beats; ++b) {
            if (b > 0u && (b % 4u) == 0u) {
                memcpy(expr + pos, " | ", 3u);
                pos += 3u;
            } else if (b > 0u) {
                expr[pos++] = ' ';
            }
            if (pbt_bounded(&rng, 4u) == 0u) {
                size_t sub = (size_t)(2u + pbt_bounded(&rng, 4u));
                size_t s;
                expr[pos++] = '[';
                for (s = 0u; s < sub; ++s) {
                    const char *syl = syllables[(size_t)pbt_bounded(&rng, 22u)];
                    size_t slen = strlen(syl);
                    if (s > 0u) { expr[pos++] = ' '; }
                    memcpy(expr + pos, syl, slen);
                    pos += slen;
                }
                expr[pos++] = ']';
            } else {
                const char *syl = syllables[(size_t)pbt_bounded(&rng, 22u)];
                size_t slen = strlen(syl);
                memcpy(expr + pos, syl, slen);
                pos += slen;
            }
        }
        expr[pos] = '\0';

        ISO_CHECK_EQ_INT(ind_parse_bols(expr, pos, &seq), IND_OK);
        ISO_CHECK(ind_bol_sequence_len(seq) <= IND_MAX_BOL_TOKENS);
        ISO_CHECK_EQ_DBL(ind_bol_sequence_total_beats(seq), (double)beats, 1e-9);
        for (i = 0u; i < ind_bol_sequence_len(seq); ++i) {
            ind_bol_event_t ev;
            ISO_CHECK_EQ_INT(ind_bol_sequence_get(seq, i, &ev), IND_OK);
            ISO_CHECK(ev.beat_offset >= prev_off);
            prev_off = ev.beat_offset;
        }
        ind_bol_sequence_destroy(&seq);

        sr = 24000.0 + pbt_unit(&rng) * 24000.0;
        tempo = IND_MIN_TEMPO_BPM + pbt_unit(&rng) * (IND_MAX_TEMPO_BPM - IND_MIN_TEMPO_BPM);
        ISO_CHECK_EQ_INT(
            ind_tala_renderer_create(sr, tempo, expr, pos, 1,
                                     (ind_instrument_kind_t)(iter % 6), NULL, &renderer),
            IND_OK);
        for (i = 0u; i < 8u; ++i) {
            ISO_CHECK_EQ_INT(ind_tala_renderer_render_block(renderer, block, 1024u), IND_OK);
            assert_audio_hygienic(block, 1024u);
        }
        ISO_CHECK(ind_tala_renderer_max_pole_radius(renderer) < 1.0);
        ind_tala_renderer_destroy(&renderer);
    }

    free(expr);
    free(block);
}

static void check_parity_vector(const char *label, const double *buf, size_t len,
                                const double exp_pts[6], double exp_sum) {
    static const size_t indices[6] = {0u, 15u, 63u, 255u, 1023u, 4095u};
    double sum_abs = 0.0;
    size_t i;
    (void)label;
    for (i = 0u; i < 6u; ++i) {
        ISO_CHECK_EQ_DBL(buf[indices[i]], exp_pts[i], 1.0e-6);
    }
    for (i = 0u; i < len; ++i) {
        sum_abs += td_abs(buf[i]);
    }
    ISO_CHECK_EQ_DBL(sum_abs, exp_sum, 1.0e-6);
}

static void test_acoustic_spectral_warmth_and_parity(void) {
    static const double EXP_DHA[6] = {
        8.42265147826e-4, 1.11517328042e-2, 6.16264054248e-2,
        2.97923653890e-1, -3.48598165161e-1, 1.40028392395e-1
    };
    static const double EXP_DHIN[6] = {
        6.22721929450e-4, 8.79619981251e-3, 7.91818320490e-2,
        3.47418242156e-1, -3.49614969785e-1, 1.22395131176e-1
    };
    static const double EXP_GE[6] = {
        -1.81581345982e-4, -5.31387090662e-3, 2.64061852016e-2,
        2.37253443998e-1, -3.39975516584e-1, 1.13925292100e-1
    };
    static const double EXP_NA[6] = {
        1.48505837427e-3, 2.47146302121e-2, 3.98567602557e-2,
        1.48231347344e-2, 8.48920592435e-2, -2.01677628675e-3
    };
    double sr = 48000.0;
    size_t n = 4096u;
    ind_bayan_t *bayan = NULL;
    ind_tabla_t *tabla = NULL;
    ind_tabla_t *tabla_fresh = NULL;
    ind_tabla_t *tabla_dhin = NULL;
    ind_dayan_t *dayan = NULL;
    double *ge_buf = (double *)calloc(n, sizeof(double));
    double *dha_buf = (double *)calloc(n, sizeof(double));
    double *dhin_buf = (double *)calloc(n, sizeof(double));
    double *na_buf = (double *)calloc(n, sizeof(double));
    double ge_low;
    double ge_high;
    double dha_low;
    double dha_high;
    double na_warm;
    double na_harsh;

    ISO_CHECK(ge_buf != NULL && dha_buf != NULL && dhin_buf != NULL && na_buf != NULL);

    /* 1. Bayan Ge: low-frequency bass (60..250 Hz) strongly dominates metallic > 1200 Hz. */
    ISO_CHECK_EQ_INT(ind_bayan_create(sr, NULL, &bayan), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_trigger(bayan, IND_BAYAN_GE, 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_bayan_render_block(bayan, ge_buf, n), IND_OK);
    assert_audio_hygienic(ge_buf, n);
    ge_low = band_energy(ge_buf, n, sr, 60.0, 250.0);
    ge_high = band_energy(ge_buf, n, sr, 1200.0, 6000.0);
    ISO_CHECK(ge_low > ge_high * 20.0);

    /* 2. Tabla Dha: low-frequency Bayan anchor (60..250 Hz) dominates > 1200 Hz. */
    ISO_CHECK_EQ_INT(ind_tabla_create(sr, NULL, &tabla), IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_create(sr, NULL, &tabla_fresh), IND_OK);
    ISO_CHECK_EQ_INT(
        ind_tabla_trigger(tabla, ind_tabla_stroke_compound(IND_TABLA_STROKE_DHA), 0.9),
        IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_render_block(tabla, dha_buf, n), IND_OK);
    assert_audio_hygienic(dha_buf, n);
    dha_low = band_energy(dha_buf, n, sr, 60.0, 250.0);
    dha_high = band_energy(dha_buf, n, sr, 1200.0, 6000.0);
    ISO_CHECK(dha_low > dha_high * 8.0);

    /* 3. Dayan Na: concentrated in 1st/2nd/3rd harmonics rather than harsh 4th/5th ring. */
    ISO_CHECK_EQ_INT(ind_dayan_create(sr, NULL, &dayan), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_trigger(dayan, IND_DAYAN_NA, 0.9), IND_OK);
    ISO_CHECK_EQ_INT(ind_dayan_render_block(dayan, na_buf, n), IND_OK);
    assert_audio_hygienic(na_buf, n);
    na_warm = band_energy(na_buf, n, sr, 240.0, 960.0);
    na_harsh = band_energy(na_buf, n, sr, 1100.0, 3000.0);
    ISO_CHECK(na_warm > na_harsh * 8.0);

    /* 4. Deterministic parity reference checks (< 1e-6 vs Rust/Python/TS/C++). */
    ISO_CHECK_EQ_INT(ind_tabla_create(sr, NULL, &tabla_dhin), IND_OK);
    ISO_CHECK_EQ_INT(
        ind_tabla_trigger(tabla_dhin, ind_tabla_stroke_compound(IND_TABLA_STROKE_DHIN), 0.9),
        IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_render_block(tabla_dhin, dhin_buf, n), IND_OK);
    assert_audio_hygienic(dhin_buf, n);

    check_parity_vector("Dha", dha_buf, n, EXP_DHA, 1.10520335705e3);
    check_parity_vector("Dhin", dhin_buf, n, EXP_DHIN, 1.11125135368e3);
    check_parity_vector("Ge", ge_buf, n, EXP_GE, 9.27921334920e2);
    check_parity_vector("Na", na_buf, n, EXP_NA, 1.90646835049e2);

    /* Verify reset clears stroke_decay_scale / bend_dirty / noise_lp_state cleanly. */
    ISO_CHECK_EQ_INT(ind_tabla_reset(tabla), IND_OK);
    ISO_CHECK_EQ_INT(ind_tabla_equals(tabla, tabla_fresh), 0);

    ind_bayan_destroy(&bayan);
    ind_tabla_destroy(&tabla);
    ind_tabla_destroy(&tabla_fresh);
    ind_tabla_destroy(&tabla_dhin);
    ind_dayan_destroy(&dayan);
    free(ge_buf);
    free(dha_buf);
    free(dhin_buf);
    free(na_buf);
}

int main(void) {
    test_tabla_dayan_strokes();
    test_tabla_bayan_and_compound_strokes();
    test_barrel_pot_frame_drums();
    test_bol_parser_and_tala_renderer();
    test_empty_bol_sequence_silence();
    test_hostile_non_finite_and_subnormal();
    test_hostile_canonicalize_neg_zero_and_padding();
    test_hostile_cwe_369_and_poles_and_caps();
    test_hostile_caps_and_bol_syntax();
    test_hostile_transactional_atomicity_and_null_guards();
    test_hostile_late_subdivision_and_live_bend();
    test_exact_heap_boundaries_and_error_cleanup();
    test_pbt_all_instruments();
    test_pbt_bol_and_tala();
    test_acoustic_spectral_warmth_and_parity();
    return ISO_TEST_RESULT();
}

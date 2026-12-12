/*
 * daw_time_fx_test.c — unit, invariant, hostile-input (CWE-20/119/125/190/
 * 369/400/401/415/416/476/674/681/787), exact-length heap boundary, and
 * SplitMix64 PBT tests for c/daw-time-fx (pure ISO C17).
 */
#include "daw_time_fx.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define TFX_TEST_PI 3.14159265358979323846264338327950288

/* ================================================================== */
/* Pure ISO C17 Test Helpers (No <math.h>, Small Stack Frames)        */
/* ================================================================== */

static double td_abs(double x) { return x < 0.0 ? -x : x; }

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

static int td_is_subnormal_hw(double x) {
    uint64_t u = dbl_to_bits(x);
    uint64_t exp_bits = (u >> 52u) & 0x7FFu;
    uint64_t frac_bits = u & UINT64_C(0x000FFFFFFFFFFFFF);
    return exp_bits == 0u && frac_bits != 0u;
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

static double test_sin(double x) {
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
    if (td_abs(x) > 1e6) {
        int64_t turns = (int64_t)(x / TWO_PI);
        x -= (double)turns * TWO_PI;
    }
    {
        double q_raw = x * INV_PIO2;
        q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    }
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    z = r * r;
    s = r * (1.0 - z / 6.0 * (1.0 - z / 20.0 * (1.0 - z / 42.0 * (1.0 - z / 72.0 *
        (1.0 - z / 110.0 * (1.0 - z / 156.0))))));
    c = 1.0 - 0.5 * z * (1.0 - z / 12.0 * (1.0 - z / 30.0 * (1.0 - z / 56.0 *
        (1.0 - z / 90.0 * (1.0 - z / 132.0)))));
    quad = (int)(q & 3);
    if (quad < 0) {
        quad += 4;
    }
    switch (quad) {
        case 0:  return s;
        case 1:  return c;
        case 2:  return -s;
        default: return -c;
    }
}

static size_t gcd_sz(size_t a, size_t b) {
    while (b != 0u) {
        size_t t = a % b;
        a = b;
        b = t;
    }
    return a;
}

static void check_hygienic(double v) {
    ISO_CHECK(td_isfinite(v));
    ISO_CHECK(v == 0.0 || td_abs(v) >= DAW_TFX_SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(-0.0));
}

/* SplitMix64 PRNG */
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

static uint64_t sm64_bounded(splitmix64_t *rng, uint64_t n) {
    uint64_t threshold = (0u - n) % n;
    for (;;) {
        uint64_t x = sm64_next(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static double sm64_unit(splitmix64_t *rng) {
    return (double)(sm64_next(rng) >> 11) / 9007199254740992.0;
}

static double sm64_bipolar(splitmix64_t *rng) {
    return sm64_unit(rng) * 2.0 - 1.0;
}

static double **alloc_ch_buffers(size_t ch, size_t frames) {
    double **ptrs = (double **)calloc(ch, sizeof(double *));
    size_t c;
    if (ptrs == NULL) {
        return NULL;
    }
    for (c = 0u; c < ch; ++c) {
        ptrs[c] = (double *)calloc(frames > 0u ? frames : 1u, sizeof(double));
        if (ptrs[c] == NULL) {
            size_t k;
            for (k = 0u; k < c; ++k) {
                free(ptrs[k]);
            }
            free(ptrs);
            return NULL;
        }
    }
    return ptrs;
}

static void free_ch_buffers(double **ptrs, size_t ch) {
    size_t c;
    if (ptrs == NULL) {
        return;
    }
    for (c = 0u; c < ch; ++c) {
        free(ptrs[c]);
    }
    free(ptrs);
}

/* ================================================================== */
/* Unit Tests (DAW06 Core Behavior)                                   */
/* ================================================================== */

static void test_tape_delay_stereo_ping_pong_and_decay(void) {
    const double sr = 1000.0;
    daw_tape_delay_config_t cfg = daw_tape_delay_default_config();
    daw_tape_delay_t *stereo = NULL;
    daw_tape_delay_t *ping = NULL;
    daw_tape_delay_t *decay = NULL;
    double **buf = alloc_ch_buffers(2u, 64u);
    double **pbuf = alloc_ch_buffers(2u, 64u);
    double **dbuf = alloc_ch_buffers(2u, 512u);
    size_t i;
    double prev_energy;

    ISO_CHECK(buf != NULL && pbuf != NULL && dbuf != NULL);

    cfg.mode = DAW_DELAY_STEREO;
    cfg.delay_seconds = 0.01;
    cfg.has_right_delay_seconds = 1;
    cfg.right_delay_seconds = 0.02;
    cfg.feedback = 0.5;
    cfg.has_damping_hz = 1;
    cfg.damping_hz = 450.0;
    cfg.wow_flutter_rate_hz = 0.0;
    cfg.wow_flutter_depth_ms = 0.0;
    cfg.saturation_drive = 0.0;
    cfg.mix = 1.0;

    ISO_CHECK(daw_tape_delay_create(sr, 2u, &cfg, &stereo) == DAW_TFX_OK);
    ISO_CHECK(stereo != NULL);
    ISO_CHECK_EQ_DBL(daw_tape_delay_sample_rate_hz(stereo), sr, 1e-12);
    ISO_CHECK_EQ_UINT(daw_tape_delay_channels(stereo), 2u);

    buf[0][0] = 1.0;
    ISO_CHECK(daw_tape_delay_process_block(stereo, buf, 2u, 64u) == DAW_TFX_OK);
    ISO_CHECK_EQ_DBL(buf[0][10], 1.0, 1e-12);
    for (i = 0u; i < 64u; ++i) {
        ISO_CHECK_EQ_DBL(buf[1][i], 0.0, 0.0);
    }

    cfg.mode = DAW_DELAY_PING_PONG;
    cfg.has_right_delay_seconds = 0;
    ISO_CHECK(daw_tape_delay_create(sr, 2u, &cfg, &ping) == DAW_TFX_OK);
    pbuf[0][0] = 1.0;
    ISO_CHECK(daw_tape_delay_process_block(ping, pbuf, 2u, 64u) == DAW_TFX_OK);
    ISO_CHECK_EQ_DBL(pbuf[0][10], 1.0, 1e-12);
    ISO_CHECK(td_abs(pbuf[1][20]) > 0.1);

    /* Monotonic ringdown energy decay */
    cfg = daw_tape_delay_default_config();
    cfg.mode = DAW_DELAY_PING_PONG;
    cfg.delay_seconds = 0.01;
    cfg.feedback = 0.995;
    cfg.wow_flutter_depth_ms = 0.0;
    cfg.saturation_drive = 1.0;
    cfg.mix = 1.0;
    ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &cfg, &decay) == DAW_TFX_OK);
    dbuf[0][0] = 0.9;
    dbuf[1][0] = -0.7;
    ISO_CHECK(daw_tape_delay_process_block(decay, dbuf, 2u, 512u) == DAW_TFX_OK);
    prev_energy = daw_tape_delay_total_energy_sq(decay);
    ISO_CHECK(prev_energy > 0.0);

    for (i = 0u; i < 8u; ++i) {
        size_t f;
        double next_energy;
        for (f = 0u; f < 512u; ++f) {
            dbuf[0][f] = 0.0;
            dbuf[1][f] = 0.0;
        }
        ISO_CHECK(daw_tape_delay_process_block(decay, dbuf, 2u, 512u) == DAW_TFX_OK);
        next_energy = daw_tape_delay_total_energy_sq(decay);
        ISO_CHECK(next_energy <= prev_energy);
        prev_energy = next_energy;
    }

    /* set_config growth & reset */
    cfg.delay_seconds = 0.05;
    ISO_CHECK(daw_tape_delay_set_config(decay, &cfg) == DAW_TFX_OK);
    ISO_CHECK(daw_tape_delay_reset(decay) == DAW_TFX_OK);
    ISO_CHECK_EQ_DBL(daw_tape_delay_total_energy_sq(decay), 0.0, 0.0);

    daw_tape_delay_destroy(&stereo);
    daw_tape_delay_destroy(&stereo); /* idempotent NULL-ing */
    ISO_CHECK(stereo == NULL);
    daw_tape_delay_destroy(&ping);
    daw_tape_delay_destroy(&decay);
    free_ch_buffers(buf, 2u);
    free_ch_buffers(pbuf, 2u);
    free_ch_buffers(dbuf, 2u);
}

static void test_through_zero_flanger_and_cancel(void) {
    const double sr = 48000.0;
    daw_flanger_config_t cfg = daw_flanger_default_config();
    daw_flanger_t *flanger = NULL;
    daw_flanger_t *cancel = NULL;
    double **buf = alloc_ch_buffers(2u, 256u);
    double **sbuf = alloc_ch_buffers(1u, 512u);
    int saw_neg = 0;
    int saw_pos = 0;
    size_t iter;
    size_t i;

    cfg.center_delay_ms = 2.0;
    cfg.depth_ms = 1.5;
    cfg.rate_hz = 10.0;
    cfg.feedback = 0.0;
    cfg.phase_spread = 0.0;
    cfg.invert = 1;
    cfg.mix = 1.0;

    ISO_CHECK(daw_flanger_create(sr, 2u, &cfg, &flanger) == DAW_TFX_OK);
    for (iter = 0u; iter < 30u; ++iter) {
        double rel = 0.0;
        for (i = 0u; i < 256u; ++i) {
            buf[0][i] = 0.5;
            buf[1][i] = 0.5;
        }
        ISO_CHECK(daw_flanger_process_block(flanger, buf, 2u, 256u) == DAW_TFX_OK);
        ISO_CHECK(daw_flanger_current_relative_delay_samples(flanger, 0u, &rel) == DAW_TFX_OK);
        if (rel < -1.0) saw_neg = 1;
        if (rel > 1.0) saw_pos = 1;
    }
    ISO_CHECK(saw_neg && saw_pos);

    cfg.depth_ms = 0.0;
    cfg.rate_hz = 0.0;
    ISO_CHECK(daw_flanger_create(sr, 1u, &cfg, &cancel) == DAW_TFX_OK);
    for (i = 0u; i < 512u; ++i) {
        sbuf[0][i] = test_sin(2.0 * TFX_TEST_PI * 440.0 * (double)i / sr);
    }
    ISO_CHECK(daw_flanger_process_block(cancel, sbuf, 1u, 512u) == DAW_TFX_OK);
    for (i = 0u; i < 512u; ++i) {
        ISO_CHECK_EQ_DBL(sbuf[0][i], 0.0, 0.0);
    }

    daw_flanger_destroy(&flanger);
    daw_flanger_destroy(&flanger);
    ISO_CHECK(flanger == NULL);
    daw_flanger_destroy(&cancel);
    free_ch_buffers(buf, 2u);
    free_ch_buffers(sbuf, 1u);
}

static void test_chorus_and_phaser_clean(void) {
    const double sr = 48000.0;
    daw_chorus_config_t ccfg = daw_chorus_default_config();
    daw_phaser_config_t pcfg = daw_phaser_default_config();
    daw_chorus_t *chorus = NULL;
    daw_phaser_t *phaser = NULL;
    double **buf = alloc_ch_buffers(2u, 512u);
    size_t i;

    ISO_CHECK(daw_chorus_create(sr, 2u, &ccfg, &chorus) == DAW_TFX_OK);
    ISO_CHECK(daw_phaser_create(sr, 2u, &pcfg, &phaser) == DAW_TFX_OK);
    for (i = 0u; i < 512u; ++i) {
        double v = 0.5 * test_sin(2.0 * TFX_TEST_PI * 330.0 * (double)i / sr);
        buf[0][i] = v;
        buf[1][i] = v;
    }
    ISO_CHECK(daw_chorus_process_block(chorus, buf, 2u, 512u) == DAW_TFX_OK);
    ISO_CHECK(daw_phaser_process_block(phaser, buf, 2u, 512u) == DAW_TFX_OK);
    for (i = 0u; i < 512u; ++i) {
        check_hygienic(buf[0][i]);
        check_hygienic(buf[1][i]);
    }

    daw_chorus_destroy(&chorus);
    daw_chorus_destroy(&chorus);
    ISO_CHECK(chorus == NULL);
    daw_phaser_destroy(&phaser);
    daw_phaser_destroy(&phaser);
    ISO_CHECK(phaser == NULL);
    free_ch_buffers(buf, 2u);
}

static void test_fdn_reverb_primes_and_lyapunov_decay(void) {
    const daw_fdn_matrix_t matrices[2] = { DAW_FDN_HADAMARD, DAW_FDN_HOUSEHOLDER };
    size_t m;

    for (m = 0u; m < 2u; ++m) {
        daw_fdn_reverb_config_t cfg = daw_fdn_reverb_default_config();
        daw_fdn_reverb_t *rev = NULL;
        size_t lens[DAW_TFX_FDN_CHANNELS];
        double gains[DAW_TFX_FDN_CHANNELS];
        double **imp = alloc_ch_buffers(2u, 256u);
        double **zeros = alloc_ch_buffers(2u, 128u);
        size_t i;
        size_t j;
        double prev_v;

        cfg.matrix = matrices[m];
        cfg.rt60_seconds = 1.5;
        cfg.room_size = 1.0;
        cfg.pre_delay_ms = 0.0;
        cfg.mix = 1.0;

        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &cfg, &rev) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_delay_lengths(rev, lens) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_line_gains(rev, gains) == DAW_TFX_OK);

        for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
            for (j = i + 1u; j < DAW_TFX_FDN_CHANNELS; ++j) {
                ISO_CHECK(lens[i] != lens[j]);
                ISO_CHECK_EQ_UINT(gcd_sz(lens[i], lens[j]), 1u);
            }
            ISO_CHECK(gains[i] < 1.0);
            ISO_CHECK(gains[i] == 0.0 || gains[i] >= DAW_TFX_SUBNORMAL_THRESHOLD);
        }

        imp[0][0] = 1.0;
        imp[1][0] = -0.5;
        ISO_CHECK(daw_fdn_reverb_process_block(rev, imp, 2u, 256u) == DAW_TFX_OK);

        prev_v = daw_fdn_reverb_tank_energy(rev);
        ISO_CHECK(prev_v > 0.0);
        for (i = 0u; i < 32u; ++i) {
            double next_v;
            memset(zeros[0], 0, 128u * sizeof(double));
            memset(zeros[1], 0, 128u * sizeof(double));
            ISO_CHECK(daw_fdn_reverb_process_block(rev, zeros, 2u, 128u) == DAW_TFX_OK);
            next_v = daw_fdn_reverb_tank_energy(rev);
            ISO_CHECK(next_v <= prev_v + 1e-12);
            prev_v = next_v;
        }
        ISO_CHECK(prev_v < 1.0);

        daw_fdn_reverb_destroy(&rev);
        daw_fdn_reverb_destroy(&rev);
        ISO_CHECK(rev == NULL);
        free_ch_buffers(imp, 2u);
        free_ch_buffers(zeros, 2u);
    }
}

/* ================================================================== */
/* Hostile Input, Zero-CVE & Boundary Tests                           */
/* ================================================================== */

static void test_hostile_cwe_20_369_400_enum_and_nulls(void) {
    const double non_finites[3] = { make_nan(), make_inf(), make_neg_inf() };
    size_t i;
    daw_tape_delay_config_t dcfg = daw_tape_delay_default_config();
    daw_chorus_config_t ccfg = daw_chorus_default_config();
    daw_flanger_config_t fcfg = daw_flanger_default_config();
    daw_phaser_config_t pcfg = daw_phaser_default_config();
    daw_fdn_reverb_config_t rcfg = daw_fdn_reverb_default_config();
    daw_tape_delay_t *td = NULL;
    daw_chorus_t *ch = NULL;
    daw_flanger_t *fl = NULL;
    daw_phaser_t *ph = NULL;
    daw_fdn_reverb_t *rv = NULL;
    size_t tmp_samples = 999u;
    double tmp_dbl = 1.0;
    float tmp_f32 = 0.0f;

    /* NULL pointer safety */
    ISO_CHECK(daw_tfx_flush_denormal(1.0, NULL) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_tfx_seconds_to_samples_checked(1.0, 48000.0, NULL) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_tfx_narrow_f32(1.0, NULL) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &dcfg, NULL) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_tape_delay_create(48000.0, 2u, NULL, &td) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(td == NULL);
    ISO_CHECK(daw_chorus_create(48000.0, 2u, NULL, &ch) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_flanger_create(48000.0, 2u, NULL, &fl) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_phaser_create(48000.0, 2u, NULL, &ph) == DAW_TFX_ERR_NULL_POINTER);
    ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, NULL, &rv) == DAW_TFX_ERR_NULL_POINTER);
    daw_tape_delay_destroy(NULL);
    daw_chorus_destroy(NULL);
    daw_flanger_destroy(NULL);
    daw_phaser_destroy(NULL);
    daw_fdn_reverb_destroy(NULL);

    /* CWE-681 float narrowing guard + NonFiniteInput + FTZ / -0.0f */
    ISO_CHECK(daw_tfx_narrow_f32((double)FLT_MAX * 2.0, &tmp_f32) == DAW_TFX_ERR_OUT_OF_RANGE);
    ISO_CHECK(daw_tfx_narrow_f32(1.5, &tmp_f32) == DAW_TFX_OK);
    ISO_CHECK_EQ_DBL((double)tmp_f32, 1.5, 1e-6);
    ISO_CHECK(daw_tfx_narrow_f32(-0.0, &tmp_f32) == DAW_TFX_OK);
    ISO_CHECK(f32_to_bits(tmp_f32) == f32_to_bits(0.0f));
    ISO_CHECK(daw_tfx_narrow_f32(1.0e-42, &tmp_f32) == DAW_TFX_OK);
    ISO_CHECK(f32_to_bits(tmp_f32) == f32_to_bits(0.0f));
    ISO_CHECK(daw_tfx_narrow_f32(-1.0e-42, &tmp_f32) == DAW_TFX_OK);
    ISO_CHECK(f32_to_bits(tmp_f32) == f32_to_bits(0.0f));

    /* Non-finite input checks */
    for (i = 0u; i < 3u; ++i) {
        double bad = non_finites[i];
        ISO_CHECK(daw_tfx_narrow_f32(bad, &tmp_f32) == DAW_TFX_ERR_NON_FINITE_INPUT);
        ISO_CHECK(daw_tfx_flush_denormal(bad, &tmp_dbl) == DAW_TFX_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK(daw_tfx_seconds_to_samples_checked(bad, 48000.0, &tmp_samples) ==
                  DAW_TFX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_UINT(tmp_samples, 0u);

        ISO_CHECK(daw_tape_delay_create(bad, 2u, &dcfg, &td) == DAW_TFX_ERR_NON_FINITE_INPUT);
        ISO_CHECK(td == NULL);

        {
            daw_tape_delay_config_t bad_cfg = dcfg;
            bad_cfg.delay_seconds = bad;
            ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &bad_cfg, &td) ==
                      DAW_TFX_ERR_NON_FINITE_INPUT);
        }
        {
            daw_chorus_config_t bad_cfg = ccfg;
            bad_cfg.depth_ms = bad;
            ISO_CHECK(daw_chorus_create(48000.0, 2u, &bad_cfg, &ch) ==
                      DAW_TFX_ERR_NON_FINITE_INPUT);
        }
        {
            daw_flanger_config_t bad_cfg = fcfg;
            bad_cfg.center_delay_ms = bad;
            ISO_CHECK(daw_flanger_create(48000.0, 2u, &bad_cfg, &fl) ==
                      DAW_TFX_ERR_NON_FINITE_INPUT);
        }
        {
            daw_phaser_config_t bad_cfg = pcfg;
            bad_cfg.min_freq_hz = bad;
            ISO_CHECK(daw_phaser_create(48000.0, 2u, &bad_cfg, &ph) ==
                      DAW_TFX_ERR_NON_FINITE_INPUT);
        }
        {
            daw_fdn_reverb_config_t bad_cfg = rcfg;
            bad_cfg.rt60_seconds = bad;
            ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &bad_cfg, &rv) ==
                      DAW_TFX_ERR_NON_FINITE_INPUT);
        }
    }

    /* Enum domain validation */
    {
        daw_tape_delay_config_t bad_enum = dcfg;
        bad_enum.mode = (daw_delay_mode_t)99;
        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &bad_enum, &td) == DAW_TFX_ERR_OUT_OF_RANGE);
    }
    {
        daw_fdn_reverb_config_t bad_enum = rcfg;
        bad_enum.matrix = (daw_fdn_matrix_t)42;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &bad_enum, &rv) == DAW_TFX_ERR_OUT_OF_RANGE);
    }

    /* CWE-369 zero division / dimension and bounds-before-FTZ */
    ISO_CHECK(daw_tape_delay_create(0.0, 2u, &dcfg, &td) == DAW_TFX_ERR_ZERO_DIVISION);
    ISO_CHECK(daw_tape_delay_create(48000.0, 0u, &dcfg, &td) == DAW_TFX_ERR_ZERO_DIMENSION);
    {
        daw_tape_delay_config_t c = dcfg;
        c.has_damping_hz = 1;
        c.damping_hz = 0.0;
        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &c, &td) == DAW_TFX_ERR_ZERO_DIVISION);
    }
    {
        daw_chorus_config_t c = ccfg;
        c.voices = 0u;
        ISO_CHECK(daw_chorus_create(48000.0, 2u, &c, &ch) == DAW_TFX_ERR_ZERO_DIMENSION);
    }
    {
        daw_phaser_config_t c = pcfg;
        c.stages = 0u;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &c, &ph) == DAW_TFX_ERR_ZERO_DIMENSION);
        c = pcfg;
        c.min_freq_hz = 0.0;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &c, &ph) == DAW_TFX_ERR_ZERO_DIVISION);
        /* Bounds checked BEFORE FTZ: 1e-309 is non-zero out-of-range, not zero-division */
        c.min_freq_hz = 1.0e-309;
        c.max_freq_hz = 1000.0;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &c, &ph) == DAW_TFX_ERR_OUT_OF_RANGE);
    }
    {
        daw_fdn_reverb_config_t c = rcfg;
        c.rt60_seconds = 0.0;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &c, &rv) == DAW_TFX_ERR_ZERO_DIVISION);
    }

    /* CWE-400 limits */
    ISO_CHECK(daw_tape_delay_create(DAW_TFX_MAX_SAMPLE_RATE_HZ + 1.0, 2u, &dcfg, &td) ==
              DAW_TFX_ERR_OUT_OF_RANGE);
    ISO_CHECK(daw_tape_delay_create(48000.0, DAW_TFX_MAX_CHANNELS + 1u, &dcfg, &td) ==
              DAW_TFX_ERR_LIMIT_EXCEEDED);
    {
        daw_tape_delay_config_t c = dcfg;
        c.mode = DAW_DELAY_PING_PONG;
        ISO_CHECK(daw_tape_delay_create(48000.0, 1u, &c, &td) == DAW_TFX_ERR_SHAPE_MISMATCH);
    }
    {
        daw_tape_delay_config_t c = dcfg;
        c.delay_seconds = DAW_TFX_MAX_DELAY_SECONDS + 0.01;
        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &c, &td) == DAW_TFX_ERR_OUT_OF_RANGE);
    }
    {
        daw_tape_delay_config_t c = dcfg;
        c.feedback = DAW_TFX_MAX_FEEDBACK + 0.001;
        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &c, &td) == DAW_TFX_ERR_OUT_OF_RANGE);
        c.feedback = -DAW_TFX_MAX_FEEDBACK - 0.001;
        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &c, &td) == DAW_TFX_ERR_OUT_OF_RANGE);
    }
    {
        daw_chorus_config_t c = ccfg;
        c.voices = DAW_TFX_MAX_VOICES + 1u;
        ISO_CHECK(daw_chorus_create(48000.0, 2u, &c, &ch) == DAW_TFX_ERR_LIMIT_EXCEEDED);
    }
    {
        daw_flanger_config_t c = fcfg;
        c.center_delay_ms = 2.0;
        c.depth_ms = 2.5;
        ISO_CHECK(daw_flanger_create(48000.0, 2u, &c, &fl) == DAW_TFX_ERR_OUT_OF_RANGE);
    }
    {
        daw_phaser_config_t c = pcfg;
        c.stages = DAW_TFX_MAX_STAGES + 1u;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &c, &ph) == DAW_TFX_ERR_LIMIT_EXCEEDED);
        c = pcfg;
        c.max_freq_hz = 48000.0 * DAW_TFX_NYQUIST_GUARD_RATIO;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &c, &ph) == DAW_TFX_ERR_OUT_OF_RANGE);
        c = pcfg;
        c.min_freq_hz = 3000.0;
        c.max_freq_hz = 1000.0;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &c, &ph) == DAW_TFX_ERR_OUT_OF_RANGE);
    }
    {
        daw_fdn_reverb_config_t c = rcfg;
        c.rt60_seconds = DAW_TFX_MAX_RT60_SECONDS + 1.0;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &c, &rv) == DAW_TFX_ERR_OUT_OF_RANGE);
        c = rcfg;
        c.room_size = DAW_TFX_MAX_ROOM_SIZE + 0.1;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &c, &rv) == DAW_TFX_ERR_OUT_OF_RANGE);
        c = rcfg;
        c.pre_delay_ms = DAW_TFX_MAX_PRE_DELAY_MS + 1.0;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &c, &rv) == DAW_TFX_ERR_OUT_OF_RANGE);
    }

    /* Oversized block (> MAX_BLOCK_FRAMES) rejected atomically (heap buffer, no stack bloat) */
    {
        double *huge = (double *)calloc(DAW_TFX_MAX_BLOCK_FRAMES + 1u, sizeof(double));
        double *ptrs[1];
        ISO_CHECK(huge != NULL);
        ptrs[0] = huge;
        ISO_CHECK(daw_phaser_create(48000.0, 1u, &pcfg, &ph) == DAW_TFX_OK);
        ISO_CHECK(daw_phaser_process_block(ph, ptrs, 1u, DAW_TFX_MAX_BLOCK_FRAMES + 1u) ==
                  DAW_TFX_ERR_LIMIT_EXCEEDED);
        daw_phaser_destroy(&ph);
        free(huge);
    }
}

static void test_hostile_aliasing_and_exact_heap_boundaries(void) {
    daw_tape_delay_config_t dcfg = daw_tape_delay_default_config();
    daw_chorus_config_t ccfg = daw_chorus_default_config();
    daw_flanger_config_t fcfg = daw_flanger_default_config();
    daw_phaser_config_t pcfg = daw_phaser_default_config();
    daw_fdn_reverb_config_t rcfg = daw_fdn_reverb_default_config();

    daw_tape_delay_t *td = NULL;
    daw_chorus_t *ch = NULL;
    daw_flanger_t *fl = NULL;
    daw_phaser_t *ph = NULL;
    daw_fdn_reverb_t *rv = NULL;

    ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &dcfg, &td) == DAW_TFX_OK);
    ISO_CHECK(daw_chorus_create(48000.0, 2u, &ccfg, &ch) == DAW_TFX_OK);
    ISO_CHECK(daw_flanger_create(48000.0, 2u, &fcfg, &fl) == DAW_TFX_OK);
    ISO_CHECK(daw_phaser_create(48000.0, 2u, &pcfg, &ph) == DAW_TFX_OK);
    ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &rcfg, &rv) == DAW_TFX_OK);

    /* 1. Aliased ch[0] == ch[1] and partial overlap rejected before processing */
    {
        double *exact = (double *)malloc(8u * sizeof(double));
        double *aliased[2];
        double *overlapping[2];
        size_t i;
        ISO_CHECK(exact != NULL);
        for (i = 0u; i < 8u; ++i) {
            exact[i] = 0.25 * (double)i;
        }
        aliased[0] = exact;
        aliased[1] = exact;
        overlapping[0] = exact;
        overlapping[1] = exact + 2u;

        ISO_CHECK(daw_tape_delay_process_block(td, aliased, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_chorus_process_block(ch, aliased, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_flanger_process_block(fl, aliased, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_phaser_process_block(ph, aliased, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, aliased, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);

        ISO_CHECK(daw_tape_delay_process_block(td, overlapping, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, overlapping, 2u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);

        /* Non-overlapping sub-slices in same allocation succeed (exact-size 4+4) */
        overlapping[1] = exact + 4u;
        ISO_CHECK(daw_tape_delay_process_block(td, overlapping, 2u, 4u) == DAW_TFX_OK);
        free(exact);
    }

    /* 2. Exact-length heap boundary tests: 0-byte, 1-sample, 7-sample exact malloc */
    {
        void *z0 = malloc(0u);
        void *z1 = malloc(0u);
        double *zptrs[2];
        double *null_ptrs[2] = { NULL, NULL };
        zptrs[0] = (double *)z0;
        zptrs[1] = (double *)z1;
        ISO_CHECK(daw_tape_delay_process_block(td, zptrs, 2u, 0u) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_process_block(td, null_ptrs, 2u, 0u) == DAW_TFX_OK);
        ISO_CHECK(daw_chorus_process_block(ch, zptrs, 2u, 0u) == DAW_TFX_OK);
        ISO_CHECK(daw_flanger_process_block(fl, zptrs, 2u, 0u) == DAW_TFX_OK);
        ISO_CHECK(daw_phaser_process_block(ph, zptrs, 2u, 0u) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, zptrs, 2u, 0u) == DAW_TFX_OK);
        /* Mismatched channel count with NULL/truncated buffers fails BEFORE dereference */
        ISO_CHECK(daw_tape_delay_process_block(td, null_ptrs, 1u, 4u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_tape_delay_process_block(td, null_ptrs, 2u, 4u) == DAW_TFX_ERR_NULL_POINTER);
        free(z0);
        free(z1);
    }
    {
        double *l7 = (double *)malloc(7u * sizeof(double));
        double *r7 = (double *)malloc(7u * sizeof(double));
        double *ptrs[2];
        size_t i;
        ISO_CHECK(l7 != NULL && r7 != NULL);
        for (i = 0u; i < 7u; ++i) {
            l7[i] = 0.1 * (double)i;
            r7[i] = -0.1 * (double)i;
        }
        ptrs[0] = l7;
        ptrs[1] = r7;
        ISO_CHECK(daw_tape_delay_process_block(td, ptrs, 2u, 7u) == DAW_TFX_OK);
        ISO_CHECK(daw_chorus_process_block(ch, ptrs, 2u, 7u) == DAW_TFX_OK);
        ISO_CHECK(daw_flanger_process_block(fl, ptrs, 2u, 7u) == DAW_TFX_OK);
        ISO_CHECK(daw_phaser_process_block(ph, ptrs, 2u, 7u) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, ptrs, 2u, 7u) == DAW_TFX_OK);
        for (i = 0u; i < 7u; ++i) {
            check_hygienic(l7[i]);
            check_hygienic(r7[i]);
        }
        free(l7);
        free(r7);
    }

    /* 3. Exact 1-element heap allocation structural-before-scan boundary checks */
    {
        double *one_l = (double *)malloc(1u * sizeof(double));
        double *one_r = (double *)malloc(1u * sizeof(double));
        double **exact_ptrs1 = (double **)malloc(1u * sizeof(double *));
        double *one_ptrs[2];
        ISO_CHECK(one_l != NULL && one_r != NULL && exact_ptrs1 != NULL);
        one_l[0] = 0.0;
        one_r[0] = 0.0;
        exact_ptrs1[0] = one_l;
        one_ptrs[0] = one_l;
        one_ptrs[1] = one_r;

        /* Channel count mismatch rejected before scanning >1 frame or indexing >1 ptr */
        ISO_CHECK(daw_tape_delay_process_block(td, exact_ptrs1, 1u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_chorus_process_block(ch, exact_ptrs1, 1u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_flanger_process_block(fl, exact_ptrs1, 1u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_phaser_process_block(ph, exact_ptrs1, 1u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, exact_ptrs1, 1u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);

        ISO_CHECK(daw_tape_delay_process_block(td, exact_ptrs1, 3u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_chorus_process_block(ch, exact_ptrs1, 3u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_flanger_process_block(fl, exact_ptrs1, 3u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_phaser_process_block(ph, exact_ptrs1, 3u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, exact_ptrs1, 3u, 64u) == DAW_TFX_ERR_SHAPE_MISMATCH);

        /* Oversized frames (> MAX_BLOCK_FRAMES) on 1-element buffers rejected before scan */
        ISO_CHECK(daw_tape_delay_process_block(td, one_ptrs, 2u, DAW_TFX_MAX_BLOCK_FRAMES + 1u) ==
                  DAW_TFX_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(daw_chorus_process_block(ch, one_ptrs, 2u, DAW_TFX_MAX_BLOCK_FRAMES + 1u) ==
                  DAW_TFX_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(daw_flanger_process_block(fl, one_ptrs, 2u, DAW_TFX_MAX_BLOCK_FRAMES + 1u) ==
                  DAW_TFX_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(daw_phaser_process_block(ph, one_ptrs, 2u, DAW_TFX_MAX_BLOCK_FRAMES + 1u) ==
                  DAW_TFX_ERR_LIMIT_EXCEEDED);
        ISO_CHECK(daw_fdn_reverb_process_block(rv, one_ptrs, 2u, DAW_TFX_MAX_BLOCK_FRAMES + 1u) ==
                  DAW_TFX_ERR_LIMIT_EXCEEDED);

        free(exact_ptrs1);
        free(one_l);
        free(one_r);
    }

    daw_tape_delay_destroy(&td);
    daw_chorus_destroy(&ch);
    daw_flanger_destroy(&fl);
    daw_phaser_destroy(&ph);
    daw_fdn_reverb_destroy(&rv);
}

static void test_hostile_cwe_190_681_extreme_finite_and_ftz(void) {
    size_t out_samples = 0u;
    const double sr = 48000.0;
    daw_tape_delay_config_t dcfg = daw_tape_delay_default_config();
    daw_tape_delay_t *delay = NULL;
    daw_tape_delay_t *delay_sat = NULL;
    daw_chorus_t *chorus = NULL;
    daw_flanger_t *flanger = NULL;
    daw_phaser_t *phaser = NULL;
    daw_fdn_reverb_t *reverb = NULL;

    ISO_CHECK(daw_tfx_seconds_to_samples_checked(1.0e305, 384000.0, &out_samples) ==
              DAW_TFX_ERR_CHECKED_OVERFLOW);

    /* Subnormals and -0.0 flush strictly to +0.0 */
    {
        double dl[4] = { -0.0, 1.0e-35, -1.0e-320, 0.0 };
        double dr[4] = { 1.0e-31, -1.0e-40, -0.0, 0.0 };
        double *ptrs[2];
        size_t i;
        ptrs[0] = dl;
        ptrs[1] = dr;
        ISO_CHECK(daw_tape_delay_create(sr, 2u, &dcfg, &delay) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_process_block(delay, ptrs, 2u, 4u) == DAW_TFX_OK);
        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(dbl_to_bits(dl[i]) == dbl_to_bits(0.0));
            ISO_CHECK(dbl_to_bits(dr[i]) == dbl_to_bits(0.0));
        }
        daw_tape_delay_destroy(&delay);
    }

    /* Extreme finite samples (DBL_MAX, 1e250, 1e155) remain finite */
    {
        double tl[4] = { DBL_MAX, -DBL_MAX, 1.0e250, -1.0e155 };
        double tr[4] = { -DBL_MAX, DBL_MAX, -1.0e250, 1.0e155 };
        double *ptrs[2];
        size_t i;
        ptrs[0] = tl;
        ptrs[1] = tr;
        dcfg.mode = DAW_DELAY_PING_PONG;
        dcfg.delay_seconds = 0.001;
        dcfg.feedback = 0.995;
        dcfg.saturation_drive = 1.0;
        dcfg.mix = 0.5;
        ISO_CHECK(daw_tape_delay_create(sr, 2u, &dcfg, &delay_sat) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_process_block(delay_sat, ptrs, 2u, 4u) == DAW_TFX_OK);
        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(td_isfinite(tl[i]));
            ISO_CHECK(td_isfinite(tr[i]));
        }
        daw_tape_delay_destroy(&delay_sat);
    }
    {
        daw_chorus_config_t ccfg = daw_chorus_default_config();
        double cl[4] = { DBL_MAX, -DBL_MAX, 1.0e250, 0.0 };
        double cr[4] = { -DBL_MAX, DBL_MAX, -1.0e250, 0.0 };
        double *ptrs[2];
        size_t i;
        ptrs[0] = cl;
        ptrs[1] = cr;
        ccfg.voices = DAW_TFX_MAX_VOICES;
        ccfg.feedback = 0.0;
        ccfg.mix = 0.5;
        ISO_CHECK(daw_chorus_create(sr, 2u, &ccfg, &chorus) == DAW_TFX_OK);
        ISO_CHECK(daw_chorus_process_block(chorus, ptrs, 2u, 4u) == DAW_TFX_OK);
        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(td_isfinite(cl[i]));
            ISO_CHECK(td_isfinite(cr[i]));
        }
        daw_chorus_destroy(&chorus);
    }
    {
        daw_flanger_config_t fcfg = daw_flanger_default_config();
        double fl[4] = { DBL_MAX, -DBL_MAX, 1.0e250, 0.0 };
        double fr[4] = { -DBL_MAX, DBL_MAX, -1.0e250, 0.0 };
        double *ptrs[2];
        size_t i;
        ptrs[0] = fl;
        ptrs[1] = fr;
        fcfg.feedback = 0.0;
        fcfg.mix = 0.7;
        ISO_CHECK(daw_flanger_create(sr, 2u, &fcfg, &flanger) == DAW_TFX_OK);
        ISO_CHECK(daw_flanger_process_block(flanger, ptrs, 2u, 4u) == DAW_TFX_OK);
        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(td_isfinite(fl[i]));
            ISO_CHECK(td_isfinite(fr[i]));
        }
        daw_flanger_destroy(&flanger);
    }
    {
        daw_phaser_config_t pcfg = daw_phaser_default_config();
        double pl[4] = { 1.0e155, -1.0e155, 1.0e250, -1.0e250 };
        double pr[4] = { -1.0e155, 1.0e155, -1.0e250, 1.0e250 };
        double *ptrs[2];
        size_t i;
        ptrs[0] = pl;
        ptrs[1] = pr;
        pcfg.stages = DAW_TFX_MAX_STAGES;
        pcfg.feedback = 0.995;
        ISO_CHECK(daw_phaser_create(sr, 2u, &pcfg, &phaser) == DAW_TFX_OK);
        ISO_CHECK(daw_phaser_process_block(phaser, ptrs, 2u, 4u) == DAW_TFX_OK);
        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(td_isfinite(pl[i]));
            ISO_CHECK(td_isfinite(pr[i]));
        }
        daw_phaser_destroy(&phaser);
    }
    {
        daw_fdn_reverb_config_t rcfg = daw_fdn_reverb_default_config();
        double rl[4] = { 1.0e155, -1.0e155, 1.0e250, -1.0e250 };
        double rr[4] = { -1.0e155, 1.0e155, -1.0e250, 1.0e250 };
        double *ptrs[2];
        size_t i;
        ptrs[0] = rl;
        ptrs[1] = rr;
        rcfg.matrix = DAW_FDN_HOUSEHOLDER;
        ISO_CHECK(daw_fdn_reverb_create(sr, 2u, &rcfg, &reverb) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_process_block(reverb, ptrs, 2u, 4u) == DAW_TFX_OK);
        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(td_isfinite(rl[i]));
            ISO_CHECK(td_isfinite(rr[i]));
        }
        daw_fdn_reverb_destroy(&reverb);
    }
}

static void test_hostile_transactional_atomicity_and_regressions(void) {
    const double sr = 48000.0;
    daw_tape_delay_config_t dcfg = daw_tape_delay_default_config();
    daw_chorus_config_t ccfg = daw_chorus_default_config();
    daw_flanger_config_t fcfg = daw_flanger_default_config();
    daw_phaser_config_t pcfg = daw_phaser_default_config();
    daw_fdn_reverb_config_t rcfg = daw_fdn_reverb_default_config();

    daw_tape_delay_t *td = NULL;
    daw_tape_delay_t *td_orig = NULL;
    daw_chorus_t *ch = NULL;
    daw_chorus_t *ch_orig = NULL;
    daw_flanger_t *fl = NULL;
    daw_flanger_t *fl_orig = NULL;
    daw_phaser_t *ph = NULL;
    daw_phaser_t *ph_orig = NULL;
    daw_fdn_reverb_t *rv = NULL;
    daw_fdn_reverb_t *rv_orig = NULL;

    double l[4] = { 0.25, 0.5, 0.75, 1.0 };
    double r[4];
    double *ptrs[2];
    r[0] = 0.25; r[1] = 0.5; r[2] = 0.75; r[3] = make_nan();
    ptrs[0] = l;
    ptrs[1] = r;

    ISO_CHECK(daw_tape_delay_create(sr, 2u, &dcfg, &td) == DAW_TFX_OK);
    ISO_CHECK(daw_tape_delay_clone(td, &td_orig) == DAW_TFX_OK);
    ISO_CHECK(daw_tape_delay_process_block(td, ptrs, 2u, 4u) == DAW_TFX_ERR_NON_FINITE_INPUT);
    ISO_CHECK(l[0] == 0.25 && l[1] == 0.5 && l[2] == 0.75 && l[3] == 1.0);
    ISO_CHECK(r[0] == 0.25 && r[1] == 0.5 && r[2] == 0.75 && (r[3] != r[3]));
    ISO_CHECK(daw_tape_delay_equals(td, td_orig));

    ISO_CHECK(daw_chorus_create(sr, 2u, &ccfg, &ch) == DAW_TFX_OK);
    ISO_CHECK(daw_chorus_clone(ch, &ch_orig) == DAW_TFX_OK);
    ISO_CHECK(daw_chorus_process_block(ch, ptrs, 2u, 4u) == DAW_TFX_ERR_NON_FINITE_INPUT);
    ISO_CHECK(daw_chorus_equals(ch, ch_orig));

    ISO_CHECK(daw_flanger_create(sr, 2u, &fcfg, &fl) == DAW_TFX_OK);
    ISO_CHECK(daw_flanger_clone(fl, &fl_orig) == DAW_TFX_OK);
    ISO_CHECK(daw_flanger_process_block(fl, ptrs, 2u, 4u) == DAW_TFX_ERR_NON_FINITE_INPUT);
    ISO_CHECK(daw_flanger_equals(fl, fl_orig));

    ISO_CHECK(daw_phaser_create(sr, 2u, &pcfg, &ph) == DAW_TFX_OK);
    ISO_CHECK(daw_phaser_clone(ph, &ph_orig) == DAW_TFX_OK);
    ISO_CHECK(daw_phaser_process_block(ph, ptrs, 2u, 4u) == DAW_TFX_ERR_NON_FINITE_INPUT);
    ISO_CHECK(daw_phaser_equals(ph, ph_orig));

    ISO_CHECK(daw_fdn_reverb_create(sr, 2u, &rcfg, &rv) == DAW_TFX_OK);
    ISO_CHECK(daw_fdn_reverb_clone(rv, &rv_orig) == DAW_TFX_OK);
    ISO_CHECK(daw_fdn_reverb_process_block(rv, ptrs, 2u, 4u) == DAW_TFX_ERR_NON_FINITE_INPUT);
    ISO_CHECK(daw_fdn_reverb_equals(rv, rv_orig));

    daw_tape_delay_destroy(&td); daw_tape_delay_destroy(&td_orig);
    daw_chorus_destroy(&ch); daw_chorus_destroy(&ch_orig);
    daw_flanger_destroy(&fl); daw_flanger_destroy(&fl_orig);
    daw_phaser_destroy(&ph); daw_phaser_destroy(&ph_orig);
    daw_fdn_reverb_destroy(&rv); daw_fdn_reverb_destroy(&rv_orig);

    /* Mid-block NonFiniteOutput rollback + subsequent matching block */
    {
        daw_tape_delay_config_t lc = daw_tape_delay_default_config();
        daw_tape_delay_t *lin = NULL;
        daw_tape_delay_t *snap = NULL;
        double seed[4] = { 0.1, 0.2, 0.3, 0.4 };
        double ov[6] = { 0.25, DBL_MAX, DBL_MAX, DBL_MAX, DBL_MAX, DBL_MAX };
        double a[4] = { 0.1, -0.2, 0.3, -0.4 };
        double b[4] = { 0.1, -0.2, 0.3, -0.4 };
        double *sp[1];
        double *op[1];
        double *ap[1];
        double *bp[1];
        daw_tfx_error_t res;

        lc.delay_seconds = 0.002;
        lc.feedback = 0.995;
        lc.has_damping_hz = 1;
        lc.damping_hz = 450.0;
        lc.wow_flutter_depth_ms = 0.0;
        lc.saturation_drive = 0.0;
        lc.mix = 1.0;

        ISO_CHECK(daw_tape_delay_create(1000.0, 1u, &lc, &lin) == DAW_TFX_OK);
        sp[0] = seed;
        ISO_CHECK(daw_tape_delay_process_block(lin, sp, 1u, 4u) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_clone(lin, &snap) == DAW_TFX_OK);

        op[0] = ov;
        res = daw_tape_delay_process_block(lin, op, 1u, 6u);
        if (res != DAW_TFX_OK) {
            ISO_CHECK(res == DAW_TFX_ERR_NON_FINITE_OUTPUT);
            ISO_CHECK(ov[0] == 0.25);
            ISO_CHECK(daw_tape_delay_equals(lin, snap));
        }
        ap[0] = a;
        bp[0] = b;
        ISO_CHECK(daw_tape_delay_process_block(lin, ap, 1u, 4u) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_process_block(snap, bp, 1u, 4u) == DAW_TFX_OK);
        ISO_CHECK_MEM_EQ(a, b, sizeof(a));
        daw_tape_delay_destroy(&lin);
        daw_tape_delay_destroy(&snap);
    }

    /* Full MAX_DELAY_SECONDS (10.0 s) PingPong zero-input decay across 48,000 frames */
    {
        daw_tape_delay_config_t pc = daw_tape_delay_default_config();
        daw_tape_delay_t *d_ping = NULL;
        double p_l[1] = { 1.0 };
        double p_r[1] = { 0.0 };
        double *pp[2];
        double **zbuf = alloc_ch_buffers(2u, 48000u);
        double initial_e;
        double final_e;

        pc.mode = DAW_DELAY_PING_PONG;
        pc.delay_seconds = 0.005;
        pc.feedback = 0.995;
        pc.wow_flutter_depth_ms = 0.0;
        pc.saturation_drive = 0.0;
        pc.mix = 1.0;

        ISO_CHECK(daw_tape_delay_create_with_max_delay(48000.0, 2u, DAW_TFX_MAX_DELAY_SECONDS,
                                                       &pc, &d_ping) == DAW_TFX_OK);
        pp[0] = p_l; pp[1] = p_r;
        ISO_CHECK(daw_tape_delay_process_block(d_ping, pp, 2u, 1u) == DAW_TFX_OK);
        initial_e = daw_tape_delay_total_energy_sq(d_ping);
        ISO_CHECK(daw_tape_delay_process_block(d_ping, zbuf, 2u, 48000u) == DAW_TFX_OK);
        final_e = daw_tape_delay_total_energy_sq(d_ping);
        ISO_CHECK(final_e < initial_e);

        daw_tape_delay_destroy(&d_ping);
        free_ch_buffers(zbuf, 2u);
    }

    /* Energy clamp + sub-FTZ flush + FdnReverb low-SR line_gains FTZ */
    {
        daw_tape_delay_t *dh = NULL;
        daw_tape_delay_t *dt = NULL;
        daw_fdn_reverb_t *rh = NULL;
        daw_fdn_reverb_t *rt = NULL;
        double xh = 1.0e200;
        double xt = 1.0e-20;
        double *ph_arr[1];
        double *pt_arr[1];
        double eh;
        double reh;
        daw_fdn_reverb_config_t rc0 = daw_fdn_reverb_default_config();
        const double rt60s[2] = { 0.05, 0.185 };
        size_t k;

        rc0.pre_delay_ms = 0.0;
        ISO_CHECK(daw_tape_delay_create(48000.0, 1u, &dcfg, &dh) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_create(48000.0, 1u, &dcfg, &dt) == DAW_TFX_OK);
        ph_arr[0] = &xh;
        pt_arr[0] = &xt;
        ISO_CHECK(daw_tape_delay_process_block(dh, ph_arr, 1u, 1u) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_process_block(dt, pt_arr, 1u, 1u) == DAW_TFX_OK);
        eh = daw_tape_delay_total_energy_sq(dh);
        ISO_CHECK(td_isfinite(eh) && eh <= DBL_MAX);
        ISO_CHECK(dbl_to_bits(daw_tape_delay_total_energy_sq(dt)) == dbl_to_bits(0.0));

        xh = 1.0e200;
        xt = 1.0e-20;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 1u, &rc0, &rh) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 1u, &rc0, &rt) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_process_block(rh, ph_arr, 1u, 1u) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_process_block(rt, pt_arr, 1u, 1u) == DAW_TFX_OK);
        reh = daw_fdn_reverb_tank_energy(rh);
        ISO_CHECK(td_isfinite(reh) && reh <= DBL_MAX);
        ISO_CHECK(dbl_to_bits(daw_fdn_reverb_tank_energy(rt)) == dbl_to_bits(0.0));

        daw_tape_delay_destroy(&dh);
        daw_tape_delay_destroy(&dt);
        daw_fdn_reverb_destroy(&rh);
        daw_fdn_reverb_destroy(&rt);

        for (k = 0u; k < 2u; ++k) {
            daw_fdn_reverb_config_t lc = daw_fdn_reverb_default_config();
            daw_fdn_reverb_t *rlow = NULL;
            double gains[DAW_TFX_FDN_CHANNELS];
            size_t i;
            lc.rt60_seconds = rt60s[k];
            ISO_CHECK(daw_fdn_reverb_create(1.0, 2u, &lc, &rlow) == DAW_TFX_OK);
            ISO_CHECK(daw_fdn_reverb_line_gains(rlow, gains) == DAW_TFX_OK);
            for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
                ISO_CHECK(gains[i] >= 0.0 && gains[i] < 1.0);
                ISO_CHECK(gains[i] == 0.0 || gains[i] >= DAW_TFX_SUBNORMAL_THRESHOLD);
                ISO_CHECK(!td_is_subnormal_hw(gains[i]));
            }
            daw_fdn_reverb_destroy(&rlow);
        }
    }

    /* CWE-908: struct padding (0xAA vs 0x55), -0.0 vs +0.0, truthy flags, disabled optionals */
    {
        daw_tape_delay_config_t dc1;
        daw_tape_delay_config_t dc2;
        daw_tape_delay_config_t dc_out;
        daw_tape_delay_t *d1 = NULL;
        daw_tape_delay_t *d2 = NULL;

        memset(&dc1, 0xAA, sizeof(dc1));
        memset(&dc2, 0x55, sizeof(dc2));
        dc1.mode = DAW_DELAY_STEREO;
        dc1.delay_seconds = 0.0;
        dc1.has_right_delay_seconds = 0;
        dc1.right_delay_seconds = 0.123;
        dc1.feedback = 0.0;
        dc1.has_damping_hz = 0;
        dc1.damping_hz = 1234.0;
        dc1.wow_flutter_rate_hz = 0.0;
        dc1.wow_flutter_depth_ms = 0.0;
        dc1.saturation_drive = 0.0;
        dc1.mix = 0.0;

        dc2.mode = DAW_DELAY_STEREO;
        dc2.delay_seconds = -0.0;
        dc2.has_right_delay_seconds = 0;
        dc2.right_delay_seconds = 9.876;
        dc2.feedback = -0.0;
        dc2.has_damping_hz = 0;
        dc2.damping_hz = 5678.0;
        dc2.wow_flutter_rate_hz = -0.0;
        dc2.wow_flutter_depth_ms = -0.0;
        dc2.saturation_drive = -0.0;
        dc2.mix = -0.0;

        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &dc1, &d1) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_create(48000.0, 2u, &dc2, &d2) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_equals(d1, d2) == 1);
        ISO_CHECK(daw_tape_delay_get_config(d2, &dc_out) == DAW_TFX_OK);
        ISO_CHECK(dbl_to_bits(dc_out.delay_seconds) == dbl_to_bits(0.0));
        ISO_CHECK(dbl_to_bits(dc_out.right_delay_seconds) == dbl_to_bits(0.0));
        ISO_CHECK(dbl_to_bits(dc_out.damping_hz) == dbl_to_bits(0.0));

        /* Enabled optional flags with differing truthy values (1 vs 2) */
        dc1.has_right_delay_seconds = 1;
        dc1.right_delay_seconds = 0.25;
        dc1.has_damping_hz = 1;
        dc1.damping_hz = 4000.0;
        dc2.has_right_delay_seconds = 2;
        dc2.right_delay_seconds = 0.25;
        dc2.has_damping_hz = 2;
        dc2.damping_hz = 4000.0;
        ISO_CHECK(daw_tape_delay_set_config(d1, &dc1) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_set_config(d2, &dc2) == DAW_TFX_OK);
        ISO_CHECK(daw_tape_delay_equals(d1, d2) == 1);
        ISO_CHECK(daw_tape_delay_get_config(d2, &dc_out) == DAW_TFX_OK);
        ISO_CHECK(dc_out.has_right_delay_seconds == 1);
        ISO_CHECK(dc_out.has_damping_hz == 1);
        daw_tape_delay_destroy(&d1);
        daw_tape_delay_destroy(&d2);
    }
    {
        daw_chorus_config_t cc1;
        daw_chorus_config_t cc2;
        daw_chorus_t *c1 = NULL;
        daw_chorus_t *c2 = NULL;
        memset(&cc1, 0xAA, sizeof(cc1));
        memset(&cc2, 0x55, sizeof(cc2));
        cc1.voices = 2u; cc1.rate_hz = 0.0; cc1.base_delay_ms = 0.0; cc1.depth_ms = 0.0;
        cc1.phase_spread = 0.0; cc1.feedback = 0.0; cc1.mix = 0.0;
        cc2.voices = 2u; cc2.rate_hz = -0.0; cc2.base_delay_ms = -0.0; cc2.depth_ms = -0.0;
        cc2.phase_spread = -0.0; cc2.feedback = -0.0; cc2.mix = -0.0;
        ISO_CHECK(daw_chorus_create(48000.0, 2u, &cc1, &c1) == DAW_TFX_OK);
        ISO_CHECK(daw_chorus_create(48000.0, 2u, &cc2, &c2) == DAW_TFX_OK);
        ISO_CHECK(daw_chorus_equals(c1, c2) == 1);
        daw_chorus_destroy(&c1);
        daw_chorus_destroy(&c2);
    }
    {
        daw_flanger_config_t fc1;
        daw_flanger_config_t fc2;
        daw_flanger_config_t fc_out;
        daw_flanger_t *f1 = NULL;
        daw_flanger_t *f2 = NULL;
        memset(&fc1, 0xAA, sizeof(fc1));
        memset(&fc2, 0x55, sizeof(fc2));
        fc1.center_delay_ms = 3.0; fc1.depth_ms = 0.0; fc1.rate_hz = 0.0;
        fc1.feedback = 0.0; fc1.phase_spread = 0.8; fc1.invert = 1; fc1.mix = 0.5;
        fc2.center_delay_ms = 3.0; fc2.depth_ms = -0.0; fc2.rate_hz = -0.0;
        fc2.feedback = -0.0; fc2.phase_spread = 0.8; fc2.invert = 2; fc2.mix = 0.5;
        ISO_CHECK(daw_flanger_create(48000.0, 3u, &fc1, &f1) == DAW_TFX_OK);
        ISO_CHECK(daw_flanger_create(48000.0, 3u, &fc2, &f2) == DAW_TFX_OK);
        ISO_CHECK(daw_flanger_equals(f1, f2) == 1);
        ISO_CHECK(daw_flanger_get_config(f2, &fc_out) == DAW_TFX_OK);
        ISO_CHECK(fc_out.invert == 1);

        /* Flanger current_relative_delay_samples FTZ and -0.0 canonicalization */
        {
            double rel = -1.0;
            size_t c;
            for (c = 0u; c < 3u; ++c) {
                ISO_CHECK(daw_flanger_current_relative_delay_samples(f1, c, &rel) == DAW_TFX_OK);
                ISO_CHECK(dbl_to_bits(rel) == dbl_to_bits(0.0));
            }
        }
        daw_flanger_destroy(&f1);
        daw_flanger_destroy(&f2);

        fc1.depth_ms = 1.0e-30;
        ISO_CHECK(daw_flanger_create(1.0, 3u, &fc1, &f1) == DAW_TFX_OK);
        {
            double rel = -1.0;
            size_t c;
            for (c = 0u; c < 3u; ++c) {
                ISO_CHECK(daw_flanger_current_relative_delay_samples(f1, c, &rel) == DAW_TFX_OK);
                check_hygienic(rel);
                ISO_CHECK(dbl_to_bits(rel) == dbl_to_bits(0.0));
            }
        }
        daw_flanger_destroy(&f1);
    }
    {
        daw_phaser_config_t pc1;
        daw_phaser_config_t pc2;
        daw_phaser_t *p1 = NULL;
        daw_phaser_t *p2 = NULL;
        memset(&pc1, 0xAA, sizeof(pc1));
        memset(&pc2, 0x55, sizeof(pc2));
        pc1.stages = 4u; pc1.min_freq_hz = 250.0; pc1.max_freq_hz = 2400.0;
        pc1.rate_hz = 0.0; pc1.feedback = 0.0; pc1.phase_spread = 0.0; pc1.mix = 0.0;
        pc2.stages = 4u; pc2.min_freq_hz = 250.0; pc2.max_freq_hz = 2400.0;
        pc2.rate_hz = -0.0; pc2.feedback = -0.0; pc2.phase_spread = -0.0; pc2.mix = -0.0;
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &pc1, &p1) == DAW_TFX_OK);
        ISO_CHECK(daw_phaser_create(48000.0, 2u, &pc2, &p2) == DAW_TFX_OK);
        ISO_CHECK(daw_phaser_equals(p1, p2) == 1);
        daw_phaser_destroy(&p1);
        daw_phaser_destroy(&p2);
    }
    {
        daw_fdn_reverb_config_t rc1;
        daw_fdn_reverb_config_t rc2;
        daw_fdn_reverb_t *r1 = NULL;
        daw_fdn_reverb_t *r2 = NULL;
        memset(&rc1, 0xAA, sizeof(rc1));
        memset(&rc2, 0x55, sizeof(rc2));
        rc1.matrix = DAW_FDN_HADAMARD; rc1.rt60_seconds = 1.8; rc1.room_size = 1.0;
        rc1.has_damping_hz = 0; rc1.damping_hz = 1111.0; rc1.pre_delay_ms = 0.0; rc1.mix = 0.0;
        rc2.matrix = DAW_FDN_HADAMARD; rc2.rt60_seconds = 1.8; rc2.room_size = 1.0;
        rc2.has_damping_hz = 0; rc2.damping_hz = 9999.0; rc2.pre_delay_ms = -0.0; rc2.mix = -0.0;
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &rc1, &r1) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_create(48000.0, 2u, &rc2, &r2) == DAW_TFX_OK);
        ISO_CHECK(daw_fdn_reverb_equals(r1, r2) == 1);
        daw_fdn_reverb_destroy(&r1);
        daw_fdn_reverb_destroy(&r2);
    }
}

/* ================================================================== */
/* SplitMix64 Property-Based Tests                                    */
/* ================================================================== */

static void test_pbt_suite(void) {
    /* 1. TapeDelay PBT */
    {
        splitmix64_t rng = { UINT64_C(0xDA06000100020003) };
        size_t iter;
        for (iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
            int ping_pong = sm64_bounded(&rng, 2u) == 1u;
            size_t ch = ping_pong ? 2u : (1u + (size_t)sm64_bounded(&rng, 3u));
            daw_tape_delay_config_t cfg = daw_tape_delay_default_config();
            daw_tape_delay_t *td = NULL;
            size_t frames = 64u + (size_t)sm64_bounded(&rng, 128u);
            double **buf = alloc_ch_buffers(ch, frames);
            size_t c;
            size_t f;

            cfg.mode = ping_pong ? DAW_DELAY_PING_PONG : DAW_DELAY_STEREO;
            cfg.delay_seconds = 0.002 + sm64_unit(&rng) * 0.04;
            if (sm64_bounded(&rng, 2u) == 1u) {
                cfg.has_right_delay_seconds = 1;
                cfg.right_delay_seconds = 0.002 + sm64_unit(&rng) * 0.04;
            }
            cfg.feedback = sm64_bipolar(&rng) * 0.995;
            if (cfg.feedback > 0.995) cfg.feedback = 0.995;
            if (cfg.feedback < -0.995) cfg.feedback = -0.995;
            cfg.has_damping_hz = 1;
            cfg.damping_hz = 200.0 + sm64_unit(&rng) * (0.45 * sr - 200.0);
            cfg.wow_flutter_rate_hz = sm64_unit(&rng) * 10.0;
            cfg.wow_flutter_depth_ms = sm64_unit(&rng) * 5.0;
            cfg.saturation_drive = sm64_unit(&rng) * 4.0;
            cfg.mix = sm64_unit(&rng);

            ISO_CHECK(daw_tape_delay_create(sr, ch, &cfg, &td) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    buf[c][f] = sm64_bipolar(&rng) * 2.0;
                }
            }
            ISO_CHECK(daw_tape_delay_process_block(td, buf, ch, frames) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    check_hygienic(buf[c][f]);
                }
            }
            daw_tape_delay_destroy(&td);
            free_ch_buffers(buf, ch);
        }
    }

    /* 2. Chorus PBT */
    {
        splitmix64_t rng = { UINT64_C(0xDA06111122223333) };
        size_t iter;
        for (iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
            size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
            size_t voices = 1u + (size_t)sm64_bounded(&rng, DAW_TFX_MAX_VOICES);
            daw_chorus_config_t cfg = daw_chorus_default_config();
            daw_chorus_t *chorus = NULL;
            size_t frames = 64u + (size_t)sm64_bounded(&rng, 128u);
            double **buf = alloc_ch_buffers(ch, frames);
            size_t c;
            size_t f;

            cfg.voices = voices;
            cfg.rate_hz = sm64_unit(&rng) * 12.0;
            cfg.base_delay_ms = 0.5 + sm64_unit(&rng) * 25.0;
            cfg.depth_ms = sm64_unit(&rng) * 15.0;
            cfg.phase_spread = sm64_unit(&rng);
            cfg.feedback = sm64_bipolar(&rng) * 0.9;
            cfg.mix = sm64_unit(&rng);

            ISO_CHECK(daw_chorus_create(sr, ch, &cfg, &chorus) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    buf[c][f] = sm64_bipolar(&rng);
                }
            }
            ISO_CHECK(daw_chorus_process_block(chorus, buf, ch, frames) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    check_hygienic(buf[c][f]);
                }
            }
            daw_chorus_destroy(&chorus);
            free_ch_buffers(buf, ch);
        }
    }

    /* 3. ThroughZeroFlanger PBT */
    {
        splitmix64_t rng = { UINT64_C(0xDA06444455556666) };
        size_t iter;
        for (iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
            size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
            double center_ms = 0.5 + sm64_unit(&rng) * 20.0;
            double depth_ms = sm64_unit(&rng) * center_ms;
            daw_flanger_config_t cfg = daw_flanger_default_config();
            daw_flanger_t *fl = NULL;
            size_t frames = 64u + (size_t)sm64_bounded(&rng, 128u);
            double **buf = alloc_ch_buffers(ch, frames);
            double max_rel = depth_ms * 0.001 * sr + 1.0e-9;
            size_t c;
            size_t f;

            cfg.center_delay_ms = center_ms;
            cfg.depth_ms = depth_ms;
            cfg.rate_hz = sm64_unit(&rng) * 10.0;
            cfg.feedback = sm64_bipolar(&rng) * 0.95;
            cfg.phase_spread = sm64_unit(&rng);
            cfg.invert = (int)sm64_bounded(&rng, 2u);
            cfg.mix = sm64_unit(&rng);

            ISO_CHECK(daw_flanger_create(sr, ch, &cfg, &fl) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    buf[c][f] = sm64_bipolar(&rng);
                }
            }
            ISO_CHECK(daw_flanger_process_block(fl, buf, ch, frames) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                double rel = 0.0;
                for (f = 0u; f < frames; ++f) {
                    check_hygienic(buf[c][f]);
                }
                ISO_CHECK(daw_flanger_current_relative_delay_samples(fl, c, &rel) == DAW_TFX_OK);
                ISO_CHECK(td_abs(rel) <= max_rel);
            }
            daw_flanger_destroy(&fl);
            free_ch_buffers(buf, ch);
        }
    }

    /* 4. Phaser PBT */
    {
        splitmix64_t rng = { UINT64_C(0xDA06777788889999) };
        size_t iter;
        for (iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
            size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
            size_t stages = 1u + (size_t)sm64_bounded(&rng, DAW_TFX_MAX_STAGES);
            double f_a = 20.0 + sm64_unit(&rng) * (0.45 * sr - 20.0);
            double f_b = 20.0 + sm64_unit(&rng) * (0.45 * sr - 20.0);
            daw_phaser_config_t cfg = daw_phaser_default_config();
            daw_phaser_t *ph = NULL;
            size_t frames = 256u;
            double **buf = alloc_ch_buffers(ch, frames);
            size_t c;
            size_t f;

            cfg.stages = stages;
            cfg.min_freq_hz = f_a < f_b ? f_a : f_b;
            cfg.max_freq_hz = f_a > f_b ? f_a : f_b;
            cfg.rate_hz = sm64_unit(&rng) * 12.0;
            cfg.feedback = sm64_bipolar(&rng) * 0.995;
            cfg.phase_spread = sm64_unit(&rng);
            cfg.mix = sm64_unit(&rng);

            ISO_CHECK(daw_phaser_create(sr, ch, &cfg, &ph) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    buf[c][f] = sm64_bipolar(&rng);
                }
            }
            ISO_CHECK(daw_phaser_process_block(ph, buf, ch, frames) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    check_hygienic(buf[c][f]);
                    ISO_CHECK(td_abs(buf[c][f]) < 500.0);
                }
            }
            daw_phaser_destroy(&ph);
            free_ch_buffers(buf, ch);
        }
    }

    /* 5. FdnReverb PBT */
    {
        splitmix64_t rng = { UINT64_C(0xDA06AAAABBBBCCCC) };
        size_t iter;
        for (iter = 0u; iter < 30u; ++iter) {
            double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
            size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
            daw_fdn_reverb_config_t cfg = daw_fdn_reverb_default_config();
            daw_fdn_reverb_t *rev = NULL;
            size_t lens[DAW_TFX_FDN_CHANNELS];
            double gains[DAW_TFX_FDN_CHANNELS];
            size_t frames = 128u;
            double **buf = alloc_ch_buffers(ch, frames);
            size_t flush_frames = (size_t)(25.0 * 0.001 * sr + 1.0) + 16u;
            double **flush = alloc_ch_buffers(ch, flush_frames);
            double **zeros = alloc_ch_buffers(ch, 128u);
            double prev_e;
            size_t i;
            size_t j;
            size_t c;
            size_t f;

            cfg.matrix = (sm64_bounded(&rng, 2u) == 0u) ? DAW_FDN_HADAMARD : DAW_FDN_HOUSEHOLDER;
            cfg.rt60_seconds = 0.1 + sm64_unit(&rng) * 8.0;
            cfg.room_size = 0.25 + sm64_unit(&rng) * 1.25;
            cfg.has_damping_hz = 1;
            cfg.damping_hz = 300.0 + sm64_unit(&rng) * (0.45 * sr - 300.0);
            cfg.pre_delay_ms = sm64_unit(&rng) * 25.0;
            cfg.mix = sm64_unit(&rng);

            ISO_CHECK(daw_fdn_reverb_create(sr, ch, &cfg, &rev) == DAW_TFX_OK);
            ISO_CHECK(daw_fdn_reverb_delay_lengths(rev, lens) == DAW_TFX_OK);
            ISO_CHECK(daw_fdn_reverb_line_gains(rev, gains) == DAW_TFX_OK);
            for (i = 0u; i < DAW_TFX_FDN_CHANNELS; ++i) {
                for (j = i + 1u; j < DAW_TFX_FDN_CHANNELS; ++j) {
                    ISO_CHECK(lens[i] != lens[j]);
                    ISO_CHECK_EQ_UINT(gcd_sz(lens[i], lens[j]), 1u);
                }
                ISO_CHECK(gains[i] < 1.0 && (gains[i] == 0.0 || gains[i] >= DAW_TFX_SUBNORMAL_THRESHOLD));
            }

            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    buf[c][f] = sm64_bipolar(&rng);
                }
            }
            ISO_CHECK(daw_fdn_reverb_process_block(rev, buf, ch, frames) == DAW_TFX_OK);
            for (c = 0u; c < ch; ++c) {
                for (f = 0u; f < frames; ++f) {
                    check_hygienic(buf[c][f]);
                }
            }

            ISO_CHECK(daw_fdn_reverb_process_block(rev, flush, ch, flush_frames) == DAW_TFX_OK);
            prev_e = daw_fdn_reverb_tank_energy(rev);
            for (i = 0u; i < 6u; ++i) {
                double next_e;
                for (c = 0u; c < ch; ++c) {
                    memset(zeros[c], 0, 128u * sizeof(double));
                }
                ISO_CHECK(daw_fdn_reverb_process_block(rev, zeros, ch, 128u) == DAW_TFX_OK);
                next_e = daw_fdn_reverb_tank_energy(rev);
                ISO_CHECK(next_e <= prev_e + 1.0e-11);
                prev_e = next_e;
            }

            daw_fdn_reverb_destroy(&rev);
            free_ch_buffers(buf, ch);
            free_ch_buffers(flush, ch);
            free_ch_buffers(zeros, ch);
        }
    }
}

int main(void) {
    test_tape_delay_stereo_ping_pong_and_decay();
    test_through_zero_flanger_and_cancel();
    test_chorus_and_phaser_clean();
    test_fdn_reverb_primes_and_lyapunov_decay();
    test_hostile_cwe_20_369_400_enum_and_nulls();
    test_hostile_aliasing_and_exact_heap_boundaries();
    test_hostile_cwe_190_681_extreme_finite_and_ftz();
    test_hostile_transactional_atomicity_and_regressions();
    test_pbt_suite();
    return ISO_TEST_RESULT();
}

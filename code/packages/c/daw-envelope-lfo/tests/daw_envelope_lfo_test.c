/*
 * daw_envelope_lfo_test.c — Unit, Family-1 Zero-CVE hostile, exact-length boundary,
 * and SplitMix64 PBT tests for c/daw-envelope-lfo (pure ISO C17).
 */
#include "daw_envelope_lfo.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static double d_abs_t(double x) { return x < 0.0 ? -x : x; }

static uint64_t dbl_to_bits(double x) {
    uint64_t u = 0u;
    memcpy(&u, &x, sizeof(u));
    return u;
}

static double bits_to_dbl(uint64_t u) {
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static double make_nan(void) { return bits_to_dbl(UINT64_C(0x7FF8000000000000)); }
static double make_pos_inf(void) { return bits_to_dbl(UINT64_C(0x7FF0000000000000)); }
static double make_neg_inf(void) { return bits_to_dbl(UINT64_C(0xFFF0000000000000)); }
static double make_neg_zero(void) { return bits_to_dbl(UINT64_C(0x8000000000000000)); }

typedef struct {
    uint64_t state;
} sm64_t;

static uint64_t sm64_next(sm64_t *rng) {
    uint64_t z;
    rng->state += UINT64_C(0x9e3779b97f4a7c15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}

static uint64_t sm64_bounded(sm64_t *rng, uint64_t n) {
    uint64_t threshold = (0u - n) % n;
    for (;;) {
        uint64_t x = sm64_next(rng);
        if (x >= threshold) {
            return x % n;
        }
    }
}

static double sm64_unit(sm64_t *rng) {
    return (double)(sm64_next(rng) >> 11) / 9007199254740992.0;
}

static double sm64_bipolar(sm64_t *rng) {
    return sm64_unit(rng) * 2.0 - 1.0;
}

static void assert_hygienic(double v, double lo, double hi) {
    int is_fin = (v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX);
    ISO_CHECK(is_fin);
    ISO_CHECK(v >= lo && v <= hi);
    ISO_CHECK(v == 0.0 || d_abs_t(v) >= DAW_EL_SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(make_neg_zero()));
}

static void test_dahdsr_progression_and_triggers(void) {
    daw_el_dahdsr_config_t cfg = daw_el_dahdsr_default_config();
    daw_el_dahdsr_t *env = NULL;
    double s = 0.0;

    cfg.delay_seconds = 0.2;
    cfg.attack_seconds = 0.4;
    cfg.hold_seconds = 0.2;
    cfg.decay_seconds = 0.4;
    cfg.sustain_level = 0.5;
    cfg.release_seconds = 0.4;
    cfg.attack_curve = DAW_EL_CURVE_LINEAR;
    cfg.decay_curve = DAW_EL_CURVE_LINEAR;
    cfg.release_curve = DAW_EL_CURVE_LINEAR;
    cfg.trigger_mode = DAW_EL_TRIGGER_RETRIGGER;

    ISO_CHECK_EQ_INT(daw_el_dahdsr_create(10.0, &cfg, &env), DAW_EL_OK);
    ISO_CHECK(env != NULL);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_IDLE);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.0, 1e-12);

    ISO_CHECK_EQ_INT(daw_el_dahdsr_note_on(env), DAW_EL_OK);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_DELAY);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.0, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.0, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_ATTACK);

    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.25, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.50, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.75, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 1.00, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_HOLD);

    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 1.0, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 1.0, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_DECAY);

    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.875, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.750, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.625, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.500, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_SUSTAIN);

    ISO_CHECK_EQ_INT(daw_el_dahdsr_note_off(env), DAW_EL_OK);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_RELEASE);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.375, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.250, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.125, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(env, &s), DAW_EL_OK);
    ISO_CHECK_EQ_DBL(s, 0.0, 1e-12);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(env), DAW_EL_STAGE_IDLE);

    daw_el_dahdsr_destroy(&env);
    ISO_CHECK(env == NULL);
    daw_el_dahdsr_destroy(&env); /* idempotent zero-on-free */
    ISO_CHECK(env == NULL);

    /* Legato & Steal */
    {
        daw_el_dahdsr_t *leg = NULL;
        daw_el_dahdsr_t *stl = NULL;
        double s1 = 0.0, s2 = 0.0;
        cfg.delay_seconds = 0.0;
        cfg.hold_seconds = 0.0;
        cfg.sustain_level = 0.6;
        cfg.trigger_mode = DAW_EL_TRIGGER_LEGATO;
        ISO_CHECK_EQ_INT(daw_el_dahdsr_create(10.0, &cfg, &leg), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_note_on(leg), DAW_EL_OK);
        daw_el_dahdsr_next_sample(leg, &s1);
        daw_el_dahdsr_next_sample(leg, &s1);
        ISO_CHECK_EQ_DBL(s1, 0.5, 1e-12);
        daw_el_dahdsr_note_on(leg);
        ISO_CHECK_EQ_DBL(daw_el_dahdsr_level(leg), 0.5, 1e-12);
        daw_el_dahdsr_next_sample(leg, &s2);
        ISO_CHECK_EQ_DBL(s2, 0.75, 1e-12);
        daw_el_dahdsr_note_off(leg);
        daw_el_dahdsr_next_sample(leg, &s1);
        ISO_CHECK(s1 < 0.75);
        daw_el_dahdsr_note_on(leg);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_stage(leg), DAW_EL_STAGE_ATTACK);
        daw_el_dahdsr_next_sample(leg, &s2);
        ISO_CHECK(s2 > s1);
        daw_el_dahdsr_destroy(&leg);

        cfg.trigger_mode = DAW_EL_TRIGGER_STEAL;
        ISO_CHECK_EQ_INT(daw_el_dahdsr_create(10.0, &cfg, &stl), DAW_EL_OK);
        daw_el_dahdsr_note_on(stl);
        daw_el_dahdsr_next_sample(stl, &s1);
        daw_el_dahdsr_next_sample(stl, &s1);
        daw_el_dahdsr_note_on(stl);
        daw_el_dahdsr_next_sample(stl, &s2);
        ISO_CHECK(s2 > 0.5 && s2 < 1.0);
        daw_el_dahdsr_destroy(&stl);
    }

    /* Curve ordering: exp(0.5) < lin(0.5) < log(0.5) */
    {
        double e_mid = 0.0, l_mid = 0.0, g_mid = 0.0;
        ISO_CHECK_EQ_INT(daw_el_shape_unit(0.5, DAW_EL_CURVE_EXPONENTIAL, &e_mid), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_shape_unit(0.5, DAW_EL_CURVE_LINEAR, &l_mid), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_shape_unit(0.5, DAW_EL_CURVE_LOGARITHMIC, &g_mid), DAW_EL_OK);
        ISO_CHECK(e_mid < l_mid && l_mid < g_mid);
    }
}

static void test_mseg_lfo_smoothers_and_matrix(void) {
    /* MSEG sustain + loop */
    {
        daw_el_mseg_point_t pts[4] = {
            {0.0, 0.0, DAW_EL_CURVE_LINEAR},
            {0.2, 1.0, DAW_EL_CURVE_LINEAR},
            {0.4, 0.5, DAW_EL_CURVE_LINEAR},
            {0.6, 0.0, DAW_EL_CURVE_LINEAR}
        };
        daw_el_mseg_config_t mcfg;
        daw_el_mseg_t *mseg = NULL;
        double s = 0.0;
        double block[6] = {0};
        mcfg.points = pts;
        mcfg.point_count = 4u;
        mcfg.has_sustain = 1;
        mcfg.sustain_index = 2u;
        mcfg.has_loop = 1;
        mcfg.loop_start = 1u;
        mcfg.loop_end = 2u;

        ISO_CHECK_EQ_INT(daw_el_mseg_create(10.0, &mcfg, &mseg), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mseg_note_on(mseg), DAW_EL_OK);
        ISO_CHECK(daw_el_mseg_is_active(mseg) == 1);
        daw_el_mseg_next_sample(mseg, &s); ISO_CHECK_EQ_DBL(s, 0.5, 1e-12);
        daw_el_mseg_next_sample(mseg, &s); ISO_CHECK_EQ_DBL(s, 1.0, 1e-12);
        daw_el_mseg_next_sample(mseg, &s); ISO_CHECK_EQ_DBL(s, 0.75, 1e-12);
        daw_el_mseg_next_sample(mseg, &s); ISO_CHECK_EQ_DBL(s, 0.5, 1e-12);
        daw_el_mseg_next_sample(mseg, &s); ISO_CHECK_EQ_DBL(s, 0.75, 1e-12);
        daw_el_mseg_next_sample(mseg, &s); ISO_CHECK_EQ_DBL(s, 0.5, 1e-12);
        daw_el_mseg_note_off(mseg);
        ISO_CHECK_EQ_INT(daw_el_mseg_process_block(mseg, block, 6u), DAW_EL_OK);
        ISO_CHECK(daw_el_mseg_is_active(mseg) == 0);
        ISO_CHECK_EQ_DBL(daw_el_mseg_level(mseg), 0.0, 1e-12);
        daw_el_mseg_destroy(&mseg);
        ISO_CHECK(mseg == NULL);
    }

    /* LFO tempo sync + determinism */
    {
        daw_el_lfo_config_t lcfg = daw_el_lfo_default_config();
        daw_el_lfo_t *lfo = NULL;
        double run1[64], run2[64];
        size_t i;
        lcfg.waveform = DAW_EL_LFO_SAMPLE_AND_HOLD;
        lcfg.rate.kind = DAW_EL_RATE_TEMPO_SYNC;
        lcfg.rate.bpm = 120.0;
        lcfg.rate.division = DAW_EL_DIV_QUARTER;
        lcfg.phase_offset = 0.25;
        lcfg.polarity = DAW_EL_POLARITY_UNIPOLAR;
        lcfg.seed = 42u;

        ISO_CHECK_EQ_INT(daw_el_lfo_create(100.0, &lcfg, &lfo), DAW_EL_OK);
        ISO_CHECK_EQ_DBL(daw_el_lfo_frequency_hz(lfo), 2.0, 1e-12);
        ISO_CHECK_EQ_INT(daw_el_lfo_process_block(lfo, run1, 64u), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_lfo_reset_phase(lfo), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_lfo_process_block(lfo, run2, 64u), DAW_EL_OK);
        for (i = 0u; i < 64u; ++i) {
            ISO_CHECK(run1[i] >= 0.0 && run1[i] <= 1.0);
            ISO_CHECK_EQ_DBL(run1[i], run2[i], 0.0);
        }
        daw_el_lfo_destroy(&lfo);
        ISO_CHECK(lfo == NULL);
    }

    /* Smoothers + Matrix */
    {
        daw_el_one_pole_smoother_t *op = NULL;
        daw_el_linear_ramp_smoother_t *lr = NULL;
        daw_el_mod_matrix_t *mat = NULL;
        double buf[5];
        double base[4] = {0.6, 0.2, -0.4, 0.1};
        double out[4] = {0.0, 0.0, 0.0, 0.0};
        daw_el_mod_route_t r1 = {0u, 1u, 2.0, 1};
        daw_el_mod_route_t r2 = {1u, 3u, 0.5, 0};
        daw_el_mod_route_t r3 = {2u, 3u, -0.5, 1};

        ISO_CHECK_EQ_INT(daw_el_one_pole_create(1000.0, 0.01, 0.0, &op), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_one_pole_set_target(op, 1.0), DAW_EL_OK);
        for (size_t i = 0u; i < 200u; ++i) {
            double v = 0.0;
            daw_el_one_pole_next_sample(op, &v);
            assert_hygienic(v, 0.0, 1.0);
        }
        ISO_CHECK(daw_el_one_pole_current(op) > 0.99);
        daw_el_one_pole_destroy(&op);

        ISO_CHECK_EQ_INT(daw_el_linear_ramp_create(10.0, 0.5, 0.0, &lr), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_linear_ramp_set_target(lr, 1.0), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_linear_ramp_process_block(lr, buf, 5u), DAW_EL_OK);
        ISO_CHECK_EQ_DBL(buf[0], 0.2, 1e-12);
        ISO_CHECK_EQ_DBL(buf[4], 1.0, 1e-12);
        ISO_CHECK(daw_el_linear_ramp_is_settled(lr) == 1);
        daw_el_linear_ramp_destroy(&lr);

        ISO_CHECK_EQ_INT(daw_el_mod_matrix_create(4u, &mat), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &r1), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &r2), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &r3), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, base, 4u, out, 4u), DAW_EL_OK);
        ISO_CHECK_EQ_DBL(out[0], 0.6, 1e-12);
        ISO_CHECK_EQ_DBL(out[1], 0.8, 1e-12);
        ISO_CHECK_EQ_DBL(out[2], -0.4, 1e-12);
        ISO_CHECK_EQ_DBL(out[3], 0.7, 1e-12);
        daw_el_mod_matrix_destroy(&mat);
    }
}

static void test_hostile_and_exact_boundary(void) {
    double non_finites[3];
    daw_el_dahdsr_config_t dcfg = daw_el_dahdsr_default_config();
    daw_el_dahdsr_t *env = NULL;
    daw_el_lfo_t *lfo = NULL;
    daw_el_one_pole_smoother_t *op = NULL;
    daw_el_linear_ramp_smoother_t *lr = NULL;
    daw_el_mseg_t *mseg = NULL;
    daw_el_mod_matrix_t *mat = NULL;
    double tmp = 0.0;
    size_t i;

    non_finites[0] = make_nan();
    non_finites[1] = make_pos_inf();
    non_finites[2] = make_neg_inf();

    /* CWE-476 NULL guards on all entry points */
    ISO_CHECK_EQ_INT(daw_el_flush_denormal(0.0, NULL), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_validate_sample_rate(48000.0, NULL), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_checked_sum_samples(NULL, 1u, (uint64_t *)&tmp), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_create(48000.0, NULL, &env), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_create(48000.0, &dcfg, NULL), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_dahdsr_next_sample(NULL, &tmp), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_mseg_create(48000.0, NULL, &mseg), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_lfo_create(48000.0, NULL, &lfo), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_one_pole_create(48000.0, 0.01, 0.0, NULL), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_linear_ramp_create(48000.0, 0.01, 0.0, NULL), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_mod_matrix_create(4u, NULL), DAW_EL_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(NULL, &tmp, 1u, &tmp, 1u), DAW_EL_ERR_NULL_POINTER);
    daw_el_dahdsr_destroy(NULL);
    daw_el_mseg_destroy(NULL);
    daw_el_lfo_destroy(NULL);
    daw_el_one_pole_destroy(NULL);
    daw_el_linear_ramp_destroy(NULL);
    daw_el_mod_matrix_destroy(NULL);

    /* CWE-20 non-finites & out-of-range & subnormals / -0.0 */
    for (i = 0u; i < 3u; ++i) {
        double bad = non_finites[i];
        ISO_CHECK_EQ_INT(daw_el_flush_denormal(bad, &tmp), DAW_EL_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_create(bad, &dcfg, &env), DAW_EL_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_el_one_pole_create(48000.0, 0.01, bad, &op), DAW_EL_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_el_linear_ramp_create(48000.0, bad, 0.0, &lr), DAW_EL_ERR_NON_FINITE_INPUT);
    }

    /* CWE-369 zero divisors & CWE-190 duration overflow */
    ISO_CHECK_EQ_INT(daw_el_dahdsr_create(0.0, &dcfg, &env), DAW_EL_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(daw_el_one_pole_create(1.0e-310, 0.1, 0.0, &op), DAW_EL_ERR_OUT_OF_RANGE);
    {
        uint64_t big[2] = {UINT64_MAX, 1u};
        uint64_t sum = 0u;
        ISO_CHECK_EQ_INT(daw_el_checked_sum_samples(big, 2u, &sum), DAW_EL_ERR_OUT_OF_RANGE);
    }

    /* Subnormal / -0.0 canonicalization */
    {
        double tinies[5] = {0.0, 1.0e-310, -1.0e-310, 1.0e-40, -1.0e-40};
        tinies[0] = make_neg_zero();
        for (i = 0u; i < 5u; ++i) {
            ISO_CHECK_EQ_INT(daw_el_flush_denormal(tinies[i], &tmp), DAW_EL_OK);
            ISO_CHECK(dbl_to_bits(tmp) == UINT64_C(0));
        }
    }

    /* Extreme opposite sign smoothers */
    ISO_CHECK_EQ_INT(daw_el_one_pole_create(48000.0, 0.01, -DBL_MAX, &op), DAW_EL_OK);
    ISO_CHECK_EQ_INT(daw_el_one_pole_set_target(op, DBL_MAX), DAW_EL_OK);
    ISO_CHECK_EQ_INT(daw_el_one_pole_next_sample(op, &tmp), DAW_EL_OK);
    ISO_CHECK(tmp < 0.0 && tmp >= -DBL_MAX);
    daw_el_one_pole_destroy(&op);

    ISO_CHECK_EQ_INT(daw_el_linear_ramp_create(10.0, 0.4, -DBL_MAX, &lr), DAW_EL_OK);
    ISO_CHECK_EQ_INT(daw_el_linear_ramp_set_target(lr, DBL_MAX), DAW_EL_OK);
    daw_el_linear_ramp_next_sample(lr, &tmp);
    ISO_CHECK(tmp > -DBL_MAX && tmp < 0.0);
    daw_el_linear_ramp_next_sample(lr, &tmp);
    daw_el_linear_ramp_next_sample(lr, &tmp);
    ISO_CHECK(tmp > 0.0 && tmp < DBL_MAX);
    daw_el_linear_ramp_next_sample(lr, &tmp);
    ISO_CHECK_EQ_DBL(tmp, DBL_MAX, 0.0);
    daw_el_linear_ramp_destroy(&lr);

    /* CWE-400 oversized block on heap (keeps stack frame tiny!) */
    {
        double *big_blk = (double *)calloc(DAW_EL_MAX_BLOCK_FRAMES + 1u, sizeof(double));
        ISO_CHECK(big_blk != NULL);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_create(48000.0, &dcfg, &env), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, big_blk, DAW_EL_MAX_BLOCK_FRAMES + 1u),
                         DAW_EL_ERR_LIMIT_EXCEEDED);
        /* Exact-length 0-frame call and exact-length 1-frame heap allocation (no 1-byte over-read) */
        ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, big_blk, 0u), DAW_EL_OK);
        {
            double *exact1 = (double *)malloc(sizeof(double));
            daw_el_mseg_point_t *exact1_pt = (daw_el_mseg_point_t *)malloc(sizeof(daw_el_mseg_point_t));
            daw_el_mseg_config_t oob_mcfg;
            ISO_CHECK(exact1 != NULL && exact1_pt != NULL);
            exact1[0] = 0.0;
            exact1_pt[0].time_seconds = 0.0;
            exact1_pt[0].level = 0.0;
            exact1_pt[0].curve = DAW_EL_CURVE_LINEAR;
            ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, exact1, 1u), DAW_EL_OK);
            /* Structural-before-scan on 1-element heap buffer: must not touch exact1[1..] */
            ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, exact1, DAW_EL_MAX_BLOCK_FRAMES + 1u),
                             DAW_EL_ERR_LIMIT_EXCEEDED);
            oob_mcfg.points = exact1_pt;
            oob_mcfg.point_count = DAW_EL_MAX_STAGES + 1u;
            oob_mcfg.has_sustain = 0;
            oob_mcfg.sustain_index = 0u;
            oob_mcfg.has_loop = 0;
            oob_mcfg.loop_start = 0u;
            oob_mcfg.loop_end = 0u;
            ISO_CHECK_EQ_INT(daw_el_mseg_create(48000.0, &oob_mcfg, &mseg), DAW_EL_ERR_LIMIT_EXCEEDED);
            free(exact1_pt);
            free(exact1);
        }
        daw_el_dahdsr_destroy(&env);
        free(big_blk);
    }

    /* CWE-674/835 matrix cycles, aliasing (including partial overlap), exact-length boundary, atomicity */
    {
        daw_el_mod_route_t cyc = {2u, 2u, 0.5, 1};
        daw_el_mod_route_t e01 = {0u, 1u, 0.5, 1};
        daw_el_mod_route_t e12 = {1u, 2u, 0.5, 1};
        daw_el_mod_route_t e20 = {2u, 0u, 0.5, 1};
        double *exact_base = (double *)malloc(3u * sizeof(double));
        double *exact_out = (double *)malloc(3u * sizeof(double));
        double *exact1_a = (double *)malloc(sizeof(double));
        double *exact1_b = (double *)malloc(sizeof(double));
        exact_base[0] = 0.5; exact_base[1] = 0.2; exact_base[2] = -0.1;
        exact_out[0] = 0.25; exact_out[1] = -0.75; exact_out[2] = 0.9;
        exact1_a[0] = 0.1; exact1_b[0] = 0.2;

        ISO_CHECK_EQ_INT(daw_el_mod_matrix_create(3u, &mat), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &cyc), DAW_EL_ERR_CYCLE_DETECTED);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &e01), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &e12), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &e20), DAW_EL_ERR_CYCLE_DETECTED);
        ISO_CHECK_EQ_UINT(daw_el_mod_matrix_route_count(mat), 2u);

        /* Aliasing rejection (exact & partial overlap) */
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, exact_base, 3u, exact_base, 3u),
                         DAW_EL_ERR_ALIASING);
        {
            daw_el_mod_matrix_t *mat2 = NULL;
            double *overlap_buf = (double *)calloc(4u, sizeof(double));
            ISO_CHECK_EQ_INT(daw_el_mod_matrix_create(2u, &mat2), DAW_EL_OK);
            ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat2, &overlap_buf[0], 2u, &overlap_buf[1], 2u),
                             DAW_EL_ERR_ALIASING);
            ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat2, &overlap_buf[1], 2u, &overlap_buf[0], 2u),
                             DAW_EL_ERR_ALIASING);
            free(overlap_buf);
            daw_el_mod_matrix_destroy(&mat2);
        }

        /* Structural length mismatch BEFORE scanning exact1_a/exact1_b (no OOB read) */
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, exact1_a, 1u, exact1_b, 3u),
                         DAW_EL_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, exact1_a, 4u, exact1_b, 3u),
                         DAW_EL_ERR_OUT_OF_RANGE);

        /* Atomic non-finite rejection leaves exact_out untouched */
        exact_base[2] = make_nan();
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, exact_base, 3u, exact_out, 3u),
                         DAW_EL_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_DBL(exact_out[0], 0.25, 0.0);
        ISO_CHECK_EQ_DBL(exact_out[1], -0.75, 0.0);
        ISO_CHECK_EQ_DBL(exact_out[2], 0.9, 0.0);

        exact_base[2] = -0.1;
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, exact_base, 3u, exact_out, 3u),
                         DAW_EL_OK);
        free(exact1_a);
        free(exact1_b);
        free(exact_base);
        free(exact_out);
        daw_el_mod_matrix_destroy(&mat);
    }

    /* Zero-length MSEG loop rejected */
    {
        daw_el_mseg_point_t zpts[4] = {
            {0.0, 0.0, DAW_EL_CURVE_LINEAR},
            {0.1, 1.0, DAW_EL_CURVE_LINEAR},
            {0.1, 0.5, DAW_EL_CURVE_LINEAR},
            {0.5, 0.0, DAW_EL_CURVE_LINEAR}
        };
        daw_el_mseg_config_t zcfg;
        zcfg.points = zpts;
        zcfg.point_count = 4u;
        zcfg.has_sustain = 0;
        zcfg.sustain_index = 0u;
        zcfg.has_loop = 1;
        zcfg.loop_start = 1u;
        zcfg.loop_end = 2u;
        ISO_CHECK_EQ_INT(daw_el_mseg_create(48000.0, &zcfg, &mseg),
                         DAW_EL_ERR_INVALID_LOOP_OR_SUSTAIN);
    }
}

static void test_pbt_splitmix64(void) {
    sm64_t rng;
    int iter;
    daw_el_curve_shape_t curves[3] = {
        DAW_EL_CURVE_LINEAR, DAW_EL_CURVE_EXPONENTIAL, DAW_EL_CURVE_LOGARITHMIC
    };
    daw_el_trigger_mode_t modes[3] = {
        DAW_EL_TRIGGER_RETRIGGER, DAW_EL_TRIGGER_LEGATO, DAW_EL_TRIGGER_STEAL
    };
    daw_el_lfo_waveform_t waveforms[6] = {
        DAW_EL_LFO_SINE, DAW_EL_LFO_TRIANGLE, DAW_EL_LFO_SAW_UP,
        DAW_EL_LFO_SAW_DOWN, DAW_EL_LFO_SQUARE, DAW_EL_LFO_SAMPLE_AND_HOLD
    };

    rng.state = UINT64_C(0xDA01000100020003);

    for (iter = 0; iter < 50; ++iter) {
        double sr = 100.0 + sm64_unit(&rng) * 96000.0;
        daw_el_dahdsr_config_t cfg = daw_el_dahdsr_default_config();
        daw_el_dahdsr_t *env = NULL;
        double blk[128];
        size_t i;

        cfg.delay_seconds = sm64_unit(&rng) * 0.01;
        cfg.attack_seconds = sm64_unit(&rng) * 0.02;
        cfg.hold_seconds = sm64_unit(&rng) * 0.01;
        cfg.decay_seconds = sm64_unit(&rng) * 0.02;
        cfg.sustain_level = sm64_unit(&rng);
        cfg.release_seconds = sm64_unit(&rng) * 0.02;
        cfg.attack_curve = curves[sm64_bounded(&rng, 3u)];
        cfg.decay_curve = curves[sm64_bounded(&rng, 3u)];
        cfg.release_curve = curves[sm64_bounded(&rng, 3u)];
        cfg.trigger_mode = modes[sm64_bounded(&rng, 3u)];

        ISO_CHECK_EQ_INT(daw_el_dahdsr_create(sr, &cfg, &env), DAW_EL_OK);
        daw_el_dahdsr_note_on(env);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, blk, 128u), DAW_EL_OK);
        for (i = 0u; i < 128u; ++i) assert_hygienic(blk[i], 0.0, 1.0);
        daw_el_dahdsr_note_on(env);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, blk, 128u), DAW_EL_OK);
        for (i = 0u; i < 128u; ++i) assert_hygienic(blk[i], 0.0, 1.0);
        daw_el_dahdsr_note_off(env);
        ISO_CHECK_EQ_INT(daw_el_dahdsr_process_block(env, blk, 128u), DAW_EL_OK);
        for (i = 0u; i < 128u; ++i) assert_hygienic(blk[i], 0.0, 1.0);
        daw_el_dahdsr_destroy(&env);
    }

    for (iter = 0; iter < 40; ++iter) {
        double sr = 1000.0 + sm64_unit(&rng) * 95000.0;
        daw_el_lfo_config_t lcfg = daw_el_lfo_default_config();
        daw_el_lfo_t *lfo = NULL;
        double a[64], b[64];
        double lo, hi;
        size_t i;

        lcfg.waveform = waveforms[sm64_bounded(&rng, 6u)];
        lcfg.polarity = sm64_bounded(&rng, 2u) == 0u ? DAW_EL_POLARITY_BIPOLAR : DAW_EL_POLARITY_UNIPOLAR;
        lcfg.rate.kind = DAW_EL_RATE_HZ;
        lcfg.rate.hz = sm64_unit(&rng) * 50.0;
        lcfg.phase_offset = sm64_unit(&rng);
        lcfg.seed = sm64_next(&rng);

        ISO_CHECK_EQ_INT(daw_el_lfo_create(sr, &lcfg, &lfo), DAW_EL_OK);
        ISO_CHECK_EQ_INT(daw_el_lfo_process_block(lfo, a, 64u), DAW_EL_OK);
        lo = lcfg.polarity == DAW_EL_POLARITY_BIPOLAR ? -1.0 : 0.0;
        hi = 1.0;
        for (i = 0u; i < 64u; ++i) assert_hygienic(a[i], lo, hi);
        daw_el_lfo_reset_phase(lfo);
        ISO_CHECK_EQ_INT(daw_el_lfo_process_block(lfo, b, 64u), DAW_EL_OK);
        for (i = 0u; i < 64u; ++i) ISO_CHECK_EQ_DBL(a[i], b[i], 0.0);
        daw_el_lfo_destroy(&lfo);
    }

    for (iter = 0; iter < 30; ++iter) {
        size_t n = 4u + (size_t)sm64_bounded(&rng, (uint64_t)(DAW_EL_MAX_MOD_NODES - 4u));
        daw_el_mod_matrix_t *mat = NULL;
        size_t rc = 1u + (size_t)sm64_bounded(&rng, (uint64_t)(DAW_EL_MAX_MOD_ROUTES / 2u));
        double *base = (double *)malloc(n * sizeof(double));
        double *out = (double *)malloc(n * sizeof(double));
        daw_el_mod_route_t first_r = {0u, 1u, 0.5, 1};
        daw_el_mod_route_t rev;
        size_t i;

        ISO_CHECK_EQ_INT(daw_el_mod_matrix_create(n, &mat), DAW_EL_OK);
        for (i = 0u; i < rc; ++i) {
            uint16_t a = (uint16_t)sm64_bounded(&rng, (uint64_t)(n - 1u));
            uint16_t b = (uint16_t)((size_t)a + 1u + (size_t)sm64_bounded(&rng, (uint64_t)(n - 1u - (size_t)a)));
            daw_el_mod_route_t r;
            r.source = a;
            r.target = b;
            r.depth = sm64_bipolar(&rng) * 2.0;
            r.bipolar = sm64_bounded(&rng, 2u) == 0u ? 1 : 0;
            ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &r), DAW_EL_OK);
            if (i == 0u) first_r = r;
        }
        for (i = 0u; i < n; ++i) base[i] = sm64_bipolar(&rng);
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_evaluate(mat, base, n, out, n), DAW_EL_OK);
        for (i = 0u; i < n; ++i) assert_hygienic(out[i], -1.0, 1.0);

        rev.source = first_r.target;
        rev.target = first_r.source;
        rev.depth = 0.5;
        rev.bipolar = 1;
        ISO_CHECK_EQ_INT(daw_el_mod_matrix_add_route(mat, &rev), DAW_EL_ERR_CYCLE_DETECTED);

        free(base);
        free(out);
        daw_el_mod_matrix_destroy(&mat);
    }
}

int main(void) {
    test_dahdsr_progression_and_triggers();
    test_mseg_lfo_smoothers_and_matrix();
    test_hostile_and_exact_boundary();
    test_pbt_splitmix64();
    return ISO_TEST_RESULT();
}

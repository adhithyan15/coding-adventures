/*
 * synth_subtractive_test.c — Unit, Hostile-Input, Boundary & PBT Suite (SYN01).
 */
#include "iso_test.h"
#include "synth_subtractive.h"

#include <float.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static double d_abs(double x) {
    return x < 0.0 ? -x : x;
}

static int d_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int d_is_neg_zero(double x) {
    uint64_t bits = 0u;
    if (x != 0.0) {
        return 0;
    }
    memcpy(&bits, &x, sizeof(bits));
    return (bits >> 63u) != 0u;
}

static int f_is_neg_zero(float x) {
    uint32_t bits = 0u;
    if (x != 0.0f) {
        return 0;
    }
    memcpy(&bits, &x, sizeof(bits));
    return (bits >> 31u) != 0u;
}

static uint64_t d_to_bits(double x) {
    uint64_t bits = 0u;
    memcpy(&bits, &x, sizeof(bits));
    return bits;
}

static double make_pos_inf(void) {
    volatile double z = 0.0;
    return 1.0 / z;
}

static double make_neg_inf(void) {
    volatile double z = 0.0;
    return -1.0 / z;
}

static double make_nan(void) {
    volatile double z = 0.0;
    return z / z;
}

static double pbt_range_d(syn_splitmix64_t *rng, double lo, double hi) {
    return lo + (hi - lo) * syn_splitmix64_next_unit(rng);
}

static size_t pbt_range_sz(syn_splitmix64_t *rng, size_t lo, size_t hi_inc) {
    return lo + (size_t)(syn_splitmix64_next_u64(rng) % (uint64_t)(hi_inc - lo + 1u));
}

static void test_polyblep_waveforms_and_pwm(void) {
    const double sr = 48000.0;
    const syn_osc_waveform_t wfs[6] = {
        SYN_OSC_SAW, SYN_OSC_SQUARE, SYN_OSC_TRIANGLE,
        SYN_OSC_SINE, SYN_OSC_SUB_OSC, SYN_OSC_NOISE
    };
    size_t w;
    double *buf = (double *)calloc(2400u, sizeof(double));
    double *buf2 = (double *)calloc(2400u, sizeof(double));
    ISO_CHECK(buf != NULL && buf2 != NULL);

    for (w = 0u; w < 6u; ++w) {
        syn_osc_config_t cfg = syn_osc_default_config();
        syn_osc_t *osc = NULL;
        size_t i;
        int any_nonzero = 0;

        cfg.waveform = wfs[w];
        cfg.freq_hz = 440.0;
        ISO_CHECK_EQ_INT(syn_osc_create(sr, &cfg, &osc), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_process_block(osc, buf, 1024u), SYN_OK);
        for (i = 0u; i < 1024u; ++i) {
            ISO_CHECK(d_isfinite(buf[i]) && d_abs(buf[i]) <= 1.25);
            if (d_abs(buf[i]) > 0.1) {
                any_nonzero = 1;
            }
        }
        ISO_CHECK(any_nonzero);
        syn_osc_destroy(&osc);
        ISO_CHECK(osc == NULL);
        syn_osc_destroy(&osc);
    }

    /* PWM 0.2 vs 0.8 */
    {
        syn_osc_config_t cfg_lo = syn_osc_default_config();
        syn_osc_config_t cfg_hi = syn_osc_default_config();
        syn_osc_t *osc_lo = NULL;
        syn_osc_t *osc_hi = NULL;
        double sum_lo = 0.0;
        double sum_hi = 0.0;
        size_t i;

        cfg_lo.waveform = SYN_OSC_SQUARE;
        cfg_lo.freq_hz = 200.0;
        cfg_lo.duty_cycle = 0.2;
        cfg_hi = cfg_lo;
        cfg_hi.duty_cycle = 0.8;

        ISO_CHECK_EQ_INT(syn_osc_create(sr, &cfg_lo, &osc_lo), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_create(sr, &cfg_hi, &osc_hi), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_process_block(osc_lo, buf, 2400u), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_process_block(osc_hi, buf2, 2400u), SYN_OK);
        for (i = 0u; i < 2400u; ++i) {
            sum_lo += buf[i];
            sum_hi += buf2[i];
        }
        ISO_CHECK((sum_lo / 2400.0) < -0.4);
        ISO_CHECK((sum_hi / 2400.0) > 0.4);
        syn_osc_destroy(&osc_lo);
        syn_osc_destroy(&osc_hi);
    }

    /* Unison stereo spread */
    {
        syn_osc_config_t cfg = syn_osc_default_config();
        syn_osc_t *osc = NULL;
        double diff_e = 0.0;
        size_t i;
        cfg.waveform = SYN_OSC_SAW;
        cfg.freq_hz = 220.0;
        cfg.unison_voices = 8u;
        cfg.detune_cents = 35.0;
        cfg.stereo_spread = 1.0;
        ISO_CHECK_EQ_INT(syn_osc_create(sr, &cfg, &osc), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_render_stereo_block(osc, buf, buf2, 512u), SYN_OK);
        for (i = 0u; i < 512u; ++i) {
            double d = buf[i] - buf2[i];
            diff_e += d * d;
        }
        ISO_CHECK(diff_e > 0.1);
        syn_osc_destroy(&osc);
    }

    free(buf);
    free(buf2);
}

static void test_svf_and_ladder_modes_and_decay(void) {
    const double sr = 48000.0;
    const syn_filter_mode_t modes[4] = {
        SYN_FILTER_LOWPASS, SYN_FILTER_HIGHPASS, SYN_FILTER_BANDPASS, SYN_FILTER_NOTCH
    };
    double *exc = (double *)calloc(256u, sizeof(double));
    double *out_svf = (double *)calloc(256u, sizeof(double));
    double *out_lad = (double *)calloc(256u, sizeof(double));
    size_t m;

    ISO_CHECK(exc != NULL && out_svf != NULL && out_lad != NULL);
    exc[0] = 1.0;

    for (m = 0u; m < 4u; ++m) {
        syn_svf_config_t sc = syn_svf_default_config();
        syn_ladder_config_t lc = syn_ladder_default_config();
        syn_svf_t *svf = NULL;
        syn_ladder_t *lad = NULL;
        double prev_e;
        size_t i;

        sc.mode = modes[m];
        sc.cutoff_hz = 1200.0;
        sc.resonance = 0.9;
        sc.drive = 2.0;
        lc.mode = modes[m];
        lc.cutoff_hz = 1200.0;
        lc.resonance = 0.9;
        lc.drive = 2.0;

        ISO_CHECK_EQ_INT(syn_svf_create(sr, &sc, &svf), SYN_OK);
        ISO_CHECK_EQ_INT(syn_ladder_create(sr, &lc, &lad), SYN_OK);
        ISO_CHECK(syn_svf_g_coeff(svf) >= SYN_SUBNORMAL_THRESHOLD);
        ISO_CHECK(syn_ladder_g_coeff(lad) >= SYN_SUBNORMAL_THRESHOLD);

        ISO_CHECK_EQ_INT(syn_svf_process_block(svf, exc, out_svf, 256u), SYN_OK);
        ISO_CHECK_EQ_INT(syn_ladder_process_block(lad, exc, out_lad, 256u), SYN_OK);
        for (i = 0u; i < 256u; ++i) {
            ISO_CHECK(d_isfinite(out_svf[i]));
            ISO_CHECK(d_isfinite(out_lad[i]));
        }

        prev_e = syn_svf_total_energy_sq(svf);
        for (i = 0u; i < 128u; ++i) {
            double y = 0.0;
            double e;
            ISO_CHECK_EQ_INT(syn_svf_process_sample(svf, 0.0, &y), SYN_OK);
            e = syn_svf_total_energy_sq(svf);
            ISO_CHECK(e <= prev_e + 1.0e-15);
            prev_e = e;
        }
        syn_svf_destroy(&svf);
        syn_ladder_destroy(&lad);
    }

    free(exc);
    free(out_svf);
    free(out_lad);
}

static void test_voice_allocator_steal_policies(void) {
    syn_voice_alloc_t *alloc = NULL;
    size_t slot = 0u;
    int stolen = 0;

    /* Oldest */
    ISO_CHECK_EQ_INT(syn_voice_alloc_create(2u, SYN_STEAL_OLDEST, &alloc), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 60u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_UINT(slot, 0u); ISO_CHECK_EQ_INT(stolen, 0);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 64u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_UINT(slot, 1u); ISO_CHECK_EQ_INT(stolen, 0);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 67u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_UINT(slot, 0u); ISO_CHECK_EQ_INT(stolen, 1);
    syn_voice_alloc_destroy(&alloc);

    /* Quietest */
    ISO_CHECK_EQ_INT(syn_voice_alloc_create(2u, SYN_STEAL_QUIETEST, &alloc), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 60u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 64u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_set_amp_level(alloc, 0u, 0.9), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_set_amp_level(alloc, 1u, 0.1), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 67u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_UINT(slot, 1u); ISO_CHECK_EQ_INT(stolen, 1);
    syn_voice_alloc_destroy(&alloc);

    /* Lowest */
    ISO_CHECK_EQ_INT(syn_voice_alloc_create(2u, SYN_STEAL_LOWEST, &alloc), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 72u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 55u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 60u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_UINT(slot, 1u); ISO_CHECK_EQ_INT(stolen, 1);
    syn_voice_alloc_destroy(&alloc);

    /* Highest */
    ISO_CHECK_EQ_INT(syn_voice_alloc_create(2u, SYN_STEAL_HIGHEST, &alloc), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 72u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 55u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 0u, 60u, 0.8, &slot, &stolen), SYN_OK);
    ISO_CHECK_EQ_UINT(slot, 0u); ISO_CHECK_EQ_INT(stolen, 1);
    syn_voice_alloc_destroy(&alloc);
}

static void test_synth_mpe_and_release_to_idle(void) {
    syn_synth_config_t cfg = syn_synth_default_config();
    syn_synth_t *synth = NULL;
    double *l = (double *)calloc(256u, sizeof(double));
    double *r = (double *)calloc(256u, sizeof(double));
    size_t i;
    int any_sig = 0;

    ISO_CHECK(l != NULL && r != NULL);
    cfg.max_voices = 4u;
    cfg.amp_adsr.attack_seconds = 0.0;
    cfg.amp_adsr.decay_seconds = 0.01;
    cfg.amp_adsr.sustain_level = 0.8;
    cfg.amp_adsr.release_seconds = 0.005;

    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_note_on(synth, 0u, 60u, 0.9), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_set_pitch_bend(synth, 0u, 12.0), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_set_cc74(synth, 0u, 0.75), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_set_aftertouch(synth, 0u, 0.5), SYN_OK);
    ISO_CHECK_EQ_UINT(syn_synth_active_voices(synth), 1u);

    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l, r, 256u), SYN_OK);
    for (i = 0u; i < 256u; ++i) {
        ISO_CHECK(d_isfinite(l[i]) && d_isfinite(r[i]));
        if (d_abs(l[i]) > 1.0e-3) {
            any_sig = 1;
        }
    }
    ISO_CHECK(any_sig);

    ISO_CHECK_EQ_INT(syn_synth_note_off(synth, 0u, 60u), SYN_OK);
    for (i = 0u; i < 20u; ++i) {
        ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l, r, 256u), SYN_OK);
    }
    ISO_CHECK_EQ_UINT(syn_synth_active_voices(synth), 0u);

    syn_synth_destroy(&synth);
    free(l);
    free(r);
}

static void test_hostile_inputs_and_atomicity(void) {
    const double pinf = make_pos_inf();
    const double ninf = make_neg_inf();
    const double qnan = make_nan();
    const double bad_srs[8] = { 0.0, -0.0, -48000.0, 0.5, 384000.01, 0.0, 0.0, 0.0 };
    double sr_cases[8];
    size_t i;

    for (i = 0u; i < 5u; ++i) {
        sr_cases[i] = bad_srs[i];
    }
    sr_cases[5] = qnan;
    sr_cases[6] = pinf;
    sr_cases[7] = ninf;

    for (i = 0u; i < 8u; ++i) {
        syn_osc_config_t oc = syn_osc_default_config();
        syn_svf_config_t sc = syn_svf_default_config();
        syn_ladder_config_t lc = syn_ladder_default_config();
        syn_adsr_config_t ac = syn_adsr_default_config();
        syn_lfo_config_t fc = syn_lfo_default_config();
        syn_synth_config_t yc = syn_synth_default_config();
        syn_osc_t *o = NULL;
        syn_svf_t *s = NULL;
        syn_ladder_t *l = NULL;
        syn_adsr_t *a = NULL;
        syn_lfo_t *f = NULL;
        syn_synth_t *y = NULL;

        ISO_CHECK(syn_osc_create(sr_cases[i], &oc, &o) != SYN_OK && o == NULL);
        ISO_CHECK(syn_svf_create(sr_cases[i], &sc, &s) != SYN_OK && s == NULL);
        ISO_CHECK(syn_ladder_create(sr_cases[i], &lc, &l) != SYN_OK && l == NULL);
        ISO_CHECK(syn_adsr_create(sr_cases[i], &ac, &a) != SYN_OK && a == NULL);
        ISO_CHECK(syn_lfo_create(sr_cases[i], &fc, &f) != SYN_OK && f == NULL);
        ISO_CHECK(syn_synth_create(sr_cases[i], &yc, &y) != SYN_OK && y == NULL);
    }

    {
        syn_osc_config_t oc = syn_osc_default_config();
        syn_osc_t *o = NULL;
        ISO_CHECK_EQ_INT(syn_osc_create(0.0, &oc, &o), SYN_ERR_ZERO_DIVISION);
    }

    /* Extreme finite inputs & FTZ + narrow_f32 */
    {
        const double extremes[11] = {
            DBL_MAX, -DBL_MAX, 1.0e250, -1.0e250, 1.0e-310, -1.0e-310,
            5.0e-324, -0.0, 0.0, 1.0, -1.0
        };
        const syn_filter_mode_t modes[4] = {
            SYN_FILTER_LOWPASS, SYN_FILTER_HIGHPASS, SYN_FILTER_BANDPASS, SYN_FILTER_NOTCH
        };
        double out_svf[11];
        double out_lad[11];
        size_t m;

        for (m = 0u; m < 4u; ++m) {
            syn_svf_config_t sc = syn_svf_default_config();
            syn_ladder_config_t lc = syn_ladder_default_config();
            syn_svf_t *svf = NULL;
            syn_ladder_t *lad = NULL;

            sc.mode = modes[m];
            sc.cutoff_hz = 0.45 * 48000.0;
            sc.resonance = 0.995;
            sc.drive = 10.0;
            lc.mode = modes[m];
            lc.cutoff_hz = 0.45 * 48000.0;
            lc.resonance = 0.99;
            lc.drive = 10.0;

            ISO_CHECK_EQ_INT(syn_svf_create(48000.0, &sc, &svf), SYN_OK);
            ISO_CHECK_EQ_INT(syn_ladder_create(48000.0, &lc, &lad), SYN_OK);
            ISO_CHECK_EQ_INT(syn_svf_process_block(svf, extremes, out_svf, 11u), SYN_OK);
            ISO_CHECK_EQ_INT(syn_ladder_process_block(lad, extremes, out_lad, 11u), SYN_OK);
            for (i = 0u; i < 11u; ++i) {
                ISO_CHECK(d_isfinite(out_svf[i]));
                ISO_CHECK(out_svf[i] == 0.0 || d_abs(out_svf[i]) >= SYN_SUBNORMAL_THRESHOLD);
                ISO_CHECK(!d_is_neg_zero(out_svf[i]));
                ISO_CHECK(d_isfinite(out_lad[i]));
                ISO_CHECK(out_lad[i] == 0.0 || d_abs(out_lad[i]) >= SYN_SUBNORMAL_THRESHOLD);
                ISO_CHECK(!d_is_neg_zero(out_lad[i]));
            }
            syn_svf_destroy(&svf);
            syn_ladder_destroy(&lad);
        }

        {
            double fz = 0.0;
            float f32 = 0.0f;
            ISO_CHECK_EQ_INT(syn_flush_denormal(5.0e-324, &fz), SYN_OK);
            ISO_CHECK_EQ_UINT((unsigned long)d_to_bits(fz), 0uL);
            ISO_CHECK_EQ_INT(syn_flush_denormal(-0.0, &fz), SYN_OK);
            ISO_CHECK(!d_is_neg_zero(fz));
            ISO_CHECK_EQ_INT(syn_flush_denormal(qnan, &fz), SYN_ERR_NON_FINITE_OUTPUT);

            ISO_CHECK_EQ_INT(syn_narrow_f32(-0.0, &f32), SYN_OK);
            ISO_CHECK(!f_is_neg_zero(f32));
            ISO_CHECK_EQ_INT(syn_narrow_f32(1.0e-42, &f32), SYN_OK);
            ISO_CHECK(f32 == 0.0f && !f_is_neg_zero(f32));
            ISO_CHECK_EQ_INT(syn_narrow_f32(1.0e40, &f32), SYN_ERR_OUT_OF_RANGE);
            ISO_CHECK_EQ_INT(syn_narrow_f32(qnan, &f32), SYN_ERR_NON_FINITE_INPUT);
            ISO_CHECK_EQ_INT(syn_narrow_f32(pinf, &f32), SYN_ERR_NON_FINITE_INPUT);
        }
    }

    /* Transactional atomicity on mid-block NaN */
    {
        syn_svf_config_t sc = syn_svf_default_config();
        syn_svf_t *svf = NULL;
        double y = 0.0;
        double e_before;
        double bad_in[4];
        double sentinel[4] = { 42.5, 42.5, 42.5, 42.5 };

        bad_in[0] = 0.5; bad_in[1] = -0.5; bad_in[2] = qnan; bad_in[3] = 0.25;
        ISO_CHECK_EQ_INT(syn_svf_create(48000.0, &sc, &svf), SYN_OK);
        ISO_CHECK_EQ_INT(syn_svf_process_sample(svf, 0.75, &y), SYN_OK);
        e_before = syn_svf_total_energy_sq(svf);
        ISO_CHECK_EQ_INT(syn_svf_process_block(svf, bad_in, sentinel, 4u), SYN_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_DBL(sentinel[0], 42.5, 0.0);
        ISO_CHECK_EQ_DBL(sentinel[3], 42.5, 0.0);
        ISO_CHECK_EQ_DBL(syn_svf_total_energy_sq(svf), e_before, 0.0);
        syn_svf_destroy(&svf);
    }

    /* Ultra-short attack_seconds = 1e-309 and zero-duration ADSR */
    {
        syn_adsr_config_t ac = syn_adsr_default_config();
        syn_adsr_t *env = NULL;
        ac.attack_seconds = 1.0e-309;
        ac.decay_seconds = 0.0;
        ac.sustain_level = 0.75;
        ac.release_seconds = 0.0;
        ISO_CHECK_EQ_INT(syn_adsr_create(1.0, &ac, &env), SYN_OK);
        syn_adsr_trigger(env, 1);
        ISO_CHECK_EQ_INT(syn_adsr_stage(env), SYN_ADSR_SUSTAIN);
        ISO_CHECK_EQ_DBL(syn_adsr_next_sample(env), 0.75, 1.0e-12);
        syn_adsr_release(env);
        ISO_CHECK_EQ_INT(syn_adsr_stage(env), SYN_ADSR_IDLE);
        ISO_CHECK_EQ_DBL(syn_adsr_next_sample(env), 0.0, 0.0);
        syn_adsr_destroy(&env);
    }

    /* Cross-channel MPE isolation + invalid enum guards */
    {
        syn_voice_alloc_t *alloc = NULL;
        size_t s0 = 0u;
        size_t s_new = 0u;
        int stolen = 0;
        size_t rel_slots[2];
        size_t rel_cnt = 0u;
        syn_voice_slot_t slot_info;

        ISO_CHECK_EQ_INT(syn_voice_alloc_create(2u, SYN_STEAL_OLDEST, &alloc), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 1u, 60u, 0.8, &s0, &stolen), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_alloc_set_channel_pitch_bend(alloc, 1u, 48.0), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_alloc_set_channel_aftertouch(alloc, 1u, 0.95), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_alloc_set_channel_cc74(alloc, 1u, 0.88), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_alloc_release(alloc, 1u, 60u, rel_slots, 2u, &rel_cnt), SYN_OK);
        syn_voice_alloc_mark_idle(alloc, s0);
        ISO_CHECK_EQ_INT(syn_voice_alloc_allocate(alloc, 2u, 64u, 0.8, &s_new, &stolen), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_alloc_slot_at(alloc, s_new, &slot_info), SYN_OK);
        ISO_CHECK_EQ_DBL(slot_info.pitch_bend_semitones, 0.0, 0.0);
        ISO_CHECK_EQ_DBL(slot_info.aftertouch, 0.0, 0.0);
        ISO_CHECK_EQ_DBL(slot_info.cc74, 0.0, 0.0);
        ISO_CHECK_EQ_INT(syn_voice_alloc_set_steal_policy(alloc, (syn_steal_policy_t)99), SYN_ERR_OUT_OF_RANGE);
        syn_voice_alloc_destroy(&alloc);
    }
}

static void test_exact_alloc_padding_and_aliasing(void) {
    /* 1. Exact-size 1-element heap allocation boundary checks (CWE-125/787) */
    double *exact1 = (double *)malloc(1u * sizeof(double));
    double *exact1_b = (double *)malloc(1u * sizeof(double));
    double *overlap4 = (double *)calloc(4u, sizeof(double));
    syn_osc_config_t oc = syn_osc_default_config();
    syn_svf_config_t sc = syn_svf_default_config();
    syn_ladder_config_t lc = syn_ladder_default_config();
    syn_synth_config_t yc = syn_synth_default_config();
    syn_osc_t *osc = NULL;
    syn_svf_t *svf = NULL;
    syn_ladder_t *lad = NULL;
    syn_synth_t *synth = NULL;

    ISO_CHECK(exact1 != NULL && exact1_b != NULL && overlap4 != NULL);
    exact1[0] = 0.25;
    exact1_b[0] = 0.5;

    ISO_CHECK_EQ_INT(syn_osc_create(48000.0, &oc, &osc), SYN_OK);
    ISO_CHECK_EQ_INT(syn_svf_create(48000.0, &sc, &svf), SYN_OK);
    ISO_CHECK_EQ_INT(syn_ladder_create(48000.0, &lc, &lad), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &yc, &synth), SYN_OK);

    /* Oversized frame count (> MAX_BLOCK_FRAMES) on 1-element heap buffers must fail BEFORE scan */
    ISO_CHECK_EQ_INT(syn_osc_process_block(osc, exact1, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(syn_osc_render_stereo_block(osc, exact1, exact1_b, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(syn_svf_process_block(svf, exact1, exact1_b, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(syn_svf_process_block_in_place(svf, exact1, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(syn_ladder_process_block(lad, exact1, exact1_b, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(syn_ladder_process_block_in_place(lad, exact1, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, exact1, exact1_b, SYN_MAX_BLOCK_FRAMES + 1u), SYN_ERR_LIMIT_EXCEEDED);

    /* Exact 1-frame succeeds without over-read */
    ISO_CHECK_EQ_INT(syn_osc_process_block(osc, exact1, 1u), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, exact1, exact1_b, 1u), SYN_OK);

    /* Partial byte-range overlap aliasing checks (CWE-119) */
    ISO_CHECK_EQ_INT(syn_osc_next_stereo_sample(osc, &overlap4[0], &overlap4[0]), SYN_ERR_ALIASING);
    ISO_CHECK_EQ_INT(syn_osc_render_stereo_block(osc, &overlap4[0], &overlap4[1], 3u), SYN_ERR_ALIASING);
    ISO_CHECK_EQ_INT(syn_svf_process_block(svf, &overlap4[0], &overlap4[1], 3u), SYN_ERR_ALIASING);
    ISO_CHECK_EQ_INT(syn_ladder_process_block(lad, &overlap4[0], &overlap4[1], 3u), SYN_ERR_ALIASING);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, &overlap4[0], &overlap4[1], 3u), SYN_ERR_ALIASING);

    /* NULL pointer checks (CWE-476) */
    ISO_CHECK_EQ_INT(syn_osc_process_block(osc, NULL, 1u), SYN_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, NULL, exact1_b, 1u), SYN_ERR_NULL_POINTER);

    syn_osc_destroy(&osc);
    syn_svf_destroy(&svf);
    syn_ladder_destroy(&lad);
    syn_synth_destroy(&synth);

    /* 2. CWE-908: 0xAA vs 0x55 stack padding equality check (no memcmp over padding) */
    {
        syn_synth_config_t c1;
        syn_synth_config_t c2;
        syn_synth_t *s1 = NULL;
        syn_synth_t *s2 = NULL;

        memset(&c1, 0xAA, sizeof(c1));
        memset(&c2, 0x55, sizeof(c2));
        c1 = syn_synth_default_config();
        c2 = syn_synth_default_config();
        c1.osc2_detune_semitones = -0.0;
        c2.osc2_detune_semitones = 0.0;
        c1.lfo_config.bipolar = 1;
        c2.lfo_config.bipolar = 7;

        ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &c1, &s1), SYN_OK);
        ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &c2, &s2), SYN_OK);
        ISO_CHECK_EQ_INT(syn_synth_equals(s1, s2), 1);
        syn_synth_destroy(&s1);
        syn_synth_destroy(&s2);
    }

    free(exact1);
    free(exact1_b);
    free(overlap4);
}

static void test_pbt_determinism_and_stability(void) {
    syn_splitmix64_t rng;
    const syn_osc_waveform_t wfs[6] = {
        SYN_OSC_SAW, SYN_OSC_SQUARE, SYN_OSC_TRIANGLE,
        SYN_OSC_SINE, SYN_OSC_SUB_OSC, SYN_OSC_NOISE
    };
    const syn_filter_mode_t modes[4] = {
        SYN_FILTER_LOWPASS, SYN_FILTER_HIGHPASS, SYN_FILTER_BANDPASS, SYN_FILTER_NOTCH
    };
    double *al = (double *)calloc(256u, sizeof(double));
    double *ar = (double *)calloc(256u, sizeof(double));
    double *bl = (double *)calloc(256u, sizeof(double));
    double *br = (double *)calloc(256u, sizeof(double));
    size_t iter;

    ISO_CHECK(al != NULL && ar != NULL && bl != NULL && br != NULL);
    syn_splitmix64_init(&rng, 0x53594E3031010001ULL);

    /* Oscillator PBT */
    for (iter = 0u; iter < 32u; ++iter) {
        double sr = pbt_range_d(&rng, 8000.0, 192000.0);
        syn_osc_config_t cfg = syn_osc_default_config();
        syn_osc_t *a = NULL;
        syn_osc_t *b = NULL;
        size_t frames = pbt_range_sz(&rng, 16u, 256u);
        size_t i;

        cfg.waveform = wfs[pbt_range_sz(&rng, 0u, 5u)];
        cfg.freq_hz = pbt_range_d(&rng, 20.0, 0.45 * sr);
        cfg.duty_cycle = pbt_range_d(&rng, 0.05, 0.95);
        cfg.unison_voices = pbt_range_sz(&rng, 1u, SYN_MAX_UNISON);
        cfg.detune_cents = pbt_range_d(&rng, 0.0, 1200.0);
        cfg.stereo_spread = pbt_range_d(&rng, 0.0, 1.0);
        cfg.seed = syn_splitmix64_next_u64(&rng);

        ISO_CHECK_EQ_INT(syn_osc_create(sr, &cfg, &a), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_create(sr, &cfg, &b), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_render_stereo_block(a, al, ar, frames), SYN_OK);
        ISO_CHECK_EQ_INT(syn_osc_render_stereo_block(b, bl, br, frames), SYN_OK);
        for (i = 0u; i < frames; ++i) {
            ISO_CHECK(d_to_bits(al[i]) == d_to_bits(bl[i]));
            ISO_CHECK(d_to_bits(ar[i]) == d_to_bits(br[i]));
            ISO_CHECK(d_isfinite(al[i]) && d_abs(al[i]) <= 1.5);
            ISO_CHECK(al[i] == 0.0 || d_abs(al[i]) >= SYN_SUBNORMAL_THRESHOLD);
        }
        syn_osc_destroy(&a);
        syn_osc_destroy(&b);
    }

    /* SVF Lyapunov decay + Ladder stability PBT */
    for (iter = 0u; iter < 32u; ++iter) {
        double sr = pbt_range_d(&rng, 1000.0, 192000.0);
        syn_filter_mode_t mode = modes[pbt_range_sz(&rng, 0u, 3u)];
        double fc = pbt_range_d(&rng, 20.0, 0.45 * sr);
        syn_svf_config_t sc = syn_svf_default_config();
        syn_ladder_config_t lc = syn_ladder_default_config();
        syn_svf_t *svf = NULL;
        syn_ladder_t *lad = NULL;
        double prev_e;
        size_t step;

        sc.mode = mode; sc.cutoff_hz = fc; sc.resonance = pbt_range_d(&rng, 0.0, 0.995); sc.drive = pbt_range_d(&rng, 0.1, 10.0);
        lc.mode = mode; lc.cutoff_hz = fc; lc.resonance = pbt_range_d(&rng, 0.0, 0.99);  lc.drive = pbt_range_d(&rng, 0.1, 10.0);
        ISO_CHECK_EQ_INT(syn_svf_create(sr, &sc, &svf), SYN_OK);
        ISO_CHECK_EQ_INT(syn_ladder_create(sr, &lc, &lad), SYN_OK);

        for (step = 0u; step < 32u; ++step) {
            size_t pick = pbt_range_sz(&rng, 0u, 3u);
            double x = (pick == 0u) ? DBL_MAX : (pick == 1u) ? -DBL_MAX : (pick == 2u) ? pbt_range_d(&rng, -1.0, 1.0) : 1.0e-312;
            double ys = 0.0;
            double yl = 0.0;
            ISO_CHECK_EQ_INT(syn_svf_process_sample(svf, x, &ys), SYN_OK);
            ISO_CHECK_EQ_INT(syn_ladder_process_sample(lad, x, &yl), SYN_OK);
            ISO_CHECK(d_isfinite(ys) && (ys == 0.0 || d_abs(ys) >= SYN_SUBNORMAL_THRESHOLD));
            ISO_CHECK(d_isfinite(yl) && d_abs(yl) < 1.0e4);
        }
        prev_e = syn_svf_total_energy_sq(svf);
        for (step = 0u; step < 64u; ++step) {
            double ys = 0.0;
            double e;
            if (step % 7u == 0u) {
                ISO_CHECK_EQ_INT(syn_svf_set_cutoff(svf, pbt_range_d(&rng, 20.0, 0.45 * sr)), SYN_OK);
            }
            ISO_CHECK_EQ_INT(syn_svf_process_sample(svf, 0.0, &ys), SYN_OK);
            e = syn_svf_total_energy_sq(svf);
            ISO_CHECK(e <= prev_e + 1.0e-12 * (prev_e > 1.0 ? prev_e : 1.0));
            prev_e = e;
        }
        syn_svf_destroy(&svf);
        syn_ladder_destroy(&lad);
    }

    /* Synth chunk partition invariance PBT */
    for (iter = 0u; iter < 8u; ++iter) {
        double sr = pbt_range_d(&rng, 22050.0, 96000.0);
        syn_synth_config_t cfg = syn_synth_default_config();
        syn_synth_t *whole = NULL;
        syn_synth_t *chunked = NULL;
        uint8_t ch;
        size_t i;

        cfg.max_voices = pbt_range_sz(&rng, 2u, 16u);
        cfg.filter_kind = (pbt_range_sz(&rng, 0u, 1u) == 0u) ? SYN_FILTER_KIND_ZDF_SVF : SYN_FILTER_KIND_LADDER;
        cfg.filter_cutoff_hz = pbt_range_d(&rng, 100.0, 0.4 * sr);
        cfg.filter_resonance = pbt_range_d(&rng, 0.0, 0.9);
        cfg.unison_voices = pbt_range_sz(&rng, 1u, 4u);

        ISO_CHECK_EQ_INT(syn_synth_create(sr, &cfg, &whole), SYN_OK);
        ISO_CHECK_EQ_INT(syn_synth_create(sr, &cfg, &chunked), SYN_OK);

        for (ch = 0u; ch < 3u; ++ch) {
            uint8_t note = (uint8_t)pbt_range_sz(&rng, 36u, 84u);
            double vel = pbt_range_d(&rng, 0.2, 1.0);
            double bend = pbt_range_d(&rng, -96.0, 96.0);
            ISO_CHECK_EQ_INT(syn_synth_note_on(whole, ch, note, vel), SYN_OK);
            ISO_CHECK_EQ_INT(syn_synth_note_on(chunked, ch, note, vel), SYN_OK);
            ISO_CHECK_EQ_INT(syn_synth_set_pitch_bend(whole, ch, bend), SYN_OK);
            ISO_CHECK_EQ_INT(syn_synth_set_pitch_bend(chunked, ch, bend), SYN_OK);
        }
        ISO_CHECK_EQ_INT(syn_synth_render_block(whole, al, ar, 256u), SYN_OK);
        ISO_CHECK_EQ_INT(syn_synth_render_block(chunked, bl, br, 100u), SYN_OK);
        ISO_CHECK_EQ_INT(syn_synth_render_block(chunked, bl + 100u, br + 100u, 156u), SYN_OK);
        for (i = 0u; i < 256u; ++i) {
            ISO_CHECK(d_to_bits(al[i]) == d_to_bits(bl[i]));
            ISO_CHECK(d_to_bits(ar[i]) == d_to_bits(br[i]));
        }
        syn_synth_destroy(&whole);
        syn_synth_destroy(&chunked);
    }

    free(al);
    free(ar);
    free(bl);
    free(br);
}

int main(void) {
    test_polyblep_waveforms_and_pwm();
    test_svf_and_ladder_modes_and_decay();
    test_voice_allocator_steal_policies();
    test_synth_mpe_and_release_to_idle();
    test_hostile_inputs_and_atomicity();
    test_exact_alloc_padding_and_aliasing();
    test_pbt_determinism_and_stability();
    return ISO_TEST_RESULT();
}

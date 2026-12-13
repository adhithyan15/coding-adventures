/*
 * synth_fm_wavetable_test.c — Pure ISO C17 unit, hostile-input, boundary, and PBT suite.
 */
#include "iso_test.h"
#include "synth_fm_wavetable.h"

#include <float.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define TEST_TAU 6.28318530717958647692528676655900577

static double t_abs(double x) {
    return x < 0.0 ? -x : x;
}

static int t_isfinite(double x) {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

static int t_is_neg_zero(double x) {
    uint64_t bits = 0u;
    if (x != 0.0) {
        return 0;
    }
    memcpy(&bits, &x, sizeof(bits));
    return bits == UINT64_C(0x8000000000000000);
}

static void check_clean_sample(double x) {
    ISO_CHECK(t_isfinite(x));
    ISO_CHECK(x == 0.0 || t_abs(x) >= SYN_SUBNORMAL_THRESHOLD);
    if (x == 0.0) {
        ISO_CHECK(!t_is_neg_zero(x));
    }
}

/* Pure IEEE-754 cos/sin/sqrt for DFT test helper (zero <math.h>) */
static void t_sincos(double x, double *sout, double *cout) {
    static const double INV_PIO2 = 0.63661977236758134307553505349005745;
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    static const double PIO2 = 1.57079632679489661923132169163975144;
    double q_raw;
    int64_t q;
    double r;
    double z;
    double s;
    double c;
    int quad;
    if (t_abs(x) > 1.0e6) {
        int64_t turns = (int64_t)(x / TEST_TAU);
        x -= (double)turns * TEST_TAU;
    }
    q_raw = x * INV_PIO2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
    if (r > PIO2) { r -= PIO2; q += 1; }
    else if (r < -PIO2) { r += PIO2; q -= 1; }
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
    if (quad < 0) { quad += 4; }
    switch (quad) {
        case 0:  *sout = s;  *cout = c;  break;
        case 1:  *sout = c;  *cout = -s; break;
        case 2:  *sout = -s; *cout = -c; break;
        default: *sout = -c; *cout = s;  break;
    }
}

static double t_sqrt(double x) {
    double scaled;
    double factor = 1.0;
    double g;
    int i;
    if (x <= 0.0) { return 0.0; }
    scaled = x;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
    g = scaled >= 1.0 ? scaled : 1.0;
    for (i = 0; i < 16; ++i) { g = 0.5 * (g + scaled / g); }
    return g * factor;
}

static double dft_bin_magnitude(const double *samples, size_t len, double sample_rate,
                                double target_hz) {
    double re = 0.0;
    double im = 0.0;
    size_t i;
    for (i = 0u; i < len; ++i) {
        double angle = TEST_TAU * target_hz * (double)i / sample_rate;
        double s = 0.0;
        double c = 1.0;
        t_sincos(angle, &s, &c);
        re += samples[i] * c;
        im -= samples[i] * s;
    }
    return t_sqrt(re * re + im * im) / (double)len;
}

static double make_nan(void) {
    volatile double z = 0.0;
    return z / z;
}

static double make_pos_inf(void) {
    volatile double z = 0.0;
    return 1.0 / z;
}

static double make_neg_inf(void) {
    volatile double z = 0.0;
    return -1.0 / z;
}

static double make_hw_subnormal(void) {
    uint64_t bits = UINT64_C(1);
    double v = 0.0;
    memcpy(&v, &bits, sizeof(v));
    return v;
}

static double make_neg_zero(void) {
    uint64_t bits = UINT64_C(0x8000000000000000);
    double v = 0.0;
    memcpy(&v, &bits, sizeof(v));
    return v;
}

static void test_all_32_dx7_algorithms(void) {
    double sr = 48000.0;
    uint8_t alg;
    for (alg = 1u; alg <= SYN_MAX_DX7_ALGORITHMS; ++alg) {
        syn_fm_patch_config_t patch = syn_fm_patch_default_config();
        syn_fm_voice_t *voice = NULL;
        double peak = 0.0;
        size_t i;

        patch.routing.kind = SYN_FM_ROUTING_DX7;
        patch.routing.dx7_algorithm = alg;
        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            patch.operators[i].level = 0.8;
            patch.operators[i].mod_index = 2.0;
            patch.operators[i].envelope = syn_envelope_adsr_config(0.001, 0.1, 0.8, 0.1);
        }
        ISO_CHECK_EQ_INT(syn_fm_voice_create(sr, &patch, &voice), SYN_OK);
        ISO_CHECK(voice != NULL);
        syn_fm_voice_note_on(voice, 60u, &patch);
        for (i = 0u; i < 512u; ++i) {
            double s = syn_fm_voice_process_sample(voice, 440.0, 0.9, 1.0, &patch);
            double a = t_abs(s);
            ISO_CHECK(t_isfinite(s));
            ISO_CHECK(a <= 1.0 + 1.0e-12);
            if (a > peak) { peak = a; }
        }
        ISO_CHECK(peak > 0.05);
        syn_fm_voice_destroy(&voice);
        ISO_CHECK(voice == NULL);
    }
}

static void test_dx7_feedback_and_custom_matrix(void) {
    double sr = 48000.0;
    syn_fm_patch_config_t patch = syn_fm_patch_default_config();
    syn_fm_voice_t *voice = NULL;
    double *buf = (double *)calloc(2048u, sizeof(double));
    size_t i;
    double nyq_mag;
    double fund_mag;
    double sideband;

    ISO_CHECK(buf != NULL);
    patch.routing.kind = SYN_FM_ROUTING_DX7;
    patch.routing.dx7_algorithm = 32u;
    patch.feedback = 1.0;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        patch.operators[i].level = 0.0;
    }
    patch.operators[5].level = 1.0;
    patch.operators[5].freq_mode.kind = SYN_FREQ_RATIO;
    patch.operators[5].freq_mode.value = 1.0;
    patch.operators[5].envelope = syn_envelope_adsr_config(0.0, 0.0, 1.0, 0.05);

    ISO_CHECK_EQ_INT(syn_fm_voice_create(sr, &patch, &voice), SYN_OK);
    syn_fm_voice_note_on(voice, 69u, &patch);
    for (i = 0u; i < 2048u; ++i) {
        buf[i] = syn_fm_voice_process_sample(voice, 440.0, 1.0, 1.0, &patch);
        ISO_CHECK(t_isfinite(buf[i]));
    }
    nyq_mag = dft_bin_magnitude(buf + 512u, 1536u, sr, sr * 0.5);
    fund_mag = dft_bin_magnitude(buf + 512u, 1536u, sr, 440.0);
    ISO_CHECK(fund_mag > 0.05);
    ISO_CHECK(nyq_mag < 0.01 * fund_mag);
    syn_fm_voice_destroy(&voice);

    patch = syn_fm_patch_default_config();
    patch.routing.kind = SYN_FM_ROUTING_CUSTOM;
    memset(&patch.routing.custom, 0, sizeof(patch.routing.custom));
    patch.routing.custom.matrix[0][1] = 4.0;
    patch.routing.custom.matrix[1][0] = 0.5;
    patch.routing.custom.carrier_weights[0] = 1.0;
    patch.routing.custom.feedback[1] = 0.6;
    patch.feedback = 0.0;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        patch.operators[i] = syn_fm_operator_default_config();
    }
    patch.operators[0].envelope = syn_envelope_adsr_config(0.0, 0.0, 1.0, 0.1);
    patch.operators[1].freq_mode.value = 2.0;
    patch.operators[1].envelope = syn_envelope_adsr_config(0.0, 0.0, 1.0, 0.1);

    ISO_CHECK_EQ_INT(syn_fm_voice_create(sr, &patch, &voice), SYN_OK);
    syn_fm_voice_note_on(voice, 60u, &patch);
    for (i = 0u; i < 1024u; ++i) {
        double s = syn_fm_voice_process_sample(voice, 440.0, 1.0, 1.0, &patch);
        ISO_CHECK(t_isfinite(s) && t_abs(s) <= 1.0);
        buf[i] = s;
    }
    sideband = dft_bin_magnitude(buf, 1024u, sr, 1320.0);
    ISO_CHECK(sideband > 0.05);

    syn_fm_voice_destroy(&voice);
    free(buf);
}

static void test_wavetable_mipmap_and_unison(void) {
    double sr = 48000.0;
    syn_wavetable_bank_t *bank = NULL;
    syn_wavetable_voice_t *wt = NULL;
    syn_wavetable_config_t cfg = syn_wavetable_default_config();
    double *buf = (double *)calloc(2400u, sizeof(double));
    size_t i;
    double fund;
    double alias_8k;
    double alias_18k;
    double diff_lr = 0.0;

    ISO_CHECK(buf != NULL);
    ISO_CHECK_EQ_INT(syn_wavetable_bank_basic_shapes(2048u, &bank), SYN_OK);
    ISO_CHECK_EQ_INT(syn_wavetable_voice_create(sr, &wt), SYN_OK);

    cfg.wt_pos = 2.0 / 3.0;
    cfg.interpolation = SYN_INTERP_CUBIC_HERMITE;
    cfg.unison_voices = 1u;
    syn_wavetable_voice_note_on(wt, 1u);
    for (i = 0u; i < 2400u; ++i) {
        double l = 0.0;
        double r = 0.0;
        syn_wavetable_voice_process_sample(wt, bank, &cfg, 10000.0, 0.0, &l, &r);
        ISO_CHECK(t_isfinite(l) && t_isfinite(r));
        buf[i] = l;
    }
    fund = dft_bin_magnitude(buf, 2400u, sr, 10000.0);
    alias_8k = dft_bin_magnitude(buf, 2400u, sr, 8000.0);
    alias_18k = dft_bin_magnitude(buf, 2400u, sr, 18000.0);
    ISO_CHECK(fund > 0.15);
    ISO_CHECK(alias_8k < 1.0e-5);
    ISO_CHECK(alias_18k < 1.0e-5);
    syn_wavetable_bank_destroy(&bank);

    ISO_CHECK_EQ_INT(syn_wavetable_bank_pwm_sweep(16u, 1024u, &bank), SYN_OK);
    cfg.wt_pos = 0.4;
    cfg.unison_voices = 8u;
    cfg.unison_detune_cents = 35.0;
    cfg.stereo_spread = 1.0;
    cfg.phase_distortion = 0.65;
    cfg.wavefold_drive = 6.0;
    cfg.wavefold_mix = 0.8;
    cfg.spectral_tilt = 0.3;
    syn_wavetable_voice_note_on(wt, cfg.unison_voices);
    for (i = 0u; i < 1024u; ++i) {
        double l = 0.0;
        double r = 0.0;
        syn_wavetable_voice_process_sample(wt, bank, &cfg, 220.0, 0.0, &l, &r);
        ISO_CHECK(t_isfinite(l) && t_isfinite(r));
        ISO_CHECK(t_abs(l) <= 2.0 && t_abs(r) <= 2.0);
        diff_lr += t_abs(l - r);
    }
    ISO_CHECK(diff_lr > 1.0);

    syn_wavetable_voice_destroy(&wt);
    syn_wavetable_bank_destroy(&bank);
    free(buf);
}

static void test_five_stage_envelope_and_hybrid_synth(void) {
    double sr = 10000.0;
    syn_envelope_config_t ecfg;
    syn_envelope_t *env = NULL;
    int seen_atk = 0;
    int seen_d1 = 0;
    int seen_d2 = 0;
    int seen_sus = 0;
    size_t i;

    syn_synth_config_t scfg = syn_synth_default_config();
    syn_synth_t *synth = NULL;
    double *l = (double *)calloc(512u, sizeof(double));
    double *r = (double *)calloc(512u, sizeof(double));
    double energy = 0.0;
    size_t released = 0u;

    ISO_CHECK(l != NULL && r != NULL);
    memset(&ecfg, 0, sizeof(ecfg));
    ecfg.delay_seconds = 0.005;
    ecfg.attack_seconds = 0.01;
    ecfg.decay1_seconds = 0.01;
    ecfg.break_level = 0.5;
    ecfg.decay2_seconds = 0.01;
    ecfg.sustain_level = 0.25;
    ecfg.release_seconds = 0.01;

    ISO_CHECK_EQ_INT(syn_envelope_create(sr, &ecfg, &env), SYN_OK);
    syn_envelope_trigger(env, 60u, 0.0);
    ISO_CHECK_EQ_INT(syn_envelope_stage(env), SYN_ENV_DELAY);
    for (i = 0u; i < 500u; ++i) {
        double v = syn_envelope_next_sample(env);
        syn_envelope_stage_t st = syn_envelope_stage(env);
        ISO_CHECK(t_isfinite(v) && v >= 0.0 && v <= 1.0);
        if (st == SYN_ENV_ATTACK) { seen_atk = 1; }
        if (st == SYN_ENV_DECAY1) { seen_d1 = 1; }
        if (st == SYN_ENV_DECAY2) { seen_d2 = 1; }
        if (st == SYN_ENV_SUSTAIN) { seen_sus = 1; }
    }
    ISO_CHECK(seen_atk && seen_d1 && seen_d2 && seen_sus);
    syn_envelope_release(env);
    ISO_CHECK_EQ_INT(syn_envelope_stage(env), SYN_ENV_RELEASE);
    for (i = 0u; i < 200u; ++i) {
        syn_envelope_next_sample(env);
    }
    ISO_CHECK_EQ_INT(syn_envelope_stage(env), SYN_ENV_IDLE);
    ISO_CHECK_EQ_DBL(syn_envelope_current_level(env), 0.0, 0.0);
    syn_envelope_destroy(&env);

    scfg.max_voices = 8u;
    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &scfg, &synth), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_note_on(synth, 0u, 60u, 0.8, NULL), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_note_on(synth, 0u, 64u, 0.8, NULL), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_note_on(synth, 0u, 67u, 0.8, NULL), SYN_OK);
    ISO_CHECK_EQ_UINT(syn_synth_active_voice_count(synth), 3u);

    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l, r, 512u), SYN_OK);
    for (i = 0u; i < 512u; ++i) {
        energy += l[i] * l[i] + r[i] * r[i];
    }
    ISO_CHECK(energy > 1.0);

    ISO_CHECK_EQ_INT(syn_synth_note_off(synth, 0u, 60u, &released), SYN_OK);
    ISO_CHECK_EQ_UINT(released, 1u);
    ISO_CHECK_EQ_INT(syn_synth_note_off(synth, 0u, 64u, &released), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_note_off(synth, 0u, 67u, &released), SYN_OK);
    for (i = 0u; i < 100u; ++i) {
        ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l, r, 512u), SYN_OK);
    }
    ISO_CHECK_EQ_UINT(syn_synth_active_voice_count(synth), 0u);

    syn_synth_destroy(&synth);
    free(l);
    free(r);
}

static void test_hostile_cwe_20_and_400_and_boundaries(void) {
    const double bad_srs[8] = {
        make_nan(), make_pos_inf(), make_neg_inf(), 0.0, -48000.0, 7999.999, 384000.001, 1.0e-300
    };
    const uint8_t bad_algs[3] = { 0u, 33u, 255u };
    const size_t bad_voices[3] = { 0u, SYN_MAX_VOICES + 1u, SIZE_MAX };
    syn_synth_config_t cfg = syn_synth_default_config();
    syn_synth_t *synth = NULL;
    syn_wavetable_bank_t *bank = NULL;
    size_t i;
    double *l1 = NULL;
    double *r1 = NULL;
    double *l_over = NULL;
    double *r_over = NULL;
    double *overlap_buf = NULL;
    float f32_out = 0.0f;

    for (i = 0u; i < 8u; ++i) {
        ISO_CHECK_EQ_INT(syn_synth_create(bad_srs[i], &cfg, &synth), SYN_ERR_INVALID_SAMPLE_RATE);
        ISO_CHECK(synth == NULL);
    }
    ISO_CHECK_EQ_INT(syn_synth_create(8000.0, &cfg, &synth), SYN_OK);
    syn_synth_destroy(&synth);
    ISO_CHECK_EQ_INT(syn_synth_create(384000.0, &cfg, &synth), SYN_OK);
    syn_synth_destroy(&synth);

    for (i = 0u; i < 3u; ++i) {
        cfg = syn_synth_default_config();
        cfg.fm_patch.routing.kind = SYN_FM_ROUTING_DX7;
        cfg.fm_patch.routing.dx7_algorithm = bad_algs[i];
        ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_ERR_INVALID_ALGORITHM);
    }

    for (i = 0u; i < 3u; ++i) {
        cfg = syn_synth_default_config();
        cfg.max_voices = bad_voices[i];
        ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_ERR_INVALID_VOICE_COUNT);
    }

    /* Enum domain rejections */
    cfg = syn_synth_default_config();
    cfg.lfo.waveform = (syn_lfo_waveform_t)99;
    ISO_CHECK(syn_synth_create(48000.0, &cfg, &synth) != SYN_OK);

    cfg = syn_synth_default_config();
    cfg.wavetable.interpolation = (syn_sample_interpolation_t)77;
    ISO_CHECK(syn_synth_create(48000.0, &cfg, &synth) != SYN_OK);

    cfg = syn_synth_default_config();
    cfg.steal_policy = (syn_steal_policy_t)-1;
    ISO_CHECK(syn_synth_create(48000.0, &cfg, &synth) != SYN_OK);

    /* Positive validator rejects subnormals < 1e-30 */
    ISO_CHECK_EQ_INT(syn_validate_positive_bounded(1.0e-35, 0.0, 100.0), SYN_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(syn_validate_positive_bounded(0.0, 0.0, 100.0), SYN_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(syn_validate_positive_bounded(1.0, 0.1, 100.0), SYN_OK);

    /* CWE-681 f32 narrowing checks */
    ISO_CHECK_EQ_INT(syn_narrow_f32((double)FLT_MAX * 2.0, &f32_out), SYN_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(syn_narrow_f32(make_nan(), &f32_out), SYN_ERR_NON_FINITE_INPUT);
    ISO_CHECK_EQ_INT(syn_narrow_f32(1.0e-40, &f32_out), SYN_OK);
    ISO_CHECK(f32_out == 0.0f);
    ISO_CHECK_EQ_INT(syn_narrow_f32(-0.0, &f32_out), SYN_OK);
    ISO_CHECK(f32_out == 0.0f);

    /* Wavetable dimension caps & hostile samples */
    {
        double *small_f = (double *)calloc(64u, sizeof(double));
        const double *ptrs_ok[1];
        const double *ptrs_over[SYN_MAX_FRAMES + 1u];
        ptrs_ok[0] = small_f;
        for (i = 0u; i < SYN_MAX_FRAMES + 1u; ++i) { ptrs_over[i] = small_f; }
        ISO_CHECK(syn_wavetable_bank_from_frames(ptrs_ok, 0u, 64u, &bank) != SYN_OK);
        ISO_CHECK(syn_wavetable_bank_from_frames(ptrs_over, SYN_MAX_FRAMES + 1u, 64u, &bank) != SYN_OK);
        ISO_CHECK(syn_wavetable_bank_from_frames(ptrs_ok, 1u, 32u, &bank) != SYN_OK);
        ISO_CHECK(syn_wavetable_bank_from_frames(ptrs_ok, 1u, 1000u, &bank) != SYN_OK);
        ISO_CHECK(syn_wavetable_bank_from_frames(ptrs_ok, 1u, SYN_MAX_FRAME_LEN * 2u, &bank) != SYN_OK);
        small_f[0] = make_nan();
        ISO_CHECK_EQ_INT(syn_wavetable_bank_from_frames(ptrs_ok, 1u, 64u, &bank), SYN_ERR_NON_FINITE_INPUT);
        small_f[0] = 1.0e307;
        ISO_CHECK_EQ_INT(syn_wavetable_bank_from_frames(ptrs_ok, 1u, 64u, &bank), SYN_ERR_INVALID_WAVETABLE);
        small_f[0] = SYN_MAX_WAVETABLE_SAMPLE;
        ISO_CHECK_EQ_INT(syn_wavetable_bank_from_frames(ptrs_ok, 1u, 64u, &bank), SYN_OK);
        syn_wavetable_bank_destroy(&bank);
        free(small_f);
    }

    /* Exact-size 1-element malloc boundary & overlap & transactional rollback */
    cfg = syn_synth_default_config();
    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_note_on(synth, 0u, 60u, 0.9, NULL), SYN_OK);

    l1 = (double *)malloc(1u * sizeof(double));
    r1 = (double *)malloc(1u * sizeof(double));
    ISO_CHECK(l1 != NULL && r1 != NULL);
    *l1 = 123.0;
    *r1 = 456.0;
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l1, r1, 0u), SYN_ERR_INVALID_BLOCK_SIZE);
    ISO_CHECK(*l1 == 123.0 && *r1 == 456.0);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l1, l1, 1u), SYN_ERR_INVALID_PARAMETER);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l1, r1, 1u), SYN_OK);
    check_clean_sample(*l1);
    check_clean_sample(*r1);
    free(l1);
    free(r1);

    overlap_buf = (double *)calloc(16u, sizeof(double));
    ISO_CHECK(overlap_buf != NULL);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, overlap_buf, overlap_buf + 4u, 8u),
                     SYN_ERR_INVALID_PARAMETER);
    free(overlap_buf);

    l_over = (double *)calloc(SYN_MAX_BLOCK_SAMPLES + 1u, sizeof(double));
    r_over = (double *)calloc(SYN_MAX_BLOCK_SAMPLES + 1u, sizeof(double));
    for (i = 0u; i <= SYN_MAX_BLOCK_SAMPLES; ++i) {
        l_over[i] = 7.0;
        r_over[i] = 8.0;
    }
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l_over, r_over, SYN_MAX_BLOCK_SAMPLES + 1u),
                     SYN_ERR_INVALID_BLOCK_SIZE);
    ISO_CHECK(l_over[0] == 7.0 && r_over[SYN_MAX_BLOCK_SAMPLES] == 8.0);
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l_over, r_over, SYN_MAX_BLOCK_SAMPLES), SYN_OK);
    free(l_over);
    free(r_over);

    /* Null pointer & double-destroy safety */
    ISO_CHECK_EQ_INT(syn_synth_render_block(synth, NULL, NULL, 1u), SYN_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(syn_synth_render_block(NULL, NULL, NULL, 1u), SYN_ERR_NULL_POINTER);
    syn_synth_destroy(&synth);
    syn_synth_destroy(&synth);
}

static void test_hostile_cwe_681_mpe_64voice_and_warrant(void) {
    static const double srs[4] = { 8000.0, 48000.0, 384000.0, 8000.0 };
    static const double atks[4] = { 1.0e-309, 1.0e-314, 1.0e-12, 0.0 };
    size_t i;
    syn_voice_allocator_t *alloc = NULL;
    syn_allocation_outcome_t out;
    const syn_voice_slot_t *slots;
    size_t slot_cnt = 0u;
    syn_synth_config_t cfg = syn_synth_default_config();
    syn_synth_t *synth = NULL;
    double *l = (double *)calloc(1024u, sizeof(double));
    double *r = (double *)calloc(1024u, sizeof(double));
    int ok_flag = 0;

    ISO_CHECK(l != NULL && r != NULL);
    for (i = 0u; i < 4u; ++i) {
        syn_envelope_config_t ecfg;
        syn_envelope_t *env = NULL;
        double first;
        memset(&ecfg, 0, sizeof(ecfg));
        ecfg.delay_seconds = 1.0e-310;
        ecfg.attack_seconds = atks[i];
        ecfg.decay1_seconds = 1.0e-310;
        ecfg.break_level = 0.6;
        ecfg.decay2_seconds = 0.01;
        ecfg.sustain_level = 0.5;
        ecfg.release_seconds = 1.0e-310;
        ISO_CHECK_EQ_INT(syn_envelope_create(srs[i], &ecfg, &env), SYN_OK);
        syn_envelope_trigger(env, 127u, 1.0);
        first = syn_envelope_next_sample(env);
        ISO_CHECK(first > 0.9);
        ISO_CHECK(syn_envelope_stage(env) != SYN_ENV_ATTACK);
        syn_envelope_destroy(&env);
    }

    /* MPE channel isolation & FTZ */
    ISO_CHECK_EQ_INT(syn_voice_allocator_create(4u, SYN_STEAL_QUIETEST, &alloc), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_allocator_allocate(alloc, 16u, 60u, 0.5, &out), SYN_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(syn_voice_allocator_allocate(alloc, 0u, 128u, 0.5, &out), SYN_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(syn_voice_allocator_set_channel_pitch_bend(alloc, 1u, 48.0), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_allocator_set_channel_aftertouch(alloc, 1u, 0.95), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_allocator_set_channel_cc74(alloc, 1u, 0.88), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_allocator_allocate(alloc, 1u, 60u, 0.8, &out), SYN_OK);
    slots = syn_voice_allocator_slots(alloc, &slot_cnt);
    ISO_CHECK_EQ_DBL(slots[out.slot].pitch_bend_semitones, 48.0, 0.0);
    ISO_CHECK_EQ_INT(syn_voice_allocator_release_note(alloc, 1u, 60u, NULL), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_allocator_mark_idle(alloc, out.slot), SYN_OK);
    ISO_CHECK_EQ_INT(syn_voice_allocator_allocate(alloc, 2u, 64u, 0.8, &out), SYN_OK);
    ISO_CHECK_EQ_DBL(slots[out.slot].pitch_bend_semitones, 0.0, 0.0);
    ISO_CHECK_EQ_DBL(slots[out.slot].aftertouch, 0.0, 0.0);
    ISO_CHECK_EQ_DBL(slots[out.slot].cc74, 0.5, 0.0);

    /* Subnormals & -0.0 flushed in allocator */
    {
        double tiny = make_hw_subnormal();
        ISO_CHECK_EQ_INT(syn_voice_allocator_allocate(alloc, 0u, 60u, tiny, &out), SYN_OK);
        ISO_CHECK_EQ_INT(syn_voice_allocator_set_channel_pitch_bend(alloc, 0u, make_neg_zero()), SYN_OK);
        check_clean_sample(slots[out.slot].velocity);
        check_clean_sample(slots[out.slot].pitch_bend_semitones);
    }
    syn_voice_allocator_destroy(&alloc);

    /* 64-voice stress & extreme pitch bend */
    cfg.max_voices = SYN_MAX_VOICES;
    cfg.wavetable.unison_voices = SYN_MAX_UNISON;
    cfg.wavetable.unison_detune_cents = 100.0;
    cfg.wavetable.wavefold_drive = 16.0;
    cfg.wavetable.wavefold_mix = 1.0;
    cfg.wavetable.phase_distortion = 0.95;
    cfg.wavetable.spectral_tilt = 1.0;
    cfg.fm_patch.feedback = 1.0;
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        cfg.fm_patch.operators[i].mod_index = 16.0;
        cfg.fm_patch.operators[i].freq_mode.value = 64.0;
    }
    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_OK);
    for (i = 0u; i < SYN_MAX_VOICES; ++i) {
        ISO_CHECK_EQ_INT(syn_synth_note_on(synth, (uint8_t)(i % 16u), (uint8_t)(36u + i), 1.0, NULL),
                         SYN_OK);
    }
    ISO_CHECK_EQ_UINT(syn_synth_active_voice_count(synth), SYN_MAX_VOICES);
    for (i = 0u; i < 16u; ++i) {
        ISO_CHECK_EQ_INT(syn_synth_set_pitch_bend(synth, (uint8_t)i, 96.0), SYN_OK);
    }
    for (i = 0u; i < 4u; ++i) {
        size_t s;
        ISO_CHECK_EQ_INT(syn_synth_render_block(synth, l, r, 1024u), SYN_OK);
        for (s = 0u; s < 1024u; ++s) {
            check_clean_sample(l[s]);
            check_clean_sample(r[s]);
            ISO_CHECK(t_abs(l[s]) <= 1.0 + 1.0e-12);
            ISO_CHECK(t_abs(r[s]) <= 1.0 + 1.0e-12);
        }
    }
    syn_synth_destroy(&synth);

    /* Warrant contract checks */
    ISO_CHECK_EQ_INT(syn_warrant_validate_sample_rate(8000u, &ok_flag), SYN_OK);
    ISO_CHECK_EQ_INT(ok_flag, 1);
    ISO_CHECK_EQ_INT(syn_warrant_validate_sample_rate(7999u, &ok_flag), SYN_ERR_INVALID_SAMPLE_RATE);
    ISO_CHECK_EQ_INT(syn_warrant_validate_algorithm(32u, &ok_flag), SYN_OK);
    ISO_CHECK_EQ_INT(syn_warrant_validate_algorithm(33u, &ok_flag), SYN_ERR_INVALID_ALGORITHM);
    ISO_CHECK_EQ_INT(syn_warrant_validate_voice_count(64u, &ok_flag), SYN_OK);
    ISO_CHECK_EQ_INT(syn_warrant_validate_voice_count(65u, &ok_flag), SYN_ERR_INVALID_VOICE_COUNT);
    ISO_CHECK_EQ_INT(syn_warrant_validate_block_len(4096u, &ok_flag), SYN_OK);
    ISO_CHECK_EQ_INT(syn_warrant_validate_block_len(4097u, &ok_flag), SYN_ERR_INVALID_BLOCK_SIZE);
    ISO_CHECK_EQ_INT(syn_warrant_validate_wavetable_dims(64u, 2048u, &ok_flag), SYN_OK);
    ISO_CHECK_EQ_INT(syn_warrant_validate_wavetable_dims(65u, 2048u, &ok_flag), SYN_ERR_INVALID_WAVETABLE);
    ISO_CHECK_EQ_INT(syn_warrant_validate_midi_event(15u, 127u, 10000u, &ok_flag), SYN_OK);
    ISO_CHECK_EQ_INT(syn_warrant_validate_midi_event(16u, 60u, 5000u, &ok_flag), SYN_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(syn_warrant_validate_midi_event(0u, 60u, 10001u, &ok_flag), SYN_ERR_INVALID_PARAMETER);
    ISO_CHECK(syn_warrant_clamp_feedback_bps(25000) == 10000);
    ISO_CHECK(syn_warrant_clamp_feedback_bps(-25000) == -10000);
    ISO_CHECK(syn_warrant_clamp_mod_index_bps(500000u) == 160000u);
    ISO_CHECK(syn_warrant_flush_denormal_scaled(0u) == 0u);
    ISO_CHECK(syn_warrant_flush_denormal_scaled(1u) == 1u);

    free(l);
    free(r);
}

static void test_pbt_determinism_and_random_patches(void) {
    syn_splitmix64_t rng;
    size_t trial;
    double *la = (double *)calloc(256u, sizeof(double));
    double *ra = (double *)calloc(256u, sizeof(double));
    double *lb = (double *)calloc(256u, sizeof(double));
    double *rb = (double *)calloc(256u, sizeof(double));

    ISO_CHECK(la != NULL && ra != NULL && lb != NULL && rb != NULL);
    syn_splitmix64_init(&rng, UINT64_C(0x53594E3032464D01));

    for (trial = 0u; trial < 40u; ++trial) {
        double sr = 8000.0 + syn_splitmix64_next_unit_f64(&rng) * (384000.0 - 8000.0);
        syn_fm_patch_config_t patch = syn_fm_patch_default_config();
        syn_fm_voice_t *voice = NULL;
        size_t i;
        size_t s_idx;

        if ((syn_splitmix64_next_u64(&rng) & 3u) == 0u) {
            size_t j;
            patch.routing.kind = SYN_FM_ROUTING_CUSTOM;
            memset(&patch.routing.custom, 0, sizeof(patch.routing.custom));
            for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
                patch.routing.custom.carrier_weights[i] =
                    ((syn_splitmix64_next_u64(&rng) & 1u) == 0u)
                    ? syn_splitmix64_next_unit_f64(&rng)
                    : 0.0;
                patch.routing.custom.feedback[i] = syn_splitmix64_next_bipolar_f64(&rng);
                for (j = 0u; j < SYN_NUM_OPERATORS; ++j) {
                    if (i != j && (syn_splitmix64_next_u64(&rng) % 3u) == 0u) {
                        patch.routing.custom.matrix[i][j] =
                            syn_splitmix64_next_bipolar_f64(&rng) * 16.0;
                    }
                }
            }
        } else {
            patch.routing.kind = SYN_FM_ROUTING_DX7;
            patch.routing.dx7_algorithm =
                (uint8_t)((syn_splitmix64_next_u64(&rng) % SYN_MAX_DX7_ALGORITHMS) + 1u);
        }
        patch.feedback = syn_splitmix64_next_bipolar_f64(&rng);
        for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
            patch.operators[i].freq_mode.kind =
                ((syn_splitmix64_next_u64(&rng) & 3u) == 0u) ? SYN_FREQ_FIXED_HZ : SYN_FREQ_RATIO;
            patch.operators[i].freq_mode.value =
                (patch.operators[i].freq_mode.kind == SYN_FREQ_FIXED_HZ)
                ? (syn_splitmix64_next_unit_f64(&rng) * 20000.0)
                : (syn_splitmix64_next_unit_f64(&rng) * 16.0);
            patch.operators[i].detune_cents = syn_splitmix64_next_bipolar_f64(&rng) * 1200.0;
            patch.operators[i].level = syn_splitmix64_next_unit_f64(&rng);
            patch.operators[i].mod_index = syn_splitmix64_next_unit_f64(&rng) * 16.0;
        }
        ISO_CHECK_EQ_INT(syn_fm_voice_create(sr, &patch, &voice), SYN_OK);
        syn_fm_voice_note_on(voice, (uint8_t)(syn_splitmix64_next_u64(&rng) % 128u), &patch);
        for (s_idx = 0u; s_idx < 128u; ++s_idx) {
            double out = syn_fm_voice_process_sample(
                voice, 20.0 + syn_splitmix64_next_unit_f64(&rng) * 15000.0,
                0.8, 1.0, &patch);
            check_clean_sample(out);
            ISO_CHECK(t_abs(out) <= 1.0 + 1.0e-12);
        }
        syn_fm_voice_destroy(&voice);
    }

    syn_splitmix64_init(&rng, UINT64_C(0x53594E3032535904));
    for (trial = 0u; trial < 10u; ++trial) {
        double sr = 44100.0 + syn_splitmix64_next_unit_f64(&rng) * 51900.0;
        syn_synth_config_t cfg = syn_synth_default_config();
        syn_synth_t *sa = NULL;
        syn_synth_t *sb = NULL;
        size_t step;

        cfg.max_voices = (size_t)((syn_splitmix64_next_u64(&rng) % 16u) + 1u);
        cfg.fm_mix = syn_splitmix64_next_unit_f64(&rng);
        cfg.wt_mix = syn_splitmix64_next_unit_f64(&rng);
        cfg.master_gain = syn_splitmix64_next_unit_f64(&rng) * 2.0;
        cfg.soft_clip = (syn_splitmix64_next_u64(&rng) & 1u) == 0u ? 1 : 0;

        ISO_CHECK_EQ_INT(syn_synth_create(sr, &cfg, &sa), SYN_OK);
        ISO_CHECK_EQ_INT(syn_synth_create(sr, &cfg, &sb), SYN_OK);

        for (step = 0u; step < 12u; ++step) {
            uint8_t ch = (uint8_t)(syn_splitmix64_next_u64(&rng) % 16u);
            uint8_t note = (uint8_t)(24u + (syn_splitmix64_next_u64(&rng) % 72u));
            double vel = 0.1 + syn_splitmix64_next_unit_f64(&rng) * 0.9;
            size_t blk_len = (size_t)((syn_splitmix64_next_u64(&rng) % 256u) + 1u);
            size_t i;

            if ((step % 3u) == 2u) {
                ISO_CHECK_EQ_INT(syn_synth_note_off(sa, ch, note, NULL), SYN_OK);
                ISO_CHECK_EQ_INT(syn_synth_note_off(sb, ch, note, NULL), SYN_OK);
            } else {
                ISO_CHECK_EQ_INT(syn_synth_note_on(sa, ch, note, vel, NULL), SYN_OK);
                ISO_CHECK_EQ_INT(syn_synth_note_on(sb, ch, note, vel, NULL), SYN_OK);
            }
            ISO_CHECK_EQ_INT(syn_synth_render_block(sa, la, ra, blk_len), SYN_OK);
            ISO_CHECK_EQ_INT(syn_synth_render_block(sb, lb, rb, blk_len), SYN_OK);
            for (i = 0u; i < blk_len; ++i) {
                ISO_CHECK(la[i] == lb[i] && ra[i] == rb[i]);
                check_clean_sample(la[i]);
                check_clean_sample(ra[i]);
            }
        }
        syn_synth_destroy(&sa);
        syn_synth_destroy(&sb);
    }

    free(la);
    free(ra);
    free(lb);
    free(rb);
}

static void test_round1_regressions(void) {
    double hw_sub = make_hw_subnormal();
    double res;
    syn_synth_config_t cfg = syn_synth_default_config();
    syn_synth_config_t stored;
    syn_synth_t *synth = NULL;
    size_t i;
    size_t j;

    /* 1. warp_phase_distortion subnormals (5e-324, 1e-35) flush to +0.0 */
    res = syn_warp_phase_distortion(hw_sub, 0.0);
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));
    res = syn_warp_phase_distortion(hw_sub, 0.5);
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));
    res = syn_warp_phase_distortion(1.0e-35, 0.0);
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));
    res = syn_warp_phase_distortion(1.0e-35, 0.5);
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));
    res = syn_warp_phase_distortion(make_neg_zero(), 0.5);
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));
    res = syn_warp_phase_distortion(make_nan(), 0.5);
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));

    /* 2. convex_mix with non-finite t clamps/defaults to tc = 0.0 -> returns a (flushed) */
    ISO_CHECK_EQ_DBL(syn_convex_mix(1.0, 2.0, make_nan()), 1.0, 0.0);
    ISO_CHECK_EQ_DBL(syn_convex_mix(1.0, 2.0, make_pos_inf()), 1.0, 0.0);
    ISO_CHECK_EQ_DBL(syn_convex_mix(1.0, 2.0, make_neg_inf()), 1.0, 0.0);
    res = syn_convex_mix(make_neg_zero(), 2.0, make_nan());
    ISO_CHECK(res == 0.0 && !t_is_neg_zero(res));

    /* 3. FmRouting disabled arm canonicalization */
    cfg.fm_patch.routing.kind = SYN_FM_ROUTING_DX7;
    cfg.fm_patch.routing.dx7_algorithm = 5u;
    cfg.fm_patch.routing.custom.matrix[0][0] = 999999.0;
    cfg.fm_patch.routing.custom.matrix[2][3] = 1.0e-35;
    cfg.fm_patch.routing.custom.carrier_weights[0] = 1.0;
    cfg.fm_patch.routing.custom.carrier_weights[4] = 99.0;
    cfg.fm_patch.routing.custom.feedback[0] = 0.75;
    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_get_config(synth, &stored), SYN_OK);
    ISO_CHECK_EQ_INT((int)stored.fm_patch.routing.kind, (int)SYN_FM_ROUTING_DX7);
    ISO_CHECK_EQ_UINT(stored.fm_patch.routing.dx7_algorithm, 5u);
    for (i = 0u; i < SYN_NUM_OPERATORS; ++i) {
        for (j = 0u; j < SYN_NUM_OPERATORS; ++j) {
            ISO_CHECK(stored.fm_patch.routing.custom.matrix[i][j] == 0.0 &&
                      !t_is_neg_zero(stored.fm_patch.routing.custom.matrix[i][j]));
        }
        ISO_CHECK(stored.fm_patch.routing.custom.carrier_weights[i] == 0.0 &&
                  !t_is_neg_zero(stored.fm_patch.routing.custom.carrier_weights[i]));
        ISO_CHECK(stored.fm_patch.routing.custom.feedback[i] == 0.0 &&
                  !t_is_neg_zero(stored.fm_patch.routing.custom.feedback[i]));
    }
    syn_synth_destroy(&synth);

    cfg = syn_synth_default_config();
    cfg.fm_patch.routing.kind = SYN_FM_ROUTING_CUSTOM;
    cfg.fm_patch.routing.dx7_algorithm = 255u;
    cfg.fm_patch.routing.custom.matrix[0][1] = 2.5;
    ISO_CHECK_EQ_INT(syn_synth_create(48000.0, &cfg, &synth), SYN_OK);
    ISO_CHECK_EQ_INT(syn_synth_get_config(synth, &stored), SYN_OK);
    ISO_CHECK_EQ_INT((int)stored.fm_patch.routing.kind, (int)SYN_FM_ROUTING_CUSTOM);
    ISO_CHECK_EQ_UINT(stored.fm_patch.routing.dx7_algorithm, 1u);
    ISO_CHECK_EQ_DBL(stored.fm_patch.routing.custom.matrix[0][1], 2.5, 0.0);
    syn_synth_destroy(&synth);

    /* 4. 2D from_frames structural pass before sample scan: {NaN_frame, NULL} -> SYN_ERR_NULL_POINTER */
    {
        double *nan_frame = (double *)malloc(64u * sizeof(double));
        const double *ptrs[2];
        syn_wavetable_bank_t *bank = NULL;
        ISO_CHECK(nan_frame != NULL);
        for (i = 0u; i < 64u; ++i) {
            nan_frame[i] = make_nan();
        }
        ptrs[0] = nan_frame;
        ptrs[1] = NULL;
        ISO_CHECK_EQ_INT(syn_wavetable_bank_from_frames(ptrs, 2u, 64u, &bank), SYN_ERR_NULL_POINTER);
        ISO_CHECK(bank == NULL);
        free(nan_frame);
    }
}

int main(void) {
    test_all_32_dx7_algorithms();
    test_dx7_feedback_and_custom_matrix();
    test_wavetable_mipmap_and_unison();
    test_five_stage_envelope_and_hybrid_synth();
    test_hostile_cwe_20_and_400_and_boundaries();
    test_hostile_cwe_681_mpe_64voice_and_warrant();
    test_pbt_determinism_and_random_patches();
    test_round1_regressions();
    return ISO_TEST_RESULT();
}

/*
 * daw_mixer_test.c — Unit, Hostile-Input, Exact-Heap-Boundary & SplitMix64 PBT Tests (pure ISO C17).
 * ===================================================================================================
 */
#include "daw_mixer.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* ================================================================== */
/* Local Helpers (Zero <math.h>, Heap-Safe, Strict -Wconversion)      */
/* ================================================================== */

static double t_abs(double x) {
    return x < 0.0 ? -x : x;
}

static int is_pos_zero_bits(double x) {
    double pz = 0.0;
    return memcmp(&x, &pz, sizeof(double)) == 0;
}

static int is_pos_zero_f32_bits(float x) {
    float pz = 0.0f;
    return memcmp(&x, &pz, sizeof(float)) == 0;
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

static void assert_hygienic(double v, double lo, double hi) {
    double neg_z = make_neg_zero();
    ISO_CHECK((v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX));
    ISO_CHECK(v >= lo && v <= hi);
    ISO_CHECK(v == 0.0 || t_abs(v) >= DAW_MIX_SUBNORMAL_THRESHOLD);
    ISO_CHECK(memcmp(&v, &neg_z, sizeof(double)) != 0);
}

/* ================================================================== */
/* 1. Core Unit Tests (DAW02 Parity)                                  */
/* ================================================================== */

static void test_block_roundtrip_and_pan_energy(void) {
    const double ch0[2] = {0.5, -0.5};
    const double ch1[2] = {0.25, -0.25};
    const double *chans[2];
    daw_mix_audio_block_t *blk = NULL;
    daw_mix_audio_block_t *rec = NULL;
    float interleaved[4];
    const float expected[4] = {0.5f, 0.25f, -0.5f, -0.25f};
    const double pans[5] = {-1.0, -0.5, 0.0, 0.35, 1.0};
    size_t i;

    chans[0] = ch0;
    chans[1] = ch1;
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, chans, 2u, 2u, &blk), DAW_MIX_OK);
    ISO_CHECK(blk != NULL);

    ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_f32(blk, interleaved, 4u), DAW_MIX_OK);
    for (i = 0u; i < 4u; ++i) {
        ISO_CHECK_EQ_DBL((double)interleaved[i], (double)expected[i], 1e-7);
    }

    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f32(2u, 2u, 48000.0, interleaved, 4u, &rec),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_UINT(daw_mix_audio_block_sample_count(rec), 4u);
    for (i = 0u; i < 4u; ++i) {
        ISO_CHECK_EQ_DBL(daw_mix_audio_block_samples(rec)[i],
                         daw_mix_audio_block_samples(blk)[i], 1e-12);
    }

    for (i = 0u; i < 5u; ++i) {
        double l = 0.0;
        double r = 0.0;
        double energy;
        ISO_CHECK_EQ_INT(daw_mix_constant_power_gains(pans[i], &l, &r), DAW_MIX_OK);
        energy = l * l + r * r;
        ISO_CHECK_EQ_DBL(energy, 1.0, 1e-12);
    }

    daw_mix_audio_block_destroy(&blk);
    daw_mix_audio_block_destroy(&rec);
    ISO_CHECK(blk == NULL);
    ISO_CHECK(rec == NULL);
}

static void test_strip_solo_and_pre_post_sends(void) {
    daw_mix_studio_mixer_t *mixer = NULL;
    daw_mix_channel_strip_t *s0 = NULL;
    daw_mix_channel_strip_t *s1 = NULL;
    daw_mix_aux_send_t send_pre;
    daw_mix_aux_send_t send_post;
    size_t idx0 = 99u;
    size_t idx1 = 99u;
    const double ones[4] = {1.0, 1.0, 1.0, 1.0};
    const double eights[4] = {0.8, 0.8, 0.8, 0.8};
    const double *c0[2];
    const double *c1[2];
    daw_mix_audio_block_t *in0 = NULL;
    daw_mix_audio_block_t *in1 = NULL;
    const daw_mix_audio_block_t *inputs[2];
    daw_mix_audio_block_t *out_master = NULL;
    daw_mix_audio_block_t *bus_outs[3] = {NULL, NULL, NULL};
    int soloed = 0;
    size_t i;

    c0[0] = ones;
    c0[1] = ones;
    c1[0] = eights;
    c1[1] = eights;

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 4u, 48000.0, 3u, &mixer), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(2u, &s0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_gain_linear(s0, 0.5), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_pan(s0, -1.0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_aux_send_make(1u, 0.25, 1, &send_pre), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_add_send(s0, &send_pre), DAW_MIX_OK);

    ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(2u, &s1), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_gain_linear(s1, 1.0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_pan(s1, 1.0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_aux_send_make(1u, 0.5, 0, &send_post), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_add_send(s1, &send_post), DAW_MIX_OK);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, s0, &idx0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, s1, &idx1), DAW_MIX_OK);
    ISO_CHECK_EQ_UINT(idx0, 0u);
    ISO_CHECK_EQ_UINT(idx1, 1u);

    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, c0, 2u, 4u, &in0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, c1, 2u, 4u, &in1), DAW_MIX_OK);
    inputs[0] = in0;
    inputs[1] = in1;

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_strip_solo(mixer, 0u, 1, DAW_MIX_SOLO_EXCLUSIVE),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 4u, 48000.0, &out_master), DAW_MIX_OK);
    for (i = 0u; i < 3u; ++i) {
        ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 4u, 48000.0, &bus_outs[i]), DAW_MIX_OK);
    }

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(mixer, inputs, 2u, bus_outs, 3u),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, inputs, 2u, out_master), DAW_MIX_OK);

    for (i = 0u; i < 8u; ++i) {
        ISO_CHECK_EQ_DBL(daw_mix_audio_block_samples(bus_outs[0])[i],
                         daw_mix_audio_block_samples(out_master)[i], 1e-12);
    }
    ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(bus_outs[2], 0u)[0], 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(bus_outs[2], 1u)[0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(bus_outs[1], 0u)[0], 0.25, 1e-12);
    ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(bus_outs[1], 1u)[0], 0.25, 1e-12);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_strip_solo(mixer, 1u, 1, DAW_MIX_SOLO_EXCLUSIVE),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_strip_is_soloed(mixer, 0u, &soloed), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(soloed, 0);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_strip_is_soloed(mixer, 1u, &soloed), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(soloed, 1);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_strip_solo(mixer, 0u, 1, DAW_MIX_SOLO_MULTI),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_strip_is_soloed(mixer, 0u, &soloed), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(soloed, 1);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_strip_is_soloed(mixer, 1u, &soloed), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(soloed, 1);

    daw_mix_channel_strip_destroy(&s0);
    daw_mix_channel_strip_destroy(&s1);
    daw_mix_audio_block_destroy(&in0);
    daw_mix_audio_block_destroy(&in1);
    daw_mix_audio_block_destroy(&out_master);
    for (i = 0u; i < 3u; ++i) {
        daw_mix_audio_block_destroy(&bus_outs[i]);
    }
    daw_mix_studio_mixer_destroy(&mixer);
}

static void test_strip_polarity_and_db_roundtrip(void) {
    double lin = 0.0;
    double db = 0.0;
    daw_mix_channel_strip_t *strip = NULL;
    const double s_in[2] = {0.5, -0.25};
    const double *chans[1];
    daw_mix_audio_block_t *in_blk = NULL;
    daw_mix_audio_block_t *out_blk = NULL;

    ISO_CHECK_EQ_INT(daw_mix_db_to_linear(-6.0, &lin), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_linear_to_db(lin, &db), DAW_MIX_OK);
    ISO_CHECK_EQ_DBL(db, -6.0, 1e-12);

    chans[0] = s_in;
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &strip), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_polarity_invert(strip, 1), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_pan(strip, -1.0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, chans, 1u, 2u, &in_blk), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(1u, 2u, 48000.0, &out_blk), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_process_into(strip, in_blk, 0, out_blk), DAW_MIX_OK);
    ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(out_blk, 0u)[0], -0.5, 1e-12);
    ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(out_blk, 0u)[1], 0.25, 1e-12);

    daw_mix_channel_strip_destroy(&strip);
    daw_mix_audio_block_destroy(&in_blk);
    daw_mix_audio_block_destroy(&out_blk);
}

static void test_automation_curves_and_render(void) {
    daw_mix_automation_lane_t *lane = NULL;
    const daw_mix_automation_point_t pts[4] = {
        {0.0, 0.0, DAW_MIX_CURVE_LINEAR},
        {0.5, 1.0, DAW_MIX_CURVE_STEP},
        {1.0, 2.0, DAW_MIX_CURVE_EXPONENTIAL},
        {2.0, 4.0, DAW_MIX_CURVE_LINEAR}
    };
    double val = 0.0;
    double block[4];
    size_t i;

    ISO_CHECK_EQ_INT(daw_mix_automation_lane_create(0.0, &lane), DAW_MIX_OK);
    for (i = 0u; i < 4u; ++i) {
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_add_point(lane, &pts[i]), DAW_MIX_OK);
    }

    ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(lane, 0.25, &val), DAW_MIX_OK);
    ISO_CHECK_EQ_DBL(val, 0.5, 1e-12);
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(lane, 0.75, &val), DAW_MIX_OK);
    ISO_CHECK_EQ_DBL(val, 1.0, 1e-12);
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(lane, 1.5, &val), DAW_MIX_OK);
    ISO_CHECK(val > 2.0 && val < 3.0);

    ISO_CHECK_EQ_INT(daw_mix_automation_lane_render_block(lane, 0.0, 4.0, block, 4u), DAW_MIX_OK);
    ISO_CHECK_EQ_DBL(block[0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(block[1], 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(block[2], 1.0, 1e-12);
    ISO_CHECK_EQ_DBL(block[3], 1.0, 1e-12);

    daw_mix_automation_lane_destroy(&lane);
}

static void test_meter_and_limiter_ceiling(void) {
    const double pat[4] = {0.0, 0.95, 0.95, 0.0};
    const double *chans[2];
    daw_mix_audio_block_t *blk = NULL;
    daw_mix_meter_snapshot_t snap;
    daw_mix_meter_snapshot_t post;
    daw_mix_limiter_config_t cfg;
    daw_mix_safety_limiter_t *lim = NULL;
    daw_mix_limiter_telemetry_t tel;
    double ceiling = 0.0;
    size_t i;

    chans[0] = pat;
    chans[1] = pat;
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, chans, 2u, 4u, &blk), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(blk, &snap), DAW_MIX_OK);
    ISO_CHECK_EQ_DBL(snap.sample_peak, 0.95, 1e-12);
    ISO_CHECK(snap.true_peak > 1.0);
    ISO_CHECK(snap.true_peak >= snap.sample_peak);

    ISO_CHECK_EQ_INT(daw_mix_db_to_linear(-1.0, &ceiling), DAW_MIX_OK);
    cfg.ceiling_linear = ceiling;
    cfg.lookahead_seconds = 0.0;
    cfg.release_seconds = 0.05;
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_process_block(lim, blk, &tel), DAW_MIX_OK);
    ISO_CHECK(tel.output_peak <= ceiling + 1e-12);
    for (i = 0u; i < daw_mix_audio_block_sample_count(blk); ++i) {
        ISO_CHECK(t_abs(daw_mix_audio_block_samples(blk)[i]) <= ceiling + 1e-12);
    }
    ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(blk, &post), DAW_MIX_OK);
    ISO_CHECK(post.true_peak <= ceiling + 1e-9);

    daw_mix_safety_limiter_destroy(&lim);
    daw_mix_audio_block_destroy(&blk);
}

static void test_bus_diamond_dag_and_atomic_cycle(void) {
    daw_mix_studio_mixer_t *mixer = NULL;
    daw_mix_aux_send_t send;
    size_t order[4];
    size_t order_before[4];
    size_t count = 0u;
    int hp = 0;
    size_t parent = 0u;
    size_t i;

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 4u, 48000.0, 4u, &mixer), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_bus_parent(mixer, 3u, 1, 1u), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_aux_send_make(2u, 0.5, 0, &send), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_bus_send(mixer, 3u, &send), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_get_topo_order(mixer, order_before, 4u, &count),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_UINT(count, 4u);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_bus_parent(mixer, 0u, 1, 3u),
                     DAW_MIX_ERR_CYCLE_DETECTED);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_bus_parent(mixer, 0u, &hp, &parent), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(hp, 0);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_get_topo_order(mixer, order, 4u, &count), DAW_MIX_OK);
    for (i = 0u; i < 4u; ++i) {
        ISO_CHECK_EQ_UINT(order[i], order_before[i]);
    }

    daw_mix_studio_mixer_destroy(&mixer);
}

/* ================================================================== */
/* 2. Hostile Input, Zero-CVE & Family-1 Boundary Tests               */
/* ================================================================== */

static void test_hostile_cwe20_non_finite_ftz_and_enums(void) {
    double bad_vals[3];
    double subnormals[5];
    double out_d = 0.0;
    float out_f = 0.0f;
    int16_t out_i = 0;
    daw_mix_audio_block_t *blk = NULL;
    daw_mix_automation_lane_t *lane = NULL;
    daw_mix_safety_limiter_t *lim = NULL;
    daw_mix_limiter_config_t cfg;
    daw_mix_studio_mixer_t *mixer = NULL;
    const double *ch_ptrs[1];
    daw_mix_automation_point_t bad_pts[2];
    size_t i;

    bad_vals[0] = make_nan();
    bad_vals[1] = make_pos_inf();
    bad_vals[2] = make_neg_inf();

    for (i = 0u; i < 3u; ++i) {
        double bad = bad_vals[i];
        const double bad_arr[2] = {0.0, bad};
        float bad_f32[2];
        double l = 0.0;
        double r = 0.0;
        bad_f32[0] = 0.0f;
        bad_f32[1] = (float)bad;

        ISO_CHECK_EQ_INT(daw_mix_flush_denormal(bad, &out_d), DAW_MIX_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 16u, bad, &blk),
                         DAW_MIX_ERR_NON_FINITE_INPUT);
        ch_ptrs[0] = bad_arr;
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, ch_ptrs, 1u, 2u, &blk),
                         DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(1u, 2u, 48000.0, bad_arr, 2u, &blk),
                         DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f32(1u, 2u, 48000.0, bad_f32, 2u, &blk),
                         DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_db_to_linear(bad, &out_d), DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_linear_to_db(bad, &out_d), DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_constant_power_gains(bad, &l, &r), DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_create(bad, &lane), DAW_MIX_ERR_NON_FINITE_INPUT);
        cfg = daw_mix_limiter_default_config();
        cfg.ceiling_linear = bad;
        ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim),
                         DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_audio(bad, &out_f), DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_finite(bad, &out_f), DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(bad, &out_i), DAW_MIX_ERR_NON_FINITE_INPUT);
    }

    /* FTZ and -0.0 canonicalization */
    subnormals[0] = make_neg_zero();
    subnormals[1] = 1.0e-310;
    subnormals[2] = -1.0e-310;
    subnormals[3] = 1.0e-35;
    subnormals[4] = -1.0e-35;
    for (i = 0u; i < 5u; ++i) {
        ISO_CHECK_EQ_INT(daw_mix_flush_denormal(subnormals[i], &out_d), DAW_MIX_OK);
        ISO_CHECK(is_pos_zero_bits(out_d));
    }
    ch_ptrs[0] = subnormals;
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, ch_ptrs, 1u, 5u, &blk), DAW_MIX_OK);
    for (i = 0u; i < 5u; ++i) {
        ISO_CHECK(is_pos_zero_bits(daw_mix_audio_block_samples(blk)[i]));
    }
    daw_mix_audio_block_destroy(&blk);

    /* Bounds checked BEFORE FTZ: negative subnormal gain/time/ceiling rejected */
    ISO_CHECK_EQ_INT(daw_mix_validate_gain_linear(-1.0e-35, &out_d), DAW_MIX_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_create(0.0, &lane), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(lane, -1.0e-35, &out_d),
                     DAW_MIX_ERR_OUT_OF_RANGE);
    daw_mix_automation_lane_destroy(&lane);

    cfg = daw_mix_limiter_default_config();
    cfg.ceiling_linear = 1.0e-35;
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim),
                     DAW_MIX_ERR_OUT_OF_RANGE);
    cfg.ceiling_linear = 0.0;
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim),
                     DAW_MIX_ERR_OUT_OF_RANGE);
    cfg = daw_mix_limiter_default_config();
    cfg.release_seconds = DAW_MIX_MIN_RELEASE_SECONDS * 0.5;
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim),
                     DAW_MIX_ERR_OUT_OF_RANGE);

    /* Out-of-range domain parameters & invalid enums */
    ISO_CHECK_EQ_INT(daw_mix_db_to_linear(DAW_MIX_MIN_GAIN_DB - 0.1, &out_d),
                     DAW_MIX_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(daw_mix_db_to_linear(DAW_MIX_MAX_GAIN_DB + 0.1, &out_d),
                     DAW_MIX_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(daw_mix_validate_pan(-1.001, &out_d), DAW_MIX_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(daw_mix_validate_pan(1.001, &out_d), DAW_MIX_ERR_OUT_OF_RANGE);

    bad_pts[0].time_seconds = 1.0;
    bad_pts[0].value = 0.0;
    bad_pts[0].curve = DAW_MIX_CURVE_LINEAR;
    bad_pts[1].time_seconds = 0.999;
    bad_pts[1].value = 1.0;
    bad_pts[1].curve = DAW_MIX_CURVE_LINEAR;
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(0.0, bad_pts, 2u, &lane),
                     DAW_MIX_ERR_NON_MONOTONIC_TIME);

    /* Invalid enum domains */
    bad_pts[1].time_seconds = 2.0;
    bad_pts[1].curve = (daw_mix_automation_curve_t)99;
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(0.0, bad_pts, 2u, &lane),
                     DAW_MIX_ERR_OUT_OF_RANGE);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 4u, 48000.0, 2u, &mixer), DAW_MIX_OK);
    {
        daw_mix_channel_strip_t *strip = NULL;
        size_t idx = 0u;
        ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &strip), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, strip, &idx), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_strip_solo(mixer, 0u, 1, (daw_mix_solo_mode_t)77),
                         DAW_MIX_ERR_OUT_OF_RANGE);
        daw_mix_channel_strip_destroy(&strip);
    }
    daw_mix_studio_mixer_destroy(&mixer);
}

static void test_hostile_cwe369_cwe190_cwe400_cwe681(void) {
    daw_mix_audio_block_t *blk = NULL;
    daw_mix_studio_mixer_t *mixer = NULL;
    daw_mix_automation_lane_t *lane = NULL;
    daw_mix_safety_limiter_t *lim = NULL;
    daw_mix_limiter_config_t cfg;
    daw_mix_meter_snapshot_t snap;
    double out_d = 0.0;
    float out_f = 0.0f;
    int16_t out_i = 0;
    size_t count = 0u;
    size_t i;

    /* CWE-369 */
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 16u, 0.0, &blk), DAW_MIX_ERR_ZERO_DIVISION);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(0u, 16u, 48000.0, &blk), DAW_MIX_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 0u, 48000.0, &blk), DAW_MIX_ERR_ZERO_DIMENSION);
    ISO_CHECK_EQ_INT(daw_mix_linear_to_db(0.0, &out_d), DAW_MIX_ERR_ZERO_DIVISION);

    {
        const daw_mix_automation_point_t eq_pts[3] = {
            {0.5, 0.2, DAW_MIX_CURVE_LINEAR},
            {0.5, 0.8, DAW_MIX_CURVE_EXPONENTIAL},
            {1.0, 1.0, DAW_MIX_CURVE_LINEAR}
        };
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(0.0, eq_pts, 3u, &lane), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(lane, 0.5, &out_d), DAW_MIX_OK);
        ISO_CHECK_EQ_DBL(out_d, 0.8, 1e-12);
        daw_mix_automation_lane_destroy(&lane);
    }

    /* CWE-190 */
    ISO_CHECK_EQ_INT(daw_mix_checked_sample_count(DAW_MIX_MAX_CHANNELS, DAW_MIX_MAX_BLOCK_FRAMES, &count),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_UINT(count, DAW_MIX_MAX_CHANNELS * DAW_MIX_MAX_BLOCK_FRAMES);
    ISO_CHECK_EQ_INT(daw_mix_checked_sample_count(SIZE_MAX, 2u, &count),
                     DAW_MIX_ERR_LIMIT_EXCEEDED);

    {
        const daw_mix_automation_point_t ext_pts[2] = {
            {0.0, -DBL_MAX, DAW_MIX_CURVE_LINEAR},
            {1.0, DBL_MAX, DAW_MIX_CURVE_LINEAR}
        };
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(0.0, ext_pts, 2u, &lane), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(lane, 0.5, &out_d), DAW_MIX_OK);
        ISO_CHECK((out_d == out_d) && ((out_d - out_d) == 0.0));
        daw_mix_automation_lane_destroy(&lane);
    }

    {
        const double huge[2] = {1.0e200, -1.0e200};
        const double *chans[1];
        chans[0] = huge;
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, chans, 1u, 2u, &blk), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(blk, &snap), DAW_MIX_OK);
        ISO_CHECK((snap.rms == snap.rms) && ((snap.rms - snap.rms) == 0.0));
        ISO_CHECK(t_abs(snap.rms - 1.0e200) / 1.0e200 < 1e-12);
        daw_mix_audio_block_destroy(&blk);
    }

    /* CWE-400 */
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(DAW_MIX_MAX_CHANNELS + 1u, 16u, 48000.0, &blk),
                     DAW_MIX_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, DAW_MIX_MAX_BLOCK_FRAMES + 1u, 48000.0, &blk),
                     DAW_MIX_ERR_LIMIT_EXCEEDED);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 16u, DAW_MIX_MAX_SAMPLE_RATE_HZ + 1.0, &blk),
                     DAW_MIX_ERR_OUT_OF_RANGE);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 16u, 48000.0, DAW_MIX_MAX_BUSES + 1u, &mixer),
                     DAW_MIX_ERR_LIMIT_EXCEEDED);
    cfg = daw_mix_limiter_default_config();
    cfg.lookahead_seconds = DAW_MIX_MAX_LOOKAHEAD_SECONDS + 0.001;
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim),
                     DAW_MIX_ERR_OUT_OF_RANGE);

    /* MAX_STRIPS + 1 and MAX_SENDS + 1 */
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 4u, 48000.0, 2u, &mixer), DAW_MIX_OK);
    for (i = 0u; i < DAW_MIX_MAX_STRIPS; ++i) {
        daw_mix_channel_strip_t *s = NULL;
        daw_mix_aux_send_t snd;
        size_t idx = 0u;
        ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &s), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_aux_send_make(1u, 0.25, 0, &snd), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_channel_strip_add_send(s, &snd), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_aux_send_make(1u, 0.25, 1, &snd), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_channel_strip_add_send(s, &snd), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, s, &idx), DAW_MIX_OK);
        daw_mix_channel_strip_destroy(&s);
    }
    ISO_CHECK_EQ_UINT(daw_mix_studio_mixer_total_sends(mixer), DAW_MIX_MAX_SENDS);
    {
        daw_mix_channel_strip_t *extra = NULL;
        daw_mix_aux_send_t snd;
        size_t idx = 0u;
        ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &extra), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, extra, &idx),
                         DAW_MIX_ERR_LIMIT_EXCEEDED);
        daw_mix_channel_strip_destroy(&extra);

        ISO_CHECK_EQ_INT(daw_mix_aux_send_make(1u, 0.1, 0, &snd), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip_send(mixer, 0u, &snd),
                         DAW_MIX_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(daw_mix_aux_send_make(0u, 0.1, 0, &snd), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_bus_send(mixer, 1u, &snd),
                         DAW_MIX_ERR_LIMIT_EXCEEDED);
    }
    daw_mix_studio_mixer_destroy(&mixer);

    /* MAX_AUTOMATION_POINTS + 1 (heap allocated to keep stack frame tiny) */
    {
        daw_mix_automation_point_t *pts = (daw_mix_automation_point_t *)malloc(
            DAW_MIX_MAX_AUTOMATION_POINTS * sizeof(daw_mix_automation_point_t));
        daw_mix_automation_point_t extra_pt;
        ISO_CHECK(pts != NULL);
        for (i = 0u; i < DAW_MIX_MAX_AUTOMATION_POINTS; ++i) {
            pts[i].time_seconds = (double)i * 0.001;
            pts[i].value = 0.5;
            pts[i].curve = DAW_MIX_CURVE_LINEAR;
        }
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(
            0.0, pts, DAW_MIX_MAX_AUTOMATION_POINTS, &lane), DAW_MIX_OK);
        extra_pt.time_seconds = 100.0;
        extra_pt.value = 1.0;
        extra_pt.curve = DAW_MIX_CURVE_LINEAR;
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_add_point(lane, &extra_pt),
                         DAW_MIX_ERR_LIMIT_EXCEEDED);
        daw_mix_automation_lane_destroy(&lane);
        free(pts);
    }

    /* CWE-681 */
    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_finite(1.0e300, &out_f), DAW_MIX_OK);
    ISO_CHECK(out_f == FLT_MAX);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_finite(-1.0e300, &out_f), DAW_MIX_OK);
    ISO_CHECK(out_f == -FLT_MAX);

    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_audio(10.0, &out_f), DAW_MIX_OK);
    ISO_CHECK(out_f == 1.0f);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_audio(-10.0, &out_f), DAW_MIX_OK);
    ISO_CHECK(out_f == -1.0f);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_audio(make_neg_zero(), &out_f), DAW_MIX_OK);
    ISO_CHECK(is_pos_zero_f32_bits(out_f));

    ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(100.0, &out_i), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(out_i, INT16_MAX);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(-100.0, &out_i), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(out_i, INT16_MIN);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(1.0, &out_i), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(out_i, 32767);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(-1.0, &out_i), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(out_i, -32768);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(make_neg_zero(), &out_i), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(out_i, 0);
}

static void test_hostile_cwe674_cycles_and_atomic_errors(void) {
    daw_mix_studio_mixer_t *mixer = NULL;
    daw_mix_channel_strip_t *strip = NULL;
    daw_mix_aux_send_t snd;
    daw_mix_audio_block_t *in_blk = NULL;
    daw_mix_audio_block_t *out_blk = NULL;
    const daw_mix_audio_block_t *inputs[1];
    const double halves[4] = {0.5, 0.5, 0.5, 0.5};
    const double *chans[2];
    size_t order[DAW_MIX_MAX_BUSES];
    size_t count = 0u;
    size_t b;
    size_t idx = 0u;

    /* 32-bus acyclic chain */
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 4u, 48000.0, DAW_MIX_MAX_BUSES, &mixer),
                     DAW_MIX_OK);
    for (b = 1u; b < DAW_MIX_MAX_BUSES; ++b) {
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_bus_parent(mixer, b, 1, b - 1u), DAW_MIX_OK);
    }
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_get_topo_order(mixer, order, DAW_MIX_MAX_BUSES, &count),
                     DAW_MIX_OK);
    ISO_CHECK_EQ_UINT(count, DAW_MIX_MAX_BUSES);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_bus_parent(mixer, 5u, 1, 5u),
                     DAW_MIX_ERR_CYCLE_DETECTED);
    ISO_CHECK_EQ_INT(daw_mix_aux_send_make(5u, 0.5, 0, &snd), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_bus_send(mixer, 5u, &snd),
                     DAW_MIX_ERR_CYCLE_DETECTED);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_set_bus_parent(mixer, 0u, 1, DAW_MIX_MAX_BUSES - 1u),
                     DAW_MIX_ERR_CYCLE_DETECTED);
    ISO_CHECK_EQ_INT(daw_mix_aux_send_make(10u, 0.5, 1, &snd), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_bus_send(mixer, 1u, &snd),
                     DAW_MIX_ERR_CYCLE_DETECTED);

    ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(DAW_MIX_MAX_BUSES - 1u, &strip), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_set_pan(strip, -1.0), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, strip, &idx), DAW_MIX_OK);
    daw_mix_channel_strip_destroy(&strip);

    chans[0] = halves;
    chans[1] = halves;
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, chans, 2u, 4u, &in_blk), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 4u, 48000.0, &out_blk), DAW_MIX_OK);
    inputs[0] = in_blk;
    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, inputs, 1u, out_blk), DAW_MIX_OK);
    ISO_CHECK(daw_mix_audio_block_channel(out_blk, 0u)[0] > 0.0);

    daw_mix_audio_block_destroy(&in_blk);
    daw_mix_audio_block_destroy(&out_blk);
    daw_mix_studio_mixer_destroy(&mixer);

    /* Atomic error paths */
    {
        const double d_vals[2] = {1.0, 2.0};
        const double o_vals[2] = {1.0, DBL_MAX};
        const double *d_ch[1];
        const double *o_ch[1];
        daw_mix_audio_block_t *dst = NULL;
        daw_mix_audio_block_t *src = NULL;
        float f32_out[3] = {0.77f, 0.77f, 0.77f};
        int16_t i16_out[3] = {1234, 1234, 1234};
        double auto_out[4] = {99.0, 99.0, 99.0, 99.0};
        daw_mix_automation_lane_t *lane = NULL;

        d_ch[0] = d_vals;
        o_ch[0] = o_vals;
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, d_ch, 1u, 2u, &dst), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, o_ch, 1u, 2u, &src), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_accumulate_from(dst, src, 2.0),
                         DAW_MIX_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(dst, 0u)[0], 1.0, 1e-12);
        ISO_CHECK_EQ_DBL(daw_mix_audio_block_channel(dst, 0u)[1], 2.0, 1e-12);

        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_f32(dst, f32_out, 3u),
                         DAW_MIX_ERR_DIMENSION_MISMATCH);
        ISO_CHECK_EQ_DBL((double)f32_out[0], 0.77, 1e-6);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_i16(dst, i16_out, 3u),
                         DAW_MIX_ERR_DIMENSION_MISMATCH);
        ISO_CHECK_EQ_INT(i16_out[0], 1234);

        ISO_CHECK_EQ_INT(daw_mix_automation_lane_create(0.5, &lane), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_render_block(lane, make_nan(), 48000.0, auto_out, 4u),
                         DAW_MIX_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_DBL(auto_out[0], 99.0, 1e-12);

        daw_mix_automation_lane_destroy(&lane);
        daw_mix_audio_block_destroy(&dst);
        daw_mix_audio_block_destroy(&src);
    }
}

static void test_hostile_null_aliasing_destroy_and_exact_heap_boundaries(void) {
    daw_mix_audio_block_t *blk = NULL;
    daw_mix_channel_strip_t *strip = NULL;
    daw_mix_studio_mixer_t *mixer = NULL;
    daw_mix_automation_lane_t *lane = NULL;
    daw_mix_safety_limiter_t *lim = NULL;
    daw_mix_meter_snapshot_t snap;
    daw_mix_limiter_telemetry_t tel;
    double out_d = 0.0;
    float out_f = 0.0f;
    int16_t out_i = 0;

    /* NULL pointer checks */
    ISO_CHECK_EQ_INT(daw_mix_flush_denormal(0.0, NULL), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_validate_finite(0.0, NULL), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_validate_sample_rate(48000.0, NULL), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 4u, 48000.0, NULL), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, NULL, 2u, 4u, &blk),
                     DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(2u, 4u, 48000.0, NULL, 8u, &blk),
                     DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(NULL, &snap), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, NULL, &lim),
                     DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_safety_limiter_process_block(NULL, NULL, &tel),
                     DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_automation_lane_value_at_time(NULL, 0.0, &out_d),
                     DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_audio(0.0, NULL), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_i16_pcm(0.0, NULL), DAW_MIX_ERR_NULL_POINTER);
    ISO_CHECK_EQ_INT(daw_mix_f64_to_f32_finite(0.0, NULL), DAW_MIX_ERR_NULL_POINTER);

    /* Idempotent destroy (CWE-415 / CWE-416) */
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(1u, 4u, 48000.0, &blk), DAW_MIX_OK);
    daw_mix_audio_block_destroy(&blk);
    ISO_CHECK(blk == NULL);
    daw_mix_audio_block_destroy(&blk);
    daw_mix_audio_block_destroy(NULL);

    ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &strip), DAW_MIX_OK);
    daw_mix_channel_strip_destroy(&strip);
    ISO_CHECK(strip == NULL);
    daw_mix_channel_strip_destroy(&strip);

    ISO_CHECK_EQ_INT(daw_mix_automation_lane_create(0.0, &lane), DAW_MIX_OK);
    daw_mix_automation_lane_destroy(&lane);
    ISO_CHECK(lane == NULL);
    daw_mix_automation_lane_destroy(&lane);

    {
        daw_mix_limiter_config_t cfg = daw_mix_limiter_default_config();
        ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(1u, 48000.0, &cfg, &lim), DAW_MIX_OK);
        daw_mix_safety_limiter_destroy(&lim);
        ISO_CHECK(lim == NULL);
        daw_mix_safety_limiter_destroy(&lim);
    }

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(1u, 4u, 48000.0, 2u, &mixer), DAW_MIX_OK);
    daw_mix_studio_mixer_destroy(&mixer);
    ISO_CHECK(mixer == NULL);
    daw_mix_studio_mixer_destroy(&mixer);

    /* Aliasing checks */
    ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 4u, 48000.0, &blk), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_copy_from(blk, blk), DAW_MIX_ERR_ALIASING);
    ISO_CHECK_EQ_INT(daw_mix_audio_block_accumulate_from(blk, blk, 1.0), DAW_MIX_ERR_ALIASING);

    ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &strip), DAW_MIX_OK);
    ISO_CHECK_EQ_INT(daw_mix_channel_strip_process_into(strip, blk, 0, blk), DAW_MIX_ERR_ALIASING);

    ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 4u, 48000.0, 2u, &mixer), DAW_MIX_OK);
    {
        size_t idx = 0u;
        const daw_mix_audio_block_t *ins[1];
        daw_mix_audio_block_t *outs[2];
        daw_mix_audio_block_t *b1 = NULL;
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, strip, &idx), DAW_MIX_OK);
        ins[0] = blk;
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, ins, 1u, blk), DAW_MIX_ERR_ALIASING);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 4u, 48000.0, &b1), DAW_MIX_OK);
        outs[0] = b1;
        outs[1] = b1;
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(mixer, ins, 1u, outs, 2u),
                         DAW_MIX_ERR_ALIASING);
        outs[1] = blk;
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(mixer, ins, 1u, outs, 2u),
                         DAW_MIX_ERR_ALIASING);
        daw_mix_audio_block_destroy(&b1);
    }
    daw_mix_studio_mixer_destroy(&mixer);
    daw_mix_channel_strip_destroy(&strip);
    daw_mix_audio_block_destroy(&blk);

    /* Exact-length heap boundary tests (0-byte, truncated, exact-size malloc) */
    {
        double *zero_buf = (double *)malloc(sizeof(double)); /* passed with 0 len */
        double *exact_in = (double *)malloc(4u * sizeof(double));
        double *trunc_in = (double *)malloc(3u * sizeof(double));
        float *exact_f32 = (float *)malloc(4u * sizeof(float));
        int16_t *exact_i16 = (int16_t *)malloc(4u * sizeof(int16_t));
        daw_mix_automation_point_t *exact_pts = (daw_mix_automation_point_t *)malloc(
            2u * sizeof(daw_mix_automation_point_t));
        size_t *exact_ord = (size_t *)malloc(2u * sizeof(size_t));
        size_t count = 0u;

        ISO_CHECK(zero_buf != NULL && exact_in != NULL && trunc_in != NULL &&
                  exact_f32 != NULL && exact_i16 != NULL && exact_pts != NULL && exact_ord != NULL);

        zero_buf[0] = 0.0;
        exact_in[0] = 0.25; exact_in[1] = -0.25; exact_in[2] = 0.5; exact_in[3] = -0.5;
        trunc_in[0] = 0.25; trunc_in[1] = -0.25; trunc_in[2] = 0.5;

        /* 0-byte / truncated inputs rejected before scanning */
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(2u, 2u, 48000.0, zero_buf, 0u, &blk),
                         DAW_MIX_ERR_DIMENSION_MISMATCH);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(2u, 2u, 48000.0, trunc_in, 3u, &blk),
                         DAW_MIX_ERR_DIMENSION_MISMATCH);

        /* Exact-size 1-element malloc structural-before-scan tests (CWE-125 regression) */
        {
            const daw_mix_audio_block_t **exact_1_ins = (const daw_mix_audio_block_t **)malloc(
                1u * sizeof(*exact_1_ins));
            daw_mix_audio_block_t **exact_1_bus = (daw_mix_audio_block_t **)malloc(
                1u * sizeof(*exact_1_bus));
            daw_mix_audio_block_t **exact_2_bus = (daw_mix_audio_block_t **)malloc(
                2u * sizeof(*exact_2_bus));
            const double **exact_1_ch = (const double **)malloc(1u * sizeof(*exact_1_ch));
            float *exact_1_f32 = (float *)malloc(1u * sizeof(float));
            daw_mix_automation_point_t *exact_1_pt = (daw_mix_automation_point_t *)malloc(
                1u * sizeof(*exact_1_pt));
            daw_mix_audio_block_t *in1 = NULL;
            daw_mix_audio_block_t *out1 = NULL;
            daw_mix_audio_block_t *b0 = NULL;
            daw_mix_audio_block_t *b1 = NULL;
            size_t sidx = 0u;
            daw_mix_limiter_config_t lcfg = daw_mix_limiter_default_config();

            ISO_CHECK(exact_1_ins != NULL && exact_1_bus != NULL && exact_2_bus != NULL &&
                      exact_1_ch != NULL && exact_1_f32 != NULL && exact_1_pt != NULL);

            exact_1_f32[0] = 0.25f;
            exact_1_ch[0] = zero_buf;
            exact_1_pt[0].time_seconds = 0.0;
            exact_1_pt[0].value = 0.5;
            exact_1_pt[0].curve = DAW_MIX_CURVE_LINEAR;

            /* AudioBlock: mismatched count & MAX + 1 on 1-element heap buffer */
            ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(2u, 2u, 48000.0, zero_buf, 1u, &blk),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f32(2u, 2u, 48000.0, exact_1_f32, 1u, &blk),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(
                                 1u, DAW_MIX_MAX_BLOCK_FRAMES + 1u, 48000.0,
                                 zero_buf, DAW_MIX_MAX_BLOCK_FRAMES + 1u, &blk),
                             DAW_MIX_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(
                                 48000.0, exact_1_ch, DAW_MIX_MAX_CHANNELS + 1u, 1u, &blk),
                             DAW_MIX_ERR_LIMIT_EXCEEDED);

            /* AutomationLane: MAX + 1 on 1-element heap buffer & render_block bounds */
            ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(
                                 0.0, exact_1_pt, DAW_MIX_MAX_AUTOMATION_POINTS + 1u, &lane),
                             DAW_MIX_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(0.0, exact_1_pt, 1u, &lane), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_automation_lane_render_block(
                                 lane, 0.0, 48000.0, zero_buf, DAW_MIX_MAX_BLOCK_FRAMES + 1u),
                             DAW_MIX_ERR_LIMIT_EXCEEDED);
            daw_mix_automation_lane_destroy(&lane);

            /* SafetyLimiter: 1-channel block vs 2-channel limiter rejected before scan */
            ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(1u, 1u, 48000.0, zero_buf, 1u, &in1),
                             DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &lcfg, &lim), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_safety_limiter_process_block(lim, in1, &tel),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            daw_mix_safety_limiter_destroy(&lim);
            daw_mix_audio_block_destroy(&in1);

            /* StudioMixer: 1 strip allocated, caller passes strip_input_count == 2 (CWE-125) */
            ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(2u, 2u, 48000.0, exact_in, 4u, &in1),
                             DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 2u, 48000.0, &out1), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 2u, 48000.0, &b0), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_audio_block_create(2u, 2u, 48000.0, &b1), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_channel_strip_create(0u, &strip), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 2u, 48000.0, 2u, &mixer), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_add_strip(mixer, strip, &sidx), DAW_MIX_OK);

            exact_1_ins[0] = in1;
            exact_1_bus[0] = b0;
            exact_2_bus[0] = b0;
            exact_2_bus[1] = b1;

            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, exact_1_ins, 2u, out1),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, exact_1_ins, 0u, out1),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, NULL, 1u, out1),
                             DAW_MIX_ERR_NULL_POINTER);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(
                                 mixer, exact_1_ins, 2u, exact_2_bus, 2u),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(
                                 mixer, exact_1_ins, 1u, exact_1_bus, 3u),
                             DAW_MIX_ERR_DIMENSION_MISMATCH);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(
                                 mixer, NULL, 1u, exact_2_bus, 2u),
                             DAW_MIX_ERR_NULL_POINTER);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process(mixer, exact_1_ins, 1u, out1), DAW_MIX_OK);
            ISO_CHECK_EQ_INT(daw_mix_studio_mixer_process_with_bus_outputs(
                                 mixer, exact_1_ins, 1u, exact_2_bus, 2u),
                             DAW_MIX_OK);

            daw_mix_studio_mixer_destroy(&mixer);
            daw_mix_channel_strip_destroy(&strip);
            daw_mix_audio_block_destroy(&in1);
            daw_mix_audio_block_destroy(&out1);
            daw_mix_audio_block_destroy(&b0);
            daw_mix_audio_block_destroy(&b1);
            free((void *)exact_1_ins);
            free(exact_1_bus);
            free(exact_2_bus);
            free((void *)exact_1_ch);
            free(exact_1_f32);
            free(exact_1_pt);
        }

        /* Exact-size malloc roundtrip proves zero 1-byte over-reads/over-writes */
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(2u, 2u, 48000.0, exact_in, 4u, &blk),
                         DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_f64(blk, exact_in, 4u), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_f32(blk, exact_f32, 4u), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_i16(blk, exact_i16, 4u), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_f64(blk, trunc_in, 3u),
                         DAW_MIX_ERR_DIMENSION_MISMATCH);
        daw_mix_audio_block_destroy(&blk);

        exact_pts[0].time_seconds = 0.0; exact_pts[0].value = 1.0; exact_pts[0].curve = DAW_MIX_CURVE_LINEAR;
        exact_pts[1].time_seconds = 1.0; exact_pts[1].value = 3.0; exact_pts[1].curve = DAW_MIX_CURVE_LINEAR;
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_from_points(0.0, exact_pts, 2u, &lane), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_render_block(lane, 0.0, 2.0, exact_in, 4u), DAW_MIX_OK);
        ISO_CHECK_EQ_DBL(exact_in[0], 1.0, 1e-12);
        ISO_CHECK_EQ_DBL(exact_in[1], 2.0, 1e-12);
        ISO_CHECK_EQ_DBL(exact_in[2], 3.0, 1e-12);
        ISO_CHECK_EQ_DBL(exact_in[3], 3.0, 1e-12);
        ISO_CHECK_EQ_INT(daw_mix_automation_lane_render_block(lane, 0.0, 2.0, zero_buf, 0u),
                         DAW_MIX_ERR_ZERO_DIMENSION);
        daw_mix_automation_lane_destroy(&lane);

        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_create(2u, 2u, 48000.0, 2u, &mixer), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_studio_mixer_get_topo_order(mixer, exact_ord, 2u, &count), DAW_MIX_OK);
        ISO_CHECK_EQ_UINT(count, 2u);
        daw_mix_studio_mixer_destroy(&mixer);

        free(zero_buf);
        free(exact_in);
        free(trunc_in);
        free(exact_f32);
        free(exact_i16);
        free(exact_pts);
        free(exact_ord);
    }
    (void)out_f;
    (void)out_i;
}

static void test_hostile_limiter_all_lookaheads(void) {
    const double pat0[4] = {0.0, 0.95, 0.95, 0.0};
    const double pat1[4] = {0.0, 0.0, 0.95, 0.95};
    const double *patterns[2];
    const double lookaheads[3] = {0.0, 1.0 / 48000.0, 0.002};
    double ceilings[2];
    size_t ci;
    size_t li;
    size_t pi;

    patterns[0] = pat0;
    patterns[1] = pat1;
    ceilings[0] = 1.0;
    ISO_CHECK_EQ_INT(daw_mix_db_to_linear(-1.0, &ceilings[1]), DAW_MIX_OK);

    for (ci = 0u; ci < 2u; ++ci) {
        for (li = 0u; li < 3u; ++li) {
            for (pi = 0u; pi < 2u; ++pi) {
                const double *chans[2];
                daw_mix_audio_block_t *blk = NULL;
                daw_mix_safety_limiter_t *lim = NULL;
                daw_mix_limiter_config_t cfg;
                daw_mix_limiter_telemetry_t tel;
                daw_mix_meter_snapshot_t post;

                chans[0] = patterns[pi];
                chans[1] = patterns[pi];
                ISO_CHECK_EQ_INT(daw_mix_audio_block_from_channels(48000.0, chans, 2u, 4u, &blk),
                                 DAW_MIX_OK);
                cfg.ceiling_linear = ceilings[ci];
                cfg.lookahead_seconds = lookaheads[li];
                cfg.release_seconds = 0.05;
                ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(2u, 48000.0, &cfg, &lim), DAW_MIX_OK);
                ISO_CHECK_EQ_INT(daw_mix_safety_limiter_process_block(lim, blk, &tel), DAW_MIX_OK);
                ISO_CHECK(tel.input_true_peak > 1.0);
                ISO_CHECK(tel.output_peak <= ceilings[ci] + 1e-12);
                ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(blk, &post), DAW_MIX_OK);
                ISO_CHECK(post.true_peak <= ceilings[ci] + 1e-9);

                daw_mix_safety_limiter_destroy(&lim);
                daw_mix_audio_block_destroy(&blk);
            }
        }
    }
}

/* ================================================================== */
/* 3. SplitMix64 Property-Based Tests                                 */
/* ================================================================== */

static void test_pbt_pan_mixer_automation_limiter(void) {
    splitmix64_t rng;
    size_t iter;

    rng.state = UINT64_C(0xDA02111122223333);
    for (iter = 0u; iter < 60u; ++iter) {
        double pan = sm_bipolar(&rng);
        double l = 0.0;
        double r = 0.0;
        size_t ch = 1u + (size_t)sm_bounded(&rng, 6u);
        size_t frames = 1u + (size_t)sm_bounded(&rng, 32u);
        size_t total = ch * frames;
        double *raw = (double *)malloc(total * sizeof(double));
        double *out = (double *)malloc(total * sizeof(double));
        daw_mix_audio_block_t *blk = NULL;
        size_t i;

        ISO_CHECK_EQ_INT(daw_mix_constant_power_gains(pan, &l, &r), DAW_MIX_OK);
        ISO_CHECK_EQ_DBL(l * l + r * r, 1.0, 1e-12);

        ISO_CHECK(raw != NULL && out != NULL);
        for (i = 0u; i < total; ++i) {
            raw[i] = sm_bipolar(&rng) * 0.99;
        }
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(ch, frames, 48000.0, raw, total, &blk),
                         DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_audio_block_to_interleaved_f64(blk, out, total), DAW_MIX_OK);
        for (i = 0u; i < total; ++i) {
            assert_hygienic(out[i], -1.0, 1.0);
        }
        daw_mix_audio_block_destroy(&blk);
        free(raw);
        free(out);
    }

    rng.state = UINT64_C(0xDA02777788889999);
    for (iter = 0u; iter < 40u; ++iter) {
        size_t ch = 1u + (size_t)sm_bounded(&rng, 6u);
        size_t frames = 16u + (size_t)sm_bounded(&rng, 64u);
        size_t total = ch * frames;
        double sr = 8000.0 + sm_unit(&rng) * 88000.0;
        double ceiling_db = -18.0 + sm_unit(&rng) * 18.0;
        double ceiling = 0.0;
        double lookahead = (sm_bounded(&rng, 2u) == 0u) ? 0.0 : sm_unit(&rng) * 0.01;
        double *raw = (double *)malloc(total * sizeof(double));
        daw_mix_audio_block_t *blk = NULL;
        daw_mix_meter_snapshot_t pre;
        daw_mix_meter_snapshot_t post;
        daw_mix_limiter_config_t cfg;
        daw_mix_safety_limiter_t *lim = NULL;
        daw_mix_limiter_telemetry_t tel;
        size_t i;

        ISO_CHECK_EQ_INT(daw_mix_db_to_linear(ceiling_db, &ceiling), DAW_MIX_OK);
        ISO_CHECK(raw != NULL);
        for (i = 0u; i < total; ++i) {
            raw[i] = sm_bipolar(&rng) * 4.0;
        }
        ISO_CHECK_EQ_INT(daw_mix_audio_block_from_interleaved_f64(ch, frames, sr, raw, total, &blk),
                         DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(blk, &pre), DAW_MIX_OK);
        ISO_CHECK(pre.true_peak >= pre.sample_peak);
        ISO_CHECK(pre.rms >= 0.0 && pre.rms <= pre.sample_peak + 1e-12);

        cfg.ceiling_linear = ceiling;
        cfg.lookahead_seconds = lookahead;
        cfg.release_seconds = 0.01 + sm_unit(&rng) * 0.2;
        ISO_CHECK_EQ_INT(daw_mix_safety_limiter_create(ch, sr, &cfg, &lim), DAW_MIX_OK);
        ISO_CHECK_EQ_INT(daw_mix_safety_limiter_process_block(lim, blk, &tel), DAW_MIX_OK);
        ISO_CHECK(tel.output_peak <= ceiling + 1e-12);
        for (i = 0u; i < total; ++i) {
            assert_hygienic(daw_mix_audio_block_samples(blk)[i], -ceiling - 1e-12, ceiling + 1e-12);
        }
        ISO_CHECK_EQ_INT(daw_mix_meter_measure_block(blk, &post), DAW_MIX_OK);
        ISO_CHECK(post.true_peak <= ceiling + 1e-9);

        daw_mix_safety_limiter_destroy(&lim);
        daw_mix_audio_block_destroy(&blk);
        free(raw);
    }
}

int main(void) {
    test_block_roundtrip_and_pan_energy();
    test_strip_solo_and_pre_post_sends();
    test_strip_polarity_and_db_roundtrip();
    test_automation_curves_and_render();
    test_meter_and_limiter_ceiling();
    test_bus_diamond_dag_and_atomic_cycle();

    test_hostile_cwe20_non_finite_ftz_and_enums();
    test_hostile_cwe369_cwe190_cwe400_cwe681();
    test_hostile_cwe674_cycles_and_atomic_errors();
    test_hostile_null_aliasing_destroy_and_exact_heap_boundaries();
    test_hostile_limiter_all_lookaheads();

    test_pbt_pan_mixer_automation_limiter();
    return ISO_TEST_RESULT();
}

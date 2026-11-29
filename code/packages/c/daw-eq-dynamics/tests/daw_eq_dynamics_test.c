/*
 * daw_eq_dynamics_test.c — Unit, Hostile/Zero-CVE, Exact-Heap-Boundary, and
 * SplitMix64 PBT test suite for c/daw-eq-dynamics (pure ISO C17, zero <math.h>).
 */
#include "daw_eq_dynamics.h"
#include "iso_test.h"

#include <float.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define TEST_TWO_PI 6.28318530717958647692528676655900577
#define TEST_INV_P2 0.63661977236758134307553505349005745

static uint32_t t_bits_of_f(float x) {
    uint32_t b = 0u;
    memcpy(&b, &x, sizeof(b));
    return b;
}

static uint64_t t_bits_of(double x) {
    uint64_t b = 0u;
    memcpy(&b, &x, sizeof(b));
    return b;
}

static double t_double_of(uint64_t b) {
    double x = 0.0;
    memcpy(&x, &b, sizeof(x));
    return x;
}

static double t_fabs(double x) {
    return t_double_of(t_bits_of(x) & UINT64_C(0x7FFFFFFFFFFFFFFF));
}

static int t_isfinite(double x) {
    return ((t_bits_of(x) >> 52) & UINT64_C(0x7FF)) != UINT64_C(0x7FF);
}

static double t_nan(void) { return t_double_of(UINT64_C(0x7FF8000000000000)); }
static double t_inf(void) { return t_double_of(UINT64_C(0x7FF0000000000000)); }
static double t_ninf(void) { return t_double_of(UINT64_C(0xFFF0000000000000)); }
static double t_neg_zero(void) { return t_double_of(UINT64_C(0x8000000000000000)); }

static void t_sincos(double x, double *sout, double *cout) {
    static const double PIO2_HI = 1.57079632673412561417;
    static const double PIO2_LO = 6.07710050650619224932e-11;
    double q_raw, r, z, s, c;
    int64_t q;
    int quad;

    if (t_fabs(x) > 1.0e6) {
        int64_t turns = (int64_t)(x / TEST_TWO_PI);
        x -= (double)turns * TEST_TWO_PI;
    }
    q_raw = x * TEST_INV_P2;
    q = (int64_t)(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    r = (x - (double)q * PIO2_HI) - (double)q * PIO2_LO;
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
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0: *sout = s;  *cout = c;  break;
        case 1: *sout = c;  *cout = -s; break;
        case 2: *sout = -s; *cout = -c; break;
        default: *sout = -c; *cout = s; break;
    }
}

static double t_sin(double x) {
    double s = 0.0, c = 0.0;
    t_sincos(x, &s, &c);
    return s;
}

static double t_cos(double x) {
    double s = 0.0, c = 0.0;
    t_sincos(x, &s, &c);
    return c;
}

static double *alloc_sine_wave(double freq_hz, double sr, size_t len, double amp) {
    double *buf = (double *)malloc(len * sizeof(double));
    size_t i;
    if (buf == NULL) return NULL;
    for (i = 0u; i < len; ++i) {
        buf[i] = amp * t_sin(TEST_TWO_PI * freq_hz * (double)i / sr);
    }
    return buf;
}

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
    uint64_t threshold = (UINT64_C(0) - n) % n;
    for (;;) {
        uint64_t x = sm64_next(rng);
        if (x >= threshold) return x % n;
    }
}

static double sm64_unit(splitmix64_t *rng) {
    return (double)(sm64_next(rng) >> 11) / 9007199254740992.0;
}

static double sm64_bipolar(splitmix64_t *rng) {
    return sm64_unit(rng) * 2.0 - 1.0;
}

static void check_hygienic(double v) {
    ISO_CHECK(t_isfinite(v));
    ISO_CHECK(v == 0.0 || t_fabs(v) >= DAW_SUBNORMAL_THRESHOLD);
    ISO_CHECK(t_bits_of(v) != t_bits_of(t_neg_zero()));
}

static void test_eq_all_band_types_and_topologies(void) {
    const daw_eq_band_type_t types[7] = {
        DAW_EQ_HPF, DAW_EQ_LPF, DAW_EQ_BANDPASS, DAW_EQ_NOTCH,
        DAW_EQ_PEAKING, DAW_EQ_LOW_SHELF, DAW_EQ_HIGH_SHELF
    };
    const daw_eq_topology_t topos[2] = { DAW_EQ_ZDF_SVF, DAW_EQ_BIQUAD_DF2T };
    size_t t_idx;

    for (t_idx = 0u; t_idx < 2u; ++t_idx) {
        daw_eq_band_t bands[7];
        daw_parametric_eq_t *eq = NULL;
        double *l = NULL, *r = NULL;
        double *ptrs[2];
        size_t i;

        for (i = 0u; i < 7u; ++i) {
            bands[i] = daw_eq_band_default();
            bands[i].band_type = types[i];
            bands[i].topology = topos[t_idx];
            bands[i].freq_hz = 120.0 * (double)(i + 1u);
            bands[i].q = 0.707;
            bands[i].gain_db = (types[i] == DAW_EQ_PEAKING ||
                                types[i] == DAW_EQ_LOW_SHELF ||
                                types[i] == DAW_EQ_HIGH_SHELF) ? 6.0 : 0.0;
        }
        ISO_CHECK(daw_parametric_eq_create(48000.0, 2u, bands, 7u, &eq) == DAW_OK);
        ISO_CHECK(eq != NULL);
        ISO_CHECK_EQ_UINT(daw_parametric_eq_band_count(eq), 7u);
        for (i = 0u; i < 7u; ++i) {
            double rad = 1.0;
            ISO_CHECK(daw_parametric_eq_band_max_pole_radius(eq, i, &rad) == DAW_OK);
            ISO_CHECK(rad < 1.0);
        }
        l = alloc_sine_wave(1000.0, 48000.0, 512u, 0.5);
        r = alloc_sine_wave(1000.0, 48000.0, 512u, 0.5);
        ISO_CHECK(l != NULL && r != NULL);
        ptrs[0] = l; ptrs[1] = r;
        ISO_CHECK(daw_parametric_eq_process_block(eq, ptrs, 2u, 512u) == DAW_OK);
        for (i = 0u; i < 512u; ++i) {
            check_hygienic(l[i]);
            check_hygienic(r[i]);
        }
        free(l);
        free(r);
        daw_parametric_eq_destroy(&eq);
        ISO_CHECK(eq == NULL);
        daw_parametric_eq_destroy(&eq);
        ISO_CHECK(eq == NULL);
    }
}

static void test_eq_notch_and_peaking_accuracy(void) {
    daw_eq_band_t nb = daw_eq_band_default();
    daw_eq_band_t pb = daw_eq_band_default();
    daw_parametric_eq_t *notch = NULL, *peak = NULL;
    double *sig = NULL, *sig2 = NULL, *ptrs[1];
    double steady_peak = 0.0, boosted_peak = 0.0;
    size_t i;

    nb.band_type = DAW_EQ_NOTCH;
    nb.topology = DAW_EQ_ZDF_SVF;
    nb.freq_hz = 1000.0;
    nb.q = 5.0;
    ISO_CHECK(daw_parametric_eq_create(48000.0, 1u, &nb, 1u, &notch) == DAW_OK);
    sig = alloc_sine_wave(1000.0, 48000.0, 4096u, 1.0);
    ptrs[0] = sig;
    ISO_CHECK(daw_parametric_eq_process_block(notch, ptrs, 1u, 4096u) == DAW_OK);
    for (i = 3072u; i < 4096u; ++i) {
        double a = t_fabs(sig[i]);
        if (a > steady_peak) steady_peak = a;
    }
    ISO_CHECK(steady_peak < 0.05);
    free(sig);
    daw_parametric_eq_destroy(&notch);

    pb.band_type = DAW_EQ_PEAKING;
    pb.topology = DAW_EQ_BIQUAD_DF2T;
    pb.freq_hz = 1000.0;
    pb.q = 2.0;
    pb.gain_db = 6.0;
    ISO_CHECK(daw_parametric_eq_create(48000.0, 1u, &pb, 1u, &peak) == DAW_OK);
    sig2 = alloc_sine_wave(1000.0, 48000.0, 4096u, 0.25);
    ptrs[0] = sig2;
    ISO_CHECK(daw_parametric_eq_process_block(peak, ptrs, 1u, 4096u) == DAW_OK);
    for (i = 3072u; i < 4096u; ++i) {
        double a = t_fabs(sig2[i]);
        if (a > boosted_peak) boosted_peak = a;
    }
    ISO_CHECK_EQ_DBL(boosted_peak, 0.499, 0.03);

    {
        daw_eq_band_t bad = pb;
        daw_eq_band_t cur;
        bad.freq_hz = 24000.0;
        ISO_CHECK(daw_parametric_eq_set_band(peak, 0u, &bad) == DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK(daw_parametric_eq_band(peak, 0u, &cur) == DAW_OK);
        ISO_CHECK_EQ_DBL(cur.freq_hz, 1000.0, 1e-12);
        ISO_CHECK(daw_parametric_eq_set_bands(peak, &bad, 1u) == DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_UINT(daw_parametric_eq_band_count(peak), 1u);
    }

    free(sig2);
    daw_parametric_eq_destroy(&peak);
}

static void test_compressor_soft_knee_sidechain_and_lookahead(void) {
    daw_compressor_config_t cfg = daw_compressor_config_default();
    daw_compressor_t *comp = NULL;
    daw_compressor_telemetry_t tel;
    double *l = (double *)malloc(512u * sizeof(double));
    double *r = (double *)malloc(512u * sizeof(double));
    double *sc = (double *)malloc(512u * sizeof(double));
    double *ch_ptrs[2];
    const double *sc_ptrs[1];
    size_t i;

    cfg.mode = DAW_DETECT_PEAK;
    cfg.threshold_db = -20.0;
    cfg.ratio = 4.0;
    cfg.knee_db = 6.0;
    cfg.attack_ms = 0.5;
    cfg.release_ms = 50.0;
    cfg.makeup_db = 0.0;
    cfg.lookahead_ms = 2.0;
    cfg.rms_window_ms = 10.0;
    cfg.link_channels = 1;

    ISO_CHECK(daw_compressor_create(48000.0, 2u, &cfg, &comp) == DAW_OK);
    ISO_CHECK_EQ_UINT(daw_compressor_lookahead_frames(comp), 96u);
    for (i = 0u; i < 512u; ++i) {
        l[i] = 0.1; r[i] = 0.1; sc[i] = 0.9;
    }
    ch_ptrs[0] = l; ch_ptrs[1] = r; sc_ptrs[0] = sc;
    ISO_CHECK(daw_compressor_process_block(comp, ch_ptrs, 2u, 512u, sc_ptrs, 1u, &tel) == DAW_OK);
    ISO_CHECK(tel.max_gain_reduction_db < -10.0);
    ISO_CHECK(t_fabs(l[500]) < 0.03);
    ISO_CHECK_EQ_DBL(l[500], r[500], 1e-12);

    free(l); free(r); free(sc);
    daw_compressor_destroy(&comp);
    ISO_CHECK(comp == NULL);
}

static void test_limiter_intersample_overshoot(void) {
    daw_limiter_config_t cfg = daw_limiter_config_default();
    daw_lookahead_limiter_t *lim = NULL;
    daw_limiter_telemetry_t tel;
    double *l = (double *)calloc(1024u, sizeof(double));
    double *r = (double *)calloc(1024u, sizeof(double));
    double *ptrs[2];
    const double *ro_ptrs[2];
    double ceiling, post_tp = 0.0;
    size_t i;

    ISO_CHECK(daw_limiter_create(48000.0, 2u, &cfg, &lim) == DAW_OK);
    ceiling = daw_limiter_ceiling_linear(lim);
    for (i = 0u; i < 512u; ++i) {
        double v = ((i / 2u) % 2u == 0u) ? 1.5 : -1.5;
        l[i] = v;
        r[i] = -v * 0.8;
    }
    ptrs[0] = l; ptrs[1] = r;
    ISO_CHECK(daw_limiter_process_block(lim, ptrs, 2u, 1024u, &tel) == DAW_OK);
    ISO_CHECK(tel.min_gain_applied < 1.0);
    ro_ptrs[0] = l; ro_ptrs[1] = r;
    ISO_CHECK(daw_measure_true_peak(ro_ptrs, 2u, 1024u, &post_tp) == DAW_OK);
    ISO_CHECK(post_tp <= ceiling + 1.0e-9);

    free(l); free(r);
    daw_limiter_destroy(&lim);
    ISO_CHECK(lim == NULL);
}

static void test_noise_gate_hysteresis_hold_floor(void) {
    daw_gate_config_t cfg = daw_gate_config_default();
    daw_noise_gate_t *gate = NULL;
    daw_gate_telemetry_t tel;
    double *burst = (double *)malloc(20u * sizeof(double));
    double *mid = (double *)malloc(25u * sizeof(double));
    double *quiet = (double *)malloc(20u * sizeof(double));
    double *ptrs[1];
    size_t i;

    cfg.threshold_db = -20.0;
    cfg.ratio = 50.0;
    cfg.hysteresis_db = 6.0;
    cfg.attack_ms = 0.0;
    cfg.hold_ms = 10.0;
    cfg.release_ms = 0.0;
    cfg.floor_db = -60.0;
    cfg.link_channels = 1;

    ISO_CHECK(daw_gate_create(1000.0, 1u, &cfg, &gate) == DAW_OK);
    for (i = 0u; i < 20u; ++i) burst[i] = 0.5;
    ptrs[0] = burst;
    ISO_CHECK(daw_gate_process_block(gate, ptrs, 1u, 20u, NULL, 0u, &tel) == DAW_OK);
    ISO_CHECK_EQ_INT(tel.state, DAW_GATE_OPEN);
    ISO_CHECK_EQ_DBL(burst[19], 0.5, 1e-9);

    for (i = 0u; i < 25u; ++i) mid[i] = 0.0708;
    ptrs[0] = mid;
    ISO_CHECK(daw_gate_process_block(gate, ptrs, 1u, 25u, NULL, 0u, &tel) == DAW_OK);
    ISO_CHECK_EQ_INT(tel.state, DAW_GATE_OPEN);
    ISO_CHECK_EQ_DBL(mid[24], 0.0708, 1e-9);

    for (i = 0u; i < 20u; ++i) quiet[i] = 0.001;
    ptrs[0] = quiet;
    ISO_CHECK(daw_gate_process_block(gate, ptrs, 1u, 20u, NULL, 0u, &tel) == DAW_OK);
    ISO_CHECK_EQ_INT(tel.state, DAW_GATE_CLOSED);
    ISO_CHECK(t_fabs(quiet[19]) <= 0.001 * 0.002);

    free(burst); free(mid); free(quiet);
    daw_gate_destroy(&gate);
    ISO_CHECK(gate == NULL);
}

static void test_loudness_meter_calibration_and_gating(void) {
    const double srs[3] = { 48000.0, 44100.0, 96000.0 };
    size_t s_idx;

    for (s_idx = 0u; s_idx < 3u; ++s_idx) {
        double sr = srs[s_idx];
        size_t frames = (size_t)(sr * 3.5);
        double *sig = alloc_sine_wave(997.0, sr, frames, 0.1);
        daw_loudness_meter_t *meter = NULL;
        daw_loudness_snapshot_t snap;
        size_t pos = 0u;

        ISO_CHECK(daw_loudness_meter_create(sr, 2u, &meter) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_snapshot(meter, &snap) == DAW_OK);
        while (pos < frames) {
            size_t step = (frames - pos < 4096u) ? (frames - pos) : 4096u;
            const double *ptrs[2];
            ptrs[0] = &sig[pos]; ptrs[1] = &sig[pos];
            ISO_CHECK(daw_loudness_meter_process_block(meter, ptrs, 2u, step, &snap) == DAW_OK);
            pos += step;
        }
        ISO_CHECK_EQ_DBL(snap.momentary_lufs, -20.0, 0.25);
        ISO_CHECK_EQ_DBL(snap.short_term_lufs, -20.0, 0.25);
        ISO_CHECK_EQ_DBL(snap.integrated_lufs, -20.0, 0.25);
        ISO_CHECK(snap.true_peak >= snap.sample_peak);
        free(sig);
        daw_loudness_meter_destroy(&meter);
    }

    {
        double sr = 48000.0;
        daw_loudness_meter_t *meter = NULL;
        daw_loudness_snapshot_t snap;
        double *silence = (double *)calloc(48000u, sizeof(double));
        double *quiet = alloc_sine_wave(997.0, sr, 48000u, 0.01);
        double *tone = alloc_sine_wave(997.0, sr, 48000u, 0.1);
        const double *ptrs[2];
        int k;

        ISO_CHECK(daw_loudness_meter_create(sr, 2u, &meter) == DAW_OK);
        ptrs[0] = silence; ptrs[1] = silence;
        ISO_CHECK(daw_loudness_meter_process_block(meter, ptrs, 2u, 48000u, &snap) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_process_block(meter, ptrs, 2u, 48000u, &snap) == DAW_OK);
        ptrs[0] = quiet; ptrs[1] = quiet;
        ISO_CHECK(daw_loudness_meter_process_block(meter, ptrs, 2u, 48000u, &snap) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_process_block(meter, ptrs, 2u, 48000u, &snap) == DAW_OK);
        ptrs[0] = tone; ptrs[1] = tone;
        for (k = 0; k < 4; ++k) {
            ISO_CHECK(daw_loudness_meter_process_block(meter, ptrs, 2u, 48000u, &snap) == DAW_OK);
        }
        ISO_CHECK_EQ_DBL(snap.integrated_lufs, -20.0, 0.25);
        free(silence); free(quiet); free(tone);
        daw_loudness_meter_destroy(&meter);
    }

    {
        daw_loudness_meter_t *m6 = NULL;
        double w[6];
        ISO_CHECK(daw_loudness_meter_create(48000.0, 6u, &m6) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_channel_weights(m6, w, 6u) == DAW_OK);
        ISO_CHECK_EQ_DBL(w[0], 1.0, 1e-12);
        ISO_CHECK_EQ_DBL(w[3], 0.0, 1e-12);
        ISO_CHECK_EQ_DBL(w[4], DAW_SURROUND_WEIGHT, 1e-12);
        ISO_CHECK_EQ_DBL(w[5], DAW_SURROUND_WEIGHT, 1e-12);
        daw_loudness_meter_destroy(&m6);
    }
}

static void test_hostile_cwe_suite(void) {
    const double bad_vals[3] = { t_nan(), t_inf(), t_ninf() };
    size_t i;

    for (i = 0u; i < 3u; ++i) {
        double bad = bad_vals[i], out_d = 0.0;
        float out_f = 0.0f;
        daw_parametric_eq_t *eq = NULL;
        daw_compressor_t *comp = NULL;
        daw_lookahead_limiter_t *lim = NULL;
        daw_noise_gate_t *gate = NULL;
        daw_loudness_meter_t *meter = NULL;
        daw_eq_band_t b = daw_eq_band_default();
        daw_compressor_config_t cc = daw_compressor_config_default();
        daw_limiter_config_t lc = daw_limiter_config_default();
        daw_gate_config_t gc = daw_gate_config_default();
        double w[2] = { 1.0, 1.0 };

        ISO_CHECK_EQ_INT(daw_flush_denormal(bad, &out_d), DAW_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_INT(daw_db_to_linear(bad, &out_d), DAW_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_linear_to_db_floored(bad, -144.0, &out_d), DAW_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_linear_to_db_floored(0.5, bad, &out_d), DAW_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_narrow_float(bad, &out_f), DAW_ERR_NON_FINITE_INPUT);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(bad, 2u, NULL, 0u, &eq), DAW_ERR_NON_FINITE_INPUT);

        b = daw_eq_band_default(); b.freq_hz = bad;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_NON_FINITE_INPUT);
        b = daw_eq_band_default(); b.q = bad;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_NON_FINITE_INPUT);
        b = daw_eq_band_default(); b.gain_db = bad;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_NON_FINITE_INPUT);

        cc = daw_compressor_config_default(); cc.threshold_db = bad;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_ERR_NON_FINITE_INPUT);
        cc = daw_compressor_config_default(); cc.ratio = bad;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_ERR_NON_FINITE_INPUT);
        cc = daw_compressor_config_default(); cc.lookahead_ms = bad;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_ERR_NON_FINITE_INPUT);

        lc = daw_limiter_config_default(); lc.ceiling_db = bad;
        ISO_CHECK_EQ_INT(daw_limiter_create(48000.0, 2u, &lc, &lim), DAW_ERR_NON_FINITE_INPUT);
        lc = daw_limiter_config_default(); lc.lookahead_ms = bad;
        ISO_CHECK_EQ_INT(daw_limiter_create(48000.0, 2u, &lc, &lim), DAW_ERR_NON_FINITE_INPUT);

        gc = daw_gate_config_default(); gc.hysteresis_db = bad;
        ISO_CHECK_EQ_INT(daw_gate_create(48000.0, 2u, &gc, &gate), DAW_ERR_NON_FINITE_INPUT);
        gc = daw_gate_config_default(); gc.floor_db = bad;
        ISO_CHECK_EQ_INT(daw_gate_create(48000.0, 2u, &gc, &gate), DAW_ERR_NON_FINITE_INPUT);

        ISO_CHECK_EQ_INT(daw_loudness_meter_create(bad, 2u, &meter), DAW_ERR_NON_FINITE_INPUT);
        w[1] = bad;
        ISO_CHECK_EQ_INT(daw_loudness_meter_create_with_weights(48000.0, w, 2u, &meter), DAW_ERR_NON_FINITE_INPUT);
    }

    {
        daw_parametric_eq_t *eq = NULL;
        daw_compressor_t *comp = NULL;
        daw_noise_gate_t *gate = NULL;
        daw_loudness_meter_t *meter = NULL;
        daw_eq_band_t b = daw_eq_band_default();
        daw_compressor_config_t cc = daw_compressor_config_default();
        daw_gate_config_t gc = daw_gate_config_default();

        ISO_CHECK_EQ_INT(daw_parametric_eq_create(0.0, 2u, NULL, 0u, &eq), DAW_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 0u, NULL, 0u, &eq), DAW_ERR_ZERO_DIMENSION);
        b.q = 0.0;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_ZERO_DIVISION);
        b.q = t_neg_zero();
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_ZERO_DIVISION);
        b.q = 1.0e-35;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b.q = 5.0e-324;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b = daw_eq_band_default(); b.q = DAW_MIN_Q;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_OK);
        daw_parametric_eq_destroy(&eq);
        b = daw_eq_band_default(); b.freq_hz = 1.0e-35;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b.freq_hz = 5.0e-324;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b.freq_hz = 0.0;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b = daw_eq_band_default(); b.freq_hz = 0.495 * 48000.0;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b = daw_eq_band_default(); b.gain_db = 36.01;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(1.0e-35, 2u, NULL, 0u, &eq), DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(t_neg_zero(), 2u, NULL, 0u, &eq), DAW_ERR_ZERO_DIVISION);
        {
            daw_eq_band_t valid_b = daw_eq_band_default();
            daw_eq_band_t sub_b = daw_eq_band_default();
            ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &valid_b, 1u, &eq), DAW_OK);
            sub_b.freq_hz = 1.0e-35;
            ISO_CHECK_EQ_INT(daw_parametric_eq_set_band(eq, 0u, &sub_b), DAW_ERR_OUT_OF_RANGE);
            sub_b = daw_eq_band_default(); sub_b.q = 1.0e-35;
            ISO_CHECK_EQ_INT(daw_parametric_eq_set_band(eq, 0u, &sub_b), DAW_ERR_OUT_OF_RANGE);
            daw_parametric_eq_destroy(&eq);
        }

        cc.ratio = 0.0;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_ERR_ZERO_DIVISION);
        cc.ratio = 1.0e-35;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_ERR_OUT_OF_RANGE);
        cc = daw_compressor_config_default(); cc.rms_window_ms = 1.0e-35;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_ERR_OUT_OF_RANGE);

        gc.ratio = 0.0;
        ISO_CHECK_EQ_INT(daw_gate_create(48000.0, 2u, &gc, &gate), DAW_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(daw_loudness_meter_create(0.0, 2u, &meter), DAW_ERR_ZERO_DIVISION);
        ISO_CHECK_EQ_INT(daw_loudness_meter_create(48000.0, 0u, &meter), DAW_ERR_ZERO_DIMENSION);
        ISO_CHECK_EQ_INT(daw_loudness_meter_create(7999.0, 2u, &meter), DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(DAW_MAX_SAMPLE_RATE_HZ + 1.0, 1u, NULL, 0u, &eq), DAW_ERR_OUT_OF_RANGE);
    }

    {
        daw_parametric_eq_t *eq = NULL;
        daw_compressor_t *comp = NULL;
        daw_lookahead_limiter_t *lim = NULL;
        daw_noise_gate_t *gate = NULL;
        daw_loudness_meter_t *meter = NULL;
        daw_eq_band_t b = daw_eq_band_default();
        daw_compressor_config_t cc = daw_compressor_config_default();
        daw_limiter_config_t lc = daw_limiter_config_default();
        daw_gate_config_t gc = daw_gate_config_default();
        daw_compressor_telemetry_t ctel;
        daw_limiter_telemetry_t ltel;
        daw_gate_telemetry_t gtel;
        daw_loudness_snapshot_t snap;
        double ch0[4] = {0.1, 0.2, 0.3, 0.4};
        double *bad_ptrs[2];

        b.band_type = (daw_eq_band_type_t)99;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        b = daw_eq_band_default(); b.topology = (daw_eq_topology_t)99;
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq), DAW_ERR_OUT_OF_RANGE);
        cc.mode = (daw_detection_mode_t)99;
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 1u, &cc, &comp), DAW_ERR_OUT_OF_RANGE);

        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, &b, 1u, NULL), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, NULL, 1u, &eq), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 1u, NULL, &comp), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_limiter_create(48000.0, 1u, NULL, &lim), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_gate_create(48000.0, 1u, NULL, &gate), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_loudness_meter_create(48000.0, 1u, NULL), DAW_ERR_NULL_POINTER);

        b = daw_eq_band_default(); cc = daw_compressor_config_default();
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 2u, &b, 1u, &eq), DAW_OK);
        ISO_CHECK_EQ_INT(daw_compressor_create(48000.0, 2u, &cc, &comp), DAW_OK);
        ISO_CHECK_EQ_INT(daw_limiter_create(48000.0, 2u, &lc, &lim), DAW_OK);
        ISO_CHECK_EQ_INT(daw_gate_create(48000.0, 2u, &gc, &gate), DAW_OK);
        ISO_CHECK_EQ_INT(daw_loudness_meter_create(48000.0, 2u, &meter), DAW_OK);

        bad_ptrs[0] = ch0; bad_ptrs[1] = NULL;
        ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, bad_ptrs, 2u, 4u), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_compressor_process_block(comp, bad_ptrs, 2u, 4u, NULL, 0u, &ctel), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_limiter_process_block(lim, bad_ptrs, 2u, 4u, &ltel), DAW_ERR_NULL_POINTER);
        ISO_CHECK_EQ_INT(daw_gate_process_block(gate, bad_ptrs, 2u, 4u, NULL, 0u, &gtel), DAW_ERR_NULL_POINTER);
        {
            const double *ro_bad[2];
            ro_bad[0] = ch0; ro_bad[1] = NULL;
            ISO_CHECK_EQ_INT(daw_loudness_meter_process_block(meter, ro_bad, 2u, 4u, &snap), DAW_ERR_NULL_POINTER);
        }

        bad_ptrs[0] = ch0; bad_ptrs[1] = ch0;
        ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, bad_ptrs, 2u, 4u), DAW_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(daw_compressor_process_block(comp, bad_ptrs, 2u, 4u, NULL, 0u, &ctel), DAW_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(daw_limiter_process_block(lim, bad_ptrs, 2u, 4u, &ltel), DAW_ERR_SHAPE_MISMATCH);
        ISO_CHECK_EQ_INT(daw_gate_process_block(gate, bad_ptrs, 2u, 4u, NULL, 0u, &gtel), DAW_ERR_SHAPE_MISMATCH);

        {
            double ch1[4] = {0.2, 0.2, 0.2, 0.2};
            const double *sc_alias[1];
            bad_ptrs[0] = ch0; bad_ptrs[1] = ch1; sc_alias[0] = ch0;
            ISO_CHECK_EQ_INT(daw_compressor_process_block(comp, bad_ptrs, 2u, 4u, sc_alias, 1u, &ctel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_gate_process_block(gate, bad_ptrs, 2u, 4u, sc_alias, 1u, &gtel), DAW_ERR_SHAPE_MISMATCH);
            bad_ptrs[1] = &ch0[1];
            ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, bad_ptrs, 2u, 3u), DAW_ERR_SHAPE_MISMATCH);
        }

        daw_parametric_eq_destroy(&eq);
        daw_compressor_destroy(&comp);
        daw_limiter_destroy(&lim);
        daw_gate_destroy(&gate);
        daw_loudness_meter_destroy(&meter);
    }

    {
        daw_parametric_eq_t *eq = NULL;
        daw_eq_band_t nine_bands[9];
        double *huge = (double *)calloc(DAW_MAX_BLOCK_FRAMES + 1u, sizeof(double));
        double *ptrs[1];
        float nf = 0.0f;
        for (i = 0u; i < 9u; ++i) nine_bands[i] = daw_eq_band_default();

        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, DAW_MAX_CHANNELS + 1u, NULL, 0u, &eq), DAW_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, nine_bands, DAW_MAX_EQ_BANDS + 1u, &eq), DAW_ERR_LIMIT_EXCEEDED);
        ISO_CHECK_EQ_INT(daw_parametric_eq_create(48000.0, 1u, nine_bands, 1u, &eq), DAW_OK);
        ptrs[0] = huge;
        ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, ptrs, 1u, DAW_MAX_BLOCK_FRAMES + 1u), DAW_ERR_LIMIT_EXCEEDED);
        free(huge);
        daw_parametric_eq_destroy(&eq);

        ISO_CHECK_EQ_INT(daw_narrow_float(DBL_MAX, &nf), DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(daw_narrow_float(-DBL_MAX, &nf), DAW_ERR_OUT_OF_RANGE);
        ISO_CHECK_EQ_INT(daw_narrow_float((double)FLT_MAX, &nf), DAW_OK);
        ISO_CHECK_EQ_INT(daw_narrow_float(t_neg_zero(), &nf), DAW_OK);
        ISO_CHECK(t_bits_of_f(nf) == UINT32_C(0));
        ISO_CHECK_EQ_INT(daw_narrow_float(1.0e-42, &nf), DAW_OK);
        ISO_CHECK(t_bits_of_f(nf) == UINT32_C(0));
        ISO_CHECK_EQ_INT(daw_narrow_float(-1.0e-42, &nf), DAW_OK);
        ISO_CHECK(t_bits_of_f(nf) == UINT32_C(0));
        ISO_CHECK_EQ_INT(daw_narrow_float(1.0e-35, &nf), DAW_OK);
        ISO_CHECK(t_bits_of_f(nf) == UINT32_C(0));

        {
            double db_out = 1.0;
            ISO_CHECK_EQ_INT(daw_linear_to_db_floored(0.0, t_neg_zero(), &db_out), DAW_OK);
            ISO_CHECK(t_bits_of(db_out) == UINT64_C(0));
            ISO_CHECK_EQ_INT(daw_linear_to_db_floored(0.0, 5.0e-324, &db_out), DAW_OK);
            ISO_CHECK(t_bits_of(db_out) == UINT64_C(0));
            ISO_CHECK_EQ_INT(daw_linear_to_db_floored(-0.5, t_neg_zero(), &db_out), DAW_OK);
            ISO_CHECK(t_bits_of(db_out) == UINT64_C(0));
            ISO_CHECK_EQ_INT(daw_linear_to_db_floored(1.0e-320, 5.0e-324, &db_out), DAW_OK);
            ISO_CHECK(t_bits_of(db_out) == UINT64_C(0));
            ISO_CHECK_EQ_INT(daw_linear_to_db_floored(0.0, -144.0, &db_out), DAW_OK);
            ISO_CHECK_EQ_DBL(db_out, -144.0, 0.0);
        }
    }

    {
        daw_parametric_eq_t *eq = NULL;
        daw_compressor_t *comp = NULL;
        daw_lookahead_limiter_t *lim = NULL;
        daw_noise_gate_t *gate = NULL;
        daw_loudness_meter_t *meter = NULL;
        daw_eq_band_t b = daw_eq_band_default();
        daw_compressor_config_t cc = daw_compressor_config_default();
        daw_limiter_config_t lc = daw_limiter_config_default();
        daw_gate_config_t gc = daw_gate_config_default();
        daw_compressor_telemetry_t ctel;
        daw_limiter_telemetry_t ltel;
        daw_gate_telemetry_t gtel;
        daw_loudness_snapshot_t snap;
        double *exact1 = (double *)malloc(1u * sizeof(double));
        double *exact3 = (double *)malloc(3u * sizeof(double));
        double *empty_buf = (double *)malloc(0u);
        double *ptrs1[1];
        const double *ro1[1];
        double tp = 0.0;

        ISO_CHECK(exact1 != NULL && exact3 != NULL);
        exact1[0] = 0.5;
        exact3[0] = 0.9; exact3[1] = 0.9; exact3[2] = -0.9;

        ISO_CHECK(daw_parametric_eq_create(48000.0, 1u, &b, 1u, &eq) == DAW_OK);
        ISO_CHECK(daw_compressor_create(48000.0, 1u, &cc, &comp) == DAW_OK);
        ISO_CHECK(daw_limiter_create(48000.0, 1u, &lc, &lim) == DAW_OK);
        ISO_CHECK(daw_gate_create(48000.0, 1u, &gc, &gate) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_create(48000.0, 1u, &meter) == DAW_OK);

        ptrs1[0] = empty_buf; ro1[0] = empty_buf;
        ISO_CHECK(daw_parametric_eq_process_block(eq, ptrs1, 1u, 0u) == DAW_OK);
        ISO_CHECK(daw_compressor_process_block(comp, ptrs1, 1u, 0u, NULL, 0u, &ctel) == DAW_OK);
        ISO_CHECK(daw_limiter_process_block(lim, ptrs1, 1u, 0u, &ltel) == DAW_OK);
        ISO_CHECK(daw_gate_process_block(gate, ptrs1, 1u, 0u, NULL, 0u, &gtel) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_process_block(meter, ro1, 1u, 0u, &snap) == DAW_OK);
        ISO_CHECK(daw_measure_true_peak(ro1, 1u, 0u, &tp) == DAW_OK);

        ptrs1[0] = exact1; ro1[0] = exact1;
        ISO_CHECK(daw_measure_true_peak(ro1, 1u, 1u, &tp) == DAW_OK);
        ISO_CHECK_EQ_DBL(tp, 0.5, 1e-12);
        ISO_CHECK(daw_loudness_meter_process_block(meter, ro1, 1u, 1u, &snap) == DAW_OK);
        ISO_CHECK(daw_parametric_eq_process_block(eq, ptrs1, 1u, 1u) == DAW_OK);
        ISO_CHECK(daw_compressor_process_block(comp, ptrs1, 1u, 1u, NULL, 0u, &ctel) == DAW_OK);
        ISO_CHECK(daw_limiter_process_block(lim, ptrs1, 1u, 1u, &ltel) == DAW_OK);
        ISO_CHECK(daw_gate_process_block(gate, ptrs1, 1u, 1u, NULL, 0u, &gtel) == DAW_OK);

        ptrs1[0] = exact3; ro1[0] = exact3;
        ISO_CHECK(daw_measure_true_peak(ro1, 1u, 3u, &tp) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_process_block(meter, ro1, 1u, 3u, &snap) == DAW_OK);
        ISO_CHECK(daw_limiter_process_block(lim, ptrs1, 1u, 3u, &ltel) == DAW_OK);

        /* Exact 1-element heap structural-before-scan boundary checks (must not over-read) */
        {
            daw_parametric_eq_t *eq2 = NULL;
            daw_compressor_t *comp2 = NULL;
            daw_lookahead_limiter_t *lim2 = NULL;
            daw_noise_gate_t *gate2 = NULL;
            daw_loudness_meter_t *meter2 = NULL;
            double *exact1_b = (double *)malloc(1u * sizeof(double));
            double *ptrs2[2];
            ISO_CHECK(exact1_b != NULL);
            exact1_b[0] = -0.5;
            ptrs2[0] = exact1; ptrs2[1] = exact1_b;

            ISO_CHECK(daw_parametric_eq_create(48000.0, 2u, &b, 1u, &eq2) == DAW_OK);
            ISO_CHECK(daw_compressor_create(48000.0, 2u, &cc, &comp2) == DAW_OK);
            ISO_CHECK(daw_limiter_create(48000.0, 2u, &lc, &lim2) == DAW_OK);
            ISO_CHECK(daw_gate_create(48000.0, 2u, &gc, &gate2) == DAW_OK);
            ISO_CHECK(daw_loudness_meter_create(48000.0, 2u, &meter2) == DAW_OK);

            ptrs1[0] = exact1; ro1[0] = exact1;
            ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq2, ptrs1, 1u, 4096u), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_compressor_process_block(comp2, ptrs1, 1u, 4096u, NULL, 0u, &ctel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_limiter_process_block(lim2, ptrs1, 1u, 4096u, &ltel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_gate_process_block(gate2, ptrs1, 1u, 4096u, NULL, 0u, &gtel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_loudness_meter_process_block(meter2, ro1, 1u, 4096u, &snap), DAW_ERR_SHAPE_MISMATCH);

            ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, ptrs1, 2u, 1u), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_compressor_process_block(comp, ptrs1, 2u, 1u, NULL, 0u, &ctel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_limiter_process_block(lim, ptrs1, 2u, 1u, &ltel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_gate_process_block(gate, ptrs1, 2u, 1u, NULL, 0u, &gtel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_loudness_meter_process_block(meter, ro1, 2u, 1u, &snap), DAW_ERR_SHAPE_MISMATCH);

            ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, ptrs1, 1u, DAW_MAX_BLOCK_FRAMES + 1u), DAW_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_compressor_process_block(comp, ptrs1, 1u, DAW_MAX_BLOCK_FRAMES + 1u, NULL, 0u, &ctel), DAW_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_limiter_process_block(lim, ptrs1, 1u, DAW_MAX_BLOCK_FRAMES + 1u, &ltel), DAW_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_gate_process_block(gate, ptrs1, 1u, DAW_MAX_BLOCK_FRAMES + 1u, NULL, 0u, &gtel), DAW_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_loudness_meter_process_block(meter, ro1, 1u, DAW_MAX_BLOCK_FRAMES + 1u, &snap), DAW_ERR_LIMIT_EXCEEDED);
            ISO_CHECK_EQ_INT(daw_measure_true_peak(ro1, 1u, DAW_MAX_BLOCK_FRAMES + 1u, &tp), DAW_ERR_LIMIT_EXCEEDED);

            ISO_CHECK_EQ_INT(daw_compressor_process_block(comp2, ptrs2, 2u, 1u, ro1, 3u, &ctel), DAW_ERR_SHAPE_MISMATCH);
            ISO_CHECK_EQ_INT(daw_gate_process_block(gate2, ptrs2, 2u, 1u, ro1, 3u, &gtel), DAW_ERR_SHAPE_MISMATCH);

            free(exact1_b);
            daw_parametric_eq_destroy(&eq2);
            daw_compressor_destroy(&comp2);
            daw_limiter_destroy(&lim2);
            daw_gate_destroy(&gate2);
            daw_loudness_meter_destroy(&meter2);
        }

        free(empty_buf); free(exact1); free(exact3);
        daw_parametric_eq_destroy(&eq);
        daw_compressor_destroy(&comp);
        daw_limiter_destroy(&lim);
        daw_gate_destroy(&gate);
        daw_loudness_meter_destroy(&meter);
    }

    {
        const double subs[4] = { 1.0e-320, -1.0e-310, 5.0e-31, t_neg_zero() };
        double out = 1.0;
        daw_eq_band_t bands[2];
        daw_parametric_eq_t *eq = NULL;
        daw_compressor_t *comp = NULL;
        daw_loudness_meter_t *meter = NULL;
        daw_compressor_config_t cc = daw_compressor_config_default();
        daw_compressor_telemetry_t ctel;
        daw_loudness_snapshot_t snap;
        double buf[2] = { 0.25, DBL_MAX };
        double *ptrs[1];
        const double *ro[1];

        for (i = 0u; i < 4u; ++i) {
            ISO_CHECK(daw_flush_denormal(subs[i], &out) == DAW_OK);
            ISO_CHECK(t_bits_of(out) == UINT64_C(0));
        }
        ISO_CHECK(daw_flush_denormal(DAW_SUBNORMAL_THRESHOLD, &out) == DAW_OK);
        ISO_CHECK(out == DAW_SUBNORMAL_THRESHOLD);

        bands[0] = daw_eq_band_default(); bands[0].topology = DAW_EQ_BIQUAD_DF2T; bands[0].gain_db = 6.0;
        bands[1] = daw_eq_band_default(); bands[1].topology = DAW_EQ_ZDF_SVF; bands[1].freq_hz = 2000.0; bands[1].gain_db = 6.0;
        ISO_CHECK(daw_parametric_eq_create(48000.0, 1u, bands, 2u, &eq) == DAW_OK);
        ptrs[0] = buf;
        ISO_CHECK_EQ_INT(daw_parametric_eq_process_block(eq, ptrs, 1u, 2u), DAW_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_DBL(buf[0], 0.25, 0.0);
        ISO_CHECK(buf[1] == DBL_MAX);
        ISO_CHECK_EQ_INT(daw_parametric_eq_process_sample(eq, 0u, DBL_MAX, &out), DAW_ERR_NON_FINITE_OUTPUT);

        cc.threshold_db = 24.0; cc.ratio = 1.0; cc.makeup_db = 6.0;
        ISO_CHECK(daw_compressor_create(48000.0, 1u, &cc, &comp) == DAW_OK);
        ISO_CHECK_EQ_INT(daw_compressor_process_block(comp, ptrs, 1u, 2u, NULL, 0u, &ctel), DAW_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK_EQ_DBL(buf[0], 0.25, 0.0);

        ISO_CHECK(daw_loudness_meter_create(48000.0, 1u, &meter) == DAW_OK);
        ro[0] = buf;
        ISO_CHECK_EQ_INT(daw_loudness_meter_process_block(meter, ro, 1u, 2u, &snap), DAW_ERR_NON_FINITE_OUTPUT);
        ISO_CHECK(daw_loudness_meter_snapshot(meter, &snap) == DAW_OK);
        ISO_CHECK_EQ_DBL(snap.sample_peak, 0.0, 0.0);

        daw_parametric_eq_destroy(&eq);
        daw_compressor_destroy(&comp);
        daw_loudness_meter_destroy(&meter);
    }

    {
        daw_compressor_config_t cc = daw_compressor_config_default();
        daw_compressor_t *comp = NULL;
        daw_compressor_telemetry_t tel;
        double huge_buf[1] = { 1.0e250 };
        double *recovery = (double *)malloc(51200u * sizeof(double));
        double *tail = (double *)malloc(256u * sizeof(double));
        double *ptrs[1];
        daw_limiter_config_t lc = daw_limiter_config_default();
        daw_lookahead_limiter_t *lim = NULL;
        daw_limiter_telemetry_t ltel;
        double ll[6] = { 0.25, DBL_MAX, DBL_MAX, 0.0, 0.0, 0.0 };
        double lr[6] = { -0.25, DBL_MAX, -DBL_MAX, 0.0, 0.0, 0.0 };
        double *lptrs[2];
        const double *lro[2];
        double post_tp = 0.0;

        cc.mode = DAW_DETECT_RMS; cc.threshold_db = -20.0; cc.ratio = 4.0; cc.rms_window_ms = 0.1;
        ISO_CHECK(daw_compressor_create(48000.0, 1u, &cc, &comp) == DAW_OK);
        ptrs[0] = huge_buf;
        ISO_CHECK(daw_compressor_process_block(comp, ptrs, 1u, 1u, NULL, 0u, &tel) == DAW_OK);
        ISO_CHECK(tel.peak_detector_db > 4000.0);
        ISO_CHECK(t_isfinite(huge_buf[0]));

        for (i = 0u; i < 51200u; ++i) recovery[i] = 1.0;
        ptrs[0] = recovery;
        ISO_CHECK(daw_compressor_process_block(comp, ptrs, 1u, 51200u, NULL, 0u, &tel) == DAW_OK);
        for (i = 0u; i < 256u; ++i) tail[i] = 1.0;
        ptrs[0] = tail;
        ISO_CHECK(daw_compressor_process_block(comp, ptrs, 1u, 256u, NULL, 0u, &tel) == DAW_OK);
        ISO_CHECK(t_fabs(tel.peak_detector_db) < 0.1);
        ISO_CHECK(t_fabs(tail[255]) > 0.1);
        free(recovery); free(tail);
        daw_compressor_destroy(&comp);

        ISO_CHECK(daw_limiter_create(48000.0, 2u, &lc, &lim) == DAW_OK);
        lptrs[0] = ll; lptrs[1] = lr;
        ISO_CHECK(daw_limiter_process_block(lim, lptrs, 2u, 6u, &ltel) == DAW_OK);
        ISO_CHECK(t_isfinite(ltel.input_true_peak));
        lro[0] = ll; lro[1] = lr;
        ISO_CHECK(daw_measure_true_peak(lro, 2u, 6u, &post_tp) == DAW_OK);
        ISO_CHECK(post_tp <= daw_limiter_ceiling_linear(lim) + 1.0e-9);
        daw_limiter_destroy(&lim);
    }
}

static void test_pbt_suite(void) {
    splitmix64_t rng;
    const daw_eq_band_type_t types[7] = {
        DAW_EQ_HPF, DAW_EQ_LPF, DAW_EQ_BANDPASS, DAW_EQ_NOTCH,
        DAW_EQ_PEAKING, DAW_EQ_LOW_SHELF, DAW_EQ_HIGH_SHELF
    };
    const daw_eq_topology_t topos[2] = { DAW_EQ_ZDF_SVF, DAW_EQ_BIQUAD_DF2T };
    int trial;

    rng.state = UINT64_C(0xDA05000100020003);
    for (trial = 0; trial < 40; ++trial) {
        double sr = 8000.0 + sm64_unit(&rng) * 184000.0;
        size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
        size_t n_bands = 1u + (size_t)sm64_bounded(&rng, DAW_MAX_EQ_BANDS);
        daw_eq_band_t bands[DAW_MAX_EQ_BANDS];
        daw_parametric_eq_t *eq = NULL;
        double *bufs[4];
        size_t i, c, f;

        for (i = 0u; i < n_bands; ++i) {
            bands[i] = daw_eq_band_default();
            bands[i].band_type = types[(size_t)sm64_bounded(&rng, 7u)];
            bands[i].topology = topos[(size_t)sm64_bounded(&rng, 2u)];
            bands[i].freq_hz = 20.0 + sm64_unit(&rng) * (0.48 * sr - 20.0);
            bands[i].q = 0.2 + sm64_unit(&rng) * 12.0;
            bands[i].gain_db = -24.0 + sm64_unit(&rng) * 48.0;
        }
        ISO_CHECK(daw_parametric_eq_create(sr, ch, bands, n_bands, &eq) == DAW_OK);
        for (i = 0u; i < n_bands; ++i) {
            double rad = 1.0;
            ISO_CHECK(daw_parametric_eq_band_max_pole_radius(eq, i, &rad) == DAW_OK);
            ISO_CHECK(rad < 1.0);
        }
        for (c = 0u; c < ch; ++c) {
            bufs[c] = (double *)malloc(128u * sizeof(double));
            for (f = 0u; f < 128u; ++f) bufs[c][f] = sm64_bipolar(&rng);
        }
        ISO_CHECK(daw_parametric_eq_process_block(eq, bufs, ch, 128u) == DAW_OK);
        for (c = 0u; c < ch; ++c) {
            for (f = 0u; f < 128u; ++f) check_hygienic(bufs[c][f]);
            free(bufs[c]);
        }
        daw_parametric_eq_destroy(&eq);
    }

    rng.state = UINT64_C(0xDA05444455556666);
    for (trial = 0; trial < 40; ++trial) {
        double sr = 16000.0 + sm64_unit(&rng) * 80000.0;
        size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
        daw_limiter_config_t cfg = daw_limiter_config_default();
        daw_lookahead_limiter_t *lim = NULL;
        daw_limiter_telemetry_t tel;
        double *bufs[4];
        const double *ro[4];
        double ceiling, post_tp = 0.0;
        size_t c, f;

        cfg.ceiling_db = -24.0 + sm64_unit(&rng) * 24.0;
        cfg.lookahead_ms = sm64_unit(&rng) * 50.0;
        cfg.release_ms = 1.0 + sm64_unit(&rng) * 100.0;
        cfg.link_channels = (sm64_bounded(&rng, 2u) == 0u) ? 1 : 0;

        ISO_CHECK(daw_limiter_create(sr, ch, &cfg, &lim) == DAW_OK);
        ceiling = daw_limiter_ceiling_linear(lim);
        for (c = 0u; c < ch; ++c) {
            bufs[c] = (double *)malloc(256u * sizeof(double));
            for (f = 0u; f < 256u; ++f) {
                bufs[c][f] = (trial % 3 == 0 && (f % 4u < 2u))
                                 ? 3.0 * sm64_unit(&rng)
                                 : 2.5 * sm64_bipolar(&rng);
            }
        }
        ISO_CHECK(daw_limiter_process_block(lim, bufs, ch, 256u, &tel) == DAW_OK);
        for (c = 0u; c < ch; ++c) {
            for (f = 0u; f < 256u; ++f) {
                check_hygienic(bufs[c][f]);
                ISO_CHECK(t_fabs(bufs[c][f]) <= ceiling + 1.0e-12);
            }
            ro[c] = bufs[c];
        }
        ISO_CHECK(daw_measure_true_peak(ro, ch, 256u, &post_tp) == DAW_OK);
        ISO_CHECK(post_tp <= ceiling + 1.0e-9);
        for (c = 0u; c < ch; ++c) free(bufs[c]);
        daw_limiter_destroy(&lim);
    }

    rng.state = UINT64_C(0xDA05AAAABBBBCCCC);
    for (trial = 0; trial < 12; ++trial) {
        const double srs[3] = { 44100.0, 48000.0, 96000.0 };
        double sr = srs[(size_t)sm64_bounded(&rng, 3u)];
        size_t total = (size_t)(sr * 0.6);
        double freq = 200.0 + sm64_unit(&rng) * 3000.0;
        double amp = 0.05 + sm64_unit(&rng) * 0.9;
        double *left = (double *)malloc(total * sizeof(double));
        double *right = (double *)malloc(total * sizeof(double));
        daw_loudness_meter_t *whole = NULL, *chunked = NULL;
        daw_loudness_snapshot_t s_whole, s_chunked;
        const double *ro[2];
        size_t pos = 0u, i;

        for (i = 0u; i < total; ++i) {
            left[i] = amp * t_sin(TEST_TWO_PI * freq * (double)i / sr);
            right[i] = 0.8 * amp * t_cos(TEST_TWO_PI * (freq * 1.1) * (double)i / sr);
        }
        ISO_CHECK(daw_loudness_meter_create(sr, 2u, &whole) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_create(sr, 2u, &chunked) == DAW_OK);
        ro[0] = left; ro[1] = right;
        ISO_CHECK(daw_loudness_meter_process_block(whole, ro, 2u, total, &s_whole) == DAW_OK);

        ISO_CHECK(daw_loudness_meter_snapshot(chunked, &s_chunked) == DAW_OK);
        while (pos < total) {
            size_t step = 1u + (size_t)sm64_bounded(&rng, 512u);
            if (step > total - pos) step = total - pos;
            ro[0] = &left[pos]; ro[1] = &right[pos];
            ISO_CHECK(daw_loudness_meter_process_block(chunked, ro, 2u, step, &s_chunked) == DAW_OK);
            pos += step;
        }
        ISO_CHECK(s_whole.true_peak >= s_whole.sample_peak);
        ISO_CHECK_EQ_DBL(s_whole.momentary_lufs, s_chunked.momentary_lufs, 1.0e-9);
        ISO_CHECK_EQ_DBL(s_whole.short_term_lufs, s_chunked.short_term_lufs, 1.0e-9);
        ISO_CHECK_EQ_DBL(s_whole.integrated_lufs, s_chunked.integrated_lufs, 1.0e-9);
        ISO_CHECK_EQ_DBL(s_whole.rms_linear, s_chunked.rms_linear, 1.0e-12);
        ISO_CHECK_EQ_DBL(s_whole.true_peak, s_chunked.true_peak, 1.0e-12);

        free(left); free(right);
        daw_loudness_meter_destroy(&whole);
        daw_loudness_meter_destroy(&chunked);
    }

    /* Compressor PBT: monotonicity & bounds */
    rng.state = UINT64_C(0xDA05111122223333);
    for (trial = 0; trial < 30; ++trial) {
        double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
        size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
        daw_compressor_config_t cfg = daw_compressor_config_default();
        daw_compressor_t *comp = NULL;
        daw_compressor_telemetry_t tel;
        double *bufs[4];
        size_t c, f;

        cfg.mode = (sm64_bounded(&rng, 2u) == 0u) ? DAW_DETECT_PEAK : DAW_DETECT_RMS;
        cfg.threshold_db = -40.0 + sm64_unit(&rng) * 35.0;
        cfg.ratio = 1.0 + sm64_unit(&rng) * 49.0;
        cfg.knee_db = sm64_unit(&rng) * 24.0;
        cfg.attack_ms = sm64_unit(&rng) * 30.0;
        cfg.release_ms = 1.0 + sm64_unit(&rng) * 150.0;
        cfg.makeup_db = -6.0 + sm64_unit(&rng) * 12.0;
        cfg.lookahead_ms = sm64_unit(&rng) * 20.0;
        cfg.rms_window_ms = 1.0 + sm64_unit(&rng) * 50.0;
        cfg.link_channels = (sm64_bounded(&rng, 2u) == 0u) ? 1 : 0;

        ISO_CHECK(daw_compressor_create(sr, ch, &cfg, &comp) == DAW_OK);
        for (c = 0u; c < ch; ++c) {
            bufs[c] = (double *)malloc(256u * sizeof(double));
            for (f = 0u; f < 256u; ++f) bufs[c][f] = 1.5 * sm64_bipolar(&rng);
        }
        ISO_CHECK(daw_compressor_process_block(comp, bufs, ch, 256u, NULL, 0u, &tel) == DAW_OK);
        ISO_CHECK(tel.max_gain_reduction_db <= 0.0);
        for (c = 0u; c < ch; ++c) {
            for (f = 0u; f < 256u; ++f) check_hygienic(bufs[c][f]);
            free(bufs[c]);
        }
        daw_compressor_destroy(&comp);
    }

    /* NoiseGate PBT: never amplifies and respects floor */
    rng.state = UINT64_C(0xDA05777788889999);
    for (trial = 0; trial < 40; ++trial) {
        double sr = 8000.0 + sm64_unit(&rng) * 88000.0;
        size_t ch = 1u + (size_t)sm64_bounded(&rng, 4u);
        daw_gate_config_t cfg = daw_gate_config_default();
        daw_noise_gate_t *gate = NULL;
        daw_gate_telemetry_t tel;
        double *orig[4];
        double *out[4];
        size_t c, f;

        cfg.threshold_db = -60.0 + sm64_unit(&rng) * 50.0;
        cfg.ratio = 1.0 + sm64_unit(&rng) * 99.0;
        cfg.hysteresis_db = sm64_unit(&rng) * 12.0;
        cfg.attack_ms = sm64_unit(&rng) * 20.0;
        cfg.hold_ms = sm64_unit(&rng) * 50.0;
        cfg.release_ms = sm64_unit(&rng) * 100.0;
        cfg.floor_db = -100.0 + sm64_unit(&rng) * 90.0;
        cfg.link_channels = (sm64_bounded(&rng, 2u) == 0u) ? 1 : 0;

        ISO_CHECK(daw_gate_create(sr, ch, &cfg, &gate) == DAW_OK);
        for (c = 0u; c < ch; ++c) {
            orig[c] = (double *)malloc(256u * sizeof(double));
            out[c] = (double *)malloc(256u * sizeof(double));
            for (f = 0u; f < 256u; ++f) {
                orig[c][f] = sm64_bipolar(&rng);
                out[c][f] = orig[c][f];
            }
        }
        ISO_CHECK(daw_gate_process_block(gate, out, ch, 256u, NULL, 0u, &tel) == DAW_OK);
        ISO_CHECK(tel.min_gain_db >= cfg.floor_db - 1.0e-9 && tel.min_gain_db <= 1.0e-9);
        for (c = 0u; c < ch; ++c) {
            for (f = 0u; f < 256u; ++f) {
                check_hygienic(out[c][f]);
                ISO_CHECK(t_fabs(out[c][f]) <= t_fabs(orig[c][f]) + 1.0e-12);
            }
            free(orig[c]);
            free(out[c]);
        }
        daw_gate_destroy(&gate);
    }

    /* Regression: pure 0 dBFS sine true peak & +32 dBFS high-level gating */
    {
        double sr = 48000.0;
        double *sine = alloc_sine_wave(100.0, sr, 4800u, 1.0);
        double *loud = alloc_sine_wave(997.0, sr, 48000u, 40.0);
        const double *ro1[1];
        const double *ro2[2];
        double expected_tp = 0.0;
        daw_loudness_meter_t *whole = NULL, *chunked = NULL, *loud_m = NULL;
        daw_loudness_snapshot_t sw = {0}, sc = {0}, sl = {0};
        size_t pos = 0u;

        ro1[0] = sine;
        ISO_CHECK(daw_measure_true_peak(ro1, 1u, 4800u, &expected_tp) == DAW_OK);
        ISO_CHECK_EQ_DBL(expected_tp, 1.0, 1.0e-6);

        ISO_CHECK(daw_loudness_meter_create(sr, 1u, &whole) == DAW_OK);
        ISO_CHECK(daw_loudness_meter_process_block(whole, ro1, 1u, 4800u, &sw) == DAW_OK);
        ISO_CHECK_EQ_DBL(sw.true_peak, expected_tp, 1.0e-12);

        ISO_CHECK(daw_loudness_meter_create(sr, 1u, &chunked) == DAW_OK);
        while (pos < 4800u) {
            size_t step = (4800u - pos < 137u) ? (4800u - pos) : 137u;
            ro1[0] = &sine[pos];
            ISO_CHECK(daw_loudness_meter_process_block(chunked, ro1, 1u, step, &sc) == DAW_OK);
            pos += step;
        }
        ISO_CHECK_EQ_DBL(sc.true_peak, sw.true_peak, 1.0e-12);

        ISO_CHECK(daw_loudness_meter_create(sr, 2u, &loud_m) == DAW_OK);
        ro2[0] = loud; ro2[1] = loud;
        ISO_CHECK(daw_loudness_meter_process_block(loud_m, ro2, 2u, 48000u, &sl) == DAW_OK);
        ISO_CHECK_EQ_DBL(sl.integrated_lufs, sl.momentary_lufs, 0.1);
        ISO_CHECK(sl.integrated_lufs > 30.0);

        free(sine); free(loud);
        daw_loudness_meter_destroy(&whole);
        daw_loudness_meter_destroy(&chunked);
        daw_loudness_meter_destroy(&loud_m);
    }
}

int main(void) {
    test_eq_all_band_types_and_topologies();
    test_eq_notch_and_peaking_accuracy();
    test_compressor_soft_knee_sidechain_and_lookahead();
    test_limiter_intersample_overshoot();
    test_noise_gate_hysteresis_hold_floor();
    test_loudness_meter_calibration_and_gating();
    test_hostile_cwe_suite();
    test_pbt_suite();
    return ISO_TEST_RESULT();
}

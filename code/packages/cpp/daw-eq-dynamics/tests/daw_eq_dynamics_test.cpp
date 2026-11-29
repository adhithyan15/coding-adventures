// daw_eq_dynamics_test.cpp — Unit, Hostile/Zero-CVE, Exact-Heap-Boundary, and
// SplitMix64 PBT tests for cpp/daw-eq-dynamics (pure ISO C++17, zero <cmath>).
#include "daw_eq_dynamics.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <vector>

namespace ded = ca::daw_eq_dynamics;

namespace {

constexpr double TEST_TWO_PI = 6.28318530717958647692528676655900577;
constexpr double TEST_INV_P2 = 0.63661977236758134307553505349005745;

std::uint32_t t_bits_of_f(float x) {
    std::uint32_t b = 0u;
    std::memcpy(&b, &x, sizeof(b));
    return b;
}

std::uint64_t t_bits_of(double x) {
    std::uint64_t b = 0u;
    std::memcpy(&b, &x, sizeof(b));
    return b;
}

double t_double_of(std::uint64_t b) {
    double x = 0.0;
    std::memcpy(&x, &b, sizeof(x));
    return x;
}

double t_fabs(double x) {
    return t_double_of(t_bits_of(x) & UINT64_C(0x7FFFFFFFFFFFFFFF));
}

bool t_isfinite(double x) {
    return ((t_bits_of(x) >> 52) & UINT64_C(0x7FF)) != UINT64_C(0x7FF);
}

void t_sincos(double x, double& sout, double& cout) {
    constexpr double PIO2_HI = 1.57079632673412561417;
    constexpr double PIO2_LO = 6.07710050650619224932e-11;
    if (t_fabs(x) > 1.0e6) {
        auto turns = static_cast<std::int64_t>(x / TEST_TWO_PI);
        x -= static_cast<double>(turns) * TEST_TWO_PI;
    }
    double q_raw = x * TEST_INV_P2;
    auto q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    double z = r * r;

    double s = 1.0 / 355687428096000.0;
    s = -1.0 / 1307674368000.0 + z * s;
    s = 1.0 / 6227020800.0 + z * s;
    s = -1.0 / 39916800.0 + z * s;
    s = 1.0 / 362880.0 + z * s;
    s = -1.0 / 5040.0 + z * s;
    s = 1.0 / 120.0 + z * s;
    s = -1.0 / 6.0 + z * s;
    s = r + r * z * s;

    double c = -1.0 / 6402373705728000.0;
    c = 1.0 / 20922789888000.0 + z * c;
    c = -1.0 / 87178291200.0 + z * c;
    c = 1.0 / 479001600.0 + z * c;
    c = -1.0 / 3628800.0 + z * c;
    c = 1.0 / 40320.0 + z * c;
    c = -1.0 / 720.0 + z * c;
    c = 1.0 / 24.0 + z * c;
    c = 1.0 - 0.5 * z + z * z * c;

    int quad = static_cast<int>(q & 3);
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0: sout = s;  cout = c;  break;
        case 1: sout = c;  cout = -s; break;
        case 2: sout = -s; cout = -c; break;
        default: sout = -c; cout = s; break;
    }
}

double t_sin(double x) { double s = 0.0, c = 0.0; t_sincos(x, s, c); return s; }
double t_cos(double x) { double s = 0.0, c = 0.0; t_sincos(x, s, c); return c; }

std::vector<double> sine_wave(double freq_hz, double sr, std::size_t len, double amp) {
    std::vector<double> v(len);
    for (std::size_t i = 0u; i < len; ++i) {
        v[i] = amp * t_sin(TEST_TWO_PI * freq_hz * static_cast<double>(i) / sr);
    }
    return v;
}

template <typename F>
bool throws_err(ded::Error expected, F&& fn) {
    try {
        fn();
    } catch (const ded::EqDynamicsError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

struct SplitMix64 {
    std::uint64_t state;
    explicit SplitMix64(std::uint64_t seed) : state(seed) {}
    std::uint64_t next_u64() {
        state += UINT64_C(0x9E3779B97F4A7C15);
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
        return z ^ (z >> 31);
    }
    std::uint64_t bounded(std::uint64_t n) {
        std::uint64_t threshold = (UINT64_C(0) - n) % n;
        for (;;) {
            std::uint64_t x = next_u64();
            if (x >= threshold) return x % n;
        }
    }
    double unit() {
        return static_cast<double>(next_u64() >> 11) / 9007199254740992.0;
    }
    double bipolar() { return unit() * 2.0 - 1.0; }
};

void check_hygienic(double v) {
    ISO_CHECK(t_isfinite(v));
    ISO_CHECK(v == 0.0 || t_fabs(v) >= ded::SUBNORMAL_THRESHOLD);
    ISO_CHECK(t_bits_of(v) != t_bits_of(-0.0));
}

void test_eq_all_band_types_and_topologies() {
    const ded::EqBandType types[7] = {
        ded::EqBandType::Hpf, ded::EqBandType::Lpf, ded::EqBandType::Bandpass,
        ded::EqBandType::Notch, ded::EqBandType::Peaking,
        ded::EqBandType::LowShelf, ded::EqBandType::HighShelf
    };
    const ded::EqTopology topos[2] = { ded::EqTopology::ZdfSvf, ded::EqTopology::BiquadDf2t };

    for (auto topo : topos) {
        std::vector<ded::EqBand> bands;
        for (std::size_t i = 0u; i < 7u; ++i) {
            ded::EqBand b;
            b.band_type = types[i];
            b.topology = topo;
            b.freq_hz = 120.0 * static_cast<double>(i + 1u);
            b.q = 0.707;
            b.gain_db = (types[i] == ded::EqBandType::Peaking ||
                         types[i] == ded::EqBandType::LowShelf ||
                         types[i] == ded::EqBandType::HighShelf) ? 6.0 : 0.0;
            bands.push_back(b);
        }
        ded::ParametricEq eq(48000.0, 2u, bands);
        for (std::size_t i = 0u; i < bands.size(); ++i) {
            auto r = eq.band_max_pole_radius(i);
            ISO_CHECK(r.has_value() && *r < 1.0);
        }
        std::vector<std::vector<double>> bufs = {
            sine_wave(1000.0, 48000.0, 512u, 0.5),
            sine_wave(1000.0, 48000.0, 512u, 0.5)
        };
        eq.process_block(bufs);
        for (const auto& ch : bufs) {
            for (double s : ch) check_hygienic(s);
        }
    }

    ded::EqBand nb;
    nb.band_type = ded::EqBandType::Notch;
    nb.topology = ded::EqTopology::ZdfSvf;
    nb.freq_hz = 1000.0;
    nb.q = 5.0;
    ded::ParametricEq notch(48000.0, 1u, {nb});
    std::vector<std::vector<double>> sig = { sine_wave(1000.0, 48000.0, 4096u, 1.0) };
    notch.process_block(sig);
    double steady_peak = 0.0;
    for (std::size_t i = 3072u; i < 4096u; ++i) {
        double a = t_fabs(sig[0][i]);
        if (a > steady_peak) steady_peak = a;
    }
    ISO_CHECK(steady_peak < 0.05);

    ded::EqBand pb;
    pb.band_type = ded::EqBandType::Peaking;
    pb.topology = ded::EqTopology::BiquadDf2t;
    pb.freq_hz = 1000.0;
    pb.q = 2.0;
    pb.gain_db = 6.0;
    ded::ParametricEq peak_eq(48000.0, 1u, {pb});
    std::vector<std::vector<double>> sig2 = { sine_wave(1000.0, 48000.0, 4096u, 0.25) };
    peak_eq.process_block(sig2);
    double boosted_peak = 0.0;
    for (std::size_t i = 3072u; i < 4096u; ++i) {
        double a = t_fabs(sig2[0][i]);
        if (a > boosted_peak) boosted_peak = a;
    }
    ISO_CHECK_EQ_DBL(boosted_peak, 0.499, 0.03);
}

void test_compressor_limiter_gate_loudness() {
    ded::CompressorConfig ccfg;
    ccfg.mode = ded::DetectionMode::Peak;
    ccfg.threshold_db = -20.0;
    ccfg.ratio = 4.0;
    ccfg.knee_db = 6.0;
    ccfg.attack_ms = 0.5;
    ccfg.release_ms = 50.0;
    ccfg.lookahead_ms = 2.0;
    ded::Compressor comp(48000.0, 2u, ccfg);
    ISO_CHECK_EQ_UINT(comp.lookahead_frames(), 96u);
    std::vector<std::vector<double>> cbufs(2u, std::vector<double>(512u, 0.1));
    std::vector<std::vector<double>> sc_hot(1u, std::vector<double>(512u, 0.9));
    auto ctel = comp.process_block(cbufs, &sc_hot);
    ISO_CHECK(ctel.max_gain_reduction_db < -10.0);
    ISO_CHECK(t_fabs(cbufs[0][500]) < 0.03);
    ISO_CHECK_EQ_DBL(cbufs[0][500], cbufs[1][500], 1e-12);

    ded::LookaheadLimiter lim(48000.0, 2u, ded::LookaheadLimiterConfig{});
    double ceiling = lim.ceiling_linear();
    std::vector<std::vector<double>> lbufs(2u, std::vector<double>(1024u, 0.0));
    for (std::size_t i = 0u; i < 512u; ++i) {
        double v = ((i / 2u) % 2u == 0u) ? 1.5 : -1.5;
        lbufs[0][i] = v;
        lbufs[1][i] = -v * 0.8;
    }
    auto ltel = lim.process_block(lbufs);
    ISO_CHECK(ltel.min_gain_applied < 1.0);
    double post_tp = ded::measure_true_peak(lbufs);
    ISO_CHECK(post_tp <= ceiling + 1.0e-9);

    ded::NoiseGateConfig gcfg;
    gcfg.threshold_db = -20.0;
    gcfg.ratio = 50.0;
    gcfg.hysteresis_db = 6.0;
    gcfg.attack_ms = 0.0;
    gcfg.hold_ms = 10.0;
    gcfg.release_ms = 0.0;
    gcfg.floor_db = -60.0;
    ded::NoiseGate gate(1000.0, 1u, gcfg);
    std::vector<std::vector<double>> burst = { std::vector<double>(20u, 0.5) };
    auto g1 = gate.process_block(burst);
    ISO_CHECK(g1.state == ded::GateState::Open);
    ISO_CHECK_EQ_DBL(burst[0][19], 0.5, 1e-9);
    std::vector<std::vector<double>> mid = { std::vector<double>(25u, 0.0708) };
    auto g2 = gate.process_block(mid);
    ISO_CHECK(g2.state == ded::GateState::Open);
    ISO_CHECK_EQ_DBL(mid[0][24], 0.0708, 1e-9);
    std::vector<std::vector<double>> quiet = { std::vector<double>(20u, 0.001) };
    auto g3 = gate.process_block(quiet);
    ISO_CHECK(g3.state == ded::GateState::Closed);
    ISO_CHECK(t_fabs(quiet[0][19]) <= 0.001 * 0.002);

    for (double sr : { 48000.0, 44100.0, 96000.0 }) {
        ded::LoudnessMeter meter(sr, 2u);
        auto frames = static_cast<std::size_t>(sr * 3.5);
        auto s = sine_wave(997.0, sr, frames, 0.1);
        std::size_t pos = 0u;
        auto snap = meter.snapshot();
        while (pos < frames) {
            std::size_t step = (frames - pos < 4096u) ? (frames - pos) : 4096u;
            const double* ptrs[2] = { &s[pos], &s[pos] };
            snap = meter.process_block(ptrs, 2u, step);
            pos += step;
        }
        ISO_CHECK_EQ_DBL(snap.momentary_lufs, -20.0, 0.25);
        ISO_CHECK_EQ_DBL(snap.short_term_lufs, -20.0, 0.25);
        ISO_CHECK_EQ_DBL(snap.integrated_lufs, -20.0, 0.25);
        ISO_CHECK(snap.true_peak >= snap.sample_peak);
    }

    {
        double sr = 48000.0;
        ded::LoudnessMeter meter(sr, 2u);
        std::vector<double> silence(48000u, 0.0);
        auto qsig = sine_wave(997.0, sr, 48000u, 0.01);
        auto tone = sine_wave(997.0, sr, 48000u, 0.1);
        meter.process_block({silence, silence});
        meter.process_block({silence, silence});
        meter.process_block({qsig, qsig});
        meter.process_block({qsig, qsig});
        for (int k = 0; k < 4; ++k) meter.process_block({tone, tone});
        auto snap = meter.snapshot();
        ISO_CHECK_EQ_DBL(snap.integrated_lufs, -20.0, 0.25);
    }
}

void test_hostile_cwe_suite() {
    double nan_v = std::numeric_limits<double>::quiet_NaN();
    double inf_v = std::numeric_limits<double>::infinity();
    double ninf_v = -std::numeric_limits<double>::infinity();

    for (double bad : { nan_v, inf_v, ninf_v }) {
        ISO_CHECK(throws_err(ded::Error::NonFiniteOutput, [=] { ded::flush_denormal(bad); }));
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::db_to_linear(bad); }));
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::linear_to_db_floored(bad, -144.0); }));
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::linear_to_db_floored(0.5, bad); }));
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::narrow_float(bad); }));
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::ParametricEq(bad, 2u, {}); }));

        ded::EqBand b; b.freq_hz = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::ParametricEq(48000.0, 1u, {b}); }));
        b = ded::EqBand{}; b.q = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::ParametricEq(48000.0, 1u, {b}); }));
        b = ded::EqBand{}; b.gain_db = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::ParametricEq(48000.0, 1u, {b}); }));

        ded::CompressorConfig cc; cc.threshold_db = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::Compressor(48000.0, 2u, cc); }));
        cc = ded::CompressorConfig{}; cc.ratio = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::Compressor(48000.0, 2u, cc); }));
        cc = ded::CompressorConfig{}; cc.lookahead_ms = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::Compressor(48000.0, 2u, cc); }));

        ded::LookaheadLimiterConfig lc; lc.ceiling_db = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::LookaheadLimiter(48000.0, 2u, lc); }));
        lc = ded::LookaheadLimiterConfig{}; lc.lookahead_ms = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::LookaheadLimiter(48000.0, 2u, lc); }));

        ded::NoiseGateConfig gc; gc.hysteresis_db = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::NoiseGate(48000.0, 2u, gc); }));
        gc = ded::NoiseGateConfig{}; gc.floor_db = bad;
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::NoiseGate(48000.0, 2u, gc); }));

        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] { ded::LoudnessMeter(bad, 2u); }));
        ISO_CHECK(throws_err(ded::Error::NonFiniteInput, [=] {
            ded::LoudnessMeter::with_channel_weights(48000.0, {1.0, bad});
        }));
    }

    // Zero divisors / dimensions & bounds checked BEFORE FTZ & enums
    ISO_CHECK(throws_err(ded::Error::ZeroDivision, [] { ded::ParametricEq(0.0, 2u, {}); }));
    ISO_CHECK(throws_err(ded::Error::ZeroDimension, [] { ded::ParametricEq(48000.0, 0u, {}); }));
    ISO_CHECK(throws_err(ded::Error::ZeroDivision, [] {
        ded::EqBand b; b.q = 0.0; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::ZeroDivision, [] {
        ded::EqBand b; b.q = -0.0; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.q = 1.0e-35; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.q = 5.0e-324; ded::ParametricEq(48000.0, 1u, {b});
    }));
    {
        ded::EqBand b; b.q = ded::MIN_Q;
        ded::ParametricEq eq_min_q(48000.0, 1u, {b});
        ded::EqBand sub_b; sub_b.freq_hz = 1.0e-35;
        ISO_CHECK(throws_err(ded::Error::OutOfRange, [&] { eq_min_q.set_band(0u, sub_b); }));
        sub_b = ded::EqBand{}; sub_b.q = 1.0e-35;
        ISO_CHECK(throws_err(ded::Error::OutOfRange, [&] { eq_min_q.set_band(0u, sub_b); }));
    }
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.freq_hz = 1.0e-35; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.freq_hz = 5.0e-324; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.freq_hz = 0.0; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::ParametricEq(1.0e-35, 2u, {});
    }));
    ISO_CHECK(throws_err(ded::Error::ZeroDivision, [] {
        ded::ParametricEq(-0.0, 2u, {});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.freq_hz = 0.495 * 48000.0; ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::EqBand b; b.band_type = static_cast<ded::EqBandType>(99); ded::ParametricEq(48000.0, 1u, {b});
    }));
    ISO_CHECK(throws_err(ded::Error::ZeroDivision, [] {
        ded::CompressorConfig cc; cc.ratio = 0.0; ded::Compressor(48000.0, 2u, cc);
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::CompressorConfig cc; cc.ratio = 1.0e-35; ded::Compressor(48000.0, 2u, cc);
    }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] {
        ded::CompressorConfig cc; cc.mode = static_cast<ded::DetectionMode>(99); ded::Compressor(48000.0, 2u, cc);
    }));
    ISO_CHECK(throws_err(ded::Error::ZeroDivision, [] { ded::LoudnessMeter(0.0, 2u); }));
    ISO_CHECK(throws_err(ded::Error::ZeroDimension, [] { ded::LoudnessMeter(48000.0, 0u); }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] { ded::LoudnessMeter(7999.0, 2u); }));

    // Resource caps + CWE-681 narrowing
    ISO_CHECK(throws_err(ded::Error::LimitExceeded, [] {
        ded::ParametricEq(48000.0, ded::MAX_CHANNELS + 1u, {});
    }));
    ISO_CHECK(throws_err(ded::Error::LimitExceeded, [] {
        std::vector<ded::EqBand> nine(ded::MAX_EQ_BANDS + 1u);
        ded::ParametricEq(48000.0, 1u, nine);
    }));
    {
        ded::ParametricEq eq(48000.0, 1u, {ded::EqBand{}});
        std::vector<std::vector<double>> huge(1u, std::vector<double>(ded::MAX_BLOCK_FRAMES + 1u, 0.0));
        ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { eq.process_block(huge); }));
    }
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] { ded::narrow_float(DBL_MAX); }));
    ISO_CHECK(throws_err(ded::Error::OutOfRange, [] { ded::narrow_float(-DBL_MAX); }));
    ISO_CHECK(t_isfinite(ded::narrow_float(FLT_MAX)));
    ISO_CHECK(t_bits_of_f(ded::narrow_float(-0.0)) == UINT32_C(0));
    ISO_CHECK(t_bits_of_f(ded::narrow_float(1.0e-42)) == UINT32_C(0));
    ISO_CHECK(t_bits_of_f(ded::narrow_float(-1.0e-42)) == UINT32_C(0));
    ISO_CHECK(t_bits_of_f(ded::narrow_float(1.0e-35)) == UINT32_C(0));
    ISO_CHECK(t_bits_of(ded::linear_to_db_floored(0.0, -0.0)) == UINT64_C(0));
    ISO_CHECK(t_bits_of(ded::linear_to_db_floored(0.0, 5.0e-324)) == UINT64_C(0));
    ISO_CHECK(t_bits_of(ded::linear_to_db_floored(-0.5, -0.0)) == UINT64_C(0));
    ISO_CHECK(t_bits_of(ded::linear_to_db_floored(1.0e-320, 5.0e-324)) == UINT64_C(0));
    ISO_CHECK_EQ_DBL(ded::linear_to_db_floored(0.0, -144.0), -144.0, 0.0);

    // Pointer aliasing, NULL pointers, and exact-size heap boundary tests
    {
        ded::ParametricEq eq(48000.0, 2u, {ded::EqBand{}});
        ded::Compressor comp(48000.0, 2u);
        ded::LookaheadLimiter lim(48000.0, 2u);
        ded::NoiseGate gate(48000.0, 2u);
        ded::LoudnessMeter meter(48000.0, 2u);
        double ch0[4] = {0.1, 0.2, 0.3, 0.4};
        double ch1[4] = {0.2, 0.2, 0.2, 0.2};
        double* bad_null[2] = { ch0, nullptr };
        double* aliased[2] = { ch0, ch0 };
        double* good[2] = { ch0, ch1 };
        const double* sc_alias[1] = { ch0 };

        ISO_CHECK(throws_err(ded::Error::NullPointer, [&] { eq.process_block(bad_null, 2u, 4u); }));
        ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { eq.process_block(aliased, 2u, 4u); }));
        ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { comp.process_block(aliased, 2u, 4u); }));
        ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { lim.process_block(aliased, 2u, 4u); }));
        ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { gate.process_block(aliased, 2u, 4u); }));
        ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] {
            comp.process_block(good, 2u, 4u, sc_alias, 1u);
        }));
        ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] {
            gate.process_block(good, 2u, 4u, sc_alias, 1u);
        }));
        {
            std::vector<std::vector<double>> vbufs(2u, std::vector<double>(4u, 0.2));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] {
                comp.process_block(vbufs, &vbufs);
            }));
        }

        // Exact heap malloc(0), 1-sample, 3-sample boundary tests
        auto* exact1 = static_cast<double*>(std::malloc(1u * sizeof(double)));
        auto* exact3 = static_cast<double*>(std::malloc(3u * sizeof(double)));
        auto* empty_buf = static_cast<double*>(std::malloc(0u));
        exact1[0] = 0.5;
        exact3[0] = 0.9; exact3[1] = 0.9; exact3[2] = -0.9;

        ded::ParametricEq eq1(48000.0, 1u, {ded::EqBand{}});
        ded::LoudnessMeter m1(48000.0, 1u);
        double* p0[1] = { empty_buf };
        const double* ro0[1] = { empty_buf };
        eq1.process_block(p0, 1u, 0u);
        m1.process_block(ro0, 1u, 0u);
        ISO_CHECK_EQ_DBL(ded::measure_true_peak(ro0, 1u, 0u), 0.0, 0.0);

        double* p1[1] = { exact1 };
        const double* ro1[1] = { exact1 };
        ISO_CHECK_EQ_DBL(ded::measure_true_peak(ro1, 1u, 1u), 0.5, 1e-12);
        eq1.process_block(p1, 1u, 1u);
        m1.process_block(ro1, 1u, 1u);

        const double* ro3[1] = { exact3 };
        ISO_CHECK(ded::measure_true_peak(ro3, 1u, 3u) >= 0.9);
        m1.process_block(ro3, 1u, 3u);

        // Exact 1-element heap and std::vector structural-before-scan boundary checks
        {
            ded::Compressor comp1(48000.0, 1u);
            ded::LookaheadLimiter lim1(48000.0, 1u);
            ded::NoiseGate gate1(48000.0, 1u);
            auto* exact1_b = static_cast<double*>(std::malloc(1u * sizeof(double)));
            exact1_b[0] = -0.5;
            double* p2[2] = { exact1, exact1_b };

            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { eq.process_block(p1, 1u, 4096u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { comp.process_block(p1, 1u, 4096u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { lim.process_block(p1, 1u, 4096u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { gate.process_block(p1, 1u, 4096u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { meter.process_block(ro1, 1u, 4096u); }));

            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { eq1.process_block(p1, 2u, 1u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { comp1.process_block(p1, 2u, 1u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { lim1.process_block(p1, 2u, 1u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { gate1.process_block(p1, 2u, 1u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { m1.process_block(ro1, 2u, 1u); }));

            ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { eq1.process_block(p1, 1u, ded::MAX_BLOCK_FRAMES + 1u); }));
            ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { comp1.process_block(p1, 1u, ded::MAX_BLOCK_FRAMES + 1u); }));
            ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { lim1.process_block(p1, 1u, ded::MAX_BLOCK_FRAMES + 1u); }));
            ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { gate1.process_block(p1, 1u, ded::MAX_BLOCK_FRAMES + 1u); }));
            ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { m1.process_block(ro1, 1u, ded::MAX_BLOCK_FRAMES + 1u); }));
            ISO_CHECK(throws_err(ded::Error::LimitExceeded, [&] { ded::measure_true_peak(ro1, 1u, ded::MAX_BLOCK_FRAMES + 1u); }));

            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { comp.process_block(p2, 2u, 1u, ro1, 3u); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { gate.process_block(p2, 2u, 1u, ro1, 3u); }));

            std::vector<std::vector<double>> exact_vec1 = { {0.25} };
            std::vector<std::vector<double>> ragged_vec2 = { {0.1}, {0.1, 0.2} };
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { eq.process_block(exact_vec1); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { comp.process_block(exact_vec1); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { lim.process_block(exact_vec1); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { gate.process_block(exact_vec1); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { meter.process_block(exact_vec1); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { eq.process_block(ragged_vec2); }));
            ISO_CHECK(throws_err(ded::Error::ShapeMismatch, [&] { ded::measure_true_peak(ragged_vec2); }));

            std::free(exact1_b);
        }

        std::free(empty_buf);
        std::free(exact1);
        std::free(exact3);
    }

    // Subnormal FTZ + transactional rollback on mid-block DBL_MAX overflow
    for (double sub : { 1.0e-320, -1.0e-310, 5.0e-31, -0.0 }) {
        double out = ded::flush_denormal(sub);
        ISO_CHECK(t_bits_of(out) == UINT64_C(0));
    }
    ISO_CHECK(ded::flush_denormal(ded::SUBNORMAL_THRESHOLD) == ded::SUBNORMAL_THRESHOLD);

    {
        ded::EqBand b1; b1.topology = ded::EqTopology::BiquadDf2t; b1.gain_db = 6.0;
        ded::EqBand b2; b2.topology = ded::EqTopology::ZdfSvf; b2.freq_hz = 2000.0; b2.gain_db = 6.0;
        ded::ParametricEq eq(48000.0, 1u, {b1, b2});
        std::vector<std::vector<double>> buf = {{ 0.25, DBL_MAX }};
        ISO_CHECK(throws_err(ded::Error::NonFiniteOutput, [&] { eq.process_block(buf); }));
        ISO_CHECK_EQ_DBL(buf[0][0], 0.25, 0.0);
        ISO_CHECK(buf[0][1] == DBL_MAX);
        ISO_CHECK(throws_err(ded::Error::NonFiniteOutput, [&] { eq.process_sample(0u, DBL_MAX); }));

        ded::CompressorConfig cc; cc.threshold_db = 24.0; cc.ratio = 1.0; cc.makeup_db = 6.0;
        ded::Compressor comp(48000.0, 1u, cc);
        ISO_CHECK(throws_err(ded::Error::NonFiniteOutput, [&] { comp.process_block(buf); }));
        ISO_CHECK_EQ_DBL(buf[0][0], 0.25, 0.0);

        ded::LoudnessMeter meter(48000.0, 1u);
        ISO_CHECK(throws_err(ded::Error::NonFiniteOutput, [&] { meter.process_block(buf); }));
        ISO_CHECK_EQ_DBL(meter.snapshot().sample_peak, 0.0, 0.0);
    }

    // Extreme 1e250 RMS recovery & DBL_MAX limiter
    {
        ded::CompressorConfig cc;
        cc.mode = ded::DetectionMode::Rms;
        cc.threshold_db = -20.0;
        cc.ratio = 4.0;
        cc.rms_window_ms = 0.1;
        ded::Compressor comp(48000.0, 1u, cc);
        std::vector<std::vector<double>> huge = {{ 1.0e250 }};
        auto tel_h = comp.process_block(huge);
        ISO_CHECK(tel_h.peak_detector_db > 4000.0);
        ISO_CHECK(t_isfinite(huge[0][0]));

        std::vector<std::vector<double>> rec(1u, std::vector<double>(51200u, 1.0));
        (void)comp.process_block(rec);
        std::vector<std::vector<double>> tail(1u, std::vector<double>(256u, 1.0));
        auto tel_t = comp.process_block(tail);
        ISO_CHECK(t_fabs(tel_t.peak_detector_db) < 0.1);
        ISO_CHECK(t_fabs(tail[0][255]) > 0.1);

        ded::LookaheadLimiter lim(48000.0, 2u);
        std::vector<std::vector<double>> lbufs = {
            { 0.25, DBL_MAX, DBL_MAX, 0.0, 0.0, 0.0 },
            { -0.25, DBL_MAX, -DBL_MAX, 0.0, 0.0, 0.0 }
        };
        auto ltel = lim.process_block(lbufs);
        ISO_CHECK(t_isfinite(ltel.input_true_peak));
        ISO_CHECK(ded::measure_true_peak(lbufs) <= lim.ceiling_linear() + 1.0e-9);
    }
}

void test_pbt_suite() {
    const ded::EqBandType types[7] = {
        ded::EqBandType::Hpf, ded::EqBandType::Lpf, ded::EqBandType::Bandpass,
        ded::EqBandType::Notch, ded::EqBandType::Peaking,
        ded::EqBandType::LowShelf, ded::EqBandType::HighShelf
    };
    const ded::EqTopology topos[2] = { ded::EqTopology::ZdfSvf, ded::EqTopology::BiquadDf2t };

    SplitMix64 rng(UINT64_C(0xDA05000100020003));
    for (int trial = 0; trial < 40; ++trial) {
        double sr = 8000.0 + rng.unit() * 184000.0;
        std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
        std::size_t nb = 1u + static_cast<std::size_t>(rng.bounded(ded::MAX_EQ_BANDS));
        std::vector<ded::EqBand> bands(nb);
        for (std::size_t i = 0u; i < nb; ++i) {
            bands[i].band_type = types[static_cast<std::size_t>(rng.bounded(7u))];
            bands[i].topology = topos[static_cast<std::size_t>(rng.bounded(2u))];
            bands[i].freq_hz = 20.0 + rng.unit() * (0.48 * sr - 20.0);
            bands[i].q = 0.2 + rng.unit() * 12.0;
            bands[i].gain_db = -24.0 + rng.unit() * 48.0;
        }
        ded::ParametricEq eq(sr, ch, bands);
        for (std::size_t i = 0u; i < nb; ++i) {
            auto r = eq.band_max_pole_radius(i);
            ISO_CHECK(r.has_value() && *r < 1.0);
        }
        std::vector<std::vector<double>> bufs(ch, std::vector<double>(128u));
        for (auto& row : bufs) {
            for (double& s : row) s = rng.bipolar();
        }
        eq.process_block(bufs);
        for (const auto& row : bufs) {
            for (double s : row) check_hygienic(s);
        }
    }

    rng = SplitMix64(UINT64_C(0xDA05444455556666));
    for (int trial = 0; trial < 40; ++trial) {
        double sr = 16000.0 + rng.unit() * 80000.0;
        std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
        ded::LookaheadLimiterConfig cfg;
        cfg.ceiling_db = -24.0 + rng.unit() * 24.0;
        cfg.lookahead_ms = rng.unit() * 50.0;
        cfg.release_ms = 1.0 + rng.unit() * 100.0;
        cfg.link_channels = (rng.bounded(2u) == 0u);
        ded::LookaheadLimiter lim(sr, ch, cfg);
        double ceiling = lim.ceiling_linear();

        std::vector<std::vector<double>> bufs(ch, std::vector<double>(256u));
        for (std::size_t c = 0u; c < ch; ++c) {
            for (std::size_t f = 0u; f < 256u; ++f) {
                bufs[c][f] = (trial % 3 == 0 && (f % 4u < 2u))
                                 ? 3.0 * rng.unit()
                                 : 2.5 * rng.bipolar();
            }
        }
        lim.process_block(bufs);
        for (const auto& row : bufs) {
            for (double s : row) {
                check_hygienic(s);
                ISO_CHECK(t_fabs(s) <= ceiling + 1.0e-12);
            }
        }
        ISO_CHECK(ded::measure_true_peak(bufs) <= ceiling + 1.0e-9);
    }

    rng = SplitMix64(UINT64_C(0xDA05AAAABBBBCCCC));
    const double srs[3] = { 44100.0, 48000.0, 96000.0 };
    for (int trial = 0; trial < 12; ++trial) {
        double sr = srs[static_cast<std::size_t>(rng.bounded(3u))];
        auto total = static_cast<std::size_t>(sr * 0.6);
        double freq = 200.0 + rng.unit() * 3000.0;
        double amp = 0.05 + rng.unit() * 0.9;
        std::vector<double> left(total), right(total);
        for (std::size_t i = 0u; i < total; ++i) {
            left[i] = amp * t_sin(TEST_TWO_PI * freq * static_cast<double>(i) / sr);
            right[i] = 0.8 * amp * t_cos(TEST_TWO_PI * (freq * 1.1) * static_cast<double>(i) / sr);
        }
        ded::LoudnessMeter whole(sr, 2u);
        auto s_whole = whole.process_block({left, right});
        ded::LoudnessMeter chunked(sr, 2u);
        auto s_chunked = chunked.snapshot();
        std::size_t pos = 0u;
        while (pos < total) {
            std::size_t step = 1u + static_cast<std::size_t>(rng.bounded(512u));
            if (step > total - pos) step = total - pos;
            const double* ptrs[2] = { &left[pos], &right[pos] };
            s_chunked = chunked.process_block(ptrs, 2u, step);
            pos += step;
        }
        ISO_CHECK(s_whole.true_peak >= s_whole.sample_peak);
        ISO_CHECK_EQ_DBL(s_whole.momentary_lufs, s_chunked.momentary_lufs, 1.0e-9);
        ISO_CHECK_EQ_DBL(s_whole.short_term_lufs, s_chunked.short_term_lufs, 1.0e-9);
        ISO_CHECK_EQ_DBL(s_whole.integrated_lufs, s_chunked.integrated_lufs, 1.0e-9);
        ISO_CHECK_EQ_DBL(s_whole.rms_linear, s_chunked.rms_linear, 1.0e-12);
        ISO_CHECK_EQ_DBL(s_whole.true_peak, s_chunked.true_peak, 1.0e-12);
    }

    // Regression: pure 0 dBFS sine true peak & +32 dBFS high-level gating
    {
        double sr = 48000.0;
        auto sine = sine_wave(100.0, sr, 4800u, 1.0);
        auto loud = sine_wave(997.0, sr, 48000u, 40.0);
        double expected_tp = ded::measure_true_peak(std::vector<std::vector<double>>{sine});
        ISO_CHECK_EQ_DBL(expected_tp, 1.0, 1.0e-6);
        ded::LoudnessMeter whole(sr, 1u);
        auto sw = whole.process_block({sine});
        ISO_CHECK_EQ_DBL(sw.true_peak, expected_tp, 1.0e-12);

        ded::LoudnessMeter loud_m(sr, 2u);
        auto sl = loud_m.process_block({loud, loud});
        ISO_CHECK_EQ_DBL(sl.integrated_lufs, sl.momentary_lufs, 0.1);
        ISO_CHECK(sl.integrated_lufs > 30.0);
    }
}

} // namespace

int main() {
    test_eq_all_band_types_and_topologies();
    test_compressor_limiter_gate_loudness();
    test_hostile_cwe_suite();
    test_pbt_suite();
    return ISO_TEST_RESULT();
}

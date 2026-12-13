// synth_physical_granular_test.cpp — Pure ISO C++17 tests for synth-physical-granular (SYN03).
//
// Covers:
// - Unit tests matching Rust lib.rs (KS Thiran passivity, pick comb, BiWG meend, Modal decay, Granular windows)
// - Hostile input & Zero-CVE tests (CWE-20/119/125/190/369/400/476/674/681/787/908)
// - Exact-size std::vector boundary tests & uintptr_t buffer overlap rejection
// - Rule-of-5 copy/move/equality & transactional error atomicity
// - SplitMix64 property-based tests matching Rust test_pbt.rs
#include "iso_test.h"
#include "synth_physical_granular.hpp"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>
#include <vector>

namespace spg = ca::synth_physical_granular;

namespace {

constexpr double TEST_TWO_PI = 6.28318530717958647692528676655900577;

inline double dbl_from_bits(std::uint64_t bits) noexcept {
    double d = 0.0;
    std::memcpy(&d, &bits, sizeof(d));
    return d;
}

inline std::uint64_t dbl_to_bits(double d) noexcept {
    std::uint64_t bits = 0ULL;
    std::memcpy(&bits, &d, sizeof(bits));
    return bits;
}

inline double test_nan() noexcept      { return dbl_from_bits(0x7FF8000000000000ULL); }
inline double test_pos_inf() noexcept  { return dbl_from_bits(0x7FF0000000000000ULL); }
inline double test_neg_inf() noexcept  { return dbl_from_bits(0xFFF0000000000000ULL); }
inline double test_neg_zero() noexcept { return dbl_from_bits(0x8000000000000000ULL); }

inline bool test_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double test_abs(double x) noexcept { return x < 0.0 ? -x : x; }

void assert_hygienic(double v) {
    ISO_CHECK(test_isfinite(v));
    ISO_CHECK(v == 0.0 || test_abs(v) >= spg::SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != 0x8000000000000000ULL);
}

double test_sqrt(double x) noexcept {
    if (x <= 0.0 || !test_isfinite(x)) return 0.0;
    double scaled = x;
    double factor = 1.0;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
    double g = scaled >= 1.0 ? scaled : 1.0;
    for (int i = 0; i < 16; ++i) g = 0.5 * (g + scaled / g);
    return g * factor;
}

void test_sincos(double x, double& sin_out, double& cos_out) noexcept {
    spg::detail::d_sincos(x, sin_out, cos_out);
}

double dft_mag(const std::vector<double>& sig, double freq, double sr) noexcept {
    double re = 0.0;
    double im = 0.0;
    for (std::size_t n = 0u; n < sig.size(); ++n) {
        double ang = TEST_TWO_PI * freq * static_cast<double>(n) / sr;
        double sn = 0.0;
        double cs = 1.0;
        test_sincos(ang, sn, cs);
        re += sig[n] * cs;
        im -= sig[n] * sn;
    }
    return test_sqrt(re * re + im * im);
}

struct TestRng {
    std::uint64_t state;
    explicit TestRng(std::uint64_t seed) noexcept : state(seed) {}

    std::uint64_t next_u64() noexcept {
        state += 0x9e3779b97f4a7c15ULL;
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
        z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
        return z ^ (z >> 31);
    }

    std::uint64_t bounded(std::uint64_t n) noexcept {
        std::uint64_t threshold = (0ULL - n) % n;
        for (;;) {
            std::uint64_t x = next_u64();
            if (x >= threshold) return x % n;
        }
    }

    double unit() noexcept {
        return static_cast<double>(next_u64() >> 11) / 9007199254740992.0;
    }

    double bipolar() noexcept { return unit() * 2.0 - 1.0; }
};

template <typename Fn>
void expect_error(Fn&& fn, spg::Error expected_code) {
    bool caught = false;
    try {
        fn();
    } catch (const spg::SynthError& e) {
        caught = true;
        ISO_CHECK_EQ_INT(static_cast<int>(e.code()), static_cast<int>(expected_code));
    }
    ISO_CHECK(caught);
}

// ================================================================== //
// 1. Core Unit Tests (Parity with Rust lib.rs)                       //
// ================================================================== //

void test_karplus_strong_thiran_passivity_and_tuning() {
    double sr = 48000.0;
    spg::KarplusStrongConfig cfg{};
    cfg.frequency_hz = 440.0;
    cfg.damping_gain = 0.996;
    cfg.brightness = 0.5;
    cfg.pick_position = 0.25;
    cfg.fractional_mode = spg::FractionalDelayMode::ThiranAllpass;

    spg::KarplusStrongString ks(sr, cfg);
    ISO_CHECK(test_abs(ks.thiran_coeff()) < 1.0);
    ISO_CHECK(test_abs(ks.bridge_gain()) < 1.0);
    ks.pluck(1.0, 0xCAFEBABEULL);

    double prev_e = ks.total_energy_sq();
    ISO_CHECK(prev_e > 0.0);
    for (int step = 0; step < 32; ++step) {
        std::vector<double> out(1u, 0.0);
        ks.process_block(out);
        double next_e = ks.total_energy_sq();
        ISO_CHECK(next_e <= prev_e + 1.0e-12);
        prev_e = next_e;
    }
    std::vector<double> tail(4000u, 0.0);
    ks.process_block(tail);
    double final_e = ks.total_energy_sq();
    ISO_CHECK(final_e < prev_e);
}

void test_karplus_strong_pick_comb_notches_h2() {
    double sr = 48000.0;
    double f0 = 240.0;
    spg::KarplusStrongConfig cfg{};
    cfg.frequency_hz = f0;
    cfg.damping_gain = 0.999;
    cfg.brightness = 1.0;
    cfg.pick_position = 0.5;

    spg::KarplusStrongString ks(sr, cfg);
    ks.pluck(1.0, 42ULL);
    std::vector<double> buf(2000u, 0.0);
    ks.process_block(buf);

    double fund = dft_mag(buf, f0, sr);
    double h2 = dft_mag(buf, 2.0 * f0, sr);
    ISO_CHECK(fund > 1.0);
    ISO_CHECK(h2 < fund * 0.25);
}

void test_bidirectional_waveguide_passivity_and_meend() {
    double sr = 48000.0;
    spg::BidirectionalWaveguideConfig cfg{};
    cfg.frequency_hz = 220.0;
    cfg.bridge_damping_gain = 0.995;
    cfg.nut_reflection_gain = -1.0;
    cfg.fractional_mode = spg::FractionalDelayMode::ThiranAllpass;

    spg::BidirectionalWaveguide wg(sr, cfg);
    wg.pluck(1.0, 0x12345678ULL);
    double prev_e = wg.total_energy_sq();
    ISO_CHECK(prev_e > 0.0);
    for (int step = 0; step < 48; ++step) {
        std::vector<double> out(1u, 0.0);
        wg.process_block(out);
        double next_e = wg.total_energy_sq();
        ISO_CHECK(next_e <= prev_e + 1.0e-12);
        prev_e = next_e;
    }

    wg.set_pitch_bend_semitones(220.0, 7.0, 25.0);
    std::vector<double> glide_buf(1200u, 0.0);
    wg.process_block(glide_buf);
    ISO_CHECK_EQ_DBL(wg.frequency_hz(), 329.62755691286992, 1.0e-6);
    for (double s : glide_buf) {
        assert_hygienic(s);
    }
}

void test_modal_resonator_strict_decay() {
    double sr = 48000.0;
    std::vector<spg::ModalMode> modes = {
        {220.0, 0.8, 0.8},
        {587.0, 0.4, 0.5},
        {1240.0, 0.2, 0.3}
    };
    spg::ModalResonator modal(sr, modes);
    for (double r : modal.pole_radii()) {
        ISO_CHECK(r < 1.0);
        ISO_CHECK(r >= spg::SUBNORMAL_THRESHOLD);
    }
    modal.strike(1.0);
    double prev_e = modal.total_energy_sq();
    ISO_CHECK(prev_e > 0.0);
    std::vector<double> zero_in(1u, 0.0);
    std::vector<double> out(1u, 0.0);
    for (int step = 0; step < 200; ++step) {
        modal.process_block(zero_in, out);
        double next_e = modal.total_energy_sq();
        ISO_CHECK(next_e < prev_e);
        prev_e = next_e;
    }
}

void test_granular_windows_determinism_and_overlap() {
    double sr = 48000.0;
    std::vector<double> src(4800u, 0.0);
    for (std::size_t i = 0u; i < 4800u; ++i) {
        double sn = 0.0, cs = 1.0;
        test_sincos(TEST_TWO_PI * 330.0 * static_cast<double>(i) / sr, sn, cs);
        src[i] = sn;
    }

    spg::GrainWindow windows[3] = {
        spg::GrainWindow::Hann(),
        spg::GrainWindow::Tukey(0.5),
        spg::GrainWindow::Gaussian(0.25)
    };
    for (int w = 0; w < 3; ++w) {
        spg::GranularConfig cfg{};
        cfg.window = windows[w];
        cfg.interpolation = spg::GrainInterpolation::CubicHermite;
        cfg.density_hz = 200.0;
        cfg.grain_duration_ms = 40.0;
        cfg.position_spray = 0.15;
        cfg.pitch_spray_semitones = 3.0;
        cfg.pan_spray = 0.5;
        cfg.gain = 1.0;
        cfg.seed = 0xDEADBEEFULL;

        spg::GranularSynth g1(sr, src, cfg);
        spg::GranularSynth g2(sr, src, cfg);
        std::vector<double> l1(2048u, 0.0), r1(2048u, 0.0);
        std::vector<double> l2(2048u, 0.0), r2(2048u, 0.0);
        g1.render_block(l1, r1);
        g2.render_block(l2, r2);

        ISO_CHECK(l1 == l2);
        ISO_CHECK(r1 == r2);
        bool any_loud = false;
        for (std::size_t i = 0u; i < 2048u; ++i) {
            if (test_abs(l1[i]) > 0.05) any_loud = true;
            ISO_CHECK(test_abs(l1[i]) <= 1.05);
            ISO_CHECK(test_abs(r1[i]) <= 1.05);
        }
        ISO_CHECK(any_loud);
    }
}

// ================================================================== //
// 2. Hostile Inputs, Rule-of-5, Exact Vector Bounds & Zero-CVE       //
// ================================================================== //

void test_hostile_cwe20_non_finite_and_invalid_enums() {
    double non_finites[3] = { test_nan(), test_pos_inf(), test_neg_inf() };
    std::vector<double> valid_src = { 0.1, -0.2, 0.3, -0.4 };

    for (double bad : non_finites) {
        expect_error([&]() { (void)spg::flush_denormal(bad); }, spg::Error::NonFiniteOutput);
        expect_error([&]() { (void)spg::ms_to_samples_checked("dur", bad, 48000.0, 1024u); },
                     spg::Error::NonFiniteInput);
        expect_error([&]() { spg::KarplusStrongString ks(bad); }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::KarplusStrongConfig c{}; c.frequency_hz = bad;
            spg::KarplusStrongString ks(48000.0, c);
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::KarplusStrongConfig c{}; c.damping_gain = bad;
            spg::KarplusStrongString ks(48000.0, c);
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::BidirectionalWaveguideConfig c{}; c.bridge_damping_gain = bad;
            spg::BidirectionalWaveguide wg(48000.0, c);
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::ModalResonator mr(48000.0, {spg::ModalMode{bad, 1.0, 1.0}});
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::ModalResonator mr(48000.0, {spg::ModalMode{440.0, bad, 1.0}});
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::GranularSynth gs(48000.0, std::vector<double>{bad, 0.0});
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::GranularConfig c{}; c.window = spg::GrainWindow::Tukey(bad);
            spg::GranularSynth gs(48000.0, valid_src, c);
        }, spg::Error::NonFiniteInput);
        expect_error([&]() {
            spg::GranularConfig c{}; c.window = spg::GrainWindow::Gaussian(bad);
            spg::GranularSynth gs(48000.0, valid_src, c);
        }, spg::Error::NonFiniteInput);
    }

    // Invalid enum domain checks
    expect_error([&]() {
        spg::KarplusStrongConfig c{};
        c.fractional_mode = static_cast<spg::FractionalDelayMode>(99);
        spg::KarplusStrongString ks(48000.0, c);
    }, spg::Error::OutOfRange);
    expect_error([&]() {
        spg::GranularConfig c{};
        c.window.type = static_cast<spg::GrainWindowType>(7);
        spg::GranularSynth gs(48000.0, valid_src, c);
    }, spg::Error::OutOfRange);
    expect_error([&]() {
        spg::GranularConfig c{};
        c.interpolation = static_cast<spg::GrainInterpolation>(42);
        spg::GranularSynth gs(48000.0, valid_src, c);
    }, spg::Error::OutOfRange);

    // Subnormals < 1e-30 rejected in positive validators; bounds checked before FTZ
    expect_error([]() { (void)spg::validate_sample_rate(1.0e-31); }, spg::Error::OutOfRange);
    expect_error([]() { (void)spg::validate_positive_bounded("x", 1.0e-31, 0.0, 10.0); },
                 spg::Error::OutOfRange);
    expect_error([]() { (void)spg::validate_nyquist_freq("f", 1.0e-31, 48000.0, 0.0); },
                 spg::Error::OutOfRange);
    expect_error([]() { (void)spg::validate_bridge_gain("g", 1.0); }, spg::Error::OutOfRange);
    double bg = spg::validate_bridge_gain("g", 1.0e-31);
    ISO_CHECK(bg == 0.0);
    ISO_CHECK(dbl_to_bits(bg) == 0ULL);
}

void test_hostile_cwe369_and_cwe400_limits() {
    expect_error([]() { spg::KarplusStrongString ks(0.0); }, spg::Error::ZeroDivision);
    expect_error([]() {
        spg::KarplusStrongConfig c{}; c.frequency_hz = 0.0;
        spg::KarplusStrongString ks(48000.0, c);
    }, spg::Error::ZeroDivision);
    expect_error([]() {
        spg::BidirectionalWaveguideConfig c{}; c.bridge_cutoff_hz = 0.0;
        spg::BidirectionalWaveguide wg(48000.0, c);
    }, spg::Error::ZeroDivision);
    expect_error([]() { spg::ModalResonator mr(48000.0, {}); }, spg::Error::ZeroDimension);
    expect_error([]() {
        spg::ModalResonator mr(48000.0, {spg::ModalMode{0.0, 1.0, 1.0}});
    }, spg::Error::ZeroDivision);
    expect_error([]() {
        spg::ModalResonator mr(48000.0, {spg::ModalMode{440.0, 0.0, 1.0}});
    }, spg::Error::ZeroDivision);
    expect_error([]() {
        spg::GranularSynth gs(48000.0, std::vector<double>{});
    }, spg::Error::ZeroDimension);
    expect_error([]() {
        spg::GranularConfig c{}; c.max_grains = 0u;
        spg::GranularSynth gs(48000.0, std::vector<double>{0.5}, c);
    }, spg::Error::ZeroDimension);
    expect_error([]() {
        spg::GranularConfig c{}; c.grain_duration_ms = 0.0;
        spg::GranularSynth gs(48000.0, std::vector<double>{0.5}, c);
    }, spg::Error::ZeroDivision);
    expect_error([]() {
        spg::GranularConfig c{}; c.pitch_ratio = 0.0;
        spg::GranularSynth gs(48000.0, std::vector<double>{0.5}, c);
    }, spg::Error::ZeroDivision);
    expect_error([]() {
        spg::GranularConfig c{}; c.window = spg::GrainWindow::Gaussian(0.0);
        spg::GranularSynth gs(48000.0, std::vector<double>{0.5}, c);
    }, spg::Error::ZeroDivision);

    // Limits
    expect_error([]() { spg::KarplusStrongString ks(spg::MAX_SAMPLE_RATE_HZ + 1.0); },
                 spg::Error::OutOfRange);
    expect_error([]() {
        spg::KarplusStrongConfig c{}; c.frequency_hz = 48000.0 * spg::NYQUIST_GUARD_RATIO;
        spg::KarplusStrongString ks(48000.0, c);
    }, spg::Error::OutOfRange);

    for (double u : {1.0, -1.0, spg::MAX_BRIDGE_GAIN + 1.0e-5, -spg::MAX_BRIDGE_GAIN - 1.0e-5}) {
        expect_error([&]() {
            spg::KarplusStrongConfig c{}; c.damping_gain = u;
            spg::KarplusStrongString ks(48000.0, c);
        }, spg::Error::OutOfRange);
        expect_error([&]() {
            spg::BidirectionalWaveguideConfig c{}; c.bridge_damping_gain = u;
            spg::BidirectionalWaveguide wg(48000.0, c);
        }, spg::Error::OutOfRange);
    }

    expect_error([]() {
        std::vector<spg::ModalMode> m(spg::MAX_MODES + 1u);
        spg::ModalResonator mr(48000.0, m);
    }, spg::Error::LimitExceeded);
    expect_error([]() {
        spg::GranularConfig c{}; c.max_grains = spg::MAX_GRAINS + 1u;
        spg::GranularSynth gs(48000.0, std::vector<double>{0.1}, c);
    }, spg::Error::LimitExceeded);
    expect_error([]() {
        double src1 = 0.1;
        spg::GranularSynth gs(48000.0, &src1, spg::MAX_SOURCE_SAMPLES + 1u);
    }, spg::Error::LimitExceeded);
}

void test_hostile_exact_vector_bounds_null_overlap_and_rule_of_5() {
    // Exact-size 1-element std::vector boundary tests (ASan OOB verification)
    std::vector<double> v_src(1u, 0.25);
    std::vector<double> v_in(1u, 0.5);
    std::vector<double> v_out(1u, 0.0);
    std::vector<double> v_l(1u, 0.0);
    std::vector<double> v_r(1u, 0.0);
    std::vector<double> v_curve(1u, 220.0);
    std::vector<spg::ModalMode> v_modes(1u);

    spg::KarplusStrongString ks(48000.0);
    ks.process_block(&v_in, v_out);
    assert_hygienic(v_out[0]);
    ks.process_block_with_freq(v_curve, &v_in, v_out);
    assert_hygienic(v_out[0]);

    // Rule-of-5 copy/move/equality
    spg::KarplusStrongString ks_copy(ks);
    ISO_CHECK(ks == ks_copy);
    spg::KarplusStrongString ks_moved(std::move(ks_copy));
    ISO_CHECK(ks == ks_moved);

    spg::BidirectionalWaveguide wg(48000.0);
    wg.process_block(&v_in, v_out);
    assert_hygienic(v_out[0]);
    spg::BidirectionalWaveguide wg_copy(wg);
    ISO_CHECK(wg == wg_copy);
    spg::BidirectionalWaveguide wg_moved(std::move(wg_copy));
    ISO_CHECK(wg == wg_moved);

    spg::ModalResonator mr(48000.0, v_modes);
    mr.process_block(v_in, v_out);
    assert_hygienic(v_out[0]);
    spg::ModalResonator mr_copy(mr);
    ISO_CHECK(mr == mr_copy);
    spg::ModalResonator mr_moved(std::move(mr_copy));
    ISO_CHECK(mr == mr_moved);

    spg::GranularSynth gs(48000.0, v_src);
    gs.render_block(v_l, v_r);
    assert_hygienic(v_l[0]);
    assert_hygienic(v_r[0]);
    spg::GranularSynth gs_copy(gs);
    ISO_CHECK(gs == gs_copy);
    spg::GranularSynth gs_moved(std::move(gs_copy));
    ISO_CHECK(gs == gs_moved);

    // Null & overlap checks
    expect_error([&]() { ks.process_block(nullptr, nullptr, 1u); }, spg::Error::NullPointer);
    std::vector<double> ov = { 0.1, 0.2, 0.3, 0.4 };
    expect_error([&]() { ks.process_block(&ov, ov); }, spg::Error::ShapeMismatch);
    expect_error([&]() { ks.process_block(ov.data(), ov.data() + 1, 2u); }, spg::Error::ShapeMismatch);
    expect_error([&]() { wg.process_block(&ov, ov); }, spg::Error::ShapeMismatch);
    expect_error([&]() { mr.process_block(ov, ov); }, spg::Error::ShapeMismatch);
    expect_error([&]() { gs.render_block(ov, ov); }, spg::Error::ShapeMismatch);
    expect_error([&]() { gs.render_block(ov.data(), ov.data() + 1, 2u); }, spg::Error::ShapeMismatch);
}

void test_hostile_cwe190_681_and_transactional_atomicity() {
    // Low sample rate modal: no subnormal stored pole radii
    spg::ModalResonator modal_min_sr(
        spg::MIN_SAMPLE_RATE_HZ,
        {
            spg::ModalMode{0.2, 0.001, 1.0},
            spg::ModalMode{0.25, 0.0097, 1.0e-31}
        });
    for (double r : modal_min_sr.pole_radii()) {
        ISO_CHECK(r < 1.0);
        ISO_CHECK(r == 0.0 || r >= spg::SUBNORMAL_THRESHOLD);
    }

    // Extreme finite inputs into GranularSynth
    std::vector<double> ext_src = { DBL_MAX, -DBL_MAX, DBL_MAX, -DBL_MAX };
    for (auto interp : { spg::GrainInterpolation::CubicHermite, spg::GrainInterpolation::Linear }) {
        spg::GranularConfig cfg{};
        cfg.interpolation = interp;
        cfg.gain = 0.5;
        cfg.density_hz = 500.0;
        cfg.grain_duration_ms = 10.0;
        spg::GranularSynth gs(48000.0, ext_src, cfg);
        std::vector<double> l(128u, 0.0), r(128u, 0.0);
        gs.render_block(l, r);
        for (std::size_t i = 0u; i < 128u; ++i) {
            assert_hygienic(l[i]);
            assert_hygienic(r[i]);
        }
    }

    // narrow_f32 checks
    expect_error([]() { (void)spg::narrow_f32(static_cast<double>(FLT_MAX) * 2.0); },
                 spg::Error::OutOfRange);
    float f32 = spg::narrow_f32(test_neg_zero());
    std::uint32_t fbits = 0u;
    std::memcpy(&fbits, &f32, sizeof(fbits));
    ISO_CHECK(fbits == 0u);
    ISO_CHECK(spg::narrow_f32(1.0e-40) == 0.0f);

    // Transactional atomicity across all 4 processors
    std::vector<double> sentinel = { 42.25, -17.5, 99.125, -3.5 };
    std::vector<double> out = sentinel;

    spg::KarplusStrongConfig ksc{};
    ksc.fractional_mode = spg::FractionalDelayMode::LagrangeCubic;
    spg::KarplusStrongString ks(48000.0, ksc);
    ks.pluck(0.5, 77ULL);
    spg::KarplusStrongString ks_snap = ks;
    std::vector<double> bad_exc = { 0.1, 0.2, test_nan(), 0.4 };
    expect_error([&]() { ks.process_block(&bad_exc, out); }, spg::Error::NonFiniteInput);
    ISO_CHECK(out == sentinel);
    ISO_CHECK(ks == ks_snap);

    std::vector<double> bad_curve = { 440.0, 440.0, 24000.0, 440.0 };
    expect_error([&]() { ks.process_block_with_freq(bad_curve, nullptr, out); },
                 spg::Error::OutOfRange);
    ISO_CHECK(out == sentinel);
    ISO_CHECK(ks == ks_snap);

    spg::ModalResonator mr(48000.0, {spg::ModalMode{440.0, 1.0, 2.0}});
    mr.strike(0.5);
    spg::ModalResonator mr_snap = mr;
    std::vector<double> bad_in = { 0.25, DBL_MAX, 0.0, 0.0 };
    expect_error([&]() { mr.process_block(bad_in, out); }, spg::Error::NonFiniteOutput);
    ISO_CHECK(out == sentinel);
    ISO_CHECK(mr == mr_snap);

    spg::GranularConfig gcfg{};
    gcfg.grain_duration_ms = 0.2;
    gcfg.gain = 2.0;
    gcfg.pan = 0.0;
    gcfg.pan_spray = 0.0;
    gcfg.density_hz = 1000.0;
    spg::GranularSynth gs(48000.0, std::vector<double>(4u, DBL_MAX), gcfg);
    spg::GranularSynth gs_snap = gs;
    std::vector<double> s8 = { 42.25, -17.5, 99.125, -3.5, 11.0, -22.0, 33.0, -44.0 };
    std::vector<double> lb = s8, rb = s8;
    expect_error([&]() { gs.render_block(lb, rb); }, spg::Error::NonFiniteOutput);
    ISO_CHECK(lb == s8);
    ISO_CHECK(rb == s8);
    ISO_CHECK(gs == gs_snap);
}

void test_regression_lagrange_20k_pick_comb_and_11_grain_overlap() {
    double sr = 48000.0;
    std::vector<double> exc_20k(512u, 0.0);
    exc_20k[0] = 1.0;
    exc_20k[1] = -0.5;

    spg::BidirectionalWaveguideConfig cfg{};
    cfg.frequency_hz = 20000.0;
    cfg.bridge_damping_gain = 0.995;
    cfg.brightness = 1.0;
    cfg.fractional_mode = spg::FractionalDelayMode::LagrangeCubic;
    spg::BidirectionalWaveguide wg_20k(sr, cfg);
    std::vector<double> out_20k(512u, 0.0);
    wg_20k.process_block(&exc_20k, out_20k);

    std::vector<double> head(out_20k.begin(), out_20k.begin() + 24);
    double e20k = dft_mag(head, 20000.0, sr);
    double edc = dft_mag(head, 0.0, sr);
    ISO_CHECK(e20k > edc * 2.0 && e20k > 0.5);

    // 11-grain unity overlap
    spg::GranularConfig gc{};
    gc.window = spg::GrainWindow::Tukey(0.0);
    gc.density_hz = 0.0;
    gc.gain = 1.0;
    gc.pan = -1.0;
    gc.max_grains = 16u;
    spg::GranularSynth gs(sr, std::vector<double>(4u, DBL_MAX), gc);
    for (int i = 0; i < 11; ++i) {
        gs.trigger_grain(0.5, 1.0, -1.0, 1.0);
    }
    std::vector<double> l16(16u, 0.0), r16(16u, 0.0);
    gs.render_block(l16, r16);
    for (std::size_t i = 0u; i < 16u; ++i) {
        assert_hygienic(l16[i]);
        assert_hygienic(r16[i]);
        ISO_CHECK(l16[i] == DBL_MAX);
    }
}

void test_regression_round1_window_flush_and_render_stereo() {
    double non_finites[3] = { test_nan(), test_pos_inf(), test_neg_inf() };

    // detail::flush_coeff non-finite & subnormal guards
    for (double bad : non_finites) {
        ISO_CHECK(dbl_to_bits(spg::detail::flush_coeff(bad)) == 0ULL);
    }
    ISO_CHECK(dbl_to_bits(spg::detail::flush_coeff(test_neg_zero())) == 0ULL);
    ISO_CHECK(dbl_to_bits(spg::detail::flush_coeff(1.0e-35)) == 0ULL);

    // GrainWindow::eval with invalid parameters and non-finite u_raw
    ISO_CHECK(dbl_to_bits(spg::GrainWindow::Gaussian(0.0).eval(0.5)) == 0ULL);
    ISO_CHECK(dbl_to_bits(spg::GrainWindow::Gaussian(spg::MIN_GAUSSIAN_SIGMA * 0.5).eval(0.5)) == 0ULL);
    ISO_CHECK(dbl_to_bits(spg::GrainWindow::Gaussian(spg::MAX_GAUSSIAN_SIGMA + 0.5).eval(0.5)) == 0ULL);
    ISO_CHECK(dbl_to_bits(spg::GrainWindow::Tukey(-0.1).eval(0.5)) == 0ULL);
    ISO_CHECK(dbl_to_bits(spg::GrainWindow::Tukey(1.5).eval(0.5)) == 0ULL);
    spg::GrainWindow invalid_w{static_cast<spg::GrainWindowType>(99), 0.25};
    ISO_CHECK(dbl_to_bits(invalid_w.eval(0.5)) == 0ULL);

    for (double bad : non_finites) {
        ISO_CHECK(dbl_to_bits(spg::GrainWindow::Hann().eval(bad)) == 0ULL);
        ISO_CHECK(dbl_to_bits(spg::GrainWindow::Tukey(0.5).eval(bad)) == 0ULL);
        ISO_CHECK(dbl_to_bits(spg::GrainWindow::Tukey(bad).eval(0.5)) == 0ULL);
        ISO_CHECK(dbl_to_bits(spg::GrainWindow::Gaussian(0.25).eval(bad)) == 0ULL);
        ISO_CHECK(dbl_to_bits(spg::GrainWindow::Gaussian(bad).eval(0.5)) == 0ULL);
    }

    // GranularSynth::render_stereo validation order before dereference/dispatch
    std::vector<double> src = { 0.1, -0.2, 0.3, -0.4 };
    spg::GranularSynth gs(48000.0, src);
    double* stereo_nulls[2] = { nullptr, nullptr };
    double buf_l[4] = { 1.0, 2.0, 3.0, 4.0 };
    double buf_r[4] = { 5.0, 6.0, 7.0, 8.0 };
    double* stereo_one_null_l[2] = { nullptr, buf_r };
    double* stereo_one_null_r[2] = { buf_l, nullptr };
    double* stereo_overlap[2] = { buf_l, buf_l + 1 };
    double* stereo_valid[2] = { buf_l, buf_r };

    expect_error([&]() { gs.render_stereo(stereo_nulls, 2u, spg::MAX_BLOCK_FRAMES + 1u); },
                 spg::Error::LimitExceeded);
    expect_error([&]() { gs.render_stereo(stereo_nulls, 1u, 0u); },
                 spg::Error::ShapeMismatch);
    expect_error([&]() { gs.render_stereo(stereo_nulls, 2u, 0u); },
                 spg::Error::NullPointer);
    expect_error([&]() { gs.render_stereo(stereo_one_null_l, 2u, 0u); },
                 spg::Error::NullPointer);
    expect_error([&]() { gs.render_stereo(stereo_one_null_r, 2u, 0u); },
                 spg::Error::NullPointer);
    expect_error([&]() { gs.render_stereo(stereo_overlap, 2u, 2u); },
                 spg::Error::ShapeMismatch);

    gs.render_stereo(stereo_valid, 2u, 0u);
    ISO_CHECK(buf_l[0] == 1.0 && buf_r[0] == 5.0);
}

// ================================================================== //
// 3. Property-Based Tests (SplitMix64)                               //
// ================================================================== //

void test_pbt_all_processors() {
    // 1. KarplusStrongString Thiran passivity
    {
        TestRng rng(0x5E03000100020003ULL);
        for (int t = 0; t < 40; ++t) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            spg::KarplusStrongConfig cfg{};
            cfg.frequency_hz = 50.0 + rng.unit() * (0.20 * sr);
            double d = rng.bipolar() * 0.998;
            cfg.damping_gain = d < -0.998 ? -0.998 : (d > 0.998 ? 0.998 : d);
            cfg.brightness = rng.unit();
            cfg.pick_position = rng.unit();
            cfg.fractional_mode = spg::FractionalDelayMode::ThiranAllpass;

            spg::KarplusStrongString ks(sr, cfg);
            ks.pluck(0.8, rng.next_u64());
            double prev_e = ks.total_energy_sq();
            assert_hygienic(prev_e);
            for (int step = 0; step < 24; ++step) {
                std::vector<double> out(1u, 0.0);
                ks.process_block(out);
                assert_hygienic(out[0]);
                double next_e = ks.total_energy_sq();
                assert_hygienic(next_e);
                ISO_CHECK(next_e <= prev_e + 1.0e-12);
                prev_e = next_e;
            }
        }
    }

    // 2. BidirectionalWaveguide passivity & meend
    {
        TestRng rng(0x5E03111122223333ULL);
        for (int t = 0; t < 32; ++t) {
            double sr = 16000.0 + rng.unit() * 80000.0;
            double f0 = 80.0 + rng.unit() * 800.0;
            double f1 = 80.0 + rng.unit() * 800.0;
            spg::BidirectionalWaveguideConfig cfg{};
            cfg.frequency_hz = f0;
            cfg.bridge_damping_gain = 0.9 + rng.unit() * 0.095;
            cfg.nut_reflection_gain = -(0.8 + rng.unit() * 0.2);
            cfg.brightness = rng.unit();
            cfg.pick_position = rng.unit();
            cfg.pickup_position = rng.unit();
            cfg.fractional_mode = spg::FractionalDelayMode::ThiranAllpass;

            spg::BidirectionalWaveguide wg(sr, cfg);
            wg.pluck(0.9, rng.next_u64());
            double prev_e = wg.total_energy_sq();
            for (int step = 0; step < 16; ++step) {
                std::vector<double> out(1u, 0.0);
                wg.process_block(out);
                assert_hygienic(out[0]);
                double next_e = wg.total_energy_sq();
                ISO_CHECK(next_e <= prev_e + 1.0e-12);
                prev_e = next_e;
            }

            spg::BidirectionalWaveguideConfig lcfg{};
            lcfg.frequency_hz = f0;
            lcfg.fractional_mode = spg::FractionalDelayMode::LagrangeCubic;
            spg::BidirectionalWaveguide wg_lag(sr, lcfg);
            wg_lag.pluck(0.75, rng.next_u64());
            std::size_t frames = 64u + static_cast<std::size_t>(rng.bounded(128ULL));
            std::vector<double> curve(frames, 0.0), out(frames, 0.0);
            for (std::size_t i = 0u; i < frames; ++i) {
                curve[i] = f0 + (f1 - f0) * (static_cast<double>(i) / static_cast<double>(frames));
            }
            wg_lag.process_block_with_freq(curve, nullptr, out);
            for (double s : out) assert_hygienic(s);
        }
    }

    // 3. ModalResonator decay & poles
    {
        TestRng rng(0x5E03444455556666ULL);
        for (int t = 0; t < 32; ++t) {
            double sr = 1.0 + rng.unit() * 191999.0;
            std::size_t count = 1u + static_cast<std::size_t>(rng.bounded(spg::MAX_MODES));
            double min_hz = (1.0e-6 * sr > 1.0e-4) ? (1.0e-6 * sr) : 1.0e-4;
            double max_hz = 0.49 * sr;
            std::vector<spg::ModalMode> modes;
            modes.reserve(count);
            for (std::size_t i = 0u; i < count; ++i) {
                modes.push_back(spg::ModalMode{
                    min_hz + rng.unit() * (max_hz - min_hz),
                    0.005 + rng.unit() * 5.0,
                    rng.bipolar() * 2.0
                });
            }
            spg::ModalResonator modal(sr, modes);
            for (double r : modal.pole_radii()) {
                ISO_CHECK(r < 1.0);
                ISO_CHECK(r == 0.0 || r >= spg::SUBNORMAL_THRESHOLD);
            }
            std::size_t frames = 16u + static_cast<std::size_t>(rng.bounded(64ULL));
            std::vector<double> in(frames, 0.0), out(frames, 0.0);
            for (double& x : in) x = rng.bipolar();
            modal.process_block(in, out);
            for (double s : out) assert_hygienic(s);

            double prev_e = modal.total_energy_sq();
            assert_hygienic(prev_e);
            std::vector<double> z(1u, 0.0), zout(1u, 0.0);
            for (int step = 0; step < 12; ++step) {
                modal.process_block(z, zout);
                assert_hygienic(zout[0]);
                double next_e = modal.total_energy_sq();
                assert_hygienic(next_e);
                ISO_CHECK(next_e <= prev_e + 1.0e-12);
                prev_e = next_e;
            }
        }
    }

    // 4. GranularSynth determinism & hygiene
    {
        TestRng rng(0x5E03777788889999ULL);
        for (int t = 0; t < 24; ++t) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            std::size_t src_len = 32u + static_cast<std::size_t>(rng.bounded(1024ULL));
            std::vector<double> src(src_len, 0.0);
            for (double& x : src) x = rng.bipolar();

            spg::GranularConfig cfg{};
            std::uint64_t wsel = rng.bounded(3ULL);
            if (wsel == 0ULL) cfg.window = spg::GrainWindow::Hann();
            else if (wsel == 1ULL) cfg.window = spg::GrainWindow::Tukey(rng.unit());
            else cfg.window = spg::GrainWindow::Gaussian(0.05 + rng.unit() * 0.95);
            cfg.interpolation = (rng.bounded(2ULL) == 0ULL)
                ? spg::GrainInterpolation::Linear
                : spg::GrainInterpolation::CubicHermite;
            cfg.position = rng.unit();
            cfg.grain_duration_ms = 1.0 + rng.unit() * 80.0;
            cfg.density_hz = rng.unit() * 800.0;
            cfg.pitch_ratio = 0.25 + rng.unit() * 3.75;
            cfg.position_spray = rng.unit();
            cfg.pitch_spray_semitones = rng.unit() * 12.0;
            cfg.pan = rng.bipolar();
            cfg.pan_spray = rng.unit();
            cfg.gain = rng.unit() * 2.0;
            cfg.max_grains = 1u + static_cast<std::size_t>(rng.bounded(spg::MAX_GRAINS));
            cfg.seed = rng.next_u64();

            spg::GranularSynth g1(sr, src, cfg);
            spg::GranularSynth g2(sr, src, cfg);
            std::size_t frames = 32u + static_cast<std::size_t>(rng.bounded(256ULL));
            std::vector<double> l1(frames, 0.0), r1(frames, 0.0);
            std::vector<double> l2(frames, 0.0), r2(frames, 0.0);
            g1.render_block(l1, r1);
            g2.render_block(l2, r2);
            ISO_CHECK(l1 == l2);
            ISO_CHECK(r1 == r2);
            ISO_CHECK(g1.active_grain_count() <= cfg.max_grains);
            ISO_CHECK(g1.active_grain_count() <= spg::MAX_GRAINS);
            for (std::size_t i = 0u; i < frames; ++i) {
                assert_hygienic(l1[i]);
                assert_hygienic(r1[i]);
            }
        }
    }
}

} // namespace

int main() {
    printf("synth-physical-granular (C++17) tests\n");

    test_karplus_strong_thiran_passivity_and_tuning();
    test_karplus_strong_pick_comb_notches_h2();
    test_bidirectional_waveguide_passivity_and_meend();
    test_modal_resonator_strict_decay();
    test_granular_windows_determinism_and_overlap();

    test_hostile_cwe20_non_finite_and_invalid_enums();
    test_hostile_cwe369_and_cwe400_limits();
    test_hostile_exact_vector_bounds_null_overlap_and_rule_of_5();
    test_hostile_cwe190_681_and_transactional_atomicity();
    test_regression_lagrange_20k_pick_comb_and_11_grain_overlap();
    test_regression_round1_window_flush_and_render_stereo();

    test_pbt_all_processors();

    return ISO_TEST_RESULT();
}

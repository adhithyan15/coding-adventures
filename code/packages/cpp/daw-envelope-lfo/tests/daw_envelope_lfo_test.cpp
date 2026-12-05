// daw_envelope_lfo_test.cpp — Unit, Family-1 Zero-CVE hostile, exact-length boundary,
// and SplitMix64 PBT tests for cpp/daw-envelope-lfo (pure ISO C++17).
#include "daw_envelope_lfo.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <type_traits>
#include <vector>

namespace el = ca::daw_envelope_lfo;

static_assert(std::is_nothrow_move_constructible_v<el::DahdsrEnvelope>);
static_assert(std::is_nothrow_move_assignable_v<el::DahdsrEnvelope>);
static_assert(std::is_nothrow_move_constructible_v<el::MsegEnvelope>);
static_assert(std::is_nothrow_move_assignable_v<el::MsegEnvelope>);
static_assert(std::is_nothrow_move_constructible_v<el::LfoEngine>);
static_assert(std::is_nothrow_move_constructible_v<el::OnePoleSmoother>);
static_assert(std::is_nothrow_move_constructible_v<el::LinearRampSmoother>);
static_assert(std::is_nothrow_move_constructible_v<el::ModulationMatrix>);
static_assert(std::is_nothrow_move_assignable_v<el::ModulationMatrix>);

namespace {

double d_abs_t(double x) { return x < 0.0 ? -x : x; }

std::uint64_t dbl_to_bits(double x) {
    std::uint64_t u = 0u;
    std::memcpy(&u, &x, sizeof(u));
    return u;
}

double bits_to_dbl(std::uint64_t u) {
    double d = 0.0;
    std::memcpy(&d, &u, sizeof(d));
    return d;
}

template <typename F>
bool throws_code(el::Error expected, F&& fn) {
    try {
        fn();
    } catch (const el::EnvelopeLfoError& e) {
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
        state += UINT64_C(0x9e3779b97f4a7c15);
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
        return z ^ (z >> 31);
    }
    std::uint64_t bounded(std::uint64_t n) {
        std::uint64_t threshold = (0u - n) % n;
        for (;;) {
            std::uint64_t x = next_u64();
            if (x >= threshold) return x % n;
        }
    }
    double unit() { return static_cast<double>(next_u64() >> 11) / 9007199254740992.0; }
    double bipolar() { return unit() * 2.0 - 1.0; }
};

void assert_hygienic(double v, double lo, double hi) {
    bool is_fin = (v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX);
    ISO_CHECK(is_fin);
    ISO_CHECK(v >= lo && v <= hi);
    ISO_CHECK(v == 0.0 || d_abs_t(v) >= el::SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(bits_to_dbl(UINT64_C(0x8000000000000000))));
}

void test_dahdsr_and_mseg() {
    el::DahdsrConfig cfg{};
    cfg.delay_seconds = 0.2;
    cfg.attack_seconds = 0.4;
    cfg.hold_seconds = 0.2;
    cfg.decay_seconds = 0.4;
    cfg.sustain_level = 0.5;
    cfg.release_seconds = 0.4;
    cfg.attack_curve = el::CurveShape::Linear;
    cfg.decay_curve = el::CurveShape::Linear;
    cfg.release_curve = el::CurveShape::Linear;
    cfg.trigger_mode = el::TriggerMode::Retrigger;

    el::DahdsrEnvelope env(10.0, cfg);
    ISO_CHECK(env.stage() == el::DahdsrStage::Idle);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.0, 1e-12);

    env.note_on();
    ISO_CHECK(env.stage() == el::DahdsrStage::Delay);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.0, 1e-12);
    ISO_CHECK(env.stage() == el::DahdsrStage::Attack);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.25, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.50, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.75, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 1.00, 1e-12);
    ISO_CHECK(env.stage() == el::DahdsrStage::Hold);
    ISO_CHECK_EQ_DBL(env.next_sample(), 1.0, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 1.0, 1e-12);
    ISO_CHECK(env.stage() == el::DahdsrStage::Decay);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.875, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.750, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.625, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.500, 1e-12);
    ISO_CHECK(env.stage() == el::DahdsrStage::Sustain);
    env.note_off();
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.375, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.250, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.125, 1e-12);
    ISO_CHECK_EQ_DBL(env.next_sample(), 0.0, 1e-12);
    ISO_CHECK(env.stage() == el::DahdsrStage::Idle);

    // MSEG sustain + loop
    el::MsegConfig mcfg{};
    mcfg.points = {
        {0.0, 0.0, el::CurveShape::Linear},
        {0.2, 1.0, el::CurveShape::Linear},
        {0.4, 0.5, el::CurveShape::Linear},
        {0.6, 0.0, el::CurveShape::Linear}
    };
    mcfg.sustain_index = 2u;
    mcfg.loop_range = std::make_pair(std::size_t{1}, std::size_t{2});
    el::MsegEnvelope mseg(10.0, mcfg);
    mseg.note_on();
    ISO_CHECK(mseg.is_active());
    ISO_CHECK_EQ_DBL(mseg.next_sample(), 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(mseg.next_sample(), 1.0, 1e-12);
    ISO_CHECK_EQ_DBL(mseg.next_sample(), 0.75, 1e-12);
    ISO_CHECK_EQ_DBL(mseg.next_sample(), 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(mseg.next_sample(), 0.75, 1e-12);
    ISO_CHECK_EQ_DBL(mseg.next_sample(), 0.5, 1e-12);
    mseg.note_off();
    std::vector<double> blk(6u, 0.0);
    mseg.process_block(blk);
    ISO_CHECK(!mseg.is_active());
    ISO_CHECK_EQ_DBL(mseg.level(), 0.0, 1e-12);
}

void test_lfo_smoothers_and_matrix() {
    el::LfoConfig lcfg{};
    lcfg.waveform = el::LfoWaveform::SampleAndHold;
    lcfg.rate = el::LfoRate::tempo_sync(120.0, el::TempoDivision::Quarter);
    lcfg.phase_offset = 0.25;
    lcfg.polarity = el::LfoPolarity::Unipolar;
    lcfg.seed = 42u;
    el::LfoEngine lfo(100.0, lcfg);
    ISO_CHECK_EQ_DBL(lfo.frequency_hz(), 2.0, 1e-12);
    std::vector<double> run1(64u, 0.0), run2(64u, 0.0);
    lfo.process_block(run1);
    lfo.reset_phase();
    lfo.process_block(run2);
    for (std::size_t i = 0u; i < 64u; ++i) {
        ISO_CHECK(run1[i] >= 0.0 && run1[i] <= 1.0);
        ISO_CHECK_EQ_DBL(run1[i], run2[i], 0.0);
    }

    el::OnePoleSmoother op(1000.0, 0.01, 0.0);
    op.set_target(1.0);
    for (int i = 0; i < 200; ++i) {
        assert_hygienic(op.next_sample(), 0.0, 1.0);
    }
    ISO_CHECK(op.current() > 0.99);

    el::LinearRampSmoother lr(10.0, 0.5, 0.0);
    lr.set_target(1.0);
    std::vector<double> rbuf(5u, 0.0);
    lr.process_block(rbuf);
    ISO_CHECK_EQ_DBL(rbuf[0], 0.2, 1e-12);
    ISO_CHECK_EQ_DBL(rbuf[4], 1.0, 1e-12);
    ISO_CHECK(lr.is_settled());

    el::ModulationMatrix mat(4u);
    mat.add_route(el::ModRoute{0u, 1u, 2.0, true});
    mat.add_route(el::ModRoute{1u, 3u, 0.5, false});
    mat.add_route(el::ModRoute{2u, 3u, -0.5, true});
    std::vector<double> base = {0.6, 0.2, -0.4, 0.1};
    std::vector<double> out(4u, 0.0);
    mat.evaluate(base, out);
    ISO_CHECK_EQ_DBL(out[0], 0.6, 1e-12);
    ISO_CHECK_EQ_DBL(out[1], 0.8, 1e-12);
    ISO_CHECK_EQ_DBL(out[2], -0.4, 1e-12);
    ISO_CHECK_EQ_DBL(out[3], 0.7, 1e-12);
}

void test_hostile_and_exact_boundary() {
    double non_finites[3] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    };

    for (double bad : non_finites) {
        ISO_CHECK(throws_code(el::Error::NonFiniteOutput, [&]() { (void)el::flush_denormal(bad); }));
        ISO_CHECK(throws_code(el::Error::NonFiniteInput, [&]() { el::DahdsrEnvelope(bad, el::DahdsrConfig{}); }));
        ISO_CHECK(throws_code(el::Error::NonFiniteInput, [&]() { el::OnePoleSmoother(48000.0, 0.01, bad); }));
        ISO_CHECK(throws_code(el::Error::NonFiniteInput, [&]() { el::LinearRampSmoother(48000.0, bad, 0.0); }));
    }

    ISO_CHECK(throws_code(el::Error::ZeroDivision, [&]() { el::DahdsrEnvelope(0.0, el::DahdsrConfig{}); }));
    ISO_CHECK(throws_code(el::Error::OutOfRange, [&]() { el::OnePoleSmoother(1.0e-310, 0.1, 0.0); }));

    el::DahdsrEnvelope env(48000.0, el::DahdsrConfig{});
    ISO_CHECK(throws_code(el::Error::NullPointer, [&]() { env.process_block(nullptr, 1u); }));
    std::vector<double> big(el::MAX_BLOCK_FRAMES + 1u, 0.0);
    ISO_CHECK(throws_code(el::Error::LimitExceeded, [&]() { env.process_block(big); }));

    // Exact-length boundary checks (0-length + exact-size 1-element heap buffer + structural-before-scan)
    env.process_block(big.data(), 0u);
    std::vector<double> exact1(1u, 0.0);
    env.process_block(exact1.data(), 1u);
    ISO_CHECK(throws_code(el::Error::LimitExceeded, [&]() {
        env.process_block(exact1.data(), el::MAX_BLOCK_FRAMES + 1u);
    }));

    // Subnormal and -0.0 canonicalization
    double neg_zero = bits_to_dbl(UINT64_C(0x8000000000000000));
    for (double tiny : {neg_zero, 1.0e-310, -1.0e-310, 1.0e-40, -1.0e-40}) {
        ISO_CHECK(dbl_to_bits(el::flush_denormal(tiny)) == UINT64_C(0));
    }

    // Extreme opposite sign smoothers
    el::OnePoleSmoother op(48000.0, 0.01, -DBL_MAX);
    op.set_target(DBL_MAX);
    double s1 = op.next_sample();
    ISO_CHECK(s1 < 0.0 && s1 >= -DBL_MAX);

    el::LinearRampSmoother lr(10.0, 0.4, -DBL_MAX);
    lr.set_target(DBL_MAX);
    ISO_CHECK(lr.next_sample() < 0.0);
    (void)lr.next_sample();
    ISO_CHECK(lr.next_sample() > 0.0);
    ISO_CHECK_EQ_DBL(lr.next_sample(), DBL_MAX, 0.0);

    // Matrix cycles, aliasing, structural-before-scan, and transactional atomicity
    el::ModulationMatrix mat(3u);
    ISO_CHECK(throws_code(el::Error::CycleDetected, [&]() { mat.add_route(el::ModRoute{2u, 2u, 0.5, true}); }));
    mat.add_route(el::ModRoute{0u, 1u, 0.5, true});
    mat.add_route(el::ModRoute{1u, 2u, 0.5, true});
    ISO_CHECK(throws_code(el::Error::CycleDetected, [&]() { mat.add_route(el::ModRoute{2u, 0u, 0.5, true}); }));
    ISO_CHECK_EQ_UINT(mat.routes().size(), 2u);

    std::vector<double> base = {0.5, 0.2, -0.1};
    std::vector<double> out = {0.25, -0.75, 0.9};
    std::vector<double> exact1_a = {0.1};
    std::vector<double> exact1_b = {0.2};
    std::vector<double> overlap_buf(4u, 0.0);
    el::ModulationMatrix mat2(2u);
    ISO_CHECK(throws_code(el::Error::NullPointer, [&]() { mat.evaluate(nullptr, 3u, out.data(), 3u); }));
    ISO_CHECK(throws_code(el::Error::Aliasing, [&]() { mat.evaluate(base, base); }));
    ISO_CHECK(throws_code(el::Error::Aliasing, [&]() {
        mat2.evaluate(&overlap_buf[0], 2u, &overlap_buf[1], 2u);
    }));
    ISO_CHECK(throws_code(el::Error::Aliasing, [&]() {
        mat2.evaluate(&overlap_buf[1], 2u, &overlap_buf[0], 2u);
    }));
    ISO_CHECK(throws_code(el::Error::OutOfRange, [&]() { mat.evaluate(exact1_a.data(), 1u, exact1_b.data(), 3u); }));
    ISO_CHECK(throws_code(el::Error::OutOfRange, [&]() { mat.evaluate(exact1_a.data(), 4u, exact1_b.data(), 3u); }));
    base[2] = non_finites[0];
    ISO_CHECK(throws_code(el::Error::NonFiniteInput, [&]() { mat.evaluate(base, out); }));
    ISO_CHECK_EQ_DBL(out[0], 0.25, 0.0);
    ISO_CHECK_EQ_DBL(out[1], -0.75, 0.0);
    ISO_CHECK_EQ_DBL(out[2], 0.9, 0.0);
}

void test_pbt_splitmix64() {
    SplitMix64 rng(UINT64_C(0xDA01000100020003));
    el::CurveShape curves[3] = {
        el::CurveShape::Linear, el::CurveShape::Exponential, el::CurveShape::Logarithmic
    };
    el::TriggerMode modes[3] = {
        el::TriggerMode::Retrigger, el::TriggerMode::Legato, el::TriggerMode::Steal
    };

    for (int iter = 0; iter < 50; ++iter) {
        double sr = 100.0 + rng.unit() * 96000.0;
        el::DahdsrConfig cfg{};
        cfg.delay_seconds = rng.unit() * 0.01;
        cfg.attack_seconds = rng.unit() * 0.02;
        cfg.hold_seconds = rng.unit() * 0.01;
        cfg.decay_seconds = rng.unit() * 0.02;
        cfg.sustain_level = rng.unit();
        cfg.release_seconds = rng.unit() * 0.02;
        cfg.attack_curve = curves[rng.bounded(3u)];
        cfg.decay_curve = curves[rng.bounded(3u)];
        cfg.release_curve = curves[rng.bounded(3u)];
        cfg.trigger_mode = modes[rng.bounded(3u)];

        el::DahdsrEnvelope env(sr, cfg);
        std::vector<double> blk(128u, 0.0);
        env.note_on();
        env.process_block(blk);
        for (double s : blk) assert_hygienic(s, 0.0, 1.0);
        env.note_on();
        env.process_block(blk);
        for (double s : blk) assert_hygienic(s, 0.0, 1.0);
        env.note_off();
        env.process_block(blk);
        for (double s : blk) assert_hygienic(s, 0.0, 1.0);
    }

    for (int iter = 0; iter < 30; ++iter) {
        std::size_t n = 4u + static_cast<std::size_t>(rng.bounded(el::MAX_MOD_NODES - 4u));
        el::ModulationMatrix mat(n);
        std::size_t rc = 1u + static_cast<std::size_t>(rng.bounded(el::MAX_MOD_ROUTES / 2u));
        for (std::size_t i = 0u; i < rc; ++i) {
            std::uint16_t a = static_cast<std::uint16_t>(rng.bounded(n - 1u));
            std::uint16_t b = static_cast<std::uint16_t>(
                static_cast<std::size_t>(a) + 1u + static_cast<std::size_t>(rng.bounded(n - 1u - a)));
            mat.add_route(el::ModRoute{a, b, rng.bipolar() * 2.0, rng.bounded(2u) == 0u});
        }
        std::vector<double> base(n, 0.0), out(n, 0.0);
        for (std::size_t i = 0u; i < n; ++i) base[i] = rng.bipolar();
        mat.evaluate(base, out);
        for (double v : out) assert_hygienic(v, -1.0, 1.0);

        el::ModRoute first = mat.routes().front();
        ISO_CHECK(throws_code(el::Error::CycleDetected, [&]() {
            mat.add_route(el::ModRoute{first.target, first.source, 0.5, true});
        }));
    }
}

} // namespace

int main() {
    test_dahdsr_and_mseg();
    test_lfo_smoothers_and_matrix();
    test_hostile_and_exact_boundary();
    test_pbt_splitmix64();
    return ISO_TEST_RESULT();
}

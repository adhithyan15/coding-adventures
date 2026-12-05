// daw_mixer_test.cpp — Unit, Hostile-Input, Exact-Heap-Boundary & SplitMix64 PBT Tests
//                      for cpp/daw-mixer (pure ISO C++17).
#include "daw_mixer.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <type_traits>
#include <vector>

namespace dm = ca::daw_mixer;

// Rule-of-5 + nothrow-move trait verification for buffer-owning types
static_assert(std::is_copy_constructible<dm::AudioBlock>::value, "AudioBlock copy ctor");
static_assert(std::is_copy_assignable<dm::AudioBlock>::value, "AudioBlock copy assign");
static_assert(std::is_nothrow_move_constructible<dm::AudioBlock>::value, "AudioBlock nothrow move ctor");
static_assert(std::is_nothrow_move_assignable<dm::AudioBlock>::value, "AudioBlock nothrow move assign");
static_assert(std::is_copy_constructible<dm::ChannelStrip>::value, "ChannelStrip copy ctor");
static_assert(std::is_nothrow_move_constructible<dm::ChannelStrip>::value, "ChannelStrip nothrow move ctor");
static_assert(std::is_copy_constructible<dm::SafetyLimiter>::value, "SafetyLimiter copy ctor");
static_assert(std::is_copy_assignable<dm::SafetyLimiter>::value, "SafetyLimiter copy assign");
static_assert(std::is_nothrow_move_constructible<dm::SafetyLimiter>::value, "SafetyLimiter nothrow move ctor");
static_assert(std::is_nothrow_move_assignable<dm::SafetyLimiter>::value, "SafetyLimiter nothrow move assign");
static_assert(std::is_copy_constructible<dm::AutomationLane>::value, "AutomationLane copy ctor");
static_assert(std::is_copy_assignable<dm::AutomationLane>::value, "AutomationLane copy assign");
static_assert(std::is_nothrow_move_constructible<dm::AutomationLane>::value, "AutomationLane nothrow move ctor");
static_assert(std::is_nothrow_move_assignable<dm::AutomationLane>::value, "AutomationLane nothrow move assign");
static_assert(std::is_copy_constructible<dm::StudioMixer>::value, "StudioMixer copy ctor");
static_assert(std::is_nothrow_move_constructible<dm::StudioMixer>::value, "StudioMixer nothrow move ctor");

namespace {

double t_abs(double x) noexcept {
    return x < 0.0 ? -x : x;
}

bool is_pos_zero_bits(double x) noexcept {
    const double pz = 0.0;
    return std::memcmp(&x, &pz, sizeof(double)) == 0;
}

bool is_pos_zero_f32_bits(float x) noexcept {
    const float pz = 0.0f;
    return std::memcmp(&x, &pz, sizeof(float)) == 0;
}

double make_neg_zero() noexcept {
    volatile double n = -1.0;
    volatile double z = 0.0;
    return n * z;
}

template <typename F>
bool throws_err(dm::Error expected, F&& fn) {
    try {
        fn();
    } catch (const dm::MixerError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

struct SplitMix64 {
    std::uint64_t state;
    explicit SplitMix64(std::uint64_t seed) : state(seed) {}

    std::uint64_t next() {
        state += UINT64_C(0x9E3779B97F4A7C15);
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
        return z ^ (z >> 31);
    }

    std::uint64_t bounded(std::uint64_t n) {
        const std::uint64_t threshold = (UINT64_C(0) - n) % n;
        for (;;) {
            const std::uint64_t x = next();
            if (x >= threshold) return x % n;
        }
    }

    double unit() {
        return static_cast<double>(next() >> 11) / 9007199254740992.0;
    }

    double bipolar() {
        return unit() * 2.0 - 1.0;
    }
};

void assert_hygienic(double v, double lo, double hi) {
    const double neg_z = make_neg_zero();
    ISO_CHECK((v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX));
    ISO_CHECK(v >= lo && v <= hi);
    ISO_CHECK(v == 0.0 || t_abs(v) >= dm::SUBNORMAL_THRESHOLD);
    ISO_CHECK(std::memcmp(&v, &neg_z, sizeof(double)) != 0);
}

// ============================================================================
// 1. Core Unit Tests (DAW02 Parity)
// ============================================================================

void test_block_roundtrip_and_pan_energy() {
    auto blk = dm::AudioBlock::from_channels(48000.0, {{0.5, -0.5}, {0.25, -0.25}});
    std::vector<float> interleaved(4u, 0.0f);
    blk.to_interleaved_f32(interleaved);
    ISO_CHECK_EQ_DBL(interleaved[0], 0.5, 1e-7);
    ISO_CHECK_EQ_DBL(interleaved[1], 0.25, 1e-7);
    ISO_CHECK_EQ_DBL(interleaved[2], -0.5, 1e-7);
    ISO_CHECK_EQ_DBL(interleaved[3], -0.25, 1e-7);

    auto recovered = dm::AudioBlock::from_interleaved_f32(2u, 2u, 48000.0, interleaved);
    ISO_CHECK(recovered == blk);

    for (double p : {-1.0, -0.5, 0.0, 0.35, 1.0}) {
        auto lr = dm::constant_power_gains(p);
        const double energy = lr.first * lr.first + lr.second * lr.second;
        ISO_CHECK_EQ_DBL(energy, 1.0, 1e-12);
    }
}

void test_strip_solo_and_pre_post_sends() {
    auto mixer = dm::StudioMixer::create(2u, 4u, 48000.0, 3u);
    auto s0 = dm::ChannelStrip::create(2u);
    s0.set_gain_linear(0.5);
    s0.set_pan(-1.0);
    s0.add_send(dm::AuxSend::create(1u, 0.25, true));

    auto s1 = dm::ChannelStrip::create(2u);
    s1.set_gain_linear(1.0);
    s1.set_pan(1.0);
    s1.add_send(dm::AuxSend::create(1u, 0.5, false));

    mixer.add_strip(s0);
    mixer.add_strip(s1);

    auto in0 = dm::AudioBlock::from_channels(48000.0, {{1.0, 1.0, 1.0, 1.0}, {1.0, 1.0, 1.0, 1.0}});
    auto in1 = dm::AudioBlock::from_channels(48000.0, {{0.8, 0.8, 0.8, 0.8}, {0.8, 0.8, 0.8, 0.8}});

    mixer.set_strip_solo(0u, true, dm::SoloMode::Exclusive);
    auto out = dm::AudioBlock::create(2u, 4u, 48000.0);
    auto buses = mixer.process_with_bus_outputs({in0, in1});
    mixer.process({in0, in1}, out);
    ISO_CHECK(buses[0] == out);

    ISO_CHECK_EQ_DBL(buses[2].channel_ptr(0u)[0], 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(buses[2].channel_ptr(1u)[0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(buses[1].channel_ptr(0u)[0], 0.25, 1e-12);
    ISO_CHECK_EQ_DBL(buses[1].channel_ptr(1u)[0], 0.25, 1e-12);

    mixer.set_strip_solo(1u, true, dm::SoloMode::Exclusive);
    ISO_CHECK(!mixer.strips()[0].is_soloed());
    ISO_CHECK(mixer.strips()[1].is_soloed());

    mixer.set_strip_solo(0u, true, dm::SoloMode::Multi);
    ISO_CHECK(mixer.strips()[0].is_soloed());
    ISO_CHECK(mixer.strips()[1].is_soloed());
}

void test_strip_polarity_and_db_roundtrip() {
    const double lin = dm::db_to_linear(-6.0);
    const double db = dm::linear_to_db(lin);
    ISO_CHECK_EQ_DBL(db, -6.0, 1e-12);

    auto strip = dm::ChannelStrip::create(0u);
    strip.set_polarity_invert(true);
    strip.set_pan(-1.0);
    auto input = dm::AudioBlock::from_channels(48000.0, {{0.5, -0.25}});
    auto out = dm::AudioBlock::create(1u, 2u, 48000.0);
    strip.process_into(input, false, out);
    ISO_CHECK_EQ_DBL(out.channel_ptr(0u)[0], -0.5, 1e-12);
    ISO_CHECK_EQ_DBL(out.channel_ptr(0u)[1], 0.25, 1e-12);
}

void test_automation_curves_and_render() {
    auto lane = dm::AutomationLane::create(0.0);
    lane.add_point({0.0, 0.0, dm::AutomationCurve::Linear});
    lane.add_point({0.5, 1.0, dm::AutomationCurve::Step});
    lane.add_point({1.0, 2.0, dm::AutomationCurve::Exponential});
    lane.add_point({2.0, 4.0, dm::AutomationCurve::Linear});

    ISO_CHECK_EQ_DBL(lane.value_at_time(0.25), 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(lane.value_at_time(0.75), 1.0, 1e-12);
    const double exp_mid = lane.value_at_time(1.5);
    ISO_CHECK(exp_mid > 2.0 && exp_mid < 3.0);

    std::vector<double> block(4u, 0.0);
    lane.render_block(0.0, 4.0, block);
    ISO_CHECK_EQ_DBL(block[0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(block[1], 0.5, 1e-12);
    ISO_CHECK_EQ_DBL(block[2], 1.0, 1e-12);
    ISO_CHECK_EQ_DBL(block[3], 1.0, 1e-12);
}

void test_meter_and_limiter_ceiling() {
    auto blk = dm::AudioBlock::from_channels(48000.0, {{0.0, 0.95, 0.95, 0.0},
                                                       {0.0, 0.95, 0.95, 0.0}});
    const auto snap = dm::MeterDetector::measure_block(blk);
    ISO_CHECK_EQ_DBL(snap.sample_peak, 0.95, 1e-12);
    ISO_CHECK(snap.true_peak > 1.0);
    ISO_CHECK(snap.true_peak >= snap.sample_peak);

    const double ceiling = dm::db_to_linear(-1.0);
    auto limiter = dm::SafetyLimiter::create(2u, 48000.0, {ceiling, 0.0, 0.05});
    const auto tel = limiter.process_block(blk);
    ISO_CHECK(tel.output_peak <= ceiling + 1e-12);
    for (double s : blk.samples()) {
        ISO_CHECK(t_abs(s) <= ceiling + 1e-12);
    }
    const auto post = dm::MeterDetector::measure_block(blk);
    ISO_CHECK(post.true_peak <= ceiling + 1e-9);
}

void test_bus_diamond_dag_and_atomic_cycle() {
    auto mixer = dm::StudioMixer::create(2u, 4u, 48000.0, 4u);
    mixer.set_bus_parent(3u, 1u);
    mixer.add_bus_send(3u, dm::AuxSend::create(2u, 0.5, false));
    ISO_CHECK_EQ_UINT(mixer.topo_order().size(), 4u);

    const auto prev_buses = mixer.buses();
    const auto prev_order = mixer.topo_order();
    ISO_CHECK(throws_err(dm::Error::CycleDetected, [&] { mixer.set_bus_parent(0u, 3u); }));
    ISO_CHECK(mixer.buses() == prev_buses);
    ISO_CHECK(mixer.topo_order() == prev_order);
}

// ============================================================================
// 2. Hostile Input, Zero-CVE & Family-1 Boundary Tests
// ============================================================================

void test_hostile_cwe20_non_finite_ftz_and_enums() {
    const double non_finites[3] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    };

    for (double bad : non_finites) {
        ISO_CHECK(throws_err(dm::Error::NonFiniteOutput, [&] { (void)dm::flush_denormal(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput,
                             [&] { (void)dm::AudioBlock::create(2u, 16u, bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput,
                             [&] { (void)dm::AudioBlock::from_channels(48000.0, {{0.0, bad}}); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput,
                             [&] { (void)dm::AudioBlock::from_interleaved_f64(1u, 2u, 48000.0, {0.1, bad}); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::db_to_linear(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::linear_to_db(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::constant_power_gains(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::AutomationLane::create(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] {
            (void)dm::SafetyLimiter::create(2u, 48000.0, {bad, 0.002, 0.05});
        }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::f64_to_f32_audio(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::f64_to_f32_finite(bad); }));
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] { (void)dm::f64_to_i16_pcm(bad); }));
    }

    const float bad_f32[3] = {
        std::numeric_limits<float>::quiet_NaN(),
        std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity()
    };
    for (float bad : bad_f32) {
        ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] {
            (void)dm::AudioBlock::from_interleaved_f32(1u, 2u, 48000.0, {0.0f, bad});
        }));
    }

    const std::vector<double> subnormals = {
        make_neg_zero(), 1.0e-310, -1.0e-310, 1.0e-35, -1.0e-35
    };
    for (double s : subnormals) {
        ISO_CHECK(is_pos_zero_bits(dm::flush_denormal(s)));
    }
    auto blk = dm::AudioBlock::from_channels(48000.0, {subnormals});
    for (double v : blk.samples()) {
        ISO_CHECK(is_pos_zero_bits(v));
    }

    // Bounds checked BEFORE FTZ
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] { (void)dm::validate_gain_linear(-1.0e-35); }));
    auto lane = dm::AutomationLane::create(0.0);
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] { (void)lane.value_at_time(-1.0e-35); }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] {
        (void)dm::SafetyLimiter::create(2u, 48000.0, {1.0e-35, 0.002, 0.05});
    }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] {
        (void)dm::SafetyLimiter::create(2u, 48000.0, {0.0, 0.002, 0.05});
    }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] {
        (void)dm::SafetyLimiter::create(2u, 48000.0, {1.0, 0.002, dm::MIN_RELEASE_SECONDS * 0.5});
    }));

    ISO_CHECK(throws_err(dm::Error::OutOfRange,
                         [&] { (void)dm::db_to_linear(dm::MIN_GAIN_DB - 0.1); }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange,
                         [&] { (void)dm::db_to_linear(dm::MAX_GAIN_DB + 0.1); }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] { (void)dm::constant_power_gains(-1.001); }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] { (void)dm::constant_power_gains(1.001); }));

    ISO_CHECK(throws_err(dm::Error::NonMonotonicTime, [&] {
        (void)dm::AutomationLane::from_points(0.0, {
            {1.0, 0.0, dm::AutomationCurve::Linear},
            {0.999, 1.0, dm::AutomationCurve::Linear}
        });
    }));

    // Invalid enums
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] {
        (void)dm::AutomationLane::from_points(0.0, {
            {0.0, 0.0, static_cast<dm::AutomationCurve>(99)}
        });
    }));
    auto mixer = dm::StudioMixer::create(2u, 4u, 48000.0, 2u);
    mixer.add_strip(dm::ChannelStrip::create(0u));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] {
        mixer.set_strip_solo(0u, true, static_cast<dm::SoloMode>(77));
    }));
}

void test_hostile_cwe369_cwe190_cwe400_cwe681() {
    ISO_CHECK(throws_err(dm::Error::ZeroDivision,
                         [&] { (void)dm::AudioBlock::create(2u, 16u, 0.0); }));
    ISO_CHECK(throws_err(dm::Error::ZeroDimension,
                         [&] { (void)dm::AudioBlock::create(0u, 16u, 48000.0); }));
    ISO_CHECK(throws_err(dm::Error::ZeroDimension,
                         [&] { (void)dm::AudioBlock::create(2u, 0u, 48000.0); }));
    ISO_CHECK(throws_err(dm::Error::ZeroDivision, [&] { (void)dm::linear_to_db(0.0); }));

    auto eq_lane = dm::AutomationLane::from_points(0.0, {
        {0.5, 0.2, dm::AutomationCurve::Linear},
        {0.5, 0.8, dm::AutomationCurve::Exponential},
        {1.0, 1.0, dm::AutomationCurve::Linear}
    });
    ISO_CHECK_EQ_DBL(eq_lane.value_at_time(0.5), 0.8, 1e-12);

    // CWE-190
    ISO_CHECK_EQ_UINT(dm::checked_sample_count(dm::MAX_CHANNELS, dm::MAX_BLOCK_FRAMES),
                      dm::MAX_CHANNELS * dm::MAX_BLOCK_FRAMES);
    ISO_CHECK(throws_err(dm::Error::LimitExceeded,
                         [&] { (void)dm::checked_sample_count(SIZE_MAX, 2u); }));

    auto ext_lane = dm::AutomationLane::from_points(0.0, {
        {0.0, -DBL_MAX, dm::AutomationCurve::Linear},
        {1.0, DBL_MAX, dm::AutomationCurve::Linear}
    });
    const double mid = ext_lane.value_at_time(0.5);
    ISO_CHECK((mid == mid) && ((mid - mid) == 0.0));

    auto big = dm::AudioBlock::from_channels(48000.0, {{1.0e200, -1.0e200}});
    const auto snap = dm::MeterDetector::measure_block(big);
    ISO_CHECK((snap.rms == snap.rms) && ((snap.rms - snap.rms) == 0.0));
    ISO_CHECK(t_abs(snap.rms - 1.0e200) / 1.0e200 < 1e-12);

    // CWE-400
    ISO_CHECK(throws_err(dm::Error::LimitExceeded,
                         [&] { (void)dm::AudioBlock::create(dm::MAX_CHANNELS + 1u, 16u, 48000.0); }));
    ISO_CHECK(throws_err(dm::Error::LimitExceeded,
                         [&] { (void)dm::AudioBlock::create(2u, dm::MAX_BLOCK_FRAMES + 1u, 48000.0); }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange,
                         [&] { (void)dm::AudioBlock::create(2u, 16u, dm::MAX_SAMPLE_RATE_HZ + 1.0); }));
    ISO_CHECK(throws_err(dm::Error::LimitExceeded,
                         [&] { (void)dm::StudioMixer::create(2u, 16u, 48000.0, dm::MAX_BUSES + 1u); }));
    ISO_CHECK(throws_err(dm::Error::OutOfRange, [&] {
        (void)dm::SafetyLimiter::create(2u, 48000.0, {1.0, dm::MAX_LOOKAHEAD_SECONDS + 0.001, 0.05});
    }));

    auto mixer = dm::StudioMixer::create(2u, 4u, 48000.0, 2u);
    for (std::size_t i = 0u; i < dm::MAX_STRIPS; ++i) {
        auto s = dm::ChannelStrip::create(0u);
        s.add_send(dm::AuxSend::create(1u, 0.25, false));
        s.add_send(dm::AuxSend::create(1u, 0.25, true));
        mixer.add_strip(s);
    }
    ISO_CHECK_EQ_UINT(mixer.total_sends(), dm::MAX_SENDS);
    ISO_CHECK(throws_err(dm::Error::LimitExceeded,
                         [&] { (void)mixer.add_strip(dm::ChannelStrip::create(0u)); }));
    ISO_CHECK(throws_err(dm::Error::LimitExceeded, [&] {
        mixer.add_strip_send(0u, dm::AuxSend::create(1u, 0.1, false));
    }));
    ISO_CHECK(throws_err(dm::Error::LimitExceeded, [&] {
        mixer.add_bus_send(1u, dm::AuxSend::create(0u, 0.1, false));
    }));

    std::vector<dm::AutomationPoint> pts;
    pts.reserve(dm::MAX_AUTOMATION_POINTS);
    for (std::size_t i = 0u; i < dm::MAX_AUTOMATION_POINTS; ++i) {
        pts.push_back({static_cast<double>(i) * 0.001, 0.5, dm::AutomationCurve::Linear});
    }
    auto full_lane = dm::AutomationLane::from_points(0.0, pts);
    ISO_CHECK(throws_err(dm::Error::LimitExceeded, [&] {
        full_lane.add_point({100.0, 1.0, dm::AutomationCurve::Linear});
    }));

    // CWE-681
    ISO_CHECK(dm::f64_to_f32_finite(1.0e300) == FLT_MAX);
    ISO_CHECK(dm::f64_to_f32_finite(-1.0e300) == -FLT_MAX);
    ISO_CHECK(dm::f64_to_f32_audio(10.0) == 1.0f);
    ISO_CHECK(dm::f64_to_f32_audio(-10.0) == -1.0f);
    ISO_CHECK(is_pos_zero_f32_bits(dm::f64_to_f32_audio(make_neg_zero())));
    ISO_CHECK_EQ_INT(dm::f64_to_i16_pcm(100.0), INT16_MAX);
    ISO_CHECK_EQ_INT(dm::f64_to_i16_pcm(-100.0), INT16_MIN);
    ISO_CHECK_EQ_INT(dm::f64_to_i16_pcm(1.0), 32767);
    ISO_CHECK_EQ_INT(dm::f64_to_i16_pcm(-1.0), -32768);
    ISO_CHECK_EQ_INT(dm::f64_to_i16_pcm(make_neg_zero()), 0);
}

void test_hostile_cycles_aliasing_atomic_and_boundaries() {
    auto mixer = dm::StudioMixer::create(2u, 4u, 48000.0, dm::MAX_BUSES);
    for (std::size_t b = 1u; b < dm::MAX_BUSES; ++b) {
        mixer.set_bus_parent(b, b - 1u);
    }
    ISO_CHECK_EQ_UINT(mixer.topo_order().size(), dm::MAX_BUSES);
    ISO_CHECK(throws_err(dm::Error::CycleDetected, [&] { mixer.set_bus_parent(5u, 5u); }));
    ISO_CHECK(throws_err(dm::Error::CycleDetected, [&] {
        mixer.add_bus_send(5u, dm::AuxSend::create(5u, 0.5, false));
    }));
    const auto prev_buses = mixer.buses();
    ISO_CHECK(throws_err(dm::Error::CycleDetected, [&] {
        mixer.set_bus_parent(0u, dm::MAX_BUSES - 1u);
    }));
    ISO_CHECK(mixer.buses() == prev_buses);
    ISO_CHECK(throws_err(dm::Error::CycleDetected, [&] {
        mixer.add_bus_send(1u, dm::AuxSend::create(10u, 0.5, true));
    }));
    ISO_CHECK(mixer.buses() == prev_buses);

    auto strip = dm::ChannelStrip::create(dm::MAX_BUSES - 1u);
    strip.set_pan(-1.0);
    mixer.add_strip(strip);
    auto in_blk = dm::AudioBlock::from_channels(48000.0, {{0.5, 0.5, 0.5, 0.5},
                                                          {0.5, 0.5, 0.5, 0.5}});
    auto out_blk = dm::AudioBlock::create(2u, 4u, 48000.0);
    mixer.process({in_blk}, out_blk);
    ISO_CHECK(out_blk.channel_ptr(0u)[0] > 0.0);

    // Aliasing checks
    ISO_CHECK(throws_err(dm::Error::Aliasing, [&] { out_blk.copy_from(out_blk); }));
    ISO_CHECK(throws_err(dm::Error::Aliasing, [&] { out_blk.accumulate_from(out_blk, 1.0); }));
    ISO_CHECK(throws_err(dm::Error::Aliasing, [&] { strip.process_into(out_blk, false, out_blk); }));

    // Atomic errors
    auto dst = dm::AudioBlock::from_channels(48000.0, {{1.0, 2.0}});
    auto ovf = dm::AudioBlock::from_channels(48000.0, {{1.0, DBL_MAX}});
    ISO_CHECK(throws_err(dm::Error::NonFiniteOutput, [&] { dst.accumulate_from(ovf, 2.0); }));
    ISO_CHECK_EQ_DBL(dst.channel_ptr(0u)[0], 1.0, 1e-12);
    ISO_CHECK_EQ_DBL(dst.channel_ptr(0u)[1], 2.0, 1e-12);

    std::vector<float> f32_out(3u, 0.77f);
    ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] { dst.to_interleaved_f32(f32_out); }));
    ISO_CHECK_EQ_DBL(f32_out[0], 0.77, 1e-6);

    std::vector<std::int16_t> i16_out(3u, 1234);
    ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] { dst.to_interleaved_i16(i16_out); }));
    ISO_CHECK_EQ_INT(i16_out[0], 1234);

    auto lane = dm::AutomationLane::create(0.5);
    std::vector<double> auto_out(4u, 99.0);
    ISO_CHECK(throws_err(dm::Error::NonFiniteInput, [&] {
        lane.render_block(std::numeric_limits<double>::quiet_NaN(), 48000.0, auto_out);
    }));
    ISO_CHECK_EQ_DBL(auto_out[0], 99.0, 1e-12);

    // NULL and exact-length heap boundary tests (0-byte, truncated, exact-size malloc)
    double* zero_buf = static_cast<double*>(std::malloc(sizeof(double)));
    double* exact_in = static_cast<double*>(std::malloc(4u * sizeof(double)));
    double* trunc_in = static_cast<double*>(std::malloc(3u * sizeof(double)));
    float* exact_f32 = static_cast<float*>(std::malloc(4u * sizeof(float)));
    std::int16_t* exact_i16 = static_cast<std::int16_t*>(std::malloc(4u * sizeof(std::int16_t)));
    ISO_CHECK(zero_buf != nullptr && exact_in != nullptr && trunc_in != nullptr &&
              exact_f32 != nullptr && exact_i16 != nullptr);

    zero_buf[0] = 0.0;
    exact_in[0] = 0.25; exact_in[1] = -0.25; exact_in[2] = 0.5; exact_in[3] = -0.5;
    trunc_in[0] = 0.25; trunc_in[1] = -0.25; trunc_in[2] = 0.5;

    ISO_CHECK(throws_err(dm::Error::NullPointer, [&] {
        (void)dm::AudioBlock::from_interleaved_f64(2u, 2u, 48000.0, nullptr, 4u);
    }));
    ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
        (void)dm::AudioBlock::from_interleaved_f64(2u, 2u, 48000.0, zero_buf, 0u);
    }));
    ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
        (void)dm::AudioBlock::from_interleaved_f64(2u, 2u, 48000.0, trunc_in, 3u);
    }));

    // Exact 1-element vector / heap structural-before-scan boundary tests
    {
        const std::vector<double> one_f64(1u, 0.25);
        const std::vector<float> one_f32(1u, 0.25f);
        const std::vector<dm::AutomationPoint> one_pt(
            1u, dm::AutomationPoint{0.0, 0.5, dm::AutomationCurve::Linear});
        std::vector<double> one_out(1u, 0.0);

        ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
            (void)dm::AudioBlock::from_interleaved_f64(2u, 2u, 48000.0, one_f64);
        }));
        ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
            (void)dm::AudioBlock::from_interleaved_f32(2u, 2u, 48000.0, one_f32);
        }));
        ISO_CHECK(throws_err(dm::Error::LimitExceeded, [&] {
            (void)dm::AudioBlock::from_interleaved_f64(
                1u, dm::MAX_BLOCK_FRAMES + 1u, 48000.0,
                one_f64.data(), dm::MAX_BLOCK_FRAMES + 1u);
        }));
        ISO_CHECK(throws_err(dm::Error::LimitExceeded, [&] {
            (void)dm::AutomationLane::from_points(
                0.0, one_pt.data(), dm::MAX_AUTOMATION_POINTS + 1u);
        }));
        ISO_CHECK(throws_err(dm::Error::LimitExceeded, [&] {
            lane.render_block(0.0, 48000.0, one_out.data(), dm::MAX_BLOCK_FRAMES + 1u);
        }));

        auto blk_1ch = dm::AudioBlock::from_interleaved_f64(1u, 1u, 48000.0, one_f64);
        auto lim_2ch = dm::SafetyLimiter::create(2u, 48000.0);
        ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
            (void)lim_2ch.process_block(blk_1ch);
        }));

        auto mixer_1s = dm::StudioMixer::create(2u, 2u, 48000.0, 2u);
        (void)mixer_1s.add_strip(dm::ChannelStrip::create(0u));
        auto blk_2x2 = dm::AudioBlock::from_interleaved_f64(2u, 2u, 48000.0, exact_in, 4u);
        auto out_2x2 = dm::AudioBlock::create(2u, 2u, 48000.0);
        const std::vector<dm::AudioBlock> one_strip_vec(1u, blk_2x2);
        const std::vector<dm::AudioBlock> two_strip_vec(2u, blk_2x2);
        const std::vector<dm::AudioBlock> empty_strip_vec;

        ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
            mixer_1s.process(two_strip_vec, out_2x2);
        }));
        ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
            mixer_1s.process(empty_strip_vec, out_2x2);
        }));
        ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
            (void)mixer_1s.process_with_bus_outputs(two_strip_vec);
        }));
        mixer_1s.process(one_strip_vec, out_2x2);
        const auto bus_res = mixer_1s.process_with_bus_outputs(one_strip_vec);
        ISO_CHECK_EQ_UINT(bus_res.size(), 2u);
    }

    auto exact_blk = dm::AudioBlock::from_interleaved_f64(2u, 2u, 48000.0, exact_in, 4u);
    exact_blk.to_interleaved_f64(exact_in, 4u);
    exact_blk.to_interleaved_f32(exact_f32, 4u);
    exact_blk.to_interleaved_i16(exact_i16, 4u);
    ISO_CHECK(throws_err(dm::Error::DimensionMismatch, [&] {
        exact_blk.to_interleaved_f64(trunc_in, 3u);
    }));
    ISO_CHECK(throws_err(dm::Error::NullPointer, [&] {
        lane.render_block(0.0, 48000.0, nullptr, 4u);
    }));
    ISO_CHECK(throws_err(dm::Error::ZeroDimension, [&] {
        lane.render_block(0.0, 48000.0, zero_buf, 0u);
    }));
    lane.render_block(0.0, 2.0, exact_in, 4u);
    ISO_CHECK_EQ_DBL(exact_in[0], 0.5, 1e-12);

    std::free(zero_buf);
    std::free(exact_in);
    std::free(trunc_in);
    std::free(exact_f32);
    std::free(exact_i16);
}

void test_hostile_limiter_all_lookaheads() {
    const std::vector<double> pat0 = {0.0, 0.95, 0.95, 0.0};
    const std::vector<double> pat1 = {0.0, 0.0, 0.95, 0.95};
    const double lookaheads[3] = {0.0, 1.0 / 48000.0, 0.002};
    const double ceilings[2] = {1.0, dm::db_to_linear(-1.0)};

    for (double ceiling : ceilings) {
        for (double la : lookaheads) {
            for (const auto& pat : {pat0, pat1}) {
                auto blk = dm::AudioBlock::from_channels(48000.0, {pat, pat});
                auto lim = dm::SafetyLimiter::create(2u, 48000.0, {ceiling, la, 0.05});
                const auto tel = lim.process_block(blk);
                ISO_CHECK(tel.input_true_peak > 1.0);
                ISO_CHECK(tel.output_peak <= ceiling + 1e-12);
                const auto post = dm::MeterDetector::measure_block(blk);
                ISO_CHECK(post.true_peak <= ceiling + 1e-9);
            }
        }
    }
}

// ============================================================================
// 3. SplitMix64 Property-Based Tests
// ============================================================================

void test_pbt_pan_mixer_automation_limiter() {
    SplitMix64 rng(UINT64_C(0xDA02111122223333));
    for (int iter = 0; iter < 60; ++iter) {
        const double pan = rng.bipolar();
        const auto lr = dm::constant_power_gains(pan);
        ISO_CHECK_EQ_DBL(lr.first * lr.first + lr.second * lr.second, 1.0, 1e-12);

        const std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(6u));
        const std::size_t frames = 1u + static_cast<std::size_t>(rng.bounded(32u));
        std::vector<double> raw(ch * frames);
        for (double& x : raw) x = rng.bipolar() * 0.99;

        auto blk = dm::AudioBlock::from_interleaved_f64(ch, frames, 48000.0, raw);
        std::vector<double> out(ch * frames);
        blk.to_interleaved_f64(out);
        for (double x : out) assert_hygienic(x, -1.0, 1.0);
    }

    SplitMix64 rng_lim(UINT64_C(0xDA02777788889999));
    for (int iter = 0; iter < 40; ++iter) {
        const std::size_t ch = 1u + static_cast<std::size_t>(rng_lim.bounded(6u));
        const std::size_t frames = 16u + static_cast<std::size_t>(rng_lim.bounded(64u));
        const double sr = 8000.0 + rng_lim.unit() * 88000.0;
        const double ceiling = dm::db_to_linear(-18.0 + rng_lim.unit() * 18.0);
        const double la = (rng_lim.bounded(2u) == 0u) ? 0.0 : rng_lim.unit() * 0.01;

        std::vector<double> raw(ch * frames);
        for (double& x : raw) x = rng_lim.bipolar() * 4.0;
        auto blk = dm::AudioBlock::from_interleaved_f64(ch, frames, sr, raw);
        const auto pre = dm::MeterDetector::measure_block(blk);
        ISO_CHECK(pre.true_peak >= pre.sample_peak);
        ISO_CHECK(pre.rms >= 0.0 && pre.rms <= pre.sample_peak + 1e-12);

        auto lim = dm::SafetyLimiter::create(ch, sr, {ceiling, la, 0.01 + rng_lim.unit() * 0.2});
        const auto tel = lim.process_block(blk);
        ISO_CHECK(tel.output_peak <= ceiling + 1e-12);
        for (double s : blk.samples()) {
            assert_hygienic(s, -ceiling - 1e-12, ceiling + 1e-12);
        }
        const auto post = dm::MeterDetector::measure_block(blk);
        ISO_CHECK(post.true_peak <= ceiling + 1e-9);
    }
}

} // namespace

int main() {
    test_block_roundtrip_and_pan_energy();
    test_strip_solo_and_pre_post_sends();
    test_strip_polarity_and_db_roundtrip();
    test_automation_curves_and_render();
    test_meter_and_limiter_ceiling();
    test_bus_diamond_dag_and_atomic_cycle();

    test_hostile_cwe20_non_finite_ftz_and_enums();
    test_hostile_cwe369_cwe190_cwe400_cwe681();
    test_hostile_cycles_aliasing_atomic_and_boundaries();
    test_hostile_limiter_all_lookaheads();

    test_pbt_pan_mixer_automation_limiter();
    return ISO_TEST_RESULT();
}

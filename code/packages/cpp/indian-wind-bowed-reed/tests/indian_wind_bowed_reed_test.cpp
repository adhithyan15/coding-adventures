// indian_wind_bowed_reed_test.cpp — Comprehensive C++17 tests for IND03
// (hostile inputs, Zero-CVE, Rule-of-5 + volatile-zero destructors,
// exact-allocation boundaries, sustained 8..384 kHz oscillation, physical
// accuracy, and SplitMix64 PBT).

#include "indian_wind_bowed_reed.hpp"
#include "iso_test.h"

#include <array>
#include <cfloat>
#include <cstdint>
#include <cstring>
#include <limits>
#include <utility>
#include <vector>

namespace ind = ca::indian_wind_bowed_reed;

namespace {

constexpr double TEST_PI = 3.14159265358979323846264338327950288;

double bits_to_double(std::uint64_t bits) noexcept {
    double d = 0.0;
    std::memcpy(&d, &bits, sizeof(d));
    return d;
}

std::uint64_t double_to_bits(double d) noexcept {
    std::uint64_t bits = 0u;
    std::memcpy(&bits, &d, sizeof(bits));
    return bits;
}

std::uint32_t float_to_bits(float f) noexcept {
    std::uint32_t bits = 0u;
    std::memcpy(&bits, &f, sizeof(bits));
    return bits;
}

double test_abs(double x) noexcept { return x < 0.0 ? -x : x; }

double test_sqrt(double x) noexcept {
    if (x <= 0.0) return 0.0;
    double s = x, f = 1.0;
    while (s < 0.25) { s *= 4.0; f *= 0.5; }
    while (s >= 4.0) { s *= 0.25; f *= 2.0; }
    double g = s >= 1.0 ? s : 1.0;
    for (int i = 0; i < 16; ++i) g = 0.5 * (g + s / g);
    return g * f;
}

void test_sincos(double x, double& so, double& co) noexcept {
    ind::detail::d_sincos(x, so, co);
}

double test_log2(double x) noexcept {
    return ind::detail::d_log2(x);
}

void assert_audio_hygienic(const std::vector<double>& buf) {
    constexpr std::uint64_t neg_zero_bits = UINT64_C(0x8000000000000000);
    for (double s : buf) {
        bool finite = ind::detail::d_isfinite(s);
        ISO_CHECK(finite);
        if (finite) {
            ISO_CHECK(s >= -1.0 && s <= 1.0);
            ISO_CHECK(s == 0.0 || test_abs(s) >= ind::SUBNORMAL_THRESHOLD);
            ISO_CHECK(double_to_bits(s) != neg_zero_bits);
        }
    }
}

double dft_magnitude_at(const std::vector<double>& samples, double freq_hz, double sr) noexcept {
    double re = 0.0, im = 0.0;
    double step = 2.0 * TEST_PI * freq_hz / sr;
    for (std::size_t i = 0u; i < samples.size(); ++i) {
        double s_ang = 0.0, c_ang = 1.0;
        test_sincos(step * static_cast<double>(i), s_ang, c_ang);
        re += samples[i] * c_ang;
        im -= samples[i] * s_ang;
    }
    return test_sqrt(re * re + im * im) / static_cast<double>(samples.size());
}

std::pair<double, double> peak_freq_in_band(const std::vector<double>& samples, double sr,
                                            double f_min, double f_max, std::size_t steps) noexcept {
    double best_f = f_min;
    double best_mag = -1.0;
    for (std::size_t i = 0u; i <= steps; ++i) {
        double f = f_min + (f_max - f_min) * (static_cast<double>(i) / static_cast<double>(steps));
        double mag = dft_magnitude_at(samples, f, sr);
        if (mag > best_mag) {
            best_mag = mag;
            best_f = f;
        }
    }
    return {best_f, best_mag};
}

std::uint64_t rng_bounded(ind::SplitMix64& rng, std::uint64_t n) noexcept {
    std::uint64_t threshold = (0u - n) % n;
    for (;;) {
        std::uint64_t x = rng.next_u64();
        if (x >= threshold) return x % n;
    }
}

template <typename Fn>
bool throws_error(Fn&& fn, ind::Error expected) {
    try {
        fn();
        return false;
    } catch (const ind::InstrumentError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
}

void test_constants_and_splitmix_golden() {
    volatile double v_min_sr = ind::MIN_SAMPLE_RATE_HZ;
    volatile double v_max_sr = ind::MAX_SAMPLE_RATE_HZ;
    volatile double v_min_f = ind::MIN_FREQ_HZ;
    volatile double v_max_f = ind::MAX_FREQ_HZ;
    volatile double v_ftz = ind::SUBNORMAL_THRESHOLD;
    volatile double v_pole = ind::MAX_POLE_RADIUS;
    volatile double v_k = ind::MAX_BRIDGE_COUPLING;

    ISO_CHECK(v_min_sr == 8000.0);
    ISO_CHECK(v_max_sr == 384000.0);
    ISO_CHECK(v_min_f == 20.0);
    ISO_CHECK(v_max_f == 20000.0);
    ISO_CHECK_EQ_UINT(ind::MAX_TARAF_STRINGS, 36u);
    ISO_CHECK_EQ_UINT(ind::MAX_VOICES, 32u);
    ISO_CHECK_EQ_UINT(ind::MAX_BLOCK_SAMPLES, 4096u);
    ISO_CHECK_EQ_UINT(ind::MAX_FORMANTS, 16u);
    ISO_CHECK_EQ_UINT(ind::MAX_MAIN_STRINGS, 3u);
    ISO_CHECK_EQ_UINT(ind::MAX_DRONE_STOPS, 4u);
    ISO_CHECK_EQ_UINT(ind::MAX_DELAY_SAMPLES, 24576u);
    ISO_CHECK(v_ftz == 1.0e-30);
    ISO_CHECK(v_pole == 0.9999);
    ISO_CHECK(v_k == 0.98);

    ind::SplitMix64 rng(0u);
    ISO_CHECK(rng.next_u64() == UINT64_C(16294208416658607535));
    ISO_CHECK(rng.next_u64() == UINT64_C(7960286522194355700));
    ISO_CHECK(rng.next_u64() == UINT64_C(487617019471545679));

    ISO_CHECK(test_abs(ind::cents_to_ratio(1200.0) - 2.0) < 1e-12);
    ISO_CHECK(test_abs(ind::cents_to_ratio(-1200.0) - 0.5) < 1e-12);
}

void test_hostile_non_finites_subnormals_and_bounds() {
    const std::array<double, 3> non_finites = {{
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    }};
    const double tiny = 1.0e-35;
    const double neg_zero = bits_to_double(UINT64_C(0x8000000000000000));

    for (double bad : non_finites) {
        ISO_CHECK(throws_error([&]() { (void)ind::flush_denormal(bad); }, ind::Error::NonFiniteOutput));
        ISO_CHECK(throws_error([&]() { (void)ind::safe_soft_clip(bad); }, ind::Error::NonFiniteOutput));
        ISO_CHECK(throws_error([&]() { (void)ind::clamp_derived_freq_hz(bad, 48000.0); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { (void)ind::clamp_derived_freq_hz(440.0, bad); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { (void)ind::validate_sample_rate(bad); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { (void)ind::validate_pole_radius("p", bad); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { (void)ind::validate_bridge_coupling("k", bad); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { (void)ind::narrow_f32(bad); }, ind::Error::NonFiniteInput));

        auto b_cfg = ind::BansuriConfig::default_for(48000.0);
        b_cfg.breath_pressure = bad;
        ISO_CHECK(throws_error([&]() { ind::Bansuri b(b_cfg); }, ind::Error::NonFiniteInput));

        auto s_cfg = ind::ShehnaiConfig::default_for(48000.0);
        s_cfg.reed_stiffness = bad;
        ISO_CHECK(throws_error([&]() { ind::Shehnai s(s_cfg); }, ind::Error::NonFiniteInput));

        auto h_cfg = ind::HarmoniumConfig::default_for(48000.0);
        h_cfg.bellows_capacity = bad;
        ISO_CHECK(throws_error([&]() { ind::Harmonium h(h_cfg); }, ind::Error::NonFiniteInput));

        auto sar_cfg = ind::SarangiConfig::default_for(48000.0);
        sar_cfg.bow_force = bad;
        ISO_CHECK(throws_error([&]() { ind::Sarangi sar(sar_cfg); }, ind::Error::NonFiniteInput));
    }

    ISO_CHECK(throws_error([&]() { (void)ind::narrow_f32(DBL_MAX); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::narrow_f32(-DBL_MAX); }, ind::Error::OutOfRange));
    ISO_CHECK_EQ_UINT(float_to_bits(ind::narrow_f32(neg_zero)), 0u);
    ISO_CHECK_EQ_UINT(float_to_bits(ind::narrow_f32(1.0e-42)), 0u);

    ISO_CHECK(throws_error([&]() { (void)ind::validate_sample_rate(0.0); }, ind::Error::ZeroDivision));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_sample_rate(tiny); }, ind::Error::SubnormalInput));

    auto b_cfg = ind::BansuriConfig::default_for(48000.0);
    b_cfg.base_freq_hz = tiny;
    ISO_CHECK(throws_error([&]() { (void)b_cfg.validate(); }, ind::Error::SubnormalInput));

    auto s_cfg = ind::ShehnaiConfig::default_for(48000.0);
    s_cfg.reed_stiffness = tiny;
    ISO_CHECK(throws_error([&]() { (void)s_cfg.validate(); }, ind::Error::SubnormalInput));

    ind::FormantSpec f_bad{tiny, 100.0, 1.0};
    ISO_CHECK(throws_error([&]() { (void)f_bad.validate(48000.0); }, ind::Error::SubnormalInput));

    auto canon_b = ind::BansuriConfig::default_for(48000.0);
    canon_b.breath_pressure = neg_zero;
    canon_b.breath_noise_level = tiny;
    canon_b.bore_damping = neg_zero;
    canon_b.meend_glide_seconds = tiny;
    canon_b.gamaka_rate_hz = neg_zero;
    canon_b.gamaka_depth_cents = tiny;
    auto out_b = canon_b.validate();
    ISO_CHECK(double_to_bits(out_b.breath_pressure) == 0u);
    ISO_CHECK(double_to_bits(out_b.breath_noise_level) == 0u);
    ISO_CHECK(double_to_bits(out_b.bore_damping) == 0u);
    ISO_CHECK(double_to_bits(out_b.meend_glide_seconds) == 0u);
    ISO_CHECK(double_to_bits(out_b.gamaka_rate_hz) == 0u);
    ISO_CHECK(double_to_bits(out_b.gamaka_depth_cents) == 0u);

    auto canon_sar = ind::SarangiConfig::default_for(48000.0);
    canon_sar.bow_velocity = neg_zero;
    canon_sar.bridge_coupling = tiny;
    canon_sar.taraf_strings[0].coupling = -tiny;
    auto out_sar = canon_sar.validate();
    ISO_CHECK(double_to_bits(out_sar.bow_velocity) == 0u);
    ISO_CHECK(double_to_bits(out_sar.bridge_coupling) == 0u);
    ISO_CHECK(double_to_bits(out_sar.taraf_strings[0].coupling) == 0u);

    ISO_CHECK(throws_error([&]() { (void)ind::validate_sample_rate(7999.99); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_sample_rate(384000.01); }, ind::Error::OutOfRange));
    ISO_CHECK(ind::validate_sample_rate(8000.0) == 8000.0);
    ISO_CHECK(ind::validate_sample_rate(384000.0) == 384000.0);

    ISO_CHECK(throws_error([&]() { (void)ind::validate_pole_radius("p", 1.0); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_pole_radius("p", -1.0); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_pole_radius("p", ind::MAX_POLE_RADIUS + 0.00005); },
                           ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_bridge_coupling("k", 1.0); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_bridge_coupling("k", -1.0); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_error([&]() { (void)ind::validate_bridge_coupling("k", ind::MAX_BRIDGE_COUPLING + 0.001); },
                           ind::Error::OutOfRange));

    std::vector<ind::FormantSpec> too_many_f(ind::MAX_FORMANTS + 1u, ind::FormantSpec{400.0, 100.0, 1.0});
    ISO_CHECK(throws_error([&]() { ind::FormantBank fb(too_many_f, 48000.0); }, ind::Error::LimitExceeded));

    auto sar_cfg = ind::SarangiConfig::default_for(48000.0);
    sar_cfg.taraf_strings.assign(ind::MAX_TARAF_STRINGS + 1u, ind::TarafStringConfig{261.63, 0.1, 0.5});
    ISO_CHECK(throws_error([&]() { ind::Sarangi sar(sar_cfg); }, ind::Error::LimitExceeded));

    auto h_cfg = ind::HarmoniumConfig::default_for(48000.0);
    h_cfg.tuning = static_cast<ind::TuningSystem>(99);
    ISO_CHECK(throws_error([&]() { ind::Harmonium h(h_cfg); }, ind::Error::OutOfRange));
    h_cfg = ind::HarmoniumConfig::default_for(48000.0);
    h_cfg.reed_mode = static_cast<ind::ReedBankMode>(99);
    ISO_CHECK(throws_error([&]() { ind::Harmonium h(h_cfg); }, ind::Error::OutOfRange));

    ISO_CHECK(ind::clamp_derived_freq_hz(50000.0, 8000.0) == 3600.0);
    ISO_CHECK(ind::clamp_derived_freq_hz(2.0, 8000.0) == ind::MIN_FREQ_HZ);
    ISO_CHECK(ind::clamp_derived_freq_hz(50000.0, 192000.0) == ind::MAX_FREQ_HZ);
}

void test_exact_allocation_boundaries_and_rule_of_5() {
    ind::Bansuri b(ind::BansuriConfig::default_for(48000.0));
    ind::Shehnai s(ind::ShehnaiConfig::default_for(48000.0));
    ind::Harmonium h(ind::HarmoniumConfig::default_for(48000.0));
    ind::Sarangi sar(ind::SarangiConfig::default_for(48000.0));

    std::vector<double> exact_1_out(1u, 0.0);
    std::vector<ind::FormantSpec> exact_1_spec(1u, ind::FormantSpec{600.0, 100.0, 1.0});
    std::vector<ind::TarafStringConfig> exact_1_taraf(1u, ind::TarafStringConfig{261.63, 0.1, 0.7});
    std::vector<double> oversized(ind::MAX_BLOCK_SAMPLES + 1u, 0.0);

    ind::FormantBank fb(exact_1_spec.data(), 1u, 48000.0);
    ISO_CHECK_EQ_UINT(fb.len(), 1u);
    ISO_CHECK(throws_error([&]() {
        ind::FormantBank bad_fb(exact_1_spec.data(), ind::MAX_FORMANTS + 1u, 48000.0);
    }, ind::Error::LimitExceeded));

    sar.set_taraf_strings(exact_1_taraf.data(), 1u);
    ISO_CHECK_EQ_UINT(sar.taraf_count(), 1u);
    ISO_CHECK(throws_error([&]() {
        sar.set_taraf_strings(exact_1_taraf.data(), ind::MAX_TARAF_STRINGS + 1u);
    }, ind::Error::LimitExceeded));
    ISO_CHECK_EQ_UINT(sar.taraf_count(), 1u);

    b.render_block(exact_1_out);
    s.render_block(exact_1_out);
    h.render_block(exact_1_out);
    sar.render_block(exact_1_out);

    ISO_CHECK(throws_error([&]() { b.render_block(nullptr, 0u); }, ind::Error::NullPointer));
    ISO_CHECK(throws_error([&]() { b.render_block(exact_1_out.data(), ind::MAX_BLOCK_SAMPLES + 1u); },
                           ind::Error::LimitExceeded));
    ISO_CHECK(throws_error([&]() { s.render_block(oversized); }, ind::Error::LimitExceeded));
    ISO_CHECK(throws_error([&]() { h.render_block(oversized); }, ind::Error::LimitExceeded));
    ISO_CHECK(throws_error([&]() { sar.render_block(oversized); }, ind::Error::LimitExceeded));

    // Rule-of-5 copy & move parity
    ind::Bansuri b_copy = b;
    ISO_CHECK(b_copy == b);
    ind::Bansuri b_moved = std::move(b_copy);
    ISO_CHECK(b_moved == b);

    ind::Shehnai s_copy = s;
    ISO_CHECK(s_copy == s);
    ind::Shehnai s_moved = std::move(s_copy);
    ISO_CHECK(s_moved == s);

    ind::Harmonium h_copy = h;
    ISO_CHECK(h_copy == h);
    ind::Harmonium h_moved = std::move(h_copy);
    ISO_CHECK(h_moved == h);

    ind::Sarangi sar_copy = sar;
    ISO_CHECK(sar_copy == sar);
    ind::Sarangi sar_moved = std::move(sar_copy);
    ISO_CHECK(sar_moved == sar);
}

void test_transactional_rollback_and_dc_filters() {
    double nan_v = std::numeric_limits<double>::quiet_NaN();
    double inf_v = std::numeric_limits<double>::infinity();
    std::vector<double> out1(256u, 0.0);
    std::vector<double> out2(256u, 0.0);

    {
        auto cfg = ind::BansuriConfig::default_for(48000.0);
        ind::Bansuri b1(cfg), b2(cfg);
        ISO_CHECK(throws_error([&]() { b1.set_breath_pressure(nan_v); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { b1.set_target_frequency(50000.0); }, ind::Error::OutOfRange));
        ISO_CHECK(throws_error([&]() { b1.set_meend_cents(10000.0); }, ind::Error::OutOfRange));
        ISO_CHECK(throws_error([&]() { b1.set_gamaka(-1.0, 10.0); }, ind::Error::OutOfRange));
        ISO_CHECK(throws_error([&]() { b1.trigger_murki(10.0, 1.0e-35); }, ind::Error::SubnormalInput));
        ISO_CHECK(b1 == b2);
        b1.render_block(out1);
        b2.render_block(out2);
        ISO_CHECK(out1 == out2);
    }

    {
        auto cfg = ind::HarmoniumConfig::default_for(48000.0);
        ind::Harmonium h1(cfg), h2(cfg);
        h1.pump_bellows(0.9);
        h2.pump_bellows(0.9);
        ISO_CHECK(throws_error([&]() { h1.note_on(22u, 0, 0.8); }, ind::Error::OutOfRange));
        ISO_CHECK(throws_error([&]() { h1.note_on(0u, 0, inf_v); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { h1.set_reed_bank(ind::ReedBankMode::Triple, 100.0, true); },
                               ind::Error::OutOfRange));
        ISO_CHECK(throws_error([&]() { h1.set_drone_stop(ind::MAX_DRONE_STOPS, ind::DroneStop{true, 0u, 0, 0.5}); },
                               ind::Error::InvalidVoiceIndex));
        ISO_CHECK(h1 == h2);
        h1.render_block(out1);
        h2.render_block(out2);
        ISO_CHECK(out1 == out2);
    }

    {
        auto cfg = ind::SarangiConfig::default_for(48000.0);
        ind::Sarangi s1(cfg), s2(cfg);
        ISO_CHECK(throws_error([&]() { s1.select_main_string(3u); }, ind::Error::InvalidVoiceIndex));
        ISO_CHECK(throws_error([&]() { s1.set_bow(0.5, nan_v); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_error([&]() { s1.set_bridge_coupling(1.0); }, ind::Error::OutOfRange));
        std::vector<ind::TarafStringConfig> too_many(ind::MAX_TARAF_STRINGS + 1u,
                                                     ind::TarafStringConfig{220.0, 0.1, 0.5});
        ISO_CHECK(throws_error([&]() { s1.set_taraf_strings(too_many); }, ind::Error::LimitExceeded));
        ISO_CHECK(s1 == s2);
        s1.render_block(out1);
        s2.render_block(out2);
        ISO_CHECK(out1 == out2);
    }

    ind::OnePoleLoss loss(0.9);
    double y = 0.0;
    for (int i = 0; i < 500; ++i) y = loss.process(0.5);
    ISO_CHECK(test_abs(y - 0.5) < 1e-10);

    ind::FormantFilter formant(ind::FormantSpec{1000.0, 120.0, 1.5}, 48000.0);
    ISO_CHECK(formant.pole_radius() < 1.0);
    double fy = 0.0;
    for (int i = 0; i < 6000; ++i) fy = formant.process(0.5);
    ISO_CHECK(test_abs(fy) < 1e-12);

    ind::DcBlocker dc(0.995);
    ind::FormantBank bank({ind::FormantSpec{1000.0, 120.0, 1.5}}, 48000.0);
    ISO_CHECK(throws_error([&]() { (void)loss.process(nan_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)loss.process(inf_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)dc.process(nan_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)dc.process(inf_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)formant.process(nan_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)formant.process(inf_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)bank.process(nan_v); }, ind::Error::NonFiniteInput));
    ISO_CHECK(throws_error([&]() { (void)bank.process(inf_v); }, ind::Error::NonFiniteInput));
}

void test_instruments_musical_and_physical_behavior() {
    std::vector<double> buf1(1024u, 0.0);
    std::vector<double> buf2(1024u, 0.0);

    // 1. Bansuri
    {
        ind::Bansuri b1(ind::BansuriConfig::default_for(48000.0));
        b1.render_block(buf1);
        assert_audio_hygienic(buf1);
        double e = 0.0;
        for (double s : buf1) e += s * s;
        ISO_CHECK(e > 0.1);
        b1.set_meend_cents(200.0);
        b1.trigger_murki(150.0, 0.04);
        b1.render_block(buf1);
        assert_audio_hygienic(buf1);
        double target = b1.target_frequency_hz();
        ISO_CHECK(target > 360.0 && target < 380.0);
    }

    // 2. Shehnai
    {
        ind::Shehnai s(ind::ShehnaiConfig::default_for(48000.0));
        ISO_CHECK_EQ_UINT(s.formant_count(), 4u);
        std::vector<double> sb(2048u, 0.0);
        s.render_block(sb);
        s.render_block(sb);
        assert_audio_hygienic(sb);
        double e = 0.0;
        for (double v : sb) e += v * v;
        ISO_CHECK(e > 0.1);
        s.set_target_frequency(392.0);
        s.set_gamaka(7.0, 25.0);
        s.render_block(sb);
        assert_audio_hygienic(sb);
    }

    // 3. Harmonium
    {
        ind::Harmonium h(ind::HarmoniumConfig::default_for(48000.0));
        double f_shruti = h.tuning_freq_hz(7u, 0);
        h.set_tuning(ind::TuningSystem::TwelveTet);
        double f_tet = h.tuning_freq_hz(4u, 0);
        ISO_CHECK(test_abs(f_shruti * 4.0 / 5.0 - 261.6255653005986) < 1e-6);
        ISO_CHECK(test_abs(f_tet - f_shruti) > 1.5);

        h.set_tuning(ind::TuningSystem::Shruti22);
        h.pump_bellows(1.0);
        h.note_on(0u, 0, 0.9);
        h.note_on(13u, 0, 0.8);
        h.set_drone_stop(0u, ind::DroneStop{true, 0u, -1, 0.5});
        std::vector<double> b1(512u, 0.0), b2(ind::MAX_BLOCK_SAMPLES, 0.0);
        h.render_block(b1);
        assert_audio_hygienic(b1);
        double p1 = h.bellows_pressure();
        ISO_CHECK(p1 > 0.5 && p1 < 1.0);
        for (int i = 0; i < 20; ++i) {
            h.render_block(b2);
            assert_audio_hygienic(b2);
        }
        ISO_CHECK(h.bellows_pressure() < p1 * 0.4);

        h.reset();
        h.set_pump_rate(2.0);
        h.pump_bellows(1.0);
        for (std::int8_t oct = -1; oct <= 1; ++oct) {
            for (std::uint8_t deg = 0u; deg < 22u; ++deg) {
                h.note_on(deg, oct, 0.8);
            }
        }
        ISO_CHECK_EQ_UINT(h.active_voice_count(), ind::MAX_VOICES);

        h.reset();
        h.pump_bellows(1.0);
        h.note_on(7u, 0, 0.8);
        h.note_on(21u, 0, 0.9);
        h.set_drone_stop(0u, ind::DroneStop{true, 21u, 0, 0.8});
        h.set_drone_stop(1u, ind::DroneStop{true, 7u, 0, 0.6});
        h.set_tuning(ind::TuningSystem::TwelveTet);
        ISO_CHECK_EQ_UINT(h.active_voice_count(), 1u);
        ISO_CHECK(!h.drone_stop(0u).enabled && h.drone_stop(0u).degree < 12u);
        ISO_CHECK(h.drone_stop(1u).enabled && h.drone_stop(1u).degree == 7u);
    }

    // 4. Sarangi
    {
        auto cfg = ind::SarangiConfig::default_for(48000.0);
        cfg.gamaka_depth_cents = 0.0;
        cfg.taraf_strings = {
            ind::TarafStringConfig{cfg.main_string_freqs_hz[0], 0.05, 0.85},
            ind::TarafStringConfig{371.0, 0.05, 0.85}
        };
        ind::Sarangi sar(cfg);
        std::vector<double> sb(2048u, 0.0);
        double match_acc = 0.0, mismatch_acc = 0.0;
        for (int iter = 0; iter < 16; ++iter) {
            for (std::size_t i = 0u; i < sb.size(); ++i) {
                sb[i] = sar.process_sample();
                if (iter >= 12) {
                    match_acc += sar.taraf_wave_amplitude(0u);
                    mismatch_acc += sar.taraf_wave_amplitude(1u);
                }
            }
            assert_audio_hygienic(sb);
        }
        ISO_CHECK(match_acc > mismatch_acc * 4.0);

        sar.set_bow(0.0, 0.0);
        std::vector<double> tail_a(2048u, 0.0), tail_b(2048u, 0.0);
        sar.render_block(tail_a);
        for (int i = 0; i < 8; ++i) sar.render_block(tail_b);
        double rms_a = 0.0, rms_b = 0.0;
        for (double v : tail_a) rms_a += v * v;
        for (double v : tail_b) rms_b += v * v;
        ISO_CHECK(rms_b < rms_a);
    }
}

void test_sustained_oscillation_8_to_384_khz() {
    const std::array<double, 6> rates = {{8000.0, 44100.0, 48000.0, 96000.0, 192000.0, 384000.0}};
    std::vector<double> tmp(ind::MAX_BLOCK_SAMPLES, 0.0);

    for (double sr : rates) {
        std::size_t warmup_samples = static_cast<std::size_t>(sr * 0.55);
        std::size_t measure_blocks = (sr > 96000.0) ? 4u : 1u;
        std::size_t measure_len = ind::MAX_BLOCK_SAMPLES * measure_blocks;
        std::vector<double> meas(measure_len, 0.0);

        // 1. Bansuri
        {
            auto b_cfg = ind::BansuriConfig::default_for(sr);
            b_cfg.breath_noise_level = 0.0;
            b_cfg.gamaka_depth_cents = 0.0;
            double target = b_cfg.base_freq_hz;
            ind::Bansuri b(b_cfg);

            std::size_t rem = warmup_samples;
            while (rem > 0u) {
                std::size_t n = rem < ind::MAX_BLOCK_SAMPLES ? rem : ind::MAX_BLOCK_SAMPLES;
                b.render_block(tmp.data(), n);
                rem -= n;
            }
            for (std::size_t i = 0u; i < measure_blocks; ++i) {
                b.render_block(meas.data() + i * ind::MAX_BLOCK_SAMPLES, ind::MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas);
            double sum_sq = 0.0;
            for (double v : meas) sum_sq += v * v;
            double rms = test_sqrt(sum_sq / static_cast<double>(measure_len));
            ISO_CHECK(rms > 0.05);
            auto pk = peak_freq_in_band(meas, sr, target * 0.7, target * 1.3, 120u);
            double cents = test_abs(1200.0 * test_log2(pk.first / target));
            ISO_CHECK(cents <= 30.0);
        }

        // 2. Shehnai
        {
            auto s_cfg = ind::ShehnaiConfig::default_for(sr);
            s_cfg.gamaka_depth_cents = 0.0;
            double target = s_cfg.base_freq_hz;
            ind::Shehnai s(s_cfg);

            std::size_t rem = warmup_samples;
            while (rem > 0u) {
                std::size_t n = rem < ind::MAX_BLOCK_SAMPLES ? rem : ind::MAX_BLOCK_SAMPLES;
                s.render_block(tmp.data(), n);
                rem -= n;
            }
            for (std::size_t i = 0u; i < measure_blocks; ++i) {
                s.render_block(meas.data() + i * ind::MAX_BLOCK_SAMPLES, ind::MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas);
            double sum_sq = 0.0;
            for (double v : meas) sum_sq += v * v;
            double rms = test_sqrt(sum_sq / static_cast<double>(measure_len));
            ISO_CHECK(rms > 0.05);
            auto pk = peak_freq_in_band(meas, sr, target * 0.7, target * 1.3, 120u);
            double cents = test_abs(1200.0 * test_log2(pk.first / target));
            ISO_CHECK(cents <= 30.0);
        }

        // 3. Sarangi
        {
            auto sar_cfg = ind::SarangiConfig::default_for(sr);
            sar_cfg.gamaka_depth_cents = 0.0;
            double f0 = sar_cfg.main_string_freqs_hz[0];
            ind::Sarangi sar(sar_cfg);

            std::size_t rem = warmup_samples;
            while (rem > 0u) {
                std::size_t n = rem < ind::MAX_BLOCK_SAMPLES ? rem : ind::MAX_BLOCK_SAMPLES;
                sar.render_block(tmp.data(), n);
                rem -= n;
            }
            for (std::size_t i = 0u; i < measure_blocks; ++i) {
                sar.render_block(meas.data() + i * ind::MAX_BLOCK_SAMPLES, ind::MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas);
            double sum_sq = 0.0;
            for (double v : meas) sum_sq += v * v;
            double rms = test_sqrt(sum_sq / static_cast<double>(measure_len));
            ISO_CHECK(rms > 0.01);
            double mag_f0 = dft_magnitude_at(meas, f0, sr);
            double mag_2f0 = dft_magnitude_at(meas, 2.0 * f0, sr);
            ISO_CHECK(mag_f0 > mag_2f0);
            auto pk = peak_freq_in_band(meas, sr, f0 * 0.7, f0 * 1.3, 120u);
            double cents = test_abs(1200.0 * test_log2(pk.first / f0));
            ISO_CHECK(cents <= 25.0);
        }

        // 4. Harmonium
        {
            auto h_cfg = ind::HarmoniumConfig::default_for(sr);
            double f0 = h_cfg.sa_freq_hz;
            ind::Harmonium h(h_cfg);
            h.set_pump_rate(2.0);
            h.pump_bellows(1.0);
            h.note_on(0u, 0, 0.9);

            std::size_t rem = warmup_samples;
            while (rem > 0u) {
                std::size_t n = rem < ind::MAX_BLOCK_SAMPLES ? rem : ind::MAX_BLOCK_SAMPLES;
                h.render_block(tmp.data(), n);
                rem -= n;
            }
            for (std::size_t i = 0u; i < measure_blocks; ++i) {
                h.render_block(meas.data() + i * ind::MAX_BLOCK_SAMPLES, ind::MAX_BLOCK_SAMPLES);
            }
            assert_audio_hygienic(meas);
            double sum_sq = 0.0;
            for (double v : meas) sum_sq += v * v;
            double rms = test_sqrt(sum_sq / static_cast<double>(measure_len));
            ISO_CHECK(rms > 0.05);
            auto pk = peak_freq_in_band(meas, sr, f0 * 0.7, f0 * 1.3, 120u);
            double cents = test_abs(1200.0 * test_log2(pk.first / f0));
            ISO_CHECK(cents <= 30.0);
        }
    }
}

void test_pbt_randomized_instruments() {
    const std::array<double, 6> sample_rates = {{8000.0, 22050.0, 44100.0, 48000.0, 96000.0, 192000.0}};
    ind::SplitMix64 rng(UINT64_C(0x13D0000100020003));
    std::vector<double> buf1(256u, 0.0), buf2(256u, 0.0);

    for (int iter = 0; iter < 25; ++iter) {
        double sr = sample_rates[rng_bounded(rng, 6u)];
        double max_f = (sr * 0.35 < 2000.0) ? (sr * 0.35) : 2000.0;
        double freq = 110.0 + rng.next_unit_f64() * (max_f - 110.0);
        double bend = (rng.next_unit_f64() - 0.5) * 800.0;

        auto b_cfg = ind::BansuriConfig::default_for(sr);
        b_cfg.base_freq_hz = freq;
        b_cfg.breath_pressure = 0.2 + rng.next_unit_f64() * 1.1;
        b_cfg.breath_noise_level = rng.next_unit_f64() * 0.25;
        b_cfg.bore_damping = rng.next_unit_f64() * 0.9;
        b_cfg.seed = rng.next_u64();
        ind::Bansuri b1(b_cfg), b2(b_cfg);
        b1.set_meend_cents(bend);
        b2.set_meend_cents(bend);
        b1.render_block(buf1);
        b2.render_block(buf2);
        ISO_CHECK(buf1 == buf2);
        assert_audio_hygienic(buf1);

        auto s_cfg = ind::ShehnaiConfig::default_for(sr);
        s_cfg.base_freq_hz = freq;
        s_cfg.breath_pressure = 0.3 + rng.next_unit_f64() * 1.0;
        s_cfg.reed_stiffness = 0.1 + rng.next_unit_f64() * 0.8;
        s_cfg.nasal_mix = rng.next_unit_f64();
        s_cfg.seed = rng.next_u64();
        ind::Shehnai s1(s_cfg), s2(s_cfg);
        s1.set_meend_cents(bend * 0.75);
        s2.set_meend_cents(bend * 0.75);
        s1.render_block(buf1);
        s2.render_block(buf2);
        ISO_CHECK(buf1 == buf2);
        assert_audio_hygienic(buf1);
    }

    std::vector<double> hb(512u, 0.0), early(2048u, 0.0), late(2048u, 0.0);
    for (int iter = 0; iter < 20; ++iter) {
        double sr = 16000.0 + rng.next_unit_f64() * 80000.0;
        auto h_cfg = ind::HarmoniumConfig::default_for(sr);
        h_cfg.tuning = (rng_bounded(rng, 2u) == 0u) ? ind::TuningSystem::Shruti22 : ind::TuningSystem::TwelveTet;
        h_cfg.reed_mode = static_cast<ind::ReedBankMode>(rng_bounded(rng, 3u));
        h_cfg.reed_detune_cents = rng.next_unit_f64() * 15.0;
        h_cfg.octave_coupler = (rng_bounded(rng, 2u) == 1u);
        ind::Harmonium h(h_cfg);
        h.set_pump_rate(rng.next_unit_f64() * 2.5);
        h.pump_bellows(0.3 + rng.next_unit_f64() * 0.9);
        std::size_t notes = 1u + static_cast<std::size_t>(rng_bounded(rng, 40u));
        for (std::size_t i = 0u; i < notes; ++i) {
            std::uint8_t max_deg = (h_cfg.tuning == ind::TuningSystem::Shruti22) ? 22u : 12u;
            std::uint8_t deg = static_cast<std::uint8_t>(rng_bounded(rng, max_deg));
            std::int8_t oct = static_cast<std::int8_t>(static_cast<int>(rng_bounded(rng, 3u)) - 1);
            double vel = 0.1 + rng.next_unit_f64() * 0.9;
            h.note_on(deg, oct, vel);
            ISO_CHECK(h.active_voice_count() <= ind::MAX_VOICES);
        }
        h.render_block(hb);
        assert_audio_hygienic(hb);

        auto sar_cfg = ind::SarangiConfig::default_for(sr);
        std::size_t n_taraf = static_cast<std::size_t>(rng_bounded(rng, ind::MAX_TARAF_STRINGS + 1u));
        double max_tf = (sr * 0.40 < 4000.0) ? (sr * 0.40) : 4000.0;
        sar_cfg.taraf_strings.clear();
        for (std::size_t i = 0u; i < n_taraf; ++i) {
            sar_cfg.taraf_strings.push_back(ind::TarafStringConfig{
                80.0 + rng.next_unit_f64() * (max_tf - 80.0),
                0.02 + rng.next_unit_f64() * 0.5,
                (rng.next_unit_f64() * 2.0 - 1.0) * 0.95
            });
        }
        sar_cfg.bow_force = 0.2 + rng.next_unit_f64() * 1.4;
        sar_cfg.bow_velocity = (rng.next_unit_f64() * 2.0 - 1.0) * 1.2;
        sar_cfg.bridge_coupling = rng.next_unit_f64() * 0.95;
        ind::Sarangi sar(sar_cfg);
        ISO_CHECK_EQ_UINT(sar.taraf_count(), n_taraf);
        sar.render_block(buf1);
        assert_audio_hygienic(buf1);

        sar.set_bow(0.0, 0.0);
        sar.render_block(buf1);
        sar.render_block(early);
        assert_audio_hygienic(early);
        for (int i = 0; i < 16; ++i) {
            sar.render_block(late);
            assert_audio_hygienic(late);
        }
        double e_early = 0.0, e_late = 0.0;
        for (double v : early) e_early += v * v;
        for (double v : late) e_late += v * v;
        ISO_CHECK(e_late <= e_early + 1e-12);
    }
}

} // namespace

int main() {
    test_constants_and_splitmix_golden();
    test_hostile_non_finites_subnormals_and_bounds();
    test_exact_allocation_boundaries_and_rule_of_5();
    test_transactional_rollback_and_dc_filters();
    test_instruments_musical_and_physical_behavior();
    test_sustained_oscillation_8_to_384_khz();
    test_pbt_randomized_instruments();
    return ISO_TEST_RESULT();
}

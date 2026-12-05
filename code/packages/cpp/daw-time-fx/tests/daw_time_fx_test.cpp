// daw_time_fx_test.cpp — unit, invariant, hostile-input (CWE-20/119/125/190/
// 369/400/401/415/416/476/674/681/787), exact-length heap boundary, and
// SplitMix64 PBT tests for cpp/daw-time-fx (pure ISO C++17).
#include "daw_time_fx.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <vector>

namespace fx = ca::daw_time_fx;

namespace {

constexpr double TEST_PI = 3.14159265358979323846264338327950288;

double td_abs(double x) noexcept { return x < 0.0 ? -x : x; }

std::uint64_t dbl_to_bits(double x) noexcept {
    std::uint64_t u = 0u;
    std::memcpy(&u, &x, sizeof(u));
    return u;
}

std::uint32_t f32_to_bits(float x) noexcept {
    std::uint32_t u = 0u;
    std::memcpy(&u, &x, sizeof(u));
    return u;
}

bool td_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

bool td_is_subnormal_hw(double x) noexcept {
    std::uint64_t u = dbl_to_bits(x);
    std::uint64_t exp_bits = (u >> 52u) & 0x7FFu;
    std::uint64_t frac_bits = u & UINT64_C(0x000FFFFFFFFFFFFF);
    return exp_bits == 0u && frac_bits != 0u;
}

double test_sin(double x) noexcept {
    constexpr double TWO_PI = 6.28318530717958647693;
    constexpr double INV_PIO2 = 0.63661977236758134308;
    constexpr double PIO2_HI = 1.57079632673412561417;
    constexpr double PIO2_LO = 6.07710050650619224932e-11;
    if (td_abs(x) > 1e6) {
        std::int64_t turns = static_cast<std::int64_t>(x / TWO_PI);
        x -= static_cast<double>(turns) * TWO_PI;
    }
    double q_raw = x * INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    double z = r * r;
    double s = r * (1.0 - z / 6.0 * (1.0 - z / 20.0 * (1.0 - z / 42.0 *
        (1.0 - z / 72.0 * (1.0 - z / 110.0 * (1.0 - z / 156.0))))));
    double c = 1.0 - 0.5 * z * (1.0 - z / 12.0 * (1.0 - z / 30.0 *
        (1.0 - z / 56.0 * (1.0 - z / 90.0 * (1.0 - z / 132.0)))));
    int quad = static_cast<int>(q & 3);
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0:  return s;
        case 1:  return c;
        case 2:  return -s;
        default: return -c;
    }
}

std::size_t gcd_sz(std::size_t a, std::size_t b) noexcept {
    while (b != 0u) {
        std::size_t t = a % b;
        a = b;
        b = t;
    }
    return a;
}

void check_hygienic(double v) {
    ISO_CHECK(td_isfinite(v));
    ISO_CHECK(v == 0.0 || td_abs(v) >= fx::SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(-0.0));
}

template <typename F>
bool throws_err(fx::Error expected, F&& fn) {
    try {
        fn();
    } catch (const fx::TimeFxError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

struct SplitMix64 {
    std::uint64_t state;
    explicit SplitMix64(std::uint64_t seed) : state(seed) {}

    std::uint64_t next_u64() noexcept {
        state += UINT64_C(0x9E3779B97F4A7C15);
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
        return z ^ (z >> 31);
    }

    std::uint64_t bounded(std::uint64_t n) noexcept {
        std::uint64_t threshold = (0u - n) % n;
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

// ================================================================== //
// Unit Tests                                                         //
// ================================================================== //

void test_tape_delay_stereo_ping_pong_and_decay() {
    const double sr = 1000.0;
    fx::TapeDelayConfig cfg{};
    cfg.mode = fx::DelayMode::Stereo;
    cfg.delay_seconds = 0.01;
    cfg.right_delay_seconds = 0.02;
    cfg.feedback = 0.5;
    cfg.damping_hz = 450.0;
    cfg.wow_flutter_rate_hz = 0.0;
    cfg.wow_flutter_depth_ms = 0.0;
    cfg.saturation_drive = 0.0;
    cfg.mix = 1.0;

    fx::TapeDelay stereo(sr, 2u, cfg);
    ISO_CHECK_EQ_DBL(stereo.sample_rate_hz(), sr, 1e-12);
    ISO_CHECK_EQ_UINT(stereo.channels(), 2u);

    std::vector<std::vector<double>> buf(2u, std::vector<double>(64u, 0.0));
    buf[0][0] = 1.0;
    stereo.process_block(buf);
    ISO_CHECK_EQ_DBL(buf[0][10], 1.0, 1e-12);
    for (double s : buf[1]) {
        ISO_CHECK_EQ_DBL(s, 0.0, 0.0);
    }

    fx::TapeDelayConfig pcfg = cfg;
    pcfg.mode = fx::DelayMode::PingPong;
    pcfg.right_delay_seconds = std::nullopt;
    fx::TapeDelay ping(sr, 2u, pcfg);
    std::vector<std::vector<double>> pbuf(2u, std::vector<double>(64u, 0.0));
    pbuf[0][0] = 1.0;
    ping.process_block(pbuf);
    ISO_CHECK_EQ_DBL(pbuf[0][10], 1.0, 1e-12);
    ISO_CHECK(td_abs(pbuf[1][20]) > 0.1);

    fx::TapeDelayConfig dcfg{};
    dcfg.mode = fx::DelayMode::PingPong;
    dcfg.delay_seconds = 0.01;
    dcfg.feedback = 0.995;
    dcfg.wow_flutter_depth_ms = 0.0;
    dcfg.saturation_drive = 1.0;
    dcfg.mix = 1.0;
    fx::TapeDelay decay(48000.0, 2u, dcfg);
    std::vector<std::vector<double>> dbuf(2u, std::vector<double>(512u, 0.0));
    dbuf[0][0] = 0.9;
    dbuf[1][0] = -0.7;
    decay.process_block(dbuf);
    double prev_e = decay.total_energy_sq();
    ISO_CHECK(prev_e > 0.0);

    for (std::size_t iter = 0u; iter < 8u; ++iter) {
        std::vector<std::vector<double>> z(2u, std::vector<double>(512u, 0.0));
        decay.process_block(z);
        double next_e = decay.total_energy_sq();
        ISO_CHECK(next_e <= prev_e);
        prev_e = next_e;
    }

    dcfg.delay_seconds = 0.05;
    decay.set_config(dcfg);
    decay.reset();
    ISO_CHECK_EQ_DBL(decay.total_energy_sq(), 0.0, 0.0);
}

void test_through_zero_flanger_and_cancel() {
    const double sr = 48000.0;
    fx::ThroughZeroFlangerConfig cfg{};
    cfg.center_delay_ms = 2.0;
    cfg.depth_ms = 1.5;
    cfg.rate_hz = 10.0;
    cfg.feedback = 0.0;
    cfg.phase_spread = 0.0;
    cfg.invert = true;
    cfg.mix = 1.0;

    fx::ThroughZeroFlanger flanger(sr, 2u, cfg);
    bool saw_neg = false;
    bool saw_pos = false;
    std::vector<std::vector<double>> buf(2u, std::vector<double>(256u, 0.5));
    for (std::size_t iter = 0u; iter < 30u; ++iter) {
        std::fill(buf[0].begin(), buf[0].end(), 0.5);
        std::fill(buf[1].begin(), buf[1].end(), 0.5);
        flanger.process_block(buf);
        double rel = flanger.current_relative_delay_samples(0u);
        if (rel < -1.0) saw_neg = true;
        if (rel > 1.0) saw_pos = true;
    }
    ISO_CHECK(saw_neg && saw_pos);

    cfg.depth_ms = 0.0;
    cfg.rate_hz = 0.0;
    fx::ThroughZeroFlanger cancel(sr, 1u, cfg);
    std::vector<std::vector<double>> sig(1u, std::vector<double>(512u, 0.0));
    for (std::size_t i = 0u; i < 512u; ++i) {
        sig[0][i] = test_sin(2.0 * TEST_PI * 440.0 * static_cast<double>(i) / sr);
    }
    cancel.process_block(sig);
    for (double s : sig[0]) {
        ISO_CHECK_EQ_DBL(s, 0.0, 0.0);
    }
}

void test_chorus_and_phaser_clean() {
    const double sr = 48000.0;
    fx::Chorus chorus(sr, 2u);
    fx::Phaser phaser(sr, 2u);
    std::vector<std::vector<double>> buf(2u, std::vector<double>(512u, 0.0));
    for (std::size_t i = 0u; i < 512u; ++i) {
        double v = 0.5 * test_sin(2.0 * TEST_PI * 330.0 * static_cast<double>(i) / sr);
        buf[0][i] = v;
        buf[1][i] = v;
    }
    chorus.process_block(buf);
    phaser.process_block(buf);
    for (std::size_t c = 0u; c < 2u; ++c) {
        for (double s : buf[c]) {
            check_hygienic(s);
        }
    }
}

void test_fdn_reverb_primes_and_lyapunov_decay() {
    for (fx::FdnMatrix m : { fx::FdnMatrix::Hadamard, fx::FdnMatrix::Householder }) {
        fx::FdnReverbConfig cfg{};
        cfg.matrix = m;
        cfg.rt60_seconds = 1.5;
        cfg.room_size = 1.0;
        cfg.pre_delay_ms = 0.0;
        cfg.mix = 1.0;
        fx::FdnReverb rev(48000.0, 2u, cfg);

        auto lens = rev.delay_lengths();
        auto gains = rev.line_gains();
        for (std::size_t i = 0u; i < fx::FDN_CHANNELS; ++i) {
            for (std::size_t j = i + 1u; j < fx::FDN_CHANNELS; ++j) {
                ISO_CHECK(lens[i] != lens[j]);
                ISO_CHECK_EQ_UINT(gcd_sz(lens[i], lens[j]), 1u);
            }
            ISO_CHECK(gains[i] < 1.0 && (gains[i] == 0.0 || gains[i] >= fx::SUBNORMAL_THRESHOLD));
        }

        std::vector<std::vector<double>> imp(2u, std::vector<double>(256u, 0.0));
        imp[0][0] = 1.0;
        imp[1][0] = -0.5;
        rev.process_block(imp);

        double prev_v = rev.tank_energy();
        ISO_CHECK(prev_v > 0.0);
        for (std::size_t iter = 0u; iter < 32u; ++iter) {
            std::vector<std::vector<double>> z(2u, std::vector<double>(128u, 0.0));
            rev.process_block(z);
            double next_v = rev.tank_energy();
            ISO_CHECK(next_v <= prev_v + 1e-12);
            prev_v = next_v;
        }
        ISO_CHECK(prev_v < 1.0);
    }
}

// ================================================================== //
// Hostile Input, Zero-CVE & Boundary Tests                           //
// ================================================================== //

void test_hostile_cwe_20_369_400_enum_and_nulls() {
    const double non_finites[3] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    };

    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::narrow_f32(static_cast<double>(FLT_MAX) * 2.0);
    }));
    ISO_CHECK_EQ_DBL(static_cast<double>(fx::narrow_f32(1.5)), 1.5, 1e-6);
    ISO_CHECK(f32_to_bits(fx::narrow_f32(-0.0)) == f32_to_bits(0.0f));
    ISO_CHECK(f32_to_bits(fx::narrow_f32(1.0e-42)) == f32_to_bits(0.0f));
    ISO_CHECK(f32_to_bits(fx::narrow_f32(-1.0e-42)) == f32_to_bits(0.0f));

    for (double bad : non_finites) {
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { fx::narrow_f32(bad); }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteOutput, [&] { fx::flush_denormal(bad); }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] {
            fx::seconds_to_samples_checked("delay", bad, 48000.0);
        }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { fx::TapeDelay(bad, 2u); }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] {
            fx::TapeDelayConfig c{}; c.delay_seconds = bad;
            fx::TapeDelay(48000.0, 2u, c);
        }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] {
            fx::ChorusConfig c{}; c.depth_ms = bad;
            fx::Chorus(48000.0, 2u, c);
        }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] {
            fx::ThroughZeroFlangerConfig c{}; c.center_delay_ms = bad;
            fx::ThroughZeroFlanger(48000.0, 2u, c);
        }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] {
            fx::PhaserConfig c{}; c.min_freq_hz = bad;
            fx::Phaser(48000.0, 2u, c);
        }));
        ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] {
            fx::FdnReverbConfig c{}; c.rt60_seconds = bad;
            fx::FdnReverb(48000.0, 2u, c);
        }));
    }

    // Invalid enum domains
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::TapeDelayConfig c{};
        c.mode = static_cast<fx::DelayMode>(99);
        fx::TapeDelay(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::FdnReverbConfig c{};
        c.matrix = static_cast<fx::FdnMatrix>(42);
        fx::FdnReverb(48000.0, 2u, c);
    }));

    // CWE-369 zero division / dimension + bounds before FTZ
    ISO_CHECK(throws_err(fx::Error::ZeroDivision, [] { fx::TapeDelay(0.0, 2u); }));
    ISO_CHECK(throws_err(fx::Error::ZeroDimension, [] { fx::TapeDelay(48000.0, 0u); }));
    ISO_CHECK(throws_err(fx::Error::ZeroDivision, [] {
        fx::TapeDelayConfig c{}; c.damping_hz = 0.0;
        fx::TapeDelay(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::ZeroDimension, [] {
        fx::ChorusConfig c{}; c.voices = 0u;
        fx::Chorus(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::ZeroDimension, [] {
        fx::PhaserConfig c{}; c.stages = 0u;
        fx::Phaser(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::ZeroDivision, [] {
        fx::PhaserConfig c{}; c.min_freq_hz = 0.0;
        fx::Phaser(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::PhaserConfig c{}; c.min_freq_hz = 1.0e-309; c.max_freq_hz = 1000.0;
        fx::Phaser(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::ZeroDivision, [] {
        fx::FdnReverbConfig c{}; c.rt60_seconds = 0.0;
        fx::FdnReverb(48000.0, 2u, c);
    }));

    // CWE-400 limits
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::TapeDelay(fx::MAX_SAMPLE_RATE_HZ + 1.0, 2u);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [] {
        fx::TapeDelay(48000.0, fx::MAX_CHANNELS + 1u);
    }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [] {
        fx::TapeDelayConfig c{}; c.mode = fx::DelayMode::PingPong;
        fx::TapeDelay(48000.0, 1u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::TapeDelayConfig c{}; c.delay_seconds = fx::MAX_DELAY_SECONDS + 0.01;
        fx::TapeDelay(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::TapeDelayConfig c{}; c.feedback = fx::MAX_FEEDBACK + 0.001;
        fx::TapeDelay(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::TapeDelayConfig c{}; c.feedback = -fx::MAX_FEEDBACK - 0.001;
        fx::TapeDelay(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [] {
        fx::ChorusConfig c{}; c.voices = fx::MAX_VOICES + 1u;
        fx::Chorus(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::ThroughZeroFlangerConfig c{}; c.center_delay_ms = 2.0; c.depth_ms = 2.5;
        fx::ThroughZeroFlanger(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [] {
        fx::PhaserConfig c{}; c.stages = fx::MAX_STAGES + 1u;
        fx::Phaser(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::PhaserConfig c{}; c.max_freq_hz = 48000.0 * fx::NYQUIST_GUARD_RATIO;
        fx::Phaser(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::PhaserConfig c{}; c.min_freq_hz = 3000.0; c.max_freq_hz = 1000.0;
        fx::Phaser(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::FdnReverbConfig c{}; c.rt60_seconds = fx::MAX_RT60_SECONDS + 1.0;
        fx::FdnReverb(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::FdnReverbConfig c{}; c.room_size = fx::MAX_ROOM_SIZE + 0.1;
        fx::FdnReverb(48000.0, 2u, c);
    }));
    ISO_CHECK(throws_err(fx::Error::OutOfRange, [] {
        fx::FdnReverbConfig c{}; c.pre_delay_ms = fx::MAX_PRE_DELAY_MS + 1.0;
        fx::FdnReverb(48000.0, 2u, c);
    }));

    // Oversized block (> MAX_BLOCK_FRAMES) rejected atomically
    fx::Phaser phaser(48000.0, 1u);
    std::vector<std::vector<double>> huge(1u, std::vector<double>(fx::MAX_BLOCK_FRAMES + 1u, 0.0));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] { phaser.process_block(huge); }));
}

void test_hostile_aliasing_and_exact_heap_boundaries() {
    fx::TapeDelay td(48000.0, 2u);
    fx::Chorus ch(48000.0, 2u);
    fx::ThroughZeroFlanger fl(48000.0, 2u);
    fx::Phaser ph(48000.0, 2u);
    fx::FdnReverb rv(48000.0, 2u);

    // Null pointer rejection
    ISO_CHECK(throws_err(fx::Error::NullPointer, [&] { td.process_block(nullptr, 2u, 4u); }));
    double* null_ch[2] = { nullptr, nullptr };
    ISO_CHECK(throws_err(fx::Error::NullPointer, [&] { td.process_block(null_ch, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(null_ch, 1u, 4u); }));

    // Aliased ch[0] == ch[1] and partial overlap rejection
    double* exact = static_cast<double*>(std::malloc(8u * sizeof(double)));
    ISO_CHECK(exact != nullptr);
    for (std::size_t i = 0u; i < 8u; ++i) exact[i] = 0.25 * static_cast<double>(i);
    double* aliased[2] = { exact, exact };
    double* overlapping[2] = { exact, exact + 2u };

    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(aliased, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { ch.process_block(aliased, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { fl.process_block(aliased, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { ph.process_block(aliased, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { rv.process_block(aliased, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(overlapping, 2u, 4u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { rv.process_block(overlapping, 2u, 4u); }));

    overlapping[1] = exact + 4u;
    td.process_block(overlapping, 2u, 4u);
    std::free(exact);

    // Exact-length 0-byte and 7-sample malloc boundary checks
    void* z0 = std::malloc(0u);
    void* z1 = std::malloc(0u);
    double* zptrs[2] = { static_cast<double*>(z0), static_cast<double*>(z1) };
    td.process_block(zptrs, 2u, 0u);
    td.process_block(null_ch, 2u, 0u);
    ch.process_block(zptrs, 2u, 0u);
    fl.process_block(zptrs, 2u, 0u);
    ph.process_block(zptrs, 2u, 0u);
    rv.process_block(zptrs, 2u, 0u);
    std::free(z0);
    std::free(z1);

    double* l7 = static_cast<double*>(std::malloc(7u * sizeof(double)));
    double* r7 = static_cast<double*>(std::malloc(7u * sizeof(double)));
    ISO_CHECK(l7 != nullptr && r7 != nullptr);
    for (std::size_t i = 0u; i < 7u; ++i) {
        l7[i] = 0.1 * static_cast<double>(i);
        r7[i] = -0.1 * static_cast<double>(i);
    }
    double* ptrs7[2] = { l7, r7 };
    td.process_block(ptrs7, 2u, 7u);
    ch.process_block(ptrs7, 2u, 7u);
    fl.process_block(ptrs7, 2u, 7u);
    ph.process_block(ptrs7, 2u, 7u);
    rv.process_block(ptrs7, 2u, 7u);
    for (std::size_t i = 0u; i < 7u; ++i) {
        check_hygienic(l7[i]);
        check_hygienic(r7[i]);
    }
    std::free(l7);
    std::free(r7);

    // Exact 1-element heap & std::vector structural-before-scan boundary checks
    double* one_l = static_cast<double*>(std::malloc(1u * sizeof(double)));
    double* one_r = static_cast<double*>(std::malloc(1u * sizeof(double)));
    double** exact_ptrs1 = static_cast<double**>(std::malloc(1u * sizeof(double*)));
    ISO_CHECK(one_l != nullptr && one_r != nullptr && exact_ptrs1 != nullptr);
    one_l[0] = 0.0;
    one_r[0] = 0.0;
    exact_ptrs1[0] = one_l;
    double* one_ptrs[2] = { one_l, one_r };

    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(exact_ptrs1, 1u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { ch.process_block(exact_ptrs1, 1u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { fl.process_block(exact_ptrs1, 1u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { ph.process_block(exact_ptrs1, 1u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { rv.process_block(exact_ptrs1, 1u, 64u); }));

    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(exact_ptrs1, 3u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { ch.process_block(exact_ptrs1, 3u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { fl.process_block(exact_ptrs1, 3u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { ph.process_block(exact_ptrs1, 3u, 64u); }));
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { rv.process_block(exact_ptrs1, 3u, 64u); }));

    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] {
        td.process_block(one_ptrs, 2u, fx::MAX_BLOCK_FRAMES + 1u);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] {
        ch.process_block(one_ptrs, 2u, fx::MAX_BLOCK_FRAMES + 1u);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] {
        fl.process_block(one_ptrs, 2u, fx::MAX_BLOCK_FRAMES + 1u);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] {
        ph.process_block(one_ptrs, 2u, fx::MAX_BLOCK_FRAMES + 1u);
    }));
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] {
        rv.process_block(one_ptrs, 2u, fx::MAX_BLOCK_FRAMES + 1u);
    }));

    std::vector<double*> vec_ptrs1 = { one_l };
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(vec_ptrs1, 64u); }));
    std::vector<double*> vec_ptrs2 = { one_l, one_r };
    ISO_CHECK(throws_err(fx::Error::LimitExceeded, [&] {
        td.process_block(vec_ptrs2, fx::MAX_BLOCK_FRAMES + 1u);
    }));
    std::vector<std::vector<double>> vec_ch1 = { { 0.0 } };
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { td.process_block(vec_ch1); }));
    std::vector<std::vector<double>> vec_mismatch = { { 0.0, 0.0 }, { 0.0 } };
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { rv.process_block(vec_mismatch); }));

    std::free(exact_ptrs1);
    std::free(one_l);
    std::free(one_r);
}

void test_hostile_cwe_190_681_extreme_finite_and_ftz() {
    ISO_CHECK(throws_err(fx::Error::CheckedOverflow, [] {
        fx::seconds_to_samples_checked("huge", 1.0e305, 384000.0);
    }));

    const double sr = 48000.0;
    fx::TapeDelay delay(sr, 2u);
    std::vector<std::vector<double>> sub = {
        { -0.0, 1.0e-35, -1.0e-320, 0.0 },
        { 1.0e-31, -1.0e-40, -0.0, 0.0 }
    };
    delay.process_block(sub);
    for (const auto& ch : sub) {
        for (double s : ch) {
            ISO_CHECK(dbl_to_bits(s) == dbl_to_bits(0.0));
        }
    }

    fx::TapeDelayConfig dcfg{};
    dcfg.mode = fx::DelayMode::PingPong;
    dcfg.delay_seconds = 0.001;
    dcfg.feedback = 0.995;
    dcfg.saturation_drive = 1.0;
    dcfg.mix = 0.5;
    fx::TapeDelay d_sat(sr, 2u, dcfg);
    std::vector<std::vector<double>> tb = {
        { DBL_MAX, -DBL_MAX, 1.0e250, -1.0e155 },
        { -DBL_MAX, DBL_MAX, -1.0e250, 1.0e155 }
    };
    d_sat.process_block(tb);
    for (const auto& c : tb) for (double s : c) ISO_CHECK(td_isfinite(s));

    fx::ChorusConfig ccfg{};
    ccfg.voices = fx::MAX_VOICES;
    ccfg.feedback = 0.0;
    ccfg.mix = 0.5;
    fx::Chorus ch(sr, 2u, ccfg);
    std::vector<std::vector<double>> cb = {
        { DBL_MAX, -DBL_MAX, 1.0e250, 0.0 },
        { -DBL_MAX, DBL_MAX, -1.0e250, 0.0 }
    };
    ch.process_block(cb);
    for (const auto& c : cb) for (double s : c) ISO_CHECK(td_isfinite(s));

    fx::ThroughZeroFlangerConfig fcfg{};
    fcfg.feedback = 0.0;
    fcfg.mix = 0.7;
    fx::ThroughZeroFlanger fl(sr, 2u, fcfg);
    std::vector<std::vector<double>> fb = {
        { DBL_MAX, -DBL_MAX, 1.0e250, 0.0 },
        { -DBL_MAX, DBL_MAX, -1.0e250, 0.0 }
    };
    fl.process_block(fb);
    for (const auto& c : fb) for (double s : c) ISO_CHECK(td_isfinite(s));

    fx::PhaserConfig pcfg{};
    pcfg.stages = fx::MAX_STAGES;
    pcfg.feedback = 0.995;
    fx::Phaser ph(sr, 2u, pcfg);
    std::vector<std::vector<double>> pb = {
        { 1.0e155, -1.0e155, 1.0e250, -1.0e250 },
        { -1.0e155, 1.0e155, -1.0e250, 1.0e250 }
    };
    ph.process_block(pb);
    for (const auto& c : pb) for (double s : c) ISO_CHECK(td_isfinite(s));

    fx::FdnReverbConfig rcfg{};
    rcfg.matrix = fx::FdnMatrix::Householder;
    fx::FdnReverb rv(sr, 2u, rcfg);
    std::vector<std::vector<double>> rb = {
        { 1.0e155, -1.0e155, 1.0e250, -1.0e250 },
        { -1.0e155, 1.0e155, -1.0e250, 1.0e250 }
    };
    rv.process_block(rb);
    for (const auto& c : rb) for (double s : c) ISO_CHECK(td_isfinite(s));
}

void test_hostile_transactional_atomicity_and_regressions() {
    const double sr = 48000.0;
    const double nan_val = std::numeric_limits<double>::quiet_NaN();
    std::vector<std::vector<double>> bad_blk = {
        { 0.25, 0.5, 0.75, 1.0 },
        { 0.25, 0.5, 0.75, nan_val }
    };

    fx::TapeDelay td(sr, 2u);
    fx::TapeDelay td_orig = td;
    ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { td.process_block(bad_blk); }));
    ISO_CHECK(bad_blk[0] == (std::vector<double>{ 0.25, 0.5, 0.75, 1.0 }));
    ISO_CHECK(td == td_orig);

    fx::Chorus ch(sr, 2u);
    fx::Chorus ch_orig = ch;
    ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { ch.process_block(bad_blk); }));
    ISO_CHECK(ch == ch_orig);

    fx::ThroughZeroFlanger fl(sr, 2u);
    fx::ThroughZeroFlanger fl_orig = fl;
    ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { fl.process_block(bad_blk); }));
    ISO_CHECK(fl == fl_orig);

    fx::Phaser ph(sr, 2u);
    fx::Phaser ph_orig = ph;
    ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { ph.process_block(bad_blk); }));
    ISO_CHECK(ph == ph_orig);

    fx::FdnReverb rv(sr, 2u);
    fx::FdnReverb rv_orig = rv;
    ISO_CHECK(throws_err(fx::Error::NonFiniteInput, [&] { rv.process_block(bad_blk); }));
    ISO_CHECK(rv == rv_orig);

    std::vector<std::vector<double>> mismatch = {
        { 0.25, 0.5, 0.75, 1.0 },
        { 0.25, 0.5 }
    };
    ISO_CHECK(throws_err(fx::Error::ShapeMismatch, [&] { rv.process_block(mismatch); }));
    ISO_CHECK(rv == rv_orig);

    // Mid-block NonFiniteOutput rollback + subsequent matching block
    fx::TapeDelayConfig lc{};
    lc.delay_seconds = 0.002;
    lc.feedback = 0.995;
    lc.damping_hz = 450.0;
    lc.wow_flutter_depth_ms = 0.0;
    lc.saturation_drive = 0.0;
    lc.mix = 1.0;
    fx::TapeDelay lin(1000.0, 1u, lc);
    std::vector<std::vector<double>> seed = { { 0.1, 0.2, 0.3, 0.4 } };
    lin.process_block(seed);
    fx::TapeDelay snap = lin;

    std::vector<std::vector<double>> ov = { { 0.25, DBL_MAX, DBL_MAX, DBL_MAX, DBL_MAX, DBL_MAX } };
    std::vector<std::vector<double>> ov_orig = ov;
    try {
        lin.process_block(ov);
    } catch (const fx::TimeFxError& e) {
        ISO_CHECK(e.code() == fx::Error::NonFiniteOutput);
        ISO_CHECK(ov == ov_orig);
        ISO_CHECK(lin == snap);
    }
    std::vector<std::vector<double>> a = { { 0.1, -0.2, 0.3, -0.4 } };
    std::vector<std::vector<double>> b = a;
    lin.process_block(a);
    snap.process_block(b);
    ISO_CHECK(a == b);

    // Full MAX_DELAY_SECONDS PingPong decay + empty block no-op
    fx::TapeDelayConfig pc{};
    pc.mode = fx::DelayMode::PingPong;
    pc.delay_seconds = 0.005;
    pc.feedback = 0.995;
    pc.wow_flutter_depth_ms = 0.0;
    pc.saturation_drive = 0.0;
    pc.mix = 1.0;
    fx::TapeDelay d_ping = fx::TapeDelay::with_max_delay(48000.0, 2u, fx::MAX_DELAY_SECONDS, pc);
    std::vector<std::vector<double>> empty(2u);
    d_ping.process_block(empty);
    std::vector<std::vector<double>> imp = { { 1.0 }, { 0.0 } };
    d_ping.process_block(imp);
    double initial_e = d_ping.total_energy_sq();
    std::vector<std::vector<double>> z48k(2u, std::vector<double>(48000u, 0.0));
    d_ping.process_block(z48k);
    ISO_CHECK(d_ping.total_energy_sq() < initial_e);

    // Energy clamp & sub-FTZ flush + FdnReverb low-SR line_gains
    fx::TapeDelay dh(48000.0, 1u);
    std::vector<std::vector<double>> xh = { { 1.0e200 } };
    dh.process_block(xh);
    ISO_CHECK(td_isfinite(dh.total_energy_sq()) && dh.total_energy_sq() <= DBL_MAX);

    fx::TapeDelay dt(48000.0, 1u);
    std::vector<std::vector<double>> xt = { { 1.0e-20 } };
    dt.process_block(xt);
    ISO_CHECK(dbl_to_bits(dt.total_energy_sq()) == dbl_to_bits(0.0));

    fx::FdnReverbConfig rc0{};
    rc0.pre_delay_ms = 0.0;
    fx::FdnReverb rh(48000.0, 1u, rc0);
    std::vector<std::vector<double>> rxh = { { 1.0e200 } };
    rh.process_block(rxh);
    ISO_CHECK(td_isfinite(rh.tank_energy()) && rh.tank_energy() <= DBL_MAX);

    fx::FdnReverb rt(48000.0, 1u, rc0);
    std::vector<std::vector<double>> rxt = { { 1.0e-20 } };
    rt.process_block(rxt);
    ISO_CHECK(dbl_to_bits(rt.tank_energy()) == dbl_to_bits(0.0));

    for (double rt60 : { 0.05, 0.185 }) {
        fx::FdnReverbConfig lrc{};
        lrc.rt60_seconds = rt60;
        fx::FdnReverb rlow(1.0, 2u, lrc);
        for (double g : rlow.line_gains()) {
            ISO_CHECK(g >= 0.0 && g < 1.0);
            ISO_CHECK(g == 0.0 || g >= fx::SUBNORMAL_THRESHOLD);
            ISO_CHECK(!td_is_subnormal_hw(g));
        }
    }

    // Flanger current_relative_delay_samples FTZ and -0.0 canonicalization
    {
        fx::ThroughZeroFlangerConfig fz{};
        fz.depth_ms = 0.0;
        fz.phase_spread = 0.8;
        fx::ThroughZeroFlanger flz(48000.0, 3u, fz);
        for (std::size_t c = 0u; c < 3u; ++c) {
            double rel = flz.current_relative_delay_samples(c);
            ISO_CHECK(dbl_to_bits(rel) == dbl_to_bits(0.0));
        }

        fz.depth_ms = 1.0e-30;
        fx::ThroughZeroFlanger flsub(1.0, 3u, fz);
        for (std::size_t c = 0u; c < 3u; ++c) {
            double rel = flsub.current_relative_delay_samples(c);
            check_hygienic(rel);
            ISO_CHECK(dbl_to_bits(rel) == dbl_to_bits(0.0));
        }
    }
}

// ================================================================== //
// SplitMix64 Property-Based Tests                                    //
// ================================================================== //

void test_pbt_suite() {
    // 1. TapeDelay PBT
    {
        SplitMix64 rng(UINT64_C(0xDA06000100020003));
        for (std::size_t iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            bool ping_pong = rng.bounded(2u) == 1u;
            std::size_t ch = ping_pong ? 2u : (1u + static_cast<std::size_t>(rng.bounded(3u)));
            fx::TapeDelayConfig cfg{};
            cfg.mode = ping_pong ? fx::DelayMode::PingPong : fx::DelayMode::Stereo;
            cfg.delay_seconds = 0.002 + rng.unit() * 0.04;
            if (rng.bounded(2u) == 1u) {
                cfg.right_delay_seconds = 0.002 + rng.unit() * 0.04;
            }
            cfg.feedback = std::max(-0.995, std::min(0.995, rng.bipolar() * 0.995));
            cfg.damping_hz = 200.0 + rng.unit() * (0.45 * sr - 200.0);
            cfg.wow_flutter_rate_hz = rng.unit() * 10.0;
            cfg.wow_flutter_depth_ms = rng.unit() * 5.0;
            cfg.saturation_drive = rng.unit() * 4.0;
            cfg.mix = rng.unit();
            fx::TapeDelay td(sr, ch, cfg);

            std::size_t frames = 64u + static_cast<std::size_t>(rng.bounded(128u));
            std::vector<std::vector<double>> buf(ch, std::vector<double>(frames));
            for (auto& c : buf) for (double& s : c) s = rng.bipolar() * 2.0;
            td.process_block(buf);
            for (const auto& c : buf) for (double s : c) check_hygienic(s);
        }
    }

    // 2. Chorus PBT
    {
        SplitMix64 rng(UINT64_C(0xDA06111122223333));
        for (std::size_t iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
            fx::ChorusConfig cfg{};
            cfg.voices = 1u + static_cast<std::size_t>(rng.bounded(fx::MAX_VOICES));
            cfg.rate_hz = rng.unit() * 12.0;
            cfg.base_delay_ms = 0.5 + rng.unit() * 25.0;
            cfg.depth_ms = rng.unit() * 15.0;
            cfg.phase_spread = rng.unit();
            cfg.feedback = rng.bipolar() * 0.9;
            cfg.mix = rng.unit();
            fx::Chorus chorus(sr, ch, cfg);

            std::size_t frames = 64u + static_cast<std::size_t>(rng.bounded(128u));
            std::vector<std::vector<double>> buf(ch, std::vector<double>(frames));
            for (auto& c : buf) for (double& s : c) s = rng.bipolar();
            chorus.process_block(buf);
            for (const auto& c : buf) for (double s : c) check_hygienic(s);
        }
    }

    // 3. ThroughZeroFlanger PBT
    {
        SplitMix64 rng(UINT64_C(0xDA06444455556666));
        for (std::size_t iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
            double center_ms = 0.5 + rng.unit() * 20.0;
            double depth_ms = rng.unit() * center_ms;
            fx::ThroughZeroFlangerConfig cfg{};
            cfg.center_delay_ms = center_ms;
            cfg.depth_ms = depth_ms;
            cfg.rate_hz = rng.unit() * 10.0;
            cfg.feedback = rng.bipolar() * 0.95;
            cfg.phase_spread = rng.unit();
            cfg.invert = rng.bounded(2u) == 1u;
            cfg.mix = rng.unit();
            fx::ThroughZeroFlanger fl(sr, ch, cfg);

            std::size_t frames = 64u + static_cast<std::size_t>(rng.bounded(128u));
            std::vector<std::vector<double>> buf(ch, std::vector<double>(frames));
            for (auto& c : buf) for (double& s : c) s = rng.bipolar();
            fl.process_block(buf);
            for (const auto& c : buf) for (double s : c) check_hygienic(s);
            double max_rel = depth_ms * 0.001 * sr + 1.0e-9;
            for (std::size_t c = 0u; c < ch; ++c) {
                ISO_CHECK(td_abs(fl.current_relative_delay_samples(c)) <= max_rel);
            }
        }
    }

    // 4. Phaser PBT
    {
        SplitMix64 rng(UINT64_C(0xDA06777788889999));
        for (std::size_t iter = 0u; iter < 40u; ++iter) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
            double f_a = 20.0 + rng.unit() * (0.45 * sr - 20.0);
            double f_b = 20.0 + rng.unit() * (0.45 * sr - 20.0);
            fx::PhaserConfig cfg{};
            cfg.stages = 1u + static_cast<std::size_t>(rng.bounded(fx::MAX_STAGES));
            cfg.min_freq_hz = f_a < f_b ? f_a : f_b;
            cfg.max_freq_hz = f_a > f_b ? f_a : f_b;
            cfg.rate_hz = rng.unit() * 12.0;
            cfg.feedback = rng.bipolar() * 0.995;
            cfg.phase_spread = rng.unit();
            cfg.mix = rng.unit();
            fx::Phaser ph(sr, ch, cfg);

            std::vector<std::vector<double>> buf(ch, std::vector<double>(256u));
            for (auto& c : buf) for (double& s : c) s = rng.bipolar();
            ph.process_block(buf);
            for (const auto& c : buf) {
                for (double s : c) {
                    check_hygienic(s);
                    ISO_CHECK(td_abs(s) < 500.0);
                }
            }
        }
    }

    // 5. FdnReverb PBT
    {
        SplitMix64 rng(UINT64_C(0xDA06AAAABBBBCCCC));
        for (std::size_t iter = 0u; iter < 30u; ++iter) {
            double sr = 8000.0 + rng.unit() * 88000.0;
            std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
            fx::FdnReverbConfig cfg{};
            cfg.matrix = (rng.bounded(2u) == 0u) ? fx::FdnMatrix::Hadamard : fx::FdnMatrix::Householder;
            cfg.rt60_seconds = 0.1 + rng.unit() * 8.0;
            cfg.room_size = 0.25 + rng.unit() * 1.25;
            cfg.damping_hz = 300.0 + rng.unit() * (0.45 * sr - 300.0);
            cfg.pre_delay_ms = rng.unit() * 25.0;
            cfg.mix = rng.unit();
            fx::FdnReverb rev(sr, ch, cfg);

            auto lens = rev.delay_lengths();
            auto gains = rev.line_gains();
            for (std::size_t i = 0u; i < fx::FDN_CHANNELS; ++i) {
                for (std::size_t j = i + 1u; j < fx::FDN_CHANNELS; ++j) {
                    ISO_CHECK(lens[i] != lens[j]);
                    ISO_CHECK_EQ_UINT(gcd_sz(lens[i], lens[j]), 1u);
                }
                ISO_CHECK(gains[i] < 1.0 && (gains[i] == 0.0 || gains[i] >= fx::SUBNORMAL_THRESHOLD));
            }

            std::vector<std::vector<double>> buf(ch, std::vector<double>(128u));
            for (auto& c : buf) for (double& s : c) s = rng.bipolar();
            rev.process_block(buf);
            for (const auto& c : buf) for (double s : c) check_hygienic(s);

            std::size_t flush_frames = static_cast<std::size_t>(25.0 * 0.001 * sr + 1.0) + 16u;
            std::vector<std::vector<double>> flush(ch, std::vector<double>(flush_frames, 0.0));
            rev.process_block(flush);

            double prev_e = rev.tank_energy();
            for (std::size_t i = 0u; i < 6u; ++i) {
                std::vector<std::vector<double>> zeros(ch, std::vector<double>(128u, 0.0));
                rev.process_block(zeros);
                double next_e = rev.tank_energy();
                ISO_CHECK(next_e <= prev_e + 1.0e-11);
                prev_e = next_e;
            }
        }
    }
}

} // namespace

int main() {
    test_tape_delay_stereo_ping_pong_and_decay();
    test_through_zero_flanger_and_cancel();
    test_chorus_and_phaser_clean();
    test_fdn_reverb_primes_and_lyapunov_decay();
    test_hostile_cwe_20_369_400_enum_and_nulls();
    test_hostile_aliasing_and_exact_heap_boundaries();
    test_hostile_cwe_190_681_extreme_finite_and_ftz();
    test_hostile_transactional_atomicity_and_regressions();
    test_pbt_suite();
    return ISO_TEST_RESULT();
}

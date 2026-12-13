// indian_plucked_drone_test.cpp — unit, invariant, hostile-input (CWE-20/119/125/
// 190/369/400/401/415/416/476/674/681/787/908), exact-size std::vector boundary,
// Rule-of-5, and SplitMix64 PBT tests for cpp/indian-plucked-drone (pure ISO C++17).
#include "indian_plucked_drone.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <utility>
#include <vector>

namespace ipd = ca::indian_plucked_drone;

namespace {

constexpr double TEST_PI = 3.14159265358979323846264338327950288;

double t_abs(double x) noexcept { return x < 0.0 ? -x : x; }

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

double bits_to_dbl(std::uint64_t u) noexcept {
    double d = 0.0;
    std::memcpy(&d, &u, sizeof(d));
    return d;
}

bool t_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

double t_sin(double x) noexcept {
    constexpr double TWO_PI = 6.28318530717958647693;
    constexpr double INV_PIO2 = 0.63661977236758134308;
    constexpr double PIO2_HI = 1.57079632673412561417;
    constexpr double PIO2_LO = 6.07710050650619224932e-11;
    if (t_abs(x) > 1e6) {
        std::int64_t turns = static_cast<std::int64_t>(x / TWO_PI);
        x -= static_cast<double>(turns) * TWO_PI;
    }
    std::int64_t q = static_cast<std::int64_t>(x * INV_PIO2 + (x >= 0.0 ? 0.5 : -0.5));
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

double t_sqrt(double x) noexcept {
    if (x <= 0.0 || !t_isfinite(x)) return 0.0;
    double scaled = x, factor = 1.0;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
    double g = scaled >= 1.0 ? scaled : 1.0;
    for (int i = 0; i < 16; ++i) g = 0.5 * (g + scaled / g);
    return g * factor;
}

double t_log2(double x) noexcept {
    constexpr double SQRT_HALF = 0.70710678118654752440;
    constexpr double SQRT_TWO  = 1.41421356237309504880;
    constexpr double LN2       = 0.69314718055994530942;
    if (x <= 0.0 || !t_isfinite(x)) return 0.0;
    double m = x;
    int k = 0;
    while (m < SQRT_HALF) { m *= 2.0; --k; }
    while (m >= SQRT_TWO) { m *= 0.5; ++k; }
    double u = (m - 1.0) / (m + 1.0);
    double u2 = u * u;
    double term = u, sum = 0.0;
    for (int i = 0; i < 16; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    return (2.0 * sum) / LN2 + static_cast<double>(k);
}

double t_exp2(double x) noexcept {
    constexpr double LN2 = 0.69314718055994530942;
    int k = static_cast<int>(x >= 0.0 ? (x + 0.5) : (x - 0.5));
    double r = x - static_cast<double>(k);
    double arg = r * LN2;
    double term = 1.0, sum = 1.0, scale = 1.0;
    for (int i = 1; i <= 18; ++i) {
        term *= arg / static_cast<double>(i);
        sum += term;
    }
    if (k >= 0) {
        for (int i = 0; i < k; ++i) scale *= 2.0;
    } else {
        for (int i = 0; i < -k; ++i) scale *= 0.5;
    }
    return sum * scale;
}

double calc_rms(const std::vector<double>& xs) noexcept {
    double sum = 0.0;
    for (double v : xs) sum += v * v;
    return t_sqrt(sum / static_cast<double>(xs.size()));
}

void check_hygienic(double v) {
    ISO_CHECK(t_isfinite(v));
    ISO_CHECK(v >= -1.0 && v <= 1.0);
    ISO_CHECK(v == 0.0 || t_abs(v) >= ipd::SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(-0.0));
}

template <typename Fn>
ipd::Error catch_err(Fn&& fn) {
    try {
        fn();
    } catch (const ipd::IndianInstrumentError& e) {
        return e.code();
    }
    return static_cast<ipd::Error>(-1);
}

} // namespace

// ================================================================== //
// 1. Unit & Physical Invariant Tests                                 //
// ================================================================== //

static void test_jawari_invariants() {
    ipd::JawariConfig configs[5] = {
        ipd::JawariConfig{},
        ipd::JawariConfig::tanpura(),
        ipd::JawariConfig::sitar(),
        ipd::JawariConfig::sarod(),
        ipd::JawariConfig::veena()
    };
    for (const auto& cfg : configs) {
        ipd::JawariBridge bridge(cfg);
        for (int i = -200; i <= 200; ++i) {
            double r = bridge.effective_reflection_gain(static_cast<double>(i) * 0.01);
            ISO_CHECK(r >= 0.0 && r <= 1.0);
        }
    }

    // Zero input decays to exact zero without self-oscillation
    {
        ipd::JawariBridge bridge(ipd::JawariConfig::tanpura());
        (void)bridge.reflect(0.8);
        for (int i = 0; i < 65000; ++i) {
            auto [refl, out] = bridge.reflect(0.0);
            ISO_CHECK(t_isfinite(refl) && t_isfinite(out));
        }
        auto [refl, out] = bridge.reflect(0.0);
        ISO_CHECK(refl == 0.0 && out == 0.0);
    }

    // Unit impulse reflected energy strictly bounded
    {
        ipd::JawariBridge bridge(ipd::JawariConfig::tanpura());
        double energy = 0.0;
        auto [r0, o0] = bridge.reflect(1.0);
        (void)o0;
        energy += r0 * r0;
        for (int i = 0; i < 2000; ++i) {
            auto [r, o] = bridge.reflect(0.0);
            (void)o;
            energy += r * r;
        }
        ISO_CHECK(energy <= 1.0 + 1e-12);
    }

    // DC-preserving lattice allpass: +0.5 DC converges to +0.5
    {
        ipd::JawariConfig cfg{0.0, 0.15, 0.0, 1.0, 0.5};
        ipd::JawariBridge bridge(cfg);
        double refl = 0.0;
        for (int i = 0; i < 512; ++i) {
            refl = bridge.reflect(0.5).first;
        }
        ISO_CHECK_EQ_DBL(refl, 0.5, 1e-3);
    }
}

static void test_waveguide_and_high_sr_pitch() {
    // Unplucked string emits exact zero
    {
        ipd::PluckedString s(48000.0, ipd::StringParams::melody(220.0), 0x1234u);
        std::vector<double> buf(512u, 0.0);
        s.render_block(buf);
        for (double v : buf) ISO_CHECK(v == 0.0);
    }

    // Plucked string decays monotonically in tail
    {
        ipd::PluckedString s(48000.0, ipd::StringParams::melody(261.63), 0x5678u);
        s.pluck(0.9);
        std::vector<double> first(2048u, 0.0);
        std::vector<double> mid(2048u, 0.0);
        std::vector<double> tail(2048u, 0.0);
        s.render_block(first);
        for (int k = 0; k < 10; ++k) s.render_block(mid);
        for (int k = 0; k < 30; ++k) s.render_block(tail);
        double rf = calc_rms(first);
        double rm = calc_rms(mid);
        double rt = calc_rms(tail);
        ISO_CHECK(rf > 0.01);
        ISO_CHECK(rm < rf);
        ISO_CHECK(rt < rm);
    }

    // Continuous meend smoothly changes delay without steps
    {
        ipd::PluckedString s(48000.0, ipd::StringParams::melody(261.63), 0x9999u);
        double prev_delay = s.current_delay_samples();
        for (int step = 1; step <= 70; ++step) {
            s.set_pitch_bend_immediate_bounded(static_cast<double>(step) * 10.0, 0.0, 700.0);
            double d = s.current_delay_samples();
            ISO_CHECK(d < prev_delay);
            ISO_CHECK((prev_delay - d) < 2.0);
            prev_delay = d;
        }
    }

    // High sample-rate low-pitch strings with tanpura jawari must not octave-collapse
    {
        const double srs[3] = {48000.0, 192000.0, 384000.0};
        const double hz[3] = {20.0, 55.0, 65.41};
        for (std::size_t idx = 0u; idx < 3u; ++idx) {
            double sr = srs[idx];
            double target_hz = hz[idx];
            ipd::StringParams p{target_hz, 0.9985, 0.14, 0.12, 0.0, ipd::JawariConfig::tanpura()};
            ipd::PluckedString s(sr, p, 0x7777u);
            s.pluck(0.8);
            std::size_t total = static_cast<std::size_t>(sr * 0.5);
            std::vector<double> buf(total, 0.0);
            for (std::size_t i = 0u; i < total; ++i) buf[i] = s.process_sample();

            std::size_t skip = total / 4u;
            std::size_t expected_lag = static_cast<std::size_t>(sr / target_hz + 0.5);
            std::size_t min_lag = (expected_lag / 2u) > 4u ? (expected_lag / 2u) : 4u;
            std::size_t max_lag = std::min(expected_lag * 3u / 2u, total - skip - 1u);
            std::size_t best_lag = expected_lag;
            double best_corr = -1e300;
            for (std::size_t lag = min_lag; lag <= max_lag; ++lag) {
                double corr = 0.0;
                for (std::size_t i = skip; i < total - lag; ++i) {
                    corr += buf[i] * buf[i + lag];
                }
                if (corr > best_corr) {
                    best_corr = corr;
                    best_lag = lag;
                }
            }
            double est_hz = sr / static_cast<double>(best_lag);
            double cents_err = 1200.0 * t_abs(t_log2(est_hz / target_hz));
            ISO_CHECK(cents_err < 120.0);
        }
    }
}

static void test_instruments_and_rule_of_5() {
    // Taraf selective resonance
    {
        ipd::TarafConfig cfg{{220.0, 311.13, 440.0}, 0.08, 0.9985, 0.10, 0.5};
        ipd::TarafBank bank(48000.0, cfg, 0x1020u);
        for (std::size_t n = 0u; n < 19200u; ++n) {
            double t = static_cast<double>(n) / 48000.0;
            (void)bank.process_sample(0.25 * t_sin(2.0 * TEST_PI * 220.0 * t));
        }
        auto e_match = bank.delay_line_energy(0u);
        auto e_mismatch = bank.delay_line_energy(1u);
        ISO_CHECK(e_match.has_value() && e_mismatch.has_value());
        ISO_CHECK(*e_match > *e_mismatch * 10.0);
    }

    // Tanpura 4-string & 5-string cycles + Rule-of-5 copy/move
    {
        const ipd::TanpuraTuning tunings[4] = {
            ipd::TanpuraTuning::pa_sa_sa_sa(),
            ipd::TanpuraTuning::ma_sa_sa_sa(),
            ipd::TanpuraTuning::ni_sa_sa_sa(),
            ipd::TanpuraTuning::five_string_pa_sa_sa_sa()
        };
        std::vector<double> buf(4096u, 0.0);
        for (const auto& tuning : tunings) {
            ipd::TanpuraConfig cfg = ipd::TanpuraConfig::make(130.81, tuning);
            cfg.pluck_interval_seconds = 0.06;
            ipd::TanpuraSynth tanpura(48000.0, cfg);
            std::size_t expected =
                (tuning.kind == ipd::TanpuraTuningKind::FiveStringPaSaSaSa) ? 5u : 4u;
            ISO_CHECK_EQ_UINT(tanpura.string_count(), expected);

            // Rule-of-5 copy & move check
            ipd::TanpuraSynth copy_t(tanpura);
            ipd::TanpuraSynth moved_t(std::move(copy_t));
            std::vector<double> b_orig(512u, 0.0), b_moved(512u, 0.0);
            tanpura.render_block(b_orig);
            moved_t.render_block(b_moved);
            for (std::size_t i = 0u; i < 512u; ++i) {
                ISO_CHECK(dbl_to_bits(b_orig[i]) == dbl_to_bits(b_moved[i]));
            }

            tanpura.render_block(buf);
            bool active = false;
            for (double v : buf) {
                if (t_abs(v) > 1e-3) active = true;
            }
            ISO_CHECK(active);
            tanpura.set_auto_cycle(false);
            double e_before = tanpura.total_string_energy();
            for (int k = 0; k < 8; ++k) tanpura.render_block(buf);
            double e_after = tanpura.total_string_energy();
            ISO_CHECK(e_after < e_before);
        }
    }

    // Sitar yaman_11 & bhairav_13 + Rule-of-5 copy/move
    {
        double sa = 261.63;
        ipd::SitarSynth sitar(48000.0, ipd::SitarConfig::yaman_11(sa));
        ISO_CHECK_EQ_UINT(sitar.taraf().len(), 11u);
        sitar.pluck_baj(sa, 0.95, 0.14);
        std::vector<double> buf(4096u, 0.0);
        for (int k = 0; k < 4; ++k) sitar.render_block(buf);
        double e_sa = *sitar.taraf().delay_line_energy(1u);
        double e_ma = *sitar.taraf().delay_line_energy(4u);
        ISO_CHECK(e_sa > e_ma * 4.0);

        ipd::SitarSynth bhairav(48000.0, ipd::SitarConfig::bhairav_13(sa));
        ISO_CHECK_EQ_UINT(bhairav.taraf().len(), 13u);
        bhairav.pluck_baj(sa, 0.85, 0.14);
        std::vector<double> curve(256u, 0.0), out(256u, 0.0);
        for (std::size_t i = 0u; i < 256u; ++i) {
            curve[i] = static_cast<double>(i) / 255.0 * 700.0;
        }
        bhairav.render_block_with_meend(curve, out);
        ISO_CHECK_EQ_DBL(bhairav.baj_effective_freq_hz(), sa * t_exp2(700.0 / 1200.0), 0.5);

        ipd::SitarSynth copy_s(bhairav);
        ipd::SitarSynth move_s(std::move(copy_s));
        std::vector<double> out1(128u, 0.0), out2(128u, 0.0);
        bhairav.render_block(out1);
        move_s.render_block(out2);
        for (std::size_t i = 0u; i < 128u; ++i) {
            ISO_CHECK(dbl_to_bits(out1[i]) == dbl_to_bits(out2[i]));
        }
    }

    // Sarod, Veena, Santoor
    {
        ipd::SarodSynth sarod(48000.0, ipd::SarodConfig::make(196.0));
        sarod.pluck_baj(196.0, 0.85, 0.0);
        sarod.glide_to(293.66, 0.05);
        std::vector<double> buf(1024u, 0.0);
        sarod.render_block(buf);
        bool active = false;
        for (double v : buf) {
            if (t_abs(v) > 1e-3) active = true;
        }
        ISO_CHECK(active);
        ISO_CHECK(sarod.baj_effective_freq_hz() > 210.0);

        ipd::VeenaSynth veena(48000.0, ipd::VeenaConfig::make(ipd::VeenaVariant::Rudra, 130.81));
        veena.set_gamaka(5.0, 150.0);
        veena.pluck_melody(130.81, 0.9);
        double f0 = veena.effective_melody_freq_hz();
        std::vector<double> vbuf(2400u, 0.0);
        veena.render_block(vbuf);
        double f1 = veena.effective_melody_freq_hz();
        ISO_CHECK(f1 > f0);
        ISO_CHECK(veena.body_mode_count() > 0u && veena.body_mode_count() <= ipd::MAX_MODES);

        ipd::SantoorSynth santoor(48000.0, ipd::SantoorConfig::standard_10_courses(261.63));
        ISO_CHECK_EQ_UINT(santoor.course_count(), 10u);
        ISO_CHECK_EQ_UINT(santoor.total_strings(), 30u);
        santoor.strike_course(0u, 0.9);
        std::vector<double> early(512u, 0.0), late(4096u, 0.0);
        santoor.render_block(early);
        for (int k = 0; k < 8; ++k) santoor.render_block(late);
        ISO_CHECK(calc_rms(early) > 0.005);
        ISO_CHECK(calc_rms(late) < calc_rms(early));
    }
}

// ================================================================== //
// 2. Hostile Inputs, CWE Coverage & Exact-Size Boundary Tests        //
// ================================================================== //

static void test_hostile_and_boundaries() {
    const double bad_vals[3] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    };

    for (double bad : bad_vals) {
        ISO_CHECK(catch_err([&]() { (void)ipd::flush_denormal(bad); }) == ipd::Error::NonFiniteOutput);
        ISO_CHECK(catch_err([&]() {
            ipd::PluckedString s(bad, ipd::StringParams::melody(220.0), 1u);
        }) == ipd::Error::NonFiniteInput);
        ISO_CHECK(catch_err([&]() {
            ipd::PluckedString s(48000.0, ipd::StringParams::melody(bad), 1u);
        }) == ipd::Error::NonFiniteInput);
        ISO_CHECK(catch_err([&]() {
            ipd::JawariConfig jc;
            jc.curvature = bad;
            ipd::JawariBridge b(jc);
        }) == ipd::Error::NonFiniteInput);
        ISO_CHECK(catch_err([&]() {
            ipd::JawariConfig jc;
            jc.grazing_threshold = bad;
            ipd::JawariBridge b(jc);
        }) == ipd::Error::NonFiniteInput);
        ISO_CHECK(catch_err([&]() {
            ipd::TarafConfig tc = ipd::TarafConfig::sitar_yaman_11(261.63);
            tc.bridge_admittance = bad;
            ipd::TarafBank b(48000.0, tc, 1u);
        }) == ipd::Error::NonFiniteInput);
    }

    // CWE-369 zero divisors & empty inputs & invalid enums
    ISO_CHECK(catch_err([&]() {
        ipd::PluckedString s(0.0, ipd::StringParams::melody(220.0), 1u);
    }) == ipd::Error::ZeroDivision);
    ISO_CHECK(catch_err([&]() {
        ipd::PluckedString s(48000.0, ipd::StringParams::melody(0.0), 1u);
    }) == ipd::Error::ZeroDivision);
    ISO_CHECK(catch_err([&]() {
        ipd::JawariConfig jc;
        jc.grazing_threshold = 0.0;
        ipd::JawariBridge b(jc);
    }) == ipd::Error::ZeroDivision);
    ISO_CHECK(catch_err([&]() {
        ipd::TanpuraSynth t(48000.0, ipd::TanpuraConfig::make(130.81, ipd::TanpuraTuning::custom({})));
    }) == ipd::Error::EmptyInput);
    ISO_CHECK(catch_err([&]() {
        ipd::SantoorConfig sc = ipd::SantoorConfig::standard_10_courses(261.63);
        sc.courses.clear();
        ipd::SantoorSynth sn(48000.0, sc);
    }) == ipd::Error::EmptyInput);
    ISO_CHECK(catch_err([&]() {
        ipd::VeenaSynth v(48000.0, ipd::VeenaConfig::make(static_cast<ipd::VeenaVariant>(99), 130.81));
    }) == ipd::Error::OutOfRange);

    // CWE-400 limits
    ISO_CHECK(catch_err([&]() {
        ipd::TarafConfig tc = ipd::TarafConfig::sitar_yaman_11(261.63);
        tc.frequencies_hz.assign(ipd::MAX_TARAF_STRINGS + 1u, 220.0);
        ipd::TarafBank b(48000.0, tc, 1u);
    }) == ipd::Error::LimitExceeded);
    ISO_CHECK(catch_err([&]() {
        ipd::TanpuraSynth t(48000.0, ipd::TanpuraConfig::make(
            130.81, ipd::TanpuraTuning::custom(std::vector<double>(ipd::MAX_STRINGS + 1u, 220.0))));
    }) == ipd::Error::LimitExceeded);
    ISO_CHECK(catch_err([&]() {
        std::vector<double> oversized(ipd::MAX_STRINGS + 1u, 220.0);
        oversized[0] = bad_vals[0]; // Must reject > MAX_STRINGS before copying/scanning
        ipd::TanpuraSynth t(48000.0, ipd::TanpuraConfig::make(
            130.81, ipd::TanpuraTuning::custom(std::move(oversized))));
    }) == ipd::Error::LimitExceeded);
    ISO_CHECK(catch_err([&]() {
        auto tuning = ipd::TanpuraTuning::custom(std::vector<double>(ipd::MAX_STRINGS + 1u, 220.0));
        (void)tuning.resolve_frequencies(130.81);
    }) == ipd::Error::LimitExceeded);
    ISO_CHECK(catch_err([&]() {
        ipd::SantoorConfig sc = ipd::SantoorConfig::standard_10_courses(261.63);
        sc.courses.assign(ipd::MAX_STRINGS + 1u, ipd::SantoorCourse{261.63, 1u, 0.0});
        sc.courses[0].strings_in_course = 0u; // Must reject > MAX_STRINGS before reserve/element loop
        ipd::SantoorSynth sn(48000.0, sc);
    }) == ipd::Error::LimitExceeded);
    ISO_CHECK(catch_err([&]() {
        ipd::ModalBodyResonator m(48000.0, std::vector<ipd::ModalSpec>(ipd::MAX_MODES + 1u), 0.5, 0.5);
    }) == ipd::Error::LimitExceeded);

    // CWE-476 null pointers, exact-size std::vector(1) boundary & overlap checks
    {
        ipd::TarafBank bank(48000.0, ipd::TarafConfig{{261.63}, 0.08, 0.998, 0.1, 0.4}, 1u);
        std::vector<double> one_in(1u, 0.25);
        std::vector<double> one_out(1u, 0.0);
        bank.render_block(one_in, one_out);
        ISO_CHECK(t_isfinite(one_out[0]));
        ISO_CHECK(catch_err([&]() {
            bank.render_block(static_cast<const double*>(nullptr), one_out.data(), 1u);
        }) == ipd::Error::NullPointer);
        std::vector<double> overlap(16u, 0.1);
        ISO_CHECK(catch_err([&]() {
            bank.render_block(overlap.data(), overlap.data() + 2, 8u);
        }) == ipd::Error::Overlap);

        ipd::SitarSynth sitar(48000.0, ipd::SitarConfig::yaman_11(261.63));
        std::vector<double> one_curve(1u, 200.0);
        sitar.render_block_with_meend(one_curve, one_out);
        ISO_CHECK(catch_err([&]() {
            sitar.render_block_with_meend(overlap.data() + 2, overlap.data(), 8u);
        }) == ipd::Error::Overlap);
        ISO_CHECK(catch_err([&]() { sitar.render_block(nullptr, 1u); }) == ipd::Error::NullPointer);
    }

    // CWE-681 + FTZ + positive subnormal rejection
    {
        double tiny = bits_to_dbl(UINT64_C(1));
        ISO_CHECK(dbl_to_bits(ipd::flush_denormal(-0.0)) == dbl_to_bits(0.0));
        ISO_CHECK(dbl_to_bits(ipd::flush_denormal(1.0e-35)) == dbl_to_bits(0.0));
        ISO_CHECK(dbl_to_bits(ipd::flush_denormal(-1.0e-35)) == dbl_to_bits(0.0));
        ISO_CHECK(catch_err([&]() {
            (void)ipd::validate_positive_bounded("grazing_threshold", tiny, 1.0);
        }) == ipd::Error::OutOfRange);
        ISO_CHECK(catch_err([&]() {
            ipd::JawariConfig jc;
            jc.grazing_threshold = tiny;
            ipd::JawariBridge b(jc);
        }) == ipd::Error::OutOfRange);

        ipd::TarafBank bank(48000.0, ipd::TarafConfig{{261.63}, -0.0, 0.998, 0.1, tiny}, 1u);
        ISO_CHECK(dbl_to_bits(bank.bridge_admittance()) == dbl_to_bits(0.0));

        ISO_CHECK(f32_to_bits(ipd::narrow_f32(-0.0)) == f32_to_bits(0.0f));
        ISO_CHECK(f32_to_bits(ipd::narrow_f32(1.0e-42)) == f32_to_bits(0.0f));
        ISO_CHECK(catch_err([&]() {
            (void)ipd::narrow_f32(static_cast<double>(FLT_MAX) * 2.0);
        }) == ipd::Error::OutOfRange);
    }

    // Transactional atomicity on errors
    {
        ipd::SitarSynth sa(48000.0, ipd::SitarConfig::yaman_11(261.63));
        sa.pluck_baj(261.63, 0.9, 0.14);
        ipd::SitarSynth sb = sa;

        std::vector<double> huge(ipd::MAX_BLOCK_SAMPLES + 1u, 7.0);
        ISO_CHECK(catch_err([&]() { sa.render_block(huge); }) == ipd::Error::LimitExceeded);
        for (double v : huge) ISO_CHECK(v == 7.0);

        std::vector<double> poisoned(128u, 150.0);
        poisoned[99] = bad_vals[0];
        std::vector<double> out_err(128u, 5.0);
        ISO_CHECK(catch_err([&]() { sa.render_block_with_meend(poisoned, out_err); }) == ipd::Error::NonFiniteInput);
        for (double v : out_err) ISO_CHECK(v == 5.0);

        std::vector<double> ba(512u, 0.0), bb(512u, 0.0);
        sa.render_block(ba);
        sb.render_block(bb);
        ISO_CHECK(ba == bb);
    }
}

// ================================================================== //
// 3. SplitMix64 Property-Based Tests                                 //
// ================================================================== //

static void test_pbt() {
    {
        ipd::SplitMix64 rng(UINT64_C(0x14D020010001));
        for (int iter = 0; iter < 100; ++iter) {
            ipd::JawariConfig cfg{
                rng.next_unit(),
                0.01 + rng.next_unit() * 0.99,
                rng.next_unit(),
                rng.next_unit(),
                rng.next_unit()
            };
            ipd::JawariBridge bridge(cfg);
            double in_e = 0.0, refl_e = 0.0;
            for (int step = 0; step < 256; ++step) {
                double x = (step < 64) ? (rng.next_bipolar() * 0.9) : 0.0;
                double gain = bridge.effective_reflection_gain(x);
                ISO_CHECK(gain >= 0.0 && gain <= 1.0);
                auto [refl, out] = bridge.reflect(x);
                ISO_CHECK(t_isfinite(refl) && t_isfinite(out));
                ISO_CHECK(dbl_to_bits(refl) != dbl_to_bits(-0.0));
                ISO_CHECK(dbl_to_bits(out) != dbl_to_bits(-0.0));
                in_e += x * x;
                refl_e += refl * refl;
            }
            ISO_CHECK(refl_e <= in_e + 1e-10);
        }
    }

    {
        const double rates[7] = {
            8000.0, 22050.0, 44100.0, 48000.0, 96000.0, 192000.0, 384000.0
        };
        const ipd::TanpuraTuning tunings[4] = {
            ipd::TanpuraTuning::pa_sa_sa_sa(),
            ipd::TanpuraTuning::ma_sa_sa_sa(),
            ipd::TanpuraTuning::ni_sa_sa_sa(),
            ipd::TanpuraTuning::five_string_pa_sa_sa_sa()
        };
        ipd::SplitMix64 rng(UINT64_C(0x14D020025555));
        for (std::size_t iter = 0u; iter < 14u; ++iter) {
            double sr = rates[iter % 7u];
            double sa = 110.0 + rng.next_unit() * 180.0;
            std::uint64_t seed = rng.next_u64();
            std::size_t block_len = 128u + (static_cast<std::size_t>(rng.next_u64()) % (ipd::MAX_BLOCK_SAMPLES - 128u));

            ipd::TanpuraConfig tc = ipd::TanpuraConfig::make(sa, tunings[iter % 4u]);
            tc.seed = seed;
            ipd::TanpuraSynth t1(sr, tc);
            ipd::TanpuraSynth t2(sr, tc);
            std::vector<double> b1(block_len, 0.0), b2(block_len, 0.0);
            t1.render_block(b1);
            t2.render_block(b2);
            ISO_CHECK(b1 == b2);
            for (double v : b1) check_hygienic(v);

            ipd::SitarSynth sitar(sr, ipd::SitarConfig::yaman_11(sa));
            sitar.pluck_baj(sa * (1.0 + rng.next_unit() * 0.5), 0.4 + rng.next_unit() * 0.6, 0.12);
            sitar.set_meend_cents(rng.next_unit() * 700.0);
            sitar.strum_chikari(0.6);
            sitar.render_block(b1);
            for (double v : b1) check_hygienic(v);

            ipd::SarodSynth sarod(sr, ipd::SarodConfig::make(sa));
            sarod.pluck_baj(sa * 1.25, 0.8, 0.02);
            sarod.set_meend_cents(rng.next_bipolar() * 700.0);
            sarod.render_block(b1);
            for (double v : b1) check_hygienic(v);

            ipd::VeenaVariant var = (iter % 2u == 0u) ? ipd::VeenaVariant::Rudra : ipd::VeenaVariant::Saraswati;
            ipd::VeenaSynth veena(sr, ipd::VeenaConfig::make(var, sa));
            veena.set_gamaka(rng.next_unit() * 12.0, rng.next_unit() * 300.0);
            veena.pluck_melody(sa, 0.85);
            veena.render_block(b1);
            for (double v : b1) check_hygienic(v);

            ipd::SantoorSynth santoor(sr, ipd::SantoorConfig::standard_10_courses(sa));
            std::size_t course_idx = static_cast<std::size_t>(rng.next_u64()) % santoor.course_count();
            santoor.strike_course(course_idx, 0.85);
            santoor.render_block(b1);
            for (double v : b1) check_hygienic(v);
        }
    }

    {
        ipd::SplitMix64 rng(UINT64_C(0x14D030037777));
        for (int iter = 0; iter < 12; ++iter) {
            double sa = 180.0 + rng.next_unit() * 140.0;
            double off = sa * 1.41421356237309504880;
            ipd::TarafConfig cfg{{sa, off}, 0.08, 0.9985, 0.10, 0.45};
            ipd::TarafBank bank(48000.0, cfg, rng.next_u64());
            for (std::size_t n = 0u; n < 12000u; ++n) {
                double t = static_cast<double>(n) / 48000.0;
                double out = bank.process_sample(0.20 * t_sin(2.0 * TEST_PI * sa * t));
                check_hygienic(out);
            }
            double e_sa = *bank.delay_line_energy(0u);
            double e_off = *bank.delay_line_energy(1u);
            ISO_CHECK(e_sa > e_off * 8.0);
        }
    }
}

int main() {
    test_jawari_invariants();
    test_waveguide_and_high_sr_pitch();
    test_instruments_and_rule_of_5();
    test_hostile_and_boundaries();
    test_pbt();
    return ISO_TEST_RESULT();
}

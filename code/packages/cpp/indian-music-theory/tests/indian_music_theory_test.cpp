// indian_music_theory_test.cpp - unit, invariant, Warrant, hostile-input
// (CWE-20/119/125/190/369/400/401/415/416/476/674/681/787/908/1333),
// exact-size std::vector boundary, Rule-of-5, and SplitMix64 PBT tests
// for cpp/indian-music-theory (pure ISO C++17).
#include "indian_music_theory.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <string>
#include <utility>
#include <vector>

namespace imt = ca::indian_music_theory;

namespace {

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

double make_neg_zero() noexcept {
    std::uint64_t u = UINT64_C(0x8000000000000000);
    double d = 0.0;
    std::memcpy(&d, &u, sizeof(d));
    return d;
}

double make_subnormal() noexcept {
    std::uint64_t u = UINT64_C(0x0000000000000001);
    double d = 0.0;
    std::memcpy(&d, &u, sizeof(d));
    return d;
}

void check_hygienic(double v) {
    ISO_CHECK(td_isfinite(v));
    ISO_CHECK(v == 0.0 || td_abs(v) >= imt::SUBNORMAL_THRESHOLD);
    ISO_CHECK(dbl_to_bits(v) != dbl_to_bits(-0.0));
}

template <typename F>
bool throws_err(imt::Error expected, F&& fn) {
    try {
        fn();
    } catch (const imt::MusicTheoryError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

struct SplitMix64 {
    std::uint64_t state = 0u;
    explicit SplitMix64(std::uint64_t seed) noexcept : state(seed) {}
    std::uint64_t next() noexcept {
        state += UINT64_C(0x9E3779B97F4A7C15);
        std::uint64_t z = state;
        z = (z ^ (z >> 30u)) * UINT64_C(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27u)) * UINT64_C(0x94D049BB133111EB);
        return z ^ (z >> 31u);
    }
};

void test_shruti_and_rational() {
    for (std::size_t i = 0u; i < imt::SHRUTI_COUNT; ++i) {
        auto info = imt::shruti_info(static_cast<std::uint8_t>(i));
        ISO_CHECK_EQ_UINT(info.index, i);
        ISO_CHECK_EQ_UINT(imt::gcd_u64(info.ratio.num, info.ratio.den), 1u);
        ISO_CHECK(info.ratio.num >= info.ratio.den);
        ISO_CHECK(info.ratio.num < 2u * info.ratio.den);
        if (i > 0u) {
            ISO_CHECK(imt::SHRUTI_TABLE[i - 1u].ratio < info.ratio);
        }
    }

    ISO_CHECK(imt::shruti_ratio(0u) == imt::RationalRatio::create(1u, 1u));
    ISO_CHECK(imt::shruti_ratio(7u) == imt::RationalRatio::create(5u, 4u));
    ISO_CHECK(imt::shruti_ratio(13u) == imt::RationalRatio::create(3u, 2u));
    ISO_CHECK(imt::shruti_ratio(21u) == imt::RationalRatio::create(243u, 128u));
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::shruti_ratio(22u); }));

    auto g = imt::RationalRatio::create(5u, 4u);
    auto p = imt::RationalRatio::create(3u, 2u);
    auto n = g.checked_mul(p);
    ISO_CHECK(n == imt::RationalRatio::create(15u, 8u));
    ISO_CHECK(imt::RationalRatio::create(9u, 4u).normalize_to_octave() ==
              imt::RationalRatio::create(9u, 8u));
    ISO_CHECK(p.checked_div(g) == imt::RationalRatio::create(6u, 5u));

    ISO_CHECK_EQ_DBL(imt::shruti_frequency_hz(13u, 240.0, 0), 360.0, 1e-12);
    ISO_CHECK_EQ_DBL(imt::shruti_frequency_hz(0u, 240.0, 1), 480.0, 1e-12);

    auto g128 = imt::gcd_u128(imt::U128{0u, 54u}, imt::U128{0u, 24u});
    ISO_CHECK(g128 == (imt::U128{0u, 6u}));
}

void test_scl_and_rule_of_5() {
    std::string scl_text = imt::export_22_shruti_scl();
    imt::ScalaScale scale = imt::parse_scl(scl_text);
    ISO_CHECK_STR_EQ(scale.description.c_str(), "22-Shruti");
    ISO_CHECK_EQ_UINT(scale.degrees.size(), 22u);
    ISO_CHECK(scale.degrees[0] == imt::SclPitch::from_ratio(imt::RationalRatio::create(256u, 243u)));
    ISO_CHECK(scale.degrees[21] == imt::SclPitch::from_ratio(imt::RationalRatio::create(2u, 1u)));
    ISO_CHECK_EQ_DBL(scale.frequency_for_degree(240.0, 13), 360.0, 1e-10);
    ISO_CHECK_EQ_DBL(scale.frequency_for_degree(240.0, -22), 120.0, 1e-10);

    // Rule-of-5 copy/move verification
    imt::ScalaScale copied(scale);
    ISO_CHECK(copied == scale);
    imt::ScalaScale moved(std::move(copied));
    ISO_CHECK(moved == scale);
    ISO_CHECK(copied.degrees.empty());

    std::string doc = "! 12-TET\r\n12-tone equal\r\n3\r\n100.0 ! m2\r\n200.0\r\n2\r\n";
    auto s2 = imt::parse_scl(doc);
    ISO_CHECK_EQ_UINT(s2.degrees.size(), 3u);
    ISO_CHECK(s2.degrees[0] == imt::SclPitch::from_cents(100.0));
    ISO_CHECK_EQ_DBL(s2.degrees[0].to_multiplier(), 1.0594630943592953, 1e-12);
    ISO_CHECK_EQ_DBL(s2.period_multiplier(), 2.0, 1e-12);
}

void test_melakarta_thaat_and_raga() {
    ISO_CHECK(imt::melakarta_swaras(1u) == (imt::MelakartaSwaras{1u, 1u, 1u, 1u, 1u}));
    ISO_CHECK(imt::melakarta_swaras(15u) == (imt::MelakartaSwaras{1u, 3u, 1u, 1u, 3u}));
    ISO_CHECK(imt::melakarta_swaras(29u) == (imt::MelakartaSwaras{2u, 3u, 1u, 2u, 3u}));
    ISO_CHECK(imt::melakarta_swaras(65u) == (imt::MelakartaSwaras{2u, 3u, 2u, 2u, 3u}));
    ISO_CHECK(imt::melakarta_swaras(72u) == (imt::MelakartaSwaras{3u, 3u, 2u, 3u, 3u}));
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::melakarta_swaras(0u); }));
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::melakarta_swaras(73u); }));

    for (std::uint8_t num = 1u; num <= imt::MELAKARTA_COUNT; ++num) {
        auto info = imt::melakarta_info(num);
        ISO_CHECK(info.swaras.r >= 1u && info.swaras.r <= info.swaras.g && info.swaras.g <= 3u);
        ISO_CHECK(info.swaras.m == 1u || info.swaras.m == 2u);
        ISO_CHECK(info.swaras.d >= 1u && info.swaras.d <= info.swaras.n && info.swaras.n <= 3u);
        for (auto sh : info.shruti_indices) {
            ISO_CHECK(sh < imt::SHRUTI_COUNT);
        }
    }

    ISO_CHECK_EQ_UINT(imt::THAAT_TABLE.size(), 10u);
    for (const auto& raga : imt::CANONICAL_RAGAS) {
        auto freqs = raga.aroha_frequencies_hz(imt::DEFAULT_SA_HZ);
        ISO_CHECK_EQ_UINT(freqs.size(), raga.aroha_len);
        for (double f : freqs) {
            check_hygienic(f);
            ISO_CHECK(f > 0.0);
        }
        auto av_freqs = raga.avaroha_frequencies_hz(imt::DEFAULT_SA_HZ);
        ISO_CHECK_EQ_UINT(av_freqs.size(), raga.avaroha_len);
    }
    ISO_CHECK(imt::find_raga_by_name("  darbari kanada ").id == imt::RagaId::DarbariKanada);
    ISO_CHECK_STR_EQ(imt::swara_symbol(imt::Swara::TivraMa), "M'");
}

void test_tala_and_tihai() {
    ISO_CHECK_EQ_UINT(imt::CANONICAL_TALAS.size(), 12u);
    for (const auto& tala : imt::CANONICAL_TALAS) {
        std::uint8_t sum = 0u;
        for (std::size_t d = 0u; d < tala.divisions_len; ++d) {
            sum = static_cast<std::uint8_t>(sum + tala.divisions[d].beats);
        }
        ISO_CHECK_EQ_UINT(sum, tala.total_beats);
        auto markers = tala.beat_markers();
        ISO_CHECK_EQ_UINT(markers.size(), tala.total_beats);
        check_hygienic(tala.cycle_duration_seconds(120.0, imt::Layakari::Dugun));
    }

    auto rupak_markers = imt::get_tala(imt::TalaId::Rupak).beat_markers();
    ISO_CHECK(rupak_markers[0] == imt::BeatMarker::khali());

    ISO_CHECK(imt::tihai_solve(16u, 5u, 1u) == (imt::TihaiPlan{17u, 2u, 15u}));
    ISO_CHECK(imt::tihai_solve(16u, 4u, 2u) == (imt::TihaiPlan{16u, 1u, 0u}));
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::tihai_solve(0u, 4u, 0u); }));
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::tihai_solve(16u, 0u, 1u); }));

    auto cands = imt::find_tihai_candidates(16u, 2u, 4u, true);
    ISO_CHECK(!cands.empty());
    for (const auto& c : cands) {
        ISO_CHECK_EQ_UINT(c.plan.start_beat, 0u);
        ISO_CHECK_EQ_UINT((c.plan.start_beat + c.plan.total_span) % 16u, 0u);
    }
}

void test_ornaments_and_mpe() {
    ISO_CHECK_EQ_UINT(imt::mpe_pitch_bend_14bit(0, 48u), 8192u);
    ISO_CHECK_EQ_UINT(imt::mpe_pitch_bend_14bit_record(4800, 48u).value, 16383u);
    ISO_CHECK_EQ_UINT(imt::mpe_pitch_bend_14bit(-4800, 48u), 0u);
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::mpe_pitch_bend_14bit(0, 0u); }));
    ISO_CHECK(throws_err(imt::Error::InvalidInput, []() { (void)imt::mpe_pitch_bend_14bit(4801, 48u); }));

    auto meend = imt::generate_meend_curve(0.0, 203.91, 0.5, 64u, imt::MeendKind::SmoothCosine);
    ISO_CHECK_EQ_UINT(meend.size(), 64u);
    ISO_CHECK_EQ_DBL(meend[0].pitch_cents, 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(meend[63].pitch_cents, 203.91, 1e-9);

    auto zone = imt::configure_lower_zone(4u, imt::DEFAULT_MPE_BEND_RANGE_ST);
    auto note = imt::export_ornament_note(1u, 60u, 100u, meend, imt::DEFAULT_MPE_BEND_RANGE_ST);
    std::vector<imt::MpeEvent> all = zone.events();
    all.insert(all.end(), note.events().begin(), note.events().end());
    auto bytes = imt::encode_midi_messages(all);
    ISO_CHECK(!bytes.empty());
    ISO_CHECK_EQ_UINT(bytes[0], 0xB0u);
    ISO_CHECK_EQ_UINT(bytes[bytes.size() - 3u], 0x81u);
    ISO_CHECK_EQ_UINT(bytes[bytes.size() - 2u], 60u);
    ISO_CHECK_EQ_UINT(bytes[bytes.size() - 1u], 0u);

    // Config defaults + Rule-of-5 move
    auto mc = imt::meend_default_config();
    auto gc = imt::gamaka_default_config();
    auto ac = imt::andolan_default_config();
    auto kc = imt::kan_swar_default_config();
    auto ec = imt::mpe_export_default_config();

    auto c1 = imt::generate_meend_curve(mc);
    auto c2 = imt::generate_gamaka_curve(gc);
    auto c3 = imt::generate_andolan_curve(ac);
    auto c4 = imt::generate_kan_swar_curve(kc);
    auto s1 = imt::export_ornament_note(ec, c4);
    auto b1 = imt::encode_midi_messages(s1);
    imt::OrnamentCurve c_moved(std::move(c1));
    ISO_CHECK(c1.empty() && c_moved.size() == mc.sample_count);
    ISO_CHECK(!c2.empty() && !c3.empty() && !b1.empty());
}

void test_hostile_and_exact_boundaries() {
    double nan_v = std::numeric_limits<double>::quiet_NaN();
    double inf_v = std::numeric_limits<double>::infinity();
    double ninf_v = -std::numeric_limits<double>::infinity();
    double nzero = make_neg_zero();
    double sub = make_subnormal();

    for (std::size_t idx = 22u; idx <= 255u; ++idx) {
        ISO_CHECK(throws_err(imt::Error::InvalidInput, [idx]() {
            (void)imt::shruti_ratio(static_cast<std::uint8_t>(idx));
        }));
    }
    for (double bad_sa : {nan_v, inf_v, ninf_v, 0.0, nzero, sub, -240.0,
                          imt::MIN_SA_HZ - 0.001, imt::MAX_SA_HZ + 0.001, 1e12}) {
        ISO_CHECK(throws_err(imt::Error::InvalidInput, [bad_sa]() {
            (void)imt::validate_sa_hz(bad_sa);
        }));
    }

    // Invalid direct struct literals
    imt::RationalRatio z0{0u, 0u}, z1{1u, 0u}, z2{0u, 1u}, valid{3u, 2u};
    for (auto bad : {z0, z1, z2}) {
        ISO_CHECK(throws_err(imt::Error::InvalidInput, [&]() { (void)bad.checked_mul(valid); }));
        ISO_CHECK(throws_err(imt::Error::InvalidInput, [&]() { (void)valid.checked_div(bad); }));
        ISO_CHECK(throws_err(imt::Error::InvalidInput, [&]() { (void)bad.normalize_to_octave(); }));
        ISO_CHECK(throws_err(imt::Error::InvalidInput, [&]() { (void)bad.to_frequency_hz(240.0, 0); }));
        ISO_CHECK(bad.to_f64() != bad.to_f64());
        ISO_CHECK(bad.to_cents() != bad.to_cents());
    }

    // Ord/Eq coherence
    imt::RationalRatio unred{2u, 4u}, red{1u, 2u};
    ISO_CHECK(unred != red);
    ISO_CHECK((unred < red) != (red < unred));

    // .scl hostile cases
    std::string too_big(imt::MAX_SCL_BYTES + 1u, '!');
    ISO_CHECK(throws_err(imt::Error::CapacityExceeded, [&]() { (void)imt::parse_scl(too_big); }));
    ISO_CHECK(throws_err(imt::Error::CapacityExceeded, []() {
        (void)imt::parse_scl("Too many\n129\n");
    }));

    std::string flood;
    flood.reserve(40100u);
    for (int i = 0; i < 4000; ++i) flood += "! comment\n";
    flood += "Safe\n1\n2/1\n";
    ISO_CHECK_EQ_UINT(imt::parse_scl(flood).degrees.size(), 1u);

    const char* bad_docs[] = {
        "", "! only comments\n", "Only description\n", "Bad count\n-1\n",
        "Bad count\n+3\n100.0\n200.0\n300.0\n", "Zero denom\n1\n3/0\n",
        "Zero num\n1\n0/3\n", "Zero int\n1\n0\n", "Unison\n1\n1/1\n",
        "Unison int\n1\n1\n", "Sub\n1\n1/2\n", "Sub2\n1\n1/18446744073709551615\n",
        "Double\n1\n3/2/1\n", "Mix\n1\n1.5/2\n", "NaN\n1\nNaN.\n", "Inf\n1\ninf.\n",
        "Neg\n1\n-100.0\n", "Plus\n1\n+100.0\n", "Zero\n1\n0.0\n",
        "Subnormal\n1\n0.00000000000000000000000000000001\n",
        "SciSub\n1\n1.0e-35\n", "Over\n1\n12001.0\n",
        "U64ovf\n1\n18446744073709551616/1\n", "Few\n2\n100.0\n",
        "Extra\n1\n100.0\n200.0\n", "EmptyPitch\n1\n! inline\n"
    };
    for (const char* d : bad_docs) {
        ISO_CHECK(throws_err(imt::Error::MalformedScale, [d]() { (void)imt::parse_scl(d); }));
    }
    std::string nul_doc("A\n1\n2/\0\n", 8u);
    ISO_CHECK(throws_err(imt::Error::MalformedScale, [&]() { (void)imt::parse_scl(nul_doc); }));

    // Mutated ScalaScale invalid pitches
    auto mutated = imt::parse_scl("Valid\n1\n2/1\n");
    mutated.degrees[0] = imt::SclPitch::from_ratio(imt::RationalRatio{1u, 4u});
    ISO_CHECK(throws_err(imt::Error::Overflow, [&]() {
        (void)mutated.frequency_for_degree(20.0, 512);
    }));
    mutated.degrees[0] = imt::SclPitch::from_cents(nan_v);
    ISO_CHECK(throws_err(imt::Error::InvalidInput, [&]() {
        (void)mutated.frequency_for_degree(240.0, 1);
    }));

    // FTZ, -0.0, FLT_MAX hygiene
    ISO_CHECK(dbl_to_bits(imt::flush_denormal(nzero)) == dbl_to_bits(0.0));
    ISO_CHECK(imt::flush_denormal(sub) == 0.0);
    ISO_CHECK(throws_err(imt::Error::InvalidInput, [nan_v]() { (void)imt::flush_denormal(nan_v); }));
    ISO_CHECK(throws_err(imt::Error::Overflow, []() {
        (void)imt::narrow_f32(static_cast<double>(FLT_MAX) * 2.0);
    }));
    ISO_CHECK(f32_to_bits(imt::narrow_f32(nzero)) == f32_to_bits(0.0f));
    ISO_CHECK(f32_to_bits(imt::narrow_f32(1.0e-40)) == f32_to_bits(0.0f));

    auto clean_curve = imt::generate_meend_curve(nzero, nzero, 0.5, 4u, imt::MeendKind::Linear);
    check_hygienic(clean_curve[0].time_seconds);
    check_hygienic(clean_curve[0].pitch_cents);
    ISO_CHECK(throws_err(imt::Error::InvalidInput, [sub]() {
        (void)imt::generate_meend_curve(0.0, 100.0, sub, 8u, imt::MeendKind::Linear);
    }));
    ISO_CHECK(throws_err(imt::Error::CapacityExceeded, []() {
        (void)imt::generate_meend_curve(0.0, 100.0, 1.0, imt::MAX_CURVE_POINTS + 1u,
                                        imt::MeendKind::Linear);
    }));

    // Exact-size std::vector boundary tests (ASan verified)
    std::vector<imt::CurvePoint> exact_pt(1u, imt::CurvePoint{0.0, 0.0, 64u, 64u});
    auto exact_stream = imt::export_ornament_note(1u, 60u, 100u, exact_pt.data(),
                                                  exact_pt.size(), 48u);
    ISO_CHECK_EQ_UINT(exact_stream.size(), 6u);

    std::vector<imt::MpeEvent> exact_ev(1u, imt::MpeEvent::pitch_bend(1u, 8192u));
    auto exact_midi = imt::encode_midi_messages(exact_ev.data(), exact_ev.size());
    ISO_CHECK_EQ_UINT(exact_midi.size(), 3u);

    std::vector<imt::MpeEvent> too_many_ev(imt::MAX_MPE_EVENTS + 1u,
                                           imt::MpeEvent::pitch_bend(1u, 8192u));
    ISO_CHECK(throws_err(imt::Error::CapacityExceeded, [&]() {
        (void)imt::encode_midi_messages(too_many_ev);
    }));

    // O(1) bounded UTF-8 error message
    std::string long_utf8;
    for (int i = 0; i < 300; ++i) long_utf8 += "\xE0\xA4\xB8";
    auto bounded = imt::bound_error_message(long_utf8);
    ISO_CHECK(bounded.size() <= imt::MAX_ERROR_MESSAGE_BYTES);
    ISO_CHECK(bounded.size() >= 3u && bounded.substr(bounded.size() - 3u) == "...");

    // Raga & Tala public struct null-slice & CWE-400 bounds (CWE-476 / CWE-400)
    {
        imt::Raga r_null{};
        r_null.aroha_len = 2u;
        r_null.avaroha_len = 2u;
        ISO_CHECK(throws_err(imt::Error::NullPointer, [&]() {
            (void)r_null.aroha_frequencies_hz(240.0);
        }));
        ISO_CHECK(throws_err(imt::Error::NullPointer, [&]() {
            (void)r_null.avaroha_frequencies_hz(240.0);
        }));

        std::vector<imt::SwaraStep> too_many_steps(
            imt::MAX_RAGA_STEPS + 1u, imt::SwaraStep{imt::Swara::Sa, 0u, 0});
        imt::Raga r_over{};
        r_over.aroha = too_many_steps.data();
        r_over.aroha_len = too_many_steps.size();
        r_over.avaroha = too_many_steps.data();
        r_over.avaroha_len = too_many_steps.size();
        ISO_CHECK(throws_err(imt::Error::CapacityExceeded, [&]() {
            (void)r_over.aroha_frequencies_hz(240.0);
        }));
        ISO_CHECK(throws_err(imt::Error::CapacityExceeded, [&]() {
            (void)r_over.avaroha_frequencies_hz(240.0);
        }));

        imt::Tala t_null{};
        t_null.divisions_len = 2u;
        ISO_CHECK(throws_err(imt::Error::NullPointer, [&]() {
            (void)t_null.beat_markers();
        }));

        std::vector<imt::TalaDivision> zero_divs(
            static_cast<std::size_t>(imt::MAX_TALA_BEATS) + 1u,
            imt::TalaDivision{0u, imt::BeatMarker::beat(), imt::AngaKind::vibhag()});
        imt::Tala t_zero_over{};
        t_zero_over.divisions = zero_divs.data();
        t_zero_over.divisions_len = zero_divs.size();
        ISO_CHECK(throws_err(imt::Error::CapacityExceeded, [&]() {
            (void)t_zero_over.beat_markers();
        }));

        std::vector<imt::TalaDivision> heavy_divs(
            4000u,
            imt::TalaDivision{255u, imt::BeatMarker::beat(), imt::AngaKind::vibhag()});
        imt::Tala t_sum_over{};
        t_sum_over.divisions = heavy_divs.data();
        t_sum_over.divisions_len = heavy_divs.size();
        ISO_CHECK(throws_err(imt::Error::CapacityExceeded, [&]() {
            (void)t_sum_over.beat_markers();
        }));
    }
}

void test_pbt_suite() {
    SplitMix64 rng1(UINT64_C(0x1D01225452415449));
    for (int i = 0; i < 500; ++i) {
        auto r1 = imt::RationalRatio::create(1u + (rng1.next() % 10000u),
                                             1u + (rng1.next() % 10000u));
        auto r2 = imt::RationalRatio::create(1u + (rng1.next() % 10000u),
                                             1u + (rng1.next() % 10000u));
        auto prod = r1.checked_mul(r2);
        ISO_CHECK(prod.checked_div(r2) == r1);
        auto folded = prod.normalize_to_octave();
        ISO_CHECK(folded.num >= folded.den && folded.num < 2u * folded.den);
    }

    SplitMix64 rng2(UINT64_C(0x1D01544948414953));
    for (int i = 0; i < 500; ++i) {
        std::uint64_t total = 1u + (rng2.next() % 100u);
        std::uint64_t phrase = 1u + (rng2.next() % 200u);
        std::uint64_t gap = rng2.next() % 50u;
        auto plan = imt::tihai_solve(total, phrase, gap);
        ISO_CHECK_EQ_UINT(plan.total_span, 3u * phrase + 2u * gap);
        ISO_CHECK(plan.cycles_spanned >= 1u && plan.start_beat < total);
        ISO_CHECK_EQ_UINT((plan.start_beat + plan.total_span) % total, 0u);
    }

    SplitMix64 rng3(UINT64_C(0x1D014D504542454E));
    for (int i = 0; i < 300; ++i) {
        auto range = static_cast<std::uint8_t>(1u + (rng3.next() % 96u));
        std::int64_t max_c = static_cast<std::int64_t>(range) * 100;
        std::int64_t span = 2 * max_c + 1;
        std::int64_t c1 = -max_c + static_cast<std::int64_t>(rng3.next() % static_cast<std::uint64_t>(span));
        std::int64_t c2 = -max_c + static_cast<std::int64_t>(rng3.next() % static_cast<std::uint64_t>(span));
        auto b1 = imt::mpe_pitch_bend_14bit(c1, range);
        auto b2 = imt::mpe_pitch_bend_14bit(c2, range);
        ISO_CHECK(b1 <= imt::MIDI_PITCH_BEND_MAX && b2 <= imt::MIDI_PITCH_BEND_MAX);
        if (c1 <= c2) ISO_CHECK(b1 <= b2);
        else ISO_CHECK(b1 >= b2);
    }

    for (int i = 0; i < 50; ++i) {
        double start = static_cast<double>(rng3.next() % 2400u) - 1200.0;
        double end = static_cast<double>(rng3.next() % 2400u) - 1200.0;
        auto pts = static_cast<std::size_t>(4u + (rng3.next() % 64u));
        auto ch = static_cast<std::uint8_t>(1u + (rng3.next() % 15u));
        auto curve = imt::generate_meend_curve(start, end, 0.5, pts, imt::MeendKind::SmoothCosine);
        auto events = imt::export_ornament_note(ch, 60u, 100u, curve, imt::DEFAULT_MPE_BEND_RANGE_ST);
        auto bytes = imt::encode_midi_messages(events);
        std::size_t p = 0u;
        while (p < bytes.size()) {
            std::uint8_t status = bytes[p];
            std::size_t dlen = ((status & 0xF0u) == 0xD0u) ? 1u : 2u;
            ISO_CHECK(status >= 0x80u && p + dlen < bytes.size());
            for (std::size_t d = 1u; d <= dlen; ++d) {
                ISO_CHECK(bytes[p + d] < 0x80u);
            }
            p += 1u + dlen;
        }
    }

    SplitMix64 rng4(UINT64_C(0x1D0153434C46555A));
    const char alphabet[] = "0123456789/.\n! +-abcdefghijklmnopqrstuvwxyzINFTYnan\r\t";
    constexpr std::size_t alpha_len = sizeof(alphabet) - 1u;
    for (int i = 0; i < 300; ++i) {
        auto flen = static_cast<std::size_t>(rng4.next() % 256u);
        std::string s(flen, '\0');
        for (std::size_t k = 0u; k < flen; ++k) {
            s[k] = alphabet[static_cast<std::size_t>(rng4.next() % alpha_len)];
        }
        try {
            (void)imt::parse_scl(s);
        } catch (const imt::MusicTheoryError&) {
            // Expected for fuzzed inputs
        }
    }
}

} // namespace

int main() {
    test_shruti_and_rational();
    test_scl_and_rule_of_5();
    test_melakarta_thaat_and_raga();
    test_tala_and_tihai();
    test_ornaments_and_mpe();
    test_hostile_and_exact_boundaries();
    test_pbt_suite();
    return ISO_TEST_RESULT();
}

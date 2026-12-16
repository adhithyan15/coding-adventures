// indian_percussion_test.cpp — unit, invariant, hostile-input (CWE-20/119/125/
// 190/369/400/401/415/416/476/674/681/787/908/1333), exact-size std::vector
// boundary, Rule-of-5, and SplitMix64 PBT tests for cpp/indian-percussion (pure ISO C++17).
#include "indian_percussion.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <string>
#include <utility>
#include <vector>

namespace ind = ca::indian_percussion;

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

double calc_energy(const double* buf, std::size_t n) noexcept {
    double sum = 0.0;
    for (std::size_t i = 0u; i < n; ++i) {
        sum += buf[i] * buf[i];
    }
    return sum;
}

void assert_audio_hygienic(const std::vector<double>& buf) {
    std::uint64_t neg_zero_bits = dbl_to_bits(-0.0);
    for (double s : buf) {
        ISO_CHECK(td_isfinite(s));
        ISO_CHECK(s >= -1.0 && s <= 1.0);
        ISO_CHECK(s == 0.0 || td_abs(s) >= ind::SUBNORMAL_THRESHOLD);
        ISO_CHECK(dbl_to_bits(s) != neg_zero_bits);
    }
}

std::uint64_t pbt_bounded(ind::SplitMix64& rng, std::uint64_t n) noexcept {
    std::uint64_t threshold = (UINT64_C(0) - n) % n;
    for (;;) {
        std::uint64_t x = rng.next_u64();
        if (x >= threshold) {
            return x % n;
        }
    }
}

double pbt_unit(ind::SplitMix64& rng) noexcept {
    return static_cast<double>(rng.next_u64() >> 11u) / 9007199254740992.0;
}

template <typename Fn>
bool throws_code(Fn&& fn, ind::Error expected) {
    try {
        fn();
    } catch (const ind::PercussionError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

template <typename Fn>
bool throws_any(Fn&& fn) {
    try {
        fn();
    } catch (const ind::PercussionError&) {
        return true;
    } catch (...) {
        return false;
    }
    return false;
}

// ================================================================== //
// 1. Core Unit & Synthesis Parity Tests                              //
// ================================================================== //

void test_tabla_dayan_strokes() {
    double sr = 48000.0;
    ind::Dayan na_drum(sr);
    ind::Dayan te_drum(sr);
    ind::Dayan tun_drum(sr);

    na_drum.trigger(ind::DayanStroke::Na, 0.9);
    te_drum.trigger(ind::DayanStroke::Te, 0.9);
    tun_drum.trigger(ind::DayanStroke::Tun, 0.9);

    std::vector<double> na_buf(2400u, 0.0);
    std::vector<double> te_buf(2400u, 0.0);
    std::vector<double> tun_buf(2400u, 0.0);
    na_drum.render_block(na_buf);
    te_drum.render_block(te_buf);
    tun_drum.render_block(tun_buf);

    assert_audio_hygienic(na_buf);
    assert_audio_hygienic(te_buf);
    assert_audio_hygienic(tun_buf);

    double tail_te = calc_energy(te_buf.data() + 1200u, 1200u);
    double tail_tun = calc_energy(tun_buf.data() + 1200u, 1200u);
    ISO_CHECK(tail_tun > tail_te * 4.0);
    ISO_CHECK(calc_energy(na_buf.data(), na_buf.size()) > 1.0);
    ISO_CHECK(na_drum.max_pole_radius() < 1.0);
}

void test_tabla_bayan_and_compound_strokes() {
    double sr = 48000.0;
    ind::BayanConfig lo_cfg{};
    lo_cfg.heel_pressure = 0.0;
    ind::BayanConfig hi_cfg{};
    hi_cfg.heel_pressure = 0.95;

    ind::Bayan bayan_lo(sr, lo_cfg);
    ind::Bayan bayan_hi(sr, hi_cfg);
    bayan_lo.trigger(ind::BayanStroke::Ge, 0.9);
    bayan_hi.trigger(ind::BayanStroke::Ge, 0.9);

    std::vector<double> lo_buf(2048u, 0.0);
    std::vector<double> hi_buf(2048u, 0.0);
    bayan_lo.render_block(lo_buf);
    bayan_hi.render_block(hi_buf);

    assert_audio_hygienic(lo_buf);
    assert_audio_hygienic(hi_buf);
    double diff = 0.0;
    for (std::size_t i = 0u; i < 2048u; ++i) {
        diff += td_abs(lo_buf[i] - hi_buf[i]);
    }
    ISO_CHECK(diff > 5.0);

    ind::Tabla tabla(sr);
    ind::TablaStroke strokes[6] = {
        ind::TablaStroke::Dha(),
        ind::TablaStroke::Dhin(),
        ind::TablaStroke::Tit(),
        ind::TablaStroke::Tirakit(),
        ind::TablaStroke::Dayan(ind::DayanStroke::Tin),
        ind::TablaStroke::Bayan(ind::BayanStroke::Kat)
    };
    std::vector<double> block(2048u, 0.0);
    for (const auto& s : strokes) {
        tabla.trigger(s, 0.85);
        tabla.render_block(block);
        ISO_CHECK(calc_energy(block.data(), block.size()) > 0.1);
        assert_audio_hygienic(block);
    }
    ISO_CHECK(tabla.max_pole_radius() < 1.0);
}

void test_barrel_pot_frame_drums() {
    double sr = 44100.0;
    std::vector<double> buf(1024u, 0.0);

    ind::Mridangam mridangam(sr);
    for (auto s : {ind::MridangamStroke::Tha, ind::MridangamStroke::Thom,
                   ind::MridangamStroke::Nam, ind::MridangamStroke::Dhin,
                   ind::MridangamStroke::Chapu, ind::MridangamStroke::Gumki,
                   ind::MridangamStroke::Ki, ind::MridangamStroke::Ta}) {
        mridangam.trigger(s, 0.85);
        mridangam.render_block(buf);
        ISO_CHECK(calc_energy(buf.data(), buf.size()) > 0.05);
        assert_audio_hygienic(buf);
    }
    ISO_CHECK(mridangam.max_pole_radius() < 1.0);

    ind::Pakhawaj pakhawaj(sr);
    for (auto s : {ind::PakhawajStroke::Ta, ind::PakhawajStroke::Na,
                   ind::PakhawajStroke::Dhin, ind::PakhawajStroke::Dha,
                   ind::PakhawajStroke::Kat, ind::PakhawajStroke::Thom,
                   ind::PakhawajStroke::Ge, ind::PakhawajStroke::Ti,
                   ind::PakhawajStroke::Ra, ind::PakhawajStroke::Ki}) {
        pakhawaj.trigger(s, 0.85);
        pakhawaj.render_block(buf);
        ISO_CHECK(calc_energy(buf.data(), buf.size()) > 0.05);
        assert_audio_hygienic(buf);
    }
    ISO_CHECK(pakhawaj.max_pole_radius() < 1.0);

    ind::Ghatam ghatam(sr);
    for (auto s : {ind::GhatamStroke::Tha, ind::GhatamStroke::Ki,
                   ind::GhatamStroke::Ta, ind::GhatamStroke::Nam,
                   ind::GhatamStroke::Gumki}) {
        ghatam.trigger(s, 0.85);
        ghatam.render_block(buf);
        ISO_CHECK(calc_energy(buf.data(), buf.size()) > 0.05);
        assert_audio_hygienic(buf);
    }
    ISO_CHECK(ghatam.max_pole_radius() < 1.0);

    ind::Kanjira kanjira(sr);
    for (auto s : {ind::KanjiraStroke::Ta, ind::KanjiraStroke::Tha,
                   ind::KanjiraStroke::Ki, ind::KanjiraStroke::Nam,
                   ind::KanjiraStroke::Gumki}) {
        kanjira.trigger(s, 0.85);
        kanjira.render_block(buf);
        ISO_CHECK(calc_energy(buf.data(), buf.size()) > 0.05);
        assert_audio_hygienic(buf);
    }
    ISO_CHECK(kanjira.max_pole_radius() < 1.0);

    ind::Dholak dholak(sr);
    for (auto s : {ind::DholakStroke::Na, ind::DholakStroke::Ta,
                   ind::DholakStroke::Tin, ind::DholakStroke::Ge,
                   ind::DholakStroke::Dha, ind::DholakStroke::Dhin,
                   ind::DholakStroke::Ke}) {
        dholak.trigger(s, 0.85);
        dholak.render_block(buf);
        ISO_CHECK(calc_energy(buf.data(), buf.size()) > 0.05);
        assert_audio_hygienic(buf);
    }
    ISO_CHECK(dholak.max_pole_radius() < 1.0);
}

void test_bol_parser_and_tala_renderer() {
    auto seq = ind::parse_bols("Dha Dhin Dhin Dha | Dha Tin Tin Ta | [Ti Ra Ki Ta] - Ta Ki Ta");
    ISO_CHECK_EQ_DBL(seq.total_beats, 13.0, 1e-12);
    ISO_CHECK_EQ_UINT(seq.events.size(), 16u);
    ISO_CHECK(seq.events[4].vibhag_start);
    ISO_CHECK_EQ_DBL(seq.events[8].beat_duration, 0.25, 1e-12);
    ISO_CHECK_EQ_DBL(seq.events[9].beat_offset, 8.25, 1e-12);
    ISO_CHECK(seq.events[12].bol == ind::Bol::Rest);

    double sr = 48000.0;
    ind::TalaRenderer r1(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", true,
                         ind::PercussionInstrument::tabla_default(sr));
    ind::TalaRenderer r2(sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", true,
                         ind::PercussionInstrument::tabla_default(sr));

    std::vector<double> out1(4096u, 0.0);
    std::vector<double> out2(4096u, 0.0);
    r1.render_block(out1);
    r2.render_block(out2);
    for (std::size_t i = 0u; i < 4096u; ++i) {
        ISO_CHECK(dbl_to_bits(out1[i]) == dbl_to_bits(out2[i]));
    }
    ISO_CHECK(calc_energy(out1.data(), out1.size()) > 1.0);

    for (int i = 0; i < 80; ++i) {
        r1.render_block(out1);
        assert_audio_hygienic(out1);
    }
}

void test_empty_bol_sequence_silence() {
    auto seq = ind::parse_bols("   |   ");
    ISO_CHECK_EQ_DBL(seq.total_beats, 0.0, 1e-12);
    ISO_CHECK(seq.events.empty());

    ind::TalaRenderer renderer(48000.0, 100.0, "", true,
                               ind::PercussionInstrument::ghatam_default(48000.0));
    std::vector<double> buf(512u, 1.0);
    renderer.render_block(buf);
    for (double s : buf) {
        ISO_CHECK(dbl_to_bits(s) == 0u);
    }
}

// ================================================================== //
// 2. Hostile Inputs & Zero-CVE Security Tests                        //
// ================================================================== //

void test_hostile_non_finite_and_subnormal() {
    double non_finites[3] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    };

    for (double bad : non_finites) {
        ISO_CHECK(throws_code([&] { (void)ind::flush_denormal(bad); }, ind::Error::NonFiniteOutput));
        ISO_CHECK(throws_code([&] { (void)ind::safe_soft_clip(bad); }, ind::Error::NonFiniteOutput));
        ISO_CHECK(throws_code([&] { (void)ind::narrow_f32(bad); }, ind::Error::NonFiniteInput));
        ISO_CHECK(throws_code([&] { ind::Dayan d(bad); }, ind::Error::NonFiniteInput));

        ind::DayanConfig d_cfg{}; d_cfg.fundamental_hz = bad;
        ISO_CHECK(throws_code([&] { ind::Dayan d(48000.0, d_cfg); }, ind::Error::NonFiniteInput));

        ind::BayanConfig b_cfg{}; b_cfg.heel_pressure = bad;
        ISO_CHECK(throws_code([&] { ind::Bayan b(48000.0, b_cfg); }, ind::Error::NonFiniteInput));

        ind::MridangamConfig m_cfg{}; m_cfg.gumki_pressure = bad;
        ISO_CHECK(throws_code([&] { ind::Mridangam m(48000.0, m_cfg); }, ind::Error::NonFiniteInput));

        ind::PakhawajConfig p_cfg{}; p_cfg.cavity_coupling = bad;
        ISO_CHECK(throws_code([&] { ind::Pakhawaj p(48000.0, p_cfg); }, ind::Error::NonFiniteInput));

        ind::GhatamConfig g_cfg{}; g_cfg.shell_hz = bad;
        ISO_CHECK(throws_code([&] { ind::Ghatam g(48000.0, g_cfg); }, ind::Error::NonFiniteInput));

        ind::KanjiraConfig k_cfg{}; k_cfg.jingle_mix = bad;
        ISO_CHECK(throws_code([&] { ind::Kanjira k(48000.0, k_cfg); }, ind::Error::NonFiniteInput));

        ind::DholakConfig dh_cfg{}; dh_cfg.bass_bend = bad;
        ISO_CHECK(throws_code([&] { ind::Dholak dh(48000.0, dh_cfg); }, ind::Error::NonFiniteInput));
    }

    double sub = 1.0e-35;
    ISO_CHECK(throws_code([&] { ind::Dayan d(sub); }, ind::Error::SubnormalInput));
    ind::DayanConfig d_cfg{}; d_cfg.fundamental_hz = sub;
    ISO_CHECK(throws_code([&] { ind::Dayan d(48000.0, d_cfg); }, ind::Error::SubnormalInput));
    ISO_CHECK(throws_code([&] { ind::ModalResonator r(48000.0, 220.0, sub, 1.0); },
                          ind::Error::SubnormalInput));
    ISO_CHECK(throws_code([&] {
        ind::TalaRenderer tr(48000.0, sub, "Dha", false,
                             ind::PercussionInstrument::tabla_default(48000.0));
    }, ind::Error::SubnormalInput));

    ISO_CHECK(throws_code([&] { (void)ind::narrow_f32(static_cast<double>(FLT_MAX) * 2.0); },
                          ind::Error::OutOfRange));
    ISO_CHECK_EQ_UINT(f32_to_bits(ind::narrow_f32(-0.0)), 0u);
    ISO_CHECK_EQ_UINT(f32_to_bits(ind::narrow_f32(1.0e-35)), 0u);
}

void test_hostile_canonicalize_neg_zero_and_padding() {
    double neg_zero = -0.0;
    double tiny_neg = -1.0e-35;
    double tiny_pos = 1.0e-35;

    ind::DayanConfig d_in;
    unsigned char raw_aa[sizeof(d_in)];
    std::memset(raw_aa, 0xAA, sizeof(raw_aa));
    std::memcpy(&d_in, raw_aa, sizeof(d_in));
    d_in.fundamental_hz = 293.66;
    d_in.syahi_harmonics = neg_zero;
    d_in.damping = tiny_pos;
    d_in.seed = 1u;
    ind::DayanConfig d_cfg = d_in.validate(48000.0);
    ISO_CHECK(dbl_to_bits(d_cfg.syahi_harmonics) == 0u);
    ISO_CHECK(dbl_to_bits(d_cfg.damping) == 0u);

    ind::DayanConfig d_dirty;
    unsigned char raw_55[sizeof(d_dirty)];
    std::memset(raw_55, 0x55, sizeof(raw_55));
    std::memcpy(&d_dirty, raw_55, sizeof(d_dirty));
    d_dirty.fundamental_hz = 293.66;
    d_dirty.syahi_harmonics = 0.0;
    d_dirty.damping = 0.0;
    d_dirty.seed = 1u;
    ISO_CHECK(d_cfg == d_dirty);

    ind::BayanConfig b_in{};
    b_in.cavity_coupling = neg_zero;
    b_in.heel_pressure = tiny_pos;
    b_in.damping = neg_zero;
    ind::BayanConfig b_cfg = b_in.validate(48000.0);
    ISO_CHECK(dbl_to_bits(b_cfg.cavity_coupling) == 0u);
    ISO_CHECK(dbl_to_bits(b_cfg.heel_pressure) == 0u);
    ISO_CHECK(dbl_to_bits(b_cfg.damping) == 0u);

    ind::ModeSpec mode{1.0, neg_zero, 0.25};
    ind::ModeSpec clean_mode = mode.validate();
    ISO_CHECK(dbl_to_bits(clean_mode.gain) == 0u);

    ISO_CHECK(dbl_to_bits(ind::flush_denormal(neg_zero)) == 0u);
    ISO_CHECK(dbl_to_bits(ind::flush_denormal(tiny_neg)) == 0u);
    ISO_CHECK(dbl_to_bits(ind::flush_denormal(tiny_pos)) == 0u);
}

void test_hostile_cwe_369_and_poles_and_caps() {
    ISO_CHECK(throws_code([] { ind::Dayan d(0.0); }, ind::Error::ZeroDivision));
    ISO_CHECK(throws_code([] { ind::Dayan d(ind::MIN_SAMPLE_RATE_HZ - 1.0); },
                          ind::Error::OutOfRange));
    ISO_CHECK(throws_code([] {
        ind::TalaRenderer tr(48000.0, 0.0, "Dha", false,
                             ind::PercussionInstrument::tabla_default(48000.0));
    }, ind::Error::ZeroDivision));
    ISO_CHECK(throws_code([] {
        ind::TalaRenderer tr(48000.0, ind::MIN_TEMPO_BPM - 0.5, "Dha", false,
                             ind::PercussionInstrument::tabla_default(48000.0));
    }, ind::Error::OutOfRange));
    ISO_CHECK(throws_code([] {
        ind::TalaRenderer tr(48000.0, ind::MAX_TEMPO_BPM + 0.5, "Dha", false,
                             ind::PercussionInstrument::tabla_default(48000.0));
    }, ind::Error::OutOfRange));
    ISO_CHECK(throws_code([] { ind::ModalResonator r(48000.0, 220.0, 0.0, 1.0); },
                          ind::Error::ZeroDivision));

    for (double bad_pole : {1.0, -1.0, 0.99995, -0.99995, 2.0,
                            std::numeric_limits<double>::quiet_NaN()}) {
        ISO_CHECK(throws_any([&] { (void)ind::validate_pole_radius("p", bad_pole); }));
    }
    for (double bad_k : {0.99, -0.99, 1.0, -1.0, std::numeric_limits<double>::infinity()}) {
        ISO_CHECK(throws_any([&] { (void)ind::validate_coupling("k", bad_k); }));
    }
    ISO_CHECK(throws_any([] { ind::HelmholtzCavity c(48000.0, 120.0, 0.3, 0.99, 0.5); }));

    ISO_CHECK_EQ_DBL(ind::clamp_derived_freq_hz(5.0, 48000.0), ind::MIN_FREQ_HZ, 1e-12);
    ISO_CHECK_EQ_DBL(ind::clamp_derived_freq_hz(9000.0, 8000.0), 3600.0, 1e-12);
    ISO_CHECK_EQ_DBL(ind::clamp_derived_freq_hz(25000.0, 192000.0), 20000.0, 1e-12);

    std::vector<ind::ModeSpec> specs{{50.0, 1.0, 10.0}};
    auto bank = ind::ModalBank::from_specs(8000.0, 1000.0, specs);
    ISO_CHECK_EQ_DBL(bank.modes()[0].current_freq_hz(), 3600.0, 1e-12);
    ISO_CHECK(bank.modes()[0].pole_radius() < 1.0);
}

void test_hostile_caps_and_bol_syntax() {
    std::vector<double> big_block(ind::MAX_BLOCK_SAMPLES + 1u, 0.0);
    ind::Tabla tabla(48000.0);
    ISO_CHECK(throws_code([&] { tabla.render_block(big_block); }, ind::Error::LimitExceeded));

    ind::TalaRenderer renderer(48000.0, 120.0, "Dha Dhin", true,
                               ind::PercussionInstrument::tabla_default(48000.0));
    ISO_CHECK(throws_code([&] { renderer.render_block(big_block); }, ind::Error::LimitExceeded));

    std::vector<ind::ModeSpec> too_many(ind::MAX_MODES + 1u, {1.0, 0.5, 0.2});
    ISO_CHECK(throws_code([&] { (void)ind::ModalBank::from_specs(48000.0, 200.0, too_many); },
                          ind::Error::LimitExceeded));

    std::string ok_bol(ind::MAX_BOL_BYTES, ' ');
    ok_bol[0] = 'D'; ok_bol[1] = 'h'; ok_bol[2] = 'a';
    auto ok_seq = ind::parse_bols(ok_bol);
    ISO_CHECK_EQ_UINT(ok_seq.events.size(), 1u);

    std::string huge_bol(ind::MAX_BOL_BYTES + 1u, ' ');
    ISO_CHECK(throws_code([&] { (void)ind::parse_bols(huge_bol); }, ind::Error::LimitExceeded));

    std::string too_many_tokens;
    for (std::size_t i = 0u; i < ind::MAX_BOL_TOKENS + 1u; ++i) {
        too_many_tokens += "- ";
    }
    ISO_CHECK(too_many_tokens.size() <= ind::MAX_BOL_BYTES);
    ISO_CHECK(throws_code([&] { (void)ind::parse_bols(too_many_tokens); },
                          ind::Error::LimitExceeded));

    std::string over_subdiv = "[";
    for (std::size_t i = 0u; i < ind::MAX_SUBDIV + 1u; ++i) {
        over_subdiv += "Ta ";
    }
    over_subdiv += "]";
    ISO_CHECK(throws_code([&] { (void)ind::parse_bols(over_subdiv); },
                          ind::Error::LimitExceeded));

    ISO_CHECK(ind::parse_bols("[[[[Dha]]]]").events.size() == 1u);
    ISO_CHECK(throws_code([] { (void)ind::parse_bols("[[[[[Dha]]]]]"); },
                          ind::Error::LimitExceeded));

    for (const char* bad_bol : {"[Dha Dhin", "Dha ]", "[]", "Dha | []",
                                "Dha UnknownSyllable", "Dha \x07", "Dha \xE0\xA4\xA7"}) {
        ISO_CHECK(throws_code([&] { (void)ind::parse_bols(bad_bol); }, ind::Error::SyntaxError));
    }
    const char nul_bol[8] = {'D', 'h', 'a', '\0', 'D', 'h', 'i', 'n'};
    ISO_CHECK(throws_code([&] { (void)ind::parse_bols(nul_bol, 8u); }, ind::Error::SyntaxError));
}

void test_hostile_atomicity_pointers_and_boundaries() {
    double sr = 48000.0;
    double nan_v = std::numeric_limits<double>::quiet_NaN();
    double inf_v = std::numeric_limits<double>::infinity();
    double ninf_v = -std::numeric_limits<double>::infinity();
    std::vector<double> one_sample(1u, 0.0);

    {
        ind::Tabla tabla(sr);
        tabla.trigger(ind::TablaStroke::Dha(), 0.8);
        ind::Tabla t_snap = tabla;
        ISO_CHECK(throws_any([&] { tabla.trigger(ind::TablaStroke::Dhin(), nan_v); }));
        ISO_CHECK(throws_any([&] { tabla.trigger(ind::TablaStroke::Dhin(), 1.5); }));
        ISO_CHECK(throws_any([&] { tabla.set_heel_pressure(-0.1); }));
        ISO_CHECK(tabla == t_snap);
        ISO_CHECK(throws_code([&] { tabla.render_block(nullptr, 4u); },
                              ind::Error::NullPointer));
        tabla.render_block(nullptr, 0u);
        tabla.render_block(one_sample);
    }

    {
        ind::Bayan bayan(sr);
        bayan.trigger(ind::BayanStroke::Ge, 0.7);
        ind::Bayan b_snap = bayan;
        ISO_CHECK(throws_any([&] { bayan.set_heel_pressure(inf_v); }));
        ISO_CHECK(throws_any([&] { bayan.trigger(ind::BayanStroke::Kat, -0.5); }));
        ISO_CHECK(bayan == b_snap);
    }

    {
        ind::Dayan dayan(sr);
        dayan.trigger(ind::DayanStroke::Na, 0.7);
        ind::Dayan d_snap = dayan;
        ISO_CHECK(throws_any([&] { dayan.trigger(ind::DayanStroke::Tin, 2.0); }));
        ISO_CHECK(dayan == d_snap);
        ISO_CHECK(throws_code([&] {
            dayan.render_block(reinterpret_cast<double*>(&dayan), 1u);
        }, ind::Error::InvalidConfiguration));
    }

    {
        ind::Mridangam mridangam(sr);
        mridangam.trigger(ind::MridangamStroke::Thom, 0.8);
        ind::Mridangam m_snap = mridangam;
        ISO_CHECK(throws_any([&] { mridangam.set_gumki_pressure(1.2); }));
        ISO_CHECK(throws_any([&] { mridangam.trigger(ind::MridangamStroke::Chapu, nan_v); }));
        ISO_CHECK(mridangam == m_snap);
        mridangam.render_block(one_sample);
    }

    {
        ind::Pakhawaj pakhawaj(sr);
        pakhawaj.trigger(ind::PakhawajStroke::Dha, 0.8);
        ind::Pakhawaj p_snap = pakhawaj;
        ISO_CHECK(throws_any([&] { pakhawaj.set_gumki_pressure(-0.01); }));
        ISO_CHECK(throws_any([&] { pakhawaj.trigger(ind::PakhawajStroke::Kat, ninf_v); }));
        ISO_CHECK(pakhawaj == p_snap);
        pakhawaj.render_block(one_sample);
    }

    {
        ind::Ghatam ghatam(sr);
        ghatam.trigger(ind::GhatamStroke::Gumki, 0.8);
        ind::Ghatam g_snap = ghatam;
        ISO_CHECK(throws_any([&] { ghatam.set_gumki_pressure(nan_v); }));
        ISO_CHECK(throws_any([&] { ghatam.trigger(ind::GhatamStroke::Ki, 1.1); }));
        ISO_CHECK(ghatam == g_snap);
        ghatam.render_block(one_sample);
    }

    {
        ind::Kanjira kanjira(sr);
        kanjira.trigger(ind::KanjiraStroke::Tha, 0.8);
        ind::Kanjira k_snap = kanjira;
        ISO_CHECK(throws_any([&] { kanjira.set_pitch_bend(2.0); }));
        ISO_CHECK(throws_any([&] { kanjira.trigger(ind::KanjiraStroke::Nam, -1.0); }));
        ISO_CHECK(kanjira == k_snap);
        kanjira.render_block(one_sample);
    }

    {
        ind::Dholak dholak(sr);
        dholak.trigger(ind::DholakStroke::Dha, 0.8);
        ind::Dholak dh_snap = dholak;
        ISO_CHECK(throws_any([&] { dholak.set_bass_bend(-0.5); }));
        ISO_CHECK(throws_any([&] { dholak.trigger(ind::DholakStroke::Ge, nan_v); }));
        ISO_CHECK(dholak == dh_snap);
        dholak.render_block(one_sample);
    }

    {
        ind::TalaRenderer tala(sr, 120.0, "Dha Dhin Dhin Dha", true,
                               ind::PercussionInstrument::tabla_default(sr));
        std::vector<double> tmp(256u, 0.0);
        tala.render_block(tmp);
        ind::TalaRenderer tr_snap = tala;
        ISO_CHECK(throws_any([&] { tala.load_bols("Dha [Unclosed"); }));
        ISO_CHECK(throws_any([&] { tala.set_tempo_bpm(900.0); }));
        std::vector<double> too_big(ind::MAX_BLOCK_SAMPLES + 1u, 0.0);
        ISO_CHECK(throws_any([&] { tala.render_block(too_big); }));
        ISO_CHECK(tala == tr_snap);

        tala.render_block(one_sample);
        assert_audio_hygienic(one_sample);

        ind::TalaRenderer tr_before_move = tala;
        ind::TalaRenderer moved_tala(std::move(tala));
        ISO_CHECK(moved_tala == tr_before_move);
    }

    // Null pointer & exact-size std::vector(1) boundary tests
    ISO_CHECK(throws_code([&] { (void)ind::ModalBank::from_specs(sr, 220.0, nullptr, 1u); },
                          ind::Error::NullPointer));
    ISO_CHECK(throws_code([&] { (void)ind::parse_bols(nullptr, 4u); },
                          ind::Error::NullPointer));

    // Bounded const char* overloads (CWE-476 / CWE-400) & parse_bol_token length bound
    {
        const char* null_cstr = nullptr;
        std::vector<char> unterminated_over_max(ind::MAX_BOL_BYTES + 1u, 'a');
        std::string_view huge_tok(unterminated_over_max.data(), unterminated_over_max.size());
        ISO_CHECK(throws_code([&] { (void)ind::parse_bol_token(null_cstr); },
                              ind::Error::NullPointer));
        ISO_CHECK(throws_code([&] { (void)ind::parse_bol_token(unterminated_over_max.data()); },
                              ind::Error::LimitExceeded));
        ISO_CHECK(throws_code([&] { (void)ind::parse_bol_token(huge_tok); },
                              ind::Error::LimitExceeded));
        ISO_CHECK(ind::parse_bol_token("Dha") == ind::Bol::Dha);
        ISO_CHECK(ind::parse_bol_token(std::string("Dhin")) == ind::Bol::Dhin);

        ISO_CHECK(throws_code([&] { (void)ind::parse_bols(null_cstr); },
                              ind::Error::NullPointer));
        ISO_CHECK(throws_code([&] { (void)ind::parse_bols(nullptr); },
                              ind::Error::NullPointer));
        ISO_CHECK(throws_code([&] { (void)ind::parse_bols(unterminated_over_max.data()); },
                              ind::Error::LimitExceeded));

        ISO_CHECK(throws_code([&] {
            ind::TalaRenderer bad(sr, 120.0, null_cstr, true,
                                  ind::PercussionInstrument::tabla_default(sr));
        }, ind::Error::NullPointer));
        ISO_CHECK(throws_code([&] {
            ind::TalaRenderer bad(sr, 120.0, unterminated_over_max.data(), true,
                                  ind::PercussionInstrument::tabla_default(sr));
        }, ind::Error::LimitExceeded));

        ind::TalaRenderer tr_cstr(sr, 120.0, "Dha - - -", true,
                                  ind::PercussionInstrument::tabla_default(sr));
        ind::TalaRenderer tr_cstr_snap = tr_cstr;
        ISO_CHECK(throws_code([&] { tr_cstr.load_bols(null_cstr); },
                              ind::Error::NullPointer));
        ISO_CHECK(throws_code([&] { tr_cstr.load_bols(unterminated_over_max.data()); },
                              ind::Error::LimitExceeded));
        ISO_CHECK(tr_cstr == tr_cstr_snap);
        tr_cstr.load_bols("- - -");
        std::vector<double> rest_buf(128u, 0.0);
        tr_cstr.render_block(rest_buf);
        assert_audio_hygienic(rest_buf);
    }

    std::vector<ind::ModeSpec> one_spec(1u, ind::ModeSpec{1.0, 1.0, 0.25});
    std::vector<double> one_weight(1u, 0.75);
    auto one_bank = ind::ModalBank::from_specs(sr, 220.0, one_spec);
    one_bank.configure_stroke(one_weight, 1.0);
    ISO_CHECK(td_isfinite(one_bank.process_sample(0.5)));
}

void test_hostile_late_subdivision_and_live_bend() {
    ISO_CHECK(throws_code([] {
        ind::TalaRenderer tr(384000.0, 120.0, "Dha Dhin", true,
                             ind::PercussionInstrument::tabla_default(8000.0));
    }, ind::Error::InvalidConfiguration));

    const char* deep_late =
        "[- - - - - - - - - - - - - - - "
        "[- - - - - - - - - - - - - - - "
        "[- - - - - - - - - - - - - - - Dha]]]";
    ind::TalaRenderer renderer(8000.0, 400.0, deep_late, false,
                               ind::PercussionInstrument::tabla_default(8000.0));
    std::vector<double> cycle(1200u, 0.0);
    renderer.render_block(cycle);
    double peak = 0.0;
    for (double s : cycle) {
        double a = td_abs(s);
        if (a > peak) peak = a;
    }
    ISO_CHECK(peak > 0.002);

    ind::Bayan bayan_a(48000.0);
    ind::Bayan bayan_b(48000.0);
    bayan_a.trigger(ind::BayanStroke::Ge, 0.9);
    bayan_b.trigger(ind::BayanStroke::Ge, 0.9);
    std::vector<double> warm(256u, 0.0);
    bayan_a.render_block(warm);
    bayan_b.render_block(warm);
    bayan_b.set_heel_pressure(0.95);
    std::vector<double> out_a(512u, 0.0);
    std::vector<double> out_b(512u, 0.0);
    bayan_a.render_block(out_a);
    bayan_b.render_block(out_b);
    double diff = 0.0;
    for (std::size_t i = 0u; i < 512u; ++i) {
        diff += td_abs(out_a[i] - out_b[i]);
    }
    ISO_CHECK(diff > 0.5);
}

// ================================================================== //
// 3. SplitMix64 Property-Based Tests                                 //
// ================================================================== //

void test_pbt_all_instruments() {
    ind::SplitMix64 rng(UINT64_C(0x1D04BEEFCAFE0001));
    ind::TablaStroke tabla_strokes[4] = {
        ind::TablaStroke::Dha(), ind::TablaStroke::Dhin(),
        ind::TablaStroke::Tit(), ind::TablaStroke::Tirakit()
    };
    ind::MridangamStroke mrid_strokes[8] = {
        ind::MridangamStroke::Tha, ind::MridangamStroke::Thom,
        ind::MridangamStroke::Nam, ind::MridangamStroke::Dhin,
        ind::MridangamStroke::Chapu, ind::MridangamStroke::Gumki,
        ind::MridangamStroke::Ki, ind::MridangamStroke::Ta
    };
    ind::PakhawajStroke pakh_strokes[10] = {
        ind::PakhawajStroke::Ta, ind::PakhawajStroke::Na,
        ind::PakhawajStroke::Dhin, ind::PakhawajStroke::Dha,
        ind::PakhawajStroke::Kat, ind::PakhawajStroke::Thom,
        ind::PakhawajStroke::Ge, ind::PakhawajStroke::Ti,
        ind::PakhawajStroke::Ra, ind::PakhawajStroke::Ki
    };
    ind::GhatamStroke ghat_strokes[5] = {
        ind::GhatamStroke::Tha, ind::GhatamStroke::Ki,
        ind::GhatamStroke::Ta, ind::GhatamStroke::Nam,
        ind::GhatamStroke::Gumki
    };
    ind::KanjiraStroke kanj_strokes[5] = {
        ind::KanjiraStroke::Ta, ind::KanjiraStroke::Tha,
        ind::KanjiraStroke::Ki, ind::KanjiraStroke::Nam,
        ind::KanjiraStroke::Gumki
    };
    ind::DholakStroke dhol_strokes[7] = {
        ind::DholakStroke::Na, ind::DholakStroke::Ta,
        ind::DholakStroke::Tin, ind::DholakStroke::Ge,
        ind::DholakStroke::Dha, ind::DholakStroke::Dhin,
        ind::DholakStroke::Ke
    };

    std::vector<double> b1(512u, 0.0);
    std::vector<double> b2(512u, 0.0);

    for (int iter = 0; iter < 40; ++iter) {
        double sr = 8000.0 + pbt_unit(rng) * 184000.0;
        double max_f = (sr * 0.30 < 1200.0) ? (sr * 0.30) : 1200.0;
        double span = (max_f - 120.0 > 40.0) ? (max_f - 120.0) : 40.0;
        double f_treble = 120.0 + pbt_unit(rng) * span;
        double f_bass = 45.0 + pbt_unit(rng) * 100.0;
        std::uint64_t seed = rng.next_u64();
        double vel = 0.1 + pbt_unit(rng) * 0.9;

        {
            ind::TablaConfig t_cfg{
                {f_treble, pbt_unit(rng), pbt_unit(rng), seed},
                {f_bass, f_bass * 1.35, pbt_unit(rng) * 0.85, pbt_unit(rng), pbt_unit(rng), seed ^ 1u},
                0.5 + pbt_unit(rng),
                0.5 + pbt_unit(rng)
            };
            ind::Tabla t1(sr, t_cfg);
            ind::Tabla t2(sr, t_cfg);
            auto ts = tabla_strokes[static_cast<std::size_t>(pbt_bounded(rng, 4u))];
            t1.trigger(ts, vel);
            t2.trigger(ts, vel);
            t1.render_block(b1);
            t2.render_block(b2);
            for (std::size_t i = 0u; i < 512u; ++i) {
                ISO_CHECK(dbl_to_bits(b1[i]) == dbl_to_bits(b2[i]));
            }
            assert_audio_hygienic(b1);
            ISO_CHECK(t1.max_pole_radius() < 1.0);
        }

        {
            ind::Mridangam m(sr, {f_treble, f_bass, f_bass * 1.3, pbt_unit(rng) * 0.85,
                                  pbt_unit(rng), pbt_unit(rng), seed});
            m.trigger(mrid_strokes[static_cast<std::size_t>(pbt_bounded(rng, 8u))], vel);
            m.render_block(b1);
            assert_audio_hygienic(b1);
            ISO_CHECK(m.max_pole_radius() < 1.0);
        }

        {
            ind::Pakhawaj p(sr, {f_treble * 0.7, f_bass, f_bass * 1.3, pbt_unit(rng) * 0.85,
                                 pbt_unit(rng), pbt_unit(rng), seed});
            p.trigger(pakh_strokes[static_cast<std::size_t>(pbt_bounded(rng, 10u))], vel);
            p.render_block(b1);
            assert_audio_hygienic(b1);
            ISO_CHECK(p.max_pole_radius() < 1.0);
        }

        {
            ind::Ghatam g(sr, {f_treble, f_bass, pbt_unit(rng) * 0.85,
                               pbt_unit(rng), pbt_unit(rng), seed});
            g.trigger(ghat_strokes[static_cast<std::size_t>(pbt_bounded(rng, 5u))], vel);
            g.render_block(b1);
            assert_audio_hygienic(b1);
            ISO_CHECK(g.max_pole_radius() < 1.0);
        }

        {
            ind::Kanjira k(sr, {f_bass, pbt_unit(rng), pbt_unit(rng), pbt_unit(rng), seed});
            k.trigger(kanj_strokes[static_cast<std::size_t>(pbt_bounded(rng, 5u))], vel);
            k.render_block(b1);
            assert_audio_hygienic(b1);
            ISO_CHECK(k.max_pole_radius() < 1.0);
        }

        {
            ind::Dholak d(sr, {f_treble, f_bass, f_bass * 1.3, pbt_unit(rng) * 0.85,
                               pbt_unit(rng), pbt_unit(rng), seed});
            d.trigger(dhol_strokes[static_cast<std::size_t>(pbt_bounded(rng, 7u))], vel);
            d.render_block(b1);
            assert_audio_hygienic(b1);
            ISO_CHECK(d.max_pole_radius() < 1.0);
        }
    }
}

void test_pbt_bol_and_tala() {
    const char* syllables[22] = {
        "Dha", "Dhin", "Tin", "Ta", "Na", "Tun", "Te", "Ti", "Re", "Ge", "Ke",
        "Kat", "Tit", "Tirakit", "Tha", "Thom", "Nam", "Chapu", "Gumki", "Ki", "Ra", "-"
    };
    ind::SplitMix64 rng(UINT64_C(0x1D04123456789ABC));
    std::vector<double> block(1024u, 0.0);

    for (int iter = 0; iter < 40; ++iter) {
        std::string expr;
        std::size_t beats = static_cast<std::size_t>(4u + pbt_bounded(rng, 12u));
        for (std::size_t b = 0u; b < beats; ++b) {
            if (b > 0u && (b % 4u) == 0u) {
                expr += " | ";
            } else if (b > 0u) {
                expr.push_back(' ');
            }
            if (pbt_bounded(rng, 4u) == 0u) {
                std::size_t sub = static_cast<std::size_t>(2u + pbt_bounded(rng, 4u));
                expr.push_back('[');
                for (std::size_t s = 0u; s < sub; ++s) {
                    if (s > 0u) expr.push_back(' ');
                    expr += syllables[static_cast<std::size_t>(pbt_bounded(rng, 22u))];
                }
                expr.push_back(']');
            } else {
                expr += syllables[static_cast<std::size_t>(pbt_bounded(rng, 22u))];
            }
        }

        auto seq = ind::parse_bols(expr);
        ISO_CHECK(seq.events.size() <= ind::MAX_BOL_TOKENS);
        ISO_CHECK_EQ_DBL(seq.total_beats, static_cast<double>(beats), 1e-9);
        for (std::size_t i = 1u; i < seq.events.size(); ++i) {
            ISO_CHECK(seq.events[i].beat_offset >= seq.events[i - 1u].beat_offset);
        }

        double sr = 24000.0 + pbt_unit(rng) * 24000.0;
        double tempo = ind::MIN_TEMPO_BPM + pbt_unit(rng) * (ind::MAX_TEMPO_BPM - ind::MIN_TEMPO_BPM);
        auto make_inst = [&](int k) -> ind::PercussionInstrument {
            switch (k % 6) {
                case 0: return ind::PercussionInstrument::tabla_default(sr);
                case 1: return ind::PercussionInstrument::mridangam_default(sr);
                case 2: return ind::PercussionInstrument::pakhawaj_default(sr);
                case 3: return ind::PercussionInstrument::ghatam_default(sr);
                case 4: return ind::PercussionInstrument::kanjira_default(sr);
                default: return ind::PercussionInstrument::dholak_default(sr);
            }
        };
        ind::TalaRenderer renderer(sr, tempo, expr, true, make_inst(iter));
        for (int i = 0; i < 8; ++i) {
            renderer.render_block(block);
            assert_audio_hygienic(block);
        }
        ISO_CHECK(renderer.max_pole_radius() < 1.0);
    }
}

double goertzel_power(const std::vector<double>& samples, double sample_rate_hz,
                      double freq_hz) noexcept {
    double omega = ind::detail::IND_TWO_PI * freq_hz / sample_rate_hz;
    double coeff = 2.0 * ind::detail::d_cos(omega);
    double s_prev = 0.0;
    double s_prev2 = 0.0;
    for (double x : samples) {
        double s = x + coeff * s_prev - s_prev2;
        s_prev2 = s_prev;
        s_prev = s;
    }
    return s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2;
}

double band_energy(const std::vector<double>& samples, double sr,
                   double lo_hz, double hi_hz) noexcept {
    double n = static_cast<double>(samples.size());
    double k_lo = lo_hz * n / sr;
    double fl_lo = ind::detail::d_floor(k_lo);
    double ce_lo = (k_lo > fl_lo) ? (fl_lo + 1.0) : fl_lo;
    std::size_t k_start = (ce_lo >= 1.0) ? static_cast<std::size_t>(ce_lo) : 1u;
    double fl_hi = ind::detail::d_floor(hi_hz * n / sr);
    std::size_t k_end = (fl_hi >= static_cast<double>(k_start))
                            ? static_cast<std::size_t>(fl_hi)
                            : k_start;
    double total = 0.0;
    for (std::size_t k = k_start; k <= k_end; ++k) {
        total += goertzel_power(samples, sr, (static_cast<double>(k) * sr) / n);
    }
    return total;
}

void test_acoustic_spectral_warmth_and_parity() {
    double sr = 48000.0;

    // 1. Bayan Ge: low-frequency bass (60..250 Hz) strongly dominates metallic > 1200 Hz.
    ind::Bayan bayan(sr);
    bayan.trigger(ind::BayanStroke::Ge, 0.9);
    std::vector<double> ge_buf(4096u, 0.0);
    bayan.render_block(ge_buf);
    assert_audio_hygienic(ge_buf);
    double ge_low = band_energy(ge_buf, sr, 60.0, 250.0);
    double ge_high = band_energy(ge_buf, sr, 1200.0, 6000.0);
    ISO_CHECK(ge_low > ge_high * 20.0);

    // 2. Tabla Dha: low-frequency Bayan anchor (60..250 Hz) dominates > 1200 Hz.
    ind::Tabla tabla(sr);
    tabla.trigger(ind::TablaStroke::Dha(), 0.9);
    std::vector<double> dha_buf(4096u, 0.0);
    tabla.render_block(dha_buf);
    assert_audio_hygienic(dha_buf);
    double dha_low = band_energy(dha_buf, sr, 60.0, 250.0);
    double dha_high = band_energy(dha_buf, sr, 1200.0, 6000.0);
    ISO_CHECK(dha_low > dha_high * 8.0);

    // 3. Dayan Na: concentrated in 1st/2nd/3rd harmonics rather than harsh 4th/5th ring.
    ind::Dayan dayan(sr);
    dayan.trigger(ind::DayanStroke::Na, 0.9);
    std::vector<double> na_buf(4096u, 0.0);
    dayan.render_block(na_buf);
    assert_audio_hygienic(na_buf);
    double na_warm = band_energy(na_buf, sr, 240.0, 960.0);
    double na_harsh = band_energy(na_buf, sr, 1100.0, 3000.0);
    ISO_CHECK(na_warm > na_harsh * 8.0);

    // 4. StrikeExcitation noise LP reduces high-frequency energy vs near-bypass.
    ind::StrikeExcitation lp_exc(sr, 77u);
    lp_exc.set_noise_cutoff_hz(700.0);
    lp_exc.trigger(0.9, 2.0, 0.5, 15.0, 0.0, 0.0, 20.0);
    ind::StrikeExcitation raw_exc(sr, 77u);
    raw_exc.set_noise_cutoff_hz(20000.0);
    raw_exc.trigger(0.9, 2.0, 0.5, 15.0, 0.0, 0.0, 20.0);
    std::vector<double> lp_noise(1024u, 0.0);
    std::vector<double> raw_noise(1024u, 0.0);
    for (std::size_t i = 0u; i < 1024u; ++i) {
        lp_noise[i] = lp_exc.next_step().first;
        raw_noise[i] = raw_exc.next_step().first;
    }
    double lp_hi = band_energy(lp_noise, sr, 2000.0, 10000.0);
    double raw_hi = band_energy(raw_noise, sr, 2000.0, 10000.0);
    ISO_CHECK(lp_hi * 10.0 < raw_hi);

    // 5. Hostile validation & transactional atomicity on set_noise_cutoff_hz.
    ind::StrikeExcitation exc_snap = lp_exc;
    double non_finites[3] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity()
    };
    for (double bad : non_finites) {
        ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(bad); },
                              ind::Error::NonFiniteInput));
    }
    ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(0.0); }, ind::Error::ZeroDivision));
    ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(-0.0); }, ind::Error::ZeroDivision));
    ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(1.0e-35); },
                          ind::Error::SubnormalInput));
    ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(-500.0); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(19.9); }, ind::Error::OutOfRange));
    ISO_CHECK(throws_code([&] { lp_exc.set_noise_cutoff_hz(25000.0); }, ind::Error::OutOfRange));
    ISO_CHECK(lp_exc == exc_snap);
    ind::StrikeExcitation exc_8k(8000.0, 1u);
    ISO_CHECK(throws_code([&] { exc_8k.set_noise_cutoff_hz(4000.0); }, ind::Error::OutOfRange));

    // 6. Deterministic parity reference checks for Dha, Dhin, Ge, Na (< 1e-6).
    ind::Tabla tabla_dhin(sr);
    tabla_dhin.trigger(ind::TablaStroke::Dhin(), 0.9);
    std::vector<double> dhin_buf(4096u, 0.0);
    tabla_dhin.render_block(dhin_buf);
    assert_audio_hygienic(dhin_buf);

    struct ParityCase {
        const std::vector<double>* buf;
        double pts[6];
        double exp_sum;
    };
    const ParityCase cases[4] = {
        {&dha_buf,
         {8.42265147826e-4, 1.11517328042e-2, 6.16264054248e-2,
          2.97923653890e-1, -3.48598165161e-1, 1.40028392395e-1},
         1.10520335705e3},
        {&dhin_buf,
         {6.22721929450e-4, 8.79619981251e-3, 7.91818320490e-2,
          3.47418242156e-1, -3.49614969785e-1, 1.22395131176e-1},
         1.11125135368e3},
        {&ge_buf,
         {-1.81581345982e-4, -5.31387090662e-3, 2.64061852016e-2,
          2.37253443998e-1, -3.39975516584e-1, 1.13925292100e-1},
         9.27921334920e2},
        {&na_buf,
         {1.48505837427e-3, 2.47146302121e-2, 3.98567602557e-2,
          1.48231347344e-2, 8.48920592435e-2, -2.01677628675e-3},
         1.90646835049e2}
    };
    const std::size_t indices[6] = {0u, 15u, 63u, 255u, 1023u, 4095u};
    for (const auto& c : cases) {
        for (std::size_t j = 0u; j < 6u; ++j) {
            ISO_CHECK_EQ_DBL((*c.buf)[indices[j]], c.pts[j], 1.0e-6);
        }
        double sum_abs = 0.0;
        for (double x : *c.buf) {
            sum_abs += td_abs(x);
        }
        ISO_CHECK_EQ_DBL(sum_abs, c.exp_sum, 1.0e-6);
    }
}

} // namespace

int main() {
    using TestFn = void (*)();
    const TestFn tests[] = {
        test_tabla_dayan_strokes,
        test_tabla_bayan_and_compound_strokes,
        test_barrel_pot_frame_drums,
        test_bol_parser_and_tala_renderer,
        test_empty_bol_sequence_silence,
        test_hostile_non_finite_and_subnormal,
        test_hostile_canonicalize_neg_zero_and_padding,
        test_hostile_cwe_369_and_poles_and_caps,
        test_hostile_caps_and_bol_syntax,
        test_hostile_atomicity_pointers_and_boundaries,
        test_hostile_late_subdivision_and_live_bend,
        test_pbt_all_instruments,
        test_pbt_bol_and_tala,
        test_acoustic_spectral_warmth_and_parity
    };
    for (TestFn fn : tests) {
        fn();
    }
    return ISO_TEST_RESULT();
}

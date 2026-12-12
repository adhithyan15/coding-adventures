// midi_core_test.cpp — unit, Warrant oracle, exact-length heap boundary,
//                      hostile-input, and SplitMix64 PBT suite for cpp/midi-core.
#include "midi_core.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <vector>

namespace mc = ca::midi_core;

namespace {

template <typename F>
bool throws_err(mc::MidiError expected, F&& fn) {
    try {
        fn();
    } catch (const mc::MidiException& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

template <typename F>
bool throws_any(F&& fn) {
    try {
        fn();
    } catch (const mc::MidiException&) {
        return true;
    } catch (...) {
        return false;
    }
    return false;
}

std::vector<std::uint8_t> build_smf(
    std::uint16_t format,
    std::uint16_t tracks,
    std::uint16_t division,
    const std::vector<std::vector<std::uint8_t>>& chunks) {
    std::vector<std::uint8_t> out;
    out.push_back('M'); out.push_back('T'); out.push_back('h'); out.push_back('d');
    mc::detail::push_be_u32(out, 6u);
    mc::detail::push_be_u16(out, format);
    mc::detail::push_be_u16(out, tracks);
    mc::detail::push_be_u16(out, division);
    for (const auto& chunk : chunks) {
        out.push_back('M'); out.push_back('T'); out.push_back('r'); out.push_back('k');
        mc::detail::push_be_u32(out, static_cast<std::uint32_t>(chunk.size()));
        out.insert(out.end(), chunk.begin(), chunk.end());
    }
    return out;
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
        std::uint64_t threshold = (UINT64_C(0) - n) % n;
        for (;;) {
            std::uint64_t x = next();
            if (x >= threshold) return x % n;
        }
    }
};

void test_warrant_examples() {
    ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [] {
        (void)mc::decode_vlq_checked(std::vector<std::uint8_t>{});
    }));

    auto d0 = mc::decode_vlq_checked(std::vector<std::uint8_t>{0x00u});
    ISO_CHECK_EQ_UINT(d0.value, 0u);
    ISO_CHECK_EQ_UINT(d0.consumed, 1u);

    auto d7f = mc::decode_vlq_checked(std::vector<std::uint8_t>{0x7Fu});
    ISO_CHECK_EQ_UINT(d7f.value, 127u);
    ISO_CHECK_EQ_UINT(d7f.consumed, 1u);

    auto d128 = mc::decode_vlq_checked(std::vector<std::uint8_t>{0x81u, 0x00u});
    ISO_CHECK_EQ_UINT(d128.value, 128u);
    ISO_CHECK_EQ_UINT(d128.consumed, 2u);

    auto dmax = mc::decode_vlq_checked(
        std::vector<std::uint8_t>{0xFFu, 0xFFu, 0xFFu, 0x7Fu});
    ISO_CHECK_EQ_UINT(dmax.value, 268435455u);
    ISO_CHECK_EQ_UINT(dmax.consumed, 4u);

    ISO_CHECK(throws_err(mc::MidiError::VlqTooLong, [] {
        (void)mc::decode_vlq_checked(
            std::vector<std::uint8_t>{0x81u, 0x80u, 0x80u, 0x80u, 0x00u});
    }));
    ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [] {
        (void)mc::decode_vlq_checked(std::vector<std::uint8_t>{0x81u});
    }));

    ISO_CHECK(mc::encode_vlq(0u) == (std::vector<std::uint8_t>{0x00u}));
    ISO_CHECK(mc::encode_vlq(127u) == (std::vector<std::uint8_t>{0x7Fu}));
    ISO_CHECK(mc::encode_vlq(128u) == (std::vector<std::uint8_t>{0x81u, 0x00u}));
    ISO_CHECK(mc::encode_vlq(268435455u) ==
              (std::vector<std::uint8_t>{0xFFu, 0xFFu, 0xFFu, 0x7Fu}));
    ISO_CHECK(throws_err(mc::MidiError::VlqOverflow, [] {
        (void)mc::encode_vlq(268435456u);
    }));

    ISO_CHECK(mc::mpe_pitch_bend_cents_x1000(8192u, 48u) == 0);
    ISO_CHECK(mc::mpe_pitch_bend_cents_x1000(0u, 48u) == INT64_C(-4800000));
    ISO_CHECK(mc::mpe_pitch_bend_cents_x1000(16383u, 48u) == INT64_C(4799414));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::mpe_pitch_bend_cents_x1000(16384u, 48u);
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::mpe_pitch_bend_cents_x1000(8192u, 97u);
    }));

    ISO_CHECK(mc::ticks_to_samples_checked(480u, 480u, 500000u, 48000u) == UINT64_C(24000));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::ticks_to_samples_checked(480u, 0u, 500000u, 48000u);
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::ticks_to_samples_checked(480u, 480u, 0u, 48000u);
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::ticks_to_samples_checked(480u, 480u, 500000u, 0u);
    }));
    ISO_CHECK(throws_err(mc::MidiError::ArithmeticOverflow, [] {
        (void)mc::ticks_to_samples_checked(UINT64_MAX, 1u, 16777215u, 384000u);
    }));
    ISO_CHECK(mc::ticks_to_micros_checked(480u, 480u, 500000u) == UINT64_C(500000));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::ticks_to_micros_checked(480u, 0u, 500000u);
    }));
}

void test_exact_heap_boundaries_and_null_guards() {
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::decode_vlq(nullptr, 0u);
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
        (void)mc::parse_smf(nullptr, 14u);
    }));
    ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [] {
        (void)mc::parse_smf(std::vector<std::uint8_t>{});
    }));

    const std::vector<std::uint8_t> full_hdr{
        'M','T','h','d', 0,0,0,6, 0,0, 0,1, 0x01u,0xE0u,
        'M','T','r','k', 0,0,0,4
    };
    for (std::size_t len = 1u; len < full_hdr.size(); ++len) {
        std::unique_ptr<std::uint8_t[]> exact(new std::uint8_t[len]);
        std::memcpy(exact.get(), full_hdr.data(), len);
        ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [&] {
            (void)mc::parse_smf(exact.get(), len);
        }));
    }

    const std::vector<std::uint8_t> vlq_trunc{0x81u, 0x80u, 0x80u};
    for (std::size_t len = 1u; len <= 3u; ++len) {
        std::unique_ptr<std::uint8_t[]> exact(new std::uint8_t[len]);
        std::memcpy(exact.get(), vlq_trunc.data(), len);
        ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [&] {
            (void)mc::decode_vlq(exact.get(), len);
        }));
    }

    auto trunc_sysex = build_smf(0u, 1u, 480u, {{0x00u, 0xF0u, 0x05u, 0x7Eu, 0x7Fu}});
    {
        std::unique_ptr<std::uint8_t[]> exact(new std::uint8_t[trunc_sysex.size()]);
        std::memcpy(exact.get(), trunc_sysex.data(), trunc_sysex.size());
        ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [&] {
            (void)mc::parse_smf(exact.get(), trunc_sysex.size());
        }));
    }

    auto trunc_meta = build_smf(0u, 1u, 480u, {{0x00u, 0xFFu, 0x03u, 0x04u, 0x41u}});
    ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [&] {
        (void)mc::parse_smf(trunc_meta);
    }));

    /* 1-byte std::vector structural-before-scan boundaries */
    {
        std::vector<std::uint8_t> one{0x81u};
        ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [&] {
            (void)mc::decode_vlq(one.data(), one.size());
        }));
        ISO_CHECK(throws_err(mc::MidiError::UnexpectedEof, [&] {
            (void)mc::parse_smf(one.data(), one.size());
        }));
        std::vector<std::uint8_t> hdr_over{
            'M','T','h','d', 0,0,0,6, 0,1, 0,static_cast<std::uint8_t>(mc::MAX_TRACKS + 1u), 0x01u,0xE0u
        };
        ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [&] {
            (void)mc::parse_smf(hdr_over.data(), hdr_over.size());
        }));
        std::vector<std::uint8_t> mtrk_over{
            'M','T','h','d', 0,0,0,6, 0,0, 0,1, 0x01u,0xE0u,
            'M','T','r','k', 0xFFu,0xFFu,0xFFu,0xFFu
        };
        ISO_CHECK(throws_err(mc::MidiError::TrackLengthMismatch, [&] {
            (void)mc::parse_smf(mtrk_over.data(), mtrk_over.size());
        }));
    }

    /* Volatile zeroing helper + MetaEvent / MidiEventKind Rule-of-5 */
    std::vector<std::uint8_t> secret{1u, 2u, 3u, 4u};
    mc::zeroize_vec(secret);
    ISO_CHECK(secret.empty());

    {
        mc::MetaEvent m1 = mc::MetaEvent::track_name({0x41u, 0x42u, 0x43u});
        mc::MetaEvent m2 = m1;
        mc::MetaEvent m3 = std::move(m2);
        ISO_CHECK(m3 == m1);

        mc::MidiEventKind k1 = mc::MidiEventKind::make_sysex(mc::SysExKind::F0, {0x7Eu, 0x7Fu});
        mc::MidiEventKind k2 = k1;
        mc::MidiEventKind k3 = std::move(k2);
        ISO_CHECK(k3 == k1);
    }
}

void test_hostile_smf_and_limits() {
    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [] {
        (void)mc::parse_smf({'R','I','F','F',0,0,0,6,0,0,0,1,1,0xE0u});
    }));

    auto bad_len = build_smf(0u, 1u, 480u, {{0x00u, 0xFFu, 0x2Fu, 0x00u}});
    bad_len[7] = 7u;
    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [&] {
        (void)mc::parse_smf(bad_len);
    }));

    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [] {
        (void)mc::parse_smf(build_smf(3u, 1u, 480u, {{0x00u, 0xFFu, 0x2Fu, 0x00u}}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [] {
        (void)mc::parse_smf(build_smf(0u, 2u, 480u,
                                      {{0x00u, 0xFFu, 0x2Fu, 0x00u},
                                       {0x00u, 0xFFu, 0x2Fu, 0x00u}}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [] {
        (void)mc::parse_smf(build_smf(1u, static_cast<std::uint16_t>(mc::MAX_TRACKS + 1u), 480u, {}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 0u, {{0x00u, 0xFFu, 0x2Fu, 0x00u}}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 0x9010u, {{0x00u, 0xFFu, 0x2Fu, 0x00u}}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::InvalidHeader, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 0xE800u, {{0x00u, 0xFFu, 0x2Fu, 0x00u}}));
    }));

    std::vector<std::uint8_t> bomb{
        'M','T','h','d', 0,0,0,6, 0,0, 0,1, 1,0xE0u,
        'M','T','r','k', 0xFFu,0xFFu,0xFFu,0xFFu, 0,0xFFu,0x2Fu,0
    };
    ISO_CHECK(throws_err(mc::MidiError::TrackLengthMismatch, [&] {
        (void)mc::parse_smf(bomb);
    }));

    /* Running status clearing */
    ISO_CHECK(throws_err(mc::MidiError::MissingStatusByte, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 480u, {{0x00u, 0x3Cu, 0x40u, 0x00u, 0xFFu, 0x2Fu, 0x00u}}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::MissingStatusByte, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 480u, {{
            0x00u, 0x90u, 0x3Cu, 0x40u,
            0x00u, 0xFFu, 0x03u, 0x00u,
            0x00u, 0x3Eu, 0x40u,
            0x00u, 0xFFu, 0x2Fu, 0x00u
        }}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::MissingStatusByte, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 480u, {{
            0x00u, 0x90u, 0x3Cu, 0x40u,
            0x00u, 0xF0u, 0x01u, 0x7Fu,
            0x00u, 0x3Eu, 0x40u,
            0x00u, 0xFFu, 0x2Fu, 0x00u
        }}));
    }));
    ISO_CHECK(throws_err(mc::MidiError::MissingStatusByte, [] {
        (void)mc::parse_smf(build_smf(0u, 1u, 480u, {{
            0x00u, 0x90u, 0x3Cu, 0x40u,
            0x00u, 0xF7u, 0x01u, 0x7Fu,
            0x00u, 0x3Eu, 0x40u,
            0x00u, 0xFFu, 0x2Fu, 0x00u
        }}));
    }));

    /* SysEx & Meta bombs + MAX_EVENTS */
    {
        auto svlq = mc::encode_vlq(static_cast<std::uint32_t>(mc::MAX_SYSEX_BYTES + 1u));
        std::vector<std::uint8_t> trk{0x00u, 0xF0u};
        trk.insert(trk.end(), svlq.begin(), svlq.end());
        trk.insert(trk.end(), {0x00u, 0xFFu, 0x2Fu, 0x00u});
        ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [&] {
            (void)mc::parse_smf(build_smf(0u, 1u, 480u, {trk}));
        }));
    }
    {
        auto mvlq = mc::encode_vlq(static_cast<std::uint32_t>(mc::MAX_META_BYTES + 1u));
        std::vector<std::uint8_t> trk{0x00u, 0xFFu, 0x01u};
        trk.insert(trk.end(), mvlq.begin(), mvlq.end());
        trk.insert(trk.end(), {0x00u, 0xFFu, 0x2Fu, 0x00u});
        ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [&] {
            (void)mc::parse_smf(build_smf(0u, 1u, 480u, {trk}));
        }));
    }
    {
        std::vector<std::uint8_t> trk;
        trk.reserve(mc::MAX_EVENTS * 4u + 4u);
        for (std::size_t i = 0u; i < mc::MAX_EVENTS; ++i) {
            trk.push_back(0x00u); trk.push_back(0x90u);
            trk.push_back(0x3Cu); trk.push_back(0x40u);
        }
        trk.insert(trk.end(), {0x00u, 0xFFu, 0x2Fu, 0x00u});
        ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [&] {
            (void)mc::parse_smf(build_smf(0u, 1u, 480u, {trk}));
        }));
    }
}

void test_mpe_tempo_and_meta_guards() {
    double bad[5] = {
        std::numeric_limits<double>::quiet_NaN(),
        std::numeric_limits<double>::infinity(),
        -std::numeric_limits<double>::infinity(),
        0.0,
        -120.0
    };
    for (int i = 0; i < 5; ++i) {
        ISO_CHECK(throws_any([&] { (void)mc::bpm_to_us_per_quarter(bad[i]); }));
        ISO_CHECK(throws_any([&] { (void)mc::mpe_note_frequency_hz(69u, 8192u, 48u, bad[i]); }));
    }
    for (int i = 0; i < 3; ++i) {
        ISO_CHECK(throws_any([&] { (void)mc::semitones_to_pitch_bend_14(bad[i], 48u); }));
        ISO_CHECK(throws_any([&] { (void)mc::encode_meend_glide(1u, bad[i], 0.0, 48u, 8u, 10u); }));
        ISO_CHECK(throws_any([&] { (void)mc::encode_meend_glide(1u, 0.0, bad[i], 48u, 8u, 10u); }));
    }

    ISO_CHECK_EQ_DBL(mc::mpe_note_frequency_hz(69u, 8192u, 48u, 440.0), 440.0, 1e-12);
    ISO_CHECK_EQ_DBL(mc::mpe_note_frequency_hz(81u, 8192u, 48u, 440.0), 880.0, 1e-12);
    ISO_CHECK_EQ_DBL(mc::mpe_note_frequency_hz(60u, 8192u, 48u, 440.0), 261.6255653005986, 1e-9);

    ISO_CHECK_EQ_UINT(mc::semitones_to_pitch_bend_14(-0.0, 48u), 8192u);
    ISO_CHECK_EQ_UINT(mc::semitones_to_pitch_bend_14(DBL_MAX, 48u), 16383u);
    ISO_CHECK_EQ_UINT(mc::semitones_to_pitch_bend_14(-DBL_MAX, 48u), 0u);

    auto glide = mc::encode_meend_glide(1u, -DBL_MAX, DBL_MAX, 48u, 3u, 10u);
    ISO_CHECK_EQ_UINT(glide.size(), 3u);
    ISO_CHECK_EQ_UINT(glide[0].kind.channel.pitch_bend, 0u);
    ISO_CHECK_EQ_UINT(glide[1].kind.channel.pitch_bend, 8192u);
    ISO_CHECK_EQ_UINT(glide[2].kind.channel.pitch_bend, 16383u);

    auto l = mc::MpeZoneConfig::create(mc::MpeZoneKind::Lower, 5u).with_bend_ranges(36u, 7u);
    auto u = mc::MpeZoneConfig::create(mc::MpeZoneKind::Upper, 7u).with_bend_ranges(24u, 12u);
    mc::MpeProcessor dual(mc::MpeConfiguration::create(l, u));
    dual.process_message(mc::ChannelMessage::control_change(0u, 101u, 0u));
    dual.process_message(mc::ChannelMessage::control_change(0u, 100u, 6u));
    dual.process_message(mc::ChannelMessage::control_change(0u, 6u, 10u));
    ISO_CHECK(dual.config().upper.has_value());
    ISO_CHECK_EQ_UINT(dual.config().upper->member_channels, 4u);
    ISO_CHECK_EQ_UINT(dual.config().upper->member_pitch_bend_range_semitones, 24u);
    ISO_CHECK_EQ_UINT(dual.config().upper->master_pitch_bend_range_semitones, 12u);

    dual.process_message(mc::ChannelMessage::control_change(0u, 99u, 1u));
    dual.process_message(mc::ChannelMessage::control_change(0u, 98u, 20u));
    dual.process_message(mc::ChannelMessage::control_change(0u, 6u, 0u));
    ISO_CHECK_EQ_UINT(dual.config().lower->member_channels, 10u);

    auto ks = mc::MetaEvent::from_raw(0x59u, {0xFDu, 0x01u});
    ISO_CHECK(ks == mc::MetaEvent::key_signature(-3, true));
    auto raw = ks.to_raw();
    ISO_CHECK_EQ_UINT(raw.first, 0x59u);
    ISO_CHECK(raw.second == (std::vector<std::uint8_t>{0xFDu, 0x01u}));

    /* Subnormal a4_hz rejection and subnormal output flush to +0.0 */
    {
        double sub = 0.0;
        std::uint64_t one_bit = UINT64_C(1);
        std::memcpy(&sub, &one_bit, sizeof(sub));
        ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [&] {
            (void)mc::mpe_note_frequency_hz(69u, 8192u, 48u, sub);
        }));
        ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
            (void)mc::mpe_note_frequency_hz(69u, 8192u, 48u, 1.0e-31);
        }));
        ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
            (void)mc::mpe_note_frequency_hz(69u, 8192u, 48u, -0.0);
        }));
        double flushed = mc::mpe_note_frequency_hz(0u, 0u, 96u, 1.0e-30);
        std::uint64_t fbits = 0u;
        std::memcpy(&fbits, &flushed, sizeof(fbits));
        ISO_CHECK_EQ_UINT(fbits, UINT64_C(0));
    }

    /* MpeZoneConfig invalid enum validation */
    {
        mc::MpeZoneConfig bad_zone;
        bad_zone.kind = static_cast<mc::MpeZoneKind>(99);
        bad_zone.member_channels = 5u;
        ISO_CHECK(!bad_zone.contains_member(1u));
        ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [&] {
            (void)bad_zone.master_channel();
        }));
        ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [&] {
            (void)mc::MpeConfiguration::encode_mcm_messages(bad_zone);
        }));
    }

    /* TempoMap invariants & TempoMap::from_midi_file validation */
    {
        ISO_CHECK(throws_err(mc::MidiError::InvalidParameter, [] {
            (void)mc::TempoMap::create(480u, {{100u, 500000u}, {50u, 400000u}});
        }));
        ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [] {
            std::vector<mc::TempoChange> too_many(mc::MAX_TEMPO_CHANGES + 1u, mc::TempoChange{0u, 500000u});
            (void)mc::TempoMap::create(480u, too_many);
        }));

        mc::MidiFile bad_tracks;
        bad_tracks.format = mc::SmfFormat::MultiTrackSync;
        bad_tracks.division = mc::TimeDivision::ticks_per_quarter(480u);
        bad_tracks.tracks.resize(mc::MAX_TRACKS + 1u);
        ISO_CHECK(throws_err(mc::MidiError::LimitExceeded, [&] {
            (void)mc::TempoMap::from_midi_file(bad_tracks);
        }));

        mc::MidiFile missing_eot;
        missing_eot.format = mc::SmfFormat::SingleTrack;
        missing_eot.division = mc::TimeDivision::ticks_per_quarter(480u);
        mc::MidiTrack trk;
        trk.events.push_back(mc::MidiEvent{
            0u, mc::MidiEventKind::make_channel(mc::ChannelMessage::note_on(0u, 60u, 64u))});
        missing_eot.tracks.push_back(std::move(trk));
        ISO_CHECK(throws_err(mc::MidiError::TrackLengthMismatch, [&] {
            (void)mc::TempoMap::from_midi_file(missing_eot);
        }));
    }
}

void test_pbt_suites() {
    {
        SplitMix64 rng(UINT64_C(0x4D494449564C5131));
        for (int iter = 0; iter < 4000; ++iter) {
            std::uint64_t bucket = rng.bounded(5u);
            std::uint32_t val = 0u;
            if (bucket == 0u) val = static_cast<std::uint32_t>(rng.bounded(0x80u));
            else if (bucket == 1u) val = 0x80u + static_cast<std::uint32_t>(rng.bounded(0x4000u - 0x80u));
            else if (bucket == 2u) val = 0x4000u + static_cast<std::uint32_t>(rng.bounded(0x200000u - 0x4000u));
            else if (bucket == 3u) val = 0x200000u + static_cast<std::uint32_t>(rng.bounded(mc::MAX_VLQ_VALUE - 0x200000u + 1u));
            else val = static_cast<std::uint32_t>(rng.bounded(static_cast<std::uint64_t>(mc::MAX_VLQ_VALUE) + 1u));

            auto enc = mc::encode_vlq(val);
            ISO_CHECK(enc.size() >= 1u && enc.size() <= 4u);
            auto dec = mc::decode_vlq_checked(enc);
            ISO_CHECK_EQ_UINT(dec.value, val);
            ISO_CHECK_EQ_UINT(dec.consumed, enc.size());
        }
    }

    {
        SplitMix64 rng(UINT64_C(0x534D465F524F554E));
        for (int c = 0; c < 200; ++c) {
            std::uint64_t fr = rng.bounded(3u);
            mc::SmfFormat fmt = (fr == 0u) ? mc::SmfFormat::SingleTrack
                                          : (fr == 1u ? mc::SmfFormat::MultiTrackSync
                                                      : mc::SmfFormat::MultiTrackAsync);
            std::size_t trk_cnt = (fmt == mc::SmfFormat::SingleTrack)
                                      ? 1u
                                      : static_cast<std::size_t>(1u + rng.bounded(6u));
            mc::TimeDivision div = ((c % 5) == 0)
                                       ? mc::TimeDivision::smpte(
                                             static_cast<mc::SmpteFps>(rng.bounded(4u)),
                                             static_cast<std::uint8_t>(1u + rng.bounded(80u)))
                                       : mc::TimeDivision::ticks_per_quarter(
                                             static_cast<std::uint16_t>(1u + rng.bounded(1920u)));

            std::vector<mc::MidiTrack> tracks;
            tracks.reserve(trk_cnt);
            for (std::size_t t = 0u; t < trk_cnt; ++t) {
                mc::MidiTrack trk;
                std::size_t ev_cnt = static_cast<std::size_t>(1u + rng.bounded(24u));
                for (std::size_t e = 0u; e < ev_cnt; ++e) {
                    std::uint32_t dt = static_cast<std::uint32_t>(rng.bounded(50000u));
                    std::uint8_t ch = static_cast<std::uint8_t>(rng.bounded(16u));
                    std::uint64_t kind = rng.bounded(9u);
                    if (kind <= 6u) {
                        mc::ChannelMessage msg;
                        msg.kind = static_cast<mc::ChannelMessageKind>(kind);
                        msg.channel = ch;
                        if (msg.kind == mc::ChannelMessageKind::PitchBend) {
                            msg.pitch_bend = static_cast<std::uint16_t>(rng.bounded(mc::PITCH_BEND_MAX + 1u));
                        } else {
                            msg.data1 = static_cast<std::uint8_t>(rng.bounded(128u));
                            msg.data2 = static_cast<std::uint8_t>(rng.bounded(128u));
                        }
                        trk.events.push_back(mc::MidiEvent{dt, mc::MidiEventKind::make_channel(msg)});
                    } else if (kind == 7u) {
                        std::size_t plen = static_cast<std::size_t>(rng.bounded(32u));
                        std::vector<std::uint8_t> payload(plen);
                        for (std::size_t k = 0u; k < plen; ++k) {
                            payload[k] = static_cast<std::uint8_t>(rng.bounded(128u));
                        }
                        trk.events.push_back(mc::MidiEvent{
                            dt,
                            mc::MidiEventKind::make_sysex(
                                rng.bounded(2u) == 0u ? mc::SysExKind::F0 : mc::SysExKind::F7,
                                std::move(payload))});
                    } else {
                        std::uint32_t us = 200000u + static_cast<std::uint32_t>(rng.bounded(800000u));
                        trk.events.push_back(mc::MidiEvent{
                            dt,
                            mc::MidiEventKind::make_meta(
                                0x51u,
                                {static_cast<std::uint8_t>(us >> 16),
                                 static_cast<std::uint8_t>(us >> 8),
                                 static_cast<std::uint8_t>(us)})});
                    }
                }
                trk.events.push_back(mc::MidiEvent{
                    static_cast<std::uint32_t>(rng.bounded(480u)),
                    mc::MidiEventKind::make_meta(0x2Fu, {})});
                tracks.push_back(std::move(trk));
            }
            auto file = mc::MidiFile::create(fmt, div, std::move(tracks));
            auto encoded = mc::encode_smf(file);
            auto reparsed = mc::parse_smf(encoded);
            ISO_CHECK(reparsed == file);
        }
    }

    {
        SplitMix64 rng(UINT64_C(0x54454D504F5F4D41));
        for (int c = 0; c < 250; ++c) {
            std::uint16_t ppqn = static_cast<std::uint16_t>(1u + rng.bounded(1920u));
            std::uint32_t sr = 8000u + static_cast<std::uint32_t>(rng.bounded(184000u));
            std::size_t n_chg = static_cast<std::size_t>(1u + rng.bounded(8u));
            std::vector<mc::TempoChange> chg;
            std::uint64_t tick = 0u;
            for (std::size_t i = 0u; i < n_chg; ++i) {
                chg.push_back(mc::TempoChange{
                    tick, 100000u + static_cast<std::uint32_t>(rng.bounded(1500000u))});
                tick += 1u + rng.bounded(10000u);
            }
            auto map = mc::TempoMap::create(ppqn, chg);
            std::uint64_t prev_us = 0u;
            std::uint64_t prev_smp = 0u;
            for (int step = 0; step < 16; ++step) {
                std::uint64_t t = static_cast<std::uint64_t>(step) * 1500u + rng.bounded(500u);
                std::uint64_t us = map.tick_to_micros(t);
                std::uint64_t smp = map.tick_to_samples(t, sr);
                ISO_CHECK(us >= prev_us);
                ISO_CHECK(smp >= prev_smp);
                prev_us = us;
                prev_smp = smp;
                ISO_CHECK(map.micros_to_tick(us) <= t);
                ISO_CHECK(map.samples_to_tick(smp, sr) <= t);
            }
        }
    }

    {
        SplitMix64 rng(UINT64_C(0x4D50455F47414D41));
        for (int i = 0; i < 500; ++i) {
            std::uint8_t range = static_cast<std::uint8_t>(rng.bounded(97u));
            std::uint16_t b1 = static_cast<std::uint16_t>(rng.bounded(mc::PITCH_BEND_MAX));
            std::uint16_t b2 = static_cast<std::uint16_t>(
                b1 + 1u + rng.bounded(mc::PITCH_BEND_MAX - b1));
            std::int64_t c1 = mc::mpe_pitch_bend_cents_x1000(b1, range);
            std::int64_t c2 = mc::mpe_pitch_bend_cents_x1000(b2, range);
            ISO_CHECK(c2 >= c1);
            double hz = mc::mpe_note_frequency_hz(
                static_cast<std::uint8_t>(rng.bounded(128u)), b1, range, 440.0);
            ISO_CHECK(hz > 0.0);
            if (range >= 1u) {
                std::uint16_t q = mc::semitones_to_pitch_bend_14(
                    static_cast<double>(c1) / 100000.0, range);
                std::int32_t diff = static_cast<std::int32_t>(q) - static_cast<std::int32_t>(b1);
                if (diff < 0) diff = -diff;
                ISO_CHECK(diff <= 1);
            }
        }
    }

    {
        SplitMix64 rng(UINT64_C(0xDEAFBEEFCAFEBABE));
        for (int i = 0; i < 1000; ++i) {
            std::size_t len = static_cast<std::size_t>(rng.bounded(96u));
            std::vector<std::uint8_t> buf(len);
            for (std::size_t k = 0u; k < len; ++k) {
                buf[k] = static_cast<std::uint8_t>(rng.next());
            }
            if (len >= 14u && rng.bounded(2u) == 0u) {
                const std::uint8_t hdr[8] = {'M','T','h','d',0,0,0,6};
                std::memcpy(buf.data(), hdr, 8u);
            }
            try { (void)mc::decode_vlq_checked(buf); } catch (const mc::MidiException&) {}
            try { (void)mc::parse_smf(buf); } catch (const mc::MidiException&) {}
        }
    }
}

} // namespace

int main() {
    test_warrant_examples();
    test_exact_heap_boundaries_and_null_guards();
    test_hostile_smf_and_limits();
    test_mpe_tempo_and_meta_guards();
    test_pbt_suites();
    return ISO_TEST_RESULT();
}

// audio_edit_core_test.cpp — Unit, Warrant, Extended DAW, Hostile-Input, Heap-Boundary & PBT Tests (pure ISO C++17).
#include "audio_edit_core.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <vector>

using namespace ca::audio_edit_core;

namespace {

// IEEE-754 specials are built from bit patterns, never from 0.0/0.0 or 1.0/0.0:
// those divisions trap under -fsanitize=float-divide-by-zero (CWE-369).
double bits_to_double(std::uint64_t bits) {
    double d;
    std::memcpy(&d, &bits, sizeof(d));
    return d;
}

double make_nan() {
    return bits_to_double(UINT64_C(0x7FF8000000000000));
}

double make_pos_inf() {
    return bits_to_double(UINT64_C(0x7FF0000000000000));
}

double make_neg_inf() {
    return bits_to_double(UINT64_C(0xFFF0000000000000));
}

double make_neg_zero() {
    volatile double n = -1.0;
    volatile double z = 0.0;
    return n * z;
}

void assert_hygienic(double v, double lo, double hi) {
    double nz = make_neg_zero();
    ISO_CHECK(std::isfinite(v) && v >= lo && v <= hi);
    ISO_CHECK(v == 0.0 || std::fabs(v) >= SUBNORMAL_THRESHOLD);
    ISO_CHECK(std::memcmp(&v, &nz, sizeof(double)) != 0);
}

template <typename Fn>
Error expect_edit_error(Fn&& fn) {
    try {
        fn();
    } catch (const EditError& e) {
        return e.code();
    }
    ISO_CHECK_MSG(false, "expected EditError");
    return Error::InvalidParameter;
}

struct SplitMix64 {
    std::uint64_t state;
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
    double bipolar() {
        return (static_cast<double>(next() >> 11) / 9007199254740992.0) * 2.0 - 1.0;
    }
};

AudioSource make_ramp_source(std::uint32_t sr, std::size_t frames) {
    std::vector<double> c0(frames), c1(frames);
    double denom = static_cast<double>(frames > 2u ? (frames - 1u) : 1u);
    for (std::size_t i = 0u; i < frames; ++i) {
        double v = -0.8 + 1.6 * (static_cast<double>(i) / denom);
        c0[i] = v;
        c1[i] = -v;
    }
    return AudioSource(sr, {c0, c1});
}

AudioDocument make_nested_fade_doc(std::size_t frames, std::size_t fades) {
    std::vector<double> buf(frames, 0.25);
    auto doc = AudioDocument::from_source(AudioSource(48000u, {buf}));
    for (std::size_t i = 0u; i < fades; ++i) {
        doc.apply_fade(0u, frames, FadeKind::FadeIn, CrossfadeCurve::Linear);
    }
    return doc;
}

// F7: raw bounds are checked BEFORE FTZ so -1e-31 / -DBL_MIN are rejected.
void test_validate_gain_raw_bounds_before_ftz() {
    ISO_CHECK(expect_edit_error([] { validate_gain(-1.0e-31); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_gain(-DBL_MIN); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_gain(make_nan()); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_gain(make_pos_inf()); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_gain(make_neg_inf()); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_gain(MAX_GAIN + 1.0e-9); }) == Error::InvalidParameter);
    assert_hygienic(validate_gain(make_neg_zero()), 0.0, 0.0);
    assert_hygienic(validate_gain(1.0e-31), 0.0, 0.0);
    ISO_CHECK_EQ_DBL(validate_gain(MAX_GAIN), MAX_GAIN, 0.0);
}

// F4: measure_loudness / normalize_* share ONE call-wide render budget (like render_range).
void test_loudness_uses_call_wide_work_budget() {
    const std::size_t frames = 400000u;
    auto doc = make_nested_fade_doc(frames, MAX_XFADE_DEPTH);
    // ~65 evaluations/frame x 400k frames = 26M > MAX_RENDER_WORK_FRAMES (16.7M).
    ISO_CHECK(expect_edit_error([&] { doc.render_range(0u, frames); }) == Error::LimitExceeded);
    ISO_CHECK(expect_edit_error([&] { doc.measure_loudness(0u, frames); }) == Error::LimitExceeded);
    std::size_t undo_before = doc.undo_depth();
    ISO_CHECK(expect_edit_error([&] { doc.normalize_peak(0u, frames, -3.0); }) == Error::LimitExceeded);
    ISO_CHECK(expect_edit_error([&] { doc.normalize_lufs(0u, frames, -14.0); }) == Error::LimitExceeded);
    ISO_CHECK_EQ_UINT(doc.undo_depth(), undo_before);
    ISO_CHECK(doc.measure_loudness(0u, 4096u).peak_linear >= 0.0);  // small window fits the budget
}

// F5: a hostile public AudioClipboard cannot smuggle invalid tags, curves, or
// more than MAX_PIECES nodes into a document.
void test_hostile_clipboard_is_rejected_before_commit() {
    auto doc = AudioDocument::from_source(AudioSource(48000u, {{0.1, 0.2, 0.3, 0.4}}));
    const std::size_t pieces_before = doc.piece_count();
    const std::uint64_t total_before = doc.total_frames();

    AudioClipboard bad_kind;
    bad_kind.sample_rate_hz = 48000u;
    bad_kind.channel_count = 1u;
    bad_kind.len_frames = 1u;
    AudioPiece p = AudioPiece::make_silence(1u);
    p.kind = static_cast<AudioPiece::Kind>(99);
    bad_kind.pieces.push_back(p);
    ISO_CHECK(expect_edit_error([&] { doc.paste(0u, bad_kind); }) == Error::InvalidParameter);

    AudioClipboard bad_curve;
    bad_curve.sample_rate_hz = 48000u;
    bad_curve.channel_count = 1u;
    bad_curve.len_frames = 1u;
    bad_curve.pieces.push_back(AudioPiece::make_crossfade(
        {AudioPiece::make_silence(1u)}, {AudioPiece::make_silence(1u)}, 1u,
        static_cast<CrossfadeCurve>(99), 0u, 1u, false));
    ISO_CHECK(expect_edit_error([&] { doc.paste(0u, bad_curve); }) == Error::InvalidParameter);

    AudioClipboard too_many;
    too_many.sample_rate_hz = 48000u;
    too_many.channel_count = 1u;
    too_many.len_frames = 70000u;
    too_many.pieces.assign(70000u, AudioPiece::make_silence(1u));
    ISO_CHECK(expect_edit_error([&] { doc.paste(0u, too_many); }) == Error::LimitExceeded);

    AudioClipboard too_deep;
    too_deep.sample_rate_hz = 48000u;
    too_deep.channel_count = 1u;
    too_deep.len_frames = 1u;
    AudioPiece nested = AudioPiece::make_silence(1u);
    for (std::size_t d = 0u; d < MAX_XFADE_DEPTH + 1u; ++d) {
        nested = AudioPiece::make_crossfade(
            {nested}, {AudioPiece::make_silence(1u)}, 1u,
            CrossfadeCurve::Linear, 0u, 1u, false);
    }
    too_deep.pieces.push_back(std::move(nested));
    ISO_CHECK(expect_edit_error([&] { doc.paste(0u, too_deep); }) == Error::LimitExceeded);

    ISO_CHECK_EQ_UINT(doc.piece_count(), pieces_before);
    ISO_CHECK_EQ_UINT(doc.total_frames(), total_before);
    ISO_CHECK_EQ_UINT(doc.undo_depth(), 0u);
}

// F3: moved-from objects are consistent empty objects, never ghosts.
void test_moved_from_objects_are_consistent_and_safe() {
    AudioSource src(48000u, {{0.1, 0.2, 0.3, 0.4}});
    AudioSource moved_src(std::move(src));
    ISO_CHECK_EQ_UINT(moved_src.len_frames(), 4u);
    ISO_CHECK_EQ_UINT(src.channel_count(), 0u);  // NOLINT(bugprone-use-after-move)
    ISO_CHECK_EQ_UINT(src.len_frames(), 0u);
    ISO_CHECK(expect_edit_error([&] { src.sample_at(0u, 0u); }) == Error::OutOfBounds);

    AudioSource assigned(48000u, {{0.5}});
    assigned = std::move(moved_src);
    ISO_CHECK_EQ_UINT(assigned.len_frames(), 4u);
    ISO_CHECK_EQ_UINT(moved_src.len_frames(), 0u);  // NOLINT(bugprone-use-after-move)
    AudioSource& self_ref = assigned;
    assigned = std::move(self_ref);  // self-move must keep the object intact
    ISO_CHECK_EQ_UINT(assigned.len_frames(), 4u);
    ISO_CHECK_EQ_UINT(assigned.channel_count(), 1u);

    auto doc = AudioDocument::from_source(assigned);
    doc.split(2u);
    AudioDocument moved_doc(std::move(doc));
    ISO_CHECK_EQ_UINT(moved_doc.total_frames(), 4u);
    ISO_CHECK_EQ_UINT(doc.total_frames(), 0u);  // NOLINT(bugprone-use-after-move)
    ISO_CHECK_EQ_UINT(doc.piece_count(), 0u);
    ISO_CHECK_EQ_UINT(doc.buffer_count(), 0u);
    ISO_CHECK_EQ_UINT(doc.undo_depth(), 0u);
    ISO_CHECK(expect_edit_error([&] { doc.render_range(0u, 4u); }) == Error::OutOfBounds);
    ISO_CHECK(expect_edit_error([&] { doc.undo(); }) == Error::EmptyUndoStack);
    ISO_CHECK(expect_edit_error([&] { doc.split(1u); }) == Error::InvalidParameter);

    AudioDocument& self_doc = moved_doc;
    moved_doc = std::move(self_doc);
    ISO_CHECK_EQ_UINT(moved_doc.total_frames(), 4u);
    ISO_CHECK_EQ_UINT(moved_doc.render_range(0u, 4u)[0].size(), 4u);

    auto target_doc = AudioDocument::from_source(AudioSource(48000u, {{0.9}}));
    target_doc = std::move(moved_doc);
    ISO_CHECK_EQ_UINT(target_doc.total_frames(), 4u);
    ISO_CHECK_EQ_UINT(moved_doc.total_frames(), 0u);  // NOLINT(bugprone-use-after-move)
    ISO_CHECK_EQ_UINT(moved_doc.piece_count(), 0u);
    ISO_CHECK_EQ_UINT(moved_doc.buffer_count(), 0u);
    ISO_CHECK(expect_edit_error([&] { moved_doc.render_range(0u, 1u); }) == Error::OutOfBounds);
}

void test_warrant_8_ops() {
    auto r = validate_range_u64(100u, 250u, 1000u);
    ISO_CHECK(r.first == 100u && r.second == 350u);
    ISO_CHECK(expect_edit_error([] { validate_range_u64(100u, 0u, 1000u); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_range_u64((std::numeric_limits<std::uint64_t>::max)(), 1u, 1000u); }) == Error::ArithmeticOverflow);
    ISO_CHECK(expect_edit_error([] { validate_range_u64(900u, 101u, 1000u); }) == Error::OutOfBounds);
    ISO_CHECK(expect_edit_error([] { validate_range_u64(0u, 1u, MAX_TOTAL_FRAMES + 1u); }) == Error::LimitExceeded);

    ISO_CHECK(validate_xfade_u64(4800u).frames == 4800u);
    ISO_CHECK(expect_edit_error([] { validate_xfade_u64(0u); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { validate_xfade_u64(MAX_XFADE_FRAMES + 1u); }) == Error::LimitExceeded);

    ISO_CHECK(validate_piece_budget_u64(65535u, 1u).pieces == 65536u);
    ISO_CHECK(expect_edit_error([] { validate_piece_budget_u64(65536u, 1u); }) == Error::LimitExceeded);

    auto u0 = validate_undo_depth_u64(0u);
    ISO_CHECK(u0.depth_after == 1u && u0.evicted == 0u);
    auto u256 = validate_undo_depth_u64(256u);
    ISO_CHECK(u256.depth_after == 256u && u256.evicted == 1u);
    ISO_CHECK(expect_edit_error([] { validate_undo_depth_u64(257u); }) == Error::LimitExceeded);

    auto sp = split_piece_bounds(100u, 500u, 250u);
    ISO_CHECK(sp.first == 150u && sp.second == 350u);
    ISO_CHECK(expect_edit_error([] { split_piece_bounds(100u, 500u, 100u); }) == Error::InvalidParameter);

    ISO_CHECK(cut_length_after(1000u, 200u, 300u).frames == 700u);
    ISO_CHECK(paste_length_after(1000u, 500u, 250u).frames == 1250u);
    ISO_CHECK(expect_edit_error([] { paste_length_after(MAX_TOTAL_FRAMES, 0u, 1u); }) == Error::LimitExceeded);

    auto sw = snap_window_bounds(50u, 100u, 1000u);
    ISO_CHECK(sw.first == 0u && sw.second == 150u);
    auto sw2 = snap_window_bounds(950u, 100u, 1000u);
    ISO_CHECK(sw2.first == 850u && sw2.second == 999u);
}

void test_core_editing_and_wav_export() {
    auto doc = AudioDocument::from_source(make_ramp_source(48000u, 100u));
    ISO_CHECK_EQ_UINT(doc.total_frames(), 100u);
    doc.split(40u);
    ISO_CHECK_EQ_UINT(doc.piece_count(), 2u);
    auto clip = doc.copy(10u, 20u);
    ISO_CHECK_EQ_UINT(clip.len_frames, 20u);
    auto cut_c = doc.cut(20u, 30u);
    ISO_CHECK_EQ_UINT(cut_c.len_frames, 30u);
    ISO_CHECK_EQ_UINT(doc.total_frames(), 70u);
    doc.paste(10u, clip);
    ISO_CHECK_EQ_UINT(doc.total_frames(), 90u);
    doc.trim(5u, 50u);
    ISO_CHECK_EQ_UINT(doc.total_frames(), 50u);

    doc.undo(); ISO_CHECK_EQ_UINT(doc.total_frames(), 90u);
    doc.undo(); ISO_CHECK_EQ_UINT(doc.total_frames(), 70u);
    doc.undo(); ISO_CHECK_EQ_UINT(doc.total_frames(), 100u);
    doc.undo(); ISO_CHECK_EQ_UINT(doc.piece_count(), 1u);
    ISO_CHECK(expect_edit_error([&] { doc.undo(); }) == Error::EmptyUndoStack);

    doc.redo();
    doc.redo();
    doc.silence(0u, 10u);
    ISO_CHECK_EQ_UINT(doc.redo_depth(), 0u);
    ISO_CHECK(expect_edit_error([&] { doc.redo(); }) == Error::EmptyRedoStack);

    AudioSource s1(48000u, {{0.2, 0.4, 0.6, 0.8}});
    AudioSource s2(48000u, {{-0.8, -0.6, -0.4, -0.2}});
    auto d2 = AudioDocument::from_source(s1);
    d2.append_source(s2);
    d2.invert(0u, 4u);
    d2.reverse(0u, 4u);
    d2.apply_fade(0u, 4u, FadeKind::FadeIn, CrossfadeCurve::Linear);
    d2.crossfade_join(4u, 2u, CrossfadeCurve::EqualPower);
    ISO_CHECK_EQ_UINT(d2.total_frames(), 6u);
    auto wav = d2.export_wav_bytes(0u, 6u);
    ISO_CHECK_EQ_UINT(wav.size(), 44u + 12u);
    ISO_CHECK(std::memcmp(wav.data(), "RIFF", 4u) == 0);
    ISO_CHECK(std::memcmp(wav.data() + 8, "WAVE", 4u) == 0);
}

void test_zero_crossing_slip_ripple_roll_slide_comp_and_normalize() {
    AudioSource zsrc(48000u, {{0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 0.0, 0.4}});
    auto zdoc = AudioDocument::from_source(zsrc);
    ISO_CHECK_EQ_UINT(zdoc.snap_to_zero_crossing(4u, 4u), 3u);
    ISO_CHECK_EQ_UINT(zdoc.snap_to_zero_crossing(6u, 4u), 7u);

    std::vector<double> r1(10u), r2(10u);
    for (std::size_t i = 0u; i < 10u; ++i) {
        r1[i] = 0.1 * static_cast<double>(i + 1u);
        r2[i] = -0.1 * static_cast<double>(i + 1u);
    }
    auto doc = AudioDocument::from_source(AudioSource(48000u, {r1}));
    BufferId id2 = doc.add_source(AudioSource(48000u, {r2}));
    doc.trim(2u, 4u);
    doc.slip_piece(0u, 2);
    ISO_CHECK_EQ_DBL(doc.render_range(0u, 4u)[0][0], 0.5, 1e-12);
    doc.ripple_insert_silence(4u, 4u);
    doc.roll_edit(1u, 1);
    ISO_CHECK_EQ_UINT(doc.pieces()[0].len_frames(), 5u);
    doc.slide_region(0u, 5u, 2);
    auto sr = doc.render_range(0u, 8u);
    ISO_CHECK_EQ_DBL(sr[0][0], 0.0, 1e-12);
    ISO_CHECK_EQ_DBL(sr[0][2], 0.5, 1e-12);
    doc.ripple_delete(0u, 2u);
    ISO_CHECK_EQ_UINT(doc.total_frames(), 6u);

    doc.comp_takes({{0u, 0u, 5u, 1.0}, {id2, 0u, 5u, 1.0}}, 2u, CrossfadeCurve::EqualPower);
    ISO_CHECK_EQ_UINT(doc.total_frames(), 8u);

    std::vector<double> tone(48000u);
    for (std::size_t i = 0u; i < tone.size(); ++i) {
        tone[i] = 0.25 * std::sin(2.0 * 3.14159265358979323846 * 1000.0 * static_cast<double>(i) / 48000.0);
    }
    auto ndoc = AudioDocument::from_source(AudioSource(48000u, {tone}));
    ndoc.normalize_peak(0u, 48000u, -6.020599913279624);
    ISO_CHECK_EQ_DBL(ndoc.measure_loudness(0u, 48000u).peak_linear, 0.5, 1e-4);
    ndoc.normalize_lufs(0u, 48000u, -14.0);
    ISO_CHECK_EQ_DBL(ndoc.measure_loudness(0u, 48000u).integrated_lufs, -14.0, 0.05);
}

void test_hostile_and_pbt() {
    ISO_CHECK(expect_edit_error([] { AudioSource(48000u, {{0.0, make_nan()}}); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { AudioSource(48000u, {{0.0, make_pos_inf()}}); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { AudioSource(48000u, {{0.0, make_neg_inf()}}); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { AudioSource(48000u, {{MAX_SAMPLE_AMPLITUDE + 1.0}}); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { AudioSource(7999u, {{0.1}}); }) == Error::InvalidParameter);
    ISO_CHECK(expect_edit_error([] { AudioSource(48000u, std::vector<std::vector<double>>(17u, {0.1})); }) == Error::LimitExceeded);

    auto doc = AudioDocument::from_source(AudioSource(48000u, {{make_neg_zero(), 1.0e-35}}));
    auto r = doc.render_range(0u, 2u);
    assert_hygienic(r[0][0], 0.0, 0.0);
    assert_hygienic(r[0][1], 0.0, 0.0);

    for (std::size_t i = 0u; i < MAX_XFADE_DEPTH; ++i) {
        doc.apply_fade(0u, 2u, FadeKind::FadeIn, CrossfadeCurve::EqualPower);
    }
    ISO_CHECK(expect_edit_error([&] {
        doc.apply_fade(0u, 2u, FadeKind::FadeIn, CrossfadeCurve::EqualPower);
    }) == Error::LimitExceeded);

    SplitMix64 rng{UINT64_C(0xA0D01234CAFEBEEF)};
    std::vector<double> buf(1024u);
    for (double& x : buf) x = rng.bipolar();
    auto pdoc = AudioDocument::from_source(AudioSource(48000u, {buf}));
    for (std::size_t step = 0u; step < 60u; ++step) {
        std::uint64_t total = pdoc.total_frames();
        std::uint64_t op = rng.bounded(6u);
        if (op == 0u && total >= 4u) {
            pdoc.split(1u + rng.bounded(total - 1u));
        } else if (op == 1u) {
            std::uint64_t s = rng.bounded(total);
            std::uint64_t l = 1u + rng.bounded((total - s) > 32u ? 32u : (total - s));
            pdoc.reverse(s, l);
        } else if (op == 2u) {
            std::uint64_t s = rng.bounded(total);
            std::uint64_t l = 1u + rng.bounded((total - s) > 32u ? 32u : (total - s));
            pdoc.invert(s, l);
        } else if (op == 3u) {
            std::uint64_t s = rng.bounded(total);
            std::uint64_t l = 1u + rng.bounded((total - s) > 32u ? 32u : (total - s));
            pdoc.silence(s, l);
        } else if (op == 4u && pdoc.undo_depth() > 0u) {
            pdoc.undo();
        } else {
            std::uint64_t s = rng.bounded(total);
            std::uint64_t l = 1u + rng.bounded((total - s) > 32u ? 32u : (total - s));
            pdoc.apply_fade(s, l, FadeKind::FadeIn, CrossfadeCurve::SCurve);
        }
        auto rendered = pdoc.render_range(0u, 128u);
        for (double v : rendered[0]) {
            assert_hygienic(v, -MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE);
        }
    }
}

} // namespace

int main() {
    test_validate_gain_raw_bounds_before_ftz();
    test_loudness_uses_call_wide_work_budget();
    test_hostile_clipboard_is_rejected_before_commit();
    test_moved_from_objects_are_consistent_and_safe();
    test_warrant_8_ops();
    test_core_editing_and_wav_export();
    test_zero_crossing_slip_ripple_roll_slide_comp_and_normalize();
    test_hostile_and_pbt();
    return ISO_TEST_RESULT();
}

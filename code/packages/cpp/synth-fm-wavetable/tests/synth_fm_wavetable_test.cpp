// synth_fm_wavetable_test.cpp — Pure ISO C++17 unit, hostile-input, boundary, and PBT suite.
#include "iso_test.h"
#include "synth_fm_wavetable.hpp"

#include <cfloat>
#include <cstdint>
#include <cstring>
#include <memory>
#include <type_traits>
#include <vector>

using namespace ca::synth_fm_wavetable;

static_assert(std::is_nothrow_move_constructible_v<OperatorEnvelope>);
static_assert(std::is_nothrow_move_assignable_v<OperatorEnvelope>);
static_assert(std::is_nothrow_move_constructible_v<Lfo>);
static_assert(std::is_nothrow_move_assignable_v<Lfo>);
static_assert(std::is_nothrow_move_constructible_v<FmVoice>);
static_assert(std::is_nothrow_move_assignable_v<FmVoice>);
static_assert(std::is_nothrow_move_constructible_v<WavetableBank>);
static_assert(std::is_nothrow_move_assignable_v<WavetableBank>);
static_assert(std::is_nothrow_move_constructible_v<WavetableVoiceState>);
static_assert(std::is_nothrow_move_assignable_v<WavetableVoiceState>);
static_assert(std::is_nothrow_move_constructible_v<VoiceAllocator>);
static_assert(std::is_nothrow_move_assignable_v<VoiceAllocator>);
static_assert(std::is_nothrow_move_constructible_v<FmWavetableSynth>);
static_assert(std::is_nothrow_move_assignable_v<FmWavetableSynth>);

namespace {

inline constexpr double TEST_TAU = 6.28318530717958647692528676655900577;

bool is_neg_zero(double x) noexcept {
    if (x != 0.0) return false;
    std::uint64_t bits = 0u;
    std::memcpy(&bits, &x, sizeof(bits));
    return bits == UINT64_C(0x8000000000000000);
}

void check_clean_sample(double x) {
    ISO_CHECK(detail::d_isfinite(x));
    ISO_CHECK(x == 0.0 || detail::d_abs(x) >= SUBNORMAL_THRESHOLD);
    if (x == 0.0) {
        ISO_CHECK(!is_neg_zero(x));
    }
}

double t_sqrt(double x) noexcept {
    if (x <= 0.0) return 0.0;
    double scaled = x;
    double factor = 1.0;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
    double g = scaled >= 1.0 ? scaled : 1.0;
    for (int i = 0; i < 16; ++i) g = 0.5 * (g + scaled / g);
    return g * factor;
}

double dft_bin_magnitude(const std::vector<double>& samples, double sample_rate, double target_hz) {
    double re = 0.0;
    double im = 0.0;
    for (std::size_t i = 0u; i < samples.size(); ++i) {
        double angle = TEST_TAU * target_hz * static_cast<double>(i) / sample_rate;
        double s = 0.0;
        double c = 1.0;
        detail::d_sincos(angle, s, c);
        re += samples[i] * c;
        im -= samples[i] * s;
    }
    return t_sqrt(re * re + im * im) / static_cast<double>(samples.size());
}

double make_nan() noexcept {
    volatile double z = 0.0;
    return z / z;
}

double make_pos_inf() noexcept {
    volatile double z = 0.0;
    return 1.0 / z;
}

double make_neg_inf() noexcept {
    volatile double z = 0.0;
    return -1.0 / z;
}

double make_hw_subnormal() noexcept {
    std::uint64_t bits = UINT64_C(1);
    double v = 0.0;
    std::memcpy(&v, &bits, sizeof(v));
    return v;
}

double make_neg_zero() noexcept {
    std::uint64_t bits = UINT64_C(0x8000000000000000);
    double v = 0.0;
    std::memcpy(&v, &bits, sizeof(v));
    return v;
}

template <typename Fn>
void check_throws(Fn&& fn, Error expected) {
    bool caught = false;
    try {
        fn();
    } catch (const SynthError& e) {
        caught = (e.code() == expected);
    }
    ISO_CHECK(caught);
}

template <typename Fn>
void check_throws_any(Fn&& fn) {
    bool caught = false;
    try {
        fn();
    } catch (const SynthError&) {
        caught = true;
    }
    ISO_CHECK(caught);
}

void test_all_32_dx7_algorithms() {
    double sr = 48000.0;
    auto patch = std::make_unique<FmPatchConfig>();
    for (std::uint8_t alg = 1u; alg <= MAX_DX7_ALGORITHMS; ++alg) {
        *patch = FmPatchConfig{};
        patch->routing = FmRouting::dx7(alg);
        for (auto& op : patch->operators) {
            op.level = 0.8;
            op.mod_index = 2.0;
            op.envelope = OperatorEnvelopeConfig::adsr(0.001, 0.1, 0.8, 0.1);
        }
        FmVoice voice(sr, *patch);
        voice.note_on(60u, *patch);
        double peak = 0.0;
        for (std::size_t i = 0u; i < 512u; ++i) {
            double s = voice.process_sample(440.0, 0.9, 1.0, *patch);
            ISO_CHECK(detail::d_isfinite(s));
            ISO_CHECK(detail::d_abs(s) <= 1.0 + 1.0e-12);
            peak = std::max(peak, detail::d_abs(s));
        }
        ISO_CHECK(peak > 0.05);
    }
}

void test_dx7_feedback_and_custom_matrix() {
    double sr = 48000.0;
    auto patch = std::make_unique<FmPatchConfig>();
    patch->routing = FmRouting::dx7(32u);
    patch->feedback = 1.0;
    for (auto& op : patch->operators) op.level = 0.0;
    patch->operators[5].level = 1.0;
    patch->operators[5].freq_mode = FreqMode::ratio(1.0);
    patch->operators[5].envelope = OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.05);

    FmVoice voice(sr, *patch);
    voice.note_on(69u, *patch);
    std::vector<double> buf(2048u, 0.0);
    for (double& s : buf) {
        s = voice.process_sample(440.0, 1.0, 1.0, *patch);
        ISO_CHECK(detail::d_isfinite(s));
    }
    std::vector<double> tail(buf.begin() + 512, buf.end());
    double nyq_mag = dft_bin_magnitude(tail, sr, sr * 0.5);
    double fund_mag = dft_bin_magnitude(tail, sr, 440.0);
    ISO_CHECK(fund_mag > 0.05);
    ISO_CHECK(nyq_mag < 0.01 * fund_mag);

    CustomFmRouting custom;
    custom.matrix[0][1] = 4.0;
    custom.matrix[1][0] = 0.5;
    custom.carrier_weights = {1.0, 0.0, 0.0, 0.0, 0.0, 0.0};
    custom.feedback = {0.0, 0.6, 0.0, 0.0, 0.0, 0.0};
    auto custom_patch = std::make_unique<FmPatchConfig>();
    custom_patch->routing = FmRouting::from_custom(custom);
    custom_patch->feedback = 0.0;
    custom_patch->operators = {};
    custom_patch->operators[0].envelope = OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.1);
    custom_patch->operators[1].freq_mode = FreqMode::ratio(2.0);
    custom_patch->operators[1].envelope = OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.1);

    FmVoice cv(sr, *custom_patch);
    cv.note_on(60u, *custom_patch);
    std::vector<double> cbuf(1024u, 0.0);
    for (double& s : cbuf) {
        s = cv.process_sample(440.0, 1.0, 1.0, *custom_patch);
        ISO_CHECK(detail::d_isfinite(s) && detail::d_abs(s) <= 1.0);
    }
    ISO_CHECK(dft_bin_magnitude(cbuf, sr, 1320.0) > 0.05);
}

void test_wavetable_mipmap_and_unison() {
    double sr = 48000.0;
    WavetableBank bank = WavetableBank::basic_shapes(2048u);
    WavetableConfig cfg;
    cfg.wt_pos = 2.0 / 3.0;
    cfg.interpolation = SampleInterpolation::CubicHermite;
    cfg.unison_voices = 1u;

    WavetableVoiceState wt(sr);
    wt.note_on(1u);
    std::vector<double> buf(2400u, 0.0);
    for (double& s : buf) {
        auto lr = wt.process_sample(bank, cfg, 10000.0, 0.0);
        ISO_CHECK(detail::d_isfinite(lr.first) && detail::d_isfinite(lr.second));
        s = lr.first;
    }
    ISO_CHECK(dft_bin_magnitude(buf, sr, 10000.0) > 0.15);
    ISO_CHECK(dft_bin_magnitude(buf, sr, 8000.0) < 1.0e-5);
    ISO_CHECK(dft_bin_magnitude(buf, sr, 18000.0) < 1.0e-5);

    WavetableBank pwm = WavetableBank::pwm_sweep(16u, 1024u);
    WavetableConfig ucfg;
    ucfg.wt_pos = 0.4;
    ucfg.interpolation = SampleInterpolation::CubicHermite;
    ucfg.unison_voices = 8u;
    ucfg.unison_detune_cents = 35.0;
    ucfg.stereo_spread = 1.0;
    ucfg.phase_distortion = 0.65;
    ucfg.wavefold_drive = 6.0;
    ucfg.wavefold_mix = 0.8;
    ucfg.spectral_tilt = 0.3;
    wt.note_on(ucfg.unison_voices);

    double diff_lr = 0.0;
    for (std::size_t i = 0u; i < 1024u; ++i) {
        auto lr = wt.process_sample(pwm, ucfg, 220.0, 0.0);
        ISO_CHECK(detail::d_isfinite(lr.first) && detail::d_isfinite(lr.second));
        ISO_CHECK(detail::d_abs(lr.first) <= 2.0 && detail::d_abs(lr.second) <= 2.0);
        diff_lr += detail::d_abs(lr.first - lr.second);
    }
    ISO_CHECK(diff_lr > 1.0);
}

void test_five_stage_envelope_and_hybrid_synth() {
    OperatorEnvelopeConfig ecfg{0.005, 0.01, 0.01, 0.5, 0.01, 0.25, 0.01};
    OperatorEnvelope env(10000.0, ecfg);
    env.trigger(60u, 0.0);
    ISO_CHECK(env.stage() == EnvelopeStage::Delay);
    bool seen_atk = false, seen_d1 = false, seen_d2 = false, seen_sus = false;
    for (std::size_t i = 0u; i < 500u; ++i) {
        double v = env.next_sample();
        ISO_CHECK(detail::d_isfinite(v) && v >= 0.0 && v <= 1.0);
        if (env.stage() == EnvelopeStage::Attack) seen_atk = true;
        if (env.stage() == EnvelopeStage::Decay1) seen_d1 = true;
        if (env.stage() == EnvelopeStage::Decay2) seen_d2 = true;
        if (env.stage() == EnvelopeStage::Sustain) seen_sus = true;
    }
    ISO_CHECK(seen_atk && seen_d1 && seen_d2 && seen_sus);
    env.release();
    ISO_CHECK(env.stage() == EnvelopeStage::Release);
    for (std::size_t i = 0u; i < 200u; ++i) env.next_sample();
    ISO_CHECK(env.stage() == EnvelopeStage::Idle);
    ISO_CHECK_EQ_DBL(env.current_level(), 0.0, 0.0);

    auto scfg = std::make_unique<SynthConfig>();
    scfg->max_voices = 8u;
    auto synth = std::make_unique<FmWavetableSynth>(48000.0, *scfg);
    synth->note_on(0u, 60u, 0.8);
    synth->note_on(0u, 64u, 0.8);
    synth->note_on(0u, 67u, 0.8);
    ISO_CHECK_EQ_UINT(synth->active_voice_count(), 3u);

    std::vector<double> l(512u, 0.0);
    std::vector<double> r(512u, 0.0);
    synth->render_block(l, r);
    double energy = 0.0;
    for (std::size_t i = 0u; i < 512u; ++i) energy += l[i] * l[i] + r[i] * r[i];
    ISO_CHECK(energy > 1.0);

    synth->note_off(0u, 60u);
    synth->note_off(0u, 64u);
    synth->note_off(0u, 67u);
    for (std::size_t i = 0u; i < 100u; ++i) synth->render_block(l, r);
    ISO_CHECK_EQ_UINT(synth->active_voice_count(), 0u);

    // Rule-of-5 move & copy construction
    auto moved = std::make_unique<FmWavetableSynth>(std::move(*synth));
    moved->note_on(0u, 62u, 0.7);
    moved->render_block(l, r);
    auto copied = std::make_unique<FmWavetableSynth>(*moved);
    std::vector<double> l2(512u, 0.0);
    std::vector<double> r2(512u, 0.0);
    moved->render_block(l, r);
    copied->render_block(l2, r2);
    for (std::size_t i = 0u; i < 512u; ++i) {
        ISO_CHECK(l[i] == l2[i] && r[i] == r2[i]);
    }
}

void test_hostile_configs_and_enums() {
    const double bad_srs[8] = {
        make_nan(), make_pos_inf(), make_neg_inf(), 0.0, -48000.0, 7999.999, 384000.001, 1.0e-300
    };
    for (double sr : bad_srs) {
        check_throws([&] { auto s = std::make_unique<FmWavetableSynth>(sr); }, Error::InvalidSampleRate);
    }
    {
        auto smin = std::make_unique<FmWavetableSynth>(8000.0);
        auto smax = std::make_unique<FmWavetableSynth>(384000.0);
        ISO_CHECK_EQ_DBL(smin->sample_rate_hz(), 8000.0, 0.0);
        ISO_CHECK_EQ_DBL(smax->sample_rate_hz(), 384000.0, 0.0);
    }

    auto cfg = std::make_unique<SynthConfig>();
    for (std::uint8_t bad_alg : {std::uint8_t{0}, std::uint8_t{33}, std::uint8_t{255}}) {
        *cfg = SynthConfig{};
        cfg->fm_patch.routing = FmRouting::dx7(bad_alg);
        check_throws([&] { auto s = std::make_unique<FmWavetableSynth>(48000.0, *cfg); }, Error::InvalidAlgorithm);
    }

    for (std::size_t bad_v : {std::size_t{0}, MAX_VOICES + 1u, SIZE_MAX}) {
        *cfg = SynthConfig{};
        cfg->max_voices = bad_v;
        check_throws([&] { auto s = std::make_unique<FmWavetableSynth>(48000.0, *cfg); }, Error::InvalidVoiceCount);
    }

    // Invalid enum domains
    {
        *cfg = SynthConfig{};
        cfg->lfo.waveform = static_cast<LfoWaveform>(99);
        check_throws_any([&] { auto s = std::make_unique<FmWavetableSynth>(48000.0, *cfg); });
    }
    {
        *cfg = SynthConfig{};
        cfg->wavetable.interpolation = static_cast<SampleInterpolation>(42);
        check_throws_any([&] { auto s = std::make_unique<FmWavetableSynth>(48000.0, *cfg); });
    }

    // Positive validator rejects subnormals < 1e-30
    check_throws([&] { validate_positive_bounded("p", 1.0e-35, 0.0, 100.0); }, Error::InvalidParameter);
    check_throws([&] { validate_positive_bounded("p", 0.0, 0.0, 100.0); }, Error::InvalidParameter);
    ISO_CHECK_EQ_DBL(validate_positive_bounded("p", 1.0, 0.1, 100.0), 1.0, 0.0);

    // CWE-681 f32 narrowing
    check_throws([&] { narrow_f32(static_cast<double>(FLT_MAX) * 2.0); }, Error::OutOfRange);
    check_throws([&] { narrow_f32(make_nan()); }, Error::NonFiniteInput);
    ISO_CHECK(narrow_f32(1.0e-40) == 0.0f);
    ISO_CHECK(narrow_f32(-0.0) == 0.0f);
}

void test_hostile_wavetables_and_boundaries() {
    // Wavetable validation
    check_throws_any([&] { WavetableBank::from_frames({}); });
    check_throws_any([&] { WavetableBank::from_frames(std::vector<std::vector<double>>(MAX_FRAMES + 1u, std::vector<double>(64u, 0.0))); });
    check_throws_any([&] { WavetableBank::from_frames({std::vector<double>(32u, 0.0)}); });
    check_throws_any([&] { WavetableBank::from_frames({std::vector<double>(1000u, 0.0)}); });
    check_throws_any([&] { WavetableBank::from_frames({std::vector<double>(MAX_FRAME_LEN * 2u, 0.0)}); });
    check_throws([&] { WavetableBank::from_frames({std::vector<double>(64u, make_nan())}); }, Error::NonFiniteInput);
    check_throws([&] { WavetableBank::from_frames({std::vector<double>(64u, 1.0e307)}); }, Error::InvalidWavetable);
    {
        WavetableBank ok_max_sample = WavetableBank::from_frames({std::vector<double>(64u, MAX_WAVETABLE_SAMPLE)});
        ISO_CHECK_EQ_UINT(ok_max_sample.frame_len(), 64u);
    }

    // Exact-size 1-element vector boundary, nullptr, overlap, and transactional rollback
    FmWavetableSynth synth(48000.0);
    synth.note_on(0u, 60u, 0.9);
    auto before_slots = synth.voice_slots();

    std::vector<double> l1(1u, 123.0);
    std::vector<double> r1(1u, 456.0);
    check_throws([&] { synth.render_block(nullptr, r1.data(), 1u); }, Error::NullPointer);
    check_throws([&] { synth.render_block(l1.data(), r1.data(), 0u); }, Error::InvalidBlockSize);
    check_throws([&] { synth.render_block(l1.data(), l1.data(), 1u); }, Error::InvalidParameter);
    ISO_CHECK(l1[0] == 123.0 && r1[0] == 456.0);
    ISO_CHECK(synth.voice_slots() == before_slots);

    synth.render_block(l1, r1);
    check_clean_sample(l1[0]);
    check_clean_sample(r1[0]);

    std::vector<double> overlap(16u, 0.0);
    check_throws([&] { synth.render_block(overlap.data(), overlap.data() + 4, 8u); }, Error::InvalidParameter);

    std::vector<double> l_over(MAX_BLOCK_SAMPLES + 1u, 7.0);
    std::vector<double> r_over(MAX_BLOCK_SAMPLES + 1u, 8.0);
    check_throws([&] { synth.render_block(l_over, r_over); }, Error::InvalidBlockSize);
    ISO_CHECK(l_over[0] == 7.0 && r_over[MAX_BLOCK_SAMPLES] == 8.0);

    std::vector<double> l_max(MAX_BLOCK_SAMPLES, 0.0);
    std::vector<double> r_max(MAX_BLOCK_SAMPLES, 0.0);
    synth.render_block(l_max, r_max);
}

void test_cwe_681_mpe_64voice_and_warrant() {
    const double srs[4] = { 8000.0, 48000.0, 384000.0, 8000.0 };
    const double atks[4] = { 1.0e-309, 1.0e-314, 1.0e-12, 0.0 };
    for (std::size_t i = 0u; i < 4u; ++i) {
        OperatorEnvelopeConfig ecfg{1.0e-310, atks[i], 1.0e-310, 0.6, 0.01, 0.5, 1.0e-310};
        OperatorEnvelope env(srs[i], ecfg);
        env.trigger(127u, 1.0);
        double first = env.next_sample();
        ISO_CHECK(first > 0.9);
        ISO_CHECK(env.stage() != EnvelopeStage::Attack);
    }

    VoiceAllocator alloc(4u, StealPolicy::Quietest);
    check_throws([&] { alloc.allocate(16u, 60u, 0.5); }, Error::OutOfRange);
    check_throws([&] { alloc.allocate(0u, 128u, 0.5); }, Error::OutOfRange);
    alloc.set_channel_pitch_bend(1u, 48.0);
    alloc.set_channel_aftertouch(1u, 0.95);
    alloc.set_channel_cc74(1u, 0.88);
    auto s1 = alloc.allocate(1u, 60u, 0.8);
    ISO_CHECK_EQ_DBL(alloc.slots()[s1.slot].pitch_bend_semitones, 48.0, 0.0);
    alloc.release_note(1u, 60u);
    alloc.mark_idle(s1.slot);
    auto s2 = alloc.allocate(2u, 64u, 0.8);
    ISO_CHECK_EQ_DBL(alloc.slots()[s2.slot].pitch_bend_semitones, 0.0, 0.0);
    ISO_CHECK_EQ_DBL(alloc.slots()[s2.slot].aftertouch, 0.0, 0.0);
    ISO_CHECK_EQ_DBL(alloc.slots()[s2.slot].cc74, 0.5, 0.0);

    auto tiny = make_hw_subnormal();
    auto s3 = alloc.allocate(0u, 60u, tiny);
    alloc.set_channel_pitch_bend(0u, make_neg_zero());
    check_clean_sample(alloc.slots()[s3.slot].velocity);
    check_clean_sample(alloc.slots()[s3.slot].pitch_bend_semitones);

    // 64-voice stress
    auto cfg = std::make_unique<SynthConfig>();
    cfg->max_voices = MAX_VOICES;
    cfg->wavetable.unison_voices = MAX_UNISON;
    cfg->wavetable.unison_detune_cents = 100.0;
    cfg->wavetable.wavefold_drive = 16.0;
    cfg->wavetable.wavefold_mix = 1.0;
    cfg->wavetable.phase_distortion = 0.95;
    cfg->wavetable.spectral_tilt = 1.0;
    cfg->fm_patch.feedback = 1.0;
    for (auto& op : cfg->fm_patch.operators) {
        op.mod_index = 16.0;
        op.freq_mode = FreqMode::ratio(64.0);
    }
    auto stress = std::make_unique<FmWavetableSynth>(48000.0, *cfg);
    for (std::size_t v = 0u; v < MAX_VOICES; ++v) {
        stress->note_on(static_cast<std::uint8_t>(v % 16u), static_cast<std::uint8_t>(36u + v), 1.0);
    }
    ISO_CHECK_EQ_UINT(stress->active_voice_count(), MAX_VOICES);
    for (std::uint8_t ch = 0u; ch < 16u; ++ch) stress->set_pitch_bend(ch, 96.0);
    std::vector<double> l(1024u, 0.0);
    std::vector<double> r(1024u, 0.0);
    for (std::size_t blk = 0u; blk < 4u; ++blk) {
        stress->render_block(l, r);
        for (std::size_t i = 0u; i < 1024u; ++i) {
            check_clean_sample(l[i]);
            check_clean_sample(r[i]);
            ISO_CHECK(detail::d_abs(l[i]) <= 1.0 + 1.0e-12);
            ISO_CHECK(detail::d_abs(r[i]) <= 1.0 + 1.0e-12);
        }
    }

    // Warrant contract checks
    ISO_CHECK(warrant_validate_sample_rate(8000u));
    ISO_CHECK(warrant_validate_sample_rate(384000u));
    check_throws([&] { warrant_validate_sample_rate(7999u); }, Error::InvalidSampleRate);
    ISO_CHECK(warrant_validate_algorithm(32u));
    check_throws([&] { warrant_validate_algorithm(33u); }, Error::InvalidAlgorithm);
    ISO_CHECK(warrant_validate_voice_count(64u));
    check_throws([&] { warrant_validate_voice_count(65u); }, Error::InvalidVoiceCount);
    ISO_CHECK(warrant_validate_block_len(4096u));
    check_throws([&] { warrant_validate_block_len(4097u); }, Error::InvalidBlockSize);
    ISO_CHECK(warrant_validate_wavetable_dims(64u, 2048u));
    check_throws([&] { warrant_validate_wavetable_dims(65u, 2048u); }, Error::InvalidWavetable);
    ISO_CHECK(warrant_validate_midi_event(15u, 127u, 10000u));
    check_throws([&] { warrant_validate_midi_event(16u, 60u, 5000u); }, Error::OutOfRange);
    check_throws([&] { warrant_validate_midi_event(0u, 60u, 10001u); }, Error::InvalidParameter);
    ISO_CHECK(warrant_clamp_feedback_bps(25000) == 10000);
    ISO_CHECK(warrant_clamp_feedback_bps(-25000) == -10000);
    ISO_CHECK(warrant_clamp_mod_index_bps(500000u) == 160000u);
    ISO_CHECK(warrant_flush_denormal_scaled(0u) == 0u);
    ISO_CHECK(warrant_flush_denormal_scaled(1u) == 1u);
}

void test_pbt_determinism_and_random_patches() {
    SplitMix64 rng(UINT64_C(0x53594E3032464D01));
    auto patch = std::make_unique<FmPatchConfig>();
    for (std::size_t trial = 0u; trial < 40u; ++trial) {
        double sr = 8000.0 + rng.next_unit_f64() * (384000.0 - 8000.0);
        *patch = FmPatchConfig{};
        if ((rng.next_u64() & 3u) == 0u) {
            CustomFmRouting c;
            c.carrier_weights = {};
            for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
                c.carrier_weights[i] = ((rng.next_u64() & 1u) == 0u) ? rng.next_unit_f64() : 0.0;
                c.feedback[i] = rng.next_bipolar_f64();
                for (std::size_t j = 0u; j < NUM_OPERATORS; ++j) {
                    c.matrix[i][j] = (i != j && (rng.next_u64() % 3u) == 0u)
                        ? (rng.next_bipolar_f64() * 16.0)
                        : 0.0;
                }
            }
            patch->routing = FmRouting::from_custom(c);
        } else {
            patch->routing = FmRouting::dx7(static_cast<std::uint8_t>((rng.next_u64() % MAX_DX7_ALGORITHMS) + 1u));
        }
        patch->feedback = rng.next_bipolar_f64();
        for (auto& op : patch->operators) {
            op.freq_mode = ((rng.next_u64() & 3u) == 0u)
                ? FreqMode::fixed_hz(rng.next_unit_f64() * 20000.0)
                : FreqMode::ratio(rng.next_unit_f64() * 16.0);
            op.detune_cents = rng.next_bipolar_f64() * 1200.0;
            op.level = rng.next_unit_f64();
            op.mod_index = rng.next_unit_f64() * 16.0;
        }
        FmVoice voice(sr, *patch);
        voice.note_on(static_cast<std::uint8_t>(rng.next_u64() % 128u), *patch);
        for (std::size_t s_idx = 0u; s_idx < 128u; ++s_idx) {
            double out = voice.process_sample(20.0 + rng.next_unit_f64() * 15000.0, 0.8, 1.0, *patch);
            check_clean_sample(out);
            ISO_CHECK(detail::d_abs(out) <= 1.0 + 1.0e-12);
        }
    }

    SplitMix64 srng(UINT64_C(0x53594E3032535904));
    auto cfg = std::make_unique<SynthConfig>();
    for (std::size_t trial = 0u; trial < 10u; ++trial) {
        double sr = 44100.0 + srng.next_unit_f64() * 51900.0;
        *cfg = SynthConfig{};
        cfg->max_voices = static_cast<std::size_t>((srng.next_u64() % 16u) + 1u);
        cfg->fm_mix = srng.next_unit_f64();
        cfg->wt_mix = srng.next_unit_f64();
        cfg->master_gain = srng.next_unit_f64() * 2.0;
        cfg->soft_clip = (srng.next_u64() & 1u) == 0u;

        auto sa = std::make_unique<FmWavetableSynth>(sr, *cfg);
        auto sb = std::make_unique<FmWavetableSynth>(sr, *cfg);

        for (std::size_t step = 0u; step < 12u; ++step) {
            std::uint8_t ch = static_cast<std::uint8_t>(srng.next_u64() % 16u);
            std::uint8_t note = static_cast<std::uint8_t>(24u + (srng.next_u64() % 72u));
            double vel = 0.1 + srng.next_unit_f64() * 0.9;
            if ((step % 3u) == 2u) {
                sa->note_off(ch, note);
                sb->note_off(ch, note);
            } else {
                sa->note_on(ch, note, vel);
                sb->note_on(ch, note, vel);
            }
            std::size_t blk_len = static_cast<std::size_t>((srng.next_u64() % 256u) + 1u);
            std::vector<double> la(blk_len, 0.0), ra(blk_len, 0.0);
            std::vector<double> lb(blk_len, 0.0), rb(blk_len, 0.0);
            sa->render_block(la, ra);
            sb->render_block(lb, rb);
            ISO_CHECK(la == lb && ra == rb);
            for (std::size_t i = 0u; i < blk_len; ++i) {
                check_clean_sample(la[i]);
                check_clean_sample(ra[i]);
            }
        }
    }
}

void test_round1_regressions() {
    double hw_sub = make_hw_subnormal();
    double res = 0.0;

    // 1. warp_phase_distortion subnormals (5e-324, 1e-35) flush to +0.0
    res = warp_phase_distortion(hw_sub, 0.0);
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));
    res = warp_phase_distortion(hw_sub, 0.5);
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));
    res = warp_phase_distortion(1.0e-35, 0.0);
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));
    res = warp_phase_distortion(1.0e-35, 0.5);
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));
    res = warp_phase_distortion(make_neg_zero(), 0.5);
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));
    res = warp_phase_distortion(make_nan(), 0.5);
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));

    // 2. convex_mix with non-finite t defaults tc = 0.0 -> returns a (flushed)
    ISO_CHECK_EQ_DBL(convex_mix(1.0, 2.0, make_nan()), 1.0, 0.0);
    ISO_CHECK_EQ_DBL(convex_mix(1.0, 2.0, make_pos_inf()), 1.0, 0.0);
    ISO_CHECK_EQ_DBL(convex_mix(1.0, 2.0, make_neg_inf()), 1.0, 0.0);
    res = convex_mix(make_neg_zero(), 2.0, make_nan());
    ISO_CHECK(res == 0.0 && !is_neg_zero(res));

    // 3. FmRouting disabled arm canonicalization
    auto cfg = std::make_unique<SynthConfig>();
    cfg->fm_patch.routing.kind = FmRouting::Kind::Dx7;
    cfg->fm_patch.routing.dx7_algorithm = 5u;
    cfg->fm_patch.routing.custom.matrix[0][0] = 999999.0;
    cfg->fm_patch.routing.custom.matrix[2][3] = 1.0e-35;
    cfg->fm_patch.routing.custom.carrier_weights[0] = 1.0;
    cfg->fm_patch.routing.custom.carrier_weights[4] = 99.0;
    cfg->fm_patch.routing.custom.feedback[0] = 0.75;
    auto synth_dx7 = std::make_unique<FmWavetableSynth>(48000.0, *cfg);
    const FmRouting& r_dx7 = synth_dx7->config().fm_patch.routing;
    ISO_CHECK(r_dx7.kind == FmRouting::Kind::Dx7);
    ISO_CHECK_EQ_UINT(r_dx7.dx7_algorithm, 5u);
    for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
        for (std::size_t j = 0u; j < NUM_OPERATORS; ++j) {
            ISO_CHECK(r_dx7.custom.matrix[i][j] == 0.0 && !is_neg_zero(r_dx7.custom.matrix[i][j]));
        }
        ISO_CHECK(r_dx7.custom.carrier_weights[i] == 0.0 && !is_neg_zero(r_dx7.custom.carrier_weights[i]));
        ISO_CHECK(r_dx7.custom.feedback[i] == 0.0 && !is_neg_zero(r_dx7.custom.feedback[i]));
    }

    *cfg = SynthConfig{};
    cfg->fm_patch.routing.kind = FmRouting::Kind::Custom;
    cfg->fm_patch.routing.dx7_algorithm = 255u;
    cfg->fm_patch.routing.custom.matrix[0][1] = 2.5;
    auto synth_custom = std::make_unique<FmWavetableSynth>(48000.0, *cfg);
    const FmRouting& r_custom = synth_custom->config().fm_patch.routing;
    ISO_CHECK(r_custom.kind == FmRouting::Kind::Custom);
    ISO_CHECK_EQ_UINT(r_custom.dx7_algorithm, 1u);
    ISO_CHECK_EQ_DBL(r_custom.custom.matrix[0][1], 2.5, 0.0);

    // 4. 2D from_frames structural pass before sample scan: jagged {64xNaN, 3x0} -> Error::InvalidWavetable
    check_throws([&] {
        WavetableBank::from_frames({
            std::vector<double>(64u, make_nan()),
            std::vector<double>(3u, 0.0)
        });
    }, Error::InvalidWavetable);
    check_throws([&] {
        WavetableBank::from_frames({
            std::vector<double>(64u, 0.0),
            std::vector<double>(3u, 0.0)
        });
    }, Error::InvalidWavetable);
}

} // namespace

int main() {
    test_all_32_dx7_algorithms();
    test_dx7_feedback_and_custom_matrix();
    test_wavetable_mipmap_and_unison();
    test_five_stage_envelope_and_hybrid_synth();
    test_hostile_configs_and_enums();
    test_hostile_wavetables_and_boundaries();
    test_cwe_681_mpe_64voice_and_warrant();
    test_pbt_determinism_and_random_patches();
    test_round1_regressions();
    return ISO_TEST_RESULT();
}

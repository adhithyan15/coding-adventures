// synth_subtractive_test.cpp — Unit, Hostile-Input, Boundary & PBT Suite (SYN01).
#include "iso_test.h"
#include "synth_subtractive.hpp"

#include <array>
#include <cfloat>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <limits>
#include <type_traits>
#include <vector>

namespace syn = ca::synth_subtractive;

static_assert(std::is_nothrow_move_constructible_v<syn::PolyBlepOscillator>, "Rule-of-5 nothrow move");
static_assert(std::is_nothrow_move_constructible_v<syn::ZdfSvfFilter>, "Rule-of-5 nothrow move");
static_assert(std::is_nothrow_move_constructible_v<syn::LadderFilter>, "Rule-of-5 nothrow move");
static_assert(std::is_nothrow_move_constructible_v<syn::AdsrEnvelope>, "Rule-of-5 nothrow move");
static_assert(std::is_nothrow_move_constructible_v<syn::Lfo>, "Rule-of-5 nothrow move");
static_assert(std::is_nothrow_move_constructible_v<syn::VoiceAllocator>, "Rule-of-5 nothrow move");
static_assert(std::is_nothrow_move_constructible_v<syn::SubtractiveSynth>, "Rule-of-5 nothrow move");

static std::uint64_t d_to_bits(double x) noexcept {
    std::uint64_t bits = 0u;
    std::memcpy(&bits, &x, sizeof(bits));
    return bits;
}

static bool f_is_neg_zero(float x) noexcept {
    std::uint32_t bits = 0u;
    if (x != 0.0f) return false;
    std::memcpy(&bits, &x, sizeof(bits));
    return (bits >> 31u) != 0u;
}

template <typename Fn>
static bool throws_err(Fn&& fn, syn::Error expected) {
    try {
        fn();
        return false;
    } catch (const syn::SynthError& e) {
        return e.code() == expected;
    } catch (...) {
        return false;
    }
}

template <typename Fn>
static bool throws_any(Fn&& fn) {
    try {
        fn();
        return false;
    } catch (const syn::SynthError&) {
        return true;
    } catch (...) {
        return false;
    }
}

static double pbt_range_d(syn::SplitMix64& rng, double lo, double hi) noexcept {
    return lo + (hi - lo) * rng.next_unit_f64();
}

static std::size_t pbt_range_sz(syn::SplitMix64& rng, std::size_t lo, std::size_t hi_inc) noexcept {
    return lo + static_cast<std::size_t>(rng.next_u64() % static_cast<std::uint64_t>(hi_inc - lo + 1u));
}

static void test_polyblep_waveforms_and_pwm() {
    const double sr = 48000.0;
    const std::array<syn::OscWaveform, 6> wfs = {
        syn::OscWaveform::Saw, syn::OscWaveform::Square, syn::OscWaveform::Triangle,
        syn::OscWaveform::Sine, syn::OscWaveform::SubOsc, syn::OscWaveform::Noise
    };
    for (auto wf : wfs) {
        syn::PolyBlepOscConfig cfg{};
        cfg.waveform = wf;
        cfg.freq_hz = 440.0;
        syn::PolyBlepOscillator osc(sr, cfg);
        std::vector<double> buf(1024u, 0.0);
        osc.process_block(buf);
        bool any_nonzero = false;
        for (double s : buf) {
            ISO_CHECK(std::isfinite(s) && std::abs(s) <= 1.25);
            if (std::abs(s) > 0.1) any_nonzero = true;
        }
        ISO_CHECK(any_nonzero);
    }

    syn::PolyBlepOscConfig c_lo{};
    c_lo.waveform = syn::OscWaveform::Square;
    c_lo.freq_hz = 200.0;
    c_lo.duty_cycle = 0.2;
    syn::PolyBlepOscConfig c_hi = c_lo;
    c_hi.duty_cycle = 0.8;

    syn::PolyBlepOscillator osc_lo(sr, c_lo);
    syn::PolyBlepOscillator osc_hi(sr, c_hi);
    std::vector<double> b_lo(2400u, 0.0), b_hi(2400u, 0.0);
    osc_lo.process_block(b_lo);
    osc_hi.process_block(b_hi);
    double sum_lo = 0.0, sum_hi = 0.0;
    for (std::size_t i = 0u; i < 2400u; ++i) {
        sum_lo += b_lo[i];
        sum_hi += b_hi[i];
    }
    ISO_CHECK((sum_lo / 2400.0) < -0.4);
    ISO_CHECK((sum_hi / 2400.0) > 0.4);

    syn::PolyBlepOscConfig u_cfg{};
    u_cfg.waveform = syn::OscWaveform::Saw;
    u_cfg.freq_hz = 220.0;
    u_cfg.unison_voices = 8u;
    u_cfg.detune_cents = 35.0;
    u_cfg.stereo_spread = 1.0;
    syn::PolyBlepOscillator u_osc(sr, u_cfg);
    std::vector<double> l(512u, 0.0), r(512u, 0.0);
    u_osc.render_stereo_block(l, r);
    double diff_e = 0.0;
    for (std::size_t i = 0u; i < 512u; ++i) {
        const double d = l[i] - r[i];
        diff_e += d * d;
    }
    ISO_CHECK(diff_e > 0.1);
}

static void test_svf_and_ladder_modes_and_decay() {
    const double sr = 48000.0;
    const std::array<syn::FilterMode, 4> modes = {
        syn::FilterMode::Lowpass, syn::FilterMode::Highpass,
        syn::FilterMode::Bandpass, syn::FilterMode::Notch
    };
    std::vector<double> exc(256u, 0.0);
    exc[0] = 1.0;

    for (auto mode : modes) {
        syn::ZdfSvfFilter svf(sr, syn::ZdfSvfConfig{ mode, 1200.0, 0.9, 2.0 });
        syn::LadderFilter lad(sr, syn::LadderFilterConfig{ mode, 1200.0, 0.9, 2.0 });
        ISO_CHECK(svf.g_coeff() >= syn::SUBNORMAL_THRESHOLD);
        ISO_CHECK(lad.g_coeff() >= syn::SUBNORMAL_THRESHOLD);

        std::vector<double> out_svf(256u, 0.0), out_lad(256u, 0.0);
        svf.process_block(exc, out_svf);
        lad.process_block(exc, out_lad);
        for (std::size_t i = 0u; i < 256u; ++i) {
            ISO_CHECK(std::isfinite(out_svf[i]));
            ISO_CHECK(std::isfinite(out_lad[i]));
        }

        double prev_e = svf.total_energy_sq();
        for (std::size_t i = 0u; i < 128u; ++i) {
            (void)svf.process_sample(0.0);
            const double e = svf.total_energy_sq();
            ISO_CHECK(e <= prev_e + 1.0e-15);
            prev_e = e;
        }
    }
}

static void test_voice_allocator_and_synth_mpe() {
    {
        syn::VoiceAllocator alloc(2u, syn::StealPolicy::Oldest);
        auto a = alloc.allocate(0u, 60u, 0.8);
        ISO_CHECK(a.first == 0u && !a.second);
        auto b = alloc.allocate(0u, 64u, 0.8);
        ISO_CHECK(b.first == 1u && !b.second);
        auto c = alloc.allocate(0u, 67u, 0.8);
        ISO_CHECK(c.first == 0u && c.second);
    }
    {
        syn::VoiceAllocator q(2u, syn::StealPolicy::Quietest);
        (void)q.allocate(0u, 60u, 0.8);
        (void)q.allocate(0u, 64u, 0.8);
        q.set_amp_level(0u, 0.9);
        q.set_amp_level(1u, 0.1);
        auto c = q.allocate(0u, 67u, 0.8);
        ISO_CHECK(c.first == 1u && c.second);
    }
    {
        syn::SubtractiveSynthConfig cfg{};
        cfg.max_voices = 4u;
        cfg.amp_adsr = syn::AdsrConfig{ 0.0, 0.01, 0.8, 0.005 };
        syn::SubtractiveSynth synth(48000.0, cfg);
        synth.note_on(0u, 60u, 0.9);
        synth.set_pitch_bend(0u, 12.0);
        synth.set_cc74(0u, 0.75);
        synth.set_aftertouch(0u, 0.5);
        ISO_CHECK_EQ_UINT(synth.active_voices(), 1u);

        std::vector<double> l(256u, 0.0), r(256u, 0.0);
        synth.render_block(l, r);
        bool any_sig = false;
        for (std::size_t i = 0u; i < 256u; ++i) {
            ISO_CHECK(std::isfinite(l[i]) && std::isfinite(r[i]));
            if (std::abs(l[i]) > 1.0e-3) any_sig = true;
        }
        ISO_CHECK(any_sig);

        synth.note_off(0u, 60u);
        for (int i = 0; i < 20; ++i) synth.render_block(l, r);
        ISO_CHECK_EQ_UINT(synth.active_voices(), 0u);
    }
}

static void test_hostile_and_exact_alloc_boundaries() {
    const double qnan = std::numeric_limits<double>::quiet_NaN();
    const double pinf = std::numeric_limits<double>::infinity();
    const double ninf = -std::numeric_limits<double>::infinity();

    for (double bad_sr : { 0.0, -0.0, -48000.0, 0.5, 384000.01, qnan, pinf, ninf }) {
        ISO_CHECK(throws_any([&] { syn::PolyBlepOscillator o(bad_sr); }));
        ISO_CHECK(throws_any([&] { syn::ZdfSvfFilter f(bad_sr); }));
        ISO_CHECK(throws_any([&] { syn::LadderFilter f(bad_sr); }));
        ISO_CHECK(throws_any([&] { syn::AdsrEnvelope e(bad_sr); }));
        ISO_CHECK(throws_any([&] { syn::Lfo l(bad_sr); }));
        ISO_CHECK(throws_any([&] { syn::SubtractiveSynth s(bad_sr); }));
    }
    ISO_CHECK(throws_err([] { syn::PolyBlepOscillator o(0.0); }, syn::Error::ZeroDivision));

    /* narrow_f32 & FTZ checks */
    ISO_CHECK_EQ_UINT(static_cast<unsigned long>(d_to_bits(syn::flush_denormal(5.0e-324))), 0uL);
    ISO_CHECK_EQ_UINT(static_cast<unsigned long>(d_to_bits(syn::flush_denormal(-0.0))), 0uL);
    ISO_CHECK(throws_err([&] { (void)syn::flush_denormal(qnan); }, syn::Error::NonFiniteOutput));
    ISO_CHECK(!f_is_neg_zero(syn::narrow_f32(-0.0)));
    ISO_CHECK(syn::narrow_f32(1.0e-42) == 0.0f && !f_is_neg_zero(syn::narrow_f32(1.0e-42)));
    ISO_CHECK(throws_err([] { (void)syn::narrow_f32(1.0e40); }, syn::Error::OutOfRange));
    ISO_CHECK(throws_err([&] { (void)syn::narrow_f32(qnan); }, syn::Error::NonFiniteInput));
    ISO_CHECK(throws_err([&] { (void)syn::narrow_f32(pinf); }, syn::Error::NonFiniteInput));

    /* Extreme finite inputs across all SVF and Ladder modes */
    const std::vector<double> extremes = {
        DBL_MAX, -DBL_MAX, 1.0e250, -1.0e250, 1.0e-310, -1.0e-310,
        5.0e-324, -0.0, 0.0, 1.0, -1.0
    };
    for (auto mode : { syn::FilterMode::Lowpass, syn::FilterMode::Highpass,
                       syn::FilterMode::Bandpass, syn::FilterMode::Notch }) {
        syn::ZdfSvfFilter svf(48000.0, syn::ZdfSvfConfig{ mode, 0.45 * 48000.0, 0.995, 10.0 });
        syn::LadderFilter lad(48000.0, syn::LadderFilterConfig{ mode, 0.45 * 48000.0, 0.99, 10.0 });
        std::vector<double> out_s(extremes.size(), 0.0), out_l(extremes.size(), 0.0);
        svf.process_block(extremes, out_s);
        lad.process_block(extremes, out_l);
        for (std::size_t i = 0u; i < extremes.size(); ++i) {
            ISO_CHECK(std::isfinite(out_s[i]) && (out_s[i] == 0.0 || std::abs(out_s[i]) >= syn::SUBNORMAL_THRESHOLD));
            ISO_CHECK(std::isfinite(out_l[i]) && (out_l[i] == 0.0 || std::abs(out_l[i]) >= syn::SUBNORMAL_THRESHOLD));
        }
    }

    /* Transactional mid-block NaN */
    {
        syn::ZdfSvfFilter svf(48000.0);
        (void)svf.process_sample(0.75);
        const double e_before = svf.total_energy_sq();
        const std::vector<double> bad_in = { 0.5, -0.5, qnan, 0.25 };
        std::vector<double> sentinel(4u, 42.5);
        ISO_CHECK(throws_err([&] { svf.process_block(bad_in, sentinel); }, syn::Error::NonFiniteInput));
        ISO_CHECK_EQ_DBL(sentinel[0], 42.5, 0.0);
        ISO_CHECK_EQ_DBL(svf.total_energy_sq(), e_before, 0.0);
    }

    /* Exact 1-element std::vector structural-before-scan & overlap checks */
    {
        std::vector<double> exact1(1u, 0.25);
        std::vector<double> exact1_b(1u, 0.5);
        std::vector<double> overlap4(4u, 0.0);
        syn::PolyBlepOscillator osc(48000.0);
        syn::ZdfSvfFilter svf(48000.0);
        syn::LadderFilter lad(48000.0);
        syn::SubtractiveSynth synth(48000.0);

        ISO_CHECK(throws_err([&] { osc.process_block(exact1.data(), syn::MAX_BLOCK_FRAMES + 1u); },
                             syn::Error::LimitExceeded));
        ISO_CHECK(throws_err([&] { osc.render_stereo_block(exact1.data(), exact1_b.data(), syn::MAX_BLOCK_FRAMES + 1u); },
                             syn::Error::LimitExceeded));
        ISO_CHECK(throws_err([&] { svf.process_block(exact1.data(), exact1_b.data(), syn::MAX_BLOCK_FRAMES + 1u); },
                             syn::Error::LimitExceeded));
        ISO_CHECK(throws_err([&] { lad.process_block(exact1.data(), exact1_b.data(), syn::MAX_BLOCK_FRAMES + 1u); },
                             syn::Error::LimitExceeded));
        ISO_CHECK(throws_err([&] { synth.render_block(exact1.data(), exact1_b.data(), syn::MAX_BLOCK_FRAMES + 1u); },
                             syn::Error::LimitExceeded));

        ISO_CHECK(throws_err([&] { osc.render_stereo_block(&overlap4[0], &overlap4[1], 3u); },
                             syn::Error::Aliasing));
        ISO_CHECK(throws_err([&] { svf.process_block(&overlap4[0], &overlap4[1], 3u); },
                             syn::Error::Aliasing));
        ISO_CHECK(throws_err([&] { lad.process_block(&overlap4[0], &overlap4[1], 3u); },
                             syn::Error::Aliasing));
        ISO_CHECK(throws_err([&] { synth.render_block(&overlap4[0], &overlap4[1], 3u); },
                             syn::Error::Aliasing));

        ISO_CHECK(throws_err([&] { osc.process_block(nullptr, 1u); }, syn::Error::NullPointer));
        ISO_CHECK(throws_err([&] { synth.render_block(nullptr, exact1_b.data(), 1u); }, syn::Error::NullPointer));

        /* Enum domain validation */
        ISO_CHECK(throws_err([&] { osc.set_waveform(static_cast<syn::OscWaveform>(99)); }, syn::Error::OutOfRange));
        ISO_CHECK(throws_err([&] { svf.set_mode(static_cast<syn::FilterMode>(99)); }, syn::Error::OutOfRange));
        ISO_CHECK(throws_err([&] { lad.set_mode(static_cast<syn::FilterMode>(99)); }, syn::Error::OutOfRange));

        /* render_frame_modulated finite & duty clamping guard + SubtractiveSynth -0.0 / pre-alloc adsr validation */
        {
            auto lr = osc.render_frame_modulated(qnan, -1.0e100);
            ISO_CHECK(std::isfinite(lr.first) && std::isfinite(lr.second));
            ISO_CHECK(std::abs(lr.first) <= 1.25 && std::abs(lr.second) <= 1.25);

            syn::SubtractiveSynthConfig bad_adsr{};
            bad_adsr.amp_adsr.attack_seconds = -1.0;
            ISO_CHECK(throws_err([&] { syn::SubtractiveSynth bad(48000.0, bad_adsr); }, syn::Error::OutOfRange));

            syn::SubtractiveSynthConfig neg_z{};
            neg_z.master_gain = -0.0;
            neg_z.amp_adsr.attack_seconds = -0.0;
            syn::SubtractiveSynth clean_z(48000.0, neg_z);
            ISO_CHECK((d_to_bits(clean_z.config().master_gain) >> 63u) == 0u);
            ISO_CHECK((d_to_bits(clean_z.config().amp_adsr.attack_seconds) >> 63u) == 0u);
        }
    }

    /* Ultra-short attack = 1e-309 */
    {
        syn::AdsrEnvelope env(1.0, syn::AdsrConfig{ 1.0e-309, 0.0, 0.75, 0.0 });
        env.trigger(true);
        ISO_CHECK_EQ_INT(static_cast<int>(env.stage()), static_cast<int>(syn::AdsrStage::Sustain));
        ISO_CHECK_EQ_DBL(env.next_sample(), 0.75, 1.0e-12);
    }
}

static void test_pbt_determinism_and_stability() {
    syn::SplitMix64 rng(0x53594E3031010001ULL);
    const std::array<syn::OscWaveform, 6> wfs = {
        syn::OscWaveform::Saw, syn::OscWaveform::Square, syn::OscWaveform::Triangle,
        syn::OscWaveform::Sine, syn::OscWaveform::SubOsc, syn::OscWaveform::Noise
    };

    for (int iter = 0; iter < 32; ++iter) {
        const double sr = pbt_range_d(rng, 8000.0, 192000.0);
        syn::PolyBlepOscConfig cfg{};
        cfg.waveform = wfs[pbt_range_sz(rng, 0u, 5u)];
        cfg.freq_hz = pbt_range_d(rng, 20.0, 0.45 * sr);
        cfg.duty_cycle = pbt_range_d(rng, 0.05, 0.95);
        cfg.unison_voices = pbt_range_sz(rng, 1u, syn::MAX_UNISON);
        cfg.detune_cents = pbt_range_d(rng, 0.0, 1200.0);
        cfg.stereo_spread = pbt_range_d(rng, 0.0, 1.0);
        cfg.seed = rng.next_u64();

        syn::PolyBlepOscillator a(sr, cfg);
        syn::PolyBlepOscillator b(sr, cfg);
        const std::size_t frames = pbt_range_sz(rng, 16u, 256u);
        std::vector<double> al(frames, 0.0), ar(frames, 0.0), bl(frames, 0.0), br(frames, 0.0);
        a.render_stereo_block(al, ar);
        b.render_stereo_block(bl, br);
        for (std::size_t i = 0u; i < frames; ++i) {
            ISO_CHECK(d_to_bits(al[i]) == d_to_bits(bl[i]));
            ISO_CHECK(d_to_bits(ar[i]) == d_to_bits(br[i]));
            ISO_CHECK(std::isfinite(al[i]) && std::abs(al[i]) <= 1.5);
        }
    }

    for (int iter = 0; iter < 8; ++iter) {
        const double sr = pbt_range_d(rng, 22050.0, 96000.0);
        syn::SubtractiveSynthConfig cfg{};
        cfg.max_voices = pbt_range_sz(rng, 2u, 16u);
        cfg.filter_kind = (pbt_range_sz(rng, 0u, 1u) == 0u) ? syn::FilterKind::ZdfSvf : syn::FilterKind::Ladder;
        cfg.filter_cutoff_hz = pbt_range_d(rng, 100.0, 0.4 * sr);
        cfg.filter_resonance = pbt_range_d(rng, 0.0, 0.9);
        cfg.unison_voices = pbt_range_sz(rng, 1u, 4u);

        syn::SubtractiveSynth whole(sr, cfg);
        syn::SubtractiveSynth chunked(sr, cfg);
        for (std::uint8_t ch = 0u; ch < 3u; ++ch) {
            const std::uint8_t note = static_cast<std::uint8_t>(pbt_range_sz(rng, 36u, 84u));
            const double vel = pbt_range_d(rng, 0.2, 1.0);
            const double bend = pbt_range_d(rng, -96.0, 96.0);
            whole.note_on(ch, note, vel);
            chunked.note_on(ch, note, vel);
            whole.set_pitch_bend(ch, bend);
            chunked.set_pitch_bend(ch, bend);
        }
        std::vector<double> wl(256u, 0.0), wr(256u, 0.0);
        std::vector<double> cl(256u, 0.0), cr(256u, 0.0);
        whole.render_block(wl, wr);
        chunked.render_block(cl.data(), cr.data(), 100u);
        chunked.render_block(cl.data() + 100u, cr.data() + 100u, 156u);
        for (std::size_t i = 0u; i < 256u; ++i) {
            ISO_CHECK(d_to_bits(wl[i]) == d_to_bits(cl[i]));
            ISO_CHECK(d_to_bits(wr[i]) == d_to_bits(cr[i]));
        }
    }
}

int main() {
    test_polyblep_waveforms_and_pwm();
    test_svf_and_ladder_modes_and_decay();
    test_voice_allocator_and_synth_mpe();
    test_hostile_and_exact_alloc_boundaries();
    test_pbt_determinism_and_stability();
    return ISO_TEST_RESULT();
}

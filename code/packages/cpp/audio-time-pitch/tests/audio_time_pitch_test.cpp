// audio_time_pitch_test.cpp — Unit, Hostile-Input, Boundary, Memory-Safety & PBT
// Suite for `cpp/audio-time-pitch` (`AUD02`).
//
// Pure ISO C++17 using `iso_test.h` (zero external dependencies, zero <cmath>).
#include "audio_time_pitch.hpp"
#include "iso_test.h"

#include <cfloat>
#include <cstdint>
#include <cstring>
#include <limits>
#include <type_traits>
#include <utility>
#include <vector>

using namespace ca::audio_time_pitch;

namespace {

constexpr double TEST_PI = 3.14159265358979323846264338327950288;
constexpr double TEST_TWO_PI = 6.28318530717958647692528676655900577;

double t_abs(double x) noexcept { return x < 0.0 ? -x : x; }

std::uint64_t dbl_bits(double x) noexcept {
    std::uint64_t u = 0u;
    std::memcpy(&u, &x, sizeof(u));
    return u;
}

// IEEE-754 specials built from exact bit patterns (no 0/0 or 1/0 runtime FP traps, CWE-369).
double from_bits(std::uint64_t bits) noexcept {
    double d = 0.0;
    std::memcpy(&d, &bits, sizeof(d));
    return d;
}
double make_nan() noexcept { return from_bits(UINT64_C(0x7FF8000000000000)); }
double make_pos_inf() noexcept { return from_bits(UINT64_C(0x7FF0000000000000)); }
double make_neg_inf() noexcept { return from_bits(UINT64_C(0xFFF0000000000000)); }

double t_sin(double x) noexcept {
    const double turns = static_cast<double>(static_cast<std::int64_t>(x / TEST_TWO_PI));
    double r = x - turns * TEST_TWO_PI;
    while (r > TEST_PI) r -= TEST_TWO_PI;
    while (r < -TEST_PI) r += TEST_TWO_PI;
    const double r2 = r * r;
    double term = r;
    double sum = r;
    for (int n = 1; n <= 12; ++n) {
        term *= -r2 / static_cast<double>((2 * n) * (2 * n + 1));
        sum += term;
    }
    return sum;
}

double t_cos(double x) noexcept { return t_sin(x + 0.5 * TEST_PI); }

double t_exp_neg(double x) noexcept {
    if (x <= 0.0) return 1.0;
    if (x > 60.0) return 0.0;
    double term = 1.0;
    double sum = 1.0;
    for (int n = 1; n <= 80; ++n) {
        term *= x / static_cast<double>(n);
        sum += term;
        if (term < 1.0e-16 * sum) break;
    }
    return 1.0 / sum;
}

double t_pow2(double x) noexcept {
    const double ax = x * 0.69314718055994530942;
    double term = 1.0;
    double sum = 1.0;
    for (int n = 1; n <= 24; ++n) {
        term *= ax / static_cast<double>(n);
        sum += term;
    }
    return sum;
}

struct SplitMix64 {
    std::uint64_t state;
    explicit SplitMix64(std::uint64_t seed) : state(seed) {}
    std::uint64_t next_u64() noexcept {
        state += 0x9E3779B97F4A7C15ULL;
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
        z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
        return z ^ (z >> 31);
    }
    std::uint64_t bounded(std::uint64_t b) noexcept { return next_u64() % b; }
    double unit() noexcept { return static_cast<double>(next_u64() >> 11) / 9007199254740992.0; }
};

std::vector<double> sine_wave(double freq_hz, double sr, std::size_t frames, double amp) {
    std::vector<double> out(frames, 0.0);
    for (std::size_t i = 0u; i < frames; ++i) {
        out[i] = amp * t_sin(TEST_TWO_PI * freq_hz * static_cast<double>(i) / sr);
    }
    return out;
}

bool is_hygienic(double v) noexcept {
    const bool fin = (v == v) && ((v - v) == 0.0) && (v <= DBL_MAX) && (v >= -DBL_MAX);
    const bool ftz = (v == 0.0) || (t_abs(v) >= SUBNORMAL_THRESHOLD);
    const bool amp = t_abs(v) <= MAX_SAMPLE_AMPLITUDE;
    const bool no_neg_zero = dbl_bits(v) != dbl_bits(-0.0);
    return fin && ftz && amp && no_neg_zero;
}

template <typename Fn>
Error expect_err(Fn&& fn) {
    try {
        fn();
    } catch (const TimePitchError& e) {
        return e.code();
    }
    return static_cast<Error>(-1);
}

void test_warrant_and_hostile_scalars() {
    const double non_finites[3] = {
        make_nan(),
        make_pos_inf(),
        make_neg_inf()
    };
    const double subnormals[2] = { DBL_MIN / 2.0, -DBL_MIN / 4.0 };

    for (double bad : non_finites) {
        ISO_CHECK(expect_err([&] { (void)validate_sample_rate(bad); }) == Error::NonFiniteInput);
        ISO_CHECK(expect_err([&] { (void)validate_time_ratio(bad); }) == Error::NonFiniteInput);
        ISO_CHECK(expect_err([&] { (void)validate_pitch_semitones(bad); }) == Error::NonFiniteInput);
        ISO_CHECK(expect_err([&] { (void)validate_transient_threshold(bad); }) == Error::NonFiniteInput);
        ISO_CHECK(expect_err([&] { (void)checked_output_frames(1024u, bad); }) == Error::NonFiniteInput);
        ISO_CHECK(expect_err([&] { (void)flush_denormal(bad); }) == Error::NonFiniteOutput);
        ISO_CHECK(expect_err([&] { (void)canonicalize_input_sample(bad); }) == Error::NonFiniteInput);
        ISO_CHECK(expect_err([&] { (void)canonicalize_output_sample(bad); }) == Error::NonFiniteOutput);
    }
    for (double sub : subnormals) {
        ISO_CHECK(expect_err([&] { (void)validate_sample_rate(sub); }) == Error::SubnormalInput);
        ISO_CHECK(expect_err([&] { (void)validate_time_ratio(sub); }) == Error::SubnormalInput);
        ISO_CHECK(expect_err([&] { (void)validate_pitch_semitones(sub); }) == Error::SubnormalInput);
        ISO_CHECK(expect_err([&] { (void)validate_transient_threshold(sub); }) == Error::SubnormalInput);
        ISO_CHECK(expect_err([&] {
            (void)checked_output_frames((std::numeric_limits<std::size_t>::max)(), sub);
        }) == Error::SubnormalInput);
    }

    // Exact boundaries
    ISO_CHECK(expect_err([] { (void)validate_channels(0u); }) == Error::ZeroDimension);
    ISO_CHECK_EQ_UINT(validate_channels(MIN_CHANNELS), MIN_CHANNELS);
    ISO_CHECK_EQ_UINT(validate_channels(MAX_CHANNELS), MAX_CHANNELS);
    ISO_CHECK(expect_err([] { (void)validate_channels(MAX_CHANNELS + 1u); }) == Error::LimitExceeded);

    ISO_CHECK(expect_err([] { (void)validate_sample_rate(0.0); }) == Error::ZeroDivision);
    ISO_CHECK(expect_err([] { (void)validate_sample_rate(MIN_SAMPLE_RATE_HZ - 1.0); }) == Error::OutOfRange);
    ISO_CHECK_EQ_DBL(validate_sample_rate(MIN_SAMPLE_RATE_HZ), MIN_SAMPLE_RATE_HZ, 0.0);
    ISO_CHECK_EQ_DBL(validate_sample_rate(MAX_SAMPLE_RATE_HZ), MAX_SAMPLE_RATE_HZ, 0.0);
    ISO_CHECK(expect_err([] { (void)validate_sample_rate(MAX_SAMPLE_RATE_HZ + 1.0); }) == Error::OutOfRange);

    ISO_CHECK(expect_err([] { (void)validate_time_ratio(0.0); }) == Error::ZeroDivision);
    ISO_CHECK(expect_err([] { (void)validate_time_ratio(MIN_TIME_RATIO - 1.0e-6); }) == Error::OutOfRange);
    ISO_CHECK_EQ_DBL(validate_time_ratio(MIN_TIME_RATIO), MIN_TIME_RATIO, 0.0);
    ISO_CHECK_EQ_DBL(validate_time_ratio(MAX_TIME_RATIO), MAX_TIME_RATIO, 0.0);
    ISO_CHECK(expect_err([] { (void)validate_time_ratio(MAX_TIME_RATIO + 1.0e-6); }) == Error::OutOfRange);

    ISO_CHECK(expect_err([] { (void)validate_pitch_semitones(MIN_PITCH_SEMITONES - 1.0e-6); }) == Error::OutOfRange);
    ISO_CHECK_EQ_DBL(validate_pitch_semitones(MIN_PITCH_SEMITONES), MIN_PITCH_SEMITONES, 0.0);
    ISO_CHECK_EQ_DBL(validate_pitch_semitones(MAX_PITCH_SEMITONES), MAX_PITCH_SEMITONES, 0.0);
    ISO_CHECK(expect_err([] { (void)validate_pitch_semitones(MAX_PITCH_SEMITONES + 1.0e-6); }) == Error::OutOfRange);

    ISO_CHECK(expect_err([] { (void)validate_frame_size(0u); }) == Error::ZeroDimension);
    ISO_CHECK(expect_err([] { (void)validate_frame_size(MIN_FRAME_SIZE - 1u); }) == Error::OutOfRange);
    ISO_CHECK_EQ_UINT(validate_frame_size(MIN_FRAME_SIZE), MIN_FRAME_SIZE);
    ISO_CHECK(expect_err([] { (void)validate_frame_size(MIN_FRAME_SIZE + 1u); }) == Error::InvalidParameter);
    ISO_CHECK_EQ_UINT(validate_frame_size(MAX_FRAME_SIZE), MAX_FRAME_SIZE);
    ISO_CHECK(expect_err([] { (void)validate_frame_size(MAX_FRAME_SIZE + 1u); }) == Error::LimitExceeded);

    ISO_CHECK_EQ_UINT(validate_search_window(0u), 0u);
    ISO_CHECK_EQ_UINT(validate_search_window(MAX_SEARCH_WINDOW), MAX_SEARCH_WINDOW);
    ISO_CHECK(expect_err([] { (void)validate_search_window(MAX_SEARCH_WINDOW + 1u); }) == Error::LimitExceeded);

    ISO_CHECK_EQ_DBL(canonicalize_output_sample(MAX_SAMPLE_AMPLITUDE * 3.0), MAX_SAMPLE_AMPLITUDE, 0.0);
    ISO_CHECK_EQ_DBL(canonicalize_output_sample(-MAX_SAMPLE_AMPLITUDE * 3.0), -MAX_SAMPLE_AMPLITUDE, 0.0);
    ISO_CHECK(dbl_bits(canonicalize_input_sample(-0.0)) == dbl_bits(0.0));
    ISO_CHECK(dbl_bits(canonicalize_output_sample(-0.0)) == dbl_bits(0.0));
    ISO_CHECK(dbl_bits(canonicalize_output_sample(SUBNORMAL_THRESHOLD * 0.5)) == dbl_bits(0.0));

    // All 11 Warrant ops
    ISO_CHECK(warrant::validate_sample_rate(48000) == 48000);
    ISO_CHECK(expect_err([] { (void)warrant::validate_sample_rate(0); }) == Error::ZeroDivision);
    ISO_CHECK(expect_err([] { (void)warrant::validate_sample_rate(384001); }) == Error::OutOfRange);
    ISO_CHECK(expect_err([] { (void)warrant::validate_sample_rate(7999); }) == Error::OutOfRange);
    ISO_CHECK(warrant::validate_channels(2) == 2);
    ISO_CHECK(expect_err([] { (void)warrant::validate_channels(0); }) == Error::ZeroDimension);
    ISO_CHECK(expect_err([] { (void)warrant::validate_channels(17); }) == Error::LimitExceeded);
    ISO_CHECK(warrant::validate_time_ratio_milli(2000) == 2000);
    ISO_CHECK(expect_err([] { (void)warrant::validate_time_ratio_milli(0); }) == Error::ZeroDivision);
    ISO_CHECK(expect_err([] { (void)warrant::validate_time_ratio_milli(249); }) == Error::OutOfRange);
    ISO_CHECK(expect_err([] { (void)warrant::validate_time_ratio_milli(4001); }) == Error::OutOfRange);
    ISO_CHECK(warrant::validate_pitch_milli(12000) == 12000);
    ISO_CHECK(warrant::validate_pitch_milli(-24000) == -24000);
    ISO_CHECK(expect_err([] { (void)warrant::validate_pitch_milli(24001); }) == Error::OutOfRange);
    ISO_CHECK(warrant::validate_frame_size(1024) == 1024);
    ISO_CHECK(expect_err([] { (void)warrant::validate_frame_size(0); }) == Error::ZeroDimension);
    ISO_CHECK(expect_err([] { (void)warrant::validate_frame_size(8193); }) == Error::LimitExceeded);
    ISO_CHECK(warrant::validate_search_window(256) == 256);
    ISO_CHECK(expect_err([] { (void)warrant::validate_search_window(1025); }) == Error::LimitExceeded);
    ISO_CHECK(warrant::validate_input_frames(1048576) == 1048576);
    ISO_CHECK(expect_err([] { (void)warrant::validate_input_frames(1048577); }) == Error::LimitExceeded);
    ISO_CHECK(warrant::checked_output_frames(48000ULL, 2000ULL) == 96000ULL);
    ISO_CHECK(expect_err([] { (void)warrant::checked_output_frames(48000ULL, 0ULL); }) == Error::ZeroDivision);
    ISO_CHECK(expect_err([] { (void)warrant::checked_output_frames(1048576ULL, 4001ULL); }) == Error::OutOfRange);
    ISO_CHECK(warrant::charge_work_budget(1000ULL, 250ULL) == 750ULL);
    ISO_CHECK(expect_err([] { (void)warrant::charge_work_budget(100ULL, 101ULL); }) == Error::LimitExceeded);
    ISO_CHECK(warrant::clamp_sample_micro(2000000) == 1000000);
    ISO_CHECK(warrant::clamp_sample_micro(-2000000) == -1000000);
    ISO_CHECK(warrant::flush_subnormal_abs(5ULL, 10ULL) == 0ULL);
}

void test_fft_roundtrip_and_aliasing() {
    constexpr std::size_t N = 256u;
    std::vector<double> in_re(N, 0.0), in_im(N, 0.0), sp_re, sp_im, rec_re, rec_im;
    double energy_in = 0.0;
    for (std::size_t i = 0u; i < N; ++i) {
        in_re[i] = 0.7 * t_sin(TEST_TWO_PI * 7.0 * static_cast<double>(i) / static_cast<double>(N)) +
                   0.3 * t_cos(TEST_TWO_PI * 23.0 * static_cast<double>(i) / static_cast<double>(N));
        energy_in += in_re[i] * in_re[i];
    }
    WorkBudget budget = WorkBudget::default_budget();
    fft_forward(N, in_re, in_im, sp_re, sp_im, budget);
    double energy_sp = 0.0;
    for (std::size_t i = 0u; i < N; ++i) energy_sp += sp_re[i] * sp_re[i] + sp_im[i] * sp_im[i];
    ISO_CHECK_EQ_DBL(energy_sp, static_cast<double>(N) * energy_in, 1.0e-8);

    fft_inverse(N, sp_re, sp_im, rec_re, rec_im, budget);
    for (std::size_t i = 0u; i < N; ++i) {
        ISO_CHECK_EQ_DBL(rec_re[i], in_re[i], 1.0e-11);
        ISO_CHECK_EQ_DBL(rec_im[i], 0.0, 1.0e-11);
    }
    ISO_CHECK(expect_err([&] {
        fft_forward(N, in_re, in_im, sp_re, sp_re, budget);
    }) == Error::Aliasing);
}

void test_wsola_and_hostile_rollback() {
    const double sr = 48000.0;
    const std::size_t frames = 24000u;
    const auto input = sine_wave(440.0, sr, frames, 0.5);
    TimePitchConfig cfg;
    cfg.mode = TimePitchMode::Wsola;
    cfg.time_ratio = 2.0;
    const auto out = TimePitchProcessor::render_offline(cfg, input);
    ISO_CHECK_EQ_UINT(out.size(), 2u * frames);
    const std::vector<double> mid(out.begin() + 2048, out.end() - 2048);
    const double measured = measure_peak_frequency_hz(mid, sr, 4096u);
    ISO_CHECK(t_abs(measured - 440.0) <= 5.0);

    // Budget exhaustion
    TimePitchConfig hcfg;
    hcfg.mode = TimePitchMode::Wsola;
    hcfg.channels = 4u;
    hcfg.time_ratio = 4.0;
    hcfg.frame_size = 4096u;
    hcfg.search_window = MAX_SEARCH_WINDOW;
    const std::vector<double> heavy_in(16384u * 4u, 0.1);
    ISO_CHECK(expect_err([&] {
        (void)TimePitchProcessor::render_offline(hcfg, heavy_in);
    }) == Error::LimitExceeded);

    // Atomic rollback
    WsolaConfig wcfg;
    wcfg.channels = 2u;
    wcfg.time_ratio = 1.5;
    wcfg.frame_size = 512u;
    wcfg.search_window = 128u;
    WsolaTimeStretcher w1(wcfg), w2(wcfg);
    std::vector<double> warm(1200u * 2u, 0.0);
    for (std::size_t i = 0u; i < warm.size(); ++i) warm[i] = t_sin(0.01 * static_cast<double>(i));
    (void)w1.process(warm);
    (void)w2.process(warm);

    std::vector<double> poison(512u * 2u, 0.1);
    poison[900] = make_nan();
    ISO_CHECK(expect_err([&] { (void)w1.process({0.1, 0.2, 0.3}); }) == Error::ShapeMismatch);
    ISO_CHECK(expect_err([&] { (void)w1.process(poison); }) == Error::NonFiniteInput);
    ISO_CHECK(expect_err([&] { w1.set_time_ratio(10.0); }) == Error::OutOfRange);
    ISO_CHECK(w1.total_in_frames() == w2.total_in_frames());
    ISO_CHECK(w1.total_out_frames() == w2.total_out_frames());

    std::vector<double> tail(800u * 2u, 0.0);
    for (std::size_t i = 0u; i < tail.size(); ++i) tail[i] = t_cos(0.02 * static_cast<double>(i));
    ISO_CHECK(w1.process(tail) == w2.process(tail));
    ISO_CHECK(w1.flush() == w2.flush());
}

void test_phase_vocoder_and_formants() {
    const double sr = 48000.0;
    const std::size_t frames = 24000u;
    const auto tone = sine_wave(440.0, sr, frames, 0.5);
    TimePitchConfig cfg;
    cfg.mode = TimePitchMode::PhaseVocoder;
    cfg.pitch_semitones = 12.0;
    cfg.frame_size = 2048u;
    const auto out = TimePitchProcessor::render_offline(cfg, tone);
    ISO_CHECK_EQ_UINT(out.size(), frames);
    const std::vector<double> mid(out.begin() + 4096, out.end() - 4096);
    const double measured = measure_peak_frequency_hz(mid, sr, 4096u);
    ISO_CHECK(t_abs(measured - 880.0) <= 8.0);

    // Blackman silent prefix
    std::vector<double> sig(16384u, 0.0);
    for (std::size_t i = 1024u; i < sig.size(); ++i) {
        sig[i] = 0.8 * t_sin(TEST_TWO_PI * 440.0 * static_cast<double>(i) / sr);
    }
    PhaseVocoderConfig bcfg;
    bcfg.frame_size = 8192u;
    bcfg.window = WindowType::Blackman;
    const auto bout = PhaseVocoder::render_offline(bcfg, sig);
    ISO_CHECK_EQ_UINT(bout.size(), 16384u);
    for (std::size_t i = 0u; i < 512u; ++i) ISO_CHECK(t_abs(bout[i]) < 1.0e-4);

    // Formant preservation mode
    std::vector<double> vowel(24000u, 0.0);
    for (std::size_t i = 0u; i < vowel.size(); ++i) {
        double s = 0.0;
        for (int h = 1; h <= 8; ++h) {
            const double f = 200.0 * static_cast<double>(h);
            const double d = (f - 800.0) / 140.0;
            s += 0.25 * t_exp_neg(0.5 * d * d) * t_sin(TEST_TWO_PI * f * static_cast<double>(i) / sr);
        }
        vowel[i] = s;
    }
    PhaseVocoderConfig vno;
    vno.pitch_semitones = 12.0;
    vno.frame_size = 2048u;
    vno.preserve_formants = false;
    const auto out_no = PhaseVocoder::render_offline(vno, vowel);
    const double peak_no = measure_peak_frequency_hz(
        std::vector<double>(out_no.begin() + 3072, out_no.end() - 3072), sr, 4096u);

    PhaseVocoderConfig vyes = vno;
    vyes.preserve_formants = true;
    const auto out_yes = PhaseVocoder::render_offline(vyes, vowel);
    const double peak_yes = measure_peak_frequency_hz(
        std::vector<double>(out_yes.begin() + 3072, out_yes.end() - 3072), sr, 4096u);

    ISO_CHECK(t_abs(peak_no - 1600.0) <= 30.0);
    ISO_CHECK(t_abs(peak_yes - 800.0) <= 30.0);

    // Transient detection impulse energy preservation
    {
        std::vector<double> imp(8192u, 0.0);
        for (std::size_t i = 4096u; i < 4160u; ++i) {
            imp[i] = 0.9 * t_exp_neg(static_cast<double>(i - 4096u) / 16.0);
        }
        PhaseVocoderConfig tcfg;
        tcfg.time_ratio = 1.5;
        tcfg.frame_size = 512u;
        tcfg.phase_locking = true;
        tcfg.transient_reset = true;
        tcfg.transient_threshold = 2.0;
        const auto tout = PhaseVocoder::render_offline(tcfg, imp);
        ISO_CHECK_EQ_UINT(tout.size(), 12288u);
        double peak = 0.0;
        for (double x : tout) {
            if (t_abs(x) > peak) peak = t_abs(x);
        }
        ISO_CHECK(peak > 0.25);
    }

    // Mid-stream pitch != 0 -> pitch == 0 lookbehind safety
    {
        PhaseVocoderConfig pcfg;
        pcfg.pitch_semitones = 0.001;
        pcfg.frame_size = 512u;
        PhaseVocoder pv(pcfg);
        std::vector<double> ramp1(2000u), ramp2(2000u);
        for (std::size_t i = 0u; i < 2000u; ++i) {
            ramp1[i] = static_cast<double>(i) * 1.0e-4;
            ramp2[i] = static_cast<double>(i + 2000u) * 1.0e-4;
        }
        const auto p1 = pv.process(ramp1);
        pv.set_pitch_semitones(0.0);
        const auto p2 = pv.process(ramp2);
        const auto p3 = pv.flush();
        ISO_CHECK(!p1.empty() && !p2.empty());
        ISO_CHECK(p2.front() > p1.back());
        ISO_CHECK_EQ_UINT(p1.size() + p2.size() + p3.size(), 4000u);
    }

    // 16-channel WSOLA streaming
    {
        const std::size_t ch = MAX_CHANNELS;
        const std::size_t n_frames = 2048u;
        std::vector<double> multi(n_frames * ch, 0.0);
        for (std::size_t f = 0u; f < n_frames; ++f) {
            for (std::size_t c = 0u; c < ch; ++c) {
                multi[f * ch + c] = 0.25 * t_sin(
                    TEST_TWO_PI * (220.0 + 20.0 * static_cast<double>(c)) * static_cast<double>(f) / sr);
            }
        }
        WsolaConfig wcfg{sr, ch, 1.5, 512u, 128u};
        WsolaTimeStretcher w(wcfg);
        std::vector<double> streamed;
        for (std::size_t idx = 0u; idx < n_frames; idx += 500u) {
            const std::size_t chunk = (std::min)(static_cast<std::size_t>(500u), n_frames - idx);
            std::vector<double> slice(multi.begin() + static_cast<std::ptrdiff_t>(idx * ch),
                                      multi.begin() + static_cast<std::ptrdiff_t>((idx + chunk) * ch));
            const auto part = w.process(slice);
            streamed.insert(streamed.end(), part.begin(), part.end());
        }
        const auto tail = w.flush();
        streamed.insert(streamed.end(), tail.begin(), tail.end());
        ISO_CHECK_EQ_UINT(streamed.size(), 3072u * ch);
        for (double s : streamed) ISO_CHECK(is_hygienic(s));
    }
}

void test_wav_varispeed_and_warp() {
    const double sr = 48000.0;
    const auto sine4800 = sine_wave(440.0, sr, 4800u, 0.4);
    TimePitchConfig wcfg;
    wcfg.time_ratio = 1.25;
    wcfg.frame_size = 512u;
    wcfg.search_window = 128u;
    const auto wav = TimePitchProcessor::render_offline_wav(wcfg, sine4800);
    ISO_CHECK_EQ_UINT(wav.size(), 44u + 6000u * 2u);
    ISO_CHECK_MEM_EQ(wav.data(), "RIFF", 4u);
    ISO_CHECK_MEM_EQ(wav.data() + 8, "WAVE", 4u);
    ISO_CHECK(expect_err([&] {
        (void)TimePitchProcessor::render_offline_wav(wcfg, {});
    }) == Error::PcmExportError);

    // Varispeed
    const std::size_t frames = 24000u;
    const auto sine = sine_wave(440.0, sr, frames, 0.5);
    VarispeedConfig vfast;
    vfast.speed_ratio = 2.0;
    const auto out_fast = VarispeedResampler::render_offline(vfast, sine);
    ISO_CHECK_EQ_UINT(out_fast.size(), frames / 2u);
    ISO_CHECK(t_abs(measure_peak_frequency_hz(
        std::vector<double>(out_fast.begin() + 1024, out_fast.end() - 1024), sr, 4096u) - 880.0) <= 6.0);

    VarispeedConfig vslow;
    vslow.speed_ratio = 0.5;
    const auto out_slow = VarispeedResampler::render_offline(vslow, sine);
    ISO_CHECK_EQ_UINT(out_slow.size(), frames * 2u);
    ISO_CHECK(t_abs(measure_peak_frequency_hz(
        std::vector<double>(out_slow.begin() + 2048, out_slow.end() - 4096), sr, 4096u) - 220.0) <= 6.0);

    // Beat-sync & Tempo ramp
    std::vector<WarpAnchor> anchors = {
        {0.0, 0.0},
        {8000.0, 4000.0},
        {16000.0, 20000.0},
        {24000.0, 28000.0}
    };
    TimePitchConfig bcfg;
    bcfg.mode = TimePitchMode::Wsola;
    bcfg.frame_size = 512u;
    bcfg.search_window = 128u;
    const auto b_wsola = render_beat_sync(bcfg, sine, anchors);
    ISO_CHECK_EQ_UINT(b_wsola.size(), 28000u);
    ISO_CHECK(t_abs(measure_peak_frequency_hz(
        std::vector<double>(b_wsola.begin() + 4096, b_wsola.end() - 4096), sr, 4096u) - 440.0) <= 8.0);

    bcfg.mode = TimePitchMode::PhaseVocoder;
    bcfg.frame_size = 1024u;
    const auto b_pv = render_beat_sync(bcfg, sine, anchors);
    ISO_CHECK_EQ_UINT(b_pv.size(), 28000u);
    ISO_CHECK(t_abs(measure_peak_frequency_hz(
        std::vector<double>(b_pv.begin() + 4096, b_pv.end() - 4096), sr, 4096u) - 440.0) <= 8.0);

    TempoRampConfig rcfg;
    rcfg.mode = TimePitchMode::Wsola;
    rcfg.start_time_ratio = 0.5;
    rcfg.end_time_ratio = 1.5;
    rcfg.frame_size = 512u;
    rcfg.search_window = 128u;
    const auto r_out = render_tempo_ramp(rcfg, sine);
    ISO_CHECK_EQ_UINT(r_out.size(), 24000u);

    const auto bpm_anchors = build_bpm_ramp_anchors(frames, 120.0, 120.0, 60.0);
    ISO_CHECK_EQ_UINT(bpm_anchors.size(), 65u);
    anchors[2].output_frame = 2000.0;
    ISO_CHECK(expect_err([&] {
        (void)render_beat_sync(bcfg, sine, anchors);
    }) == Error::InvalidParameter);
}

void test_pbt_warrant_and_streaming() {
    SplitMix64 rng(0xA0D2000100020003ULL);
    const std::size_t frame_sizes[4] = {128u, 256u, 512u, 1024u};

    for (int iter = 0; iter < 2000; ++iter) {
        std::uint64_t frames = 0u;
        switch (rng.bounded(6u)) {
            case 0u: frames = 0u; break;
            case 1u: frames = MAX_INPUT_FRAMES; break;
            case 2u: frames = static_cast<std::uint64_t>(MAX_INPUT_FRAMES) + 1u; break;
            case 3u: frames = (std::numeric_limits<std::uint64_t>::max)(); break;
            default: frames = rng.bounded(static_cast<std::uint64_t>(MAX_INPUT_FRAMES) + 500u); break;
        }
        std::uint64_t ratio_milli = 0u;
        switch (rng.bounded(6u)) {
            case 0u: ratio_milli = 0u; break;
            case 1u: ratio_milli = 249u; break;
            case 2u: ratio_milli = 250u; break;
            case 3u: ratio_milli = 4000u; break;
            case 4u: ratio_milli = 4001u; break;
            default: ratio_milli = 250u + rng.bounded(3751u); break;
        }
        if (ratio_milli == 0u) {
            ISO_CHECK(expect_err([&] { (void)warrant::checked_output_frames(frames, ratio_milli); }) == Error::ZeroDivision);
        } else if (ratio_milli < 250u || ratio_milli > 4000u) {
            ISO_CHECK(expect_err([&] { (void)warrant::checked_output_frames(frames, ratio_milli); }) == Error::OutOfRange);
        } else if (frames > static_cast<std::uint64_t>(MAX_INPUT_FRAMES)) {
            ISO_CHECK(expect_err([&] { (void)warrant::checked_output_frames(frames, ratio_milli); }) == Error::LimitExceeded);
        } else {
            ISO_CHECK(warrant::checked_output_frames(frames, ratio_milli) == (frames * ratio_milli + 999ULL) / 1000ULL);
        }

        const double amp = -2.0e6 + rng.unit() * 4.0e6;
        ISO_CHECK(is_hygienic(canonicalize_output_sample(amp)));
    }

    // Streaming vs offline WSOLA PBT
    for (int iter = 0; iter < 15; ++iter) {
        const double sr = 24000.0 + rng.unit() * 24000.0;
        const std::size_t ch = 1u + static_cast<std::size_t>(rng.bounded(4u));
        const double time_ratio = 0.25 + rng.unit() * 3.75;
        const std::size_t fs = frame_sizes[rng.bounded(4u)];
        const std::size_t sw = static_cast<std::size_t>(rng.bounded(257u));
        const std::size_t in_frames = 512u + static_cast<std::size_t>(rng.bounded(1500u));
        const double freq = 220.0 + rng.unit() * 440.0;

        std::vector<double> input(in_frames * ch, 0.0);
        for (std::size_t f = 0u; f < in_frames; ++f) {
            for (std::size_t c = 0u; c < ch; ++c) {
                input[f * ch + c] = 0.5 * t_sin(TEST_TWO_PI * freq * static_cast<double>(f) / sr +
                                                static_cast<double>(c) * 0.2);
            }
        }
        WsolaConfig wcfg{sr, ch, time_ratio, fs, sw};
        const auto offline = WsolaTimeStretcher::render_offline(wcfg, input);
        WsolaTimeStretcher streamer(wcfg);
        std::vector<double> streamed;
        std::size_t idx = 0u;
        while (idx < in_frames) {
            const std::size_t chunk = (std::min)(1u + static_cast<std::size_t>(rng.bounded(400u)), in_frames - idx);
            std::vector<double> slice(input.begin() + static_cast<std::ptrdiff_t>(idx * ch),
                                      input.begin() + static_cast<std::ptrdiff_t>((idx + chunk) * ch));
            const auto part = streamer.process(slice);
            streamed.insert(streamed.end(), part.begin(), part.end());
            idx += chunk;
        }
        const auto tail = streamer.flush();
        streamed.insert(streamed.end(), tail.begin(), tail.end());
        ISO_CHECK_EQ_UINT(streamed.size(), offline.size());
        for (std::size_t i = 0u; i < offline.size(); ++i) {
            ISO_CHECK(is_hygienic(offline[i]));
            ISO_CHECK(t_abs(offline[i] - streamed[i]) <= 1.0e-11);
        }
    }

    // PhaseVocoder pitch accuracy across [-12, -5, 0, 7, 12]
    const double semis[5] = {-12.0, -5.0, 0.0, 7.0, 12.0};
    const double sr = 48000.0;
    const std::size_t in_frames = 24000u;
    const auto tone = sine_wave(440.0, sr, in_frames, 0.5);
    for (double s : semis) {
        PhaseVocoderConfig vc;
        vc.pitch_semitones = s;
        vc.frame_size = 2048u;
        const auto out = PhaseVocoder::render_offline(vc, tone);
        ISO_CHECK_EQ_UINT(out.size(), in_frames);
        const double expected = 440.0 * t_pow2(s / 12.0);
        const double measured = measure_peak_frequency_hz(
            std::vector<double>(out.begin() + 3072, out.end() - 3072), sr, 4096u);
        ISO_CHECK(t_abs(measured - expected) <= 10.0);
    }
}

template <typename Proc, typename Cfg>
void check_move_safety(const Cfg& cfg, const std::vector<double>& warm, const std::vector<double>& tail) {
    static_assert(std::is_nothrow_move_constructible<Proc>::value, "nothrow move ctor");
    static_assert(std::is_nothrow_move_assignable<Proc>::value, "nothrow move assign");

    // moved-from: queries, flush, process behave like a freshly constructed object
    Proc src(cfg);
    (void)src.process(warm);
    Proc dst(std::move(src));
    ISO_CHECK_EQ_UINT(src.total_in_frames(), 0u);
    ISO_CHECK_EQ_UINT(src.total_out_frames(), 0u);
    ISO_CHECK(src.flush().empty());
    ISO_CHECK(dst.total_in_frames() > 0u);
    Proc fresh(cfg);
    ISO_CHECK(src.process(tail) == fresh.process(tail));
    ISO_CHECK(src.flush() == fresh.flush());

    // moved-from reset() restores invariants without a prior flush
    Proc m(cfg);
    (void)m.process(warm);
    Proc n(std::move(m));
    m.reset();
    Proc fresh2(cfg);
    ISO_CHECK(m.process(tail) == fresh2.process(tail));
    ISO_CHECK(n.total_in_frames() > 0u);

    // self-move-assignment is a no-op; move-assignment leaves the source reusable
    Proc a(cfg), b(cfg);
    (void)a.process(warm);
    (void)b.process(warm);
    Proc& alias = a;
    a = std::move(alias);
    ISO_CHECK(a.process(tail) == b.process(tail));
    Proc c(cfg);
    c = std::move(a);
    ISO_CHECK(a.flush().empty());
    ISO_CHECK(c.flush() == b.flush());
}

void test_move_semantics_and_zeroization() {
    std::vector<double> warm(1200u * 2u, 0.0), tail(800u * 2u, 0.0);
    for (std::size_t i = 0u; i < warm.size(); ++i) warm[i] = t_sin(0.01 * static_cast<double>(i));
    for (std::size_t i = 0u; i < tail.size(); ++i) tail[i] = t_cos(0.02 * static_cast<double>(i));

    WsolaConfig wc;
    wc.channels = 2u;
    wc.time_ratio = 1.5;
    wc.frame_size = 512u;
    wc.search_window = 128u;
    check_move_safety<WsolaTimeStretcher>(wc, warm, tail);

    PhaseVocoderConfig pc;
    pc.channels = 2u;
    pc.time_ratio = 1.25;
    pc.pitch_semitones = 3.0;
    pc.frame_size = 512u;
    check_move_safety<PhaseVocoder>(pc, warm, tail);

    VarispeedConfig vc;
    vc.channels = 2u;
    vc.speed_ratio = 1.5;
    check_move_safety<VarispeedResampler>(vc, warm, tail);

    TimePitchConfig tc;
    tc.channels = 2u;
    tc.frame_size = 512u;
    tc.search_window = 128u;
    tc.time_ratio = 1.5;
    tc.mode = TimePitchMode::Wsola;
    check_move_safety<TimePitchProcessor>(tc, warm, tail);
    tc.mode = TimePitchMode::PhaseVocoder;
    check_move_safety<TimePitchProcessor>(tc, warm, tail);

    // set_*() on moved-from objects never dereferences an empty channel vector
    {
        WsolaTimeStretcher w(wc);
        WsolaTimeStretcher w2(std::move(w));
        w.set_time_ratio(2.0);
        ISO_CHECK_EQ_DBL(w.config().time_ratio, 2.0, 0.0);
        ISO_CHECK(w2.total_in_frames() == 0u);
    }
    {
        PhaseVocoder p(pc);
        PhaseVocoder p2(std::move(p));
        p.set_time_ratio(2.0);
        p.set_pitch_semitones(-5.0);
        p.set_preserve_formants(true, 8u);
        ISO_CHECK_EQ_DBL(p.config().pitch_semitones, -5.0, 0.0);
        ISO_CHECK(p2.total_in_frames() == 0u);
    }
    {
        VarispeedResampler v(vc);
        VarispeedResampler v2(std::move(v));
        v.set_speed_ratio(2.0);
        ISO_CHECK_EQ_DBL(v.config().speed_ratio, 2.0, 0.0);
        ISO_CHECK(v2.total_in_frames() == 0u);
    }
    // moved-from FftPlan is inert
    {
        detail::FftPlan plan(64u);
        detail::FftPlan moved(std::move(plan));
        ISO_CHECK_EQ_UINT(plan.size(), 0u);
        ISO_CHECK_EQ_UINT(moved.size(), 64u);
        std::vector<double> re(64u, 1.0), im(64u, 0.0);
        WorkBudget budget = WorkBudget::default_budget();
        plan.exec_inplace(re, im, true, budget);
        ISO_CHECK_EQ_DBL(re[0], 1.0, 0.0);
    }
    // volatile zeroization helpers
    {
        std::vector<double> v(16u, 3.0);
        detail::secure_zero_vec(v);
        for (double x : v) ISO_CHECK_EQ_DBL(x, 0.0, 0.0);
        std::deque<double> d(16u, 3.0);
        detail::secure_zero_deque(d);
        for (double x : d) ISO_CHECK_EQ_DBL(x, 0.0, 0.0);
    }
}

void test_fft_aliasing_matrix() {
    constexpr std::size_t N = 64u;
    std::vector<double> in_re(N, 0.5), in_im(N, 0.25), o_re, o_im;
    WorkBudget budget = WorkBudget::default_budget();
    // every input/output overlap is rejected, forward AND inverse
    ISO_CHECK(expect_err([&] { fft_forward(N, in_re, in_im, in_re, o_im, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_forward(N, in_re, in_im, o_re, in_re, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_forward(N, in_re, in_im, in_im, o_im, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_forward(N, in_re, in_im, o_re, in_im, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_forward(N, in_re, in_im, o_re, o_re, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_inverse(N, in_re, in_im, in_re, o_im, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_inverse(N, in_re, in_im, o_re, in_re, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_inverse(N, in_re, in_im, in_im, o_im, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_inverse(N, in_re, in_im, o_re, in_im, budget); }) == Error::Aliasing);
    ISO_CHECK(expect_err([&] { fft_inverse(N, in_re, in_im, o_re, o_re, budget); }) == Error::Aliasing);
    ISO_CHECK(o_re.empty() && o_im.empty());
    ISO_CHECK(in_re.size() == N && in_re[0] == 0.5 && in_im[0] == 0.25);
    // aliasing is rejected before any size validation / allocation
    ISO_CHECK(expect_err([&] { fft_forward(3u, in_re, in_im, in_re, o_im, budget); }) == Error::Aliasing);
    // shape / size errors are raised before any plan allocation
    ISO_CHECK(expect_err([&] {
        fft_forward((std::numeric_limits<std::size_t>::max)(), in_re, in_im, o_re, o_im, budget);
    }) == Error::LimitExceeded);
    ISO_CHECK(expect_err([&] { fft_forward(0u, in_re, in_im, o_re, o_im, budget); }) == Error::ZeroDimension);
    ISO_CHECK(expect_err([&] { fft_forward(128u, in_re, in_im, o_re, o_im, budget); }) == Error::ShapeMismatch);
    // an unaffordable FFT fails upfront (before allocating) and leaves the outputs untouched
    WorkBudget tiny(100u);
    ISO_CHECK(expect_err([&] { fft_forward(N, in_re, in_im, o_re, o_im, tiny); }) == Error::LimitExceeded);
    ISO_CHECK(tiny.remaining() == 0u);
    ISO_CHECK(o_re.empty() && o_im.empty());
}

void test_work_budget_hardening() {
    // exhaustion latches the budget at zero: a later small charge can no longer succeed
    WorkBudget b(10u);
    ISO_CHECK(expect_err([&] { b.charge(25u); }) == Error::LimitExceeded);
    ISO_CHECK_EQ_UINT(b.remaining(), 0u);
    ISO_CHECK(expect_err([&] { b.charge(5u); }) == Error::LimitExceeded);
    ISO_CHECK(expect_err([&] { b.charge(1u); }) == Error::LimitExceeded);
    b.charge(0u);
    // init limits above MAX_WORK_BUDGET are capped
    WorkBudget huge((std::numeric_limits<std::uint64_t>::max)());
    ISO_CHECK(huge.remaining() == MAX_WORK_BUDGET);
    // the pure warrant op is unchanged (does not latch)
    ISO_CHECK(expect_err([] { (void)warrant::charge_work_budget(10u, 25u); }) == Error::LimitExceeded);
    ISO_CHECK(warrant::charge_work_budget(10u, 5u) == 5u);

    // deinterleave pre-checks its linear scan before allocating planar buffers
    std::vector<double> samples(4096u, 0.25);
    WorkBudget small(10u);
    ISO_CHECK(expect_err([&] {
        (void)detail::deinterleave_and_validate(samples.data(), samples.size(), 2u, small);
    }) == Error::LimitExceeded);
    ISO_CHECK_EQ_UINT(small.remaining(), 0u);

    // render_beat_sync PhaseVocoder upfront cap is MAX_OUTPUT_FRAMES (not 4x) and fires before allocation
    TimePitchConfig cfg;
    cfg.mode = TimePitchMode::PhaseVocoder;
    cfg.pitch_semitones = 24.0;
    cfg.frame_size = 1024u;
    const std::size_t frames = 300000u;
    const std::vector<double> long_in(frames, 0.1);
    const std::vector<WarpAnchor> anchors = {
        WarpAnchor{0.0, 0.0},
        WarpAnchor{static_cast<double>(frames), 1100000.0}
    };
    ISO_CHECK(expect_err([&] { (void)render_beat_sync(cfg, long_in, anchors); }) == Error::LimitExceeded);
}

void test_numeric_regressions() {
    // d_exp no longer routes through 1.0 + expm1: no dead zone below -36.74, no cancellation
    const double e38 = detail::d_exp(-38.0);
    ISO_CHECK(e38 > 0.0);
    ISO_CHECK(t_abs(e38 / 3.1391327920480296e-17 - 1.0) < 1.0e-12);
    const double e50 = detail::d_exp(-50.0);
    ISO_CHECK(t_abs(e50 / 1.9287498479639178e-22 - 1.0) < 1.0e-12);
    const double e27 = detail::d_exp(-27.631021115928547);
    ISO_CHECK(t_abs(e27 / 1.0e-12 - 1.0) < 1.0e-12);
    ISO_CHECK(t_abs(detail::d_exp(1.0) / 2.718281828459045 - 1.0) < 1.0e-14);
    ISO_CHECK(t_abs(detail::d_exp(-1.0e-10) - (1.0 - 1.0e-10)) < 1.0e-18);
    ISO_CHECK_EQ_DBL(detail::d_exp(0.0), 1.0, 0.0);

    // boundary tempo ramps whose per-segment ratio rounds just outside [0.25, 4.0] are accepted
    const std::size_t counts[6] = {3u, 7u, 64u, 100u, 255u, 299u};
    for (std::size_t frames : counts) {
        for (int hi = 0; hi < 2; ++hi) {
            const double r_edge = hi != 0 ? (4.0 - 1.0e-15) : (0.25 + 1.0e-17);
            TempoRampConfig rc;
            rc.mode = TimePitchMode::Wsola;
            rc.start_time_ratio = r_edge;
            rc.end_time_ratio = hi != 0 ? 4.0 : 0.25;
            rc.frame_size = 64u;
            rc.search_window = 8u;
            const std::vector<double> in(frames, 0.125);
            ISO_CHECK(expect_err([&] { (void)render_tempo_ramp(rc, in); }) == static_cast<Error>(-1));
        }
        const auto anchors = build_bpm_ramp_anchors(frames, 120.0, 30.0 + 1.0e-14, 30.0);
        ISO_CHECK(expect_err([&] {
            (void)detail::validate_warp_anchors(anchors, frames);
        }) == static_cast<Error>(-1));
        const auto anchors_lo = build_bpm_ramp_anchors(frames, 30.0, 120.0 - 1.0e-13, 120.0);
        ISO_CHECK(expect_err([&] {
            (void)detail::validate_warp_anchors(anchors_lo, frames);
        }) == static_cast<Error>(-1));
    }
    // boundary anchors at MAX_INPUT_FRAMES stay <= MAX_OUTPUT_FRAMES
    {
        const auto max_anchors = build_bpm_ramp_anchors(MAX_INPUT_FRAMES, 120.0, 30.0, 30.0);
        ISO_CHECK(max_anchors.back().output_frame <= static_cast<double>(MAX_OUTPUT_FRAMES));
        ISO_CHECK(expect_err([&] {
            (void)detail::validate_warp_anchors(max_anchors, MAX_INPUT_FRAMES);
        }) == static_cast<Error>(-1));
    }
    // hostile caller-supplied anchors stay fail-closed
    const std::vector<WarpAnchor> bad = { WarpAnchor{0.0, 0.0}, WarpAnchor{100.0, 500.0} };
    ISO_CHECK(expect_err([&] { (void)detail::validate_warp_anchors(bad, 100u); }) == Error::OutOfRange);
}

} // namespace

int main() {
    test_move_semantics_and_zeroization();
    test_fft_aliasing_matrix();
    test_work_budget_hardening();
    test_numeric_regressions();
    test_warrant_and_hostile_scalars();
    test_fft_roundtrip_and_aliasing();
    test_wsola_and_hostile_rollback();
    test_phase_vocoder_and_formants();
    test_wav_varispeed_and_warp();
    test_pbt_warrant_and_streaming();
    return ISO_TEST_RESULT();
}

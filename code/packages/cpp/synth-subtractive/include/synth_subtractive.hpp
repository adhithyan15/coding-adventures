// synth_subtractive.hpp — SYN01 Polyphonic Subtractive Synthesizer
//                         (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Faithful pure ISO C++17 port of the Rust `synth-subtractive` (`SYN01`) crate
// in namespace `ca::synth_subtractive`:
// - PolyBLEP / PolyBLAMP Unison Oscillators (`PolyBlepOscillator`, `OscWaveform`)
//   with PWM (`0.05..=0.95`), `SplitMix64` Noise, and up to `MAX_UNISON` (8).
// - Resonant ZDF SVF (`ZdfSvfFilter`) and 24 dB/oct 4-Pole ZDF Nonlinear Ladder
//   Filter (`LadderFilter`) with overflow-safe `tanh` saturation, Lyapunov
//   passive decay, and FTZ (`1.0e-30`) hygiene.
// - Per-voice ADSR Envelope (`AdsrEnvelope`) and deterministic LFO (`Lfo`).
// - Polyphonic Voice Allocator (`VoiceAllocator`, `StealPolicy`) up to
//   `MAX_VOICES` (64) with MPE per-channel expression.
// - Polyphonic Subtractive Synthesizer (`SubtractiveSynth`) with transactional
//   stereo `render_block`.
//
// Zero-CVE Family-1..4 Guarantees:
// - CWE-20: Finite validation, explicit enum domain validation, bounds checked
//   before FTZ (`1.0e-30`), `-0.0` / `-0.0f` canonicalized to `+0.0`.
// - CWE-119/125/476/787: Null pointers, slice lengths, capacities, and
//   `uintptr_t` byte-range overlaps validated BEFORE scanning elements.
// - CWE-190/369/681: Checked `size_t` arithmetic, zero-divisor guards, safe
//   `narrow_f32` (`<= FLT_MAX`, subnormals flushed).
// - CWE-400/674/835: Bounded allocations, strictly iterative execution, heap-
//   allocated voice banks keeping stack frames well under 16 KiB.
// - CWE-401/415/416: Volatile zeroing in `noexcept` destructors paired with
//   `= default` Rule-of-5 copy/move special members.
#ifndef CA_SYNTH_SUBTRACTIVE_HPP
#define CA_SYNTH_SUBTRACTIVE_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <exception>
#include <limits>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace synth_subtractive {

inline constexpr double MIN_SAMPLE_RATE_HZ = 1.0;
inline constexpr double MAX_SAMPLE_RATE_HZ = 384000.0;
inline constexpr std::size_t MAX_BLOCK_FRAMES = 65536u;
inline constexpr std::size_t MAX_UNISON = 8u;
inline constexpr std::size_t MAX_VOICES = 64u;
inline constexpr double MIN_OSC_FREQ_HZ = 0.01;
inline constexpr double OSC_NYQUIST_RATIO = 0.495;
inline constexpr double MIN_DUTY_CYCLE = 0.05;
inline constexpr double MAX_DUTY_CYCLE = 0.95;
inline constexpr double MAX_DETUNE_CENTS = 1200.0;
inline constexpr double MIN_CUTOFF_HZ = 20.0;
inline constexpr double FILTER_NYQUIST_RATIO = 0.45;
inline constexpr double MAX_SVF_RESONANCE = 0.995;
inline constexpr double MAX_LADDER_RESONANCE = 0.99;
inline constexpr double MIN_FILTER_DRIVE = 0.1;
inline constexpr double MAX_FILTER_DRIVE = 10.0;
inline constexpr double MAX_ADSR_SECONDS = 60.0;
inline constexpr double MAX_LFO_RATE_HZ = 100.0;
inline constexpr double MAX_PITCH_BEND_SEMITONES = 96.0;
inline constexpr double MAX_OSC_DETUNE_SEMITONES = 24.0;
inline constexpr double MAX_ENV_DEPTH_OCTAVES = 8.0;
inline constexpr double MAX_MASTER_GAIN = 2.0;
inline constexpr std::uint8_t MAX_MIDI_CHANNEL = 15u;
inline constexpr std::uint8_t MAX_MIDI_NOTE = 127u;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;

enum class Error {
    NonFiniteInput,
    OutOfRange,
    ZeroDivision,
    ZeroDimension,
    LimitExceeded,
    CheckedOverflow,
    ShapeMismatch,
    NonFiniteOutput,
    NullPointer,
    Aliasing
};

class SynthError : public std::exception {
public:
    explicit SynthError(Error code, std::string msg = "synth_subtractive error")
        : code_(code), msg_(std::move(msg)) {}

    Error code() const noexcept { return code_; }
    const char* what() const noexcept override { return msg_.c_str(); }

private:
    Error code_;
    std::string msg_;
};

namespace detail {

inline constexpr double PI = 3.14159265358979323846264338327950288;
inline constexpr double TWO_PI = 6.28318530717958647692528676655900577;
inline constexpr double FRAC_1_SQRT2 = 0.70710678118654752440084436210484904;
inline constexpr double LN_1000 = 6.90775527898213705205397436405309262;
inline constexpr double ENV_IDLE_EPSILON = 1.0e-6;

[[noreturn]] inline void fail(Error code, const char* field, const char* detail_msg) {
    std::string msg(field ? field : "");
    if (!msg.empty()) msg += ": ";
    msg += (detail_msg ? detail_msg : "error");
    throw SynthError(code, std::move(msg));
}

inline void secure_zero_bytes(void* ptr, std::size_t bytes) noexcept {
    if (ptr == nullptr || bytes == 0u) return;
    volatile unsigned char* p = static_cast<volatile unsigned char*>(ptr);
    for (std::size_t i = 0u; i < bytes; ++i) {
        p[i] = 0u;
    }
}

template <typename T>
inline void secure_zero_scalar(T& val) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "secure_zero_scalar requires trivially copyable type");
    secure_zero_bytes(static_cast<void*>(&val), sizeof(T));
}

template <typename T>
inline void secure_zero_vec(std::vector<T>& v) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "secure_zero_vec requires trivially copyable element");
    if (!v.empty()) {
        secure_zero_bytes(static_cast<void*>(v.data()), v.size() * sizeof(T));
    }
}

template <typename T, std::size_t N>
inline void secure_zero_array(std::array<T, N>& arr) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "secure_zero_array requires trivially copyable element");
    secure_zero_bytes(static_cast<void*>(arr.data()), N * sizeof(T));
}

inline bool d_isfinite(double x) noexcept {
    return std::isfinite(x);
}

inline bool f_isfinite(float x) noexcept {
    return std::isfinite(x);
}

inline double d_abs(double x) noexcept {
    return x < 0.0 ? -x : x;
}

inline float f_abs(float x) noexcept {
    return x < 0.0f ? -x : x;
}

inline double canon_zero(double x) noexcept {
    return x == 0.0 ? 0.0 : x;
}

inline double clamp_d(double x, double lo, double hi) noexcept {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

inline bool checked_mul(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > (std::numeric_limits<std::size_t>::max)() / a) {
        return false;
    }
    out = a * b;
    return true;
}

inline bool buffers_overlap(const double* a, const double* b, std::size_t frames) noexcept {
    if (frames == 0u || a == nullptr || b == nullptr) return false;
    std::size_t bytes = 0u;
    if (!checked_mul(frames, sizeof(double), bytes)) return true;
    const std::uintptr_t a0 = reinterpret_cast<std::uintptr_t>(a);
    const std::uintptr_t b0 = reinterpret_cast<std::uintptr_t>(b);
    if (a0 == b0) return true;
    const std::uintptr_t max_u = (std::numeric_limits<std::uintptr_t>::max)();
    if (bytes > max_u - a0 || bytes > max_u - b0) return true;
    const std::uintptr_t a1 = a0 + bytes;
    const std::uintptr_t b1 = b0 + bytes;
    return (a0 < b1) && (b0 < a1);
}

inline double flush_coeff(double c) noexcept {
    if (!d_isfinite(c) || d_abs(c) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return c;
}

inline double finalize_energy_sq(double sum) noexcept {
    if (std::isnan(sum)) return 0.0;
    if (!d_isfinite(sum)) return (std::numeric_limits<double>::max)();
    if (sum < SUBNORMAL_THRESHOLD) return 0.0;
    return sum;
}

inline double safe_tanh(double x) noexcept {
    if (!d_isfinite(x)) return 0.0;
    if (d_abs(x) >= 40.0) return x >= 0.0 ? 1.0 : -1.0;
    const double t = std::tanh(x);
    return d_abs(t) < SUBNORMAL_THRESHOLD ? 0.0 : t;
}

} // namespace detail

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite DSP output");
    }
    return (detail::d_abs(x) < SUBNORMAL_THRESHOLD) ? 0.0 : x;
}

inline double validate_finite(const char* field, double value) {
    if (detail::d_isfinite(value)) return value;
    detail::fail(Error::NonFiniteInput, field, "non-finite input");
}

inline double validate_range(const char* field, double value, double min_val, double max_val) {
    validate_finite(field, value);
    if (value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return value;
}

inline double validate_positive_nonzero(const char* field, double value,
                                        double min_val, double max_val) {
    validate_finite(field, value);
    if (value == 0.0) {
        detail::fail(Error::ZeroDivision, field, "divisor must be non-zero");
    }
    if (value < SUBNORMAL_THRESHOLD || value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return value;
}

inline double validate_sample_rate(double sample_rate_hz) {
    validate_finite("sample_rate_hz", sample_rate_hz);
    if (sample_rate_hz == 0.0) {
        detail::fail(Error::ZeroDivision, "sample_rate_hz", "sample_rate_hz must be non-zero");
    }
    if (sample_rate_hz < MIN_SAMPLE_RATE_HZ || sample_rate_hz > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::OutOfRange, "sample_rate_hz", "sample_rate_hz out of range");
    }
    return sample_rate_hz;
}

inline std::size_t validate_block_frames(std::size_t frames) {
    if (frames > MAX_BLOCK_FRAMES) {
        detail::fail(Error::LimitExceeded, "MAX_BLOCK_FRAMES", "MAX_BLOCK_FRAMES exceeded");
    }
    return frames;
}

inline std::size_t validate_unison(std::size_t unison) {
    if (unison == 0u) {
        detail::fail(Error::ZeroDimension, "unison", "unison must be >= 1");
    }
    if (unison > MAX_UNISON) {
        detail::fail(Error::LimitExceeded, "MAX_UNISON", "MAX_UNISON exceeded");
    }
    return unison;
}

inline std::size_t validate_voices(std::size_t voices) {
    if (voices == 0u) {
        detail::fail(Error::ZeroDimension, "max_voices", "max_voices must be >= 1");
    }
    if (voices > MAX_VOICES) {
        detail::fail(Error::LimitExceeded, "MAX_VOICES", "MAX_VOICES exceeded");
    }
    return voices;
}

inline double validate_osc_frequency(double freq_hz, double sample_rate_hz) {
    validate_sample_rate(sample_rate_hz);
    validate_finite("freq_hz", freq_hz);
    if (freq_hz == 0.0) {
        detail::fail(Error::ZeroDivision, "freq_hz", "freq_hz must be non-zero");
    }
    const double max_hz = OSC_NYQUIST_RATIO * sample_rate_hz;
    if (freq_hz < MIN_OSC_FREQ_HZ || freq_hz > max_hz) {
        detail::fail(Error::OutOfRange, "freq_hz", "freq_hz violates Nyquist bounds");
    }
    return freq_hz;
}

inline double validate_filter_cutoff(double cutoff_hz, double sample_rate_hz) {
    validate_sample_rate(sample_rate_hz);
    validate_finite("cutoff_hz", cutoff_hz);
    if (cutoff_hz == 0.0) {
        detail::fail(Error::ZeroDivision, "cutoff_hz", "cutoff_hz must be non-zero");
    }
    const double max_hz = FILTER_NYQUIST_RATIO * sample_rate_hz;
    if (max_hz < MIN_CUTOFF_HZ || cutoff_hz < MIN_CUTOFF_HZ || cutoff_hz > max_hz) {
        detail::fail(Error::OutOfRange, "cutoff_hz", "cutoff_hz violates bounds");
    }
    return cutoff_hz;
}

inline double validate_unit(const char* field, double value) {
    return validate_range(field, value, 0.0, 1.0);
}

inline std::uint8_t validate_midi_channel(std::uint8_t channel) {
    if (channel > MAX_MIDI_CHANNEL) {
        detail::fail(Error::OutOfRange, "channel", "MIDI channel > 15");
    }
    return channel;
}

inline std::uint8_t validate_midi_note(std::uint8_t note) {
    if (note > MAX_MIDI_NOTE) {
        detail::fail(Error::OutOfRange, "note", "MIDI note > 127");
    }
    return note;
}

inline float narrow_f32(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "narrow_f32", "non-finite input");
    }
    if (detail::d_abs(x) > static_cast<double>(FLT_MAX)) {
        detail::fail(Error::OutOfRange, "narrow_f32", "exceeds finite float range");
    }
    float f = static_cast<float>(x);
    if (!detail::f_isfinite(f)) {
        detail::fail(Error::NonFiniteOutput, "narrow_f32", "narrowed float non-finite");
    }
    if (f == 0.0f || detail::f_abs(f) < FLT_MIN) {
        f = 0.0f;
    }
    return f;
}

namespace detail {

inline double safe_tanh_scaled(double x, double gain) {
    if (!d_isfinite(x)) {
        fail(Error::NonFiniteInput, "sample", "non-finite sample");
    }
    if (!d_isfinite(gain) || gain < 0.0) {
        fail(Error::OutOfRange, "drive", "invalid gain");
    }
    if (gain == 0.0 || x == 0.0) return 0.0;
    const double threshold = 40.0 / gain;
    const double out = (d_abs(x) >= threshold)
        ? (x >= 0.0 ? 1.0 : -1.0)
        : std::tanh(x * gain);
    return flush_denormal(out);
}

inline double midi_note_to_hz(std::uint8_t note, double semitone_offset, double sr) noexcept {
    const double semi = (static_cast<double>(note) - 69.0) + semitone_offset;
    const double raw_hz = 440.0 * std::pow(2.0, semi / 12.0);
    const double max_hz = OSC_NYQUIST_RATIO * sr;
    if (!d_isfinite(raw_hz)) return max_hz;
    return clamp_d(raw_hz, MIN_OSC_FREQ_HZ, max_hz);
}

} // namespace detail

// ================================================================== //
// Deterministic SplitMix64 PRNG                                      //
// ================================================================== //

class SplitMix64 {
public:
    explicit constexpr SplitMix64(std::uint64_t seed = 0u) noexcept : state_(seed) {}

    std::uint64_t next_u64() noexcept {
        state_ += 0x9E3779B97F4A7C15ULL;
        std::uint64_t z = state_;
        z = (z ^ (z >> 30u)) * 0xBF58476D1CE4E5B9ULL;
        z = (z ^ (z >> 27u)) * 0x94D049BB133111EBULL;
        return z ^ (z >> 31u);
    }

    double next_unit_f64() noexcept {
        constexpr double SCALE = 1.0 / static_cast<double>(1ULL << 53u);
        const std::uint64_t bits = next_u64() >> 11u;
        return detail::flush_coeff(static_cast<double>(bits) * SCALE);
    }

    double next_bipolar_f64() noexcept {
        return detail::flush_coeff(2.0 * next_unit_f64() - 1.0);
    }

private:
    std::uint64_t state_;
};

// ================================================================== //
// 1. PolyBLEP / PolyBLAMP Unison Oscillator                          //
// ================================================================== //

enum class OscWaveform {
    Saw = 0,
    Square = 1,
    Triangle = 2,
    Sine = 3,
    SubOsc = 4,
    Noise = 5
};

inline void validate_osc_waveform(OscWaveform wf) {
    const int v = static_cast<int>(wf);
    if (v < 0 || v > 5) {
        detail::fail(Error::OutOfRange, "waveform", "invalid OscWaveform");
    }
}

struct PolyBlepOscConfig {
    OscWaveform waveform = OscWaveform::Saw;
    double freq_hz = 440.0;
    double duty_cycle = 0.5;
    std::size_t unison_voices = 1u;
    double detune_cents = 0.0;
    double stereo_spread = 0.5;
    std::uint64_t seed = 0x504F4C59424C4550ULL;
};

namespace detail {

inline double poly_blep(double t, double dt) noexcept {
    if (dt <= 0.0 || dt >= 0.5) return 0.0;
    if (t < dt) {
        const double x = t / dt;
        return x + x - x * x - 1.0;
    }
    if (t > 1.0 - dt) {
        const double x = (t - 1.0) / dt;
        return x * x + x + x + 1.0;
    }
    return 0.0;
}

inline double poly_blamp(double t, double dt) noexcept {
    if (dt <= 0.0 || dt >= 0.5) return 0.0;
    if (t < dt) {
        const double x = 1.0 - (t / dt);
        return (dt / 6.0) * x * x * x;
    }
    if (t > 1.0 - dt) {
        const double x = 1.0 - ((1.0 - t) / dt);
        return (dt / 6.0) * x * x * x;
    }
    return 0.0;
}

inline double eval_waveform(OscWaveform wf, double phase, double sub_phase, double dt,
                            double duty_cycle, SplitMix64& rng) noexcept {
    switch (wf) {
        case OscWaveform::Saw:
            return (2.0 * phase - 1.0) - poly_blep(phase, dt);
        case OscWaveform::Square: {
            const double naive = (phase < duty_cycle) ? 1.0 : -1.0;
            const double falling = (phase >= duty_cycle) ? (phase - duty_cycle)
                                                         : (phase + 1.0 - duty_cycle);
            return naive + poly_blep(phase, dt) - poly_blep(falling, dt);
        }
        case OscWaveform::Triangle: {
            double naive = 0.0;
            if (phase < 0.25) {
                naive = 4.0 * phase;
            } else if (phase < 0.75) {
                naive = 2.0 - 4.0 * phase;
            } else {
                naive = 4.0 * phase - 4.0;
            }
            const double p_top = (phase >= 0.25) ? (phase - 0.25) : (phase + 0.75);
            const double p_bot = (phase >= 0.75) ? (phase - 0.75) : (phase + 0.25);
            return naive - 8.0 * poly_blamp(p_top, dt) + 8.0 * poly_blamp(p_bot, dt);
        }
        case OscWaveform::Sine:
            return std::sin(TWO_PI * phase);
        case OscWaveform::SubOsc: {
            const double sub_dt = 0.5 * dt;
            const double naive = (sub_phase < 0.5) ? 1.0 : -1.0;
            const double falling = (sub_phase >= 0.5) ? (sub_phase - 0.5) : (sub_phase + 0.5);
            return naive + poly_blep(sub_phase, sub_dt) - poly_blep(falling, sub_dt);
        }
        case OscWaveform::Noise:
        default:
            return rng.next_bipolar_f64();
    }
}

struct UnisonVoiceState {
    double phase = 0.0;
    double sub_phase = 0.0;
    double freq_ratio = 1.0;
    double left_gain = FRAC_1_SQRT2;
    double right_gain = FRAC_1_SQRT2;
    SplitMix64 rng{};
};

} // namespace detail

class PolyBlepOscillator {
public:
    PolyBlepOscillator(double sample_rate_hz, PolyBlepOscConfig config = PolyBlepOscConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(std::move(config)) {
        validate_osc_waveform(config_.waveform);
        validate_osc_frequency(config_.freq_hz, sample_rate_hz_);
        validate_range("duty_cycle", config_.duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);
        validate_unison(config_.unison_voices);
        validate_range("detune_cents", config_.detune_cents, 0.0, MAX_DETUNE_CENTS);
        validate_unit("stereo_spread", config_.stereo_spread);
        canon_config();
        rebuild_unison_layout();
        reset();
    }

    PolyBlepOscillator(const PolyBlepOscillator&) = default;
    PolyBlepOscillator& operator=(const PolyBlepOscillator&) = default;
    PolyBlepOscillator(PolyBlepOscillator&&) noexcept = default;
    PolyBlepOscillator& operator=(PolyBlepOscillator&&) noexcept = default;

    ~PolyBlepOscillator() noexcept {
        detail::secure_zero_array(voices_);
        detail::secure_zero_scalar(config_);
        detail::secure_zero_scalar(sample_rate_hz_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    const PolyBlepOscConfig& config() const noexcept { return config_; }

    void reset() noexcept {
        const std::size_t count = config_.unison_voices;
        for (std::size_t i = 0u; i < MAX_UNISON; ++i) {
            const double init_phase = (count > 1u && i < count)
                ? (static_cast<double>(i) / static_cast<double>(count))
                : 0.0;
            voices_[i].phase = init_phase;
            voices_[i].sub_phase = 0.5 * init_phase;
            voices_[i].rng = SplitMix64(config_.seed + static_cast<std::uint64_t>(i) * 0x9E3779B97F4A7C15ULL);
        }
    }

    void set_frequency(double freq_hz) {
        config_.freq_hz = detail::canon_zero(validate_osc_frequency(freq_hz, sample_rate_hz_));
    }

    void set_duty_cycle(double duty_cycle) {
        config_.duty_cycle = detail::canon_zero(
            validate_range("duty_cycle", duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE));
    }

    void set_waveform(OscWaveform wf) {
        validate_osc_waveform(wf);
        config_.waveform = wf;
    }

    void set_unison(std::size_t unison_voices, double detune_cents, double stereo_spread) {
        validate_unison(unison_voices);
        validate_range("detune_cents", detune_cents, 0.0, MAX_DETUNE_CENTS);
        validate_unit("stereo_spread", stereo_spread);
        config_.unison_voices = unison_voices;
        config_.detune_cents = detail::canon_zero(detune_cents);
        config_.stereo_spread = detail::canon_zero(stereo_spread);
        rebuild_unison_layout();
    }

    std::pair<double, double> render_frame_modulated(double freq_hz, double duty_cycle) noexcept {
        const std::size_t n = config_.unison_voices;
        const double inv_n = 1.0 / static_cast<double>(n);
        const double max_hz = OSC_NYQUIST_RATIO * sample_rate_hz_;
        const double inv_sr = 1.0 / sample_rate_hz_;
        const OscWaveform wf = config_.waveform;
        const double safe_freq = detail::d_isfinite(freq_hz) ? freq_hz : config_.freq_hz;
        const double safe_duty = detail::clamp_d(
            detail::d_isfinite(duty_cycle) ? duty_cycle : config_.duty_cycle,
            MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);

        double sum_l = 0.0;
        double sum_r = 0.0;

        for (std::size_t i = 0u; i < n; ++i) {
            auto& v = voices_[i];
            const double voice_freq = detail::clamp_d(safe_freq * v.freq_ratio, MIN_OSC_FREQ_HZ, max_hz);
            const double dt = detail::flush_coeff(voice_freq * inv_sr);
            const double sample = detail::eval_waveform(wf, v.phase, v.sub_phase, dt, safe_duty, v.rng);
            sum_l += sample * v.left_gain;
            sum_r += sample * v.right_gain;

            double next_phase = v.phase + dt;
            if (next_phase >= 1.0) next_phase -= 1.0;
            v.phase = next_phase;

            double next_sub = v.sub_phase + 0.5 * dt;
            if (next_sub >= 1.0) next_sub -= 1.0;
            v.sub_phase = next_sub;
        }
        return { detail::flush_coeff(sum_l * inv_n), detail::flush_coeff(sum_r * inv_n) };
    }

    std::pair<double, double> next_stereo_sample() {
        auto lr = render_frame_modulated(config_.freq_hz, config_.duty_cycle);
        return { flush_denormal(lr.first), flush_denormal(lr.second) };
    }

    double next_sample() {
        auto lr = next_stereo_sample();
        return flush_denormal((lr.first + lr.second) * detail::FRAC_1_SQRT2);
    }

    void process_block(double* out, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (out == nullptr) {
            detail::fail(Error::NullPointer, "out", "null output buffer");
        }
        PolyBlepOscillator staged(*this);
        std::vector<double> buf;
        buf.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            buf.push_back(staged.next_sample());
        }
        *this = std::move(staged);
        std::copy(buf.begin(), buf.end(), out);
        detail::secure_zero_vec(buf);
    }

    void process_block(std::vector<double>& out) {
        process_block(out.data(), out.size());
    }

    void render_stereo_block(double* left, double* right, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (left == nullptr || right == nullptr) {
            detail::fail(Error::NullPointer, "left/right", "null stereo buffer");
        }
        if (detail::buffers_overlap(left, right, frames)) {
            detail::fail(Error::Aliasing, "left/right", "stereo buffers overlap");
        }
        PolyBlepOscillator staged(*this);
        std::vector<double> out_l;
        std::vector<double> out_r;
        out_l.reserve(frames);
        out_r.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            auto lr = staged.next_stereo_sample();
            out_l.push_back(lr.first);
            out_r.push_back(lr.second);
        }
        *this = std::move(staged);
        std::copy(out_l.begin(), out_l.end(), left);
        std::copy(out_r.begin(), out_r.end(), right);
        detail::secure_zero_vec(out_l);
        detail::secure_zero_vec(out_r);
    }

    void render_stereo_block(std::vector<double>& left, std::vector<double>& right) {
        if (left.size() != right.size()) {
            detail::fail(Error::ShapeMismatch, "left/right", "stereo buffer size mismatch");
        }
        render_stereo_block(left.data(), right.data(), left.size());
    }

private:
    void canon_config() noexcept {
        config_.freq_hz = detail::canon_zero(config_.freq_hz);
        config_.duty_cycle = detail::canon_zero(config_.duty_cycle);
        config_.detune_cents = detail::canon_zero(config_.detune_cents);
        config_.stereo_spread = detail::canon_zero(config_.stereo_spread);
    }

    void rebuild_unison_layout() noexcept {
        const std::size_t n = config_.unison_voices;
        for (std::size_t i = 0u; i < MAX_UNISON; ++i) {
            if (i >= n) {
                voices_[i].freq_ratio = 1.0;
                voices_[i].left_gain = 0.0;
                voices_[i].right_gain = 0.0;
                continue;
            }
            if (n == 1u) {
                voices_[i].freq_ratio = 1.0;
                voices_[i].left_gain = detail::FRAC_1_SQRT2;
                voices_[i].right_gain = detail::FRAC_1_SQRT2;
            } else {
                const double pos = (2.0 * static_cast<double>(i) / static_cast<double>(n - 1u)) - 1.0;
                const double cents = pos * (config_.detune_cents * 0.5);
                const double ratio = std::pow(2.0, cents / 1200.0);
                const double pan = pos * config_.stereo_spread;
                const double theta = (pan + 1.0) * 0.25 * detail::PI;
                voices_[i].freq_ratio = detail::flush_coeff(ratio);
                voices_[i].left_gain = detail::flush_coeff(std::cos(theta));
                voices_[i].right_gain = detail::flush_coeff(std::sin(theta));
            }
        }
    }

    double sample_rate_hz_;
    PolyBlepOscConfig config_;
    std::array<detail::UnisonVoiceState, MAX_UNISON> voices_{};
};

// ================================================================== //
// 2. Resonant ZDF SVF & 24 dB/oct 4-Pole ZDF Ladder Filters          //
// ================================================================== //

enum class FilterMode {
    Lowpass = 0,
    Highpass = 1,
    Bandpass = 2,
    Notch = 3
};

inline void validate_filter_mode(FilterMode mode) {
    const int v = static_cast<int>(mode);
    if (v < 0 || v > 3) {
        detail::fail(Error::OutOfRange, "mode", "invalid FilterMode");
    }
}

struct ZdfSvfConfig {
    FilterMode mode = FilterMode::Lowpass;
    double cutoff_hz = 1000.0;
    double resonance = 0.25;
    double drive = 1.0;
};

class ZdfSvfFilter {
public:
    ZdfSvfFilter(double sample_rate_hz, ZdfSvfConfig config = ZdfSvfConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(std::move(config)) {
        validate_filter_mode(config_.mode);
        validate_filter_cutoff(config_.cutoff_hz, sample_rate_hz_);
        validate_range("resonance", config_.resonance, 0.0, MAX_SVF_RESONANCE);
        validate_range("drive", config_.drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
        config_.cutoff_hz = detail::canon_zero(config_.cutoff_hz);
        config_.resonance = detail::canon_zero(config_.resonance);
        config_.drive = detail::canon_zero(config_.drive);
        recompute_coeffs();
    }

    ZdfSvfFilter(const ZdfSvfFilter&) = default;
    ZdfSvfFilter& operator=(const ZdfSvfFilter&) = default;
    ZdfSvfFilter(ZdfSvfFilter&&) noexcept = default;
    ZdfSvfFilter& operator=(ZdfSvfFilter&&) noexcept = default;

    ~ZdfSvfFilter() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(config_);
        detail::secure_zero_scalar(g_);
        detail::secure_zero_scalar(k_);
        detail::secure_zero_scalar(a1_);
        detail::secure_zero_scalar(a2_);
        detail::secure_zero_scalar(a3_);
        detail::secure_zero_scalar(ic1eq_);
        detail::secure_zero_scalar(ic2eq_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    const ZdfSvfConfig& config() const noexcept { return config_; }
    double g_coeff() const noexcept { return g_; }

    void reset() noexcept {
        ic1eq_ = 0.0;
        ic2eq_ = 0.0;
    }

    void set_params(double cutoff_hz, double resonance, double drive) {
        const double fc = validate_filter_cutoff(cutoff_hz, sample_rate_hz_);
        const double res = validate_range("resonance", resonance, 0.0, MAX_SVF_RESONANCE);
        const double drv = validate_range("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
        config_.cutoff_hz = detail::canon_zero(fc);
        config_.resonance = detail::canon_zero(res);
        config_.drive = detail::canon_zero(drv);
        recompute_coeffs();
    }

    void set_cutoff(double cutoff_hz) {
        config_.cutoff_hz = detail::canon_zero(validate_filter_cutoff(cutoff_hz, sample_rate_hz_));
        recompute_coeffs();
    }

    void set_cutoff_clamped(double cutoff_hz) noexcept {
        const double max_hz = (std::max)(FILTER_NYQUIST_RATIO * sample_rate_hz_, MIN_CUTOFF_HZ);
        const double fc = detail::d_isfinite(cutoff_hz)
            ? detail::clamp_d(cutoff_hz, MIN_CUTOFF_HZ, max_hz)
            : config_.cutoff_hz;
        if (detail::d_abs(fc - config_.cutoff_hz) > 1.0e-9) {
            config_.cutoff_hz = fc;
            recompute_coeffs();
        }
    }

    void set_mode(FilterMode mode) {
        validate_filter_mode(mode);
        config_.mode = mode;
    }

    double total_energy_sq() const noexcept {
        return detail::finalize_energy_sq(ic1eq_ * ic1eq_ + ic2eq_ * ic2eq_);
    }

    double process_sample(double x) {
        const double x_in = detail::safe_tanh_scaled(x, config_.drive);
        const double v3 = x_in - ic2eq_;
        const double v1 = a1_ * ic1eq_ + a2_ * v3;
        const double v2 = ic2eq_ + a2_ * ic1eq_ + a3_ * v3;

        ic1eq_ = flush_denormal(2.0 * v1 - ic1eq_);
        ic2eq_ = flush_denormal(2.0 * v2 - ic2eq_);

        double y = 0.0;
        switch (config_.mode) {
            case FilterMode::Lowpass:  y = v2; break;
            case FilterMode::Bandpass: y = v1; break;
            case FilterMode::Highpass: y = x_in - k_ * v1 - v2; break;
            case FilterMode::Notch:
            default:                   y = x_in - k_ * v1; break;
        }
        return flush_denormal(y);
    }

    void process_block(const double* input, double* output, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (input == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "input/output", "null filter buffer");
        }
        if (detail::buffers_overlap(input, output, frames)) {
            detail::fail(Error::Aliasing, "input/output", "input and output buffers overlap");
        }
        ZdfSvfFilter staged(*this);
        std::vector<double> out;
        out.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            out.push_back(staged.process_sample(input[i]));
        }
        *this = std::move(staged);
        std::copy(out.begin(), out.end(), output);
        detail::secure_zero_vec(out);
    }

    void process_block(const std::vector<double>& input, std::vector<double>& output) {
        if (input.size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "input/output", "input/output length mismatch");
        }
        process_block(input.data(), output.data(), input.size());
    }

    void process_block_in_place(double* buf, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (buf == nullptr) {
            detail::fail(Error::NullPointer, "buf", "null buffer");
        }
        ZdfSvfFilter staged(*this);
        std::vector<double> out;
        out.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            out.push_back(staged.process_sample(buf[i]));
        }
        *this = std::move(staged);
        std::copy(out.begin(), out.end(), buf);
        detail::secure_zero_vec(out);
    }

    void process_block_in_place(std::vector<double>& buf) {
        process_block_in_place(buf.data(), buf.size());
    }

private:
    void recompute_coeffs() noexcept {
        const double g = std::tan(detail::PI * config_.cutoff_hz / sample_rate_hz_);
        const double k = 2.0 * (1.0 - config_.resonance);
        const double a1 = 1.0 / (1.0 + g * (g + k));
        const double a2 = g * a1;
        const double a3 = g * a2;
        g_ = detail::flush_coeff(g);
        k_ = detail::flush_coeff(k);
        a1_ = detail::flush_coeff(a1);
        a2_ = detail::flush_coeff(a2);
        a3_ = detail::flush_coeff(a3);
    }

    double sample_rate_hz_;
    ZdfSvfConfig config_;
    double g_ = 0.0;
    double k_ = 0.0;
    double a1_ = 0.0;
    double a2_ = 0.0;
    double a3_ = 0.0;
    double ic1eq_ = 0.0;
    double ic2eq_ = 0.0;
};

struct LadderFilterConfig {
    FilterMode mode = FilterMode::Lowpass;
    double cutoff_hz = 1000.0;
    double resonance = 0.25;
    double drive = 1.0;
};

class LadderFilter {
public:
    LadderFilter(double sample_rate_hz, LadderFilterConfig config = LadderFilterConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(std::move(config)) {
        validate_filter_mode(config_.mode);
        validate_filter_cutoff(config_.cutoff_hz, sample_rate_hz_);
        validate_range("resonance", config_.resonance, 0.0, MAX_LADDER_RESONANCE);
        validate_range("drive", config_.drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
        config_.cutoff_hz = detail::canon_zero(config_.cutoff_hz);
        config_.resonance = detail::canon_zero(config_.resonance);
        config_.drive = detail::canon_zero(config_.drive);
        recompute_coeffs();
    }

    LadderFilter(const LadderFilter&) = default;
    LadderFilter& operator=(const LadderFilter&) = default;
    LadderFilter(LadderFilter&&) noexcept = default;
    LadderFilter& operator=(LadderFilter&&) noexcept = default;

    ~LadderFilter() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(config_);
        detail::secure_zero_scalar(g_);
        detail::secure_zero_scalar(big_g_);
        detail::secure_zero_scalar(h_);
        detail::secure_zero_scalar(k_);
        detail::secure_zero_array(s_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    const LadderFilterConfig& config() const noexcept { return config_; }
    double g_coeff() const noexcept { return g_; }

    void reset() noexcept { s_.fill(0.0); }

    void set_params(double cutoff_hz, double resonance, double drive) {
        const double fc = validate_filter_cutoff(cutoff_hz, sample_rate_hz_);
        const double res = validate_range("resonance", resonance, 0.0, MAX_LADDER_RESONANCE);
        const double drv = validate_range("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
        config_.cutoff_hz = detail::canon_zero(fc);
        config_.resonance = detail::canon_zero(res);
        config_.drive = detail::canon_zero(drv);
        recompute_coeffs();
    }

    void set_cutoff(double cutoff_hz) {
        config_.cutoff_hz = detail::canon_zero(validate_filter_cutoff(cutoff_hz, sample_rate_hz_));
        recompute_coeffs();
    }

    void set_cutoff_clamped(double cutoff_hz) noexcept {
        const double max_hz = (std::max)(FILTER_NYQUIST_RATIO * sample_rate_hz_, MIN_CUTOFF_HZ);
        const double fc = detail::d_isfinite(cutoff_hz)
            ? detail::clamp_d(cutoff_hz, MIN_CUTOFF_HZ, max_hz)
            : config_.cutoff_hz;
        if (detail::d_abs(fc - config_.cutoff_hz) > 1.0e-9) {
            config_.cutoff_hz = fc;
            recompute_coeffs();
        }
    }

    void set_mode(FilterMode mode) {
        validate_filter_mode(mode);
        config_.mode = mode;
    }

    double total_energy_sq() const noexcept {
        const double sum = s_[0] * s_[0] + s_[1] * s_[1] + s_[2] * s_[2] + s_[3] * s_[3];
        return detail::finalize_energy_sq(sum);
    }

    double process_sample(double x) {
        const double x_in = detail::safe_tanh_scaled(x, config_.drive);
        const double g1 = big_g_;
        const double g2 = g1 * g1;
        const double g3 = g2 * g1;
        const double g4 = g2 * g2;

        const double s_sum = h_ * (g3 * s_[0] + g2 * s_[1] + g1 * s_[2] + s_[3]);
        const double u0 = (x_in - k_ * s_sum) / (1.0 + k_ * g4);
        const double u0_sat = 2.0 * detail::safe_tanh(0.5 * u0);

        const double v1 = (u0_sat - s_[0]) * g1;
        const double y1 = v1 + s_[0];
        s_[0] = flush_denormal(y1 + v1);

        const double v2 = (y1 - s_[1]) * g1;
        const double y2 = v2 + s_[1];
        s_[1] = flush_denormal(y2 + v2);

        const double v3 = (y2 - s_[2]) * g1;
        const double y3 = v3 + s_[2];
        s_[2] = flush_denormal(y3 + v3);

        const double v4 = (y3 - s_[3]) * g1;
        const double y4 = v4 + s_[3];
        s_[3] = flush_denormal(y4 + v4);

        double out = 0.0;
        switch (config_.mode) {
            case FilterMode::Lowpass:  out = y4; break;
            case FilterMode::Highpass: out = u0_sat - 4.0 * y1 + 6.0 * y2 - 4.0 * y3 + y4; break;
            case FilterMode::Bandpass: out = 4.0 * (y2 - 2.0 * y3 + y4); break;
            case FilterMode::Notch:
            default:                   out = u0_sat - 4.0 * y1 + 8.0 * y2 - 8.0 * y3 + 4.0 * y4; break;
        }
        return flush_denormal(out);
    }

    void process_block(const double* input, double* output, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (input == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "input/output", "null filter buffer");
        }
        if (detail::buffers_overlap(input, output, frames)) {
            detail::fail(Error::Aliasing, "input/output", "input and output buffers overlap");
        }
        LadderFilter staged(*this);
        std::vector<double> out;
        out.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            out.push_back(staged.process_sample(input[i]));
        }
        *this = std::move(staged);
        std::copy(out.begin(), out.end(), output);
        detail::secure_zero_vec(out);
    }

    void process_block(const std::vector<double>& input, std::vector<double>& output) {
        if (input.size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "input/output", "input/output length mismatch");
        }
        process_block(input.data(), output.data(), input.size());
    }

    void process_block_in_place(double* buf, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (buf == nullptr) {
            detail::fail(Error::NullPointer, "buf", "null buffer");
        }
        LadderFilter staged(*this);
        std::vector<double> out;
        out.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            out.push_back(staged.process_sample(buf[i]));
        }
        *this = std::move(staged);
        std::copy(out.begin(), out.end(), buf);
        detail::secure_zero_vec(out);
    }

    void process_block_in_place(std::vector<double>& buf) {
        process_block_in_place(buf.data(), buf.size());
    }

private:
    void recompute_coeffs() noexcept {
        const double g = std::tan(detail::PI * config_.cutoff_hz / sample_rate_hz_);
        const double h = 1.0 / (1.0 + g);
        const double big_g = g * h;
        const double k = 4.0 * config_.resonance;
        g_ = detail::flush_coeff(g);
        big_g_ = detail::flush_coeff(big_g);
        h_ = detail::flush_coeff(h);
        k_ = detail::flush_coeff(k);
    }

    double sample_rate_hz_;
    LadderFilterConfig config_;
    double g_ = 0.0;
    double big_g_ = 0.0;
    double h_ = 0.0;
    double k_ = 0.0;
    std::array<double, 4> s_{};
};

// ================================================================== //
// 3. Per-Voice ADSR Envelope & Deterministic LFO                     //
// ================================================================== //

struct AdsrConfig {
    double attack_seconds = 0.005;
    double decay_seconds = 0.15;
    double sustain_level = 0.7;
    double release_seconds = 0.25;
};

enum class AdsrStage {
    Idle = 0,
    Attack = 1,
    Decay = 2,
    Sustain = 3,
    Release = 4
};

class AdsrEnvelope {
public:
    AdsrEnvelope(double sample_rate_hz, AdsrConfig config = AdsrConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(std::move(config)) {
        validate_config(config_);
        canon_config();
        recompute_coeffs();
    }

    AdsrEnvelope(const AdsrEnvelope&) = default;
    AdsrEnvelope& operator=(const AdsrEnvelope&) = default;
    AdsrEnvelope(AdsrEnvelope&&) noexcept = default;
    AdsrEnvelope& operator=(AdsrEnvelope&&) noexcept = default;

    ~AdsrEnvelope() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(config_);
        detail::secure_zero_scalar(stage_);
        detail::secure_zero_scalar(level_);
        detail::secure_zero_scalar(attack_rate_);
        detail::secure_zero_scalar(decay_coeff_);
        detail::secure_zero_scalar(release_coeff_);
    }

    void set_config(AdsrConfig config) {
        validate_config(config);
        config_ = std::move(config);
        canon_config();
        recompute_coeffs();
    }

    void trigger(bool reset_level) noexcept {
        if (reset_level) level_ = 0.0;
        if (attack_rate_ >= 1.0) {
            level_ = 1.0;
            enter_decay_or_sustain();
        } else {
            stage_ = AdsrStage::Attack;
        }
    }

    void release() noexcept {
        if (stage_ == AdsrStage::Idle) return;
        if (release_coeff_ == 0.0 || level_ <= detail::ENV_IDLE_EPSILON) {
            level_ = 0.0;
            stage_ = AdsrStage::Idle;
        } else {
            stage_ = AdsrStage::Release;
        }
    }

    void reset() noexcept {
        stage_ = AdsrStage::Idle;
        level_ = 0.0;
    }

    AdsrStage stage() const noexcept { return stage_; }
    bool is_idle() const noexcept { return stage_ == AdsrStage::Idle; }
    double level() const noexcept { return level_; }

    double next_sample() noexcept {
        switch (stage_) {
            case AdsrStage::Idle:
                level_ = 0.0;
                break;
            case AdsrStage::Attack: {
                const double next = level_ + attack_rate_;
                if (next >= 1.0) {
                    level_ = 1.0;
                    enter_decay_or_sustain();
                } else {
                    level_ = detail::flush_coeff(next);
                }
                break;
            }
            case AdsrStage::Decay: {
                const double target = config_.sustain_level;
                const double next = target + decay_coeff_ * (level_ - target);
                if (detail::d_abs(next - target) <= detail::ENV_IDLE_EPSILON) {
                    level_ = detail::flush_coeff(target);
                    stage_ = AdsrStage::Sustain;
                } else {
                    level_ = detail::flush_coeff(detail::clamp_d(next, 0.0, 1.0));
                }
                break;
            }
            case AdsrStage::Sustain:
                level_ = detail::flush_coeff(config_.sustain_level);
                break;
            case AdsrStage::Release: {
                const double next = release_coeff_ * level_;
                if (next <= detail::ENV_IDLE_EPSILON) {
                    level_ = 0.0;
                    stage_ = AdsrStage::Idle;
                } else {
                    level_ = detail::flush_coeff(next);
                }
                break;
            }
        }
        return level_;
    }

private:
    static void validate_config(const AdsrConfig& c) {
        validate_range("attack_seconds", c.attack_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_range("decay_seconds", c.decay_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_unit("sustain_level", c.sustain_level);
        validate_range("release_seconds", c.release_seconds, 0.0, MAX_ADSR_SECONDS);
    }

    void canon_config() noexcept {
        config_.attack_seconds = detail::canon_zero(config_.attack_seconds);
        config_.decay_seconds = detail::canon_zero(config_.decay_seconds);
        config_.sustain_level = detail::canon_zero(config_.sustain_level);
        config_.release_seconds = detail::canon_zero(config_.release_seconds);
    }

    void recompute_coeffs() noexcept {
        const double attack_samples = config_.attack_seconds * sample_rate_hz_;
        attack_rate_ = (attack_samples <= 1.0)
            ? 1.0
            : detail::flush_coeff(1.0 / attack_samples);

        const double decay_samples = config_.decay_seconds * sample_rate_hz_;
        if (decay_samples <= 1.0e-12) {
            decay_coeff_ = 0.0;
        } else {
            const double tau = config_.decay_seconds / detail::LN_1000;
            decay_coeff_ = detail::flush_coeff(std::exp(-1.0 / (tau * sample_rate_hz_)));
        }

        const double release_samples = config_.release_seconds * sample_rate_hz_;
        if (release_samples <= 1.0e-12) {
            release_coeff_ = 0.0;
        } else {
            const double tau = config_.release_seconds / detail::LN_1000;
            release_coeff_ = detail::flush_coeff(std::exp(-1.0 / (tau * sample_rate_hz_)));
        }
    }

    void enter_decay_or_sustain() noexcept {
        if (decay_coeff_ == 0.0) {
            level_ = detail::flush_coeff(config_.sustain_level);
            stage_ = AdsrStage::Sustain;
        } else {
            stage_ = AdsrStage::Decay;
        }
    }

    double sample_rate_hz_;
    AdsrConfig config_;
    AdsrStage stage_ = AdsrStage::Idle;
    double level_ = 0.0;
    double attack_rate_ = 1.0;
    double decay_coeff_ = 0.0;
    double release_coeff_ = 0.0;
};

enum class LfoWaveform {
    Sine = 0,
    Triangle = 1,
    Saw = 2,
    Square = 3,
    SampleAndHold = 4
};

inline void validate_lfo_waveform(LfoWaveform wf) {
    const int v = static_cast<int>(wf);
    if (v < 0 || v > 4) {
        detail::fail(Error::OutOfRange, "waveform", "invalid LfoWaveform");
    }
}

struct LfoConfig {
    LfoWaveform waveform = LfoWaveform::Sine;
    double rate_hz = 2.0;
    bool bipolar = true;
    std::uint64_t seed = 0x4C464F5F53594E31ULL;
};

class Lfo {
public:
    Lfo(double sample_rate_hz, LfoConfig config = LfoConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(std::move(config)) {
        validate_lfo_waveform(config_.waveform);
        validate_range("rate_hz", config_.rate_hz, 0.0, MAX_LFO_RATE_HZ);
        config_.rate_hz = detail::canon_zero(config_.rate_hz);
        dt_ = detail::flush_coeff(config_.rate_hz / sample_rate_hz_);
        rng_ = SplitMix64(config_.seed);
        held_sample_ = rng_.next_bipolar_f64();
    }

    Lfo(const Lfo&) = default;
    Lfo& operator=(const Lfo&) = default;
    Lfo(Lfo&&) noexcept = default;
    Lfo& operator=(Lfo&&) noexcept = default;

    ~Lfo() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(config_);
        detail::secure_zero_scalar(phase_);
        detail::secure_zero_scalar(dt_);
        detail::secure_zero_scalar(rng_);
        detail::secure_zero_scalar(held_sample_);
    }

    void reset() noexcept {
        phase_ = 0.0;
        rng_ = SplitMix64(config_.seed);
        held_sample_ = rng_.next_bipolar_f64();
    }

    void set_config(LfoConfig config) {
        validate_lfo_waveform(config.waveform);
        validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ);
        config.rate_hz = detail::canon_zero(config.rate_hz);
        dt_ = detail::flush_coeff(config.rate_hz / sample_rate_hz_);
        config_ = std::move(config);
    }

    double next_sample() noexcept {
        const double p = phase_;
        double bipolar = 0.0;
        switch (config_.waveform) {
            case LfoWaveform::Sine:
                bipolar = std::sin(detail::TWO_PI * p);
                break;
            case LfoWaveform::Triangle:
                if (p < 0.25) bipolar = 4.0 * p;
                else if (p < 0.75) bipolar = 2.0 - 4.0 * p;
                else bipolar = 4.0 * p - 4.0;
                break;
            case LfoWaveform::Saw:
                bipolar = 2.0 * p - 1.0;
                break;
            case LfoWaveform::Square:
                bipolar = (p < 0.5) ? 1.0 : -1.0;
                break;
            case LfoWaveform::SampleAndHold:
            default:
                bipolar = held_sample_;
                break;
        }
        const double out = config_.bipolar ? bipolar : (0.5 * (bipolar + 1.0));
        double next_phase = p + dt_;
        if (next_phase >= 1.0) {
            next_phase -= 1.0;
            if (config_.waveform == LfoWaveform::SampleAndHold) {
                held_sample_ = rng_.next_bipolar_f64();
            }
        }
        phase_ = next_phase;
        return detail::flush_coeff(out);
    }

private:
    double sample_rate_hz_;
    LfoConfig config_;
    double phase_ = 0.0;
    double dt_ = 0.0;
    SplitMix64 rng_{};
    double held_sample_ = 0.0;
};

// ================================================================== //
// 4. Polyphonic Voice Allocator & MPE Expression                     //
// ================================================================== //

enum class StealPolicy {
    Oldest = 0,
    Quietest = 1,
    Lowest = 2,
    Highest = 3
};

inline void validate_steal_policy(StealPolicy policy) {
    const int v = static_cast<int>(policy);
    if (v < 0 || v > 3) {
        detail::fail(Error::OutOfRange, "steal_policy", "invalid StealPolicy");
    }
}

struct VoiceSlot {
    bool active = false;
    bool held = false;
    std::uint8_t channel = 0u;
    std::uint8_t note = 60u;
    double velocity = 0.0;
    double aftertouch = 0.0;
    double cc74 = 0.0;
    double pitch_bend_semitones = 0.0;
    double amp_level = 0.0;
    std::uint64_t age = 0u;
};

class VoiceAllocator {
public:
    VoiceAllocator(std::size_t max_voices, StealPolicy steal_policy)
        : max_voices_(validate_voices(max_voices)),
          steal_policy_(steal_policy),
          slots_(max_voices_) {
        validate_steal_policy(steal_policy_);
    }

    VoiceAllocator(const VoiceAllocator&) = default;
    VoiceAllocator& operator=(const VoiceAllocator&) = default;
    VoiceAllocator(VoiceAllocator&&) noexcept = default;
    VoiceAllocator& operator=(VoiceAllocator&&) noexcept = default;

    ~VoiceAllocator() noexcept {
        detail::secure_zero_vec(slots_);
        detail::secure_zero_array(channel_bend_);
        detail::secure_zero_array(channel_aftertouch_);
        detail::secure_zero_array(channel_cc74_);
    }

    std::size_t max_voices() const noexcept { return max_voices_; }
    StealPolicy steal_policy() const noexcept { return steal_policy_; }

    void set_steal_policy(StealPolicy policy) {
        validate_steal_policy(policy);
        steal_policy_ = policy;
    }

    std::size_t active_count() const noexcept {
        std::size_t c = 0u;
        for (const auto& s : slots_) {
            if (s.active) ++c;
        }
        return c;
    }

    const std::vector<VoiceSlot>& slots() const noexcept { return slots_; }

    void reset() noexcept {
        for (auto& s : slots_) s = VoiceSlot{};
        next_age_ = 1u;
        channel_bend_.fill(0.0);
        channel_aftertouch_.fill(0.0);
        channel_cc74_.fill(0.0);
    }

    std::pair<std::size_t, bool> allocate(std::uint8_t channel, std::uint8_t note, double velocity) {
        validate_midi_channel(channel);
        validate_midi_note(note);
        validate_unit("velocity", velocity);
        if (velocity == 0.0) {
            detail::fail(Error::OutOfRange, "velocity", "allocate requires velocity > 0.0");
        }

        const std::uint64_t age = next_age_;
        next_age_ += 1u;

        for (std::size_t i = 0u; i < slots_.size(); ++i) {
            const auto& s = slots_[i];
            if (s.active && s.held && s.channel == channel && s.note == note) {
                assign_slot(i, channel, note, velocity, age);
                return { i, false };
            }
        }
        for (std::size_t i = 0u; i < slots_.size(); ++i) {
            if (!slots_[i].active) {
                assign_slot(i, channel, note, velocity, age);
                return { i, false };
            }
        }
        const std::size_t victim = select_victim();
        assign_slot(victim, channel, note, velocity, age);
        return { victim, true };
    }

    std::vector<std::size_t> release(std::uint8_t channel, std::uint8_t note) {
        validate_midi_channel(channel);
        validate_midi_note(note);
        std::vector<std::size_t> released;
        for (std::size_t i = 0u; i < slots_.size(); ++i) {
            if (slots_[i].active && slots_[i].held
                && slots_[i].channel == channel && slots_[i].note == note) {
                slots_[i].held = false;
                released.push_back(i);
            }
        }
        return released;
    }

    std::vector<std::size_t> release_all() {
        std::vector<std::size_t> released;
        for (std::size_t i = 0u; i < slots_.size(); ++i) {
            if (slots_[i].active && slots_[i].held) {
                slots_[i].held = false;
                released.push_back(i);
            }
        }
        return released;
    }

    void set_amp_level(std::size_t slot, double level) {
        if (slot >= max_voices_) {
            detail::fail(Error::OutOfRange, "slot", "slot >= max_voices");
        }
        slots_[slot].amp_level = detail::flush_coeff(validate_unit("amp_level", level));
    }

    void mark_idle(std::size_t slot) noexcept {
        if (slot < slots_.size()) {
            slots_[slot].active = false;
            slots_[slot].held = false;
            slots_[slot].amp_level = 0.0;
        }
    }

    void set_channel_pitch_bend(std::uint8_t channel, double semitones) {
        validate_midi_channel(channel);
        const double bend = detail::flush_coeff(validate_range(
            "pitch_bend_semitones", semitones, -MAX_PITCH_BEND_SEMITONES, MAX_PITCH_BEND_SEMITONES));
        channel_bend_[channel] = bend;
        for (auto& s : slots_) {
            if (s.active && s.channel == channel) {
                s.pitch_bend_semitones = bend;
            }
        }
    }

    void set_channel_aftertouch(std::uint8_t channel, double value) {
        validate_midi_channel(channel);
        const double at = detail::flush_coeff(validate_unit("aftertouch", value));
        channel_aftertouch_[channel] = at;
        for (auto& s : slots_) {
            if (s.active && s.channel == channel) {
                s.aftertouch = at;
            }
        }
    }

    void set_note_aftertouch(std::uint8_t channel, std::uint8_t note, double value) {
        validate_midi_channel(channel);
        validate_midi_note(note);
        const double at = detail::flush_coeff(validate_unit("aftertouch", value));
        for (auto& s : slots_) {
            if (s.active && s.channel == channel && s.note == note) {
                s.aftertouch = at;
            }
        }
    }

    void set_channel_cc74(std::uint8_t channel, double value) {
        validate_midi_channel(channel);
        const double cc = detail::flush_coeff(validate_unit("cc74", value));
        channel_cc74_[channel] = cc;
        for (auto& s : slots_) {
            if (s.active && s.channel == channel) {
                s.cc74 = cc;
            }
        }
    }

private:
    void assign_slot(std::size_t idx, std::uint8_t channel, std::uint8_t note,
                     double velocity, std::uint64_t age) noexcept {
        auto& s = slots_[idx];
        s.active = true;
        s.held = true;
        s.channel = channel;
        s.note = note;
        s.velocity = detail::flush_coeff(velocity);
        s.aftertouch = channel_aftertouch_[channel];
        s.cc74 = channel_cc74_[channel];
        s.pitch_bend_semitones = channel_bend_[channel];
        s.age = age;
    }

    std::size_t select_victim() const noexcept {
        std::size_t best_idx = 0u;
        for (std::size_t idx = 1u; idx < slots_.size(); ++idx) {
            const auto& cand = slots_[idx];
            const auto& best = slots_[best_idx];
            bool better = false;
            switch (steal_policy_) {
                case StealPolicy::Oldest:
                    better = cand.age < best.age;
                    break;
                case StealPolicy::Quietest:
                    better = (cand.amp_level != best.amp_level)
                        ? (cand.amp_level < best.amp_level)
                        : (cand.age < best.age);
                    break;
                case StealPolicy::Lowest:
                    better = (cand.note != best.note)
                        ? (cand.note < best.note)
                        : (cand.age < best.age);
                    break;
                case StealPolicy::Highest:
                    better = (cand.note != best.note)
                        ? (cand.note > best.note)
                        : (cand.age < best.age);
                    break;
            }
            if (better) best_idx = idx;
        }
        return best_idx;
    }

    std::size_t max_voices_;
    StealPolicy steal_policy_;
    std::vector<VoiceSlot> slots_;
    std::uint64_t next_age_ = 1u;
    std::array<double, 16> channel_bend_{};
    std::array<double, 16> channel_aftertouch_{};
    std::array<double, 16> channel_cc74_{};
};

// ================================================================== //
// 5. Complete Polyphonic Subtractive Synthesizer                     //
// ================================================================== //

enum class FilterKind {
    ZdfSvf = 0,
    Ladder = 1
};

inline void validate_filter_kind(FilterKind kind) {
    if (kind != FilterKind::ZdfSvf && kind != FilterKind::Ladder) {
        detail::fail(Error::OutOfRange, "filter_kind", "invalid FilterKind");
    }
}

struct SubtractiveSynthConfig {
    std::size_t max_voices = 16u;
    StealPolicy steal_policy = StealPolicy::Oldest;
    OscWaveform osc1_waveform = OscWaveform::Saw;
    double osc1_duty_cycle = 0.5;
    double osc1_level = 0.8;
    OscWaveform osc2_waveform = OscWaveform::Square;
    double osc2_duty_cycle = 0.5;
    double osc2_detune_semitones = 0.0;
    double osc2_level = 0.4;
    std::size_t unison_voices = 1u;
    double unison_detune_cents = 10.0;
    double unison_stereo_spread = 0.5;
    FilterKind filter_kind = FilterKind::Ladder;
    FilterMode filter_mode = FilterMode::Lowpass;
    double filter_cutoff_hz = 2000.0;
    double filter_resonance = 0.25;
    double filter_drive = 1.0;
    double filter_env_depth_octaves = 2.0;
    double filter_key_track = 0.0;
    AdsrConfig amp_adsr{};
    AdsrConfig filter_adsr{};
    LfoConfig lfo_config{};
    double lfo_pitch_depth_semitones = 0.0;
    double lfo_cutoff_depth_octaves = 0.0;
    double lfo_pwm_depth = 0.0;
    double cc74_cutoff_octaves = 2.0;
    double aftertouch_cutoff_octaves = 1.5;
    double aftertouch_lfo_depth = 0.0;
    double master_gain = 0.5;
    std::uint64_t seed = 0x53594E3031000001ULL;
};

namespace detail {

struct SynthVoice {
    PolyBlepOscillator osc1;
    PolyBlepOscillator osc2;
    ZdfSvfFilter svf_l;
    ZdfSvfFilter svf_r;
    LadderFilter ladder_l;
    LadderFilter ladder_r;
    AdsrEnvelope amp_env;
    AdsrEnvelope filter_env;
    Lfo lfo;

    static SynthVoice make(double sr, const SubtractiveSynthConfig& cfg, std::size_t slot_idx) {
        const std::uint64_t voice_seed =
            cfg.seed + static_cast<std::uint64_t>(slot_idx) * 0x9E3779B97F4A7C15ULL;
        const double base_freq = (std::min)(440.0, 0.45 * sr);

        PolyBlepOscConfig o1_cfg{};
        o1_cfg.waveform = cfg.osc1_waveform;
        o1_cfg.freq_hz = base_freq;
        o1_cfg.duty_cycle = cfg.osc1_duty_cycle;
        o1_cfg.unison_voices = cfg.unison_voices;
        o1_cfg.detune_cents = cfg.unison_detune_cents;
        o1_cfg.stereo_spread = cfg.unison_stereo_spread;
        o1_cfg.seed = voice_seed;

        PolyBlepOscConfig o2_cfg = o1_cfg;
        o2_cfg.waveform = cfg.osc2_waveform;
        o2_cfg.duty_cycle = cfg.osc2_duty_cycle;
        o2_cfg.seed = voice_seed ^ 0xA5A55A5A12345678ULL;

        ZdfSvfConfig svf_cfg{};
        svf_cfg.mode = cfg.filter_mode;
        svf_cfg.cutoff_hz = cfg.filter_cutoff_hz;
        svf_cfg.resonance = (std::min)(cfg.filter_resonance, MAX_SVF_RESONANCE);
        svf_cfg.drive = cfg.filter_drive;

        LadderFilterConfig lad_cfg{};
        lad_cfg.mode = cfg.filter_mode;
        lad_cfg.cutoff_hz = cfg.filter_cutoff_hz;
        lad_cfg.resonance = (std::min)(cfg.filter_resonance, MAX_LADDER_RESONANCE);
        lad_cfg.drive = cfg.filter_drive;

        LfoConfig lfo_cfg = cfg.lfo_config;
        lfo_cfg.seed = voice_seed ^ 0x4C464F0000000001ULL;

        return SynthVoice{
            PolyBlepOscillator(sr, o1_cfg),
            PolyBlepOscillator(sr, o2_cfg),
            ZdfSvfFilter(sr, svf_cfg),
            ZdfSvfFilter(sr, svf_cfg),
            LadderFilter(sr, lad_cfg),
            LadderFilter(sr, lad_cfg),
            AdsrEnvelope(sr, cfg.amp_adsr),
            AdsrEnvelope(sr, cfg.filter_adsr),
            Lfo(sr, lfo_cfg)
        };
    }

    void trigger(bool was_stolen) noexcept {
        if (!was_stolen) {
            osc1.reset();
            osc2.reset();
            svf_l.reset();
            svf_r.reset();
            ladder_l.reset();
            ladder_r.reset();
            lfo.reset();
        }
        amp_env.trigger(!was_stolen);
        filter_env.trigger(!was_stolen);
    }

    void release() noexcept {
        amp_env.release();
        filter_env.release();
    }

    void reset() noexcept {
        osc1.reset();
        osc2.reset();
        svf_l.reset();
        svf_r.reset();
        ladder_l.reset();
        ladder_r.reset();
        amp_env.reset();
        filter_env.reset();
        lfo.reset();
    }
};

} // namespace detail

class SubtractiveSynth {
public:
    SubtractiveSynth(double sample_rate_hz,
                     SubtractiveSynthConfig config = SubtractiveSynthConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(validate_synth_config(config, sample_rate_hz_)),
          allocator_(config_.max_voices, config_.steal_policy) {
        voices_.reserve(config_.max_voices);
        for (std::size_t i = 0u; i < config_.max_voices; ++i) {
            voices_.push_back(detail::SynthVoice::make(sample_rate_hz_, config_, i));
        }
    }

    SubtractiveSynth(const SubtractiveSynth&) = default;
    SubtractiveSynth& operator=(const SubtractiveSynth&) = default;
    SubtractiveSynth(SubtractiveSynth&&) noexcept = default;
    SubtractiveSynth& operator=(SubtractiveSynth&&) noexcept = default;

    ~SubtractiveSynth() noexcept {
        /* Note: voices_ elements are destroyed cleanly via ~SynthVoice() -> leaf destructors */
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(config_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    const SubtractiveSynthConfig& config() const noexcept { return config_; }
    std::size_t active_voices() const noexcept { return allocator_.active_count(); }
    const std::vector<VoiceSlot>& voice_slots() const noexcept { return allocator_.slots(); }

    void reset() noexcept {
        allocator_.reset();
        for (auto& v : voices_) v.reset();
    }

    void note_on(std::uint8_t channel, std::uint8_t note, double velocity) {
        validate_midi_channel(channel);
        validate_midi_note(note);
        validate_unit("velocity", velocity);
        if (velocity == 0.0) {
            note_off(channel, note);
            return;
        }
        auto alloc_res = allocator_.allocate(channel, note, velocity);
        voices_[alloc_res.first].trigger(alloc_res.second);
        allocator_.set_amp_level(alloc_res.first, voices_[alloc_res.first].amp_env.level());
    }

    void note_off(std::uint8_t channel, std::uint8_t note) {
        const auto released = allocator_.release(channel, note);
        for (const std::size_t idx : released) {
            voices_[idx].release();
        }
    }

    void all_notes_off() {
        const auto released = allocator_.release_all();
        for (const std::size_t idx : released) {
            voices_[idx].release();
        }
    }

    void set_pitch_bend(std::uint8_t channel, double semitones) {
        allocator_.set_channel_pitch_bend(channel, semitones);
    }

    void set_aftertouch(std::uint8_t channel, double value) {
        allocator_.set_channel_aftertouch(channel, value);
    }

    void set_note_aftertouch(std::uint8_t channel, std::uint8_t note, double value) {
        allocator_.set_note_aftertouch(channel, note, value);
    }

    void set_cc74(std::uint8_t channel, double value) {
        allocator_.set_channel_cc74(channel, value);
    }

    void render_block(double* left, double* right, std::size_t frames) {
        validate_block_frames(frames);
        if (frames == 0u) return;
        if (left == nullptr || right == nullptr) {
            detail::fail(Error::NullPointer, "left/right", "null stereo buffer");
        }
        if (detail::buffers_overlap(left, right, frames)) {
            detail::fail(Error::Aliasing, "left/right", "stereo buffers overlap");
        }

        SubtractiveSynth staged(*this);
        std::vector<double> out_l;
        std::vector<double> out_r;
        out_l.reserve(frames);
        out_r.reserve(frames);

        const double max_cutoff =
            (std::max)(FILTER_NYQUIST_RATIO * staged.sample_rate_hz_, MIN_CUTOFF_HZ);
        const SubtractiveSynthConfig& cfg = staged.config_;
        const std::size_t max_v = cfg.max_voices;

        for (std::size_t frame = 0u; frame < frames; ++frame) {
            double mix_l = 0.0;
            double mix_r = 0.0;

            for (std::size_t slot_idx = 0u; slot_idx < max_v; ++slot_idx) {
                const VoiceSlot slot = staged.allocator_.slots()[slot_idx];
                if (!slot.active) continue;

                auto& voice = staged.voices_[slot_idx];
                const double amp_val = voice.amp_env.next_sample();
                if (voice.amp_env.is_idle()) {
                    staged.allocator_.mark_idle(slot_idx);
                    continue;
                }
                staged.allocator_.set_amp_level(slot_idx, amp_val);

                const double filt_env_val = voice.filter_env.next_sample();
                const double lfo_val = voice.lfo.next_sample();
                const double lfo_depth_scale = 1.0 + slot.aftertouch * cfg.aftertouch_lfo_depth;

                const double pitch_mod_semi = slot.pitch_bend_semitones
                    + lfo_val * cfg.lfo_pitch_depth_semitones * lfo_depth_scale;
                const double f1 = detail::midi_note_to_hz(slot.note, pitch_mod_semi, staged.sample_rate_hz_);
                const double f2 = detail::midi_note_to_hz(
                    slot.note, pitch_mod_semi + cfg.osc2_detune_semitones, staged.sample_rate_hz_);

                const double duty1 = detail::clamp_d(
                    cfg.osc1_duty_cycle + lfo_val * cfg.lfo_pwm_depth,
                    MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);
                const double duty2 = detail::clamp_d(
                    cfg.osc2_duty_cycle + lfo_val * cfg.lfo_pwm_depth,
                    MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);

                auto o1 = voice.osc1.render_frame_modulated(f1, duty1);
                auto o2 = voice.osc2.render_frame_modulated(f2, duty2);

                const double osc_l = cfg.osc1_level * o1.first + cfg.osc2_level * o2.first;
                const double osc_r = cfg.osc1_level * o1.second + cfg.osc2_level * o2.second;

                const double octaves = filt_env_val * cfg.filter_env_depth_octaves
                    + slot.cc74 * cfg.cc74_cutoff_octaves
                    + slot.aftertouch * cfg.aftertouch_cutoff_octaves
                    + lfo_val * cfg.lfo_cutoff_depth_octaves * lfo_depth_scale
                    + cfg.filter_key_track * ((static_cast<double>(slot.note) - 60.0) / 12.0);
                double eff_cutoff = cfg.filter_cutoff_hz;
                if (detail::d_isfinite(octaves)) {
                    const double pow_v = std::pow(2.0, detail::clamp_d(octaves, -16.0, 16.0));
                    eff_cutoff = detail::clamp_d(cfg.filter_cutoff_hz * pow_v,
                                                 MIN_CUTOFF_HZ, max_cutoff);
                }

                double flt_l = 0.0;
                double flt_r = 0.0;
                if (cfg.filter_kind == FilterKind::ZdfSvf) {
                    voice.svf_l.set_cutoff_clamped(eff_cutoff);
                    voice.svf_r.set_cutoff_clamped(eff_cutoff);
                    flt_l = voice.svf_l.process_sample(osc_l);
                    flt_r = voice.svf_r.process_sample(osc_r);
                } else {
                    voice.ladder_l.set_cutoff_clamped(eff_cutoff);
                    voice.ladder_r.set_cutoff_clamped(eff_cutoff);
                    flt_l = voice.ladder_l.process_sample(osc_l);
                    flt_r = voice.ladder_r.process_sample(osc_r);
                }

                const double voice_gain = amp_val * slot.velocity;
                mix_l += flt_l * voice_gain;
                mix_r += flt_r * voice_gain;
            }

            out_l.push_back(flush_denormal(mix_l * cfg.master_gain));
            out_r.push_back(flush_denormal(mix_r * cfg.master_gain));
        }

        *this = std::move(staged);
        std::copy(out_l.begin(), out_l.end(), left);
        std::copy(out_r.begin(), out_r.end(), right);
        detail::secure_zero_vec(out_l);
        detail::secure_zero_vec(out_r);
    }

    void render_block(std::vector<double>& left, std::vector<double>& right) {
        if (left.size() != right.size()) {
            detail::fail(Error::ShapeMismatch, "left/right", "stereo buffer size mismatch");
        }
        render_block(left.data(), right.data(), left.size());
    }

private:
    static SubtractiveSynthConfig validate_synth_config(SubtractiveSynthConfig cfg, double sr) {
        validate_voices(cfg.max_voices);
        validate_steal_policy(cfg.steal_policy);
        validate_osc_waveform(cfg.osc1_waveform);
        validate_osc_waveform(cfg.osc2_waveform);
        validate_filter_kind(cfg.filter_kind);
        validate_filter_mode(cfg.filter_mode);
        validate_lfo_waveform(cfg.lfo_config.waveform);
        validate_range("osc1_duty_cycle", cfg.osc1_duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);
        validate_unit("osc1_level", cfg.osc1_level);
        validate_range("osc2_duty_cycle", cfg.osc2_duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);
        validate_range("osc2_detune_semitones", cfg.osc2_detune_semitones,
                       -MAX_OSC_DETUNE_SEMITONES, MAX_OSC_DETUNE_SEMITONES);
        validate_unit("osc2_level", cfg.osc2_level);
        validate_unison(cfg.unison_voices);
        validate_range("unison_detune_cents", cfg.unison_detune_cents, 0.0, MAX_DETUNE_CENTS);
        validate_unit("unison_stereo_spread", cfg.unison_stereo_spread);
        validate_filter_cutoff(cfg.filter_cutoff_hz, sr);
        const double max_res = (cfg.filter_kind == FilterKind::ZdfSvf)
            ? MAX_SVF_RESONANCE
            : MAX_LADDER_RESONANCE;
        validate_range("filter_resonance", cfg.filter_resonance, 0.0, max_res);
        validate_range("filter_drive", cfg.filter_drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
        validate_range("filter_env_depth_octaves", cfg.filter_env_depth_octaves,
                       -MAX_ENV_DEPTH_OCTAVES, MAX_ENV_DEPTH_OCTAVES);
        validate_unit("filter_key_track", cfg.filter_key_track);
        validate_range("amp_adsr.attack_seconds", cfg.amp_adsr.attack_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_range("amp_adsr.decay_seconds", cfg.amp_adsr.decay_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_unit("amp_adsr.sustain_level", cfg.amp_adsr.sustain_level);
        validate_range("amp_adsr.release_seconds", cfg.amp_adsr.release_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_range("filter_adsr.attack_seconds", cfg.filter_adsr.attack_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_range("filter_adsr.decay_seconds", cfg.filter_adsr.decay_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_unit("filter_adsr.sustain_level", cfg.filter_adsr.sustain_level);
        validate_range("filter_adsr.release_seconds", cfg.filter_adsr.release_seconds, 0.0, MAX_ADSR_SECONDS);
        validate_range("lfo_config.rate_hz", cfg.lfo_config.rate_hz, 0.0, MAX_LFO_RATE_HZ);
        validate_range("lfo_pitch_depth_semitones", cfg.lfo_pitch_depth_semitones,
                       -MAX_OSC_DETUNE_SEMITONES, MAX_OSC_DETUNE_SEMITONES);
        validate_range("lfo_cutoff_depth_octaves", cfg.lfo_cutoff_depth_octaves,
                       -MAX_ENV_DEPTH_OCTAVES, MAX_ENV_DEPTH_OCTAVES);
        validate_range("lfo_pwm_depth", cfg.lfo_pwm_depth, 0.0, 0.45);
        validate_range("cc74_cutoff_octaves", cfg.cc74_cutoff_octaves,
                       -MAX_ENV_DEPTH_OCTAVES, MAX_ENV_DEPTH_OCTAVES);
        validate_range("aftertouch_cutoff_octaves", cfg.aftertouch_cutoff_octaves,
                       -MAX_ENV_DEPTH_OCTAVES, MAX_ENV_DEPTH_OCTAVES);
        validate_unit("aftertouch_lfo_depth", cfg.aftertouch_lfo_depth);
        validate_range("master_gain", cfg.master_gain, 0.0, MAX_MASTER_GAIN);

        cfg.osc1_duty_cycle = detail::canon_zero(cfg.osc1_duty_cycle);
        cfg.osc1_level = detail::canon_zero(cfg.osc1_level);
        cfg.osc2_duty_cycle = detail::canon_zero(cfg.osc2_duty_cycle);
        cfg.osc2_detune_semitones = detail::canon_zero(cfg.osc2_detune_semitones);
        cfg.osc2_level = detail::canon_zero(cfg.osc2_level);
        cfg.unison_detune_cents = detail::canon_zero(cfg.unison_detune_cents);
        cfg.unison_stereo_spread = detail::canon_zero(cfg.unison_stereo_spread);
        cfg.filter_cutoff_hz = detail::canon_zero(cfg.filter_cutoff_hz);
        cfg.filter_resonance = detail::canon_zero(cfg.filter_resonance);
        cfg.filter_drive = detail::canon_zero(cfg.filter_drive);
        cfg.filter_env_depth_octaves = detail::canon_zero(cfg.filter_env_depth_octaves);
        cfg.filter_key_track = detail::canon_zero(cfg.filter_key_track);
        cfg.amp_adsr.attack_seconds = detail::canon_zero(cfg.amp_adsr.attack_seconds);
        cfg.amp_adsr.decay_seconds = detail::canon_zero(cfg.amp_adsr.decay_seconds);
        cfg.amp_adsr.sustain_level = detail::canon_zero(cfg.amp_adsr.sustain_level);
        cfg.amp_adsr.release_seconds = detail::canon_zero(cfg.amp_adsr.release_seconds);
        cfg.filter_adsr.attack_seconds = detail::canon_zero(cfg.filter_adsr.attack_seconds);
        cfg.filter_adsr.decay_seconds = detail::canon_zero(cfg.filter_adsr.decay_seconds);
        cfg.filter_adsr.sustain_level = detail::canon_zero(cfg.filter_adsr.sustain_level);
        cfg.filter_adsr.release_seconds = detail::canon_zero(cfg.filter_adsr.release_seconds);
        cfg.lfo_config.rate_hz = detail::canon_zero(cfg.lfo_config.rate_hz);
        cfg.lfo_pitch_depth_semitones = detail::canon_zero(cfg.lfo_pitch_depth_semitones);
        cfg.lfo_cutoff_depth_octaves = detail::canon_zero(cfg.lfo_cutoff_depth_octaves);
        cfg.lfo_pwm_depth = detail::canon_zero(cfg.lfo_pwm_depth);
        cfg.cc74_cutoff_octaves = detail::canon_zero(cfg.cc74_cutoff_octaves);
        cfg.aftertouch_cutoff_octaves = detail::canon_zero(cfg.aftertouch_cutoff_octaves);
        cfg.aftertouch_lfo_depth = detail::canon_zero(cfg.aftertouch_lfo_depth);
        cfg.master_gain = detail::canon_zero(cfg.master_gain);
        return cfg;
    }

    double sample_rate_hz_;
    SubtractiveSynthConfig config_;
    VoiceAllocator allocator_;
    std::vector<detail::SynthVoice> voices_;
};

} // namespace synth_subtractive
} // namespace ca

#endif // CA_SYNTH_SUBTRACTIVE_HPP

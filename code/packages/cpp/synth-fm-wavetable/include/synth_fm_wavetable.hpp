// synth_fm_wavetable.hpp — SYN02 6-Operator FM/PM & Mip-Mapped Wavetable Synth (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::synth_fm_wavetable`, matching the Rust `synth-fm-wavetable`
// (`SYN02`) specification and Warrant contract:
// - 6-operator DX7-style FM/PM engine (`FmVoice`, `FmPatchConfig`, `FmRouting`)
// - Load-time FFT-derived band-limited mip-mapped wavetable engine
//   (`WavetableBank`, `WavetableVoiceState`, `WavetableConfig`)
// - 5-stage DX-style / ADSR operator envelopes (`OperatorEnvelope`) & LFO (`Lfo`)
// - 64-voice polyphonic allocator (`VoiceAllocator`) with MPE channel isolation
// - Transactional, zero-audio-thread-allocation `FmWavetableSynth::render_block`
//
// Hardened for Zero-CVE & Family-1:
// - Direct <cfloat>, <cstddef>, <cstdint> includes; zero <cmath>, zero regex, zero recursion.
// - Pre-flight pointer, enum domain, capacity, and uintptr_t overlap checks BEFORE scans.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization.
// - Checked std::size_t arithmetic (CWE-190 / CWE-400), <= FLT_MAX narrowing helper (CWE-681).
// - Volatile zero-on-free (`volatile unsigned char*`) in noexcept Rule-of-5 destructors.
// - Strict transactional error atomicity on every `render_block` call.
#ifndef CA_SYNTH_FM_WAVETABLE_HPP
#define CA_SYNTH_FM_WAVETABLE_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <optional>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace synth_fm_wavetable {

// ================================================================== //
// SYN02 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr double MIN_SAMPLE_RATE_HZ       = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ       = 384000.0;
inline constexpr std::size_t MAX_VOICES          = 64u;
inline constexpr std::size_t NUM_OPERATORS       = 6u;
inline constexpr std::uint8_t MAX_DX7_ALGORITHMS = 32u;
inline constexpr double MAX_MOD_INDEX            = 16.0;
inline constexpr double MAX_FEEDBACK             = 1.0;
inline constexpr double MAX_OP_RATIO             = 64.0;
inline constexpr double MAX_OP_FIXED_HZ          = 190000.0;
inline constexpr double MAX_DETUNE_CENTS         = 1200.0;
inline constexpr std::size_t MAX_FRAMES          = 64u;
inline constexpr std::size_t MIN_FRAME_LEN       = 64u;
inline constexpr std::size_t DEFAULT_FRAME_LEN   = 2048u;
inline constexpr std::size_t MAX_FRAME_LEN       = 4096u;
inline constexpr double MAX_WAVETABLE_SAMPLE     = 16.0;
inline constexpr std::size_t MAX_BLOCK_SAMPLES   = 4096u;
inline constexpr std::size_t MAX_UNISON          = 8u;
inline constexpr double MAX_UNISON_DETUNE_CENTS  = 100.0;
inline constexpr double MAX_WAVEFOLD_DRIVE       = 16.0;
inline constexpr double MAX_PITCH_BEND_SEMITONES = 96.0;
inline constexpr double MAX_ENV_SECONDS          = 120.0;
inline constexpr double MAX_LFO_HZ               = 200.0;
inline constexpr double MAX_MASTER_GAIN          = 2.0;
inline constexpr double SUBNORMAL_THRESHOLD      = 1.0e-30;

// ================================================================== //
// Error Taxonomy                                                     //
// ================================================================== //

enum class Error {
    InvalidSampleRate,
    InvalidAlgorithm,
    InvalidParameter,
    InvalidWavetable,
    InvalidBlockSize,
    InvalidVoiceCount,
    NonFiniteInput,
    NonFiniteOutput,
    OutOfRange,
    NullPointer,
    CheckedOverflow
};

class SynthError : public std::exception {
public:
    explicit SynthError(Error code, const char* field = "",
                        const char* msg = "synth_fm_wavetable error") noexcept
        : code_(code), field_(field ? field : ""), msg_(msg ? msg : "synth_fm_wavetable error") {}

    Error code() const noexcept { return code_; }
    const char* field() const noexcept { return field_; }
    const char* what() const noexcept override { return msg_; }

private:
    Error code_;
    const char* field_;
    const char* msg_;
};

// ================================================================== //
// Pure ISO C++17 IEEE-754 Math & Hygiene Helpers                     //
// ================================================================== //

namespace detail {

inline constexpr double SYN_PI    = 3.14159265358979323846264338327950288;
inline constexpr double SYN_TAU   = 6.28318530717958647692528676655900577;
inline constexpr double SYN_PIO2  = 1.57079632679489661923132169163975144;
inline constexpr double SYN_PIO4  = 0.78539816339744830961566084581987572;
inline constexpr double SYN_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double SYN_LN2   = 0.69314718055994530941723212145817657;
inline constexpr double SYN_SQRT2 = 1.41421356237309504880168872420969808;

[[noreturn]] inline void fail(Error e, const char* field, const char* msg) {
    throw SynthError(e, field, msg);
}

inline bool checked_mul(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > (SIZE_MAX / a)) return false;
    out = a * b;
    return true;
}

inline void secure_zero_bytes(void* ptr, std::size_t byte_len) noexcept {
    volatile unsigned char* vp = static_cast<volatile unsigned char*>(ptr);
    if (vp == nullptr) return;
    for (std::size_t i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

template <typename T>
inline void volatile_zero_pod(T& obj) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "volatile_zero_pod requires trivially copyable type");
    secure_zero_bytes(&obj, sizeof(T));
}

template <typename T>
inline void secure_zero_pod_vec(std::vector<T>& v) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "secure_zero_pod_vec requires trivially copyable element");
    if (!v.empty()) {
        std::size_t bytes = 0u;
        if (checked_mul(v.size(), sizeof(T), bytes)) {
            secure_zero_bytes(v.data(), bytes);
        }
    }
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline bool f_isfinite(float x) noexcept {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

inline double d_abs(double x) noexcept {
    return x < 0.0 ? -x : x;
}

inline float f_abs(float x) noexcept {
    return x < 0.0f ? -x : x;
}

inline double d_canon_zero(double x) noexcept {
    return x == 0.0 ? 0.0 : x;
}

inline double d_clamp(double x, double lo, double hi) noexcept {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

inline double d_floor(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (d_abs(x) >= 4503599627370496.0) return x;
    double t = static_cast<double>(static_cast<std::int64_t>(x));
    return (x < t) ? (t - 1.0) : t;
}

inline double d_round(double x) noexcept {
    if (!d_isfinite(x)) return x;
    double ax = d_abs(x);
    if (ax >= 4503599627370496.0) return x;
    double fl = d_floor(ax);
    double frac = ax - fl;
    double r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return (x < 0.0) ? -r : r;
}

inline double d_rem_euclid(double x, double m) noexcept {
    if (!d_isfinite(x) || !d_isfinite(m) || m <= 0.0) return 0.0;
    if (d_abs(x / m) >= 4503599627370496.0) return 0.0;
    double q = d_floor(x / m);
    double r = x - q * m;
    if (r < 0.0) r += m;
    if (r >= m) r -= m;
    if (r < 0.0 || r >= m) r = 0.0;
    return d_canon_zero(r);
}

inline void d_sincos(double x, double& sin_out, double& cos_out) noexcept {
    constexpr double PIO2_HI = 1.57079632673412561417;
    constexpr double PIO2_LO = 6.07710050650619224932e-11;
    if (!d_isfinite(x) || d_abs(x) > 9.0e15) {
        sin_out = 0.0;
        cos_out = 1.0;
        return;
    }
    if (d_abs(x) > 1.0e6) {
        std::int64_t turns = static_cast<std::int64_t>(x / SYN_TAU);
        x -= static_cast<double>(turns) * SYN_TAU;
    }
    double q_raw = x * SYN_INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    if (r > SYN_PIO2) {
        r -= SYN_PIO2;
        q += 1;
    } else if (r < -SYN_PIO2) {
        r += SYN_PIO2;
        q -= 1;
    }
    double z = r * r;

    double s = 1.0 / 355687428096000.0;
    s = -1.0 / 1307674368000.0 + z * s;
    s =  1.0 / 6227020800.0 + z * s;
    s = -1.0 / 39916800.0 + z * s;
    s =  1.0 / 362880.0 + z * s;
    s = -1.0 / 5040.0 + z * s;
    s =  1.0 / 120.0 + z * s;
    s = -1.0 / 6.0 + z * s;
    s = r + r * z * s;

    double c = -1.0 / 6402373705728000.0;
    c =  1.0 / 20922789888000.0 + z * c;
    c = -1.0 / 87178291200.0 + z * c;
    c =  1.0 / 479001600.0 + z * c;
    c = -1.0 / 3628800.0 + z * c;
    c =  1.0 / 40320.0 + z * c;
    c = -1.0 / 720.0 + z * c;
    c =  1.0 / 24.0 + z * c;
    c = 1.0 - 0.5 * z + z * z * c;

    int quad = static_cast<int>(q & 3);
    if (quad < 0) quad += 4;
    switch (quad) {
        case 0:  sin_out = s;  cos_out = c;  break;
        case 1:  sin_out = c;  cos_out = -s; break;
        case 2:  sin_out = -s; cos_out = -c; break;
        default: sin_out = -c; cos_out = s;  break;
    }
}

inline double d_sin(double x) noexcept {
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    return s;
}

inline double d_cos(double x) noexcept {
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    return c;
}

inline double pow2i(int k) noexcept {
    double result = 1.0;
    double base = k < 0 ? 0.5 : 2.0;
    unsigned int n = k < 0 ? static_cast<unsigned int>(-(k + 1)) + 1u : static_cast<unsigned int>(k);
    while (n > 0u) {
        if ((n & 1u) != 0u) result *= base;
        n >>= 1u;
        if (n > 0u) base *= base;
    }
    return result;
}

inline double d_exp(double x) noexcept {
    constexpr double INV_LN2 = 1.44269504088896340736;
    constexpr double C1 = 0.693359375;
    constexpr double C2 = -2.1219444005469058277e-4;
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 1.0;
    if (x < -745.13321910194) return 0.0;
    if (x > 709.782712893384) return DBL_MAX;
    double kf = x * INV_LN2;
    int k = static_cast<int>(kf >= 0.0 ? (kf + 0.5) : (kf - 0.5));
    double r = (x - static_cast<double>(k) * C1) - static_cast<double>(k) * C2;
    double term = 1.0, sum = 1.0;
    for (int i = 1; i <= 20; ++i) {
        term *= r / static_cast<double>(i);
        sum += term;
    }
    if (k >= 1024) {
        double v = (sum * pow2i(1023)) * 2.0;
        return d_isfinite(v) ? v : DBL_MAX;
    }
    return sum * pow2i(k);
}

inline double d_pow2(double x) noexcept {
    if (!d_isfinite(x)) return 0.0;
    if (x < -1022.0) return 0.0;
    if (x > 1023.0) return DBL_MAX;
    int k = static_cast<int>(d_round(x));
    double f = x - static_cast<double>(k);
    return d_exp(f * SYN_LN2) * pow2i(k);
}

inline double d_tanh(double x) noexcept {
    if (!d_isfinite(x)) return x > 0.0 ? 1.0 : -1.0;
    double ax = d_abs(x);
    double t = 0.0;
    if (ax < 1.0e-4) {
        double x2 = ax * ax;
        t = ax * (1.0 - x2 * (1.0 / 3.0 - x2 * (2.0 / 15.0 - x2 * (17.0 / 315.0))));
    } else if (ax >= 20.0) {
        t = 1.0;
    } else {
        double em2 = d_exp(-2.0 * ax);
        t = (1.0 - em2) / (1.0 + em2);
    }
    return x < 0.0 ? -t : t;
}

inline bool is_power_of_two(std::size_t n) noexcept {
    return n != 0u && (n & (n - 1u)) == 0u;
}

inline std::size_t popcount_u8(std::uint8_t x) noexcept {
    std::size_t c = 0u;
    for (std::size_t i = 0u; i < 8u; ++i) {
        if ((x & static_cast<std::uint8_t>(1u << i)) != 0u) ++c;
    }
    return c;
}

} // namespace detail

// ================================================================== //
// Public Validation, FTZ, Math, PRNG & Warrant Helpers               //
// ================================================================== //

inline double flush_denormal(double x) noexcept {
    if (!detail::d_isfinite(x) || detail::d_abs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline double flush_coeff(double x) noexcept {
    if (!detail::d_isfinite(x) || x <= 0.0 || x < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

namespace detail {
inline double canon_stored(double x) noexcept {
    return d_canon_zero(flush_denormal(x));
}
} // namespace detail

inline double validate_sample_rate(double sample_rate_hz) {
    if (!detail::d_isfinite(sample_rate_hz) ||
        sample_rate_hz < MIN_SAMPLE_RATE_HZ ||
        sample_rate_hz > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::InvalidSampleRate, "sample_rate_hz",
                     "sample rate must be finite within [8000.0, 384000.0] Hz");
    }
    return sample_rate_hz;
}

inline double validate_finite(const char* field, double value) {
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, field, "non-finite input");
    }
    return value;
}

inline double validate_range(const char* field, double value, double min_val, double max_val) {
    validate_finite(field, value);
    if (value < min_val || value > max_val) {
        detail::fail(Error::InvalidParameter, field, "parameter out of range");
    }
    return value;
}

inline double validate_unit(const char* field, double value) {
    return validate_range(field, value, 0.0, 1.0);
}

inline double validate_bipolar(const char* field, double value) {
    return validate_range(field, value, -1.0, 1.0);
}

inline double validate_positive_bounded(const char* field, double value,
                                        double min_val, double max_val) {
    validate_finite(field, value);
    if (value <= 0.0 || value < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::InvalidParameter, field, "positive parameter must be >= 1e-30");
    }
    if (value < min_val || value > max_val) {
        detail::fail(Error::InvalidParameter, field, "parameter out of range");
    }
    return value;
}

inline float narrow_f32(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "narrow_f32", "non-finite input");
    }
    if (detail::d_abs(x) > static_cast<double>(FLT_MAX)) {
        detail::fail(Error::OutOfRange, "narrow_f32", "value exceeds FLT_MAX");
    }
    float f = static_cast<float>(x);
    if (!detail::f_isfinite(f)) {
        detail::fail(Error::NonFiniteOutput, "narrow_f32", "non-finite float32 output");
    }
    if (f == 0.0f || detail::f_abs(f) < FLT_MIN) {
        return 0.0f;
    }
    return f;
}

inline double midi_note_to_hz(std::uint8_t note, double bend_semitones) noexcept {
    double clamped_bend = detail::d_isfinite(bend_semitones)
        ? detail::d_clamp(bend_semitones, -MAX_PITCH_BEND_SEMITONES, MAX_PITCH_BEND_SEMITONES)
        : 0.0;
    std::uint8_t n = note > 127u ? 127u : note;
    double semitone_offset = (static_cast<double>(n) - 69.0) + clamped_bend;
    return 440.0 * detail::d_pow2(semitone_offset / 12.0);
}

inline double convex_mix(double a, double b, double t) noexcept {
    double tc = detail::d_isfinite(t) ? detail::d_clamp(t, 0.0, 1.0) : 0.0;
    return flush_denormal((1.0 - tc) * a + tc * b);
}

inline double safe_tanh(double x) noexcept {
    if (!detail::d_isfinite(x)) {
        if (x != x) return 0.0;
        return x > 0.0 ? 1.0 : -1.0;
    }
    if (x > 20.0) return 1.0;
    if (x < -20.0) return -1.0;
    return flush_denormal(detail::d_tanh(x));
}

class SplitMix64 {
public:
    explicit constexpr SplitMix64(std::uint64_t seed) noexcept : state_(seed) {}

    std::uint64_t next_u64() noexcept {
        state_ += UINT64_C(0x9e3779b97f4a7c15);
        std::uint64_t z = state_;
        z = (z ^ (z >> 30u)) * UINT64_C(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27u)) * UINT64_C(0x94d049bb133111eb);
        return z ^ (z >> 31u);
    }

    double next_unit_f64() noexcept {
        std::uint64_t bits = next_u64() >> 11u;
        return static_cast<double>(bits) * (1.0 / 9007199254740992.0);
    }

    double next_bipolar_f64() noexcept {
        return 2.0 * next_unit_f64() - 1.0;
    }

private:
    std::uint64_t state_;
};

// Warrant mirror operations
inline bool warrant_validate_sample_rate(std::uint64_t rate_hz) {
    if (rate_hz >= UINT64_C(8000) && rate_hz <= UINT64_C(384000)) return true;
    detail::fail(Error::InvalidSampleRate, "rate_hz", "invalid sample rate");
}

inline bool warrant_validate_algorithm(std::uint64_t alg) {
    if (alg >= UINT64_C(1) && alg <= static_cast<std::uint64_t>(MAX_DX7_ALGORITHMS)) return true;
    detail::fail(Error::InvalidAlgorithm, "alg", "invalid algorithm");
}

inline bool warrant_validate_voice_count(std::uint64_t voices) {
    if (voices >= UINT64_C(1) && voices <= static_cast<std::uint64_t>(MAX_VOICES)) return true;
    detail::fail(Error::InvalidVoiceCount, "voices", "invalid voice count");
}

inline bool warrant_validate_block_len(std::uint64_t frames) {
    if (frames >= UINT64_C(1) && frames <= static_cast<std::uint64_t>(MAX_BLOCK_SAMPLES)) return true;
    detail::fail(Error::InvalidBlockSize, "frames", "invalid block length");
}

inline bool warrant_validate_wavetable_dims(std::uint64_t num_frames, std::uint64_t frame_len) {
    if (num_frames >= UINT64_C(1) && num_frames <= static_cast<std::uint64_t>(MAX_FRAMES) &&
        frame_len >= static_cast<std::uint64_t>(MIN_FRAME_LEN) &&
        frame_len <= static_cast<std::uint64_t>(MAX_FRAME_LEN)) {
        return true;
    }
    detail::fail(Error::InvalidWavetable, "wavetable_dims", "wavetable dimensions out of bounds");
}

inline bool warrant_validate_midi_event(std::uint64_t ch, std::uint64_t note, std::uint64_t vel_bps) {
    if (ch > UINT64_C(15)) detail::fail(Error::OutOfRange, "midi_channel", "channel out of range");
    if (note > UINT64_C(127)) detail::fail(Error::OutOfRange, "midi_note", "note out of range");
    if (vel_bps > UINT64_C(10000)) detail::fail(Error::InvalidParameter, "velocity", "velocity out of range");
    return true;
}

inline constexpr std::int64_t warrant_clamp_feedback_bps(std::int64_t fb_bps) noexcept {
    if (fb_bps > INT64_C(10000)) return INT64_C(10000);
    if (fb_bps < INT64_C(-10000)) return INT64_C(-10000);
    return fb_bps;
}

inline constexpr std::uint64_t warrant_clamp_mod_index_bps(std::uint64_t idx_bps) noexcept {
    return (idx_bps > UINT64_C(160000)) ? UINT64_C(160000) : idx_bps;
}

inline constexpr std::uint64_t warrant_flush_denormal_scaled(std::uint64_t scaled_e30) noexcept {
    return (scaled_e30 < UINT64_C(1)) ? UINT64_C(0) : scaled_e30;
}

// ================================================================== //
// 5-Stage Operator Envelope & Per-Voice LFO                          //
// ================================================================== //

enum class EnvelopeStage {
    Idle,
    Delay,
    Attack,
    Decay1,
    Decay2,
    Sustain,
    Release
};

struct OperatorEnvelopeConfig {
    double delay_seconds   = 0.0;
    double attack_seconds  = 0.005;
    double decay1_seconds  = 0.25;
    double break_level     = 0.7;
    double decay2_seconds  = 0.0;
    double sustain_level   = 0.7;
    double release_seconds = 0.2;

    static constexpr OperatorEnvelopeConfig adsr(double attack_s, double decay_s,
                                                 double sustain_lvl, double release_s) noexcept {
        return OperatorEnvelopeConfig{0.0, attack_s, decay_s, sustain_lvl, 0.0, sustain_lvl, release_s};
    }

    void validate() const {
        validate_range("delay_seconds", delay_seconds, 0.0, MAX_ENV_SECONDS);
        validate_range("attack_seconds", attack_seconds, 0.0, MAX_ENV_SECONDS);
        validate_range("decay1_seconds", decay1_seconds, 0.0, MAX_ENV_SECONDS);
        validate_unit("break_level", break_level);
        validate_range("decay2_seconds", decay2_seconds, 0.0, MAX_ENV_SECONDS);
        validate_unit("sustain_level", sustain_level);
        validate_range("release_seconds", release_seconds, 0.0, MAX_ENV_SECONDS);
    }

    OperatorEnvelopeConfig canonicalized() const noexcept {
        return OperatorEnvelopeConfig{
            detail::canon_stored(delay_seconds),
            detail::canon_stored(attack_seconds),
            detail::canon_stored(decay1_seconds),
            detail::canon_stored(break_level),
            detail::canon_stored(decay2_seconds),
            detail::canon_stored(sustain_level),
            detail::canon_stored(release_seconds)
        };
    }
};

class OperatorEnvelope {
public:
    OperatorEnvelope(double sample_rate_hz, const OperatorEnvelopeConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)) {
        config.validate();
        config_ = config.canonicalized();
        recompute_steps();
    }

    OperatorEnvelope(const OperatorEnvelope&) = default;
    OperatorEnvelope& operator=(const OperatorEnvelope&) = default;
    OperatorEnvelope(OperatorEnvelope&&) noexcept = default;
    OperatorEnvelope& operator=(OperatorEnvelope&&) noexcept = default;
    ~OperatorEnvelope() noexcept {
        detail::volatile_zero_pod(config_);
        detail::volatile_zero_pod(sample_rate_hz_);
        detail::volatile_zero_pod(rate_scale_);
        detail::volatile_zero_pod(stage_);
        detail::volatile_zero_pod(level_);
        detail::volatile_zero_pod(stage_pos_);
        detail::volatile_zero_pod(stage_start_level_);
        detail::volatile_zero_pod(delay_remaining_);
        detail::volatile_zero_pod(attack_inc_);
        detail::volatile_zero_pod(decay1_inc_);
        detail::volatile_zero_pod(decay2_inc_);
        detail::volatile_zero_pod(release_inc_);
    }

    void set_config(const OperatorEnvelopeConfig& config) {
        config.validate();
        config_ = config.canonicalized();
        recompute_steps();
    }

    void set_sample_rate(double sample_rate_hz) {
        sample_rate_hz_ = validate_sample_rate(sample_rate_hz);
        recompute_steps();
    }

    void trigger(std::uint8_t midi_note, double key_rate_scaling) noexcept {
        double krs = detail::d_isfinite(key_rate_scaling)
            ? detail::d_clamp(key_rate_scaling, 0.0, 1.0)
            : 0.0;
        std::uint8_t n = midi_note > 127u ? 127u : midi_note;
        double note_offset = static_cast<double>(n) - 60.0;
        rate_scale_ = detail::d_clamp(detail::d_pow2(krs * note_offset / 24.0), 0.125, 8.0);
        recompute_steps();

        stage_pos_ = 0.0;
        stage_start_level_ = 0.0;
        level_ = 0.0;
        double delay_samples = (config_.delay_seconds / rate_scale_) * sample_rate_hz_;
        if (detail::d_isfinite(delay_samples) && delay_samples > 1.0) {
            double rounded = detail::d_round(delay_samples);
            delay_remaining_ = (rounded > 1.844674407370955e19)
                ? UINT64_MAX
                : static_cast<std::uint64_t>(rounded);
            stage_ = EnvelopeStage::Delay;
        } else {
            delay_remaining_ = 0u;
            stage_ = EnvelopeStage::Attack;
        }
    }

    void release() noexcept {
        if (stage_ == EnvelopeStage::Idle) return;
        release_inc_ = compute_inc(config_.release_seconds, sample_rate_hz_, rate_scale_);
        if (level_ <= 0.0 || release_inc_ >= 1.0) {
            level_ = 0.0;
            stage_pos_ = 0.0;
            stage_start_level_ = 0.0;
            stage_ = EnvelopeStage::Idle;
        } else {
            stage_start_level_ = level_;
            stage_pos_ = 0.0;
            stage_ = EnvelopeStage::Release;
        }
    }

    void reset() noexcept {
        stage_ = EnvelopeStage::Idle;
        level_ = 0.0;
        stage_pos_ = 0.0;
        stage_start_level_ = 0.0;
        delay_remaining_ = 0u;
    }

    EnvelopeStage stage() const noexcept { return stage_; }
    double current_level() const noexcept { return level_; }
    bool is_active() const noexcept { return stage_ != EnvelopeStage::Idle; }

    double next_sample() noexcept {
        switch (stage_) {
            case EnvelopeStage::Idle:
                level_ = 0.0;
                break;
            case EnvelopeStage::Delay:
                if (delay_remaining_ > 1u) {
                    --delay_remaining_;
                    level_ = 0.0;
                } else {
                    delay_remaining_ = 0u;
                    stage_ = EnvelopeStage::Attack;
                    stage_pos_ = 0.0;
                    stage_start_level_ = 0.0;
                    level_ = 0.0;
                }
                break;
            case EnvelopeStage::Attack:
                stage_pos_ = std::min(stage_pos_ + attack_inc_, 1.0);
                level_ = convex_mix(stage_start_level_, 1.0, stage_pos_);
                if (stage_pos_ >= 1.0) {
                    level_ = 1.0;
                    advance_from_attack();
                }
                break;
            case EnvelopeStage::Decay1:
                stage_pos_ = std::min(stage_pos_ + decay1_inc_, 1.0);
                level_ = convex_mix(1.0, config_.break_level, stage_pos_);
                if (stage_pos_ >= 1.0) {
                    level_ = config_.break_level;
                    advance_from_decay1();
                }
                break;
            case EnvelopeStage::Decay2:
                stage_pos_ = std::min(stage_pos_ + decay2_inc_, 1.0);
                level_ = convex_mix(config_.break_level, config_.sustain_level, stage_pos_);
                if (stage_pos_ >= 1.0) {
                    level_ = config_.sustain_level;
                    stage_pos_ = 0.0;
                    stage_ = EnvelopeStage::Sustain;
                }
                break;
            case EnvelopeStage::Sustain:
                level_ = config_.sustain_level;
                break;
            case EnvelopeStage::Release:
                stage_pos_ = std::min(stage_pos_ + release_inc_, 1.0);
                level_ = convex_mix(stage_start_level_, 0.0, stage_pos_);
                if (stage_pos_ >= 1.0) {
                    level_ = 0.0;
                    stage_pos_ = 0.0;
                    stage_start_level_ = 0.0;
                    stage_ = EnvelopeStage::Idle;
                }
                break;
        }
        level_ = detail::d_clamp(flush_denormal(level_), 0.0, 1.0);
        return level_;
    }

private:
    static double compute_inc(double duration_seconds, double sr, double rate_scale) noexcept {
        double samples = (duration_seconds / rate_scale) * sr;
        if (!detail::d_isfinite(samples) || samples <= 1.0) return 1.0;
        return std::max(flush_coeff(1.0 / samples), SUBNORMAL_THRESHOLD);
    }

    void recompute_steps() noexcept {
        attack_inc_  = compute_inc(config_.attack_seconds, sample_rate_hz_, rate_scale_);
        decay1_inc_  = compute_inc(config_.decay1_seconds, sample_rate_hz_, rate_scale_);
        decay2_inc_  = compute_inc(config_.decay2_seconds, sample_rate_hz_, rate_scale_);
        release_inc_ = compute_inc(config_.release_seconds, sample_rate_hz_, rate_scale_);
    }

    void advance_from_attack() noexcept {
        stage_pos_ = 0.0;
        stage_start_level_ = 1.0;
        if (decay1_inc_ >= 1.0) {
            advance_from_decay1();
        } else {
            stage_ = EnvelopeStage::Decay1;
        }
    }

    void advance_from_decay1() noexcept {
        stage_pos_ = 0.0;
        stage_start_level_ = config_.break_level;
        if (decay2_inc_ >= 1.0) {
            stage_ = EnvelopeStage::Sustain;
        } else {
            stage_ = EnvelopeStage::Decay2;
        }
    }

    OperatorEnvelopeConfig config_{};
    double sample_rate_hz_ = 48000.0;
    double rate_scale_ = 1.0;
    EnvelopeStage stage_ = EnvelopeStage::Idle;
    double level_ = 0.0;
    double stage_pos_ = 0.0;
    double stage_start_level_ = 0.0;
    std::uint64_t delay_remaining_ = 0u;
    double attack_inc_ = 1.0;
    double decay1_inc_ = 1.0;
    double decay2_inc_ = 1.0;
    double release_inc_ = 1.0;
};

enum class LfoWaveform {
    Sine,
    Triangle,
    Saw,
    Square
};

struct LfoConfig {
    LfoWaveform waveform = LfoWaveform::Sine;
    double rate_hz       = 4.5;
    double initial_phase = 0.0;

    void validate() const {
        if (waveform != LfoWaveform::Sine && waveform != LfoWaveform::Triangle &&
            waveform != LfoWaveform::Saw && waveform != LfoWaveform::Square) {
            detail::fail(Error::InvalidParameter, "lfo_waveform", "invalid LFO waveform");
        }
        validate_range("lfo_rate_hz", rate_hz, 0.0, MAX_LFO_HZ);
        validate_unit("lfo_initial_phase", initial_phase);
    }

    LfoConfig canonicalized() const noexcept {
        return LfoConfig{
            waveform,
            detail::canon_stored(rate_hz),
            detail::canon_stored(initial_phase)
        };
    }
};

class Lfo {
public:
    Lfo(double sample_rate_hz, const LfoConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)) {
        config.validate();
        config_ = config.canonicalized();
        phase_ = detail::d_rem_euclid(config_.initial_phase, 1.0);
        recompute_inc();
    }

    Lfo(const Lfo&) = default;
    Lfo& operator=(const Lfo&) = default;
    Lfo(Lfo&&) noexcept = default;
    Lfo& operator=(Lfo&&) noexcept = default;
    ~Lfo() noexcept {
        detail::volatile_zero_pod(config_);
        detail::volatile_zero_pod(sample_rate_hz_);
        detail::volatile_zero_pod(phase_);
        detail::volatile_zero_pod(phase_inc_);
    }

    void set_config(const LfoConfig& config) {
        config.validate();
        config_ = config.canonicalized();
        recompute_inc();
    }

    void set_sample_rate(double sample_rate_hz) {
        sample_rate_hz_ = validate_sample_rate(sample_rate_hz);
        recompute_inc();
    }

    void trigger() noexcept {
        phase_ = detail::d_rem_euclid(config_.initial_phase, 1.0);
    }

    double next_sample() noexcept {
        double p = phase_;
        double out = 0.0;
        switch (config_.waveform) {
            case LfoWaveform::Sine:
                out = detail::d_sin(p * detail::SYN_TAU);
                break;
            case LfoWaveform::Triangle:
                if (p < 0.25) out = 4.0 * p;
                else if (p < 0.75) out = 2.0 - 4.0 * p;
                else out = 4.0 * p - 4.0;
                break;
            case LfoWaveform::Saw:
                out = 2.0 * p - 1.0;
                break;
            case LfoWaveform::Square:
                out = (p < 0.5) ? 1.0 : -1.0;
                break;
        }
        double next = detail::d_rem_euclid(phase_ + phase_inc_, 1.0);
        phase_ = detail::d_isfinite(next) ? next : 0.0;
        return flush_denormal(out);
    }

private:
    void recompute_inc() noexcept {
        if (config_.rate_hz <= 0.0 || config_.rate_hz >= 0.495 * sample_rate_hz_) {
            phase_inc_ = 0.0;
        } else {
            phase_inc_ = config_.rate_hz / sample_rate_hz_;
        }
    }

    LfoConfig config_{};
    double sample_rate_hz_ = 48000.0;
    double phase_ = 0.0;
    double phase_inc_ = 0.0;
};

// ================================================================== //
// 6-Operator FM / PM Engine                                          //
// ================================================================== //

struct FreqMode {
    enum class Kind { Ratio, FixedHz };
    Kind kind = Kind::Ratio;
    double value = 1.0;

    static constexpr FreqMode ratio(double r) noexcept { return FreqMode{Kind::Ratio, r}; }
    static constexpr FreqMode fixed_hz(double hz) noexcept { return FreqMode{Kind::FixedHz, hz}; }

    void validate() const {
        if (kind == Kind::Ratio) {
            validate_range("op_ratio", value, 0.0, MAX_OP_RATIO);
        } else if (kind == Kind::FixedHz) {
            validate_range("op_fixed_hz", value, 0.0, MAX_OP_FIXED_HZ);
        } else {
            detail::fail(Error::InvalidParameter, "freq_mode", "invalid freq_mode kind");
        }
    }
};

struct FmOperatorConfig {
    FreqMode freq_mode = FreqMode::ratio(1.0);
    double detune_cents = 0.0;
    double level = 1.0;
    double mod_index = 2.5;
    double velocity_sensitivity = 0.5;
    double key_rate_scaling = 0.25;
    OperatorEnvelopeConfig envelope{};

    void validate() const {
        freq_mode.validate();
        validate_range("detune_cents", detune_cents, -MAX_DETUNE_CENTS, MAX_DETUNE_CENTS);
        validate_unit("op_level", level);
        validate_range("mod_index", mod_index, 0.0, MAX_MOD_INDEX);
        validate_unit("velocity_sensitivity", velocity_sensitivity);
        validate_unit("key_rate_scaling", key_rate_scaling);
        envelope.validate();
    }

    FmOperatorConfig canonicalized() const noexcept {
        return FmOperatorConfig{
            FreqMode{freq_mode.kind, detail::canon_stored(freq_mode.value)},
            detail::canon_stored(detune_cents),
            detail::canon_stored(level),
            detail::canon_stored(mod_index),
            detail::canon_stored(velocity_sensitivity),
            detail::canon_stored(key_rate_scaling),
            envelope.canonicalized()
        };
    }
};

struct CustomFmRouting {
    std::array<std::array<double, NUM_OPERATORS>, NUM_OPERATORS> matrix{};
    std::array<double, NUM_OPERATORS> carrier_weights{1.0, 0.0, 0.0, 0.0, 0.0, 0.0};
    std::array<double, NUM_OPERATORS> feedback{};

    static CustomFmRouting make_default() noexcept {
        CustomFmRouting c;
        c.matrix[0][1] = 2.5;
        return c;
    }

    void validate() const {
        for (std::size_t dst = 0u; dst < NUM_OPERATORS; ++dst) {
            for (std::size_t src = 0u; src < NUM_OPERATORS; ++src) {
                validate_range(dst != src ? "custom_mod_matrix" : "custom_mod_diag",
                               matrix[dst][src], -MAX_MOD_INDEX, MAX_MOD_INDEX);
            }
        }
        for (double cw : carrier_weights) validate_unit("carrier_weight", cw);
        for (double fb : feedback) validate_bipolar("custom_feedback", fb);
    }

    CustomFmRouting canonicalized() const noexcept {
        CustomFmRouting out;
        for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
            for (std::size_t j = 0u; j < NUM_OPERATORS; ++j) {
                out.matrix[i][j] = detail::canon_stored(matrix[i][j]);
            }
            out.carrier_weights[i] = detail::canon_stored(carrier_weights[i]);
            out.feedback[i] = detail::canon_stored(feedback[i]);
        }
        return out;
    }
};

struct FmRouting {
    enum class Kind { Dx7, Custom };
    Kind kind = Kind::Dx7;
    std::uint8_t dx7_algorithm = 1u;
    CustomFmRouting custom = CustomFmRouting::make_default();

    static FmRouting dx7(std::uint8_t id) noexcept {
        FmRouting r;
        r.kind = Kind::Dx7;
        r.dx7_algorithm = id;
        return r;
    }

    static FmRouting from_custom(const CustomFmRouting& c) noexcept {
        FmRouting r;
        r.kind = Kind::Custom;
        r.custom = c;
        return r;
    }

    void validate() const {
        if (kind == Kind::Dx7) {
            if (dx7_algorithm < 1u || dx7_algorithm > MAX_DX7_ALGORITHMS) {
                detail::fail(Error::InvalidAlgorithm, "dx7_algorithm",
                             "DX7 algorithm ID must be in 1..=32");
            }
        } else if (kind == Kind::Custom) {
            custom.validate();
        } else {
            detail::fail(Error::InvalidAlgorithm, "routing", "invalid FM routing kind");
        }
    }
};

struct FmPatchConfig {
    FmRouting routing = FmRouting::dx7(1u);
    double feedback = 0.2;
    std::array<FmOperatorConfig, NUM_OPERATORS> operators = default_operators();

    static std::array<FmOperatorConfig, NUM_OPERATORS> default_operators() noexcept {
        std::array<FmOperatorConfig, NUM_OPERATORS> ops{};
        ops[0].level = 0.9;
        ops[1].freq_mode = FreqMode::ratio(1.0);
        ops[1].mod_index = 2.2;
        ops[1].envelope = OperatorEnvelopeConfig::adsr(0.002, 0.35, 0.2, 0.25);

        ops[2].level = 0.7;
        ops[3].freq_mode = FreqMode::ratio(2.0);
        ops[3].mod_index = 1.8;
        ops[3].envelope = OperatorEnvelopeConfig::adsr(0.002, 0.2, 0.1, 0.2);

        ops[4].freq_mode = FreqMode::ratio(3.0);
        ops[4].level = 0.5;
        ops[4].mod_index = 1.2;

        ops[5].freq_mode = FreqMode::ratio(7.0);
        ops[5].level = 0.4;
        ops[5].mod_index = 1.0;
        return ops;
    }

    void validate() const {
        routing.validate();
        validate_range("fm_feedback", feedback, -MAX_FEEDBACK, MAX_FEEDBACK);
        for (const auto& op : operators) op.validate();
    }

    FmPatchConfig canonicalized() const noexcept {
        FmPatchConfig out;
        out.routing.kind = routing.kind;
        if (routing.kind == FmRouting::Kind::Dx7) {
            out.routing.dx7_algorithm = routing.dx7_algorithm;
            out.routing.custom.matrix = {};
            out.routing.custom.carrier_weights = {};
            out.routing.custom.feedback = {};
        } else if (routing.kind == FmRouting::Kind::Custom) {
            out.routing.dx7_algorithm = 1u;
            out.routing.custom = routing.custom.canonicalized();
        } else {
            out.routing.dx7_algorithm = 1u;
            out.routing.custom.matrix = {};
            out.routing.custom.carrier_weights = {};
            out.routing.custom.feedback = {};
        }
        out.feedback = detail::canon_stored(feedback);
        for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
            out.operators[i] = operators[i].canonicalized();
        }
        return out;
    }
};

struct Dx7Topology {
    std::uint8_t carriers_mask;
    std::array<std::uint8_t, NUM_OPERATORS> mod_masks;
    std::size_t feedback_op;
};

inline constexpr std::array<Dx7Topology, MAX_DX7_ALGORITHMS> DX7_TOPOLOGIES = {{
    { 0x05u, {{ 0x02u, 0x00u, 0x08u, 0x10u, 0x20u, 0x00u }}, 5u },
    { 0x05u, {{ 0x02u, 0x00u, 0x08u, 0x10u, 0x20u, 0x00u }}, 1u },
    { 0x09u, {{ 0x02u, 0x04u, 0x00u, 0x10u, 0x20u, 0x00u }}, 5u },
    { 0x09u, {{ 0x02u, 0x04u, 0x00u, 0x10u, 0x20u, 0x00u }}, 3u },
    { 0x15u, {{ 0x02u, 0x00u, 0x08u, 0x00u, 0x20u, 0x00u }}, 5u },
    { 0x15u, {{ 0x02u, 0x00u, 0x08u, 0x00u, 0x20u, 0x00u }}, 4u },
    { 0x05u, {{ 0x02u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }}, 5u },
    { 0x05u, {{ 0x02u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }}, 3u },
    { 0x05u, {{ 0x02u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }}, 1u },
    { 0x09u, {{ 0x02u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }}, 2u },
    { 0x09u, {{ 0x02u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }}, 5u },
    { 0x05u, {{ 0x02u, 0x00u, 0x38u, 0x00u, 0x00u, 0x00u }}, 1u },
    { 0x05u, {{ 0x02u, 0x00u, 0x38u, 0x00u, 0x00u, 0x00u }}, 5u },
    { 0x05u, {{ 0x02u, 0x00u, 0x08u, 0x30u, 0x00u, 0x00u }}, 5u },
    { 0x05u, {{ 0x02u, 0x00u, 0x08u, 0x30u, 0x00u, 0x00u }}, 1u },
    { 0x01u, {{ 0x06u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }}, 5u },
    { 0x01u, {{ 0x06u, 0x00u, 0x18u, 0x00u, 0x20u, 0x00u }}, 1u },
    { 0x01u, {{ 0x06u, 0x00u, 0x08u, 0x10u, 0x20u, 0x00u }}, 2u },
    { 0x19u, {{ 0x02u, 0x04u, 0x00u, 0x20u, 0x20u, 0x00u }}, 5u },
    { 0x0Bu, {{ 0x04u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }}, 2u },
    { 0x1Bu, {{ 0x04u, 0x04u, 0x00u, 0x20u, 0x20u, 0x00u }}, 2u },
    { 0x1Du, {{ 0x02u, 0x00u, 0x20u, 0x20u, 0x20u, 0x00u }}, 5u },
    { 0x1Bu, {{ 0x00u, 0x04u, 0x00u, 0x20u, 0x20u, 0x00u }}, 5u },
    { 0x1Fu, {{ 0x00u, 0x00u, 0x20u, 0x20u, 0x20u, 0x00u }}, 5u },
    { 0x1Fu, {{ 0x00u, 0x00u, 0x00u, 0x20u, 0x20u, 0x00u }}, 5u },
    { 0x0Bu, {{ 0x00u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }}, 5u },
    { 0x0Bu, {{ 0x00u, 0x04u, 0x00u, 0x30u, 0x00u, 0x00u }}, 2u },
    { 0x25u, {{ 0x02u, 0x00u, 0x08u, 0x10u, 0x00u, 0x00u }}, 4u },
    { 0x17u, {{ 0x00u, 0x00u, 0x08u, 0x00u, 0x20u, 0x00u }}, 5u },
    { 0x27u, {{ 0x00u, 0x00u, 0x08u, 0x10u, 0x00u, 0x00u }}, 4u },
    { 0x1Fu, {{ 0x00u, 0x00u, 0x00u, 0x00u, 0x20u, 0x00u }}, 5u },
    { 0x3Fu, {{ 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u }}, 5u }
}};

inline const Dx7Topology& dx7_topology(std::uint8_t algorithm_id) {
    if (algorithm_id < 1u || algorithm_id > MAX_DX7_ALGORITHMS) {
        detail::fail(Error::InvalidAlgorithm, "algorithm_id",
                     "DX7 algorithm ID must be in 1..=32");
    }
    return DX7_TOPOLOGIES[static_cast<std::size_t>(algorithm_id - 1u)];
}

class FmVoice {
public:
    FmVoice(double sample_rate_hz, const FmPatchConfig& patch)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          operators_(make_operators(sample_rate_hz_, patch)) {}

    FmVoice(const FmVoice&) = default;
    FmVoice& operator=(const FmVoice&) = default;
    FmVoice(FmVoice&&) noexcept = default;
    FmVoice& operator=(FmVoice&&) noexcept = default;
    ~FmVoice() noexcept {
        detail::volatile_zero_pod(sample_rate_hz_);
    }

    void apply_patch(double sample_rate_hz, const FmPatchConfig& patch) {
        double sr = validate_sample_rate(sample_rate_hz);
        patch.validate();
        sample_rate_hz_ = sr;
        for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
            operators_[i].envelope.set_sample_rate(sr);
            operators_[i].envelope.set_config(patch.operators[i].envelope);
        }
    }

    void note_on(std::uint8_t midi_note, const FmPatchConfig& patch) noexcept {
        std::uint8_t note = midi_note > 127u ? 127u : midi_note;
        for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
            operators_[i].phase = 0.0;
            operators_[i].y_prev1 = 0.0;
            operators_[i].y_prev2 = 0.0;
            try {
                operators_[i].envelope.set_config(patch.operators[i].envelope);
            } catch (...) {
            }
            operators_[i].envelope.trigger(note, patch.operators[i].key_rate_scaling);
        }
    }

    void note_off() noexcept {
        for (auto& op : operators_) op.envelope.release();
    }

    void reset() noexcept {
        for (auto& op : operators_) op.reset();
    }

    bool is_active() const noexcept {
        for (const auto& op : operators_) {
            if (op.envelope.is_active()) return true;
        }
        return false;
    }

    double carrier_envelope_level(const FmPatchConfig& patch) const noexcept {
        double peak = 0.0;
        if (patch.routing.kind == FmRouting::Kind::Dx7) {
            std::uint8_t alg = std::clamp<std::uint8_t>(patch.routing.dx7_algorithm, 1u, MAX_DX7_ALGORITHMS);
            const Dx7Topology& topo = DX7_TOPOLOGIES[static_cast<std::size_t>(alg - 1u)];
            for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
                if ((topo.carriers_mask & static_cast<std::uint8_t>(1u << i)) != 0u) {
                    double lvl = operators_[i].envelope.current_level() * patch.operators[i].level;
                    peak = std::max(peak, lvl);
                }
            }
        } else {
            for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
                double cw = detail::d_clamp(patch.routing.custom.carrier_weights[i], 0.0, 1.0);
                if (cw > 0.0) {
                    double lvl = operators_[i].envelope.current_level() * patch.operators[i].level * cw;
                    peak = std::max(peak, lvl);
                }
            }
        }
        return detail::d_clamp(flush_denormal(peak), 0.0, 1.0);
    }

    double process_sample(double note_hz, double velocity, double mod_index_scale,
                          const FmPatchConfig& patch) noexcept {
        double sr = sample_rate_hz_;
        double vel = detail::d_isfinite(velocity) ? detail::d_clamp(velocity, 0.0, 1.0) : 0.0;
        double mod_scale = detail::d_isfinite(mod_index_scale)
            ? detail::d_clamp(mod_index_scale, 0.0, 4.0)
            : 1.0;
        double base_hz = (detail::d_isfinite(note_hz) && note_hz > 0.0) ? note_hz : 0.0;

        std::array<double, NUM_OPERATORS> curr_out{};
        std::array<double, NUM_OPERATORS> op_amps{};

        for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
            const FmOperatorConfig& cfg = patch.operators[i];
            OpState& st = operators_[i];
            double env_lvl = st.envelope.next_sample();
            double vel_scale = (1.0 - cfg.velocity_sensitivity) + cfg.velocity_sensitivity * vel;
            op_amps[i] = flush_denormal(cfg.level * vel_scale * env_lvl);

            double detune_mul = detail::d_pow2(cfg.detune_cents / 1200.0);
            double op_hz = (cfg.freq_mode.kind == FreqMode::Kind::Ratio)
                ? (base_hz * cfg.freq_mode.value * detune_mul)
                : (cfg.freq_mode.value * detune_mul);

            double phase_inc = 0.0;
            if (!detail::d_isfinite(op_hz) || op_hz <= 0.0 || op_hz >= 0.495 * sr) {
                op_amps[i] = 0.0;
            } else {
                phase_inc = detail::SYN_TAU * op_hz / sr;
            }

            double next_phase = detail::d_rem_euclid(st.phase + phase_inc, detail::SYN_TAU);
            st.phase = detail::d_isfinite(next_phase) ? next_phase : 0.0;
        }

        if (patch.routing.kind == FmRouting::Kind::Dx7) {
            std::uint8_t alg = std::clamp<std::uint8_t>(patch.routing.dx7_algorithm, 1u, MAX_DX7_ALGORITHMS);
            const Dx7Topology& topo = DX7_TOPOLOGIES[static_cast<std::size_t>(alg - 1u)];
            double fb_clamped = detail::d_clamp(patch.feedback, -MAX_FEEDBACK, MAX_FEEDBACK);

            for (std::size_t i = NUM_OPERATORS; i-- > 0u; ) {
                double mod_sum = 0.0;
                if (i == topo.feedback_op && fb_clamped != 0.0) {
                    double avg = 0.5 * (operators_[i].y_prev1 + operators_[i].y_prev2);
                    mod_sum += fb_clamped * avg;
                }
                std::uint8_t mask = topo.mod_masks[i];
                for (std::size_t j = 0u; j < NUM_OPERATORS; ++j) {
                    if ((mask & static_cast<std::uint8_t>(1u << j)) != 0u) {
                        double idx_j = detail::d_clamp(patch.operators[j].mod_index * mod_scale,
                                                       0.0, MAX_MOD_INDEX);
                        double sig = (j > i) ? curr_out[j] : operators_[j].y_prev1;
                        mod_sum += idx_j * sig;
                    }
                }
                curr_out[i] = (op_amps[i] == 0.0)
                    ? 0.0
                    : flush_denormal(op_amps[i] * detail::d_sin(operators_[i].phase + mod_sum));
            }

            for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
                operators_[i].y_prev2 = operators_[i].y_prev1;
                operators_[i].y_prev1 = curr_out[i];
            }

            double num_carriers = static_cast<double>(std::max<std::size_t>(
                detail::popcount_u8(topo.carriers_mask), 1u));
            double sum = 0.0;
            for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
                if ((topo.carriers_mask & static_cast<std::uint8_t>(1u << i)) != 0u) {
                    sum += curr_out[i];
                }
            }
            return flush_denormal(sum / num_carriers);
        } else {
            const CustomFmRouting& custom = patch.routing.custom;
            for (std::size_t i = NUM_OPERATORS; i-- > 0u; ) {
                double mod_sum = 0.0;
                double fb_i = detail::d_clamp(custom.feedback[i], -MAX_FEEDBACK, MAX_FEEDBACK);
                if (fb_i != 0.0) {
                    double avg = 0.5 * (operators_[i].y_prev1 + operators_[i].y_prev2);
                    mod_sum += fb_i * avg;
                }
                for (std::size_t j = 0u; j < NUM_OPERATORS; ++j) {
                    if (j == i) continue;
                    double w = detail::d_clamp(custom.matrix[i][j] * mod_scale,
                                               -MAX_MOD_INDEX, MAX_MOD_INDEX);
                    if (w != 0.0) {
                        double sig = (j > i) ? curr_out[j] : operators_[j].y_prev1;
                        mod_sum += w * sig;
                    }
                }
                curr_out[i] = (op_amps[i] == 0.0)
                    ? 0.0
                    : flush_denormal(op_amps[i] * detail::d_sin(operators_[i].phase + mod_sum));
            }

            double weight_sum = 0.0;
            double out_sum = 0.0;
            for (std::size_t i = 0u; i < NUM_OPERATORS; ++i) {
                operators_[i].y_prev2 = operators_[i].y_prev1;
                operators_[i].y_prev1 = curr_out[i];
                double cw = detail::d_clamp(custom.carrier_weights[i], 0.0, 1.0);
                if (cw > 0.0) {
                    weight_sum += cw;
                    out_sum += cw * curr_out[i];
                }
            }
            if (weight_sum <= 0.0) return 0.0;
            return flush_denormal(out_sum / std::max(weight_sum, 1.0));
        }
    }

private:
    struct OpState {
        double phase = 0.0;
        double y_prev1 = 0.0;
        double y_prev2 = 0.0;
        OperatorEnvelope envelope;

        OpState(double sr, const FmOperatorConfig& cfg) : envelope(sr, cfg.envelope) {}
        OpState(const OpState&) = default;
        OpState& operator=(const OpState&) = default;
        OpState(OpState&&) noexcept = default;
        OpState& operator=(OpState&&) noexcept = default;
        ~OpState() noexcept {
            detail::volatile_zero_pod(phase);
            detail::volatile_zero_pod(y_prev1);
            detail::volatile_zero_pod(y_prev2);
        }

        void reset() noexcept {
            phase = 0.0;
            y_prev1 = 0.0;
            y_prev2 = 0.0;
            envelope.reset();
        }
    };

    static std::array<OpState, NUM_OPERATORS> make_operators(double sr, const FmPatchConfig& p) {
        p.validate();
        return {{
            OpState(sr, p.operators[0]),
            OpState(sr, p.operators[1]),
            OpState(sr, p.operators[2]),
            OpState(sr, p.operators[3]),
            OpState(sr, p.operators[4]),
            OpState(sr, p.operators[5])
        }};
    }

    double sample_rate_hz_ = 48000.0;
    std::array<OpState, NUM_OPERATORS> operators_;
};

// ================================================================== //
// Band-Limited Mip-Mapped Wavetable Engine                           //
// ================================================================== //

enum class SampleInterpolation {
    Linear,
    CubicHermite
};

namespace detail {

inline void fft_radix2(std::vector<double>& re, std::vector<double>& im, bool inverse) noexcept {
    std::size_t n = re.size();
    std::size_t j = 0u;
    for (std::size_t i = 1u; i < n; ++i) {
        std::size_t bit = n >> 1u;
        while ((j & bit) != 0u) {
            j ^= bit;
            bit >>= 1u;
        }
        j ^= bit;
        if (i < j) {
            std::swap(re[i], re[j]);
            std::swap(im[i], im[j]);
        }
    }

    double sign = inverse ? 1.0 : -1.0;
    for (std::size_t len = 2u; len <= n; len <<= 1u) {
        std::size_t half = len >> 1u;
        double angle = sign * SYN_TAU / static_cast<double>(len);
        double wlen_re = 1.0;
        double wlen_im = 0.0;
        d_sincos(angle, wlen_im, wlen_re);

        for (std::size_t start = 0u; start < n; start += len) {
            double w_re = 1.0;
            double w_im = 0.0;
            for (std::size_t k = 0u; k < half; ++k) {
                std::size_t u_idx = start + k;
                std::size_t v_idx = u_idx + half;
                double u_re = re[u_idx];
                double u_im = im[u_idx];
                double v_re = re[v_idx] * w_re - im[v_idx] * w_im;
                double v_im = re[v_idx] * w_im + im[v_idx] * w_re;

                re[u_idx] = u_re + v_re;
                im[u_idx] = u_im + v_im;
                re[v_idx] = u_re - v_re;
                im[v_idx] = u_im - v_im;

                double next_w_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
            }
        }
    }

    if (inverse) {
        double inv_n = 1.0 / static_cast<double>(n);
        for (std::size_t i = 0u; i < n; ++i) {
            re[i] *= inv_n;
            im[i] *= inv_n;
        }
    }
}

} // namespace detail

class WavetableBank {
public:
    static WavetableBank from_frames(const std::vector<std::vector<double>>& frames) {
        std::size_t num_frames = frames.size();
        if (num_frames == 0u || num_frames > MAX_FRAMES) {
            detail::fail(Error::InvalidWavetable, "num_frames", "frame count must be in 1..=64");
        }
        std::size_t frame_len = frames[0].size();
        if (frame_len < MIN_FRAME_LEN || frame_len > MAX_FRAME_LEN ||
            !detail::is_power_of_two(frame_len)) {
            detail::fail(Error::InvalidWavetable, "frame_len",
                         "frame_len must be a power of two in 64..=4096");
        }
        for (const auto& frame : frames) {
            if (frame.size() != frame_len) {
                detail::fail(Error::InvalidWavetable, "frame_len",
                             "all wavetable frames must have identical length");
            }
        }
        for (const auto& frame : frames) {
            for (double s : frame) {
                if (!detail::d_isfinite(s)) {
                    detail::fail(Error::NonFiniteInput, "wavetable_sample",
                                 "non-finite wavetable sample");
                }
                if (detail::d_abs(s) > MAX_WAVETABLE_SAMPLE) {
                    detail::fail(Error::InvalidWavetable, "wavetable_sample",
                                 "wavetable sample magnitude exceeds MAX_WAVETABLE_SAMPLE");
                }
            }
        }

        std::vector<std::size_t> mip_k_max;
        std::size_t k = frame_len / 2u;
        while (k >= 1u) {
            mip_k_max.push_back(k);
            if (k == 1u) break;
            k >>= 1u;
        }
        std::size_t num_levels = mip_k_max.size();
        std::size_t nf_fl = 0u;
        std::size_t total_samples = 0u;
        if (!detail::checked_mul(num_levels, num_frames, nf_fl) ||
            !detail::checked_mul(nf_fl, frame_len, total_samples)) {
            detail::fail(Error::CheckedOverflow, "mip_tables", "wavetable storage overflow");
        }

        std::vector<double> mip_tables(total_samples, 0.0);
        std::vector<double> base_re(frame_len, 0.0);
        std::vector<double> base_im(frame_len, 0.0);
        std::vector<double> work_re(frame_len, 0.0);
        std::vector<double> work_im(frame_len, 0.0);

        struct ZeroGuard {
            std::vector<double>& a;
            std::vector<double>& b;
            std::vector<double>& c;
            std::vector<double>& d;
            ~ZeroGuard() noexcept {
                detail::secure_zero_pod_vec(a);
                detail::secure_zero_pod_vec(b);
                detail::secure_zero_pod_vec(c);
                detail::secure_zero_pod_vec(d);
            }
        } guard{base_re, base_im, work_re, work_im};

        for (std::size_t frame_idx = 0u; frame_idx < num_frames; ++frame_idx) {
            for (std::size_t i = 0u; i < frame_len; ++i) {
                base_re[i] = flush_denormal(frames[frame_idx][i]);
                base_im[i] = 0.0;
            }
            detail::fft_radix2(base_re, base_im, false);

            for (std::size_t lvl_idx = 0u; lvl_idx < num_levels; ++lvl_idx) {
                std::size_t k_max = mip_k_max[lvl_idx];
                std::size_t taper_start = (k_max >= 8u) ? ((k_max * 7u) / 8u) : (k_max + 1u);
                std::fill(work_re.begin(), work_re.end(), 0.0);
                std::fill(work_im.begin(), work_im.end(), 0.0);

                work_re[0] = base_re[0];
                work_im[0] = base_im[0];

                for (std::size_t bin = 1u; bin <= k_max; ++bin) {
                    double gain = 1.0;
                    if (bin >= frame_len / 2u) {
                        gain = (lvl_idx == 0u) ? 1.0 : 0.0;
                    } else if (bin >= taper_start) {
                        double span = static_cast<double>(k_max - taper_start + 1u);
                        double pos = static_cast<double>(bin - taper_start) / span;
                        gain = 0.5 * (1.0 + detail::d_cos(detail::SYN_PI * pos));
                    }
                    work_re[bin] = base_re[bin] * gain;
                    work_im[bin] = base_im[bin] * gain;
                    std::size_t mirror = frame_len - bin;
                    if (mirror != bin) {
                        work_re[mirror] = base_re[mirror] * gain;
                        work_im[mirror] = base_im[mirror] * gain;
                    }
                }

                detail::fft_radix2(work_re, work_im, true);
                std::size_t offset = (lvl_idx * num_frames + frame_idx) * frame_len;
                for (std::size_t i = 0u; i < frame_len; ++i) {
                    if (!detail::d_isfinite(work_re[i]) || !detail::d_isfinite(work_im[i])) {
                        detail::secure_zero_pod_vec(mip_tables);
                        detail::fail(Error::NonFiniteOutput, "ifft", "non-finite IFFT output");
                    }
                    mip_tables[offset + i] = flush_denormal(work_re[i]);
                }
            }
        }

        return WavetableBank(num_frames, frame_len, std::move(mip_k_max), std::move(mip_tables));
    }

    static WavetableBank basic_shapes(std::size_t frame_len = DEFAULT_FRAME_LEN) {
        if (frame_len < MIN_FRAME_LEN || frame_len > MAX_FRAME_LEN ||
            !detail::is_power_of_two(frame_len)) {
            detail::fail(Error::InvalidWavetable, "frame_len",
                         "frame_len must be a power of two in 64..=4096");
        }
        double n = static_cast<double>(frame_len);
        std::vector<double> sine(frame_len, 0.0);
        std::vector<double> tri(frame_len, 0.0);
        std::vector<double> saw(frame_len, 0.0);
        std::vector<double> square(frame_len, 0.0);
        for (std::size_t i = 0u; i < frame_len; ++i) {
            double p = static_cast<double>(i) / n;
            sine[i] = detail::d_sin(p * detail::SYN_TAU);
            if (p < 0.25) tri[i] = 4.0 * p;
            else if (p < 0.75) tri[i] = 2.0 - 4.0 * p;
            else tri[i] = 4.0 * p - 4.0;
            saw[i] = 2.0 * p - 1.0;
            square[i] = (p < 0.5) ? 1.0 : -1.0;
        }
        return from_frames({std::move(sine), std::move(tri), std::move(saw), std::move(square)});
    }

    static WavetableBank pwm_sweep(std::size_t num_frames, std::size_t frame_len) {
        if (num_frames == 0u || num_frames > MAX_FRAMES) {
            detail::fail(Error::InvalidWavetable, "num_frames", "frame count must be in 1..=64");
        }
        if (frame_len < MIN_FRAME_LEN || frame_len > MAX_FRAME_LEN ||
            !detail::is_power_of_two(frame_len)) {
            detail::fail(Error::InvalidWavetable, "frame_len",
                         "frame_len must be a power of two in 64..=4096");
        }
        std::vector<std::vector<double>> frames;
        frames.reserve(num_frames);
        for (std::size_t f = 0u; f < num_frames; ++f) {
            double t = (num_frames == 1u) ? 0.0 : (static_cast<double>(f) / static_cast<double>(num_frames - 1u));
            double duty = 0.5 - 0.45 * t;
            std::vector<double> frame(frame_len, 0.0);
            for (std::size_t i = 0u; i < frame_len; ++i) {
                double p = static_cast<double>(i) / static_cast<double>(frame_len);
                frame[i] = (p < duty) ? 1.0 : -1.0;
            }
            frames.push_back(std::move(frame));
        }
        return from_frames(frames);
    }

    static WavetableBank harmonic_morph(std::size_t num_frames, std::size_t frame_len) {
        if (num_frames == 0u || num_frames > MAX_FRAMES) {
            detail::fail(Error::InvalidWavetable, "num_frames", "frame count must be in 1..=64");
        }
        if (frame_len < MIN_FRAME_LEN || frame_len > MAX_FRAME_LEN ||
            !detail::is_power_of_two(frame_len)) {
            detail::fail(Error::InvalidWavetable, "frame_len",
                         "frame_len must be a power of two in 64..=4096");
        }
        std::size_t max_h = std::min<std::size_t>(frame_len / 4u, 32u);
        std::vector<std::vector<double>> frames;
        frames.reserve(num_frames);
        for (std::size_t f = 0u; f < num_frames; ++f) {
            double morph = (num_frames == 1u) ? 0.0 : (static_cast<double>(f) / static_cast<double>(num_frames - 1u));
            double active_h = 1.0 + morph * static_cast<double>(max_h - 1u);
            std::vector<double> frame(frame_len, 0.0);
            double norm = 0.0;
            for (std::size_t h = 1u; h <= max_h; ++h) {
                double weight = detail::d_clamp(active_h + 1.0 - static_cast<double>(h), 0.0, 1.0) /
                                static_cast<double>(h);
                if (weight > 0.0) {
                    norm += weight;
                    for (std::size_t i = 0u; i < frame_len; ++i) {
                        double p = static_cast<double>(i) / static_cast<double>(frame_len);
                        frame[i] += weight * detail::d_sin(detail::SYN_TAU * static_cast<double>(h) * p);
                    }
                }
            }
            if (norm > 0.0) {
                for (double& s : frame) s /= norm;
            }
            frames.push_back(std::move(frame));
        }
        return from_frames(frames);
    }

    WavetableBank(const WavetableBank&) = default;
    WavetableBank& operator=(const WavetableBank&) = default;
    WavetableBank(WavetableBank&&) noexcept = default;
    WavetableBank& operator=(WavetableBank&&) noexcept = default;
    ~WavetableBank() noexcept {
        detail::secure_zero_pod_vec(mip_tables_);
        detail::secure_zero_pod_vec(mip_k_max_);
    }

    std::size_t num_frames() const noexcept { return num_frames_; }
    std::size_t frame_len() const noexcept { return frame_len_; }
    std::size_t num_levels() const noexcept { return num_levels_; }

    std::optional<std::size_t> level_max_harmonic(std::size_t level) const noexcept {
        if (level >= mip_k_max_.size()) return std::nullopt;
        return mip_k_max_[level];
    }

    double read_mip_sample(std::size_t level, std::size_t frame_idx, std::size_t sample_idx) const noexcept {
        if (num_levels_ == 0u || num_frames_ == 0u || frame_len_ == 0u) return 0.0;
        std::size_t lvl = std::min(level, num_levels_ - 1u);
        std::size_t frm = std::min(frame_idx, num_frames_ - 1u);
        std::size_t idx = sample_idx & frame_mask_;
        return mip_tables_[(lvl * num_frames_ + frm) * frame_len_ + idx];
    }

    double sample_bandlimited(double wt_pos, double phase, double freq_hz,
                              double sample_rate_hz, SampleInterpolation interp) const noexcept {
        if (num_levels_ == 0u || num_frames_ == 0u) return 0.0;
        if (!detail::d_isfinite(freq_hz) || !detail::d_isfinite(sample_rate_hz) ||
            freq_hz <= 0.0 || sample_rate_hz <= 0.0 || freq_hz >= 0.495 * sample_rate_hz) {
            return 0.0;
        }
        double nyquist_k = std::max(0.49 * sample_rate_hz / freq_hz, 1.0);
        std::size_t chosen_lvl = num_levels_ - 1u;
        for (std::size_t lvl_idx = 0u; lvl_idx < num_levels_; ++lvl_idx) {
            if (static_cast<double>(mip_k_max_[lvl_idx]) <= nyquist_k) {
                chosen_lvl = lvl_idx;
                break;
            }
        }
        double wt_clamped = detail::d_isfinite(wt_pos) ? detail::d_clamp(wt_pos, 0.0, 1.0) : 0.0;
        double f_pos = wt_clamped * static_cast<double>(num_frames_ - 1u);
        std::size_t f0 = static_cast<std::size_t>(detail::d_floor(f_pos));
        std::size_t f1 = std::min(f0 + 1u, num_frames_ - 1u);
        double f_frac = f_pos - static_cast<double>(f0);

        auto eval_level = [&](std::size_t lvl) noexcept -> double {
            double s0 = sample_frame_phase(lvl, f0, phase, interp);
            if (f1 == f0 || f_frac == 0.0) return s0;
            double s1 = sample_frame_phase(lvl, f1, phase, interp);
            return convex_mix(s0, s1, f_frac);
        };

        double s_fine = eval_level(chosen_lvl);
        if (chosen_lvl + 1u < num_levels_) {
            double k_lvl = static_cast<double>(mip_k_max_[chosen_lvl]);
            double alpha = detail::d_clamp(nyquist_k / k_lvl - 1.0, 0.0, 1.0);
            double s_coarse = eval_level(chosen_lvl + 1u);
            return convex_mix(s_coarse, s_fine, alpha);
        }
        return s_fine;
    }

private:
    WavetableBank(std::size_t num_frames, std::size_t frame_len,
                  std::vector<std::size_t>&& mip_k_max, std::vector<double>&& mip_tables) noexcept
        : num_frames_(num_frames),
          frame_len_(frame_len),
          frame_mask_(frame_len - 1u),
          num_levels_(mip_k_max.size()),
          mip_k_max_(std::move(mip_k_max)),
          mip_tables_(std::move(mip_tables)) {}

    double sample_frame_phase(std::size_t level, std::size_t frame_idx,
                              double phase, SampleInterpolation interp) const noexcept {
        double pos = detail::d_rem_euclid(phase, 1.0) * static_cast<double>(frame_len_);
        double fl = detail::d_floor(pos);
        std::size_t i0 = static_cast<std::size_t>(fl) & frame_mask_;
        double t = pos - fl;
        std::size_t base = (level * num_frames_ + frame_idx) * frame_len_;

        if (interp == SampleInterpolation::Linear) {
            std::size_t i1 = (i0 + 1u) & frame_mask_;
            return convex_mix(mip_tables_[base + i0], mip_tables_[base + i1], t);
        } else {
            std::size_t im1 = (i0 + frame_len_ - 1u) & frame_mask_;
            std::size_t i1 = (i0 + 1u) & frame_mask_;
            std::size_t i2 = (i0 + 2u) & frame_mask_;
            double ym1 = mip_tables_[base + im1];
            double y0 = mip_tables_[base + i0];
            double y1 = mip_tables_[base + i1];
            double y2 = mip_tables_[base + i2];
            double c0 = y0;
            double c1 = 0.5 * (y1 - ym1);
            double c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
            double c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
            return flush_denormal(((c3 * t + c2) * t + c1) * t + c0);
        }
    }

    std::size_t num_frames_ = 0u;
    std::size_t frame_len_ = 0u;
    std::size_t frame_mask_ = 0u;
    std::size_t num_levels_ = 0u;
    std::vector<std::size_t> mip_k_max_;
    std::vector<double> mip_tables_;
};

struct WavetableConfig {
    double wt_pos = 0.35;
    SampleInterpolation interpolation = SampleInterpolation::CubicHermite;
    std::size_t unison_voices = 1u;
    double unison_detune_cents = 12.0;
    double stereo_spread = 0.5;
    double phase_distortion = 0.0;
    double wavefold_drive = 1.0;
    double wavefold_mix = 0.0;
    double spectral_tilt = 0.0;

    void validate() const {
        if (interpolation != SampleInterpolation::Linear &&
            interpolation != SampleInterpolation::CubicHermite) {
            detail::fail(Error::InvalidParameter, "interpolation", "invalid interpolation mode");
        }
        validate_unit("wt_pos", wt_pos);
        if (unison_voices == 0u || unison_voices > MAX_UNISON) {
            detail::fail(Error::InvalidParameter, "unison_voices", "unison_voices must be in 1..=8");
        }
        validate_range("unison_detune_cents", unison_detune_cents, 0.0, MAX_UNISON_DETUNE_CENTS);
        validate_unit("stereo_spread", stereo_spread);
        validate_unit("phase_distortion", phase_distortion);
        validate_range("wavefold_drive", wavefold_drive, 1.0, MAX_WAVEFOLD_DRIVE);
        validate_unit("wavefold_mix", wavefold_mix);
        validate_bipolar("spectral_tilt", spectral_tilt);
    }

    WavetableConfig canonicalized() const noexcept {
        return WavetableConfig{
            detail::canon_stored(wt_pos),
            interpolation,
            unison_voices,
            detail::canon_stored(unison_detune_cents),
            detail::canon_stored(stereo_spread),
            detail::canon_stored(phase_distortion),
            detail::canon_stored(wavefold_drive),
            detail::canon_stored(wavefold_mix),
            detail::canon_stored(spectral_tilt)
        };
    }
};

inline double warp_phase_distortion(double phase, double pd_amount) noexcept {
    double p_rem = detail::d_isfinite(phase) ? detail::d_rem_euclid(phase, 1.0) : 0.0;
    double p = (detail::d_isfinite(p_rem) && p_rem != 0.0) ? p_rem : 0.0;
    double pd = detail::d_isfinite(pd_amount) ? detail::d_clamp(pd_amount, 0.0, 1.0) : 0.0;
    if (pd == 0.0) return flush_denormal(p);
    double pivot = 0.5 - 0.45 * pd;
    double out = (p < pivot)
        ? (0.5 * (p / pivot))
        : (0.5 + 0.5 * ((p - pivot) / (1.0 - pivot)));
    return flush_denormal(out);
}

inline double apply_wavefolder(double x, double drive, double mix) noexcept {
    double xc = detail::d_isfinite(x) ? detail::d_clamp(x, -4.0, 4.0) : 0.0;
    double m = detail::d_isfinite(mix) ? detail::d_clamp(mix, 0.0, 1.0) : 0.0;
    if (m == 0.0) return flush_denormal(xc);
    double d = detail::d_isfinite(drive) ? detail::d_clamp(drive, 1.0, MAX_WAVEFOLD_DRIVE) : 1.0;
    double folded = detail::d_sin(xc * d * detail::SYN_PIO2);
    return convex_mix(xc, folded, m);
}

class WavetableVoiceState {
public:
    explicit WavetableVoiceState(double sample_rate_hz)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          tilt_alpha_(compute_tilt_alpha(sample_rate_hz_)) {}

    WavetableVoiceState(const WavetableVoiceState&) = default;
    WavetableVoiceState& operator=(const WavetableVoiceState&) = default;
    WavetableVoiceState(WavetableVoiceState&&) noexcept = default;
    WavetableVoiceState& operator=(WavetableVoiceState&&) noexcept = default;
    ~WavetableVoiceState() noexcept {
        detail::volatile_zero_pod(sample_rate_hz_);
        detail::volatile_zero_pod(phases_);
        detail::volatile_zero_pod(tilt_lp_l_);
        detail::volatile_zero_pod(tilt_lp_r_);
        detail::volatile_zero_pod(tilt_alpha_);
    }

    void set_sample_rate(double sample_rate_hz) {
        sample_rate_hz_ = validate_sample_rate(sample_rate_hz);
        tilt_alpha_ = compute_tilt_alpha(sample_rate_hz_);
    }

    void note_on(std::size_t unison_voices) noexcept {
        std::size_t n = std::clamp<std::size_t>(unison_voices, 1u, MAX_UNISON);
        for (std::size_t i = 0u; i < MAX_UNISON; ++i) {
            phases_[i] = (n == 1u) ? 0.0 : (static_cast<double>(i) / static_cast<double>(n));
        }
        tilt_lp_l_ = 0.0;
        tilt_lp_r_ = 0.0;
    }

    void reset() noexcept {
        phases_.fill(0.0);
        tilt_lp_l_ = 0.0;
        tilt_lp_r_ = 0.0;
    }

    std::pair<double, double> process_sample(const WavetableBank& bank, const WavetableConfig& cfg,
                                             double note_hz, double wt_pos_offset) noexcept {
        double sr = sample_rate_hz_;
        double base_hz = (detail::d_isfinite(note_hz) && note_hz > 0.0) ? note_hz : 0.0;
        std::size_t n_uni = std::clamp<std::size_t>(cfg.unison_voices, 1u, MAX_UNISON);
        double wt_pos = detail::d_clamp(
            cfg.wt_pos + (detail::d_isfinite(wt_pos_offset) ? wt_pos_offset : 0.0), 0.0, 1.0);
        double spread = detail::d_clamp(cfg.stereo_spread, 0.0, 1.0);
        double detune_cents = detail::d_clamp(cfg.unison_detune_cents, 0.0, MAX_UNISON_DETUNE_CENTS);

        double sum_l = 0.0;
        double sum_r = 0.0;

        for (std::size_t u = 0u; u < n_uni; ++u) {
            double norm_offset = (n_uni == 1u)
                ? 0.0
                : (static_cast<double>(u) / static_cast<double>(n_uni - 1u) - 0.5);
            double cents = norm_offset * detune_cents;
            double freq_u = base_hz * detail::d_pow2(cents / 1200.0);

            double phase_u = phases_[u];
            double warped_phase = warp_phase_distortion(phase_u, cfg.phase_distortion);
            double raw = bank.sample_bandlimited(wt_pos, warped_phase, freq_u, sr, cfg.interpolation);
            double shaped = apply_wavefolder(raw, cfg.wavefold_drive, cfg.wavefold_mix);

            double phase_inc = (detail::d_isfinite(freq_u) && freq_u > 0.0 && freq_u < 0.495 * sr)
                ? (freq_u / sr)
                : 0.0;
            double next_p = detail::d_rem_euclid(phase_u + phase_inc, 1.0);
            phases_[u] = detail::d_isfinite(next_p) ? next_p : 0.0;

            double pan = detail::d_clamp(norm_offset * 2.0 * spread, -1.0, 1.0);
            double theta = (pan + 1.0) * detail::SYN_PIO4;
            double gain_l = 1.0;
            double gain_r = 0.0;
            detail::d_sincos(theta, gain_r, gain_l);
            sum_l += shaped * gain_l;
            sum_r += shaped * gain_r;
        }

        double norm_uni = 1.0 / static_cast<double>(n_uni);
        double mono_norm = (n_uni == 1u) ? detail::SYN_SQRT2 : 1.0;
        double pre_l = flush_denormal(sum_l * norm_uni * mono_norm);
        double pre_r = flush_denormal(sum_r * norm_uni * mono_norm);

        double tilt = detail::d_clamp(cfg.spectral_tilt, -1.0, 1.0);
        if (tilt == 0.0) return {pre_l, pre_r};

        double a = tilt_alpha_;
        tilt_lp_l_ = flush_denormal(tilt_lp_l_ + a * (pre_l - tilt_lp_l_));
        tilt_lp_r_ = flush_denormal(tilt_lp_r_ + a * (pre_r - tilt_lp_r_));
        double hp_l = pre_l - tilt_lp_l_;
        double hp_r = pre_r - tilt_lp_r_;
        return {
            flush_denormal(pre_l + tilt * (hp_l - tilt_lp_l_) * 0.5),
            flush_denormal(pre_r + tilt * (hp_r - tilt_lp_r_) * 0.5)
        };
    }

private:
    static double compute_tilt_alpha(double sr) noexcept {
        double w = detail::d_clamp(detail::SYN_TAU * 1000.0 / sr, 1.0e-4, 1.5);
        return detail::d_clamp(1.0 - detail::d_exp(-w), 1.0e-6, 0.999);
    }

    double sample_rate_hz_ = 48000.0;
    std::array<double, MAX_UNISON> phases_{};
    double tilt_lp_l_ = 0.0;
    double tilt_lp_r_ = 0.0;
    double tilt_alpha_ = 0.1;
};

// ================================================================== //
// Polyphonic Voice Allocator with MPE Isolation                      //
// ================================================================== //

enum class StealPolicy {
    Oldest,
    Quietest,
    Lowest,
    Highest
};

enum class VoiceState {
    Idle,
    Active,
    Releasing
};

struct VoiceSlot {
    VoiceState state = VoiceState::Idle;
    std::uint8_t channel = 0u;
    std::uint8_t note = 0u;
    double velocity = 0.0;
    std::uint64_t age = 0u;
    double amp_level = 0.0;
    double pitch_bend_semitones = 0.0;
    double aftertouch = 0.0;
    double cc74 = 0.5;

    bool operator==(const VoiceSlot& o) const noexcept {
        return state == o.state && channel == o.channel && note == o.note &&
               velocity == o.velocity && age == o.age && amp_level == o.amp_level &&
               pitch_bend_semitones == o.pitch_bend_semitones &&
               aftertouch == o.aftertouch && cc74 == o.cc74;
    }
    bool operator!=(const VoiceSlot& o) const noexcept { return !(*this == o); }
};

struct AllocationOutcome {
    std::size_t slot = 0u;
    bool stolen = false;
};

class VoiceAllocator {
public:
    VoiceAllocator(std::size_t max_voices, StealPolicy policy)
        : max_voices_(validate_max_voices(max_voices)),
          policy_(validate_policy(policy)),
          slots_(max_voices_) {
        channel_cc74_.fill(0.5);
    }

    VoiceAllocator(const VoiceAllocator&) = default;
    VoiceAllocator& operator=(const VoiceAllocator&) = default;
    VoiceAllocator(VoiceAllocator&&) noexcept = default;
    VoiceAllocator& operator=(VoiceAllocator&&) noexcept = default;
    ~VoiceAllocator() noexcept {
        detail::secure_zero_pod_vec(slots_);
        detail::volatile_zero_pod(channel_bend_);
        detail::volatile_zero_pod(channel_aftertouch_);
        detail::volatile_zero_pod(channel_cc74_);
        detail::volatile_zero_pod(next_age_);
    }

    void copy_from_existing(const VoiceAllocator& other) {
        max_voices_ = other.max_voices_;
        policy_ = other.policy_;
        next_age_ = other.next_age_;
        channel_bend_ = other.channel_bend_;
        channel_aftertouch_ = other.channel_aftertouch_;
        channel_cc74_ = other.channel_cc74_;
        if (slots_.size() == other.slots_.size()) {
            std::copy(other.slots_.begin(), other.slots_.end(), slots_.begin());
        } else {
            slots_ = other.slots_;
        }
    }

    std::size_t max_voices() const noexcept { return max_voices_; }
    StealPolicy policy() const noexcept { return policy_; }
    void set_policy(StealPolicy policy) { policy_ = validate_policy(policy); }
    const std::vector<VoiceSlot>& slots() const noexcept { return slots_; }

    std::size_t active_count() const noexcept {
        std::size_t count = 0u;
        for (const auto& s : slots_) {
            if (s.state != VoiceState::Idle) ++count;
        }
        return count;
    }

    void reset() noexcept {
        for (auto& s : slots_) s = VoiceSlot{};
        next_age_ = 1u;
        channel_bend_.fill(0.0);
        channel_aftertouch_.fill(0.0);
        channel_cc74_.fill(0.5);
    }

    AllocationOutcome allocate(std::uint8_t channel, std::uint8_t note, double velocity) {
        if (channel > 15u) detail::fail(Error::OutOfRange, "midi_channel", "channel > 15");
        if (note > 127u) detail::fail(Error::OutOfRange, "midi_note", "note > 127");
        double vel = flush_coeff(validate_unit("velocity", velocity));

        for (std::size_t i = 0u; i < max_voices_; ++i) {
            if (slots_[i].state != VoiceState::Idle &&
                slots_[i].channel == channel &&
                slots_[i].note == note) {
                assign_slot(i, channel, note, vel);
                return AllocationOutcome{i, false};
            }
        }
        for (std::size_t i = 0u; i < max_voices_; ++i) {
            if (slots_[i].state == VoiceState::Idle) {
                assign_slot(i, channel, note, vel);
                return AllocationOutcome{i, false};
            }
        }
        bool releasing_exists = false;
        for (const auto& s : slots_) {
            if (s.state == VoiceState::Releasing) {
                releasing_exists = true;
                break;
            }
        }
        std::size_t idx = pick_steal_candidate(releasing_exists);
        assign_slot(idx, channel, note, vel);
        return AllocationOutcome{idx, true};
    }

    std::size_t release_note(std::uint8_t channel, std::uint8_t note) {
        if (channel > 15u) detail::fail(Error::OutOfRange, "midi_channel", "channel > 15");
        if (note > 127u) detail::fail(Error::OutOfRange, "midi_note", "note > 127");
        std::size_t count = 0u;
        for (auto& s : slots_) {
            if (s.state == VoiceState::Active && s.channel == channel && s.note == note) {
                s.state = VoiceState::Releasing;
                ++count;
            }
        }
        return count;
    }

    void set_amp_level(std::size_t slot, double level) {
        if (slot >= max_voices_) detail::fail(Error::OutOfRange, "voice_slot", "slot out of range");
        slots_[slot].amp_level = flush_coeff(validate_unit("amp_level", level));
    }

    void mark_idle(std::size_t slot) {
        if (slot >= max_voices_) detail::fail(Error::OutOfRange, "voice_slot", "slot out of range");
        slots_[slot].state = VoiceState::Idle;
        slots_[slot].amp_level = 0.0;
    }

    void set_channel_pitch_bend(std::uint8_t channel, double semitones) {
        if (channel > 15u) detail::fail(Error::OutOfRange, "midi_channel", "channel > 15");
        double bend = detail::d_canon_zero(flush_denormal(
            validate_range("pitch_bend_semitones", semitones, -MAX_PITCH_BEND_SEMITONES, MAX_PITCH_BEND_SEMITONES)));
        channel_bend_[channel] = bend;
        for (auto& s : slots_) {
            if (s.state != VoiceState::Idle && s.channel == channel) {
                s.pitch_bend_semitones = bend;
            }
        }
    }

    void set_channel_aftertouch(std::uint8_t channel, double value) {
        if (channel > 15u) detail::fail(Error::OutOfRange, "midi_channel", "channel > 15");
        double at = flush_coeff(validate_unit("aftertouch", value));
        channel_aftertouch_[channel] = at;
        for (auto& s : slots_) {
            if (s.state != VoiceState::Idle && s.channel == channel) {
                s.aftertouch = at;
            }
        }
    }

    void set_note_aftertouch(std::uint8_t channel, std::uint8_t note, double value) {
        if (channel > 15u) detail::fail(Error::OutOfRange, "midi_channel", "channel > 15");
        if (note > 127u) detail::fail(Error::OutOfRange, "midi_note", "note > 127");
        double at = flush_coeff(validate_unit("aftertouch", value));
        for (auto& s : slots_) {
            if (s.state != VoiceState::Idle && s.channel == channel && s.note == note) {
                s.aftertouch = at;
            }
        }
    }

    void set_channel_cc74(std::uint8_t channel, double value) {
        if (channel > 15u) detail::fail(Error::OutOfRange, "midi_channel", "channel > 15");
        double cc = flush_coeff(validate_unit("cc74", value));
        channel_cc74_[channel] = cc;
        for (auto& s : slots_) {
            if (s.state != VoiceState::Idle && s.channel == channel) {
                s.cc74 = cc;
            }
        }
    }

private:
    static std::size_t validate_max_voices(std::size_t mv) {
        if (mv == 0u || mv > MAX_VOICES) {
            detail::fail(Error::InvalidVoiceCount, "max_voices", "voice count must be in 1..=64");
        }
        return mv;
    }

    static StealPolicy validate_policy(StealPolicy p) {
        if (p != StealPolicy::Oldest && p != StealPolicy::Quietest &&
            p != StealPolicy::Lowest && p != StealPolicy::Highest) {
            detail::fail(Error::InvalidParameter, "steal_policy", "invalid steal policy");
        }
        return p;
    }

    void assign_slot(std::size_t idx, std::uint8_t channel, std::uint8_t note, double velocity) noexcept {
        std::uint64_t age = next_age_;
        if (next_age_ < UINT64_MAX) ++next_age_;
        slots_[idx] = VoiceSlot{
            VoiceState::Active,
            channel,
            note,
            velocity,
            age,
            velocity,
            channel_bend_[channel],
            channel_aftertouch_[channel],
            channel_cc74_[channel]
        };
    }

    std::size_t pick_steal_candidate(bool prefer_releasing) const noexcept {
        std::size_t best_idx = 0u;
        bool found = false;
        for (std::size_t i = 0u; i < max_voices_; ++i) {
            const VoiceSlot& slot = slots_[i];
            if (prefer_releasing && slot.state != VoiceState::Releasing) continue;
            if (!found) {
                best_idx = i;
                found = true;
                continue;
            }
            const VoiceSlot& best = slots_[best_idx];
            bool better = false;
            switch (policy_) {
                case StealPolicy::Oldest:
                    better = slot.age < best.age;
                    break;
                case StealPolicy::Quietest:
                    better = (slot.amp_level < best.amp_level) ||
                             (slot.amp_level == best.amp_level && slot.age < best.age);
                    break;
                case StealPolicy::Lowest:
                    better = (slot.note < best.note) ||
                             (slot.note == best.note && slot.age < best.age);
                    break;
                case StealPolicy::Highest:
                    better = (slot.note > best.note) ||
                             (slot.note == best.note && slot.age < best.age);
                    break;
            }
            if (better) best_idx = i;
        }
        return best_idx;
    }

    std::size_t max_voices_ = 16u;
    StealPolicy policy_ = StealPolicy::Oldest;
    std::vector<VoiceSlot> slots_;
    std::uint64_t next_age_ = 1u;
    std::array<double, 16> channel_bend_{};
    std::array<double, 16> channel_aftertouch_{};
    std::array<double, 16> channel_cc74_{};
};

// ================================================================== //
// Hybrid Polyphonic Synthesizer                                      //
// ================================================================== //

struct SynthConfig {
    std::size_t max_voices = 16u;
    StealPolicy steal_policy = StealPolicy::Oldest;
    double fm_mix = 0.7;
    double wt_mix = 0.5;
    double master_gain = 0.8;
    bool soft_clip = true;
    FmPatchConfig fm_patch{};
    WavetableConfig wavetable{};
    OperatorEnvelopeConfig amp_envelope = OperatorEnvelopeConfig::adsr(0.005, 0.2, 0.8, 0.25);
    OperatorEnvelopeConfig mod_envelope = OperatorEnvelopeConfig::adsr(0.01, 0.4, 0.2, 0.3);
    LfoConfig lfo{};
    double lfo_to_pitch_semitones = 0.0;
    double lfo_to_wt_pos = 0.0;
    double lfo_to_fm_index = 0.0;
    double mod_env_to_wt_pos = 0.25;
    double mod_env_to_fm_index = 0.0;
    double cc74_to_wt_pos = 0.5;
    double aftertouch_to_fm_index = 0.5;

    void validate() const {
        if (max_voices == 0u || max_voices > MAX_VOICES) {
            detail::fail(Error::InvalidVoiceCount, "max_voices", "voice count must be in 1..=64");
        }
        if (steal_policy != StealPolicy::Oldest && steal_policy != StealPolicy::Quietest &&
            steal_policy != StealPolicy::Lowest && steal_policy != StealPolicy::Highest) {
            detail::fail(Error::InvalidParameter, "steal_policy", "invalid steal policy");
        }
        validate_unit("fm_mix", fm_mix);
        validate_unit("wt_mix", wt_mix);
        validate_range("master_gain", master_gain, 0.0, MAX_MASTER_GAIN);
        fm_patch.validate();
        wavetable.validate();
        amp_envelope.validate();
        mod_envelope.validate();
        lfo.validate();
        validate_range("lfo_to_pitch_semitones", lfo_to_pitch_semitones, 0.0, 24.0);
        validate_bipolar("lfo_to_wt_pos", lfo_to_wt_pos);
        validate_range("lfo_to_fm_index", lfo_to_fm_index, 0.0, 2.0);
        validate_bipolar("mod_env_to_wt_pos", mod_env_to_wt_pos);
        validate_range("mod_env_to_fm_index", mod_env_to_fm_index, 0.0, 2.0);
        validate_bipolar("cc74_to_wt_pos", cc74_to_wt_pos);
        validate_range("aftertouch_to_fm_index", aftertouch_to_fm_index, 0.0, 2.0);
    }

    SynthConfig canonicalized() const noexcept {
        return SynthConfig{
            max_voices,
            steal_policy,
            detail::canon_stored(fm_mix),
            detail::canon_stored(wt_mix),
            detail::canon_stored(master_gain),
            soft_clip,
            fm_patch.canonicalized(),
            wavetable.canonicalized(),
            amp_envelope.canonicalized(),
            mod_envelope.canonicalized(),
            lfo.canonicalized(),
            detail::canon_stored(lfo_to_pitch_semitones),
            detail::canon_stored(lfo_to_wt_pos),
            detail::canon_stored(lfo_to_fm_index),
            detail::canon_stored(mod_env_to_wt_pos),
            detail::canon_stored(mod_env_to_fm_index),
            detail::canon_stored(cc74_to_wt_pos),
            detail::canon_stored(aftertouch_to_fm_index)
        };
    }
};

class FmWavetableSynth {
public:
    explicit FmWavetableSynth(double sample_rate_hz, const SynthConfig& config = SynthConfig{})
        : FmWavetableSynth(sample_rate_hz, config, WavetableBank::basic_shapes(DEFAULT_FRAME_LEN)) {}

    FmWavetableSynth(double sample_rate_hz, const SynthConfig& config, WavetableBank bank)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(validate_and_canon(config)),
          bank_(std::move(bank)),
          allocator_(config_.max_voices, config_.steal_policy),
          staging_allocator_(config_.max_voices, config_.steal_policy),
          staging_left_(MAX_BLOCK_SAMPLES, 0.0),
          staging_right_(MAX_BLOCK_SAMPLES, 0.0) {
        voices_.reserve(config_.max_voices);
        for (std::size_t i = 0u; i < config_.max_voices; ++i) {
            voices_.emplace_back(sample_rate_hz_, config_);
        }
        staging_voices_ = voices_;
    }

    FmWavetableSynth(const FmWavetableSynth&) = default;
    FmWavetableSynth& operator=(const FmWavetableSynth&) = default;
    FmWavetableSynth(FmWavetableSynth&&) noexcept = default;
    FmWavetableSynth& operator=(FmWavetableSynth&&) noexcept = default;
    ~FmWavetableSynth() noexcept {
        detail::secure_zero_pod_vec(staging_left_);
        detail::secure_zero_pod_vec(staging_right_);
        detail::volatile_zero_pod(sample_rate_hz_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    const SynthConfig& config() const noexcept { return config_; }
    const WavetableBank& wavetable_bank() const noexcept { return bank_; }
    void set_wavetable_bank(WavetableBank bank) noexcept { bank_ = std::move(bank); }

    void set_config(const SynthConfig& config) {
        config.validate();
        if (config.max_voices != config_.max_voices) {
            detail::fail(Error::InvalidVoiceCount, "max_voices",
                         "set_config cannot change max_voices");
        }
        SynthConfig clean = config.canonicalized();
        for (auto& v : voices_) {
            v.apply_config(sample_rate_hz_, clean);
        }
        allocator_.set_policy(clean.steal_policy);
        config_ = clean;
    }

    const std::vector<VoiceSlot>& voice_slots() const noexcept { return allocator_.slots(); }
    std::size_t active_voice_count() const noexcept { return allocator_.active_count(); }

    void reset() noexcept {
        allocator_.reset();
        for (auto& v : voices_) v.reset();
    }

    std::size_t note_on(std::uint8_t channel, std::uint8_t note, double velocity) {
        AllocationOutcome outcome = allocator_.allocate(channel, note, velocity);
        voices_[outcome.slot].note_on(note, config_);
        return outcome.slot;
    }

    std::size_t note_off(std::uint8_t channel, std::uint8_t note) {
        std::size_t released = allocator_.release_note(channel, note);
        if (released > 0u) {
            const auto& slots = allocator_.slots();
            for (std::size_t idx = 0u; idx < slots.size(); ++idx) {
                if (slots[idx].state == VoiceState::Releasing &&
                    slots[idx].channel == channel &&
                    slots[idx].note == note) {
                    voices_[idx].note_off();
                }
            }
        }
        return released;
    }

    void set_pitch_bend(std::uint8_t channel, double semitones) {
        allocator_.set_channel_pitch_bend(channel, semitones);
    }

    void set_channel_aftertouch(std::uint8_t channel, double value) {
        allocator_.set_channel_aftertouch(channel, value);
    }

    void set_note_aftertouch(std::uint8_t channel, std::uint8_t note, double value) {
        allocator_.set_note_aftertouch(channel, note, value);
    }

    void set_cc74(std::uint8_t channel, double value) {
        allocator_.set_channel_cc74(channel, value);
    }

    void render_block(double* left, double* right, std::size_t num_frames) {
        if (left == nullptr || right == nullptr) {
            detail::fail(Error::NullPointer, "render_block", "null output buffer pointer");
        }
        if (num_frames == 0u || num_frames > MAX_BLOCK_SAMPLES) {
            detail::fail(Error::InvalidBlockSize, "num_frames",
                         "block length must be in 1..=4096");
        }
        std::size_t frame_bytes = 0u;
        if (!detail::checked_mul(num_frames, sizeof(double), frame_bytes)) {
            detail::fail(Error::CheckedOverflow, "num_frames", "block byte size overflow");
        }
        if (left == right) {
            detail::fail(Error::InvalidParameter, "render_block", "left and right buffers overlap");
        }
#ifdef UINTPTR_MAX
        {
            std::uintptr_t l_addr = reinterpret_cast<std::uintptr_t>(left);
            std::uintptr_t r_addr = reinterpret_cast<std::uintptr_t>(right);
            if ((l_addr < r_addr && (r_addr - l_addr) < static_cast<std::uintptr_t>(frame_bytes)) ||
                (r_addr < l_addr && (l_addr - r_addr) < static_cast<std::uintptr_t>(frame_bytes))) {
                detail::fail(Error::InvalidParameter, "render_block", "left and right buffers overlap");
            }
        }
#endif

        staging_allocator_.copy_from_existing(allocator_);
        std::copy(voices_.begin(), voices_.end(), staging_voices_.begin());

        const SynthConfig& cfg = config_;
        const WavetableBank& bank = bank_;
        std::size_t max_v = staging_allocator_.max_voices();

        for (std::size_t i = 0u; i < num_frames; ++i) {
            double mix_l = 0.0;
            double mix_r = 0.0;

            for (std::size_t slot_idx = 0u; slot_idx < max_v; ++slot_idx) {
                VoiceSlot slot = staging_allocator_.slots()[slot_idx];
                if (slot.state == VoiceState::Idle) continue;

                SynthVoice& voice = staging_voices_[slot_idx];
                double amp_env_val = voice.amp_env.next_sample();
                double mod_env_val = voice.mod_env.next_sample();
                double lfo_val = voice.lfo.next_sample();

                double total_bend = slot.pitch_bend_semitones + lfo_val * cfg.lfo_to_pitch_semitones;
                double note_hz = midi_note_to_hz(slot.note, total_bend);

                double wt_pos_offset = lfo_val * cfg.lfo_to_wt_pos +
                                       mod_env_val * cfg.mod_env_to_wt_pos +
                                       (slot.cc74 - 0.5) * 2.0 * cfg.cc74_to_wt_pos;

                double fm_mod_scale = detail::d_clamp(
                    1.0 + lfo_val * cfg.lfo_to_fm_index +
                    mod_env_val * cfg.mod_env_to_fm_index +
                    slot.aftertouch * cfg.aftertouch_to_fm_index,
                    0.0, 4.0);

                double fm_sample = (cfg.fm_mix > 0.0)
                    ? voice.fm.process_sample(note_hz, slot.velocity, fm_mod_scale, cfg.fm_patch)
                    : 0.0;

                double wt_l = 0.0;
                double wt_r = 0.0;
                if (cfg.wt_mix > 0.0) {
                    auto wt_pair = voice.wt.process_sample(bank, cfg.wavetable, note_hz, wt_pos_offset);
                    wt_l = wt_pair.first;
                    wt_r = wt_pair.second;
                }

                double wt_amp = amp_env_val * slot.velocity;
                double voice_l = cfg.fm_mix * fm_sample + cfg.wt_mix * wt_l * wt_amp;
                double voice_r = cfg.fm_mix * fm_sample + cfg.wt_mix * wt_r * wt_amp;
                if (!detail::d_isfinite(voice_l) || !detail::d_isfinite(voice_r)) {
                    detail::fail(Error::NonFiniteOutput, "voice", "non-finite voice output");
                }

                mix_l += voice_l;
                mix_r += voice_r;
                if (!detail::d_isfinite(mix_l) || !detail::d_isfinite(mix_r)) {
                    detail::fail(Error::NonFiniteOutput, "mix", "non-finite mix output");
                }

                double fm_env_lvl = (cfg.fm_mix > 0.0)
                    ? (voice.fm.carrier_envelope_level(cfg.fm_patch) * slot.velocity)
                    : 0.0;
                double mix_sum = cfg.fm_mix + cfg.wt_mix;
                double combined_level = (mix_sum > 0.0)
                    ? detail::d_clamp((cfg.fm_mix * fm_env_lvl + cfg.wt_mix * wt_amp) / mix_sum, 0.0, 1.0)
                    : 0.0;
                staging_allocator_.set_amp_level(slot_idx, combined_level);

                bool still_active = (cfg.wt_mix > 0.0 && voice.amp_env.is_active()) ||
                                    (cfg.fm_mix > 0.0 && voice.fm.is_active());
                if ((slot.state == VoiceState::Releasing && !still_active) || !voice.is_active()) {
                    staging_allocator_.mark_idle(slot_idx);
                    voice.reset();
                }
            }

            double pre_master_l = mix_l * cfg.master_gain;
            double pre_master_r = mix_r * cfg.master_gain;
            if (!detail::d_isfinite(pre_master_l) || !detail::d_isfinite(pre_master_r)) {
                detail::fail(Error::NonFiniteOutput, "master", "non-finite master output");
            }

            double out_l = cfg.soft_clip ? safe_tanh(pre_master_l) : flush_denormal(pre_master_l);
            double out_r = cfg.soft_clip ? safe_tanh(pre_master_r) : flush_denormal(pre_master_r);
            if (!detail::d_isfinite(out_l) || !detail::d_isfinite(out_r)) {
                detail::fail(Error::NonFiniteOutput, "out", "non-finite output sample");
            }

            staging_left_[i] = out_l;
            staging_right_[i] = out_r;
        }

        std::memcpy(left, staging_left_.data(), frame_bytes);
        std::memcpy(right, staging_right_.data(), frame_bytes);
        allocator_.copy_from_existing(staging_allocator_);
        std::copy(staging_voices_.begin(), staging_voices_.end(), voices_.begin());
    }

    void render_block(std::vector<double>& left, std::vector<double>& right) {
        if (left.size() != right.size()) {
            detail::fail(Error::InvalidBlockSize, "left_right",
                         "left and right buffers must have equal length");
        }
        if (left.empty()) {
            detail::fail(Error::InvalidBlockSize, "left_right",
                         "block length must be in 1..=4096");
        }
        render_block(left.data(), right.data(), left.size());
    }

private:
    struct SynthVoice {
        FmVoice fm;
        WavetableVoiceState wt;
        OperatorEnvelope amp_env;
        OperatorEnvelope mod_env;
        Lfo lfo;

        SynthVoice(double sr, const SynthConfig& cfg)
            : fm(sr, cfg.fm_patch),
              wt(sr),
              amp_env(sr, cfg.amp_envelope),
              mod_env(sr, cfg.mod_envelope),
              lfo(sr, cfg.lfo) {}

        SynthVoice(const SynthVoice&) = default;
        SynthVoice& operator=(const SynthVoice&) = default;
        SynthVoice(SynthVoice&&) noexcept = default;
        SynthVoice& operator=(SynthVoice&&) noexcept = default;
        ~SynthVoice() noexcept = default;

        void apply_config(double sr, const SynthConfig& cfg) {
            fm.apply_patch(sr, cfg.fm_patch);
            wt.set_sample_rate(sr);
            amp_env.set_sample_rate(sr);
            amp_env.set_config(cfg.amp_envelope);
            mod_env.set_sample_rate(sr);
            mod_env.set_config(cfg.mod_envelope);
            lfo.set_sample_rate(sr);
            lfo.set_config(cfg.lfo);
        }

        void note_on(std::uint8_t note, const SynthConfig& cfg) noexcept {
            fm.note_on(note, cfg.fm_patch);
            wt.note_on(cfg.wavetable.unison_voices);
            try {
                amp_env.set_config(cfg.amp_envelope);
                mod_env.set_config(cfg.mod_envelope);
            } catch (...) {
            }
            amp_env.trigger(note, 0.0);
            mod_env.trigger(note, 0.0);
            lfo.trigger();
        }

        void note_off() noexcept {
            fm.note_off();
            amp_env.release();
            mod_env.release();
        }

        void reset() noexcept {
            fm.reset();
            wt.reset();
            amp_env.reset();
            mod_env.reset();
            lfo.trigger();
        }

        bool is_active() const noexcept {
            return amp_env.is_active() || fm.is_active();
        }
    };

    static SynthConfig validate_and_canon(const SynthConfig& cfg) {
        cfg.validate();
        return cfg.canonicalized();
    }

    double sample_rate_hz_ = 48000.0;
    SynthConfig config_{};
    WavetableBank bank_;
    VoiceAllocator allocator_;
    std::vector<SynthVoice> voices_;
    VoiceAllocator staging_allocator_;
    std::vector<SynthVoice> staging_voices_;
    std::vector<double> staging_left_;
    std::vector<double> staging_right_;
};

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

} // namespace synth_fm_wavetable
} // namespace ca

#endif // CA_SYNTH_FM_WAVETABLE_HPP

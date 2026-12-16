// indian_percussion.hpp — IND04 Indian Percussion & Deterministic Bol/Tala Engine (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::indian_percussion`, matching the Rust `indian-percussion`
// (`IND04`) and C `c/indian-percussion` contracts:
// - Passive coupled-form ModalResonator / ModalBank & HelmholtzCavity (|p| < 1, |k| < 1)
// - Tabla (Dayan + Bayan + compound Dha/Dhin/Tit/Tirakit)
// - Mridangam, Pakhawaj, Ghatam, Kanjira, Dholak
// - Iterative zero-regex Bol parser (MAX_GROUP_DEPTH = 4) and TalaRenderer
//
// Hardened for Zero-CVE & Family-1:
// - Direct <cfloat>, <cstddef>, <cstdint>, <cstring>; zero <cmath>, zero regex, zero recursion.
// - Pre-flight pointer, enum domain, capacity, and uintptr_t byte-range overlap checks.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization.
// - Positive validators reject subnormals `< 1.0e-30`.
// - Heap-allocated modal/sequence/schedule vectors keep stack frames small.
// - Rule-of-5 `= default` copy/move paired with volatile-zero `noexcept` destructors.
// - Strict transactional fail-closed atomicity on every trigger / setter / render_block.
#ifndef CA_INDIAN_PERCUSSION_HPP
#define CA_INDIAN_PERCUSSION_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace ca {
namespace indian_percussion {

// ================================================================== //
// IND04 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr double MIN_SAMPLE_RATE_HZ       = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ       = 384000.0;
inline constexpr double MIN_FREQ_HZ              = 20.0;
inline constexpr double MAX_FREQ_HZ              = 20000.0;
inline constexpr std::size_t MAX_MODES           = 32u;
inline constexpr std::size_t MAX_BLOCK_SAMPLES   = 4096u;
inline constexpr std::size_t MAX_BOL_BYTES       = 16384u;
inline constexpr std::size_t MAX_BOL_TOKENS      = 2048u;
inline constexpr std::size_t MAX_SUBDIV          = 16u;
inline constexpr std::size_t MAX_GROUP_DEPTH     = 4u;
inline constexpr double MIN_TEMPO_BPM            = 20.0;
inline constexpr double MAX_TEMPO_BPM            = 400.0;
inline constexpr double MAX_DECAY_SECONDS        = 30.0;
inline constexpr double MAX_BEND_CENTS           = 2400.0;
inline constexpr double SUBNORMAL_THRESHOLD      = 1.0e-30;
inline constexpr double MAX_POLE_RADIUS          = 0.9999;
inline constexpr double MAX_COUPLING             = 0.98;

// ================================================================== //
// Error Taxonomy                                                     //
// ================================================================== //

enum class Error {
    NonFiniteInput,
    SubnormalInput,
    ZeroDivision,
    OutOfRange,
    LimitExceeded,
    SyntaxError,
    InvalidConfiguration,
    NonFiniteOutput,
    NullPointer,
    CheckedOverflow
};

class PercussionError : public std::exception {
public:
    explicit PercussionError(Error code, const char* field = "",
                             const char* msg = "indian_percussion error",
                             std::size_t position = 0u,
                             std::size_t actual = 0u,
                             std::size_t max_val = 0u) noexcept
        : code_(code),
          field_(field ? field : ""),
          msg_(msg ? msg : "indian_percussion error"),
          position_(position),
          actual_(actual),
          max_val_(max_val) {}

    Error code() const noexcept { return code_; }
    const char* field() const noexcept { return field_; }
    std::size_t position() const noexcept { return position_; }
    std::size_t actual() const noexcept { return actual_; }
    std::size_t max_val() const noexcept { return max_val_; }
    const char* what() const noexcept override { return msg_; }

private:
    Error code_;
    const char* field_;
    const char* msg_;
    std::size_t position_;
    std::size_t actual_;
    std::size_t max_val_;
};

// ================================================================== //
// Pure ISO C++17 IEEE-754 Math & Hygiene Helpers                     //
// ================================================================== //

namespace detail {

inline constexpr double IND_PI       = 3.14159265358979323846264338327950288;
inline constexpr double IND_TWO_PI   = 6.28318530717958647692528676655900577;
inline constexpr double IND_PIO2     = 1.57079632679489661923132169163975144;
inline constexpr double IND_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double IND_LN2      = 0.69314718055994530941723212145817657;

[[noreturn]] inline void fail(Error e, const char* field, const char* msg,
                              std::size_t pos = 0u, std::size_t actual = 0u,
                              std::size_t max_val = 0u) {
    throw PercussionError(e, field, msg, pos, actual, max_val);
}

inline bool checked_mul(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > SIZE_MAX / a) return false;
    out = a * b;
    return true;
}

inline bool ptr_ranges_overlap(const void* a, std::size_t a_bytes,
                               const void* b, std::size_t b_bytes) noexcept {
    if (a == nullptr || b == nullptr || a_bytes == 0u || b_bytes == 0u) {
        return false;
    }
    std::uintptr_t ua = reinterpret_cast<std::uintptr_t>(a);
    std::uintptr_t ub = reinterpret_cast<std::uintptr_t>(b);
    std::uintptr_t ea = (ua <= UINTPTR_MAX - a_bytes) ? (ua + a_bytes) : UINTPTR_MAX;
    std::uintptr_t eb = (ub <= UINTPTR_MAX - b_bytes) ? (ub + b_bytes) : UINTPTR_MAX;
    return (ua < eb) && (ub < ea);
}

inline void secure_zero_bytes(void* ptr, std::size_t byte_len) noexcept {
    volatile unsigned char* vp = static_cast<volatile unsigned char*>(ptr);
    if (vp == nullptr) return;
    for (std::size_t i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

template <typename T>
inline void secure_zero_scalar(T& val) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "T must be trivially copyable");
    secure_zero_bytes(&val, sizeof(T));
}

template <typename T>
inline void secure_zero_vec(std::vector<T>& v) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "T must be trivially copyable");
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

inline double d_abs(double x) noexcept { return x < 0.0 ? -x : x; }
inline float f_abs(float x) noexcept { return x < 0.0f ? -x : x; }
inline double d_min(double a, double b) noexcept { return a <= b ? a : b; }
inline double d_max(double a, double b) noexcept { return a >= b ? a : b; }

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

inline double d_sqrt(double x) noexcept {
    if (x <= 0.0 || !d_isfinite(x)) return 0.0;
    double scaled = x;
    double factor = 1.0;
    while (scaled < 0.25) {
        scaled *= 4.0;
        factor *= 0.5;
    }
    while (scaled >= 4.0) {
        scaled *= 0.25;
        factor *= 2.0;
    }
    double g = scaled >= 1.0 ? scaled : 1.0;
    for (int i = 0; i < 16; ++i) {
        g = 0.5 * (g + scaled / g);
    }
    return g * factor;
}

inline void d_sincos(double x, double& sin_out, double& cos_out) noexcept {
    constexpr double PIO2_HI = 1.57079632673412561417;
    constexpr double PIO2_LO = 6.07710050650619224932e-11;
    if (!d_isfinite(x) || d_abs(x) > 9.0e15) {
        sin_out = 0.0;
        cos_out = 1.0;
        return;
    }
    if (d_abs(x) > 1e6) {
        std::int64_t turns = static_cast<std::int64_t>(x / IND_TWO_PI);
        x -= static_cast<double>(turns) * IND_TWO_PI;
    }
    double q_raw = x * IND_INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    if (r > IND_PIO2) {
        r -= IND_PIO2;
        q += 1;
    } else if (r < -IND_PIO2) {
        r += IND_PIO2;
        q -= 1;
    }
    double z = r * r;

    double s = 1.0 / 355687428096000.0;
    s = -1.0 / 1307674368000.0 + z * s;
    s = 1.0 / 6227020800.0 + z * s;
    s = -1.0 / 39916800.0 + z * s;
    s = 1.0 / 362880.0 + z * s;
    s = -1.0 / 5040.0 + z * s;
    s = 1.0 / 120.0 + z * s;
    s = -1.0 / 6.0 + z * s;
    s = r + r * z * s;

    double c = -1.0 / 6402373705728000.0;
    c = 1.0 / 20922789888000.0 + z * c;
    c = -1.0 / 87178291200.0 + z * c;
    c = 1.0 / 479001600.0 + z * c;
    c = -1.0 / 3628800.0 + z * c;
    c = 1.0 / 40320.0 + z * c;
    c = -1.0 / 720.0 + z * c;
    c = 1.0 / 24.0 + z * c;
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
    double s = 0.0;
    double c = 1.0;
    d_sincos(x, s, c);
    return s;
}

inline double d_cos(double x) noexcept {
    double s = 0.0;
    double c = 1.0;
    d_sincos(x, s, c);
    return c;
}

inline double d_pow2i(int k) noexcept {
    double result = 1.0;
    double base = k < 0 ? 0.5 : 2.0;
    unsigned int n = k < 0 ? static_cast<unsigned int>(-(k + 1)) + 1u
                           : static_cast<unsigned int>(k);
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
    double term = 1.0;
    double sum = 1.0;
    for (int i = 1; i <= 20; ++i) {
        term *= r / static_cast<double>(i);
        sum += term;
    }
    if (k >= 1024) {
        double v = (sum * d_pow2i(1023)) * 2.0;
        return d_isfinite(v) ? v : DBL_MAX;
    }
    return sum * d_pow2i(k);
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

inline double flush_denormal_unchecked(double x) noexcept {
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline float flush_denormal_unchecked_f32(float x) noexcept {
    if (!f_isfinite(x) || x == 0.0f || f_abs(x) < 1.0e-30f || f_abs(x) < FLT_MIN) {
        return 0.0f;
    }
    return x;
}

inline bool d_bits_equal(double a, double b) noexcept {
    std::uint64_t ua = 0u;
    std::uint64_t ub = 0u;
    std::memcpy(&ua, &a, sizeof(ua));
    std::memcpy(&ub, &b, sizeof(ub));
    return ua == ub;
}

} // namespace detail

// ================================================================== //
// Public Validation, FTZ & Narrowing Helpers                         //
// ================================================================== //

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite DSP output");
    }
    return detail::flush_denormal_unchecked(x);
}

inline float flush_denormal_f32(float x) {
    if (!detail::f_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite f32 DSP output");
    }
    return detail::flush_denormal_unchecked_f32(x);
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
        detail::fail(Error::NonFiniteOutput, "narrow_f32", "narrowed float non-finite");
    }
    return detail::flush_denormal_unchecked_f32(f);
}

inline double validate_finite(const char* field, double value) {
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, field, "non-finite floating-point input");
    }
    return value;
}

inline double validate_positive_range_finite(const char* field, double value,
                                             double min_val, double max_val) {
    double v = validate_finite(field, value);
    if (v == 0.0) {
        detail::fail(Error::ZeroDivision, field, "divisor must be non-zero");
    }
    if (v < 0.0) {
        detail::fail(Error::OutOfRange, field, "value must be positive");
    }
    if (v < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::SubnormalInput, field, "subnormal positive input below threshold");
    }
    if (v < min_val || v > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return detail::flush_denormal_unchecked(v);
}

inline double validate_range_finite(const char* field, double value,
                                    double min_val, double max_val) {
    double v = validate_finite(field, value);
    if (v < min_val || v > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    double canon = detail::flush_denormal_unchecked(v);
    if (canon < min_val || canon > max_val) {
        detail::fail(Error::SubnormalInput, field, "subnormal input out of range");
    }
    return canon;
}

inline double validate_unit(const char* field, double value) {
    return validate_range_finite(field, value, 0.0, 1.0);
}

inline double validate_sample_rate(double sample_rate_hz) {
    return validate_positive_range_finite(
        "sample_rate_hz", sample_rate_hz, MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ);
}

inline double validate_tempo_bpm(double tempo_bpm) {
    return validate_positive_range_finite(
        "tempo_bpm", tempo_bpm, MIN_TEMPO_BPM, MAX_TEMPO_BPM);
}

inline double max_derived_freq_hz(double sample_rate_hz) {
    double sr = validate_sample_rate(sample_rate_hz);
    return detail::d_min(sr * 0.45, MAX_FREQ_HZ);
}

inline double validate_frequency_hz(const char* field, double freq_hz, double sample_rate_hz) {
    double sr = validate_sample_rate(sample_rate_hz);
    double upper = detail::d_min(sr * 0.45, MAX_FREQ_HZ);
    return validate_positive_range_finite(field, freq_hz, MIN_FREQ_HZ, upper);
}

inline double clamp_derived_freq_hz(double freq_hz, double sample_rate_hz) {
    double sr = validate_sample_rate(sample_rate_hz);
    double f = validate_finite("freq_hz", freq_hz);
    double upper = detail::d_max(detail::d_min(sr * 0.45, MAX_FREQ_HZ), MIN_FREQ_HZ);
    return detail::d_clamp(f, MIN_FREQ_HZ, upper);
}

inline void validate_block_len(std::size_t len) {
    if (len > MAX_BLOCK_SAMPLES) {
        detail::fail(Error::LimitExceeded, "MAX_BLOCK_SAMPLES",
                     "block length exceeds MAX_BLOCK_SAMPLES", 0u, len, MAX_BLOCK_SAMPLES);
    }
}

inline std::size_t validate_mode_count(std::size_t count) {
    if (count == 0u) {
        detail::fail(Error::OutOfRange, "mode_count", "mode_count must be >= 1");
    }
    if (count > MAX_MODES) {
        detail::fail(Error::LimitExceeded, "MAX_MODES",
                     "mode_count exceeds MAX_MODES", 0u, count, MAX_MODES);
    }
    return count;
}

inline double validate_pole_radius(const char* field, double pole) {
    double p = validate_finite(field, pole);
    if (detail::d_abs(p) >= 1.0 || detail::d_abs(p) > MAX_POLE_RADIUS) {
        detail::fail(Error::OutOfRange, field, "pole magnitude must be <= MAX_POLE_RADIUS");
    }
    return detail::flush_denormal_unchecked(p);
}

inline double validate_coupling(const char* field, double k) {
    double v = validate_finite(field, k);
    if (detail::d_abs(v) >= 1.0 || detail::d_abs(v) > MAX_COUPLING) {
        detail::fail(Error::OutOfRange, field, "coupling magnitude must be <= MAX_COUPLING");
    }
    return detail::flush_denormal_unchecked(v);
}

inline double cents_to_ratio(double cents) {
    double c = validate_range_finite("cents", cents, -12000.0, 12000.0);
    double ratio = (c == 0.0) ? 1.0 : detail::d_exp(detail::IND_LN2 * (c / 1200.0));
    if (!detail::d_isfinite(ratio)) {
        detail::fail(Error::NonFiniteOutput, "cents_to_ratio", "non-finite ratio");
    }
    return ratio;
}

inline double safe_soft_clip(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite DSP output");
    }
    double y = detail::d_tanh(x);
    if (!detail::d_isfinite(y)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite tanh output");
    }
    return detail::flush_denormal_unchecked(y);
}

// ================================================================== //
// Deterministic SplitMix64 PRNG                                      //
// ================================================================== //

class SplitMix64 {
public:
    explicit constexpr SplitMix64(std::uint64_t seed = 0u) noexcept : state_(seed) {}
    SplitMix64(const SplitMix64&) noexcept = default;
    SplitMix64& operator=(const SplitMix64&) noexcept = default;
    SplitMix64(SplitMix64&&) noexcept = default;
    SplitMix64& operator=(SplitMix64&&) noexcept = default;
    ~SplitMix64() noexcept { detail::secure_zero_scalar(state_); }

    std::uint64_t next_u64() noexcept {
        state_ += UINT64_C(0x9e3779b97f4a7c15);
        std::uint64_t z = state_;
        z = (z ^ (z >> 30u)) * UINT64_C(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27u)) * UINT64_C(0x94d049bb133111eb);
        return z ^ (z >> 31u);
    }

    double next_bipolar() noexcept {
        double unit = static_cast<double>(next_u64() >> 11u) / 9007199254740992.0;
        return detail::flush_denormal_unchecked(unit * 2.0 - 1.0);
    }

    bool operator==(const SplitMix64& other) const noexcept {
        return state_ == other.state_;
    }
    bool operator!=(const SplitMix64& other) const noexcept { return !(*this == other); }

private:
    std::uint64_t state_;
};

// ================================================================== //
// ModeSpec, ModalResonator, ModalBank, HelmholtzCavity               //
// ================================================================== //

struct ModeSpec {
    double ratio = 1.0;
    double gain = 1.0;
    double decay_seconds = 0.25;

    ModeSpec validate() const {
        ModeSpec clean;
        clean.ratio = validate_positive_range_finite("mode.ratio", ratio, 0.05, 64.0);
        clean.gain = validate_range_finite("mode.gain", gain, 0.0, 4.0);
        clean.decay_seconds = validate_positive_range_finite(
            "mode.decay_seconds", decay_seconds, 1.0e-4, MAX_DECAY_SECONDS);
        return clean;
    }

    bool operator==(const ModeSpec& other) const noexcept {
        return detail::d_bits_equal(ratio, other.ratio)
            && detail::d_bits_equal(gain, other.gain)
            && detail::d_bits_equal(decay_seconds, other.decay_seconds);
    }
    bool operator!=(const ModeSpec& other) const noexcept { return !(*this == other); }
};

class ModalResonator {
public:
    ModalResonator() noexcept
        : base_freq_hz_(20.0), current_freq_hz_(20.0), base_decay_seconds_(0.1),
          pole_radius_(0.0), cos_w_(1.0), sin_w_(0.0), gain_(0.0),
          weight_(0.0), u_(0.0), v_(0.0) {}

    ModalResonator(double sample_rate_hz, double freq_hz, double decay_seconds, double gain) {
        double sr = validate_sample_rate(sample_rate_hz);
        double valid_freq = validate_frequency_hz("freq_hz", freq_hz, sr);
        double decay = validate_positive_range_finite(
            "decay_seconds", decay_seconds, 1.0e-4, MAX_DECAY_SECONDS);
        double g = validate_range_finite("gain", gain, 0.0, 4.0);
        double pole = compute_pole_radius(sr, decay);
        double omega = detail::IND_TWO_PI * valid_freq / sr;
        double s = 0.0;
        double c = 1.0;
        detail::d_sincos(omega, s, c);

        base_freq_hz_ = valid_freq;
        current_freq_hz_ = valid_freq;
        base_decay_seconds_ = decay;
        pole_radius_ = pole;
        cos_w_ = c;
        sin_w_ = s;
        gain_ = g;
        weight_ = 1.0;
        u_ = 0.0;
        v_ = 0.0;
    }

    ModalResonator(const ModalResonator&) noexcept = default;
    ModalResonator& operator=(const ModalResonator&) noexcept = default;
    ModalResonator(ModalResonator&&) noexcept = default;
    ModalResonator& operator=(ModalResonator&&) noexcept = default;
    ~ModalResonator() noexcept { secure_zero(); }

    void secure_zero() noexcept {
        detail::secure_zero_scalar(base_freq_hz_);
        detail::secure_zero_scalar(current_freq_hz_);
        detail::secure_zero_scalar(base_decay_seconds_);
        detail::secure_zero_scalar(pole_radius_);
        detail::secure_zero_scalar(cos_w_);
        detail::secure_zero_scalar(sin_w_);
        detail::secure_zero_scalar(gain_);
        detail::secure_zero_scalar(weight_);
        detail::secure_zero_scalar(u_);
        detail::secure_zero_scalar(v_);
    }

    void modulate(double sample_rate_hz, double freq_ratio, double decay_scale) {
        double sr = validate_sample_rate(sample_rate_hz);
        double ratio = validate_positive_range_finite("freq_ratio", freq_ratio, 0.1, 16.0);
        double d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0);
        double target_freq = clamp_derived_freq_hz(base_freq_hz_ * ratio, sr);
        double target_decay = detail::d_clamp(base_decay_seconds_ * d_scale, 1.0e-4, MAX_DECAY_SECONDS);
        double new_pole = compute_pole_radius(sr, target_decay);
        double omega = detail::IND_TWO_PI * target_freq / sr;
        double s = 0.0;
        double c = 1.0;
        detail::d_sincos(omega, s, c);
        current_freq_hz_ = target_freq;
        pole_radius_ = new_pole;
        cos_w_ = c;
        sin_w_ = s;
    }

    void set_weight(double weight) {
        weight_ = validate_range_finite("mode_weight", weight, 0.0, 4.0);
    }

    double pole_radius() const noexcept { return pole_radius_; }
    double current_freq_hz() const noexcept { return current_freq_hz_; }

    void reset() noexcept {
        u_ = 0.0;
        v_ = 0.0;
    }

    double process_coupled(double impulse_drive, double continuous_drive) {
        if (!detail::d_isfinite(impulse_drive) || !detail::d_isfinite(continuous_drive)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite resonator drive");
        }
        double g = gain_ * weight_;
        double cont_scale = g * (1.0 - pole_radius_);
        double u_next = pole_radius_ * (cos_w_ * u_ - sin_w_ * v_)
                        + g * impulse_drive
                        + cont_scale * continuous_drive;
        double v_next = pole_radius_ * (sin_w_ * u_ + cos_w_ * v_);
        if (!detail::d_isfinite(u_next) || !detail::d_isfinite(v_next)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite resonator state");
        }
        u_ = detail::flush_denormal_unchecked(u_next);
        v_ = detail::flush_denormal_unchecked(v_next);
        return u_;
    }

    double process(double drive) { return process_coupled(drive, 0.0); }

    bool operator==(const ModalResonator& o) const noexcept {
        return detail::d_bits_equal(base_freq_hz_, o.base_freq_hz_)
            && detail::d_bits_equal(current_freq_hz_, o.current_freq_hz_)
            && detail::d_bits_equal(base_decay_seconds_, o.base_decay_seconds_)
            && detail::d_bits_equal(pole_radius_, o.pole_radius_)
            && detail::d_bits_equal(cos_w_, o.cos_w_)
            && detail::d_bits_equal(sin_w_, o.sin_w_)
            && detail::d_bits_equal(gain_, o.gain_)
            && detail::d_bits_equal(weight_, o.weight_)
            && detail::d_bits_equal(u_, o.u_)
            && detail::d_bits_equal(v_, o.v_);
    }
    bool operator!=(const ModalResonator& o) const noexcept { return !(*this == o); }

private:
    static double compute_pole_radius(double sr, double decay_seconds) {
        double raw = detail::d_clamp(detail::d_exp(-1.0 / (decay_seconds * sr)), 0.0, MAX_POLE_RADIUS);
        return validate_pole_radius("pole_radius", raw);
    }

    double base_freq_hz_;
    double current_freq_hz_;
    double base_decay_seconds_;
    double pole_radius_;
    double cos_w_;
    double sin_w_;
    double gain_;
    double weight_;
    double u_;
    double v_;
};

class ModalBank {
public:
    ModalBank() noexcept : sample_rate_hz_(MIN_SAMPLE_RATE_HZ) {}

    static ModalBank from_specs(double sample_rate_hz, double fundamental_hz,
                                const ModeSpec* specs, std::size_t num_specs) {
        if (specs == nullptr) {
            detail::fail(Error::NullPointer, "specs", "null ModeSpec pointer");
        }
        double sr = validate_sample_rate(sample_rate_hz);
        double f0 = validate_frequency_hz("fundamental_hz", fundamental_hz, sr);
        std::size_t count = validate_mode_count(num_specs);
        std::vector<ModalResonator> modes;
        modes.reserve(count);
        for (std::size_t i = 0u; i < count; ++i) {
            ModeSpec clean = specs[i].validate();
            double mode_hz = clamp_derived_freq_hz(f0 * clean.ratio, sr);
            modes.emplace_back(sr, mode_hz, clean.decay_seconds, clean.gain);
        }
        ModalBank bank;
        bank.sample_rate_hz_ = sr;
        bank.modes_ = std::move(modes);
        return bank;
    }

    static ModalBank from_specs(double sample_rate_hz, double fundamental_hz,
                                const std::vector<ModeSpec>& specs) {
        if (specs.empty()) {
            validate_mode_count(0u);
        }
        return from_specs(sample_rate_hz, fundamental_hz, specs.data(), specs.size());
    }

    ModalBank(const ModalBank&) = default;
    ModalBank& operator=(const ModalBank&) = default;
    ModalBank(ModalBank&&) noexcept = default;
    ModalBank& operator=(ModalBank&&) noexcept = default;
    ~ModalBank() noexcept {
        for (auto& m : modes_) {
            m.secure_zero();
        }
        detail::secure_zero_scalar(sample_rate_hz_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t len() const noexcept { return modes_.size(); }
    bool is_empty() const noexcept { return modes_.empty(); }
    const std::vector<ModalResonator>& modes() const noexcept { return modes_; }

    void reset() noexcept {
        for (auto& m : modes_) {
            m.reset();
        }
    }

    void apply_modulation(double bend_cents, double decay_scale) {
        double clamped = validate_range_finite("bend_cents", bend_cents,
                                               -MAX_BEND_CENTS, MAX_BEND_CENTS);
        double d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0);
        double ratio = cents_to_ratio(clamped);
        modulate_in_place(ratio, d_scale);
    }

    void configure_stroke(const double* weights, std::size_t num_weights, double decay_scale) {
        if (weights == nullptr) {
            detail::fail(Error::NullPointer, "weights", "null weights pointer");
        }
        if (num_weights != modes_.size() || num_weights > MAX_MODES) {
            detail::fail(Error::InvalidConfiguration, "weights", "mode weight count mismatch");
        }
        double d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0);
        std::array<double, MAX_MODES> clean{};
        for (std::size_t i = 0u; i < num_weights; ++i) {
            clean[i] = validate_range_finite("mode_weight", weights[i], 0.0, 4.0);
        }
        for (std::size_t i = 0u; i < num_weights; ++i) {
            modes_[i].set_weight(clean[i]);
            modes_[i].modulate(sample_rate_hz_, 1.0, d_scale);
        }
    }

    void configure_stroke(const std::vector<double>& weights, double decay_scale) {
        if (weights.empty()) {
            detail::fail(Error::InvalidConfiguration, "weights", "empty weights vector");
        }
        configure_stroke(weights.data(), weights.size(), decay_scale);
    }

    void modulate_in_place(double ratio, double decay_scale) {
        double r = validate_positive_range_finite("freq_ratio", ratio, 0.1, 16.0);
        double ds = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0);
        for (auto& m : modes_) {
            m.modulate(sample_rate_hz_, r, ds);
        }
    }

    double process_sample_coupled(double impulse_drive, double continuous_drive) {
        if (!detail::d_isfinite(impulse_drive) || !detail::d_isfinite(continuous_drive)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite modal drive");
        }
        double sum = 0.0;
        for (auto& m : modes_) {
            sum += m.process_coupled(impulse_drive, continuous_drive);
        }
        if (!detail::d_isfinite(sum)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite modal sum");
        }
        return detail::flush_denormal_unchecked(sum);
    }

    double process_sample(double drive) { return process_sample_coupled(drive, 0.0); }

    double max_pole_radius() const noexcept {
        double m = 0.0;
        for (const auto& mode : modes_) {
            m = detail::d_max(m, mode.pole_radius());
        }
        return m;
    }

    bool operator==(const ModalBank& o) const noexcept {
        return detail::d_bits_equal(sample_rate_hz_, o.sample_rate_hz_) && modes_ == o.modes_;
    }
    bool operator!=(const ModalBank& o) const noexcept { return !(*this == o); }

private:
    double sample_rate_hz_;
    std::vector<ModalResonator> modes_;
};

class HelmholtzCavity {
public:
    HelmholtzCavity() noexcept
        : sample_rate_hz_(MIN_SAMPLE_RATE_HZ), coupling_(0.0),
          radiation_gain_(0.0), last_pressure_(0.0) {}

    HelmholtzCavity(double sample_rate_hz, double cavity_freq_hz,
                    double decay_seconds, double coupling, double radiation_gain)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          resonator_(sample_rate_hz_,
                     validate_frequency_hz("helmholtz.cavity_freq_hz", cavity_freq_hz, sample_rate_hz_),
                     decay_seconds, 1.0),
          coupling_(validate_coupling("helmholtz.coupling", coupling)),
          radiation_gain_(validate_range_finite("helmholtz.radiation_gain", radiation_gain, 0.0, 2.0)),
          last_pressure_(0.0) {}

    HelmholtzCavity(const HelmholtzCavity&) noexcept = default;
    HelmholtzCavity& operator=(const HelmholtzCavity&) noexcept = default;
    HelmholtzCavity(HelmholtzCavity&&) noexcept = default;
    HelmholtzCavity& operator=(HelmholtzCavity&&) noexcept = default;
    ~HelmholtzCavity() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(coupling_);
        detail::secure_zero_scalar(radiation_gain_);
        detail::secure_zero_scalar(last_pressure_);
    }

    double membrane_feedback() const noexcept {
        return detail::flush_denormal_unchecked(last_pressure_ * coupling_ * 0.28);
    }
    double pole_radius() const noexcept { return resonator_.pole_radius(); }
    double current_freq_hz() const noexcept { return resonator_.current_freq_hz(); }

    void modulate(double freq_ratio, double decay_scale) {
        resonator_.modulate(sample_rate_hz_, freq_ratio, decay_scale);
    }

    double process_sample(double membrane_disp) { return process_coupled(0.0, membrane_disp); }

    double process_coupled(double impulse_drive, double membrane_disp) {
        if (!detail::d_isfinite(impulse_drive) || !detail::d_isfinite(membrane_disp)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite helmholtz input");
        }
        double cont = membrane_disp * coupling_ * 0.42;
        double imp = impulse_drive * coupling_ * 0.55;
        double p = resonator_.process_coupled(imp, cont);
        last_pressure_ = detail::flush_denormal_unchecked(p);
        double out = last_pressure_ * radiation_gain_;
        if (!detail::d_isfinite(out)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite helmholtz output");
        }
        return detail::flush_denormal_unchecked(out);
    }

    void reset() noexcept {
        resonator_.reset();
        last_pressure_ = 0.0;
    }

    bool operator==(const HelmholtzCavity& o) const noexcept {
        return detail::d_bits_equal(sample_rate_hz_, o.sample_rate_hz_)
            && resonator_ == o.resonator_
            && detail::d_bits_equal(coupling_, o.coupling_)
            && detail::d_bits_equal(radiation_gain_, o.radiation_gain_)
            && detail::d_bits_equal(last_pressure_, o.last_pressure_);
    }
    bool operator!=(const HelmholtzCavity& o) const noexcept { return !(*this == o); }

private:
    double sample_rate_hz_;
    ModalResonator resonator_;
    double coupling_;
    double radiation_gain_;
    double last_pressure_;
};

class StrikeExcitation {
public:
    StrikeExcitation() noexcept
        : sample_rate_hz_(MIN_SAMPLE_RATE_HZ), pulse_total_(0u), pulse_pos_(0u),
          pulse_amp_(0.0), noise_env_(0.0), noise_decay_mul_(0.99), noise_amp_(0.0),
          noise_lp_state_(0.0),
          noise_lp_alpha_(compute_noise_lp_alpha(sample_rate_hz_, 2200.0)),
          bend_env_(0.0), bend_decay_mul_(0.999), bend_start_cents_(0.0),
          bend_end_cents_(0.0), rng_(0u) {}

    StrikeExcitation(double sample_rate_hz, std::uint64_t seed)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          pulse_total_(0u), pulse_pos_(0u), pulse_amp_(0.0),
          noise_env_(0.0), noise_decay_mul_(0.99), noise_amp_(0.0),
          noise_lp_state_(0.0),
          noise_lp_alpha_(compute_noise_lp_alpha(sample_rate_hz_, 2200.0)),
          bend_env_(0.0), bend_decay_mul_(0.999), bend_start_cents_(0.0),
          bend_end_cents_(0.0), rng_(seed) {}

    StrikeExcitation(const StrikeExcitation&) noexcept = default;
    StrikeExcitation& operator=(const StrikeExcitation&) noexcept = default;
    StrikeExcitation(StrikeExcitation&&) noexcept = default;
    StrikeExcitation& operator=(StrikeExcitation&&) noexcept = default;
    ~StrikeExcitation() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(pulse_total_);
        detail::secure_zero_scalar(pulse_pos_);
        detail::secure_zero_scalar(pulse_amp_);
        detail::secure_zero_scalar(noise_env_);
        detail::secure_zero_scalar(noise_decay_mul_);
        detail::secure_zero_scalar(noise_amp_);
        detail::secure_zero_scalar(noise_lp_state_);
        detail::secure_zero_scalar(noise_lp_alpha_);
        detail::secure_zero_scalar(bend_env_);
        detail::secure_zero_scalar(bend_decay_mul_);
        detail::secure_zero_scalar(bend_start_cents_);
        detail::secure_zero_scalar(bend_end_cents_);
    }

    void set_noise_cutoff_hz(double cutoff_hz) {
        double valid_hz = validate_frequency_hz("noise_cutoff_hz", cutoff_hz, sample_rate_hz_);
        noise_lp_alpha_ = compute_noise_lp_alpha(sample_rate_hz_, valid_hz);
    }

    void trigger(double velocity, double pulse_ms, double noise_amp,
                 double noise_decay_ms, double bend_start_cents,
                 double bend_end_cents, double bend_decay_ms) {
        double vel = validate_unit("velocity", velocity);
        double p_ms = validate_positive_range_finite("pulse_ms", pulse_ms, 0.1, 40.0);
        double n_amp = validate_range_finite("noise_amp", noise_amp, 0.0, 2.0);
        double n_ms = validate_positive_range_finite("noise_decay_ms", noise_decay_ms, 0.1, 500.0);
        double b_start = validate_range_finite("bend_start_cents", bend_start_cents,
                                               -MAX_BEND_CENTS, MAX_BEND_CENTS);
        double b_end = validate_range_finite("bend_end_cents", bend_end_cents,
                                             -MAX_BEND_CENTS, MAX_BEND_CENTS);
        double b_ms = validate_positive_range_finite("bend_decay_ms", bend_decay_ms, 1.0, 2000.0);

        std::size_t p_samples = static_cast<std::size_t>(
            detail::d_clamp(detail::d_round((p_ms * 0.001) * sample_rate_hz_), 1.0, 2048.0));
        double n_samples = detail::d_max(n_ms * 0.001 * sample_rate_hz_, 1.0);
        double n_mul = detail::d_clamp(detail::d_exp(-1.0 / n_samples), 0.0, MAX_POLE_RADIUS);
        double b_mul = detail::d_clamp(
            detail::d_exp(-1.0 / (b_ms * 0.001 * sample_rate_hz_)), 0.0, MAX_POLE_RADIUS);

        pulse_total_ = p_samples;
        pulse_pos_ = 0u;
        pulse_amp_ = detail::flush_denormal_unchecked(
            vel * (detail::IND_PIO2 / static_cast<double>(p_samples)) * 0.45);
        noise_env_ = detail::flush_denormal_unchecked(vel);
        noise_decay_mul_ = n_mul;
        noise_amp_ = detail::flush_denormal_unchecked(
            n_amp * (1.0 / detail::d_sqrt(n_samples)) * 0.85);
        bend_env_ = 1.0;
        bend_decay_mul_ = b_mul;
        bend_start_cents_ = b_start;
        bend_end_cents_ = b_end;
    }

    void reset() noexcept {
        pulse_total_ = 0u;
        pulse_pos_ = 0u;
        pulse_amp_ = 0.0;
        noise_env_ = 0.0;
        noise_lp_state_ = 0.0;
        bend_env_ = 0.0;
    }

    std::pair<double, double> next_step() {
        double drive = 0.0;
        if (pulse_pos_ < pulse_total_ && pulse_total_ > 0u) {
            double phase = (static_cast<double>(pulse_pos_) + 0.5) / static_cast<double>(pulse_total_);
            drive += pulse_amp_ * detail::d_sin(detail::IND_PI * phase);
            pulse_pos_ += 1u;
        }
        if (noise_env_ > 0.0 || noise_lp_state_ != 0.0) {
            double raw_noise = 0.0;
            if (noise_env_ > 0.0) {
                raw_noise = noise_env_ * noise_amp_ * rng_.next_bipolar();
                noise_env_ = detail::flush_denormal_unchecked(noise_env_ * noise_decay_mul_);
            }
            double filtered = noise_lp_state_ + noise_lp_alpha_ * (raw_noise - noise_lp_state_);
            noise_lp_state_ = detail::flush_denormal_unchecked(filtered);
            drive += noise_lp_state_;
        }
        double bend_cents = bend_end_cents_;
        if (bend_env_ > 0.0) {
            double c = bend_end_cents_ + (bend_start_cents_ - bend_end_cents_) * bend_env_;
            bend_env_ = detail::flush_denormal_unchecked(bend_env_ * bend_decay_mul_);
            bend_cents = detail::flush_denormal_unchecked(c);
        }
        if (!detail::d_isfinite(drive) || !detail::d_isfinite(bend_cents)) {
            detail::fail(Error::NonFiniteOutput, "excitation", "non-finite excitation step");
        }
        return {detail::flush_denormal_unchecked(drive), bend_cents};
    }

    bool operator==(const StrikeExcitation& o) const noexcept {
        return detail::d_bits_equal(sample_rate_hz_, o.sample_rate_hz_)
            && pulse_total_ == o.pulse_total_
            && pulse_pos_ == o.pulse_pos_
            && detail::d_bits_equal(pulse_amp_, o.pulse_amp_)
            && detail::d_bits_equal(noise_env_, o.noise_env_)
            && detail::d_bits_equal(noise_decay_mul_, o.noise_decay_mul_)
            && detail::d_bits_equal(noise_amp_, o.noise_amp_)
            && detail::d_bits_equal(noise_lp_state_, o.noise_lp_state_)
            && detail::d_bits_equal(noise_lp_alpha_, o.noise_lp_alpha_)
            && detail::d_bits_equal(bend_env_, o.bend_env_)
            && detail::d_bits_equal(bend_decay_mul_, o.bend_decay_mul_)
            && detail::d_bits_equal(bend_start_cents_, o.bend_start_cents_)
            && detail::d_bits_equal(bend_end_cents_, o.bend_end_cents_)
            && rng_ == o.rng_;
    }
    bool operator!=(const StrikeExcitation& o) const noexcept { return !(*this == o); }

private:
    static double compute_noise_lp_alpha(double sr, double cutoff_hz) noexcept {
        return detail::d_clamp(
            1.0 - detail::d_exp(-(2.0 * detail::IND_PI) * cutoff_hz / sr), 1.0e-6, 1.0);
    }

    double sample_rate_hz_;
    std::size_t pulse_total_;
    std::size_t pulse_pos_;
    double pulse_amp_;
    double noise_env_;
    double noise_decay_mul_;
    double noise_amp_;
    double noise_lp_state_;
    double noise_lp_alpha_;
    double bend_env_;
    double bend_decay_mul_;
    double bend_start_cents_;
    double bend_end_cents_;
    SplitMix64 rng_;
};

// ================================================================== //
// Shared Modal Partial Tables                                        //
// ================================================================== //

namespace detail {

inline constexpr std::array<ModeSpec, 7> DAYAN_MODE_SPECS{{
    {1.00, 1.00, 0.38},
    {2.00, 0.72, 0.28},
    {3.00, 0.32, 0.13},
    {4.00, 0.11, 0.055},
    {5.00, 0.04, 0.028},
    {1.59, 0.13, 0.032},
    {2.92, 0.06, 0.020},
}};

inline constexpr std::array<ModeSpec, 5> BAYAN_MODE_SPECS{{
    {1.00, 1.60, 0.52},
    {1.58, 0.28, 0.18},
    {2.00, 0.18, 0.12},
    {2.68, 0.06, 0.045},
    {3.45, 0.03, 0.022},
}};

inline constexpr std::array<ModeSpec, 7> BARREL_TREBLE_SPECS{{
    {1.00, 1.05, 0.46},
    {2.00, 0.90, 0.38},
    {3.00, 0.65, 0.28},
    {4.00, 0.42, 0.20},
    {5.00, 0.25, 0.14},
    {1.52, 0.48, 0.30},
    {2.51, 0.34, 0.18},
}};

inline constexpr std::array<ModeSpec, 5> BARREL_BASS_SPECS{{
    {1.00, 1.25, 0.60},
    {1.48, 0.58, 0.34},
    {2.02, 0.46, 0.25},
    {2.75, 0.26, 0.13},
    {3.60, 0.15, 0.08},
}};

inline constexpr std::array<ModeSpec, 6> GHATAM_SHELL_SPECS{{
    {1.00, 0.85, 0.24},
    {2.76, 0.95, 0.20},
    {4.18, 0.72, 0.16},
    {5.92, 0.55, 0.12},
    {7.64, 0.38, 0.09},
    {9.35, 0.24, 0.06},
}};

inline constexpr std::array<ModeSpec, 5> KANJIRA_MEMBRANE_SPECS{{
    {1.00, 1.15, 0.32},
    {1.59, 0.72, 0.22},
    {2.14, 0.50, 0.16},
    {2.65, 0.34, 0.11},
    {3.16, 0.22, 0.07},
}};

inline constexpr std::array<ModeSpec, 4> KANJIRA_JINGLE_SPECS{{
    {2.10, 0.65, 0.09},
    {2.92, 0.72, 0.075},
    {3.81, 0.60, 0.06},
    {4.73, 0.48, 0.048},
}};

inline constexpr std::array<ModeSpec, 5> DHOLAK_TREBLE_SPECS{{
    {1.00, 1.00, 0.32},
    {1.72, 0.85, 0.24},
    {2.38, 0.62, 0.18},
    {3.12, 0.42, 0.12},
    {4.05, 0.24, 0.08},
}};

inline constexpr std::array<ModeSpec, 4> DHOLAK_BASS_SPECS{{
    {1.00, 1.20, 0.46},
    {1.56, 0.55, 0.26},
    {2.12, 0.38, 0.16},
    {2.88, 0.20, 0.09},
}};

template <typename DrumT>
inline void render_block_impl(DrumT& drum, double* output, std::size_t num_samples) {
    validate_block_len(num_samples);
    if (num_samples == 0u) return;
    if (output == nullptr) {
        fail(Error::NullPointer, "output", "null output buffer pointer");
    }
    std::size_t out_bytes = 0u;
    if (!checked_mul(num_samples, sizeof(double), out_bytes)) {
        fail(Error::CheckedOverflow, "num_samples", "output byte count overflow");
    }
    if (ptr_ranges_overlap(&drum, sizeof(drum), output, out_bytes)) {
        fail(Error::InvalidConfiguration, "output", "output buffer overlaps instrument");
    }
    for (std::size_t i = 0u; i < num_samples; ++i) {
        output[i] = drum.process_sample();
    }
}

} // namespace detail

// ================================================================== //
// 1. Tabla (Dayan, Bayan, Compound Strokes)                          //
// ================================================================== //

enum class DayanStroke { Na, Ta, Tin, Tun, Te, Ti, Re };
enum class BayanStroke { Ge, Ghe, Ke, Ka, Kat };

struct TablaStroke {
    enum class Kind { Dayan, Bayan, Dha, Dhin, Tit, Tirakit };
    Kind kind = Kind::Dha;
    DayanStroke dayan_stroke = DayanStroke::Na;
    BayanStroke bayan_stroke = BayanStroke::Ge;

    static constexpr TablaStroke Dayan(DayanStroke ds) noexcept {
        return {Kind::Dayan, ds, BayanStroke::Ge};
    }
    static constexpr TablaStroke Bayan(BayanStroke bs) noexcept {
        return {Kind::Bayan, DayanStroke::Na, bs};
    }
    static constexpr TablaStroke Dha() noexcept {
        return {Kind::Dha, DayanStroke::Na, BayanStroke::Ge};
    }
    static constexpr TablaStroke Dhin() noexcept {
        return {Kind::Dhin, DayanStroke::Na, BayanStroke::Ge};
    }
    static constexpr TablaStroke Tit() noexcept {
        return {Kind::Tit, DayanStroke::Na, BayanStroke::Ge};
    }
    static constexpr TablaStroke Tirakit() noexcept {
        return {Kind::Tirakit, DayanStroke::Na, BayanStroke::Ge};
    }

    bool operator==(const TablaStroke& o) const noexcept {
        return kind == o.kind && dayan_stroke == o.dayan_stroke && bayan_stroke == o.bayan_stroke;
    }
    bool operator!=(const TablaStroke& o) const noexcept { return !(*this == o); }
};

struct DayanConfig {
    double fundamental_hz = 293.66;
    double syahi_harmonics = 0.85;
    double damping = 0.25;
    std::uint64_t seed = UINT64_C(0x1D040001);

    DayanConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        DayanConfig c;
        c.fundamental_hz = validate_frequency_hz("dayan.fundamental_hz", fundamental_hz, sr);
        c.syahi_harmonics = validate_unit("dayan.syahi_harmonics", syahi_harmonics);
        c.damping = validate_unit("dayan.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const DayanConfig& o) const noexcept {
        return detail::d_bits_equal(fundamental_hz, o.fundamental_hz)
            && detail::d_bits_equal(syahi_harmonics, o.syahi_harmonics)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
    bool operator!=(const DayanConfig& o) const noexcept { return !(*this == o); }
};

struct BayanConfig {
    double fundamental_hz = 82.41;
    double cavity_hz = 96.0;
    double cavity_coupling = 0.55;
    double heel_pressure = 0.25;
    double damping = 0.18;
    std::uint64_t seed = UINT64_C(0x1D040002);

    BayanConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        BayanConfig c;
        c.fundamental_hz = validate_frequency_hz("bayan.fundamental_hz", fundamental_hz, sr);
        c.cavity_hz = validate_frequency_hz("bayan.cavity_hz", cavity_hz, sr);
        c.cavity_coupling = validate_coupling("bayan.cavity_coupling", cavity_coupling);
        c.heel_pressure = validate_unit("bayan.heel_pressure", heel_pressure);
        c.damping = validate_unit("bayan.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const BayanConfig& o) const noexcept {
        return detail::d_bits_equal(fundamental_hz, o.fundamental_hz)
            && detail::d_bits_equal(cavity_hz, o.cavity_hz)
            && detail::d_bits_equal(cavity_coupling, o.cavity_coupling)
            && detail::d_bits_equal(heel_pressure, o.heel_pressure)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
    bool operator!=(const BayanConfig& o) const noexcept { return !(*this == o); }
};

struct TablaConfig {
    DayanConfig dayan{};
    BayanConfig bayan{};
    double dayan_level = 0.72;
    double bayan_level = 1.25;

    TablaConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        TablaConfig c;
        c.dayan = dayan.validate(sr);
        c.bayan = bayan.validate(sr);
        c.dayan_level = validate_range_finite("tabla.dayan_level", dayan_level, 0.0, 2.0);
        c.bayan_level = validate_range_finite("tabla.bayan_level", bayan_level, 0.0, 2.0);
        return c;
    }

    bool operator==(const TablaConfig& o) const noexcept {
        return dayan == o.dayan
            && bayan == o.bayan
            && detail::d_bits_equal(dayan_level, o.dayan_level)
            && detail::d_bits_equal(bayan_level, o.bayan_level);
    }
    bool operator!=(const TablaConfig& o) const noexcept { return !(*this == o); }
};

class Dayan {
public:
    Dayan(double sample_rate_hz, const DayanConfig& config = DayanConfig{})
        : config_(config.validate(sample_rate_hz)),
          bank_(ModalBank::from_specs(sample_rate_hz, config_.fundamental_hz,
                                      detail::DAYAN_MODE_SPECS.data(),
                                      detail::DAYAN_MODE_SPECS.size())),
          excitation_(sample_rate_hz, config_.seed),
          stroke_decay_scale_(1.0),
          last_bend_cents_(0.0),
          bend_dirty_(false) {
        excitation_.set_noise_cutoff_hz(2200.0);
    }

    Dayan(const Dayan&) = default;
    Dayan& operator=(const Dayan&) = default;
    Dayan(Dayan&&) noexcept = default;
    Dayan& operator=(Dayan&&) noexcept = default;
    ~Dayan() noexcept {
        detail::secure_zero_bytes(&config_, sizeof(config_));
        detail::secure_zero_scalar(stroke_decay_scale_);
        detail::secure_zero_scalar(last_bend_cents_);
        detail::secure_zero_scalar(bend_dirty_);
    }

    void trigger(DayanStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double h = config_.syahi_harmonics;
        double damp_factor = 1.15 - 0.70 * config_.damping;
        std::array<double, 7> w{};
        double stroke_decay = 0.0;
        double pulse_ms = 0.0;
        double noise_amp = 0.0;
        double noise_ms = 0.0;
        double b_start = 0.0;
        double b_end = 0.0;
        double b_ms = 20.0;

        switch (stroke) {
            case DayanStroke::Na:
            case DayanStroke::Ta:
                w = {0.48, 1.05 * h + 0.15, 0.50 * h, 0.18 * h, 0.07 * h, 0.20, 0.10};
                stroke_decay = 0.85; pulse_ms = 2.4; noise_amp = 0.16; noise_ms = 5.0;
                b_start = 35.0; b_end = 0.0; b_ms = 18.0;
                break;
            case DayanStroke::Tin:
                w = {0.95, 1.05 * h + 0.1, 0.68 * h, 0.35 * h, 0.18 * h, 0.25, 0.14};
                stroke_decay = 1.25; pulse_ms = 3.0; noise_amp = 0.11; noise_ms = 7.0;
                b_start = 35.0; b_end = 0.0; b_ms = 18.0;
                break;
            case DayanStroke::Tun:
                w = {1.30, 0.45 * h, 0.22 * h, 0.10 * h, 0.05 * h, 0.12, 0.06};
                stroke_decay = 1.45; pulse_ms = 3.2; noise_amp = 0.08; noise_ms = 6.0;
                b_start = 0.0; b_end = 0.0; b_ms = 20.0;
                break;
            case DayanStroke::Te:
            case DayanStroke::Ti:
                w = {0.32, 0.22, 0.14, 0.08, 0.04, 0.62, 0.48};
                stroke_decay = 0.14; pulse_ms = 1.1; noise_amp = 0.55; noise_ms = 3.5;
                b_start = 0.0; b_end = 0.0; b_ms = 20.0;
                break;
            case DayanStroke::Re:
                w = {0.26, 0.28, 0.16, 0.09, 0.05, 0.50, 0.38};
                stroke_decay = 0.18; pulse_ms = 1.2; noise_amp = 0.48; noise_ms = 3.8;
                b_start = 0.0; b_end = 0.0; b_ms = 20.0;
                break;
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid DayanStroke");
        }

        double decay_scale = detail::d_clamp(stroke_decay * damp_factor, 0.02, 8.0);
        StrikeExcitation next_exc = excitation_;
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
        bank_.configure_stroke(w.data(), w.size(), decay_scale);
        excitation_ = next_exc;
        stroke_decay_scale_ = decay_scale;
        bend_dirty_ = true;
    }

    void reset() noexcept {
        bank_.reset();
        excitation_.reset();
        stroke_decay_scale_ = 1.0;
        last_bend_cents_ = 0.0;
        bend_dirty_ = false;
    }

    double sample_rate_hz() const noexcept { return bank_.sample_rate_hz(); }
    double max_pole_radius() const noexcept { return bank_.max_pole_radius(); }

    double process_sample() {
        auto step = excitation_.next_step();
        double target_cents = detail::flush_denormal_unchecked(
            detail::d_clamp(step.second, -1200.0, 1200.0));
        if (bend_dirty_ || detail::d_abs(target_cents - last_bend_cents_) > 0.25) {
            double ratio = cents_to_ratio(target_cents);
            bank_.modulate_in_place(ratio, stroke_decay_scale_);
            last_bend_cents_ = target_cents;
            bend_dirty_ = false;
        }
        double out = bank_.process_sample(step.first);
        return safe_soft_clip(out * 0.72);
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Dayan& o) const noexcept {
        return config_ == o.config_ && bank_ == o.bank_ && excitation_ == o.excitation_
            && detail::d_bits_equal(stroke_decay_scale_, o.stroke_decay_scale_)
            && detail::d_bits_equal(last_bend_cents_, o.last_bend_cents_)
            && bend_dirty_ == o.bend_dirty_;
    }
    bool operator!=(const Dayan& o) const noexcept { return !(*this == o); }

private:
    DayanConfig config_;
    ModalBank bank_;
    StrikeExcitation excitation_;
    double stroke_decay_scale_{1.0};
    double last_bend_cents_{0.0};
    bool bend_dirty_{false};
};

class Bayan {
public:
    Bayan(double sample_rate_hz, const BayanConfig& config = BayanConfig{})
        : config_(config.validate(sample_rate_hz)),
          bank_(ModalBank::from_specs(sample_rate_hz, config_.fundamental_hz,
                                      detail::BAYAN_MODE_SPECS.data(),
                                      detail::BAYAN_MODE_SPECS.size())),
          cavity_(sample_rate_hz, config_.cavity_hz, 0.42, config_.cavity_coupling, 0.65),
          excitation_(sample_rate_hz, config_.seed),
          stroke_decay_scale_(1.0),
          last_bend_cents_(0.0),
          bend_dirty_(false) {
        excitation_.set_noise_cutoff_hz(700.0);
    }

    Bayan(const Bayan&) = default;
    Bayan& operator=(const Bayan&) = default;
    Bayan(Bayan&&) noexcept = default;
    Bayan& operator=(Bayan&&) noexcept = default;
    ~Bayan() noexcept {
        detail::secure_zero_bytes(&config_, sizeof(config_));
        detail::secure_zero_scalar(stroke_decay_scale_);
        detail::secure_zero_scalar(last_bend_cents_);
        detail::secure_zero_scalar(bend_dirty_);
    }

    void set_heel_pressure(double heel_pressure) {
        config_.heel_pressure = validate_unit("bayan.heel_pressure", heel_pressure);
        bend_dirty_ = true;
    }

    double sample_rate_hz() const noexcept { return bank_.sample_rate_hz(); }

    void trigger(BayanStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double damp_factor = 1.15 - 0.65 * config_.damping;
        std::array<double, 5> w{};
        double stroke_decay = 0.0;
        double pulse_ms = 0.0;
        double noise_amp = 0.0;
        double noise_ms = 0.0;
        double b_start = 0.0;
        double b_end = 0.0;
        double b_ms = 0.0;

        switch (stroke) {
            case BayanStroke::Ge:
                w = {1.20, 0.52, 0.45, 0.20, 0.10};
                stroke_decay = 1.15; pulse_ms = 8.0; noise_amp = 0.08; noise_ms = 7.0;
                b_start = -110.0; b_end = 170.0; b_ms = 140.0;
                break;
            case BayanStroke::Ghe:
                w = {1.35, 0.62, 0.52, 0.25, 0.14};
                stroke_decay = 1.28; pulse_ms = 8.8; noise_amp = 0.10; noise_ms = 8.0;
                b_start = -110.0; b_end = 170.0; b_ms = 140.0;
                break;
            case BayanStroke::Ke:
            case BayanStroke::Ka:
                w = {0.24, 0.18, 0.16, 0.42, 0.35};
                stroke_decay = 0.12; pulse_ms = 1.6; noise_amp = 0.65; noise_ms = 5.0;
                b_start = 0.0; b_end = 0.0; b_ms = 15.0;
                break;
            case BayanStroke::Kat:
                w = {0.30, 0.36, 0.28, 0.55, 0.42};
                stroke_decay = 0.20; pulse_ms = 1.4; noise_amp = 0.58; noise_ms = 4.5;
                b_start = 60.0; b_end = 0.0; b_ms = 25.0;
                break;
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid BayanStroke");
        }

        double decay_scale = detail::d_clamp(stroke_decay * damp_factor, 0.02, 8.0);
        StrikeExcitation next_exc = excitation_;
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
        bank_.configure_stroke(w.data(), w.size(), decay_scale);
        excitation_ = next_exc;
        stroke_decay_scale_ = decay_scale;
        bend_dirty_ = true;
    }

    void reset() noexcept {
        bank_.reset();
        cavity_.reset();
        excitation_.reset();
        stroke_decay_scale_ = 1.0;
        last_bend_cents_ = 0.0;
        bend_dirty_ = false;
    }

    double max_pole_radius() const noexcept {
        return detail::d_max(bank_.max_pole_radius(), cavity_.pole_radius());
    }

    double process_sample() {
        auto step = excitation_.next_step();
        double heel_cents = config_.heel_pressure * 260.0;
        double target_cents = detail::flush_denormal_unchecked(
            detail::d_clamp(step.second + heel_cents, -1200.0, 1200.0));
        if (bend_dirty_ || detail::d_abs(target_cents - last_bend_cents_) > 0.25) {
            double ratio = cents_to_ratio(target_cents);
            bank_.modulate_in_place(ratio, stroke_decay_scale_);
            cavity_.modulate(detail::d_sqrt(ratio), 1.0);
            last_bend_cents_ = target_cents;
            bend_dirty_ = false;
        }
        double mem = bank_.process_sample_coupled(step.first, cavity_.membrane_feedback());
        double cav = cavity_.process_sample(mem);
        return safe_soft_clip((mem + cav) * 0.92);
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Bayan& o) const noexcept {
        return config_ == o.config_ && bank_ == o.bank_ && cavity_ == o.cavity_
            && excitation_ == o.excitation_
            && detail::d_bits_equal(stroke_decay_scale_, o.stroke_decay_scale_)
            && detail::d_bits_equal(last_bend_cents_, o.last_bend_cents_)
            && bend_dirty_ == o.bend_dirty_;
    }
    bool operator!=(const Bayan& o) const noexcept { return !(*this == o); }

private:
    BayanConfig config_;
    ModalBank bank_;
    HelmholtzCavity cavity_;
    StrikeExcitation excitation_;
    double stroke_decay_scale_{1.0};
    double last_bend_cents_;
    bool bend_dirty_;
};

class Tabla {
public:
    Tabla(double sample_rate_hz, const TablaConfig& config = TablaConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          validated_(config.validate(sample_rate_hz_)),
          dayan_(sample_rate_hz_, validated_.dayan),
          bayan_(sample_rate_hz_, validated_.bayan),
          dayan_level_(validated_.dayan_level),
          bayan_level_(validated_.bayan_level) {}

    Tabla(const Tabla&) = default;
    Tabla& operator=(const Tabla&) = default;
    Tabla(Tabla&&) noexcept = default;
    Tabla& operator=(Tabla&&) noexcept = default;
    ~Tabla() noexcept {
        detail::secure_zero_bytes(&validated_, sizeof(validated_));
        detail::secure_zero_bytes(micro_taps_.data(), micro_taps_.size() * sizeof(MicroTap));
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(dayan_level_);
        detail::secure_zero_scalar(bayan_level_);
    }

    void set_heel_pressure(double heel_pressure) {
        bayan_.set_heel_pressure(heel_pressure);
    }

    void trigger(TablaStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        std::array<MicroTap, 4> next_taps{};

        switch (stroke.kind) {
            case TablaStroke::Kind::Dayan:
                dayan_.trigger(stroke.dayan_stroke, vel);
                break;
            case TablaStroke::Kind::Bayan:
                bayan_.trigger(stroke.bayan_stroke, vel);
                break;
            case TablaStroke::Kind::Dha:
                dayan_.trigger(DayanStroke::Na, vel);
                bayan_.trigger(BayanStroke::Ge, vel);
                break;
            case TablaStroke::Kind::Dhin:
                dayan_.trigger(DayanStroke::Tin, vel);
                bayan_.trigger(BayanStroke::Ge, vel);
                break;
            case TablaStroke::Kind::Tit: {
                std::size_t delay = static_cast<std::size_t>(
                    detail::d_max(detail::d_round(0.045 * sample_rate_hz_), 1.0));
                dayan_.trigger(DayanStroke::Te, vel);
                next_taps[0] = {delay, TablaStroke::Dayan(DayanStroke::Re), vel * 0.82, true};
                break;
            }
            case TablaStroke::Kind::Tirakit: {
                std::size_t step = static_cast<std::size_t>(
                    detail::d_max(detail::d_round(0.032 * sample_rate_hz_), 1.0));
                dayan_.trigger(DayanStroke::Ti, vel);
                next_taps[0] = {step, TablaStroke::Dayan(DayanStroke::Re), vel * 0.80, true};
                next_taps[1] = {step * 2u, TablaStroke::Bayan(BayanStroke::Ke), vel * 0.85, true};
                next_taps[2] = {step * 3u, TablaStroke::Dayan(DayanStroke::Ta), vel * 0.90, true};
                break;
            }
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid TablaStroke");
        }
        micro_taps_ = next_taps;
    }

    void reset() noexcept {
        dayan_.reset();
        bayan_.reset();
        micro_taps_.fill(MicroTap{});
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double max_pole_radius() const noexcept {
        return detail::d_max(dayan_.max_pole_radius(), bayan_.max_pole_radius());
    }

    double process_sample() {
        for (auto& tap : micro_taps_) {
            if (tap.active) {
                if (tap.remaining_samples <= 1u) {
                    tap.active = false;
                    if (tap.stroke.kind == TablaStroke::Kind::Dayan) {
                        dayan_.trigger(tap.stroke.dayan_stroke, tap.velocity);
                    } else if (tap.stroke.kind == TablaStroke::Kind::Bayan) {
                        bayan_.trigger(tap.stroke.bayan_stroke, tap.velocity);
                    }
                } else {
                    tap.remaining_samples -= 1u;
                }
            }
        }
        double d = dayan_.process_sample();
        double b = bayan_.process_sample();
        return safe_soft_clip(d * dayan_level_ + b * bayan_level_);
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Tabla& o) const noexcept {
        return detail::d_bits_equal(sample_rate_hz_, o.sample_rate_hz_)
            && dayan_ == o.dayan_ && bayan_ == o.bayan_
            && detail::d_bits_equal(dayan_level_, o.dayan_level_)
            && detail::d_bits_equal(bayan_level_, o.bayan_level_)
            && micro_taps_ == o.micro_taps_;
    }
    bool operator!=(const Tabla& o) const noexcept { return !(*this == o); }

private:
    struct MicroTap {
        std::size_t remaining_samples = 0u;
        TablaStroke stroke = TablaStroke::Dayan(DayanStroke::Re);
        double velocity = 0.0;
        bool active = false;

        bool operator==(const MicroTap& o) const noexcept {
            return remaining_samples == o.remaining_samples
                && stroke == o.stroke
                && detail::d_bits_equal(velocity, o.velocity)
                && active == o.active;
        }
    };

    double sample_rate_hz_;
    TablaConfig validated_;
    Dayan dayan_;
    Bayan bayan_;
    double dayan_level_;
    double bayan_level_;
    std::array<MicroTap, 4> micro_taps_{};
};

// ================================================================== //
// 2. BarrelDrumCore (Mridangam & Pakhawaj)                           //
// ================================================================== //

namespace detail {

class BarrelDrumCore {
public:
    BarrelDrumCore(double sr, double treble_hz, double bass_hz, double cavity_hz,
                   double cavity_coupling, double gumki_pressure, std::uint64_t seed)
        : treble_bank_(ModalBank::from_specs(sr, treble_hz, BARREL_TREBLE_SPECS.data(),
                                             BARREL_TREBLE_SPECS.size())),
          bass_bank_(ModalBank::from_specs(sr, bass_hz, BARREL_BASS_SPECS.data(),
                                           BARREL_BASS_SPECS.size())),
          cavity_(sr, cavity_hz, 0.45, cavity_coupling, 0.55),
          treble_exc_(sr, seed),
          bass_exc_(sr, seed ^ UINT64_C(0x9E3779B97F4A7C15)),
          gumki_pressure_(gumki_pressure),
          last_bass_bend_cents_(0.0),
          bend_dirty_(false) {}

    BarrelDrumCore(const BarrelDrumCore&) = default;
    BarrelDrumCore& operator=(const BarrelDrumCore&) = default;
    BarrelDrumCore(BarrelDrumCore&&) noexcept = default;
    BarrelDrumCore& operator=(BarrelDrumCore&&) noexcept = default;
    ~BarrelDrumCore() noexcept {
        detail::secure_zero_scalar(gumki_pressure_);
        detail::secure_zero_scalar(last_bass_bend_cents_);
        detail::secure_zero_scalar(bend_dirty_);
    }

    void set_gumki_pressure(double pressure) {
        gumki_pressure_ = validate_unit("gumki_pressure", pressure);
        bend_dirty_ = true;
    }

    double sample_rate_hz() const noexcept { return treble_bank_.sample_rate_hz(); }

    void reset() noexcept {
        treble_bank_.reset();
        bass_bank_.reset();
        cavity_.reset();
        treble_exc_.reset();
        bass_exc_.reset();
        last_bass_bend_cents_ = 0.0;
        bend_dirty_ = false;
    }

    double max_pole_radius() const noexcept {
        return d_max(treble_bank_.max_pole_radius(),
                     d_max(bass_bank_.max_pole_radius(), cavity_.pole_radius()));
    }

    void trigger_treble(double velocity, const std::array<double, 7>& weights,
                        double decay_scale, double pulse_ms, double noise_amp,
                        double noise_ms) {
        StrikeExcitation next_exc = treble_exc_;
        next_exc.trigger(velocity, pulse_ms, noise_amp, noise_ms, 0.0, 0.0, 20.0);
        treble_bank_.configure_stroke(weights.data(), weights.size(), decay_scale);
        treble_exc_ = next_exc;
    }

    void trigger_bass(double velocity, const std::array<double, 5>& weights,
                      double decay_scale, double pulse_ms, double noise_amp,
                      double noise_ms, double b_start, double b_end, double b_ms) {
        StrikeExcitation next_exc = bass_exc_;
        next_exc.trigger(velocity, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
        bass_bank_.configure_stroke(weights.data(), weights.size(), decay_scale);
        bass_exc_ = next_exc;
        bend_dirty_ = true;
    }

    double process_sample(double treble_mix, double bass_mix) {
        auto t_step = treble_exc_.next_step();
        auto b_step = bass_exc_.next_step();
        double target_cents = flush_denormal_unchecked(
            d_clamp(b_step.second + gumki_pressure_ * 140.0, -1200.0, 1200.0));
        if (bend_dirty_ || d_abs(target_cents - last_bass_bend_cents_) > 0.25) {
            double ratio = cents_to_ratio(target_cents);
            bass_bank_.modulate_in_place(ratio, 1.0);
            cavity_.modulate(d_sqrt(ratio), 1.0);
            last_bass_bend_cents_ = target_cents;
            bend_dirty_ = false;
        }
        double fb = cavity_.membrane_feedback();
        double t_out = treble_bank_.process_sample_coupled(t_step.first, fb * 0.25);
        double b_out = bass_bank_.process_sample_coupled(b_step.first, fb);
        double cav_out = cavity_.process_sample(b_out + t_out * 0.2);
        return safe_soft_clip(t_out * treble_mix + (b_out + cav_out) * bass_mix);
    }

    bool operator==(const BarrelDrumCore& o) const noexcept {
        return treble_bank_ == o.treble_bank_ && bass_bank_ == o.bass_bank_
            && cavity_ == o.cavity_ && treble_exc_ == o.treble_exc_
            && bass_exc_ == o.bass_exc_
            && d_bits_equal(gumki_pressure_, o.gumki_pressure_)
            && d_bits_equal(last_bass_bend_cents_, o.last_bass_bend_cents_)
            && bend_dirty_ == o.bend_dirty_;
    }

private:
    ModalBank treble_bank_;
    ModalBank bass_bank_;
    HelmholtzCavity cavity_;
    StrikeExcitation treble_exc_;
    StrikeExcitation bass_exc_;
    double gumki_pressure_;
    double last_bass_bend_cents_;
    bool bend_dirty_;
};

} // namespace detail

// ================================================================== //
// 3. Mridangam, Pakhawaj, Ghatam, Kanjira, Dholak                    //
// ================================================================== //

enum class MridangamStroke { Tha, Thom, Nam, Dhin, Chapu, Gumki, Ki, Ta };

struct MridangamConfig {
    double treble_hz = 261.63;
    double bass_hz = 87.31;
    double cavity_hz = 118.0;
    double cavity_coupling = 0.45;
    double gumki_pressure = 0.30;
    double damping = 0.22;
    std::uint64_t seed = UINT64_C(0x1D040010);

    MridangamConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        MridangamConfig c;
        c.treble_hz = validate_frequency_hz("mridangam.treble_hz", treble_hz, sr);
        c.bass_hz = validate_frequency_hz("mridangam.bass_hz", bass_hz, sr);
        c.cavity_hz = validate_frequency_hz("mridangam.cavity_hz", cavity_hz, sr);
        c.cavity_coupling = validate_coupling("mridangam.cavity_coupling", cavity_coupling);
        c.gumki_pressure = validate_unit("mridangam.gumki_pressure", gumki_pressure);
        c.damping = validate_unit("mridangam.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const MridangamConfig& o) const noexcept {
        return detail::d_bits_equal(treble_hz, o.treble_hz)
            && detail::d_bits_equal(bass_hz, o.bass_hz)
            && detail::d_bits_equal(cavity_hz, o.cavity_hz)
            && detail::d_bits_equal(cavity_coupling, o.cavity_coupling)
            && detail::d_bits_equal(gumki_pressure, o.gumki_pressure)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
};

class Mridangam {
public:
    Mridangam(double sample_rate_hz, const MridangamConfig& config = MridangamConfig{})
        : config_(config.validate(sample_rate_hz)),
          core_(sample_rate_hz, config_.treble_hz, config_.bass_hz, config_.cavity_hz,
                config_.cavity_coupling, config_.gumki_pressure, config_.seed) {}

    Mridangam(const Mridangam&) = default;
    Mridangam& operator=(const Mridangam&) = default;
    Mridangam(Mridangam&&) noexcept = default;
    Mridangam& operator=(Mridangam&&) noexcept = default;
    ~Mridangam() noexcept { detail::secure_zero_bytes(&config_, sizeof(config_)); }

    void set_gumki_pressure(double pressure) {
        double p = validate_unit("mridangam.gumki_pressure", pressure);
        core_.set_gumki_pressure(p);
        config_.gumki_pressure = p;
    }

    void trigger(MridangamStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double damp = 1.15 - 0.65 * config_.damping;
        switch (stroke) {
            case MridangamStroke::Tha:
                core_.trigger_bass(vel, {0.45, 0.38, 0.30, 0.55, 0.40},
                                   detail::d_clamp(0.14 * damp, 0.02, 8.0),
                                   2.0, 0.68, 5.5, 0.0, 0.0, 20.0);
                break;
            case MridangamStroke::Thom:
                core_.trigger_bass(vel, {1.30, 0.60, 0.45, 0.22, 0.10},
                                   detail::d_clamp(1.25 * damp, 0.02, 8.0),
                                   5.2, 0.18, 9.0, 280.0, 0.0, 140.0);
                break;
            case MridangamStroke::Gumki: {
                double sweep = 220.0 + config_.gumki_pressure * 480.0;
                core_.trigger_bass(vel, {1.35, 0.65, 0.48, 0.24, 0.12},
                                   detail::d_clamp(1.30 * damp, 0.02, 8.0),
                                   5.0, 0.16, 8.5, -160.0, sweep, 160.0);
                break;
            }
            case MridangamStroke::Nam:
                core_.trigger_treble(vel, {0.35, 1.25, 1.00, 0.55, 0.28, 0.30, 0.20},
                                     detail::d_clamp(0.95 * damp, 0.02, 8.0),
                                     1.5, 0.34, 5.0);
                break;
            case MridangamStroke::Chapu:
                core_.trigger_treble(vel, {0.30, 1.15, 0.85, 0.45, 0.25, 1.10, 0.72},
                                     detail::d_clamp(1.35 * damp, 0.02, 8.0),
                                     1.6, 0.26, 5.5);
                break;
            case MridangamStroke::Dhin:
                core_.trigger_treble(vel, {0.95, 1.05, 0.75, 0.40, 0.20, 0.32, 0.18},
                                     detail::d_clamp(1.15 * damp, 0.02, 8.0),
                                     1.8, 0.28, 5.5);
                core_.trigger_bass(vel, {1.25, 0.58, 0.42, 0.20, 0.10},
                                   detail::d_clamp(1.20 * damp, 0.02, 8.0),
                                   5.0, 0.18, 8.5, 240.0, 0.0, 130.0);
                break;
            case MridangamStroke::Ki:
            case MridangamStroke::Ta:
                core_.trigger_treble(vel, {0.30, 0.26, 0.18, 0.10, 0.05, 0.48, 0.36},
                                     detail::d_clamp(0.16 * damp, 0.02, 8.0),
                                     1.2, 0.56, 4.0);
                break;
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid MridangamStroke");
        }
    }

    void reset() noexcept { core_.reset(); }
    double sample_rate_hz() const noexcept { return core_.sample_rate_hz(); }
    double max_pole_radius() const noexcept { return core_.max_pole_radius(); }
    double process_sample() { return core_.process_sample(0.85, 0.90); }
    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Mridangam& o) const noexcept {
        return config_ == o.config_ && core_ == o.core_;
    }
    bool operator!=(const Mridangam& o) const noexcept { return !(*this == o); }

private:
    MridangamConfig config_;
    detail::BarrelDrumCore core_;
};

enum class PakhawajStroke { Ta, Na, Dhin, Dha, Kat, Thom, Ge, Ti, Ra, Ki };

struct PakhawajConfig {
    double dayan_hz = 174.61;
    double bayan_hz = 65.41;
    double cavity_hz = 96.0;
    double cavity_coupling = 0.50;
    double gumki_pressure = 0.25;
    double damping = 0.20;
    std::uint64_t seed = UINT64_C(0x1D040020);

    PakhawajConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        PakhawajConfig c;
        c.dayan_hz = validate_frequency_hz("pakhawaj.dayan_hz", dayan_hz, sr);
        c.bayan_hz = validate_frequency_hz("pakhawaj.bayan_hz", bayan_hz, sr);
        c.cavity_hz = validate_frequency_hz("pakhawaj.cavity_hz", cavity_hz, sr);
        c.cavity_coupling = validate_coupling("pakhawaj.cavity_coupling", cavity_coupling);
        c.gumki_pressure = validate_unit("pakhawaj.gumki_pressure", gumki_pressure);
        c.damping = validate_unit("pakhawaj.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const PakhawajConfig& o) const noexcept {
        return detail::d_bits_equal(dayan_hz, o.dayan_hz)
            && detail::d_bits_equal(bayan_hz, o.bayan_hz)
            && detail::d_bits_equal(cavity_hz, o.cavity_hz)
            && detail::d_bits_equal(cavity_coupling, o.cavity_coupling)
            && detail::d_bits_equal(gumki_pressure, o.gumki_pressure)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
};

class Pakhawaj {
public:
    Pakhawaj(double sample_rate_hz, const PakhawajConfig& config = PakhawajConfig{})
        : config_(config.validate(sample_rate_hz)),
          core_(sample_rate_hz, config_.dayan_hz, config_.bayan_hz, config_.cavity_hz,
                config_.cavity_coupling, config_.gumki_pressure, config_.seed) {}

    Pakhawaj(const Pakhawaj&) = default;
    Pakhawaj& operator=(const Pakhawaj&) = default;
    Pakhawaj(Pakhawaj&&) noexcept = default;
    Pakhawaj& operator=(Pakhawaj&&) noexcept = default;
    ~Pakhawaj() noexcept { detail::secure_zero_bytes(&config_, sizeof(config_)); }

    void set_gumki_pressure(double pressure) {
        double p = validate_unit("pakhawaj.gumki_pressure", pressure);
        core_.set_gumki_pressure(p);
        config_.gumki_pressure = p;
    }

    void trigger(PakhawajStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double damp = 1.15 - 0.65 * config_.damping;
        switch (stroke) {
            case PakhawajStroke::Ta:
            case PakhawajStroke::Na:
                core_.trigger_treble(vel, {0.32, 1.25, 0.98, 0.52, 0.25, 0.35, 0.22},
                                     detail::d_clamp(1.05 * damp, 0.02, 8.0),
                                     1.8, 0.35, 6.0);
                break;
            case PakhawajStroke::Thom:
            case PakhawajStroke::Ge:
                core_.trigger_bass(vel, {1.35, 0.62, 0.48, 0.24, 0.12},
                                   detail::d_clamp(1.35 * damp, 0.02, 8.0),
                                   5.8, 0.20, 10.0, 310.0, 0.0, 160.0);
                break;
            case PakhawajStroke::Dha:
            case PakhawajStroke::Dhin: {
                std::array<double, 7> tw = (stroke == PakhawajStroke::Dhin)
                    ? std::array<double, 7>{1.05, 1.00, 0.72, 0.38, 0.18, 0.24, 0.14}
                    : std::array<double, 7>{0.38, 1.22, 0.95, 0.50, 0.24, 0.34, 0.20};
                core_.trigger_treble(vel, tw, detail::d_clamp(1.15 * damp, 0.02, 8.0),
                                     1.9, 0.32, 6.0);
                core_.trigger_bass(vel, {1.35, 0.60, 0.45, 0.22, 0.11},
                                   detail::d_clamp(1.32 * damp, 0.02, 8.0),
                                   5.6, 0.20, 10.0, 290.0, 0.0, 155.0);
                break;
            }
            case PakhawajStroke::Kat:
                core_.trigger_bass(vel, {0.40, 0.45, 0.38, 0.58, 0.44},
                                   detail::d_clamp(0.18 * damp, 0.02, 8.0),
                                   1.8, 0.72, 5.0, 50.0, 0.0, 25.0);
                break;
            case PakhawajStroke::Ti:
            case PakhawajStroke::Ra:
            case PakhawajStroke::Ki:
                core_.trigger_treble(vel, {0.34, 0.28, 0.18, 0.10, 0.05, 0.52, 0.40},
                                     detail::d_clamp(0.17 * damp, 0.02, 8.0),
                                     1.3, 0.58, 4.2);
                break;
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid PakhawajStroke");
        }
    }

    void reset() noexcept { core_.reset(); }
    double sample_rate_hz() const noexcept { return core_.sample_rate_hz(); }
    double max_pole_radius() const noexcept { return core_.max_pole_radius(); }
    double process_sample() { return core_.process_sample(0.84, 0.95); }
    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Pakhawaj& o) const noexcept {
        return config_ == o.config_ && core_ == o.core_;
    }
    bool operator!=(const Pakhawaj& o) const noexcept { return !(*this == o); }

private:
    PakhawajConfig config_;
    detail::BarrelDrumCore core_;
};

enum class GhatamStroke { Tha, Ki, Ta, Nam, Gumki };

struct GhatamConfig {
    double shell_hz = 392.0;
    double cavity_hz = 110.0;
    double cavity_coupling = 0.52;
    double gumki_pressure = 0.25;
    double damping = 0.18;
    std::uint64_t seed = UINT64_C(0x1D040030);

    GhatamConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        GhatamConfig c;
        c.shell_hz = validate_frequency_hz("ghatam.shell_hz", shell_hz, sr);
        c.cavity_hz = validate_frequency_hz("ghatam.cavity_hz", cavity_hz, sr);
        c.cavity_coupling = validate_coupling("ghatam.cavity_coupling", cavity_coupling);
        c.gumki_pressure = validate_unit("ghatam.gumki_pressure", gumki_pressure);
        c.damping = validate_unit("ghatam.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const GhatamConfig& o) const noexcept {
        return detail::d_bits_equal(shell_hz, o.shell_hz)
            && detail::d_bits_equal(cavity_hz, o.cavity_hz)
            && detail::d_bits_equal(cavity_coupling, o.cavity_coupling)
            && detail::d_bits_equal(gumki_pressure, o.gumki_pressure)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
};

class Ghatam {
public:
    Ghatam(double sample_rate_hz, const GhatamConfig& config = GhatamConfig{})
        : config_(config.validate(sample_rate_hz)),
          shell_(ModalBank::from_specs(sample_rate_hz, config_.shell_hz,
                                       detail::GHATAM_SHELL_SPECS.data(),
                                       detail::GHATAM_SHELL_SPECS.size())),
          cavity_(sample_rate_hz, config_.cavity_hz, 0.36, config_.cavity_coupling, 0.92),
          excitation_(sample_rate_hz, config_.seed),
          last_cavity_bend_cents_(0.0),
          bend_dirty_(false) {}

    Ghatam(const Ghatam&) = default;
    Ghatam& operator=(const Ghatam&) = default;
    Ghatam(Ghatam&&) noexcept = default;
    Ghatam& operator=(Ghatam&&) noexcept = default;
    ~Ghatam() noexcept {
        detail::secure_zero_bytes(&config_, sizeof(config_));
        detail::secure_zero_scalar(last_cavity_bend_cents_);
        detail::secure_zero_scalar(bend_dirty_);
    }

    void set_gumki_pressure(double pressure) {
        config_.gumki_pressure = validate_unit("ghatam.gumki_pressure", pressure);
        bend_dirty_ = true;
    }

    double sample_rate_hz() const noexcept { return shell_.sample_rate_hz(); }

    void trigger(GhatamStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double damp = 1.15 - 0.60 * config_.damping;
        double base_gumki = -config_.gumki_pressure * 450.0;
        std::array<double, 6> w{};
        double decay_scale = 0.0;
        double pulse_ms = 0.0;
        double noise_amp = 0.0;
        double noise_ms = 0.0;
        double b_start = 0.0;
        double b_end = 0.0;
        double b_ms = 0.0;

        switch (stroke) {
            case GhatamStroke::Tha:
                w = {1.20, 0.65, 0.45, 0.25, 0.14, 0.08};
                decay_scale = 0.95; pulse_ms = 3.2; noise_amp = 0.26; noise_ms = 5.0;
                b_start = base_gumki + 90.0; b_end = base_gumki; b_ms = 70.0;
                break;
            case GhatamStroke::Ki:
                w = {0.32, 0.95, 1.15, 0.95, 0.72, 0.52};
                decay_scale = 0.35; pulse_ms = 0.65; noise_amp = 0.48; noise_ms = 2.8;
                b_start = base_gumki; b_end = base_gumki; b_ms = 20.0;
                break;
            case GhatamStroke::Ta:
                w = {0.50, 1.15, 0.95, 0.68, 0.45, 0.28};
                decay_scale = 0.55; pulse_ms = 0.85; noise_amp = 0.38; noise_ms = 3.2;
                b_start = base_gumki; b_end = base_gumki; b_ms = 25.0;
                break;
            case GhatamStroke::Nam:
                w = {0.95, 1.05, 0.80, 0.48, 0.26, 0.14};
                decay_scale = 1.15; pulse_ms = 1.4; noise_amp = 0.22; noise_ms = 4.0;
                b_start = base_gumki; b_end = base_gumki; b_ms = 30.0;
                break;
            case GhatamStroke::Gumki:
                w = {1.25, 0.75, 0.50, 0.30, 0.16, 0.08};
                decay_scale = 1.25; pulse_ms = 3.6; noise_amp = 0.20; noise_ms = 6.0;
                b_start = -380.0; b_end = 260.0 * (1.0 - 0.5 * config_.gumki_pressure); b_ms = 150.0;
                break;
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid GhatamStroke");
        }

        StrikeExcitation next_exc = excitation_;
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
        shell_.configure_stroke(w.data(), w.size(), detail::d_clamp(decay_scale * damp, 0.02, 8.0));
        excitation_ = next_exc;
        bend_dirty_ = true;
    }

    void reset() noexcept {
        shell_.reset();
        cavity_.reset();
        excitation_.reset();
        last_cavity_bend_cents_ = 0.0;
        bend_dirty_ = false;
    }

    double max_pole_radius() const noexcept {
        return detail::d_max(shell_.max_pole_radius(), cavity_.pole_radius());
    }

    double process_sample() {
        auto step = excitation_.next_step();
        double cav_cents = detail::flush_denormal_unchecked(
            detail::d_clamp(step.second - config_.gumki_pressure * 220.0, -1200.0, 1200.0));
        if (bend_dirty_ || detail::d_abs(cav_cents - last_cavity_bend_cents_) > 0.25) {
            double ratio = cents_to_ratio(cav_cents);
            cavity_.modulate(ratio, 1.0);
            last_cavity_bend_cents_ = cav_cents;
            bend_dirty_ = false;
        }
        double mem = shell_.process_sample_coupled(step.first, cavity_.membrane_feedback());
        double cav = cavity_.process_coupled(step.first * 0.45, mem);
        return safe_soft_clip((mem * 0.72 + cav * 0.95) * 0.88);
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Ghatam& o) const noexcept {
        return config_ == o.config_ && shell_ == o.shell_ && cavity_ == o.cavity_
            && excitation_ == o.excitation_
            && detail::d_bits_equal(last_cavity_bend_cents_, o.last_cavity_bend_cents_)
            && bend_dirty_ == o.bend_dirty_;
    }
    bool operator!=(const Ghatam& o) const noexcept { return !(*this == o); }

private:
    GhatamConfig config_;
    ModalBank shell_;
    HelmholtzCavity cavity_;
    StrikeExcitation excitation_;
    double last_cavity_bend_cents_;
    bool bend_dirty_;
};

enum class KanjiraStroke { Ta, Tha, Ki, Nam, Gumki };

struct KanjiraConfig {
    double fundamental_hz = 110.0;
    double pitch_bend = 0.25;
    double jingle_mix = 0.55;
    double damping = 0.22;
    std::uint64_t seed = UINT64_C(0x1D040040);

    KanjiraConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        KanjiraConfig c;
        c.fundamental_hz = validate_frequency_hz("kanjira.fundamental_hz", fundamental_hz, sr);
        c.pitch_bend = validate_unit("kanjira.pitch_bend", pitch_bend);
        c.jingle_mix = validate_unit("kanjira.jingle_mix", jingle_mix);
        c.damping = validate_unit("kanjira.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const KanjiraConfig& o) const noexcept {
        return detail::d_bits_equal(fundamental_hz, o.fundamental_hz)
            && detail::d_bits_equal(pitch_bend, o.pitch_bend)
            && detail::d_bits_equal(jingle_mix, o.jingle_mix)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
};

class Kanjira {
public:
    Kanjira(double sample_rate_hz, const KanjiraConfig& config = KanjiraConfig{})
        : config_(config.validate(sample_rate_hz)),
          membrane_(ModalBank::from_specs(sample_rate_hz, config_.fundamental_hz,
                                          detail::KANJIRA_MEMBRANE_SPECS.data(),
                                          detail::KANJIRA_MEMBRANE_SPECS.size())),
          jingles_(ModalBank::from_specs(sample_rate_hz, 2000.0,
                                         detail::KANJIRA_JINGLE_SPECS.data(),
                                         detail::KANJIRA_JINGLE_SPECS.size())),
          excitation_(sample_rate_hz, config_.seed),
          jingle_rng_(config_.seed ^ UINT64_C(0xA5A55A5A12345678)),
          jingle_burst_env_(0.0),
          jingle_burst_decay_(detail::d_clamp(
              detail::d_exp(-1.0 / (0.045 * validate_sample_rate(sample_rate_hz))), 0.0, 0.9999)),
          last_bend_cents_(0.0),
          bend_dirty_(false) {}

    Kanjira(const Kanjira&) = default;
    Kanjira& operator=(const Kanjira&) = default;
    Kanjira(Kanjira&&) noexcept = default;
    Kanjira& operator=(Kanjira&&) noexcept = default;
    ~Kanjira() noexcept {
        detail::secure_zero_bytes(&config_, sizeof(config_));
        detail::secure_zero_scalar(jingle_burst_env_);
        detail::secure_zero_scalar(jingle_burst_decay_);
        detail::secure_zero_scalar(last_bend_cents_);
        detail::secure_zero_scalar(bend_dirty_);
    }

    void set_pitch_bend(double pitch_bend) {
        config_.pitch_bend = validate_unit("kanjira.pitch_bend", pitch_bend);
        bend_dirty_ = true;
    }

    double sample_rate_hz() const noexcept { return membrane_.sample_rate_hz(); }

    void trigger(KanjiraStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double damp = 1.15 - 0.65 * config_.damping;
        double bend_base = config_.pitch_bend * 600.0;
        std::array<double, 5> w{};
        double decay_scale = 0.0;
        double pulse_ms = 0.0;
        double noise_amp = 0.0;
        double noise_ms = 0.0;
        double b_start = 0.0;
        double b_end = 0.0;
        double b_ms = 0.0;
        double j_burst = 0.0;

        switch (stroke) {
            case KanjiraStroke::Tha:
                w = {1.25, 0.70, 0.45, 0.25, 0.14};
                decay_scale = 1.15; pulse_ms = 3.8; noise_amp = 0.22; noise_ms = 7.5;
                b_start = bend_base + 180.0; b_end = bend_base; b_ms = 110.0; j_burst = 0.85;
                break;
            case KanjiraStroke::Gumki:
                w = {1.30, 0.72, 0.48, 0.28, 0.15};
                decay_scale = 1.25; pulse_ms = 4.0; noise_amp = 0.20; noise_ms = 8.0;
                b_start = bend_base - 150.0; b_end = bend_base + 480.0; b_ms = 140.0; j_burst = 0.95;
                break;
            case KanjiraStroke::Nam:
                w = {0.95, 0.90, 0.62, 0.35, 0.20};
                decay_scale = 0.85; pulse_ms = 1.6; noise_amp = 0.34; noise_ms = 5.0;
                b_start = bend_base; b_end = bend_base; b_ms = 30.0; j_burst = 0.70;
                break;
            case KanjiraStroke::Ta:
            case KanjiraStroke::Ki:
                w = {0.45, 0.52, 0.40, 0.30, 0.22};
                decay_scale = 0.22; pulse_ms = 1.0; noise_amp = 0.55; noise_ms = 4.0;
                b_start = bend_base + 80.0; b_end = bend_base; b_ms = 25.0; j_burst = 1.00;
                break;
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid KanjiraStroke");
        }

        StrikeExcitation next_exc = excitation_;
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms);
        membrane_.configure_stroke(w.data(), w.size(), detail::d_clamp(decay_scale * damp, 0.02, 8.0));
        excitation_ = next_exc;
        double burst_norm = detail::d_sqrt(detail::d_max(1.0 - jingle_burst_decay_, 1.0e-5));
        jingle_burst_env_ = detail::flush_denormal_unchecked(vel * j_burst * burst_norm * 1.4);
        bend_dirty_ = true;
    }

    void reset() noexcept {
        membrane_.reset();
        jingles_.reset();
        excitation_.reset();
        jingle_burst_env_ = 0.0;
        last_bend_cents_ = 0.0;
        bend_dirty_ = false;
    }

    double max_pole_radius() const noexcept {
        return detail::d_max(membrane_.max_pole_radius(), jingles_.max_pole_radius());
    }

    double process_sample() {
        auto step = excitation_.next_step();
        double target_cents = detail::flush_denormal_unchecked(
            detail::d_clamp(step.second + config_.pitch_bend * 220.0, -1200.0, 1200.0));
        if (bend_dirty_ || detail::d_abs(target_cents - last_bend_cents_) > 0.25) {
            double ratio = cents_to_ratio(target_cents);
            membrane_.modulate_in_place(ratio, 1.0);
            last_bend_cents_ = target_cents;
            bend_dirty_ = false;
        }
        double mem_out = membrane_.process_sample(step.first);
        double jingle_imp = 0.0;
        if (jingle_burst_env_ > 0.0) {
            jingle_imp = jingle_burst_env_ * jingle_rng_.next_bipolar();
            jingle_burst_env_ = detail::flush_denormal_unchecked(
                jingle_burst_env_ * jingle_burst_decay_);
        }
        double jingle_out = jingles_.process_sample_coupled(jingle_imp, mem_out * 0.25);
        return safe_soft_clip(mem_out * 0.85 + jingle_out * config_.jingle_mix * 0.45);
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Kanjira& o) const noexcept {
        return config_ == o.config_ && membrane_ == o.membrane_ && jingles_ == o.jingles_
            && excitation_ == o.excitation_ && jingle_rng_ == o.jingle_rng_
            && detail::d_bits_equal(jingle_burst_env_, o.jingle_burst_env_)
            && detail::d_bits_equal(jingle_burst_decay_, o.jingle_burst_decay_)
            && detail::d_bits_equal(last_bend_cents_, o.last_bend_cents_)
            && bend_dirty_ == o.bend_dirty_;
    }
    bool operator!=(const Kanjira& o) const noexcept { return !(*this == o); }

private:
    KanjiraConfig config_;
    ModalBank membrane_;
    ModalBank jingles_;
    StrikeExcitation excitation_;
    SplitMix64 jingle_rng_;
    double jingle_burst_env_;
    double jingle_burst_decay_;
    double last_bend_cents_;
    bool bend_dirty_;
};

enum class DholakStroke { Na, Ta, Tin, Ge, Dha, Dhin, Ke };

struct DholakConfig {
    double chaati_hz = 329.63;
    double dugga_hz = 110.0;
    double cavity_hz = 145.0;
    double cavity_coupling = 0.42;
    double bass_bend = 0.30;
    double damping = 0.24;
    std::uint64_t seed = UINT64_C(0x1D040050);

    DholakConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        DholakConfig c;
        c.chaati_hz = validate_frequency_hz("dholak.chaati_hz", chaati_hz, sr);
        c.dugga_hz = validate_frequency_hz("dholak.dugga_hz", dugga_hz, sr);
        c.cavity_hz = validate_frequency_hz("dholak.cavity_hz", cavity_hz, sr);
        c.cavity_coupling = validate_coupling("dholak.cavity_coupling", cavity_coupling);
        c.bass_bend = validate_unit("dholak.bass_bend", bass_bend);
        c.damping = validate_unit("dholak.damping", damping);
        c.seed = seed;
        return c;
    }

    bool operator==(const DholakConfig& o) const noexcept {
        return detail::d_bits_equal(chaati_hz, o.chaati_hz)
            && detail::d_bits_equal(dugga_hz, o.dugga_hz)
            && detail::d_bits_equal(cavity_hz, o.cavity_hz)
            && detail::d_bits_equal(cavity_coupling, o.cavity_coupling)
            && detail::d_bits_equal(bass_bend, o.bass_bend)
            && detail::d_bits_equal(damping, o.damping)
            && seed == o.seed;
    }
};

class Dholak {
public:
    Dholak(double sample_rate_hz, const DholakConfig& config = DholakConfig{})
        : config_(config.validate(sample_rate_hz)),
          chaati_(ModalBank::from_specs(sample_rate_hz, config_.chaati_hz,
                                        detail::DHOLAK_TREBLE_SPECS.data(),
                                        detail::DHOLAK_TREBLE_SPECS.size())),
          dugga_(ModalBank::from_specs(sample_rate_hz, config_.dugga_hz,
                                       detail::DHOLAK_BASS_SPECS.data(),
                                       detail::DHOLAK_BASS_SPECS.size())),
          cavity_(sample_rate_hz, config_.cavity_hz, 0.38, config_.cavity_coupling, 0.60),
          chaati_exc_(sample_rate_hz, config_.seed),
          dugga_exc_(sample_rate_hz, config_.seed ^ UINT64_C(0x517CC1B727220A95)),
          last_dugga_bend_cents_(0.0),
          bend_dirty_(false) {}

    Dholak(const Dholak&) = default;
    Dholak& operator=(const Dholak&) = default;
    Dholak(Dholak&&) noexcept = default;
    Dholak& operator=(Dholak&&) noexcept = default;
    ~Dholak() noexcept {
        detail::secure_zero_bytes(&config_, sizeof(config_));
        detail::secure_zero_scalar(last_dugga_bend_cents_);
        detail::secure_zero_scalar(bend_dirty_);
    }

    void set_bass_bend(double bass_bend) {
        config_.bass_bend = validate_unit("dholak.bass_bend", bass_bend);
        bend_dirty_ = true;
    }

    double sample_rate_hz() const noexcept { return chaati_.sample_rate_hz(); }

    void trigger(DholakStroke stroke, double velocity) {
        double vel = validate_unit("velocity", velocity);
        double damp = 1.15 - 0.65 * config_.damping;
        double bend_hi = config_.bass_bend * 420.0;
        StrikeExcitation next_cexc = chaati_exc_;
        StrikeExcitation next_dexc = dugga_exc_;

        switch (stroke) {
            case DholakStroke::Na:
            case DholakStroke::Ta: {
                std::array<double, 5> w{0.30, 1.25, 0.95, 0.55, 0.30};
                next_cexc.trigger(vel, 1.2, 0.48, 4.5, 0.0, 0.0, 20.0);
                chaati_.configure_stroke(w.data(), w.size(), detail::d_clamp(0.85 * damp, 0.02, 8.0));
                chaati_exc_ = next_cexc;
                break;
            }
            case DholakStroke::Tin: {
                std::array<double, 5> w{1.05, 1.00, 0.65, 0.35, 0.18};
                next_cexc.trigger(vel, 1.6, 0.32, 5.5, 0.0, 0.0, 20.0);
                chaati_.configure_stroke(w.data(), w.size(), detail::d_clamp(1.10 * damp, 0.02, 8.0));
                chaati_exc_ = next_cexc;
                break;
            }
            case DholakStroke::Ge: {
                std::array<double, 4> w{1.30, 0.60, 0.38, 0.18};
                next_dexc.trigger(vel, 4.4, 0.22, 8.0, bend_hi + 160.0, bend_hi * 0.4, 110.0);
                dugga_.configure_stroke(w.data(), w.size(), detail::d_clamp(1.15 * damp, 0.02, 8.0));
                dugga_exc_ = next_dexc;
                break;
            }
            case DholakStroke::Ke: {
                std::array<double, 4> w{0.32, 0.30, 0.45, 0.40};
                next_dexc.trigger(vel, 1.5, 0.70, 4.8, 0.0, 0.0, 20.0);
                dugga_.configure_stroke(w.data(), w.size(), detail::d_clamp(0.14 * damp, 0.02, 8.0));
                dugga_exc_ = next_dexc;
                break;
            }
            case DholakStroke::Dha:
            case DholakStroke::Dhin: {
                std::array<double, 5> cw = (stroke == DholakStroke::Dhin)
                    ? std::array<double, 5>{1.00, 1.00, 0.65, 0.35, 0.18}
                    : std::array<double, 5>{0.35, 1.22, 0.92, 0.52, 0.28};
                std::array<double, 4> dw{1.28, 0.58, 0.36, 0.18};
                next_cexc.trigger(vel, 1.4, 0.40, 5.0, 0.0, 0.0, 20.0);
                next_dexc.trigger(vel, 4.2, 0.22, 8.0, bend_hi + 140.0, bend_hi * 0.4, 105.0);
                chaati_.configure_stroke(cw.data(), cw.size(), detail::d_clamp(1.00 * damp, 0.02, 8.0));
                dugga_.configure_stroke(dw.data(), dw.size(), detail::d_clamp(1.12 * damp, 0.02, 8.0));
                chaati_exc_ = next_cexc;
                dugga_exc_ = next_dexc;
                break;
            }
            default:
                detail::fail(Error::OutOfRange, "stroke", "invalid DholakStroke");
        }
        bend_dirty_ = true;
    }

    void reset() noexcept {
        chaati_.reset();
        dugga_.reset();
        cavity_.reset();
        chaati_exc_.reset();
        dugga_exc_.reset();
        last_dugga_bend_cents_ = 0.0;
        bend_dirty_ = false;
    }

    double max_pole_radius() const noexcept {
        return detail::d_max(chaati_.max_pole_radius(),
                             detail::d_max(dugga_.max_pole_radius(), cavity_.pole_radius()));
    }

    double process_sample() {
        auto c_step = chaati_exc_.next_step();
        auto d_step = dugga_exc_.next_step();
        double target_cents = detail::flush_denormal_unchecked(
            detail::d_clamp(d_step.second + config_.bass_bend * 120.0, -1200.0, 1200.0));
        if (bend_dirty_ || detail::d_abs(target_cents - last_dugga_bend_cents_) > 0.25) {
            double ratio = cents_to_ratio(target_cents);
            dugga_.modulate_in_place(ratio, 1.0);
            cavity_.modulate(detail::d_sqrt(ratio), 1.0);
            last_dugga_bend_cents_ = target_cents;
            bend_dirty_ = false;
        }
        double fb = cavity_.membrane_feedback();
        double c_out = chaati_.process_sample_coupled(c_step.first, fb * 0.2);
        double d_out = dugga_.process_sample_coupled(d_step.first, fb);
        double cav_out = cavity_.process_sample(d_out + c_out * 0.15);
        return safe_soft_clip(c_out * 0.85 + (d_out + cav_out) * 0.90);
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const Dholak& o) const noexcept {
        return config_ == o.config_ && chaati_ == o.chaati_ && dugga_ == o.dugga_
            && cavity_ == o.cavity_ && chaati_exc_ == o.chaati_exc_
            && dugga_exc_ == o.dugga_exc_
            && detail::d_bits_equal(last_dugga_bend_cents_, o.last_dugga_bend_cents_)
            && bend_dirty_ == o.bend_dirty_;
    }
    bool operator!=(const Dholak& o) const noexcept { return !(*this == o); }

private:
    DholakConfig config_;
    ModalBank chaati_;
    ModalBank dugga_;
    HelmholtzCavity cavity_;
    StrikeExcitation chaati_exc_;
    StrikeExcitation dugga_exc_;
    double last_dugga_bend_cents_;
    bool bend_dirty_;
};

// ================================================================== //
// 4. Deterministic Zero-Regex Bol Parser & TalaRenderer              //
// ================================================================== //

enum class Bol {
    Rest, Dha, Dhin, Tin, Ta, Na, Tun, Te, Ti, Re,
    Ge, Ghe, Ke, Ka, Kat, Tit, Tirakit, Tha, Thom, Nam,
    Chapu, Gumki, Ki, Ra
};

namespace detail {

inline bool ascii_eq_ci(std::string_view token, const char* lit) noexcept {
    std::size_t n = token.size();
    for (std::size_t i = 0u; i < n; ++i) {
        unsigned char c = static_cast<unsigned char>(token[i]);
        unsigned char l = static_cast<unsigned char>(lit[i]);
        if (l == '\0') return false;
        if (c >= 'A' && c <= 'Z') c = static_cast<unsigned char>(c + ('a' - 'A'));
        if (c != l) return false;
    }
    return lit[n] == '\0';
}

inline bool is_ascii_ws(unsigned char c) noexcept {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

inline bool is_ascii_ctrl(unsigned char c) noexcept {
    return (c < 0x20u) || (c == 0x7Fu);
}

inline std::string_view bounded_cstr_view(const char* s, const char* field = "input",
                                          std::size_t byte_pos = 0u) {
    if (s == nullptr) {
        fail(Error::NullPointer, field, "null bol input pointer", byte_pos);
    }
    const void* nul = std::memchr(s, '\0', MAX_BOL_BYTES + 1u);
    if (nul == nullptr) {
        fail(Error::LimitExceeded, "MAX_BOL_BYTES",
             "input exceeds MAX_BOL_BYTES", byte_pos, MAX_BOL_BYTES + 1u, MAX_BOL_BYTES);
    }
    std::size_t len = static_cast<std::size_t>(static_cast<const char*>(nul) - s);
    return std::string_view(s, len);
}

} // namespace detail

inline Bol parse_bol_token(std::string_view token, std::size_t byte_pos = 0u) {
    if (token.empty()) {
        detail::fail(Error::SyntaxError, "bol", "empty bol token", byte_pos);
    }
    if (token.size() > MAX_BOL_BYTES) {
        detail::fail(Error::LimitExceeded, "MAX_BOL_BYTES",
                     "bol token exceeds MAX_BOL_BYTES", byte_pos, token.size(), MAX_BOL_BYTES);
    }
    if (token == "-" || token == ".") return Bol::Rest;
    for (char ch : token) {
        if (static_cast<unsigned char>(ch) >= 0x80u) {
            detail::fail(Error::SyntaxError, "bol", "non-ASCII character in bol token", byte_pos);
        }
    }
    if (detail::ascii_eq_ci(token, "dha"))     return Bol::Dha;
    if (detail::ascii_eq_ci(token, "dhin"))    return Bol::Dhin;
    if (detail::ascii_eq_ci(token, "tin"))     return Bol::Tin;
    if (detail::ascii_eq_ci(token, "ta"))      return Bol::Ta;
    if (detail::ascii_eq_ci(token, "na"))      return Bol::Na;
    if (detail::ascii_eq_ci(token, "tun"))     return Bol::Tun;
    if (detail::ascii_eq_ci(token, "te"))      return Bol::Te;
    if (detail::ascii_eq_ci(token, "ti"))      return Bol::Ti;
    if (detail::ascii_eq_ci(token, "re"))      return Bol::Re;
    if (detail::ascii_eq_ci(token, "ge"))      return Bol::Ge;
    if (detail::ascii_eq_ci(token, "ghe"))     return Bol::Ghe;
    if (detail::ascii_eq_ci(token, "ke"))      return Bol::Ke;
    if (detail::ascii_eq_ci(token, "ka"))      return Bol::Ka;
    if (detail::ascii_eq_ci(token, "kat"))     return Bol::Kat;
    if (detail::ascii_eq_ci(token, "tit"))     return Bol::Tit;
    if (detail::ascii_eq_ci(token, "tirakit")) return Bol::Tirakit;
    if (detail::ascii_eq_ci(token, "tha"))     return Bol::Tha;
    if (detail::ascii_eq_ci(token, "thom"))    return Bol::Thom;
    if (detail::ascii_eq_ci(token, "nam"))     return Bol::Nam;
    if (detail::ascii_eq_ci(token, "chapu"))   return Bol::Chapu;
    if (detail::ascii_eq_ci(token, "gumki"))   return Bol::Gumki;
    if (detail::ascii_eq_ci(token, "ki"))      return Bol::Ki;
    if (detail::ascii_eq_ci(token, "ra"))      return Bol::Ra;
    detail::fail(Error::SyntaxError, "bol", "unknown bol token", byte_pos);
}

inline Bol parse_bol_token(const char* token, std::size_t byte_pos = 0u) {
    return parse_bol_token(detail::bounded_cstr_view(token, "bol", byte_pos), byte_pos);
}

struct BolEvent {
    Bol bol = Bol::Rest;
    double beat_offset = 0.0;
    double beat_duration = 0.0;
    double velocity = 0.0;
    bool vibhag_start = false;

    bool operator==(const BolEvent& o) const noexcept {
        return bol == o.bol
            && detail::d_bits_equal(beat_offset, o.beat_offset)
            && detail::d_bits_equal(beat_duration, o.beat_duration)
            && detail::d_bits_equal(velocity, o.velocity)
            && vibhag_start == o.vibhag_start;
    }
    bool operator!=(const BolEvent& o) const noexcept { return !(*this == o); }
};

struct BolSequence {
    std::vector<BolEvent> events;
    double total_beats = 0.0;

    BolSequence() = default;
    BolSequence(const BolSequence&) = default;
    BolSequence& operator=(const BolSequence&) = default;
    BolSequence(BolSequence&&) noexcept = default;
    BolSequence& operator=(BolSequence&&) noexcept = default;
    ~BolSequence() noexcept {
        detail::secure_zero_vec(events);
        detail::secure_zero_scalar(total_beats);
    }

    bool operator==(const BolSequence& o) const noexcept {
        return events == o.events && detail::d_bits_equal(total_beats, o.total_beats);
    }
    bool operator!=(const BolSequence& o) const noexcept { return !(*this == o); }
};

inline BolSequence parse_bols(std::string_view input) {
    if (input.size() > MAX_BOL_BYTES) {
        detail::fail(Error::LimitExceeded, "MAX_BOL_BYTES",
                     "input exceeds MAX_BOL_BYTES", 0u, input.size(), MAX_BOL_BYTES);
    }

    struct Node {
        bool is_group = false;
        Bol bol = Bol::Rest;
        bool vibhag_start = false;
        std::size_t first_child = SIZE_MAX;
        std::size_t last_child = SIZE_MAX;
        std::size_t prev_sibling = SIZE_MAX;
        std::size_t child_count = 0u;
    };
    struct WorkItem {
        std::size_t node_idx = 0u;
        double beat_offset = 0.0;
        double beat_duration = 0.0;
    };

    std::vector<Node> nodes;
    nodes.reserve(64u);
    nodes.push_back(Node{true});
    std::vector<std::size_t> stack;
    stack.reserve(MAX_GROUP_DEPTH + 1u);
    stack.push_back(0u);

    auto append_child = [&](std::size_t parent_idx, std::size_t child_idx) {
        nodes[child_idx].prev_sibling = nodes[parent_idx].last_child;
        if (nodes[parent_idx].first_child == SIZE_MAX) {
            nodes[parent_idx].first_child = child_idx;
        }
        nodes[parent_idx].last_child = child_idx;
        nodes[parent_idx].child_count += 1u;
    };

    std::size_t token_count = 0u;
    bool next_vibhag = false;
    std::size_t i = 0u;

    while (i < input.size()) {
        unsigned char b = static_cast<unsigned char>(input[i]);
        if (detail::is_ascii_ws(b) || b == ',') {
            i += 1u;
            continue;
        }
        if (b == '|') {
            next_vibhag = true;
            i += 1u;
            continue;
        }
        if (b == '[') {
            if (stack.size() > MAX_GROUP_DEPTH) {
                detail::fail(Error::LimitExceeded, "MAX_GROUP_DEPTH",
                             "group depth exceeds MAX_GROUP_DEPTH", i, stack.size(), MAX_GROUP_DEPTH);
            }
            std::size_t grp_idx = nodes.size();
            nodes.push_back(Node{true});
            stack.push_back(grp_idx);
            i += 1u;
            continue;
        }
        if (b == ']') {
            if (stack.size() <= 1u) {
                detail::fail(Error::SyntaxError, "bol", "unexpected closing ']'", i);
            }
            std::size_t grp_idx = stack.back();
            stack.pop_back();
            if (nodes[grp_idx].child_count == 0u) {
                detail::fail(Error::SyntaxError, "bol", "empty rhythmic subdivision '[]'", i);
            }
            if (nodes[grp_idx].child_count > MAX_SUBDIV) {
                detail::fail(Error::LimitExceeded, "MAX_SUBDIV",
                             "subdivision count exceeds MAX_SUBDIV", i,
                             nodes[grp_idx].child_count, MAX_SUBDIV);
            }
            append_child(stack.back(), grp_idx);
            i += 1u;
            continue;
        }

        std::size_t start = i;
        while (i < input.size()) {
            unsigned char c = static_cast<unsigned char>(input[i]);
            if (detail::is_ascii_ws(c) || c == ',' || c == '|' || c == '[' || c == ']') {
                break;
            }
            if (c >= 0x80u || detail::is_ascii_ctrl(c)) {
                detail::fail(Error::SyntaxError, "bol",
                             "invalid non-ASCII or control byte in bol sequence", i);
            }
            i += 1u;
        }
        token_count += 1u;
        if (token_count > MAX_BOL_TOKENS) {
            detail::fail(Error::LimitExceeded, "MAX_BOL_TOKENS",
                         "token count exceeds MAX_BOL_TOKENS", start, token_count, MAX_BOL_TOKENS);
        }
        Bol bol = parse_bol_token(input.substr(start, i - start), start);
        std::size_t leaf_idx = nodes.size();
        Node leaf{};
        leaf.is_group = false;
        leaf.bol = bol;
        leaf.vibhag_start = next_vibhag;
        nodes.push_back(leaf);
        append_child(stack.back(), leaf_idx);
        next_vibhag = false;
    }

    if (stack.size() != 1u) {
        detail::fail(Error::SyntaxError, "bol", "unclosed '[' group", input.size());
    }

    BolSequence seq;
    seq.total_beats = static_cast<double>(nodes[0].child_count);
    seq.events.reserve(token_count);

    std::vector<WorkItem> work;
    work.reserve(nodes[0].child_count + MAX_SUBDIV);
    {
        std::size_t idx = nodes[0].child_count;
        std::size_t c = nodes[0].last_child;
        while (c != SIZE_MAX) {
            idx -= 1u;
            work.push_back({c, static_cast<double>(idx), 1.0});
            c = nodes[c].prev_sibling;
        }
    }

    while (!work.empty()) {
        WorkItem item = work.back();
        work.pop_back();
        const Node& node = nodes[item.node_idx];
        if (!node.is_group) {
            double vel = (node.bol == Bol::Rest)
                             ? 0.0
                             : ((node.vibhag_start || item.beat_offset == 0.0) ? 0.94 : 0.80);
            seq.events.push_back({node.bol, item.beat_offset, item.beat_duration,
                                  vel, node.vibhag_start});
        } else {
            std::size_t count = node.child_count;
            double sub_dur = item.beat_duration / static_cast<double>(count);
            std::size_t sub_idx = count;
            std::size_t gc = node.last_child;
            while (gc != SIZE_MAX) {
                sub_idx -= 1u;
                double sub_start = item.beat_offset + static_cast<double>(sub_idx) * sub_dur;
                work.push_back({gc, sub_start, sub_dur});
                gc = nodes[gc].prev_sibling;
            }
        }
    }
    return seq;
}

inline BolSequence parse_bols(const char* input, std::size_t input_len) {
    if (input == nullptr) {
        detail::fail(Error::NullPointer, "input", "null bol input pointer");
    }
    if (input_len > MAX_BOL_BYTES) {
        detail::fail(Error::LimitExceeded, "MAX_BOL_BYTES",
                     "input exceeds MAX_BOL_BYTES", 0u, input_len, MAX_BOL_BYTES);
    }
    return parse_bols(std::string_view(input, input_len));
}

inline BolSequence parse_bols(const char* input) {
    return parse_bols(detail::bounded_cstr_view(input, "input"));
}

namespace detail {

inline TablaStroke map_bol_tabla(Bol bol) noexcept {
    switch (bol) {
        case Bol::Dha:     return TablaStroke::Dha();
        case Bol::Dhin:    return TablaStroke::Dhin();
        case Bol::Tin:     return TablaStroke::Dayan(DayanStroke::Tin);
        case Bol::Ta:      return TablaStroke::Dayan(DayanStroke::Ta);
        case Bol::Na:
        case Bol::Nam:
        case Bol::Chapu:   return TablaStroke::Dayan(DayanStroke::Na);
        case Bol::Tun:     return TablaStroke::Dayan(DayanStroke::Tun);
        case Bol::Te:      return TablaStroke::Dayan(DayanStroke::Te);
        case Bol::Ti:      return TablaStroke::Dayan(DayanStroke::Ti);
        case Bol::Re:
        case Bol::Ra:      return TablaStroke::Dayan(DayanStroke::Re);
        case Bol::Ge:
        case Bol::Gumki:   return TablaStroke::Bayan(BayanStroke::Ge);
        case Bol::Ghe:
        case Bol::Thom:    return TablaStroke::Bayan(BayanStroke::Ghe);
        case Bol::Ke:
        case Bol::Ki:
        case Bol::Tha:     return TablaStroke::Bayan(BayanStroke::Ke);
        case Bol::Ka:      return TablaStroke::Bayan(BayanStroke::Ka);
        case Bol::Kat:     return TablaStroke::Bayan(BayanStroke::Kat);
        case Bol::Tit:     return TablaStroke::Tit();
        case Bol::Tirakit: return TablaStroke::Tirakit();
        case Bol::Rest:
        default:           return TablaStroke::Dayan(DayanStroke::Re);
    }
}

inline MridangamStroke map_bol_mridangam(Bol bol) noexcept {
    switch (bol) {
        case Bol::Tha:
        case Bol::Ke:
        case Bol::Ka:
        case Bol::Kat:   return MridangamStroke::Tha;
        case Bol::Thom:
        case Bol::Ge:
        case Bol::Ghe:   return MridangamStroke::Thom;
        case Bol::Nam:
        case Bol::Na:
        case Bol::Tun:   return MridangamStroke::Nam;
        case Bol::Dhin:
        case Bol::Dha:   return MridangamStroke::Dhin;
        case Bol::Chapu:
        case Bol::Tin:   return MridangamStroke::Chapu;
        case Bol::Gumki: return MridangamStroke::Gumki;
        case Bol::Ki:
        case Bol::Ti:
        case Bol::Te:    return MridangamStroke::Ki;
        default:         return MridangamStroke::Ta;
    }
}

inline PakhawajStroke map_bol_pakhawaj(Bol bol) noexcept {
    switch (bol) {
        case Bol::Ta:
        case Bol::Tin:
        case Bol::Tun:     return PakhawajStroke::Ta;
        case Bol::Na:
        case Bol::Nam:
        case Bol::Chapu:   return PakhawajStroke::Na;
        case Bol::Dhin:    return PakhawajStroke::Dhin;
        case Bol::Dha:     return PakhawajStroke::Dha;
        case Bol::Kat:
        case Bol::Ke:
        case Bol::Ka:
        case Bol::Tha:     return PakhawajStroke::Kat;
        case Bol::Thom:
        case Bol::Gumki:   return PakhawajStroke::Thom;
        case Bol::Ge:
        case Bol::Ghe:     return PakhawajStroke::Ge;
        case Bol::Ti:
        case Bol::Te:
        case Bol::Tit:
        case Bol::Tirakit: return PakhawajStroke::Ti;
        case Bol::Ra:
        case Bol::Re:      return PakhawajStroke::Ra;
        default:           return PakhawajStroke::Ki;
    }
}

inline GhatamStroke map_bol_ghatam(Bol bol) noexcept {
    switch (bol) {
        case Bol::Tha:
        case Bol::Ge:
        case Bol::Ghe:
        case Bol::Thom:
        case Bol::Dha:     return GhatamStroke::Tha;
        case Bol::Ki:
        case Bol::Ke:
        case Bol::Ka:
        case Bol::Ti:
        case Bol::Te:
        case Bol::Re:
        case Bol::Ra:
        case Bol::Kat:     return GhatamStroke::Ki;
        case Bol::Ta:
        case Bol::Na:
        case Bol::Tit:
        case Bol::Tirakit: return GhatamStroke::Ta;
        case Bol::Nam:
        case Bol::Tin:
        case Bol::Tun:
        case Bol::Chapu:   return GhatamStroke::Nam;
        default:           return GhatamStroke::Gumki;
    }
}

inline KanjiraStroke map_bol_kanjira(Bol bol) noexcept {
    switch (bol) {
        case Bol::Ta:
        case Bol::Na:
        case Bol::Tit:
        case Bol::Tirakit: return KanjiraStroke::Ta;
        case Bol::Tha:
        case Bol::Ge:
        case Bol::Ghe:
        case Bol::Thom:
        case Bol::Dha:
        case Bol::Dhin:    return KanjiraStroke::Tha;
        case Bol::Ki:
        case Bol::Ke:
        case Bol::Ka:
        case Bol::Ti:
        case Bol::Te:
        case Bol::Re:
        case Bol::Ra:
        case Bol::Kat:     return KanjiraStroke::Ki;
        case Bol::Nam:
        case Bol::Tin:
        case Bol::Tun:
        case Bol::Chapu:   return KanjiraStroke::Nam;
        default:           return KanjiraStroke::Gumki;
    }
}

inline DholakStroke map_bol_dholak(Bol bol) noexcept {
    switch (bol) {
        case Bol::Na:
        case Bol::Nam:
        case Bol::Chapu:   return DholakStroke::Na;
        case Bol::Ta:
        case Bol::Te:
        case Bol::Ti:
        case Bol::Re:
        case Bol::Ra:
        case Bol::Tit:
        case Bol::Tirakit: return DholakStroke::Ta;
        case Bol::Tin:
        case Bol::Tun:     return DholakStroke::Tin;
        case Bol::Ge:
        case Bol::Ghe:
        case Bol::Thom:
        case Bol::Gumki:   return DholakStroke::Ge;
        case Bol::Dha:     return DholakStroke::Dha;
        case Bol::Dhin:    return DholakStroke::Dhin;
        default:           return DholakStroke::Ke;
    }
}

} // namespace detail

class PercussionInstrument {
public:
    using Variant = std::variant<Tabla, Mridangam, Pakhawaj, Ghatam, Kanjira, Dholak>;

    explicit PercussionInstrument(Tabla t) noexcept : inst_(std::move(t)) {}
    explicit PercussionInstrument(Mridangam m) noexcept : inst_(std::move(m)) {}
    explicit PercussionInstrument(Pakhawaj p) noexcept : inst_(std::move(p)) {}
    explicit PercussionInstrument(Ghatam g) noexcept : inst_(std::move(g)) {}
    explicit PercussionInstrument(Kanjira k) noexcept : inst_(std::move(k)) {}
    explicit PercussionInstrument(Dholak d) noexcept : inst_(std::move(d)) {}

    PercussionInstrument(const PercussionInstrument&) = default;
    PercussionInstrument& operator=(const PercussionInstrument&) = default;
    PercussionInstrument(PercussionInstrument&&) noexcept = default;
    PercussionInstrument& operator=(PercussionInstrument&&) noexcept = default;
    ~PercussionInstrument() noexcept = default;

    static PercussionInstrument tabla_default(double sr) { return PercussionInstrument(Tabla(sr)); }
    static PercussionInstrument mridangam_default(double sr) { return PercussionInstrument(Mridangam(sr)); }
    static PercussionInstrument pakhawaj_default(double sr) { return PercussionInstrument(Pakhawaj(sr)); }
    static PercussionInstrument ghatam_default(double sr) { return PercussionInstrument(Ghatam(sr)); }
    static PercussionInstrument kanjira_default(double sr) { return PercussionInstrument(Kanjira(sr)); }
    static PercussionInstrument dholak_default(double sr) { return PercussionInstrument(Dholak(sr)); }

    void trigger_bol(Bol bol, double velocity) {
        if (bol == Bol::Rest) return;
        std::visit([&](auto& dev) {
            using T = std::decay_t<decltype(dev)>;
            if constexpr (std::is_same_v<T, Tabla>) {
                dev.trigger(detail::map_bol_tabla(bol), velocity);
            } else if constexpr (std::is_same_v<T, Mridangam>) {
                dev.trigger(detail::map_bol_mridangam(bol), velocity);
            } else if constexpr (std::is_same_v<T, Pakhawaj>) {
                dev.trigger(detail::map_bol_pakhawaj(bol), velocity);
            } else if constexpr (std::is_same_v<T, Ghatam>) {
                dev.trigger(detail::map_bol_ghatam(bol), velocity);
            } else if constexpr (std::is_same_v<T, Kanjira>) {
                dev.trigger(detail::map_bol_kanjira(bol), velocity);
            } else {
                dev.trigger(detail::map_bol_dholak(bol), velocity);
            }
        }, inst_);
    }

    double process_sample() {
        return std::visit([](auto& dev) { return dev.process_sample(); }, inst_);
    }

    void reset() noexcept {
        std::visit([](auto& dev) { dev.reset(); }, inst_);
    }

    double sample_rate_hz() const noexcept {
        return std::visit([](const auto& dev) { return dev.sample_rate_hz(); }, inst_);
    }

    double max_pole_radius() const noexcept {
        return std::visit([](const auto& dev) { return dev.max_pole_radius(); }, inst_);
    }

    bool operator==(const PercussionInstrument& o) const noexcept { return inst_ == o.inst_; }
    bool operator!=(const PercussionInstrument& o) const noexcept { return !(*this == o); }

private:
    Variant inst_;
};

class TalaRenderer {
public:
    TalaRenderer(double sample_rate_hz, double tempo_bpm, std::string_view bol_notation,
                 bool looping, PercussionInstrument instrument)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          tempo_bpm_(validate_tempo_bpm(tempo_bpm)),
          looping_(looping),
          sequence_(parse_bols(bol_notation)),
          cycle_samples_(0u),
          sample_pos_(0u),
          event_cursor_(0u),
          instrument_(std::move(instrument)) {
        if (detail::d_abs(sample_rate_hz_ - instrument_.sample_rate_hz()) > 1.0e-6) {
            detail::fail(Error::InvalidConfiguration, "sample_rate_hz",
                         "TalaRenderer sample_rate_hz does not match instrument");
        }
        auto compiled = compile_schedule(sample_rate_hz_, tempo_bpm_, sequence_);
        schedule_ = std::move(compiled.first);
        cycle_samples_ = compiled.second;
    }

    TalaRenderer(double sample_rate_hz, double tempo_bpm, const char* bol_notation,
                 bool looping, PercussionInstrument instrument)
        : TalaRenderer(sample_rate_hz, tempo_bpm,
                       detail::bounded_cstr_view(bol_notation, "bol_notation"),
                       looping, std::move(instrument)) {}

    TalaRenderer(const TalaRenderer&) = default;
    TalaRenderer& operator=(const TalaRenderer&) = default;
    TalaRenderer(TalaRenderer&&) noexcept = default;
    TalaRenderer& operator=(TalaRenderer&&) noexcept = default;
    ~TalaRenderer() noexcept {
        detail::secure_zero_vec(schedule_);
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(tempo_bpm_);
        detail::secure_zero_scalar(looping_);
        detail::secure_zero_scalar(cycle_samples_);
        detail::secure_zero_scalar(sample_pos_);
        detail::secure_zero_scalar(event_cursor_);
    }

    void load_bols(std::string_view bol_notation) {
        BolSequence next_seq = parse_bols(bol_notation);
        auto compiled = compile_schedule(sample_rate_hz_, tempo_bpm_, next_seq);
        sequence_ = std::move(next_seq);
        schedule_ = std::move(compiled.first);
        cycle_samples_ = compiled.second;
        sample_pos_ = 0u;
        event_cursor_ = 0u;
        instrument_.reset();
    }

    void load_bols(const char* bol_notation) {
        load_bols(detail::bounded_cstr_view(bol_notation, "bol_notation"));
    }

    void set_tempo_bpm(double tempo_bpm) {
        double bpm = validate_tempo_bpm(tempo_bpm);
        auto compiled = compile_schedule(sample_rate_hz_, bpm, sequence_);
        tempo_bpm_ = bpm;
        schedule_ = std::move(compiled.first);
        cycle_samples_ = compiled.second;
        sample_pos_ = 0u;
        event_cursor_ = 0u;
    }

    double tempo_bpm() const noexcept { return tempo_bpm_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::uint64_t cycle_samples() const noexcept { return cycle_samples_; }
    const BolSequence& sequence() const noexcept { return sequence_; }
    double max_pole_radius() const noexcept { return instrument_.max_pole_radius(); }

    void reset() noexcept {
        sample_pos_ = 0u;
        event_cursor_ = 0u;
        instrument_.reset();
    }

    double process_sample() {
        while (event_cursor_ < schedule_.size()) {
            const ScheduledStroke& ev = schedule_[event_cursor_];
            if (ev.sample_offset <= sample_pos_) {
                if (ev.sample_offset == sample_pos_) {
                    instrument_.trigger_bol(ev.bol, ev.velocity);
                }
                event_cursor_ += 1u;
            } else {
                break;
            }
        }
        double sample = instrument_.process_sample();
        if (sample_pos_ < UINT64_MAX) {
            sample_pos_ += 1u;
        }
        if (looping_ && cycle_samples_ > 0u && sample_pos_ >= cycle_samples_) {
            sample_pos_ = 0u;
            event_cursor_ = 0u;
        }
        return sample;
    }

    void render_block(double* output, std::size_t num_samples) {
        detail::render_block_impl(*this, output, num_samples);
    }
    void render_block(std::vector<double>& output) {
        render_block(output.data(), output.size());
    }

    bool operator==(const TalaRenderer& o) const noexcept {
        return detail::d_bits_equal(sample_rate_hz_, o.sample_rate_hz_)
            && detail::d_bits_equal(tempo_bpm_, o.tempo_bpm_)
            && looping_ == o.looping_
            && sequence_ == o.sequence_
            && schedule_ == o.schedule_
            && cycle_samples_ == o.cycle_samples_
            && sample_pos_ == o.sample_pos_
            && event_cursor_ == o.event_cursor_
            && instrument_ == o.instrument_;
    }
    bool operator!=(const TalaRenderer& o) const noexcept { return !(*this == o); }

private:
    struct ScheduledStroke {
        std::uint64_t sample_offset = 0u;
        Bol bol = Bol::Rest;
        double velocity = 0.0;

        bool operator==(const ScheduledStroke& o) const noexcept {
            return sample_offset == o.sample_offset
                && bol == o.bol
                && detail::d_bits_equal(velocity, o.velocity);
        }
    };

    static std::pair<std::vector<ScheduledStroke>, std::uint64_t> compile_schedule(
        double sr, double bpm, const BolSequence& seq) {
        double samples_per_beat = (sr * 60.0) / bpm;
        if (!detail::d_isfinite(samples_per_beat) || samples_per_beat <= 0.0) {
            detail::fail(Error::NonFiniteOutput, "samples_per_beat", "non-finite samples_per_beat");
        }
        double cycle_f = detail::d_round(seq.total_beats * samples_per_beat);
        if (!detail::d_isfinite(cycle_f) || cycle_f < 0.0 || cycle_f > 9.0e18) {
            detail::fail(Error::OutOfRange, "tala_cycle_samples",
                         "computed tala cycle length exceeds u64 range");
        }
        std::uint64_t cycle_samples = static_cast<std::uint64_t>(cycle_f);
        std::vector<ScheduledStroke> sched;
        sched.reserve(seq.events.size());
        for (const auto& ev : seq.events) {
            if (ev.bol == Bol::Rest) continue;
            double offset_f = detail::d_round(ev.beat_offset * samples_per_beat);
            if (!detail::d_isfinite(offset_f) || offset_f < 0.0 || offset_f > 9.0e18) {
                detail::fail(Error::NonFiniteOutput, "sample_offset", "non-finite sample_offset");
            }
            std::uint64_t sample_offset = static_cast<std::uint64_t>(offset_f);
            if (cycle_samples > 0u && ev.beat_offset < seq.total_beats &&
                sample_offset >= cycle_samples) {
                sample_offset = cycle_samples - 1u;
            }
            sched.push_back({sample_offset, ev.bol, ev.velocity});
        }
        return {std::move(sched), cycle_samples};
    }

    double sample_rate_hz_;
    double tempo_bpm_;
    bool looping_;
    BolSequence sequence_;
    std::vector<ScheduledStroke> schedule_;
    std::uint64_t cycle_samples_;
    std::uint64_t sample_pos_;
    std::size_t event_cursor_;
    PercussionInstrument instrument_;
};

// Compile-time Rule-of-5 nothrow move verification
static_assert(std::is_nothrow_move_constructible_v<ModalResonator>);
static_assert(std::is_nothrow_move_assignable_v<ModalResonator>);
static_assert(std::is_nothrow_move_constructible_v<ModalBank>);
static_assert(std::is_nothrow_move_assignable_v<ModalBank>);
static_assert(std::is_nothrow_move_constructible_v<HelmholtzCavity>);
static_assert(std::is_nothrow_move_assignable_v<HelmholtzCavity>);
static_assert(std::is_nothrow_move_constructible_v<StrikeExcitation>);
static_assert(std::is_nothrow_move_assignable_v<StrikeExcitation>);
static_assert(std::is_nothrow_move_constructible_v<Dayan>);
static_assert(std::is_nothrow_move_assignable_v<Dayan>);
static_assert(std::is_nothrow_move_constructible_v<Bayan>);
static_assert(std::is_nothrow_move_assignable_v<Bayan>);
static_assert(std::is_nothrow_move_constructible_v<Tabla>);
static_assert(std::is_nothrow_move_assignable_v<Tabla>);
static_assert(std::is_nothrow_move_constructible_v<Mridangam>);
static_assert(std::is_nothrow_move_assignable_v<Mridangam>);
static_assert(std::is_nothrow_move_constructible_v<Pakhawaj>);
static_assert(std::is_nothrow_move_assignable_v<Pakhawaj>);
static_assert(std::is_nothrow_move_constructible_v<Ghatam>);
static_assert(std::is_nothrow_move_assignable_v<Ghatam>);
static_assert(std::is_nothrow_move_constructible_v<Kanjira>);
static_assert(std::is_nothrow_move_assignable_v<Kanjira>);
static_assert(std::is_nothrow_move_constructible_v<Dholak>);
static_assert(std::is_nothrow_move_assignable_v<Dholak>);
static_assert(std::is_nothrow_move_constructible_v<BolSequence>);
static_assert(std::is_nothrow_move_assignable_v<BolSequence>);
static_assert(std::is_nothrow_move_constructible_v<PercussionInstrument>);
static_assert(std::is_nothrow_move_assignable_v<PercussionInstrument>);
static_assert(std::is_nothrow_move_constructible_v<TalaRenderer>);
static_assert(std::is_nothrow_move_assignable_v<TalaRenderer>);

} // namespace indian_percussion
} // namespace ca

#endif // CA_INDIAN_PERCUSSION_HPP

// indian_plucked_drone.hpp — IND02 Indian Plucked & Drone Instruments
// (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm, zero regex,
// zero recursion) in namespace `ca::indian_plucked_drone`, matching the Rust
// `indian-plucked-drone` (`IND02`) specification:
// - Passive *Jawari* Curved Bridge & *Jiva* Thread (`JawariBridge`, `JawariConfig`)
// - Continuous Fractional-Delay Plucked Waveguide (`PluckedString`, `StringParams`)
// - Sympathetic *Taraf* Bank (`TarafBank`, `TarafConfig`)
// - Parallel Coupled-Form Modal Body Resonator (`ModalBodyResonator`, `ModalSpec`)
// - Tanpura (`TanpuraSynth`), Sitar (`SitarSynth`), Sarod (`SarodSynth`),
//   Rudra/Saraswati Veena (`VeenaSynth`), and Santoor (`SantoorSynth`)
//
// Hardened for Zero-CVE & Family-1:
// - Direct <cfloat>, <cstddef>, <cstdint>, <cstring>, <type_traits> includes; zero <cmath>.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization.
// - Rejects subnormals `< 1.0e-30` in `validate_positive_bounded`.
// - Checked std::size_t / std::uint64_t arithmetic (CWE-190 / CWE-191 / CWE-400).
// - <= FLT_MAX narrowing helper (`narrow_f32`) with `FLT_MIN` FTZ (CWE-681).
// - Pointer, enum domain, capacity, index, and `uintptr_t` byte-range overlap
//   checks BEFORE scanning or mutating state (transactional fail-closed atomicity).
// - Rule-of-5 `= default` copy/move + `noexcept` destructors that volatile-zero
//   delay lines, sympathetic banks, and scalar DSP states (`volatile unsigned char *`).
#ifndef CA_INDIAN_PLUCKED_DRONE_HPP
#define CA_INDIAN_PLUCKED_DRONE_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <optional>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace indian_plucked_drone {

// ================================================================== //
// IND02 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr double MIN_SAMPLE_RATE_HZ  = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ  = 384000.0;
inline constexpr double MIN_STRING_FREQ_HZ  = 20.0;
inline constexpr double MAX_STRING_FREQ_HZ  = 12000.0;
inline constexpr std::size_t MAX_TARAF_STRINGS = 16u;
inline constexpr std::size_t MAX_STRINGS       = 32u;
inline constexpr std::size_t MAX_BLOCK_SAMPLES = 4096u;
inline constexpr std::size_t MAX_MODES         = 32u;
inline constexpr std::size_t MAX_DELAY_SAMPLES = 20000u;
inline constexpr double MAX_MEEND_CENTS     = 700.0;
inline constexpr double MAX_CONTROL_SECONDS = 60.0;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;

// ================================================================== //
// Error Taxonomy                                                     //
// ================================================================== //

enum class Error {
    NonFiniteInput,
    OutOfRange,
    ZeroDivision,
    LimitExceeded,
    EmptyInput,
    LengthMismatch,
    NonFiniteOutput,
    NullPointer,
    CheckedOverflow,
    Overlap
};

class IndianInstrumentError : public std::exception {
public:
    explicit IndianInstrumentError(Error code,
                                   const char* field = "",
                                   const char* msg = "indian_plucked_drone error") noexcept
        : code_(code),
          field_(field ? field : ""),
          msg_(msg ? msg : "indian_plucked_drone error") {}

    Error code() const noexcept { return code_; }
    const char* field() const noexcept { return field_; }
    const char* what() const noexcept override { return msg_; }

private:
    Error code_;
    const char* field_;
    const char* msg_;
};

// ================================================================== //
// Pure ISO C++17 IEEE-754 Math & Security Hygiene Helpers            //
// ================================================================== //

namespace detail {

inline constexpr double IPD_PI       = 3.14159265358979323846264338327950288;
inline constexpr double IPD_TWO_PI   = 6.28318530717958647692528676655900577;
inline constexpr double IPD_PIO2     = 1.57079632679489661923132169163975144;
inline constexpr double IPD_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double IPD_LN2      = 0.69314718055994530941723212145817657;

[[noreturn]] inline void fail(Error e, const char* field, const char* msg) {
    throw IndianInstrumentError(e, field, msg);
}

inline bool checked_add(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (SIZE_MAX - a < b) return false;
    out = a + b;
    return true;
}

inline bool checked_mul(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > SIZE_MAX / a) return false;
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
inline void secure_zero_scalar(T& obj) noexcept {
    static_assert(std::is_trivially_copyable_v<T>, "T must be trivially copyable");
    secure_zero_bytes(&obj, sizeof(T));
}

inline void secure_zero_vec(std::vector<double>& v) noexcept {
    if (!v.empty()) {
        std::size_t bytes = 0u;
        if (checked_mul(v.size(), sizeof(double), bytes)) {
            secure_zero_bytes(v.data(), bytes);
        }
    }
}

template <std::size_t N>
inline void secure_zero_array(std::array<double, N>& a) noexcept {
    std::size_t bytes = 0u;
    if (checked_mul(N, sizeof(double), bytes)) {
        secure_zero_bytes(a.data(), bytes);
    }
}

inline void check_no_overlap(const void* a, const void* b, std::size_t byte_len) {
    if (byte_len == 0u) return;
    if (a == b) {
        fail(Error::Overlap, "buffers", "aliased buffers");
    }
#ifdef UINTPTR_MAX
    std::uintptr_t pa = reinterpret_cast<std::uintptr_t>(a);
    std::uintptr_t pb = reinterpret_cast<std::uintptr_t>(b);
    if ((pa < pb && (pb - pa) < static_cast<std::uintptr_t>(byte_len)) ||
        (pb < pa && (pa - pb) < static_cast<std::uintptr_t>(byte_len))) {
        fail(Error::Overlap, "buffers", "overlapping buffers");
    }
#endif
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

inline double d_clamp(double x, double lo, double hi) noexcept {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

inline double flush_unchecked(double x) noexcept {
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline double d_floor(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (d_abs(x) >= 4503599627370496.0) return x;
    double t = static_cast<double>(static_cast<std::int64_t>(x));
    return (x < t) ? (t - 1.0) : t;
}

inline double d_ceil(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (d_abs(x) >= 4503599627370496.0) return x;
    double t = static_cast<double>(static_cast<std::int64_t>(x));
    return (x > t) ? (t + 1.0) : t;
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
        std::int64_t turns = static_cast<std::int64_t>(x / IPD_TWO_PI);
        x -= static_cast<double>(turns) * IPD_TWO_PI;
    }
    double q_raw = x * IPD_INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    if (r > IPD_PIO2) {
        r -= IPD_PIO2;
        q += 1;
    } else if (r < -IPD_PIO2) {
        r += IPD_PIO2;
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

inline double d_exp2(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 1.0;
    if (x < -1075.0) return 0.0;
    if (x >= 1024.0) return DBL_MAX;
    int k = static_cast<int>(x >= 0.0 ? d_floor(x + 0.5) : d_ceil(x - 0.5));
    double r = x - static_cast<double>(k);
    double arg = r * IPD_LN2;
    double term = 1.0, sum = 1.0;
    for (int i = 1; i <= 18; ++i) {
        term *= arg / static_cast<double>(i);
        sum += term;
    }
    if (k >= 1024) return DBL_MAX;
    return sum * pow2i(k);
}

} // namespace detail

// ================================================================== //
// Deterministic SplitMix64 PRNG                                      //
// ================================================================== //

class SplitMix64 {
public:
    explicit constexpr SplitMix64(std::uint64_t seed = 0u) noexcept : state_(seed) {}

    std::uint64_t next_u64() noexcept {
        state_ += UINT64_C(0x9e3779b97f4a7c15);
        std::uint64_t z = state_;
        z = (z ^ (z >> 30u)) * UINT64_C(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27u)) * UINT64_C(0x94d049bb133111eb);
        return z ^ (z >> 31u);
    }

    double next_unit() noexcept {
        return static_cast<double>(next_u64() >> 11u) / 9007199254740992.0;
    }

    double next_bipolar() noexcept {
        return next_unit() * 2.0 - 1.0;
    }

    bool operator==(const SplitMix64& o) const noexcept { return state_ == o.state_; }
    bool operator!=(const SplitMix64& o) const noexcept { return state_ != o.state_; }

private:
    std::uint64_t state_;
};

// ================================================================== //
// Public Validation & FTZ / CWE-681 Helpers                          //
// ================================================================== //

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite DSP output");
    }
    return detail::flush_unchecked(x);
}

inline double validate_finite(const char* field, double value) {
    if (detail::d_isfinite(value)) return value;
    detail::fail(Error::NonFiniteInput, field, "non-finite input");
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

inline double validate_frequency(const char* field, double freq_hz, double sample_rate_hz) {
    validate_finite(field, freq_hz);
    if (freq_hz == 0.0) {
        detail::fail(Error::ZeroDivision, field, "frequency must be non-zero");
    }
    double nyquist_cap = std::min(sample_rate_hz * 0.45, MAX_STRING_FREQ_HZ);
    if (freq_hz < MIN_STRING_FREQ_HZ || freq_hz > nyquist_cap) {
        detail::fail(Error::OutOfRange, field, "frequency out of valid string range");
    }
    return freq_hz;
}

inline double validate_unit_interval(const char* field, double value) {
    validate_finite(field, value);
    if (value < 0.0 || value > 1.0) {
        detail::fail(Error::OutOfRange, field, "value must be in [0.0, 1.0]");
    }
    return detail::flush_unchecked(value);
}

inline double validate_range(const char* field, double value, double min_val, double max_val) {
    validate_finite(field, value);
    if (value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "value out of range");
    }
    return detail::flush_unchecked(value);
}

inline double validate_positive_bounded(const char* field, double value, double max_val) {
    validate_finite(field, value);
    if (value == 0.0) {
        detail::fail(Error::ZeroDivision, field, "divisor must be non-zero");
    }
    if (value < SUBNORMAL_THRESHOLD || value > max_val) {
        detail::fail(Error::OutOfRange, field, "value out of strictly positive bounded range");
    }
    return value;
}

inline double validate_bridge_admittance(double k) {
    validate_finite("bridge_admittance", k);
    if (detail::d_abs(k) >= 1.0) {
        detail::fail(Error::OutOfRange, "bridge_admittance",
                     "passive coupling requires |k| < 1.0");
    }
    return detail::flush_unchecked(k);
}

inline double validate_meend_cents(double cents) {
    return validate_range("meend_cents", cents, 0.0, MAX_MEEND_CENTS);
}

inline void validate_block_len(std::size_t len) {
    if (len > MAX_BLOCK_SAMPLES) {
        detail::fail(Error::LimitExceeded, "MAX_BLOCK_SAMPLES", "MAX_BLOCK_SAMPLES exceeded");
    }
}

inline void validate_taraf_count(std::size_t count) {
    if (count > MAX_TARAF_STRINGS) {
        detail::fail(Error::LimitExceeded, "MAX_TARAF_STRINGS", "MAX_TARAF_STRINGS exceeded");
    }
}

inline void validate_string_count(const char* field, std::size_t count) {
    if (count == 0u) {
        detail::fail(Error::EmptyInput, field, "string count must not be empty");
    }
    if (count > MAX_STRINGS) {
        detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
    }
}

inline void validate_mode_count(std::size_t count) {
    if (count > MAX_MODES) {
        detail::fail(Error::LimitExceeded, "MAX_MODES", "MAX_MODES exceeded");
    }
}

inline float narrow_f32(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "narrow_f32", "non-finite input to narrow_f32");
    }
    if (detail::d_abs(x) > static_cast<double>(FLT_MAX)) {
        detail::fail(Error::OutOfRange, "narrow_f32", "double exceeds finite float range");
    }
    float f = static_cast<float>(x);
    if (!detail::f_isfinite(f)) {
        detail::fail(Error::NonFiniteOutput, "narrow_f32", "narrowed float is non-finite");
    }
    if (f == 0.0f || detail::f_abs(f) < FLT_MIN) {
        f = 0.0f;
    }
    return f;
}

// ================================================================== //
// 1. Passive Jawari Curved Bridge & Jiva Thread                      //
// ================================================================== //

struct JawariConfig {
    double curvature = 0.65;
    double grazing_threshold = 0.15;
    double jiva_thread = 0.0;
    double brightness = 0.72;
    double formant_sweep_depth = 0.55;

    static JawariConfig tanpura() noexcept {
        return JawariConfig{0.85, 0.10, 0.72, 0.78, 0.80};
    }
    static JawariConfig sitar() noexcept {
        return JawariConfig{0.75, 0.14, 0.10, 0.80, 0.65};
    }
    static JawariConfig sarod() noexcept {
        return JawariConfig{0.30, 0.22, 0.0, 0.45, 0.25};
    }
    static JawariConfig veena() noexcept {
        return JawariConfig{0.58, 0.16, 0.18, 0.65, 0.50};
    }

    JawariConfig validate() const {
        double gt_raw = validate_finite("grazing_threshold", grazing_threshold);
        if (gt_raw == 0.0) {
            detail::fail(Error::ZeroDivision, "grazing_threshold",
                         "grazing_threshold must be non-zero");
        }
        double gt = validate_range("grazing_threshold", gt_raw, 1.0e-6, 1.0);
        return JawariConfig{
            validate_unit_interval("curvature", curvature),
            gt,
            validate_unit_interval("jiva_thread", jiva_thread),
            validate_unit_interval("brightness", brightness),
            validate_unit_interval("formant_sweep_depth", formant_sweep_depth)
        };
    }

    bool operator==(const JawariConfig& o) const noexcept {
        return curvature == o.curvature &&
               grazing_threshold == o.grazing_threshold &&
               jiva_thread == o.jiva_thread &&
               brightness == o.brightness &&
               formant_sweep_depth == o.formant_sweep_depth;
    }
    bool operator!=(const JawariConfig& o) const noexcept { return !(*this == o); }
};

class JawariBridge {
public:
    explicit JawariBridge(const JawariConfig& config = JawariConfig{})
        : config_(config.validate()) {}

    JawariBridge(const JawariBridge&) = default;
    JawariBridge& operator=(const JawariBridge&) = default;
    JawariBridge(JawariBridge&&) noexcept = default;
    JawariBridge& operator=(JawariBridge&&) noexcept = default;
    ~JawariBridge() noexcept {
        detail::secure_zero_scalar(envelope_);
        detail::secure_zero_scalar(lp_state_);
        detail::secure_zero_scalar(ap_state_);
        detail::secure_zero_scalar(prev_in_);
    }

    const JawariConfig& config() const noexcept { return config_; }

    void set_config(const JawariConfig& config) {
        config_ = config.validate();
    }

    void reset() noexcept {
        envelope_ = 0.0;
        lp_state_ = 0.0;
        ap_state_ = 0.0;
        prev_in_ = 0.0;
    }

    double effective_reflection_gain(double incoming) const noexcept {
        double x = detail::flush_unchecked(incoming);
        double mag = detail::d_abs(x);
        double contact = mag / (config_.grazing_threshold + mag);
        double asym_gain = (x < 0.0)
            ? (1.0 - config_.curvature * 0.42 * contact)
            : (1.0 - config_.curvature * 0.10 * contact);
        double dist = detail::d_abs(x + config_.grazing_threshold)
                      / (config_.grazing_threshold + 1.0e-6);
        double buzz_gate = detail::d_exp(-dist * dist * 6.0);
        double jiva_atten = 1.0 - 0.08 * config_.jiva_thread * buzz_gate;
        return detail::d_clamp(asym_gain * jiva_atten, 0.0, 1.0);
    }

    std::pair<double, double> reflect(double incoming) noexcept {
        double x = detail::d_clamp(detail::flush_unchecked(incoming), -4.0, 4.0);
        envelope_ = detail::flush_unchecked(0.996 * envelope_ + 0.004 * detail::d_abs(x));

        double r = effective_reflection_gain(x);
        double grazed = r * x;

        double lp_pole = 0.04 + 0.56 * (1.0 - config_.brightness);
        double damped = (1.0 - lp_pole) * grazed + lp_pole * lp_state_;
        lp_state_ = detail::flush_unchecked(damped);

        double env_norm = envelope_ / (0.20 + envelope_);
        double theta = 0.05 + config_.formant_sweep_depth * 0.22 * env_norm;
        double sin_t = 0.0, cos_t = 1.0;
        detail::d_sincos(theta, sin_t, cos_t);
        double ap_out = sin_t * damped + cos_t * ap_state_;
        ap_state_ = detail::flush_unchecked(cos_t * damped - sin_t * ap_state_);

        double bridge_out = ap_out;
        if (config_.jiva_thread > 0.0 && envelope_ > 1.0e-5) {
            double dist = detail::d_abs(x + config_.grazing_threshold)
                          / (config_.grazing_threshold + 1.0e-6);
            double buzz_gate = detail::d_exp(-dist * dist * 6.0);
            double slope = detail::d_clamp(x - prev_in_, -0.8, 0.8);
            double micro_impulse = 0.24 * config_.jiva_thread * buzz_gate * slope
                                   * (envelope_ / (0.08 + envelope_));
            bridge_out = ap_out * (1.0 - 0.12 * config_.jiva_thread * buzz_gate) + micro_impulse;
        }

        prev_in_ = x;
        return {detail::flush_unchecked(ap_out), detail::flush_unchecked(bridge_out)};
    }

    double envelope() const noexcept { return envelope_; }

    double nominal_group_delay_samples() const noexcept {
        double lp_pole = 0.04 + 0.56 * (1.0 - config_.brightness);
        double lp_delay = lp_pole / (1.0 - lp_pole);
        double env_norm = envelope_ / (0.20 + envelope_);
        double theta = 0.05 + config_.formant_sweep_depth * 0.22 * env_norm;
        double sin_t = detail::d_sin(theta);
        double ap_delay = (1.0 - sin_t) / (1.0 + sin_t);
        return lp_delay + ap_delay;
    }

    bool operator==(const JawariBridge& o) const noexcept {
        return config_ == o.config_ &&
               envelope_ == o.envelope_ &&
               lp_state_ == o.lp_state_ &&
               ap_state_ == o.ap_state_ &&
               prev_in_ == o.prev_in_;
    }
    bool operator!=(const JawariBridge& o) const noexcept { return !(*this == o); }

private:
    JawariConfig config_;
    double envelope_ = 0.0;
    double lp_state_ = 0.0;
    double ap_state_ = 0.0;
    double prev_in_ = 0.0;
};

// ================================================================== //
// 2. Continuous Fractional-Delay Plucked Waveguide                   //
// ================================================================== //

struct StringParams {
    double freq_hz = 220.0;
    double decay = 0.9965;
    double damping = 0.25;
    double pluck_pos = 0.14;
    double bend_smoothing_seconds = 0.012;
    std::optional<JawariConfig> jawari = JawariConfig::sitar();

    static StringParams melody(double freq_hz) noexcept {
        return StringParams{freq_hz, 0.9965, 0.25, 0.14, 0.012, JawariConfig::sitar()};
    }

    StringParams validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        double f = validate_frequency("freq_hz", freq_hz, sr);
        double dec = validate_range("decay", decay, 0.5, 0.9999);
        double damp = validate_range("damping", damping, 0.0, 0.98);
        double pos = validate_range("pluck_pos", pluck_pos, 0.02, 0.5);
        double smooth = validate_range("bend_smoothing_seconds", bend_smoothing_seconds,
                                       0.0, MAX_CONTROL_SECONDS);
        std::optional<JawariConfig> j;
        if (jawari.has_value()) {
            j = jawari->validate();
        }
        return StringParams{f, dec, damp, pos, smooth, j};
    }

    bool operator==(const StringParams& o) const noexcept {
        return freq_hz == o.freq_hz &&
               decay == o.decay &&
               damping == o.damping &&
               pluck_pos == o.pluck_pos &&
               bend_smoothing_seconds == o.bend_smoothing_seconds &&
               jawari == o.jawari;
    }
    bool operator!=(const StringParams& o) const noexcept { return !(*this == o); }
};

class PluckedString {
public:
    PluckedString(double sample_rate_hz, const StringParams& params, std::uint64_t seed)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          rng_(seed) {
        StringParams validated = params.validate(sample_rate_hz_);
        std::size_t max_delay = static_cast<std::size_t>(
            detail::d_ceil(sample_rate_hz_ / MIN_STRING_FREQ_HZ)) + 8u;
        if (max_delay > MAX_DELAY_SAMPLES) {
            max_delay = MAX_DELAY_SAMPLES;
        }
        delay_line_.assign(max_delay, 0.0);
        base_freq_hz_ = validated.freq_hz;
        current_freq_hz_ = validated.freq_hz;
        target_freq_hz_ = validated.freq_hz;
        double bend_coeff = smoothing_coeff(sample_rate_hz_, validated.bend_smoothing_seconds);
        freq_smooth_coeff_ = bend_coeff;
        bend_smooth_coeff_ = bend_coeff;
        decay_ = validated.decay;
        damping_ = validated.damping;
        pluck_pos_ = validated.pluck_pos;
        if (validated.jawari.has_value()) {
            jawari_.emplace(*validated.jawari);
        }
    }

    PluckedString(const PluckedString&) = default;
    PluckedString& operator=(const PluckedString&) = default;
    PluckedString(PluckedString&&) noexcept = default;
    PluckedString& operator=(PluckedString&&) noexcept = default;
    ~PluckedString() noexcept {
        detail::secure_zero_vec(delay_line_);
        detail::secure_zero_scalar(lp_state_);
        detail::secure_zero_scalar(dc_x1_);
        detail::secure_zero_scalar(dc_y1_);
        detail::secure_zero_scalar(current_freq_hz_);
        detail::secure_zero_scalar(current_bend_cents_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double base_freq_hz() const noexcept { return base_freq_hz_; }

    double effective_freq_hz() const noexcept {
        double raw = current_freq_hz_ * detail::d_exp2(current_bend_cents_ / 1200.0);
        return detail::d_clamp(raw, MIN_STRING_FREQ_HZ, sample_rate_hz_ * 0.45);
    }

    double current_delay_samples() const noexcept {
        std::size_t len = delay_line_.size();
        double max_usable = static_cast<double>(len >= 3u ? len - 3u : 0u);
        double raw_delay = sample_rate_hz_ / effective_freq_hz();
        double lp_group_delay = damping_ / std::max(1.0 - damping_, 0.02);
        double jawari_group_delay = jawari_.has_value()
            ? jawari_->nominal_group_delay_samples()
            : 0.0;
        double total_filter_delay = std::min(lp_group_delay + jawari_group_delay, raw_delay * 0.35);
        return detail::d_clamp(raw_delay - total_filter_delay, 2.0, max_usable);
    }

    double current_bend_cents() const noexcept { return current_bend_cents_; }

    void set_pitch_bend_cents_bounded(double cents, double min_cents, double max_cents) {
        double c = validate_range("bend_cents", cents, min_cents, max_cents);
        target_bend_cents_ = c;
        if (bend_smooth_coeff_ == 0.0) {
            current_bend_cents_ = c;
        }
    }

    void set_pitch_bend_immediate_bounded(double cents, double min_cents, double max_cents) {
        double c = validate_range("bend_cents", cents, min_cents, max_cents);
        target_bend_cents_ = c;
        current_bend_cents_ = c;
    }

    void set_target_frequency(double freq_hz, double glide_seconds) {
        double f = validate_frequency("freq_hz", freq_hz, sample_rate_hz_);
        double glide = validate_range("glide_seconds", glide_seconds, 0.0, MAX_CONTROL_SECONDS);
        base_freq_hz_ = f;
        target_freq_hz_ = f;
        freq_smooth_coeff_ = smoothing_coeff(sample_rate_hz_, glide);
        if (freq_smooth_coeff_ == 0.0) {
            current_freq_hz_ = f;
        }
    }

    void set_decay_and_damping(double decay, double damping) {
        double dec = validate_range("decay", decay, 0.5, 0.9999);
        double damp = validate_range("damping", damping, 0.0, 0.98);
        decay_ = dec;
        damping_ = damp;
    }

    JawariBridge* jawari_mut() noexcept {
        return jawari_.has_value() ? &(*jawari_) : nullptr;
    }
    const JawariBridge* jawari() const noexcept {
        return jawari_.has_value() ? &(*jawari_) : nullptr;
    }

    void pluck(double velocity,
               std::optional<double> pluck_pos_override = std::nullopt,
               std::optional<double> brightness_override = std::nullopt) {
        double vel = validate_unit_interval("velocity", velocity);
        double pos = pluck_pos_override.has_value()
            ? validate_range("pluck_pos", *pluck_pos_override, 0.02, 0.5)
            : pluck_pos_;
        double bright = brightness_override.has_value()
            ? validate_unit_interval("brightness", *brightness_override)
            : 0.78;
        if (vel == 0.0) return;

        std::size_t len = delay_line_.size();
        std::size_t period = static_cast<std::size_t>(detail::d_round(current_delay_samples()));
        if (period < 4u) period = 4u;
        if (period > len - 2u) period = len - 2u;

        double comb_f = detail::d_round(static_cast<double>(period) * pos);
        std::size_t comb_delay = 1u;
        if (comb_f >= 1.0 && comb_f <= static_cast<double>(period - 1u)) {
            comb_delay = static_cast<std::size_t>(comb_f);
        } else if (comb_f > static_cast<double>(period - 1u)) {
            comb_delay = period - 1u;
        }

        double lp_alpha = 0.08 + 0.75 * (1.0 - bright);
        double lp = 0.0;
        double prev_noise = 0.0;
        for (std::size_t i = 0u; i < period; ++i) {
            double n = rng_.next_bipolar();
            lp = (1.0 - lp_alpha) * n + lp_alpha * lp;
            double win = detail::d_sin(
                detail::IPD_PI * (static_cast<double>(i) + 0.5) / static_cast<double>(period));
            double raw = vel * (0.75 * lp + 0.25 * (lp - prev_noise)) * (0.35 + 0.65 * win);
            prev_noise = lp;

            std::size_t idx = (write_idx_ + len - period + i) % len;
            double existing = delay_line_[idx];
            double comb_sub = 0.0;
            if (i >= comb_delay) {
                std::size_t ci = (write_idx_ + len - period + i - comb_delay) % len;
                comb_sub = 0.45 * delay_line_[ci];
            }
            double combined = existing + raw - comb_sub;
            double bounded = combined / (1.0 + 0.25 * detail::d_abs(combined));
            delay_line_[idx] = detail::flush_unchecked(detail::d_clamp(bounded, -1.0, 1.0));
        }
    }

    void inject_transient(double impulse) noexcept {
        double x = detail::d_clamp(detail::flush_unchecked(impulse), -1.0, 1.0);
        if (x == 0.0) return;
        std::size_t len = delay_line_.size();
        std::size_t idx = (write_idx_ + len - 1u) % len;
        double combined = detail::d_clamp(delay_line_[idx] + x, -1.0, 1.0);
        delay_line_[idx] = detail::flush_unchecked(combined);
    }

    void reset() noexcept {
        std::fill(delay_line_.begin(), delay_line_.end(), 0.0);
        write_idx_ = 0u;
        lp_state_ = 0.0;
        dc_x1_ = 0.0;
        dc_y1_ = 0.0;
        current_freq_hz_ = target_freq_hz_;
        current_bend_cents_ = target_bend_cents_;
        if (jawari_.has_value()) {
            jawari_->reset();
        }
    }

    double energy() const noexcept {
        double sum = 0.0;
        for (double s : delay_line_) {
            sum += s * s;
        }
        return detail::flush_unchecked(sum);
    }

    std::pair<double, double> tick_with_excitation(double external_input) noexcept {
        if (bend_smooth_coeff_ > 0.0) {
            current_bend_cents_ = detail::flush_unchecked(
                target_bend_cents_
                + bend_smooth_coeff_ * (current_bend_cents_ - target_bend_cents_));
        }
        if (freq_smooth_coeff_ > 0.0) {
            current_freq_hz_ = detail::flush_unchecked(
                target_freq_hz_
                + freq_smooth_coeff_ * (current_freq_hz_ - target_freq_hz_));
        }

        std::size_t len = delay_line_.size();
        double delay = current_delay_samples();
        std::size_t int_delay = static_cast<std::size_t>(detail::d_floor(delay));
        double frac = delay - static_cast<double>(int_delay);

        std::size_t idx0 = (write_idx_ + len - int_delay) % len;
        std::size_t idx1 = (idx0 + len - 1u) % len;
        double delayed = (1.0 - frac) * delay_line_[idx0] + frac * delay_line_[idx1];

        double lp = (1.0 - damping_) * delayed + damping_ * lp_state_;
        lp_state_ = detail::flush_unchecked(lp);
        double loop_wave = detail::flush_unchecked(lp * decay_);

        double reflected = loop_wave;
        double bridge_tap = loop_wave;
        if (jawari_.has_value()) {
            auto res = jawari_->reflect(loop_wave);
            reflected = res.first;
            bridge_tap = res.second;
        }

        double ext = detail::d_clamp(detail::flush_unchecked(external_input), -1.0, 1.0);
        double next_write = detail::flush_unchecked(detail::d_clamp(reflected + ext, -2.0, 2.0));
        delay_line_[write_idx_] = next_write;
        write_idx_ = (write_idx_ + 1u) % len;

        double dc_out = bridge_tap - dc_x1_ + 0.995 * dc_y1_;
        dc_x1_ = bridge_tap;
        dc_y1_ = detail::flush_unchecked(dc_out);

        return {detail::flush_unchecked(bridge_tap), detail::flush_unchecked(dc_y1_)};
    }

    double process_sample() noexcept {
        return tick_with_excitation(0.0).second;
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = process_sample();
        }
    }

    bool operator==(const PluckedString& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               delay_line_ == o.delay_line_ &&
               write_idx_ == o.write_idx_ &&
               base_freq_hz_ == o.base_freq_hz_ &&
               current_freq_hz_ == o.current_freq_hz_ &&
               target_freq_hz_ == o.target_freq_hz_ &&
               freq_smooth_coeff_ == o.freq_smooth_coeff_ &&
               target_bend_cents_ == o.target_bend_cents_ &&
               current_bend_cents_ == o.current_bend_cents_ &&
               bend_smooth_coeff_ == o.bend_smooth_coeff_ &&
               decay_ == o.decay_ &&
               damping_ == o.damping_ &&
               pluck_pos_ == o.pluck_pos_ &&
               lp_state_ == o.lp_state_ &&
               dc_x1_ == o.dc_x1_ &&
               dc_y1_ == o.dc_y1_ &&
               jawari_ == o.jawari_ &&
               rng_ == o.rng_;
    }
    bool operator!=(const PluckedString& o) const noexcept { return !(*this == o); }

private:
    static double smoothing_coeff(double sample_rate_hz, double time_seconds) noexcept {
        if (time_seconds <= 0.0) return 0.0;
        double samples = time_seconds * sample_rate_hz;
        if (samples <= 1.0) return 0.0;
        return detail::flush_unchecked(detail::d_exp(-1.0 / samples));
    }

    double sample_rate_hz_;
    std::vector<double> delay_line_;
    std::size_t write_idx_ = 0u;
    double base_freq_hz_ = 0.0;
    double current_freq_hz_ = 0.0;
    double target_freq_hz_ = 0.0;
    double freq_smooth_coeff_ = 0.0;
    double target_bend_cents_ = 0.0;
    double current_bend_cents_ = 0.0;
    double bend_smooth_coeff_ = 0.0;
    double decay_ = 0.0;
    double damping_ = 0.0;
    double pluck_pos_ = 0.0;
    double lp_state_ = 0.0;
    double dc_x1_ = 0.0;
    double dc_y1_ = 0.0;
    std::optional<JawariBridge> jawari_;
    SplitMix64 rng_;
};

// ================================================================== //
// 3. Sympathetic Taraf String Bank                                   //
// ================================================================== //

struct TarafConfig {
    std::vector<double> frequencies_hz;
    double bridge_admittance = 0.08;
    double decay = 0.9988;
    double damping = 0.24;
    double output_gain = 0.40;

    static TarafConfig sitar_yaman_11(double sa_hz) {
        static constexpr double RATIOS[11] = {
            15.0 / 16.0, 1.0, 9.0 / 8.0, 5.0 / 4.0, 45.0 / 32.0,
            3.0 / 2.0, 5.0 / 3.0, 15.0 / 8.0, 2.0, 9.0 / 4.0, 5.0 / 2.0
        };
        std::vector<double> freqs;
        freqs.reserve(11u);
        for (double r : RATIOS) freqs.push_back(sa_hz * r);
        return TarafConfig{std::move(freqs), 0.08, 0.9988, 0.24, 0.40};
    }

    static TarafConfig sitar_bhairav_13(double sa_hz) {
        static constexpr double RATIOS[13] = {
            5.0 / 6.0, 15.0 / 16.0, 1.0, 16.0 / 15.0, 5.0 / 4.0,
            4.0 / 3.0, 3.0 / 2.0, 8.0 / 5.0, 15.0 / 8.0, 2.0,
            32.0 / 15.0, 5.0 / 2.0, 8.0 / 3.0
        };
        std::vector<double> freqs;
        freqs.reserve(13u);
        for (double r : RATIOS) freqs.push_back(sa_hz * r);
        return TarafConfig{std::move(freqs), 0.08, 0.9988, 0.24, 0.40};
    }

    static TarafConfig sarod_15(double sa_hz) {
        static constexpr double RATIOS[15] = {
            3.0 / 4.0, 5.0 / 6.0, 15.0 / 16.0, 1.0, 9.0 / 8.0,
            6.0 / 5.0, 5.0 / 4.0, 4.0 / 3.0, 45.0 / 32.0, 3.0 / 2.0,
            8.0 / 5.0, 5.0 / 3.0, 9.0 / 5.0, 15.0 / 8.0, 2.0
        };
        std::vector<double> freqs;
        freqs.reserve(15u);
        for (double r : RATIOS) freqs.push_back(sa_hz * r);
        return TarafConfig{std::move(freqs), 0.075, 0.9982, 0.18, 0.35};
    }

    TarafConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        validate_taraf_count(frequencies_hz.size());
        std::vector<double> clean_freqs;
        clean_freqs.reserve(frequencies_hz.size());
        for (double f : frequencies_hz) {
            clean_freqs.push_back(validate_frequency("taraf_freq_hz", f, sr));
        }
        return TarafConfig{
            std::move(clean_freqs),
            validate_bridge_admittance(bridge_admittance),
            validate_range("taraf_decay", decay, 0.9, 0.9999),
            validate_range("taraf_damping", damping, 0.0, 0.95),
            validate_unit_interval("taraf_output_gain", output_gain)
        };
    }
};

class TarafBank {
public:
    TarafBank(double sample_rate_hz, const TarafConfig& config, std::uint64_t seed) {
        TarafConfig validated = config.validate(sample_rate_hz);
        std::size_t count = validated.frequencies_hz.size();
        strings_.reserve(count);
        for (std::size_t idx = 0u; idx < count; ++idx) {
            StringParams params{
                validated.frequencies_hz[idx],
                validated.decay,
                validated.damping,
                0.12,
                0.0,
                std::nullopt
            };
            strings_.emplace_back(
                sample_rate_hz,
                params,
                seed ^ ((static_cast<std::uint64_t>(idx) + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
        }
        bridge_admittance_ = validated.bridge_admittance;
        output_gain_ = validated.output_gain;
        norm_scale_ = (count == 0u) ? 0.0 : (1.0 / detail::d_sqrt(static_cast<double>(count)));
        energies_.fill(0.0);
    }

    TarafBank(const TarafBank&) = default;
    TarafBank& operator=(const TarafBank&) = default;
    TarafBank(TarafBank&&) noexcept = default;
    TarafBank& operator=(TarafBank&&) noexcept = default;
    ~TarafBank() noexcept {
        detail::secure_zero_array(energies_);
        detail::secure_zero_scalar(bridge_admittance_);
        detail::secure_zero_scalar(output_gain_);
    }

    std::size_t len() const noexcept { return strings_.size(); }
    bool is_empty() const noexcept { return strings_.empty(); }
    double bridge_admittance() const noexcept { return bridge_admittance_; }

    void set_bridge_admittance(double k) {
        bridge_admittance_ = validate_bridge_admittance(k);
    }

    void pluck_string(std::size_t index, double velocity) {
        if (index >= strings_.size()) {
            detail::fail(Error::OutOfRange, "taraf_index", "taraf string index out of bounds");
        }
        strings_[index].pluck(velocity);
    }

    void reset() noexcept {
        for (auto& s : strings_) {
            s.reset();
        }
        energies_.fill(0.0);
    }

    std::optional<double> string_energy(std::size_t index) const noexcept {
        if (index < strings_.size()) {
            return energies_[index];
        }
        return std::nullopt;
    }

    std::optional<double> delay_line_energy(std::size_t index) const noexcept {
        if (index < strings_.size()) {
            return strings_[index].energy();
        }
        return std::nullopt;
    }

    double process_sample(double bridge_velocity) noexcept {
        if (strings_.empty()) return 0.0;
        double drive = detail::flush_unchecked(bridge_admittance_ * bridge_velocity);
        double sum = 0.0;
        for (std::size_t idx = 0u; idx < strings_.size(); ++idx) {
            double out = strings_[idx].tick_with_excitation(drive).second;
            energies_[idx] = detail::flush_unchecked(0.995 * energies_[idx] + 0.005 * out * out);
            sum += out;
        }
        return detail::flush_unchecked(sum * norm_scale_ * output_gain_);
    }

    void render_block(const double* bridge_velocities, double* output, std::size_t len) {
        if (bridge_velocities == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "buffers", "null pointer passed to TarafBank::render_block");
        }
        validate_block_len(len);
        std::size_t bytes = 0u;
        if (!detail::checked_mul(len, sizeof(double), bytes)) {
            detail::fail(Error::CheckedOverflow, "len", "buffer byte size overflow");
        }
        detail::check_no_overlap(bridge_velocities, output, bytes);
        for (std::size_t i = 0u; i < len; ++i) {
            if (!detail::d_isfinite(bridge_velocities[i])) {
                detail::fail(Error::NonFiniteInput, "bridge_velocities",
                             "non-finite bridge velocity");
            }
        }
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample(bridge_velocities[i]);
        }
    }

    void render_block(const std::vector<double>& bridge_velocities, std::vector<double>& output) {
        validate_block_len(output.size());
        if (bridge_velocities.size() != output.size()) {
            detail::fail(Error::LengthMismatch, "bridge_velocities",
                         "bridge_velocities length does not match output");
        }
        if (output.empty()) return;
        render_block(bridge_velocities.data(), output.data(), output.size());
    }

    bool operator==(const TarafBank& o) const noexcept {
        return strings_ == o.strings_ &&
               bridge_admittance_ == o.bridge_admittance_ &&
               output_gain_ == o.output_gain_ &&
               norm_scale_ == o.norm_scale_ &&
               energies_ == o.energies_;
    }
    bool operator!=(const TarafBank& o) const noexcept { return !(*this == o); }

private:
    std::vector<PluckedString> strings_;
    double bridge_admittance_ = 0.0;
    double output_gain_ = 0.0;
    double norm_scale_ = 0.0;
    std::array<double, MAX_TARAF_STRINGS> energies_{};
};

// ================================================================== //
// 4. Modal Body Resonator & Veena Variant                            //
// ================================================================== //

enum class VeenaVariant {
    Rudra = 0,
    Saraswati = 1
};

struct ModalSpec {
    double freq_hz = 200.0;
    double decay_radius = 0.98;
    double gain = 0.3;

    bool operator==(const ModalSpec& o) const noexcept {
        return freq_hz == o.freq_hz &&
               decay_radius == o.decay_radius &&
               gain == o.gain;
    }
    bool operator!=(const ModalSpec& o) const noexcept { return !(*this == o); }
};

namespace detail {

struct CoupledMode {
    double cos_w = 1.0;
    double sin_w = 0.0;
    double radius = 0.98;
    double input_scale = 0.0;
    double u = 0.0;
    double v = 0.0;

    static CoupledMode make(double sample_rate_hz, const ModalSpec& spec) {
        double freq = validate_frequency("mode_freq_hz", spec.freq_hz, sample_rate_hz);
        double radius = validate_range("mode_decay_radius", spec.decay_radius, 0.01, 0.9995);
        double gain = validate_unit_interval("mode_gain", spec.gain);
        double w = IPD_TWO_PI * freq / sample_rate_hz;
        double sin_w = 0.0, cos_w = 1.0;
        d_sincos(w, sin_w, cos_w);
        return CoupledMode{cos_w, sin_w, radius, gain * (1.0 - radius), 0.0, 0.0};
    }

    double tick(double x) noexcept {
        double rot_u = cos_w * u - sin_w * v;
        double rot_v = sin_w * u + cos_w * v;
        u = flush_unchecked(radius * rot_u + input_scale * x);
        v = flush_unchecked(radius * rot_v);
        return u;
    }

    void reset() noexcept {
        u = 0.0;
        v = 0.0;
    }

    bool operator==(const CoupledMode& o) const noexcept {
        return cos_w == o.cos_w && sin_w == o.sin_w && radius == o.radius &&
               input_scale == o.input_scale && u == o.u && v == o.v;
    }
    bool operator!=(const CoupledMode& o) const noexcept { return !(*this == o); }
};

} // namespace detail

class ModalBodyResonator {
public:
    ModalBodyResonator(double sample_rate_hz,
                       const ModalSpec* specs,
                       std::size_t num_modes,
                       double dry_mix,
                       double wet_mix) {
        double sr = validate_sample_rate(sample_rate_hz);
        validate_mode_count(num_modes);
        if (num_modes > 0u && specs == nullptr) {
            detail::fail(Error::NullPointer, "specs", "modal specs pointer is null");
        }
        dry_mix_ = validate_unit_interval("dry_mix", dry_mix);
        wet_mix_ = validate_unit_interval("wet_mix", wet_mix);

        modes_.reserve(num_modes);
        for (std::size_t i = 0u; i < num_modes; ++i) {
            modes_.push_back(detail::CoupledMode::make(sr, specs[i]));
        }
        norm_scale_ = modes_.empty()
            ? 0.0
            : (1.0 / detail::d_sqrt(static_cast<double>(modes_.size())));
    }

    ModalBodyResonator(double sample_rate_hz,
                       const std::vector<ModalSpec>& specs,
                       double dry_mix,
                       double wet_mix)
        : ModalBodyResonator(sample_rate_hz, specs.data(), specs.size(), dry_mix, wet_mix) {}

    ModalBodyResonator(const ModalBodyResonator&) = default;
    ModalBodyResonator& operator=(const ModalBodyResonator&) = default;
    ModalBodyResonator(ModalBodyResonator&&) noexcept = default;
    ModalBodyResonator& operator=(ModalBodyResonator&&) noexcept = default;
    ~ModalBodyResonator() noexcept {
        if (!modes_.empty()) {
            std::size_t bytes = 0u;
            if (detail::checked_mul(modes_.size(), sizeof(detail::CoupledMode), bytes)) {
                detail::secure_zero_bytes(modes_.data(), bytes);
            }
        }
    }

    static ModalBodyResonator tanpura_tumbi(double sample_rate_hz, double wet_mix) {
        double sr = validate_sample_rate(sample_rate_hz);
        static constexpr ModalSpec RAW[6] = {
            {115.0, 0.992, 0.55}, {195.0, 0.990, 0.50}, {285.0, 0.986, 0.42},
            {430.0, 0.980, 0.35}, {680.0, 0.972, 0.25}, {1120.0, 0.960, 0.18}
        };
        auto specs = clamp_specs_to_sr(sr, RAW, 6u);
        return ModalBodyResonator(sr, specs, 0.72, wet_mix);
    }

    static ModalBodyResonator sitar_tumba(double sample_rate_hz, double wet_mix) {
        double sr = validate_sample_rate(sample_rate_hz);
        static constexpr ModalSpec RAW[6] = {
            {135.0, 0.990, 0.48}, {245.0, 0.988, 0.50}, {390.0, 0.983, 0.42},
            {640.0, 0.978, 0.32}, {980.0, 0.970, 0.24}, {1520.0, 0.962, 0.18}
        };
        auto specs = clamp_specs_to_sr(sr, RAW, 6u);
        return ModalBodyResonator(sr, specs, 0.76, wet_mix);
    }

    static ModalBodyResonator sarod_chamra(double sample_rate_hz, double wet_mix) {
        double sr = validate_sample_rate(sample_rate_hz);
        static constexpr ModalSpec RAW[5] = {
            {145.0, 0.986, 0.58}, {235.0, 0.982, 0.52}, {340.0, 0.976, 0.40},
            {510.0, 0.968, 0.28}, {760.0, 0.955, 0.16}
        };
        auto specs = clamp_specs_to_sr(sr, RAW, 5u);
        return ModalBodyResonator(sr, specs, 0.74, wet_mix);
    }

    static ModalBodyResonator veena_tumbi(double sample_rate_hz,
                                          VeenaVariant variant,
                                          double wet_mix) {
        double sr = validate_sample_rate(sample_rate_hz);
        if (variant != VeenaVariant::Rudra && variant != VeenaVariant::Saraswati) {
            detail::fail(Error::OutOfRange, "variant", "invalid VeenaVariant");
        }
        static constexpr ModalSpec RUDRA[7] = {
            {98.0, 0.994, 0.65}, {165.0, 0.992, 0.58}, {260.0, 0.988, 0.46},
            {385.0, 0.982, 0.34}, {570.0, 0.975, 0.24}, {890.0, 0.965, 0.16},
            {1320.0, 0.955, 0.12}
        };
        static constexpr ModalSpec SARASWATI[7] = {
            {122.0, 0.992, 0.58}, {210.0, 0.989, 0.52}, {330.0, 0.984, 0.44},
            {510.0, 0.978, 0.34}, {790.0, 0.970, 0.24}, {1240.0, 0.960, 0.16},
            {1850.0, 0.950, 0.11}
        };
        const ModalSpec* raw = (variant == VeenaVariant::Rudra) ? RUDRA : SARASWATI;
        auto specs = clamp_specs_to_sr(sr, raw, 7u);
        return ModalBodyResonator(sr, specs, 0.70, wet_mix);
    }

    static ModalBodyResonator santoor_box(double sample_rate_hz, double wet_mix) {
        double sr = validate_sample_rate(sample_rate_hz);
        static constexpr ModalSpec RAW[6] = {
            {240.0, 0.982, 0.42}, {420.0, 0.978, 0.46}, {690.0, 0.972, 0.42},
            {1080.0, 0.965, 0.34}, {1640.0, 0.955, 0.25}, {2420.0, 0.945, 0.18}
        };
        auto specs = clamp_specs_to_sr(sr, RAW, 6u);
        return ModalBodyResonator(sr, specs, 0.78, wet_mix);
    }

    std::size_t mode_count() const noexcept { return modes_.size(); }

    void reset() noexcept {
        for (auto& m : modes_) {
            m.reset();
        }
    }

    double process_sample(double input) noexcept {
        double x = detail::d_clamp(detail::flush_unchecked(input), -4.0, 4.0);
        double sum = 0.0;
        for (auto& m : modes_) {
            sum += m.tick(x);
        }
        double wet = sum * norm_scale_ * wet_mix_;
        return detail::flush_unchecked(dry_mix_ * x + wet);
    }

    bool operator==(const ModalBodyResonator& o) const noexcept {
        return modes_ == o.modes_ &&
               dry_mix_ == o.dry_mix_ &&
               wet_mix_ == o.wet_mix_ &&
               norm_scale_ == o.norm_scale_;
    }
    bool operator!=(const ModalBodyResonator& o) const noexcept { return !(*this == o); }

private:
    static std::vector<ModalSpec> clamp_specs_to_sr(double sr,
                                                      const ModalSpec* raw,
                                                      std::size_t count) {
        double max_f = sr * 0.42;
        std::vector<ModalSpec> out;
        out.reserve(std::min(count, MAX_MODES));
        for (std::size_t i = 0u; i < count && out.size() < MAX_MODES; ++i) {
            if (raw[i].freq_hz >= 25.0 && raw[i].freq_hz <= max_f) {
                out.push_back(raw[i]);
            }
        }
        return out;
    }

    std::vector<detail::CoupledMode> modes_;
    double dry_mix_ = 0.0;
    double wet_mix_ = 0.0;
    double norm_scale_ = 0.0;
};

// ================================================================== //
// 5. Tanpura Drone Synthesizer                                       //
// ================================================================== //

enum class TanpuraTuningKind {
    PaSaSaSa = 0,
    MaSaSaSa = 1,
    NiSaSaSa = 2,
    FiveStringPaSaSaSa = 3,
    Custom = 4
};

struct TanpuraTuning {
    TanpuraTuningKind kind = TanpuraTuningKind::PaSaSaSa;
    std::vector<double> custom_freqs_hz;

    static TanpuraTuning pa_sa_sa_sa() noexcept {
        return TanpuraTuning{TanpuraTuningKind::PaSaSaSa, {}};
    }
    static TanpuraTuning ma_sa_sa_sa() noexcept {
        return TanpuraTuning{TanpuraTuningKind::MaSaSaSa, {}};
    }
    static TanpuraTuning ni_sa_sa_sa() noexcept {
        return TanpuraTuning{TanpuraTuningKind::NiSaSaSa, {}};
    }
    static TanpuraTuning five_string_pa_sa_sa_sa() noexcept {
        return TanpuraTuning{TanpuraTuningKind::FiveStringPaSaSaSa, {}};
    }
    static TanpuraTuning custom(std::vector<double> freqs) {
        return TanpuraTuning{TanpuraTuningKind::Custom, std::move(freqs)};
    }

    std::vector<double> resolve_frequencies(double sa_hz) const {
        switch (kind) {
            case TanpuraTuningKind::PaSaSaSa:
                return {sa_hz * 0.75, sa_hz, sa_hz, sa_hz * 0.5};
            case TanpuraTuningKind::MaSaSaSa:
                return {sa_hz * (2.0 / 3.0), sa_hz, sa_hz, sa_hz * 0.5};
            case TanpuraTuningKind::NiSaSaSa:
                return {sa_hz * (15.0 / 16.0), sa_hz, sa_hz, sa_hz * 0.5};
            case TanpuraTuningKind::FiveStringPaSaSaSa:
                return {sa_hz * 0.75, sa_hz, sa_hz, sa_hz * (15.0 / 16.0), sa_hz * 0.5};
            case TanpuraTuningKind::Custom:
                if (custom_freqs_hz.size() > MAX_STRINGS) {
                    detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
                }
                return custom_freqs_hz;
            default:
                detail::fail(Error::OutOfRange, "tuning", "invalid TanpuraTuningKind");
        }
    }
};

struct TanpuraConfig {
    double sa_hz = 130.81;
    TanpuraTuning tuning = TanpuraTuning::pa_sa_sa_sa();
    double pluck_interval_seconds = 0.70;
    double pluck_velocity = 0.78;
    JawariConfig jawari = JawariConfig::tanpura();
    double body_resonance = 0.40;
    std::uint64_t seed = UINT64_C(0x7A4B0001);

    static TanpuraConfig make(double sa_hz, TanpuraTuning tuning) {
        return TanpuraConfig{
            sa_hz, std::move(tuning), 0.70, 0.78,
            JawariConfig::tanpura(), 0.40, UINT64_C(0x7A4B0001)
        };
    }
};

class TanpuraSynth {
public:
    TanpuraSynth(double sample_rate_hz, const TanpuraConfig& config = TanpuraConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          body_(make_validated_body(sample_rate_hz_, config)),
          rng_(config.seed ^ UINT64_C(0xCAFEBABE)) {
        validate_frequency("sa_hz", config.sa_hz, sample_rate_hz_);
        if (config.tuning.kind == TanpuraTuningKind::Custom) {
            validate_string_count("tanpura_strings", config.tuning.custom_freqs_hz.size());
        }
        std::vector<double> freqs = config.tuning.resolve_frequencies(config.sa_hz);
        validate_string_count("tanpura_strings", freqs.size());
        for (double f : freqs) {
            validate_frequency("tanpura_string_freq_hz", f, sample_rate_hz_);
        }
        double interval = validate_range("pluck_interval_seconds",
                                         config.pluck_interval_seconds,
                                         0.05, MAX_CONTROL_SECONDS);
        pluck_velocity_ = validate_unit_interval("pluck_velocity", config.pluck_velocity);
        JawariConfig jawari = config.jawari.validate();

        double max_freq = std::min(sample_rate_hz_ * 0.45, MAX_STRING_FREQ_HZ);
        strings_.reserve(freqs.size());
        for (std::size_t i = 0u; i < freqs.size(); ++i) {
            double detune_ratio = (freqs.size() >= 4u && i == 2u) ? 1.0007 : 1.0;
            double f_eff = detail::d_clamp(freqs[i] * detune_ratio, MIN_STRING_FREQ_HZ, max_freq);
            strings_.emplace_back(
                sample_rate_hz_,
                StringParams{f_eff, 0.9986, 0.14, 0.11, 0.0, jawari},
                config.seed ^ ((static_cast<std::uint64_t>(i) + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
        }

        pluck_interval_samples_ = static_cast<std::uint64_t>(
            std::max(detail::d_round(interval * sample_rate_hz_), 1.0));
        norm_scale_ = 1.0 / detail::d_sqrt(static_cast<double>(strings_.size()));
    }

    TanpuraSynth(const TanpuraSynth&) = default;
    TanpuraSynth& operator=(const TanpuraSynth&) = default;
    TanpuraSynth(TanpuraSynth&&) noexcept = default;
    TanpuraSynth& operator=(TanpuraSynth&&) noexcept = default;
    ~TanpuraSynth() noexcept {
        detail::secure_zero_scalar(samples_until_next_pluck_);
        detail::secure_zero_scalar(next_string_index_);
    }

    std::size_t string_count() const noexcept { return strings_.size(); }
    std::size_t next_string_index() const noexcept { return next_string_index_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }

    void set_auto_cycle(bool enabled) noexcept { auto_cycle_ = enabled; }

    std::size_t trigger_next_pluck() {
        std::size_t idx = next_string_index_;
        double micro_var = 0.92 + 0.08 * rng_.next_unit();
        double vel = detail::d_clamp(pluck_velocity_ * micro_var, 0.0, 1.0);
        strings_[idx].pluck(vel, std::nullopt, 0.75);
        next_string_index_ = (idx + 1u) % strings_.size();
        return idx;
    }

    double total_string_energy() const noexcept {
        double sum = 0.0;
        for (const auto& s : strings_) {
            sum += s.energy();
        }
        return sum;
    }

    void reset() noexcept {
        for (auto& s : strings_) {
            s.reset();
        }
        body_.reset();
        samples_until_next_pluck_ = 0u;
        next_string_index_ = 0u;
    }

    double process_sample() noexcept {
        if (auto_cycle_) {
            if (samples_until_next_pluck_ == 0u) {
                trigger_next_pluck();
                samples_until_next_pluck_ = pluck_interval_samples_;
            } else {
                samples_until_next_pluck_ -= 1u;
            }
        }
        double sum = 0.0;
        for (auto& s : strings_) {
            sum += s.process_sample();
        }
        double mix = sum * norm_scale_ * 0.9;
        return detail::d_clamp(body_.process_sample(mix), -1.0, 1.0);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = process_sample();
        }
    }

private:
    static ModalBodyResonator make_validated_body(double sr, const TanpuraConfig& config) {
        double body_res = validate_unit_interval("body_resonance", config.body_resonance);
        return ModalBodyResonator::tanpura_tumbi(sr, body_res);
    }

    double sample_rate_hz_;
    std::vector<PluckedString> strings_;
    ModalBodyResonator body_;
    std::uint64_t pluck_interval_samples_ = 1u;
    std::uint64_t samples_until_next_pluck_ = 0u;
    std::size_t next_string_index_ = 0u;
    double pluck_velocity_ = 0.0;
    bool auto_cycle_ = true;
    double norm_scale_ = 0.0;
    SplitMix64 rng_;
};

// ================================================================== //
// 6. Sitar Synthesizer                                               //
// ================================================================== //

struct SitarConfig {
    double sa_hz = 261.63;
    double baj_freq_hz = 261.63;
    std::vector<double> chikari_freqs_hz;
    TarafConfig taraf;
    JawariConfig jawari = JawariConfig::sitar();
    double body_resonance = 0.34;
    std::uint64_t seed = UINT64_C(0x517A0011);

    static SitarConfig yaman_11(double sa_hz) {
        return SitarConfig{
            sa_hz, sa_hz,
            {sa_hz * 2.0, sa_hz * 3.0, sa_hz * 4.0},
            TarafConfig::sitar_yaman_11(sa_hz),
            JawariConfig::sitar(),
            0.34,
            UINT64_C(0x517A0011)
        };
    }

    static SitarConfig bhairav_13(double sa_hz) {
        return SitarConfig{
            sa_hz, sa_hz,
            {sa_hz * 2.0, sa_hz * 3.0},
            TarafConfig::sitar_bhairav_13(sa_hz),
            JawariConfig::sitar(),
            0.34,
            UINT64_C(0x517A0013)
        };
    }
};

class SitarSynth {
public:
    SitarSynth(double sample_rate_hz, const SitarConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          baj_(make_baj(sample_rate_hz_, config)),
          taraf_(sample_rate_hz_, config.taraf, config.seed ^ UINT64_C(0x517AFFFF)),
          body_(ModalBodyResonator::sitar_tumba(
              sample_rate_hz_,
              validate_unit_interval("body_resonance", config.body_resonance))) {
        JawariConfig jawari = config.jawari.validate();
        chikari_.reserve(config.chikari_freqs_hz.size());
        for (std::size_t i = 0u; i < config.chikari_freqs_hz.size(); ++i) {
            chikari_.emplace_back(
                sample_rate_hz_,
                StringParams{config.chikari_freqs_hz[i], 0.9942, 0.22, 0.15, 0.0, jawari},
                config.seed ^ ((static_cast<std::uint64_t>(i) + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
        }
    }

    SitarSynth(const SitarSynth&) = default;
    SitarSynth& operator=(const SitarSynth&) = default;
    SitarSynth(SitarSynth&&) noexcept = default;
    SitarSynth& operator=(SitarSynth&&) noexcept = default;
    ~SitarSynth() noexcept = default;

    void pluck_baj(double freq_hz, double velocity, double pluck_pos) {
        double freq = validate_frequency("freq_hz", freq_hz, sample_rate_hz_);
        double vel = validate_unit_interval("velocity", velocity);
        double pos = validate_range("pluck_pos", pluck_pos, 0.02, 0.5);
        baj_.set_target_frequency(freq, 0.0);
        baj_.pluck(vel, pos, 0.84);
    }

    void set_meend_cents(double cents) {
        double c = validate_meend_cents(cents);
        baj_.set_pitch_bend_cents_bounded(c, 0.0, 700.0);
    }

    void strum_chikari(double velocity) {
        double vel = validate_unit_interval("velocity", velocity);
        for (auto& c : chikari_) {
            c.pluck(vel * 0.72, std::nullopt, 0.76);
        }
    }

    void pluck_chikari(std::size_t index, double velocity) {
        double vel = validate_unit_interval("velocity", velocity);
        if (index >= chikari_.size()) {
            detail::fail(Error::OutOfRange, "chikari_index", "chikari string index out of bounds");
        }
        chikari_[index].pluck(vel, std::nullopt, 0.76);
    }

    double baj_effective_freq_hz() const noexcept { return baj_.effective_freq_hz(); }
    double baj_delay_samples() const noexcept { return baj_.current_delay_samples(); }
    const TarafBank& taraf() const noexcept { return taraf_; }
    TarafBank& taraf_mut() noexcept { return taraf_; }
    std::size_t total_strings() const noexcept { return 1u + chikari_.size() + taraf_.len(); }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }

    void reset() noexcept {
        baj_.reset();
        for (auto& c : chikari_) c.reset();
        taraf_.reset();
        body_.reset();
    }

    double process_sample() noexcept {
        double baj_audio = baj_.tick_with_excitation(0.0).second;
        double chikari_sum = 0.0;
        for (auto& c : chikari_) {
            chikari_sum += c.process_sample();
        }
        double taraf_out = taraf_.process_sample(baj_audio);
        double mix = baj_audio * 0.72 + chikari_sum * 0.16 + taraf_out * 0.42;
        return detail::d_clamp(body_.process_sample(mix), -1.0, 1.0);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = process_sample();
        }
    }

    void render_block_with_meend(const double* meend_cents_curve,
                                 double* output,
                                 std::size_t len) {
        if (meend_cents_curve == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "buffers", "null pointer passed to render_block_with_meend");
        }
        validate_block_len(len);
        std::size_t bytes = 0u;
        if (!detail::checked_mul(len, sizeof(double), bytes)) {
            detail::fail(Error::CheckedOverflow, "len", "buffer byte size overflow");
        }
        detail::check_no_overlap(meend_cents_curve, output, bytes);
        for (std::size_t i = 0u; i < len; ++i) {
            validate_meend_cents(meend_cents_curve[i]);
        }
        for (std::size_t i = 0u; i < len; ++i) {
            baj_.set_pitch_bend_immediate_bounded(meend_cents_curve[i], 0.0, 700.0);
            output[i] = process_sample();
        }
    }

    void render_block_with_meend(const std::vector<double>& meend_cents_curve,
                                 std::vector<double>& output) {
        validate_block_len(output.size());
        if (meend_cents_curve.size() != output.size()) {
            detail::fail(Error::LengthMismatch, "meend_cents_curve",
                         "meend_cents_curve length does not match output");
        }
        if (output.empty()) return;
        render_block_with_meend(meend_cents_curve.data(), output.data(), output.size());
    }

private:
    static PluckedString make_baj(double sr, const SitarConfig& config) {
        validate_frequency("sa_hz", config.sa_hz, sr);
        validate_taraf_count(config.taraf.frequencies_hz.size());
        std::size_t total = 0u;
        if (!detail::checked_add(1u, config.chikari_freqs_hz.size(), total) ||
            !detail::checked_add(total, config.taraf.frequencies_hz.size(), total)) {
            detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
        }
        validate_string_count("sitar_total_strings", total);
        JawariConfig jawari = config.jawari.validate();
        return PluckedString(
            sr,
            StringParams{config.baj_freq_hz, 0.9968, 0.20, 0.14, 0.010, jawari},
            config.seed);
    }

    double sample_rate_hz_;
    PluckedString baj_;
    std::vector<PluckedString> chikari_;
    TarafBank taraf_;
    ModalBodyResonator body_;
};

// ================================================================== //
// 7. Sarod Synthesizer                                               //
// ================================================================== //

struct SarodConfig {
    double sa_hz = 196.0;
    double baj_freq_hz = 196.0;
    std::vector<double> chikari_freqs_hz;
    TarafConfig taraf;
    JawariConfig jawari = JawariConfig::sarod();
    double java_crispness = 0.72;
    double body_resonance = 0.42;
    std::uint64_t seed = UINT64_C(0x5A20D001);

    static SarodConfig make(double sa_hz) {
        return SarodConfig{
            sa_hz, sa_hz,
            {sa_hz * 2.0, sa_hz * 3.0},
            TarafConfig::sarod_15(sa_hz),
            JawariConfig::sarod(),
            0.72, 0.42, UINT64_C(0x5A20D001)
        };
    }
};

class SarodSynth {
public:
    SarodSynth(double sample_rate_hz, const SarodConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          baj_(make_baj(sample_rate_hz_, config)),
          taraf_(sample_rate_hz_, config.taraf, config.seed ^ UINT64_C(0xA5A51234)),
          body_(ModalBodyResonator::sarod_chamra(
              sample_rate_hz_,
              validate_unit_interval("body_resonance", config.body_resonance))) {
        java_crispness_ = validate_unit_interval("java_crispness", config.java_crispness);
        JawariConfig jawari = config.jawari.validate();
        chikari_.reserve(config.chikari_freqs_hz.size());
        for (std::size_t i = 0u; i < config.chikari_freqs_hz.size(); ++i) {
            chikari_.emplace_back(
                sample_rate_hz_,
                StringParams{config.chikari_freqs_hz[i], 0.9935, 0.28, 0.16, 0.0, jawari},
                config.seed ^ ((static_cast<std::uint64_t>(i) + UINT64_C(10)) * UINT64_C(0x517cc1b7)));
        }
        double cutoff = std::min(2800.0, sample_rate_hz_ * 0.4);
        warmth_coeff_ = detail::d_exp(-detail::IPD_TWO_PI * cutoff / sample_rate_hz_);
        java_decay_ = detail::d_exp(-1.0 / (0.004 * sample_rate_hz_));
    }

    SarodSynth(const SarodSynth&) = default;
    SarodSynth& operator=(const SarodSynth&) = default;
    SarodSynth(SarodSynth&&) noexcept = default;
    SarodSynth& operator=(SarodSynth&&) noexcept = default;
    ~SarodSynth() noexcept {
        detail::secure_zero_scalar(warmth_lp_);
        detail::secure_zero_scalar(java_env_);
    }

    void pluck_baj(double freq_hz, double velocity, double glide_seconds) {
        double freq = validate_frequency("freq_hz", freq_hz, sample_rate_hz_);
        double vel = validate_unit_interval("velocity", velocity);
        double glide = validate_range("glide_seconds", glide_seconds, 0.0, MAX_CONTROL_SECONDS);
        baj_.set_target_frequency(freq, glide);
        baj_.pluck(vel, std::nullopt, 0.68);
        baj_.inject_transient(0.28 * vel * java_crispness_);
        java_env_ = std::min(java_env_ + 0.35 * vel * java_crispness_, 0.6);
    }

    void glide_to(double freq_hz, double glide_seconds) {
        baj_.set_target_frequency(freq_hz, glide_seconds);
    }

    void set_meend_cents(double cents) {
        baj_.set_pitch_bend_cents_bounded(cents, -700.0, 700.0);
    }

    void strum_chikari(double velocity) {
        double vel = validate_unit_interval("velocity", velocity);
        for (auto& c : chikari_) {
            c.pluck(vel * 0.75, std::nullopt, 0.62);
        }
    }

    double baj_effective_freq_hz() const noexcept { return baj_.effective_freq_hz(); }
    const TarafBank& taraf() const noexcept { return taraf_; }
    TarafBank& taraf_mut() noexcept { return taraf_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }

    void reset() noexcept {
        baj_.reset();
        for (auto& c : chikari_) c.reset();
        taraf_.reset();
        body_.reset();
        warmth_lp_ = 0.0;
        java_env_ = 0.0;
    }

    double process_sample() noexcept {
        double baj_audio = baj_.tick_with_excitation(0.0).second;
        double chikari_sum = 0.0;
        for (auto& c : chikari_) {
            chikari_sum += c.process_sample();
        }
        double taraf_out = taraf_.process_sample(baj_audio);
        double java_click = java_env_ * 0.18;
        java_env_ = detail::flush_unchecked(java_env_ * java_decay_);
        double raw_mix = baj_audio * 0.72 + chikari_sum * 0.20 + taraf_out * 0.35 + java_click;
        double body_out = body_.process_sample(raw_mix);
        warmth_lp_ = detail::flush_unchecked(
            (1.0 - warmth_coeff_) * body_out + warmth_coeff_ * warmth_lp_);
        return detail::d_clamp(warmth_lp_, -1.0, 1.0);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = process_sample();
        }
    }

private:
    static PluckedString make_baj(double sr, const SarodConfig& config) {
        validate_frequency("sa_hz", config.sa_hz, sr);
        validate_taraf_count(config.taraf.frequencies_hz.size());
        std::size_t total = 0u;
        if (!detail::checked_add(1u, config.chikari_freqs_hz.size(), total) ||
            !detail::checked_add(total, config.taraf.frequencies_hz.size(), total)) {
            detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
        }
        validate_string_count("sarod_total_strings", total);
        JawariConfig jawari = config.jawari.validate();
        return PluckedString(
            sr,
            StringParams{config.baj_freq_hz, 0.9958, 0.34, 0.12, 0.015, jawari},
            config.seed);
    }

    double sample_rate_hz_;
    PluckedString baj_;
    std::vector<PluckedString> chikari_;
    TarafBank taraf_;
    ModalBodyResonator body_;
    double warmth_lp_ = 0.0;
    double warmth_coeff_ = 0.0;
    double java_crispness_ = 0.0;
    double java_env_ = 0.0;
    double java_decay_ = 0.0;
};

// ================================================================== //
// 8. Rudra / Saraswati Veena Synthesizer                             //
// ================================================================== //

struct VeenaConfig {
    VeenaVariant variant = VeenaVariant::Rudra;
    double sa_hz = 130.81;
    double melody_freq_hz = 130.81;
    std::vector<double> tala_freqs_hz;
    JawariConfig jawari = JawariConfig::veena();
    double gamaka_rate_hz = 4.5;
    double gamaka_depth_cents = 45.0;
    double body_resonance = 0.55;
    std::uint64_t seed = UINT64_C(0xBEE4A001);

    static VeenaConfig make(VeenaVariant variant, double sa_hz) {
        return VeenaConfig{
            variant, sa_hz, sa_hz,
            {sa_hz * 1.5, sa_hz * 2.0, sa_hz},
            JawariConfig::veena(),
            4.5, 45.0, 0.55, UINT64_C(0xBEE4A001)
        };
    }
};

class VeenaSynth {
public:
    VeenaSynth(double sample_rate_hz, const VeenaConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          variant_(config.variant),
          melody_(make_melody(sample_rate_hz_, config)),
          body_(ModalBodyResonator::veena_tumbi(
              sample_rate_hz_, config.variant,
              validate_unit_interval("body_resonance", config.body_resonance))) {
        gamaka_rate_hz_ = validate_range("gamaka_rate_hz", config.gamaka_rate_hz, 0.0, 25.0);
        gamaka_depth_cents_ = validate_range("gamaka_depth_cents", config.gamaka_depth_cents, 0.0, 700.0);
        JawariConfig jawari = config.jawari.validate();
        tala_.reserve(config.tala_freqs_hz.size());
        for (std::size_t i = 0u; i < config.tala_freqs_hz.size(); ++i) {
            tala_.emplace_back(
                sample_rate_hz_,
                StringParams{config.tala_freqs_hz[i], 0.9960, 0.26, 0.16, 0.0, jawari},
                config.seed ^ ((static_cast<std::uint64_t>(i) + UINT64_C(1)) * UINT64_C(0x9e3779b9)));
        }
    }

    VeenaSynth(const VeenaSynth&) = default;
    VeenaSynth& operator=(const VeenaSynth&) = default;
    VeenaSynth(VeenaSynth&&) noexcept = default;
    VeenaSynth& operator=(VeenaSynth&&) noexcept = default;
    ~VeenaSynth() noexcept {
        detail::secure_zero_scalar(gamaka_phase_);
        detail::secure_zero_scalar(base_bend_cents_);
    }

    VeenaVariant variant() const noexcept { return variant_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double effective_melody_freq_hz() const noexcept { return melody_.effective_freq_hz(); }
    std::size_t body_mode_count() const noexcept { return body_.mode_count(); }

    void set_gamaka(double rate_hz, double depth_cents) {
        double rate = validate_range("gamaka_rate_hz", rate_hz, 0.0, 25.0);
        double depth = validate_range("gamaka_depth_cents", depth_cents, 0.0, 700.0);
        gamaka_rate_hz_ = rate;
        gamaka_depth_cents_ = depth;
    }

    void set_base_deflection_cents(double cents) {
        base_bend_cents_ = validate_range("base_deflection_cents", cents, 0.0, 700.0);
    }

    void pluck_melody(double freq_hz, double velocity) {
        double freq = validate_frequency("freq_hz", freq_hz, sample_rate_hz_);
        double vel = validate_unit_interval("velocity", velocity);
        melody_.set_target_frequency(freq, 0.0);
        melody_.pluck(vel, std::nullopt, 0.70);
    }

    void strum_tala(double velocity) {
        double vel = validate_unit_interval("velocity", velocity);
        for (auto& s : tala_) {
            s.pluck(vel * 0.7, std::nullopt, 0.60);
        }
    }

    void reset() noexcept {
        melody_.reset();
        for (auto& s : tala_) s.reset();
        body_.reset();
        gamaka_phase_ = 0.0;
    }

    double process_sample() noexcept {
        double lfo = 0.5 * (1.0 - detail::d_cos(detail::IPD_TWO_PI * gamaka_phase_));
        double total_cents = detail::d_clamp(base_bend_cents_ + gamaka_depth_cents_ * lfo, 0.0, 700.0);
        melody_.set_pitch_bend_immediate_bounded(total_cents, 0.0, 700.0);
        gamaka_phase_ += gamaka_rate_hz_ / sample_rate_hz_;
        if (gamaka_phase_ >= 1.0) {
            gamaka_phase_ -= detail::d_floor(gamaka_phase_);
        }
        double melody_out = melody_.process_sample();
        double tala_sum = 0.0;
        for (auto& s : tala_) {
            tala_sum += s.process_sample();
        }
        double mix = melody_out * 0.78 + tala_sum * 0.18;
        return detail::d_clamp(body_.process_sample(mix), -1.0, 1.0);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = process_sample();
        }
    }

private:
    static PluckedString make_melody(double sr, const VeenaConfig& config) {
        if (config.variant != VeenaVariant::Rudra && config.variant != VeenaVariant::Saraswati) {
            detail::fail(Error::OutOfRange, "variant", "invalid VeenaVariant");
        }
        validate_frequency("sa_hz", config.sa_hz, sr);
        std::size_t total = 0u;
        if (!detail::checked_add(1u, config.tala_freqs_hz.size(), total)) {
            detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
        }
        validate_string_count("veena_total_strings", total);
        JawariConfig jawari = config.jawari.validate();
        return PluckedString(
            sr,
            StringParams{config.melody_freq_hz, 0.9972, 0.24, 0.18, 0.0, jawari},
            config.seed);
    }

    double sample_rate_hz_;
    VeenaVariant variant_;
    PluckedString melody_;
    std::vector<PluckedString> tala_;
    ModalBodyResonator body_;
    double gamaka_rate_hz_ = 0.0;
    double gamaka_depth_cents_ = 0.0;
    double gamaka_phase_ = 0.0;
    double base_bend_cents_ = 0.0;
};

// ================================================================== //
// 9. Santoor Hammered Box-Zither Synthesizer                         //
// ================================================================== //

struct SantoorCourse {
    double freq_hz = 261.63;
    std::size_t strings_in_course = 3u;
    double detune_cents = 3.0;
};

struct SantoorConfig {
    std::vector<SantoorCourse> courses;
    double dual_strike_delay_seconds = 0.0028;
    double dual_strike_ratio = 0.48;
    double body_resonance = 0.36;
    std::uint64_t seed = UINT64_C(0x5A470001);

    static SantoorConfig standard_10_courses(double sa_hz) {
        static constexpr double RATIOS[10] = {
            1.0, 9.0 / 8.0, 5.0 / 4.0, 4.0 / 3.0, 3.0 / 2.0,
            5.0 / 3.0, 15.0 / 8.0, 2.0, 9.0 / 4.0, 5.0 / 2.0
        };
        std::vector<SantoorCourse> courses;
        courses.reserve(10u);
        for (double r : RATIOS) {
            courses.push_back(SantoorCourse{sa_hz * r, 3u, 3.0});
        }
        return SantoorConfig{std::move(courses), 0.0028, 0.48, 0.36, UINT64_C(0x5A470001)};
    }
};

namespace detail {

struct CourseSlot {
    std::size_t start_idx = 0u;
    std::size_t count = 0u;
    std::optional<std::size_t> pending_bounce_samples = std::nullopt;
    double pending_bounce_velocity = 0.0;
};

} // namespace detail

class SantoorSynth {
public:
    SantoorSynth(double sample_rate_hz, const SantoorConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          body_(make_validated_body(sample_rate_hz_, config)) {
        if (config.courses.empty()) {
            detail::fail(Error::EmptyInput, "courses", "courses must not be empty");
        }
        if (config.courses.size() > MAX_STRINGS) {
            detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
        }
        double dual_delay = validate_range("dual_strike_delay_seconds",
                                           config.dual_strike_delay_seconds, 0.0005, 0.02);
        dual_strike_ratio_ = validate_range("dual_strike_ratio", config.dual_strike_ratio, 0.0, 0.8);

        std::size_t total_strings = 0u;
        std::vector<SantoorCourse> validated_courses;
        validated_courses.reserve(config.courses.size());
        for (const auto& c : config.courses) {
            if (c.strings_in_course == 0u || c.strings_in_course > 4u) {
                detail::fail(Error::OutOfRange, "strings_in_course",
                             "strings_in_course must be in [1, 4]");
            }
            double freq_hz = validate_frequency("course_freq_hz", c.freq_hz, sample_rate_hz_);
            double detune_cents = validate_range("detune_cents", c.detune_cents, 0.0, 25.0);
            if (!detail::checked_add(total_strings, c.strings_in_course, total_strings)) {
                detail::fail(Error::LimitExceeded, "MAX_STRINGS", "MAX_STRINGS exceeded");
            }
            validated_courses.push_back(SantoorCourse{freq_hz, c.strings_in_course, detune_cents});
        }
        validate_string_count("santoor_total_strings", total_strings);

        double max_freq = std::min(sample_rate_hz_ * 0.45, MAX_STRING_FREQ_HZ);
        strings_.reserve(total_strings);
        courses_.reserve(validated_courses.size());
        std::uint64_t seed_counter = 1u;

        for (const auto& c : validated_courses) {
            std::size_t start_idx = strings_.size();
            std::size_t n = c.strings_in_course;
            for (std::size_t i = 0u; i < n; ++i) {
                double offset_cents = 0.0;
                if (n > 1u) {
                    double norm = static_cast<double>(i) / static_cast<double>(n - 1u) * 2.0 - 1.0;
                    offset_cents = norm * c.detune_cents;
                }
                double f = detail::d_clamp(
                    c.freq_hz * detail::d_exp2(offset_cents / 1200.0),
                    MIN_STRING_FREQ_HZ, max_freq);
                strings_.emplace_back(
                    sample_rate_hz_,
                    StringParams{f, 0.9922, 0.08, 0.22, 0.0, std::nullopt},
                    config.seed ^ (seed_counter * UINT64_C(0x9e3779b9)));
                ++seed_counter;
            }
            courses_.push_back(detail::CourseSlot{start_idx, n, std::nullopt, 0.0});
        }

        dual_strike_samples_ = static_cast<std::size_t>(
            std::max(detail::d_round(dual_delay * sample_rate_hz_), 1.0));
        norm_scale_ = 1.0 / std::max(detail::d_sqrt(static_cast<double>(total_strings)), 1.0);
    }

    SantoorSynth(const SantoorSynth&) = default;
    SantoorSynth& operator=(const SantoorSynth&) = default;
    SantoorSynth(SantoorSynth&&) noexcept = default;
    SantoorSynth& operator=(SantoorSynth&&) noexcept = default;
    ~SantoorSynth() noexcept {
        if (!courses_.empty()) {
            std::size_t bytes = 0u;
            if (detail::checked_mul(courses_.size(), sizeof(detail::CourseSlot), bytes)) {
                detail::secure_zero_bytes(courses_.data(), bytes);
            }
        }
    }

    std::size_t course_count() const noexcept { return courses_.size(); }
    std::size_t total_strings() const noexcept { return strings_.size(); }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }

    void strike_course(std::size_t course_index, double velocity) {
        double vel = validate_unit_interval("velocity", velocity);
        if (course_index >= courses_.size()) {
            detail::fail(Error::OutOfRange, "course_index", "course index out of bounds");
        }
        auto& slot = courses_[course_index];
        for (std::size_t i = 0u; i < slot.count; ++i) {
            auto& s = strings_[slot.start_idx + i];
            s.pluck(vel, 0.24, 0.92);
            s.inject_transient(0.22 * vel);
        }
        if (dual_strike_ratio_ > 0.0 && vel > 0.0) {
            slot.pending_bounce_samples = dual_strike_samples_;
            slot.pending_bounce_velocity = vel * dual_strike_ratio_;
        }
    }

    void reset() noexcept {
        for (auto& s : strings_) s.reset();
        for (auto& c : courses_) {
            c.pending_bounce_samples = std::nullopt;
            c.pending_bounce_velocity = 0.0;
        }
        body_.reset();
    }

    double process_sample() noexcept {
        for (auto& c : courses_) {
            if (c.pending_bounce_samples.has_value()) {
                std::size_t rem = *c.pending_bounce_samples;
                if (rem == 0u) {
                    double bvel = c.pending_bounce_velocity;
                    for (std::size_t i = 0u; i < c.count; ++i) {
                        strings_[c.start_idx + i].pluck(bvel, 0.18, 0.95);
                    }
                    c.pending_bounce_samples = std::nullopt;
                } else {
                    c.pending_bounce_samples = rem - 1u;
                }
            }
        }
        double sum = 0.0;
        for (auto& s : strings_) {
            sum += s.process_sample();
        }
        double mixed = sum * norm_scale_ * 1.6;
        return detail::d_clamp(body_.process_sample(mixed), -1.0, 1.0);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = process_sample();
        }
    }

private:
    static ModalBodyResonator make_validated_body(double sr, const SantoorConfig& config) {
        double body_res = validate_unit_interval("body_resonance", config.body_resonance);
        return ModalBodyResonator::santoor_box(sr, body_res);
    }

    double sample_rate_hz_;
    std::vector<PluckedString> strings_;
    std::vector<detail::CourseSlot> courses_;
    ModalBodyResonator body_;
    std::size_t dual_strike_samples_ = 1u;
    double dual_strike_ratio_ = 0.0;
    double norm_scale_ = 0.0;
};

// Compile-time Rule-of-5 nothrow move verification
static_assert(std::is_nothrow_move_constructible_v<JawariBridge>,
              "JawariBridge must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<JawariBridge>,
              "JawariBridge must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<PluckedString>,
              "PluckedString must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<PluckedString>,
              "PluckedString must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<TarafBank>,
              "TarafBank must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<TarafBank>,
              "TarafBank must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<ModalBodyResonator>,
              "ModalBodyResonator must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<ModalBodyResonator>,
              "ModalBodyResonator must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<TanpuraSynth>,
              "TanpuraSynth must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<TanpuraSynth>,
              "TanpuraSynth must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<SitarSynth>,
              "SitarSynth must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<SitarSynth>,
              "SitarSynth must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<SarodSynth>,
              "SarodSynth must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<SarodSynth>,
              "SarodSynth must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<VeenaSynth>,
              "VeenaSynth must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<VeenaSynth>,
              "VeenaSynth must be nothrow move assignable");
static_assert(std::is_nothrow_move_constructible_v<SantoorSynth>,
              "SantoorSynth must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<SantoorSynth>,
              "SantoorSynth must be nothrow move assignable");

} // namespace indian_plucked_drone
} // namespace ca

#endif // CA_INDIAN_PLUCKED_DRONE_HPP

// synth_physical_granular.hpp — SYN03 Physical Modeling & Granular Synthesis (header-only, pure ISO C++17).
// ----------------------------------------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::synth_physical_granular`, matching the Rust
// `synth-physical-granular` (`SYN03`) specification:
// - Extended Karplus-Strong Plucked String (`KarplusStrongString`, `KarplusStrongConfig`)
// - Bidirectional Digital Waveguide (`BidirectionalWaveguide`, `BidirectionalWaveguideConfig`)
// - Modal Body Resonator Bank (`ModalResonator`, `ModalMode`)
// - Granular Cloud Synthesizer (`GranularSynth`, `GranularConfig`, `GrainWindow`, `GrainInterpolation`)
//
// Hardened for Zero-CVE:
// - Direct <cfloat>, <cstddef>, <cstdint> includes; zero <cmath>, zero regex, zero recursion.
// - Pre-flight pointer, enum domain, capacity, and `uintptr_t` overlap checks BEFORE scanning samples.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization; subnormals < 1e-30
//   rejected in positive validators.
// - Checked std::size_t arithmetic (CWE-190 / CWE-400), <= FLT_MAX narrowing helper (CWE-681).
// - Rule-of-5 (`= default` copy/move, nothrow move verified via `static_assert`) paired with
//   volatile zero-on-free (`volatile unsigned char*`) `noexcept` destructors.
// - Strict transactional error atomicity on every `process_block*` and `render_block` call.
#ifndef CA_SYNTH_PHYSICAL_GRANULAR_HPP
#define CA_SYNTH_PHYSICAL_GRANULAR_HPP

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
namespace synth_physical_granular {

// ================================================================== //
// SYN03 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr double MIN_SAMPLE_RATE_HZ        = 1.0;
inline constexpr double MAX_SAMPLE_RATE_HZ        = 384000.0;
inline constexpr std::size_t MAX_BLOCK_FRAMES     = 65536u;
inline constexpr std::size_t MAX_STRING_DELAY_SAMPLES = 384000u;
inline constexpr double MAX_BRIDGE_GAIN           = 0.999999;
inline constexpr double NYQUIST_GUARD_RATIO       = 0.495;
inline constexpr double MAX_GLIDE_MS              = 10000.0;
inline constexpr std::size_t MAX_MODES            = 64u;
inline constexpr double MIN_DECAY_SECONDS         = 1.0e-4;
inline constexpr double MAX_DECAY_SECONDS         = 60.0;
inline constexpr double MAX_MODE_AMPLITUDE        = 16.0;
inline constexpr std::size_t MAX_GRAINS           = 128u;
inline constexpr std::size_t MAX_SOURCE_SAMPLES   = 16777216u;
inline constexpr double MIN_GRAIN_DURATION_MS     = 0.1;
inline constexpr double MAX_GRAIN_DURATION_MS     = 10000.0;
inline constexpr double MAX_GRAIN_DENSITY_HZ      = 2000.0;
inline constexpr double MIN_PITCH_RATIO           = 0.0625;
inline constexpr double MAX_PITCH_RATIO           = 16.0;
inline constexpr double MAX_PITCH_SPRAY_SEMITONES = 24.0;
inline constexpr double MAX_GRAIN_GAIN            = 4.0;
inline constexpr double MAX_PLUCK_AMPLITUDE       = 16.0;
inline constexpr double SUBNORMAL_THRESHOLD       = 1.0e-30;
inline constexpr double MAX_SEMITONE_BEND         = 48.0;
inline constexpr double MIN_GAUSSIAN_SIGMA        = 0.05;
inline constexpr double MAX_GAUSSIAN_SIGMA        = 1.0;

// ================================================================== //
// Error Taxonomy                                                     //
// ================================================================== //

enum class Error {
    NonFiniteInput,
    OutOfRange,
    ZeroDivision,
    ZeroDimension,
    LimitExceeded,
    CheckedOverflow,
    ShapeMismatch,
    NonFiniteOutput,
    NullPointer
};

class SynthError : public std::exception {
public:
    explicit SynthError(Error code, const char* field = "",
                        const char* msg = "synth_physical_granular error") noexcept
        : code_(code),
          field_(field != nullptr ? field : ""),
          msg_(msg != nullptr ? msg : "synth_physical_granular error") {}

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

inline constexpr double SPG_PI       = 3.14159265358979323846264338327950288;
inline constexpr double SPG_TWO_PI   = 6.28318530717958647692528676655900577;
inline constexpr double SPG_PIO2     = 1.57079632679489661923132169163975144;
inline constexpr double SPG_PIO6     = 0.52359877559829887307710723054658381;
inline constexpr double SPG_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double SPG_LN2      = 0.69314718055994530941723212145817657;
inline constexpr double SPG_SQRT3    = 1.73205080756887729352744634150587237;
inline constexpr double SPG_TAN_PI12 = 0.26794919243112270647255365849412763;
inline constexpr double SPG_LN_1000  = 6.90775527898213705205397436405309262;
inline constexpr double SPG_MAX_POLE_RADIUS = 1.0 - 1.0e-9;

[[noreturn]] inline void fail(Error e, const char* field, const char* msg) {
    throw SynthError(e, field, msg);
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
inline void secure_zero_scalar(T& value) noexcept {
    static_assert(std::is_trivially_copyable_v<T>,
                  "secure_zero_scalar requires a trivially copyable type");
    secure_zero_bytes(&value, sizeof(T));
}

template <typename T>
inline void secure_zero_vec(std::vector<T>& v) noexcept {
    static_assert(std::is_trivially_copyable_v<T>,
                  "secure_zero_vec requires a trivially copyable element type");
    if (!v.empty()) {
        std::size_t bytes = 0u;
        if (checked_mul(v.size(), sizeof(T), bytes)) {
            secure_zero_bytes(v.data(), bytes);
        }
    }
}

template <typename T>
struct ScopedZeroVec {
    std::vector<T> vec;
    explicit ScopedZeroVec(std::size_t n = 0u) : vec(n) {}
    ScopedZeroVec(const ScopedZeroVec&) = delete;
    ScopedZeroVec& operator=(const ScopedZeroVec&) = delete;
    ~ScopedZeroVec() noexcept { secure_zero_vec(vec); }
};

inline bool buffers_overlap(const void* a, std::size_t a_bytes,
                            const void* b, std::size_t b_bytes) noexcept {
    if (a == nullptr || b == nullptr || a_bytes == 0u || b_bytes == 0u) {
        return false;
    }
    if (a == b) return true;
#ifdef UINTPTR_MAX
    std::uintptr_t pa = reinterpret_cast<std::uintptr_t>(a);
    std::uintptr_t pb = reinterpret_cast<std::uintptr_t>(b);
    if (pa == pb) return true;
    if (pa < pb) return (pb - pa) < static_cast<std::uintptr_t>(a_bytes);
    return (pa - pb) < static_cast<std::uintptr_t>(b_bytes);
#else
    return false;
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

inline double d_fract(double x) noexcept {
    return x - d_floor(x);
}

inline bool size_from_nonneg_double(double val, std::size_t& out) noexcept {
    constexpr double max_safe = (sizeof(std::size_t) >= 8u) ? 9007199254740991.0 : 4294967295.0;
    if (!d_isfinite(val) || val < 0.0 || val > max_safe) {
        return false;
    }
    out = static_cast<std::size_t>(val);
    return true;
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
        std::int64_t turns = static_cast<std::int64_t>(x / SPG_TWO_PI);
        x -= static_cast<double>(turns) * SPG_TWO_PI;
    }
    double q_raw = x * SPG_INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    if (r > SPG_PIO2) {
        r -= SPG_PIO2;
        q += 1;
    } else if (r < -SPG_PIO2) {
        r += SPG_PIO2;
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

inline double d_atan_pos_unit(double x) noexcept {
    if (x <= 0.0) return 0.0;
    double u = x;
    bool shifted = false;
    if (x > SPG_TAN_PI12) {
        u = (x * SPG_SQRT3 - 1.0) / (x + SPG_SQRT3);
        shifted = true;
    }
    double u2 = u * u;
    double sum = 0.0;
    double term = u;
    for (int i = 0; i < 14; ++i) {
        double denom = static_cast<double>(2 * i + 1);
        sum += ((i & 1) != 0) ? (-term / denom) : (term / denom);
        term *= u2;
    }
    return shifted ? (SPG_PIO6 + sum) : sum;
}

inline double d_atan(double x) noexcept {
    if (!d_isfinite(x)) return x > 0.0 ? SPG_PIO2 : -SPG_PIO2;
    if (x == 0.0) return 0.0;
    double ax = d_abs(x);
    double res = (ax > 1.0) ? (SPG_PIO2 - d_atan_pos_unit(1.0 / ax)) : d_atan_pos_unit(ax);
    return x < 0.0 ? -res : res;
}

inline double d_atan2(double y, double x) noexcept {
    if (!d_isfinite(y) || !d_isfinite(x)) return 0.0;
    if (x > 0.0) return d_atan(y / x);
    if (x < 0.0) {
        return (y >= 0.0) ? (d_atan(y / x) + SPG_PI) : (d_atan(y / x) - SPG_PI);
    }
    if (y > 0.0) return SPG_PIO2;
    if (y < 0.0) return -SPG_PIO2;
    return 0.0;
}

inline double d_pow2i(int k) noexcept {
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

inline double d_ln(double x) noexcept {
    constexpr double SQRT_HALF = 0.70710678118654752440;
    constexpr double SQRT_TWO  = 1.41421356237309504880;
    if (!d_isfinite(x) || x <= 0.0) return 0.0;
    double m = x;
    int k = 0;
    while (m < SQRT_HALF) { m *= 2.0; --k; }
    while (m >= SQRT_TWO) { m *= 0.5; ++k; }
    double u = (m - 1.0) / (m + 1.0);
    double u2 = u * u;
    double term = u;
    double sum = 0.0;
    for (int i = 0; i < 16; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    return 2.0 * sum + static_cast<double>(k) * SPG_LN2;
}

inline double d_pow_pos(double base, double exponent) noexcept {
    if (exponent == 0.0 || base == 1.0) return 1.0;
    if (base <= 0.0) return 0.0;
    return d_exp(exponent * d_ln(base));
}

inline double flush_coeff(double c) noexcept {
    if (!d_isfinite(c) || d_abs(c) < SUBNORMAL_THRESHOLD || c == 0.0) return 0.0;
    return c;
}

inline double lowpass_pole_from_hz(double cutoff_hz, double sample_rate_hz) noexcept {
    double a = d_clamp(d_exp(-SPG_TWO_PI * cutoff_hz / sample_rate_hz), 0.0, MAX_BRIDGE_GAIN);
    return flush_coeff(a);
}

} // namespace detail

// ================================================================== //
// Public Validation & FTZ Functions                                  //
// ================================================================== //

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite sample output");
    }
    return detail::flush_coeff(x);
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
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return value;
}

inline double validate_sample_rate(double sample_rate_hz) {
    validate_finite("sample_rate_hz", sample_rate_hz);
    if (sample_rate_hz == 0.0) {
        detail::fail(Error::ZeroDivision, "sample_rate_hz", "sample_rate_hz must be non-zero");
    }
    if (detail::d_abs(sample_rate_hz) < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::OutOfRange, "sample_rate_hz", "subnormal sample_rate_hz rejected");
    }
    if (sample_rate_hz < MIN_SAMPLE_RATE_HZ || sample_rate_hz > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::OutOfRange, "sample_rate_hz", "sample_rate_hz out of range");
    }
    return sample_rate_hz;
}

inline double validate_positive_bounded(const char* field, double value,
                                        double min_val, double max_val) {
    validate_finite(field, value);
    if (value == 0.0) {
        detail::fail(Error::ZeroDivision, field, "divisor parameter must be non-zero");
    }
    if (detail::d_abs(value) < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::OutOfRange, field, "subnormal positive parameter rejected");
    }
    if (value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return value;
}

inline double validate_nyquist_freq(const char* field, double freq_hz,
                                    double sample_rate_hz, double min_hz) {
    validate_sample_rate(sample_rate_hz);
    validate_finite(field, freq_hz);
    if (freq_hz == 0.0) {
        detail::fail(Error::ZeroDivision, field, "frequency must be non-zero");
    }
    if (detail::d_abs(freq_hz) < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::OutOfRange, field, "subnormal frequency rejected");
    }
    double max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz;
    if (freq_hz < min_hz || freq_hz >= max_hz) {
        detail::fail(Error::OutOfRange, field, "frequency violates Nyquist bounds");
    }
    return freq_hz;
}

inline double validate_bridge_gain(const char* field, double gain) {
    validate_range(field, gain, -MAX_BRIDGE_GAIN, MAX_BRIDGE_GAIN);
    return detail::flush_coeff(gain);
}

inline std::size_t ms_to_samples_checked(const char* field, double ms,
                                         double sample_rate_hz, std::size_t max_samples) {
    validate_finite(field, ms);
    validate_sample_rate(sample_rate_hz);
    if (ms < 0.0) {
        detail::fail(Error::OutOfRange, field, "duration must be >= 0.0");
    }
    double raw = detail::d_round((ms * 0.001) * sample_rate_hz);
    std::size_t count = 0u;
    if (!detail::size_from_nonneg_double(raw, count)) {
        detail::fail(Error::CheckedOverflow, field, "checked sample count overflow");
    }
    if (count > max_samples) {
        detail::fail(Error::LimitExceeded, field, "max_samples exceeded");
    }
    return count;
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
// Internal DSP Primitives                                            //
// ================================================================== //

namespace detail {

inline void validate_slice_finite(const char* field, const double* slice, std::size_t len) {
    if (len == 0u) return;
    if (slice == nullptr) {
        fail(Error::NullPointer, field, "null sample slice");
    }
    for (std::size_t i = 0u; i < len; ++i) {
        if (!d_isfinite(slice[i])) {
            fail(Error::NonFiniteInput, field, "non-finite input sample");
        }
    }
}

inline std::size_t validate_block_frames(std::size_t frames) {
    if (frames > MAX_BLOCK_FRAMES) {
        fail(Error::LimitExceeded, "MAX_BLOCK_FRAMES", "MAX_BLOCK_FRAMES exceeded");
    }
    return frames;
}

inline double convex_mix(double a, double b, double t) {
    if (!d_isfinite(a) || !d_isfinite(b) || !d_isfinite(t)) {
        fail(Error::NonFiniteOutput, "convex_mix", "non-finite interpolation input");
    }
    if (t <= 0.0) return flush_denormal(a);
    if (t >= 1.0) return flush_denormal(b);
    double max_abs = std::max(d_abs(a), d_abs(b));
    double mixed = 0.0;
    if (max_abs > 1.0e300) {
        double half = (1.0 - t) * (a * 0.5) + t * (b * 0.5);
        double limit = DBL_MAX * 0.5;
        if (half >= limit) mixed = DBL_MAX;
        else if (half <= -limit) mixed = -DBL_MAX;
        else mixed = half * 2.0;
    } else {
        mixed = (1.0 - t) * a + t * b;
    }
    return flush_denormal(mixed);
}

inline double eval_4tap_scaled(double ym1, double y0, double y1, double y2,
                              double w_m1, double w_0, double w_1, double w_2) {
    double max_abs = std::max(std::max(d_abs(ym1), d_abs(y0)),
                              std::max(d_abs(y1), d_abs(y2)));
    double val = 0.0;
    if (max_abs > 1.0e290) {
        double scaled = w_m1 * (ym1 * 0.25) + w_0 * (y0 * 0.25) +
                        w_1 * (y1 * 0.25) + w_2 * (y2 * 0.25);
        double limit = DBL_MAX * 0.25;
        if (scaled >= limit) val = DBL_MAX;
        else if (scaled <= -limit) val = -DBL_MAX;
        else val = scaled * 4.0;
    } else {
        val = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2;
    }
    return flush_denormal(val);
}

inline double hermite_interp(double ym1, double y0, double y1, double y2, double t) {
    if (!d_isfinite(ym1) || !d_isfinite(y0) || !d_isfinite(y1) ||
        !d_isfinite(y2) || !d_isfinite(t)) {
        fail(Error::NonFiniteOutput, "hermite_interp", "non-finite interpolation input");
    }
    double one_m_t = 1.0 - t;
    double t2 = t * t;
    double t3 = t2 * t;
    double w_m1 = -0.5 * t * one_m_t * one_m_t;
    double w_0 = 1.0 - 2.5 * t2 + 1.5 * t3;
    double w_1 = 0.5 * t + 2.0 * t2 - 1.5 * t3;
    double w_2 = -0.5 * t2 * one_m_t;
    return eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2);
}

inline double lagrange_cubic_interp(double ym1, double y0, double y1, double y2, double mu) {
    if (!d_isfinite(ym1) || !d_isfinite(y0) || !d_isfinite(y1) ||
        !d_isfinite(y2) || !d_isfinite(mu)) {
        fail(Error::NonFiniteOutput, "lagrange_cubic_interp", "non-finite interpolation input");
    }
    double m_m1 = mu - 1.0;
    double m_m2 = mu - 2.0;
    double m_p1 = mu + 1.0;
    double w_m1 = (-mu * m_m1 * m_m2) / 6.0;
    double w_0 = (m_p1 * m_m1 * m_m2) * 0.5;
    double w_1 = (-m_p1 * mu * m_m2) * 0.5;
    double w_2 = (m_p1 * mu * m_m1) / 6.0;
    return eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2);
}

struct ScaledSqAccum {
    double scale = 0.0;
    double scaled_sum = 0.0;

    void add_weighted_sq(double weight, double val) noexcept {
        if (weight <= 0.0 || !d_isfinite(val)) return;
        double abs_v = d_abs(val);
        if (abs_v == 0.0) return;
        if (scale == 0.0) {
            scale = abs_v;
            scaled_sum = weight;
        } else if (abs_v <= scale) {
            double ratio = abs_v / scale;
            scaled_sum += weight * ratio * ratio;
        } else {
            double ratio = scale / abs_v;
            scaled_sum = scaled_sum * ratio * ratio + weight;
            scale = abs_v;
        }
    }

    double finish() const noexcept {
        if (scale == 0.0 || scaled_sum <= 0.0) return 0.0;
        double half_prod = scale * scaled_sum;
        double total = DBL_MAX;
        if (d_isfinite(half_prod)) {
            double prod = scale * half_prod;
            total = d_isfinite(prod) ? prod : DBL_MAX;
        }
        return (total < SUBNORMAL_THRESHOLD) ? 0.0 : total;
    }
};

struct SplitMix64 {
    std::uint64_t state = 0u;

    SplitMix64() = default;
    explicit SplitMix64(std::uint64_t seed) noexcept : state(seed) {}

    bool operator==(const SplitMix64& o) const noexcept { return state == o.state; }

    std::uint64_t next_u64() noexcept {
        state += 0x9e3779b97f4a7c15ULL;
        std::uint64_t z = state;
        z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
        z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
        return z ^ (z >> 31);
    }

    double next_unit() noexcept {
        return static_cast<double>(next_u64() >> 11) / 9007199254740992.0;
    }

    double next_bipolar() noexcept {
        return next_unit() * 2.0 - 1.0;
    }
};

class RingDelayLine {
public:
    RingDelayLine() = default;
    explicit RingDelayLine(std::size_t max_delay_samples)
        : write_idx_(0u), max_delay_samples_(max_delay_samples) {
        if (max_delay_samples > MAX_STRING_DELAY_SAMPLES) {
            fail(Error::LimitExceeded, "MAX_STRING_DELAY_SAMPLES", "delay line limit exceeded");
        }
        std::size_t alloc_len = 0u;
        if (!checked_add(max_delay_samples, 8u, alloc_len)) {
            fail(Error::CheckedOverflow, "delay_line_len", "delay line length overflow");
        }
        buf_.assign(alloc_len, 0.0);
    }

    RingDelayLine(const RingDelayLine&) = default;
    RingDelayLine& operator=(const RingDelayLine&) = default;
    RingDelayLine(RingDelayLine&&) noexcept = default;
    RingDelayLine& operator=(RingDelayLine&&) noexcept = default;
    ~RingDelayLine() noexcept {
        secure_zero_vec(buf_);
        secure_zero_scalar(write_idx_);
        secure_zero_scalar(max_delay_samples_);
    }

    bool operator==(const RingDelayLine& o) const noexcept {
        return write_idx_ == o.write_idx_ &&
               max_delay_samples_ == o.max_delay_samples_ &&
               buf_ == o.buf_;
    }

    std::size_t max_delay_samples() const noexcept { return max_delay_samples_; }

    void reset() noexcept {
        std::fill(buf_.begin(), buf_.end(), 0.0);
        write_idx_ = 0u;
    }

    void push(double sample) noexcept {
        buf_[write_idx_] = flush_coeff(sample);
        write_idx_ = (write_idx_ + 1u) % buf_.size();
    }

    double read_int(std::size_t delay_samples) const noexcept {
        if (delay_samples == 0u) return 0.0;
        std::size_t len = buf_.size();
        std::size_t d = std::min(delay_samples, max_delay_samples_ + 4u);
        std::size_t idx = (write_idx_ + len - (d % len)) % len;
        return buf_[idx];
    }

    void accumulate_energy(std::size_t active_window, ScaledSqAccum& acc) const noexcept {
        std::size_t count = std::min(active_window, max_delay_samples_);
        for (std::size_t d = 1u; d <= count; ++d) {
            acc.add_weighted_sq(1.0, read_int(d));
        }
    }

    void commit(const std::vector<double>& staged, std::size_t count) noexcept {
        for (std::size_t i = 0u; i < count; ++i) {
            push(staged[i]);
        }
    }

private:
    std::vector<double> buf_;
    std::size_t write_idx_ = 0u;
    std::size_t max_delay_samples_ = 0u;
};

struct StagedDelayView {
    const RingDelayLine* base = nullptr;
    ScopedZeroVec<double> staged_buf;
    std::size_t len = 0u;

    StagedDelayView(const RingDelayLine* b, std::size_t cap)
        : base(b), staged_buf(cap), len(0u) {}

    double read_int(std::size_t delay_samples) const noexcept {
        if (delay_samples == 0u) return 0.0;
        if (delay_samples <= len) {
            return staged_buf.vec[len - delay_samples];
        }
        return base->read_int(delay_samples - len);
    }

    double read_lagrange_cubic(double delay_samples) const {
        double max_d = static_cast<double>(base->max_delay_samples());
        double d = d_clamp(delay_samples, 1.0, max_d);
        if (d < 2.0) {
            double y0 = read_int(1u);
            double y1 = read_int(2u);
            return convex_mix(y0, y1, d - 1.0);
        }
        std::size_t int_d = static_cast<std::size_t>(d_floor(d));
        double mu = d - static_cast<double>(int_d);
        if (mu == 0.0) {
            return flush_denormal(read_int(int_d));
        }
        double ym1 = read_int(int_d - 1u);
        double y0 = read_int(int_d);
        double y1 = read_int(int_d + 1u);
        double y2 = read_int(int_d + 2u);
        return lagrange_cubic_interp(ym1, y0, y1, y2, mu);
    }

    void push(double sample) {
        double clean = flush_denormal(sample);
        if (len >= staged_buf.vec.size()) {
            fail(Error::CheckedOverflow, "staged_delay", "staged delay capacity overflow");
        }
        staged_buf.vec[len++] = clean;
    }
};

inline std::pair<double, std::size_t> resolve_min_freq(
    double sample_rate_hz, double initial_freq_hz,
    std::optional<double> min_frequency_hz) {
    double hard_floor = std::max(sample_rate_hz / static_cast<double>(MAX_STRING_DELAY_SAMPLES), 1.0e-5);
    double max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz;
    validate_nyquist_freq("frequency_hz", initial_freq_hz, sample_rate_hz, hard_floor);

    double min_freq = 0.0;
    if (min_frequency_hz.has_value()) {
        double f = *min_frequency_hz;
        validate_nyquist_freq("min_frequency_hz", f, sample_rate_hz, hard_floor);
        if (f > initial_freq_hz) {
            fail(Error::OutOfRange, "min_frequency_hz", "min_frequency_hz must be <= frequency_hz");
        }
        min_freq = f;
    } else {
        double candidate = std::min(10.0, std::min(initial_freq_hz * 0.5, 0.25 * sample_rate_hz));
        candidate = std::max(candidate, hard_floor);
        min_freq = std::min(candidate, max_hz * 0.99);
    }

    double raw_max = d_ceil(sample_rate_hz / min_freq);
    std::size_t max_delay_samples = 0u;
    if (!size_from_nonneg_double(raw_max, max_delay_samples)) {
        fail(Error::CheckedOverflow, "max_delay_samples", "max_delay_samples overflow");
    }
    max_delay_samples = std::max<std::size_t>(max_delay_samples, 4u);
    if (max_delay_samples > MAX_STRING_DELAY_SAMPLES) {
        fail(Error::LimitExceeded, "MAX_STRING_DELAY_SAMPLES", "MAX_STRING_DELAY_SAMPLES exceeded");
    }
    return {min_freq, max_delay_samples};
}

inline double resolve_lowpass_pole(double sample_rate_hz, double brightness,
                                   std::optional<double> bridge_cutoff_hz) {
    validate_range("brightness", brightness, 0.0, 1.0);
    if (bridge_cutoff_hz.has_value()) {
        double hz = *bridge_cutoff_hz;
        double min_hz = std::max(1.0e-6 * sample_rate_hz, 1.0e-4);
        validate_nyquist_freq("bridge_cutoff_hz", hz, sample_rate_hz, min_hz);
        return lowpass_pole_from_hz(hz, sample_rate_hz);
    }
    return flush_coeff((1.0 - brightness) * 0.90);
}

inline double compute_lowpass_phase_delay(double lp_pole, double omega) noexcept {
    if (lp_pole > 0.0 && omega > 1.0e-9) {
        double s = 0.0;
        double c = 1.0;
        d_sincos(omega, s, c);
        double phase = d_atan2(lp_pole * s, 1.0 - lp_pole * c);
        return std::max(phase / omega, 0.0);
    }
    if (lp_pole > 0.0) {
        return lp_pole / (1.0 - lp_pole);
    }
    return 0.0;
}

inline std::vector<double> build_comb_pluck_burst(
    std::size_t len, double amplitude, double pick_position,
    double delay_samples, std::uint64_t seed) {
    std::size_t n = std::max<std::size_t>(len, 2u);
    SplitMix64 rng(seed);
    std::vector<double> raw(n, 0.0);
    double sum = 0.0;
    for (std::size_t i = 0u; i < n; ++i) {
        double v = rng.next_bipolar();
        raw[i] = v;
        sum += v;
    }
    double mean = sum / static_cast<double>(n);
    for (std::size_t i = 0u; i < n; ++i) {
        raw[i] -= mean;
    }

    std::size_t pick_delay = std::min(static_cast<std::size_t>(d_round(pick_position * delay_samples)), n);
    std::vector<double> out(n, 0.0);
    for (std::size_t i = 0u; i < n; ++i) {
        double combed = (pick_delay > 0u && pick_delay < n)
            ? 0.5 * (raw[i] - raw[(i + n - pick_delay) % n])
            : raw[i];
        out[i] = flush_coeff(combed * amplitude);
    }
    return out;
}

} // namespace detail

// ================================================================== //
// 1. Extended Karplus-Strong Plucked String                          //
// ================================================================== //

enum class FractionalDelayMode {
    ThiranAllpass = 0,
    LagrangeCubic = 1
};

namespace detail {
inline void validate_fractional_mode(FractionalDelayMode mode) {
    if (mode != FractionalDelayMode::ThiranAllpass &&
        mode != FractionalDelayMode::LagrangeCubic) {
        fail(Error::OutOfRange, "fractional_mode", "invalid FractionalDelayMode");
    }
}
} // namespace detail

struct KarplusStrongConfig {
    double frequency_hz = 220.0;
    std::optional<double> min_frequency_hz = std::nullopt;
    double damping_gain = 0.996;
    double brightness = 0.5;
    std::optional<double> bridge_cutoff_hz = std::nullopt;
    double pick_position = 0.25;
    FractionalDelayMode fractional_mode = FractionalDelayMode::ThiranAllpass;
    double glide_ms = 0.0;

    bool operator==(const KarplusStrongConfig& o) const noexcept {
        return frequency_hz == o.frequency_hz &&
               min_frequency_hz == o.min_frequency_hz &&
               damping_gain == o.damping_gain &&
               brightness == o.brightness &&
               bridge_cutoff_hz == o.bridge_cutoff_hz &&
               pick_position == o.pick_position &&
               fractional_mode == o.fractional_mode &&
               glide_ms == o.glide_ms;
    }
    bool operator!=(const KarplusStrongConfig& o) const noexcept { return !(*this == o); }
};

class KarplusStrongString {
public:
    explicit KarplusStrongString(double sample_rate_hz,
                                 const KarplusStrongConfig& config = KarplusStrongConfig{}) {
        validate_sample_rate(sample_rate_hz);
        detail::validate_fractional_mode(config.fractional_mode);
        auto [min_freq, max_delay] = detail::resolve_min_freq(
            sample_rate_hz, config.frequency_hz, config.min_frequency_hz);
        double damping = validate_bridge_gain("damping_gain", config.damping_gain);
        double lp = detail::resolve_lowpass_pole(
            sample_rate_hz, config.brightness, config.bridge_cutoff_hz);
        double pick = detail::d_canon_zero(validate_range("pick_position", config.pick_position, 0.0, 1.0));
        (void)ms_to_samples_checked("glide_ms", config.glide_ms, sample_rate_hz, SIZE_MAX);
        if (config.glide_ms > MAX_GLIDE_MS) {
            detail::fail(Error::OutOfRange, "glide_ms", "glide_ms exceeds MAX_GLIDE_MS");
        }

        sample_rate_hz_ = sample_rate_hz;
        min_frequency_hz_ = min_freq;
        current_freq_hz_ = config.frequency_hz;
        target_freq_hz_ = config.frequency_hz;
        glide_ratio_ = 1.0;
        glide_remaining_ = 0u;
        damping_gain_ = damping;
        lp_pole_ = lp;
        pick_position_ = pick;
        fractional_mode_ = config.fractional_mode;
        delay_ = detail::RingDelayLine(max_delay);
        pick_history_ = detail::RingDelayLine(max_delay);
        tuning_ = compute_tuning(sample_rate_hz, config.frequency_hz, lp, max_delay);
        ap_state_ = 0.0;
        lp_state_ = 0.0;
    }

    KarplusStrongString(const KarplusStrongString&) = default;
    KarplusStrongString& operator=(const KarplusStrongString&) = default;
    KarplusStrongString(KarplusStrongString&&) noexcept = default;
    KarplusStrongString& operator=(KarplusStrongString&&) noexcept = default;
    ~KarplusStrongString() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(min_frequency_hz_);
        detail::secure_zero_scalar(current_freq_hz_);
        detail::secure_zero_scalar(target_freq_hz_);
        detail::secure_zero_scalar(glide_ratio_);
        detail::secure_zero_scalar(glide_remaining_);
        detail::secure_zero_scalar(damping_gain_);
        detail::secure_zero_scalar(lp_pole_);
        detail::secure_zero_scalar(pick_position_);
        detail::secure_zero_scalar(fractional_mode_);
        detail::secure_zero_scalar(tuning_);
        detail::secure_zero_scalar(ap_state_);
        detail::secure_zero_scalar(lp_state_);
    }

    bool operator==(const KarplusStrongString& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               min_frequency_hz_ == o.min_frequency_hz_ &&
               current_freq_hz_ == o.current_freq_hz_ &&
               target_freq_hz_ == o.target_freq_hz_ &&
               glide_ratio_ == o.glide_ratio_ &&
               glide_remaining_ == o.glide_remaining_ &&
               damping_gain_ == o.damping_gain_ &&
               lp_pole_ == o.lp_pole_ &&
               pick_position_ == o.pick_position_ &&
               fractional_mode_ == o.fractional_mode_ &&
               tuning_ == o.tuning_ &&
               ap_state_ == o.ap_state_ &&
               lp_state_ == o.lp_state_ &&
               delay_ == o.delay_ &&
               pick_history_ == o.pick_history_;
    }
    bool operator!=(const KarplusStrongString& o) const noexcept { return !(*this == o); }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double frequency_hz() const noexcept { return current_freq_hz_; }
    double target_frequency_hz() const noexcept { return target_freq_hz_; }
    double min_frequency_hz() const noexcept { return min_frequency_hz_; }
    double bridge_gain() const noexcept { return damping_gain_; }
    double lowpass_pole() const noexcept { return lp_pole_; }
    double thiran_coeff() const noexcept { return tuning_.thiran_c; }

    void reset() noexcept {
        delay_.reset();
        pick_history_.reset();
        ap_state_ = 0.0;
        lp_state_ = 0.0;
    }

    void set_frequency(double freq_hz, double glide_ms = 0.0) {
        validate_nyquist_freq("frequency_hz", freq_hz, sample_rate_hz_, min_frequency_hz_);
        validate_range("glide_ms", glide_ms, 0.0, MAX_GLIDE_MS);
        std::size_t glide_samples = ms_to_samples_checked("glide_ms", glide_ms, sample_rate_hz_, SIZE_MAX);
        target_freq_hz_ = freq_hz;
        if (glide_samples == 0u) {
            current_freq_hz_ = freq_hz;
            glide_ratio_ = 1.0;
            glide_remaining_ = 0u;
            tuning_ = compute_tuning(sample_rate_hz_, freq_hz, lp_pole_, delay_.max_delay_samples());
        } else {
            glide_ratio_ = detail::d_pow_pos(freq_hz / current_freq_hz_,
                                             1.0 / static_cast<double>(glide_samples));
            glide_remaining_ = glide_samples;
        }
    }

    void set_pitch_bend_semitones(double base_freq_hz, double semitones, double glide_ms = 0.0) {
        validate_nyquist_freq("base_freq_hz", base_freq_hz, sample_rate_hz_, min_frequency_hz_);
        validate_range("semitones", semitones, -MAX_SEMITONE_BEND, MAX_SEMITONE_BEND);
        double bent = base_freq_hz * detail::d_pow_pos(2.0, semitones / 12.0);
        if (!detail::d_isfinite(bent)) {
            detail::fail(Error::NonFiniteOutput, "frequency_hz", "pitch bend overflow");
        }
        set_frequency(bent, glide_ms);
    }

    void set_pick_position(double pick_position) {
        pick_position_ = detail::d_canon_zero(validate_range("pick_position", pick_position, 0.0, 1.0));
    }

    void set_damping_gain(double damping_gain) {
        damping_gain_ = validate_bridge_gain("damping_gain", damping_gain);
    }

    void pluck(double amplitude, std::uint64_t seed) {
        validate_range("amplitude", amplitude, -MAX_PLUCK_AMPLITUDE, MAX_PLUCK_AMPLITUDE);
        std::vector<double> burst = detail::build_comb_pluck_burst(
            tuning_.active_int_delay, amplitude, pick_position_,
            tuning_.total_delay_samples, seed);
        ap_state_ = 0.0;
        lp_state_ = 0.0;
        for (double s : burst) {
            delay_.push(s);
        }
        detail::secure_zero_vec(burst);
    }

    void pluck_with_excitation(const double* excitation, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        detail::validate_slice_finite("excitation", excitation, num_frames);
        detail::StagedDelayView delay_view(&delay_, num_frames);
        detail::StagedDelayView pick_view(&pick_history_, num_frames);
        std::size_t pick_delay = std::min(
            static_cast<std::size_t>(detail::d_round(pick_position_ * tuning_.total_delay_samples)),
            delay_.max_delay_samples());

        for (std::size_t i = 0u; i < num_frames; ++i) {
            double x = flush_denormal(excitation[i]);
            pick_view.push(x);
            double combed = (pick_delay > 0u)
                ? (0.5 * x - 0.5 * pick_view.read_int(pick_delay + 1u))
                : x;
            double prev = delay_view.read_int(1u);
            delay_view.push(flush_denormal(prev + combed));
        }
        delay_.commit(delay_view.staged_buf.vec, delay_view.len);
        pick_history_.commit(pick_view.staged_buf.vec, pick_view.len);
    }

    void pluck_with_excitation(const std::vector<double>& excitation) {
        pluck_with_excitation(excitation.data(), excitation.size());
    }

    void process_block(const double* excitation_opt, double* output, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        if (excitation_opt != nullptr) {
            std::size_t bytes = 0u;
            if (!detail::checked_mul(num_frames, sizeof(double), bytes)) {
                detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
            }
            if (detail::buffers_overlap(excitation_opt, bytes, output, bytes)) {
                detail::fail(Error::ShapeMismatch, "excitation", "excitation overlaps output");
            }
            detail::validate_slice_finite("excitation", excitation_opt, num_frames);
        }
        process_staged(excitation_opt, nullptr, output, num_frames);
    }

    void process_block(const std::vector<double>* excitation_opt, std::vector<double>& output) {
        if (excitation_opt != nullptr && excitation_opt->size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "excitation", "excitation len != output len");
        }
        process_block(excitation_opt != nullptr ? excitation_opt->data() : nullptr,
                      output.data(), output.size());
    }

    void process_block(std::vector<double>& output) {
        process_block(nullptr, output.data(), output.size());
    }

    void process_block_with_freq(const double* freq_hz_curve, const double* excitation_opt,
                                 double* output, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        if (freq_hz_curve == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "output", "null buffer pointer");
        }
        std::size_t bytes = 0u;
        if (!detail::checked_mul(num_frames, sizeof(double), bytes)) {
            detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
        }
        if (detail::buffers_overlap(freq_hz_curve, bytes, output, bytes)) {
            detail::fail(Error::ShapeMismatch, "freq_hz_curve", "freq_hz_curve overlaps output");
        }
        if (excitation_opt != nullptr && detail::buffers_overlap(excitation_opt, bytes, output, bytes)) {
            detail::fail(Error::ShapeMismatch, "excitation", "excitation overlaps output");
        }
        for (std::size_t i = 0u; i < num_frames; ++i) {
            validate_nyquist_freq("freq_hz_curve", freq_hz_curve[i], sample_rate_hz_, min_frequency_hz_);
        }
        if (excitation_opt != nullptr) {
            detail::validate_slice_finite("excitation", excitation_opt, num_frames);
        }
        process_staged(excitation_opt, freq_hz_curve, output, num_frames);
    }

    void process_block_with_freq(const std::vector<double>& freq_hz_curve,
                                 const std::vector<double>* excitation_opt,
                                 std::vector<double>& output) {
        if (freq_hz_curve.size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "freq_hz_curve", "freq_hz_curve len != output len");
        }
        if (excitation_opt != nullptr && excitation_opt->size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "excitation", "excitation len != output len");
        }
        process_block_with_freq(freq_hz_curve.data(),
                                excitation_opt != nullptr ? excitation_opt->data() : nullptr,
                                output.data(), output.size());
    }

    double total_energy_sq() const noexcept {
        detail::ScaledSqAccum acc;
        std::size_t active_window = (fractional_mode_ == FractionalDelayMode::ThiranAllpass)
            ? tuning_.active_int_delay
            : (static_cast<std::size_t>(detail::d_floor(tuning_.frac_delay)) + 2u);
        delay_.accumulate_energy(active_window, acc);
        if (fractional_mode_ == FractionalDelayMode::ThiranAllpass) {
            double w_ap = 1.0 - tuning_.thiran_c * tuning_.thiran_c;
            acc.add_weighted_sq(w_ap, ap_state_);
        }
        if (lp_pole_ > 0.0) {
            double w_lp = lp_pole_ / (1.0 - lp_pole_);
            acc.add_weighted_sq(w_lp, lp_state_);
        }
        return acc.finish();
    }

private:
    struct TuningState {
        std::size_t active_int_delay = 1u;
        double frac_delay = 1.5;
        double thiran_c = 0.0;
        double total_delay_samples = 1.5;

        bool operator==(const TuningState& o) const noexcept {
            return active_int_delay == o.active_int_delay &&
                   frac_delay == o.frac_delay &&
                   thiran_c == o.thiran_c &&
                   total_delay_samples == o.total_delay_samples;
        }
    };

    static TuningState compute_tuning(double sample_rate_hz, double freq_hz,
                                      double lp_pole, std::size_t max_delay_samples) noexcept {
        double period = sample_rate_hz / freq_hz;
        double omega = detail::SPG_TWO_PI * freq_hz / sample_rate_hz;
        double d_lp = detail::compute_lowpass_phase_delay(lp_pole, omega);
        double d_target = detail::d_clamp(period - d_lp, 1.5, static_cast<double>(max_delay_samples));
        std::size_t d_int = std::clamp<std::size_t>(
            static_cast<std::size_t>(detail::d_floor(d_target - 0.5)), 1u, max_delay_samples);
        double delta = detail::d_clamp(d_target - static_cast<double>(d_int), 0.5, 1.5);
        double thiran_c = detail::flush_coeff((1.0 - delta) / (1.0 + delta));
        return TuningState{d_int, d_target, thiran_c, period};
    }

    void process_staged(const double* excitation_opt, const double* freq_curve_opt,
                        double* output, std::size_t frames) {
        detail::ScopedZeroVec<double> out_staged(frames);
        detail::StagedDelayView delay_view(&delay_, frames);
        detail::StagedDelayView pick_view(&pick_history_, frames);

        double ap_state = ap_state_;
        double lp_state = lp_state_;
        double current_freq_hz = current_freq_hz_;
        double target_freq_hz = target_freq_hz_;
        std::size_t glide_remaining = glide_remaining_;
        TuningState tuning = tuning_;
        std::size_t max_d = delay_.max_delay_samples();

        for (std::size_t i = 0u; i < frames; ++i) {
            if (freq_curve_opt != nullptr) {
                current_freq_hz = freq_curve_opt[i];
                target_freq_hz = freq_curve_opt[i];
                glide_remaining = 0u;
                tuning = compute_tuning(sample_rate_hz_, current_freq_hz, lp_pole_, max_d);
            } else if (glide_remaining > 0u) {
                glide_remaining -= 1u;
                current_freq_hz = (glide_remaining == 0u)
                    ? target_freq_hz
                    : detail::d_clamp(current_freq_hz * glide_ratio_,
                                      min_frequency_hz_, NYQUIST_GUARD_RATIO * sample_rate_hz_);
                tuning = compute_tuning(sample_rate_hz_, current_freq_hz, lp_pole_, max_d);
            }

            double exc_combed = 0.0;
            if (excitation_opt != nullptr) {
                double raw_exc = flush_denormal(excitation_opt[i]);
                pick_view.push(raw_exc);
                std::size_t pick_d = std::min(
                    static_cast<std::size_t>(detail::d_round(pick_position_ * tuning.total_delay_samples)),
                    max_d);
                if (pick_d > 0u) {
                    exc_combed = flush_denormal(0.5 * raw_exc - 0.5 * pick_view.read_int(pick_d + 1u));
                } else {
                    exc_combed = raw_exc;
                }
            }

            double y_ap = 0.0;
            if (fractional_mode_ == FractionalDelayMode::ThiranAllpass) {
                double x_d = delay_view.read_int(tuning.active_int_delay);
                double w = flush_denormal(x_d - tuning.thiran_c * ap_state);
                y_ap = flush_denormal(tuning.thiran_c * w + ap_state);
                ap_state = w;
            } else {
                y_ap = delay_view.read_lagrange_cubic(tuning.frac_delay);
            }

            double lp_next = (lp_pole_ > 0.0)
                ? flush_denormal((1.0 - lp_pole_) * y_ap + lp_pole_ * lp_state)
                : y_ap;
            lp_state = lp_next;

            double fb = flush_denormal(damping_gain_ * lp_next);
            double next_in = flush_denormal(fb + exc_combed);
            delay_view.push(next_in);
            out_staged.vec[i] = y_ap;
        }

        delay_.commit(delay_view.staged_buf.vec, delay_view.len);
        pick_history_.commit(pick_view.staged_buf.vec, pick_view.len);
        ap_state_ = ap_state;
        lp_state_ = lp_state;
        current_freq_hz_ = current_freq_hz;
        target_freq_hz_ = target_freq_hz;
        glide_remaining_ = glide_remaining;
        if (glide_remaining == 0u) glide_ratio_ = 1.0;
        tuning_ = tuning;
        std::memcpy(output, out_staged.vec.data(), frames * sizeof(double));
    }

    double sample_rate_hz_ = 48000.0;
    double min_frequency_hz_ = 10.0;
    double current_freq_hz_ = 220.0;
    double target_freq_hz_ = 220.0;
    double glide_ratio_ = 1.0;
    std::size_t glide_remaining_ = 0u;
    double damping_gain_ = 0.996;
    double lp_pole_ = 0.0;
    double pick_position_ = 0.25;
    FractionalDelayMode fractional_mode_ = FractionalDelayMode::ThiranAllpass;
    detail::RingDelayLine delay_;
    detail::RingDelayLine pick_history_;
    TuningState tuning_;
    double ap_state_ = 0.0;
    double lp_state_ = 0.0;
};

// ================================================================== //
// 2. Bidirectional Digital Waveguide                                 //
// ================================================================== //

struct BidirectionalWaveguideConfig {
    double frequency_hz = 220.0;
    std::optional<double> min_frequency_hz = std::nullopt;
    double bridge_damping_gain = 0.995;
    double nut_reflection_gain = -1.0;
    double brightness = 0.6;
    std::optional<double> bridge_cutoff_hz = std::nullopt;
    double pick_position = 0.25;
    double pickup_position = 0.15;
    FractionalDelayMode fractional_mode = FractionalDelayMode::ThiranAllpass;
    double glide_ms = 0.0;

    bool operator==(const BidirectionalWaveguideConfig& o) const noexcept {
        return frequency_hz == o.frequency_hz &&
               min_frequency_hz == o.min_frequency_hz &&
               bridge_damping_gain == o.bridge_damping_gain &&
               nut_reflection_gain == o.nut_reflection_gain &&
               brightness == o.brightness &&
               bridge_cutoff_hz == o.bridge_cutoff_hz &&
               pick_position == o.pick_position &&
               pickup_position == o.pickup_position &&
               fractional_mode == o.fractional_mode &&
               glide_ms == o.glide_ms;
    }
    bool operator!=(const BidirectionalWaveguideConfig& o) const noexcept { return !(*this == o); }
};

class BidirectionalWaveguide {
public:
    explicit BidirectionalWaveguide(
        double sample_rate_hz,
        const BidirectionalWaveguideConfig& config = BidirectionalWaveguideConfig{}) {
        validate_sample_rate(sample_rate_hz);
        detail::validate_fractional_mode(config.fractional_mode);
        auto [min_freq, max_total_delay] = detail::resolve_min_freq(
            sample_rate_hz, config.frequency_hz, config.min_frequency_hz);
        double bridge_gain = validate_bridge_gain("bridge_damping_gain", config.bridge_damping_gain);
        double nut_gain = detail::flush_coeff(
            validate_range("nut_reflection_gain", config.nut_reflection_gain, -1.0, 1.0));
        double lp = detail::resolve_lowpass_pole(
            sample_rate_hz, config.brightness, config.bridge_cutoff_hz);
        double pick = detail::d_canon_zero(validate_range("pick_position", config.pick_position, 0.0, 1.0));
        double pickup = detail::d_canon_zero(validate_range("pickup_position", config.pickup_position, 0.0, 1.0));
        (void)ms_to_samples_checked("glide_ms", config.glide_ms, sample_rate_hz, SIZE_MAX);
        if (config.glide_ms > MAX_GLIDE_MS) {
            detail::fail(Error::OutOfRange, "glide_ms", "glide_ms exceeds MAX_GLIDE_MS");
        }

        std::size_t max_half_delay = std::max<std::size_t>((max_total_delay + 1u) / 2u, 4u);
        sample_rate_hz_ = sample_rate_hz;
        min_frequency_hz_ = min_freq;
        current_freq_hz_ = config.frequency_hz;
        target_freq_hz_ = config.frequency_hz;
        glide_ratio_ = 1.0;
        glide_remaining_ = 0u;
        bridge_damping_gain_ = bridge_gain;
        nut_reflection_gain_ = nut_gain;
        lp_pole_ = lp;
        pick_position_ = pick;
        pickup_position_ = pickup;
        fractional_mode_ = config.fractional_mode;
        right_line_ = detail::RingDelayLine(max_half_delay);
        left_line_ = detail::RingDelayLine(max_half_delay);
        pick_history_ = detail::RingDelayLine(max_total_delay);
        tuning_ = compute_tuning(sample_rate_hz, config.frequency_hz, lp, max_half_delay);
        ap_state_ = 0.0;
        lp_state_ = 0.0;
    }

    BidirectionalWaveguide(const BidirectionalWaveguide&) = default;
    BidirectionalWaveguide& operator=(const BidirectionalWaveguide&) = default;
    BidirectionalWaveguide(BidirectionalWaveguide&&) noexcept = default;
    BidirectionalWaveguide& operator=(BidirectionalWaveguide&&) noexcept = default;
    ~BidirectionalWaveguide() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(min_frequency_hz_);
        detail::secure_zero_scalar(current_freq_hz_);
        detail::secure_zero_scalar(target_freq_hz_);
        detail::secure_zero_scalar(glide_ratio_);
        detail::secure_zero_scalar(glide_remaining_);
        detail::secure_zero_scalar(bridge_damping_gain_);
        detail::secure_zero_scalar(nut_reflection_gain_);
        detail::secure_zero_scalar(lp_pole_);
        detail::secure_zero_scalar(pick_position_);
        detail::secure_zero_scalar(pickup_position_);
        detail::secure_zero_scalar(fractional_mode_);
        detail::secure_zero_scalar(tuning_);
        detail::secure_zero_scalar(ap_state_);
        detail::secure_zero_scalar(lp_state_);
    }

    bool operator==(const BidirectionalWaveguide& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               min_frequency_hz_ == o.min_frequency_hz_ &&
               current_freq_hz_ == o.current_freq_hz_ &&
               target_freq_hz_ == o.target_freq_hz_ &&
               glide_ratio_ == o.glide_ratio_ &&
               glide_remaining_ == o.glide_remaining_ &&
               bridge_damping_gain_ == o.bridge_damping_gain_ &&
               nut_reflection_gain_ == o.nut_reflection_gain_ &&
               lp_pole_ == o.lp_pole_ &&
               pick_position_ == o.pick_position_ &&
               pickup_position_ == o.pickup_position_ &&
               fractional_mode_ == o.fractional_mode_ &&
               tuning_ == o.tuning_ &&
               ap_state_ == o.ap_state_ &&
               lp_state_ == o.lp_state_ &&
               right_line_ == o.right_line_ &&
               left_line_ == o.left_line_ &&
               pick_history_ == o.pick_history_;
    }
    bool operator!=(const BidirectionalWaveguide& o) const noexcept { return !(*this == o); }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double frequency_hz() const noexcept { return current_freq_hz_; }
    double target_frequency_hz() const noexcept { return target_freq_hz_; }
    double min_frequency_hz() const noexcept { return min_frequency_hz_; }
    double bridge_gain() const noexcept { return bridge_damping_gain_; }
    double nut_reflection_gain() const noexcept { return nut_reflection_gain_; }
    double lowpass_pole() const noexcept { return lp_pole_; }
    double thiran_coeff() const noexcept { return tuning_.thiran_c; }

    void reset() noexcept {
        right_line_.reset();
        left_line_.reset();
        pick_history_.reset();
        ap_state_ = 0.0;
        lp_state_ = 0.0;
    }

    void set_frequency(double freq_hz, double glide_ms = 0.0) {
        validate_nyquist_freq("frequency_hz", freq_hz, sample_rate_hz_, min_frequency_hz_);
        validate_range("glide_ms", glide_ms, 0.0, MAX_GLIDE_MS);
        std::size_t glide_samples = ms_to_samples_checked("glide_ms", glide_ms, sample_rate_hz_, SIZE_MAX);
        target_freq_hz_ = freq_hz;
        if (glide_samples == 0u) {
            current_freq_hz_ = freq_hz;
            glide_ratio_ = 1.0;
            glide_remaining_ = 0u;
            tuning_ = compute_tuning(sample_rate_hz_, freq_hz, lp_pole_,
                                     right_line_.max_delay_samples());
        } else {
            glide_ratio_ = detail::d_pow_pos(freq_hz / current_freq_hz_,
                                             1.0 / static_cast<double>(glide_samples));
            glide_remaining_ = glide_samples;
        }
    }

    void set_pitch_bend_semitones(double base_freq_hz, double semitones, double glide_ms = 0.0) {
        validate_nyquist_freq("base_freq_hz", base_freq_hz, sample_rate_hz_, min_frequency_hz_);
        validate_range("semitones", semitones, -MAX_SEMITONE_BEND, MAX_SEMITONE_BEND);
        double bent = base_freq_hz * detail::d_pow_pos(2.0, semitones / 12.0);
        if (!detail::d_isfinite(bent)) {
            detail::fail(Error::NonFiniteOutput, "frequency_hz", "pitch bend overflow");
        }
        set_frequency(bent, glide_ms);
    }

    void pluck(double amplitude, std::uint64_t seed) {
        validate_range("amplitude", amplitude, -MAX_PLUCK_AMPLITUDE, MAX_PLUCK_AMPLITUDE);
        std::size_t r_len = std::max<std::size_t>(tuning_.right_int, 1u);
        std::size_t l_len = tuning_.left_int;
        std::size_t total_len = std::max<std::size_t>(r_len + l_len, 2u);
        std::vector<double> burst = detail::build_comb_pluck_burst(
            total_len, 0.5 * amplitude, pick_position_, tuning_.total_delay_samples, seed);
        ap_state_ = 0.0;
        lp_state_ = 0.0;
        right_line_.reset();
        left_line_.reset();
        for (std::size_t i = 0u; i < r_len; ++i) {
            right_line_.push(burst[i]);
        }
        for (std::size_t i = 0u; i < l_len; ++i) {
            left_line_.push(-burst[r_len + i]);
        }
        detail::secure_zero_vec(burst);
    }

    void process_block(const double* excitation_opt, double* output, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "output buffer is null");
        }
        if (excitation_opt != nullptr) {
            std::size_t bytes = 0u;
            if (!detail::checked_mul(num_frames, sizeof(double), bytes)) {
                detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
            }
            if (detail::buffers_overlap(excitation_opt, bytes, output, bytes)) {
                detail::fail(Error::ShapeMismatch, "excitation", "excitation overlaps output");
            }
            detail::validate_slice_finite("excitation", excitation_opt, num_frames);
        }
        process_staged(excitation_opt, nullptr, output, num_frames);
    }

    void process_block(const std::vector<double>* excitation_opt, std::vector<double>& output) {
        if (excitation_opt != nullptr && excitation_opt->size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "excitation", "excitation len != output len");
        }
        process_block(excitation_opt != nullptr ? excitation_opt->data() : nullptr,
                      output.data(), output.size());
    }

    void process_block(std::vector<double>& output) {
        process_block(nullptr, output.data(), output.size());
    }

    void process_block_with_freq(const double* freq_hz_curve, const double* excitation_opt,
                                 double* output, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        if (freq_hz_curve == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "output", "null buffer pointer");
        }
        std::size_t bytes = 0u;
        if (!detail::checked_mul(num_frames, sizeof(double), bytes)) {
            detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
        }
        if (detail::buffers_overlap(freq_hz_curve, bytes, output, bytes)) {
            detail::fail(Error::ShapeMismatch, "freq_hz_curve", "freq_hz_curve overlaps output");
        }
        if (excitation_opt != nullptr && detail::buffers_overlap(excitation_opt, bytes, output, bytes)) {
            detail::fail(Error::ShapeMismatch, "excitation", "excitation overlaps output");
        }
        for (std::size_t i = 0u; i < num_frames; ++i) {
            validate_nyquist_freq("freq_hz_curve", freq_hz_curve[i], sample_rate_hz_, min_frequency_hz_);
        }
        if (excitation_opt != nullptr) {
            detail::validate_slice_finite("excitation", excitation_opt, num_frames);
        }
        process_staged(excitation_opt, freq_hz_curve, output, num_frames);
    }

    void process_block_with_freq(const std::vector<double>& freq_hz_curve,
                                 const std::vector<double>* excitation_opt,
                                 std::vector<double>& output) {
        if (freq_hz_curve.size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "freq_hz_curve", "freq_hz_curve len != output len");
        }
        if (excitation_opt != nullptr && excitation_opt->size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "excitation", "excitation len != output len");
        }
        process_block_with_freq(freq_hz_curve.data(),
                                excitation_opt != nullptr ? excitation_opt->data() : nullptr,
                                output.data(), output.size());
    }

    double total_energy_sq() const noexcept {
        detail::ScaledSqAccum acc;
        std::size_t right_window = (fractional_mode_ == FractionalDelayMode::ThiranAllpass)
            ? tuning_.right_int
            : ((tuning_.left_int > 0u)
                   ? tuning_.right_int
                   : (static_cast<std::size_t>(detail::d_floor(tuning_.d_target)) + 2u));
        right_line_.accumulate_energy(right_window, acc);

        std::size_t left_window = (fractional_mode_ == FractionalDelayMode::ThiranAllpass)
            ? tuning_.left_int
            : ((tuning_.left_int > 0u)
                   ? (static_cast<std::size_t>(detail::d_floor(tuning_.left_frac)) + 2u)
                   : 0u);
        if (left_window > 0u) {
            left_line_.accumulate_energy(left_window, acc);
        }
        if (fractional_mode_ == FractionalDelayMode::ThiranAllpass) {
            double w_ap = 1.0 - tuning_.thiran_c * tuning_.thiran_c;
            acc.add_weighted_sq(w_ap, ap_state_);
        }
        if (lp_pole_ > 0.0) {
            double w_lp = lp_pole_ / (1.0 - lp_pole_);
            acc.add_weighted_sq(w_lp, lp_state_);
        }
        return acc.finish();
    }

private:
    struct BiTuningState {
        std::size_t right_int = 1u;
        std::size_t left_int = 0u;
        double left_frac = 0.5;
        double d_target = 1.5;
        double thiran_c = 0.0;
        double total_delay_samples = 1.5;

        bool operator==(const BiTuningState& o) const noexcept {
            return right_int == o.right_int &&
                   left_int == o.left_int &&
                   left_frac == o.left_frac &&
                   d_target == o.d_target &&
                   thiran_c == o.thiran_c &&
                   total_delay_samples == o.total_delay_samples;
        }
    };

    static BiTuningState compute_tuning(double sample_rate_hz, double freq_hz,
                                        double lp_pole, std::size_t max_half_delay) noexcept {
        double period = sample_rate_hz / freq_hz;
        double omega = detail::SPG_TWO_PI * freq_hz / sample_rate_hz;
        double d_lp = detail::compute_lowpass_phase_delay(lp_pole, omega);
        double d_target = detail::d_clamp(period - d_lp, 1.5, static_cast<double>(max_half_delay * 2u));
        std::size_t right_int = std::clamp<std::size_t>(
            static_cast<std::size_t>(detail::d_floor(d_target * 0.5)), 1u, max_half_delay);
        double left_total = detail::d_clamp(d_target - static_cast<double>(right_int),
                                            0.5, static_cast<double>(max_half_delay));
        std::size_t left_int = (left_total >= 1.5)
            ? std::min<std::size_t>(static_cast<std::size_t>(detail::d_floor(left_total - 0.5)),
                                    max_half_delay)
            : 0u;
        double delta = detail::d_clamp(left_total - static_cast<double>(left_int), 0.5, 1.5);
        double thiran_c = detail::flush_coeff((1.0 - delta) / (1.0 + delta));
        return BiTuningState{right_int, left_int, left_total, d_target, thiran_c, period};
    }

    void process_staged(const double* excitation_opt, const double* freq_curve_opt,
                        double* output, std::size_t frames) {
        detail::ScopedZeroVec<double> out_staged(frames);
        detail::StagedDelayView right_view(&right_line_, frames);
        detail::StagedDelayView left_view(&left_line_, frames);
        detail::StagedDelayView pick_view(&pick_history_, frames);

        double ap_state = ap_state_;
        double lp_state = lp_state_;
        double current_freq_hz = current_freq_hz_;
        double target_freq_hz = target_freq_hz_;
        std::size_t glide_remaining = glide_remaining_;
        BiTuningState tuning = tuning_;
        std::size_t max_half = right_line_.max_delay_samples();
        std::size_t max_pick = pick_history_.max_delay_samples();

        for (std::size_t i = 0u; i < frames; ++i) {
            if (freq_curve_opt != nullptr) {
                current_freq_hz = freq_curve_opt[i];
                target_freq_hz = freq_curve_opt[i];
                glide_remaining = 0u;
                tuning = compute_tuning(sample_rate_hz_, current_freq_hz, lp_pole_, max_half);
            } else if (glide_remaining > 0u) {
                glide_remaining -= 1u;
                current_freq_hz = (glide_remaining == 0u)
                    ? target_freq_hz
                    : detail::d_clamp(current_freq_hz * glide_ratio_,
                                      min_frequency_hz_, NYQUIST_GUARD_RATIO * sample_rate_hz_);
                tuning = compute_tuning(sample_rate_hz_, current_freq_hz, lp_pole_, max_half);
            }

            double exc = 0.0;
            if (excitation_opt != nullptr) {
                double raw_exc = flush_denormal(excitation_opt[i]);
                pick_view.push(raw_exc);
                std::size_t pick_d = std::min(
                    static_cast<std::size_t>(detail::d_round(pick_position_ * tuning.total_delay_samples)),
                    max_pick);
                if (pick_d > 0u) {
                    exc = flush_denormal(0.5 * raw_exc - 0.5 * pick_view.read_int(pick_d + 1u));
                } else {
                    exc = raw_exc;
                }
            }

            double x_r = right_view.read_int(tuning.right_int);
            double y_ap = 0.0;
            if (fractional_mode_ == FractionalDelayMode::ThiranAllpass) {
                double w = flush_denormal(x_r - tuning.thiran_c * ap_state);
                y_ap = flush_denormal(tuning.thiran_c * w + ap_state);
                ap_state = w;
            } else if (tuning.left_int >= 1u) {
                y_ap = x_r;
            } else {
                y_ap = right_view.read_lagrange_cubic(tuning.d_target);
            }

            double lp_next = (lp_pole_ > 0.0)
                ? flush_denormal((1.0 - lp_pole_) * y_ap + lp_pole_ * lp_state)
                : y_ap;
            lp_state = lp_next;

            double bridge_reflected = flush_denormal(-bridge_damping_gain_ * lp_next);
            double x_l = bridge_reflected;
            if (tuning.left_int > 0u) {
                x_l = (fractional_mode_ == FractionalDelayMode::ThiranAllpass)
                    ? left_view.read_int(tuning.left_int)
                    : left_view.read_lagrange_cubic(tuning.left_frac);
            }

            double nut_reflected = flush_denormal(nut_reflection_gain_ * x_l);
            double right_in = flush_denormal(nut_reflected + 0.5 * exc);
            double left_in = flush_denormal(bridge_reflected + 0.5 * exc);

            std::size_t pickup_r_tap = std::clamp<std::size_t>(
                static_cast<std::size_t>(detail::d_round(pickup_position_ * static_cast<double>(tuning.right_int))),
                1u, tuning.right_int);
            double pickup_r = right_view.read_int(pickup_r_tap);
            double pickup_l = bridge_reflected;
            if (tuning.left_int > 0u) {
                std::size_t l_tap = std::clamp<std::size_t>(
                    static_cast<std::size_t>(detail::d_round((1.0 - pickup_position_) * static_cast<double>(tuning.left_int))),
                    1u, tuning.left_int);
                pickup_l = left_view.read_int(l_tap);
            }
            double out_sample = flush_denormal(pickup_r + pickup_l);

            right_view.push(right_in);
            left_view.push(tuning.left_int > 0u ? left_in : 0.0);
            out_staged.vec[i] = out_sample;
        }

        right_line_.commit(right_view.staged_buf.vec, right_view.len);
        left_line_.commit(left_view.staged_buf.vec, left_view.len);
        pick_history_.commit(pick_view.staged_buf.vec, pick_view.len);
        ap_state_ = ap_state;
        lp_state_ = lp_state;
        current_freq_hz_ = current_freq_hz;
        target_freq_hz_ = target_freq_hz;
        glide_remaining_ = glide_remaining;
        if (glide_remaining == 0u) glide_ratio_ = 1.0;
        tuning_ = tuning;
        std::memcpy(output, out_staged.vec.data(), frames * sizeof(double));
    }

    double sample_rate_hz_ = 48000.0;
    double min_frequency_hz_ = 10.0;
    double current_freq_hz_ = 220.0;
    double target_freq_hz_ = 220.0;
    double glide_ratio_ = 1.0;
    std::size_t glide_remaining_ = 0u;
    double bridge_damping_gain_ = 0.995;
    double nut_reflection_gain_ = -1.0;
    double lp_pole_ = 0.0;
    double pick_position_ = 0.25;
    double pickup_position_ = 0.15;
    FractionalDelayMode fractional_mode_ = FractionalDelayMode::ThiranAllpass;
    detail::RingDelayLine right_line_;
    detail::RingDelayLine left_line_;
    detail::RingDelayLine pick_history_;
    BiTuningState tuning_;
    double ap_state_ = 0.0;
    double lp_state_ = 0.0;
};

// ================================================================== //
// 3. Modal Body Resonator Bank                                       //
// ================================================================== //

struct ModalMode {
    double freq_hz = 440.0;
    double decay_seconds = 1.0;
    double amplitude = 1.0;

    bool operator==(const ModalMode& o) const noexcept {
        return freq_hz == o.freq_hz &&
               decay_seconds == o.decay_seconds &&
               amplitude == o.amplitude;
    }
    bool operator!=(const ModalMode& o) const noexcept { return !(*this == o); }
};

class ModalResonator {
public:
    ModalResonator(double sample_rate_hz, const ModalMode* mode_specs, std::size_t num_modes)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)) {
        if (num_modes == 0u) {
            detail::fail(Error::ZeroDimension, "modes", "modes must not be empty");
        }
        if (num_modes > MAX_MODES) {
            detail::fail(Error::LimitExceeded, "MAX_MODES", "MAX_MODES exceeded");
        }
        if (mode_specs == nullptr) {
            detail::fail(Error::NullPointer, "modes", "modes pointer is null");
        }

        double min_hz = std::max(1.0e-6 * sample_rate_hz_, 1.0e-4);
        modes_.reserve(num_modes);
        for (std::size_t i = 0u; i < num_modes; ++i) {
            const ModalMode& spec = mode_specs[i];
            validate_nyquist_freq("freq_hz", spec.freq_hz, sample_rate_hz_, min_hz);
            validate_positive_bounded("decay_seconds", spec.decay_seconds,
                                      MIN_DECAY_SECONDS, MAX_DECAY_SECONDS);
            double gain = detail::flush_coeff(
                validate_range("amplitude", spec.amplitude, -MAX_MODE_AMPLITUDE, MAX_MODE_AMPLITUDE));
            double raw_r = std::min(
                detail::d_exp(-detail::SPG_LN_1000 / (spec.decay_seconds * sample_rate_hz_)),
                detail::SPG_MAX_POLE_RADIUS);
            double r = detail::flush_coeff(raw_r);
            double omega = detail::SPG_TWO_PI * spec.freq_hz / sample_rate_hz_;
            double sn = 0.0;
            double cs = 1.0;
            detail::d_sincos(omega, sn, cs);
            modes_.push_back(CompiledMode{
                detail::flush_coeff(r * cs),
                detail::flush_coeff(r * sn),
                r,
                gain,
                0.0,
                0.0
            });
        }
    }

    ModalResonator(double sample_rate_hz, const std::vector<ModalMode>& mode_specs)
        : ModalResonator(sample_rate_hz, mode_specs.data(), mode_specs.size()) {}

    ModalResonator(const ModalResonator&) = default;
    ModalResonator& operator=(const ModalResonator&) = default;
    ModalResonator(ModalResonator&&) noexcept = default;
    ModalResonator& operator=(ModalResonator&&) noexcept = default;
    ~ModalResonator() noexcept {
        detail::secure_zero_vec(modes_);
        detail::secure_zero_scalar(sample_rate_hz_);
    }

    bool operator==(const ModalResonator& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ && modes_ == o.modes_;
    }
    bool operator!=(const ModalResonator& o) const noexcept { return !(*this == o); }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t mode_count() const noexcept { return modes_.size(); }

    std::vector<double> pole_radii() const {
        std::vector<double> r;
        r.reserve(modes_.size());
        for (const auto& m : modes_) {
            r.push_back(m.r);
        }
        return r;
    }

    void reset() noexcept {
        for (auto& m : modes_) {
            m.u = 0.0;
            m.v = 0.0;
        }
    }

    void strike(double impulse_amplitude) {
        double amp = validate_range("impulse_amplitude", impulse_amplitude,
                                    -MAX_MODE_AMPLITUDE, MAX_MODE_AMPLITUDE);
        detail::ScopedZeroVec<double> next_u(modes_.size());
        for (std::size_t i = 0u; i < modes_.size(); ++i) {
            next_u.vec[i] = flush_denormal(modes_[i].u + modes_[i].gain * amp);
        }
        for (std::size_t i = 0u; i < modes_.size(); ++i) {
            modes_[i].u = next_u.vec[i];
        }
    }

    void process_block(const double* input, double* output, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        if (input == nullptr || output == nullptr) {
            detail::fail(Error::NullPointer, "buffer", "null input or output pointer");
        }
        std::size_t bytes = 0u;
        if (!detail::checked_mul(num_frames, sizeof(double), bytes)) {
            detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
        }
        if (detail::buffers_overlap(input, bytes, output, bytes)) {
            detail::fail(Error::ShapeMismatch, "input", "input overlaps output");
        }
        detail::validate_slice_finite("input", input, num_frames);

        detail::ScopedZeroVec<CompiledMode> staged_modes;
        staged_modes.vec = modes_;
        detail::ScopedZeroVec<double> staged_out(num_frames);

        for (std::size_t f = 0u; f < num_frames; ++f) {
            double x = flush_denormal(input[f]);
            double sum = 0.0;
            for (auto& m : staged_modes.vec) {
                double max_uv = std::max(detail::d_abs(m.u), detail::d_abs(m.v));
                double rot_u = 0.0;
                double rot_v = 0.0;
                if (max_uv > 1.0e300) {
                    double us = m.u * 0.25;
                    double vs = m.v * 0.25;
                    double ru = m.c * us - m.s * vs;
                    double rv = m.s * us + m.c * vs;
                    double limit = DBL_MAX * 0.25;
                    if (!detail::d_isfinite(ru) || !detail::d_isfinite(rv) ||
                        detail::d_abs(ru) > limit || detail::d_abs(rv) > limit) {
                        detail::fail(Error::NonFiniteOutput, "modal", "non-finite modal rotation");
                    }
                    rot_u = ru * 4.0;
                    rot_v = rv * 4.0;
                } else {
                    rot_u = m.c * m.u - m.s * m.v;
                    rot_v = m.s * m.u + m.c * m.v;
                }
                double u_next = flush_denormal(rot_u + m.gain * x);
                double v_next = flush_denormal(rot_v);
                m.u = u_next;
                m.v = v_next;
                sum = flush_denormal(sum + u_next);
            }
            staged_out.vec[f] = sum;
        }

        modes_ = std::move(staged_modes.vec);
        std::memcpy(output, staged_out.vec.data(), bytes);
    }

    void process_block(const std::vector<double>& input, std::vector<double>& output) {
        if (input.size() != output.size()) {
            detail::fail(Error::ShapeMismatch, "input", "input len != output len");
        }
        process_block(input.data(), output.data(), input.size());
    }

    double total_energy_sq() const noexcept {
        detail::ScaledSqAccum acc;
        for (const auto& m : modes_) {
            acc.add_weighted_sq(1.0, m.u);
            acc.add_weighted_sq(1.0, m.v);
        }
        return acc.finish();
    }

private:
    struct CompiledMode {
        double c = 0.0;
        double s = 0.0;
        double r = 0.0;
        double gain = 0.0;
        double u = 0.0;
        double v = 0.0;

        bool operator==(const CompiledMode& o) const noexcept {
            return c == o.c && s == o.s && r == o.r &&
                   gain == o.gain && u == o.u && v == o.v;
        }
    };

    double sample_rate_hz_ = 48000.0;
    std::vector<CompiledMode> modes_;
};

// ================================================================== //
// 4. Granular Cloud Synthesizer                                      //
// ================================================================== //

enum class GrainWindowType {
    Hann = 0,
    Tukey = 1,
    Gaussian = 2
};

struct GrainWindow {
    GrainWindowType type = GrainWindowType::Hann;
    double param = 0.0;

    static GrainWindow Hann() noexcept { return GrainWindow{GrainWindowType::Hann, 0.0}; }
    static GrainWindow Tukey(double alpha) noexcept { return GrainWindow{GrainWindowType::Tukey, alpha}; }
    static GrainWindow Gaussian(double sigma) noexcept { return GrainWindow{GrainWindowType::Gaussian, sigma}; }

    bool operator==(const GrainWindow& o) const noexcept {
        return type == o.type && param == o.param;
    }
    bool operator!=(const GrainWindow& o) const noexcept { return !(*this == o); }

    void validate() const {
        switch (type) {
            case GrainWindowType::Hann:
                return;
            case GrainWindowType::Tukey:
                validate_range("tukey_alpha", param, 0.0, 1.0);
                return;
            case GrainWindowType::Gaussian:
                validate_positive_bounded("gaussian_sigma", param,
                                          MIN_GAUSSIAN_SIGMA, MAX_GAUSSIAN_SIGMA);
                return;
            default:
                detail::fail(Error::OutOfRange, "window", "invalid GrainWindowType");
        }
    }

    bool is_valid() const noexcept {
        switch (type) {
            case GrainWindowType::Hann:
                return true;
            case GrainWindowType::Tukey:
                return detail::d_isfinite(param) && param >= 0.0 && param <= 1.0;
            case GrainWindowType::Gaussian:
                return detail::d_isfinite(param) &&
                       param >= MIN_GAUSSIAN_SIGMA && param <= MAX_GAUSSIAN_SIGMA;
            default:
                return false;
        }
    }

    double eval(double u_raw) const noexcept {
        if (!detail::d_isfinite(u_raw) || !is_valid()) {
            return 0.0;
        }
        double u = detail::d_clamp(u_raw, 0.0, 1.0);
        double w = 0.0;
        double sn = 0.0;
        double cs = 1.0;
        switch (type) {
            case GrainWindowType::Hann:
                detail::d_sincos(detail::SPG_TWO_PI * u, sn, cs);
                w = 0.5 * (1.0 - cs);
                break;
            case GrainWindowType::Tukey: {
                double alpha = param;
                if (alpha <= 0.0) {
                    w = 1.0;
                } else if (u < 0.5 * alpha) {
                    detail::d_sincos(detail::SPG_TWO_PI * u / alpha, sn, cs);
                    w = 0.5 * (1.0 - cs);
                } else if (u <= 1.0 - 0.5 * alpha) {
                    w = 1.0;
                } else {
                    detail::d_sincos(detail::SPG_TWO_PI * (1.0 - u) / alpha, sn, cs);
                    w = 0.5 * (1.0 - cs);
                }
                break;
            }
            case GrainWindowType::Gaussian: {
                double z = (u - 0.5) / param;
                w = detail::d_exp(-0.5 * z * z);
                break;
            }
            default:
                w = 0.0;
                break;
        }
        return detail::flush_coeff(detail::d_clamp(w, 0.0, 1.0));
    }
};

enum class GrainInterpolation {
    Linear = 0,
    CubicHermite = 1
};

struct GranularConfig {
    GrainWindow window = GrainWindow::Hann();
    GrainInterpolation interpolation = GrainInterpolation::CubicHermite;
    double position = 0.5;
    double grain_duration_ms = 40.0;
    double density_hz = 40.0;
    double pitch_ratio = 1.0;
    double position_spray = 0.05;
    double pitch_spray_semitones = 0.0;
    double pan = 0.0;
    double pan_spray = 0.1;
    double gain = 1.0;
    std::size_t max_grains = MAX_GRAINS;
    std::uint64_t seed = 0x5EEDC10D00000001ULL;

    bool operator==(const GranularConfig& o) const noexcept {
        return window == o.window &&
               interpolation == o.interpolation &&
               position == o.position &&
               grain_duration_ms == o.grain_duration_ms &&
               density_hz == o.density_hz &&
               pitch_ratio == o.pitch_ratio &&
               position_spray == o.position_spray &&
               pitch_spray_semitones == o.pitch_spray_semitones &&
               pan == o.pan &&
               pan_spray == o.pan_spray &&
               gain == o.gain &&
               max_grains == o.max_grains &&
               seed == o.seed;
    }
    bool operator!=(const GranularConfig& o) const noexcept { return !(*this == o); }
};

class GranularSynth {
public:
    GranularSynth(double sample_rate_hz, const double* source, std::size_t source_len,
                  const GranularConfig& config = GranularConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)) {
        source_ = validate_and_copy_source(source, source_len);
        auto [dur_samples, canon_cfg] = validate_and_canon_config(sample_rate_hz_, config);
        config_ = canon_cfg;
        grain_duration_samples_ = dur_samples;
        grains_.reserve(config_.max_grains);
        rng_ = detail::SplitMix64(config_.seed);
        spawn_phase_ = 1.0;
    }

    GranularSynth(double sample_rate_hz, const std::vector<double>& source,
                  const GranularConfig& config = GranularConfig{})
        : GranularSynth(sample_rate_hz, source.data(), source.size(), config) {}

    GranularSynth(const GranularSynth&) = default;
    GranularSynth& operator=(const GranularSynth&) = default;
    GranularSynth(GranularSynth&&) noexcept = default;
    GranularSynth& operator=(GranularSynth&&) noexcept = default;
    ~GranularSynth() noexcept {
        detail::secure_zero_vec(source_);
        detail::secure_zero_vec(grains_);
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(config_);
        detail::secure_zero_scalar(grain_duration_samples_);
        detail::secure_zero_scalar(rng_);
        detail::secure_zero_scalar(spawn_phase_);
    }

    bool operator==(const GranularSynth& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               source_ == o.source_ &&
               config_ == o.config_ &&
               grain_duration_samples_ == o.grain_duration_samples_ &&
               grains_ == o.grains_ &&
               rng_ == o.rng_ &&
               spawn_phase_ == o.spawn_phase_;
    }
    bool operator!=(const GranularSynth& o) const noexcept { return !(*this == o); }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t source_len() const noexcept { return source_.size(); }
    std::size_t active_grain_count() const noexcept { return grains_.size(); }
    const GranularConfig& config() const noexcept { return config_; }

    void set_source(const double* source, std::size_t source_len) {
        std::vector<double> clean = validate_and_copy_source(source, source_len);
        detail::secure_zero_vec(source_);
        source_ = std::move(clean);
        grains_.clear();
    }

    void set_source(const std::vector<double>& source) {
        set_source(source.data(), source.size());
    }

    void set_config(const GranularConfig& config) {
        auto [dur_samples, canon_cfg] = validate_and_canon_config(sample_rate_hz_, config);
        config_ = canon_cfg;
        grain_duration_samples_ = dur_samples;
        if (grains_.size() > config_.max_grains) {
            grains_.resize(config_.max_grains);
        }
    }

    void reset() noexcept {
        detail::secure_zero_vec(grains_);
        grains_.clear();
        rng_ = detail::SplitMix64(config_.seed);
        spawn_phase_ = 1.0;
    }

    void trigger_grain(double position, double pitch_ratio, double pan, double gain) {
        validate_range("position", position, 0.0, 1.0);
        validate_positive_bounded("pitch_ratio", pitch_ratio, MIN_PITCH_RATIO, MAX_PITCH_RATIO);
        validate_range("pan", pan, -1.0, 1.0);
        validate_range("gain", gain, 0.0, MAX_GRAIN_GAIN);
        if (grains_.size() >= config_.max_grains) {
            detail::fail(Error::LimitExceeded, "MAX_GRAINS", "active grain limit reached");
        }
        double read_pos = position * static_cast<double>(source_.empty() ? 0u : (source_.size() - 1u));
        auto [lg, rg] = equal_power_pan(pan, gain);
        grains_.push_back(ActiveGrain{
            read_pos, pitch_ratio, 0u, grain_duration_samples_, lg, rg
        });
    }

    void render_block(double* left, double* right, std::size_t num_frames) {
        detail::validate_block_frames(num_frames);
        if (num_frames == 0u) return;
        if (left == nullptr || right == nullptr) {
            detail::fail(Error::NullPointer, "channels", "null stereo output pointer");
        }
        std::size_t frame_bytes = 0u;
        if (!detail::checked_mul(num_frames, sizeof(double), frame_bytes)) {
            detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
        }
        if (detail::buffers_overlap(left, frame_bytes, right, frame_bytes)) {
            detail::fail(Error::ShapeMismatch, "channels", "left and right buffers overlap");
        }

        detail::ScopedZeroVec<ActiveGrain> staged_grains;
        staged_grains.vec = grains_;
        detail::SplitMix64 rng = rng_;
        double spawn_phase = spawn_phase_;
        detail::ScopedZeroVec<double> out_l(num_frames);
        detail::ScopedZeroVec<double> out_r(num_frames);
        detail::ScopedZeroVec<GrainContrib> contribs;
        contribs.vec.reserve(config_.max_grains);

        double phase_inc = config_.density_hz / sample_rate_hz_;
        std::size_t src_len = source_.size();

        for (std::size_t f = 0u; f < num_frames; ++f) {
            if (config_.density_hz > 0.0) {
                spawn_phase += phase_inc;
                std::size_t spawned = 0u;
                while (spawn_phase >= 1.0 && spawned < config_.max_grains) {
                    spawn_phase -= 1.0;
                    spawned += 1u;
                    if (staged_grains.vec.size() < config_.max_grains) {
                        staged_grains.vec.push_back(
                            spawn_grain_from_rng(config_, src_len, grain_duration_samples_, rng));
                    } else {
                        spawn_phase = detail::d_fract(spawn_phase);
                        break;
                    }
                }
                if (spawn_phase >= 1.0) {
                    spawn_phase = detail::d_fract(spawn_phase);
                }
            }

            contribs.vec.clear();
            double window_sum = 0.0;
            bool any_extreme = false;

            for (auto& g : staged_grains.vec) {
                double u = (g.duration_samples > 1u)
                    ? (static_cast<double>(g.age) / static_cast<double>(g.duration_samples - 1u))
                    : 0.5;
                double w = config_.window.eval(u);
                if (w > 0.0) {
                    double s = read_source_interpolated(source_, g.read_pos, config_.interpolation);
                    window_sum += w;
                    if (detail::d_abs(s) > 1.0e290) any_extreme = true;
                    contribs.vec.push_back(GrainContrib{w, s, g.left_gain, g.right_gain});
                }
                g.age += 1u;
                g.read_pos += g.pitch_ratio;
            }

            std::size_t keep = 0u;
            for (std::size_t i = 0u; i < staged_grains.vec.size(); ++i) {
                if (staged_grains.vec[i].age < staged_grains.vec[i].duration_samples) {
                    staged_grains.vec[keep++] = staged_grains.vec[i];
                }
            }
            staged_grains.vec.resize(keep);

            double norm = (window_sum > 1.0) ? window_sum : 1.0;
            double sum_l = 0.0;
            double sum_r = 0.0;
            if (any_extreme) {
                double sl_scaled = 0.0;
                double sr_scaled = 0.0;
                double abs_wl = 0.0;
                double abs_wr = 0.0;
                for (const auto& c : contribs.vec) {
                    double weight = c.w / norm;
                    double wl = weight * c.lg;
                    double wr = weight * c.rg;
                    abs_wl += detail::d_abs(wl);
                    abs_wr += detail::d_abs(wr);
                    sl_scaled += wl * (c.s * 0.25);
                    sr_scaled += wr * (c.s * 0.25);
                }
                sum_l = scale_back_extreme(sl_scaled, abs_wl);
                sum_r = scale_back_extreme(sr_scaled, abs_wr);
            } else {
                for (const auto& c : contribs.vec) {
                    double weight = c.w / norm;
                    sum_l = flush_denormal(sum_l + (weight * c.lg) * c.s);
                    sum_r = flush_denormal(sum_r + (weight * c.rg) * c.s);
                }
            }
            out_l.vec[f] = sum_l;
            out_r.vec[f] = sum_r;
        }

        grains_ = std::move(staged_grains.vec);
        rng_ = rng;
        spawn_phase_ = spawn_phase;
        std::memcpy(left, out_l.vec.data(), frame_bytes);
        std::memcpy(right, out_r.vec.data(), frame_bytes);
    }

    void render_block(std::vector<double>& left, std::vector<double>& right) {
        if (left.size() != right.size()) {
            detail::fail(Error::ShapeMismatch, "channels", "left len != right len");
        }
        render_block(left.data(), right.data(), left.size());
    }

    void render_stereo(double* const* channels, std::size_t num_channels, std::size_t num_frames) {
        if (channels == nullptr) {
            detail::fail(Error::NullPointer, "channels", "channels pointer array is null");
        }
        if (num_channels != 2u) {
            detail::fail(Error::ShapeMismatch, "channels", "expected 2 stereo channels");
        }
        detail::validate_block_frames(num_frames);
        if (channels[0] == nullptr || channels[1] == nullptr) {
            detail::fail(Error::NullPointer, "channels", "null stereo channel pointer");
        }
        std::size_t frame_bytes = 0u;
        if (!detail::checked_mul(num_frames, sizeof(double), frame_bytes)) {
            detail::fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
        }
        if (detail::buffers_overlap(channels[0], frame_bytes, channels[1], frame_bytes)) {
            detail::fail(Error::ShapeMismatch, "channels", "left and right buffers overlap");
        }
        render_block(channels[0], channels[1], num_frames);
    }

    void render_stereo(std::vector<std::vector<double>>& channels) {
        if (channels.size() != 2u) {
            detail::fail(Error::ShapeMismatch, "channels", "expected 2 stereo channels");
        }
        render_block(channels[0], channels[1]);
    }

private:
    struct ActiveGrain {
        double read_pos = 0.0;
        double pitch_ratio = 1.0;
        std::size_t age = 0u;
        std::size_t duration_samples = 1u;
        double left_gain = 0.0;
        double right_gain = 0.0;

        bool operator==(const ActiveGrain& o) const noexcept {
            return read_pos == o.read_pos &&
                   pitch_ratio == o.pitch_ratio &&
                   age == o.age &&
                   duration_samples == o.duration_samples &&
                   left_gain == o.left_gain &&
                   right_gain == o.right_gain;
        }
    };

    struct GrainContrib {
        double w = 0.0;
        double s = 0.0;
        double lg = 0.0;
        double rg = 0.0;
    };

    static std::vector<double> validate_and_copy_source(const double* source, std::size_t len) {
        if (len == 0u) {
            detail::fail(Error::ZeroDimension, "source", "source must not be empty");
        }
        if (len > MAX_SOURCE_SAMPLES) {
            detail::fail(Error::LimitExceeded, "MAX_SOURCE_SAMPLES", "MAX_SOURCE_SAMPLES exceeded");
        }
        detail::validate_slice_finite("source", source, len);
        std::vector<double> clean(len, 0.0);
        for (std::size_t i = 0u; i < len; ++i) {
            clean[i] = detail::flush_coeff(source[i]);
        }
        return clean;
    }

    static std::pair<std::size_t, GranularConfig> validate_and_canon_config(
        double sample_rate_hz, const GranularConfig& cfg) {
        cfg.window.validate();
        if (cfg.interpolation != GrainInterpolation::Linear &&
            cfg.interpolation != GrainInterpolation::CubicHermite) {
            detail::fail(Error::OutOfRange, "interpolation", "invalid GrainInterpolation");
        }
        validate_range("position", cfg.position, 0.0, 1.0);
        validate_positive_bounded("grain_duration_ms", cfg.grain_duration_ms,
                                  MIN_GRAIN_DURATION_MS, MAX_GRAIN_DURATION_MS);
        validate_range("density_hz", cfg.density_hz, 0.0, MAX_GRAIN_DENSITY_HZ);
        validate_positive_bounded("pitch_ratio", cfg.pitch_ratio,
                                  MIN_PITCH_RATIO, MAX_PITCH_RATIO);
        validate_range("position_spray", cfg.position_spray, 0.0, 1.0);
        validate_range("pitch_spray_semitones", cfg.pitch_spray_semitones,
                       0.0, MAX_PITCH_SPRAY_SEMITONES);
        validate_range("pan", cfg.pan, -1.0, 1.0);
        validate_range("pan_spray", cfg.pan_spray, 0.0, 1.0);
        validate_range("gain", cfg.gain, 0.0, MAX_GRAIN_GAIN);
        if (cfg.max_grains == 0u) {
            detail::fail(Error::ZeroDimension, "max_grains", "max_grains must be >= 1");
        }
        if (cfg.max_grains > MAX_GRAINS) {
            detail::fail(Error::LimitExceeded, "MAX_GRAINS", "MAX_GRAINS exceeded");
        }

        double raw_dur = detail::d_round((cfg.grain_duration_ms * 0.001) * sample_rate_hz);
        std::size_t dur = 0u;
        if (!detail::size_from_nonneg_double(raw_dur, dur)) {
            detail::fail(Error::CheckedOverflow, "grain_duration_samples", "duration overflow");
        }
        dur = std::max<std::size_t>(dur, 1u);

        GranularConfig canon = cfg;
        canon.window.param = (cfg.window.type == GrainWindowType::Hann)
            ? 0.0
            : detail::d_canon_zero(cfg.window.param);
        canon.position = detail::d_canon_zero(cfg.position);
        canon.density_hz = detail::d_canon_zero(cfg.density_hz);
        canon.position_spray = detail::d_canon_zero(cfg.position_spray);
        canon.pitch_spray_semitones = detail::d_canon_zero(cfg.pitch_spray_semitones);
        canon.pan = detail::d_canon_zero(cfg.pan);
        canon.pan_spray = detail::d_canon_zero(cfg.pan_spray);
        canon.gain = detail::d_canon_zero(cfg.gain);
        return {dur, canon};
    }

    static std::pair<double, double> equal_power_pan(double pan, double gain) noexcept {
        double theta = (detail::d_clamp(pan, -1.0, 1.0) + 1.0) * 0.25 * detail::SPG_PI;
        double sn = 0.0;
        double cs = 1.0;
        detail::d_sincos(theta, sn, cs);
        return {detail::flush_coeff(gain * cs), detail::flush_coeff(gain * sn)};
    }

    static ActiveGrain spawn_grain_from_rng(const GranularConfig& cfg, std::size_t source_len,
                                            std::size_t duration_samples,
                                            detail::SplitMix64& rng) noexcept {
        double norm_pos = detail::d_clamp(
            cfg.position + rng.next_bipolar() * cfg.position_spray, 0.0, 1.0);
        double max_idx = static_cast<double>(source_len > 0u ? (source_len - 1u) : 0u);
        double read_pos = norm_pos * max_idx;
        double pitch_st = rng.next_bipolar() * cfg.pitch_spray_semitones;
        double grain_pitch = detail::d_clamp(
            cfg.pitch_ratio * detail::d_pow_pos(2.0, pitch_st / 12.0),
            MIN_PITCH_RATIO * 0.25, MAX_PITCH_RATIO * 4.0);
        double grain_pan = detail::d_clamp(
            cfg.pan + rng.next_bipolar() * cfg.pan_spray, -1.0, 1.0);
        auto [lg, rg] = equal_power_pan(grain_pan, cfg.gain);
        return ActiveGrain{read_pos, grain_pitch, 0u, duration_samples, lg, rg};
    }

    static double read_source_interpolated(const std::vector<double>& source, double pos,
                                           GrainInterpolation interp) {
        std::size_t last = source.size() - 1u;
        if (last == 0u) return flush_denormal(source[0]);
        double clamped = detail::d_clamp(pos, 0.0, static_cast<double>(last));
        std::size_t idx = static_cast<std::size_t>(detail::d_floor(clamped));
        double frac = clamped - static_cast<double>(idx);
        if (frac == 0.0) return flush_denormal(source[idx]);
        std::size_t idx_p1 = std::min(idx + 1u, last);
        if (interp == GrainInterpolation::Linear) {
            return detail::convex_mix(source[idx], source[idx_p1], frac);
        }
        std::size_t idx_m1 = (idx > 0u) ? (idx - 1u) : 0u;
        std::size_t idx_p2 = std::min(idx + 2u, last);
        return detail::hermite_interp(source[idx_m1], source[idx], source[idx_p1], source[idx_p2], frac);
    }

    static double scale_back_extreme(double scaled, double abs_w) {
        if (!detail::d_isfinite(scaled)) {
            detail::fail(Error::NonFiniteOutput, "granular", "non-finite scaled grain sum");
        }
        double quarter_max = DBL_MAX * 0.25;
        if (detail::d_abs(scaled) > quarter_max) {
            if (abs_w <= 1.0 + 1.0e-12) {
                return flush_denormal(scaled >= 0.0 ? DBL_MAX : -DBL_MAX);
            }
            detail::fail(Error::NonFiniteOutput, "granular", "grain sum overflow");
        }
        return flush_denormal(scaled * 4.0);
    }

    double sample_rate_hz_ = 48000.0;
    std::vector<double> source_;
    GranularConfig config_;
    std::size_t grain_duration_samples_ = 1u;
    std::vector<ActiveGrain> grains_;
    detail::SplitMix64 rng_;
    double spawn_phase_ = 1.0;
};

// ================================================================== //
// Compile-Time Nothrow Move Guarantees                               //
// ================================================================== //

static_assert(std::is_nothrow_move_constructible_v<KarplusStrongString>,
              "KarplusStrongString must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<KarplusStrongString>,
              "KarplusStrongString must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<BidirectionalWaveguide>,
              "BidirectionalWaveguide must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<BidirectionalWaveguide>,
              "BidirectionalWaveguide must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<ModalResonator>,
              "ModalResonator must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<ModalResonator>,
              "ModalResonator must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<GranularSynth>,
              "GranularSynth must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<GranularSynth>,
              "GranularSynth must be nothrow move-assignable");

} // namespace synth_physical_granular
} // namespace ca

#endif // CA_SYNTH_PHYSICAL_GRANULAR_HPP

// indian_wind_bowed_reed.hpp — IND03 Indian Wind, Bowed, and Free-Reed Physical
// Instrument Models (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::indian_wind_bowed_reed`, matching the Rust
// `indian-wind-bowed-reed` (`IND03`) and C `indian-wind-bowed-reed` contracts:
// - Bansuri (`Bansuri`, `BansuriConfig`)
// - Shehnai (`Shehnai`, `ShehnaiConfig`)
// - Harmonium (`Harmonium`, `HarmoniumConfig`, `DroneStop`, `TuningSystem`, `ReedBankMode`)
// - Sarangi (`Sarangi`, `SarangiConfig`, `TarafStringConfig`)
// - Shared waveguide, passive filter, formant bank, and expression primitives
//
// Hardened for Zero-CVE & Family-1:
// - Direct <cfloat>, <cstddef>, <cstdint> includes; zero <cmath>, zero regex, zero recursion.
// - Pre-flight pointer, count, capacity, enum domain, and uintptr_t overlap checks
//   BEFORE indexing buffers or mutating state.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization;
//   positive validators reject subnormals `< 1.0e-30`.
// - Checked std::size_t math (CWE-190), <= FLT_MAX narrowing helper (CWE-681).
// - Rule-of-5 (`= default` copy and `noexcept` move) paired with `noexcept`
//   destructors that volatile-zero (`volatile unsigned char*`) all stateful
//   audio, bore, delay-line, voice, and sympathetic-string buffers.
#ifndef CA_INDIAN_WIND_BOWED_REED_HPP
#define CA_INDIAN_WIND_BOWED_REED_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace indian_wind_bowed_reed {

// ================================================================== //
// IND03 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr double MIN_SAMPLE_RATE_HZ  = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ  = 384000.0;
inline constexpr double MIN_FREQ_HZ         = 20.0;
inline constexpr double MAX_FREQ_HZ         = 20000.0;
inline constexpr std::size_t MAX_TARAF_STRINGS   = 36u;
inline constexpr std::size_t MAX_VOICES          = 32u;
inline constexpr std::size_t MAX_BLOCK_SAMPLES   = 4096u;
inline constexpr std::size_t MAX_FORMANTS        = 16u;
inline constexpr std::size_t MAX_MAIN_STRINGS    = 3u;
inline constexpr std::size_t MAX_DRONE_STOPS     = 4u;
inline constexpr std::size_t MAX_DELAY_SAMPLES   = 24576u;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;
inline constexpr double MAX_POLE_RADIUS     = 0.9999;
inline constexpr double MAX_BRIDGE_COUPLING = 0.98;
inline constexpr double MAX_MEEND_CENTS     = 2400.0;
inline constexpr double MAX_ORNAMENT_CENTS  = 600.0;
inline constexpr double MAX_GLIDE_SECONDS   = 10.0;
inline constexpr double MAX_DETUNE_CENTS    = 50.0;

inline constexpr std::array<double, 22> SHRUTI_22_RATIOS = {{
    1.0,
    256.0 / 243.0,
    16.0 / 15.0,
    10.0 / 9.0,
    9.0 / 8.0,
    32.0 / 27.0,
    6.0 / 5.0,
    5.0 / 4.0,
    81.0 / 64.0,
    4.0 / 3.0,
    27.0 / 20.0,
    45.0 / 32.0,
    729.0 / 512.0,
    3.0 / 2.0,
    128.0 / 81.0,
    8.0 / 5.0,
    5.0 / 3.0,
    27.0 / 16.0,
    16.0 / 9.0,
    9.0 / 5.0,
    15.0 / 8.0,
    243.0 / 128.0
}};

// ================================================================== //
// Error Taxonomy                                                     //
// ================================================================== //

enum class Error {
    NonFiniteInput,
    SubnormalInput,
    ZeroDivision,
    OutOfRange,
    LimitExceeded,
    InvalidVoiceIndex,
    InvalidConfiguration,
    NonFiniteOutput,
    NullPointer,
    CheckedOverflow,
    BufferOverlap
};

class InstrumentError : public std::exception {
public:
    explicit InstrumentError(Error code, const char* field = "",
                             const char* msg = "indian_wind_bowed_reed error") noexcept
        : code_(code), field_(field ? field : ""), msg_(msg ? msg : "indian_wind_bowed_reed error") {}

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

inline constexpr double IND_PI        = 3.14159265358979323846264338327950288;
inline constexpr double IND_TWO_PI    = 6.28318530717958647692528676655900577;
inline constexpr double IND_PIO2      = 1.57079632679489661923132169163975144;
inline constexpr double IND_PIO6      = 0.52359877559829887307710723054658381;
inline constexpr double IND_INV_PIO2  = 0.63661977236758134307553505349005745;
inline constexpr double IND_LN2       = 0.69314718055994530941723212145817657;
inline constexpr double IND_SQRT3     = 1.73205080756887729352744634150587237;
inline constexpr double IND_TAN_PI_12 = 0.26794919243112270647255365849412763;

[[noreturn]] inline void fail(Error e, const char* field, const char* msg) {
    throw InstrumentError(e, field, msg);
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

inline bool ranges_overlap(const void* a, std::size_t a_bytes,
                           const void* b, std::size_t b_bytes) noexcept {
    std::uintptr_t pa = reinterpret_cast<std::uintptr_t>(a);
    std::uintptr_t pb = reinterpret_cast<std::uintptr_t>(b);
    if (a_bytes == 0u || b_bytes == 0u) return false;
    if (pa <= pb) return (pb - pa) < a_bytes;
    return (pa - pb) < b_bytes;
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
    secure_zero_bytes(&val, sizeof(T));
}

template <typename T>
inline void secure_zero_vec_raw(std::vector<T>& v) noexcept {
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

inline double d_fract(double x) noexcept {
    if (!d_isfinite(x)) return 0.0;
    return x - d_floor(x);
}

inline double d_sqrt(double x) noexcept {
    if (x <= 0.0 || !d_isfinite(x)) return 0.0;
    double scaled = x;
    double factor = 1.0;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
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
    if (r > IND_PIO2) { r -= IND_PIO2; q += 1; }
    else if (r < -IND_PIO2) { r += IND_PIO2; q -= 1; }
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
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    return s;
}

inline double d_cos(double x) noexcept {
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    return c;
}

inline double d_atan_pos(double z) noexcept {
    if (z == 0.0) return 0.0;
    bool inverted = false;
    double add = 0.0;
    if (z > 1.0) {
        z = 1.0 / z;
        inverted = true;
    }
    if (z > IND_TAN_PI_12) {
        z = (z * IND_SQRT3 - 1.0) / (IND_SQRT3 + z);
        add = IND_PIO6;
    }
    double z2 = z * z;
    double p = -1.0 / 23.0;
    p = (1.0 / 21.0) + z2 * p;
    p = -(1.0 / 19.0) + z2 * p;
    p = (1.0 / 17.0) + z2 * p;
    p = -(1.0 / 15.0) + z2 * p;
    p = (1.0 / 13.0) + z2 * p;
    p = -(1.0 / 11.0) + z2 * p;
    p = (1.0 / 9.0) + z2 * p;
    p = -(1.0 / 7.0) + z2 * p;
    p = (1.0 / 5.0) + z2 * p;
    p = -(1.0 / 3.0) + z2 * p;
    p = 1.0 + z2 * p;
    double val = add + z * p;
    return inverted ? (IND_PIO2 - val) : val;
}

inline double d_atan2(double y, double x) noexcept {
    if (!d_isfinite(y) || !d_isfinite(x)) return 0.0;
    if (x > 0.0) {
        if (y == 0.0) return 0.0;
        return y >= 0.0 ? d_atan_pos(y / x) : -d_atan_pos(-y / x);
    }
    if (x < 0.0) {
        if (y == 0.0) return IND_PI;
        double a = y >= 0.0 ? d_atan_pos(y / (-x)) : -d_atan_pos((-y) / (-x));
        return y >= 0.0 ? (IND_PI - a) : (-IND_PI - a);
    }
    if (y > 0.0) return IND_PIO2;
    if (y < 0.0) return -IND_PIO2;
    return 0.0;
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

inline double d_ln_norm(double x, int& k_out) noexcept {
    constexpr double SQRT_HALF = 0.70710678118654752440;
    constexpr double SQRT_TWO  = 1.41421356237309504880;
    double m = x;
    int k = 0;
    while (m < SQRT_HALF) { m *= 2.0; --k; }
    while (m >= SQRT_TWO) { m *= 0.5; ++k; }
    double u = (m - 1.0) / (m + 1.0);
    double u2 = u * u;
    double term = u, sum = 0.0;
    for (int i = 0; i < 16; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    k_out = k;
    return 2.0 * sum;
}

inline double d_log2(double x) noexcept {
    if (!d_isfinite(x) || x <= 0.0) return 0.0;
    if (x == 1.0) return 0.0;
    int k = 0;
    double ln_m = d_ln_norm(x, k);
    return static_cast<double>(k) + ln_m / IND_LN2;
}

inline double d_pow2(double exponent) noexcept {
    if (!d_isfinite(exponent)) return 0.0;
    if (exponent == 0.0) return 1.0;
    if (exponent < -1022.0) return 0.0;
    if (exponent > 1023.0) return DBL_MAX;
    double kf = d_round(exponent);
    int k = static_cast<int>(kf);
    double frac = exponent - kf;
    return pow2i(k) * d_exp(frac * IND_LN2);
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

} // namespace detail

// ================================================================== //
// Public Validation & Numeric Hygiene Helpers                        //
// ================================================================== //

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite DSP output");
    }
    return detail::flush_unchecked(x);
}

inline double validate_finite(const char* field, double value) {
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, field, "non-finite input");
    }
    return value;
}

inline double validate_positive_finite(const char* field, double value) {
    validate_finite(field, value);
    if (value <= 0.0) {
        detail::fail(Error::OutOfRange, field, "must be strictly positive");
    }
    if (value < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::SubnormalInput, field, "subnormal positive input");
    }
    return value;
}

inline double validate_positive_range_finite(const char* field, double value,
                                             double min_val, double max_val) {
    validate_positive_finite(field, value);
    if (value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return value;
}

inline double validate_range_finite(const char* field, double value,
                                    double min_val, double max_val) {
    validate_finite(field, value);
    if (value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    double canon = detail::flush_unchecked(value);
    if (canon < min_val || canon > max_val) {
        detail::fail(Error::SubnormalInput, field, "subnormal input below range min");
    }
    return canon;
}

inline double validate_sample_rate(double sample_rate_hz) {
    validate_finite("sample_rate_hz", sample_rate_hz);
    if (sample_rate_hz == 0.0) {
        detail::fail(Error::ZeroDivision, "sample_rate_hz", "sample_rate_hz must be non-zero");
    }
    if (sample_rate_hz > 0.0 && sample_rate_hz < SUBNORMAL_THRESHOLD) {
        detail::fail(Error::SubnormalInput, "sample_rate_hz", "subnormal sample_rate_hz");
    }
    if (sample_rate_hz < MIN_SAMPLE_RATE_HZ || sample_rate_hz > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::OutOfRange, "sample_rate_hz", "sample_rate_hz out of range");
    }
    return detail::flush_unchecked(sample_rate_hz);
}

inline double max_derived_freq_hz(double sample_rate_hz) noexcept {
    return detail::d_min(sample_rate_hz * 0.45, MAX_FREQ_HZ);
}

inline double validate_frequency_hz(const char* field, double freq_hz, double sample_rate_hz) {
    double sr = validate_sample_rate(sample_rate_hz);
    double upper = max_derived_freq_hz(sr);
    return validate_positive_range_finite(field, freq_hz, MIN_FREQ_HZ, upper);
}

inline double clamp_derived_freq_hz(double freq_hz, double sample_rate_hz) {
    double sr = validate_sample_rate(sample_rate_hz);
    double f = validate_finite("freq_hz", freq_hz);
    double upper = detail::d_max(max_derived_freq_hz(sr), MIN_FREQ_HZ);
    return detail::d_clamp(f, MIN_FREQ_HZ, upper);
}

inline void validate_block_len(std::size_t len) {
    if (len > MAX_BLOCK_SAMPLES) {
        detail::fail(Error::LimitExceeded, "MAX_BLOCK_SAMPLES", "block length exceeded");
    }
}

inline double validate_pole_radius(const char* field, double pole) {
    double p = validate_finite(field, pole);
    double ap = detail::d_abs(p);
    if (ap >= 1.0 || ap > MAX_POLE_RADIUS) {
        detail::fail(Error::OutOfRange, field, "pole radius magnitude must be < 1");
    }
    return detail::flush_unchecked(p);
}

inline double validate_bridge_coupling(const char* field, double k) {
    double v = validate_finite(field, k);
    double ak = detail::d_abs(v);
    if (ak >= 1.0 || ak > MAX_BRIDGE_COUPLING) {
        detail::fail(Error::OutOfRange, field, "bridge coupling magnitude must be < 1");
    }
    return detail::flush_unchecked(v);
}

inline double cents_to_ratio(double cents) {
    double c = validate_range_finite("cents", cents, -12000.0, 12000.0);
    double ratio = detail::d_pow2(c / 1200.0);
    if (!detail::d_isfinite(ratio)) {
        detail::fail(Error::NonFiniteOutput, "cents_to_ratio", "non-finite ratio");
    }
    return ratio;
}

inline double safe_soft_clip(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite input to soft clip");
    }
    double y = detail::d_tanh(x);
    if (!detail::d_isfinite(y)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite output from soft clip");
    }
    return detail::flush_unchecked(y);
}

inline float narrow_f32(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "value", "non-finite double input");
    }
    if (detail::d_abs(x) > static_cast<double>(FLT_MAX)) {
        detail::fail(Error::OutOfRange, "value", "exceeds FLT_MAX");
    }
    float f = static_cast<float>(x);
    if (!detail::f_isfinite(f)) {
        detail::fail(Error::NonFiniteOutput, "value", "non-finite float narrowing");
    }
    if (f == 0.0f || detail::f_abs(f) < FLT_MIN) {
        return 0.0f;
    }
    return f;
}

// ================================================================== //
// Shared Physical, Filter, Formant & Expression Primitives           //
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
        z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
        return z ^ (z >> 31);
    }

    double next_unit_f64() noexcept {
        return static_cast<double>(next_u64() >> 11) / 9007199254740992.0;
    }

    double next_bipolar_f64() noexcept {
        return detail::flush_unchecked(next_unit_f64() * 2.0 - 1.0);
    }

    bool operator==(const SplitMix64& other) const noexcept {
        return state_ == other.state_;
    }

private:
    std::uint64_t state_ = 0u;
};

class WaveguideDelay {
public:
    WaveguideDelay() noexcept = default;
    explicit WaveguideDelay(std::size_t max_delay_samples)
        : write_idx_(0u), max_delay_(max_delay_samples) {
        if (max_delay_samples == 0u) {
            detail::fail(Error::OutOfRange, "max_delay_samples", "must be >= 1");
        }
        if (max_delay_samples > MAX_DELAY_SAMPLES) {
            detail::fail(Error::LimitExceeded, "MAX_DELAY_SAMPLES", "delay length exceeded");
        }
        std::size_t len = 0u;
        if (!detail::checked_add(max_delay_samples, 4u, len)) {
            detail::fail(Error::CheckedOverflow, "delay_len", "delay length overflow");
        }
        buffer_.assign(len, 0.0);
    }

    WaveguideDelay(const WaveguideDelay&) = default;
    WaveguideDelay& operator=(const WaveguideDelay&) = default;
    WaveguideDelay(WaveguideDelay&&) noexcept = default;
    WaveguideDelay& operator=(WaveguideDelay&&) noexcept = default;
    ~WaveguideDelay() noexcept {
        detail::secure_zero_vec_raw(buffer_);
        detail::secure_zero_scalar(write_idx_);
        detail::secure_zero_scalar(max_delay_);
    }

    std::size_t max_delay() const noexcept { return max_delay_; }

    void reset() noexcept {
        std::fill(buffer_.begin(), buffer_.end(), 0.0);
        write_idx_ = 0u;
    }

    double read_fractional(double delay_samples) const {
        if (!detail::d_isfinite(delay_samples)) {
            detail::fail(Error::NonFiniteOutput, "delay_samples", "non-finite delay");
        }
        if (buffer_.empty()) {
            detail::fail(Error::InvalidConfiguration, "buffer", "uninitialized delay line");
        }
        double upper = static_cast<double>(max_delay_);
        double clamped = detail::d_clamp(delay_samples, 1.0, upper);
        std::size_t int_part = static_cast<std::size_t>(detail::d_floor(clamped));
        double frac = clamped - static_cast<double>(int_part);
        std::size_t len = buffer_.size();
        std::size_t idx0 = (write_idx_ + len - int_part) % len;
        std::size_t idx1 = (idx0 == 0u) ? (len - 1u) : (idx0 - 1u);
        double s0 = buffer_[idx0];
        double s1 = buffer_[idx1];
        double out = s0 + frac * (s1 - s0);
        if (!detail::d_isfinite(out)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite interpolated sample");
        }
        return detail::flush_unchecked(out);
    }

    void push(double sample) {
        if (!detail::d_isfinite(sample)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite push sample");
        }
        if (buffer_.empty()) {
            detail::fail(Error::InvalidConfiguration, "buffer", "uninitialized delay line");
        }
        buffer_[write_idx_] = detail::flush_unchecked(sample);
        write_idx_ = (write_idx_ + 1u) % buffer_.size();
    }

    bool operator==(const WaveguideDelay& other) const noexcept {
        return write_idx_ == other.write_idx_ &&
               max_delay_ == other.max_delay_ &&
               buffer_ == other.buffer_;
    }

private:
    std::vector<double> buffer_;
    std::size_t write_idx_ = 0u;
    std::size_t max_delay_ = 0u;
};

class OnePoleLoss {
public:
    OnePoleLoss() noexcept = default;
    explicit OnePoleLoss(double g) {
        double vg = validate_pole_radius("damping", g);
        if (vg < 0.0) {
            detail::fail(Error::OutOfRange, "damping", "must be >= 0.0");
        }
        g_ = vg;
        state_ = 0.0;
    }

    OnePoleLoss(const OnePoleLoss&) noexcept = default;
    OnePoleLoss& operator=(const OnePoleLoss&) noexcept = default;
    OnePoleLoss(OnePoleLoss&&) noexcept = default;
    OnePoleLoss& operator=(OnePoleLoss&&) noexcept = default;
    ~OnePoleLoss() noexcept {
        detail::secure_zero_scalar(g_);
        detail::secure_zero_scalar(state_);
    }

    void set_damping(double g) {
        double vg = validate_pole_radius("damping", g);
        if (vg < 0.0) {
            detail::fail(Error::OutOfRange, "damping", "must be >= 0.0");
        }
        g_ = vg;
    }

    void reset() noexcept { state_ = 0.0; }

    double process(double x) {
        double g = validate_pole_radius("damping", g_);
        if (g < 0.0) {
            detail::fail(Error::OutOfRange, "damping", "must be >= 0.0");
        }
        if (!detail::d_isfinite(state_)) {
            detail::fail(Error::NonFiniteInput, "state", "non-finite filter state");
        }
        if (!detail::d_isfinite(x)) {
            detail::fail(Error::NonFiniteInput, "sample", "non-finite input");
        }
        double next = (1.0 - g) * x + g * state_;
        if (!detail::d_isfinite(next)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite state");
        }
        double clean = detail::flush_unchecked(next);
        state_ = clean;
        return clean;
    }

    bool operator==(const OnePoleLoss& other) const noexcept {
        return g_ == other.g_ && state_ == other.state_;
    }

private:
    double g_ = 0.0;
    double state_ = 0.0;
};

class DcBlocker {
public:
    DcBlocker() noexcept = default;
    explicit DcBlocker(double r) {
        double vr = validate_range_finite("dc_blocker_pole", r, 0.95, MAX_POLE_RADIUS);
        r_ = vr;
        gain_ = 0.5 * (1.0 + vr);
        x_prev_ = 0.0;
        y_prev_ = 0.0;
    }

    DcBlocker(const DcBlocker&) noexcept = default;
    DcBlocker& operator=(const DcBlocker&) noexcept = default;
    DcBlocker(DcBlocker&&) noexcept = default;
    DcBlocker& operator=(DcBlocker&&) noexcept = default;
    ~DcBlocker() noexcept {
        detail::secure_zero_scalar(r_);
        detail::secure_zero_scalar(gain_);
        detail::secure_zero_scalar(x_prev_);
        detail::secure_zero_scalar(y_prev_);
    }

    void reset() noexcept {
        x_prev_ = 0.0;
        y_prev_ = 0.0;
    }

    double process(double x) {
        double vr = validate_range_finite("dc_blocker_pole", r_, 0.95, MAX_POLE_RADIUS);
        double vg = validate_positive_range_finite("dc_blocker_gain", gain_, 0.97, 1.0);
        if (!detail::d_isfinite(x_prev_) || !detail::d_isfinite(y_prev_)) {
            detail::fail(Error::NonFiniteInput, "state", "non-finite filter state");
        }
        if (!detail::d_isfinite(x)) {
            detail::fail(Error::NonFiniteInput, "sample", "non-finite input");
        }
        double y = vg * (x - x_prev_) + vr * y_prev_;
        if (!detail::d_isfinite(y)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite output");
        }
        x_prev_ = detail::flush_unchecked(x);
        y_prev_ = detail::flush_unchecked(y);
        return y_prev_;
    }

    bool operator==(const DcBlocker& other) const noexcept {
        return r_ == other.r_ && gain_ == other.gain_ &&
               x_prev_ == other.x_prev_ && y_prev_ == other.y_prev_;
    }

private:
    double r_ = 0.995;
    double gain_ = 0.9975;
    double x_prev_ = 0.0;
    double y_prev_ = 0.0;
};

struct FormantSpec {
    double freq_hz = 500.0;
    double bandwidth_hz = 100.0;
    double gain = 1.0;

    FormantSpec validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        double f = validate_frequency_hz("formant.freq_hz", freq_hz, sr);
        double bw_upper = detail::d_min(sr * 0.40, 10000.0);
        double bw = validate_positive_range_finite("formant.bandwidth_hz", bandwidth_hz, 5.0, bw_upper);
        double g = validate_range_finite("formant.gain", gain, 0.0, 4.0);
        return FormantSpec{f, bw, g};
    }

    bool operator==(const FormantSpec& other) const noexcept {
        return freq_hz == other.freq_hz &&
               bandwidth_hz == other.bandwidth_hz &&
               gain == other.gain;
    }
};

class FormantFilter {
public:
    FormantFilter() noexcept = default;
    FormantFilter(const FormantSpec& spec, double sample_rate_hz) {
        FormantSpec s = spec.validate(sample_rate_hz);
        double r_raw = detail::d_exp(-detail::IND_PI * s.bandwidth_hz / sample_rate_hz);
        double r = validate_pole_radius("formant.pole_radius",
                                        detail::d_clamp(r_raw, 0.0, MAX_POLE_RADIUS));
        double w0 = detail::IND_TWO_PI * s.freq_hz / sample_rate_hz;
        a1_ = detail::flush_unchecked(-2.0 * r * detail::d_cos(w0));
        a2_ = detail::flush_unchecked(r * r);
        b0_ = detail::flush_unchecked(s.gain * (1.0 - r));
        x1_ = 0.0;
        x2_ = 0.0;
        y1_ = 0.0;
        y2_ = 0.0;
        pole_radius_ = r;
    }

    FormantFilter(const FormantFilter&) noexcept = default;
    FormantFilter& operator=(const FormantFilter&) noexcept = default;
    FormantFilter(FormantFilter&&) noexcept = default;
    FormantFilter& operator=(FormantFilter&&) noexcept = default;
    ~FormantFilter() noexcept {
        zero_all();
    }

    double pole_radius() const noexcept { return pole_radius_; }

    void reset() noexcept {
        x1_ = 0.0;
        x2_ = 0.0;
        y1_ = 0.0;
        y2_ = 0.0;
    }

    double process(double x) {
        double r_max = MAX_POLE_RADIUS;
        (void)validate_range_finite("formant.pole_radius", pole_radius_, 0.0, r_max);
        double a2 = validate_range_finite("formant.a2", a2_, 0.0, r_max * r_max);
        double a1 = validate_range_finite("formant.a1", a1_, -2.0 * r_max, 2.0 * r_max);
        if (detail::d_abs(a1) >= 1.0 + a2 ||
            (r_max * r_max + a2 - detail::d_abs(a1) * r_max) < -1.0e-12) {
            detail::fail(Error::OutOfRange, "formant.a1", "non-passive formant poles");
        }
        double b0 = validate_range_finite("formant.b0", b0_, 0.0, 4.0);
        if (!detail::d_isfinite(x1_) || !detail::d_isfinite(x2_) ||
            !detail::d_isfinite(y1_) || !detail::d_isfinite(y2_)) {
            detail::fail(Error::NonFiniteInput, "state", "non-finite formant state");
        }
        if (!detail::d_isfinite(x)) {
            detail::fail(Error::NonFiniteInput, "sample", "non-finite input");
        }
        double y = b0 * (x - x2_) - a1 * y1_ - a2 * y2_;
        if (!detail::d_isfinite(y)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite output");
        }
        x2_ = x1_;
        x1_ = detail::flush_unchecked(x);
        y2_ = y1_;
        y1_ = detail::flush_unchecked(y);
        return y1_;
    }

    bool operator==(const FormantFilter& other) const noexcept {
        return a1_ == other.a1_ && a2_ == other.a2_ && b0_ == other.b0_ &&
               x1_ == other.x1_ && x2_ == other.x2_ &&
               y1_ == other.y1_ && y2_ == other.y2_ &&
               pole_radius_ == other.pole_radius_;
    }

private:
    void zero_all() noexcept {
        detail::secure_zero_scalar(a1_);
        detail::secure_zero_scalar(a2_);
        detail::secure_zero_scalar(b0_);
        detail::secure_zero_scalar(x1_);
        detail::secure_zero_scalar(x2_);
        detail::secure_zero_scalar(y1_);
        detail::secure_zero_scalar(y2_);
        detail::secure_zero_scalar(pole_radius_);
    }

    double a1_ = 0.0;
    double a2_ = 0.0;
    double b0_ = 0.0;
    double x1_ = 0.0;
    double x2_ = 0.0;
    double y1_ = 0.0;
    double y2_ = 0.0;
    double pole_radius_ = 0.0;
};

class FormantBank {
public:
    FormantBank() noexcept = default;
    FormantBank(const FormantSpec* specs, std::size_t count, double sample_rate_hz) {
        double sr = validate_sample_rate(sample_rate_hz);
        if (count > MAX_FORMANTS) {
            detail::fail(Error::LimitExceeded, "MAX_FORMANTS", "too many formants");
        }
        if (count > 0u && specs == nullptr) {
            detail::fail(Error::NullPointer, "specs", "null formant specs pointer");
        }
        std::vector<FormantFilter> built;
        built.reserve(count);
        for (std::size_t i = 0u; i < count; ++i) {
            built.emplace_back(specs[i], sr);
        }
        filters_ = std::move(built);
    }

    FormantBank(const std::vector<FormantSpec>& specs, double sample_rate_hz)
        : FormantBank(specs.empty() ? nullptr : specs.data(), specs.size(), sample_rate_hz) {}

    FormantBank(const FormantBank&) = default;
    FormantBank& operator=(const FormantBank&) = default;
    FormantBank(FormantBank&&) noexcept = default;
    FormantBank& operator=(FormantBank&&) noexcept = default;
    ~FormantBank() noexcept {
        if (!filters_.empty()) {
            detail::secure_zero_bytes(filters_.data(),
                                      filters_.size() * sizeof(FormantFilter));
        }
    }

    std::size_t len() const noexcept { return filters_.size(); }
    bool is_empty() const noexcept { return filters_.empty(); }

    void reset() noexcept {
        for (auto& f : filters_) {
            f.reset();
        }
    }

    double process(double x) {
        if (!detail::d_isfinite(x)) {
            detail::fail(Error::NonFiniteInput, "sample", "non-finite input");
        }
        if (filters_.empty()) {
            return 0.0;
        }
        double sum = 0.0;
        for (auto& f : filters_) {
            sum += f.process(x);
        }
        double norm = 1.0 / detail::d_sqrt(static_cast<double>(filters_.size()));
        double out = sum * norm;
        if (!detail::d_isfinite(out)) {
            detail::fail(Error::NonFiniteOutput, "sample", "non-finite bank output");
        }
        return detail::flush_unchecked(out);
    }

    bool operator==(const FormantBank& other) const noexcept {
        return filters_ == other.filters_;
    }

private:
    std::vector<FormantFilter> filters_;
};

class PitchExpression {
public:
    PitchExpression() noexcept = default;
    PitchExpression(double sample_rate_hz, double base_freq_hz, double glide_seconds,
                    double gamaka_rate_hz, double gamaka_depth_cents) {
        double sr = validate_sample_rate(sample_rate_hz);
        double freq = validate_frequency_hz("base_freq_hz", base_freq_hz, sr);
        double glide = validate_range_finite("meend_glide_seconds", glide_seconds,
                                             0.0, MAX_GLIDE_SECONDS);
        double rate = validate_range_finite("gamaka_rate_hz", gamaka_rate_hz, 0.0, 30.0);
        double depth = validate_range_finite("gamaka_depth_cents", gamaka_depth_cents,
                                             0.0, MAX_ORNAMENT_CENTS);
        sample_rate_hz_ = sr;
        base_freq_hz_ = freq;
        glide_seconds_ = glide;
        glide_coeff_ = compute_glide_coeff(glide, sr);
        gamaka_rate_hz_ = rate;
        gamaka_depth_cents_ = depth;
    }

    PitchExpression(const PitchExpression&) noexcept = default;
    PitchExpression& operator=(const PitchExpression&) noexcept = default;
    PitchExpression(PitchExpression&&) noexcept = default;
    PitchExpression& operator=(PitchExpression&&) noexcept = default;
    ~PitchExpression() noexcept {
        detail::secure_zero_scalar(base_freq_hz_);
        detail::secure_zero_scalar(current_cents_);
        detail::secure_zero_scalar(target_cents_);
        detail::secure_zero_scalar(glide_seconds_);
        detail::secure_zero_scalar(glide_coeff_);
        detail::secure_zero_scalar(gamaka_rate_hz_);
        detail::secure_zero_scalar(gamaka_depth_cents_);
        detail::secure_zero_scalar(gamaka_phase_);
        detail::secure_zero_scalar(murki_depth_cents_);
        detail::secure_zero_scalar(murki_total_samples_);
        detail::secure_zero_scalar(murki_elapsed_samples_);
        detail::secure_zero_scalar(sample_rate_hz_);
    }

    double base_freq_hz() const noexcept { return base_freq_hz_; }
    double glide_seconds() const noexcept { return glide_seconds_; }
    double gamaka_rate_hz() const noexcept { return gamaka_rate_hz_; }
    double gamaka_depth_cents() const noexcept { return gamaka_depth_cents_; }
    double current_cents() const noexcept { return current_cents_; }

    double target_freq_hz() const {
        double ratio = cents_to_ratio(target_cents_);
        return clamp_derived_freq_hz(base_freq_hz_ * ratio, sample_rate_hz_);
    }

    void set_meend_cents(double cents) {
        target_cents_ = validate_range_finite("meend_cents", cents,
                                              -MAX_MEEND_CENTS, MAX_MEEND_CENTS);
    }

    void set_target_frequency(double freq_hz) {
        double f = validate_frequency_hz("target_freq_hz", freq_hz, sample_rate_hz_);
        double shift_cents = 1200.0 * detail::d_log2(base_freq_hz_ / f);
        if (!detail::d_isfinite(shift_cents)) {
            detail::fail(Error::NonFiniteOutput, "shift_cents", "non-finite shift");
        }
        double next_current = detail::flush_unchecked(
            detail::d_clamp(current_cents_ + shift_cents, -12000.0, 12000.0));
        base_freq_hz_ = f;
        current_cents_ = next_current;
        target_cents_ = 0.0;
    }

    void set_glide_seconds(double seconds) {
        double validated = validate_range_finite("meend_glide_seconds", seconds,
                                                 0.0, MAX_GLIDE_SECONDS);
        glide_seconds_ = validated;
        glide_coeff_ = compute_glide_coeff(validated, sample_rate_hz_);
    }

    void set_gamaka(double rate_hz, double depth_cents) {
        double rate = validate_range_finite("gamaka_rate_hz", rate_hz, 0.0, 30.0);
        double depth = validate_range_finite("gamaka_depth_cents", depth_cents,
                                             0.0, MAX_ORNAMENT_CENTS);
        gamaka_rate_hz_ = rate;
        gamaka_depth_cents_ = depth;
    }

    void trigger_murki(double depth_cents, double duration_seconds) {
        double depth = validate_range_finite("murki_depth_cents", depth_cents,
                                             -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        double dur = validate_positive_range_finite("murki_duration_seconds",
                                                    duration_seconds, 0.005, 1.0);
        std::size_t total = static_cast<std::size_t>(
            detail::d_max(detail::d_round(dur * sample_rate_hz_), 1.0));
        murki_depth_cents_ = depth;
        murki_total_samples_ = total;
        murki_elapsed_samples_ = 0u;
    }

    void reset() noexcept {
        current_cents_ = 0.0;
        target_cents_ = 0.0;
        gamaka_phase_ = 0.0;
        murki_depth_cents_ = 0.0;
        murki_total_samples_ = 0u;
        murki_elapsed_samples_ = 0u;
    }

    double next_freq_hz() {
        double next_current_cents = current_cents_;
        if (glide_coeff_ == 0.0) {
            next_current_cents = target_cents_;
        } else {
            double next = target_cents_ + glide_coeff_ * (current_cents_ - target_cents_);
            if (!detail::d_isfinite(next)) {
                detail::fail(Error::NonFiniteOutput, "current_cents", "non-finite glide state");
            }
            next_current_cents = detail::flush_unchecked(next);
        }

        double gamaka_cents = 0.0;
        double next_gamaka_phase = gamaka_phase_;
        if (gamaka_rate_hz_ > 0.0 && gamaka_depth_cents_ > 0.0) {
            next_gamaka_phase = detail::d_fract(gamaka_phase_ + gamaka_rate_hz_ / sample_rate_hz_);
            double s = detail::d_sin(detail::IND_TWO_PI * next_gamaka_phase);
            gamaka_cents = detail::flush_unchecked(gamaka_depth_cents_ * s);
        }

        double murki_cents = 0.0;
        std::size_t next_murki_elapsed = murki_elapsed_samples_;
        if (murki_elapsed_samples_ < murki_total_samples_) {
            double u = static_cast<double>(murki_elapsed_samples_) /
                       static_cast<double>(murki_total_samples_);
            next_murki_elapsed += 1u;
            double turn = detail::d_sin(detail::IND_TWO_PI * u) *
                          detail::d_sin(detail::IND_PI * u);
            murki_cents = detail::flush_unchecked(murki_depth_cents_ * turn);
        }

        double total_cents = detail::d_clamp(next_current_cents + gamaka_cents + murki_cents,
                                             -12000.0, 12000.0);
        double ratio = cents_to_ratio(total_cents);
        double derived = clamp_derived_freq_hz(base_freq_hz_ * ratio, sample_rate_hz_);

        current_cents_ = next_current_cents;
        gamaka_phase_ = next_gamaka_phase;
        murki_elapsed_samples_ = next_murki_elapsed;
        return derived;
    }

    bool operator==(const PitchExpression& other) const noexcept {
        return base_freq_hz_ == other.base_freq_hz_ &&
               current_cents_ == other.current_cents_ &&
               target_cents_ == other.target_cents_ &&
               glide_seconds_ == other.glide_seconds_ &&
               glide_coeff_ == other.glide_coeff_ &&
               gamaka_rate_hz_ == other.gamaka_rate_hz_ &&
               gamaka_depth_cents_ == other.gamaka_depth_cents_ &&
               gamaka_phase_ == other.gamaka_phase_ &&
               murki_depth_cents_ == other.murki_depth_cents_ &&
               murki_total_samples_ == other.murki_total_samples_ &&
               murki_elapsed_samples_ == other.murki_elapsed_samples_ &&
               sample_rate_hz_ == other.sample_rate_hz_;
    }

private:
    static double compute_glide_coeff(double glide_seconds, double sample_rate_hz) noexcept {
        if (glide_seconds <= 0.0) return 0.0;
        double tau_samples = detail::d_max(glide_seconds * sample_rate_hz, 1.0);
        return detail::d_clamp(detail::d_exp(-1.0 / tau_samples), 0.0, MAX_POLE_RADIUS);
    }

    double base_freq_hz_ = 261.6255653005986;
    double current_cents_ = 0.0;
    double target_cents_ = 0.0;
    double glide_seconds_ = 0.0;
    double glide_coeff_ = 0.0;
    double gamaka_rate_hz_ = 0.0;
    double gamaka_depth_cents_ = 0.0;
    double gamaka_phase_ = 0.0;
    double murki_depth_cents_ = 0.0;
    std::size_t murki_total_samples_ = 0u;
    std::size_t murki_elapsed_samples_ = 0u;
    double sample_rate_hz_ = 48000.0;
};

// ================================================================== //
// 1. Bansuri (Bamboo Side-Blown Flute)                               //
// ================================================================== //

struct BansuriConfig {
    double sample_rate_hz = 48000.0;
    double base_freq_hz = 329.6275569128699;
    double breath_pressure = 0.65;
    double breath_noise_level = 0.04;
    double jet_ratio = 0.48;
    double bore_damping = 0.35;
    double meend_glide_seconds = 0.06;
    double gamaka_rate_hz = 5.5;
    double gamaka_depth_cents = 12.0;
    std::uint64_t seed = UINT64_C(0xBA50000100000001);

    static BansuriConfig default_for(double sr) {
        double s = validate_sample_rate(sr);
        BansuriConfig cfg;
        cfg.sample_rate_hz = s;
        cfg.base_freq_hz = detail::d_min(329.6275569128699, s * 0.40);
        cfg.breath_pressure = 0.65;
        cfg.breath_noise_level = 0.04;
        cfg.jet_ratio = 0.48;
        cfg.bore_damping = 0.35;
        cfg.meend_glide_seconds = 0.06;
        cfg.gamaka_rate_hz = 5.5;
        cfg.gamaka_depth_cents = 12.0;
        cfg.seed = UINT64_C(0xBA50000100000001);
        return cfg;
    }

    BansuriConfig validate() const {
        double sr = validate_sample_rate(sample_rate_hz);
        double bf = validate_frequency_hz("base_freq_hz", base_freq_hz, sr);
        double bp = validate_range_finite("breath_pressure", breath_pressure, 0.0, 1.5);
        double bnl = validate_range_finite("breath_noise_level", breath_noise_level, 0.0, 0.5);
        double jr = validate_positive_range_finite("jet_ratio", jet_ratio, 0.1, 0.9);
        double bd = validate_pole_radius("bore_damping", bore_damping);
        if (bd < 0.0) {
            detail::fail(Error::OutOfRange, "bore_damping", "must be >= 0.0");
        }
        PitchExpression expr(sr, bf, meend_glide_seconds, gamaka_rate_hz, gamaka_depth_cents);
        BansuriConfig out;
        out.sample_rate_hz = sr;
        out.base_freq_hz = bf;
        out.breath_pressure = bp;
        out.breath_noise_level = bnl;
        out.jet_ratio = jr;
        out.bore_damping = bd;
        out.meend_glide_seconds = expr.glide_seconds();
        out.gamaka_rate_hz = expr.gamaka_rate_hz();
        out.gamaka_depth_cents = expr.gamaka_depth_cents();
        out.seed = seed;
        return out;
    }

    bool operator==(const BansuriConfig& o) const noexcept {
        return sample_rate_hz == o.sample_rate_hz &&
               base_freq_hz == o.base_freq_hz &&
               breath_pressure == o.breath_pressure &&
               breath_noise_level == o.breath_noise_level &&
               jet_ratio == o.jet_ratio &&
               bore_damping == o.bore_damping &&
               meend_glide_seconds == o.meend_glide_seconds &&
               gamaka_rate_hz == o.gamaka_rate_hz &&
               gamaka_depth_cents == o.gamaka_depth_cents &&
               seed == o.seed;
    }
};

class Bansuri {
public:
    explicit Bansuri(const BansuriConfig& config) {
        BansuriConfig cfg = config.validate();
        std::size_t max_delay = static_cast<std::size_t>(
            detail::d_max(detail::d_ceil(cfg.sample_rate_hz / MIN_FREQ_HZ), 16.0));
        double dc_pole = detail::d_clamp(
            detail::d_exp(-detail::IND_TWO_PI * 3.0 / cfg.sample_rate_hz), 0.95, MAX_POLE_RADIUS);

        bore_delay_ = WaveguideDelay(max_delay);
        jet_delay_ = WaveguideDelay(max_delay);
        bore_loss_ = OnePoleLoss(cfg.bore_damping);
        noise_shaper_ = OnePoleLoss(0.45);
        loop_dc_ = DcBlocker(dc_pole);
        dc_blocker_ = DcBlocker(dc_pole);
        expr_ = PitchExpression(cfg.sample_rate_hz, cfg.base_freq_hz,
                                cfg.meend_glide_seconds, cfg.gamaka_rate_hz,
                                cfg.gamaka_depth_cents);
        rng_ = SplitMix64(cfg.seed);
        sample_rate_hz_ = cfg.sample_rate_hz;
        breath_pressure_ = cfg.breath_pressure;
        prev_breath_pressure_ = 0.0;
        breath_noise_level_ = cfg.breath_noise_level;
        jet_ratio_ = cfg.jet_ratio;
        bore_damping_ = cfg.bore_damping;
        seed_ = cfg.seed;
    }

    Bansuri(const Bansuri&) = default;
    Bansuri& operator=(const Bansuri&) = default;
    Bansuri(Bansuri&&) noexcept = default;
    Bansuri& operator=(Bansuri&&) noexcept = default;
    ~Bansuri() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(breath_pressure_);
        detail::secure_zero_scalar(prev_breath_pressure_);
        detail::secure_zero_scalar(breath_noise_level_);
        detail::secure_zero_scalar(jet_ratio_);
        detail::secure_zero_scalar(bore_damping_);
        detail::secure_zero_scalar(seed_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double breath_pressure() const noexcept { return breath_pressure_; }
    double target_frequency_hz() const { return expr_.target_freq_hz(); }

    void set_breath_pressure(double pressure) {
        breath_pressure_ = validate_range_finite("breath_pressure", pressure, 0.0, 1.5);
    }
    void set_target_frequency(double freq_hz) { expr_.set_target_frequency(freq_hz); }
    void set_meend_cents(double cents) { expr_.set_meend_cents(cents); }
    void set_meend_glide_seconds(double seconds) { expr_.set_glide_seconds(seconds); }
    void set_gamaka(double rate_hz, double depth_cents) {
        expr_.set_gamaka(rate_hz, depth_cents);
    }
    void trigger_murki(double depth_cents, double duration_seconds) {
        expr_.trigger_murki(depth_cents, duration_seconds);
    }

    void reset() noexcept {
        bore_delay_.reset();
        jet_delay_.reset();
        bore_loss_.reset();
        noise_shaper_.reset();
        loop_dc_.reset();
        dc_blocker_.reset();
        expr_.reset();
        rng_ = SplitMix64(seed_);
        prev_breath_pressure_ = 0.0;
    }

    double process_sample() {
        double freq_hz = expr_.next_freq_hz();
        double w = detail::IND_TWO_PI * freq_hz / sample_rate_hz_;
        double g = bore_damping_;
        double phase_delay = 0.0;
        if (g > 0.0 && w > 0.0) {
            double sw = 0.0, cw = 1.0;
            detail::d_sincos(w, sw, cw);
            phase_delay = detail::d_atan2(g * sw, 1.0 - g * cw) / w;
        }
        double bore_delay_samples = detail::d_max(sample_rate_hz_ / freq_hz - phase_delay, 2.0);
        double jet_delay_samples = detail::d_max(bore_delay_samples * jet_ratio_, 1.0);

        double raw_noise = rng_.next_bipolar_f64();
        double shaped_noise = noise_shaper_.process(raw_noise);
        double breath_turbulence = breath_pressure_ * breath_noise_level_ * shaped_noise;

        double bore_raw = bore_delay_.read_fractional(bore_delay_samples);
        double bore_filtered = bore_loss_.process(bore_raw);
        double bore_ac = loop_dc_.process(bore_filtered);

        double breath_step = breath_pressure_ - prev_breath_pressure_;
        prev_breath_pressure_ = breath_pressure_;
        double jet_drive = breath_step * 0.35 + breath_turbulence - bore_ac;
        if (!detail::d_isfinite(jet_drive)) {
            detail::fail(Error::NonFiniteOutput, "jet_drive", "non-finite jet drive");
        }

        double jet_delayed = jet_delay_.read_fractional(jet_delay_samples);
        jet_delay_.push(jet_drive);

        double jet_gain = (breath_pressure_ > 0.05) ? (1.35 + 1.25 * breath_pressure_) : 0.0;
        double scaled_jet = detail::d_clamp(jet_delayed * jet_gain, -1.05, 1.05);
        double jet_out = detail::d_clamp(scaled_jet - scaled_jet * scaled_jet * scaled_jet,
                                         -1.0, 1.0);

        double bore_in = safe_soft_clip(0.90 * bore_ac + 0.42 * jet_out);
        bore_delay_.push(bore_in);

        double blocked = dc_blocker_.process(bore_ac + 0.15 * breath_turbulence);
        return safe_soft_clip(blocked * 1.15);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "null output buffer");
        }
        validate_block_len(len);
        std::size_t out_bytes = 0u;
        if (!detail::checked_mul(len, sizeof(double), out_bytes)) {
            detail::fail(Error::CheckedOverflow, "len", "byte size overflow");
        }
        if (detail::ranges_overlap(output, out_bytes, this, sizeof(*this))) {
            detail::fail(Error::BufferOverlap, "output", "output overlaps instrument");
        }
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        if (output.empty()) return;
        render_block(output.data(), output.size());
    }

    template <std::size_t N>
    void render_block(std::array<double, N>& output) {
        render_block(output.data(), N);
    }

    bool operator==(const Bansuri& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               breath_pressure_ == o.breath_pressure_ &&
               prev_breath_pressure_ == o.prev_breath_pressure_ &&
               breath_noise_level_ == o.breath_noise_level_ &&
               jet_ratio_ == o.jet_ratio_ &&
               bore_damping_ == o.bore_damping_ &&
               bore_delay_ == o.bore_delay_ &&
               jet_delay_ == o.jet_delay_ &&
               bore_loss_ == o.bore_loss_ &&
               noise_shaper_ == o.noise_shaper_ &&
               loop_dc_ == o.loop_dc_ &&
               dc_blocker_ == o.dc_blocker_ &&
               expr_ == o.expr_ &&
               rng_ == o.rng_ &&
               seed_ == o.seed_;
    }

private:
    double sample_rate_hz_ = 48000.0;
    double breath_pressure_ = 0.65;
    double prev_breath_pressure_ = 0.0;
    double breath_noise_level_ = 0.04;
    double jet_ratio_ = 0.48;
    double bore_damping_ = 0.35;
    WaveguideDelay bore_delay_;
    WaveguideDelay jet_delay_;
    OnePoleLoss bore_loss_;
    OnePoleLoss noise_shaper_;
    DcBlocker loop_dc_;
    DcBlocker dc_blocker_;
    PitchExpression expr_;
    SplitMix64 rng_;
    std::uint64_t seed_ = 0u;
};

// ================================================================== //
// 2. Shehnai (Quadruple-Reed Conical Oboe)                           //
// ================================================================== //

struct ShehnaiConfig {
    double sample_rate_hz = 48000.0;
    double base_freq_hz = 293.6647679174076;
    double breath_pressure = 0.78;
    double reed_stiffness = 0.72;
    double reed_damping = 0.24;
    double nasal_mix = 0.72;
    double meend_glide_seconds = 0.05;
    double gamaka_rate_hz = 6.2;
    double gamaka_depth_cents = 18.0;
    std::vector<FormantSpec> formants;
    std::uint64_t seed = UINT64_C(0x5E4A000100000001);

    static std::vector<FormantSpec> default_formants_for(double sr) {
        double s = validate_sample_rate(sr);
        double nyq_safe = detail::d_min(s * 0.42, MAX_FREQ_HZ);
        const std::array<FormantSpec, 4> candidates = {{
            {580.0,  110.0, 1.15},
            {1220.0, 160.0, 1.55},
            {2450.0, 240.0, 1.40},
            {3400.0, 320.0, 0.95}
        }};
        std::vector<FormantSpec> out;
        for (const auto& c : candidates) {
            if (c.freq_hz <= nyq_safe) {
                out.push_back(c);
            }
        }
        return out;
    }

    static ShehnaiConfig default_for(double sr) {
        double s = validate_sample_rate(sr);
        ShehnaiConfig cfg;
        cfg.sample_rate_hz = s;
        cfg.base_freq_hz = detail::d_min(293.6647679174076, s * 0.40);
        cfg.breath_pressure = 0.78;
        cfg.reed_stiffness = 0.72;
        cfg.reed_damping = 0.24;
        cfg.nasal_mix = 0.72;
        cfg.meend_glide_seconds = 0.05;
        cfg.gamaka_rate_hz = 6.2;
        cfg.gamaka_depth_cents = 18.0;
        cfg.formants = default_formants_for(s);
        cfg.seed = UINT64_C(0x5E4A000100000001);
        return cfg;
    }

    ShehnaiConfig validate() const {
        double sr = validate_sample_rate(sample_rate_hz);
        double bf = validate_frequency_hz("base_freq_hz", base_freq_hz, sr);
        double bp = validate_range_finite("breath_pressure", breath_pressure, 0.0, 1.5);
        double rs = validate_positive_range_finite("reed_stiffness", reed_stiffness, 0.05, 1.0);
        double rd = validate_pole_radius("reed_damping", reed_damping);
        if (rd < 0.0) {
            detail::fail(Error::OutOfRange, "reed_damping", "must be >= 0.0");
        }
        double nm = validate_range_finite("nasal_mix", nasal_mix, 0.0, 1.0);
        PitchExpression expr(sr, bf, meend_glide_seconds, gamaka_rate_hz, gamaka_depth_cents);
        if (formants.size() > MAX_FORMANTS) {
            detail::fail(Error::LimitExceeded, "MAX_FORMANTS", "too many formants");
        }
        std::vector<FormantSpec> validated_formants;
        validated_formants.reserve(formants.size());
        for (const auto& f : formants) {
            validated_formants.push_back(f.validate(sr));
        }
        ShehnaiConfig out;
        out.sample_rate_hz = sr;
        out.base_freq_hz = bf;
        out.breath_pressure = bp;
        out.reed_stiffness = rs;
        out.reed_damping = rd;
        out.nasal_mix = nm;
        out.meend_glide_seconds = expr.glide_seconds();
        out.gamaka_rate_hz = expr.gamaka_rate_hz();
        out.gamaka_depth_cents = expr.gamaka_depth_cents();
        out.formants = std::move(validated_formants);
        out.seed = seed;
        return out;
    }
};

class Shehnai {
public:
    explicit Shehnai(const ShehnaiConfig& config) {
        ShehnaiConfig cfg = config.validate();
        std::size_t max_delay = static_cast<std::size_t>(
            detail::d_max(detail::d_ceil(cfg.sample_rate_hz / MIN_FREQ_HZ), 16.0));
        double dc_pole = detail::d_clamp(
            detail::d_exp(-detail::IND_TWO_PI * 3.0 / cfg.sample_rate_hz), 0.95, MAX_POLE_RADIUS);

        bore_delay_ = WaveguideDelay(max_delay);
        bore_loss_ = OnePoleLoss(cfg.reed_damping);
        formants_ = FormantBank(cfg.formants, cfg.sample_rate_hz);
        loop_dc_ = DcBlocker(dc_pole);
        dc_blocker_ = DcBlocker(dc_pole);
        expr_ = PitchExpression(cfg.sample_rate_hz, cfg.base_freq_hz,
                                cfg.meend_glide_seconds, cfg.gamaka_rate_hz,
                                cfg.gamaka_depth_cents);
        rng_ = SplitMix64(cfg.seed);
        sample_rate_hz_ = cfg.sample_rate_hz;
        breath_pressure_ = cfg.breath_pressure;
        prev_breath_pressure_ = 0.0;
        reed_stiffness_ = cfg.reed_stiffness;
        reed_damping_ = cfg.reed_damping;
        nasal_mix_ = cfg.nasal_mix;
        prev_bell_wave_ = 0.0;
        seed_ = cfg.seed;
    }

    Shehnai(const Shehnai&) = default;
    Shehnai& operator=(const Shehnai&) = default;
    Shehnai(Shehnai&&) noexcept = default;
    Shehnai& operator=(Shehnai&&) noexcept = default;
    ~Shehnai() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(breath_pressure_);
        detail::secure_zero_scalar(prev_breath_pressure_);
        detail::secure_zero_scalar(reed_stiffness_);
        detail::secure_zero_scalar(reed_damping_);
        detail::secure_zero_scalar(nasal_mix_);
        detail::secure_zero_scalar(prev_bell_wave_);
        detail::secure_zero_scalar(seed_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t formant_count() const noexcept { return formants_.len(); }
    double target_frequency_hz() const { return expr_.target_freq_hz(); }

    void set_breath_pressure(double pressure) {
        breath_pressure_ = validate_range_finite("breath_pressure", pressure, 0.0, 1.5);
    }
    void set_target_frequency(double freq_hz) { expr_.set_target_frequency(freq_hz); }
    void set_meend_cents(double cents) { expr_.set_meend_cents(cents); }
    void set_gamaka(double rate_hz, double depth_cents) {
        expr_.set_gamaka(rate_hz, depth_cents);
    }
    void trigger_murki(double depth_cents, double duration_seconds) {
        expr_.trigger_murki(depth_cents, duration_seconds);
    }

    void reset() noexcept {
        bore_delay_.reset();
        bore_loss_.reset();
        formants_.reset();
        loop_dc_.reset();
        dc_blocker_.reset();
        expr_.reset();
        rng_ = SplitMix64(seed_);
        prev_breath_pressure_ = 0.0;
        prev_bell_wave_ = 0.0;
    }

    double process_sample() {
        double freq_hz = expr_.next_freq_hz();
        double w = detail::IND_TWO_PI * freq_hz / sample_rate_hz_;
        double g = reed_damping_;
        double phase_delay = 0.0;
        if (g > 0.0 && w > 0.0) {
            double sw = 0.0, cw = 1.0;
            detail::d_sincos(w, sw, cw);
            phase_delay = detail::d_atan2(g * sw, 1.0 - g * cw) / w;
        }
        double delay_samples = detail::d_max(sample_rate_hz_ / freq_hz - phase_delay, 2.0);

        double bore_raw = bore_delay_.read_fractional(delay_samples);
        double bore_filtered = bore_loss_.process(bore_raw);
        double bore_ac = loop_dc_.process(bore_filtered);

        double breath_step = breath_pressure_ - prev_breath_pressure_;
        prev_breath_pressure_ = breath_pressure_;
        double noise = rng_.next_bipolar_f64() * 0.015 * breath_pressure_;

        double reed_gain = (breath_pressure_ > 0.05)
                               ? (1.15 + 1.25 * breath_pressure_ * (0.4 + 0.6 * reed_stiffness_))
                               : 0.0;
        double drive = bore_ac * reed_gain + breath_step * 0.65 + noise;
        if (!detail::d_isfinite(drive)) {
            detail::fail(Error::NonFiniteOutput, "drive", "non-finite reed drive");
        }
        double x = detail::d_clamp(drive, -1.15, 1.15);
        double reed_out = detail::d_clamp(x - 0.22 * x * x - 0.55 * x * x * x, -1.0, 1.0);

        double bore_in = safe_soft_clip(0.86 * bore_ac + 0.48 * reed_out);
        bore_delay_.push(bore_in);

        double bell_rad = 0.72 * bore_ac - 0.42 * prev_bell_wave_;
        prev_bell_wave_ = detail::flush_unchecked(bore_ac);

        double nasal = formants_.process(bell_rad);
        double mixed = (1.0 - nasal_mix_) * bell_rad + nasal_mix_ * nasal;
        double blocked = dc_blocker_.process(mixed);
        return safe_soft_clip(blocked * 1.15);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "null output buffer");
        }
        validate_block_len(len);
        std::size_t out_bytes = 0u;
        if (!detail::checked_mul(len, sizeof(double), out_bytes)) {
            detail::fail(Error::CheckedOverflow, "len", "byte size overflow");
        }
        if (detail::ranges_overlap(output, out_bytes, this, sizeof(*this))) {
            detail::fail(Error::BufferOverlap, "output", "output overlaps instrument");
        }
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        if (output.empty()) return;
        render_block(output.data(), output.size());
    }

    template <std::size_t N>
    void render_block(std::array<double, N>& output) {
        render_block(output.data(), N);
    }

    bool operator==(const Shehnai& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               breath_pressure_ == o.breath_pressure_ &&
               prev_breath_pressure_ == o.prev_breath_pressure_ &&
               reed_stiffness_ == o.reed_stiffness_ &&
               reed_damping_ == o.reed_damping_ &&
               nasal_mix_ == o.nasal_mix_ &&
               bore_delay_ == o.bore_delay_ &&
               bore_loss_ == o.bore_loss_ &&
               formants_ == o.formants_ &&
               loop_dc_ == o.loop_dc_ &&
               dc_blocker_ == o.dc_blocker_ &&
               expr_ == o.expr_ &&
               rng_ == o.rng_ &&
               prev_bell_wave_ == o.prev_bell_wave_ &&
               seed_ == o.seed_;
    }

private:
    double sample_rate_hz_ = 48000.0;
    double breath_pressure_ = 0.78;
    double prev_breath_pressure_ = 0.0;
    double reed_stiffness_ = 0.72;
    double reed_damping_ = 0.24;
    double nasal_mix_ = 0.72;
    WaveguideDelay bore_delay_;
    OnePoleLoss bore_loss_;
    FormantBank formants_;
    DcBlocker loop_dc_;
    DcBlocker dc_blocker_;
    PitchExpression expr_;
    SplitMix64 rng_;
    double prev_bell_wave_ = 0.0;
    std::uint64_t seed_ = 0u;
};

// ================================================================== //
// 3. Harmonium (Hand-Pumped Free-Reed Aerophone)                     //
// ================================================================== //

enum class TuningSystem {
    TwelveTet = 0,
    Shruti22  = 1
};

enum class ReedBankMode {
    Single = 0,
    Dual   = 1,
    Triple = 2
};

struct DroneStop {
    bool enabled = false;
    std::uint8_t degree = 0u;
    std::int8_t octave_offset = 0;
    double gain = 0.0;

    DroneStop validate(TuningSystem tuning) const {
        if (tuning != TuningSystem::TwelveTet && tuning != TuningSystem::Shruti22) {
            detail::fail(Error::OutOfRange, "tuning", "invalid TuningSystem");
        }
        std::uint8_t max_deg = (tuning == TuningSystem::TwelveTet) ? 12u : 22u;
        if (degree >= max_deg) {
            detail::fail(Error::OutOfRange, "drone_stop.degree", "degree out of range");
        }
        if (octave_offset < -3 || octave_offset > 3) {
            detail::fail(Error::OutOfRange, "drone_stop.octave_offset", "octave out of [-3, 3]");
        }
        double g = validate_range_finite("drone_stop.gain", gain, 0.0, 1.0);
        return DroneStop{enabled, degree, octave_offset, g};
    }

    bool operator==(const DroneStop& o) const noexcept {
        return enabled == o.enabled && degree == o.degree &&
               octave_offset == o.octave_offset && gain == o.gain;
    }
};

struct HarmoniumConfig {
    double sample_rate_hz = 48000.0;
    double sa_freq_hz = 261.6255653005986;
    TuningSystem tuning = TuningSystem::Shruti22;
    ReedBankMode reed_mode = ReedBankMode::Dual;
    double reed_detune_cents = 4.5;
    bool octave_coupler = false;
    double bellows_capacity = 1.0;
    double bellows_leak_rate = 0.45;
    std::vector<FormantSpec> box_formants;
    double box_mix = 0.55;

    static std::vector<FormantSpec> default_box_formants_for(double sr) {
        double s = validate_sample_rate(sr);
        double nyq_safe = detail::d_min(s * 0.42, MAX_FREQ_HZ);
        const std::array<FormantSpec, 4> specs = {{
            {220.0,  90.0,  0.90},
            {490.0,  140.0, 1.25},
            {1100.0, 210.0, 1.10},
            {2150.0, 320.0, 0.85}
        }};
        std::vector<FormantSpec> out;
        for (const auto& sp : specs) {
            if (sp.freq_hz <= nyq_safe) {
                out.push_back(sp);
            }
        }
        return out;
    }

    static HarmoniumConfig default_for(double sr) {
        double s = validate_sample_rate(sr);
        HarmoniumConfig cfg;
        cfg.sample_rate_hz = s;
        cfg.sa_freq_hz = detail::d_min(261.6255653005986, s * 0.40);
        cfg.tuning = TuningSystem::Shruti22;
        cfg.reed_mode = ReedBankMode::Dual;
        cfg.reed_detune_cents = 4.5;
        cfg.octave_coupler = false;
        cfg.bellows_capacity = 1.0;
        cfg.bellows_leak_rate = 0.45;
        cfg.box_formants = default_box_formants_for(s);
        cfg.box_mix = 0.55;
        return cfg;
    }

    HarmoniumConfig validate() const {
        double sr = validate_sample_rate(sample_rate_hz);
        double sa = validate_frequency_hz("sa_freq_hz", sa_freq_hz, sr);
        if (tuning != TuningSystem::TwelveTet && tuning != TuningSystem::Shruti22) {
            detail::fail(Error::OutOfRange, "tuning", "invalid TuningSystem");
        }
        if (reed_mode != ReedBankMode::Single &&
            reed_mode != ReedBankMode::Dual &&
            reed_mode != ReedBankMode::Triple) {
            detail::fail(Error::OutOfRange, "reed_mode", "invalid ReedBankMode");
        }
        double det = validate_range_finite("reed_detune_cents", reed_detune_cents,
                                           0.0, MAX_DETUNE_CENTS);
        double cap = validate_positive_range_finite("bellows_capacity", bellows_capacity,
                                                    0.1, 4.0);
        double leak = validate_positive_range_finite("bellows_leak_rate", bellows_leak_rate,
                                                     0.01, 5.0);
        double bmix = validate_range_finite("box_mix", box_mix, 0.0, 1.0);
        if (box_formants.size() > MAX_FORMANTS) {
            detail::fail(Error::LimitExceeded, "MAX_FORMANTS", "too many box formants");
        }
        std::vector<FormantSpec> validated_box;
        validated_box.reserve(box_formants.size());
        for (const auto& f : box_formants) {
            validated_box.push_back(f.validate(sr));
        }
        HarmoniumConfig out;
        out.sample_rate_hz = sr;
        out.sa_freq_hz = sa;
        out.tuning = tuning;
        out.reed_mode = reed_mode;
        out.reed_detune_cents = det;
        out.octave_coupler = octave_coupler;
        out.bellows_capacity = cap;
        out.bellows_leak_rate = leak;
        out.box_formants = std::move(validated_box);
        out.box_mix = bmix;
        return out;
    }
};

namespace detail {

struct HarmoniumVoice {
    bool active = false;
    bool releasing = false;
    std::uint8_t degree = 0u;
    std::int8_t octave_offset = 0;
    double base_freq_hz = 261.6255653005986;
    double velocity = 0.0;
    double envelope = 0.0;
    std::uint64_t age = 0u;
    double phases[4] = {0.0, 0.0, 0.0, 0.0};

    bool operator==(const HarmoniumVoice& o) const noexcept {
        return active == o.active && releasing == o.releasing &&
               degree == o.degree && octave_offset == o.octave_offset &&
               base_freq_hz == o.base_freq_hz && velocity == o.velocity &&
               envelope == o.envelope && age == o.age &&
               phases[0] == o.phases[0] && phases[1] == o.phases[1] &&
               phases[2] == o.phases[2] && phases[3] == o.phases[3];
    }
};

struct DroneSlot {
    DroneStop stop;
    double freq_hz = 261.6255653005986;
    double phases[3] = {0.0, 0.0, 0.0};

    bool operator==(const DroneSlot& o) const noexcept {
        return stop == o.stop && freq_hz == o.freq_hz &&
               phases[0] == o.phases[0] && phases[1] == o.phases[1] &&
               phases[2] == o.phases[2];
    }
};

} // namespace detail

class Harmonium {
public:
    explicit Harmonium(const HarmoniumConfig& config) {
        HarmoniumConfig cfg = config.validate();
        box_formants_ = FormantBank(cfg.box_formants, cfg.sample_rate_hz);
        dc_blocker_ = DcBlocker(0.995);
        voices_.assign(MAX_VOICES, detail::HarmoniumVoice{});
        drones_.assign(MAX_DRONE_STOPS, detail::DroneSlot{});
        sample_rate_hz_ = cfg.sample_rate_hz;
        sa_freq_hz_ = cfg.sa_freq_hz;
        tuning_ = cfg.tuning;
        reed_mode_ = cfg.reed_mode;
        reed_detune_cents_ = cfg.reed_detune_cents;
        octave_coupler_ = cfg.octave_coupler;
        bellows_capacity_ = cfg.bellows_capacity;
        bellows_leak_rate_ = cfg.bellows_leak_rate;
        bellows_pressure_ = 0.0;
        pump_rate_ = 0.0;
        box_mix_ = cfg.box_mix;
        note_counter_ = 0u;
    }

    Harmonium(const Harmonium&) = default;
    Harmonium& operator=(const Harmonium&) = default;
    Harmonium(Harmonium&&) noexcept = default;
    Harmonium& operator=(Harmonium&&) noexcept = default;
    ~Harmonium() noexcept {
        detail::secure_zero_vec_raw(voices_);
        detail::secure_zero_vec_raw(drones_);
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(sa_freq_hz_);
        detail::secure_zero_scalar(tuning_);
        detail::secure_zero_scalar(reed_mode_);
        detail::secure_zero_scalar(reed_detune_cents_);
        detail::secure_zero_scalar(octave_coupler_);
        detail::secure_zero_scalar(bellows_capacity_);
        detail::secure_zero_scalar(bellows_leak_rate_);
        detail::secure_zero_scalar(bellows_pressure_);
        detail::secure_zero_scalar(pump_rate_);
        detail::secure_zero_scalar(box_mix_);
        detail::secure_zero_scalar(note_counter_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double bellows_pressure() const noexcept { return bellows_pressure_; }
    TuningSystem tuning() const noexcept { return tuning_; }

    DroneStop drone_stop(std::size_t index) const {
        if (index >= drones_.size()) {
            detail::fail(Error::InvalidVoiceIndex, "index", "drone stop index out of bounds");
        }
        return drones_[index].stop;
    }

    std::size_t active_voice_count() const noexcept {
        std::size_t count = 0u;
        for (const auto& v : voices_) {
            if (v.active) ++count;
        }
        return count;
    }

    double tuning_freq_hz(std::uint8_t degree, std::int8_t octave_offset) const {
        if (octave_offset < -3 || octave_offset > 3) {
            detail::fail(Error::OutOfRange, "octave_offset", "must be in [-3, 3]");
        }
        double ratio = 1.0;
        if (tuning_ == TuningSystem::TwelveTet) {
            if (degree >= 12u) {
                detail::fail(Error::OutOfRange, "degree", "TwelveTet degree must be < 12");
            }
            ratio = detail::d_pow2(static_cast<double>(degree) / 12.0);
        } else {
            if (degree >= 22u) {
                detail::fail(Error::OutOfRange, "degree", "Shruti22 degree must be < 22");
            }
            ratio = SHRUTI_22_RATIOS[degree];
        }
        double oct_mult = detail::pow2i(static_cast<int>(octave_offset));
        return clamp_derived_freq_hz(sa_freq_hz_ * ratio * oct_mult, sample_rate_hz_);
    }

    void set_tuning(TuningSystem tuning) {
        if (tuning != TuningSystem::TwelveTet && tuning != TuningSystem::Shruti22) {
            detail::fail(Error::OutOfRange, "tuning", "invalid TuningSystem");
        }
        tuning_ = tuning;
        for (auto& v : voices_) {
            if (!v.active) continue;
            std::uint8_t max_deg = (tuning_ == TuningSystem::TwelveTet) ? 12u : 22u;
            if (v.degree < max_deg && v.octave_offset >= -3 && v.octave_offset <= 3) {
                v.base_freq_hz = tuning_freq_hz(v.degree, v.octave_offset);
            } else {
                v.active = false;
                v.releasing = false;
                v.envelope = 0.0;
            }
        }
        for (auto& d : drones_) {
            std::uint8_t max_deg = (tuning_ == TuningSystem::TwelveTet) ? 12u : 22u;
            if (d.stop.degree < max_deg && d.stop.octave_offset >= -3 && d.stop.octave_offset <= 3) {
                d.freq_hz = tuning_freq_hz(d.stop.degree, d.stop.octave_offset);
            } else {
                d.stop.enabled = false;
                d.stop.degree = 0u;
                d.freq_hz = tuning_freq_hz(0u, d.stop.octave_offset);
            }
        }
    }

    void set_reed_bank(ReedBankMode mode, double detune_cents, bool octave_coupler) {
        if (mode != ReedBankMode::Single &&
            mode != ReedBankMode::Dual &&
            mode != ReedBankMode::Triple) {
            detail::fail(Error::OutOfRange, "reed_mode", "invalid ReedBankMode");
        }
        double det = validate_range_finite("reed_detune_cents", detune_cents,
                                           0.0, MAX_DETUNE_CENTS);
        reed_mode_ = mode;
        reed_detune_cents_ = det;
        octave_coupler_ = octave_coupler;
    }

    void pump_bellows(double impulse) {
        double imp = validate_range_finite("bellows_impulse", impulse, 0.0, 1.5);
        bellows_pressure_ = detail::flush_unchecked(
            detail::d_min(bellows_pressure_ + imp, 1.5));
    }

    void set_pump_rate(double rate) {
        pump_rate_ = validate_range_finite("pump_rate", rate, 0.0, 4.0);
    }

    void set_drone_stop(std::size_t index, const DroneStop& stop) {
        if (index >= drones_.size()) {
            detail::fail(Error::InvalidVoiceIndex, "index", "drone stop index out of bounds");
        }
        DroneStop validated = stop.validate(tuning_);
        double freq_hz = tuning_freq_hz(validated.degree, validated.octave_offset);
        drones_[index].stop = validated;
        drones_[index].freq_hz = freq_hz;
    }

    void note_on(std::uint8_t degree, std::int8_t octave_offset, double velocity) {
        double vel = validate_range_finite("velocity", velocity, 0.0, 1.0);
        double freq_hz = tuning_freq_hz(degree, octave_offset);

        if (vel == 0.0) {
            release_matching_voice(degree, octave_offset);
            return;
        }

        note_counter_ += 1u;
        std::size_t target_idx = voices_.size();
        for (std::size_t i = 0u; i < voices_.size(); ++i) {
            if (voices_[i].active &&
                voices_[i].degree == degree &&
                voices_[i].octave_offset == octave_offset) {
                target_idx = i;
                break;
            }
        }
        if (target_idx == voices_.size()) {
            for (std::size_t i = 0u; i < voices_.size(); ++i) {
                if (!voices_[i].active) {
                    target_idx = i;
                    break;
                }
            }
        }
        if (target_idx == voices_.size() && !voices_.empty()) {
            std::uint64_t min_age = voices_[0].age;
            target_idx = 0u;
            for (std::size_t i = 1u; i < voices_.size(); ++i) {
                if (voices_[i].age < min_age) {
                    min_age = voices_[i].age;
                    target_idx = i;
                }
            }
        }
        if (target_idx < voices_.size()) {
            auto& v = voices_[target_idx];
            v.active = true;
            v.releasing = false;
            v.degree = degree;
            v.octave_offset = octave_offset;
            v.base_freq_hz = freq_hz;
            v.velocity = vel;
            v.age = note_counter_;
        }
    }

    void note_off(std::uint8_t degree, std::int8_t octave_offset) {
        (void)tuning_freq_hz(degree, octave_offset);
        release_matching_voice(degree, octave_offset);
    }

    void reset() noexcept {
        for (auto& v : voices_) {
            v = detail::HarmoniumVoice{};
        }
        for (auto& d : drones_) {
            d.phases[0] = 0.0;
            d.phases[1] = 0.0;
            d.phases[2] = 0.0;
        }
        bellows_pressure_ = 0.0;
        pump_rate_ = 0.0;
        box_formants_.reset();
        dc_blocker_.reset();
        note_counter_ = 0u;
    }

    double process_sample() {
        double sr = sample_rate_hz_;
        double detune_ratio_pos = cents_to_ratio(reed_detune_cents_);
        double detune_ratio_neg = cents_to_ratio(-reed_detune_cents_);
        double dual_pos = cents_to_ratio(0.5 * reed_detune_cents_);
        double dual_neg = cents_to_ratio(-0.5 * reed_detune_cents_);

        double active_voices = 0.0;
        for (const auto& v : voices_) {
            if (v.active) active_voices += 1.0;
        }
        double active_drones = 0.0;
        for (const auto& d : drones_) {
            if (d.stop.enabled && d.stop.gain > 0.0) active_drones += 1.0;
        }
        double air_load = active_voices * 0.09 + active_drones * 0.06;
        double drain = (bellows_leak_rate_ + air_load) * bellows_pressure_;
        double next_pressure = detail::d_clamp(
            bellows_pressure_ + (pump_rate_ - drain) / (sr * bellows_capacity_), 0.0, 1.5);
        bellows_pressure_ = detail::flush_unchecked(next_pressure);

        double p_eff = bellows_pressure_;
        double attack_step = detail::d_min(1.0 / (0.012 * sr), 1.0);
        double release_step = detail::d_min(1.0 / (0.045 * sr), 1.0);

        double mix = 0.0;
        for (auto& v : voices_) {
            if (!v.active) continue;
            if (v.releasing) {
                v.envelope = detail::flush_unchecked(detail::d_max(v.envelope - release_step, 0.0));
                if (v.envelope == 0.0) {
                    v.active = false;
                    v.releasing = false;
                    continue;
                }
            } else {
                v.envelope = detail::d_min(v.envelope + attack_step, 1.0);
            }

            double f0 = clamp_derived_freq_hz(v.base_freq_hz, sr);
            double reed_sum = 0.0;
            if (reed_mode_ == ReedBankMode::Single) {
                reed_sum = eval_free_reed(v.phases[0], f0, sr, p_eff);
            } else if (reed_mode_ == ReedBankMode::Dual) {
                double fp = clamp_derived_freq_hz(f0 * dual_pos, sr);
                double fn = clamp_derived_freq_hz(f0 * dual_neg, sr);
                reed_sum = 0.5 * (eval_free_reed(v.phases[0], fp, sr, p_eff) +
                                  eval_free_reed(v.phases[1], fn, sr, p_eff));
            } else {
                double fp = clamp_derived_freq_hz(f0 * detune_ratio_pos, sr);
                double fn = clamp_derived_freq_hz(f0 * detune_ratio_neg, sr);
                reed_sum = (eval_free_reed(v.phases[0], f0, sr, p_eff) +
                            eval_free_reed(v.phases[1], fp, sr, p_eff) +
                            eval_free_reed(v.phases[2], fn, sr, p_eff)) / 3.0;
            }

            double coupled = reed_sum;
            if (octave_coupler_) {
                double f_sub = clamp_derived_freq_hz(f0 * 0.5, sr);
                coupled = 0.72 * reed_sum + 0.28 * eval_free_reed(v.phases[3], f_sub, sr, p_eff);
            }
            mix += coupled * v.envelope * v.velocity * p_eff;
        }

        for (auto& d : drones_) {
            if (!d.stop.enabled || d.stop.gain == 0.0) continue;
            double f0 = clamp_derived_freq_hz(d.freq_hz, sr);
            double f_det = clamp_derived_freq_hz(f0 * dual_pos, sr);
            double d_sig = 0.5 * (eval_free_reed(d.phases[0], f0, sr, p_eff) +
                                  eval_free_reed(d.phases[1], f_det, sr, p_eff));
            mix += d_sig * d.stop.gain * p_eff;
        }

        if (!detail::d_isfinite(mix)) {
            detail::fail(Error::NonFiniteOutput, "mix", "non-finite harmonium mix");
        }

        double scaled = mix * 0.35;
        double box_res = box_formants_.process(scaled);
        double out = (1.0 - box_mix_) * scaled + box_mix_ * box_res;
        double blocked = dc_blocker_.process(out);
        return safe_soft_clip(blocked);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "null output buffer");
        }
        validate_block_len(len);
        std::size_t out_bytes = 0u;
        if (!detail::checked_mul(len, sizeof(double), out_bytes)) {
            detail::fail(Error::CheckedOverflow, "len", "byte size overflow");
        }
        if (detail::ranges_overlap(output, out_bytes, this, sizeof(*this))) {
            detail::fail(Error::BufferOverlap, "output", "output overlaps instrument");
        }
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        if (output.empty()) return;
        render_block(output.data(), output.size());
    }

    template <std::size_t N>
    void render_block(std::array<double, N>& output) {
        render_block(output.data(), N);
    }

    bool operator==(const Harmonium& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               sa_freq_hz_ == o.sa_freq_hz_ &&
               tuning_ == o.tuning_ &&
               reed_mode_ == o.reed_mode_ &&
               reed_detune_cents_ == o.reed_detune_cents_ &&
               octave_coupler_ == o.octave_coupler_ &&
               bellows_capacity_ == o.bellows_capacity_ &&
               bellows_leak_rate_ == o.bellows_leak_rate_ &&
               bellows_pressure_ == o.bellows_pressure_ &&
               pump_rate_ == o.pump_rate_ &&
               box_mix_ == o.box_mix_ &&
               voices_ == o.voices_ &&
               drones_ == o.drones_ &&
               box_formants_ == o.box_formants_ &&
               dc_blocker_ == o.dc_blocker_ &&
               note_counter_ == o.note_counter_;
    }

private:
    void release_matching_voice(std::uint8_t degree, std::int8_t octave_offset) noexcept {
        for (auto& v : voices_) {
            if (v.active && v.degree == degree && v.octave_offset == octave_offset) {
                v.releasing = true;
            }
        }
    }

    static double eval_free_reed(double& phase, double freq_hz, double sr, double pressure) noexcept {
        phase = detail::d_fract(phase + freq_hz / sr);
        double w = detail::IND_TWO_PI * phase;
        double s1 = detail::d_sin(w);
        double s2 = detail::d_sin(2.0 * w);
        double s3 = detail::d_sin(3.0 * w);
        double brightness = detail::d_clamp(pressure * 0.75, 0.0, 1.0);
        double raw = s1 + 0.40 * brightness * s2 + 0.22 * brightness * s3;
        return detail::flush_unchecked(raw * 0.62);
    }

    double sample_rate_hz_ = 48000.0;
    double sa_freq_hz_ = 261.6255653005986;
    TuningSystem tuning_ = TuningSystem::Shruti22;
    ReedBankMode reed_mode_ = ReedBankMode::Dual;
    double reed_detune_cents_ = 4.5;
    bool octave_coupler_ = false;
    double bellows_capacity_ = 1.0;
    double bellows_leak_rate_ = 0.45;
    double bellows_pressure_ = 0.0;
    double pump_rate_ = 0.0;
    double box_mix_ = 0.55;
    std::vector<detail::HarmoniumVoice> voices_;
    std::vector<detail::DroneSlot> drones_;
    FormantBank box_formants_;
    DcBlocker dc_blocker_;
    std::uint64_t note_counter_ = 0u;
};

// ================================================================== //
// 4. Sarangi (Bowed Fretless Lute with Sympathetic Taraf Bank)       //
// ================================================================== //

struct TarafStringConfig {
    double freq_hz = 261.6255653005986;
    double damping = 0.12;
    double coupling = 0.75;

    TarafStringConfig validate(double sample_rate_hz) const {
        double sr = validate_sample_rate(sample_rate_hz);
        double f = validate_frequency_hz("taraf.freq_hz", freq_hz, sr);
        double d = validate_pole_radius("taraf.damping", damping);
        if (d < 0.0) {
            detail::fail(Error::OutOfRange, "taraf.damping", "must be >= 0.0");
        }
        double c = validate_bridge_coupling("taraf.coupling", coupling);
        return TarafStringConfig{f, d, c};
    }

    bool operator==(const TarafStringConfig& o) const noexcept {
        return freq_hz == o.freq_hz && damping == o.damping && coupling == o.coupling;
    }
};

struct SarangiConfig {
    double sample_rate_hz = 48000.0;
    std::array<double, MAX_MAIN_STRINGS> main_string_freqs_hz = {
        261.6255653005986, 196.21917397544895, 130.8127826502993
    };
    std::size_t active_string = 0u;
    double bow_force = 0.85;
    double bow_velocity = 0.42;
    double bow_position = 0.21;
    double string_damping = 0.04;
    double bridge_coupling = 0.65;
    double meend_glide_seconds = 0.045;
    double gamaka_rate_hz = 5.8;
    double gamaka_depth_cents = 14.0;
    std::vector<TarafStringConfig> taraf_strings;
    std::vector<FormantSpec> body_formants;
    std::uint64_t seed = UINT64_C(0x5A2A000100000001);

    static std::vector<FormantSpec> default_body_formants_for(double sr) {
        double s = validate_sample_rate(sr);
        double nyq_safe = detail::d_min(s * 0.42, MAX_FREQ_HZ);
        const std::array<FormantSpec, 4> specs = {{
            {260.0,  85.0,  1.15},
            {540.0,  130.0, 1.35},
            {1180.0, 190.0, 1.20},
            {2350.0, 280.0, 0.90}
        }};
        std::vector<FormantSpec> out;
        for (const auto& sp : specs) {
            if (sp.freq_hz <= nyq_safe) {
                out.push_back(sp);
            }
        }
        return out;
    }

    static SarangiConfig default_for(double sr) {
        double s = validate_sample_rate(sr);
        double sa = detail::d_min(261.6255653005986, s * 0.35);
        const std::array<double, 11> ratios = {{
            1.0,
            9.0 / 8.0,
            5.0 / 4.0,
            4.0 / 3.0,
            3.0 / 2.0,
            5.0 / 3.0,
            15.0 / 8.0,
            2.0,
            2.0 * (9.0 / 8.0),
            2.0 * (5.0 / 4.0),
            2.0 * (3.0 / 2.0)
        }};
        double nyq_safe = detail::d_min(s * 0.42, MAX_FREQ_HZ);

        SarangiConfig cfg;
        cfg.sample_rate_hz = s;
        cfg.main_string_freqs_hz = {{
            sa,
            detail::d_max(sa * 0.75, MIN_FREQ_HZ),
            detail::d_max(sa * 0.5, MIN_FREQ_HZ)
        }};
        cfg.active_string = 0u;
        cfg.bow_force = 0.85;
        cfg.bow_velocity = 0.42;
        cfg.bow_position = 0.21;
        cfg.string_damping = 0.04;
        cfg.bridge_coupling = 0.65;
        cfg.meend_glide_seconds = 0.045;
        cfg.gamaka_rate_hz = 5.8;
        cfg.gamaka_depth_cents = 14.0;
        cfg.taraf_strings.reserve(11u);
        for (double r : ratios) {
            cfg.taraf_strings.push_back(TarafStringConfig{
                detail::d_clamp(sa * r, MIN_FREQ_HZ, nyq_safe), 0.12, 0.75
            });
        }
        cfg.body_formants = default_body_formants_for(s);
        cfg.seed = UINT64_C(0x5A2A000100000001);
        return cfg;
    }

    SarangiConfig validate() const {
        double sr = validate_sample_rate(sample_rate_hz);
        std::array<double, MAX_MAIN_STRINGS> freqs{};
        for (std::size_t i = 0u; i < MAX_MAIN_STRINGS; ++i) {
            freqs[i] = validate_frequency_hz("main_string_freqs_hz", main_string_freqs_hz[i], sr);
        }
        if (active_string >= MAX_MAIN_STRINGS) {
            detail::fail(Error::InvalidVoiceIndex, "active_string", "must be < 3");
        }
        double bf = validate_range_finite("bow_force", bow_force, 0.0, 2.0);
        double bv = validate_range_finite("bow_velocity", bow_velocity, -2.0, 2.0);
        double bp = validate_range_finite("bow_position", bow_position, 0.02, 0.45);
        double sd = validate_pole_radius("string_damping", string_damping);
        if (sd < 0.0) {
            detail::fail(Error::OutOfRange, "string_damping", "must be >= 0.0");
        }
        double bc = validate_bridge_coupling("bridge_coupling", bridge_coupling);
        if (bc < 0.0) {
            detail::fail(Error::OutOfRange, "bridge_coupling", "must be >= 0.0");
        }
        PitchExpression expr(sr, freqs[0], meend_glide_seconds,
                             gamaka_rate_hz, gamaka_depth_cents);

        if (taraf_strings.size() > MAX_TARAF_STRINGS) {
            detail::fail(Error::LimitExceeded, "MAX_TARAF_STRINGS", "too many taraf strings");
        }
        std::vector<TarafStringConfig> validated_taraf;
        validated_taraf.reserve(taraf_strings.size());
        for (const auto& t : taraf_strings) {
            validated_taraf.push_back(t.validate(sr));
        }

        if (body_formants.size() > MAX_FORMANTS) {
            detail::fail(Error::LimitExceeded, "MAX_FORMANTS", "too many body formants");
        }
        std::vector<FormantSpec> validated_body;
        validated_body.reserve(body_formants.size());
        for (const auto& f : body_formants) {
            validated_body.push_back(f.validate(sr));
        }

        SarangiConfig out;
        out.sample_rate_hz = sr;
        out.main_string_freqs_hz = freqs;
        out.active_string = active_string;
        out.bow_force = bf;
        out.bow_velocity = bv;
        out.bow_position = bp;
        out.string_damping = sd;
        out.bridge_coupling = bc;
        out.meend_glide_seconds = expr.glide_seconds();
        out.gamaka_rate_hz = expr.gamaka_rate_hz();
        out.gamaka_depth_cents = expr.gamaka_depth_cents();
        out.taraf_strings = std::move(validated_taraf);
        out.body_formants = std::move(validated_body);
        out.seed = seed;
        return out;
    }
};

namespace detail {

struct MainString {
    WaveguideDelay nut_out;
    WaveguideDelay nut_in;
    WaveguideDelay bridge_out;
    WaveguideDelay bridge_in;
    OnePoleLoss nut_loss;
    OnePoleLoss bridge_loss;
    double g_nut = 0.0;
    double g_bridge = 0.0;
    PitchExpression expr;

    MainString() noexcept = default;
    MainString(const SarangiConfig& cfg, double base_freq_hz, std::size_t max_delay)
        : nut_out(max_delay),
          nut_in(max_delay),
          bridge_out(max_delay),
          bridge_in(max_delay),
          nut_loss(cfg.string_damping),
          bridge_loss(detail::d_min(cfg.string_damping * 0.7, MAX_POLE_RADIUS)),
          g_nut(cfg.string_damping),
          g_bridge(detail::d_min(cfg.string_damping * 0.7, MAX_POLE_RADIUS)),
          expr(cfg.sample_rate_hz, base_freq_hz, cfg.meend_glide_seconds,
               cfg.gamaka_rate_hz, cfg.gamaka_depth_cents) {}

    MainString(const MainString&) = default;
    MainString& operator=(const MainString&) = default;
    MainString(MainString&&) noexcept = default;
    MainString& operator=(MainString&&) noexcept = default;
    ~MainString() noexcept {
        detail::secure_zero_scalar(g_nut);
        detail::secure_zero_scalar(g_bridge);
    }

    double phase_delay_samples(double freq_hz, double sr) const noexcept {
        double w = IND_TWO_PI * freq_hz / sr;
        if (w <= 0.0) return 0.0;
        double sw = 0.0, cw = 1.0;
        d_sincos(w, sw, cw);
        double d_nut = (g_nut > 0.0) ? (d_atan2(g_nut * sw, 1.0 - g_nut * cw) / w) : 0.0;
        double d_bridge = (g_bridge > 0.0) ? (d_atan2(g_bridge * sw, 1.0 - g_bridge * cw) / w) : 0.0;
        return d_nut + d_bridge;
    }

    void reset() noexcept {
        nut_out.reset();
        nut_in.reset();
        bridge_out.reset();
        bridge_in.reset();
        nut_loss.reset();
        bridge_loss.reset();
        expr.reset();
    }

    bool operator==(const MainString& o) const noexcept {
        return nut_out == o.nut_out && nut_in == o.nut_in &&
               bridge_out == o.bridge_out && bridge_in == o.bridge_in &&
               nut_loss == o.nut_loss && bridge_loss == o.bridge_loss &&
               g_nut == o.g_nut && g_bridge == o.g_bridge && expr == o.expr;
    }
};

struct TarafString {
    TarafStringConfig config;
    WaveguideDelay delay;
    OnePoleLoss loss;
    double last_wave = 0.0;

    TarafString() noexcept = default;
    TarafString(const TarafStringConfig& cfg, std::size_t max_delay)
        : config(cfg), delay(max_delay), loss(cfg.damping), last_wave(0.0) {}

    TarafString(const TarafString&) = default;
    TarafString& operator=(const TarafString&) = default;
    TarafString(TarafString&&) noexcept = default;
    TarafString& operator=(TarafString&&) noexcept = default;
    ~TarafString() noexcept {
        detail::secure_zero_scalar(config);
        detail::secure_zero_scalar(last_wave);
    }

    void reset() noexcept {
        delay.reset();
        loss.reset();
        last_wave = 0.0;
    }

    bool operator==(const TarafString& o) const noexcept {
        return config == o.config && delay == o.delay &&
               loss == o.loss && last_wave == o.last_wave;
    }
};

} // namespace detail

class Sarangi {
public:
    explicit Sarangi(const SarangiConfig& config) {
        SarangiConfig cfg = config.validate();
        std::size_t max_delay = static_cast<std::size_t>(
            detail::d_max(detail::d_ceil(cfg.sample_rate_hz / MIN_FREQ_HZ), 16.0));

        main_strings_.reserve(MAX_MAIN_STRINGS);
        for (std::size_t i = 0u; i < MAX_MAIN_STRINGS; ++i) {
            main_strings_.emplace_back(cfg, cfg.main_string_freqs_hz[i], max_delay);
        }

        taraf_strings_.reserve(MAX_TARAF_STRINGS);
        for (const auto& tc : cfg.taraf_strings) {
            std::size_t t_max = static_cast<std::size_t>(
                detail::d_ceil(cfg.sample_rate_hz / tc.freq_hz)) + 8u;
            if (t_max < 16u) t_max = 16u;
            if (t_max > max_delay) t_max = max_delay;
            taraf_strings_.emplace_back(tc, t_max);
        }

        body_formants_ = FormantBank(cfg.body_formants, cfg.sample_rate_hz);
        bridge_dc_ = DcBlocker(0.992);
        dc_blocker_ = DcBlocker(0.995);
        rng_ = SplitMix64(cfg.seed);

        sample_rate_hz_ = cfg.sample_rate_hz;
        active_string_ = cfg.active_string;
        bow_force_ = cfg.bow_force;
        bow_velocity_ = cfg.bow_velocity;
        bow_position_ = cfg.bow_position;
        bridge_coupling_ = cfg.bridge_coupling;
        seed_ = cfg.seed;
    }

    Sarangi(const Sarangi&) = default;
    Sarangi& operator=(const Sarangi&) = default;
    Sarangi(Sarangi&&) noexcept = default;
    Sarangi& operator=(Sarangi&&) noexcept = default;
    ~Sarangi() noexcept {
        detail::secure_zero_scalar(sample_rate_hz_);
        detail::secure_zero_scalar(active_string_);
        detail::secure_zero_scalar(bow_force_);
        detail::secure_zero_scalar(bow_velocity_);
        detail::secure_zero_scalar(bow_position_);
        detail::secure_zero_scalar(bridge_coupling_);
        detail::secure_zero_scalar(seed_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t active_string() const noexcept { return active_string_; }
    std::size_t taraf_count() const noexcept { return taraf_strings_.size(); }
    double bridge_coupling() const noexcept { return bridge_coupling_; }

    double taraf_wave_amplitude(std::size_t index) const {
        if (index >= taraf_strings_.size()) {
            detail::fail(Error::InvalidVoiceIndex, "index", "taraf index out of bounds");
        }
        return detail::d_abs(taraf_strings_[index].last_wave);
    }

    void select_main_string(std::size_t index) {
        if (index >= MAX_MAIN_STRINGS) {
            detail::fail(Error::InvalidVoiceIndex, "index", "main string index out of bounds");
        }
        active_string_ = index;
    }

    void set_bow(double force, double velocity) {
        double f = validate_range_finite("bow_force", force, 0.0, 2.0);
        double v = validate_range_finite("bow_velocity", velocity, -2.0, 2.0);
        bow_force_ = f;
        bow_velocity_ = v;
    }

    void set_bow_position(double position) {
        bow_position_ = validate_range_finite("bow_position", position, 0.02, 0.45);
    }

    void set_bridge_coupling(double coupling) {
        double k = validate_bridge_coupling("bridge_coupling", coupling);
        if (k < 0.0) {
            detail::fail(Error::OutOfRange, "bridge_coupling", "must be >= 0.0");
        }
        bridge_coupling_ = k;
    }

    void set_target_frequency(double freq_hz) {
        main_strings_[active_string_].expr.set_target_frequency(freq_hz);
    }
    void set_meend_cents(double cents) {
        main_strings_[active_string_].expr.set_meend_cents(cents);
    }
    void set_gamaka(double rate_hz, double depth_cents) {
        main_strings_[active_string_].expr.set_gamaka(rate_hz, depth_cents);
    }
    void trigger_murki(double depth_cents, double duration_seconds) {
        main_strings_[active_string_].expr.trigger_murki(depth_cents, duration_seconds);
    }

    void set_taraf_strings(const TarafStringConfig* configs, std::size_t count) {
        if (count > MAX_TARAF_STRINGS) {
            detail::fail(Error::LimitExceeded, "MAX_TARAF_STRINGS", "too many taraf strings");
        }
        if (count > 0u && configs == nullptr) {
            detail::fail(Error::NullPointer, "configs", "null taraf configs pointer");
        }
        std::size_t cfg_bytes = 0u;
        if (!detail::checked_mul(count, sizeof(TarafStringConfig), cfg_bytes)) {
            detail::fail(Error::CheckedOverflow, "count", "byte size overflow");
        }
        if (count > 0u && detail::ranges_overlap(configs, cfg_bytes, this, sizeof(*this))) {
            detail::fail(Error::BufferOverlap, "configs", "configs overlaps instrument");
        }

        std::vector<detail::TarafString> built;
        built.reserve(MAX_TARAF_STRINGS);
        std::size_t max_delay = static_cast<std::size_t>(
            detail::d_max(detail::d_ceil(sample_rate_hz_ / MIN_FREQ_HZ), 16.0));
        for (std::size_t i = 0u; i < count; ++i) {
            TarafStringConfig vc = configs[i].validate(sample_rate_hz_);
            std::size_t t_max = static_cast<std::size_t>(
                detail::d_ceil(sample_rate_hz_ / vc.freq_hz)) + 8u;
            if (t_max < 16u) t_max = 16u;
            if (t_max > max_delay) t_max = max_delay;
            built.emplace_back(vc, t_max);
        }
        taraf_strings_ = std::move(built);
    }

    void set_taraf_strings(const std::vector<TarafStringConfig>& configs) {
        set_taraf_strings(configs.empty() ? nullptr : configs.data(), configs.size());
    }

    void reset() noexcept {
        for (auto& s : main_strings_) s.reset();
        for (auto& t : taraf_strings_) t.reset();
        body_formants_.reset();
        bridge_dc_.reset();
        dc_blocker_.reset();
        rng_ = SplitMix64(seed_);
    }

    double process_sample() {
        double sr = sample_rate_hz_;
        std::size_t active_idx = active_string_;
        double bow_pos = bow_position_;
        double bow_force = bow_force_;
        double bow_vel = bow_velocity_;
        double k_global = bridge_coupling_;

        std::array<double, MAX_MAIN_STRINGS> from_nut{};
        std::array<double, MAX_MAIN_STRINGS> from_bridge{};
        std::array<double, MAX_MAIN_STRINGS> main_bridge_in{};

        for (std::size_t i = 0u; i < MAX_MAIN_STRINGS; ++i) {
            auto& s = main_strings_[i];
            double freq_hz = s.expr.next_freq_hz();
            double loss_delay = s.phase_delay_samples(freq_hz, sr);
            double total_delay = detail::d_max(sr / freq_hz - loss_delay, 4.0);
            double bridge_one_way = detail::d_max(0.5 * total_delay * bow_pos, 1.0);
            double nut_one_way = detail::d_max(0.5 * total_delay * (1.0 - bow_pos), 1.0);

            from_nut[i] = s.nut_in.read_fractional(nut_one_way);
            from_bridge[i] = s.bridge_in.read_fractional(bridge_one_way);

            double at_nut = s.nut_out.read_fractional(nut_one_way);
            double nut_reflected = -0.994 * s.nut_loss.process(at_nut);
            s.nut_in.push(nut_reflected);

            double at_bridge = s.bridge_out.read_fractional(bridge_one_way);
            main_bridge_in[i] = s.bridge_loss.process(at_bridge);
        }

        std::array<double, MAX_TARAF_STRINGS> taraf_in{};
        std::size_t n_taraf = taraf_strings_.size();

        double bridge_loss_adm = 10.0;
        double main_adm = 0.08;
        double total_adm = bridge_loss_adm + static_cast<double>(MAX_MAIN_STRINGS) * main_adm;
        double main_drive_raw = main_bridge_in[0] + main_bridge_in[1] + main_bridge_in[2];
        double main_drive = bridge_dc_.process(main_drive_raw);
        double weighted_sum = main_adm * main_drive;

        for (std::size_t i = 0u; i < n_taraf; ++i) {
            auto& t = taraf_strings_[i];
            double w_t = detail::IND_TWO_PI * t.config.freq_hz / sr;
            double loss_del = 0.0;
            if (t.config.damping > 0.0 && w_t > 0.0) {
                double sw = 0.0, cw = 1.0;
                detail::d_sincos(w_t, sw, cw);
                loss_del = detail::d_atan2(t.config.damping * sw, 1.0 - t.config.damping * cw) / w_t;
            }
            double del = detail::d_clamp(sr / t.config.freq_hz - loss_del, 1.0,
                                         static_cast<double>(t.delay.max_delay()));
            double raw = t.delay.read_fractional(del);
            double damped = t.loss.process(raw);
            double y_i = k_global * detail::d_abs(t.config.coupling) * 0.015;
            double pol = (t.config.coupling >= 0.0) ? 1.0 : -1.0;
            taraf_in[i] = damped;
            total_adm += y_i;
            weighted_sum += y_i * (pol * damped);
        }

        double v_junction = (2.0 * weighted_sum) / total_adm;
        if (!detail::d_isfinite(v_junction)) {
            detail::fail(Error::NonFiniteOutput, "v_junction", "non-finite bridge junction");
        }

        for (std::size_t i = 0u; i < n_taraf; ++i) {
            auto& t = taraf_strings_[i];
            double outgoing = 0.0;
            if (k_global == 0.0 || t.config.coupling == 0.0) {
                outgoing = 0.996 * taraf_in[i];
            } else {
                double pol = (t.config.coupling >= 0.0) ? 1.0 : -1.0;
                outgoing = detail::flush_unchecked(
                    detail::d_clamp(taraf_in[i] - pol * v_junction, -2.0, 2.0));
            }
            t.last_wave = outgoing;
            t.delay.push(outgoing);
        }

        double rosin_jitter = rng_.next_bipolar_f64() * 0.004 * bow_force;
        for (std::size_t i = 0u; i < MAX_MAIN_STRINGS; ++i) {
            auto& s = main_strings_[i];
            double v_bridge_reflected = (k_global == 0.0)
                                            ? (-0.992 * main_bridge_in[i])
                                            : ((v_junction - main_bridge_in[i]) * 0.992);
            s.bridge_in.push(safe_soft_clip(v_bridge_reflected));

            double nut_push = 0.0;
            double bridge_push = 0.0;
            if (i == active_idx && bow_force > 0.0) {
                double v_h = from_nut[i] + from_bridge[i];
                double v_rel = (bow_vel + rosin_jitter) - v_h;
                if (!detail::d_isfinite(v_rel)) {
                    detail::fail(Error::NonFiniteOutput, "v_rel", "non-finite bow relative velocity");
                }
                double slope = detail::d_clamp(1.15 - 0.42 * bow_force, 0.30, 1.15);
                double x_bow = detail::d_abs(v_rel * slope) + 0.68;
                double x2 = x_bow * x_bow;
                double x_inv4 = 1.0 / (x2 * x2);
                double bow_refl = detail::d_clamp(x_inv4, 0.02, 0.98) *
                                  (bow_force / (0.18 + bow_force));
                double v_delta = bow_refl * v_rel;
                nut_push = safe_soft_clip(from_bridge[i] + v_delta);
                bridge_push = safe_soft_clip(from_nut[i] + v_delta);
            } else {
                nut_push = safe_soft_clip(from_bridge[i]);
                bridge_push = safe_soft_clip(from_nut[i]);
            }
            s.nut_out.push(nut_push);
            s.bridge_out.push(bridge_push);
        }

        double taraf_avg = 0.0;
        if (n_taraf > 0u) {
            double sum = 0.0;
            for (std::size_t i = 0u; i < n_taraf; ++i) {
                sum += taraf_strings_[i].last_wave;
            }
            taraf_avg = sum / detail::d_sqrt(static_cast<double>(n_taraf));
        }
        double bridge_tap = 0.72 * main_drive + 0.28 * taraf_avg * k_global;
        double body = body_formants_.process(bridge_tap);
        double mixed = 0.45 * bridge_tap + 0.55 * body;
        double blocked = dc_blocker_.process(mixed);
        return safe_soft_clip(blocked * 1.25);
    }

    void render_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output", "null output buffer");
        }
        validate_block_len(len);
        std::size_t out_bytes = 0u;
        if (!detail::checked_mul(len, sizeof(double), out_bytes)) {
            detail::fail(Error::CheckedOverflow, "len", "byte size overflow");
        }
        if (detail::ranges_overlap(output, out_bytes, this, sizeof(*this))) {
            detail::fail(Error::BufferOverlap, "output", "output overlaps instrument");
        }
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = process_sample();
        }
    }

    void render_block(std::vector<double>& output) {
        validate_block_len(output.size());
        if (output.empty()) return;
        render_block(output.data(), output.size());
    }

    template <std::size_t N>
    void render_block(std::array<double, N>& output) {
        render_block(output.data(), N);
    }

    bool operator==(const Sarangi& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               active_string_ == o.active_string_ &&
               bow_force_ == o.bow_force_ &&
               bow_velocity_ == o.bow_velocity_ &&
               bow_position_ == o.bow_position_ &&
               bridge_coupling_ == o.bridge_coupling_ &&
               main_strings_ == o.main_strings_ &&
               taraf_strings_ == o.taraf_strings_ &&
               body_formants_ == o.body_formants_ &&
               bridge_dc_ == o.bridge_dc_ &&
               dc_blocker_ == o.dc_blocker_ &&
               rng_ == o.rng_ &&
               seed_ == o.seed_;
    }

private:
    double sample_rate_hz_ = 48000.0;
    std::size_t active_string_ = 0u;
    double bow_force_ = 0.85;
    double bow_velocity_ = 0.42;
    double bow_position_ = 0.21;
    double bridge_coupling_ = 0.65;
    std::vector<detail::MainString> main_strings_;
    std::vector<detail::TarafString> taraf_strings_;
    FormantBank body_formants_;
    DcBlocker bridge_dc_;
    DcBlocker dc_blocker_;
    SplitMix64 rng_;
    std::uint64_t seed_ = 0u;
};

// Rule-of-5 noexcept move invariants
static_assert(std::is_nothrow_move_constructible_v<SplitMix64>, "SplitMix64 must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<SplitMix64>, "SplitMix64 must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<WaveguideDelay>, "WaveguideDelay must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<WaveguideDelay>, "WaveguideDelay must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<OnePoleLoss>, "OnePoleLoss must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<OnePoleLoss>, "OnePoleLoss must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<DcBlocker>, "DcBlocker must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<DcBlocker>, "DcBlocker must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<FormantFilter>, "FormantFilter must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<FormantFilter>, "FormantFilter must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<FormantBank>, "FormantBank must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<FormantBank>, "FormantBank must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<PitchExpression>, "PitchExpression must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<PitchExpression>, "PitchExpression must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<Bansuri>, "Bansuri must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<Bansuri>, "Bansuri must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<Shehnai>, "Shehnai must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<Shehnai>, "Shehnai must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<Harmonium>, "Harmonium must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<Harmonium>, "Harmonium must be nothrow move-assignable");
static_assert(std::is_nothrow_move_constructible_v<Sarangi>, "Sarangi must be nothrow move-constructible");
static_assert(std::is_nothrow_move_assignable_v<Sarangi>, "Sarangi must be nothrow move-assignable");

} // namespace indian_wind_bowed_reed
} // namespace ca

#endif // CA_INDIAN_WIND_BOWED_REED_HPP

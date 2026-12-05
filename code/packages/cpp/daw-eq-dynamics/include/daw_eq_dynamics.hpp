// daw_eq_dynamics.hpp — DAW05 Studio 8-Band Parametric EQ, Compressor,
//                       Lookahead True-Peak Limiter, Noise Gate, and
//                       ITU-R BS.1770-4 Loudness Meter (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::daw_eq_dynamics`, matching the Rust `daw-eq-dynamics` and
// DAW05 specifications.
//
// Hardened for Zero-CVE & Family-1 invariants:
// - Direct <cfloat>, <cstddef>, <cstdint>, <cstring> includes (zero <cmath>).
// - Non-NULL, enum-domain, cap, Nyquist/Q/ratio/gain, and aliasing checks
//   BEFORE dereferencing or scanning samples.
// - Bounds checked BEFORE FTZ (1.0e-30); -0.0 canonicalized to +0.0.
// - Checked std::size_t arithmetic (CWE-190), zero-divisor guards (CWE-369),
//   <= FLT_MAX narrowing guard (CWE-681).
// - Heap-allocated large buffers (< 16 KiB stack frames), volatile zero-on-destroy.
// - Transactional fail-closed process_block APIs.
#ifndef CA_DAW_EQ_DYNAMICS_HPP
#define CA_DAW_EQ_DYNAMICS_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <deque>
#include <exception>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace ca {
namespace daw_eq_dynamics {

// ============================================================================
// Hardening Constants & Resource Caps (DAW05 / CWE-20 / CWE-400)
// ============================================================================

inline constexpr double MIN_SAMPLE_RATE_HZ = 1.0;
inline constexpr double MIN_LOUDNESS_SAMPLE_RATE_HZ = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ = 384000.0;
inline constexpr std::size_t MAX_CHANNELS = 16u;
inline constexpr std::size_t MAX_BLOCK_FRAMES = 65536u;
inline constexpr std::size_t MAX_EQ_BANDS = 8u;
inline constexpr double NYQUIST_GUARD_RATIO = 0.495;
inline constexpr double MIN_Q = 1.0e-4;
inline constexpr double MAX_Q = 1000.0;
inline constexpr double MIN_EQ_GAIN_DB = -36.0;
inline constexpr double MAX_EQ_GAIN_DB = 36.0;
inline constexpr double MIN_RATIO = 1.0;
inline constexpr double MAX_RATIO = 100.0;
inline constexpr double MIN_KNEE_DB = 0.0;
inline constexpr double MAX_KNEE_DB = 48.0;
inline constexpr double MAX_LOOKAHEAD_MS = 50.0;
inline constexpr double MIN_THRESHOLD_DB = -120.0;
inline constexpr double MAX_THRESHOLD_DB = 24.0;
inline constexpr double MIN_CEILING_DB = -60.0;
inline constexpr double MAX_CEILING_DB = 0.0;
inline constexpr double MIN_GATE_FLOOR_DB = -120.0;
inline constexpr double MAX_GATE_FLOOR_DB = 0.0;
inline constexpr double MIN_HYSTERESIS_DB = 0.0;
inline constexpr double MAX_HYSTERESIS_DB = 24.0;
inline constexpr double MAX_ATTACK_MS = 5000.0;
inline constexpr double MAX_HOLD_MS = 10000.0;
inline constexpr double MAX_RELEASE_MS = 10000.0;
inline constexpr double MIN_MAKEUP_DB = -36.0;
inline constexpr double MAX_MAKEUP_DB = 36.0;
inline constexpr double MIN_RMS_WINDOW_MS = 0.1;
inline constexpr double MAX_RMS_WINDOW_MS = 500.0;
inline constexpr double MIN_GAIN_DB = -144.0;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;
inline constexpr double SURROUND_WEIGHT = 1.4125375446227544;

// ============================================================================
// Error Taxonomy
// ============================================================================

enum class Error {
    NonFiniteInput = 0,
    OutOfRange,
    ZeroDivision,
    ZeroDimension,
    LimitExceeded,
    CheckedOverflow,
    UnstableFilter,
    ShapeMismatch,
    NonFiniteOutput,
    NullPointer
};

class EqDynamicsError : public std::exception {
public:
    EqDynamicsError(Error code, std::string field_or_detail = "")
        : code_(code), detail_(std::move(field_or_detail)) {}

    Error code() const noexcept { return code_; }
    const std::string& detail() const noexcept { return detail_; }
    const char* what() const noexcept override {
        return detail_.empty() ? "daw_eq_dynamics error" : detail_.c_str();
    }

private:
    Error code_;
    std::string detail_;
};

// ============================================================================
// Pure IEEE-754 Math & Hardening Helpers (Zero <cmath>)
// ============================================================================

namespace detail {

inline constexpr double PI = 3.14159265358979323846264338327950288;
inline constexpr double TWO_PI = 6.28318530717958647692528676655900577;
inline constexpr double INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double LN2HI = 0.693147180369123816490;
inline constexpr double LN2LO = 1.90821492927058770002e-10;
inline constexpr double LN10 = 2.30258509299404568401799145468436421;
inline constexpr double LOG2E = 1.44269504088896340735992468100189214;
inline constexpr double LOG10E = 0.434294481903251827651128918916605082;

inline std::uint64_t bits_of(double x) noexcept {
    std::uint64_t b = 0u;
    std::memcpy(&b, &x, sizeof(b));
    return b;
}

inline double double_of(std::uint64_t b) noexcept {
    double x = 0.0;
    std::memcpy(&x, &b, sizeof(x));
    return x;
}

inline bool isfinite_d(double x) noexcept {
    return ((bits_of(x) >> 52) & UINT64_C(0x7FF)) != UINT64_C(0x7FF);
}

inline bool isfinite_f(float x) noexcept {
    std::uint32_t b = 0u;
    std::memcpy(&b, &x, sizeof(b));
    return ((b >> 23) & UINT32_C(0xFF)) != UINT32_C(0xFF);
}

inline bool isnan_d(double x) noexcept { return x != x; }

inline int isinf_d(double x) noexcept {
    std::uint64_t b = bits_of(x);
    if (((b >> 52) & UINT64_C(0x7FF)) == UINT64_C(0x7FF) &&
        (b & UINT64_C(0xFFFFFFFFFFFFF)) == UINT64_C(0)) {
        return (b >> 63) ? -1 : 1;
    }
    return 0;
}

inline double inf_d() noexcept { return double_of(UINT64_C(0x7FF0000000000000)); }
inline double nan_d() noexcept { return double_of(UINT64_C(0x7FF8000000000000)); }

inline double d_fabs(double x) noexcept {
    return double_of(bits_of(x) & UINT64_C(0x7FFFFFFFFFFFFFFF));
}

inline double d_fmax(double a, double b) noexcept {
    if (isnan_d(a)) return b;
    if (isnan_d(b)) return a;
    return (a > b) ? a : b;
}

inline double d_fmin(double a, double b) noexcept {
    if (isnan_d(a)) return b;
    if (isnan_d(b)) return a;
    return (a < b) ? a : b;
}

inline double d_clamp(double x, double lo, double hi) noexcept {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

inline double d_trunc(double x) noexcept {
    if (!isfinite_d(x) || d_fabs(x) >= 4503599627370496.0) return x;
    return static_cast<double>(static_cast<long long>(x));
}

inline double d_floor(double x) noexcept {
    if (!isfinite_d(x)) return x;
    double t = d_trunc(x);
    return (t > x) ? (t - 1.0) : t;
}

inline double d_round(double x) noexcept {
    if (!isfinite_d(x)) return x;
    double t = d_trunc(x);
    double f = x - t;
    if (f >= 0.5) return t + 1.0;
    if (f <= -0.5) return t - 1.0;
    return t;
}

inline double two_pow(int n) noexcept {
    return double_of(static_cast<std::uint64_t>(n + 1023) << 52);
}

inline double d_ldexp(double x, int n) noexcept {
    if (x == 0.0 || !isfinite_d(x)) return x;
    while (n > 512) {
        x *= two_pow(512);
        n -= 512;
        if (isinf_d(x) != 0) return x;
    }
    while (n < -512) {
        x *= two_pow(-512);
        n += 512;
        if (x == 0.0) return x;
    }
    return x * two_pow(n);
}

inline double d_frexp(double x, int& out_exp) noexcept {
    if (x == 0.0 || !isfinite_d(x)) {
        out_exp = 0;
        return x;
    }
    std::uint64_t b = bits_of(x);
    int e = static_cast<int>((b >> 52) & UINT64_C(0x7FF));
    if (e == 0) {
        x *= 18014398509481984.0;
        b = bits_of(x);
        e = static_cast<int>((b >> 52) & UINT64_C(0x7FF)) - 54;
    }
    out_exp = e - 1022;
    b = (b & ~(UINT64_C(0x7FF) << 52)) | (UINT64_C(1022) << 52);
    return double_of(b);
}

inline double d_sqrt(double x) noexcept {
    if (isnan_d(x)) return x;
    if (x < 0.0) return nan_d();
    if (x == 0.0 || isinf_d(x) == 1) return x;
    int e = 0;
    double f = d_frexp(x, e);
    if ((e & 1) != 0) {
        f *= 2.0;
        e -= 1;
    }
    double y = d_ldexp(0.5 + 0.5 * f, e / 2);
    for (int i = 0; i < 6; ++i) {
        y = 0.5 * (y + x / y);
    }
    return y;
}

inline void d_sincos(double x, double& sin_out, double& cos_out) noexcept {
    constexpr double PIO2_HI = 1.57079632673412561417;
    constexpr double PIO2_LO = 6.07710050650619224932e-11;
    if (!isfinite_d(x)) {
        sin_out = nan_d();
        cos_out = nan_d();
        return;
    }
    if (d_fabs(x) > 1.0e6) {
        auto turns = static_cast<std::int64_t>(x / TWO_PI);
        x -= static_cast<double>(turns) * TWO_PI;
    }
    double q_raw = x * INV_PIO2;
    auto q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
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
        case 0: sin_out = s;  cos_out = c;  break;
        case 1: sin_out = c;  cos_out = -s; break;
        case 2: sin_out = -s; cos_out = -c; break;
        default: sin_out = -c; cos_out = s; break;
    }
}

inline double d_tan(double x) noexcept {
    double s = 0.0, c = 0.0;
    d_sincos(x, s, c);
    if (!isfinite_d(s) || !isfinite_d(c)) return nan_d();
    if (d_fabs(c) < 1.0e-15) return inf_d();
    return s / c;
}

inline double d_exp(double x) noexcept {
    if (isnan_d(x)) return x;
    if (x > 709.782712893384) return inf_d();
    if (x < -745.133219101941) return 0.0;
    double kd = d_round(x * LOG2E);
    int k = static_cast<int>(kd);
    double r = (x - kd * LN2HI) - kd * LN2LO;
    double p = 1.0;
    for (int i = 14; i >= 1; --i) {
        p = 1.0 + r * p / static_cast<double>(i);
    }
    return d_ldexp(p, k);
}

inline double d_log(double x) noexcept {
    if (isnan_d(x)) return x;
    if (x < 0.0) return nan_d();
    if (x == 0.0) return -inf_d();
    if (isinf_d(x) == 1) return x;
    int e = 0;
    double f = d_frexp(x, e);
    if (f < 0.7071067811865476) {
        f *= 2.0;
        e -= 1;
    }
    double s = (f - 1.0) / (f + 1.0);
    double z = s * s;
    double poly = 0.0;
    for (int k = 13; k >= 0; --k) {
        poly = poly * z + 1.0 / (2.0 * static_cast<double>(k) + 1.0);
    }
    auto ed = static_cast<double>(e);
    return (ed * LN2HI + 2.0 * s * poly) + ed * LN2LO;
}

inline double d_log10(double x) noexcept { return d_log(x) * LOG10E; }

inline double d_pow10(double x) noexcept {
    if (x == 0.0) return 1.0;
    return d_exp(x * LN10);
}

inline double d_pow_pos(double base, double exponent) noexcept {
    if (exponent == 0.0 || base == 1.0) return 1.0;
    if (base <= 0.0 || !isfinite_d(base) || !isfinite_d(exponent)) return nan_d();
    return d_exp(exponent * d_log(base));
}

inline void secure_zero_bytes(void* p, std::size_t bytes) noexcept {
    if (p != nullptr && bytes > 0u) {
        volatile unsigned char* vp = static_cast<volatile unsigned char*>(p);
        for (std::size_t i = 0u; i < bytes; ++i) {
            vp[i] = 0u;
        }
    }
}

template <typename T>
inline void secure_zero_vec(std::vector<T>& v) noexcept {
    if (!v.empty()) {
        secure_zero_bytes(v.data(), v.size() * sizeof(T));
    }
}

inline bool checked_mul(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > SIZE_MAX / a) return false;
    out = a * b;
    return true;
}

inline bool ptrs_overlap(const void* a, const void* b, std::size_t frames) noexcept {
    if (a == b) return true;
#ifdef UINTPTR_MAX
    if (frames > 0u && a != nullptr && b != nullptr) {
        std::size_t span = 0u;
        if (!checked_mul(frames, sizeof(double), span)) return true;
        auto ua = reinterpret_cast<std::uintptr_t>(a);
        auto ub = reinterpret_cast<std::uintptr_t>(b);
        return (ua < ub) ? ((ub - ua) < static_cast<std::uintptr_t>(span))
                         : ((ua - ub) < static_cast<std::uintptr_t>(span));
    }
#else
    (void)frames;
#endif
    return false;
}

inline double flush_denormal_unchecked(double x) noexcept {
    if (!isfinite_d(x) || x == 0.0 || d_fabs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline double validate_finite(const char* field, double value) {
    if (!isfinite_d(value)) {
        throw EqDynamicsError(Error::NonFiniteInput, field);
    }
    return value;
}

inline double validate_range(const char* field, double value, double lo, double hi) {
    double v = validate_finite(field, value);
    if (v < lo || v > hi) {
        throw EqDynamicsError(Error::OutOfRange, field);
    }
    return flush_denormal_unchecked(v);
}

inline double validate_positive_nonzero(const char* field, double value, double lo, double hi) {
    double v = validate_finite(field, value);
    if (v == 0.0) {
        throw EqDynamicsError(Error::ZeroDivision, field);
    }
    if (v < SUBNORMAL_THRESHOLD || v < lo || v > hi) {
        throw EqDynamicsError(Error::OutOfRange, field);
    }
    return v;
}

inline double validate_sample_rate(double sample_rate_hz) {
    double rate = validate_positive_nonzero(
        "sample_rate_hz", sample_rate_hz, MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ);
    if (!isfinite_d(1.0 / rate)) {
        throw EqDynamicsError(Error::OutOfRange, "sample_rate_hz");
    }
    return rate;
}

inline double validate_loudness_sample_rate(double sample_rate_hz) {
    return validate_positive_nonzero(
        "sample_rate_hz", sample_rate_hz, MIN_LOUDNESS_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ);
}

inline std::size_t validate_channels(std::size_t channels) {
    if (channels == 0u) {
        throw EqDynamicsError(Error::ZeroDimension, "channels");
    }
    if (channels > MAX_CHANNELS) {
        throw EqDynamicsError(Error::LimitExceeded, "MAX_CHANNELS");
    }
    return channels;
}

inline double time_constant_coeff(double ms, double sample_rate_hz) noexcept {
    if (ms <= 0.0) return 0.0;
    double samples = (ms * 0.001) * sample_rate_hz;
    if (samples <= 0.0 || !isfinite_d(samples)) return 0.0;
    return d_clamp(d_exp(-1.0 / samples), 0.0, 1.0);
}

inline std::size_t validate_mutable_block_ptrs(std::size_t expected_channels,
                                               double* const* channels,
                                               std::size_t channel_count,
                                               std::size_t frames) {
    if (channel_count != expected_channels) {
        throw EqDynamicsError(Error::ShapeMismatch, "channel count mismatch");
    }
    if (frames > MAX_BLOCK_FRAMES) {
        throw EqDynamicsError(Error::LimitExceeded, "MAX_BLOCK_FRAMES");
    }
    if (channels == nullptr) {
        throw EqDynamicsError(Error::NullPointer, "channels");
    }
    if (frames == 0u) return 0u;
    for (std::size_t c = 0u; c < channel_count; ++c) {
        if (channels[c] == nullptr) {
            throw EqDynamicsError(Error::NullPointer, "channel buffer");
        }
    }
    for (std::size_t c = 0u; c < channel_count; ++c) {
        for (std::size_t c2 = c + 1u; c2 < channel_count; ++c2) {
            if (ptrs_overlap(channels[c], channels[c2], frames)) {
                throw EqDynamicsError(Error::ShapeMismatch, "aliased mutable channels");
            }
        }
    }
    for (std::size_t c = 0u; c < channel_count; ++c) {
        for (std::size_t f = 0u; f < frames; ++f) {
            (void)validate_finite("sample", channels[c][f]);
        }
    }
    return frames;
}

inline std::size_t validate_readonly_block_ptrs(std::size_t expected_channels,
                                                const double* const* channels,
                                                std::size_t channel_count,
                                                std::size_t frames) {
    if (channel_count != expected_channels) {
        throw EqDynamicsError(Error::ShapeMismatch, "channel count mismatch");
    }
    if (frames > MAX_BLOCK_FRAMES) {
        throw EqDynamicsError(Error::LimitExceeded, "MAX_BLOCK_FRAMES");
    }
    if (channels == nullptr) {
        throw EqDynamicsError(Error::NullPointer, "channels");
    }
    if (frames == 0u) return 0u;
    for (std::size_t c = 0u; c < channel_count; ++c) {
        if (channels[c] == nullptr) {
            throw EqDynamicsError(Error::NullPointer, "channel buffer");
        }
        for (std::size_t f = 0u; f < frames; ++f) {
            (void)validate_finite("sample", channels[c][f]);
        }
    }
    return frames;
}

inline void validate_sidechain_ptrs(std::size_t main_channels,
                                    double* const* main_bufs,
                                    std::size_t frames,
                                    const double* const* sidechain,
                                    std::size_t sidechain_channels) {
    if (sidechain == nullptr) {
        if (sidechain_channels != 0u) {
            throw EqDynamicsError(Error::NullPointer, "sidechain");
        }
        return;
    }
    if (sidechain_channels == 0u ||
        (sidechain_channels != 1u && sidechain_channels != main_channels)) {
        throw EqDynamicsError(Error::ShapeMismatch, "sidechain channel count");
    }
    if (frames == 0u) return;
    for (std::size_t s = 0u; s < sidechain_channels; ++s) {
        if (sidechain[s] == nullptr) {
            throw EqDynamicsError(Error::NullPointer, "sidechain buffer");
        }
        for (std::size_t c = 0u; c < main_channels; ++c) {
            if (ptrs_overlap(main_bufs[c], sidechain[s], frames)) {
                throw EqDynamicsError(Error::ShapeMismatch, "aliased sidechain buffer");
            }
        }
    }
    for (std::size_t s = 0u; s < sidechain_channels; ++s) {
        for (std::size_t f = 0u; f < frames; ++f) {
            (void)validate_finite("sidechain_sample", sidechain[s][f]);
        }
    }
}

inline std::size_t validate_mutable_audio_vecs(std::size_t expected_channels,
                                               std::vector<std::vector<double>>& channels) {
    if (channels.size() != expected_channels) {
        throw EqDynamicsError(Error::ShapeMismatch, "channel count mismatch");
    }
    std::size_t frames = channels.empty() ? 0u : channels[0].size();
    if (frames > MAX_BLOCK_FRAMES) {
        throw EqDynamicsError(Error::LimitExceeded, "MAX_BLOCK_FRAMES");
    }
    for (const auto& ch : channels) {
        if (ch.size() != frames) {
            throw EqDynamicsError(Error::ShapeMismatch, "channel length mismatch");
        }
        for (double s : ch) {
            (void)validate_finite("sample", s);
        }
    }
    return frames;
}

inline std::size_t validate_readonly_audio_vecs(std::size_t expected_channels,
                                                const std::vector<std::vector<double>>& channels) {
    if (channels.size() != expected_channels) {
        throw EqDynamicsError(Error::ShapeMismatch, "channel count mismatch");
    }
    std::size_t frames = channels.empty() ? 0u : channels[0].size();
    if (frames > MAX_BLOCK_FRAMES) {
        throw EqDynamicsError(Error::LimitExceeded, "MAX_BLOCK_FRAMES");
    }
    for (const auto& ch : channels) {
        if (ch.size() != frames) {
            throw EqDynamicsError(Error::ShapeMismatch, "channel length mismatch");
        }
        for (double s : ch) {
            (void)validate_finite("sample", s);
        }
    }
    return frames;
}

inline void validate_sidechain_vecs(std::size_t main_channels,
                                    const std::vector<std::vector<double>>& main_bufs,
                                    std::size_t expected_frames,
                                    const std::vector<std::vector<double>>& sidechain) {
    if (sidechain.empty() || (sidechain.size() != 1u && sidechain.size() != main_channels)) {
        throw EqDynamicsError(Error::ShapeMismatch, "sidechain channel count");
    }
    if (&sidechain == &main_bufs) {
        throw EqDynamicsError(Error::ShapeMismatch, "aliased sidechain vector");
    }
    for (const auto& ch : sidechain) {
        if (ch.size() != expected_frames) {
            throw EqDynamicsError(Error::ShapeMismatch, "sidechain length mismatch");
        }
        for (double s : ch) {
            (void)validate_finite("sidechain_sample", s);
        }
    }
}

struct ScaledPower {
    double scale = 0.0;
    double scaled_val = 0.0;

    void add_weighted(ScaledPower other, double weight) noexcept {
        if (weight <= 0.0 || other.scale <= 0.0 || other.scaled_val <= 0.0) return;
        if (scale == 0.0) {
            scale = other.scale;
            scaled_val = weight * other.scaled_val;
        } else if (other.scale > scale) {
            double r = scale / other.scale;
            scaled_val = scaled_val * (r * r) + weight * other.scaled_val;
            scale = other.scale;
        } else {
            double r = other.scale / scale;
            scaled_val += weight * other.scaled_val * (r * r);
        }
    }

    ScaledPower div_count(std::uint64_t count) const noexcept {
        if (count == 0u || scale <= 0.0 || scaled_val <= 0.0) return ScaledPower{};
        return ScaledPower{scale, scaled_val / static_cast<double>(count)};
    }

    double ema_step(double coeff, ScaledPower sample) {
        double new_scale = d_fmax(scale, sample.scale);
        if (new_scale <= 0.0) {
            *this = ScaledPower{};
            return 0.0;
        }
        double r_prev = scale / new_scale;
        double r_in = sample.scale / new_scale;
        double next_scaled = coeff * scaled_val * (r_prev * r_prev) +
                             (1.0 - coeff) * sample.scaled_val * (r_in * r_in);
        if (!isfinite_d(next_scaled)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "rms_ema");
        }
        double level = new_scale * d_sqrt(d_fmax(next_scaled, 0.0));
        if (!isfinite_d(level)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "rms_level");
        }
        if (level == 0.0 || level < SUBNORMAL_THRESHOLD) {
            *this = ScaledPower{};
            return 0.0;
        }
        scale = level;
        scaled_val = 1.0;
        return level;
    }

    std::optional<double> to_lufs() const {
        if (scale <= 0.0 || scaled_val <= 0.0) return std::nullopt;
        double log10_power = 2.0 * d_log10(scale) + d_log10(scaled_val);
        double lufs = -0.691 + 10.0 * log10_power;
        if (!isfinite_d(lufs)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "lufs");
        }
        return lufs;
    }
};

struct ScaledSqAccum {
    double scale = 0.0;
    double scaled_sum_sq = 0.0;

    void reset() noexcept {
        scale = 0.0;
        scaled_sum_sq = 0.0;
    }

    void add_sample(double x) noexcept {
        double a = d_fabs(x);
        if (a == 0.0) return;
        if (scale == 0.0) {
            scale = a;
            scaled_sum_sq = 1.0;
        } else if (a > scale) {
            double ratio = scale / a;
            scaled_sum_sq = scaled_sum_sq * (ratio * ratio) + 1.0;
            scale = a;
        } else {
            double ratio = a / scale;
            scaled_sum_sq += ratio * ratio;
        }
    }

    double mean_rms(std::uint64_t count) const {
        if (count == 0u || scale <= 0.0 || scaled_sum_sq <= 0.0) return 0.0;
        double val = scale * d_sqrt(scaled_sum_sq / static_cast<double>(count));
        if (!isfinite_d(val)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "mean_rms");
        }
        return flush_denormal_unchecked(val);
    }

    ScaledPower mean_power(std::size_t count) const noexcept {
        if (count == 0u || scale <= 0.0 || scaled_sum_sq <= 0.0) return ScaledPower{};
        return ScaledPower{scale, scaled_sum_sq / static_cast<double>(count)};
    }
};

inline constexpr double TRUE_PEAK_PHASES[3][4] = {
    {-0.0703125, 0.8671875, 0.2265625, -0.0234375},
    {-0.0625,    0.5625,    0.5625,    -0.0625},
    {-0.0234375, 0.2265625, 0.8671875, -0.0703125}
};

inline double eval_polyphase_window(const std::array<double, 4>& w) {
    double scale = d_fmax(d_fmax(d_fabs(w[0]), d_fabs(w[1])),
                          d_fmax(d_fabs(w[2]), d_fabs(w[3])));
    if (scale == 0.0) return 0.0;
    double denom = (scale > 1.0e150) ? scale : 1.0;
    double x0 = w[0] / denom, x1 = w[1] / denom, x2 = w[2] / denom, x3 = w[3] / denom;
    double peak = 0.0;
    for (std::size_t p = 0u; p < 3u; ++p) {
        const double* c = TRUE_PEAK_PHASES[p];
        double interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
        if (!isfinite_d(interp)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "polyphase_true_peak");
        }
        double ia = d_fabs(interp);
        if (ia > peak) peak = ia;
    }
    return peak;
}

inline double eval_polyphase_window_saturating(const std::array<double, 4>& w) noexcept {
    double scale = d_fmax(d_fmax(d_fabs(w[0]), d_fabs(w[1])),
                          d_fmax(d_fabs(w[2]), d_fabs(w[3])));
    if (scale == 0.0) return 0.0;
    double denom = (scale > 1.0e150) ? scale : 1.0;
    double x0 = w[0] / denom, x1 = w[1] / denom, x2 = w[2] / denom, x3 = w[3] / denom;
    double peak = 0.0;
    for (std::size_t p = 0u; p < 3u; ++p) {
        const double* c = TRUE_PEAK_PHASES[p];
        double interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
        double ia = isfinite_d(interp) ? d_fabs(interp) : DBL_MAX;
        if (ia > peak) peak = ia;
    }
    return peak;
}

inline double verify_biquad_poles(double a1, double a2) {
    if (!isfinite_d(a1) || !isfinite_d(a2)) {
        throw EqDynamicsError(Error::UnstableFilter, "non-finite denominator coefficients");
    }
    if (d_fabs(a2) >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0) {
        throw EqDynamicsError(Error::UnstableFilter, "Jury stability triangle violated");
    }
    double disc = a1 * a1 - 4.0 * a2;
    double max_radius = 0.0;
    if (disc < 0.0) {
        if (a2 < 0.0) {
            throw EqDynamicsError(Error::UnstableFilter, "negative a2 with negative discriminant");
        }
        max_radius = d_sqrt(a2);
    } else {
        max_radius = (d_fabs(a1) + d_sqrt(disc)) * 0.5;
    }
    if (!isfinite_d(max_radius) || max_radius >= 1.0) {
        throw EqDynamicsError(Error::UnstableFilter, "pole radius >= 1.0");
    }
    return max_radius;
}

} // namespace detail

// ============================================================================
// Public Scalar & True-Peak Helpers
// ============================================================================

inline double flush_denormal(double x) {
    if (!detail::isfinite_d(x)) {
        throw EqDynamicsError(Error::NonFiniteOutput, "flush_denormal");
    }
    return detail::flush_denormal_unchecked(x);
}

inline float narrow_float(double x) {
    if (!detail::isfinite_d(x)) {
        throw EqDynamicsError(Error::NonFiniteInput, "narrow_float");
    }
    if (detail::d_fabs(x) > static_cast<double>(FLT_MAX)) {
        throw EqDynamicsError(Error::OutOfRange, "narrow_float");
    }
    if (x == 0.0 || detail::d_fabs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0f;
    }
    auto f = static_cast<float>(x);
    if (!detail::isfinite_f(f)) {
        throw EqDynamicsError(Error::NonFiniteOutput, "narrow_float");
    }
    if (f == 0.0f || (f > -FLT_MIN && f < FLT_MIN)) {
        return 0.0f;
    }
    return f;
}

inline double db_to_linear(double db) {
    double d = detail::validate_finite("db", db);
    double lin = detail::d_pow10(d / 20.0);
    if (!detail::isfinite_d(lin)) {
        throw EqDynamicsError(Error::OutOfRange, "db");
    }
    return detail::flush_denormal_unchecked(lin);
}

inline double linear_to_db_floored(double amp, double floor_db) {
    if (!detail::isfinite_d(amp) || !detail::isfinite_d(floor_db)) {
        throw EqDynamicsError(Error::NonFiniteInput, "linear_to_db_floored");
    }
    double clean_floor = detail::flush_denormal_unchecked(floor_db);
    if (amp <= 0.0) return clean_floor;
    double db = 20.0 * detail::d_log10(amp);
    if (!detail::isfinite_d(db)) {
        throw EqDynamicsError(Error::NonFiniteOutput, "linear_to_db_floored");
    }
    return detail::flush_denormal_unchecked(detail::d_fmax(db, clean_floor));
}

inline std::size_t ms_to_samples(const char* field, double ms, double max_ms, double sample_rate_hz) {
    double validated_ms = detail::validate_range(field, ms, 0.0, max_ms);
    double rate = detail::validate_sample_rate(sample_rate_hz);
    if (validated_ms == 0.0) return 0u;
    double raw = (validated_ms * 0.001) * rate;
    if (!detail::isfinite_d(raw) || raw < 0.0) {
        throw EqDynamicsError(Error::CheckedOverflow, field);
    }
    double rounded = detail::d_round(raw);
    if (!detail::isfinite_d(rounded) || rounded < 0.0 ||
        rounded > static_cast<double>(SIZE_MAX)) {
        throw EqDynamicsError(Error::CheckedOverflow, field);
    }
    return static_cast<std::size_t>(rounded);
}

inline double measure_true_peak(const double* const* channels,
                                std::size_t channel_count,
                                std::size_t frames) {
    (void)detail::validate_channels(channel_count);
    (void)detail::validate_readonly_block_ptrs(channel_count, channels, channel_count, frames);
    double peak = 0.0;
    for (std::size_t c = 0u; c < channel_count; ++c) {
        const double* ch = channels[c];
        for (std::size_t i = 0u; i < frames; ++i) {
            double a = detail::d_fabs(ch[i]);
            if (a > peak) peak = a;
        }
        if (frames >= 2u) {
            for (std::size_t i = 0u; i < frames; ++i) {
                double s0 = (i == 0u) ? 0.0 : ch[i - 1u];
                double s1 = ch[i];
                double s2 = (i + 1u < frames) ? ch[i + 1u] : 0.0;
                double s3 = (i + 2u < frames) ? ch[i + 2u] : 0.0;
                double tp = detail::eval_polyphase_window({s0, s1, s2, s3});
                if (tp > peak) peak = tp;
            }
        }
    }
    return detail::flush_denormal_unchecked(peak);
}

inline double measure_true_peak(const std::vector<std::vector<double>>& channels) {
    if (channels.empty()) {
        throw EqDynamicsError(Error::ZeroDimension, "channels");
    }
    if (channels.size() > MAX_CHANNELS) {
        throw EqDynamicsError(Error::LimitExceeded, "MAX_CHANNELS");
    }
    std::size_t frames = detail::validate_readonly_audio_vecs(channels.size(), channels);
    double peak = 0.0;
    for (const auto& ch : channels) {
        for (double s : ch) {
            double a = detail::d_fabs(s);
            if (a > peak) peak = a;
        }
        if (frames >= 2u) {
            for (std::size_t i = 0u; i < frames; ++i) {
                double s0 = (i == 0u) ? 0.0 : ch[i - 1u];
                double s1 = ch[i];
                double s2 = (i + 1u < frames) ? ch[i + 1u] : 0.0;
                double s3 = (i + 2u < frames) ? ch[i + 2u] : 0.0;
                double tp = detail::eval_polyphase_window({s0, s1, s2, s3});
                if (tp > peak) peak = tp;
            }
        }
    }
    return detail::flush_denormal_unchecked(peak);
}

// ============================================================================
// 1. 8-Band Parametric EQ
// ============================================================================

enum class EqBandType {
    Hpf = 0,
    Lpf = 1,
    Bandpass = 2,
    Notch = 3,
    Peaking = 4,
    LowShelf = 5,
    HighShelf = 6
};

enum class EqTopology {
    ZdfSvf = 0,
    BiquadDf2t = 1
};

struct EqBand {
    bool enabled = true;
    EqBandType band_type = EqBandType::Peaking;
    EqTopology topology = EqTopology::ZdfSvf;
    double freq_hz = 1000.0;
    double q = 0.70710678118654752440;
    double gain_db = 0.0;
};

namespace detail {

struct BiquadCoeffs {
    double b0 = 1.0, b1 = 0.0, b2 = 0.0, a1 = 0.0, a2 = 0.0;
    double max_pole_radius = 0.0;
};

struct SvfCoeffs {
    double a1 = 0.0, a2 = 0.0, a3 = 0.0, m0 = 1.0, m1 = 0.0, m2 = 0.0;
    double max_pole_radius = 0.0;
};

struct DesignedCoeffs {
    EqTopology topology = EqTopology::ZdfSvf;
    SvfCoeffs svf{};
    BiquadCoeffs biquad{};

    double max_pole_radius() const noexcept {
        return (topology == EqTopology::ZdfSvf) ? svf.max_pole_radius : biquad.max_pole_radius;
    }
};

struct BandChannelState {
    double z1 = 0.0;
    double z2 = 0.0;
};

inline bool is_valid_band_type(EqBandType bt) noexcept {
    return bt == EqBandType::Hpf || bt == EqBandType::Lpf || bt == EqBandType::Bandpass ||
           bt == EqBandType::Notch || bt == EqBandType::Peaking ||
           bt == EqBandType::LowShelf || bt == EqBandType::HighShelf;
}

inline bool is_valid_topology(EqTopology t) noexcept {
    return t == EqTopology::ZdfSvf || t == EqTopology::BiquadDf2t;
}

inline DesignedCoeffs design_svf(double fs,
                                 EqBandType band_type,
                                 double freq_hz,
                                 double q,
                                 double gain_db) {
    double g0 = d_tan(PI * freq_hz / fs);
    double amp = d_pow10(gain_db / 40.0);
    if (!isfinite_d(g0) || g0 <= 0.0 || !isfinite_d(amp) || amp <= 0.0) {
        throw EqDynamicsError(Error::UnstableFilter, "non-finite or non-positive SVF warp/gain");
    }
    double g = g0;
    double k = 1.0 / q;
    double m0 = 0.0, m1 = 0.0, m2 = 0.0;
    switch (band_type) {
        case EqBandType::Lpf:       m0 = 0.0; m1 = 0.0; m2 = 1.0; break;
        case EqBandType::Hpf:       m0 = 1.0; m1 = -k; m2 = -1.0; break;
        case EqBandType::Bandpass:  m0 = 0.0; m1 = k; m2 = 0.0; break;
        case EqBandType::Notch:     m0 = 1.0; m1 = -k; m2 = 0.0; break;
        case EqBandType::Peaking:
            k = 1.0 / (q * amp);
            m0 = 1.0; m1 = k * (amp * amp - 1.0); m2 = 0.0;
            break;
        case EqBandType::LowShelf:
            g = g0 / d_sqrt(amp);
            m0 = 1.0; m1 = k * (amp - 1.0); m2 = amp * amp - 1.0;
            break;
        case EqBandType::HighShelf:
            g = g0 * d_sqrt(amp);
            m0 = amp * amp; m1 = k * (1.0 - amp) * amp; m2 = 1.0 - amp * amp;
            break;
    }
    double d0 = 1.0 + g * (g + k);
    if (!isfinite_d(d0) || d0 <= 0.0) {
        throw EqDynamicsError(Error::UnstableFilter, "SVF denominator non-positive");
    }
    double a1 = 1.0 / d0;
    double a2 = g * a1;
    double a3 = g * a2;
    double a1_eq = (2.0 * (g * g - 1.0)) / d0;
    double a2_eq = (1.0 - k * g + g * g) / d0;
    double max_r = verify_biquad_poles(a1_eq, a2_eq);

    DesignedCoeffs dc{};
    dc.topology = EqTopology::ZdfSvf;
    dc.svf = SvfCoeffs{a1, a2, a3, m0, m1, m2, max_r};
    return dc;
}

inline DesignedCoeffs design_biquad(double fs,
                                    EqBandType band_type,
                                    double freq_hz,
                                    double q,
                                    double gain_db) {
    double w0 = (2.0 * PI * freq_hz) / fs;
    double sin_w0 = 0.0, cos_w0 = 0.0;
    d_sincos(w0, sin_w0, cos_w0);
    double alpha = sin_w0 / (2.0 * q);
    double amp = d_pow10(gain_db / 40.0);
    if (!isfinite_d(alpha) || !isfinite_d(amp) || amp <= 0.0) {
        throw EqDynamicsError(Error::UnstableFilter, "non-finite RBJ biquad parameters");
    }

    double b0 = 0.0, b1 = 0.0, b2 = 0.0, a0 = 1.0, a1 = 0.0, a2 = 0.0;
    switch (band_type) {
        case EqBandType::Lpf:
            b0 = (1.0 - cos_w0) * 0.5; b1 = 1.0 - cos_w0; b2 = b0;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case EqBandType::Hpf:
            b0 = (1.0 + cos_w0) * 0.5; b1 = -(1.0 + cos_w0); b2 = b0;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case EqBandType::Bandpass:
            b0 = alpha; b1 = 0.0; b2 = -alpha;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case EqBandType::Notch:
            b0 = 1.0; b1 = -2.0 * cos_w0; b2 = 1.0;
            a0 = 1.0 + alpha; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha;
            break;
        case EqBandType::Peaking:
            b0 = 1.0 + alpha * amp; b1 = -2.0 * cos_w0; b2 = 1.0 - alpha * amp;
            a0 = 1.0 + alpha / amp; a1 = -2.0 * cos_w0; a2 = 1.0 - alpha / amp;
            break;
        case EqBandType::LowShelf: {
            double tsa = 2.0 * d_sqrt(amp) * alpha;
            b0 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 + tsa);
            b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos_w0);
            b2 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 - tsa);
            a0 = (amp + 1.0) + (amp - 1.0) * cos_w0 + tsa;
            a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cos_w0);
            a2 = (amp + 1.0) + (amp - 1.0) * cos_w0 - tsa;
            break;
        }
        case EqBandType::HighShelf: {
            double tsa = 2.0 * d_sqrt(amp) * alpha;
            b0 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 + tsa);
            b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos_w0);
            b2 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 - tsa);
            a0 = (amp + 1.0) - (amp - 1.0) * cos_w0 + tsa;
            a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cos_w0);
            a2 = (amp + 1.0) - (amp - 1.0) * cos_w0 - tsa;
            break;
        }
    }

    if (!isfinite_d(a0) || a0 == 0.0) {
        throw EqDynamicsError(Error::ZeroDivision, "a0");
    }
    double inv_a0 = 1.0 / a0;
    double b0n = b0 * inv_a0, b1n = b1 * inv_a0, b2n = b2 * inv_a0;
    double a1n = a1 * inv_a0, a2n = a2 * inv_a0;
    if (!isfinite_d(b0n) || !isfinite_d(b1n) || !isfinite_d(b2n)) {
        throw EqDynamicsError(Error::UnstableFilter, "non-finite biquad numerator");
    }
    double max_r = verify_biquad_poles(a1n, a2n);
    DesignedCoeffs dc{};
    dc.topology = EqTopology::BiquadDf2t;
    dc.biquad = BiquadCoeffs{b0n, b1n, b2n, a1n, a2n, max_r};
    return dc;
}

inline DesignedCoeffs design_band_coeffs(double sample_rate_hz, EqBand& band) {
    if (!is_valid_band_type(band.band_type) || !is_valid_topology(band.topology)) {
        throw EqDynamicsError(Error::OutOfRange, "eq_band enum");
    }
    double freq = validate_finite("freq_hz", band.freq_hz);
    double nyquist_limit = NYQUIST_GUARD_RATIO * sample_rate_hz;
    if (freq <= 0.0 || freq < SUBNORMAL_THRESHOLD || freq >= nyquist_limit) {
        throw EqDynamicsError(Error::OutOfRange, "freq_hz");
    }
    double q = validate_positive_nonzero("q", band.q, MIN_Q, MAX_Q);
    double gain_db = validate_range("gain_db", band.gain_db, MIN_EQ_GAIN_DB, MAX_EQ_GAIN_DB);
    band.freq_hz = freq;
    band.q = q;
    band.gain_db = gain_db;
    if (band.topology == EqTopology::ZdfSvf) {
        return design_svf(sample_rate_hz, band.band_type, freq, q, gain_db);
    }
    return design_biquad(sample_rate_hz, band.band_type, freq, q, gain_db);
}

struct BandSlot {
    EqBand config{};
    DesignedCoeffs coeffs{};
    std::vector<BandChannelState> states;

    static BandSlot make(double sr, std::size_t ch, EqBand cfg) {
        DesignedCoeffs dc = design_band_coeffs(sr, cfg);
        BandSlot slot;
        slot.config = cfg;
        slot.coeffs = dc;
        slot.states.assign(ch, BandChannelState{});
        return slot;
    }

    static double process_sample_state(bool enabled,
                                       const DesignedCoeffs& coeffs,
                                       BandChannelState& st,
                                       double x) {
        if (!enabled) return x;
        if (coeffs.topology == EqTopology::ZdfSvf) {
            const auto& c = coeffs.svf;
            double v3 = x - st.z2;
            double v1 = c.a1 * st.z1 + c.a2 * v3;
            double v2 = st.z2 + c.a2 * st.z1 + c.a3 * v3;
            double next_ic1 = 2.0 * v1 - st.z1;
            double next_ic2 = 2.0 * v2 - st.z2;
            double out = c.m0 * x + c.m1 * v1 + c.m2 * v2;
            if (!isfinite_d(next_ic1) || !isfinite_d(next_ic2) || !isfinite_d(out)) {
                throw EqDynamicsError(Error::NonFiniteOutput, "svf");
            }
            st.z1 = flush_denormal_unchecked(next_ic1);
            st.z2 = flush_denormal_unchecked(next_ic2);
            return flush_denormal_unchecked(out);
        } else {
            const auto& c = coeffs.biquad;
            double out = c.b0 * x + st.z1;
            double next_s1 = c.b1 * x - c.a1 * out + st.z2;
            double next_s2 = c.b2 * x - c.a2 * out;
            if (!isfinite_d(out) || !isfinite_d(next_s1) || !isfinite_d(next_s2)) {
                throw EqDynamicsError(Error::NonFiniteOutput, "biquad");
            }
            st.z1 = flush_denormal_unchecked(next_s1);
            st.z2 = flush_denormal_unchecked(next_s2);
            return flush_denormal_unchecked(out);
        }
    }
};

} // namespace detail

class ParametricEq {
public:
    ParametricEq(double sample_rate_hz, std::size_t channels, const std::vector<EqBand>& bands)
        : sample_rate_hz_(detail::validate_sample_rate(sample_rate_hz)),
          channels_(detail::validate_channels(channels)) {
        if (bands.size() > MAX_EQ_BANDS) {
            throw EqDynamicsError(Error::LimitExceeded, "MAX_EQ_BANDS");
        }
        bands_.reserve(bands.size());
        for (const auto& b : bands) {
            bands_.push_back(detail::BandSlot::make(sample_rate_hz_, channels_, b));
        }
    }

    ParametricEq(const ParametricEq&) = default;
    ParametricEq& operator=(const ParametricEq&) = default;
    ParametricEq(ParametricEq&&) noexcept = default;
    ParametricEq& operator=(ParametricEq&&) noexcept = default;
    ~ParametricEq() {
        for (auto& slot : bands_) {
            detail::secure_zero_vec(slot.states);
        }
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    std::size_t band_count() const noexcept { return bands_.size(); }

    std::optional<EqBand> band(std::size_t index) const noexcept {
        if (index >= bands_.size()) return std::nullopt;
        return bands_[index].config;
    }

    std::optional<double> band_max_pole_radius(std::size_t index) const noexcept {
        if (index >= bands_.size()) return std::nullopt;
        return bands_[index].coeffs.max_pole_radius();
    }

    void set_bands(const std::vector<EqBand>& bands) {
        if (bands.size() > MAX_EQ_BANDS) {
            throw EqDynamicsError(Error::LimitExceeded, "MAX_EQ_BANDS");
        }
        std::vector<detail::BandSlot> next;
        next.reserve(bands.size());
        for (const auto& b : bands) {
            next.push_back(detail::BandSlot::make(sample_rate_hz_, channels_, b));
        }
        bands_ = std::move(next);
    }

    void set_band(std::size_t index, EqBand band) {
        if (index >= bands_.size()) {
            throw EqDynamicsError(Error::OutOfRange, "band_index");
        }
        auto coeffs = detail::design_band_coeffs(sample_rate_hz_, band);
        bands_[index].config = band;
        bands_[index].coeffs = coeffs;
    }

    void reset() noexcept {
        for (auto& slot : bands_) {
            detail::secure_zero_vec(slot.states);
        }
    }

    double process_sample(std::size_t ch, double sample) {
        if (ch >= channels_) {
            throw EqDynamicsError(Error::ShapeMismatch, "channel index");
        }
        double x = detail::flush_denormal_unchecked(detail::validate_finite("sample", sample));
        std::array<detail::BandChannelState, MAX_EQ_BANDS> staged{};
        for (std::size_t i = 0u; i < bands_.size(); ++i) {
            staged[i] = bands_[i].states[ch];
            x = detail::BandSlot::process_sample_state(
                bands_[i].config.enabled, bands_[i].coeffs, staged[i], x);
        }
        for (std::size_t i = 0u; i < bands_.size(); ++i) {
            bands_[i].states[ch] = staged[i];
        }
        return detail::flush_denormal_unchecked(x);
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        std::size_t frames = detail::validate_mutable_audio_vecs(channels_, channels);
        if (frames == 0u) return;
        std::vector<detail::BandSlot> staged_bands = bands_;
        std::vector<std::vector<double>> staged_out = channels;
        for (std::size_t c = 0u; c < channels_; ++c) {
            for (std::size_t f = 0u; f < frames; ++f) {
                double x = detail::flush_denormal_unchecked(staged_out[c][f]);
                for (auto& slot : staged_bands) {
                    x = detail::BandSlot::process_sample_state(
                        slot.config.enabled, slot.coeffs, slot.states[c], x);
                }
                staged_out[c][f] = detail::flush_denormal_unchecked(x);
            }
        }
        bands_ = std::move(staged_bands);
        channels = std::move(staged_out);
    }

    void process_block(double* const* channels, std::size_t channel_count, std::size_t frames) {
        (void)detail::validate_mutable_block_ptrs(channels_, channels, channel_count, frames);
        if (frames == 0u) return;
        std::vector<detail::BandSlot> staged_bands = bands_;
        std::vector<std::vector<double>> staged_out(channel_count);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            staged_out[c].assign(channels[c], channels[c] + frames);
            for (std::size_t f = 0u; f < frames; ++f) {
                double x = detail::flush_denormal_unchecked(staged_out[c][f]);
                for (auto& slot : staged_bands) {
                    x = detail::BandSlot::process_sample_state(
                        slot.config.enabled, slot.coeffs, slot.states[c], x);
                }
                staged_out[c][f] = detail::flush_denormal_unchecked(x);
            }
        }
        bands_ = std::move(staged_bands);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            std::memcpy(channels[c], staged_out[c].data(), frames * sizeof(double));
        }
    }

private:
    double sample_rate_hz_;
    std::size_t channels_;
    std::vector<detail::BandSlot> bands_;
};

// ============================================================================
// 2. VCA / RMS Compressor
// ============================================================================

enum class DetectionMode {
    Peak = 0,
    Rms = 1
};

struct CompressorConfig {
    DetectionMode mode = DetectionMode::Peak;
    double threshold_db = -18.0;
    double ratio = 4.0;
    double knee_db = 6.0;
    double attack_ms = 10.0;
    double release_ms = 100.0;
    double makeup_db = 0.0;
    double lookahead_ms = 0.0;
    double rms_window_ms = 10.0;
    bool link_channels = true;
};

struct CompressorTelemetry {
    double max_gain_reduction_db = 0.0;
    double peak_detector_db = MIN_GAIN_DB;
};

namespace detail {

struct ValidatedCompressor {
    CompressorConfig config{};
    double attack_coeff = 0.0;
    double release_coeff = 0.0;
    double rms_coeff = 0.0;
    double makeup_linear = 1.0;
    std::size_t lookahead_frames = 0u;
};

inline ValidatedCompressor validate_compressor_config(double sample_rate_hz, CompressorConfig cfg) {
    if (cfg.mode != DetectionMode::Peak && cfg.mode != DetectionMode::Rms) {
        throw EqDynamicsError(Error::OutOfRange, "mode");
    }
    cfg.threshold_db = validate_range("threshold_db", cfg.threshold_db, MIN_THRESHOLD_DB, MAX_THRESHOLD_DB);
    cfg.ratio = validate_positive_nonzero("ratio", cfg.ratio, MIN_RATIO, MAX_RATIO);
    cfg.knee_db = validate_range("knee_db", cfg.knee_db, MIN_KNEE_DB, MAX_KNEE_DB);
    cfg.attack_ms = validate_range("attack_ms", cfg.attack_ms, 0.0, MAX_ATTACK_MS);
    cfg.release_ms = validate_range("release_ms", cfg.release_ms, 0.0, MAX_RELEASE_MS);
    cfg.makeup_db = validate_range("makeup_db", cfg.makeup_db, MIN_MAKEUP_DB, MAX_MAKEUP_DB);
    cfg.lookahead_ms = validate_range("lookahead_ms", cfg.lookahead_ms, 0.0, MAX_LOOKAHEAD_MS);
    cfg.rms_window_ms = validate_positive_nonzero(
        "rms_window_ms", cfg.rms_window_ms, MIN_RMS_WINDOW_MS, MAX_RMS_WINDOW_MS);

    ValidatedCompressor v;
    v.config = cfg;
    v.lookahead_frames = ms_to_samples("lookahead_ms", cfg.lookahead_ms, MAX_LOOKAHEAD_MS, sample_rate_hz);
    v.attack_coeff = time_constant_coeff(cfg.attack_ms, sample_rate_hz);
    v.release_coeff = time_constant_coeff(cfg.release_ms, sample_rate_hz);
    v.rms_coeff = time_constant_coeff(cfg.rms_window_ms, sample_rate_hz);
    v.makeup_linear = db_to_linear(cfg.makeup_db);
    return v;
}

inline double soft_knee_gain_reduction_db(double level_linear,
                                          double threshold_db,
                                          double ratio,
                                          double knee_db) {
    if (!isfinite_d(level_linear)) {
        throw EqDynamicsError(Error::NonFiniteOutput, "level_linear");
    }
    if (level_linear <= 0.0) return 0.0;
    double x_db = d_fmax(20.0 * d_log10(level_linear), -240.0);
    double diff = x_db - threshold_db;
    double inv_ratio_minus_one = (1.0 / ratio) - 1.0;

    double gr = 0.0;
    if (knee_db <= 0.0) {
        gr = (diff > 0.0) ? (inv_ratio_minus_one * diff) : 0.0;
    } else {
        double half_knee = 0.5 * knee_db;
        if (diff <= -half_knee) {
            gr = 0.0;
        } else if (diff >= half_knee) {
            gr = inv_ratio_minus_one * diff;
        } else {
            double d = diff + half_knee;
            gr = inv_ratio_minus_one * (d * d) / (2.0 * knee_db);
        }
    }
    if (!isfinite_d(gr)) {
        throw EqDynamicsError(Error::NonFiniteOutput, "gain_reduction");
    }
    return flush_denormal_unchecked(d_fmin(gr, 0.0));
}

} // namespace detail

class Compressor {
public:
    Compressor(double sample_rate_hz, std::size_t channels, CompressorConfig config = CompressorConfig{})
        : sample_rate_hz_(detail::validate_sample_rate(sample_rate_hz)),
          channels_(detail::validate_channels(channels)) {
        auto v = detail::validate_compressor_config(sample_rate_hz_, config);
        config_ = v.config;
        attack_coeff_ = v.attack_coeff;
        release_coeff_ = v.release_coeff;
        rms_coeff_ = v.rms_coeff;
        makeup_linear_ = v.makeup_linear;
        lookahead_frames_ = v.lookahead_frames;
        if (lookahead_frames_ > 0u) {
            delay_lines_.assign(channels_, std::vector<double>(lookahead_frames_, 0.0));
        }
        gr_db_.assign(channels_, 0.0);
        rms_power_.assign(channels_, detail::ScaledPower{});
    }

    Compressor(const Compressor&) = default;
    Compressor& operator=(const Compressor&) = default;
    Compressor(Compressor&&) noexcept = default;
    Compressor& operator=(Compressor&&) noexcept = default;
    ~Compressor() {
        for (auto& line : delay_lines_) detail::secure_zero_vec(line);
        detail::secure_zero_vec(gr_db_);
        detail::secure_zero_vec(rms_power_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    CompressorConfig config() const noexcept { return config_; }
    std::size_t lookahead_frames() const noexcept { return lookahead_frames_; }

    void set_config(CompressorConfig config) {
        auto v = detail::validate_compressor_config(sample_rate_hz_, config);
        if (v.lookahead_frames != lookahead_frames_) {
            std::vector<std::vector<double>> new_delays;
            if (v.lookahead_frames > 0u) {
                new_delays.assign(channels_, std::vector<double>(v.lookahead_frames, 0.0));
            }
            delay_lines_ = std::move(new_delays);
            delay_pos_ = 0u;
        }
        config_ = v.config;
        attack_coeff_ = v.attack_coeff;
        release_coeff_ = v.release_coeff;
        rms_coeff_ = v.rms_coeff;
        makeup_linear_ = v.makeup_linear;
        lookahead_frames_ = v.lookahead_frames;
    }

    void reset() noexcept {
        for (auto& line : delay_lines_) detail::secure_zero_vec(line);
        delay_pos_ = 0u;
        detail::secure_zero_vec(gr_db_);
        detail::secure_zero_vec(rms_power_);
    }

    CompressorTelemetry process_block(std::vector<std::vector<double>>& channels,
                                      const std::vector<std::vector<double>>* sidechain = nullptr) {
        std::size_t frames = detail::validate_mutable_audio_vecs(channels_, channels);
        if (sidechain != nullptr) {
            detail::validate_sidechain_vecs(channels_, channels, frames, *sidechain);
        }
        if (frames == 0u) return CompressorTelemetry{};
        Compressor trial = *this;
        std::vector<std::vector<double>> staged = channels;
        std::vector<const double*> sc_ptrs;
        if (sidechain != nullptr) {
            sc_ptrs.reserve(sidechain->size());
            for (const auto& sc : *sidechain) sc_ptrs.push_back(sc.data());
        }
        CompressorTelemetry tel = trial.process_staged(
            staged, frames, sidechain ? sc_ptrs.data() : nullptr, sc_ptrs.size());
        *this = std::move(trial);
        channels = std::move(staged);
        return tel;
    }

    CompressorTelemetry process_block(double* const* channels,
                                      std::size_t channel_count,
                                      std::size_t frames,
                                      const double* const* sidechain = nullptr,
                                      std::size_t sidechain_channels = 0u) {
        (void)detail::validate_mutable_block_ptrs(channels_, channels, channel_count, frames);
        detail::validate_sidechain_ptrs(channels_, channels, frames, sidechain, sidechain_channels);
        if (frames == 0u) return CompressorTelemetry{};
        Compressor trial = *this;
        std::vector<std::vector<double>> staged(channel_count);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            staged[c].assign(channels[c], channels[c] + frames);
        }
        CompressorTelemetry tel = trial.process_staged(staged, frames, sidechain, sidechain_channels);
        *this = std::move(trial);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            std::memcpy(channels[c], staged[c].data(), frames * sizeof(double));
        }
        return tel;
    }

private:
    CompressorTelemetry process_staged(std::vector<std::vector<double>>& channels,
                                       std::size_t frames,
                                       const double* const* sidechain,
                                       std::size_t sidechain_channels) {
        double max_gr_db = 0.0;
        double peak_det_amp = 0.0;

        for (std::size_t f = 0u; f < frames; ++f) {
            if (config_.link_channels) {
                double sc_amp = 0.0;
                detail::ScaledSqAccum frame_sq;
                std::size_t sc_count = (sidechain != nullptr) ? sidechain_channels : channels_;
                for (std::size_t c = 0u; c < sc_count; ++c) {
                    double s = (sidechain != nullptr)
                                   ? detail::flush_denormal_unchecked(sidechain[c][f])
                                   : detail::flush_denormal_unchecked(channels[c][f]);
                    double a = detail::d_fabs(s);
                    if (a > sc_amp) sc_amp = a;
                    frame_sq.add_sample(s);
                }
                double det_level = (config_.mode == DetectionMode::Peak)
                                       ? sc_amp
                                       : rms_power_[0].ema_step(rms_coeff_, frame_sq.mean_power(sc_count));
                if (det_level > peak_det_amp) peak_det_amp = det_level;

                double target_gr = detail::soft_knee_gain_reduction_db(
                    det_level, config_.threshold_db, config_.ratio, config_.knee_db);
                double coeff = (target_gr < gr_db_[0]) ? attack_coeff_ : release_coeff_;
                double gr = detail::d_fmin(
                    detail::flush_denormal_unchecked(coeff * gr_db_[0] + (1.0 - coeff) * target_gr), 0.0);
                gr_db_[0] = gr;
                if (gr < max_gr_db) max_gr_db = gr;

                double lin_gain = db_to_linear(gr) * makeup_linear_;
                if (!detail::isfinite_d(lin_gain)) {
                    throw EqDynamicsError(Error::NonFiniteOutput, "comp_gain");
                }
                for (std::size_t c = 0u; c < channels_; ++c) {
                    double in_s = detail::flush_denormal_unchecked(channels[c][f]);
                    double dry = push_pop_delay(c, in_s);
                    double out = dry * lin_gain;
                    if (!detail::isfinite_d(out)) {
                        throw EqDynamicsError(Error::NonFiniteOutput, "comp_out");
                    }
                    channels[c][f] = detail::flush_denormal_unchecked(out);
                }
            } else {
                for (std::size_t c = 0u; c < channels_; ++c) {
                    double in_s = detail::flush_denormal_unchecked(channels[c][f]);
                    double sc_s = (sidechain != nullptr)
                                      ? detail::flush_denormal_unchecked(
                                            sidechain[(sidechain_channels == 1u) ? 0u : c][f])
                                      : in_s;
                    double det_level = 0.0;
                    if (config_.mode == DetectionMode::Peak) {
                        det_level = detail::d_fabs(sc_s);
                    } else {
                        detail::ScaledSqAccum frame_sq;
                        frame_sq.add_sample(sc_s);
                        det_level = rms_power_[c].ema_step(rms_coeff_, frame_sq.mean_power(1u));
                    }
                    if (det_level > peak_det_amp) peak_det_amp = det_level;

                    double target_gr = detail::soft_knee_gain_reduction_db(
                        det_level, config_.threshold_db, config_.ratio, config_.knee_db);
                    double coeff = (target_gr < gr_db_[c]) ? attack_coeff_ : release_coeff_;
                    double gr = detail::d_fmin(
                        detail::flush_denormal_unchecked(coeff * gr_db_[c] + (1.0 - coeff) * target_gr), 0.0);
                    gr_db_[c] = gr;
                    if (gr < max_gr_db) max_gr_db = gr;

                    double lin_gain = db_to_linear(gr) * makeup_linear_;
                    if (!detail::isfinite_d(lin_gain)) {
                        throw EqDynamicsError(Error::NonFiniteOutput, "comp_gain");
                    }
                    double dry = push_pop_delay(c, in_s);
                    double out = dry * lin_gain;
                    if (!detail::isfinite_d(out)) {
                        throw EqDynamicsError(Error::NonFiniteOutput, "comp_out");
                    }
                    channels[c][f] = detail::flush_denormal_unchecked(out);
                }
            }
            if (lookahead_frames_ > 0u) {
                delay_pos_ = (delay_pos_ + 1u) % lookahead_frames_;
            }
        }
        return CompressorTelemetry{
            detail::flush_denormal_unchecked(max_gr_db),
            linear_to_db_floored(peak_det_amp, MIN_GAIN_DB)
        };
    }

    double push_pop_delay(std::size_t ch, double sample) noexcept {
        if (lookahead_frames_ == 0u) return sample;
        double delayed = delay_lines_[ch][delay_pos_];
        delay_lines_[ch][delay_pos_] = sample;
        return delayed;
    }

    double sample_rate_hz_ = 48000.0;
    std::size_t channels_ = 1u;
    CompressorConfig config_{};
    double attack_coeff_ = 0.0;
    double release_coeff_ = 0.0;
    double rms_coeff_ = 0.0;
    double makeup_linear_ = 1.0;
    std::size_t lookahead_frames_ = 0u;
    std::vector<std::vector<double>> delay_lines_;
    std::size_t delay_pos_ = 0u;
    std::vector<double> gr_db_;
    std::vector<detail::ScaledPower> rms_power_;
};

// ============================================================================
// 3. Brickwall Lookahead True-Peak Limiter
// ============================================================================

struct LookaheadLimiterConfig {
    double ceiling_db = -1.0;
    double lookahead_ms = 5.0;
    double release_ms = 50.0;
    bool link_channels = true;
};

struct LimiterTelemetry {
    double input_true_peak = 0.0;
    double output_peak = 0.0;
    double min_gain_applied = 1.0;
    std::size_t limited_samples = 0u;
};

namespace detail {

struct ValidatedLimiter {
    LookaheadLimiterConfig config{};
    double ceiling_linear = 1.0;
    std::size_t lookahead_frames = 0u;
    double release_coeff = 0.0;
};

inline ValidatedLimiter validate_limiter_config(double sample_rate_hz, LookaheadLimiterConfig cfg) {
    cfg.ceiling_db = validate_range("ceiling_db", cfg.ceiling_db, MIN_CEILING_DB, MAX_CEILING_DB);
    cfg.lookahead_ms = validate_range("lookahead_ms", cfg.lookahead_ms, 0.0, MAX_LOOKAHEAD_MS);
    cfg.release_ms = validate_range("release_ms", cfg.release_ms, 0.0, MAX_RELEASE_MS);
    double ceiling_linear = db_to_linear(cfg.ceiling_db);
    if (!(0.0 < ceiling_linear && ceiling_linear <= 1.0)) {
        throw EqDynamicsError(Error::OutOfRange, "ceiling_db");
    }
    std::size_t la = ms_to_samples("lookahead_ms", cfg.lookahead_ms, MAX_LOOKAHEAD_MS, sample_rate_hz);
    double rel = time_constant_coeff(cfg.release_ms, sample_rate_hz);
    return ValidatedLimiter{cfg, ceiling_linear, la, rel};
}

inline double push_sliding_min(std::deque<std::pair<std::uint64_t, double>>& window,
                               std::uint64_t sample_idx,
                               std::size_t lookahead_frames,
                               double req_gain) {
    if (lookahead_frames == 0u) return req_gain;
    while (!window.empty() && window.back().second >= req_gain) {
        window.pop_back();
    }
    window.emplace_back(sample_idx, req_gain);
    std::uint64_t la_u64 = static_cast<std::uint64_t>(lookahead_frames);
    std::uint64_t start = (sample_idx >= la_u64) ? (sample_idx - la_u64) : 0u;
    while (!window.empty() && window.front().first < start) {
        window.pop_front();
    }
    return window.empty() ? 1.0 : window.front().second;
}

inline double update_limiter_envelope(double& envelope, double target_gain, double release_coeff) noexcept {
    if (target_gain <= envelope) {
        envelope = target_gain;
    } else {
        envelope = d_fmin(target_gain + release_coeff * (envelope - target_gain), 1.0);
    }
    envelope = d_clamp(envelope, 0.0, 1.0);
    return envelope;
}

inline double constrain_true_peak_gain(double a, double b, double ceiling) noexcept {
    if (b == 0.0) return 1.0;
    if (d_fabs(a) > ceiling) return 0.0;
    double raw = (b > 0.0) ? ((ceiling - a) / b) : ((-ceiling - a) / b);
    return isfinite_d(raw) ? d_clamp(raw, 0.0, 1.0) : 1.0;
}

inline double closed_form_channel_gain(double u,
                                       const std::array<double, 3>& out_hist,
                                       double ceiling,
                                       std::size_t frame_idx,
                                       double initial_gain) noexcept {
    double abs_u = d_fabs(u);
    if (abs_u == 0.0) return initial_gain;
    double g = d_fmin(initial_gain, d_clamp(ceiling / abs_u, 0.0, 1.0));
    double h0 = out_hist[0], h1 = out_hist[1], h2 = out_hist[2];
    for (std::size_t p = 0u; p < 3u; ++p) {
        const double* c = TRUE_PEAK_PHASES[p];
        g = d_fmin(g, constrain_true_peak_gain(c[0] * h0 + c[1] * h1 + c[2] * h2, c[3] * u, ceiling));
        g = d_fmin(g, constrain_true_peak_gain(c[0] * h1 + c[1] * h2, c[2] * u, ceiling));
        g = d_fmin(g, constrain_true_peak_gain(c[0] * h2, c[1] * u, ceiling));
        if (frame_idx == 1u) {
            g = d_fmin(g, constrain_true_peak_gain(c[1] * h2, c[2] * u, ceiling));
        } else if (frame_idx == 2u) {
            g = d_fmin(g, constrain_true_peak_gain(c[1] * h1 + c[2] * h2, c[3] * u, ceiling));
        }
    }
    return d_clamp(g, 0.0, 1.0);
}

} // namespace detail

class LookaheadLimiter {
public:
    LookaheadLimiter(double sample_rate_hz,
                     std::size_t channels,
                     LookaheadLimiterConfig config = LookaheadLimiterConfig{})
        : sample_rate_hz_(detail::validate_sample_rate(sample_rate_hz)),
          channels_(detail::validate_channels(channels)) {
        auto v = detail::validate_limiter_config(sample_rate_hz_, config);
        config_ = v.config;
        ceiling_linear_ = v.ceiling_linear;
        lookahead_frames_ = v.lookahead_frames;
        release_coeff_ = v.release_coeff;
        if (lookahead_frames_ > 0u) {
            delay_lines_.assign(channels_, std::vector<double>(lookahead_frames_, 0.0));
        }
        in_tp_hist_.assign(channels_, std::array<double, 3>{0.0, 0.0, 0.0});
        out_tp_hist_.assign(channels_, std::array<double, 3>{0.0, 0.0, 0.0});
        std::size_t slots = config_.link_channels ? 1u : channels_;
        gain_windows_.resize(slots);
        gain_envelopes_.assign(slots, 1.0);
    }

    LookaheadLimiter(const LookaheadLimiter&) = default;
    LookaheadLimiter& operator=(const LookaheadLimiter&) = default;
    LookaheadLimiter(LookaheadLimiter&&) noexcept = default;
    LookaheadLimiter& operator=(LookaheadLimiter&&) noexcept = default;
    ~LookaheadLimiter() {
        for (auto& line : delay_lines_) detail::secure_zero_vec(line);
        detail::secure_zero_vec(in_tp_hist_);
        detail::secure_zero_vec(out_tp_hist_);
        detail::secure_zero_vec(gain_envelopes_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    double ceiling_linear() const noexcept { return ceiling_linear_; }
    std::size_t lookahead_frames() const noexcept { return lookahead_frames_; }
    LookaheadLimiterConfig config() const noexcept { return config_; }

    void reset() noexcept {
        for (auto& line : delay_lines_) detail::secure_zero_vec(line);
        delay_pos_ = 0u;
        std::fill(in_tp_hist_.begin(), in_tp_hist_.end(), std::array<double, 3>{0.0, 0.0, 0.0});
        std::fill(out_tp_hist_.begin(), out_tp_hist_.end(), std::array<double, 3>{0.0, 0.0, 0.0});
        for (auto& w : gain_windows_) w.clear();
        std::fill(gain_envelopes_.begin(), gain_envelopes_.end(), 1.0);
        sample_counter_ = 0u;
    }

    LimiterTelemetry process_block(std::vector<std::vector<double>>& channels) {
        std::size_t frames = detail::validate_mutable_audio_vecs(channels_, channels);
        if (frames == 0u) return LimiterTelemetry{};
        LookaheadLimiter trial = *this;
        std::vector<std::vector<double>> staged = channels;
        LimiterTelemetry tel = trial.process_staged(staged, frames);
        *this = std::move(trial);
        channels = std::move(staged);
        return tel;
    }

    LimiterTelemetry process_block(double* const* channels, std::size_t channel_count, std::size_t frames) {
        (void)detail::validate_mutable_block_ptrs(channels_, channels, channel_count, frames);
        if (frames == 0u) return LimiterTelemetry{};
        LookaheadLimiter trial = *this;
        std::vector<std::vector<double>> staged(channel_count);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            staged[c].assign(channels[c], channels[c] + frames);
        }
        LimiterTelemetry tel = trial.process_staged(staged, frames);
        *this = std::move(trial);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            std::memcpy(channels[c], staged[c].data(), frames * sizeof(double));
        }
        return tel;
    }

private:
    LimiterTelemetry process_staged(std::vector<std::vector<double>>& channels, std::size_t frames) {
        double input_true_peak = 0.0;
        double output_peak = 0.0;
        double min_gain_applied = 1.0;
        std::size_t limited_samples = 0u;
        double ceiling = ceiling_linear_;

        for (std::size_t f = 0u; f < frames; ++f) {
            std::array<double, MAX_CHANNELS> ch_tp{};
            std::array<double, MAX_CHANNELS> out_samples{};
            double frame_tp = 0.0;

            for (std::size_t c = 0u; c < channels_; ++c) {
                double s = detail::flush_denormal_unchecked(channels[c][f]);
                auto [h0, h1, h2] = in_tp_hist_[c];
                double tp = detail::d_fabs(s);
                tp = detail::d_fmax(tp, detail::eval_polyphase_window_saturating({h0, h1, h2, s}));
                tp = detail::d_fmax(tp, detail::eval_polyphase_window_saturating({h1, h2, s, 0.0}));
                if (f == 1u) {
                    tp = detail::d_fmax(tp, detail::eval_polyphase_window_saturating({0.0, h2, s, 0.0}));
                } else if (f == 2u) {
                    tp = detail::d_fmax(tp, detail::eval_polyphase_window_saturating({0.0, h1, h2, s}));
                }
                in_tp_hist_[c] = {h1, h2, s};
                ch_tp[c] = tp;
                if (tp > frame_tp) frame_tp = tp;

                if (lookahead_frames_ > 0u) {
                    double delayed = delay_lines_[c][delay_pos_];
                    delay_lines_[c][delay_pos_] = s;
                    out_samples[c] = delayed;
                } else {
                    out_samples[c] = s;
                }
            }
            if (frame_tp > input_true_peak) input_true_peak = frame_tp;

            if (config_.link_channels) {
                double req_gain = (frame_tp > ceiling)
                                      ? detail::d_clamp(ceiling / frame_tp, 0.0, 1.0)
                                      : 1.0;
                double target_gain = detail::push_sliding_min(
                    gain_windows_[0], sample_counter_, lookahead_frames_, req_gain);
                double env = detail::update_limiter_envelope(
                    gain_envelopes_[0], target_gain, release_coeff_);
                double g_frame = env;
                for (std::size_t c = 0u; c < channels_; ++c) {
                    g_frame = detail::d_fmin(g_frame, detail::closed_form_channel_gain(
                        out_samples[c], out_tp_hist_[c], ceiling, f, g_frame));
                }
                g_frame = detail::d_clamp(g_frame, 0.0, 1.0);
                if (g_frame < min_gain_applied) min_gain_applied = g_frame;

                for (std::size_t c = 0u; c < channels_; ++c) {
                    double u = out_samples[c];
                    if (g_frame < 1.0 && detail::d_fabs(u) > 0.0) limited_samples += 1u;
                    double clean = detail::flush_denormal_unchecked(
                        detail::d_clamp(u * g_frame, -ceiling, ceiling));
                    channels[c][f] = clean;
                    out_tp_hist_[c] = {out_tp_hist_[c][1], out_tp_hist_[c][2], clean};
                    double a = detail::d_fabs(clean);
                    if (a > output_peak) output_peak = a;
                }
            } else {
                for (std::size_t c = 0u; c < channels_; ++c) {
                    double u = out_samples[c];
                    double req_gain = (ch_tp[c] > ceiling)
                                          ? detail::d_clamp(ceiling / ch_tp[c], 0.0, 1.0)
                                          : 1.0;
                    double target_gain = detail::push_sliding_min(
                        gain_windows_[c], sample_counter_, lookahead_frames_, req_gain);
                    double env = detail::update_limiter_envelope(
                        gain_envelopes_[c], target_gain, release_coeff_);
                    double g_ch = detail::d_clamp(detail::closed_form_channel_gain(
                        u, out_tp_hist_[c], ceiling, f, env), 0.0, 1.0);
                    if (g_ch < min_gain_applied) min_gain_applied = g_ch;
                    if (g_ch < 1.0 && detail::d_fabs(u) > 0.0) limited_samples += 1u;
                    double clean = detail::flush_denormal_unchecked(
                        detail::d_clamp(u * g_ch, -ceiling, ceiling));
                    channels[c][f] = clean;
                    out_tp_hist_[c] = {out_tp_hist_[c][1], out_tp_hist_[c][2], clean};
                    double a = detail::d_fabs(clean);
                    if (a > output_peak) output_peak = a;
                }
            }
            if (lookahead_frames_ > 0u) {
                delay_pos_ = (delay_pos_ + 1u) % lookahead_frames_;
            }
            if (sample_counter_ < UINT64_MAX) sample_counter_ += 1u;
        }
        return LimiterTelemetry{
            detail::flush_denormal_unchecked(input_true_peak),
            detail::flush_denormal_unchecked(output_peak),
            detail::flush_denormal_unchecked(min_gain_applied),
            limited_samples
        };
    }

    double sample_rate_hz_ = 48000.0;
    std::size_t channels_ = 1u;
    LookaheadLimiterConfig config_{};
    double ceiling_linear_ = 1.0;
    std::size_t lookahead_frames_ = 0u;
    double release_coeff_ = 0.0;
    std::vector<std::vector<double>> delay_lines_;
    std::size_t delay_pos_ = 0u;
    std::vector<std::array<double, 3>> in_tp_hist_;
    std::vector<std::array<double, 3>> out_tp_hist_;
    std::vector<std::deque<std::pair<std::uint64_t, double>>> gain_windows_;
    std::vector<double> gain_envelopes_;
    std::uint64_t sample_counter_ = 0u;
};

// ============================================================================
// 4. Noise Gate / Downward Expander
// ============================================================================

enum class GateState {
    Closed = 0,
    Open = 1,
    Hold = 2
};

struct NoiseGateConfig {
    double threshold_db = -40.0;
    double ratio = 10.0;
    double hysteresis_db = 4.0;
    double attack_ms = 1.0;
    double hold_ms = 50.0;
    double release_ms = 100.0;
    double floor_db = -80.0;
    bool link_channels = true;
};

struct GateTelemetry {
    GateState state = GateState::Closed;
    double min_gain_db = 0.0;
    double peak_detector_db = MIN_GAIN_DB;
};

namespace detail {

struct GateChannel {
    GateState state = GateState::Closed;
    std::size_t hold_remaining = 0u;
    double gain_db = -80.0;
};

struct ValidatedGate {
    NoiseGateConfig config{};
    double close_threshold_db = -44.0;
    double attack_coeff = 0.0;
    double release_coeff = 0.0;
    std::size_t hold_samples = 0u;
};

inline ValidatedGate validate_gate_config(double sample_rate_hz, NoiseGateConfig cfg) {
    cfg.threshold_db = validate_range("threshold_db", cfg.threshold_db, MIN_THRESHOLD_DB, 0.0);
    cfg.ratio = validate_positive_nonzero("ratio", cfg.ratio, MIN_RATIO, MAX_RATIO);
    cfg.hysteresis_db = validate_range("hysteresis_db", cfg.hysteresis_db, MIN_HYSTERESIS_DB, MAX_HYSTERESIS_DB);
    cfg.attack_ms = validate_range("attack_ms", cfg.attack_ms, 0.0, MAX_ATTACK_MS);
    cfg.hold_ms = validate_range("hold_ms", cfg.hold_ms, 0.0, MAX_HOLD_MS);
    cfg.release_ms = validate_range("release_ms", cfg.release_ms, 0.0, MAX_RELEASE_MS);
    cfg.floor_db = validate_range("floor_db", cfg.floor_db, MIN_GATE_FLOOR_DB, MAX_GATE_FLOOR_DB);

    ValidatedGate v;
    v.config = cfg;
    v.close_threshold_db = cfg.threshold_db - cfg.hysteresis_db;
    v.attack_coeff = time_constant_coeff(cfg.attack_ms, sample_rate_hz);
    v.release_coeff = time_constant_coeff(cfg.release_ms, sample_rate_hz);
    v.hold_samples = ms_to_samples("hold_ms", cfg.hold_ms, MAX_HOLD_MS, sample_rate_hz);
    return v;
}

inline double expander_gain_db(double level_db, double threshold_db, double ratio, double floor_db) noexcept {
    double diff = level_db - threshold_db;
    if (diff >= 0.0) return 0.0;
    return d_clamp((ratio - 1.0) * diff, floor_db, 0.0);
}

} // namespace detail

class NoiseGate {
public:
    NoiseGate(double sample_rate_hz, std::size_t channels, NoiseGateConfig config = NoiseGateConfig{})
        : sample_rate_hz_(detail::validate_sample_rate(sample_rate_hz)),
          channels_(detail::validate_channels(channels)) {
        auto v = detail::validate_gate_config(sample_rate_hz_, config);
        config_ = v.config;
        close_threshold_db_ = v.close_threshold_db;
        attack_coeff_ = v.attack_coeff;
        release_coeff_ = v.release_coeff;
        hold_samples_ = v.hold_samples;
        detectors_.assign(channels_, detail::GateChannel{GateState::Closed, 0u, config_.floor_db});
    }

    NoiseGate(const NoiseGate&) = default;
    NoiseGate& operator=(const NoiseGate&) = default;
    NoiseGate(NoiseGate&&) noexcept = default;
    NoiseGate& operator=(NoiseGate&&) noexcept = default;
    ~NoiseGate() { detail::secure_zero_vec(detectors_); }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    NoiseGateConfig config() const noexcept { return config_; }
    double close_threshold_db() const noexcept { return close_threshold_db_; }
    GateState state() const noexcept { return detectors_[0].state; }

    void set_config(NoiseGateConfig config) {
        auto v = detail::validate_gate_config(sample_rate_hz_, config);
        config_ = v.config;
        close_threshold_db_ = v.close_threshold_db;
        attack_coeff_ = v.attack_coeff;
        release_coeff_ = v.release_coeff;
        hold_samples_ = v.hold_samples;
        for (auto& det : detectors_) {
            det.gain_db = detail::d_clamp(det.gain_db, config_.floor_db, 0.0);
            if (det.hold_remaining > hold_samples_) det.hold_remaining = hold_samples_;
        }
    }

    void reset() noexcept {
        for (auto& det : detectors_) {
            det.state = GateState::Closed;
            det.hold_remaining = 0u;
            det.gain_db = config_.floor_db;
        }
    }

    GateTelemetry process_block(std::vector<std::vector<double>>& channels) {
        return process_block_with_sidechain(channels, nullptr);
    }

    GateTelemetry process_block_with_sidechain(std::vector<std::vector<double>>& channels,
                                               const std::vector<std::vector<double>>* sidechain = nullptr) {
        std::size_t frames = detail::validate_mutable_audio_vecs(channels_, channels);
        if (sidechain != nullptr) {
            detail::validate_sidechain_vecs(channels_, channels, frames, *sidechain);
        }
        if (frames == 0u) {
            return GateTelemetry{detectors_[0].state, 0.0, MIN_GAIN_DB};
        }
        NoiseGate trial = *this;
        std::vector<std::vector<double>> staged = channels;
        std::vector<const double*> sc_ptrs;
        if (sidechain != nullptr) {
            sc_ptrs.reserve(sidechain->size());
            for (const auto& sc : *sidechain) sc_ptrs.push_back(sc.data());
        }
        GateTelemetry tel = trial.process_staged(
            staged, frames, sidechain ? sc_ptrs.data() : nullptr, sc_ptrs.size());
        *this = std::move(trial);
        channels = std::move(staged);
        return tel;
    }

    GateTelemetry process_block(double* const* channels,
                                std::size_t channel_count,
                                std::size_t frames,
                                const double* const* sidechain = nullptr,
                                std::size_t sidechain_channels = 0u) {
        (void)detail::validate_mutable_block_ptrs(channels_, channels, channel_count, frames);
        detail::validate_sidechain_ptrs(channels_, channels, frames, sidechain, sidechain_channels);
        if (frames == 0u) {
            return GateTelemetry{detectors_[0].state, 0.0, MIN_GAIN_DB};
        }
        NoiseGate trial = *this;
        std::vector<std::vector<double>> staged(channel_count);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            staged[c].assign(channels[c], channels[c] + frames);
        }
        GateTelemetry tel = trial.process_staged(staged, frames, sidechain, sidechain_channels);
        *this = std::move(trial);
        for (std::size_t c = 0u; c < channel_count; ++c) {
            std::memcpy(channels[c], staged[c].data(), frames * sizeof(double));
        }
        return tel;
    }

private:
    GateTelemetry process_staged(std::vector<std::vector<double>>& channels,
                                 std::size_t frames,
                                 const double* const* sidechain,
                                 std::size_t sidechain_channels) {
        double min_gain_db = 0.0;
        double peak_det_amp = 0.0;

        for (std::size_t f = 0u; f < frames; ++f) {
            if (config_.link_channels) {
                double amp = 0.0;
                std::size_t sc_count = (sidechain != nullptr) ? sidechain_channels : channels_;
                for (std::size_t c = 0u; c < sc_count; ++c) {
                    double s = (sidechain != nullptr)
                                   ? detail::flush_denormal_unchecked(sidechain[c][f])
                                   : detail::flush_denormal_unchecked(channels[c][f]);
                    double a = detail::d_fabs(s);
                    if (a > amp) amp = a;
                }
                if (amp > peak_det_amp) peak_det_amp = amp;
                double gain_db = step_detector(0u, amp);
                if (gain_db < min_gain_db) min_gain_db = gain_db;
                double lin_gain = db_to_linear(gain_db);
                for (std::size_t c = 0u; c < channels_; ++c) {
                    double in_s = detail::flush_denormal_unchecked(channels[c][f]);
                    double out = in_s * lin_gain;
                    if (!detail::isfinite_d(out)) {
                        throw EqDynamicsError(Error::NonFiniteOutput, "gate_out");
                    }
                    channels[c][f] = detail::flush_denormal_unchecked(out);
                }
            } else {
                for (std::size_t c = 0u; c < channels_; ++c) {
                    double in_s = detail::flush_denormal_unchecked(channels[c][f]);
                    double sc_s = (sidechain != nullptr)
                                      ? detail::flush_denormal_unchecked(
                                            sidechain[(sidechain_channels == 1u) ? 0u : c][f])
                                      : in_s;
                    double amp = detail::d_fabs(sc_s);
                    if (amp > peak_det_amp) peak_det_amp = amp;
                    double gain_db = step_detector(c, amp);
                    if (gain_db < min_gain_db) min_gain_db = gain_db;
                    double lin_gain = db_to_linear(gain_db);
                    double out = in_s * lin_gain;
                    if (!detail::isfinite_d(out)) {
                        throw EqDynamicsError(Error::NonFiniteOutput, "gate_out");
                    }
                    channels[c][f] = detail::flush_denormal_unchecked(out);
                }
            }
        }
        return GateTelemetry{
            detectors_[0].state,
            detail::flush_denormal_unchecked(min_gain_db),
            linear_to_db_floored(peak_det_amp, MIN_GAIN_DB)
        };
    }

    double step_detector(std::size_t ch, double amp) {
        double level_db = (amp <= 0.0) ? -240.0 : detail::d_fmax(20.0 * detail::d_log10(amp), -240.0);
        if (!detail::isfinite_d(level_db)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "gate_level_db");
        }
        auto& det = detectors_[ch];
        double target_gain_db = 0.0;
        switch (det.state) {
            case GateState::Open:
                if (level_db >= close_threshold_db_) {
                    det.hold_remaining = hold_samples_;
                    target_gain_db = 0.0;
                } else if (det.hold_remaining > 0u) {
                    det.state = GateState::Hold;
                    det.hold_remaining -= 1u;
                    target_gain_db = 0.0;
                } else {
                    det.state = GateState::Closed;
                    target_gain_db = detail::expander_gain_db(
                        level_db, close_threshold_db_, config_.ratio, config_.floor_db);
                }
                break;
            case GateState::Hold:
                if (level_db >= close_threshold_db_) {
                    det.state = GateState::Open;
                    det.hold_remaining = hold_samples_;
                    target_gain_db = 0.0;
                } else if (det.hold_remaining > 0u) {
                    det.hold_remaining -= 1u;
                    target_gain_db = 0.0;
                } else {
                    det.state = GateState::Closed;
                    target_gain_db = detail::expander_gain_db(
                        level_db, close_threshold_db_, config_.ratio, config_.floor_db);
                }
                break;
            case GateState::Closed:
                if (level_db >= config_.threshold_db) {
                    det.state = GateState::Open;
                    det.hold_remaining = hold_samples_;
                    target_gain_db = 0.0;
                } else {
                    target_gain_db = detail::expander_gain_db(
                        level_db, config_.threshold_db, config_.ratio, config_.floor_db);
                }
                break;
        }
        double coeff = (target_gain_db > det.gain_db) ? attack_coeff_ : release_coeff_;
        double next_gain = detail::d_clamp(
            detail::flush_denormal_unchecked(coeff * det.gain_db + (1.0 - coeff) * target_gain_db),
            config_.floor_db,
            0.0);
        det.gain_db = next_gain;
        return next_gain;
    }

    double sample_rate_hz_ = 48000.0;
    std::size_t channels_ = 1u;
    NoiseGateConfig config_{};
    double close_threshold_db_ = -44.0;
    double attack_coeff_ = 0.0;
    double release_coeff_ = 0.0;
    std::size_t hold_samples_ = 0u;
    std::vector<detail::GateChannel> detectors_;
};

// ============================================================================
// 5. ITU-R BS.1770-4 Loudness & 4x Polyphase True-Peak Meter
// ============================================================================

struct LoudnessSnapshot {
    double momentary_lufs = MIN_GAIN_DB;
    double short_term_lufs = MIN_GAIN_DB;
    double integrated_lufs = MIN_GAIN_DB;
    double rms_linear = 0.0;
    double rms_dbfs = MIN_GAIN_DB;
    double sample_peak = 0.0;
    double true_peak = 0.0;
    double true_peak_dbfs = MIN_GAIN_DB;
};

namespace detail {

inline constexpr double ABSOLUTE_GATE_LUFS = -70.0;
inline constexpr double RELATIVE_GATE_OFFSET_LU = -10.0;
inline constexpr std::size_t SHORT_TERM_SUBBLOCKS = 30u;
inline constexpr std::size_t MOMENTARY_SUBBLOCKS = 4u;
inline constexpr double HIST_MIN_LUFS = -120.0;
inline constexpr double HIST_MAX_LUFS = 20.0;
inline constexpr double HIST_BIN_WIDTH_LU = 0.01;
inline constexpr std::size_t HIST_NUM_BINS = 14000u;

struct KWeightBiquad {
    double b0 = 1.0, b1 = 0.0, b2 = 0.0, a1 = 0.0, a2 = 0.0;

    double step(double x, std::array<double, 2>& s) const {
        double y = b0 * x + s[0];
        double s0_next = b1 * x - a1 * y + s[1];
        double s1_next = b2 * x - a2 * y;
        if (!isfinite_d(y) || !isfinite_d(s0_next) || !isfinite_d(s1_next)) {
            throw EqDynamicsError(Error::NonFiniteOutput, "k_weight");
        }
        s[0] = flush_denormal_unchecked(s0_next);
        s[1] = flush_denormal_unchecked(s1_next);
        return flush_denormal_unchecked(y);
    }
};

struct HistBin {
    std::uint64_t count = 0u;
    ScaledPower power_sum{};
};

inline std::size_t lufs_to_bin(double lufs) noexcept {
    if (lufs <= HIST_MIN_LUFS) return 0u;
    if (lufs >= HIST_MAX_LUFS) return HIST_NUM_BINS - 1u;
    double scaled = d_floor((lufs - HIST_MIN_LUFS) / HIST_BIN_WIDTH_LU);
    if (scaled < 0.0) return 0u;
    auto idx = static_cast<std::size_t>(scaled);
    return (idx >= HIST_NUM_BINS) ? (HIST_NUM_BINS - 1u) : idx;
}

inline double power_to_lufs_floored(ScaledPower power) {
    auto lufs = power.to_lufs();
    if (!lufs.has_value()) return MIN_GAIN_DB;
    return flush_denormal_unchecked(d_fmax(*lufs, MIN_GAIN_DB));
}

inline std::vector<double> default_channel_weights(std::size_t channels) {
    std::vector<double> w(channels, 1.0);
    if (channels == 4u) {
        w[2] = SURROUND_WEIGHT;
        w[3] = SURROUND_WEIGHT;
    } else if (channels == 5u) {
        w[3] = SURROUND_WEIGHT;
        w[4] = SURROUND_WEIGHT;
    } else if (channels >= 6u) {
        w[3] = 0.0;
        w[4] = SURROUND_WEIGHT;
        w[5] = SURROUND_WEIGHT;
    }
    return w;
}

inline std::pair<KWeightBiquad, KWeightBiquad> design_k_weighting(double fs) {
    KWeightBiquad s1, s2;
    if (d_fabs(fs - 48000.0) <= 1.0e-6) {
        s1 = KWeightBiquad{1.53512485958697, -2.69169618940638, 1.19839281085285,
                           -1.69065929318241, 0.73248077421585};
        s2 = KWeightBiquad{1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621};
    } else {
        double f0_1 = 1681.974450955533, db_gain = 3.999843853973347, q1 = 0.7071752369554196;
        double vh = d_pow10(db_gain / 20.0);
        double vb = d_pow_pos(vh, 0.4996667741545416);
        double k1 = d_tan(PI * f0_1 / fs);
        double d1 = 1.0 + k1 / q1 + k1 * k1;
        s1 = KWeightBiquad{(vh + vb * k1 / q1 + k1 * k1) / d1,
                           2.0 * (k1 * k1 - vh) / d1,
                           (vh - vb * k1 / q1 + k1 * k1) / d1,
                           2.0 * (k1 * k1 - 1.0) / d1,
                           (1.0 - k1 / q1 + k1 * k1) / d1};

        double f0_2 = 38.13547087602444, q2 = 0.5003270373238773;
        double k2 = d_tan(PI * f0_2 / fs);
        double d2 = 1.0 + k2 / q2 + k2 * k2;
        s2 = KWeightBiquad{1.0, -2.0, 1.0,
                           2.0 * (k2 * k2 - 1.0) / d2,
                           (1.0 - k2 / q2 + k2 * k2) / d2};
    }
    (void)verify_biquad_poles(s1.a1, s1.a2);
    (void)verify_biquad_poles(s2.a1, s2.a2);
    return {s1, s2};
}

} // namespace detail

class LoudnessMeter {
public:
    LoudnessMeter(double sample_rate_hz, std::size_t channels)
        : LoudnessMeter(sample_rate_hz,
                        detail::default_channel_weights(detail::validate_channels(channels))) {}

    static LoudnessMeter with_channel_weights(double sample_rate_hz,
                                              const std::vector<double>& channel_weights) {
        return LoudnessMeter(sample_rate_hz, channel_weights);
    }

    LoudnessMeter(const LoudnessMeter&) = default;
    LoudnessMeter& operator=(const LoudnessMeter&) = default;
    LoudnessMeter(LoudnessMeter&&) noexcept = default;
    LoudnessMeter& operator=(LoudnessMeter&&) noexcept = default;
    ~LoudnessMeter() {
        detail::secure_zero_vec(channel_weights_);
        detail::secure_zero_vec(stage1_state_);
        detail::secure_zero_vec(stage2_state_);
        detail::secure_zero_vec(hop_accum_sq_);
        detail::secure_zero_vec(subblocks_);
        detail::secure_zero_vec(hist_);
        detail::secure_zero_vec(tp_hist_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    const std::vector<double>& channel_weights() const noexcept { return channel_weights_; }
    std::size_t hop_frames() const noexcept { return hop_frames_; }

    void reset() noexcept {
        std::fill(stage1_state_.begin(), stage1_state_.end(), std::array<double, 2>{0.0, 0.0});
        std::fill(stage2_state_.begin(), stage2_state_.end(), std::array<double, 2>{0.0, 0.0});
        for (auto& acc : hop_accum_sq_) acc.reset();
        hop_pos_ = 0u;
        std::fill(subblocks_.begin(), subblocks_.end(), detail::ScaledPower{});
        subblock_head_ = 0u;
        subblock_count_ = 0u;
        std::fill(hist_.begin(), hist_.end(), detail::HistBin{});
        total_frames_ = 0u;
        total_unweighted_sq_.reset();
        sample_peak_ = 0.0;
        true_peak_ = 0.0;
        std::fill(tp_hist_.begin(), tp_hist_.end(), std::array<double, 3>{0.0, 0.0, 0.0});
    }

    LoudnessSnapshot process_block(const std::vector<std::vector<double>>& channels) {
        std::size_t frames = detail::validate_readonly_audio_vecs(channels_, channels);
        if (frames == 0u) return snapshot();
        std::vector<const double*> ptrs(channels_);
        for (std::size_t c = 0u; c < channels_; ++c) ptrs[c] = channels[c].data();
        LoudnessMeter trial = *this;
        LoudnessSnapshot snap = trial.process_staged(ptrs.data(), frames);
        *this = std::move(trial);
        return snap;
    }

    LoudnessSnapshot process_block(const double* const* channels,
                                   std::size_t channel_count,
                                   std::size_t frames) {
        (void)detail::validate_readonly_block_ptrs(channels_, channels, channel_count, frames);
        if (frames == 0u) return snapshot();
        LoudnessMeter trial = *this;
        LoudnessSnapshot snap = trial.process_staged(channels, frames);
        *this = std::move(trial);
        return snap;
    }

    LoudnessSnapshot snapshot() const {
        auto mom_p = window_mean_power(detail::MOMENTARY_SUBBLOCKS);
        auto st_p = window_mean_power(detail::SHORT_TERM_SUBBLOCKS);
        double momentary_lufs = detail::power_to_lufs_floored(mom_p);
        double short_term_lufs = detail::power_to_lufs_floored(st_p);
        double integrated_lufs = compute_integrated_lufs();
        std::uint64_t ch_u64 = static_cast<std::uint64_t>(channels_);
        std::uint64_t total_samples = (total_frames_ <= UINT64_MAX / ch_u64)
                                          ? (total_frames_ * ch_u64)
                                          : UINT64_MAX;
        double rms_linear = total_unweighted_sq_.mean_rms(total_samples);

        double tp = true_peak_;
        if (total_frames_ >= 2u) {
            for (const auto& h : tp_hist_) {
                tp = detail::d_fmax(tp, detail::eval_polyphase_window({h[0], h[1], h[2], 0.0}));
                tp = detail::d_fmax(tp, detail::eval_polyphase_window({h[1], h[2], 0.0, 0.0}));
            }
        }
        double clean_tp = detail::flush_denormal_unchecked(tp);
        return LoudnessSnapshot{
            momentary_lufs,
            short_term_lufs,
            integrated_lufs,
            rms_linear,
            linear_to_db_floored(rms_linear, MIN_GAIN_DB),
            detail::flush_denormal_unchecked(sample_peak_),
            clean_tp,
            linear_to_db_floored(clean_tp, MIN_GAIN_DB)
        };
    }

private:
    LoudnessMeter(double sample_rate_hz, const std::vector<double>& weights_in)
        : sample_rate_hz_(detail::validate_loudness_sample_rate(sample_rate_hz)),
          channels_(detail::validate_channels(weights_in.size())) {
        channel_weights_.reserve(channels_);
        for (double w : weights_in) {
            channel_weights_.push_back(detail::validate_range("channel_weight", w, 0.0, 16.0));
        }
        auto [s1, s2] = detail::design_k_weighting(sample_rate_hz_);
        stage1_ = s1;
        stage2_ = s2;
        stage1_state_.assign(channels_, std::array<double, 2>{0.0, 0.0});
        stage2_state_.assign(channels_, std::array<double, 2>{0.0, 0.0});
        double hop_f = detail::d_round(0.1 * sample_rate_hz_);
        hop_frames_ = (hop_f >= 1.0) ? static_cast<std::size_t>(hop_f) : 1u;
        hop_accum_sq_.assign(channels_, detail::ScaledSqAccum{});
        subblocks_.assign(detail::SHORT_TERM_SUBBLOCKS, detail::ScaledPower{});
        hist_.assign(detail::HIST_NUM_BINS, detail::HistBin{});
        tp_hist_.assign(channels_, std::array<double, 3>{0.0, 0.0, 0.0});
    }

    LoudnessSnapshot process_staged(const double* const* channels, std::size_t frames) {
        for (std::size_t f = 0u; f < frames; ++f) {
            for (std::size_t c = 0u; c < channels_; ++c) {
                double s = detail::flush_denormal_unchecked(channels[c][f]);
                double abs_s = detail::d_fabs(s);
                if (abs_s > sample_peak_) sample_peak_ = abs_s;
                if (abs_s > true_peak_) true_peak_ = abs_s;

                auto [h0, h1, h2] = tp_hist_[c];
                if (total_frames_ >= 2u) {
                    double tp = detail::eval_polyphase_window({h0, h1, h2, s});
                    if (tp > true_peak_) true_peak_ = tp;
                }
                tp_hist_[c] = {h1, h2, s};

                total_unweighted_sq_.add_sample(s);
                double k1 = stage1_.step(s, stage1_state_[c]);
                double k2 = stage2_.step(k1, stage2_state_[c]);
                hop_accum_sq_[c].add_sample(k2);
            }
            if (total_frames_ < UINT64_MAX) total_frames_ += 1u;
            hop_pos_ += 1u;
            if (hop_pos_ == hop_frames_) {
                commit_hop();
            }
        }
        return snapshot();
    }

    void commit_hop() {
        detail::ScaledPower weighted;
        for (std::size_t c = 0u; c < channels_; ++c) {
            auto ch_mean = hop_accum_sq_[c].mean_power(hop_frames_);
            weighted.add_weighted(ch_mean, channel_weights_[c]);
        }
        subblocks_[subblock_head_] = weighted;
        subblock_head_ = (subblock_head_ + 1u) % detail::SHORT_TERM_SUBBLOCKS;
        if (subblock_count_ < UINT64_MAX) subblock_count_ += 1u;
        for (auto& acc : hop_accum_sq_) acc.reset();
        hop_pos_ = 0u;

        if (subblock_count_ >= static_cast<std::uint64_t>(detail::MOMENTARY_SUBBLOCKS)) {
            auto block_power = completed_window_mean(detail::MOMENTARY_SUBBLOCKS);
            auto lufs = block_power.to_lufs();
            if (lufs.has_value() && *lufs > detail::ABSOLUTE_GATE_LUFS) {
                std::size_t bin = detail::lufs_to_bin(*lufs);
                if (hist_[bin].count < UINT64_MAX) hist_[bin].count += 1u;
                hist_[bin].power_sum.add_weighted(block_power, 1.0);
            }
        }
    }

    detail::ScaledPower completed_window_mean(std::size_t max_subblocks) const noexcept {
        std::size_t count = (subblock_count_ < static_cast<std::uint64_t>(max_subblocks))
                                ? static_cast<std::size_t>(subblock_count_)
                                : max_subblocks;
        if (count == 0u) return detail::ScaledPower{};
        detail::ScaledPower sum;
        for (std::size_t k = 1u; k <= count; ++k) {
            std::size_t idx = (subblock_head_ + detail::SHORT_TERM_SUBBLOCKS - k) %
                              detail::SHORT_TERM_SUBBLOCKS;
            sum.add_weighted(subblocks_[idx], 1.0);
        }
        return sum.div_count(static_cast<std::uint64_t>(count));
    }

    detail::ScaledPower window_mean_power(std::size_t max_subblocks) const noexcept {
        if (subblock_count_ > 0u) return completed_window_mean(max_subblocks);
        if (hop_pos_ == 0u) return detail::ScaledPower{};
        detail::ScaledPower weighted;
        for (std::size_t c = 0u; c < channels_; ++c) {
            auto ch_mean = hop_accum_sq_[c].mean_power(hop_pos_);
            weighted.add_weighted(ch_mean, channel_weights_[c]);
        }
        return weighted;
    }

    double compute_integrated_lufs() const {
        std::uint64_t abs_count = 0u;
        detail::ScaledPower abs_power_sum;
        for (const auto& bin : hist_) {
            if (bin.count > 0u) {
                abs_count = (UINT64_MAX - abs_count >= bin.count)
                                ? (abs_count + bin.count)
                                : UINT64_MAX;
                abs_power_sum.add_weighted(bin.power_sum, 1.0);
            }
        }
        auto abs_lufs = abs_power_sum.div_count(abs_count).to_lufs();
        if (!abs_lufs.has_value()) return MIN_GAIN_DB;
        double rel_threshold = *abs_lufs + detail::RELATIVE_GATE_OFFSET_LU;

        std::uint64_t rel_count = 0u;
        detail::ScaledPower rel_power_sum;
        for (const auto& bin : hist_) {
            if (bin.count == 0u) continue;
            auto bin_lufs = bin.power_sum.div_count(bin.count).to_lufs();
            if (bin_lufs.has_value() && *bin_lufs > rel_threshold) {
                rel_count = (UINT64_MAX - rel_count >= bin.count)
                                ? (rel_count + bin.count)
                                : UINT64_MAX;
                rel_power_sum.add_weighted(bin.power_sum, 1.0);
            }
        }
        if (rel_count == 0u) return MIN_GAIN_DB;
        return detail::power_to_lufs_floored(rel_power_sum.div_count(rel_count));
    }

    double sample_rate_hz_ = 48000.0;
    std::size_t channels_ = 1u;
    std::vector<double> channel_weights_;
    detail::KWeightBiquad stage1_{};
    detail::KWeightBiquad stage2_{};
    std::vector<std::array<double, 2>> stage1_state_;
    std::vector<std::array<double, 2>> stage2_state_;
    std::size_t hop_frames_ = 4800u;
    std::vector<detail::ScaledSqAccum> hop_accum_sq_;
    std::size_t hop_pos_ = 0u;
    std::vector<detail::ScaledPower> subblocks_;
    std::size_t subblock_head_ = 0u;
    std::uint64_t subblock_count_ = 0u;
    std::vector<detail::HistBin> hist_;
    std::uint64_t total_frames_ = 0u;
    detail::ScaledSqAccum total_unweighted_sq_{};
    double sample_peak_ = 0.0;
    double true_peak_ = 0.0;
    std::vector<std::array<double, 3>> tp_hist_;
};

} // namespace daw_eq_dynamics
} // namespace ca

#endif // CA_DAW_EQ_DYNAMICS_HPP

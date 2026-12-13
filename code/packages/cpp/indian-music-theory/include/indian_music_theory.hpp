// indian_music_theory.hpp - IND01 Indian Classical Music Theory (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::indian_music_theory`, matching the Rust `indian-music-theory`
// (`IND01`) and `indian-music-theory.warrant` contracts:
// - Exact-rational 22-Shruti tuning & checked arithmetic (`RationalRatio`, `shruti_ratio`)
// - Bounded, zero-regex Scala (`.scl`) parser & exporter (`ScalaScale`, `parse_scl`)
// - 10 Hindustani Thaats, algorithmic 72 Carnatic Melakartas, & 17 canonical Ragas
// - 12 canonical Talas, Laya/Layakari, & deterministic Tihai solver
// - Microtonal ornament curves (Meend, Gamaka, Andolan, Kan-Swar)
// - Bounded MIDI 1.0 / MPE byte-stream exporter (`+-48` semitone default, up to `+-96`)
//
// Hardened for Zero-CVE:
// - Direct <cfloat>, <cstddef>, <cstdint> includes; zero <cmath>, zero regex, zero recursion.
// - Pre-flight bounds, count, capacity, enum domain, and index validation BEFORE scanning.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization.
// - Subnormals `< 1.0e-30` rejected in positive validators; <= FLT_MAX narrowing helper.
// - Checked std::size_t / std::uint64_t / std::int64_t arithmetic (CWE-190/191/400).
// - Rule-of-5 `= default` copy/move paired with `noexcept` volatile zero-on-free destructors.
#ifndef CA_INDIAN_MUSIC_THEORY_HPP
#define CA_INDIAN_MUSIC_THEORY_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <optional>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace indian_music_theory {

// ================================================================== //
// IND01 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr std::size_t SHRUTI_COUNT                  = 22u;
inline constexpr double MIN_SA_HZ                          = 20.0;
inline constexpr double MAX_SA_HZ                          = 2000.0;
inline constexpr double DEFAULT_SA_HZ                      = 261.6255653005986;
inline constexpr std::int32_t MIN_OCTAVE_SHIFT             = -8;
inline constexpr std::int32_t MAX_OCTAVE_SHIFT             = 8;

inline constexpr std::size_t MAX_SCL_BYTES                 = 65536u;
inline constexpr std::size_t MAX_SCL_DEGREES               = 128u;
inline constexpr double MAX_SCL_CENTS                      = 12000.0;
inline constexpr std::size_t MAX_SCL_DESCRIPTION_BYTES     = 512u;

inline constexpr std::size_t THAAT_COUNT                   = 10u;
inline constexpr std::uint8_t MELAKARTA_COUNT              = 72u;
inline constexpr std::size_t CHAKRA_COUNT                  = 12u;
inline constexpr std::size_t CANONICAL_RAGA_COUNT          = 17u;
inline constexpr std::size_t CANONICAL_TALA_COUNT          = 12u;
inline constexpr std::size_t MAX_RAGA_STEPS                = 4096u;

inline constexpr std::uint64_t MAX_TALA_BEATS              = UINT64_C(1000000);
inline constexpr std::uint64_t MAX_TIHAI_BEATS             = UINT64_C(1000000);
inline constexpr std::size_t MAX_TIHAI_RESULTS             = 4096u;

inline constexpr std::size_t MAX_CURVE_POINTS              = 65536u;
inline constexpr double MAX_ORNAMENT_DURATION_SECONDS      = 60.0;
inline constexpr double MAX_ORNAMENT_CENTS                 = 4800.0;
inline constexpr double MAX_MODULATION_RATE_HZ             = 50.0;

inline constexpr std::uint8_t DEFAULT_MPE_BEND_RANGE_ST    = 48u;
inline constexpr std::uint8_t MAX_MPE_BEND_RANGE_ST        = 96u;
inline constexpr std::uint16_t MIDI_PITCH_BEND_CENTER      = 8192u;
inline constexpr std::uint16_t MIDI_PITCH_BEND_MAX         = 16383u;
inline constexpr std::size_t MAX_MPE_EVENTS                = 65536u;
inline constexpr std::size_t MAX_MPE_BYTES                 = 1048576u;

inline constexpr std::size_t MAX_ERROR_MESSAGE_BYTES       = 256u;
inline constexpr double SUBNORMAL_THRESHOLD                = 1.0e-30;

// ================================================================== //
// Error Taxonomy                                                     //
// ================================================================== //

enum class Error {
    InvalidInput     = 1,
    Overflow         = 2,
    MalformedScale   = 3,
    CapacityExceeded = 4,
    NullPointer      = 5
};

namespace detail {

inline bool is_utf8_char_boundary(std::string_view s, std::size_t pos) noexcept {
    if (pos == 0u || pos >= s.size()) {
        return pos == 0u || pos == s.size();
    }
    unsigned char b = static_cast<unsigned char>(s[pos]);
    return (b & 0xC0u) != 0x80u;
}

inline std::array<char, MAX_ERROR_MESSAGE_BYTES + 1u> bound_error_array(
    std::string_view msg) noexcept {
    std::array<char, MAX_ERROR_MESSAGE_BYTES + 1u> buf{};
    if (msg.size() <= MAX_ERROR_MESSAGE_BYTES) {
        if (!msg.empty()) {
            std::memcpy(buf.data(), msg.data(), msg.size());
        }
        buf[msg.size()] = '\0';
        return buf;
    }
    std::size_t max_prefix = MAX_ERROR_MESSAGE_BYTES - 3u;
    std::size_t end = max_prefix;
    while (end > 0u && !is_utf8_char_boundary(msg, end)) {
        --end;
    }
    if (end > 0u) {
        std::memcpy(buf.data(), msg.data(), end);
    }
    std::memcpy(buf.data() + end, "...", 3u);
    buf[end + 3u] = '\0';
    return buf;
}

} // namespace detail

inline std::string bound_error_message(std::string_view msg) {
    auto arr = detail::bound_error_array(msg);
    return std::string(arr.data());
}

class MusicTheoryError : public std::exception {
public:
    explicit MusicTheoryError(Error code,
                              std::string_view msg = "indian_music_theory error") noexcept
        : code_(code), msg_(detail::bound_error_array(msg)) {}

    Error code() const noexcept { return code_; }
    const char* what() const noexcept override { return msg_.data(); }

private:
    Error code_;
    std::array<char, MAX_ERROR_MESSAGE_BYTES + 1u> msg_;
};

static_assert(std::is_nothrow_move_constructible_v<MusicTheoryError>,
              "MusicTheoryError must be nothrow move constructible");
static_assert(std::is_nothrow_copy_constructible_v<MusicTheoryError>,
              "MusicTheoryError must be nothrow copy constructible");

// ================================================================== //
// Pure ISO C++17 IEEE-754 Math & Hygiene Helpers                     //
// ================================================================== //

namespace detail {

inline constexpr double IMT_PI       = 3.14159265358979323846264338327950288;
inline constexpr double IMT_TWO_PI   = 6.28318530717958647692528676655900577;
inline constexpr double IMT_PIO2     = 1.57079632679489661923132169163975144;
inline constexpr double IMT_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double IMT_LN2      = 0.69314718055994530941723212145817657;

[[noreturn]] inline void fail(Error e, std::string_view msg) {
    throw MusicTheoryError(e, msg);
}

inline void secure_zero_bytes(void* ptr, std::size_t byte_len) noexcept {
    volatile unsigned char* vp = static_cast<volatile unsigned char*>(ptr);
    if (vp == nullptr) return;
    for (std::size_t i = 0u; i < byte_len; ++i) {
        vp[i] = 0u;
    }
}

template <typename T>
inline void secure_zero_vec(std::vector<T>& v) noexcept {
    if (!v.empty()) {
        std::size_t bytes = 0u;
        if (v.size() <= SIZE_MAX / sizeof(T)) {
            bytes = v.size() * sizeof(T);
            secure_zero_bytes(v.data(), bytes);
        }
    }
}

inline void secure_zero_string(std::string& s) noexcept {
    if (!s.empty()) {
        secure_zero_bytes(&s[0], s.size());
    }
}

inline bool checked_add_sz(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (SIZE_MAX - a < b) return false;
    out = a + b;
    return true;
}

inline bool checked_mul_sz(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > SIZE_MAX / a) return false;
    out = a * b;
    return true;
}

inline bool checked_add_u64(std::uint64_t a, std::uint64_t b, std::uint64_t& out) noexcept {
    if (UINT64_MAX - a < b) return false;
    out = a + b;
    return true;
}

inline bool checked_mul_u64(std::uint64_t a, std::uint64_t b, std::uint64_t& out) noexcept {
    if (a != 0u && b > UINT64_MAX / a) return false;
    out = a * b;
    return true;
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double d_abs(double x) noexcept {
    return x < 0.0 ? -x : x;
}

inline double d_canon_zero(double x) noexcept {
    return x == 0.0 ? 0.0 : x;
}

inline double d_ftz(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0 || d_abs(x) < SUBNORMAL_THRESHOLD) return 0.0;
    return x;
}

inline double d_clamp(double x, double lo, double hi) noexcept {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return d_canon_zero(x);
}

inline double d_make_nan() noexcept {
    std::uint64_t u = UINT64_C(0x7FF8000000000000);
    double d = 0.0;
    std::memcpy(&d, &u, sizeof(d));
    return d;
}

inline double d_floor(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (d_abs(x) >= 4503599627370496.0) return x;
    double t = static_cast<double>(static_cast<std::int64_t>(x));
    return d_canon_zero((x < t) ? (t - 1.0) : t);
}

inline double d_round(double x) noexcept {
    if (!d_isfinite(x)) return x;
    double ax = d_abs(x);
    if (ax >= 4503599627370496.0) return x;
    double fl = d_floor(ax);
    double frac = ax - fl;
    double r = (frac >= 0.5) ? (fl + 1.0) : fl;
    return d_canon_zero((x < 0.0) ? -r : r);
}

inline double d_pow2i(int k) noexcept {
    double result = 1.0;
    double base = (k < 0) ? 0.5 : 2.0;
    unsigned int n = (k < 0)
        ? (static_cast<unsigned int>(-(k + 1)) + 1u)
        : static_cast<unsigned int>(k);
    while (n > 0u) {
        if ((n & 1u) != 0u) result *= base;
        n >>= 1u;
        if (n > 0u) base *= base;
    }
    return result;
}

inline double d_powi(double base, std::int32_t exp_val) noexcept {
    if (exp_val == 0) return 1.0;
    double result = 1.0;
    double b = base;
    std::uint32_t n = 0u;
    if (exp_val < 0) {
        n = static_cast<std::uint32_t>(-(exp_val + 1)) + 1u;
        b = 1.0 / base;
    } else {
        n = static_cast<std::uint32_t>(exp_val);
    }
    while (n > 0u) {
        if ((n & 1u) != 0u) result *= b;
        n >>= 1u;
        if (n > 0u) b *= b;
    }
    return result;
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
        std::int64_t turns = static_cast<std::int64_t>(x / IMT_TWO_PI);
        x -= static_cast<double>(turns) * IMT_TWO_PI;
    }
    double q_raw = x * IMT_INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    if (r > IMT_PIO2) {
        r -= IMT_PIO2;
        q += 1;
    } else if (r < -IMT_PIO2) {
        r += IMT_PIO2;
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
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    return s;
}

inline double d_cos(double x) noexcept {
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    return c;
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

inline double d_exp2(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x < -1020.0) return 0.0;
    if (x > 1020.0) return DBL_MAX;
    double rk = d_round(x);
    int k = static_cast<int>(rk);
    double f = x - rk;
    return d_exp(f * IMT_LN2) * d_pow2i(k);
}

inline double d_log2(double x) noexcept {
    constexpr double SQRT_HALF = 0.70710678118654752440;
    constexpr double SQRT_TWO  = 1.41421356237309504880;
    if (!d_isfinite(x) || x <= 0.0) return d_make_nan();
    double m = x;
    int k = 0;
    while (m < SQRT_HALF) { m *= 2.0; --k; }
    while (m >= SQRT_TWO) { m *= 0.5; ++k; }
    double u = (m - 1.0) / (m + 1.0);
    double u2 = u * u;
    double term = u;
    double sum = 0.0;
    for (int i = 0; i < 18; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    return d_canon_zero(static_cast<double>(k) + (2.0 * sum) / IMT_LN2);
}

inline bool is_ascii_ws(char c) noexcept {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\v' || c == '\f';
}

inline std::string_view trim_ascii(std::string_view sv) noexcept {
    std::size_t a = 0u;
    std::size_t b = sv.size();
    while (a < b && is_ascii_ws(sv[a])) ++a;
    while (b > a && is_ascii_ws(sv[b - 1u])) --b;
    return sv.substr(a, b - a);
}

inline std::string_view trim_start_ascii(std::string_view sv) noexcept {
    std::size_t a = 0u;
    while (a < sv.size() && is_ascii_ws(sv[a])) ++a;
    return sv.substr(a);
}

} // namespace detail

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::InvalidInput, "non-finite floating-point value");
    }
    return detail::d_ftz(x);
}

inline float narrow_f32(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::InvalidInput, "non-finite floating-point value");
    }
    double mag = detail::d_abs(x);
    if (mag > static_cast<double>(FLT_MAX)) {
        detail::fail(Error::Overflow, "double value exceeds FLT_MAX");
    }
    double ftz = (mag < static_cast<double>(FLT_MIN)) ? 0.0 : x;
    return (ftz == 0.0) ? 0.0f : static_cast<float>(ftz);
}

// ================================================================== //
// Portable 128-bit Unsigned Arithmetic & Iterative GCD               //
// ================================================================== //

struct U128 {
    std::uint64_t hi = 0u;
    std::uint64_t lo = 0u;

    constexpr bool operator==(const U128& o) const noexcept {
        return hi == o.hi && lo == o.lo;
    }
    constexpr bool operator!=(const U128& o) const noexcept {
        return !(*this == o);
    }
};

constexpr std::uint64_t gcd_u64(std::uint64_t a, std::uint64_t b) noexcept {
    while (b != 0u) {
        std::uint64_t r = a % b;
        a = b;
        b = r;
    }
    return a;
}

namespace detail {

constexpr int u128_cmp(U128 a, U128 b) noexcept {
    if (a.hi < b.hi) return -1;
    if (a.hi > b.hi) return 1;
    if (a.lo < b.lo) return -1;
    if (a.lo > b.lo) return 1;
    return 0;
}

constexpr U128 u128_sub(U128 a, U128 b) noexcept {
    std::uint64_t lo = a.lo - b.lo;
    std::uint64_t borrow = (a.lo < b.lo) ? UINT64_C(1) : UINT64_C(0);
    std::uint64_t hi = a.hi - b.hi - borrow;
    return U128{hi, lo};
}

inline bool u128_shl1_checked(U128 a, U128& out) noexcept {
    if ((a.hi >> 63u) != 0u) return false;
    out = U128{(a.hi << 1u) | (a.lo >> 63u), a.lo << 1u};
    return true;
}

constexpr U128 u128_mul_u64(std::uint64_t a, std::uint64_t b) noexcept {
    std::uint64_t a0 = a & UINT64_C(0xFFFFFFFF);
    std::uint64_t a1 = a >> 32u;
    std::uint64_t b0 = b & UINT64_C(0xFFFFFFFF);
    std::uint64_t b1 = b >> 32u;

    std::uint64_t p00 = a0 * b0;
    std::uint64_t p01 = a0 * b1;
    std::uint64_t p10 = a1 * b0;
    std::uint64_t p11 = a1 * b1;

    std::uint64_t mid1 = (p00 >> 32u)
                       + (p01 & UINT64_C(0xFFFFFFFF))
                       + (p10 & UINT64_C(0xFFFFFFFF));
    std::uint64_t lo = (p00 & UINT64_C(0xFFFFFFFF)) | (mid1 << 32u);
    std::uint64_t hi = p11 + (p01 >> 32u) + (p10 >> 32u) + (mid1 >> 32u);
    return U128{hi, lo};
}

inline bool u128_div_rem(U128 num, U128 den, U128& q_out, U128& r_out) noexcept {
    if (den.hi == 0u && den.lo == 0u) return false;
    if (num.hi == 0u && den.hi == 0u) {
        q_out = U128{0u, num.lo / den.lo};
        r_out = U128{0u, num.lo % den.lo};
        return true;
    }
    if (u128_cmp(num, den) < 0) {
        q_out = U128{0u, 0u};
        r_out = num;
        return true;
    }
    U128 q{0u, 0u};
    U128 r{0u, 0u};
    for (int bit = 127; bit >= 0; --bit) {
        std::uint64_t src_bit = (bit >= 64)
            ? ((num.hi >> static_cast<unsigned int>(bit - 64)) & 1u)
            : ((num.lo >> static_cast<unsigned int>(bit)) & 1u);
        r.hi = (r.hi << 1u) | (r.lo >> 63u);
        r.lo = (r.lo << 1u) | src_bit;
        if (u128_cmp(r, den) >= 0) {
            r = u128_sub(r, den);
            if (bit >= 64) {
                q.hi |= (UINT64_C(1) << static_cast<unsigned int>(bit - 64));
            } else {
                q.lo |= (UINT64_C(1) << static_cast<unsigned int>(bit));
            }
        }
    }
    q_out = q;
    r_out = r;
    return true;
}

} // namespace detail

inline U128 gcd_u128(U128 a, U128 b) noexcept {
    while (b.hi != 0u || b.lo != 0u) {
        if (a.hi == 0u && b.hi == 0u) {
            return U128{0u, gcd_u64(a.lo, b.lo)};
        }
        U128 q{}, r{};
        (void)detail::u128_div_rem(a, b, q, r);
        a = b;
        b = r;
    }
    return a;
}

// ================================================================== //
// 1. 22-Shruti Exact-Rational Tuning Engine                          //
// ================================================================== //

inline double validate_sa_hz(double sa_hz) {
    if (!detail::d_isfinite(sa_hz) || sa_hz < MIN_SA_HZ || sa_hz > MAX_SA_HZ) {
        detail::fail(Error::InvalidInput, "sa_hz must be finite and within [20.0, 2000.0]");
    }
    return detail::d_canon_zero(sa_hz);
}

struct RationalRatio {
    std::uint64_t num = 1u;
    std::uint64_t den = 1u;

    static constexpr RationalRatio from_reduced(std::uint64_t n, std::uint64_t d) noexcept {
        return RationalRatio{n, d};
    }

    static RationalRatio create(std::uint64_t n, std::uint64_t d) {
        if (n == 0u || d == 0u) {
            detail::fail(Error::InvalidInput,
                         "rational pitch ratio numerator and denominator must both be > 0");
        }
        std::uint64_t g = gcd_u64(n, d);
        return RationalRatio{n / g, d / g};
    }

    RationalRatio checked_mul(RationalRatio other) const {
        ensure_positive();
        other.ensure_positive();
        std::uint64_t g1 = gcd_u64(num, other.den);
        std::uint64_t g2 = gcd_u64(other.num, den);
        U128 num_wide = detail::u128_mul_u64(num / g1, other.num / g2);
        U128 den_wide = detail::u128_mul_u64(den / g2, other.den / g1);
        U128 g = gcd_u128(num_wide, den_wide);
        U128 qn{}, qd{}, rem{};
        (void)detail::u128_div_rem(num_wide, g, qn, rem);
        (void)detail::u128_div_rem(den_wide, g, qd, rem);
        if (qn.hi != 0u || qd.hi != 0u) {
            detail::fail(Error::Overflow, "rational multiplication overflow");
        }
        return RationalRatio{qn.lo, qd.lo};
    }

    constexpr RationalRatio recip() const noexcept {
        return RationalRatio{den, num};
    }

    RationalRatio checked_div(RationalRatio other) const {
        ensure_positive();
        other.ensure_positive();
        return checked_mul(other.recip());
    }

    RationalRatio normalize_to_octave() const {
        ensure_positive();
        U128 n{0u, num};
        U128 d{0u, den};
        while (detail::u128_cmp(n, d) < 0) {
            if (!detail::u128_shl1_checked(n, n)) {
                detail::fail(Error::Overflow, "octave fold numerator overflow");
            }
        }
        for (;;) {
            U128 two_d{};
            if (!detail::u128_shl1_checked(d, two_d)) {
                break;
            }
            if (detail::u128_cmp(n, two_d) < 0) {
                break;
            }
            d = two_d;
        }
        U128 g = gcd_u128(n, d);
        U128 qn{}, qd{}, rem{};
        (void)detail::u128_div_rem(n, g, qn, rem);
        (void)detail::u128_div_rem(d, g, qd, rem);
        if (qn.hi != 0u || qd.hi != 0u) {
            detail::fail(Error::Overflow, "normalized ratio exceeds uint64_t");
        }
        return RationalRatio{qn.lo, qd.lo};
    }

    double to_f64() const noexcept {
        if (num == 0u || den == 0u) return detail::d_make_nan();
        return detail::d_ftz(static_cast<double>(num) / static_cast<double>(den));
    }

    double to_cents() const noexcept {
        if (num == 0u || den == 0u) return detail::d_make_nan();
        return detail::d_ftz(1200.0 * detail::d_log2(static_cast<double>(num) /
                                                     static_cast<double>(den)));
    }

    double to_frequency_hz(double sa_hz, std::int32_t octave_shift) const {
        ensure_positive();
        double sa = validate_sa_hz(sa_hz);
        if (octave_shift < MIN_OCTAVE_SHIFT || octave_shift > MAX_OCTAVE_SHIFT) {
            detail::fail(Error::InvalidInput, "octave_shift must be within [-8, 8]");
        }
        double hz = sa * (static_cast<double>(num) / static_cast<double>(den))
                       * detail::d_pow2i(static_cast<int>(octave_shift));
        if (!detail::d_isfinite(hz) || hz < SUBNORMAL_THRESHOLD) {
            detail::fail(Error::Overflow, "computed frequency is non-finite or underflowed");
        }
        return detail::d_canon_zero(hz);
    }

    constexpr bool operator==(RationalRatio other) const noexcept {
        return num == other.num && den == other.den;
    }
    constexpr bool operator!=(RationalRatio other) const noexcept {
        return !(*this == other);
    }
    constexpr bool operator<(RationalRatio other) const noexcept {
        U128 lhs = detail::u128_mul_u64(num, other.den);
        U128 rhs = detail::u128_mul_u64(other.num, den);
        int c = detail::u128_cmp(lhs, rhs);
        if (c != 0) return c < 0;
        if (num != other.num) return num < other.num;
        return den < other.den;
    }

private:
    void ensure_positive() const {
        if (num == 0u || den == 0u) {
            detail::fail(Error::InvalidInput,
                         "rational pitch ratio numerator and denominator must both be > 0");
        }
    }
};

struct ShrutiInfo {
    std::uint8_t index;
    const char* name;
    const char* swara_symbol;
    RationalRatio ratio;
};

inline constexpr std::array<ShrutiInfo, SHRUTI_COUNT> SHRUTI_TABLE = {{
    { 0u,  "Shadja (Sa)",             "S",  RationalRatio::from_reduced(1u, 1u) },
    { 1u,  "Ekashruti Rishabh",       "r1", RationalRatio::from_reduced(256u, 243u) },
    { 2u,  "Dvishruti Rishabh",       "r2", RationalRatio::from_reduced(16u, 15u) },
    { 3u,  "Trishruti Rishabh",       "R1", RationalRatio::from_reduced(10u, 9u) },
    { 4u,  "Chatushruti Rishabh",     "R2", RationalRatio::from_reduced(9u, 8u) },
    { 5u,  "Ekashruti Gandhar",       "g1", RationalRatio::from_reduced(32u, 27u) },
    { 6u,  "Sadharana Gandhar",       "g2", RationalRatio::from_reduced(6u, 5u) },
    { 7u,  "Antara Gandhar",          "G1", RationalRatio::from_reduced(5u, 4u) },
    { 8u,  "Chyuta Madhyama Gandhar", "G2", RationalRatio::from_reduced(81u, 64u) },
    { 9u,  "Shuddha Madhyama",        "M1", RationalRatio::from_reduced(4u, 3u) },
    { 10u, "Ekashruti Madhyama",      "M2", RationalRatio::from_reduced(27u, 20u) },
    { 11u, "Prati Madhyama",          "m1", RationalRatio::from_reduced(45u, 32u) },
    { 12u, "Tivra Madhyama",          "m2", RationalRatio::from_reduced(729u, 512u) },
    { 13u, "Panchama (Pa)",           "P",  RationalRatio::from_reduced(3u, 2u) },
    { 14u, "Ekashruti Dhaivat",       "d1", RationalRatio::from_reduced(128u, 81u) },
    { 15u, "Dvishruti Dhaivat",       "d2", RationalRatio::from_reduced(8u, 5u) },
    { 16u, "Trishruti Dhaivat",       "D1", RationalRatio::from_reduced(5u, 3u) },
    { 17u, "Chatushruti Dhaivat",     "D2", RationalRatio::from_reduced(27u, 16u) },
    { 18u, "Kaishiki Nishad",         "n1", RationalRatio::from_reduced(16u, 9u) },
    { 19u, "Komal Nishad",            "n2", RationalRatio::from_reduced(9u, 5u) },
    { 20u, "Kakali Nishad",           "N1", RationalRatio::from_reduced(15u, 8u) },
    { 21u, "Chyuta Shadja Nishad",    "N2", RationalRatio::from_reduced(243u, 128u) }
}};

inline RationalRatio shruti_ratio(std::uint8_t index) {
    if (static_cast<std::size_t>(index) >= SHRUTI_COUNT) {
        detail::fail(Error::InvalidInput, "shruti index must be in 0..21");
    }
    return SHRUTI_TABLE[index].ratio;
}

inline ShrutiInfo shruti_info(std::uint8_t index) {
    if (static_cast<std::size_t>(index) >= SHRUTI_COUNT) {
        detail::fail(Error::InvalidInput, "shruti index must be in 0..21");
    }
    return SHRUTI_TABLE[index];
}

inline double shruti_frequency_hz(std::uint8_t index, double sa_hz, std::int32_t octave_shift) {
    return shruti_ratio(index).to_frequency_hz(sa_hz, octave_shift);
}

// ================================================================== //
// 2. Bounded Scala (.scl) Scale Parser & Exporter                    //
// ================================================================== //

struct SclPitch {
    enum class Kind { Ratio = 0, Cents = 1 };

    Kind kind = Kind::Ratio;
    RationalRatio ratio{1u, 1u};
    double cents = 0.0;

    static constexpr SclPitch from_ratio(RationalRatio r) noexcept {
        return SclPitch{Kind::Ratio, r, 0.0};
    }
    static constexpr SclPitch from_cents(double c) noexcept {
        return SclPitch{Kind::Cents, RationalRatio{1u, 1u}, c};
    }

    double to_cents() const noexcept {
        if (kind == Kind::Ratio) return ratio.to_cents();
        return detail::d_ftz(cents);
    }

    double to_multiplier() const noexcept {
        if (kind == Kind::Ratio) return ratio.to_f64();
        if (!detail::d_isfinite(cents)) return detail::d_make_nan();
        return detail::d_ftz(detail::d_exp2(cents / 1200.0));
    }

    bool operator==(const SclPitch& o) const noexcept {
        if (kind != o.kind) return false;
        if (kind == Kind::Ratio) return ratio == o.ratio;
        return cents == o.cents;
    }
    bool operator!=(const SclPitch& o) const noexcept {
        return !(*this == o);
    }
};

class ScalaScale {
public:
    ScalaScale() = default;
    ScalaScale(std::string desc, std::vector<SclPitch> degs)
        : description(std::move(desc)), degrees(std::move(degs)) {}

    ScalaScale(const ScalaScale&) = default;
    ScalaScale& operator=(const ScalaScale&) = default;
    ScalaScale(ScalaScale&&) noexcept = default;
    ScalaScale& operator=(ScalaScale&&) noexcept = default;

    ~ScalaScale() noexcept {
        detail::secure_zero_string(description);
        detail::secure_zero_vec(degrees);
    }

    double period_multiplier() const noexcept {
        if (degrees.empty()) return 2.0;
        return degrees.back().to_multiplier();
    }

    double frequency_for_degree(double base_hz, std::int32_t degree) const {
        double base = validate_sa_hz(base_hz);
        if (degrees.empty()) {
            if (degree == 0) return base;
            detail::fail(Error::InvalidInput, "0-degree Scala scale only defines degree 0");
        }
        if (degree < -1024 || degree > 1024) {
            detail::fail(Error::InvalidInput, "degree must be within [-1024, 1024]");
        }
        if (degrees.size() > MAX_SCL_DEGREES) {
            detail::fail(Error::CapacityExceeded, "Scala degrees exceed MAX_SCL_DEGREES");
        }
        std::int32_t len = static_cast<std::int32_t>(degrees.size());
        std::int32_t octave = degree / len;
        std::int32_t rem = degree % len;
        if (rem < 0) {
            rem += len;
            octave -= 1;
        }
        std::size_t step = static_cast<std::size_t>(rem);

        double period = period_multiplier();
        if (!detail::d_isfinite(period) || period <= 0.0) {
            detail::fail(Error::InvalidInput, "invalid scale period");
        }
        double step_mult = (step == 0u) ? 1.0 : degrees[step - 1u].to_multiplier();
        if (!detail::d_isfinite(step_mult) || step_mult <= 0.0) {
            detail::fail(Error::InvalidInput, "invalid scale degree multiplier");
        }
        double hz = base * detail::d_powi(period, octave) * step_mult;
        if (!detail::d_isfinite(hz) || hz < SUBNORMAL_THRESHOLD) {
            detail::fail(Error::Overflow, "computed Scala frequency underflowed or non-finite");
        }
        return detail::d_canon_zero(hz);
    }

    bool operator==(const ScalaScale& o) const noexcept {
        return description == o.description && degrees == o.degrees;
    }
    bool operator!=(const ScalaScale& o) const noexcept {
        return !(*this == o);
    }

    std::string description;
    std::vector<SclPitch> degrees;
};

static_assert(std::is_nothrow_move_constructible_v<ScalaScale>,
              "ScalaScale must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<ScalaScale>,
              "ScalaScale must be nothrow move assignable");

namespace detail {

inline std::uint64_t parse_strict_u64(std::string_view raw) {
    if (raw.empty()) {
        fail(Error::MalformedScale, "expected unsigned ASCII integer");
    }
    std::uint64_t acc = 0u;
    for (char ch : raw) {
        unsigned char uc = static_cast<unsigned char>(ch);
        if (uc < static_cast<unsigned char>('0') || uc > static_cast<unsigned char>('9')) {
            fail(Error::MalformedScale, "expected unsigned ASCII integer in ratio");
        }
        std::uint64_t d = static_cast<std::uint64_t>(uc - static_cast<unsigned char>('0'));
        if (acc > (UINT64_MAX - d) / UINT64_C(10)) {
            fail(Error::MalformedScale, "integer overflow in ratio");
        }
        acc = acc * UINT64_C(10) + d;
    }
    return acc;
}

inline double parse_strict_cents(std::string_view s) {
    if (s.empty() || s[0] == '+' || s[0] == '-') {
        fail(Error::MalformedScale, "invalid cents literal");
    }
    std::size_t i = 0u;
    bool seen_dot = false;
    std::size_t digits_before = 0u;
    std::size_t digits_after = 0u;
    std::uint64_t mant = 0u;
    std::size_t sig_digits = 0u;
    bool seen_nonzero = false;
    std::int64_t exp10 = 0;

    while (i < s.size()) {
        char c = s[i];
        if (c >= '0' && c <= '9') {
            std::uint64_t d = static_cast<std::uint64_t>(static_cast<unsigned char>(c - '0'));
            if (!seen_dot) ++digits_before;
            else ++digits_after;
            if (d != 0u || seen_nonzero) {
                seen_nonzero = true;
                if (sig_digits < 18u) {
                    mant = mant * UINT64_C(10) + d;
                    ++sig_digits;
                    if (seen_dot) exp10 -= 1;
                } else if (!seen_dot) {
                    if (exp10 > 1000) fail(Error::MalformedScale, "cents exponent overflow");
                    exp10 += 1;
                }
            } else if (seen_dot) {
                if (exp10 < -1000) fail(Error::MalformedScale, "cents underflow");
                exp10 -= 1;
            }
            ++i;
        } else if (c == '.') {
            if (seen_dot) fail(Error::MalformedScale, "multiple decimal points in cents");
            seen_dot = true;
            ++i;
        } else if (c == 'e' || c == 'E') {
            bool exp_neg = false;
            std::int64_t exp_val = 0;
            std::size_t exp_digits = 0u;
            ++i;
            if (i < s.size() && (s[i] == '+' || s[i] == '-')) {
                exp_neg = (s[i] == '-');
                ++i;
            }
            while (i < s.size()) {
                char ec = s[i];
                if (ec < '0' || ec > '9') fail(Error::MalformedScale, "invalid exponent");
                if (exp_val < 10000) exp_val = exp_val * 10 + static_cast<std::int64_t>(ec - '0');
                ++exp_digits;
                ++i;
            }
            if (exp_digits == 0u) fail(Error::MalformedScale, "empty exponent");
            exp10 += exp_neg ? -exp_val : exp_val;
            break;
        } else {
            fail(Error::MalformedScale, "invalid character in cents literal");
        }
    }

    if (!seen_dot || (digits_before + digits_after) == 0u || mant == 0u) {
        fail(Error::MalformedScale, "cents must be positive decimal literal");
    }
    if (exp10 > 20 || exp10 < -50) {
        fail(Error::MalformedScale, "cents out of supported decimal range");
    }
    double val = static_cast<double>(mant);
    while (exp10 > 0) {
        val *= 10.0;
        --exp10;
        if (!d_isfinite(val) || val > MAX_SCL_CENTS * 10.0) {
            fail(Error::MalformedScale, "cents exceed MAX_SCL_CENTS");
        }
    }
    while (exp10 < 0) {
        val /= 10.0;
        ++exp10;
    }
    if (!d_isfinite(val) || val < SUBNORMAL_THRESHOLD || val > MAX_SCL_CENTS) {
        fail(Error::MalformedScale, "cents must be finite and in [1e-30, 12000.0]");
    }
    return val;
}

inline SclPitch parse_scl_pitch_line(std::string_view line) {
    std::size_t bang = line.find('!');
    std::string_view before = (bang == std::string_view::npos) ? line : line.substr(0u, bang);
    std::string_view trimmed = trim_ascii(before);
    if (trimmed.empty()) {
        fail(Error::MalformedScale, "empty pitch line");
    }
    std::size_t tok_end = 0u;
    while (tok_end < trimmed.size() && !is_ascii_ws(trimmed[tok_end])) {
        ++tok_end;
    }
    std::string_view tok = trimmed.substr(0u, tok_end);

    bool has_dot = tok.find('.') != std::string_view::npos;
    std::size_t slash_pos = tok.find('/');
    if (has_dot) {
        if (slash_pos != std::string_view::npos) {
            fail(Error::MalformedScale, "pitch line cannot mix '.' cents and '/' ratio");
        }
        return SclPitch::from_cents(parse_strict_cents(tok));
    }

    if (slash_pos != std::string_view::npos) {
        std::string_view num_str = tok.substr(0u, slash_pos);
        std::string_view den_str = tok.substr(slash_pos + 1u);
        if (den_str.find('/') != std::string_view::npos) {
            fail(Error::MalformedScale, "ratio line contains multiple '/' separators");
        }
        std::uint64_t num = parse_strict_u64(num_str);
        std::uint64_t den = parse_strict_u64(den_str);
        if (num == 0u || den == 0u) {
            fail(Error::MalformedScale, "ratio numerator and denominator must be > 0");
        }
        RationalRatio r = RationalRatio::create(num, den);
        if (r.num <= r.den) {
            fail(Error::MalformedScale, "Scala pitch ratio must be > 1/1");
        }
        return SclPitch::from_ratio(r);
    }

    std::uint64_t num = parse_strict_u64(tok);
    if (num <= 1u) {
        fail(Error::MalformedScale, "Scala pitch ratio must be > 1/1");
    }
    return SclPitch::from_ratio(RationalRatio::create(num, UINT64_C(1)));
}

} // namespace detail

inline ScalaScale parse_scl(std::string_view input) {
    if (input.size() > MAX_SCL_BYTES) {
        detail::fail(Error::CapacityExceeded, "Scala .scl input exceeds MAX_SCL_BYTES");
    }
    if (input.empty()) {
        detail::fail(Error::MalformedScale, "empty Scala .scl input");
    }
    if (input.find('\0') != std::string_view::npos) {
        detail::fail(Error::MalformedScale, "embedded NUL byte in Scala .scl input");
    }

    std::optional<std::string> description;
    std::optional<std::size_t> expected_degrees;
    std::vector<SclPitch> degrees;

    std::size_t pos = 0u;
    while (pos < input.size()) {
        std::size_t nl = input.find('\n', pos);
        std::string_view raw_line = (nl == std::string_view::npos)
            ? input.substr(pos)
            : input.substr(pos, nl - pos);
        pos = (nl == std::string_view::npos) ? input.size() : (nl + 1u);

        if (!raw_line.empty() && raw_line.back() == '\r') {
            raw_line.remove_suffix(1u);
        }
        std::string_view trimmed_start = detail::trim_start_ascii(raw_line);
        if (!trimmed_start.empty() && trimmed_start.front() == '!') {
            continue;
        }

        if (!description.has_value()) {
            std::string_view desc = detail::trim_ascii(raw_line);
            if (desc.size() > MAX_SCL_DESCRIPTION_BYTES) {
                std::size_t end = MAX_SCL_DESCRIPTION_BYTES;
                while (end > 0u && !detail::is_utf8_char_boundary(desc, end)) {
                    --end;
                }
                desc = desc.substr(0u, end);
            }
            description.emplace(desc);
            continue;
        }

        if (!expected_degrees.has_value()) {
            std::uint64_t count_u64 = detail::parse_strict_u64(detail::trim_ascii(raw_line));
            if (count_u64 > static_cast<std::uint64_t>(MAX_SCL_DEGREES)) {
                detail::fail(Error::CapacityExceeded, "Scala degree count exceeds MAX_SCL_DEGREES");
            }
            std::size_t count = static_cast<std::size_t>(count_u64);
            degrees.reserve(count);
            expected_degrees = count;
            continue;
        }

        if (degrees.size() >= *expected_degrees) {
            if (detail::trim_ascii(raw_line).empty()) {
                continue;
            }
            detail::fail(Error::MalformedScale, "extra pitch line beyond declared degrees");
        }

        degrees.push_back(detail::parse_scl_pitch_line(raw_line));
    }

    if (!description.has_value() || !expected_degrees.has_value() ||
        degrees.size() != *expected_degrees) {
        detail::fail(Error::MalformedScale, "incomplete or mismatched Scala .scl document");
    }

    return ScalaScale(std::move(*description), std::move(degrees));
}

inline std::string export_22_shruti_scl() {
    std::string out = "! Canonical 22-Shruti Just Intonation Scale (IND01)\n22-Shruti\n22\n!\n";
    for (std::size_t i = 1u; i < SHRUTI_COUNT; ++i) {
        const auto& info = SHRUTI_TABLE[i];
        out += std::to_string(info.ratio.num);
        out += '/';
        out += std::to_string(info.ratio.den);
        out += " ! ";
        out += info.name;
        out += '\n';
    }
    out += "2/1 ! Tara Shadja\n";
    return out;
}

// ================================================================== //
// 3. Hindustani Thaats, 72 Carnatic Melakartas & Canonical Ragas     //
// ================================================================== //

enum class Tradition {
    Hindustani = 0,
    Carnatic   = 1
};

enum class Swara {
    Sa         = 0,
    KomalRe    = 1,
    ShuddhaRe  = 2,
    KomalGa    = 3,
    ShuddhaGa  = 4,
    ShuddhaMa  = 5,
    TivraMa    = 6,
    Pa         = 7,
    KomalDha   = 8,
    ShuddhaDha = 9,
    KomalNi    = 10,
    ShuddhaNi  = 11
};

constexpr const char* swara_symbol(Swara sw) noexcept {
    switch (sw) {
        case Swara::Sa:         return "S";
        case Swara::KomalRe:    return "r";
        case Swara::ShuddhaRe:  return "R";
        case Swara::KomalGa:    return "g";
        case Swara::ShuddhaGa:  return "G";
        case Swara::ShuddhaMa:  return "M";
        case Swara::TivraMa:    return "M'";
        case Swara::Pa:         return "P";
        case Swara::KomalDha:   return "d";
        case Swara::ShuddhaDha: return "D";
        case Swara::KomalNi:    return "n";
        case Swara::ShuddhaNi:  return "N";
    }
    return "";
}

constexpr std::uint8_t swara_default_shruti_index(Swara sw) noexcept {
    switch (sw) {
        case Swara::Sa:         return 0u;
        case Swara::KomalRe:    return 2u;
        case Swara::ShuddhaRe:  return 4u;
        case Swara::KomalGa:    return 6u;
        case Swara::ShuddhaGa:  return 7u;
        case Swara::ShuddhaMa:  return 9u;
        case Swara::TivraMa:    return 11u;
        case Swara::Pa:         return 13u;
        case Swara::KomalDha:   return 15u;
        case Swara::ShuddhaDha: return 16u;
        case Swara::KomalNi:    return 18u;
        case Swara::ShuddhaNi:  return 20u;
    }
    return 0u;
}

enum class Thaat {
    Bilawal  = 0,
    Kalyan   = 1,
    Khamaj   = 2,
    Bhairav  = 3,
    Poorvi   = 4,
    Marwa    = 5,
    Kafi     = 6,
    Asavari  = 7,
    Bhairavi = 8,
    Todi     = 9
};

struct ThaatInfo {
    Thaat thaat;
    const char* name;
    std::array<Swara, 7> swaras;
    std::array<std::uint8_t, 7> shruti_indices;
};

inline constexpr std::array<ThaatInfo, THAAT_COUNT> THAAT_TABLE = {{
    { Thaat::Bilawal, "Bilawal",
      {{ Swara::Sa, Swara::ShuddhaRe, Swara::ShuddhaGa, Swara::ShuddhaMa,
         Swara::Pa, Swara::ShuddhaDha, Swara::ShuddhaNi }},
      {{ 0u, 4u, 7u, 9u, 13u, 16u, 20u }} },
    { Thaat::Kalyan, "Kalyan",
      {{ Swara::Sa, Swara::ShuddhaRe, Swara::ShuddhaGa, Swara::TivraMa,
         Swara::Pa, Swara::ShuddhaDha, Swara::ShuddhaNi }},
      {{ 0u, 4u, 7u, 11u, 13u, 16u, 20u }} },
    { Thaat::Khamaj, "Khamaj",
      {{ Swara::Sa, Swara::ShuddhaRe, Swara::ShuddhaGa, Swara::ShuddhaMa,
         Swara::Pa, Swara::ShuddhaDha, Swara::KomalNi }},
      {{ 0u, 4u, 7u, 9u, 13u, 16u, 18u }} },
    { Thaat::Bhairav, "Bhairav",
      {{ Swara::Sa, Swara::KomalRe, Swara::ShuddhaGa, Swara::ShuddhaMa,
         Swara::Pa, Swara::KomalDha, Swara::ShuddhaNi }},
      {{ 0u, 1u, 7u, 9u, 13u, 14u, 20u }} },
    { Thaat::Poorvi, "Poorvi",
      {{ Swara::Sa, Swara::KomalRe, Swara::ShuddhaGa, Swara::TivraMa,
         Swara::Pa, Swara::KomalDha, Swara::ShuddhaNi }},
      {{ 0u, 2u, 7u, 11u, 13u, 15u, 20u }} },
    { Thaat::Marwa, "Marwa",
      {{ Swara::Sa, Swara::KomalRe, Swara::ShuddhaGa, Swara::TivraMa,
         Swara::Pa, Swara::ShuddhaDha, Swara::ShuddhaNi }},
      {{ 0u, 2u, 7u, 11u, 13u, 16u, 20u }} },
    { Thaat::Kafi, "Kafi",
      {{ Swara::Sa, Swara::ShuddhaRe, Swara::KomalGa, Swara::ShuddhaMa,
         Swara::Pa, Swara::ShuddhaDha, Swara::KomalNi }},
      {{ 0u, 3u, 6u, 9u, 13u, 16u, 18u }} },
    { Thaat::Asavari, "Asavari",
      {{ Swara::Sa, Swara::ShuddhaRe, Swara::KomalGa, Swara::ShuddhaMa,
         Swara::Pa, Swara::KomalDha, Swara::KomalNi }},
      {{ 0u, 4u, 5u, 9u, 13u, 14u, 18u }} },
    { Thaat::Bhairavi, "Bhairavi",
      {{ Swara::Sa, Swara::KomalRe, Swara::KomalGa, Swara::ShuddhaMa,
         Swara::Pa, Swara::KomalDha, Swara::KomalNi }},
      {{ 0u, 2u, 5u, 9u, 13u, 15u, 18u }} },
    { Thaat::Todi, "Todi",
      {{ Swara::Sa, Swara::KomalRe, Swara::KomalGa, Swara::TivraMa,
         Swara::Pa, Swara::KomalDha, Swara::ShuddhaNi }},
      {{ 0u, 1u, 5u, 12u, 13u, 14u, 20u }} }
}};

inline const ThaatInfo& thaat_info(Thaat thaat) {
    auto idx = static_cast<std::size_t>(thaat);
    if (idx >= THAAT_COUNT) {
        detail::fail(Error::InvalidInput, "invalid Thaat enum value");
    }
    return THAAT_TABLE[idx];
}

inline constexpr std::array<const char*, CHAKRA_COUNT> CHAKRA_NAMES = {{
    "Indu", "Netra", "Agni", "Veda", "Bana", "Rutu",
    "Rishi", "Vasu", "Brahma", "Disi", "Rudra", "Aditya"
}};

inline constexpr std::array<const char*, MELAKARTA_COUNT> MELAKARTA_NAMES = {{
    "Kanakangi", "Ratnangi", "Ganamurti", "Vanaspati", "Manavati", "Tanarupi",
    "Senavati", "Hanumatodi", "Dhenuka", "Natakapriya", "Kokilapriya", "Rupavati",
    "Gayakapriya", "Vakulabharanam", "Mayamalavagowla", "Chakravakam", "Suryakantam", "Hatakambari",
    "Jhankaradhwani", "Natabhairavi", "Keeravani", "Kharaharapriya", "Gourimanohari", "Varunapriya",
    "Mararanjani", "Charukesi", "Sarasangi", "Harikambhoji", "Dheerasankarabharanam", "Naganandini",
    "Yagapriya", "Ragavardhani", "Gangeyabhushani", "Vagadheeswari", "Shulini", "Chalanata",
    "Salagam", "Jalarnavam", "Jhalavarali", "Navaneetam", "Pavani", "Raghupriya",
    "Gavambhodi", "Bhavapriya", "Shubhapantuvarali", "Shadvidamargini", "Suvarnangi", "Divyamani",
    "Dhavalambari", "Namanarayani", "Kamavardhani", "Ramapriya", "Gamanashrama", "Vishwambari",
    "Shamalangi", "Shanmukhapriya", "Simhendramadhyamam", "Hemavati", "Dharmavati", "Neetimati",
    "Kantamani", "Rishabhapriya", "Latangi", "Vachaspati", "Mechakalyani", "Chitrambari",
    "Sucharitra", "Jyotiswarupini", "Dhatuvardhani", "Nasikabhushani", "Kosalam", "Rasikapriya"
}};

struct MelakartaSwaras {
    std::uint8_t r;
    std::uint8_t g;
    std::uint8_t m;
    std::uint8_t d;
    std::uint8_t n;

    constexpr std::array<std::uint8_t, 7> to_shruti_indices() const noexcept {
        std::uint8_t r_idx = (r == 1u) ? 2u : ((r == 2u) ? 4u : 6u);
        std::uint8_t g_idx = (g == 1u) ? 4u : ((g == 2u) ? 6u : 7u);
        std::uint8_t m_idx = (m == 1u) ? 9u : 11u;
        std::uint8_t d_idx = (d == 1u) ? 15u : ((d == 2u) ? 16u : 18u);
        std::uint8_t n_idx = (n == 1u) ? 16u : ((n == 2u) ? 18u : 20u);
        return {{ 0u, r_idx, g_idx, m_idx, 13u, d_idx, n_idx }};
    }

    constexpr bool operator==(const MelakartaSwaras& o) const noexcept {
        return r == o.r && g == o.g && m == o.m && d == o.d && n == o.n;
    }
    constexpr bool operator!=(const MelakartaSwaras& o) const noexcept {
        return !(*this == o);
    }
};

struct MelakartaInfo {
    std::uint8_t number;
    const char* name;
    std::uint8_t chakra_index;
    const char* chakra_name;
    MelakartaSwaras swaras;
    std::array<std::uint8_t, 7> shruti_indices;
};

inline MelakartaSwaras melakarta_swaras(std::uint8_t number) {
    if (number == 0u || number > MELAKARTA_COUNT) {
        detail::fail(Error::InvalidInput, "melakarta number must be in 1..=72");
    }
    std::uint8_t z = static_cast<std::uint8_t>(number - 1u);
    std::uint8_t m = (number <= 36u) ? 1u : 2u;
    std::uint8_t p = static_cast<std::uint8_t>((z % 36u) / 6u);
    std::uint8_t u = static_cast<std::uint8_t>(z % 6u);

    std::uint8_t r = 1u, g = 1u, d = 1u, n = 1u;
    switch (p) {
        case 0u: r = 1u; g = 1u; break;
        case 1u: r = 1u; g = 2u; break;
        case 2u: r = 1u; g = 3u; break;
        case 3u: r = 2u; g = 2u; break;
        case 4u: r = 2u; g = 3u; break;
        default: r = 3u; g = 3u; break;
    }
    switch (u) {
        case 0u: d = 1u; n = 1u; break;
        case 1u: d = 1u; n = 2u; break;
        case 2u: d = 1u; n = 3u; break;
        case 3u: d = 2u; n = 2u; break;
        case 4u: d = 2u; n = 3u; break;
        default: d = 3u; n = 3u; break;
    }
    return MelakartaSwaras{r, g, m, d, n};
}

inline MelakartaInfo melakarta_info(std::uint8_t number) {
    MelakartaSwaras sw = melakarta_swaras(number);
    std::size_t idx = static_cast<std::size_t>(number - 1u);
    std::size_t chakra_zero = idx / 6u;
    return MelakartaInfo{
        number,
        MELAKARTA_NAMES[idx],
        static_cast<std::uint8_t>(chakra_zero + 1u),
        CHAKRA_NAMES[chakra_zero],
        sw,
        sw.to_shruti_indices()
    };
}

struct SwaraStep {
    Swara swara;
    std::uint8_t shruti_index;
    std::int8_t octave_offset;

    RationalRatio ratio() const {
        return shruti_ratio(shruti_index);
    }

    double frequency_hz(double sa_hz, std::int32_t base_octave) const {
        std::int32_t off = static_cast<std::int32_t>(octave_offset);
        if ((off > 0 && base_octave > INT32_MAX - off) ||
            (off < 0 && base_octave < INT32_MIN - off)) {
            detail::fail(Error::Overflow, "octave offset overflow");
        }
        return shruti_frequency_hz(shruti_index, sa_hz, base_octave + off);
    }
};

enum class RagaId {
    Yaman            = 0,
    Bhairav          = 1,
    Bhairavi         = 2,
    Bhimpalasi       = 3,
    DarbariKanada    = 4,
    Malkauns         = 5,
    Bageshri         = 6,
    Khamaj           = 7,
    Todi             = 8,
    Kalyani          = 9,
    Shankarabharanam = 10,
    Kharaharapriya   = 11,
    Mayamalavagowla  = 12,
    Mohanam          = 13,
    Hamsadhwani      = 14,
    Desh             = 15,
    Bhoopali         = 16
};

namespace detail {

inline std::vector<double> raga_step_slice_frequencies_hz(const SwaraStep* steps,
                                                          std::size_t step_count,
                                                          double sa_hz) {
    if (step_count > 0u && steps == nullptr) {
        fail(Error::NullPointer, "raga step slice pointer must not be null");
    }
    if (step_count > MAX_RAGA_STEPS) {
        fail(Error::CapacityExceeded, "raga step count exceeds MAX_RAGA_STEPS");
    }
    double sa = validate_sa_hz(sa_hz);
    std::vector<double> out;
    out.reserve(step_count);
    for (std::size_t i = 0u; i < step_count; ++i) {
        out.push_back(steps[i].frequency_hz(sa, 0));
    }
    return out;
}

} // namespace detail

struct Raga {
    RagaId id;
    const char* name;
    Tradition tradition;
    bool has_thaat;
    Thaat thaat;
    bool has_melakarta;
    std::uint8_t melakarta;
    const SwaraStep* aroha;
    std::size_t aroha_len;
    const SwaraStep* avaroha;
    std::size_t avaroha_len;
    Swara vadi;
    Swara samvadi;
    const SwaraStep* pakad;
    std::size_t pakad_len;
    const char* praahara;

    std::vector<double> aroha_frequencies_hz(double sa_hz) const {
        return detail::raga_step_slice_frequencies_hz(aroha, aroha_len, sa_hz);
    }

    std::vector<double> avaroha_frequencies_hz(double sa_hz) const {
        return detail::raga_step_slice_frequencies_hz(avaroha, avaroha_len, sa_hz);
    }
};

namespace detail {

inline constexpr SwaraStep YAMAN_AROHA[] = {
    { Swara::ShuddhaNi, 20u, -1 }, { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaGa, 7u, 0 },   { Swara::TivraMa, 11u, 0 },
    { Swara::ShuddhaDha, 16u, 0 }, { Swara::ShuddhaNi, 20u, 0 },
    { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep YAMAN_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },          { Swara::ShuddhaNi, 20u, 0 },
    { Swara::ShuddhaDha, 16u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::TivraMa, 11u, 0 },    { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },   { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep YAMAN_PAKAD[] = {
    { Swara::ShuddhaNi, 20u, -1 }, { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaGa, 7u, 0 },   { Swara::ShuddhaRe, 4u, 0 },
    { Swara::Sa, 0u, 0 },          { Swara::Pa, 13u, 0 },
    { Swara::TivraMa, 11u, 0 },    { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },   { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep BHAIRAV_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::KomalRe, 1u, 0 },
    { Swara::ShuddhaGa, 7u, 0 }, { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::KomalDha, 14u, 0 },
    { Swara::ShuddhaNi, 20u, 0 },{ Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep BHAIRAV_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::ShuddhaNi, 20u, 0 },
    { Swara::KomalDha, 14u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::ShuddhaGa, 7u, 0 },
    { Swara::KomalRe, 1u, 0 },   { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep BHAIRAV_PAKAD[] = {
    { Swara::ShuddhaGa, 7u, 0 }, { Swara::ShuddhaMa, 9u, 0 },
    { Swara::KomalDha, 14u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::ShuddhaGa, 7u, 0 },
    { Swara::KomalRe, 1u, 0 },   { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep BHAIRAVI_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::KomalRe, 2u, 0 },
    { Swara::KomalGa, 5u, 0 },   { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::KomalDha, 15u, 0 },
    { Swara::KomalNi, 18u, 0 },  { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep BHAIRAVI_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::KomalNi, 18u, 0 },
    { Swara::KomalDha, 15u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalGa, 5u, 0 },
    { Swara::KomalRe, 2u, 0 },   { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep BHAIRAVI_PAKAD[] = {
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalGa, 5u, 0 },
    { Swara::KomalRe, 2u, 0 },   { Swara::Sa, 0u, 0 },
    { Swara::KomalDha, 15u, -1 },{ Swara::KomalNi, 18u, -1 },
    { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep BHIMPALASI_AROHA[] = {
    { Swara::KomalNi, 18u, -1 }, { Swara::Sa, 0u, 0 },
    { Swara::KomalGa, 6u, 0 },   { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::KomalNi, 18u, 0 },
    { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep BHIMPALASI_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::KomalNi, 18u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::KomalGa, 6u, 0 },
    { Swara::ShuddhaRe, 3u, 0 },  { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep BHIMPALASI_PAKAD[] = {
    { Swara::KomalNi, 18u, -1 }, { Swara::Sa, 0u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalGa, 6u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::ShuddhaMa, 9u, 0 },
    { Swara::KomalGa, 6u, 0 },   { Swara::ShuddhaRe, 3u, 0 },
    { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep DARBARI_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::ShuddhaRe, 4u, 0 },
    { Swara::KomalGa, 5u, 0 },   { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::KomalDha, 14u, 0 },
    { Swara::KomalNi, 18u, 0 },  { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep DARBARI_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::KomalDha, 14u, 0 },
    { Swara::KomalNi, 18u, 0 },  { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::KomalGa, 5u, 0 },   { Swara::ShuddhaMa, 9u, 0 },
    { Swara::ShuddhaRe, 4u, 0 }, { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep DARBARI_PAKAD[] = {
    { Swara::KomalGa, 5u, 0 },   { Swara::ShuddhaRe, 4u, 0 },
    { Swara::Sa, 0u, 0 },        { Swara::KomalDha, 14u, -1 },
    { Swara::KomalNi, 18u, -1 }, { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep MALKAUNS_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::KomalGa, 5u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalDha, 15u, 0 },
    { Swara::KomalNi, 18u, 0 },  { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep MALKAUNS_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::KomalNi, 18u, 0 },
    { Swara::KomalDha, 15u, 0 }, { Swara::ShuddhaMa, 9u, 0 },
    { Swara::KomalGa, 5u, 0 },   { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep MALKAUNS_PAKAD[] = {
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalGa, 5u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalDha, 15u, 0 },
    { Swara::KomalNi, 18u, 0 },  { Swara::KomalDha, 15u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::KomalGa, 5u, 0 },
    { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep BAGESHRI_AROHA[] = {
    { Swara::KomalNi, 18u, -1 }, { Swara::Sa, 0u, 0 },
    { Swara::KomalGa, 6u, 0 },   { Swara::ShuddhaMa, 9u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::KomalNi, 18u, 0 },
    { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep BAGESHRI_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::KomalNi, 18u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaDha, 16u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::KomalGa, 6u, 0 },
    { Swara::ShuddhaRe, 3u, 0 },  { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep BAGESHRI_PAKAD[] = {
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::KomalNi, 18u, 0 },
    { Swara::Sa, 0u, 1 },         { Swara::ShuddhaMa, 9u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::ShuddhaMa, 9u, 0 },
    { Swara::KomalGa, 6u, 0 },    { Swara::ShuddhaRe, 3u, 0 },
    { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep KHAMAJ_AROHA[] = {
    { Swara::Sa, 0u, 0 },         { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::ShuddhaNi, 20u, 0 },
    { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep KHAMAJ_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::KomalNi, 18u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },  { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep KHAMAJ_PAKAD[] = {
    { Swara::ShuddhaGa, 7u, 0 },  { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaDha, 16u, 0 },
    { Swara::KomalNi, 18u, 0 },   { Swara::ShuddhaDha, 16u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaMa, 9u, 0 },
    { Swara::ShuddhaGa, 7u, 0 }
};

inline constexpr SwaraStep TODI_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::KomalRe, 1u, 0 },
    { Swara::KomalGa, 5u, 0 },   { Swara::TivraMa, 12u, 0 },
    { Swara::KomalDha, 14u, 0 }, { Swara::ShuddhaNi, 20u, 0 },
    { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep TODI_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::ShuddhaNi, 20u, 0 },
    { Swara::KomalDha, 14u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::TivraMa, 12u, 0 },  { Swara::KomalGa, 5u, 0 },
    { Swara::KomalRe, 1u, 0 },   { Swara::Sa, 0u, 0 }
};
inline constexpr SwaraStep TODI_PAKAD[] = {
    { Swara::KomalDha, 14u, -1 },{ Swara::ShuddhaNi, 20u, -1 },
    { Swara::Sa, 0u, 0 },        { Swara::KomalRe, 1u, 0 },
    { Swara::KomalGa, 5u, 0 },   { Swara::KomalRe, 1u, 0 },
    { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep KALYANI_AROHA[] = {
    { Swara::Sa, 0u, 0 },         { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaGa, 7u, 0 },  { Swara::TivraMa, 11u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaDha, 16u, 0 },
    { Swara::ShuddhaNi, 20u, 0 }, { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep KALYANI_PAKAD[] = {
    { Swara::ShuddhaGa, 7u, 0 },  { Swara::TivraMa, 11u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::ShuddhaNi, 20u, 0 },
    { Swara::Sa, 0u, 1 }
};

inline constexpr SwaraStep SHANKARABHARANAM_AROHA[] = {
    { Swara::Sa, 0u, 0 },         { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaGa, 7u, 0 },  { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaDha, 16u, 0 },
    { Swara::ShuddhaNi, 20u, 0 }, { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep SHANKARABHARANAM_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::ShuddhaNi, 20u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },  { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep KHARAHARAPRIYA_AROHA[] = {
    { Swara::Sa, 0u, 0 },         { Swara::ShuddhaRe, 4u, 0 },
    { Swara::KomalGa, 6u, 0 },    { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaDha, 16u, 0 },
    { Swara::KomalNi, 18u, 0 },   { Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep KHARAHARAPRIYA_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::KomalNi, 18u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::KomalGa, 6u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },  { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep MAYAMALAVAGOWLA_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::KomalRe, 2u, 0 },
    { Swara::ShuddhaGa, 7u, 0 }, { Swara::ShuddhaMa, 9u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::KomalDha, 15u, 0 },
    { Swara::ShuddhaNi, 20u, 0 },{ Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep MAYAMALAVAGOWLA_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::ShuddhaNi, 20u, 0 },
    { Swara::KomalDha, 15u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::ShuddhaGa, 7u, 0 },
    { Swara::KomalRe, 2u, 0 },   { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep MOHANAM_AROHA[] = {
    { Swara::Sa, 0u, 0 },         { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaGa, 7u, 0 },  { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep MOHANAM_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::ShuddhaDha, 16u, 0 },
    { Swara::Pa, 13u, 0 },        { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },  { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep HAMSADHWANI_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaGa, 7u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaNi, 20u, 0 },{ Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep HAMSADHWANI_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },        { Swara::ShuddhaNi, 20u, 0 },
    { Swara::Pa, 13u, 0 },       { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 }, { Swara::Sa, 0u, 0 }
};

inline constexpr SwaraStep DESH_AROHA[] = {
    { Swara::Sa, 0u, 0 },        { Swara::ShuddhaRe, 4u, 0 },
    { Swara::ShuddhaMa, 9u, 0 }, { Swara::Pa, 13u, 0 },
    { Swara::ShuddhaNi, 20u, 0 },{ Swara::Sa, 0u, 1 }
};
inline constexpr SwaraStep DESH_AVAROHA[] = {
    { Swara::Sa, 0u, 1 },         { Swara::KomalNi, 18u, 0 },
    { Swara::ShuddhaDha, 16u, 0 },{ Swara::Pa, 13u, 0 },
    { Swara::ShuddhaMa, 9u, 0 },  { Swara::ShuddhaGa, 7u, 0 },
    { Swara::ShuddhaRe, 4u, 0 },  { Swara::Sa, 0u, 0 }
};

template <std::size_t N>
constexpr std::size_t arr_len(const SwaraStep (&)[N]) noexcept { return N; }

} // namespace detail

inline constexpr std::array<Raga, CANONICAL_RAGA_COUNT> CANONICAL_RAGAS = {{
    { RagaId::Yaman, "Yaman", Tradition::Hindustani, true, Thaat::Kalyan, true, 65u,
      detail::YAMAN_AROHA, detail::arr_len(detail::YAMAN_AROHA),
      detail::YAMAN_AVAROHA, detail::arr_len(detail::YAMAN_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaNi,
      detail::YAMAN_PAKAD, detail::arr_len(detail::YAMAN_PAKAD),
      "First Prahar of Night (6 PM - 9 PM)" },
    { RagaId::Bhairav, "Bhairav", Tradition::Hindustani, true, Thaat::Bhairav, true, 15u,
      detail::BHAIRAV_AROHA, detail::arr_len(detail::BHAIRAV_AROHA),
      detail::BHAIRAV_AVAROHA, detail::arr_len(detail::BHAIRAV_AVAROHA),
      Swara::KomalDha, Swara::KomalRe,
      detail::BHAIRAV_PAKAD, detail::arr_len(detail::BHAIRAV_PAKAD),
      "Early Morning (6 AM - 9 AM)" },
    { RagaId::Bhairavi, "Bhairavi", Tradition::Hindustani, true, Thaat::Bhairavi, true, 8u,
      detail::BHAIRAVI_AROHA, detail::arr_len(detail::BHAIRAVI_AROHA),
      detail::BHAIRAVI_AVAROHA, detail::arr_len(detail::BHAIRAVI_AVAROHA),
      Swara::ShuddhaMa, Swara::Sa,
      detail::BHAIRAVI_PAKAD, detail::arr_len(detail::BHAIRAVI_PAKAD),
      "Morning / Concluding Raga" },
    { RagaId::Bhimpalasi, "Bhimpalasi", Tradition::Hindustani, true, Thaat::Kafi, true, 22u,
      detail::BHIMPALASI_AROHA, detail::arr_len(detail::BHIMPALASI_AROHA),
      detail::BHIMPALASI_AVAROHA, detail::arr_len(detail::BHIMPALASI_AVAROHA),
      Swara::ShuddhaMa, Swara::Sa,
      detail::BHIMPALASI_PAKAD, detail::arr_len(detail::BHIMPALASI_PAKAD),
      "Afternoon (12 PM - 3 PM)" },
    { RagaId::DarbariKanada, "Darbari Kanada", Tradition::Hindustani, true, Thaat::Asavari, true, 20u,
      detail::DARBARI_AROHA, detail::arr_len(detail::DARBARI_AROHA),
      detail::DARBARI_AVAROHA, detail::arr_len(detail::DARBARI_AVAROHA),
      Swara::ShuddhaRe, Swara::Pa,
      detail::DARBARI_PAKAD, detail::arr_len(detail::DARBARI_PAKAD),
      "Midnight (12 AM - 3 AM)" },
    { RagaId::Malkauns, "Malkauns", Tradition::Hindustani, true, Thaat::Bhairavi, false, 0u,
      detail::MALKAUNS_AROHA, detail::arr_len(detail::MALKAUNS_AROHA),
      detail::MALKAUNS_AVAROHA, detail::arr_len(detail::MALKAUNS_AVAROHA),
      Swara::ShuddhaMa, Swara::Sa,
      detail::MALKAUNS_PAKAD, detail::arr_len(detail::MALKAUNS_PAKAD),
      "Late Night (12 AM - 3 AM)" },
    { RagaId::Bageshri, "Bageshri", Tradition::Hindustani, true, Thaat::Kafi, true, 22u,
      detail::BAGESHRI_AROHA, detail::arr_len(detail::BAGESHRI_AROHA),
      detail::BAGESHRI_AVAROHA, detail::arr_len(detail::BAGESHRI_AVAROHA),
      Swara::ShuddhaMa, Swara::Sa,
      detail::BAGESHRI_PAKAD, detail::arr_len(detail::BAGESHRI_PAKAD),
      "Second Prahar of Night (9 PM - 12 AM)" },
    { RagaId::Khamaj, "Khamaj", Tradition::Hindustani, true, Thaat::Khamaj, true, 28u,
      detail::KHAMAJ_AROHA, detail::arr_len(detail::KHAMAJ_AROHA),
      detail::KHAMAJ_AVAROHA, detail::arr_len(detail::KHAMAJ_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaNi,
      detail::KHAMAJ_PAKAD, detail::arr_len(detail::KHAMAJ_PAKAD),
      "Second Prahar of Night (9 PM - 12 AM)" },
    { RagaId::Todi, "Todi", Tradition::Hindustani, true, Thaat::Todi, true, 45u,
      detail::TODI_AROHA, detail::arr_len(detail::TODI_AROHA),
      detail::TODI_AVAROHA, detail::arr_len(detail::TODI_AVAROHA),
      Swara::KomalDha, Swara::KomalGa,
      detail::TODI_PAKAD, detail::arr_len(detail::TODI_PAKAD),
      "Late Morning (9 AM - 12 PM)" },
    { RagaId::Kalyani, "Kalyani", Tradition::Carnatic, true, Thaat::Kalyan, true, 65u,
      detail::KALYANI_AROHA, detail::arr_len(detail::KALYANI_AROHA),
      detail::YAMAN_AVAROHA, detail::arr_len(detail::YAMAN_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaNi,
      detail::KALYANI_PAKAD, detail::arr_len(detail::KALYANI_PAKAD),
      "Evening" },
    { RagaId::Shankarabharanam, "Shankarabharanam", Tradition::Carnatic, true, Thaat::Bilawal, true, 29u,
      detail::SHANKARABHARANAM_AROHA, detail::arr_len(detail::SHANKARABHARANAM_AROHA),
      detail::SHANKARABHARANAM_AVAROHA, detail::arr_len(detail::SHANKARABHARANAM_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaNi,
      detail::SHANKARABHARANAM_AROHA, detail::arr_len(detail::SHANKARABHARANAM_AROHA),
      "Anytime" },
    { RagaId::Kharaharapriya, "Kharaharapriya", Tradition::Carnatic, true, Thaat::Kafi, true, 22u,
      detail::KHARAHARAPRIYA_AROHA, detail::arr_len(detail::KHARAHARAPRIYA_AROHA),
      detail::KHARAHARAPRIYA_AVAROHA, detail::arr_len(detail::KHARAHARAPRIYA_AVAROHA),
      Swara::ShuddhaRe, Swara::Pa,
      detail::KHARAHARAPRIYA_AROHA, detail::arr_len(detail::KHARAHARAPRIYA_AROHA),
      "Anytime" },
    { RagaId::Mayamalavagowla, "Mayamalavagowla", Tradition::Carnatic, true, Thaat::Bhairav, true, 15u,
      detail::MAYAMALAVAGOWLA_AROHA, detail::arr_len(detail::MAYAMALAVAGOWLA_AROHA),
      detail::MAYAMALAVAGOWLA_AVAROHA, detail::arr_len(detail::MAYAMALAVAGOWLA_AVAROHA),
      Swara::KomalRe, Swara::KomalDha,
      detail::MAYAMALAVAGOWLA_AROHA, detail::arr_len(detail::MAYAMALAVAGOWLA_AROHA),
      "Dawn / Pedagogical" },
    { RagaId::Mohanam, "Mohanam", Tradition::Carnatic, true, Thaat::Bilawal, true, 28u,
      detail::MOHANAM_AROHA, detail::arr_len(detail::MOHANAM_AROHA),
      detail::MOHANAM_AVAROHA, detail::arr_len(detail::MOHANAM_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaDha,
      detail::MOHANAM_AROHA, detail::arr_len(detail::MOHANAM_AROHA),
      "Evening" },
    { RagaId::Hamsadhwani, "Hamsadhwani", Tradition::Carnatic, true, Thaat::Bilawal, true, 29u,
      detail::HAMSADHWANI_AROHA, detail::arr_len(detail::HAMSADHWANI_AROHA),
      detail::HAMSADHWANI_AVAROHA, detail::arr_len(detail::HAMSADHWANI_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaNi,
      detail::HAMSADHWANI_AROHA, detail::arr_len(detail::HAMSADHWANI_AROHA),
      "Evening / Invocation" },
    { RagaId::Desh, "Desh", Tradition::Hindustani, true, Thaat::Khamaj, true, 28u,
      detail::DESH_AROHA, detail::arr_len(detail::DESH_AROHA),
      detail::DESH_AVAROHA, detail::arr_len(detail::DESH_AVAROHA),
      Swara::ShuddhaRe, Swara::Pa,
      detail::DESH_AVAROHA, detail::arr_len(detail::DESH_AVAROHA),
      "Second Prahar of Night (9 PM - 12 AM)" },
    { RagaId::Bhoopali, "Bhoopali", Tradition::Hindustani, true, Thaat::Kalyan, true, 65u,
      detail::MOHANAM_AROHA, detail::arr_len(detail::MOHANAM_AROHA),
      detail::MOHANAM_AVAROHA, detail::arr_len(detail::MOHANAM_AVAROHA),
      Swara::ShuddhaGa, Swara::ShuddhaDha,
      detail::MOHANAM_AVAROHA, detail::arr_len(detail::MOHANAM_AVAROHA),
      "First Prahar of Night (6 PM - 9 PM)" }
}};

inline const Raga& get_raga(RagaId id) {
    auto idx = static_cast<std::size_t>(id);
    if (idx >= CANONICAL_RAGA_COUNT) {
        detail::fail(Error::InvalidInput, "invalid RagaId");
    }
    return CANONICAL_RAGAS[idx];
}

inline const Raga& find_raga_by_name(std::string_view name) {
    if (name.size() > 4096u || name.find('\0') != std::string_view::npos) {
        detail::fail(Error::InvalidInput, "raga name invalid");
    }
    std::string_view trimmed = detail::trim_ascii(name);
    if (trimmed.empty() || trimmed.size() > 128u) {
        detail::fail(Error::InvalidInput, "raga name must be 1..=128 bytes");
    }
    auto ascii_lower = [](char c) noexcept -> char {
        return (c >= 'A' && c <= 'Z') ? static_cast<char>(c - 'A' + 'a') : c;
    };
    for (const auto& raga : CANONICAL_RAGAS) {
        std::string_view target(raga.name);
        if (target.size() == trimmed.size()) {
            bool eq = true;
            for (std::size_t i = 0u; i < target.size(); ++i) {
                if (ascii_lower(target[i]) != ascii_lower(trimmed[i])) {
                    eq = false;
                    break;
                }
            }
            if (eq) return raga;
        }
    }
    detail::fail(Error::InvalidInput, "unknown canonical raga");
}

// ================================================================== //
// 4. Tala Engine & Deterministic Tihai Solver                        //
// ================================================================== //

struct BeatMarker {
    enum class Kind { Sam = 0, Tali = 1, Khali = 2, Beat = 3 };
    Kind kind = Kind::Beat;
    std::uint8_t clap_number = 0u;

    static constexpr BeatMarker sam() noexcept { return BeatMarker{Kind::Sam, 0u}; }
    static constexpr BeatMarker tali(std::uint8_t c) noexcept { return BeatMarker{Kind::Tali, c}; }
    static constexpr BeatMarker khali() noexcept { return BeatMarker{Kind::Khali, 0u}; }
    static constexpr BeatMarker beat() noexcept { return BeatMarker{Kind::Beat, 0u}; }

    constexpr bool operator==(const BeatMarker& o) const noexcept {
        return kind == o.kind && clap_number == o.clap_number;
    }
};

struct AngaKind {
    enum class Kind { Vibhag = 0, Laghu = 1, Drutam = 2, Anudrutam = 3, Chapu = 4 };
    Kind kind = Kind::Vibhag;
    std::uint8_t laghu_beats = 0u;

    static constexpr AngaKind vibhag() noexcept { return AngaKind{Kind::Vibhag, 0u}; }
    static constexpr AngaKind laghu(std::uint8_t b) noexcept { return AngaKind{Kind::Laghu, b}; }
    static constexpr AngaKind drutam() noexcept { return AngaKind{Kind::Drutam, 0u}; }
    static constexpr AngaKind anudrutam() noexcept { return AngaKind{Kind::Anudrutam, 0u}; }
    static constexpr AngaKind chapu() noexcept { return AngaKind{Kind::Chapu, 0u}; }
};

struct TalaDivision {
    std::uint8_t beats;
    BeatMarker start_marker;
    AngaKind anga;
};

enum class Laya { Vilambit = 0, Madhya = 1, Drut = 2 };

inline double laya_default_bpm(Laya laya) {
    switch (laya) {
        case Laya::Vilambit: return 45.0;
        case Laya::Madhya:   return 100.0;
        case Laya::Drut:     return 200.0;
    }
    detail::fail(Error::InvalidInput, "invalid Laya");
}

enum class Layakari {
    Barabar = 0, Dugun = 1, Tigun = 2, Chaugun = 3,
    Aadi = 4, Kuadi = 5, Biadi = 6
};

inline RationalRatio layakari_ratio(Layakari lk) {
    switch (lk) {
        case Layakari::Barabar: return RationalRatio::from_reduced(1u, 1u);
        case Layakari::Dugun:   return RationalRatio::from_reduced(2u, 1u);
        case Layakari::Tigun:   return RationalRatio::from_reduced(3u, 1u);
        case Layakari::Chaugun: return RationalRatio::from_reduced(4u, 1u);
        case Layakari::Aadi:    return RationalRatio::from_reduced(3u, 2u);
        case Layakari::Kuadi:   return RationalRatio::from_reduced(5u, 4u);
        case Layakari::Biadi:   return RationalRatio::from_reduced(7u, 4u);
    }
    detail::fail(Error::InvalidInput, "invalid Layakari");
}

enum class TalaId {
    Teental = 0, Ektaal = 1, Jhaptaal = 2, Rupak = 3,
    Dadra = 4, Keherwa = 5, AdaChautaal = 6, Dhamar = 7,
    AdiTala = 8, RupakaCarnatic = 9, MisraChapu = 10, KhandaChapu = 11
};

struct Tala {
    TalaId id;
    const char* name;
    std::uint8_t total_beats;
    const TalaDivision* divisions;
    std::size_t divisions_len;

    std::vector<BeatMarker> beat_markers() const {
        if (divisions_len > 0u && divisions == nullptr) {
            detail::fail(Error::NullPointer, "tala divisions pointer must not be null");
        }
        if (static_cast<std::uint64_t>(divisions_len) > MAX_TALA_BEATS) {
            detail::fail(Error::CapacityExceeded, "tala divisions_len exceeds MAX_TALA_BEATS");
        }
        std::size_t sum_beats = 0u;
        for (std::size_t i = 0u; i < divisions_len; ++i) {
            if (!detail::checked_add_sz(sum_beats,
                                        static_cast<std::size_t>(divisions[i].beats),
                                        sum_beats)) {
                detail::fail(Error::Overflow, "tala beat count overflow");
            }
            if (static_cast<std::uint64_t>(sum_beats) > MAX_TALA_BEATS) {
                detail::fail(Error::CapacityExceeded, "tala beat count exceeds MAX_TALA_BEATS");
            }
        }
        std::vector<BeatMarker> markers;
        markers.reserve(sum_beats);
        for (std::size_t i = 0u; i < divisions_len; ++i) {
            for (std::uint8_t b = 0u; b < divisions[i].beats; ++b) {
                markers.push_back(b == 0u ? divisions[i].start_marker : BeatMarker::beat());
            }
        }
        return markers;
    }

    double cycle_duration_seconds(double bpm, Layakari lk) const {
        if (!detail::d_isfinite(bpm) || bpm < 10.0 || bpm > 1000.0) {
            detail::fail(Error::InvalidInput, "bpm must be finite and within [10.0, 1000.0]");
        }
        double mult = layakari_ratio(lk).to_f64();
        if (!detail::d_isfinite(mult) || mult <= 0.0) {
            detail::fail(Error::InvalidInput, "invalid layakari ratio");
        }
        double secs = (static_cast<double>(total_beats) * 60.0) / (bpm * mult);
        if (!detail::d_isfinite(secs) || secs <= 0.0) {
            detail::fail(Error::Overflow, "invalid cycle duration");
        }
        return detail::d_ftz(secs);
    }
};

namespace detail {

inline constexpr TalaDivision TEENTAL_DIVS[] = {
    { 4u, BeatMarker::sam(),    AngaKind::vibhag() },
    { 4u, BeatMarker::tali(2u), AngaKind::vibhag() },
    { 4u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 4u, BeatMarker::tali(3u), AngaKind::vibhag() }
};
inline constexpr TalaDivision EKTAAL_DIVS[] = {
    { 2u, BeatMarker::sam(),    AngaKind::vibhag() },
    { 2u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 2u, BeatMarker::tali(2u), AngaKind::vibhag() },
    { 2u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 2u, BeatMarker::tali(3u), AngaKind::vibhag() },
    { 2u, BeatMarker::tali(4u), AngaKind::vibhag() }
};
inline constexpr TalaDivision JHAPTAAL_DIVS[] = {
    { 2u, BeatMarker::sam(),    AngaKind::vibhag() },
    { 3u, BeatMarker::tali(2u), AngaKind::vibhag() },
    { 2u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 3u, BeatMarker::tali(3u), AngaKind::vibhag() }
};
inline constexpr TalaDivision RUPAK_DIVS[] = {
    { 3u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 2u, BeatMarker::tali(2u), AngaKind::vibhag() },
    { 2u, BeatMarker::tali(3u), AngaKind::vibhag() }
};
inline constexpr TalaDivision DADRA_DIVS[] = {
    { 3u, BeatMarker::sam(),   AngaKind::vibhag() },
    { 3u, BeatMarker::khali(), AngaKind::vibhag() }
};
inline constexpr TalaDivision KEHERWA_DIVS[] = {
    { 4u, BeatMarker::sam(),   AngaKind::vibhag() },
    { 4u, BeatMarker::khali(), AngaKind::vibhag() }
};
inline constexpr TalaDivision ADA_CHAUTAAL_DIVS[] = {
    { 2u, BeatMarker::sam(),    AngaKind::vibhag() },
    { 2u, BeatMarker::tali(2u), AngaKind::vibhag() },
    { 2u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 2u, BeatMarker::tali(3u), AngaKind::vibhag() },
    { 2u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 2u, BeatMarker::tali(4u), AngaKind::vibhag() },
    { 2u, BeatMarker::khali(),  AngaKind::vibhag() }
};
inline constexpr TalaDivision DHAMAR_DIVS[] = {
    { 5u, BeatMarker::sam(),    AngaKind::vibhag() },
    { 2u, BeatMarker::tali(2u), AngaKind::vibhag() },
    { 3u, BeatMarker::khali(),  AngaKind::vibhag() },
    { 4u, BeatMarker::tali(3u), AngaKind::vibhag() }
};
inline constexpr TalaDivision ADI_TALA_DIVS[] = {
    { 4u, BeatMarker::sam(),    AngaKind::laghu(4u) },
    { 2u, BeatMarker::tali(2u), AngaKind::drutam() },
    { 2u, BeatMarker::tali(3u), AngaKind::drutam() }
};
inline constexpr TalaDivision RUPAKA_CARNATIC_DIVS[] = {
    { 1u, BeatMarker::sam(),    AngaKind::drutam() },
    { 2u, BeatMarker::tali(2u), AngaKind::laghu(4u) }
};
inline constexpr TalaDivision MISRA_CHAPU_DIVS[] = {
    { 3u, BeatMarker::sam(),    AngaKind::chapu() },
    { 2u, BeatMarker::tali(2u), AngaKind::chapu() },
    { 2u, BeatMarker::tali(3u), AngaKind::chapu() }
};
inline constexpr TalaDivision KHANDA_CHAPU_DIVS[] = {
    { 2u, BeatMarker::sam(),    AngaKind::chapu() },
    { 1u, BeatMarker::tali(2u), AngaKind::chapu() },
    { 2u, BeatMarker::tali(3u), AngaKind::chapu() }
};

template <std::size_t N>
constexpr std::size_t div_len(const TalaDivision (&)[N]) noexcept { return N; }

} // namespace detail

inline constexpr std::array<Tala, CANONICAL_TALA_COUNT> CANONICAL_TALAS = {{
    { TalaId::Teental,        "Teental",       16u, detail::TEENTAL_DIVS,        detail::div_len(detail::TEENTAL_DIVS) },
    { TalaId::Ektaal,         "Ektaal",        12u, detail::EKTAAL_DIVS,         detail::div_len(detail::EKTAAL_DIVS) },
    { TalaId::Jhaptaal,       "Jhaptaal",      10u, detail::JHAPTAAL_DIVS,       detail::div_len(detail::JHAPTAAL_DIVS) },
    { TalaId::Rupak,          "Rupak",         7u,  detail::RUPAK_DIVS,          detail::div_len(detail::RUPAK_DIVS) },
    { TalaId::Dadra,          "Dadra",         6u,  detail::DADRA_DIVS,          detail::div_len(detail::DADRA_DIVS) },
    { TalaId::Keherwa,        "Keherwa",       8u,  detail::KEHERWA_DIVS,        detail::div_len(detail::KEHERWA_DIVS) },
    { TalaId::AdaChautaal,    "Ada Chautaal",  14u, detail::ADA_CHAUTAAL_DIVS,   detail::div_len(detail::ADA_CHAUTAAL_DIVS) },
    { TalaId::Dhamar,         "Dhamar",        14u, detail::DHAMAR_DIVS,         detail::div_len(detail::DHAMAR_DIVS) },
    { TalaId::AdiTala,        "Adi Tala",      8u,  detail::ADI_TALA_DIVS,       detail::div_len(detail::ADI_TALA_DIVS) },
    { TalaId::RupakaCarnatic, "Rupaka",        3u,  detail::RUPAKA_CARNATIC_DIVS,detail::div_len(detail::RUPAKA_CARNATIC_DIVS) },
    { TalaId::MisraChapu,     "Misra Chapu",   7u,  detail::MISRA_CHAPU_DIVS,    detail::div_len(detail::MISRA_CHAPU_DIVS) },
    { TalaId::KhandaChapu,    "Khanda Chapu",  5u,  detail::KHANDA_CHAPU_DIVS,   detail::div_len(detail::KHANDA_CHAPU_DIVS) }
}};

inline const Tala& get_tala(TalaId id) {
    auto idx = static_cast<std::size_t>(id);
    if (idx >= CANONICAL_TALA_COUNT) {
        detail::fail(Error::InvalidInput, "invalid TalaId");
    }
    return CANONICAL_TALAS[idx];
}

struct TihaiPlan {
    std::uint64_t total_span;
    std::uint64_t cycles_spanned;
    std::uint64_t start_beat;

    constexpr bool operator==(const TihaiPlan& o) const noexcept {
        return total_span == o.total_span &&
               cycles_spanned == o.cycles_spanned &&
               start_beat == o.start_beat;
    }
};

struct TihaiCandidate {
    std::uint64_t phrase_beats;
    std::uint64_t gap_beats;
    TihaiPlan plan;
};

inline TihaiPlan tihai_solve(std::uint64_t total_beats,
                             std::uint64_t phrase_beats,
                             std::uint64_t gap_beats) {
    if (total_beats == 0u || total_beats > MAX_TALA_BEATS) {
        detail::fail(Error::InvalidInput, "total_beats must be in 1..=MAX_TALA_BEATS");
    }
    if (phrase_beats == 0u || phrase_beats > MAX_TIHAI_BEATS) {
        detail::fail(Error::InvalidInput, "phrase_beats must be in 1..=MAX_TIHAI_BEATS");
    }
    if (gap_beats > MAX_TIHAI_BEATS) {
        detail::fail(Error::InvalidInput, "gap_beats must be <= MAX_TIHAI_BEATS");
    }
    std::uint64_t p3 = 0u, g2 = 0u, total_span = 0u, num_cycles = 0u, cycle_total = 0u;
    if (!detail::checked_mul_u64(phrase_beats, UINT64_C(3), p3) ||
        !detail::checked_mul_u64(gap_beats, UINT64_C(2), g2) ||
        !detail::checked_add_u64(p3, g2, total_span) ||
        !detail::checked_add_u64(total_span, total_beats - UINT64_C(1), num_cycles)) {
        detail::fail(Error::Overflow, "tihai arithmetic overflow");
    }
    std::uint64_t cycles_spanned = num_cycles / total_beats;
    if (!detail::checked_mul_u64(cycles_spanned, total_beats, cycle_total)) {
        detail::fail(Error::Overflow, "tihai cycle_total overflow");
    }
    std::uint64_t start_beat = (cycle_total - total_span) % total_beats;
    return TihaiPlan{total_span, cycles_spanned, start_beat};
}

inline std::vector<TihaiCandidate> find_tihai_candidates(std::uint64_t total_beats,
                                                         std::uint64_t max_cycles,
                                                         std::uint64_t max_gap,
                                                         bool exact_sam_start_only) {
    if (total_beats == 0u || total_beats > MAX_TALA_BEATS) {
        detail::fail(Error::InvalidInput, "total_beats must be in 1..=MAX_TALA_BEATS");
    }
    if (max_cycles == 0u || max_cycles > UINT64_C(64)) {
        detail::fail(Error::InvalidInput, "max_cycles must be in 1..=64");
    }
    if (max_gap > UINT64_C(128)) {
        detail::fail(Error::InvalidInput, "max_gap must be <= 128");
    }
    std::uint64_t prod = 0u;
    std::uint64_t max_span = (!detail::checked_mul_u64(total_beats, max_cycles, prod) ||
                              prod > MAX_TIHAI_BEATS)
                             ? MAX_TIHAI_BEATS : prod;
    std::vector<TihaiCandidate> results;
    std::uint64_t max_phrase = max_span / UINT64_C(3);
    for (std::uint64_t phrase = UINT64_C(1); phrase <= max_phrase; ++phrase) {
        for (std::uint64_t gap = UINT64_C(0); gap <= max_gap; ++gap) {
            std::uint64_t span = UINT64_C(3) * phrase + UINT64_C(2) * gap;
            if (span > max_span) break;
            TihaiPlan plan = tihai_solve(total_beats, phrase, gap);
            if (exact_sam_start_only && plan.start_beat != 0u) continue;
            if (results.size() >= MAX_TIHAI_RESULTS) return results;
            results.push_back(TihaiCandidate{phrase, gap, plan});
        }
    }
    return results;
}

// ================================================================== //
// 5. Microtonal Ornament Curves                                      //
// ================================================================== //

struct CurvePoint {
    double time_seconds;
    double pitch_cents;
    std::uint8_t timbre_cc74;
    std::uint8_t pressure;

    bool operator==(const CurvePoint& o) const noexcept {
        return time_seconds == o.time_seconds &&
               pitch_cents == o.pitch_cents &&
               timbre_cc74 == o.timbre_cc74 &&
               pressure == o.pressure;
    }
};

enum class MeendKind {
    Linear         = 0,
    SmoothCosine   = 1,
    EasedQuadratic = 2
};

struct MeendConfig {
    double start_cents;
    double end_cents;
    double duration_seconds;
    std::size_t sample_count;
    MeendKind kind;
};

struct GamakaConfig {
    double center_cents;
    double depth_cents;
    double rate_hz;
    double duration_seconds;
    std::size_t sample_count;
};

struct AndolanConfig {
    double center_cents;
    double depth_cents;
    double rate_hz;
    double duration_seconds;
    std::size_t sample_count;
};

struct KanSwarConfig {
    double grace_cents;
    double main_cents;
    double grace_fraction;
    double duration_seconds;
    std::size_t sample_count;
};

inline MeendConfig meend_default_config() noexcept {
    MeendConfig cfg;
    std::memset(&cfg, 0, sizeof(cfg));
    cfg.start_cents = 0.0;
    cfg.end_cents = 200.0;
    cfg.duration_seconds = 0.5;
    cfg.sample_count = 32u;
    cfg.kind = MeendKind::SmoothCosine;
    return cfg;
}

inline GamakaConfig gamaka_default_config() noexcept {
    GamakaConfig cfg;
    std::memset(&cfg, 0, sizeof(cfg));
    cfg.center_cents = 0.0;
    cfg.depth_cents = 100.0;
    cfg.rate_hz = 6.0;
    cfg.duration_seconds = 0.5;
    cfg.sample_count = 32u;
    return cfg;
}

inline AndolanConfig andolan_default_config() noexcept {
    AndolanConfig cfg;
    std::memset(&cfg, 0, sizeof(cfg));
    cfg.center_cents = 0.0;
    cfg.depth_cents = 40.0;
    cfg.rate_hz = 2.0;
    cfg.duration_seconds = 0.5;
    cfg.sample_count = 32u;
    return cfg;
}

inline KanSwarConfig kan_swar_default_config() noexcept {
    KanSwarConfig cfg;
    std::memset(&cfg, 0, sizeof(cfg));
    cfg.grace_cents = 200.0;
    cfg.main_cents = 0.0;
    cfg.grace_fraction = 0.2;
    cfg.duration_seconds = 0.4;
    cfg.sample_count = 32u;
    return cfg;
}

class OrnamentCurve {
public:
    OrnamentCurve() = default;
    explicit OrnamentCurve(std::vector<CurvePoint> pts) : points_(std::move(pts)) {}

    OrnamentCurve(const OrnamentCurve&) = default;
    OrnamentCurve& operator=(const OrnamentCurve&) = default;
    OrnamentCurve(OrnamentCurve&&) noexcept = default;
    OrnamentCurve& operator=(OrnamentCurve&&) noexcept = default;

    ~OrnamentCurve() noexcept {
        detail::secure_zero_vec(points_);
    }

    std::size_t size() const noexcept { return points_.size(); }
    bool empty() const noexcept { return points_.empty(); }
    const CurvePoint* data() const noexcept { return points_.data(); }
    const CurvePoint& operator[](std::size_t idx) const noexcept { return points_[idx]; }
    const std::vector<CurvePoint>& points() const noexcept { return points_; }
    std::vector<CurvePoint>::const_iterator begin() const noexcept { return points_.begin(); }
    std::vector<CurvePoint>::const_iterator end() const noexcept { return points_.end(); }
    bool operator==(const OrnamentCurve& o) const noexcept { return points_ == o.points_; }

private:
    std::vector<CurvePoint> points_;
};

static_assert(std::is_nothrow_move_constructible_v<OrnamentCurve>,
              "OrnamentCurve must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<OrnamentCurve>,
              "OrnamentCurve must be nothrow move assignable");

namespace detail {

inline void validate_curve_common(double duration_seconds, std::size_t sample_count) {
    if (!d_isfinite(duration_seconds) ||
        duration_seconds < SUBNORMAL_THRESHOLD ||
        duration_seconds > MAX_ORNAMENT_DURATION_SECONDS) {
        fail(Error::InvalidInput, "duration_seconds must be finite and in [1e-30, 60.0]");
    }
    if (sample_count == 0u) {
        fail(Error::InvalidInput, "sample_count must be >= 1");
    }
    if (sample_count > MAX_CURVE_POINTS) {
        fail(Error::CapacityExceeded, "sample_count exceeds MAX_CURVE_POINTS");
    }
}

inline double validate_ornament_cents(double cents) {
    if (!d_isfinite(cents) || d_abs(cents) > MAX_ORNAMENT_CENTS) {
        fail(Error::InvalidInput, "cents must be finite and within [-4800, 4800]");
    }
    return d_ftz(cents);
}

inline double normalized_phase(std::size_t idx, std::size_t sample_count) noexcept {
    if (sample_count <= 1u) return 0.0;
    return static_cast<double>(idx) / static_cast<double>(sample_count - 1u);
}

inline std::uint8_t unit_to_midi7(double v) noexcept {
    double clamped = d_clamp(v, 0.0, 1.0);
    double r = d_round(clamped * 127.0);
    if (r < 0.0) return 0u;
    if (r > 127.0) return 127u;
    return static_cast<std::uint8_t>(r);
}

} // namespace detail

inline OrnamentCurve generate_meend_curve(double start_cents, double end_cents,
                                          double duration_seconds, std::size_t sample_count,
                                          MeendKind kind) {
    if (kind != MeendKind::Linear &&
        kind != MeendKind::SmoothCosine &&
        kind != MeendKind::EasedQuadratic) {
        detail::fail(Error::InvalidInput, "invalid MeendKind");
    }
    double sc = detail::validate_ornament_cents(start_cents);
    double ec = detail::validate_ornament_cents(end_cents);
    detail::validate_curve_common(duration_seconds, sample_count);

    std::vector<CurvePoint> out;
    out.reserve(sample_count);
    for (std::size_t i = 0u; i < sample_count; ++i) {
        double u = detail::normalized_phase(i, sample_count);
        double alpha = u;
        if (kind == MeendKind::SmoothCosine) {
            alpha = 0.5 * (1.0 - detail::d_cos(detail::IMT_PI * u));
        } else if (kind == MeendKind::EasedQuadratic) {
            alpha = u * u;
        }
        double pitch = detail::d_clamp(sc + (ec - sc) * alpha,
                                       -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        out.push_back(CurvePoint{
            detail::d_ftz(u * duration_seconds),
            detail::d_ftz(pitch),
            detail::unit_to_midi7(0.25 + 0.5 * alpha),
            detail::unit_to_midi7(0.5 + 0.35 * detail::d_sin(detail::IMT_PI * u))
        });
    }
    return OrnamentCurve(std::move(out));
}

inline OrnamentCurve generate_meend_curve(const MeendConfig& cfg) {
    return generate_meend_curve(cfg.start_cents, cfg.end_cents, cfg.duration_seconds,
                                cfg.sample_count, cfg.kind);
}

inline OrnamentCurve generate_gamaka_curve(double center_cents, double depth_cents,
                                           double rate_hz, double duration_seconds,
                                           std::size_t sample_count) {
    double cc = detail::validate_ornament_cents(center_cents);
    if (!detail::d_isfinite(depth_cents) || depth_cents < 0.0 || depth_cents > 1200.0) {
        detail::fail(Error::InvalidInput, "depth_cents must be finite and in [0, 1200]");
    }
    if (!detail::d_isfinite(rate_hz) || rate_hz < 0.0 || rate_hz > MAX_MODULATION_RATE_HZ) {
        detail::fail(Error::InvalidInput, "rate_hz must be finite and in [0, 50]");
    }
    detail::validate_curve_common(duration_seconds, sample_count);
    double dc = detail::d_ftz(depth_cents);
    double rhz = detail::d_ftz(rate_hz);

    std::vector<CurvePoint> out;
    out.reserve(sample_count);
    for (std::size_t i = 0u; i < sample_count; ++i) {
        double u = detail::normalized_phase(i, sample_count);
        double t = u * duration_seconds;
        double env = detail::d_sin(detail::IMT_PI * u);
        double lfo = detail::d_sin(detail::IMT_TWO_PI * rhz * t);
        double pitch = detail::d_clamp(cc + dc * env * lfo,
                                       -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        out.push_back(CurvePoint{
            detail::d_ftz(t),
            detail::d_ftz(pitch),
            detail::unit_to_midi7(0.5 + 0.35 * lfo),
            detail::unit_to_midi7(0.45 + 0.45 * env)
        });
    }
    return OrnamentCurve(std::move(out));
}

inline OrnamentCurve generate_gamaka_curve(const GamakaConfig& cfg) {
    return generate_gamaka_curve(cfg.center_cents, cfg.depth_cents, cfg.rate_hz,
                                 cfg.duration_seconds, cfg.sample_count);
}

inline OrnamentCurve generate_andolan_curve(double center_cents, double depth_cents,
                                            double rate_hz, double duration_seconds,
                                            std::size_t sample_count) {
    double cc = detail::validate_ornament_cents(center_cents);
    if (!detail::d_isfinite(depth_cents) || depth_cents < 0.0 || depth_cents > 200.0) {
        detail::fail(Error::InvalidInput, "andolan depth_cents must be finite and in [0, 200]");
    }
    if (!detail::d_isfinite(rate_hz) || rate_hz < 0.0 || rate_hz > 10.0) {
        detail::fail(Error::InvalidInput, "andolan rate_hz must be finite and in [0, 10]");
    }
    detail::validate_curve_common(duration_seconds, sample_count);
    double dc = detail::d_ftz(depth_cents);
    double rhz = detail::d_ftz(rate_hz);

    std::vector<CurvePoint> out;
    out.reserve(sample_count);
    for (std::size_t i = 0u; i < sample_count; ++i) {
        double u = detail::normalized_phase(i, sample_count);
        double t = u * duration_seconds;
        double wave = 0.5 * (1.0 - detail::d_cos(detail::IMT_TWO_PI * rhz * t));
        double pitch = detail::d_clamp(cc + dc * wave,
                                       -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        out.push_back(CurvePoint{
            detail::d_ftz(t),
            detail::d_ftz(pitch),
            detail::unit_to_midi7(0.4 + 0.3 * wave),
            detail::unit_to_midi7(0.55 + 0.25 * wave)
        });
    }
    return OrnamentCurve(std::move(out));
}

inline OrnamentCurve generate_andolan_curve(const AndolanConfig& cfg) {
    return generate_andolan_curve(cfg.center_cents, cfg.depth_cents, cfg.rate_hz,
                                   cfg.duration_seconds, cfg.sample_count);
}

inline OrnamentCurve generate_kan_swar_curve(double grace_cents, double main_cents,
                                             double grace_fraction, double duration_seconds,
                                             std::size_t sample_count) {
    double gc = detail::validate_ornament_cents(grace_cents);
    double mc = detail::validate_ornament_cents(main_cents);
    if (!detail::d_isfinite(grace_fraction) || grace_fraction < 0.01 || grace_fraction > 0.5) {
        detail::fail(Error::InvalidInput, "grace_fraction must be finite and in [0.01, 0.5]");
    }
    detail::validate_curve_common(duration_seconds, sample_count);

    std::vector<CurvePoint> out;
    out.reserve(sample_count);
    for (std::size_t i = 0u; i < sample_count; ++i) {
        double u = detail::normalized_phase(i, sample_count);
        double pitch = 0.0;
        if (u < grace_fraction) {
            double local = u / grace_fraction;
            double blend = 0.5 * (1.0 - detail::d_cos(detail::IMT_PI * local));
            pitch = detail::d_clamp(gc + (mc - gc) * blend,
                                    -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        } else {
            pitch = detail::d_clamp(mc, -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
        }
        out.push_back(CurvePoint{
            detail::d_ftz(u * duration_seconds),
            detail::d_ftz(pitch),
            static_cast<std::uint8_t>((u < grace_fraction) ? 90u : 64u),
            static_cast<std::uint8_t>((u < grace_fraction) ? 96u : 72u)
        });
    }
    return OrnamentCurve(std::move(out));
}

inline OrnamentCurve generate_kan_swar_curve(const KanSwarConfig& cfg) {
    return generate_kan_swar_curve(cfg.grace_cents, cfg.main_cents, cfg.grace_fraction,
                                   cfg.duration_seconds, cfg.sample_count);
}

// ================================================================== //
// 6. Self-Contained MIDI 1.0 / MPE Exporter                          //
// ================================================================== //

struct PitchBend14 {
    std::uint16_t value = MIDI_PITCH_BEND_CENTER;
    constexpr bool operator==(const PitchBend14& o) const noexcept { return value == o.value; }
};

inline std::uint16_t mpe_pitch_bend_14bit(std::int64_t cents, std::uint8_t bend_range_semitones) {
    if (bend_range_semitones == 0u || bend_range_semitones > MAX_MPE_BEND_RANGE_ST) {
        detail::fail(Error::InvalidInput, "bend_range_semitones must be in 1..=96");
    }
    std::int64_t max_cents = static_cast<std::int64_t>(bend_range_semitones) * INT64_C(100);
    if (cents < -max_cents || cents > max_cents) {
        detail::fail(Error::InvalidInput, "cents out of range");
    }
    std::int64_t delta = (cents * INT64_C(8192)) / max_cents;
    std::int64_t raw = INT64_C(8192) + delta;
    if (raw < 0) raw = 0;
    else if (raw > static_cast<std::int64_t>(MIDI_PITCH_BEND_MAX)) {
        raw = static_cast<std::int64_t>(MIDI_PITCH_BEND_MAX);
    }
    return static_cast<std::uint16_t>(raw);
}

inline PitchBend14 mpe_pitch_bend_14bit_record(std::int64_t cents,
                                               std::uint8_t bend_range_semitones) {
    return PitchBend14{mpe_pitch_bend_14bit(cents, bend_range_semitones)};
}

inline std::uint16_t mpe_pitch_bend_14bit_f64(double cents, std::uint8_t bend_range_semitones) {
    if (!detail::d_isfinite(cents)) {
        detail::fail(Error::InvalidInput, "cents must be finite");
    }
    if (bend_range_semitones == 0u || bend_range_semitones > MAX_MPE_BEND_RANGE_ST) {
        detail::fail(Error::InvalidInput, "bend_range_semitones must be in 1..=96");
    }
    double max_cents = static_cast<double>(bend_range_semitones) * 100.0;
    if (detail::d_abs(cents) > max_cents) {
        detail::fail(Error::InvalidInput, "cents exceeds bend range");
    }
    double clean_cents = detail::d_ftz(cents);
    double scaled = 8192.0 + (clean_cents / max_cents) * 8192.0;
    double clamped = detail::d_clamp(detail::d_round(scaled), 0.0,
                                     static_cast<double>(MIDI_PITCH_BEND_MAX));
    return static_cast<std::uint16_t>(clamped);
}

struct MpeEvent {
    enum class Kind {
        MpeConfiguration    = 0,
        RpnPitchBendRange   = 1,
        NoteOn              = 2,
        NoteOff             = 3,
        PitchBend           = 4,
        SlideCc74           = 5,
        ChannelPressure     = 6
    };

    Kind kind = Kind::PitchBend;
    std::uint8_t channel = 0u;
    std::uint8_t data1 = 0u;
    std::uint8_t data2 = 0u;
    std::uint16_t value_14bit = 0u;

    static constexpr MpeEvent mpe_configuration(std::uint8_t master_ch,
                                                std::uint8_t member_chs) noexcept {
        return MpeEvent{Kind::MpeConfiguration, master_ch, member_chs, 0u, 0u};
    }
    static constexpr MpeEvent rpn_pitch_bend_range(std::uint8_t ch, std::uint8_t st,
                                                   std::uint8_t cts) noexcept {
        return MpeEvent{Kind::RpnPitchBendRange, ch, st, cts, 0u};
    }
    static constexpr MpeEvent note_on(std::uint8_t ch, std::uint8_t note,
                                      std::uint8_t vel) noexcept {
        return MpeEvent{Kind::NoteOn, ch, note, vel, 0u};
    }
    static constexpr MpeEvent note_off(std::uint8_t ch, std::uint8_t note,
                                       std::uint8_t vel) noexcept {
        return MpeEvent{Kind::NoteOff, ch, note, vel, 0u};
    }
    static constexpr MpeEvent pitch_bend(std::uint8_t ch, std::uint16_t val14) noexcept {
        return MpeEvent{Kind::PitchBend, ch, 0u, 0u, val14};
    }
    static constexpr MpeEvent slide_cc74(std::uint8_t ch, std::uint8_t val) noexcept {
        return MpeEvent{Kind::SlideCc74, ch, val, 0u, 0u};
    }
    static constexpr MpeEvent channel_pressure(std::uint8_t ch, std::uint8_t val) noexcept {
        return MpeEvent{Kind::ChannelPressure, ch, val, 0u, 0u};
    }

    constexpr bool operator==(const MpeEvent& o) const noexcept {
        return kind == o.kind && channel == o.channel && data1 == o.data1 &&
               data2 == o.data2 && value_14bit == o.value_14bit;
    }
};

struct MpeExportConfig {
    std::uint8_t member_channel;
    std::uint8_t base_midi_note;
    std::uint8_t velocity;
    std::uint8_t bend_range_semitones;
};

inline MpeExportConfig mpe_export_default_config() noexcept {
    MpeExportConfig cfg;
    std::memset(&cfg, 0, sizeof(cfg));
    cfg.member_channel = 1u;
    cfg.base_midi_note = 60u;
    cfg.velocity = 100u;
    cfg.bend_range_semitones = DEFAULT_MPE_BEND_RANGE_ST;
    return cfg;
}

class MpeEventStream {
public:
    MpeEventStream() = default;
    explicit MpeEventStream(std::vector<MpeEvent> evs) : events_(std::move(evs)) {}

    MpeEventStream(const MpeEventStream&) = default;
    MpeEventStream& operator=(const MpeEventStream&) = default;
    MpeEventStream(MpeEventStream&&) noexcept = default;
    MpeEventStream& operator=(MpeEventStream&&) noexcept = default;

    ~MpeEventStream() noexcept {
        detail::secure_zero_vec(events_);
    }

    std::size_t size() const noexcept { return events_.size(); }
    bool empty() const noexcept { return events_.empty(); }
    const MpeEvent* data() const noexcept { return events_.data(); }
    const MpeEvent& operator[](std::size_t idx) const noexcept { return events_[idx]; }
    const std::vector<MpeEvent>& events() const noexcept { return events_; }
    void push_back(const MpeEvent& ev) { events_.push_back(ev); }
    bool operator==(const MpeEventStream& o) const noexcept { return events_ == o.events_; }

private:
    std::vector<MpeEvent> events_;
};

static_assert(std::is_nothrow_move_constructible_v<MpeEventStream>,
              "MpeEventStream must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<MpeEventStream>,
              "MpeEventStream must be nothrow move assignable");

class MidiByteStream {
public:
    MidiByteStream() = default;
    explicit MidiByteStream(std::vector<std::uint8_t> b) : bytes_(std::move(b)) {}

    MidiByteStream(const MidiByteStream&) = default;
    MidiByteStream& operator=(const MidiByteStream&) = default;
    MidiByteStream(MidiByteStream&&) noexcept = default;
    MidiByteStream& operator=(MidiByteStream&&) noexcept = default;

    ~MidiByteStream() noexcept {
        detail::secure_zero_vec(bytes_);
    }

    std::size_t size() const noexcept { return bytes_.size(); }
    bool empty() const noexcept { return bytes_.empty(); }
    const std::uint8_t* data() const noexcept { return bytes_.data(); }
    std::uint8_t operator[](std::size_t idx) const noexcept { return bytes_[idx]; }
    const std::vector<std::uint8_t>& bytes() const noexcept { return bytes_; }
    bool operator==(const MidiByteStream& o) const noexcept { return bytes_ == o.bytes_; }

private:
    std::vector<std::uint8_t> bytes_;
};

static_assert(std::is_nothrow_move_constructible_v<MidiByteStream>,
              "MidiByteStream must be nothrow move constructible");
static_assert(std::is_nothrow_move_assignable_v<MidiByteStream>,
              "MidiByteStream must be nothrow move assignable");

inline MpeEventStream configure_lower_zone(std::uint8_t member_channels,
                                           std::uint8_t bend_range_semitones) {
    if (member_channels == 0u || member_channels > 15u) {
        detail::fail(Error::InvalidInput, "MPE lower-zone member_channels must be in 1..=15");
    }
    if (bend_range_semitones == 0u || bend_range_semitones > MAX_MPE_BEND_RANGE_ST) {
        detail::fail(Error::InvalidInput, "bend_range_semitones must be in 1..=96");
    }
    std::vector<MpeEvent> events;
    events.reserve(2u + static_cast<std::size_t>(member_channels));
    events.push_back(MpeEvent::mpe_configuration(0u, member_channels));
    events.push_back(MpeEvent::rpn_pitch_bend_range(0u, 2u, 0u));
    for (std::uint8_t ch = 1u; ch <= member_channels; ++ch) {
        events.push_back(MpeEvent::rpn_pitch_bend_range(ch, bend_range_semitones, 0u));
    }
    return MpeEventStream(std::move(events));
}

inline MpeEventStream export_ornament_note(std::uint8_t member_channel,
                                           std::uint8_t base_midi_note,
                                           std::uint8_t velocity,
                                           const CurvePoint* curve,
                                           std::size_t curve_len,
                                           std::uint8_t bend_range_semitones) {
    if (member_channel == 0u || member_channel > 15u) {
        detail::fail(Error::InvalidInput, "MPE member_channel must be in 1..=15");
    }
    if (base_midi_note > 127u || velocity > 127u) {
        detail::fail(Error::InvalidInput, "MIDI note and velocity must be in 0..=127");
    }
    if (curve_len == 0u) {
        detail::fail(Error::InvalidInput, "ornament curve cannot be empty");
    }
    if (curve == nullptr) {
        detail::fail(Error::NullPointer, "curve pointer must not be null");
    }
    std::size_t mul_events = 0u;
    std::size_t est_events = 0u;
    if (!detail::checked_mul_sz(curve_len, 3u, mul_events) ||
        !detail::checked_add_sz(mul_events, 2u, est_events) ||
        est_events > MAX_MPE_EVENTS) {
        detail::fail(Error::CapacityExceeded, "exported event count exceeds MAX_MPE_EVENTS");
    }

    std::uint16_t first_bend = mpe_pitch_bend_14bit_f64(curve[0].pitch_cents, bend_range_semitones);
    std::vector<MpeEvent> events;
    events.reserve(est_events + 1u);
    events.push_back(MpeEvent::pitch_bend(member_channel, first_bend));
    events.push_back(MpeEvent::note_on(member_channel, base_midi_note, velocity));
    for (std::size_t i = 0u; i < curve_len; ++i) {
        std::uint16_t bend = mpe_pitch_bend_14bit_f64(curve[i].pitch_cents, bend_range_semitones);
        if (curve[i].timbre_cc74 > 127u || curve[i].pressure > 127u) {
            detail::fail(Error::InvalidInput, "CC74 and pressure must be in 0..=127");
        }
        events.push_back(MpeEvent::pitch_bend(member_channel, bend));
        events.push_back(MpeEvent::slide_cc74(member_channel, curve[i].timbre_cc74));
        events.push_back(MpeEvent::channel_pressure(member_channel, curve[i].pressure));
    }
    events.push_back(MpeEvent::note_off(member_channel, base_midi_note, 0u));
    return MpeEventStream(std::move(events));
}

inline MpeEventStream export_ornament_note(std::uint8_t member_channel,
                                           std::uint8_t base_midi_note,
                                           std::uint8_t velocity,
                                           const OrnamentCurve& curve,
                                           std::uint8_t bend_range_semitones) {
    return export_ornament_note(member_channel, base_midi_note, velocity,
                                curve.data(), curve.size(), bend_range_semitones);
}

inline MpeEventStream export_ornament_note(const MpeExportConfig& cfg,
                                           const OrnamentCurve& curve) {
    return export_ornament_note(cfg.member_channel, cfg.base_midi_note, cfg.velocity,
                                curve.data(), curve.size(), cfg.bend_range_semitones);
}

inline MidiByteStream encode_midi_messages(const MpeEvent* events, std::size_t event_count) {
    if (event_count > MAX_MPE_EVENTS) {
        detail::fail(Error::CapacityExceeded, "event count exceeds MAX_MPE_EVENTS");
    }
    if (event_count > 0u && events == nullptr) {
        detail::fail(Error::NullPointer, "events pointer must not be null");
    }

    std::size_t total_bytes = 0u;
    for (std::size_t i = 0u; i < event_count; ++i) {
        const auto& ev = events[i];
        std::size_t ev_bytes = 0u;
        switch (ev.kind) {
            case MpeEvent::Kind::MpeConfiguration:
                if ((ev.channel != 0u && ev.channel != 15u) || ev.data1 > 15u) {
                    detail::fail(Error::InvalidInput, "invalid MpeConfiguration");
                }
                ev_bytes = 9u;
                break;
            case MpeEvent::Kind::RpnPitchBendRange:
                if (ev.channel > 15u || ev.data1 > 127u || ev.data2 > 127u) {
                    detail::fail(Error::InvalidInput, "invalid RpnPitchBendRange");
                }
                ev_bytes = 12u;
                break;
            case MpeEvent::Kind::NoteOn:
            case MpeEvent::Kind::NoteOff:
                if (ev.channel > 15u || ev.data1 > 127u || ev.data2 > 127u) {
                    detail::fail(Error::InvalidInput, "invalid NoteOn/NoteOff");
                }
                ev_bytes = 3u;
                break;
            case MpeEvent::Kind::PitchBend:
                if (ev.channel > 15u || ev.value_14bit > MIDI_PITCH_BEND_MAX) {
                    detail::fail(Error::InvalidInput, "invalid PitchBend");
                }
                ev_bytes = 3u;
                break;
            case MpeEvent::Kind::SlideCc74:
            case MpeEvent::Kind::ChannelPressure:
                if (ev.channel > 15u || ev.data1 > 127u) {
                    detail::fail(Error::InvalidInput, "invalid CC74/Pressure");
                }
                ev_bytes = (ev.kind == MpeEvent::Kind::ChannelPressure) ? 2u : 3u;
                break;
            default:
                detail::fail(Error::InvalidInput, "invalid MpeEvent::Kind");
        }
        if (!detail::checked_add_sz(total_bytes, ev_bytes, total_bytes) ||
            total_bytes > MAX_MPE_BYTES) {
            detail::fail(Error::CapacityExceeded, "MIDI byte stream exceeds MAX_MPE_BYTES");
        }
    }

    std::vector<std::uint8_t> bytes;
    bytes.reserve(total_bytes);
    for (std::size_t i = 0u; i < event_count; ++i) {
        const auto& ev = events[i];
        std::uint8_t ch = ev.channel;
        switch (ev.kind) {
            case MpeEvent::Kind::MpeConfiguration: {
                std::uint8_t cc = static_cast<std::uint8_t>(0xB0u | static_cast<unsigned int>(ch));
                bytes.insert(bytes.end(), {cc, 101u, 0u, cc, 100u, 6u, cc, 6u, ev.data1});
                break;
            }
            case MpeEvent::Kind::RpnPitchBendRange: {
                std::uint8_t cc = static_cast<std::uint8_t>(0xB0u | static_cast<unsigned int>(ch));
                bytes.insert(bytes.end(), {cc, 101u, 0u, cc, 100u, 0u, cc, 6u, ev.data1, cc, 38u, ev.data2});
                break;
            }
            case MpeEvent::Kind::NoteOn:
                bytes.insert(bytes.end(), {
                    static_cast<std::uint8_t>(0x90u | static_cast<unsigned int>(ch)),
                    ev.data1, ev.data2
                });
                break;
            case MpeEvent::Kind::NoteOff:
                bytes.insert(bytes.end(), {
                    static_cast<std::uint8_t>(0x80u | static_cast<unsigned int>(ch)),
                    ev.data1, ev.data2
                });
                break;
            case MpeEvent::Kind::PitchBend:
                bytes.insert(bytes.end(), {
                    static_cast<std::uint8_t>(0xE0u | static_cast<unsigned int>(ch)),
                    static_cast<std::uint8_t>(ev.value_14bit & static_cast<std::uint16_t>(0x7Fu)),
                    static_cast<std::uint8_t>((ev.value_14bit >> 7u) & static_cast<std::uint16_t>(0x7Fu))
                });
                break;
            case MpeEvent::Kind::SlideCc74:
                bytes.insert(bytes.end(), {
                    static_cast<std::uint8_t>(0xB0u | static_cast<unsigned int>(ch)),
                    74u, ev.data1
                });
                break;
            case MpeEvent::Kind::ChannelPressure:
                bytes.insert(bytes.end(), {
                    static_cast<std::uint8_t>(0xD0u | static_cast<unsigned int>(ch)),
                    ev.data1
                });
                break;
        }
    }
    return MidiByteStream(std::move(bytes));
}

inline MidiByteStream encode_midi_messages(const MpeEventStream& stream) {
    return encode_midi_messages(stream.data(), stream.size());
}

inline MidiByteStream encode_midi_messages(const std::vector<MpeEvent>& events) {
    return encode_midi_messages(events.data(), events.size());
}

} // namespace indian_music_theory
} // namespace ca

#endif // CA_INDIAN_MUSIC_THEORY_HPP

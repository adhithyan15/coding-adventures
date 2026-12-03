// daw_time_fx.hpp — DAW06 Studio Time & Modulation FX (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::daw_time_fx`, matching the Rust `daw-time-fx` (`DAW06`)
// specification:
// - Modulated Stereo & Ping-Pong Tape Delay (`TapeDelay`, `TapeDelayConfig`, `DelayMode`)
// - Multi-Voice Chorus (`Chorus`, `ChorusConfig`)
// - Through-Zero Flanger (`ThroughZeroFlanger`, `ThroughZeroFlangerConfig`)
// - All-Pass Phaser (`Phaser`, `PhaserConfig`)
// - 8-Channel Unitary Hadamard/Householder FDN Reverb (`FdnReverb`, `FdnReverbConfig`, `FdnMatrix`)
//
// Hardened for Zero-CVE & Family-1:
// - Direct <cfloat>, <cstddef>, <cstdint> includes; zero <cmath>, zero regex, zero recursion.
// - Pre-flight pointer, enum domain, capacity, channel count, and aliasing/overlap
//   checks (`ch[i] == ch[j]`) BEFORE scanning samples.
// - Bounds checked BEFORE FTZ (`1.0e-30`) + `-0.0` -> `+0.0` canonicalization.
// - Checked std::size_t arithmetic (CWE-190 / CWE-400), <= FLT_MAX narrowing helper (CWE-681).
// - Volatile zero-on-free (`volatile unsigned char*`) in destructors and scratch buffers.
// - Strict transactional error atomicity on every `process_block` call.
#ifndef CA_DAW_TIME_FX_HPP
#define CA_DAW_TIME_FX_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace ca {
namespace daw_time_fx {

// ================================================================== //
// DAW06 Defensive Bounds & Constants                                 //
// ================================================================== //

inline constexpr double MIN_SAMPLE_RATE_HZ       = 1.0;
inline constexpr double MAX_SAMPLE_RATE_HZ       = 384000.0;
inline constexpr std::size_t MAX_CHANNELS        = 16u;
inline constexpr std::size_t MAX_BLOCK_FRAMES    = 65536u;
inline constexpr double MAX_DELAY_SECONDS        = 10.0;
inline constexpr double MAX_FEEDBACK             = 0.995;
inline constexpr std::size_t MAX_VOICES          = 8u;
inline constexpr std::size_t MAX_STAGES          = 16u;
inline constexpr std::size_t FDN_CHANNELS        = 8u;
inline constexpr double NYQUIST_GUARD_RATIO      = 0.495;
inline constexpr double MAX_LFO_RATE_HZ          = 20.0;
inline constexpr double MAX_MOD_DEPTH_MS         = 50.0;
inline constexpr double MAX_CHORUS_BASE_DELAY_MS = 50.0;
inline constexpr double MAX_FLANGER_DELAY_MS     = 50.0;
inline constexpr double MIN_RT60_SECONDS         = 0.05;
inline constexpr double MAX_RT60_SECONDS         = 30.0;
inline constexpr double MIN_ROOM_SIZE            = 0.1;
inline constexpr double MAX_ROOM_SIZE            = 2.0;
inline constexpr double MAX_PRE_DELAY_MS         = 250.0;
inline constexpr double MAX_DRIVE                = 10.0;
inline constexpr double SUBNORMAL_THRESHOLD      = 1.0e-30;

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

class TimeFxError : public std::exception {
public:
    explicit TimeFxError(Error code, const char* field = "",
                         const char* msg = "daw_time_fx error") noexcept
        : code_(code), field_(field ? field : ""), msg_(msg ? msg : "daw_time_fx error") {}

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

inline constexpr double TFX_PI        = 3.14159265358979323846264338327950288;
inline constexpr double TFX_TWO_PI    = 6.28318530717958647692528676655900577;
inline constexpr double TFX_PIO2      = 1.57079632679489661923132169163975144;
inline constexpr double TFX_INV_PIO2  = 0.63661977236758134307553505349005745;
inline constexpr double TFX_LN2       = 0.69314718055994530941723212145817657;
inline constexpr double TFX_LN10      = 2.30258509299404568401799145468436421;
inline constexpr double TFX_INV_SQRT8 = 0.35355339059327376220042218105242452;

[[noreturn]] inline void fail(Error e, const char* field, const char* msg) {
    throw TimeFxError(e, field, msg);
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

inline void secure_zero_vec(std::vector<double>& v) noexcept {
    if (!v.empty()) {
        std::size_t bytes = 0u;
        if (checked_mul(v.size(), sizeof(double), bytes)) {
            secure_zero_bytes(v.data(), bytes);
        }
    }
}

struct ScopedZeroVec {
    std::vector<double> vec;
    explicit ScopedZeroVec(std::size_t n = 0u) : vec(n, 0.0) {}
    ScopedZeroVec(const ScopedZeroVec&) = delete;
    ScopedZeroVec& operator=(const ScopedZeroVec&) = delete;
    ~ScopedZeroVec() { secure_zero_vec(vec); }
};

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
        std::int64_t turns = static_cast<std::int64_t>(x / TFX_TWO_PI);
        x -= static_cast<double>(turns) * TFX_TWO_PI;
    }
    double q_raw = x * TFX_INV_PIO2;
    std::int64_t q = static_cast<std::int64_t>(q_raw >= 0.0 ? (q_raw + 0.5) : (q_raw - 0.5));
    double r = (x - static_cast<double>(q) * PIO2_HI) - static_cast<double>(q) * PIO2_LO;
    if (r > TFX_PIO2) {
        r -= TFX_PIO2;
        q += 1;
    } else if (r < -TFX_PIO2) {
        r += TFX_PIO2;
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

inline double d_tan(double x) noexcept {
    double s = 0.0, c = 1.0;
    d_sincos(x, s, c);
    if (d_abs(c) < 1e-15) {
        return s >= 0.0 ? 1e308 : -1e308;
    }
    return s / c;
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
    double term = u, sum = 0.0;
    for (int i = 0; i < 16; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    return 2.0 * sum + static_cast<double>(k) * TFX_LN2;
}

inline double d_pow_pos(double base, double exponent) noexcept {
    if (exponent == 0.0 || base == 1.0) return 1.0;
    if (base <= 0.0) return 0.0;
    return d_exp(exponent * d_ln(base));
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

inline double lowpass_pole(double cutoff_hz, double sample_rate_hz) noexcept {
    return d_exp(-TFX_TWO_PI * cutoff_hz / sample_rate_hz);
}

inline double advance_phase(double phase, double rate_hz, double sample_rate_hz) noexcept {
    if (rate_hz <= 0.0) return phase;
    double inc = TFX_TWO_PI * rate_hz / sample_rate_hz;
    double next = phase + inc;
    if (next >= TFX_TWO_PI) {
        double q = d_floor(next / TFX_TWO_PI);
        next -= q * TFX_TWO_PI;
        if (next >= TFX_TWO_PI) next -= TFX_TWO_PI;
        if (next < 0.0) next += TFX_TWO_PI;
    }
    return next;
}

} // namespace detail

// ================================================================== //
// Public Validation & FTZ Helpers                                    //
// ================================================================== //

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "sample", "non-finite DSP output");
    }
    if (detail::d_abs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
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

inline std::size_t validate_channels(std::size_t channels) {
    if (channels == 0u) {
        detail::fail(Error::ZeroDimension, "channels", "channels must be >= 1");
    }
    if (channels > MAX_CHANNELS) {
        detail::fail(Error::LimitExceeded, "channels", "MAX_CHANNELS exceeded");
    }
    return channels;
}

inline double validate_feedback(const char* field, double feedback) {
    return validate_range(field, feedback, -MAX_FEEDBACK, MAX_FEEDBACK);
}

inline double validate_nyquist_freq(const char* field, double freq_hz, double sample_rate_hz) {
    validate_finite(field, freq_hz);
    if (freq_hz == 0.0) {
        detail::fail(Error::ZeroDivision, field, "frequency must be non-zero");
    }
    double min_hz = std::max(1.0e-6 * sample_rate_hz, 1.0e-4);
    double max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz;
    if (freq_hz < min_hz || freq_hz >= max_hz) {
        detail::fail(Error::OutOfRange, field, "frequency violates Nyquist bounds");
    }
    return freq_hz;
}

inline double validate_positive_bounded(const char* field, double value,
                                        double min_val, double max_val) {
    validate_finite(field, value);
    if (value == 0.0) {
        detail::fail(Error::ZeroDivision, field, "divisor parameter must be non-zero");
    }
    if (value < min_val || value > max_val) {
        detail::fail(Error::OutOfRange, field, "parameter out of range");
    }
    return value;
}

inline std::size_t seconds_to_samples_checked(const char* field, double seconds,
                                              double sample_rate_hz) {
    validate_finite(field, seconds);
    validate_sample_rate(sample_rate_hz);
    if (seconds < 0.0) {
        detail::fail(Error::OutOfRange, field, "duration must be >= 0.0");
    }
    double prod = seconds * sample_rate_hz;
    if (!detail::d_isfinite(prod)) {
        detail::fail(Error::CheckedOverflow, field, "checked duration overflow");
    }
    double raw = detail::d_ceil(prod);
    if (!detail::d_isfinite(raw) || raw >= 4294967296.0) {
        detail::fail(Error::CheckedOverflow, field, "checked sample count overflow");
    }
    std::size_t count = static_cast<std::size_t>(raw);
    std::size_t max_allowed =
        static_cast<std::size_t>(detail::d_ceil(MAX_DELAY_SECONDS * MAX_SAMPLE_RATE_HZ));
    if (count > max_allowed) {
        detail::fail(Error::LimitExceeded, "MAX_DELAY_SAMPLES", "MAX_DELAY_SAMPLES exceeded");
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

inline std::size_t validate_block_ptrs(double* const* channels,
                                       std::size_t num_channels,
                                       std::size_t expected_channels,
                                       std::size_t num_frames) {
    if (channels == nullptr) {
        fail(Error::NullPointer, "channels", "channel pointer array is null");
    }
    if (num_channels != expected_channels) {
        fail(Error::ShapeMismatch, "channels", "unexpected channel count");
    }
    if (num_frames > MAX_BLOCK_FRAMES) {
        fail(Error::LimitExceeded, "MAX_BLOCK_FRAMES", "MAX_BLOCK_FRAMES exceeded");
    }
    if (num_frames == 0u) {
        return 0u;
    }

    std::size_t frame_bytes = 0u;
    if (!checked_mul(num_frames, sizeof(double), frame_bytes)) {
        fail(Error::CheckedOverflow, "frames", "frame byte size overflow");
    }

    for (std::size_t c = 0u; c < num_channels; ++c) {
        if (channels[c] == nullptr) {
            fail(Error::NullPointer, "channels", "null channel buffer");
        }
    }

    // Reject aliased or overlapping mutable channel buffers.
    for (std::size_t c = 0u; c < num_channels; ++c) {
        for (std::size_t j = c + 1u; j < num_channels; ++j) {
            if (channels[c] == channels[j]) {
                fail(Error::ShapeMismatch, "channels", "aliased channel pointers");
            }
#ifdef UINTPTR_MAX
            std::uintptr_t a = reinterpret_cast<std::uintptr_t>(channels[c]);
            std::uintptr_t b = reinterpret_cast<std::uintptr_t>(channels[j]);
            if ((a < b && (b - a) < static_cast<std::uintptr_t>(frame_bytes)) ||
                (b < a && (a - b) < static_cast<std::uintptr_t>(frame_bytes))) {
                fail(Error::ShapeMismatch, "channels", "overlapping channel buffers");
            }
#endif
        }
    }

    for (std::size_t c = 0u; c < num_channels; ++c) {
        const double* buf = channels[c];
        for (std::size_t f = 0u; f < num_frames; ++f) {
            if (!d_isfinite(buf[f])) {
                fail(Error::NonFiniteInput, "sample", "non-finite input sample");
            }
        }
    }
    return num_frames;
}

inline std::size_t validate_block_vecs(std::vector<std::vector<double>>& channels,
                                       std::size_t expected_channels,
                                       std::array<double*, MAX_CHANNELS>& out_ptrs) {
    if (channels.size() != expected_channels) {
        fail(Error::ShapeMismatch, "channels", "unexpected channel count");
    }
    std::size_t frames = channels[0].size();
    if (frames > MAX_BLOCK_FRAMES) {
        fail(Error::LimitExceeded, "MAX_BLOCK_FRAMES", "MAX_BLOCK_FRAMES exceeded");
    }
    for (std::size_t c = 0u; c < expected_channels; ++c) {
        if (channels[c].size() != frames) {
            fail(Error::ShapeMismatch, "channels", "mismatched channel frame count");
        }
        out_ptrs[c] = channels[c].data();
    }
    for (std::size_t c = 0u; c < expected_channels; ++c) {
        for (double s : channels[c]) {
            if (!d_isfinite(s)) {
                fail(Error::NonFiniteInput, "sample", "non-finite input sample");
            }
        }
    }
    return frames;
}

inline double convex_mix(double a, double b, double t) {
    if (!d_isfinite(a) || !d_isfinite(b) || !d_isfinite(t)) {
        fail(Error::NonFiniteOutput, "sample", "non-finite convex_mix input");
    }
    if (t <= 0.0) return flush_denormal(a);
    if (t >= 1.0) return flush_denormal(b);
    double max_abs = std::max(d_abs(a), d_abs(b));
    double mixed = 0.0;
    if (max_abs > 1.0e300) {
        double half = (1.0 - t) * (a * 0.5) + t * (b * 0.5);
        double limit = DBL_MAX * 0.5;
        if (half >= limit) {
            mixed = DBL_MAX;
        } else if (half <= -limit) {
            mixed = -DBL_MAX;
        } else {
            mixed = half * 2.0;
        }
    } else {
        mixed = (1.0 - t) * a + t * b;
    }
    return flush_denormal(mixed);
}

inline double hermite_interp(double ym1, double y0, double y1, double y2, double t) {
    if (!d_isfinite(ym1) || !d_isfinite(y0) ||
        !d_isfinite(y1) || !d_isfinite(y2) || !d_isfinite(t)) {
        fail(Error::NonFiniteOutput, "sample", "non-finite hermite_interp input");
    }
    double one_m_t = 1.0 - t;
    double t2 = t * t;
    double t3 = t2 * t;
    double w_m1 = -0.5 * t * one_m_t * one_m_t;
    double w_0  =  1.0 - 2.5 * t2 + 1.5 * t3;
    double w_1  =  0.5 * t + 2.0 * t2 - 1.5 * t3;
    double w_2  = -0.5 * t2 * one_m_t;

    double max_abs = std::max(std::max(d_abs(ym1), d_abs(y0)),
                              std::max(d_abs(y1), d_abs(y2)));
    double val = 0.0;
    if (max_abs > 1.0e290) {
        double scaled = w_m1 * (ym1 * 0.25) + w_0 * (y0 * 0.25) +
                        w_1 * (y1 * 0.25) + w_2 * (y2 * 0.25);
        double max_scaled = DBL_MAX * 0.25;
        if (scaled >= max_scaled) {
            val = DBL_MAX;
        } else if (scaled <= -max_scaled) {
            val = -DBL_MAX;
        } else {
            val = scaled * 4.0;
        }
    } else {
        val = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2;
    }
    return flush_denormal(val);
}

inline double finalize_energy_sq(double total) noexcept {
    if (!d_isfinite(total)) return DBL_MAX;
    if (total < SUBNORMAL_THRESHOLD) return 0.0;
    return total;
}

class RingDelayLine {
public:
    RingDelayLine() = default;
    explicit RingDelayLine(std::size_t max_delay_samples)
        : write_idx_(0u), max_delay_samples_(max_delay_samples) {
        std::size_t cap = 0u;
        if (!checked_add(max_delay_samples, 8u, cap)) {
            fail(Error::CheckedOverflow, "delay_buffer_capacity", "delay capacity overflow");
        }
        buf_.assign(cap, 0.0);
    }
    RingDelayLine(const RingDelayLine&) = default;
    RingDelayLine& operator=(const RingDelayLine&) = default;
    RingDelayLine(RingDelayLine&&) noexcept = default;
    RingDelayLine& operator=(RingDelayLine&&) noexcept = default;
    ~RingDelayLine() {
        secure_zero_vec(buf_);
        write_idx_ = 0u;
        max_delay_samples_ = 0u;
    }

    bool operator==(const RingDelayLine& other) const noexcept {
        return write_idx_ == other.write_idx_ &&
               max_delay_samples_ == other.max_delay_samples_ &&
               buf_ == other.buf_;
    }

    void reset() noexcept {
        std::fill(buf_.begin(), buf_.end(), 0.0);
        write_idx_ = 0u;
    }

    std::size_t cap() const noexcept { return buf_.size(); }
    std::size_t write_idx() const noexcept { return write_idx_; }
    std::size_t max_delay_samples() const noexcept { return max_delay_samples_; }
    const std::vector<double>& buf() const noexcept { return buf_; }
    std::vector<double>& mutable_buf() noexcept { return buf_; }

    void commit_staged(const double* staged, std::size_t frames) noexcept {
        std::size_t c = buf_.size();
        if (frames >= c) {
            std::size_t offset = frames - c;
            std::memcpy(buf_.data(), staged + offset, c * sizeof(double));
            write_idx_ = 0u;
        } else {
            for (std::size_t i = 0u; i < frames; ++i) {
                buf_[write_idx_] = staged[i];
                write_idx_ = (write_idx_ + 1u) % c;
            }
        }
    }

    double active_energy_sq(std::size_t active_len) const noexcept {
        std::size_t c = buf_.size();
        std::size_t len = std::min(active_len, c);
        double sum = 0.0;
        for (std::size_t back = 1u; back <= len; ++back) {
            std::size_t idx = (write_idx_ + c - back) % c;
            double s = buf_[idx];
            sum += s * s;
        }
        return sum;
    }

private:
    std::vector<double> buf_;
    std::size_t write_idx_ = 0u;
    std::size_t max_delay_samples_ = 0u;
};

struct StagedDelayView {
    const RingDelayLine* base = nullptr;
    double* staged = nullptr;
    std::size_t staged_len = 0u;
    std::size_t staged_cap = 0u;

    double read_int(std::size_t k) const noexcept {
        std::size_t step = staged_len;
        if (k <= step) {
            return staged[step - k];
        }
        std::size_t c = base->cap();
        std::size_t back = k - step;
        std::size_t idx = (base->write_idx() + c - (back % c)) % c;
        return base->buf()[idx];
    }

    double read_fractional(double delay_samples, bool has_current_input,
                           double current_input) const {
        double max_d = static_cast<double>(base->max_delay_samples());
        double d = d_clamp(delay_samples, 0.0, max_d);
        if (d < 1.0) {
            double y1 = read_int(1u);
            if (has_current_input) {
                return convex_mix(current_input, y1, d);
            }
            return flush_denormal(y1);
        }
        if (d < 2.0) {
            double y0 = read_int(1u);
            double y1 = read_int(2u);
            return convex_mix(y0, y1, d - 1.0);
        }
        std::size_t int_d = static_cast<std::size_t>(d_floor(d));
        double frac = d - static_cast<double>(int_d);
        if (frac == 0.0) {
            return flush_denormal(read_int(int_d));
        }
        double ym1 = read_int(int_d - 1u);
        double y0  = read_int(int_d);
        double y1  = read_int(int_d + 1u);
        double y2  = read_int(int_d + 2u);
        return hermite_interp(ym1, y0, y1, y2, frac);
    }

    void push(double sample) {
        double clean = flush_denormal(sample);
        if (staged_len >= staged_cap) {
            fail(Error::CheckedOverflow, "staged", "staged write buffer overflow");
        }
        staged[staged_len++] = clean;
    }
};

} // namespace detail

// ================================================================== //
// 1. Modulated Stereo & Ping-Pong Tape Delay                         //
// ================================================================== //

enum class DelayMode {
    Stereo = 0,
    PingPong = 1
};

struct TapeDelayConfig {
    DelayMode mode = DelayMode::Stereo;
    double delay_seconds = 0.25;
    std::optional<double> right_delay_seconds = std::nullopt;
    double feedback = 0.4;
    std::optional<double> damping_hz = std::nullopt;
    double wow_flutter_rate_hz = 0.5;
    double wow_flutter_depth_ms = 0.5;
    double saturation_drive = 1.0;
    double mix = 0.35;

    bool operator==(const TapeDelayConfig& o) const noexcept {
        return mode == o.mode &&
               delay_seconds == o.delay_seconds &&
               right_delay_seconds == o.right_delay_seconds &&
               feedback == o.feedback &&
               damping_hz == o.damping_hz &&
               wow_flutter_rate_hz == o.wow_flutter_rate_hz &&
               wow_flutter_depth_ms == o.wow_flutter_depth_ms &&
               saturation_drive == o.saturation_drive &&
               mix == o.mix;
    }
    bool operator!=(const TapeDelayConfig& o) const noexcept { return !(*this == o); }
};

class TapeDelay {
public:
    TapeDelay(double sample_rate_hz, std::size_t channels, const TapeDelayConfig& config = {})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channels_(validate_channels(channels)),
          config_(config) {
        auto [alpha, needed] = validate_tape_config(sample_rate_hz_, channels_, config_);
        damping_alpha_ = alpha;
        lines_.reserve(channels_);
        for (std::size_t c = 0u; c < channels_; ++c) {
            lines_.emplace_back(needed);
        }
        lp_state_.assign(channels_, 0.0);
    }

    static TapeDelay with_max_delay(double sample_rate_hz, std::size_t channels,
                                    double max_delay_seconds,
                                    const TapeDelayConfig& config = {}) {
        double sr = validate_sample_rate(sample_rate_hz);
        std::size_t ch = validate_channels(channels);
        validate_range("max_delay_seconds", max_delay_seconds, 0.0, MAX_DELAY_SECONDS);
        auto [alpha, needed] = validate_tape_config(sr, ch, config);
        std::size_t cap = std::max(
            seconds_to_samples_checked("max_delay_seconds", max_delay_seconds, sr),
            needed);
        return TapeDelay(sr, ch, config, alpha, cap);
    }

    TapeDelay(const TapeDelay&) = default;
    TapeDelay& operator=(const TapeDelay&) = default;
    TapeDelay(TapeDelay&&) noexcept = default;
    TapeDelay& operator=(TapeDelay&&) noexcept = default;
    ~TapeDelay() {
        detail::secure_zero_vec(lp_state_);
        lfo_phase_ = 0.0;
    }

    bool operator==(const TapeDelay& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               channels_ == o.channels_ &&
               config_ == o.config_ &&
               damping_alpha_ == o.damping_alpha_ &&
               lines_ == o.lines_ &&
               lp_state_ == o.lp_state_ &&
               lfo_phase_ == o.lfo_phase_;
    }
    bool operator!=(const TapeDelay& o) const noexcept { return !(*this == o); }

    void set_config(const TapeDelayConfig& config) {
        auto [alpha, needed] = validate_tape_config(sample_rate_hz_, channels_, config);
        if (needed > lines_[0].max_delay_samples()) {
            std::vector<detail::RingDelayLine> new_lines;
            new_lines.reserve(channels_);
            for (const auto& line : lines_) {
                detail::RingDelayLine grown(needed);
                std::size_t keep = std::min(line.cap(), grown.cap());
                for (std::size_t back = 1u; back <= keep; ++back) {
                    std::size_t src_idx = (line.write_idx() + line.cap() - back) % line.cap();
                    std::size_t dst_idx = (grown.cap() - back) % grown.cap();
                    grown.mutable_buf()[dst_idx] = line.buf()[src_idx];
                }
                new_lines.push_back(std::move(grown));
            }
            lines_ = std::move(new_lines);
        }
        config_ = config;
        damping_alpha_ = alpha;
    }

    void reset() noexcept {
        for (auto& line : lines_) {
            line.reset();
        }
        std::fill(lp_state_.begin(), lp_state_.end(), 0.0);
        lfo_phase_ = 0.0;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    TapeDelayConfig config() const noexcept { return config_; }

    double total_energy_sq() const noexcept {
        double max_d = static_cast<double>(lines_[0].max_delay_samples());
        double base_left_s = config_.delay_seconds;
        double base_right_s = config_.right_delay_seconds.value_or(base_left_s);
        double mod_samples = config_.wow_flutter_depth_ms * 0.001 * sample_rate_hz_;
        double a = damping_alpha_;
        double lp_weight = (a < 1.0) ? (a / (1.0 - a)) : 0.0;
        double total = 0.0;

        for (std::size_t c = 0u; c < channels_; ++c) {
            double base_s = (c % 2u == 0u) ? base_left_s : base_right_s;
            double d_c = detail::d_clamp(base_s * sample_rate_hz_ + mod_samples, 1.0, max_d);
            std::size_t active_window_c = 0u;
            if (config_.wow_flutter_depth_ms == 0.0 && (d_c - detail::d_floor(d_c)) == 0.0) {
                active_window_c = static_cast<std::size_t>(d_c);
            } else if (d_c < 2.0) {
                active_window_c = 2u;
            } else {
                active_window_c = static_cast<std::size_t>(detail::d_floor(d_c)) + 2u;
            }
            active_window_c = std::min(active_window_c, lines_[c].cap());
            total += lines_[c].active_energy_sq(active_window_c);
            double lp = lp_state_[c];
            if (lp_weight > 0.0 && lp != 0.0) {
                total += lp_weight * (lp * lp);
            }
        }
        return detail::finalize_energy_sq(total);
    }

    void process_block(double* const* channels, std::size_t num_channels, std::size_t num_frames) {
        std::size_t frames = detail::validate_block_ptrs(channels, num_channels, channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels, frames);
    }

    void process_block(const std::vector<double*>& channels, std::size_t num_frames) {
        if (channels.size() != channels_) {
            detail::fail(Error::ShapeMismatch, "channels", "unexpected channel count");
        }
        std::size_t frames = detail::validate_block_ptrs(channels.data(), channels.size(),
                                                         channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels.data(), frames);
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        std::array<double*, MAX_CHANNELS> ptrs{};
        std::size_t frames = detail::validate_block_vecs(channels, channels_, ptrs);
        if (frames == 0u) return;
        process_block_impl(ptrs.data(), frames);
    }

private:
    TapeDelay(double sr, std::size_t ch, const TapeDelayConfig& cfg,
              double damping_alpha, std::size_t cap_samples)
        : sample_rate_hz_(sr),
          channels_(ch),
          config_(cfg),
          damping_alpha_(damping_alpha),
          lp_state_(ch, 0.0) {
        lines_.reserve(ch);
        for (std::size_t c = 0u; c < ch; ++c) {
            lines_.emplace_back(cap_samples);
        }
    }

    void process_block_impl(double* const* channels, std::size_t frames) {
        std::size_t total_samples = 0u;
        if (!detail::checked_mul(channels_, frames, total_samples)) {
            detail::fail(Error::CheckedOverflow, "frames", "staging buffer overflow");
        }
        detail::ScopedZeroVec staged_writes(total_samples);
        detail::ScopedZeroVec staged_out(total_samples);
        std::array<detail::StagedDelayView, MAX_CHANNELS> views{};
        std::array<double, MAX_CHANNELS> next_lp{};

        for (std::size_t c = 0u; c < channels_; ++c) {
            views[c].base = &lines_[c];
            views[c].staged = staged_writes.vec.data() + c * frames;
            views[c].staged_len = 0u;
            views[c].staged_cap = frames;
            next_lp[c] = lp_state_[c];
        }

        double phase = lfo_phase_;
        double max_d = static_cast<double>(lines_[0].max_delay_samples());
        double base_left_s = config_.delay_seconds;
        double base_right_s = config_.right_delay_seconds.value_or(base_left_s);
        double depth_samples = config_.wow_flutter_depth_ms * 0.001 * sample_rate_hz_;
        double a = damping_alpha_;
        double one_minus_a = 1.0 - a;
        double drive = config_.saturation_drive;
        double fb = config_.feedback;
        double mix = config_.mix;

        for (std::size_t f = 0u; f < frames; ++f) {
            double lfo_u = 0.5 * (1.0 + detail::d_sin(phase));
            double mod_samples = depth_samples * lfo_u;
            std::array<double, MAX_CHANNELS> wet_taps{};
            std::array<double, MAX_CHANNELS> fb_taps{};

            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                double base_s = (c % 2u == 0u) ? base_left_s : base_right_s;
                double d = detail::d_clamp(base_s * sample_rate_hz_ + mod_samples, 0.0, max_d);
                double wet = views[c].read_fractional(d, true, dry);
                double fb_tap = (d < 1.0) ? views[c].read_fractional(1.0, false, 0.0) : wet;
                wet_taps[c] = wet;
                fb_taps[c] = fb_tap;
            }

            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                std::size_t src_c = (config_.mode == DelayMode::PingPong)
                    ? ((c + 1u) % channels_) : c;
                double raw_fb = fb_taps[src_c];
                double lp = flush_denormal(one_minus_a * raw_fb + a * next_lp[c]);
                next_lp[c] = lp;

                double shaped = tape_saturate(lp, drive);
                double write_sample = flush_denormal(dry + fb * shaped);
                views[c].push(write_sample);
                staged_out.vec[c * frames + f] = detail::convex_mix(dry, wet_taps[c], mix);
            }

            phase = detail::advance_phase(phase, config_.wow_flutter_rate_hz, sample_rate_hz_);
        }

        for (std::size_t c = 0u; c < channels_; ++c) {
            lines_[c].commit_staged(views[c].staged, frames);
            std::memcpy(channels[c], staged_out.vec.data() + c * frames, frames * sizeof(double));
            lp_state_[c] = next_lp[c];
        }
        lfo_phase_ = phase;
    }

    static std::pair<double, std::size_t> validate_tape_config(double sr, std::size_t ch,
                                                               const TapeDelayConfig& cfg) {
        if (cfg.mode != DelayMode::Stereo && cfg.mode != DelayMode::PingPong) {
            detail::fail(Error::OutOfRange, "mode", "invalid DelayMode enum");
        }
        if (cfg.mode == DelayMode::PingPong && ch < 2u) {
            detail::fail(Error::ShapeMismatch, "mode", "PingPong requires >= 2 channels");
        }
        validate_range("delay_seconds", cfg.delay_seconds, 0.0, MAX_DELAY_SECONDS);
        double right_s = cfg.right_delay_seconds.has_value()
            ? validate_range("right_delay_seconds", *cfg.right_delay_seconds,
                             0.0, MAX_DELAY_SECONDS)
            : cfg.delay_seconds;
        validate_feedback("feedback", cfg.feedback);
        double damping_hz = cfg.damping_hz.has_value()
            ? validate_nyquist_freq("damping_hz", *cfg.damping_hz, sr)
            : std::min(0.35 * sr, 6000.0);
        validate_range("wow_flutter_rate_hz", cfg.wow_flutter_rate_hz, 0.0, MAX_LFO_RATE_HZ);
        validate_range("wow_flutter_depth_ms", cfg.wow_flutter_depth_ms, 0.0, MAX_MOD_DEPTH_MS);
        validate_range("saturation_drive", cfg.saturation_drive, 0.0, MAX_DRIVE);
        validate_range("mix", cfg.mix, 0.0, 1.0);

        double max_base_s = std::max(cfg.delay_seconds, right_s);
        double total_s = std::min(max_base_s + cfg.wow_flutter_depth_ms * 0.001, MAX_DELAY_SECONDS);
        std::size_t needed = std::max<std::size_t>(
            seconds_to_samples_checked("delay_seconds", total_s, sr), 2u);
        return {detail::lowpass_pole(damping_hz, sr), needed};
    }

    static double tape_saturate(double x, double drive) {
        if (drive < 1.0e-6) return flush_denormal(x);
        double arg = drive * x;
        double out = detail::d_isfinite(arg)
            ? (detail::d_tanh(arg) / drive)
            : ((x >= 0.0 ? 1.0 : -1.0) / drive);
        return flush_denormal(out);
    }

    double sample_rate_hz_;
    std::size_t channels_;
    TapeDelayConfig config_;
    double damping_alpha_ = 0.0;
    std::vector<detail::RingDelayLine> lines_;
    std::vector<double> lp_state_;
    double lfo_phase_ = 0.0;
};

// ================================================================== //
// 2. Multi-Voice Chorus                                              //
// ================================================================== //

struct ChorusConfig {
    std::size_t voices = 4u;
    double rate_hz = 0.8;
    double base_delay_ms = 7.0;
    double depth_ms = 3.5;
    double phase_spread = 1.0;
    double feedback = 0.0;
    double mix = 0.5;

    bool operator==(const ChorusConfig& o) const noexcept {
        return voices == o.voices && rate_hz == o.rate_hz &&
               base_delay_ms == o.base_delay_ms && depth_ms == o.depth_ms &&
               phase_spread == o.phase_spread && feedback == o.feedback && mix == o.mix;
    }
    bool operator!=(const ChorusConfig& o) const noexcept { return !(*this == o); }
};

class Chorus {
public:
    Chorus(double sample_rate_hz, std::size_t channels, const ChorusConfig& config = {})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channels_(validate_channels(channels)),
          config_(config) {
        std::size_t max_delay = validate_chorus_config(sample_rate_hz_, config_);
        lines_.reserve(channels_);
        for (std::size_t c = 0u; c < channels_; ++c) {
            lines_.emplace_back(max_delay);
        }
    }

    Chorus(const Chorus&) = default;
    Chorus& operator=(const Chorus&) = default;
    Chorus(Chorus&&) noexcept = default;
    Chorus& operator=(Chorus&&) noexcept = default;
    ~Chorus() { lfo_phase_ = 0.0; }

    bool operator==(const Chorus& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               channels_ == o.channels_ &&
               config_ == o.config_ &&
               lines_ == o.lines_ &&
               lfo_phase_ == o.lfo_phase_;
    }
    bool operator!=(const Chorus& o) const noexcept { return !(*this == o); }

    void reset() noexcept {
        for (auto& line : lines_) {
            line.reset();
        }
        lfo_phase_ = 0.0;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    ChorusConfig config() const noexcept { return config_; }

    void process_block(double* const* channels, std::size_t num_channels, std::size_t num_frames) {
        std::size_t frames = detail::validate_block_ptrs(channels, num_channels, channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels, frames);
    }

    void process_block(const std::vector<double*>& channels, std::size_t num_frames) {
        if (channels.size() != channels_) {
            detail::fail(Error::ShapeMismatch, "channels", "unexpected channel count");
        }
        std::size_t frames = detail::validate_block_ptrs(channels.data(), channels.size(),
                                                         channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels.data(), frames);
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        std::array<double*, MAX_CHANNELS> ptrs{};
        std::size_t frames = detail::validate_block_vecs(channels, channels_, ptrs);
        if (frames == 0u) return;
        process_block_impl(ptrs.data(), frames);
    }

private:
    void process_block_impl(double* const* channels, std::size_t frames) {
        std::size_t total_samples = 0u;
        if (!detail::checked_mul(channels_, frames, total_samples)) {
            detail::fail(Error::CheckedOverflow, "frames", "staging buffer overflow");
        }
        detail::ScopedZeroVec staged_writes(total_samples);
        detail::ScopedZeroVec staged_out(total_samples);
        std::array<detail::StagedDelayView, MAX_CHANNELS> views{};

        for (std::size_t c = 0u; c < channels_; ++c) {
            views[c].base = &lines_[c];
            views[c].staged = staged_writes.vec.data() + c * frames;
            views[c].staged_len = 0u;
            views[c].staged_cap = frames;
        }

        double phase = lfo_phase_;
        std::size_t voices = config_.voices;
        double inv_voices = 1.0 / static_cast<double>(voices);
        double base_samples = config_.base_delay_ms * 0.001 * sample_rate_hz_;
        double depth_samples = config_.depth_ms * 0.001 * sample_rate_hz_;
        double max_d = static_cast<double>(lines_[0].max_delay_samples());
        double spread_rad = config_.phase_spread * detail::TFX_TWO_PI;
        double fb = config_.feedback;
        double mix = config_.mix;

        for (std::size_t f = 0u; f < frames; ++f) {
            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                double ch_offset = (channels_ > 1u)
                    ? (static_cast<double>(c) * 0.5 / static_cast<double>(channels_))
                    : 0.0;
                std::array<double, MAX_VOICES> taps{};
                std::array<double, MAX_VOICES> fb_taps{};
                double max_abs = 0.0;
                double max_fb_abs = 0.0;

                for (std::size_t v = 0u; v < voices; ++v) {
                    double voice_phase = phase + spread_rad *
                        ((static_cast<double>(v) * inv_voices) + ch_offset);
                    double lfo_u = 0.5 * (1.0 + detail::d_sin(voice_phase));
                    double d = detail::d_clamp(base_samples + depth_samples * lfo_u, 0.0, max_d);
                    double tap = views[c].read_fractional(d, true, dry);
                    double fb_tap = (d < 1.0) ? views[c].read_fractional(1.0, false, 0.0) : tap;
                    taps[v] = tap;
                    fb_taps[v] = fb_tap;
                    max_abs = std::max(max_abs, detail::d_abs(tap));
                    max_fb_abs = std::max(max_fb_abs, detail::d_abs(fb_tap));
                }

                double wet = average_taps(taps.data(), voices, inv_voices, max_abs);
                double fb_avg = average_taps(fb_taps.data(), voices, inv_voices, max_fb_abs);
                double write_sample = flush_denormal(dry + fb * fb_avg);
                views[c].push(write_sample);
                staged_out.vec[c * frames + f] = detail::convex_mix(dry, wet, mix);
            }
            phase = detail::advance_phase(phase, config_.rate_hz, sample_rate_hz_);
        }

        for (std::size_t c = 0u; c < channels_; ++c) {
            lines_[c].commit_staged(views[c].staged, frames);
            std::memcpy(channels[c], staged_out.vec.data() + c * frames, frames * sizeof(double));
        }
        lfo_phase_ = phase;
    }

    static std::size_t validate_chorus_config(double sr, const ChorusConfig& cfg) {
        if (cfg.voices == 0u) {
            detail::fail(Error::ZeroDimension, "voices", "voices must be >= 1");
        }
        if (cfg.voices > MAX_VOICES) {
            detail::fail(Error::LimitExceeded, "MAX_VOICES", "MAX_VOICES exceeded");
        }
        validate_range("rate_hz", cfg.rate_hz, 0.0, MAX_LFO_RATE_HZ);
        validate_range("base_delay_ms", cfg.base_delay_ms, 0.0, MAX_CHORUS_BASE_DELAY_MS);
        validate_range("depth_ms", cfg.depth_ms, 0.0, MAX_MOD_DEPTH_MS);
        validate_range("phase_spread", cfg.phase_spread, 0.0, 1.0);
        validate_feedback("feedback", cfg.feedback);
        validate_range("mix", cfg.mix, 0.0, 1.0);

        double total_s = (cfg.base_delay_ms + cfg.depth_ms) * 0.001;
        return std::max<std::size_t>(
            seconds_to_samples_checked("chorus_delay_seconds", total_s, sr), 2u);
    }

    static double average_taps(const double* taps, std::size_t count,
                               double inv_count, double max_abs) {
        double acc = 0.0;
        if (max_abs > 1.0e290) {
            for (std::size_t v = 0u; v < count; ++v) acc += taps[v] * inv_count;
        } else {
            for (std::size_t v = 0u; v < count; ++v) acc += taps[v];
            acc *= inv_count;
        }
        return flush_denormal(acc);
    }

    double sample_rate_hz_;
    std::size_t channels_;
    ChorusConfig config_;
    std::vector<detail::RingDelayLine> lines_;
    double lfo_phase_ = 0.0;
};

// ================================================================== //
// 3. Through-Zero Flanger                                            //
// ================================================================== //

struct ThroughZeroFlangerConfig {
    double center_delay_ms = 3.0;
    double depth_ms = 2.5;
    double rate_hz = 0.35;
    double feedback = 0.25;
    double phase_spread = 0.25;
    bool invert = true;
    double mix = 0.7;

    bool operator==(const ThroughZeroFlangerConfig& o) const noexcept {
        return center_delay_ms == o.center_delay_ms && depth_ms == o.depth_ms &&
               rate_hz == o.rate_hz && feedback == o.feedback &&
               phase_spread == o.phase_spread && invert == o.invert && mix == o.mix;
    }
    bool operator!=(const ThroughZeroFlangerConfig& o) const noexcept { return !(*this == o); }
};

class ThroughZeroFlanger {
public:
    ThroughZeroFlanger(double sample_rate_hz, std::size_t channels,
                       const ThroughZeroFlangerConfig& config = {})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channels_(validate_channels(channels)),
          config_(config) {
        std::size_t max_delay = validate_flanger_config(sample_rate_hz_, config_);
        ref_lines_.reserve(channels_);
        mod_lines_.reserve(channels_);
        for (std::size_t c = 0u; c < channels_; ++c) {
            ref_lines_.emplace_back(max_delay);
            mod_lines_.emplace_back(max_delay);
        }
    }

    ThroughZeroFlanger(const ThroughZeroFlanger&) = default;
    ThroughZeroFlanger& operator=(const ThroughZeroFlanger&) = default;
    ThroughZeroFlanger(ThroughZeroFlanger&&) noexcept = default;
    ThroughZeroFlanger& operator=(ThroughZeroFlanger&&) noexcept = default;
    ~ThroughZeroFlanger() { lfo_phase_ = 0.0; }

    bool operator==(const ThroughZeroFlanger& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               channels_ == o.channels_ &&
               config_ == o.config_ &&
               ref_lines_ == o.ref_lines_ &&
               mod_lines_ == o.mod_lines_ &&
               lfo_phase_ == o.lfo_phase_;
    }
    bool operator!=(const ThroughZeroFlanger& o) const noexcept { return !(*this == o); }

    void reset() noexcept {
        for (auto& l : ref_lines_) l.reset();
        for (auto& l : mod_lines_) l.reset();
        lfo_phase_ = 0.0;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    ThroughZeroFlangerConfig config() const noexcept { return config_; }

    double current_relative_delay_samples(std::size_t channel) const {
        if (channel >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel", "channel index out of bounds");
        }
        double ch_phase = channel_phase(lfo_phase_, channel);
        double depth_samples = config_.depth_ms * 0.001 * sample_rate_hz_;
        return flush_denormal(depth_samples * detail::d_sin(ch_phase));
    }

    void process_block(double* const* channels, std::size_t num_channels, std::size_t num_frames) {
        std::size_t frames = detail::validate_block_ptrs(channels, num_channels, channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels, frames);
    }

    void process_block(const std::vector<double*>& channels, std::size_t num_frames) {
        if (channels.size() != channels_) {
            detail::fail(Error::ShapeMismatch, "channels", "unexpected channel count");
        }
        std::size_t frames = detail::validate_block_ptrs(channels.data(), channels.size(),
                                                         channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels.data(), frames);
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        std::array<double*, MAX_CHANNELS> ptrs{};
        std::size_t frames = detail::validate_block_vecs(channels, channels_, ptrs);
        if (frames == 0u) return;
        process_block_impl(ptrs.data(), frames);
    }

private:
    double channel_phase(double base_phase, std::size_t channel) const noexcept {
        if (channels_ > 1u) {
            return base_phase + config_.phase_spread * detail::TFX_TWO_PI *
                   static_cast<double>(channel) / static_cast<double>(channels_);
        }
        return base_phase;
    }

    void process_block_impl(double* const* channels, std::size_t frames) {
        std::size_t total_samples = 0u;
        if (!detail::checked_mul(channels_, frames, total_samples)) {
            detail::fail(Error::CheckedOverflow, "frames", "staging buffer overflow");
        }
        detail::ScopedZeroVec staged_ref(total_samples);
        detail::ScopedZeroVec staged_mod(total_samples);
        detail::ScopedZeroVec staged_out(total_samples);
        std::array<detail::StagedDelayView, MAX_CHANNELS> ref_views{};
        std::array<detail::StagedDelayView, MAX_CHANNELS> mod_views{};

        for (std::size_t c = 0u; c < channels_; ++c) {
            ref_views[c].base = &ref_lines_[c];
            ref_views[c].staged = staged_ref.vec.data() + c * frames;
            ref_views[c].staged_cap = frames;

            mod_views[c].base = &mod_lines_[c];
            mod_views[c].staged = staged_mod.vec.data() + c * frames;
            mod_views[c].staged_cap = frames;
        }

        double phase = lfo_phase_;
        double d_ref = config_.center_delay_ms * 0.001 * sample_rate_hz_;
        double depth_samples = config_.depth_ms * 0.001 * sample_rate_hz_;
        double max_d = static_cast<double>(mod_lines_[0].max_delay_samples());
        double fb = config_.feedback;
        double mix = config_.mix;
        double sign = config_.invert ? -1.0 : 1.0;

        for (std::size_t f = 0u; f < frames; ++f) {
            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                double ch_phase = channel_phase(phase, c);
                double d_mod = detail::d_clamp(d_ref + depth_samples * detail::d_sin(ch_phase),
                                               0.0, max_d);
                double ref_tap = ref_views[c].read_fractional(d_ref, true, dry);
                double mod_tap = mod_views[c].read_fractional(d_mod, true, dry);
                double mod_fb_tap = (d_mod < 1.0)
                    ? mod_views[c].read_fractional(1.0, false, 0.0) : mod_tap;

                ref_views[c].push(dry);
                double mod_write = flush_denormal(dry + fb * mod_fb_tap);
                mod_views[c].push(mod_write);

                double wet = detail::convex_mix(ref_tap, sign * mod_tap, 0.5);
                staged_out.vec[c * frames + f] = detail::convex_mix(dry, wet, mix);
            }
            phase = detail::advance_phase(phase, config_.rate_hz, sample_rate_hz_);
        }

        for (std::size_t c = 0u; c < channels_; ++c) {
            ref_lines_[c].commit_staged(ref_views[c].staged, frames);
            mod_lines_[c].commit_staged(mod_views[c].staged, frames);
            std::memcpy(channels[c], staged_out.vec.data() + c * frames, frames * sizeof(double));
        }
        lfo_phase_ = phase;
    }

    static std::size_t validate_flanger_config(double sr, const ThroughZeroFlangerConfig& cfg) {
        validate_range("center_delay_ms", cfg.center_delay_ms, 0.0, MAX_FLANGER_DELAY_MS);
        validate_range("depth_ms", cfg.depth_ms, 0.0, cfg.center_delay_ms);
        validate_range("rate_hz", cfg.rate_hz, 0.0, MAX_LFO_RATE_HZ);
        validate_feedback("feedback", cfg.feedback);
        validate_range("phase_spread", cfg.phase_spread, 0.0, 1.0);
        validate_range("mix", cfg.mix, 0.0, 1.0);

        double total_s = (cfg.center_delay_ms + cfg.depth_ms) * 0.001;
        return std::max<std::size_t>(
            seconds_to_samples_checked("flanger_delay_seconds", total_s, sr), 2u);
    }

    double sample_rate_hz_;
    std::size_t channels_;
    ThroughZeroFlangerConfig config_;
    std::vector<detail::RingDelayLine> ref_lines_;
    std::vector<detail::RingDelayLine> mod_lines_;
    double lfo_phase_ = 0.0;
};

// ================================================================== //
// 4. All-Pass Phaser                                                 //
// ================================================================== //

struct PhaserConfig {
    std::size_t stages = 6u;
    double min_freq_hz = 250.0;
    double max_freq_hz = 2400.0;
    double rate_hz = 0.5;
    double feedback = 0.5;
    double phase_spread = 0.25;
    double mix = 0.5;

    bool operator==(const PhaserConfig& o) const noexcept {
        return stages == o.stages && min_freq_hz == o.min_freq_hz &&
               max_freq_hz == o.max_freq_hz && rate_hz == o.rate_hz &&
               feedback == o.feedback && phase_spread == o.phase_spread && mix == o.mix;
    }
    bool operator!=(const PhaserConfig& o) const noexcept { return !(*this == o); }
};

class Phaser {
public:
    Phaser(double sample_rate_hz, std::size_t channels, const PhaserConfig& config = {})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channels_(validate_channels(channels)),
          config_(config) {
        validate_phaser_config(sample_rate_hz_, config_);
        state_.resize(channels_);
    }

    Phaser(const Phaser&) = default;
    Phaser& operator=(const Phaser&) = default;
    Phaser(Phaser&&) noexcept = default;
    Phaser& operator=(Phaser&&) noexcept = default;
    ~Phaser() {
        if (!state_.empty()) {
            detail::secure_zero_bytes(state_.data(), state_.size() * sizeof(ChannelState));
        }
        lfo_phase_ = 0.0;
    }

    bool operator==(const Phaser& o) const noexcept {
        if (sample_rate_hz_ != o.sample_rate_hz_ || channels_ != o.channels_ ||
            config_ != o.config_ || lfo_phase_ != o.lfo_phase_ ||
            state_.size() != o.state_.size()) {
            return false;
        }
        for (std::size_t c = 0u; c < state_.size(); ++c) {
            if (state_[c].prev_out != o.state_[c].prev_out) return false;
            for (std::size_t s = 0u; s < config_.stages; ++s) {
                if (state_[c].stages[s] != o.state_[c].stages[s]) return false;
            }
        }
        return true;
    }
    bool operator!=(const Phaser& o) const noexcept { return !(*this == o); }

    void reset() noexcept {
        for (auto& st : state_) {
            st.stages.fill(0.0);
            st.prev_out = 0.0;
        }
        lfo_phase_ = 0.0;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    PhaserConfig config() const noexcept { return config_; }

    void process_block(double* const* channels, std::size_t num_channels, std::size_t num_frames) {
        std::size_t frames = detail::validate_block_ptrs(channels, num_channels, channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels, frames);
    }

    void process_block(const std::vector<double*>& channels, std::size_t num_frames) {
        if (channels.size() != channels_) {
            detail::fail(Error::ShapeMismatch, "channels", "unexpected channel count");
        }
        std::size_t frames = detail::validate_block_ptrs(channels.data(), channels.size(),
                                                         channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels.data(), frames);
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        std::array<double*, MAX_CHANNELS> ptrs{};
        std::size_t frames = detail::validate_block_vecs(channels, channels_, ptrs);
        if (frames == 0u) return;
        process_block_impl(ptrs.data(), frames);
    }

private:
    struct ChannelState {
        std::array<double, MAX_STAGES> stages{};
        double prev_out = 0.0;
    };

    void process_block_impl(double* const* channels, std::size_t frames) {
        std::size_t total_samples = 0u;
        if (!detail::checked_mul(channels_, frames, total_samples)) {
            detail::fail(Error::CheckedOverflow, "frames", "staging buffer overflow");
        }
        detail::ScopedZeroVec staged_out(total_samples);
        std::array<ChannelState, MAX_CHANNELS> next_state{};
        for (std::size_t c = 0u; c < channels_; ++c) {
            next_state[c] = state_[c];
        }

        double phase = lfo_phase_;
        double min_hz = config_.min_freq_hz;
        double ratio = config_.max_freq_hz / min_hz;
        double fb = config_.feedback;
        double mix = config_.mix;
        std::size_t stages = config_.stages;

        for (std::size_t f = 0u; f < frames; ++f) {
            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                double ch_phase = (channels_ > 1u)
                    ? (phase + config_.phase_spread * detail::TFX_TWO_PI *
                               static_cast<double>(c) / static_cast<double>(channels_))
                    : phase;
                double lfo_u = 0.5 * (1.0 + detail::d_sin(ch_phase));
                double fc = min_hz * detail::d_pow_pos(ratio, lfo_u);
                double t = detail::d_tan(detail::TFX_PI * fc / sample_rate_hz_);
                double a = (t - 1.0) / (t + 1.0);

                double sig = flush_denormal(dry + fb * next_state[c].prev_out);
                for (std::size_t s = 0u; s < stages; ++s) {
                    double y = flush_denormal(a * sig + next_state[c].stages[s]);
                    next_state[c].stages[s] = flush_denormal(sig - a * y);
                    sig = y;
                }
                next_state[c].prev_out = sig;
                staged_out.vec[c * frames + f] = detail::convex_mix(dry, sig, mix);
            }
            phase = detail::advance_phase(phase, config_.rate_hz, sample_rate_hz_);
        }

        for (std::size_t c = 0u; c < channels_; ++c) {
            std::memcpy(channels[c], staged_out.vec.data() + c * frames, frames * sizeof(double));
            state_[c] = next_state[c];
        }
        lfo_phase_ = phase;
    }

    static void validate_phaser_config(double sr, const PhaserConfig& cfg) {
        if (cfg.stages == 0u) {
            detail::fail(Error::ZeroDimension, "stages", "stages must be >= 1");
        }
        if (cfg.stages > MAX_STAGES) {
            detail::fail(Error::LimitExceeded, "MAX_STAGES", "MAX_STAGES exceeded");
        }
        double min_hz = validate_nyquist_freq("min_freq_hz", cfg.min_freq_hz, sr);
        double max_hz = validate_nyquist_freq("max_freq_hz", cfg.max_freq_hz, sr);
        if (min_hz > max_hz) {
            detail::fail(Error::OutOfRange, "min_freq_hz", "min_freq_hz > max_freq_hz");
        }
        validate_range("rate_hz", cfg.rate_hz, 0.0, MAX_LFO_RATE_HZ);
        validate_feedback("feedback", cfg.feedback);
        validate_range("phase_spread", cfg.phase_spread, 0.0, 1.0);
        validate_range("mix", cfg.mix, 0.0, 1.0);
    }

    double sample_rate_hz_;
    std::size_t channels_;
    PhaserConfig config_;
    std::vector<ChannelState> state_;
    double lfo_phase_ = 0.0;
};

// ================================================================== //
// 5. 8-Channel Unitary FDN Reverb                                    //
// ================================================================== //

enum class FdnMatrix {
    Hadamard = 0,
    Householder = 1
};

struct FdnReverbConfig {
    FdnMatrix matrix = FdnMatrix::Hadamard;
    double rt60_seconds = 1.8;
    double room_size = 1.0;
    std::optional<double> damping_hz = std::nullopt;
    double pre_delay_ms = 12.0;
    double mix = 0.25;

    bool operator==(const FdnReverbConfig& o) const noexcept {
        return matrix == o.matrix && rt60_seconds == o.rt60_seconds &&
               room_size == o.room_size && damping_hz == o.damping_hz &&
               pre_delay_ms == o.pre_delay_ms && mix == o.mix;
    }
    bool operator!=(const FdnReverbConfig& o) const noexcept { return !(*this == o); }
};

class FdnReverb {
public:
    FdnReverb(double sample_rate_hz, std::size_t channels, const FdnReverbConfig& config = {})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channels_(validate_channels(channels)),
          config_(config) {
        auto [damping_hz, pre_cap] = validate_reverb_config(sample_rate_hz_, config_);
        delay_lengths_ = compute_prime_delay_lengths(sample_rate_hz_, config_.room_size);
        tank_lines_.reserve(FDN_CHANNELS);
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            std::size_t d = delay_lengths_[i];
            double exp_arg = -3.0 * static_cast<double>(d) /
                             (sample_rate_hz_ * config_.rt60_seconds);
            double g_raw = std::min(detail::d_exp(exp_arg * detail::TFX_LN10), 0.999999);
            line_gains_[i] = (g_raw < SUBNORMAL_THRESHOLD) ? 0.0 : g_raw;
            tank_lines_.emplace_back(d);
        }
        pre_delay_lines_.reserve(channels_);
        for (std::size_t c = 0u; c < channels_; ++c) {
            pre_delay_lines_.emplace_back(pre_cap);
        }
        damping_alpha_ = detail::lowpass_pole(damping_hz, sample_rate_hz_);
        pre_delay_samples_ = (config_.pre_delay_ms == 0.0 ? 0.0 : config_.pre_delay_ms) *
                             0.001 * sample_rate_hz_;
    }

    FdnReverb(const FdnReverb&) = default;
    FdnReverb& operator=(const FdnReverb&) = default;
    FdnReverb(FdnReverb&&) noexcept = default;
    FdnReverb& operator=(FdnReverb&&) noexcept = default;
    ~FdnReverb() {
        detail::secure_zero_bytes(lp_state_.data(), lp_state_.size() * sizeof(double));
    }

    bool operator==(const FdnReverb& o) const noexcept {
        return sample_rate_hz_ == o.sample_rate_hz_ &&
               channels_ == o.channels_ &&
               config_ == o.config_ &&
               delay_lengths_ == o.delay_lengths_ &&
               line_gains_ == o.line_gains_ &&
               damping_alpha_ == o.damping_alpha_ &&
               pre_delay_samples_ == o.pre_delay_samples_ &&
               pre_delay_lines_ == o.pre_delay_lines_ &&
               tank_lines_ == o.tank_lines_ &&
               lp_state_ == o.lp_state_;
    }
    bool operator!=(const FdnReverb& o) const noexcept { return !(*this == o); }

    void reset() noexcept {
        for (auto& l : pre_delay_lines_) l.reset();
        for (auto& l : tank_lines_) l.reset();
        lp_state_.fill(0.0);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    FdnReverbConfig config() const noexcept { return config_; }
    std::array<std::size_t, FDN_CHANNELS> delay_lengths() const noexcept { return delay_lengths_; }
    std::array<double, FDN_CHANNELS> line_gains() const noexcept { return line_gains_; }

    double tank_energy() const noexcept {
        double lp_weight = (damping_alpha_ < 1.0) ? (damping_alpha_ / (1.0 - damping_alpha_)) : 0.0;
        double total = 0.0;
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            total += tank_lines_[i].active_energy_sq(delay_lengths_[i]);
            double lp = lp_state_[i];
            if (lp_weight > 0.0 && lp != 0.0) {
                total += lp_weight * (lp * lp);
            }
        }
        return detail::finalize_energy_sq(total);
    }

    void process_block(double* const* channels, std::size_t num_channels, std::size_t num_frames) {
        std::size_t frames = detail::validate_block_ptrs(channels, num_channels, channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels, frames);
    }

    void process_block(const std::vector<double*>& channels, std::size_t num_frames) {
        if (channels.size() != channels_) {
            detail::fail(Error::ShapeMismatch, "channels", "unexpected channel count");
        }
        std::size_t frames = detail::validate_block_ptrs(channels.data(), channels.size(),
                                                         channels_, num_frames);
        if (frames == 0u) return;
        process_block_impl(channels.data(), frames);
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        std::array<double*, MAX_CHANNELS> ptrs{};
        std::size_t frames = detail::validate_block_vecs(channels, channels_, ptrs);
        if (frames == 0u) return;
        process_block_impl(ptrs.data(), frames);
    }

private:
    void process_block_impl(double* const* channels, std::size_t frames) {
        std::size_t total_ch_samples = 0u;
        std::size_t total_tank_samples = 0u;
        if (!detail::checked_mul(channels_, frames, total_ch_samples) ||
            !detail::checked_mul(FDN_CHANNELS, frames, total_tank_samples)) {
            detail::fail(Error::CheckedOverflow, "frames", "staging buffer overflow");
        }

        detail::ScopedZeroVec staged_pre(total_ch_samples);
        detail::ScopedZeroVec staged_tank(total_tank_samples);
        detail::ScopedZeroVec staged_out(total_ch_samples);
        std::array<detail::StagedDelayView, MAX_CHANNELS> pre_views{};
        std::array<detail::StagedDelayView, FDN_CHANNELS> tank_views{};
        std::array<double, FDN_CHANNELS> next_lp = lp_state_;

        for (std::size_t c = 0u; c < channels_; ++c) {
            pre_views[c].base = &pre_delay_lines_[c];
            pre_views[c].staged = staged_pre.vec.data() + c * frames;
            pre_views[c].staged_cap = frames;
        }
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            tank_views[i].base = &tank_lines_[i];
            tank_views[i].staged = staged_tank.vec.data() + i * frames;
            tank_views[i].staged_cap = frames;
        }

        double a = damping_alpha_;
        double one_minus_a = 1.0 - a;
        double mix = config_.mix;
        double inv_sqrt_ch = 1.0 / detail::d_sqrt(static_cast<double>(channels_));

        for (std::size_t f = 0u; f < frames; ++f) {
            std::array<double, FDN_CHANNELS> inject{};
            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                double delayed_in = pre_views[c].read_fractional(pre_delay_samples_, true, dry);
                pre_views[c].push(dry);
                double spread = delayed_in * inv_sqrt_ch;
                for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
                    double sign = (((i >> (c % 3u)) & 1u) == 0u) ? 1.0 : -1.0;
                    inject[i] += sign * spread * detail::TFX_INV_SQRT8;
                }
            }

            std::array<double, FDN_CHANNELS> damped{};
            for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
                double x_i = tank_views[i].read_int(delay_lengths_[i]);
                double w_i = line_gains_[i] * x_i;
                double y_i = flush_denormal(one_minus_a * w_i + a * next_lp[i]);
                next_lp[i] = y_i;
                damped[i] = y_i;
            }

            std::array<double, FDN_CHANNELS> scattered =
                apply_unitary_matrix(config_.matrix, damped);

            for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
                tank_views[i].push(inject[i] + scattered[i]);
            }

            for (std::size_t c = 0u; c < channels_; ++c) {
                double dry = channels[c][f];
                double wet = tap_channel_output(damped, c);
                staged_out.vec[c * frames + f] = detail::convex_mix(dry, wet, mix);
            }
        }

        for (std::size_t c = 0u; c < channels_; ++c) {
            pre_delay_lines_[c].commit_staged(pre_views[c].staged, frames);
            std::memcpy(channels[c], staged_out.vec.data() + c * frames, frames * sizeof(double));
        }
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            tank_lines_[i].commit_staged(tank_views[i].staged, frames);
        }
        lp_state_ = next_lp;
    }

    static std::pair<double, std::size_t> validate_reverb_config(double sr,
                                                                 const FdnReverbConfig& cfg) {
        if (cfg.matrix != FdnMatrix::Hadamard && cfg.matrix != FdnMatrix::Householder) {
            detail::fail(Error::OutOfRange, "matrix", "invalid FdnMatrix enum");
        }
        validate_positive_bounded("rt60_seconds", cfg.rt60_seconds,
                                  MIN_RT60_SECONDS, MAX_RT60_SECONDS);
        validate_range("room_size", cfg.room_size, MIN_ROOM_SIZE, MAX_ROOM_SIZE);
        double damping_hz = cfg.damping_hz.has_value()
            ? validate_nyquist_freq("damping_hz", *cfg.damping_hz, sr)
            : std::min(0.35 * sr, 6000.0);
        validate_range("pre_delay_ms", cfg.pre_delay_ms, 0.0, MAX_PRE_DELAY_MS);
        validate_range("mix", cfg.mix, 0.0, 1.0);
        std::size_t pre_cap = std::max<std::size_t>(
            seconds_to_samples_checked("pre_delay_ms", cfg.pre_delay_ms * 0.001, sr), 2u);
        return {damping_hz, pre_cap};
    }

    static bool is_prime(std::size_t n) noexcept {
        if (n < 2u) return false;
        if (n == 2u || n == 3u) return true;
        if ((n % 2u) == 0u || (n % 3u) == 0u) return false;
        std::size_t d = 5u;
        while (d <= n / d) {
            if ((n % d) == 0u || (n % (d + 2u)) == 0u) return false;
            d += 6u;
        }
        return true;
    }

    static std::size_t next_prime(std::size_t n) noexcept {
        if (n <= 2u) return 2u;
        if ((n % 2u) == 0u) ++n;
        while (!is_prime(n)) n += 2u;
        return n;
    }

    static std::array<std::size_t, FDN_CHANNELS> compute_prime_delay_lengths(double sr,
                                                                             double room_size) noexcept {
        constexpr std::array<std::size_t, FDN_CHANNELS> REF_PRIMES_48K = {
            1103u, 1327u, 1559u, 1801u, 2089u, 2411u, 2777u, 3187u
        };
        double scale = (sr / 48000.0) * room_size;
        std::array<std::size_t, FDN_CHANNELS> out{};
        std::size_t min_next = 2u;
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            std::size_t scaled = static_cast<std::size_t>(
                detail::d_round(static_cast<double>(REF_PRIMES_48K[i]) * scale));
            std::size_t candidate = next_prime(std::max(scaled, min_next));
            out[i] = candidate;
            min_next = candidate + 1u;
        }
        return out;
    }

    static std::array<double, FDN_CHANNELS> apply_unitary_matrix(
        FdnMatrix matrix, const std::array<double, FDN_CHANNELS>& x) {
        double max_abs = 0.0;
        for (double v : x) max_abs = std::max(max_abs, detail::d_abs(v));
        double scale = (max_abs > 1.0e290) ? 0.125 : 1.0;
        std::array<double, FDN_CHANNELS> work{};
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) work[i] = x[i] * scale;

        if (matrix == FdnMatrix::Hadamard) {
            std::size_t step = 1u;
            while (step < FDN_CHANNELS) {
                std::size_t i = 0u;
                while (i < FDN_CHANNELS) {
                    for (std::size_t j = i; j < i + step; ++j) {
                        double a = work[j];
                        double b = work[j + step];
                        work[j] = a + b;
                        work[j + step] = a - b;
                    }
                    i += step * 2u;
                }
                step *= 2u;
            }
            for (double& slot : work) slot *= detail::TFX_INV_SQRT8;
        } else {
            double sum = 0.0;
            for (double v : work) sum += v;
            double offset = 0.25 * sum;
            for (double& slot : work) slot -= offset;
        }

        std::array<double, FDN_CHANNELS> out{};
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            double rescaled = work[i];
            if (scale < 1.0) {
                double limit = DBL_MAX * scale;
                if (work[i] >= limit) {
                    rescaled = DBL_MAX;
                } else if (work[i] <= -limit) {
                    rescaled = -DBL_MAX;
                } else {
                    rescaled = work[i] / scale;
                }
            }
            out[i] = flush_denormal(rescaled);
        }
        return out;
    }

    static double tap_channel_output(const std::array<double, FDN_CHANNELS>& damped,
                                     std::size_t channel) {
        double max_abs = 0.0;
        for (double v : damped) max_abs = std::max(max_abs, detail::d_abs(v));
        double scale = (max_abs > 1.0e290) ? 0.125 : 1.0;
        double sum = 0.0;
        for (std::size_t i = 0u; i < FDN_CHANNELS; ++i) {
            unsigned int bit_a = static_cast<unsigned int>((i >> (channel % 3u)) & 1u);
            unsigned int bit_b = (channel >= 8u) ? static_cast<unsigned int>((i >> 2u) & 1u) : 0u;
            double sign = ((bit_a ^ bit_b) == 0u) ? 1.0 : -1.0;
            sum += sign * (damped[i] * scale) * detail::TFX_INV_SQRT8;
        }
        double out = sum;
        if (scale < 1.0) {
            double limit = DBL_MAX * scale;
            if (sum >= limit) {
                out = DBL_MAX;
            } else if (sum <= -limit) {
                out = -DBL_MAX;
            } else {
                out = sum / scale;
            }
        }
        return flush_denormal(out);
    }

    double sample_rate_hz_;
    std::size_t channels_;
    FdnReverbConfig config_;
    std::array<std::size_t, FDN_CHANNELS> delay_lengths_{};
    std::array<double, FDN_CHANNELS> line_gains_{};
    double damping_alpha_ = 0.0;
    double pre_delay_samples_ = 0.0;
    std::vector<detail::RingDelayLine> pre_delay_lines_;
    std::vector<detail::RingDelayLine> tank_lines_;
    std::array<double, FDN_CHANNELS> lp_state_{};
};

} // namespace daw_time_fx
} // namespace ca

#endif // CA_DAW_TIME_FX_HPP

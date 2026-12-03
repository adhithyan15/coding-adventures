// daw_mixer.hpp — DAW02 Studio Mixer, Acyclic Bus Routing, Automation & True-Peak Limiter
//                 (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm) in
// namespace `ca::daw_mixer`, matching the Rust `daw-mixer` (`DAW02`) contract
// and warrant.
//
// Hardened for Family-1 Memory Safety & Zero-CVE:
// - Direct <cfloat>, <cstddef>, <cstdint> includes; zero <cmath>, zero regex.
// - Bounds, enum domains, pointers, and capacities validated BEFORE element scans or FTZ.
// - Double-precision math with FTZ (`1.0e-30`) and `-0.0` -> `+0.0` canonicalization.
// - Safe narrowing (`<= FLT_MAX` before `double -> float`, clamped `int16_t` PCM, CWE-681).
// - Checked `std::size_t` arithmetic (CWE-190), zero-divisor guards (CWE-369).
// - Aliasing rejection (`this == &src`, `&input == &output`, overlapping raw spans).
// - Strictly iterative Kahn topological sort (CWE-674 / CWE-835) and atomic error paths.
// - Heap-allocated buffers keeping stack frames well under 16 KiB.
#ifndef CA_DAW_MIXER_HPP
#define CA_DAW_MIXER_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <exception>
#include <optional>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace daw_mixer {

// ============================================================================
// Defensive Resource Bounds & Thresholds (DAW02 / Zero-CVE)
// ============================================================================

inline constexpr std::size_t MAX_CHANNELS = 16u;
inline constexpr std::size_t MAX_BLOCK_FRAMES = 65536u;
inline constexpr double MAX_SAMPLE_RATE_HZ = 384000.0;
inline constexpr double MIN_SAMPLE_RATE_HZ = 1.0;
inline constexpr std::size_t MAX_BUSES = 32u;
inline constexpr std::size_t MAX_STRIPS = 128u;
inline constexpr std::size_t MAX_SENDS = 256u;
inline constexpr std::size_t MAX_AUTOMATION_POINTS = 65536u;
inline constexpr double MAX_AUTOMATION_SECONDS = 86400.0;
inline constexpr double MIN_GAIN_DB = -144.0;
inline constexpr double MAX_GAIN_DB = 24.0;
inline constexpr double MIN_GAIN_LINEAR = 0.0;
inline constexpr double MAX_GAIN_LINEAR = 16.0;
inline constexpr double MAX_LOOKAHEAD_SECONDS = 0.02;
inline constexpr double MIN_RELEASE_SECONDS = 0.001;
inline constexpr double MAX_RELEASE_SECONDS = 5.0;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;
inline constexpr float SUBNORMAL_THRESHOLD_F32 = 1.0e-20f;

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
    DimensionMismatch,
    NonMonotonicTime,
    CycleDetected,
    InvalidRouting,
    NonFiniteOutput,
    Aliasing,
    NullPointer
};

class MixerError : public std::exception {
public:
    explicit MixerError(Error code, const char* msg = "daw_mixer error",
                        const char* field = "") noexcept
        : code_(code), msg_(msg), field_(field) {}

    Error code() const noexcept { return code_; }
    const char* field() const noexcept { return field_; }
    const char* what() const noexcept override { return msg_; }

private:
    Error code_;
    const char* msg_;
    const char* field_;
};

// ============================================================================
// Pure ISO C++17 IEEE-754 Math & Hygiene Helpers (Zero <cmath> / -lm)
// ============================================================================

namespace detail {

inline constexpr double DM_PI = 3.14159265358979323846264338327950288;
inline constexpr double DM_TWO_PI = 6.28318530717958647692528676655900577;
inline constexpr double DM_HALF_PI = 1.57079632679489661923132169163975144;
inline constexpr double DM_FRAC_PI_4 = 0.78539816339744830961566084581987572;
inline constexpr double DM_FRAC_1_SQRT_2 = 0.70710678118654752440084436210484904;
inline constexpr double DM_SQRT_TWO = 1.41421356237309504880168872420969808;
inline constexpr double DM_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double DM_PIO2_1 = 1.57079632673412561417;
inline constexpr double DM_PIO2_2 = 6.07710050650619224932e-11;
inline constexpr double DM_PIO2_3 = 2.02226624879595063154e-21;
inline constexpr double DM_LN2 = 0.69314718055994530941723212145817657;
inline constexpr double DM_LN2_HI = 0.69314718036912381649;
inline constexpr double DM_LN2_LO = 1.90821492927058770002e-10;
inline constexpr double DM_INV_LN2 = 1.44269504088896340736;
inline constexpr double DM_LN10 = 2.30258509299404568401799145468436421;
inline constexpr double DM_INV_LN10 = 0.43429448190325182765112891891660508;
inline constexpr double DM_EXP_CURVE_K = 4.0;

[[noreturn]] inline void fail(Error e, const char* msg, const char* field = "") {
    throw MixerError(e, msg, field);
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline bool f_isfinite(float x) noexcept {
    return (x == x) && ((x - x) == 0.0f) && (x <= FLT_MAX) && (x >= -FLT_MAX);
}

inline double d_abs(double x) noexcept {
    if (x == 0.0) return 0.0;
    return x < 0.0 ? -x : x;
}

inline float f_abs(float x) noexcept {
    if (x == 0.0f) return 0.0f;
    return x < 0.0f ? -x : x;
}

inline double d_clamp(double x, double lo, double hi) noexcept {
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

inline double flush_denormal_unchecked(double x) noexcept {
    if (!d_isfinite(x) || x == 0.0 || d_abs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline float flush_denormal_f32_unchecked(float x) noexcept {
    if (!f_isfinite(x) || x == 0.0f || f_abs(x) < SUBNORMAL_THRESHOLD_F32) {
        return 0.0f;
    }
    return x;
}

inline bool checked_mul(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > SIZE_MAX / a) return false;
    out = a * b;
    return true;
}

inline bool checked_add(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (SIZE_MAX - a < b) return false;
    out = a + b;
    return true;
}

inline bool slices_overlap(const void* a, std::size_t a_bytes,
                           const void* b, std::size_t b_bytes) noexcept {
    if (a == nullptr || b == nullptr || a_bytes == 0u || b_bytes == 0u) {
        return false;
    }
    const std::uintptr_t pa = reinterpret_cast<std::uintptr_t>(a);
    const std::uintptr_t pb = reinterpret_cast<std::uintptr_t>(b);
    if (pa >= pb) {
        return (pa - pb) < b_bytes;
    }
    return (pb - pa) < a_bytes;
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
    static_assert(std::is_trivially_copyable<T>::value,
                  "secure_zero_vec requires trivially copyable element type");
    if (!v.empty()) {
        secure_zero_bytes(v.data(), v.size() * sizeof(T));
    }
}

inline double d_floor(double x) noexcept {
    constexpr double TWO_POW_52 = 4503599627370496.0;
    if (!d_isfinite(x) || d_abs(x) >= TWO_POW_52) return x;
    const std::int64_t i = static_cast<std::int64_t>(x);
    double d = static_cast<double>(i);
    if (d > x) d -= 1.0;
    return d == 0.0 ? 0.0 : d;
}

inline double d_round(double x) noexcept {
    constexpr double TWO_POW_52 = 4503599627370496.0;
    if (!d_isfinite(x) || d_abs(x) >= TWO_POW_52) return x;
    const double ax = d_abs(x);
    const double fl = d_floor(ax + 0.5);
    if (x < 0.0) return fl == 0.0 ? 0.0 : -fl;
    return fl;
}

inline double scale_pow2(double m, int k) noexcept {
    double res = m;
    while (k > 0) {
        const int step = k > 512 ? 512 : k;
        double factor = 1.0;
        for (int i = 0; i < step; ++i) factor *= 2.0;
        res *= factor;
        k -= step;
    }
    while (k < 0) {
        const int step = k < -512 ? 512 : -k;
        double factor = 1.0;
        for (int i = 0; i < step; ++i) factor *= 0.5;
        res *= factor;
        k += step;
    }
    return res;
}

inline double d_expm1(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 0.0;
    if (x < -40.0) return -1.0;
    if (x > 709.78) return DBL_MAX;
    if (d_abs(x) < 0.35) {
        double term = x;
        double sum = x;
        for (int n = 2; n <= 20; ++n) {
            term *= x / static_cast<double>(n);
            sum += term;
            if (d_abs(term) < 1.0e-18 * d_abs(sum)) break;
        }
        return sum;
    }
    const double kf = d_round(x * DM_INV_LN2);
    const int k = static_cast<int>(kf);
    const double r = (x - kf * DM_LN2_HI) - kf * DM_LN2_LO;
    double term = 1.0;
    double sum = 1.0;
    for (int n = 1; n <= 18; ++n) {
        term *= r / static_cast<double>(n);
        sum += term;
    }
    return scale_pow2(sum, k) - 1.0;
}

inline double d_exp(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 1.0;
    if (x < -745.0) return 0.0;
    if (x > 709.78) return DBL_MAX;
    return 1.0 + d_expm1(x);
}

inline double d_sqrt(double x) noexcept {
    if (!d_isfinite(x) || x <= 0.0) return 0.0;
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

inline double d_ln(double x) noexcept {
    if (!d_isfinite(x) || x <= 0.0) return 0.0;
    double m = x;
    int k = 0;
    while (m < DM_FRAC_1_SQRT_2) {
        m *= 2.0;
        --k;
    }
    while (m >= DM_SQRT_TWO) {
        m *= 0.5;
        ++k;
    }
    const double u = (m - 1.0) / (m + 1.0);
    const double u2 = u * u;
    double term = u;
    double sum = 0.0;
    for (int i = 0; i < 18; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    return 2.0 * sum + static_cast<double>(k) * DM_LN2;
}

inline double d_log10(double x) noexcept {
    return d_ln(x) * DM_INV_LN10;
}

inline double d_pow10(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 1.0;
    if (x > 308.25) return DBL_MAX;
    if (x < -323.0) return 0.0;
    return d_exp(x * DM_LN10);
}

inline void d_sincos(double x, double& sin_out, double& cos_out) noexcept {
    if (!d_isfinite(x) || x > 9.0e15 || x < -9.0e15) {
        sin_out = 0.0;
        cos_out = 1.0;
        return;
    }
    if (d_abs(x) > 1.0e12) {
        const std::int64_t turns = static_cast<std::int64_t>(x / DM_TWO_PI);
        x -= static_cast<double>(turns) * DM_TWO_PI;
    }
    const double kf = d_round(x * DM_INV_PIO2);
    std::int64_t k = static_cast<std::int64_t>(kf);
    double r = ((x - kf * DM_PIO2_1) - kf * DM_PIO2_2) - kf * DM_PIO2_3;
    if (r > DM_HALF_PI) {
        r -= DM_HALF_PI;
        k += 1;
    } else if (r < -DM_HALF_PI) {
        r += DM_HALF_PI;
        k -= 1;
    }
    const double r2 = r * r;
    double s_term = r;
    double s_sum = r;
    double c_term = 1.0;
    double c_sum = 1.0;
    for (int n = 1; n <= 11; ++n) {
        s_term *= -r2 / static_cast<double>((2 * n) * (2 * n + 1));
        s_sum += s_term;
        c_term *= -r2 / static_cast<double>((2 * n - 1) * (2 * n));
        c_sum += c_term;
    }
    switch (static_cast<unsigned int>(k & 3)) {
        case 0u: sin_out = s_sum; cos_out = c_sum; break;
        case 1u: sin_out = c_sum; cos_out = -s_sum; break;
        case 2u: sin_out = -s_sum; cos_out = -c_sum; break;
        default: sin_out = -c_sum; cos_out = s_sum; break;
    }
}

} // namespace detail

// ============================================================================
// Public Validators, FTZ & Safe Narrowing Utilities
// ============================================================================

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "non-finite output value");
    }
    return detail::flush_denormal_unchecked(x);
}

inline double validate_finite(const char* field, double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "non-finite floating-point input", field);
    }
    return detail::flush_denormal_unchecked(x);
}

inline double validate_sample_rate(double rate_hz) {
    if (!detail::d_isfinite(rate_hz)) {
        detail::fail(Error::NonFiniteInput, "non-finite sample_rate_hz", "sample_rate_hz");
    }
    if (rate_hz == 0.0) {
        detail::fail(Error::ZeroDivision, "sample_rate_hz must be non-zero", "sample_rate_hz");
    }
    if (rate_hz < MIN_SAMPLE_RATE_HZ || rate_hz > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::OutOfRange, "sample_rate_hz out of range", "sample_rate_hz");
    }
    return rate_hz;
}

inline std::size_t validate_channels(std::size_t channels) {
    if (channels == 0u) {
        detail::fail(Error::ZeroDimension, "channels must be > 0", "channels");
    }
    if (channels > MAX_CHANNELS) {
        detail::fail(Error::LimitExceeded, "channels exceeds MAX_CHANNELS", "MAX_CHANNELS");
    }
    return channels;
}

inline std::size_t validate_frames(std::size_t frames) {
    if (frames == 0u) {
        detail::fail(Error::ZeroDimension, "frames must be > 0", "frames");
    }
    if (frames > MAX_BLOCK_FRAMES) {
        detail::fail(Error::LimitExceeded, "frames exceeds MAX_BLOCK_FRAMES", "MAX_BLOCK_FRAMES");
    }
    return frames;
}

inline std::size_t checked_sample_count(std::size_t channels, std::size_t frames) {
    const std::size_t ch = validate_channels(channels);
    const std::size_t fr = validate_frames(frames);
    std::size_t total = 0u;
    if (!detail::checked_mul(ch, fr, total)) {
        detail::fail(Error::CheckedOverflow, "channels * frames overflow", "channels * frames");
    }
    return total;
}

inline double validate_gain_linear(double gain) {
    if (!detail::d_isfinite(gain)) {
        detail::fail(Error::NonFiniteInput, "non-finite gain_linear", "gain_linear");
    }
    if (gain < MIN_GAIN_LINEAR || gain > MAX_GAIN_LINEAR) {
        detail::fail(Error::OutOfRange, "gain_linear out of range", "gain_linear");
    }
    return detail::flush_denormal_unchecked(gain);
}

inline double validate_gain_db(double db) {
    if (!detail::d_isfinite(db)) {
        detail::fail(Error::NonFiniteInput, "non-finite gain_db", "gain_db");
    }
    if (db < MIN_GAIN_DB || db > MAX_GAIN_DB) {
        detail::fail(Error::OutOfRange, "gain_db out of range", "gain_db");
    }
    return detail::flush_denormal_unchecked(db);
}

inline double db_to_linear(double db) {
    const double d = validate_gain_db(db);
    const double lin = detail::d_pow10(d / 20.0);
    if (!detail::d_isfinite(lin)) {
        detail::fail(Error::NonFiniteOutput, "db_to_linear produced non-finite output");
    }
    return detail::flush_denormal_unchecked(lin);
}

inline double linear_to_db(double gain) {
    const double g = validate_gain_linear(gain);
    if (g == 0.0) {
        detail::fail(Error::ZeroDivision, "linear_to_db(0.0) division by zero", "gain_linear");
    }
    const double db = 20.0 * detail::d_log10(g);
    if (!detail::d_isfinite(db)) {
        detail::fail(Error::NonFiniteOutput, "linear_to_db produced non-finite output");
    }
    return detail::flush_denormal_unchecked(db);
}

inline double validate_pan(double pan) {
    if (!detail::d_isfinite(pan)) {
        detail::fail(Error::NonFiniteInput, "non-finite pan", "pan");
    }
    if (pan < -1.0 || pan > 1.0) {
        detail::fail(Error::OutOfRange, "pan out of range", "pan");
    }
    return detail::flush_denormal_unchecked(pan);
}

inline float f64_to_f32_audio(double sample) {
    if (!detail::d_isfinite(sample)) {
        detail::fail(Error::NonFiniteInput, "non-finite audio sample", "sample");
    }
    const double clamped = detail::d_clamp(detail::flush_denormal_unchecked(sample), -1.0, 1.0);
    return detail::flush_denormal_f32_unchecked(static_cast<float>(clamped));
}

inline float f64_to_f32_finite(double sample) {
    if (!detail::d_isfinite(sample)) {
        detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
    }
    const double max_f32 = static_cast<double>(FLT_MAX);
    const double clamped = detail::d_clamp(detail::flush_denormal_unchecked(sample), -max_f32, max_f32);
    return detail::flush_denormal_f32_unchecked(static_cast<float>(clamped));
}

inline std::int16_t f64_to_i16_pcm(double sample) {
    if (!detail::d_isfinite(sample)) {
        detail::fail(Error::NonFiniteInput, "non-finite audio sample", "sample");
    }
    const double clamped = detail::d_clamp(detail::flush_denormal_unchecked(sample), -1.0, 1.0);
    const double scaled = (clamped >= 0.0)
        ? detail::d_clamp(detail::d_round(clamped * 32767.0), 0.0, 32767.0)
        : detail::d_clamp(detail::d_round(clamped * 32768.0), -32768.0, 0.0);
    return static_cast<std::int16_t>(scaled);
}

// ============================================================================
// AudioBlock (Planar Channel-Major Double Buffer)
// ============================================================================

class AudioBlock {
public:
    AudioBlock(const AudioBlock&) = default;
    AudioBlock& operator=(const AudioBlock&) = default;
    AudioBlock(AudioBlock&&) noexcept = default;
    AudioBlock& operator=(AudioBlock&&) noexcept = default;
    ~AudioBlock() noexcept {
        detail::secure_zero_vec(samples_);
    }

    static AudioBlock create(std::size_t channels, std::size_t frames, double sample_rate_hz) {
        const std::size_t total = checked_sample_count(channels, frames);
        const double sr = validate_sample_rate(sample_rate_hz);
        return AudioBlock(channels, frames, sr, std::vector<double>(total, 0.0));
    }

    static AudioBlock from_channels(double sample_rate_hz,
                                    const std::vector<std::vector<double>>& channel_data) {
        const std::size_t channels = channel_data.size();
        const std::size_t frames = channels > 0u ? channel_data[0].size() : 0u;
        const std::size_t total = checked_sample_count(channels, frames);
        const double sr = validate_sample_rate(sample_rate_hz);

        for (std::size_t ch = 0u; ch < channels; ++ch) {
            if (channel_data[ch].size() != frames) {
                detail::fail(Error::DimensionMismatch, "channel frame count mismatch");
            }
            for (double s : channel_data[ch]) {
                if (!detail::d_isfinite(s)) {
                    detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
                }
            }
        }

        std::vector<double> samples;
        samples.reserve(total);
        for (std::size_t ch = 0u; ch < channels; ++ch) {
            for (double s : channel_data[ch]) {
                samples.push_back(detail::flush_denormal_unchecked(s));
            }
        }
        return AudioBlock(channels, frames, sr, std::move(samples));
    }

    static AudioBlock from_interleaved_f64(std::size_t channels, std::size_t frames,
                                           double sample_rate_hz,
                                           const double* interleaved,
                                           std::size_t interleaved_len) {
        const std::size_t total = checked_sample_count(channels, frames);
        const double sr = validate_sample_rate(sample_rate_hz);
        if (interleaved == nullptr) {
            detail::fail(Error::NullPointer, "null interleaved buffer", "interleaved");
        }
        if (interleaved_len != total) {
            detail::fail(Error::DimensionMismatch, "interleaved_len mismatch");
        }
        for (std::size_t i = 0u; i < total; ++i) {
            if (!detail::d_isfinite(interleaved[i])) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
        }
        std::vector<double> samples(total, 0.0);
        for (std::size_t f = 0u; f < frames; ++f) {
            const std::size_t base = f * channels;
            for (std::size_t ch = 0u; ch < channels; ++ch) {
                samples[ch * frames + f] = detail::flush_denormal_unchecked(interleaved[base + ch]);
            }
        }
        return AudioBlock(channels, frames, sr, std::move(samples));
    }

    static AudioBlock from_interleaved_f64(std::size_t channels, std::size_t frames,
                                           double sample_rate_hz,
                                           const std::vector<double>& interleaved) {
        return from_interleaved_f64(channels, frames, sample_rate_hz,
                                    interleaved.data(), interleaved.size());
    }

    static AudioBlock from_interleaved_f32(std::size_t channels, std::size_t frames,
                                           double sample_rate_hz,
                                           const float* interleaved,
                                           std::size_t interleaved_len) {
        const std::size_t total = checked_sample_count(channels, frames);
        const double sr = validate_sample_rate(sample_rate_hz);
        if (interleaved == nullptr) {
            detail::fail(Error::NullPointer, "null interleaved buffer", "interleaved");
        }
        if (interleaved_len != total) {
            detail::fail(Error::DimensionMismatch, "interleaved_len mismatch");
        }
        for (std::size_t i = 0u; i < total; ++i) {
            if (!detail::f_isfinite(interleaved[i])) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
        }
        std::vector<double> samples(total, 0.0);
        for (std::size_t f = 0u; f < frames; ++f) {
            const std::size_t base = f * channels;
            for (std::size_t ch = 0u; ch < channels; ++ch) {
                samples[ch * frames + f] = detail::flush_denormal_unchecked(
                    static_cast<double>(interleaved[base + ch]));
            }
        }
        return AudioBlock(channels, frames, sr, std::move(samples));
    }

    static AudioBlock from_interleaved_f32(std::size_t channels, std::size_t frames,
                                           double sample_rate_hz,
                                           const std::vector<float>& interleaved) {
        return from_interleaved_f32(channels, frames, sample_rate_hz,
                                    interleaved.data(), interleaved.size());
    }

    std::size_t channels() const noexcept { return channels_; }
    std::size_t frames() const noexcept { return frames_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t sample_count() const noexcept { return samples_.size(); }
    const std::vector<double>& samples() const noexcept { return samples_; }
    std::vector<double>& samples_mut() noexcept { return samples_; }

    const double* channel_ptr(std::size_t ch) const {
        if (ch >= channels_) {
            detail::fail(Error::OutOfRange, "channel index out of range", "channel");
        }
        return &samples_[ch * frames_];
    }

    double* channel_mut_ptr(std::size_t ch) {
        if (ch >= channels_) {
            detail::fail(Error::OutOfRange, "channel index out of range", "channel");
        }
        return &samples_[ch * frames_];
    }

    void clear() noexcept {
        std::fill(samples_.begin(), samples_.end(), 0.0);
    }

    void sanitize() {
        for (double s : samples_) {
            if (!detail::d_isfinite(s)) {
                detail::fail(Error::NonFiniteOutput, "non-finite sample in block");
            }
        }
        for (double& s : samples_) {
            s = detail::flush_denormal_unchecked(s);
        }
    }

    void check_compatible(const AudioBlock& other) const {
        if (channels_ != other.channels_ || frames_ != other.frames_) {
            detail::fail(Error::DimensionMismatch, "block channel/frame mismatch");
        }
        if (detail::d_abs(sample_rate_hz_ - other.sample_rate_hz_) > DBL_EPSILON) {
            detail::fail(Error::DimensionMismatch, "block sample rate mismatch");
        }
    }

    void copy_from(const AudioBlock& src) {
        if (this == &src ||
            detail::slices_overlap(samples_.data(), samples_.size() * sizeof(double),
                                   src.samples_.data(), src.samples_.size() * sizeof(double))) {
            detail::fail(Error::Aliasing, "aliased AudioBlock in copy_from");
        }
        check_compatible(src);
        for (double s : src.samples_) {
            if (!detail::d_isfinite(s)) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
        }
        for (std::size_t i = 0u; i < src.samples_.size(); ++i) {
            samples_[i] = detail::flush_denormal_unchecked(src.samples_[i]);
        }
    }

    void accumulate_from(const AudioBlock& src, double gain) {
        if (this == &src ||
            detail::slices_overlap(samples_.data(), samples_.size() * sizeof(double),
                                   src.samples_.data(), src.samples_.size() * sizeof(double))) {
            detail::fail(Error::Aliasing, "aliased AudioBlock in accumulate_from");
        }
        check_compatible(src);
        const double g = validate_finite("gain", gain);
        for (std::size_t i = 0u; i < samples_.size(); ++i) {
            const double ds = samples_[i];
            const double ss = src.samples_[i];
            if (!detail::d_isfinite(ds) || !detail::d_isfinite(ss)) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
            const double sum = ds + ss * g;
            if (!detail::d_isfinite(sum)) {
                detail::fail(Error::NonFiniteOutput, "non-finite sum in accumulate_from");
            }
        }
        for (std::size_t i = 0u; i < samples_.size(); ++i) {
            samples_[i] = detail::flush_denormal_unchecked(samples_[i] + src.samples_[i] * g);
        }
    }

    void to_interleaved_f64(double* out, std::size_t out_len) const {
        if (out == nullptr) {
            detail::fail(Error::NullPointer, "null out buffer", "out");
        }
        if (out_len != samples_.size()) {
            detail::fail(Error::DimensionMismatch, "output buffer length mismatch");
        }
        if (detail::slices_overlap(samples_.data(), samples_.size() * sizeof(double),
                                   out, out_len * sizeof(double))) {
            detail::fail(Error::Aliasing, "aliased output buffer");
        }
        for (double s : samples_) {
            if (!detail::d_isfinite(s)) {
                detail::fail(Error::NonFiniteOutput, "non-finite sample in block");
            }
        }
        for (std::size_t f = 0u; f < frames_; ++f) {
            const std::size_t base = f * channels_;
            for (std::size_t ch = 0u; ch < channels_; ++ch) {
                out[base + ch] = detail::flush_denormal_unchecked(samples_[ch * frames_ + f]);
            }
        }
    }

    void to_interleaved_f64(std::vector<double>& out) const {
        to_interleaved_f64(out.data(), out.size());
    }

    void to_interleaved_f32(float* out, std::size_t out_len) const {
        if (out == nullptr) {
            detail::fail(Error::NullPointer, "null out buffer", "out");
        }
        if (out_len != samples_.size()) {
            detail::fail(Error::DimensionMismatch, "output buffer length mismatch");
        }
        if (detail::slices_overlap(samples_.data(), samples_.size() * sizeof(double),
                                   out, out_len * sizeof(float))) {
            detail::fail(Error::Aliasing, "aliased output buffer");
        }
        for (double s : samples_) {
            (void)f64_to_f32_audio(s);
        }
        for (std::size_t f = 0u; f < frames_; ++f) {
            const std::size_t base = f * channels_;
            for (std::size_t ch = 0u; ch < channels_; ++ch) {
                out[base + ch] = f64_to_f32_audio(samples_[ch * frames_ + f]);
            }
        }
    }

    void to_interleaved_f32(std::vector<float>& out) const {
        to_interleaved_f32(out.data(), out.size());
    }

    void to_interleaved_f32_finite(float* out, std::size_t out_len) const {
        if (out == nullptr) {
            detail::fail(Error::NullPointer, "null out buffer", "out");
        }
        if (out_len != samples_.size()) {
            detail::fail(Error::DimensionMismatch, "output buffer length mismatch");
        }
        if (detail::slices_overlap(samples_.data(), samples_.size() * sizeof(double),
                                   out, out_len * sizeof(float))) {
            detail::fail(Error::Aliasing, "aliased output buffer");
        }
        for (double s : samples_) {
            (void)f64_to_f32_finite(s);
        }
        for (std::size_t f = 0u; f < frames_; ++f) {
            const std::size_t base = f * channels_;
            for (std::size_t ch = 0u; ch < channels_; ++ch) {
                out[base + ch] = f64_to_f32_finite(samples_[ch * frames_ + f]);
            }
        }
    }

    void to_interleaved_f32_finite(std::vector<float>& out) const {
        to_interleaved_f32_finite(out.data(), out.size());
    }

    void to_interleaved_i16(std::int16_t* out, std::size_t out_len) const {
        if (out == nullptr) {
            detail::fail(Error::NullPointer, "null out buffer", "out");
        }
        if (out_len != samples_.size()) {
            detail::fail(Error::DimensionMismatch, "output buffer length mismatch");
        }
        if (detail::slices_overlap(samples_.data(), samples_.size() * sizeof(double),
                                   out, out_len * sizeof(std::int16_t))) {
            detail::fail(Error::Aliasing, "aliased output buffer");
        }
        for (double s : samples_) {
            (void)f64_to_i16_pcm(s);
        }
        for (std::size_t f = 0u; f < frames_; ++f) {
            const std::size_t base = f * channels_;
            for (std::size_t ch = 0u; ch < channels_; ++ch) {
                out[base + ch] = f64_to_i16_pcm(samples_[ch * frames_ + f]);
            }
        }
    }

    void to_interleaved_i16(std::vector<std::int16_t>& out) const {
        to_interleaved_i16(out.data(), out.size());
    }

    bool operator==(const AudioBlock& rhs) const noexcept {
        return channels_ == rhs.channels_ && frames_ == rhs.frames_ &&
               sample_rate_hz_ == rhs.sample_rate_hz_ && samples_ == rhs.samples_;
    }

    bool operator!=(const AudioBlock& rhs) const noexcept {
        return !(*this == rhs);
    }

private:
    AudioBlock(std::size_t channels, std::size_t frames, double sr, std::vector<double>&& samples)
        : channels_(channels), frames_(frames), sample_rate_hz_(sr), samples_(std::move(samples)) {}

    std::size_t channels_;
    std::size_t frames_;
    double sample_rate_hz_;
    std::vector<double> samples_;
};

// ============================================================================
// Panning, SoloMode, AuxSend & ChannelStrip
// ============================================================================

enum class SoloMode {
    Exclusive = 0,
    Multi = 1
};

inline bool is_valid_solo_mode(SoloMode m) noexcept {
    return m == SoloMode::Exclusive || m == SoloMode::Multi;
}

inline std::pair<double, double> constant_power_gains(double pan) {
    const double p = validate_pan(pan);
    if (p == -1.0) return {1.0, 0.0};
    if (p == 0.0) return {detail::DM_FRAC_1_SQRT_2, detail::DM_FRAC_1_SQRT_2};
    if (p == 1.0) return {0.0, 1.0};
    const double theta = (p + 1.0) * detail::DM_FRAC_PI_4;
    double s = 0.0;
    double c = 0.0;
    detail::d_sincos(theta, s, c);
    return {
        detail::flush_denormal_unchecked(detail::d_clamp(c, 0.0, 1.0)),
        detail::flush_denormal_unchecked(detail::d_clamp(s, 0.0, 1.0))
    };
}

inline double channel_pan_gain(std::pair<double, double> pan_gains,
                               std::size_t channel,
                               std::size_t total_channels) noexcept {
    if (total_channels <= 1u) return 1.0;
    if ((channel % 2u) == 0u) {
        if (channel + 1u == total_channels) return detail::DM_FRAC_1_SQRT_2;
        return pan_gains.first;
    }
    return pan_gains.second;
}

struct AuxSend {
    std::size_t bus_index = 0u;
    double level_linear = 0.0;
    bool pre_fader = false;

    static AuxSend create(std::size_t bus_index, double level_linear, bool pre_fader) {
        if (bus_index >= MAX_BUSES) {
            detail::fail(Error::InvalidRouting, "aux send bus_index >= MAX_BUSES");
        }
        const double level = validate_gain_linear(level_linear);
        return AuxSend{bus_index, level, pre_fader};
    }

    static AuxSend from_db(std::size_t bus_index, double level_db, bool pre_fader) {
        return create(bus_index, db_to_linear(level_db), pre_fader);
    }

    bool operator==(const AuxSend& rhs) const noexcept {
        return bus_index == rhs.bus_index && level_linear == rhs.level_linear &&
               pre_fader == rhs.pre_fader;
    }
};

class ChannelStrip {
public:
    ChannelStrip() = default;
    ChannelStrip(const ChannelStrip&) = default;
    ChannelStrip& operator=(const ChannelStrip&) = default;
    ChannelStrip(ChannelStrip&&) noexcept = default;
    ChannelStrip& operator=(ChannelStrip&&) noexcept = default;
    ~ChannelStrip() noexcept {
        detail::secure_zero_vec(sends_);
    }

    static ChannelStrip create(std::size_t target_bus = 0u) {
        if (target_bus >= MAX_BUSES) {
            detail::fail(Error::InvalidRouting, "target_bus >= MAX_BUSES");
        }
        ChannelStrip s;
        s.target_bus_ = target_bus;
        return s;
    }

    double gain_linear() const noexcept { return gain_linear_; }
    bool is_muted() const noexcept { return mute_; }
    bool is_soloed() const noexcept { return solo_; }
    bool is_polarity_inverted() const noexcept { return polarity_invert_; }
    double pan() const noexcept { return pan_; }
    std::size_t target_bus() const noexcept { return target_bus_; }
    const std::vector<AuxSend>& sends() const noexcept { return sends_; }

    void set_gain_linear(double gain) { gain_linear_ = validate_gain_linear(gain); }
    void set_gain_db(double db) { gain_linear_ = db_to_linear(db); }
    void set_mute(bool mute) noexcept { mute_ = mute; }
    void set_solo(bool solo) noexcept { solo_ = solo; }
    void set_polarity_invert(bool invert) noexcept { polarity_invert_ = invert; }
    void set_pan(double pan) { pan_ = validate_pan(pan); }

    void set_target_bus(std::size_t target_bus) {
        if (target_bus >= MAX_BUSES) {
            detail::fail(Error::InvalidRouting, "target_bus >= MAX_BUSES");
        }
        target_bus_ = target_bus;
    }

    void add_send(const AuxSend& send) {
        if (sends_.size() >= MAX_SENDS) {
            detail::fail(Error::LimitExceeded, "sends exceeds MAX_SENDS", "MAX_SENDS");
        }
        AuxSend clean = AuxSend::create(send.bus_index, send.level_linear, send.pre_fader);
        sends_.push_back(clean);
    }

    bool is_audible(bool any_solo) const noexcept {
        if (any_solo) return solo_ && !mute_;
        return !mute_;
    }

    void process_into(const AudioBlock& input, bool any_solo, AudioBlock& output) const {
        if (&input == &output ||
            detail::slices_overlap(input.samples().data(), input.samples().size() * sizeof(double),
                                   output.samples().data(), output.samples().size() * sizeof(double))) {
            detail::fail(Error::Aliasing, "aliased input/output AudioBlock in process_into");
        }
        input.check_compatible(output);
        for (double s : input.samples()) {
            if (!detail::d_isfinite(s)) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
        }

        const std::size_t channels = input.channels();
        const std::size_t frames = input.frames();
        const auto pan_gains = constant_power_gains(pan_);
        const double polarity = polarity_invert_ ? -1.0 : 1.0;

        if (!is_audible(any_solo) || gain_linear_ == 0.0) {
            output.clear();
            return;
        }

        std::array<double, MAX_CHANNELS> ch_gains{};
        for (std::size_t ch = 0u; ch < channels; ++ch) {
            const double g = polarity * gain_linear_ * channel_pan_gain(pan_gains, ch, channels);
            if (!detail::d_isfinite(g)) {
                detail::fail(Error::NonFiniteOutput, "non-finite channel gain");
            }
            ch_gains[ch] = g;
        }

        for (std::size_t ch = 0u; ch < channels; ++ch) {
            const double* src = input.channel_ptr(ch);
            const double g = ch_gains[ch];
            for (std::size_t f = 0u; f < frames; ++f) {
                if (!detail::d_isfinite(src[f] * g)) {
                    detail::fail(Error::NonFiniteOutput, "non-finite strip output");
                }
            }
        }

        for (std::size_t ch = 0u; ch < channels; ++ch) {
            const double* src = input.channel_ptr(ch);
            double* dst = output.channel_mut_ptr(ch);
            const double g = ch_gains[ch];
            for (std::size_t f = 0u; f < frames; ++f) {
                dst[f] = detail::flush_denormal_unchecked(src[f] * g);
            }
        }
    }

    bool operator==(const ChannelStrip& rhs) const noexcept {
        return gain_linear_ == rhs.gain_linear_ && mute_ == rhs.mute_ &&
               solo_ == rhs.solo_ && polarity_invert_ == rhs.polarity_invert_ &&
               pan_ == rhs.pan_ && target_bus_ == rhs.target_bus_ && sends_ == rhs.sends_;
    }

private:
    double gain_linear_ = 1.0;
    bool mute_ = false;
    bool solo_ = false;
    bool polarity_invert_ = false;
    double pan_ = 0.0;
    std::size_t target_bus_ = 0u;
    std::vector<AuxSend> sends_;
};

// ============================================================================
// Metering & True-Peak SafetyLimiter
// ============================================================================

namespace detail {

inline constexpr double TRUE_PEAK_PHASES[3][4] = {
    {-0.0703125, 0.8671875, 0.2265625, -0.0234375},
    {-0.0625,    0.5625,    0.5625,    -0.0625},
    {-0.0234375, 0.2265625, 0.8671875, -0.0703125}
};

inline double amplitude_to_dbfs_floored(double amp) {
    if (!d_isfinite(amp)) {
        fail(Error::NonFiniteOutput, "non-finite amplitude");
    }
    if (amp <= 0.0) return MIN_GAIN_DB;
    const double db = 20.0 * d_log10(amp);
    if (!d_isfinite(db)) {
        fail(Error::NonFiniteOutput, "non-finite dBFS");
    }
    return flush_denormal_unchecked(db > MIN_GAIN_DB ? db : MIN_GAIN_DB);
}

inline double measure_channel_true_peak(const double* slice, std::size_t n, double scale_hint) {
    double peak = 0.0;
    for (std::size_t i = 0u; i < n; ++i) {
        const double a = d_abs(slice[i]);
        if (a > peak) peak = a;
    }
    if (n < 2u || peak == 0.0) return peak;
    const double scale = (scale_hint > 1.0e150) ? scale_hint : 1.0;
    for (std::size_t i = 0u; i < n; ++i) {
        const double s0 = (i == 0u) ? 0.0 : (slice[i - 1u] / scale);
        const double s1 = slice[i] / scale;
        const double s2 = (i + 1u < n) ? (slice[i + 1u] / scale) : 0.0;
        const double s3 = (i + 2u < n) ? (slice[i + 2u] / scale) : 0.0;
        for (std::size_t p = 0u; p < 3u; ++p) {
            const double* c = TRUE_PEAK_PHASES[p];
            const double interp = (c[0] * s0 + c[1] * s1 + c[2] * s2 + c[3] * s3) * scale;
            if (!d_isfinite(interp)) {
                fail(Error::NonFiniteOutput, "non-finite true-peak sample");
            }
            const double a = d_abs(interp);
            if (a > peak) peak = a;
        }
    }
    return peak;
}

inline double eval_polyphase_window(const std::array<double, 4>& w) noexcept {
    const double scale = std::max(std::max(d_abs(w[0]), d_abs(w[1])),
                                  std::max(d_abs(w[2]), d_abs(w[3])));
    if (scale == 0.0) return 0.0;
    const double denom = (scale > 1.0e150) ? scale : 1.0;
    const double x0 = w[0] / denom;
    const double x1 = w[1] / denom;
    const double x2 = w[2] / denom;
    const double x3 = w[3] / denom;
    double peak = 0.0;
    for (std::size_t p = 0u; p < 3u; ++p) {
        const double* c = TRUE_PEAK_PHASES[p];
        const double interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
        if (d_isfinite(interp)) {
            const double ia = d_abs(interp);
            if (ia > peak) peak = ia;
        }
    }
    return peak;
}

inline double constrain_true_peak_gain(double a, double b, double ceiling) noexcept {
    if (b == 0.0) return 1.0;
    if (d_abs(a) > ceiling) return 0.0;
    const double raw = (b > 0.0) ? ((ceiling - a) / b) : ((-ceiling - a) / b);
    if (d_isfinite(raw)) return d_clamp(raw, 0.0, 1.0);
    return 1.0;
}

} // namespace detail

struct MeterSnapshot {
    double sample_peak = 0.0;
    double rms = 0.0;
    double true_peak = 0.0;
    double sample_peak_dbfs = MIN_GAIN_DB;
    double true_peak_dbfs = MIN_GAIN_DB;
};

class MeterDetector {
public:
    static MeterSnapshot measure_block(const AudioBlock& block) {
        const auto& samples = block.samples();
        for (double s : samples) {
            if (!detail::d_isfinite(s)) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
        }
        double sample_peak = 0.0;
        for (double s : samples) {
            const double a = detail::d_abs(s);
            if (a > sample_peak) sample_peak = a;
        }
        sample_peak = detail::flush_denormal_unchecked(sample_peak);

        double rms = 0.0;
        if (sample_peak > 0.0) {
            double sum_sq = 0.0;
            for (double s : samples) {
                const double norm = s / sample_peak;
                sum_sq += norm * norm;
            }
            const double mean_sq = sum_sq / static_cast<double>(samples.size());
            const double val = sample_peak * detail::d_sqrt(mean_sq);
            if (!detail::d_isfinite(val)) {
                detail::fail(Error::NonFiniteOutput, "non-finite RMS");
            }
            rms = detail::flush_denormal_unchecked(val);
        }

        double true_peak = sample_peak;
        for (std::size_t ch = 0u; ch < block.channels(); ++ch) {
            const double ch_tp = detail::measure_channel_true_peak(
                block.channel_ptr(ch), block.frames(), sample_peak);
            if (ch_tp > true_peak) true_peak = ch_tp;
        }
        true_peak = detail::flush_denormal_unchecked(true_peak);

        return MeterSnapshot{
            sample_peak,
            rms,
            true_peak,
            detail::amplitude_to_dbfs_floored(sample_peak),
            detail::amplitude_to_dbfs_floored(true_peak)
        };
    }
};

struct SafetyLimiterConfig {
    double ceiling_linear = 1.0;
    double lookahead_seconds = 0.002;
    double release_seconds = 0.05;
};

struct LimiterTelemetry {
    double input_true_peak = 0.0;
    double output_peak = 0.0;
    double min_gain_applied = 1.0;
    std::size_t clamped_samples = 0u;
};

class SafetyLimiter {
public:
    SafetyLimiter(const SafetyLimiter&) = default;
    SafetyLimiter& operator=(const SafetyLimiter&) = default;
    SafetyLimiter(SafetyLimiter&&) noexcept = default;
    SafetyLimiter& operator=(SafetyLimiter&&) noexcept = default;
    ~SafetyLimiter() noexcept {
        for (auto& line : delay_lines_) {
            detail::secure_zero_vec(line);
        }
        detail::secure_zero_vec(tp_hist_);
        detail::secure_zero_vec(out_tp_hist_);
        for (auto& entry : gain_window_) {
            detail::secure_zero_bytes(&entry, sizeof(entry));
        }
    }

    static SafetyLimiter create(std::size_t channels, double sample_rate_hz,
                                const SafetyLimiterConfig& config = SafetyLimiterConfig{}) {
        const std::size_t ch = validate_channels(channels);
        const double sr = validate_sample_rate(sample_rate_hz);

        if (!detail::d_isfinite(config.ceiling_linear)) {
            detail::fail(Error::NonFiniteInput, "non-finite ceiling_linear", "ceiling_linear");
        }
        if (config.ceiling_linear <= 0.0 || config.ceiling_linear > 1.0) {
            detail::fail(Error::OutOfRange, "ceiling_linear out of (0.0, 1.0]", "ceiling_linear");
        }
        const double ceiling = detail::flush_denormal_unchecked(config.ceiling_linear);
        if (ceiling <= 0.0) {
            detail::fail(Error::OutOfRange, "ceiling_linear flushed to 0", "ceiling_linear");
        }

        if (!detail::d_isfinite(config.lookahead_seconds)) {
            detail::fail(Error::NonFiniteInput, "non-finite lookahead_seconds", "lookahead_seconds");
        }
        if (config.lookahead_seconds < 0.0 || config.lookahead_seconds > MAX_LOOKAHEAD_SECONDS) {
            detail::fail(Error::OutOfRange, "lookahead_seconds out of range", "lookahead_seconds");
        }
        const double lookahead = detail::flush_denormal_unchecked(config.lookahead_seconds);

        if (!detail::d_isfinite(config.release_seconds)) {
            detail::fail(Error::NonFiniteInput, "non-finite release_seconds", "release_seconds");
        }
        if (config.release_seconds < MIN_RELEASE_SECONDS ||
            config.release_seconds > MAX_RELEASE_SECONDS) {
            detail::fail(Error::OutOfRange, "release_seconds out of range", "release_seconds");
        }
        const double release = detail::flush_denormal_unchecked(config.release_seconds);

        const std::size_t lookahead_frames =
            static_cast<std::size_t>(detail::d_round(lookahead * sr));

        SafetyLimiter lim;
        lim.channels_ = ch;
        lim.sample_rate_hz_ = sr;
        lim.ceiling_linear_ = ceiling;
        lim.lookahead_frames_ = lookahead_frames;
        lim.release_coeff_ = detail::d_exp(-1.0 / (release * sr));
        lim.attack_coeff_ = (lookahead_frames > 0u)
            ? detail::d_exp(-3.0 / static_cast<double>(lookahead_frames))
            : 0.0;
        if (lookahead_frames > 0u) {
            lim.delay_lines_.assign(ch, std::vector<double>(lookahead_frames, 0.0));
        }
        lim.tp_hist_.assign(ch, std::array<double, 3>{0.0, 0.0, 0.0});
        lim.out_tp_hist_.assign(ch, std::array<double, 3>{0.0, 0.0, 0.0});
        return lim;
    }

    std::size_t channels() const noexcept { return channels_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double ceiling_linear() const noexcept { return ceiling_linear_; }
    std::size_t lookahead_frames() const noexcept { return lookahead_frames_; }

    void reset() noexcept {
        for (auto& line : delay_lines_) {
            detail::secure_zero_vec(line);
        }
        delay_pos_ = 0u;
        std::fill(tp_hist_.begin(), tp_hist_.end(), std::array<double, 3>{0.0, 0.0, 0.0});
        std::fill(out_tp_hist_.begin(), out_tp_hist_.end(), std::array<double, 3>{0.0, 0.0, 0.0});
        gain_window_.clear();
        sample_counter_ = 0u;
        gain_envelope_ = 1.0;
    }

    LimiterTelemetry process_block(AudioBlock& block) {
        if (block.channels() != channels_) {
            detail::fail(Error::DimensionMismatch, "channel count mismatch");
        }
        if (detail::d_abs(block.sample_rate_hz() - sample_rate_hz_) > DBL_EPSILON) {
            detail::fail(Error::DimensionMismatch, "sample rate mismatch");
        }
        for (double s : block.samples()) {
            if (!detail::d_isfinite(s)) {
                detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
            }
        }

        const std::size_t frames = block.frames();
        const std::size_t chs = channels_;
        double input_true_peak = 0.0;
        double output_peak = 0.0;
        double min_gain_applied = 1.0;
        std::size_t clamped_samples = 0u;

        for (std::size_t f = 0u; f < frames; ++f) {
            double frame_tp = 0.0;
            for (std::size_t ch = 0u; ch < chs; ++ch) {
                const double s = detail::flush_denormal_unchecked(block.channel_ptr(ch)[f]);
                const double abs_s = detail::d_abs(s);
                if (abs_s > frame_tp) frame_tp = abs_s;
                const auto h = tp_hist_[ch];
                frame_tp = std::max(frame_tp, detail::eval_polyphase_window({h[0], h[1], h[2], s}));
                frame_tp = std::max(frame_tp, detail::eval_polyphase_window({h[1], h[2], s, 0.0}));
                if (f == 1u) {
                    frame_tp = std::max(frame_tp, detail::eval_polyphase_window({0.0, h[2], s, 0.0}));
                } else if (f == 2u) {
                    frame_tp = std::max(frame_tp, detail::eval_polyphase_window({0.0, h[1], h[2], s}));
                }
                tp_hist_[ch] = {h[1], h[2], s};
            }
            if (frame_tp > input_true_peak) input_true_peak = frame_tp;

            const double req_gain = (frame_tp > ceiling_linear_)
                ? detail::d_clamp(ceiling_linear_ / frame_tp, 0.0, 1.0)
                : 1.0;

            double target_gain = req_gain;
            if (lookahead_frames_ > 0u) {
                const std::uint64_t idx = sample_counter_;
                while (!gain_window_.empty() && gain_window_.back().second >= req_gain) {
                    gain_window_.pop_back();
                }
                gain_window_.emplace_back(idx, req_gain);
                const std::uint64_t la = static_cast<std::uint64_t>(lookahead_frames_);
                const std::uint64_t window_start = (idx > la) ? (idx - la) : 0u;
                while (!gain_window_.empty() && gain_window_.front().first < window_start) {
                    gain_window_.pop_front();
                }
                target_gain = gain_window_.empty() ? 1.0 : gain_window_.front().second;
            }

            if (target_gain < gain_envelope_) {
                if (lookahead_frames_ == 0u) {
                    gain_envelope_ = target_gain;
                } else {
                    gain_envelope_ = target_gain + attack_coeff_ * (gain_envelope_ - target_gain);
                }
            } else {
                gain_envelope_ = 1.0 - release_coeff_ * (1.0 - gain_envelope_);
            }
            gain_envelope_ = detail::d_clamp(gain_envelope_, 0.0, 1.0);

            std::array<double, MAX_CHANNELS> out_samples{};
            for (std::size_t ch = 0u; ch < chs; ++ch) {
                const double in_s = detail::flush_denormal_unchecked(block.channel_ptr(ch)[f]);
                if (lookahead_frames_ > 0u) {
                    out_samples[ch] = delay_lines_[ch][delay_pos_];
                    delay_lines_[ch][delay_pos_] = in_s;
                } else {
                    out_samples[ch] = in_s;
                }
            }

            double g_frame = gain_envelope_;
            const double ceiling = ceiling_linear_;
            for (std::size_t ch = 0u; ch < chs; ++ch) {
                const double u = out_samples[ch];
                const double abs_u = detail::d_abs(u);
                if (abs_u > 0.0) {
                    g_frame = std::min(g_frame, detail::d_clamp(ceiling / abs_u, 0.0, 1.0));
                    const auto h = out_tp_hist_[ch];
                    for (std::size_t p = 0u; p < 3u; ++p) {
                        const double* c = detail::TRUE_PEAK_PHASES[p];
                        g_frame = std::min(g_frame, detail::constrain_true_peak_gain(
                            c[0] * h[0] + c[1] * h[1] + c[2] * h[2], c[3] * u, ceiling));
                        g_frame = std::min(g_frame, detail::constrain_true_peak_gain(
                            c[0] * h[1] + c[1] * h[2], c[2] * u, ceiling));
                        g_frame = std::min(g_frame, detail::constrain_true_peak_gain(
                            c[0] * h[2], c[1] * u, ceiling));
                        if (f == 1u) {
                            g_frame = std::min(g_frame, detail::constrain_true_peak_gain(
                                c[1] * h[2], c[2] * u, ceiling));
                        } else if (f == 2u) {
                            g_frame = std::min(g_frame, detail::constrain_true_peak_gain(
                                c[1] * h[1] + c[2] * h[2], c[3] * u, ceiling));
                        }
                    }
                }
            }
            g_frame = detail::d_clamp(g_frame, 0.0, 1.0);
            if (g_frame < min_gain_applied) min_gain_applied = g_frame;
            const bool was_clamped = g_frame < gain_envelope_;

            for (std::size_t ch = 0u; ch < chs; ++ch) {
                if (was_clamped) ++clamped_samples;
                const double scaled = detail::d_clamp(out_samples[ch] * g_frame, -ceiling, ceiling);
                const double clean = detail::flush_denormal_unchecked(scaled);
                block.channel_mut_ptr(ch)[f] = clean;
                out_tp_hist_[ch] = {out_tp_hist_[ch][1], out_tp_hist_[ch][2], clean};
                const double a = detail::d_abs(clean);
                if (a > output_peak) output_peak = a;
            }

            if (lookahead_frames_ > 0u) {
                delay_pos_ = (delay_pos_ + 1u) % lookahead_frames_;
            }
            if (sample_counter_ < UINT64_MAX) {
                ++sample_counter_;
            }
        }

        return LimiterTelemetry{
            detail::flush_denormal_unchecked(input_true_peak),
            detail::flush_denormal_unchecked(output_peak),
            detail::flush_denormal_unchecked(min_gain_applied),
            clamped_samples
        };
    }

    bool operator==(const SafetyLimiter& rhs) const noexcept {
        return channels_ == rhs.channels_ && sample_rate_hz_ == rhs.sample_rate_hz_ &&
               ceiling_linear_ == rhs.ceiling_linear_ &&
               lookahead_frames_ == rhs.lookahead_frames_ &&
               release_coeff_ == rhs.release_coeff_ && attack_coeff_ == rhs.attack_coeff_ &&
               delay_lines_ == rhs.delay_lines_ && delay_pos_ == rhs.delay_pos_ &&
               tp_hist_ == rhs.tp_hist_ && out_tp_hist_ == rhs.out_tp_hist_ &&
               gain_window_ == rhs.gain_window_ && sample_counter_ == rhs.sample_counter_ &&
               gain_envelope_ == rhs.gain_envelope_;
    }

private:
    SafetyLimiter() = default;

    std::size_t channels_ = 0u;
    double sample_rate_hz_ = 48000.0;
    double ceiling_linear_ = 1.0;
    std::size_t lookahead_frames_ = 0u;
    double release_coeff_ = 0.0;
    double attack_coeff_ = 0.0;
    std::vector<std::vector<double>> delay_lines_;
    std::size_t delay_pos_ = 0u;
    std::vector<std::array<double, 3>> tp_hist_;
    std::vector<std::array<double, 3>> out_tp_hist_;
    std::deque<std::pair<std::uint64_t, double>> gain_window_;
    std::uint64_t sample_counter_ = 0u;
    double gain_envelope_ = 1.0;
};

// ============================================================================
// Sample-Accurate AutomationLane
// ============================================================================

enum class AutomationCurve {
    Step = 0,
    Linear = 1,
    Exponential = 2
};

inline bool is_valid_curve(AutomationCurve c) noexcept {
    return c == AutomationCurve::Step ||
           c == AutomationCurve::Linear ||
           c == AutomationCurve::Exponential;
}

struct AutomationPoint {
    double time_seconds = 0.0;
    double value = 0.0;
    AutomationCurve curve = AutomationCurve::Linear;
};

namespace detail {

inline double validate_timestamp(const char* field, double t) {
    if (!d_isfinite(t)) {
        fail(Error::NonFiniteInput, "non-finite timestamp", field);
    }
    if (t < 0.0 || t > MAX_AUTOMATION_SECONDS) {
        fail(Error::OutOfRange, "timestamp out of range", field);
    }
    return flush_denormal_unchecked(t);
}

inline AutomationPoint validate_point(const AutomationPoint& p) {
    if (!is_valid_curve(p.curve)) {
        fail(Error::OutOfRange, "invalid AutomationCurve enum", "curve");
    }
    return AutomationPoint{
        validate_timestamp("time_seconds", p.time_seconds),
        validate_finite("value", p.value),
        p.curve
    };
}

inline double interpolate_segment(double v0, double v1, double u, AutomationCurve curve) {
    if (v0 == v1) return flush_denormal_unchecked(v0);
    double s = 0.0;
    switch (curve) {
        case AutomationCurve::Step:
            s = (u >= 1.0) ? 1.0 : 0.0;
            break;
        case AutomationCurve::Linear:
            s = u;
            break;
        case AutomationCurve::Exponential: {
            const double denom = d_expm1(DM_EXP_CURVE_K);
            s = d_clamp(d_expm1(DM_EXP_CURVE_K * u) / denom, 0.0, 1.0);
            break;
        }
        default:
            fail(Error::OutOfRange, "invalid AutomationCurve enum", "curve");
    }
    if (s == 0.0) return flush_denormal_unchecked(v0);
    if (s == 1.0) return flush_denormal_unchecked(v1);

    const double diff = v1 - v0;
    const double raw = d_isfinite(diff) ? (v0 + diff * s) : ((1.0 - s) * v0 + s * v1);
    if (!d_isfinite(raw)) {
        fail(Error::NonFiniteOutput, "non-finite interpolation result");
    }
    return flush_denormal_unchecked(raw);
}

} // namespace detail

class AutomationLane {
public:
    AutomationLane(const AutomationLane&) = default;
    AutomationLane& operator=(const AutomationLane&) = default;
    AutomationLane(AutomationLane&&) noexcept = default;
    AutomationLane& operator=(AutomationLane&&) noexcept = default;
    ~AutomationLane() noexcept {
        detail::secure_zero_vec(points_);
    }

    static AutomationLane create(double default_value) {
        return AutomationLane(validate_finite("default_value", default_value), {});
    }

    static AutomationLane from_points(double default_value,
                                      const AutomationPoint* points,
                                      std::size_t point_count) {
        const double def = validate_finite("default_value", default_value);
        if (point_count > MAX_AUTOMATION_POINTS) {
            detail::fail(Error::LimitExceeded, "points exceeds MAX_AUTOMATION_POINTS",
                         "MAX_AUTOMATION_POINTS");
        }
        if (point_count > 0u && points == nullptr) {
            detail::fail(Error::NullPointer, "null points pointer", "points");
        }
        std::vector<AutomationPoint> clean;
        clean.reserve(point_count);
        bool has_prev = false;
        double prev_t = 0.0;
        for (std::size_t i = 0u; i < point_count; ++i) {
            const AutomationPoint cp = detail::validate_point(points[i]);
            if (has_prev && cp.time_seconds < prev_t) {
                detail::fail(Error::NonMonotonicTime, "non-monotonic breakpoint timestamp");
            }
            prev_t = cp.time_seconds;
            has_prev = true;
            clean.push_back(cp);
        }
        return AutomationLane(def, std::move(clean));
    }

    static AutomationLane from_points(double default_value,
                                      const std::vector<AutomationPoint>& points) {
        return from_points(default_value, points.data(), points.size());
    }

    double default_value() const noexcept { return default_value_; }
    const std::vector<AutomationPoint>& points() const noexcept { return points_; }

    void add_point(const AutomationPoint& point) {
        if (points_.size() >= MAX_AUTOMATION_POINTS) {
            detail::fail(Error::LimitExceeded, "points exceeds MAX_AUTOMATION_POINTS",
                         "MAX_AUTOMATION_POINTS");
        }
        const AutomationPoint cp = detail::validate_point(point);
        if (!points_.empty() && cp.time_seconds < points_.back().time_seconds) {
            detail::fail(Error::NonMonotonicTime, "non-monotonic breakpoint timestamp");
        }
        points_.push_back(cp);
    }

    double value_at_time(double time_seconds) const {
        const double t = detail::validate_timestamp("time_seconds", time_seconds);
        return value_at_time_unbounded_upper(t);
    }

    void render_block(double start_time_seconds, double sample_rate_hz,
                      double* out, std::size_t frame_count) const {
        if (out == nullptr) {
            detail::fail(Error::NullPointer, "null output buffer", "out");
        }
        const std::size_t frames = validate_frames(frame_count);
        if (!points_.empty() &&
            detail::slices_overlap(points_.data(), points_.size() * sizeof(AutomationPoint),
                                   out, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "aliased output buffer in render_block");
        }
        const double t0 = detail::validate_timestamp("start_time_seconds", start_time_seconds);
        const double sr = validate_sample_rate(sample_rate_hz);

        std::vector<double> rendered;
        rendered.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            const double t = t0 + static_cast<double>(i) / sr;
            if (!detail::d_isfinite(t)) {
                detail::fail(Error::NonFiniteOutput, "non-finite time");
            }
            rendered.push_back(value_at_time_unbounded_upper(t));
        }
        std::copy(rendered.begin(), rendered.end(), out);
    }

    void render_block(double start_time_seconds, double sample_rate_hz,
                      std::vector<double>& out) const {
        render_block(start_time_seconds, sample_rate_hz, out.data(), out.size());
    }

private:
    AutomationLane(double def, std::vector<AutomationPoint>&& pts)
        : default_value_(def), points_(std::move(pts)) {}

    double value_at_time_unbounded_upper(double t) const {
        if (!detail::d_isfinite(t) || t < 0.0) {
            detail::fail(Error::NonFiniteOutput, "invalid evaluation time");
        }
        if (points_.empty()) return default_value_;
        if (t < points_.front().time_seconds) return points_.front().value;
        if (t >= points_.back().time_seconds) return points_.back().value;

        auto it = std::upper_bound(
            points_.begin(), points_.end(), t,
            [](double val, const AutomationPoint& p) { return val < p.time_seconds; });
        const std::size_t idx = static_cast<std::size_t>(it - points_.begin());
        const AutomationPoint& p0 = points_[idx - 1u];
        const AutomationPoint& p1 = points_[idx];
        const double dt = p1.time_seconds - p0.time_seconds;
        if (dt <= 0.0 || !detail::d_isfinite(dt)) return p0.value;
        const double u = detail::d_clamp((t - p0.time_seconds) / dt, 0.0, 1.0);
        return detail::interpolate_segment(p0.value, p1.value, u, p0.curve);
    }

    double default_value_;
    std::vector<AutomationPoint> points_;
};

// ============================================================================
// Bus & StudioMixer (Acyclic Routing Graph)
// ============================================================================

namespace detail {

inline std::pair<double, double> bus_balance_gains(double pan) {
    const double p = validate_pan(pan);
    if (p == 0.0) return {1.0, 1.0};
    if (p == -1.0) return {1.0, 0.0};
    if (p == 1.0) return {0.0, 1.0};
    double s = 0.0;
    double c = 0.0;
    if (p < 0.0) {
        d_sincos((p + 1.0) * DM_HALF_PI, s, c);
        return {1.0, flush_denormal_unchecked(d_clamp(s, 0.0, 1.0))};
    }
    d_sincos(p * DM_HALF_PI, s, c);
    return {flush_denormal_unchecked(d_clamp(c, 0.0, 1.0)), 1.0};
}

} // namespace detail

class StudioMixer;

struct Bus {
    Bus() = default;
    Bus(const Bus&) = default;
    Bus& operator=(const Bus&) = default;
    Bus(Bus&&) noexcept = default;
    Bus& operator=(Bus&&) noexcept = default;
    ~Bus() noexcept {
        detail::secure_zero_vec(sends_);
    }

    double gain_linear() const noexcept { return gain_linear_; }
    bool is_muted() const noexcept { return mute_; }
    bool is_polarity_inverted() const noexcept { return polarity_invert_; }
    double pan() const noexcept { return pan_; }
    std::optional<std::size_t> parent_bus() const noexcept { return parent_bus_; }
    const std::vector<AuxSend>& sends() const noexcept { return sends_; }
    const SafetyLimiter* limiter() const noexcept {
        return limiter_.has_value() ? &(*limiter_) : nullptr;
    }

    bool operator==(const Bus& rhs) const noexcept {
        return gain_linear_ == rhs.gain_linear_ && mute_ == rhs.mute_ &&
               polarity_invert_ == rhs.polarity_invert_ && pan_ == rhs.pan_ &&
               parent_bus_ == rhs.parent_bus_ && sends_ == rhs.sends_ &&
               limiter_ == rhs.limiter_;
    }

private:
    friend class StudioMixer;

    double gain_linear_ = 1.0;
    bool mute_ = false;
    bool polarity_invert_ = false;
    double pan_ = 0.0;
    std::optional<std::size_t> parent_bus_;
    std::vector<AuxSend> sends_;
    std::optional<SafetyLimiter> limiter_;
};

class StudioMixer {
public:
    StudioMixer(const StudioMixer&) = default;
    StudioMixer& operator=(const StudioMixer&) = default;
    StudioMixer(StudioMixer&&) noexcept = default;
    StudioMixer& operator=(StudioMixer&&) noexcept = default;
    ~StudioMixer() noexcept {
        detail::secure_zero_vec(topo_order_);
    }

    static StudioMixer create(std::size_t channels, std::size_t frames,
                              double sample_rate_hz, std::size_t bus_count) {
        (void)checked_sample_count(channels, frames);
        const double sr = validate_sample_rate(sample_rate_hz);
        if (bus_count == 0u) {
            detail::fail(Error::OutOfRange, "bus_count must be >= 1", "bus_count");
        }
        if (bus_count > MAX_BUSES) {
            detail::fail(Error::LimitExceeded, "bus_count exceeds MAX_BUSES", "MAX_BUSES");
        }

        std::vector<Bus> buses(bus_count);
        for (std::size_t i = 0u; i < bus_count; ++i) {
            if (i > 0u) buses[i].parent_bus_ = 0u;
        }
        std::vector<std::size_t> order = kahn_toposort(buses);
        if (order.size() != bus_count) {
            detail::fail(Error::CycleDetected, "initial bus graph has cycle");
        }

        StudioMixer m;
        m.channels_ = channels;
        m.frames_ = frames;
        m.sample_rate_hz_ = sr;
        m.buses_ = std::move(buses);
        m.topo_order_ = std::move(order);
        return m;
    }

    std::size_t channels() const noexcept { return channels_; }
    std::size_t frames() const noexcept { return frames_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    const std::vector<Bus>& buses() const noexcept { return buses_; }
    const std::vector<ChannelStrip>& strips() const noexcept { return strips_; }
    const std::vector<std::size_t>& topo_order() const noexcept { return topo_order_; }

    std::size_t total_sends() const noexcept {
        std::size_t total = 0u;
        for (const auto& s : strips_) total += s.sends().size();
        for (const auto& b : buses_) total += b.sends_.size();
        return total;
    }

    std::size_t add_strip(const ChannelStrip& strip) {
        if (strips_.size() >= MAX_STRIPS) {
            detail::fail(Error::LimitExceeded, "strips exceeds MAX_STRIPS", "MAX_STRIPS");
        }
        validate_bus_index(strip.target_bus());
        for (const auto& snd : strip.sends()) {
            validate_bus_index(snd.bus_index);
        }
        std::size_t new_total = 0u;
        if (!detail::checked_add(total_sends(), strip.sends().size(), new_total)) {
            detail::fail(Error::CheckedOverflow, "total_sends overflow");
        }
        if (new_total > MAX_SENDS) {
            detail::fail(Error::LimitExceeded, "sends exceeds MAX_SENDS", "MAX_SENDS");
        }
        const std::size_t idx = strips_.size();
        strips_.push_back(strip);
        return idx;
    }

    const ChannelStrip& strip(std::size_t strip_idx) const {
        validate_strip_index(strip_idx);
        return strips_[strip_idx];
    }

    void set_strip_gain_linear(std::size_t strip_idx, double gain) {
        validate_strip_index(strip_idx);
        strips_[strip_idx].set_gain_linear(gain);
    }

    void set_strip_gain_db(std::size_t strip_idx, double db) {
        validate_strip_index(strip_idx);
        strips_[strip_idx].set_gain_db(db);
    }

    void set_strip_mute(std::size_t strip_idx, bool mute) {
        validate_strip_index(strip_idx);
        strips_[strip_idx].set_mute(mute);
    }

    void set_strip_polarity_invert(std::size_t strip_idx, bool invert) {
        validate_strip_index(strip_idx);
        strips_[strip_idx].set_polarity_invert(invert);
    }

    void set_strip_pan(std::size_t strip_idx, double pan) {
        validate_strip_index(strip_idx);
        strips_[strip_idx].set_pan(pan);
    }

    void set_strip_target_bus(std::size_t strip_idx, std::size_t target_bus) {
        validate_strip_index(strip_idx);
        validate_bus_index(target_bus);
        strips_[strip_idx].set_target_bus(target_bus);
    }

    void add_strip_send(std::size_t strip_idx, const AuxSend& send) {
        validate_strip_index(strip_idx);
        validate_bus_index(send.bus_index);
        if (total_sends() >= MAX_SENDS) {
            detail::fail(Error::LimitExceeded, "sends exceeds MAX_SENDS", "MAX_SENDS");
        }
        strips_[strip_idx].add_send(send);
    }

    void set_strip_solo(std::size_t strip_idx, bool solo, SoloMode mode) {
        if (!is_valid_solo_mode(mode)) {
            detail::fail(Error::OutOfRange, "invalid SoloMode enum", "mode");
        }
        validate_strip_index(strip_idx);
        if (solo && mode == SoloMode::Exclusive) {
            for (auto& s : strips_) s.set_solo(false);
        }
        strips_[strip_idx].set_solo(solo);
    }

    void set_bus_gain_linear(std::size_t bus_idx, double gain) {
        validate_bus_index(bus_idx);
        buses_[bus_idx].gain_linear_ = validate_gain_linear(gain);
    }

    void set_bus_gain_db(std::size_t bus_idx, double db) {
        validate_bus_index(bus_idx);
        buses_[bus_idx].gain_linear_ = db_to_linear(db);
    }

    void set_bus_mute(std::size_t bus_idx, bool mute) {
        validate_bus_index(bus_idx);
        buses_[bus_idx].mute_ = mute;
    }

    void set_bus_polarity_invert(std::size_t bus_idx, bool invert) {
        validate_bus_index(bus_idx);
        buses_[bus_idx].polarity_invert_ = invert;
    }

    void set_bus_pan(std::size_t bus_idx, double pan) {
        validate_bus_index(bus_idx);
        buses_[bus_idx].pan_ = validate_pan(pan);
    }

    void set_bus_limiter(std::size_t bus_idx, std::optional<SafetyLimiterConfig> config) {
        validate_bus_index(bus_idx);
        if (config.has_value()) {
            buses_[bus_idx].limiter_ = SafetyLimiter::create(channels_, sample_rate_hz_, *config);
        } else {
            buses_[bus_idx].limiter_.reset();
        }
    }

    void set_bus_parent(std::size_t bus_idx, std::optional<std::size_t> parent_bus) {
        validate_bus_index(bus_idx);
        if (parent_bus.has_value()) {
            validate_bus_index(*parent_bus);
            if (*parent_bus == bus_idx) {
                detail::fail(Error::CycleDetected, "self-loop in set_bus_parent");
            }
        }
        std::vector<Bus> candidate = buses_;
        candidate[bus_idx].parent_bus_ = parent_bus;
        std::vector<std::size_t> order = kahn_toposort(candidate);
        if (order.size() != candidate.size()) {
            detail::fail(Error::CycleDetected, "cycle detected in set_bus_parent");
        }
        buses_ = std::move(candidate);
        topo_order_ = std::move(order);
    }

    void add_bus_send(std::size_t source_bus, const AuxSend& send) {
        validate_bus_index(source_bus);
        validate_bus_index(send.bus_index);
        if (total_sends() >= MAX_SENDS) {
            detail::fail(Error::LimitExceeded, "sends exceeds MAX_SENDS", "MAX_SENDS");
        }
        const AuxSend clean = AuxSend::create(send.bus_index, send.level_linear, send.pre_fader);
        if (source_bus == clean.bus_index) {
            detail::fail(Error::CycleDetected, "self-loop in add_bus_send");
        }
        std::vector<Bus> candidate = buses_;
        candidate[source_bus].sends_.push_back(clean);
        std::vector<std::size_t> order = kahn_toposort(candidate);
        if (order.size() != candidate.size()) {
            detail::fail(Error::CycleDetected, "cycle detected in add_bus_send");
        }
        buses_ = std::move(candidate);
        topo_order_ = std::move(order);
    }

    void process(const std::vector<AudioBlock>& strip_inputs, AudioBlock& out_master) {
        if (strip_inputs.size() != strips_.size()) {
            detail::fail(Error::DimensionMismatch, "strip_inputs count mismatch");
        }
        for (const auto& blk : strip_inputs) {
            if (&blk == &out_master ||
                detail::slices_overlap(blk.samples().data(), blk.samples().size() * sizeof(double),
                                       out_master.samples().data(),
                                       out_master.samples().size() * sizeof(double))) {
                detail::fail(Error::Aliasing, "out_master aliases strip input");
            }
        }
        validate_block_geometry(out_master);
        std::vector<AudioBlock> bus_blocks = process_with_bus_outputs(strip_inputs);
        out_master.copy_from(bus_blocks[0]);
    }

    std::vector<AudioBlock> process_with_bus_outputs(const std::vector<AudioBlock>& strip_inputs) {
        if (total_sends() > MAX_SENDS) {
            detail::fail(Error::LimitExceeded, "sends exceeds MAX_SENDS", "MAX_SENDS");
        }
        if (strip_inputs.size() != strips_.size()) {
            detail::fail(Error::DimensionMismatch, "strip_inputs count mismatch");
        }
        for (const auto& blk : strip_inputs) {
            validate_block_geometry(blk);
            for (double s : blk.samples()) {
                if (!detail::d_isfinite(s)) {
                    detail::fail(Error::NonFiniteInput, "non-finite sample", "sample");
                }
            }
        }

        const std::size_t bus_count = buses_.size();
        std::vector<AudioBlock> bus_blocks;
        bus_blocks.reserve(bus_count);
        for (std::size_t i = 0u; i < bus_count; ++i) {
            bus_blocks.push_back(AudioBlock::create(channels_, frames_, sample_rate_hz_));
        }

        bool any_solo = false;
        for (const auto& s : strips_) {
            if (s.is_soloed()) {
                any_solo = true;
                break;
            }
        }

        AudioBlock scratch = AudioBlock::create(channels_, frames_, sample_rate_hz_);

        for (std::size_t i = 0u; i < strips_.size(); ++i) {
            const ChannelStrip& strip = strips_[i];
            const AudioBlock& input = strip_inputs[i];
            validate_bus_index(strip.target_bus());
            bool has_pre = false;
            for (const auto& snd : strip.sends()) {
                validate_bus_index(snd.bus_index);
                if (snd.pre_fader) has_pre = true;
            }
            if (has_pre) {
                const double pol = strip.is_polarity_inverted() ? -1.0 : 1.0;
                scratch.clear();
                scratch.accumulate_from(input, pol);
                for (const auto& snd : strip.sends()) {
                    if (snd.pre_fader && snd.level_linear > 0.0) {
                        bus_blocks[snd.bus_index].accumulate_from(scratch, snd.level_linear);
                    }
                }
            }
            strip.process_into(input, any_solo, scratch);
            bus_blocks[strip.target_bus()].accumulate_from(scratch, 1.0);
            for (const auto& snd : strip.sends()) {
                if (!snd.pre_fader && snd.level_linear > 0.0) {
                    bus_blocks[snd.bus_index].accumulate_from(scratch, snd.level_linear);
                }
            }
        }

        std::vector<std::optional<SafetyLimiter>> bus_limiters;
        bus_limiters.reserve(bus_count);
        for (const auto& b : buses_) {
            bus_limiters.push_back(b.limiter_);
        }

        for (std::size_t u : topo_order_) {
            const Bus& bus = buses_[u];
            bool has_pre = false;
            for (const auto& snd : bus.sends_) {
                if (snd.pre_fader) {
                    has_pre = true;
                    break;
                }
            }
            if (has_pre) {
                const double pol = bus.polarity_invert_ ? -1.0 : 1.0;
                scratch.clear();
                scratch.accumulate_from(bus_blocks[u], pol);
                for (const auto& snd : bus.sends_) {
                    if (snd.pre_fader && snd.level_linear > 0.0) {
                        bus_blocks[snd.bus_index].accumulate_from(scratch, snd.level_linear);
                    }
                }
            }

            apply_bus_stage(bus, bus_blocks[u], scratch);
            if (bus_limiters[u].has_value()) {
                (void)bus_limiters[u]->process_block(scratch);
            }
            bus_blocks[u].copy_from(scratch);

            for (const auto& snd : bus.sends_) {
                if (!snd.pre_fader && snd.level_linear > 0.0) {
                    bus_blocks[snd.bus_index].accumulate_from(scratch, snd.level_linear);
                }
            }
            if (bus.parent_bus_.has_value()) {
                bus_blocks[*bus.parent_bus_].accumulate_from(scratch, 1.0);
            }
        }

        for (std::size_t i = 0u; i < bus_count; ++i) {
            buses_[i].limiter_ = std::move(bus_limiters[i]);
        }
        return bus_blocks;
    }

private:
    StudioMixer() = default;

    static void apply_bus_stage(const Bus& bus, const AudioBlock& input, AudioBlock& output) {
        if (bus.mute_ || bus.gain_linear_ == 0.0) {
            output.clear();
            return;
        }
        const std::size_t channels = input.channels();
        const std::size_t frames = input.frames();
        const auto pan_gains = detail::bus_balance_gains(bus.pan_);
        const double polarity = bus.polarity_invert_ ? -1.0 : 1.0;

        std::array<double, MAX_CHANNELS> ch_gains{};
        for (std::size_t ch = 0u; ch < channels; ++ch) {
            const double pan_mul = (bus.pan_ == 0.0)
                ? 1.0
                : channel_pan_gain(pan_gains, ch, channels);
            const double g = polarity * bus.gain_linear_ * pan_mul;
            if (!detail::d_isfinite(g)) {
                detail::fail(Error::NonFiniteOutput, "non-finite bus gain");
            }
            ch_gains[ch] = g;
        }
        for (std::size_t ch = 0u; ch < channels; ++ch) {
            const double* src = input.channel_ptr(ch);
            const double g = ch_gains[ch];
            for (std::size_t f = 0u; f < frames; ++f) {
                if (!detail::d_isfinite(src[f] * g)) {
                    detail::fail(Error::NonFiniteOutput, "non-finite bus sample");
                }
            }
        }
        for (std::size_t ch = 0u; ch < channels; ++ch) {
            const double* src = input.channel_ptr(ch);
            double* dst = output.channel_mut_ptr(ch);
            const double g = ch_gains[ch];
            for (std::size_t f = 0u; f < frames; ++f) {
                dst[f] = detail::flush_denormal_unchecked(src[f] * g);
            }
        }
    }

    void validate_bus_index(std::size_t bus_idx) const {
        if (bus_idx >= buses_.size()) {
            detail::fail(Error::InvalidRouting, "bus index >= bus_count");
        }
    }

    void validate_strip_index(std::size_t strip_idx) const {
        if (strip_idx >= strips_.size()) {
            detail::fail(Error::OutOfRange, "strip index >= strip_count", "strip_idx");
        }
    }

    void validate_block_geometry(const AudioBlock& block) const {
        if (block.channels() != channels_ || block.frames() != frames_) {
            detail::fail(Error::DimensionMismatch, "block dimension mismatch");
        }
        if (detail::d_abs(block.sample_rate_hz() - sample_rate_hz_) > DBL_EPSILON) {
            detail::fail(Error::DimensionMismatch, "block sample rate mismatch");
        }
    }

    static std::vector<std::size_t> kahn_toposort(const std::vector<Bus>& buses) {
        const std::size_t n = buses.size();
        std::vector<std::size_t> in_degree(n, 0u);
        std::vector<std::vector<std::size_t>> outgoing(n);

        for (std::size_t src = 0u; src < n; ++src) {
            if (buses[src].parent_bus_.has_value()) {
                const std::size_t p = *buses[src].parent_bus_;
                if (p >= n || p == src) return {};
                outgoing[src].push_back(p);
                ++in_degree[p];
            }
            for (const auto& snd : buses[src].sends_) {
                const std::size_t dst = snd.bus_index;
                if (dst >= n || dst == src) return {};
                outgoing[src].push_back(dst);
                ++in_degree[dst];
            }
        }

        std::deque<std::size_t> queue;
        for (std::size_t i = 0u; i < n; ++i) {
            if (in_degree[i] == 0u) queue.push_back(i);
        }
        std::vector<std::size_t> order;
        order.reserve(n);
        while (!queue.empty()) {
            const std::size_t u = queue.front();
            queue.pop_front();
            order.push_back(u);
            for (std::size_t v : outgoing[u]) {
                --in_degree[v];
                if (in_degree[v] == 0u) queue.push_back(v);
            }
        }
        if (order.size() == n) return order;
        return {};
    }

    std::size_t channels_ = 0u;
    std::size_t frames_ = 0u;
    double sample_rate_hz_ = 48000.0;
    std::vector<Bus> buses_;
    std::vector<ChannelStrip> strips_;
    std::vector<std::size_t> topo_order_;
};

} // namespace daw_mixer
} // namespace ca

#endif // CA_DAW_MIXER_HPP

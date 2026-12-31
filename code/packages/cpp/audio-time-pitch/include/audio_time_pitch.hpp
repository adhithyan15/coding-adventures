// audio_time_pitch.hpp — AUD02 Time-Stretching, Pitch-Shifting & Time-Warping
//                        (header-only, pure ISO C++17).
// ----------------------------------------------------------------------------
//
// Self-contained pure ISO C++17 implementation (zero <cmath> / -lm, zero
// external runtime deps) in `namespace ca::audio_time_pitch`:
//
// - Bounded domain, checked arithmetic, WorkBudget (`MAX_WORK_BUDGET = 268435456`)
//   charged at every loop level, FTZ (`1.0e-30`) and `-0.0 -> +0.0` hygiene.
// - All 11 exact-domain Warrant operations in `namespace warrant`.
// - Self-contained iterative radix-2 FFT/IFFT (`CWE-674` zero recursion).
// - `WsolaTimeStretcher`: streaming per-channel WSOLA with periodic Hann COLA.
// - `PhaseVocoder`: STFT Phase-Locked Phase Vocoder with Laroche & Dolson
//   identity phase-locking, spectral-flux transient phase reset, 16-tap
//   Hann-windowed sinc resampling, and cepstral-liftering formant preservation.
// - `TimePitchProcessor`: unified WSOLA/PhaseVocoder with canonical 16-bit PCM
//   RIFF/WAVE byte export and `measure_peak_frequency_hz`.
// - `VarispeedResampler`: coupled speed+pitch 16-tap windowed-sinc resampler.
// - `render_beat_sync` & `render_tempo_ramp`: piecewise-linear beat-anchor
//   and tempo-ramp time-warping.
#ifndef CA_AUDIO_TIME_PITCH_HPP
#define CA_AUDIO_TIME_PITCH_HPP

#include <algorithm>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <deque>
#include <exception>
#include <limits>
#include <utility>
#include <vector>

namespace ca {
namespace audio_time_pitch {

// ============================================================================
// Bounded Domain Constants & Thresholds (AUD02 / Zero-CVE)
// ============================================================================

inline constexpr std::size_t MIN_CHANNELS = 1u;
inline constexpr std::size_t MAX_CHANNELS = 16u;
inline constexpr double MIN_SAMPLE_RATE_HZ = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ = 384000.0;
inline constexpr double MIN_TIME_RATIO = 0.25;
inline constexpr double MAX_TIME_RATIO = 4.0;
inline constexpr double MIN_PITCH_SEMITONES = -24.0;
inline constexpr double MAX_PITCH_SEMITONES = 24.0;
inline constexpr std::size_t MIN_FRAME_SIZE = 64u;
inline constexpr std::size_t MAX_FRAME_SIZE = 8192u;
inline constexpr std::size_t MAX_SEARCH_WINDOW = 1024u;
inline constexpr std::size_t MAX_INPUT_FRAMES = 1048576u;
inline constexpr std::size_t MAX_OUTPUT_FRAMES = 4194304u;
inline constexpr std::size_t MAX_BUFFERED_INPUT_FRAMES =
    MAX_INPUT_FRAMES + MAX_FRAME_SIZE + MAX_SEARCH_WINDOW;
inline constexpr std::uint64_t MAX_WORK_BUDGET = 268435456ULL;
inline constexpr double MAX_SAMPLE_AMPLITUDE = 1.0e6;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;
inline constexpr double MIN_TRANSIENT_THRESHOLD = 1.0;
inline constexpr double MAX_TRANSIENT_THRESHOLD = 20.0;
inline constexpr std::size_t MAX_WARP_ANCHORS = 4096u;

// Canonical 16-bit PCM RIFF/WAVE export limits matching `pcm-audio`
inline constexpr std::size_t WAV_MAX_CHANNELS = 8u;
inline constexpr double WAV_MAX_SAMPLE_RATE_HZ = 192000.0;
inline constexpr std::size_t WAV_MAX_SAMPLES = 16777216u;
inline constexpr double WAV_MAX_DURATION_SEC = 60.0;
inline constexpr std::size_t WAV_MAX_BYTES = 64u * 1024u * 1024u;
inline constexpr std::size_t WAV_HEADER_BYTES = 44u;

// ============================================================================
// Error Taxonomy
// ============================================================================

enum class Error {
    NonFiniteInput = 0,
    SubnormalInput,
    OutOfRange,
    ZeroDivision,
    ZeroDimension,
    InvalidParameter,
    LimitExceeded,
    CheckedOverflow,
    ShapeMismatch,
    NonFiniteOutput,
    PcmExportError,
    NullPointer,
    Aliasing
};

class TimePitchError : public std::exception {
public:
    explicit TimePitchError(Error code,
                            const char* msg = "audio_time_pitch error",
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

inline constexpr double ATP_PI = 3.14159265358979323846264338327950288;
inline constexpr double ATP_TWO_PI = 6.28318530717958647692528676655900577;
inline constexpr double ATP_HALF_PI = 1.57079632679489661923132169163975144;
inline constexpr double ATP_FRAC_PI_6 = 0.52359877559829887307710723054658381;
inline constexpr double ATP_TAN_PI_12 = 0.26794919243112270647255365849412763;
inline constexpr double ATP_SQRT3 = 1.73205080756887729352744634150587237;
inline constexpr double ATP_FRAC_1_SQRT2 = 0.70710678118654752440084436210484904;
inline constexpr double ATP_SQRT_TWO = 1.41421356237309504880168872420969808;
inline constexpr double ATP_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double ATP_PIO2_1 = 1.57079632673412561417;
inline constexpr double ATP_PIO2_2 = 6.07710050650619224932e-11;
inline constexpr double ATP_PIO2_3 = 2.02226624879595063154e-21;
inline constexpr double ATP_LN2 = 0.69314718055994530941723212145817657;
inline constexpr double ATP_LN2_HI = 0.69314718036912381649;
inline constexpr double ATP_LN2_LO = 1.90821492927058770002e-10;
inline constexpr double ATP_INV_LN2 = 1.44269504088896340736;

inline constexpr std::size_t SINC_HALF_TAPS = 8u;
inline constexpr double MAX_PV_STRETCH = MAX_TIME_RATIO * 4.0;
inline constexpr double COLA_NORM_FLOOR = 1.0e-3;

[[noreturn]] inline void fail(Error e, const char* msg, const char* field = "") {
    throw TimePitchError(e, msg, field);
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double d_abs(double x) noexcept {
    if (x == 0.0) return 0.0;
    return x < 0.0 ? -x : x;
}

inline bool d_is_subnormal(double x) noexcept {
    return d_isfinite(x) && (x != 0.0) && (d_abs(x) < DBL_MIN);
}

inline double d_min(double a, double b) noexcept {
    return a < b ? a : b;
}

inline double d_max(double a, double b) noexcept {
    return a > b ? a : b;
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

inline double d_floor(double x) noexcept {
    constexpr double TWO_POW_52 = 4503599627370496.0;
    if (!d_isfinite(x) || d_abs(x) >= TWO_POW_52) return x;
    const std::int64_t i = static_cast<std::int64_t>(x);
    double d = static_cast<double>(i);
    if (d > x) d -= 1.0;
    return d == 0.0 ? 0.0 : d;
}

inline double d_ceil(double x) noexcept {
    if (!d_isfinite(x)) return x;
    const double f = d_floor(x);
    if (f < x) return f + 1.0;
    return f == 0.0 ? 0.0 : f;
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
    const double kf = d_round(x * ATP_INV_LN2);
    const int k = static_cast<int>(kf);
    const double r = (x - kf * ATP_LN2_HI) - kf * ATP_LN2_LO;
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
    const double kf = d_round(x * ATP_INV_LN2);
    const int k = static_cast<int>(kf);
    const double r = (x - kf * ATP_LN2_HI) - kf * ATP_LN2_LO;
    double term = 1.0;
    double sum = 1.0;
    for (int n = 1; n <= 18; ++n) {
        term *= r / static_cast<double>(n);
        sum += term;
    }
    return scale_pow2(sum, k);
}

inline double d_pow2(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 1.0;
    return d_exp(x * ATP_LN2);
}

inline double d_ln(double x) noexcept {
    if (!d_isfinite(x) || x <= 0.0) return 0.0;
    double m = x;
    int k = 0;
    while (m < ATP_FRAC_1_SQRT2) { m *= 2.0; --k; }
    while (m >= ATP_SQRT_TWO) { m *= 0.5; ++k; }
    const double u = (m - 1.0) / (m + 1.0);
    const double u2 = u * u;
    double term = u;
    double sum = 0.0;
    for (int i = 0; i < 18; ++i) {
        sum += term / static_cast<double>(2 * i + 1);
        term *= u2;
    }
    return 2.0 * sum + static_cast<double>(k) * ATP_LN2;
}

inline double d_sqrt(double x) noexcept {
    if (!d_isfinite(x) || x <= 0.0) return 0.0;
    double scaled = x;
    double factor = 1.0;
    while (scaled < 0.25) { scaled *= 4.0; factor *= 0.5; }
    while (scaled >= 4.0) { scaled *= 0.25; factor *= 2.0; }
    double g = scaled >= 1.0 ? scaled : 1.0;
    for (int i = 0; i < 16; ++i) g = 0.5 * (g + scaled / g);
    return g * factor;
}

inline double d_hypot(double x, double y) noexcept {
    const double ax = d_abs(x);
    const double ay = d_abs(y);
    if (!d_isfinite(ax) || !d_isfinite(ay)) return DBL_MAX;
    const double hi = ax > ay ? ax : ay;
    const double lo = ax < ay ? ax : ay;
    if (hi == 0.0) return 0.0;
    const double ratio = lo / hi;
    return hi * d_sqrt(1.0 + ratio * ratio);
}

inline void d_sincos(double x, double& sin_out, double& cos_out) noexcept {
    if (!d_isfinite(x) || x > 9.0e15 || x < -9.0e15) {
        sin_out = 0.0;
        cos_out = 1.0;
        return;
    }
    if (d_abs(x) > 1.0e12) {
        const std::int64_t turns = static_cast<std::int64_t>(x / ATP_TWO_PI);
        x -= static_cast<double>(turns) * ATP_TWO_PI;
    }
    const double kf = d_round(x * ATP_INV_PIO2);
    std::int64_t k = static_cast<std::int64_t>(kf);
    double r = ((x - kf * ATP_PIO2_1) - kf * ATP_PIO2_2) - kf * ATP_PIO2_3;
    if (r > ATP_HALF_PI) { r -= ATP_HALF_PI; k += 1; }
    else if (r < -ATP_HALF_PI) { r += ATP_HALF_PI; k -= 1; }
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
    switch (static_cast<int>(k & 3)) {
        case 0: sin_out = s_sum; cos_out = c_sum; break;
        case 1: sin_out = c_sum; cos_out = -s_sum; break;
        case 2: sin_out = -s_sum; cos_out = -c_sum; break;
        default: sin_out = -c_sum; cos_out = s_sum; break;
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

inline double d_atan(double x) noexcept {
    if (!d_isfinite(x) || x == 0.0) return 0.0;
    bool neg = false, inv = false, shifted = false;
    double u = x;
    if (u < 0.0) { neg = true; u = -u; }
    if (u > 1.0) { inv = true; u = 1.0 / u; }
    if (u > ATP_TAN_PI_12) {
        shifted = true;
        u = (u * ATP_SQRT3 - 1.0) / (u + ATP_SQRT3);
    }
    const double u2 = u * u;
    double term = u;
    double sum = 0.0;
    for (int i = 0; i < 14; ++i) {
        const double add = term / static_cast<double>(2 * i + 1);
        sum = (i & 1) ? (sum - add) : (sum + add);
        term *= u2;
    }
    if (shifted) sum += ATP_FRAC_PI_6;
    if (inv) sum = ATP_HALF_PI - sum;
    return neg ? -sum : sum;
}

inline double d_atan2(double y, double x) noexcept {
    if (!d_isfinite(x) || !d_isfinite(y)) return 0.0;
    const double ax = d_abs(x);
    const double ay = d_abs(y);
    if (ax == 0.0 && ay == 0.0) return 0.0;
    if (ax == 0.0 || ay > 1.0e15 * ax) return y >= 0.0 ? ATP_HALF_PI : -ATP_HALF_PI;
    const double angle = d_atan(y / x);
    if (x < 0.0) return y >= 0.0 ? (angle + ATP_PI) : (angle - ATP_PI);
    return angle;
}

inline double wrap_pi(double angle) noexcept {
    const double a = angle + ATP_PI;
    const double q = d_floor(a / ATP_TWO_PI);
    double r = a - q * ATP_TWO_PI;
    if (r < 0.0) r += ATP_TWO_PI;
    else if (r >= ATP_TWO_PI) r -= ATP_TWO_PI;
    r -= ATP_PI;
    if (r == -ATP_PI) r = ATP_PI;
    return r;
}

inline bool checked_mul_size(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if (a != 0u && b > (std::numeric_limits<std::size_t>::max)() / a) return false;
    out = a * b;
    return true;
}

inline bool checked_add_size(std::size_t a, std::size_t b, std::size_t& out) noexcept {
    if ((std::numeric_limits<std::size_t>::max)() - a < b) return false;
    out = a + b;
    return true;
}

inline bool checked_mul_u64(std::uint64_t a, std::uint64_t b, std::uint64_t& out) noexcept {
    if (a != 0u && b > (std::numeric_limits<std::uint64_t>::max)() / a) return false;
    out = a * b;
    return true;
}

inline bool checked_add_u64(std::uint64_t a, std::uint64_t b, std::uint64_t& out) noexcept {
    if ((std::numeric_limits<std::uint64_t>::max)() - a < b) return false;
    out = a + b;
    return true;
}

inline bool slices_overlap(const void* a, std::size_t a_bytes,
                           const void* b, std::size_t b_bytes) noexcept {
    if (a == nullptr || b == nullptr || a_bytes == 0u || b_bytes == 0u) return false;
    const std::uintptr_t pa = reinterpret_cast<std::uintptr_t>(a);
    const std::uintptr_t pb = reinterpret_cast<std::uintptr_t>(b);
    if (pa >= pb) return (pa - pb) < b_bytes;
    return (pb - pa) < a_bytes;
}

inline bool is_power_of_two(std::size_t n) noexcept {
    return n != 0u && (n & (n - 1u)) == 0u;
}

// Volatile zero-on-destroy helpers (CWE-226 / CWE-244): the stores cannot be elided.
template <typename T>
inline void secure_zero_vec(std::vector<T>& v) noexcept {
    volatile T* p = v.data();
    const std::size_t n = v.size();
    for (std::size_t i = 0u; i < n; ++i) p[i] = T();
}

template <typename T>
inline void secure_zero_deque(std::deque<T>& d) noexcept {
    for (auto it = d.begin(); it != d.end(); ++it) {
        volatile T* p = &(*it);
        *p = T();
    }
}

// Exact work units charged by FftPlan::exec_inplace for size n (power of two).
inline std::uint64_t fft_work_units(std::size_t n, bool inverse) noexcept {
    if (n < 2u) return 0u;
    const std::uint64_t nn = static_cast<std::uint64_t>(n);
    std::uint64_t total = nn - 1u;
    for (std::size_t len = 2u; len <= n; len <<= 1u) {
        total += nn / static_cast<std::uint64_t>(len) + nn / 2u;
    }
    if (inverse) total += nn;
    return total;
}

// Step a finite positive double by one IEEE-754 ULP (inward nudges for ramp anchors).
inline double step_ulp_down(double v) noexcept {
    if (!(v > 0.0) || !d_isfinite(v)) return v;
    std::uint64_t bits = 0u;
    std::memcpy(&bits, &v, sizeof bits);
    bits -= 1u;
    std::memcpy(&v, &bits, sizeof v);
    return v;
}

inline double step_ulp_up(double v) noexcept {
    if (!(v >= 0.0) || !d_isfinite(v) || v >= DBL_MAX) return v;
    std::uint64_t bits = 0u;
    std::memcpy(&bits, &v, sizeof bits);
    bits += 1u;
    std::memcpy(&v, &bits, sizeof v);
    return v;
}

// Clamp one warp segment so (next_out - prev_out) / din stays within [MIN_TIME_RATIO, MAX_TIME_RATIO]
// even after IEEE-754 rounding of the accumulated anchor position.
inline double constrain_segment_end(double prev_out, double next_out, double din) noexcept {
    double dout = next_out - prev_out;
    dout = d_clamp(dout, din * MIN_TIME_RATIO, din * MAX_TIME_RATIO);
    double nxt = prev_out + dout;
    for (int i = 0; i < 64; ++i) {
        if (nxt > static_cast<double>(MAX_OUTPUT_FRAMES)) {
            nxt = static_cast<double>(MAX_OUTPUT_FRAMES);
        }
        const double ratio = (nxt - prev_out) / din;
        if (ratio > MAX_TIME_RATIO) nxt = step_ulp_down(nxt);
        else if (ratio < MIN_TIME_RATIO) nxt = step_ulp_up(nxt);
        else break;
    }
    return nxt;
}

inline std::size_t abs_diff_size(std::size_t a, std::size_t b) noexcept {
    return a >= b ? (a - b) : (b - a);
}

} // namespace detail

// ============================================================================
// Enums, WorkBudget & Validation
// ============================================================================

enum class WindowType {
    Rectangular = 0,
    Hamming = 1,
    Hann = 2,
    Blackman = 3
};

enum class TimePitchMode {
    Wsola = 0,
    PhaseVocoder = 1
};

class WorkBudget {
public:
    explicit constexpr WorkBudget(std::uint64_t limit = MAX_WORK_BUDGET) noexcept
        : remaining_(limit > MAX_WORK_BUDGET ? MAX_WORK_BUDGET : limit) {}

    static constexpr WorkBudget default_budget() noexcept {
        return WorkBudget(MAX_WORK_BUDGET);
    }

    constexpr std::uint64_t remaining() const noexcept { return remaining_; }

    // Fails (and latches the budget to zero) when `cost` cannot be paid, without paying it otherwise.
    void ensure(std::uint64_t cost) {
        if (cost > remaining_) charge(cost);
    }

    void charge(std::uint64_t cost) {
        if (cost > remaining_) {
            remaining_ = 0u;
            detail::fail(Error::LimitExceeded, "MAX_WORK_BUDGET exceeded", "MAX_WORK_BUDGET");
        }
        remaining_ -= cost;
    }

private:
    std::uint64_t remaining_;
};

inline double validate_finite_non_subnormal(const char* field, double value) {
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, "non-finite input", field);
    }
    if (detail::d_is_subnormal(value)) {
        detail::fail(Error::SubnormalInput, "subnormal input rejected", field);
    }
    return value == 0.0 ? 0.0 : value;
}

inline double validate_sample_rate(double sample_rate_hz) {
    const double rate = validate_finite_non_subnormal("sample_rate_hz", sample_rate_hz);
    if (rate == 0.0) {
        detail::fail(Error::ZeroDivision, "zero sample rate rejected", "sample_rate_hz");
    }
    if (rate < MIN_SAMPLE_RATE_HZ || rate > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::OutOfRange, "sample_rate_hz out of range", "sample_rate_hz");
    }
    return rate;
}

inline std::size_t validate_channels(std::size_t channels) {
    if (channels == 0u) {
        detail::fail(Error::ZeroDimension, "zero channels rejected", "channels");
    }
    if (channels > MAX_CHANNELS) {
        detail::fail(Error::LimitExceeded, "channels exceeds MAX_CHANNELS", "MAX_CHANNELS");
    }
    return channels;
}

inline double validate_time_ratio(double ratio) {
    const double r = validate_finite_non_subnormal("time_ratio", ratio);
    if (r == 0.0) {
        detail::fail(Error::ZeroDivision, "zero time_ratio rejected", "time_ratio");
    }
    if (r < MIN_TIME_RATIO || r > MAX_TIME_RATIO) {
        detail::fail(Error::OutOfRange, "time_ratio out of range", "time_ratio");
    }
    return r;
}

inline double validate_pitch_semitones(double semitones) {
    const double s = validate_finite_non_subnormal("pitch_semitones", semitones);
    if (s < MIN_PITCH_SEMITONES || s > MAX_PITCH_SEMITONES) {
        detail::fail(Error::OutOfRange, "pitch_semitones out of range", "pitch_semitones");
    }
    return s;
}

inline std::size_t validate_frame_size(std::size_t frame_size) {
    if (frame_size == 0u) {
        detail::fail(Error::ZeroDimension, "zero frame_size rejected", "frame_size");
    }
    if (frame_size > MAX_FRAME_SIZE) {
        detail::fail(Error::LimitExceeded, "frame_size exceeds MAX_FRAME_SIZE", "MAX_FRAME_SIZE");
    }
    if (frame_size < MIN_FRAME_SIZE) {
        detail::fail(Error::OutOfRange, "frame_size below MIN_FRAME_SIZE", "frame_size");
    }
    if (!detail::is_power_of_two(frame_size)) {
        detail::fail(Error::InvalidParameter, "frame_size must be power of two", "frame_size");
    }
    return frame_size;
}

inline std::size_t validate_search_window(std::size_t search_window) {
    if (search_window > MAX_SEARCH_WINDOW) {
        detail::fail(Error::LimitExceeded, "search_window exceeds MAX_SEARCH_WINDOW", "MAX_SEARCH_WINDOW");
    }
    return search_window;
}

inline double validate_transient_threshold(double threshold) {
    const double t = validate_finite_non_subnormal("transient_threshold", threshold);
    if (t < MIN_TRANSIENT_THRESHOLD || t > MAX_TRANSIENT_THRESHOLD) {
        detail::fail(Error::OutOfRange, "transient_threshold out of range", "transient_threshold");
    }
    return t;
}

namespace detail {

inline std::size_t checked_projected_frames(std::size_t frames,
                                            double scale,
                                            double max_scale,
                                            std::size_t max_frames,
                                            const char* limit_name) {
    if (!d_isfinite(scale) || d_is_subnormal(scale) || scale <= 0.0 || scale > max_scale) {
        fail(Error::OutOfRange, "invalid scale factor", "scale");
    }
    if (frames > max_frames) {
        fail(Error::LimitExceeded, "input frame count exceeds limit", limit_name);
    }
    const std::uint64_t in_u64 = static_cast<std::uint64_t>(frames);
    const std::uint64_t max_scale_ceil = static_cast<std::uint64_t>(d_ceil(max_scale));
    std::uint64_t worst = 0u;
    if (!checked_mul_u64(in_u64, max_scale_ceil, worst)) {
        fail(Error::CheckedOverflow, "checked arithmetic overflow", "output_frames");
    }
    const double scaled_f = static_cast<double>(in_u64) * scale;
    if (!d_isfinite(scaled_f) || scaled_f < 0.0 || scaled_f > 18446744073709551615.0) {
        fail(Error::CheckedOverflow, "checked arithmetic overflow", "output_frames");
    }
    const std::uint64_t out_u64 = static_cast<std::uint64_t>(d_ceil(scaled_f));
    if (out_u64 > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES)) {
        fail(Error::LimitExceeded, "output frames exceed MAX_OUTPUT_FRAMES", "MAX_OUTPUT_FRAMES");
    }
    if (out_u64 > static_cast<std::uint64_t>((std::numeric_limits<std::size_t>::max)())) {
        fail(Error::CheckedOverflow, "output frames overflow size_t", "output_frames");
    }
    return static_cast<std::size_t>(out_u64);
}

inline bool is_valid_window(WindowType w) noexcept {
    return w == WindowType::Rectangular || w == WindowType::Hamming ||
           w == WindowType::Hann || w == WindowType::Blackman;
}

inline bool is_valid_mode(TimePitchMode m) noexcept {
    return m == TimePitchMode::Wsola || m == TimePitchMode::PhaseVocoder;
}

} // namespace detail

inline std::size_t checked_output_frames(std::size_t input_frames, double ratio) {
    const double r = validate_time_ratio(ratio);
    return detail::checked_projected_frames(input_frames, r, MAX_TIME_RATIO, MAX_INPUT_FRAMES, "MAX_INPUT_FRAMES");
}

inline std::uint64_t checked_output_frames_u64(std::uint64_t input_frames, std::uint64_t ratio_milli) {
    if (ratio_milli == 0u) {
        detail::fail(Error::ZeroDivision, "zero time_ratio rejected", "time_ratio");
    }
    if (ratio_milli < 250u || ratio_milli > 4000u) {
        detail::fail(Error::OutOfRange, "ratio_milli must be in [250, 4000]", "time_ratio");
    }
    if (input_frames > static_cast<std::uint64_t>(MAX_INPUT_FRAMES)) {
        detail::fail(Error::LimitExceeded, "input_frames exceeds MAX_INPUT_FRAMES", "MAX_INPUT_FRAMES");
    }
    std::uint64_t prod = 0u, sum = 0u;
    if (!detail::checked_mul_u64(input_frames, ratio_milli, prod) ||
        !detail::checked_add_u64(prod, 999u, sum)) {
        detail::fail(Error::CheckedOverflow, "output_frames overflow", "output_frames");
    }
    const std::uint64_t ceil_div = sum / 1000u;
    if (ceil_div > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES)) {
        detail::fail(Error::LimitExceeded, "output_frames exceeds MAX_OUTPUT_FRAMES", "MAX_OUTPUT_FRAMES");
    }
    return ceil_div;
}

inline std::size_t checked_interleaved_len(std::size_t frames, std::size_t channels) {
    std::size_t out = 0u;
    if (!detail::checked_mul_size(frames, channels, out)) {
        detail::fail(Error::CheckedOverflow, "interleaved sample count overflow", "interleaved_samples");
    }
    return out;
}

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "non-finite output", "");
    }
    return detail::flush_denormal_unchecked(x);
}

inline double canonicalize_input_sample(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "non-finite input sample", "input");
    }
    if (detail::d_abs(x) > MAX_SAMPLE_AMPLITUDE) {
        detail::fail(Error::OutOfRange, "sample magnitude exceeds MAX_SAMPLE_AMPLITUDE", "input");
    }
    return detail::flush_denormal_unchecked(x);
}

inline double canonicalize_output_sample(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "DSP output became non-finite", "");
    }
    return detail::flush_denormal_unchecked(
        detail::d_clamp(x, -MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE));
}

// ============================================================================
// All 11 Exact-Domain Warrant Operations
// ============================================================================

namespace warrant {

inline std::int64_t validate_sample_rate(std::int64_t rate_hz) {
    if (rate_hz == 0) detail::fail(Error::ZeroDivision, "zero sample rate", "sample_rate_hz");
    if (rate_hz < 8000 || rate_hz > 384000) {
        detail::fail(Error::OutOfRange, "sample_rate out of range", "sample_rate_hz");
    }
    return rate_hz;
}

inline std::int64_t validate_channels(std::int64_t channels) {
    if (channels == 0) detail::fail(Error::ZeroDimension, "zero channels", "channels");
    if (channels > 16) detail::fail(Error::LimitExceeded, "channels > 16", "MAX_CHANNELS");
    if (channels < 0) detail::fail(Error::OutOfRange, "channels < 0", "channels");
    return channels;
}

inline std::int64_t validate_time_ratio_milli(std::int64_t ratio_milli) {
    if (ratio_milli == 0) detail::fail(Error::ZeroDivision, "zero ratio", "time_ratio");
    if (ratio_milli < 250 || ratio_milli > 4000) {
        detail::fail(Error::OutOfRange, "ratio_milli out of range", "time_ratio");
    }
    return ratio_milli;
}

inline std::int64_t validate_pitch_milli(std::int64_t semitones_milli) {
    if (semitones_milli < -24000 || semitones_milli > 24000) {
        detail::fail(Error::OutOfRange, "pitch_milli out of range", "pitch_semitones");
    }
    return semitones_milli;
}

inline std::int64_t validate_frame_size(std::int64_t frame_size) {
    if (frame_size == 0) detail::fail(Error::ZeroDimension, "zero frame_size", "frame_size");
    if (frame_size > 8192) detail::fail(Error::LimitExceeded, "frame_size > 8192", "MAX_FRAME_SIZE");
    if (frame_size < 64) detail::fail(Error::OutOfRange, "frame_size < 64", "frame_size");
    return frame_size;
}

inline std::int64_t validate_search_window(std::int64_t window) {
    if (window < 0) detail::fail(Error::OutOfRange, "window < 0", "search_window");
    if (window > 1024) detail::fail(Error::LimitExceeded, "window > 1024", "MAX_SEARCH_WINDOW");
    return window;
}

inline std::int64_t validate_input_frames(std::int64_t frames) {
    if (frames < 0) detail::fail(Error::OutOfRange, "frames < 0", "input_frames");
    if (frames > 1048576) {
        detail::fail(Error::LimitExceeded, "frames > 1048576", "MAX_INPUT_FRAMES");
    }
    return frames;
}

inline std::uint64_t checked_output_frames(std::uint64_t input_frames,
                                           std::uint64_t ratio_milli) {
    return ::ca::audio_time_pitch::checked_output_frames_u64(input_frames, ratio_milli);
}

inline std::uint64_t charge_work_budget(std::uint64_t remaining, std::uint64_t cost) {
    if (cost > remaining) {
        detail::fail(Error::LimitExceeded, "MAX_WORK_BUDGET exceeded", "MAX_WORK_BUDGET");
    }
    return remaining - cost;
}

inline std::int64_t clamp_sample_micro(std::int64_t sample_micro) noexcept {
    if (sample_micro > 1000000) return 1000000;
    if (sample_micro < -1000000) return -1000000;
    return sample_micro;
}

inline std::uint64_t flush_subnormal_abs(std::uint64_t abs_scaled,
                                         std::uint64_t threshold) noexcept {
    return abs_scaled < threshold ? 0ULL : abs_scaled;
}

} // namespace warrant

// ============================================================================
// Configurations & Warp Types
// ============================================================================

struct WsolaConfig {
    double sample_rate_hz = 48000.0;
    std::size_t channels = 1u;
    double time_ratio = 1.0;
    std::size_t frame_size = 1024u;
    std::size_t search_window = 256u;

    WsolaConfig validate() const {
        WsolaConfig out;
        out.sample_rate_hz = validate_sample_rate(sample_rate_hz);
        out.channels = validate_channels(channels);
        out.time_ratio = validate_time_ratio(time_ratio);
        out.frame_size = validate_frame_size(frame_size);
        out.search_window = validate_search_window(search_window);
        return out;
    }
};

struct PhaseVocoderConfig {
    double sample_rate_hz = 48000.0;
    std::size_t channels = 1u;
    double time_ratio = 1.0;
    double pitch_semitones = 0.0;
    std::size_t frame_size = 1024u;
    WindowType window = WindowType::Hann;
    bool phase_locking = true;
    bool transient_reset = true;
    double transient_threshold = 2.5;
    bool preserve_formants = false;
    std::size_t formant_lifter_order = 0u;

    PhaseVocoderConfig validate() const {
        PhaseVocoderConfig out;
        out.sample_rate_hz = validate_sample_rate(sample_rate_hz);
        out.channels = validate_channels(channels);
        out.time_ratio = validate_time_ratio(time_ratio);
        out.pitch_semitones = validate_pitch_semitones(pitch_semitones);
        out.frame_size = validate_frame_size(frame_size);
        if (!detail::is_valid_window(window)) {
            detail::fail(Error::InvalidParameter, "invalid WindowType", "window");
        }
        out.window = window;
        out.phase_locking = phase_locking;
        out.transient_reset = transient_reset;
        out.transient_threshold = validate_transient_threshold(transient_threshold);
        if (formant_lifter_order > out.frame_size / 4u) {
            detail::fail(Error::OutOfRange, "formant_lifter_order exceeds frame_size/4", "formant_lifter_order");
        }
        out.preserve_formants = preserve_formants;
        out.formant_lifter_order = formant_lifter_order;
        return out;
    }
};

struct TimePitchConfig {
    TimePitchMode mode = TimePitchMode::Wsola;
    double sample_rate_hz = 48000.0;
    std::size_t channels = 1u;
    double time_ratio = 1.0;
    double pitch_semitones = 0.0;
    std::size_t frame_size = 1024u;
    std::size_t search_window = 256u;
    WindowType window = WindowType::Hann;
    bool phase_locking = true;
    bool transient_reset = true;
    double transient_threshold = 2.5;
    bool preserve_formants = false;
    std::size_t formant_lifter_order = 0u;

    TimePitchConfig validate() const {
        if (!detail::is_valid_mode(mode)) {
            detail::fail(Error::InvalidParameter, "invalid TimePitchMode", "mode");
        }
        TimePitchConfig out;
        out.mode = mode;
        out.sample_rate_hz = validate_sample_rate(sample_rate_hz);
        out.channels = validate_channels(channels);
        out.time_ratio = validate_time_ratio(time_ratio);
        out.pitch_semitones = validate_pitch_semitones(pitch_semitones);
        out.frame_size = validate_frame_size(frame_size);
        out.search_window = validate_search_window(search_window);
        if (!detail::is_valid_window(window)) {
            detail::fail(Error::InvalidParameter, "invalid WindowType", "window");
        }
        out.window = window;
        out.phase_locking = phase_locking;
        out.transient_reset = transient_reset;
        out.transient_threshold = validate_transient_threshold(transient_threshold);
        if (formant_lifter_order > out.frame_size / 4u) {
            detail::fail(Error::OutOfRange, "formant_lifter_order exceeds frame_size/4", "formant_lifter_order");
        }
        out.preserve_formants = preserve_formants;
        out.formant_lifter_order = formant_lifter_order;
        if (out.mode == TimePitchMode::Wsola && out.pitch_semitones != 0.0) {
            detail::fail(Error::InvalidParameter, "WSOLA mode requires pitch_semitones == 0.0", "pitch_semitones");
        }
        return out;
    }
};

struct VarispeedConfig {
    double sample_rate_hz = 48000.0;
    std::size_t channels = 1u;
    double speed_ratio = 1.0;

    VarispeedConfig validate() const {
        VarispeedConfig out;
        out.sample_rate_hz = validate_sample_rate(sample_rate_hz);
        out.channels = validate_channels(channels);
        out.speed_ratio = validate_time_ratio(speed_ratio);
        return out;
    }
};

struct WarpAnchor {
    double input_frame = 0.0;
    double output_frame = 0.0;
};

struct TempoRampConfig {
    TimePitchMode mode = TimePitchMode::Wsola;
    double sample_rate_hz = 48000.0;
    std::size_t channels = 1u;
    double start_time_ratio = 1.0;
    double end_time_ratio = 1.0;
    double pitch_semitones = 0.0;
    std::size_t frame_size = 1024u;
    std::size_t search_window = 256u;
    WindowType window = WindowType::Hann;
    bool phase_locking = true;
    bool transient_reset = true;
    double transient_threshold = 2.5;
    bool preserve_formants = false;
    std::size_t formant_lifter_order = 0u;
};

// ============================================================================
// Internal DSP Building Blocks (Shared by WSOLA, Vocoder, Varispeed, Warp)
// ============================================================================

namespace detail {

inline std::vector<double> build_periodic_window(WindowType w, std::size_t n) {
    std::vector<double> win(n, 0.0);
    const double nf = static_cast<double>(n);
    for (std::size_t i = 0u; i < n; ++i) {
        const double x = static_cast<double>(i);
        switch (w) {
            case WindowType::Rectangular: win[i] = 1.0; break;
            case WindowType::Hamming: win[i] = 0.54 - 0.46 * d_cos(ATP_TWO_PI * x / nf); break;
            case WindowType::Hann: win[i] = 0.5 * (1.0 - d_cos(ATP_TWO_PI * x / nf)); break;
            case WindowType::Blackman:
            default:
                win[i] = 0.42 - 0.5 * d_cos(ATP_TWO_PI * x / nf) +
                         0.08 * d_cos(2.0 * ATP_TWO_PI * x / nf);
                break;
        }
    }
    return win;
}

class FftPlan {
public:
    // Validates the FFT size BEFORE any table allocation.
    static void validate_size(std::size_t n) {
        if (n == 0u) fail(Error::ZeroDimension, "zero FFT size", "n");
        if (n > MAX_FRAME_SIZE) fail(Error::LimitExceeded, "FFT size > MAX_FRAME_SIZE", "MAX_FRAME_SIZE");
        if (!is_power_of_two(n) || n < 2u) {
            fail(Error::InvalidParameter, "FFT size must be power of 2 >= 2", "n");
        }
    }

    explicit FftPlan(std::size_t n)
        : n_((validate_size(n), n)), cos_tbl_(n_ / 2u), sin_tbl_(n_ / 2u) {
        const double nf = static_cast<double>(n_);
        for (std::size_t k = 0u; k < n_ / 2u; ++k) {
            d_sincos(ATP_TWO_PI * static_cast<double>(k) / nf, sin_tbl_[k], cos_tbl_[k]);
        }
    }

    FftPlan(const FftPlan&) = default;
    FftPlan& operator=(const FftPlan&) = default;

    FftPlan(FftPlan&& other) noexcept
        : n_(other.n_), cos_tbl_(std::move(other.cos_tbl_)), sin_tbl_(std::move(other.sin_tbl_)) {
        other.release_moved();
    }

    FftPlan& operator=(FftPlan&& other) noexcept {
        if (this != &other) {
            wipe();
            n_ = other.n_;
            cos_tbl_ = std::move(other.cos_tbl_);
            sin_tbl_ = std::move(other.sin_tbl_);
            other.release_moved();
        }
        return *this;
    }

    ~FftPlan() { wipe(); }

    std::size_t size() const noexcept { return n_; }

    void exec_inplace(std::vector<double>& re,
                      std::vector<double>& im,
                      bool inverse,
                      WorkBudget& budget) const {
        if (n_ == 0u) return;  // moved-from plan: nothing to do
        if (re.size() < n_ || im.size() < n_) {
            fail(Error::ShapeMismatch, "FFT buffer shorter than plan size", "");
        }
        std::size_t j = 0u;
        for (std::size_t i = 1u; i < n_; ++i) {
            budget.charge(1u);
            std::size_t bit = n_ >> 1u;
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
        for (std::size_t len = 2u; len <= n_; len <<= 1u) {
            const std::size_t half = len >> 1u;
            const std::size_t stride = n_ / len;
            for (std::size_t i = 0u; i < n_; i += len) {
                budget.charge(1u);
                for (std::size_t k = 0u; k < half; ++k) {
                    budget.charge(1u);
                    const std::size_t idx = k * stride;
                    const double w_re = cos_tbl_[idx];
                    const double w_im = inverse ? sin_tbl_[idx] : -sin_tbl_[idx];
                    const std::size_t p = i + k;
                    const std::size_t q = p + half;
                    const double u_re = re[p];
                    const double u_im = im[p];
                    const double t_re = re[q] * w_re - im[q] * w_im;
                    const double t_im = re[q] * w_im + im[q] * w_re;
                    re[p] = u_re + t_re;
                    im[p] = u_im + t_im;
                    re[q] = u_re - t_re;
                    im[q] = u_im - t_im;
                }
            }
        }
        if (inverse) {
            const double inv_n = 1.0 / static_cast<double>(n_);
            for (std::size_t i = 0u; i < n_; ++i) {
                budget.charge(1u);
                re[i] *= inv_n;
                im[i] *= inv_n;
            }
        }
        for (std::size_t i = 0u; i < n_; ++i) {
            if (!d_isfinite(re[i]) || !d_isfinite(im[i])) {
                fail(Error::NonFiniteOutput, "non-finite FFT output", "");
            }
        }
    }

private:
    void wipe() noexcept {
        secure_zero_vec(cos_tbl_);
        secure_zero_vec(sin_tbl_);
    }

    void release_moved() noexcept {
        n_ = 0u;
        cos_tbl_.clear();
        sin_tbl_.clear();
    }

    std::size_t n_;
    std::vector<double> cos_tbl_;
    std::vector<double> sin_tbl_;
};

inline std::vector<std::vector<double>> deinterleave_and_validate(
    const double* input,
    std::size_t input_len,
    std::size_t channels,
    WorkBudget& budget) {
    if (channels == 0u) fail(Error::ZeroDimension, "zero channels", "channels");
    if (channels > MAX_CHANNELS) fail(Error::LimitExceeded, "channels exceeds MAX_CHANNELS", "MAX_CHANNELS");
    if (input_len > 0u && input == nullptr) fail(Error::NullPointer, "null input pointer", "input");
    if (input_len % channels != 0u) {
        fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
    }
    const std::size_t frames = input_len / channels;
    if (frames > MAX_INPUT_FRAMES) {
        fail(Error::LimitExceeded, "input_frames exceeds MAX_INPUT_FRAMES", "MAX_INPUT_FRAMES");
    }
    // Deterministic linear-scan cost (1 per frame + 1 per sample), paid BEFORE any allocation.
    std::uint64_t scan_cost = 0u;
    if (!checked_add_u64(static_cast<std::uint64_t>(input_len), static_cast<std::uint64_t>(frames), scan_cost)) {
        fail(Error::CheckedOverflow, "deinterleave work overflow", "input");
    }
    budget.charge(scan_cost);
    std::vector<std::vector<double>> planar(channels);
    for (std::size_t c = 0u; c < channels; ++c) planar[c].reserve(frames);
    for (std::size_t f = 0u; f < frames; ++f) {
        for (std::size_t c = 0u; c < channels; ++c) {
            planar[c].push_back(canonicalize_input_sample(input[f * channels + c]));
        }
    }
    return planar;
}

inline std::vector<double> interleave_canonical_output(
    const std::vector<std::vector<double>>& planar,
    std::size_t frames,
    std::size_t channels,
    WorkBudget& budget) {
    if (frames > MAX_OUTPUT_FRAMES) {
        fail(Error::LimitExceeded, "frames exceeds MAX_OUTPUT_FRAMES", "MAX_OUTPUT_FRAMES");
    }
    const std::size_t total = checked_interleaved_len(frames, channels);
    std::vector<double> out;
    out.reserve(total);
    for (std::size_t f = 0u; f < frames; ++f) {
        budget.charge(1u);
        for (std::size_t c = 0u; c < channels; ++c) {
            budget.charge(1u);
            if (f >= planar[c].size()) {
                fail(Error::ShapeMismatch, "channel output length mismatch", "");
            }
            out.push_back(canonicalize_output_sample(planar[c][f]));
        }
    }
    return out;
}

inline std::size_t validate_warp_anchors(const std::vector<WarpAnchor>& anchors,
                                         std::size_t input_frames) {
    if (anchors.size() < 2u) {
        fail(Error::InvalidParameter, "at least 2 warp anchors required", "anchors");
    }
    if (anchors.size() > MAX_WARP_ANCHORS) {
        fail(Error::LimitExceeded, "anchor count exceeds MAX_WARP_ANCHORS", "MAX_WARP_ANCHORS");
    }
    if (input_frames > MAX_INPUT_FRAMES) {
        fail(Error::LimitExceeded, "input_frames exceeds MAX_INPUT_FRAMES", "MAX_INPUT_FRAMES");
    }
    if (!d_isfinite(anchors[0].input_frame) || !d_isfinite(anchors[0].output_frame)) {
        fail(Error::NonFiniteInput, "non-finite warp anchor", "anchors");
    }
    if (d_is_subnormal(anchors[0].input_frame) || d_is_subnormal(anchors[0].output_frame)) {
        fail(Error::SubnormalInput, "subnormal warp anchor", "anchors");
    }
    if (anchors[0].input_frame != 0.0 || anchors[0].output_frame != 0.0) {
        fail(Error::InvalidParameter, "first anchor must be (0, 0)", "anchors");
    }
    for (std::size_t i = 1u; i < anchors.size(); ++i) {
        if (!d_isfinite(anchors[i].input_frame) || !d_isfinite(anchors[i].output_frame)) {
            fail(Error::NonFiniteInput, "non-finite warp anchor", "anchors");
        }
        if (d_is_subnormal(anchors[i].input_frame) || d_is_subnormal(anchors[i].output_frame)) {
            fail(Error::SubnormalInput, "subnormal warp anchor", "anchors");
        }
        const double din = anchors[i].input_frame - anchors[i - 1u].input_frame;
        const double dout = anchors[i].output_frame - anchors[i - 1u].output_frame;
        if (din <= 0.0 || dout <= 0.0) {
            fail(Error::InvalidParameter, "warp anchors must be strictly increasing", "anchors");
        }
        const double ratio = dout / din;
        if (!d_isfinite(ratio) || d_is_subnormal(ratio) ||
            ratio < MIN_TIME_RATIO || ratio > MAX_TIME_RATIO) {
            fail(Error::OutOfRange, "segment ratio out of [0.25, 4.0]", "anchors");
        }
    }
    if (d_abs(anchors.back().input_frame - static_cast<double>(input_frames)) > 1.0e-6) {
        fail(Error::ShapeMismatch, "last anchor input_frame must match input_frames", "anchors");
    }
    const double last_out = anchors.back().output_frame;
    if (last_out < 0.0 || last_out > static_cast<double>(MAX_OUTPUT_FRAMES)) {
        fail(Error::LimitExceeded, "target output frames exceed MAX_OUTPUT_FRAMES", "MAX_OUTPUT_FRAMES");
    }
    const std::uint64_t target_u64 = static_cast<std::uint64_t>(d_round(last_out));
    if (target_u64 > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES)) {
        fail(Error::LimitExceeded, "target output frames exceed MAX_OUTPUT_FRAMES", "MAX_OUTPUT_FRAMES");
    }
    return static_cast<std::size_t>(target_u64);
}

inline double warp_invert_out_to_in(const std::vector<WarpAnchor>& anchors, double out_pos) noexcept {
    if (out_pos <= 0.0) return 0.0;
    const std::size_t last = anchors.size() - 1u;
    if (out_pos >= anchors[last].output_frame) {
        const double din = anchors[last].input_frame - anchors[last - 1u].input_frame;
        const double dout = anchors[last].output_frame - anchors[last - 1u].output_frame;
        return anchors[last].input_frame + (out_pos - anchors[last].output_frame) * (din / dout);
    }
    std::size_t lo = 0u, hi = last;
    while (lo + 1u < hi) {
        const std::size_t mid = lo + (hi - lo) / 2u;
        if (anchors[mid].output_frame <= out_pos) lo = mid;
        else hi = mid;
    }
    const double dout = anchors[lo + 1u].output_frame - anchors[lo].output_frame;
    if (dout <= 0.0) return anchors[lo].input_frame;
    const double t = (out_pos - anchors[lo].output_frame) / dout;
    return anchors[lo].input_frame + t * (anchors[lo + 1u].input_frame - anchors[lo].input_frame);
}

inline std::vector<double> resample_deque_sinc(std::deque<double>& buf,
                                               std::uint64_t& buf_base,
                                               double& resample_pos,
                                               double step_ratio,
                                               bool is_flush,
                                               bool has_max_emit,
                                               std::size_t max_emit,
                                               WorkBudget& budget) {
    if (d_abs(step_ratio - 1.0) <= 1.0e-12) {
        const std::uint64_t target_base = static_cast<std::uint64_t>(d_round(d_max(resample_pos, 0.0)));
        if (target_base > buf_base) {
            const std::uint64_t diff = target_base - buf_base;
            const std::size_t skip = diff < static_cast<std::uint64_t>(buf.size())
                                         ? static_cast<std::size_t>(diff)
                                         : buf.size();
            if (skip > 0u) {
                budget.charge(static_cast<std::uint64_t>(skip));
                for (std::size_t i = 0u; i < skip; ++i) buf.pop_front();
                buf_base += static_cast<std::uint64_t>(skip);
            }
        }
        if (buf_base < target_base) return {};
        const std::size_t take = has_max_emit ? (std::min)(buf.size(), max_emit) : buf.size();
        std::vector<double> out;
        out.reserve(take);
        for (std::size_t i = 0u; i < take; ++i) {
            budget.charge(1u);
            const double s = buf.front();
            buf.pop_front();
            out.push_back(canonicalize_output_sample(s));
        }
        buf_base += static_cast<std::uint64_t>(take);
        resample_pos = static_cast<double>(buf_base);
        return out;
    }

    const double fc = d_min(1.0 / step_ratio, 1.0);
    std::vector<double> out;
    const std::size_t limit = has_max_emit ? max_emit : (std::numeric_limits<std::size_t>::max)();

    while (out.size() < limit) {
        budget.charge(1u);
        const double pos = resample_pos;
        const std::uint64_t center_global = static_cast<std::uint64_t>(d_floor(d_max(pos, 0.0)));
        const double frac = pos - static_cast<double>(center_global);
        const std::uint64_t right_needed = center_global + static_cast<std::uint64_t>(SINC_HALF_TAPS);
        const std::uint64_t avail_end = buf_base + static_cast<std::uint64_t>(buf.size());

        if (right_needed >= avail_end && !is_flush) break;

        double acc = 0.0;
        double weight_sum = 0.0;
        for (int k = -static_cast<int>(SINC_HALF_TAPS) + 1; k <= static_cast<int>(SINC_HALF_TAPS); ++k) {
            budget.charge(1u);
            double sample = 0.0;
            if (k >= 0) {
                const std::uint64_t idx_u = center_global + static_cast<std::uint64_t>(k);
                if (idx_u >= buf_base && idx_u < avail_end) {
                    sample = buf[static_cast<std::size_t>(idx_u - buf_base)];
                }
            } else {
                const std::uint64_t back = static_cast<std::uint64_t>(-k);
                if (center_global >= back) {
                    const std::uint64_t idx_u = center_global - back;
                    if (idx_u >= buf_base && idx_u < avail_end) {
                        sample = buf[static_cast<std::size_t>(idx_u - buf_base)];
                    }
                }
            }
            const double x = static_cast<double>(k) - frac;
            const double win = d_abs(x) >= static_cast<double>(SINC_HALF_TAPS)
                                   ? 0.0
                                   : 0.5 * (1.0 + d_cos(ATP_PI * x / static_cast<double>(SINC_HALF_TAPS)));
            const double sinc = d_abs(x) < 1.0e-12
                                    ? fc
                                    : d_sin(ATP_PI * fc * x) / (ATP_PI * x);
            const double w = sinc * win;
            acc += sample * w;
            weight_sum += w;
        }
        const double val = d_abs(weight_sum) > 1.0e-12 ? (acc / weight_sum) : 0.0;
        out.push_back(canonicalize_output_sample(val));
        resample_pos += step_ratio;

        const std::uint64_t keep_floor = static_cast<std::uint64_t>(d_floor(d_max(resample_pos, 0.0)));
        const std::uint64_t keep_from = keep_floor > static_cast<std::uint64_t>(SINC_HALF_TAPS)
                                            ? (keep_floor - static_cast<std::uint64_t>(SINC_HALF_TAPS))
                                            : 0ULL;
        if (keep_from > buf_base) {
            const std::uint64_t diff = keep_from - buf_base;
            const std::size_t drop = diff < static_cast<std::uint64_t>(buf.size())
                                         ? static_cast<std::size_t>(diff)
                                         : buf.size();
            if (drop > 0u) {
                budget.charge(static_cast<std::uint64_t>(drop));
                for (std::size_t i = 0u; i < drop; ++i) buf.pop_front();
                buf_base += static_cast<std::uint64_t>(drop);
            }
        }
    }
    return out;
}

} // namespace detail

// ============================================================================
// Self-Contained Iterative Radix-2 FFT / IFFT Public API
// ============================================================================

namespace detail {

// Shared FFT/IFFT public driver. ALL aliasing, shape and budget checks happen BEFORE any
// plan / scratch allocation (CWE-119 / CWE-400).
inline void fft_public_common(bool inverse,
                              std::size_t n,
                              const std::vector<double>& in_re,
                              const std::vector<double>& in_im,
                              std::vector<double>& out_re,
                              std::vector<double>& out_im,
                              WorkBudget& budget) {
    if (&in_re == &out_re || &in_re == &out_im || &in_im == &out_re || &in_im == &out_im ||
        &out_re == &out_im) {
        fail(Error::Aliasing, "FFT input/output buffers alias", "out");
    }
    FftPlan::validate_size(n);
    if (in_re.size() != n || (!in_im.empty() && in_im.size() != n)) {
        fail(Error::ShapeMismatch, inverse ? "IFFT input size mismatch" : "FFT input size mismatch", "in");
    }
    std::uint64_t total = fft_work_units(n, inverse);
    if (!checked_add_u64(total, static_cast<std::uint64_t>(n), total)) {
        fail(Error::CheckedOverflow, "FFT work overflow", "n");
    }
    budget.ensure(total);

    const FftPlan plan(n);
    std::vector<double> re(n, 0.0);
    std::vector<double> im(n, 0.0);
    for (std::size_t i = 0u; i < n; ++i) {
        budget.charge(1u);
        const double r = in_re[i];
        const double imv = in_im.empty() ? 0.0 : in_im[i];
        if (!d_isfinite(r) || !d_isfinite(imv)) {
            fail(Error::NonFiniteInput, inverse ? "non-finite IFFT input" : "non-finite FFT input", "in");
        }
        re[i] = r;
        im[i] = imv;
    }
    plan.exec_inplace(re, im, inverse, budget);
    out_re = std::move(re);
    out_im = std::move(im);
}

} // namespace detail

inline void fft_forward(std::size_t n,
                        const std::vector<double>& in_re,
                        const std::vector<double>& in_im,
                        std::vector<double>& out_re,
                        std::vector<double>& out_im,
                        WorkBudget& budget) {
    detail::fft_public_common(false, n, in_re, in_im, out_re, out_im, budget);
}

inline void fft_inverse(std::size_t n,
                        const std::vector<double>& in_re,
                        const std::vector<double>& in_im,
                        std::vector<double>& out_re,
                        std::vector<double>& out_im,
                        WorkBudget& budget) {
    detail::fft_public_common(true, n, in_re, in_im, out_re, out_im, budget);
}
// ============================================================================
// WsolaTimeStretcher
// ============================================================================

class WsolaTimeStretcher {
public:
    explicit WsolaTimeStretcher(const WsolaConfig& config = WsolaConfig())
        : config_(config.validate()),
          window_(detail::build_periodic_window(WindowType::Hann, config_.frame_size)),
          channels_state_(config_.channels, ChannelState(config_.frame_size)) {}

    WsolaTimeStretcher(const WsolaTimeStretcher&) = default;
    WsolaTimeStretcher& operator=(const WsolaTimeStretcher&) = default;

    WsolaTimeStretcher(WsolaTimeStretcher&& other) noexcept
        : config_(other.config_),
          window_(std::move(other.window_)),
          channels_state_(std::move(other.channels_state_)),
          total_in_frames_(other.total_in_frames_),
          total_out_frames_(other.total_out_frames_),
          target_out_frames_f_(other.target_out_frames_f_) {
        other.release_moved();
    }

    WsolaTimeStretcher& operator=(WsolaTimeStretcher&& other) noexcept {
        if (this != &other) {
            wipe();
            config_ = other.config_;
            window_ = std::move(other.window_);
            channels_state_ = std::move(other.channels_state_);
            total_in_frames_ = other.total_in_frames_;
            total_out_frames_ = other.total_out_frames_;
            target_out_frames_f_ = other.target_out_frames_f_;
            other.release_moved();
        }
        return *this;
    }

    ~WsolaTimeStretcher() { wipe(); }

    WsolaConfig config() const noexcept { return config_; }
    std::uint64_t total_in_frames() const noexcept { return total_in_frames_; }
    std::uint64_t total_out_frames() const noexcept { return total_out_frames_; }

    void set_time_ratio(double ratio) {
        const double r = validate_time_ratio(ratio);
        revive();
        const double unconsumed_in =
            static_cast<double>(total_in_frames_) - channels_state_[0].next_a_pos;
        target_out_frames_f_ = static_cast<double>(total_out_frames_) + unconsumed_in * r;
        config_.time_ratio = r;
    }

    void reset() noexcept {
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        try {
            revive();
        } catch (...) {
            return;  // allocation failure: stays safely in the moved-from state
        }
        for (auto& ch : channels_state_) ch.reset();
    }

    std::vector<double> process(const std::vector<double>& input) {
        revive();
        const std::size_t ch_count = config_.channels;
        if (input.size() % ch_count != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / ch_count;
        (void)checked_output_frames(input_frames, config_.time_ratio);
        if (input_frames == 0u) return {};

        const std::size_t buffered_before = channels_state_[0].in_buf.size();
        std::size_t projected_buf = 0u;
        if (!detail::checked_add_size(buffered_before, input_frames, projected_buf)) {
            detail::fail(Error::CheckedOverflow, "buffered_input_frames overflow", "buffered_input_frames");
        }
        if (projected_buf > MAX_BUFFERED_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "MAX_BUFFERED_INPUT_FRAMES exceeded", "MAX_BUFFERED_INPUT_FRAMES");
        }
        (void)detail::checked_projected_frames(
            projected_buf, config_.time_ratio, MAX_TIME_RATIO, MAX_BUFFERED_INPUT_FRAMES, "MAX_BUFFERED_INPUT_FRAMES");

        WorkBudget budget = WorkBudget::default_budget();
        auto planar = detail::deinterleave_and_validate(input.data(), input.size(), ch_count, budget);

        auto next_states = channels_state_;
        std::vector<std::vector<double>> ch_outputs;
        ch_outputs.reserve(ch_count);

        for (std::size_t c = 0u; c < ch_count; ++c) {
            budget.charge(1u);
            next_states[c].in_buf.insert(next_states[c].in_buf.end(), planar[c].begin(), planar[c].end());
            ch_outputs.push_back(run_hops(next_states[c], window_, config_.frame_size,
                                          config_.search_window, config_.time_ratio, false,
                                          nullptr, nullptr, budget));
        }

        const std::size_t out_frames = ch_outputs.empty() ? 0u : ch_outputs[0].size();
        for (const auto& ch_out : ch_outputs) {
            if (ch_out.size() != out_frames) {
                detail::fail(Error::ShapeMismatch, "channel output frame mismatch", "");
            }
        }
        auto out = detail::interleave_canonical_output(ch_outputs, out_frames, ch_count, budget);

        channels_state_ = std::move(next_states);
        total_in_frames_ += static_cast<std::uint64_t>(input_frames);
        target_out_frames_f_ += static_cast<double>(input_frames) * config_.time_ratio;
        total_out_frames_ += static_cast<std::uint64_t>(out_frames);
        return out;
    }

    std::vector<double> flush() {
        revive();
        if (total_in_frames_ == 0u && channels_state_[0].in_buf.empty()) return {};

        const std::uint64_t target_total =
            static_cast<std::uint64_t>(detail::d_round(detail::d_max(target_out_frames_f_, 0.0)));
        const std::uint64_t remaining_u64 = target_total > total_out_frames_
                                                ? (target_total - total_out_frames_)
                                                : 0ULL;
        if (remaining_u64 > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES)) {
            detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
        }
        const std::size_t remaining_frames = static_cast<std::size_t>(remaining_u64);
        const std::size_t ch_count = config_.channels;
        const std::size_t frame_size = config_.frame_size;
        const std::size_t hs = frame_size / 2u;
        const std::size_t search_window = config_.search_window;

        WorkBudget budget = WorkBudget::default_budget();
        auto next_states = channels_state_;
        std::vector<std::vector<double>> ch_outputs;
        ch_outputs.reserve(ch_count);

        for (auto& state : next_states) {
            budget.charge(1u);
            auto out_ch = run_hops(state, window_, frame_size, search_window,
                                   config_.time_ratio, true, nullptr, nullptr, budget);
            while (out_ch.size() < remaining_frames) {
                budget.charge(1u);
                const std::uint64_t a_nom_global =
                    static_cast<std::uint64_t>(detail::d_round(detail::d_max(state.next_a_pos, 0.0)));
                const std::size_t a_nom_local = a_nom_global > state.in_base
                                                    ? static_cast<std::size_t>(a_nom_global - state.in_base)
                                                    : 0u;
                const std::size_t needed = a_nom_local + search_window + frame_size;
                if (state.in_buf.size() < needed) {
                    const std::size_t pad = needed - state.in_buf.size();
                    budget.charge(static_cast<std::uint64_t>(pad));
                    state.in_buf.resize(needed, 0.0);
                }
                auto hop_out = run_hops(state, window_, frame_size, search_window,
                                        config_.time_ratio, true, nullptr, nullptr, budget);
                if (hop_out.empty()) {
                    const std::size_t need = remaining_frames - out_ch.size();
                    const std::size_t take = (std::min)(need, hs);
                    for (std::size_t i = 0u; i < take; ++i) {
                        budget.charge(1u);
                        const double sample = state.ola_norm[i] > 1.0e-12
                                                  ? (state.ola_buf[i] / state.ola_norm[i])
                                                  : state.ola_buf[i];
                        out_ch.push_back(canonicalize_output_sample(sample));
                    }
                    if (take < need) {
                        budget.charge(static_cast<std::uint64_t>(remaining_frames - out_ch.size()));
                        out_ch.resize(remaining_frames, 0.0);
                    }
                    break;
                }
                out_ch.insert(out_ch.end(), hop_out.begin(), hop_out.end());
            }
            if (out_ch.size() > remaining_frames) out_ch.resize(remaining_frames);
            ch_outputs.push_back(std::move(out_ch));
        }

        auto out = detail::interleave_canonical_output(ch_outputs, remaining_frames, ch_count, budget);
        for (auto& s : next_states) s.reset();
        channels_state_ = std::move(next_states);
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        return out;
    }

    static std::vector<double> render_offline(const WsolaConfig& config,
                                              const std::vector<double>& input) {
        const WsolaConfig validated = config.validate();
        if (input.size() % validated.channels != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / validated.channels;
        (void)checked_output_frames(input_frames, validated.time_ratio);
        if (input_frames == 0u) return {};
        WsolaTimeStretcher proc(validated);
        auto out = proc.process(input);
        auto tail = proc.flush();
        out.insert(out.end(), tail.begin(), tail.end());
        return out;
    }

    struct ChannelState {
        explicit ChannelState(std::size_t frame_size)
            : ola_buf(frame_size, 0.0),
              ola_norm(frame_size, 0.0),
              ref_overlap(frame_size / 2u, 0.0) {}

        ChannelState(const ChannelState&) = default;
        ChannelState& operator=(const ChannelState&) = default;

        ChannelState(ChannelState&& o) noexcept
            : in_buf(std::move(o.in_buf)),
              in_base(o.in_base),
              next_a_pos(o.next_a_pos),
              ola_buf(std::move(o.ola_buf)),
              ola_norm(std::move(o.ola_norm)),
              ref_overlap(std::move(o.ref_overlap)),
              initialized(o.initialized) {
            o.release_moved();
        }

        ChannelState& operator=(ChannelState&& o) noexcept {
            if (this != &o) {
                wipe();
                in_buf = std::move(o.in_buf);
                in_base = o.in_base;
                next_a_pos = o.next_a_pos;
                ola_buf = std::move(o.ola_buf);
                ola_norm = std::move(o.ola_norm);
                ref_overlap = std::move(o.ref_overlap);
                initialized = o.initialized;
                o.release_moved();
            }
            return *this;
        }

        ~ChannelState() { wipe(); }

        void wipe() noexcept {
            detail::secure_zero_deque(in_buf);
            detail::secure_zero_vec(ola_buf);
            detail::secure_zero_vec(ola_norm);
            detail::secure_zero_vec(ref_overlap);
        }

        void release_moved() noexcept {
            in_buf.clear();
            in_base = 0u;
            next_a_pos = 0.0;
            ola_buf.clear();
            ola_norm.clear();
            ref_overlap.clear();
            initialized = false;
        }

        void reset() noexcept {
            in_buf.clear();
            in_base = 0u;
            next_a_pos = 0.0;
            std::fill(ola_buf.begin(), ola_buf.end(), 0.0);
            std::fill(ola_norm.begin(), ola_norm.end(), 0.0);
            std::fill(ref_overlap.begin(), ref_overlap.end(), 0.0);
            initialized = false;
        }

        std::deque<double> in_buf;
        std::uint64_t in_base = 0u;
        double next_a_pos = 0.0;
        std::vector<double> ola_buf;
        std::vector<double> ola_norm;
        std::vector<double> ref_overlap;
        bool initialized = false;
    };

    static std::vector<double> run_hops(ChannelState& state,
                                        const std::vector<double>& window,
                                        std::size_t frame_size,
                                        std::size_t search_window,
                                        double time_ratio,
                                        bool allow_edge_search,
                                        const std::vector<WarpAnchor>* warp_anchors,
                                        std::uint64_t* warp_out_cursor,
                                        WorkBudget& budget) {
        const std::size_t hs = frame_size / 2u;
        const double ha_f = static_cast<double>(hs) / time_ratio;
        std::vector<double> emitted;

        for (;;) {
            budget.charge(1u);
            const std::uint64_t a_nom_global =
                static_cast<std::uint64_t>(detail::d_round(detail::d_max(state.next_a_pos, 0.0)));
            if (a_nom_global < state.in_base) break;
            const std::size_t a_nom_local = static_cast<std::size_t>(a_nom_global - state.in_base);
            const std::size_t required_end = allow_edge_search
                                                 ? (a_nom_local + frame_size)
                                                 : (a_nom_local + search_window + frame_size);
            if (state.in_buf.size() < required_end) break;

            if (!state.initialized) {
                for (std::size_t i = 0u; i < hs; ++i) {
                    budget.charge(1u);
                    emitted.push_back(canonicalize_output_sample(state.in_buf[i]));
                }
                for (std::size_t i = 0u; i < hs; ++i) {
                    budget.charge(1u);
                    const std::size_t idx = hs + i;
                    state.ola_buf[i] = state.in_buf[idx] * window[idx];
                    state.ola_norm[i] = window[idx];
                    state.ref_overlap[i] = state.in_buf[idx];
                }
                for (std::size_t i = hs; i < frame_size; ++i) {
                    state.ola_buf[i] = 0.0;
                    state.ola_norm[i] = 0.0;
                }
                state.initialized = true;
                if (warp_anchors != nullptr && warp_out_cursor != nullptr) {
                    *warp_out_cursor += static_cast<std::uint64_t>(hs);
                    state.next_a_pos = detail::warp_invert_out_to_in(
                        *warp_anchors, static_cast<double>(*warp_out_cursor));
                } else {
                    state.next_a_pos += ha_f;
                }
                trim_consumed(state, search_window, budget);
                continue;
            }

            const std::size_t max_valid_start = state.in_buf.size() - frame_size;
            const std::size_t min_cand = a_nom_local > search_window ? (a_nom_local - search_window) : 0u;
            const std::size_t max_cand = (std::min)(a_nom_local + search_window, max_valid_start);
            if (min_cand > max_cand) break;

            double e_ref = 0.0;
            for (double r : state.ref_overlap) {
                budget.charge(1u);
                e_ref += r * r;
            }

            std::size_t best_cand = (std::min)((std::max)(a_nom_local, min_cand), max_cand);
            double best_score = -DBL_MAX;
            std::size_t best_dist = (std::numeric_limits<std::size_t>::max)();

            for (std::size_t cand = min_cand; cand <= max_cand; ++cand) {
                budget.charge(1u);
                double num = 0.0;
                double e_cand = 0.0;
                for (std::size_t k = 0u; k < hs; ++k) {
                    budget.charge(1u);
                    const double c_val = state.in_buf[cand + k];
                    const double r_val = state.ref_overlap[k];
                    num += c_val * r_val;
                    e_cand += c_val * c_val;
                }
                double score = 0.0;
                if (e_ref <= 1.0e-24 && e_cand <= 1.0e-24) {
                    score = 1.0;
                } else {
                    const double denom = detail::d_sqrt(e_cand * e_ref);
                    if (denom > 1.0e-24 && detail::d_isfinite(denom)) score = num / denom;
                }
                const std::size_t dist = detail::abs_diff_size(cand, a_nom_local);
                if (score > best_score + 1.0e-12 ||
                    (detail::d_abs(score - best_score) <= 1.0e-12 && dist < best_dist)) {
                    best_score = score;
                    best_cand = cand;
                    best_dist = dist;
                }
            }

            for (std::size_t i = 0u; i < frame_size; ++i) {
                budget.charge(1u);
                state.ola_buf[i] += state.in_buf[best_cand + i] * window[i];
                state.ola_norm[i] += window[i];
            }
            for (std::size_t i = 0u; i < hs; ++i) {
                budget.charge(1u);
                const double val = state.ola_norm[i] > 1.0e-12
                                       ? (state.ola_buf[i] / state.ola_norm[i])
                                       : state.ola_buf[i];
                emitted.push_back(canonicalize_output_sample(detail::flush_denormal_unchecked(val)));
            }
            for (std::size_t i = 0u; i < hs; ++i) {
                budget.charge(1u);
                state.ola_buf[i] = state.ola_buf[i + hs];
                state.ola_norm[i] = state.ola_norm[i + hs];
                state.ola_buf[i + hs] = 0.0;
                state.ola_norm[i + hs] = 0.0;
            }
            for (std::size_t i = 0u; i < hs; ++i) {
                budget.charge(1u);
                state.ref_overlap[i] = state.in_buf[best_cand + hs + i];
            }
            if (warp_anchors != nullptr && warp_out_cursor != nullptr) {
                *warp_out_cursor += static_cast<std::uint64_t>(hs);
                state.next_a_pos = detail::warp_invert_out_to_in(
                    *warp_anchors, static_cast<double>(*warp_out_cursor));
            } else {
                state.next_a_pos += ha_f;
            }
            trim_consumed(state, search_window, budget);
        }
        return emitted;
    }

private:
    // Moved-from objects are rebuilt from the retained (POD) config on demand, so no public
    // method ever dereferences an empty `channels_state_[0]`.
    void revive() {
        if (channels_state_.size() == config_.channels && window_.size() == config_.frame_size &&
            !channels_state_.empty()) {
            return;
        }
        std::vector<double> win = detail::build_periodic_window(WindowType::Hann, config_.frame_size);
        std::vector<ChannelState> states(config_.channels, ChannelState(config_.frame_size));
        window_ = std::move(win);
        channels_state_ = std::move(states);
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
    }

    void release_moved() noexcept {
        window_.clear();
        channels_state_.clear();
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
    }

    void wipe() noexcept {
        detail::secure_zero_vec(window_);
        // ChannelState destructors zero their own buffers.
    }

    friend class TimePitchProcessor;

    static void trim_consumed(ChannelState& state,
                              std::size_t search_window,
                              WorkBudget& budget) {
        const std::uint64_t pos_floor =
            static_cast<std::uint64_t>(detail::d_floor(detail::d_max(state.next_a_pos, 0.0)));
        const std::uint64_t keep_from = pos_floor > static_cast<std::uint64_t>(search_window)
                                            ? (pos_floor - static_cast<std::uint64_t>(search_window))
                                            : 0ULL;
        if (keep_from > state.in_base) {
            const std::uint64_t diff = keep_from - state.in_base;
            const std::size_t drop = diff < static_cast<std::uint64_t>(state.in_buf.size())
                                         ? static_cast<std::size_t>(diff)
                                         : state.in_buf.size();
            if (drop > 0u) {
                budget.charge(static_cast<std::uint64_t>(drop));
                for (std::size_t i = 0u; i < drop; ++i) state.in_buf.pop_front();
                state.in_base += static_cast<std::uint64_t>(drop);
            }
        }
    }

    WsolaConfig config_;
    std::vector<double> window_;
    std::vector<ChannelState> channels_state_;
    std::uint64_t total_in_frames_ = 0u;
    std::uint64_t total_out_frames_ = 0u;
    double target_out_frames_f_ = 0.0;
};

// ============================================================================
// PhaseVocoder (Phase-Locked, Transient Reset, Sinc Resampling & Formants)
// ============================================================================

class PhaseVocoder {
public:
    explicit PhaseVocoder(const PhaseVocoderConfig& config = PhaseVocoderConfig())
        : config_(config.validate()),
          window_(detail::build_periodic_window(config_.window, config_.frame_size)),
          fft_(config_.frame_size),
          scratch_(config_.frame_size),
          channels_state_(config_.channels, ChannelState(config_.frame_size)) {}

    PhaseVocoder(const PhaseVocoder&) = default;
    PhaseVocoder& operator=(const PhaseVocoder&) = default;

    PhaseVocoder(PhaseVocoder&& other) noexcept
        : config_(other.config_),
          window_(std::move(other.window_)),
          fft_(std::move(other.fft_)),
          scratch_(std::move(other.scratch_)),
          channels_state_(std::move(other.channels_state_)),
          total_in_frames_(other.total_in_frames_),
          total_out_frames_(other.total_out_frames_),
          target_out_frames_f_(other.target_out_frames_f_),
          target_pv_frames_f_(other.target_pv_frames_f_) {
        other.release_moved();
    }

    PhaseVocoder& operator=(PhaseVocoder&& other) noexcept {
        if (this != &other) {
            wipe();
            config_ = other.config_;
            window_ = std::move(other.window_);
            fft_ = std::move(other.fft_);
            scratch_ = std::move(other.scratch_);
            channels_state_ = std::move(other.channels_state_);
            total_in_frames_ = other.total_in_frames_;
            total_out_frames_ = other.total_out_frames_;
            target_out_frames_f_ = other.target_out_frames_f_;
            target_pv_frames_f_ = other.target_pv_frames_f_;
            other.release_moved();
        }
        return *this;
    }

    ~PhaseVocoder() { wipe(); }

    PhaseVocoderConfig config() const noexcept { return config_; }
    std::uint64_t total_in_frames() const noexcept { return total_in_frames_; }
    std::uint64_t total_out_frames() const noexcept { return total_out_frames_; }

    void set_time_ratio(double ratio) {
        const double r = validate_time_ratio(ratio);
        revive();
        reprice_targets(r, config_.pitch_semitones);
        config_.time_ratio = r;
    }

    void set_pitch_semitones(double semitones) {
        const double p = validate_pitch_semitones(semitones);
        revive();
        reprice_targets(config_.time_ratio, p);
        config_.pitch_semitones = p;
    }

    void set_preserve_formants(bool preserve, std::size_t lifter_order = 0u) {
        if (lifter_order > config_.frame_size / 4u) {
            detail::fail(Error::OutOfRange, "formant_lifter_order exceeds frame_size/4", "formant_lifter_order");
        }
        config_.preserve_formants = preserve;
        config_.formant_lifter_order = lifter_order;
    }

    void reset() noexcept {
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        target_pv_frames_f_ = 0.0;
        try {
            revive();
        } catch (...) {
            return;  // allocation failure: stays safely in the moved-from state
        }
        for (auto& ch : channels_state_) ch.reset();
    }

    std::vector<double> process(const std::vector<double>& input) {
        revive();
        const std::size_t ch_count = config_.channels;
        if (input.size() % ch_count != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / ch_count;
        (void)checked_output_frames(input_frames, config_.time_ratio);
        const double pf = pitch_factor();
        const double pv_stretch = config_.time_ratio * pf;
        (void)detail::checked_projected_frames(
            input_frames, pv_stretch, detail::MAX_PV_STRETCH, MAX_INPUT_FRAMES, "MAX_INPUT_FRAMES");
        if (input_frames == 0u) return {};

        const std::size_t buffered_before = channels_state_[0].in_buf.size();
        std::size_t projected_buf = 0u;
        if (!detail::checked_add_size(buffered_before, input_frames, projected_buf)) {
            detail::fail(Error::CheckedOverflow, "buffered_input_frames overflow", "buffered_input_frames");
        }
        if (projected_buf > MAX_BUFFERED_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "MAX_BUFFERED_INPUT_FRAMES exceeded", "MAX_BUFFERED_INPUT_FRAMES");
        }
        (void)detail::checked_projected_frames(
            projected_buf, config_.time_ratio, MAX_TIME_RATIO, MAX_BUFFERED_INPUT_FRAMES, "MAX_BUFFERED_INPUT_FRAMES");
        (void)detail::checked_projected_frames(
            projected_buf, pv_stretch, detail::MAX_PV_STRETCH, MAX_BUFFERED_INPUT_FRAMES, "MAX_BUFFERED_INPUT_FRAMES");

        WorkBudget budget = WorkBudget::default_budget();
        auto planar = detail::deinterleave_and_validate(input.data(), input.size(), ch_count, budget);

        auto next_states = channels_state_;
        Scratch next_scratch = scratch_;
        std::vector<std::vector<double>> ch_outputs;
        ch_outputs.reserve(ch_count);

        for (std::size_t c = 0u; c < ch_count; ++c) {
            budget.charge(1u);
            next_states[c].in_buf.insert(next_states[c].in_buf.end(), planar[c].begin(), planar[c].end());
            run_hops(next_states[c], window_, fft_, next_scratch, config_,
                     pv_stretch, pf, nullptr, budget);
            ch_outputs.push_back(detail::resample_deque_sinc(
                next_states[c].pv_out_buf, next_states[c].pv_out_base,
                next_states[c].resample_pos, pf, false, false, 0u, budget));
        }

        const std::size_t out_frames = ch_outputs.empty() ? 0u : ch_outputs[0].size();
        for (const auto& ch_out : ch_outputs) {
            if (ch_out.size() != out_frames) {
                detail::fail(Error::ShapeMismatch, "channel output frame mismatch", "");
            }
        }
        auto out = detail::interleave_canonical_output(ch_outputs, out_frames, ch_count, budget);

        channels_state_ = std::move(next_states);
        scratch_ = std::move(next_scratch);
        total_in_frames_ += static_cast<std::uint64_t>(input_frames);
        target_out_frames_f_ += static_cast<double>(input_frames) * config_.time_ratio;
        target_pv_frames_f_ += static_cast<double>(input_frames) * pv_stretch;
        total_out_frames_ += static_cast<std::uint64_t>(out_frames);
        return out;
    }

    std::vector<double> flush() {
        revive();
        if (total_in_frames_ == 0u && channels_state_[0].in_buf.empty()) return {};

        const std::uint64_t target_total =
            static_cast<std::uint64_t>(detail::d_round(detail::d_max(target_out_frames_f_, 0.0)));
        const std::uint64_t remaining_u64 = target_total > total_out_frames_
                                                ? (target_total - total_out_frames_)
                                                : 0ULL;
        if (remaining_u64 > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES)) {
            detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
        }
        const std::size_t remaining_frames = static_cast<std::size_t>(remaining_u64);
        const double pf = pitch_factor();
        const double pv_stretch = config_.time_ratio * pf;
        const std::uint64_t target_pv_total =
            static_cast<std::uint64_t>(detail::d_round(detail::d_max(target_pv_frames_f_, 0.0)));
        const std::uint64_t needed_pv_total =
            target_pv_total + static_cast<std::uint64_t>(detail::SINC_HALF_TAPS) + 16ULL;

        const std::size_t ch_count = config_.channels;
        const std::size_t frame_size = config_.frame_size;

        WorkBudget budget = WorkBudget::default_budget();
        auto next_states = channels_state_;
        Scratch next_scratch = scratch_;
        std::vector<std::vector<double>> ch_outputs;
        ch_outputs.reserve(ch_count);

        for (auto& state : next_states) {
            budget.charge(1u);
            const std::uint64_t remaining_pv = needed_pv_total > state.pv_out_base
                                                   ? (needed_pv_total - state.pv_out_base)
                                                   : 0ULL;
            if (remaining_pv > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES) + 64ULL) {
                detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
            }
            while (state.pv_out_base + static_cast<std::uint64_t>(state.pv_out_buf.size()) < needed_pv_total) {
                budget.charge(1u);
                const std::uint64_t a_nom_global =
                    static_cast<std::uint64_t>(detail::d_round(detail::d_max(state.next_a_pos, 0.0)));
                const std::size_t a_nom_local = a_nom_global > state.in_base
                                                    ? static_cast<std::size_t>(a_nom_global - state.in_base)
                                                    : 0u;
                const std::size_t min_len = a_nom_local + frame_size;
                if (state.in_buf.size() < min_len) {
                    const std::size_t pad = min_len - state.in_buf.size();
                    budget.charge(static_cast<std::uint64_t>(pad));
                    state.in_buf.resize(min_len, 0.0);
                }
                const std::size_t before = state.pv_out_buf.size();
                run_hops(state, window_, fft_, next_scratch, config_,
                         pv_stretch, pf, nullptr, budget);
                if (state.pv_out_buf.size() == before) {
                    const std::uint64_t avail = state.pv_out_base + static_cast<std::uint64_t>(state.pv_out_buf.size());
                    const std::size_t missing = needed_pv_total > avail
                                                    ? static_cast<std::size_t>(needed_pv_total - avail)
                                                    : 0u;
                    const std::size_t take = (std::min)(missing, frame_size);
                    for (std::size_t i = 0u; i < take; ++i) {
                        budget.charge(1u);
                        const double v = state.ola_norm[i] > detail::COLA_NORM_FLOOR
                                             ? (state.ola_buf[i] / state.ola_norm[i])
                                             : state.ola_buf[i];
                        state.pv_out_buf.push_back(detail::flush_denormal_unchecked(v));
                    }
                    if (take < missing) {
                        const std::size_t pad = missing - take;
                        budget.charge(static_cast<std::uint64_t>(pad));
                        state.pv_out_buf.resize(state.pv_out_buf.size() + pad, 0.0);
                    }
                    break;
                }
            }
            auto out_ch = detail::resample_deque_sinc(
                state.pv_out_buf, state.pv_out_base, state.resample_pos,
                pf, true, true, remaining_frames, budget);
            if (out_ch.size() > remaining_frames) out_ch.resize(remaining_frames);
            ch_outputs.push_back(std::move(out_ch));
        }

        auto out = detail::interleave_canonical_output(ch_outputs, remaining_frames, ch_count, budget);
        for (auto& s : next_states) s.reset();
        channels_state_ = std::move(next_states);
        scratch_ = std::move(next_scratch);
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        target_pv_frames_f_ = 0.0;
        return out;
    }

    static std::vector<double> render_offline(const PhaseVocoderConfig& config,
                                              const std::vector<double>& input) {
        const PhaseVocoderConfig validated = config.validate();
        if (input.size() % validated.channels != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / validated.channels;
        (void)checked_output_frames(input_frames, validated.time_ratio);
        const double pf = detail::d_pow2(validated.pitch_semitones / 12.0);
        (void)detail::checked_projected_frames(
            input_frames, validated.time_ratio * pf, detail::MAX_PV_STRETCH, MAX_INPUT_FRAMES, "MAX_INPUT_FRAMES");
        if (input_frames == 0u) return {};
        PhaseVocoder proc(validated);
        auto out = proc.process(input);
        auto tail = proc.flush();
        out.insert(out.end(), tail.begin(), tail.end());
        return out;
    }

    struct Scratch {
        explicit Scratch(std::size_t frame_size)
            : fft_re(frame_size, 0.0),
              fft_im(frame_size, 0.0),
              mag(frame_size / 2u + 1u, 0.0),
              phase(frame_size / 2u + 1u, 0.0),
              synth_phase(frame_size / 2u + 1u, 0.0),
              is_peak(frame_size / 2u + 1u, 0u),
              nearest_peak(frame_size / 2u + 1u, 0u),
              env(frame_size / 2u + 1u, 0.0) {}

        Scratch(const Scratch&) = default;
        Scratch& operator=(const Scratch&) = default;

        Scratch(Scratch&& o) noexcept
            : fft_re(std::move(o.fft_re)),
              fft_im(std::move(o.fft_im)),
              mag(std::move(o.mag)),
              phase(std::move(o.phase)),
              synth_phase(std::move(o.synth_phase)),
              is_peak(std::move(o.is_peak)),
              nearest_peak(std::move(o.nearest_peak)),
              env(std::move(o.env)) {
            o.release_moved();
        }

        Scratch& operator=(Scratch&& o) noexcept {
            if (this != &o) {
                wipe();
                fft_re = std::move(o.fft_re);
                fft_im = std::move(o.fft_im);
                mag = std::move(o.mag);
                phase = std::move(o.phase);
                synth_phase = std::move(o.synth_phase);
                is_peak = std::move(o.is_peak);
                nearest_peak = std::move(o.nearest_peak);
                env = std::move(o.env);
                o.release_moved();
            }
            return *this;
        }

        ~Scratch() { wipe(); }

        void wipe() noexcept {
            detail::secure_zero_vec(fft_re);
            detail::secure_zero_vec(fft_im);
            detail::secure_zero_vec(mag);
            detail::secure_zero_vec(phase);
            detail::secure_zero_vec(synth_phase);
            detail::secure_zero_vec(is_peak);
            detail::secure_zero_vec(nearest_peak);
            detail::secure_zero_vec(env);
        }

        void release_moved() noexcept {
            fft_re.clear();
            fft_im.clear();
            mag.clear();
            phase.clear();
            synth_phase.clear();
            is_peak.clear();
            nearest_peak.clear();
            env.clear();
        }

        std::vector<double> fft_re;
        std::vector<double> fft_im;
        std::vector<double> mag;
        std::vector<double> phase;
        std::vector<double> synth_phase;
        std::vector<unsigned char> is_peak;
        std::vector<std::size_t> nearest_peak;
        std::vector<double> env;
    };

    struct ChannelState {
        explicit ChannelState(std::size_t frame_size)
            : ola_buf(frame_size * 2u, 0.0),
              ola_norm(frame_size * 2u, 0.0),
              prev_phase(frame_size / 2u + 1u, 0.0),
              prev_synth_phase(frame_size / 2u + 1u, 0.0),
              prev_mag(frame_size / 2u + 1u, 0.0) {}

        ChannelState(const ChannelState&) = default;
        ChannelState& operator=(const ChannelState&) = default;

        ChannelState(ChannelState&& o) noexcept
            : in_buf(std::move(o.in_buf)),
              in_base(o.in_base),
              next_a_pos(o.next_a_pos),
              prev_a_pos(o.prev_a_pos),
              next_s_pos(o.next_s_pos),
              prev_s_pos(o.prev_s_pos),
              ola_buf(std::move(o.ola_buf)),
              ola_norm(std::move(o.ola_norm)),
              prev_phase(std::move(o.prev_phase)),
              prev_synth_phase(std::move(o.prev_synth_phase)),
              prev_mag(std::move(o.prev_mag)),
              flux_ema(o.flux_ema),
              initialized(o.initialized),
              pv_out_buf(std::move(o.pv_out_buf)),
              pv_out_base(o.pv_out_base),
              resample_pos(o.resample_pos) {
            o.release_moved();
        }

        ChannelState& operator=(ChannelState&& o) noexcept {
            if (this != &o) {
                wipe();
                in_buf = std::move(o.in_buf);
                in_base = o.in_base;
                next_a_pos = o.next_a_pos;
                prev_a_pos = o.prev_a_pos;
                next_s_pos = o.next_s_pos;
                prev_s_pos = o.prev_s_pos;
                ola_buf = std::move(o.ola_buf);
                ola_norm = std::move(o.ola_norm);
                prev_phase = std::move(o.prev_phase);
                prev_synth_phase = std::move(o.prev_synth_phase);
                prev_mag = std::move(o.prev_mag);
                flux_ema = o.flux_ema;
                initialized = o.initialized;
                pv_out_buf = std::move(o.pv_out_buf);
                pv_out_base = o.pv_out_base;
                resample_pos = o.resample_pos;
                o.release_moved();
            }
            return *this;
        }

        ~ChannelState() { wipe(); }

        void wipe() noexcept {
            detail::secure_zero_deque(in_buf);
            detail::secure_zero_vec(ola_buf);
            detail::secure_zero_vec(ola_norm);
            detail::secure_zero_vec(prev_phase);
            detail::secure_zero_vec(prev_synth_phase);
            detail::secure_zero_vec(prev_mag);
            detail::secure_zero_deque(pv_out_buf);
        }

        void release_moved() noexcept {
            in_buf.clear();
            in_base = 0u;
            next_a_pos = 0.0;
            prev_a_pos = 0u;
            next_s_pos = 0.0;
            prev_s_pos = 0u;
            ola_buf.clear();
            ola_norm.clear();
            prev_phase.clear();
            prev_synth_phase.clear();
            prev_mag.clear();
            flux_ema = 0.0;
            initialized = false;
            pv_out_buf.clear();
            pv_out_base = 0u;
            resample_pos = 0.0;
        }

        void reset() noexcept {
            in_buf.clear();
            in_base = 0u;
            next_a_pos = 0.0;
            prev_a_pos = 0u;
            next_s_pos = 0.0;
            prev_s_pos = 0u;
            std::fill(ola_buf.begin(), ola_buf.end(), 0.0);
            std::fill(ola_norm.begin(), ola_norm.end(), 0.0);
            std::fill(prev_phase.begin(), prev_phase.end(), 0.0);
            std::fill(prev_synth_phase.begin(), prev_synth_phase.end(), 0.0);
            std::fill(prev_mag.begin(), prev_mag.end(), 0.0);
            flux_ema = 0.0;
            initialized = false;
            pv_out_buf.clear();
            pv_out_base = 0u;
            resample_pos = 0.0;
        }

        std::deque<double> in_buf;
        std::uint64_t in_base = 0u;
        double next_a_pos = 0.0;
        std::uint64_t prev_a_pos = 0u;
        double next_s_pos = 0.0;
        std::uint64_t prev_s_pos = 0u;
        std::vector<double> ola_buf;
        std::vector<double> ola_norm;
        std::vector<double> prev_phase;
        std::vector<double> prev_synth_phase;
        std::vector<double> prev_mag;
        double flux_ema = 0.0;
        bool initialized = false;
        std::deque<double> pv_out_buf;
        std::uint64_t pv_out_base = 0u;
        double resample_pos = 0.0;
    };

    static void apply_formants(const detail::FftPlan& fft,
                               Scratch& sc,
                               const PhaseVocoderConfig& cfg,
                               double pitch_factor,
                               WorkBudget& budget) {
        if (!cfg.preserve_formants || detail::d_abs(pitch_factor - 1.0) <= 1.0e-12) return;
        const std::size_t n = cfg.frame_size;
        const std::size_t bins = n / 2u + 1u;
        std::size_t lifter = 0u;
        if (cfg.formant_lifter_order > 0u) {
            lifter = (std::min)(cfg.formant_lifter_order, n / 4u);
        } else {
            const double auto_l = detail::d_round(cfg.sample_rate_hz * 0.0025);
            const std::size_t l_sz = auto_l > 0.0 ? static_cast<std::size_t>(auto_l) : 4u;
            lifter = (std::min)((std::max)(l_sz, static_cast<std::size_t>(4u)), n / 8u);
        }
        for (std::size_t k = 0u; k < bins; ++k) {
            budget.charge(1u);
            const double m = sc.mag[k] > 1.0e-12 ? sc.mag[k] : 1.0e-12;
            const double lm = detail::d_ln(m);
            sc.fft_re[k] = lm;
            sc.fft_im[k] = 0.0;
            if (k > 0u && k + 1u < bins) {
                sc.fft_re[n - k] = lm;
                sc.fft_im[n - k] = 0.0;
            }
        }
        fft.exec_inplace(sc.fft_re, sc.fft_im, true, budget);

        sc.fft_im[0] = 0.0;
        for (std::size_t k = 1u; k <= n / 2u; ++k) {
            budget.charge(1u);
            if (k <= lifter) {
                const double w = 0.5 * (1.0 + detail::d_cos(detail::ATP_PI * static_cast<double>(k) /
                                                             static_cast<double>(lifter + 1u)));
                sc.fft_re[k] *= w;
                sc.fft_im[k] = 0.0;
                if (k < n / 2u) { sc.fft_re[n - k] *= w; sc.fft_im[n - k] = 0.0; }
            } else {
                sc.fft_re[k] = 0.0;
                sc.fft_im[k] = 0.0;
                if (k < n / 2u) { sc.fft_re[n - k] = 0.0; sc.fft_im[n - k] = 0.0; }
            }
        }
        fft.exec_inplace(sc.fft_re, sc.fft_im, false, budget);

        for (std::size_t k = 0u; k < bins; ++k) {
            budget.charge(1u);
            sc.env[k] = detail::d_exp(detail::d_clamp(sc.fft_re[k], -40.0, 40.0));
        }
        for (std::size_t k = 0u; k < bins; ++k) {
            budget.charge(1u);
            const double target_k = static_cast<double>(k) * pitch_factor;
            double env_target = 0.0;
            if (target_k >= static_cast<double>(bins - 1u)) {
                env_target = sc.env[bins - 1u];
            } else {
                const std::size_t idx = static_cast<std::size_t>(detail::d_floor(target_k));
                const double frac = target_k - static_cast<double>(idx);
                env_target = sc.env[idx] * (1.0 - frac) + sc.env[idx + 1u] * frac;
            }
            const double env_curr = sc.env[k] > 1.0e-12 ? sc.env[k] : 1.0e-12;
            const double gain = detail::d_clamp(env_target / env_curr, 0.0625, 16.0);
            sc.mag[k] *= gain;
        }
    }

    static void run_hops(ChannelState& state,
                         const std::vector<double>& window,
                         const detail::FftPlan& fft,
                         Scratch& sc,
                         const PhaseVocoderConfig& cfg,
                         double pv_stretch,
                         double pitch_factor,
                         const std::vector<WarpAnchor>* warp_anchors,
                         WorkBudget& budget) {
        const std::size_t frame_size = cfg.frame_size;
        const std::size_t bins = frame_size / 2u + 1u;
        const std::size_t base_hop = (frame_size / 4u) > 0u ? (frame_size / 4u) : 1u;
        const double ha_f = pv_stretch >= 1.0 ? (static_cast<double>(base_hop) / pv_stretch)
                                              : static_cast<double>(base_hop);
        const double hs_f = pv_stretch >= 1.0 ? static_cast<double>(base_hop)
                                              : (static_cast<double>(base_hop) * pv_stretch);

        for (;;) {
            budget.charge(1u);
            const std::uint64_t a_curr =
                static_cast<std::uint64_t>(detail::d_round(detail::d_max(state.next_a_pos, 0.0)));
            if (a_curr < state.in_base) break;
            const std::size_t a_local = static_cast<std::size_t>(a_curr - state.in_base);
            if (a_local + frame_size > state.in_buf.size()) break;

            const std::uint64_t s_curr =
                static_cast<std::uint64_t>(detail::d_round(detail::d_max(state.next_s_pos, 0.0)));
            const std::size_t hs_actual = !state.initialized
                                              ? 0u
                                              : (std::min)(static_cast<std::size_t>(s_curr > state.prev_s_pos ? s_curr - state.prev_s_pos : 0ULL),
                                                           frame_size / 2u);
            const std::size_t ha_actual = !state.initialized
                                              ? 0u
                                              : static_cast<std::size_t>(a_curr > state.prev_a_pos ? a_curr - state.prev_a_pos : 0ULL);

            for (std::size_t i = 0u; i < frame_size; ++i) {
                budget.charge(1u);
                sc.fft_re[i] = state.in_buf[a_local + i] * window[i];
                sc.fft_im[i] = 0.0;
            }
            fft.exec_inplace(sc.fft_re, sc.fft_im, false, budget);

            double pos_flux = 0.0;
            double total_mag = 0.0;
            for (std::size_t k = 0u; k < bins; ++k) {
                budget.charge(1u);
                const double re = sc.fft_re[k];
                const double im = sc.fft_im[k];
                if (!detail::d_isfinite(re) || !detail::d_isfinite(im)) {
                    detail::fail(Error::NonFiniteOutput, "non-finite FFT bin", "");
                }
                const double m = detail::d_hypot(re, im);
                sc.mag[k] = m;
                sc.phase[k] = detail::d_atan2(im, re);
                total_mag += m;
                if (state.initialized && m > state.prev_mag[k]) {
                    pos_flux += m - state.prev_mag[k];
                }
            }

            bool is_transient = false;
            if (!state.initialized) {
                state.flux_ema = pos_flux;
            } else {
                const double baseline = detail::d_max(state.flux_ema, 1.0e-6);
                is_transient = cfg.transient_reset && total_mag > 1.0e-6 &&
                               pos_flux > cfg.transient_threshold * baseline;
                state.flux_ema = 0.85 * state.flux_ema + 0.15 * pos_flux;
            }

            if (!state.initialized || is_transient) {
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    sc.synth_phase[k] = sc.phase[k];
                }
            } else if (cfg.phase_locking) {
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    const bool left_ok = (k == 0u) || (sc.mag[k] >= sc.mag[k - 1u]);
                    const bool right_ok = (k + 1u == bins) || (sc.mag[k] >= sc.mag[k + 1u]);
                    sc.is_peak[k] = (left_ok && right_ok) ? 1u : 0u;
                }
                std::size_t last_peak = 0u;
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    if (sc.is_peak[k] != 0u) last_peak = k;
                    sc.nearest_peak[k] = last_peak;
                }
                std::size_t next_peak = bins - 1u;
                for (std::size_t k = bins; k-- > 0u;) {
                    budget.charge(1u);
                    if (sc.is_peak[k] != 0u) next_peak = k;
                    const std::size_t lp = sc.nearest_peak[k];
                    if (sc.is_peak[lp] == 0u ||
                        (sc.is_peak[next_peak] != 0u &&
                         detail::abs_diff_size(next_peak, k) < detail::abs_diff_size(k, lp))) {
                        sc.nearest_peak[k] = next_peak;
                    }
                }
                const double nf = static_cast<double>(frame_size);
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    if (sc.is_peak[k] != 0u) {
                        const double omega_k = detail::ATP_TWO_PI * static_cast<double>(k) / nf;
                        double inst_freq = omega_k;
                        if (ha_actual > 0u) {
                            const double ha_f64 = static_cast<double>(ha_actual);
                            const double dphi = detail::wrap_pi(
                                sc.phase[k] - state.prev_phase[k] - omega_k * ha_f64);
                            inst_freq = omega_k + dphi / ha_f64;
                        }
                        sc.synth_phase[k] = detail::wrap_pi(
                            state.prev_synth_phase[k] + inst_freq * static_cast<double>(hs_actual));
                    }
                }
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    if (sc.is_peak[k] == 0u) {
                        const std::size_t p = sc.nearest_peak[k];
                        sc.synth_phase[k] = detail::wrap_pi(
                            sc.synth_phase[p] + (sc.phase[k] - sc.phase[p]));
                    }
                }
            } else {
                const double nf = static_cast<double>(frame_size);
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    const double omega_k = detail::ATP_TWO_PI * static_cast<double>(k) / nf;
                    double inst_freq = omega_k;
                    if (ha_actual > 0u) {
                        const double ha_f64 = static_cast<double>(ha_actual);
                        const double dphi = detail::wrap_pi(
                            sc.phase[k] - state.prev_phase[k] - omega_k * ha_f64);
                        inst_freq = omega_k + dphi / ha_f64;
                    }
                    sc.synth_phase[k] = detail::wrap_pi(
                        state.prev_synth_phase[k] + inst_freq * static_cast<double>(hs_actual));
                }
            }

            state.prev_mag = sc.mag;
            apply_formants(fft, sc, cfg, pitch_factor, budget);

            for (std::size_t k = 0u; k < bins; ++k) {
                budget.charge(1u);
                const double m = sc.mag[k];
                double s_sin = 0.0, s_cos = 1.0;
                detail::d_sincos(sc.synth_phase[k], s_sin, s_cos);
                if (k == 0u || (frame_size % 2u == 0u && k + 1u == bins)) {
                    sc.fft_re[k] = m * s_cos;
                    sc.fft_im[k] = 0.0;
                } else {
                    sc.fft_re[k] = m * s_cos;
                    sc.fft_im[k] = m * s_sin;
                    sc.fft_re[frame_size - k] = m * s_cos;
                    sc.fft_im[frame_size - k] = -(m * s_sin);
                }
            }
            fft.exec_inplace(sc.fft_re, sc.fft_im, true, budget);

            for (std::size_t i = 0u; i < frame_size; ++i) {
                budget.charge(1u);
                const double s = sc.fft_re[i];
                if (!detail::d_isfinite(s)) {
                    detail::fail(Error::NonFiniteOutput, "non-finite IFFT sample", "");
                }
                const double w = window[i];
                state.ola_buf[hs_actual + i] += s * w;
                state.ola_norm[hs_actual + i] += w * w;
            }

            if (state.pv_out_buf.size() + hs_actual > MAX_OUTPUT_FRAMES + 64u) {
                detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
            }
            for (std::size_t i = 0u; i < hs_actual; ++i) {
                budget.charge(1u);
                const double v = state.ola_norm[i] > detail::COLA_NORM_FLOOR
                                     ? (state.ola_buf[i] / state.ola_norm[i])
                                     : state.ola_buf[i];
                state.pv_out_buf.push_back(detail::flush_denormal_unchecked(v));
            }
            if (hs_actual > 0u) {
                const std::size_t total_ola = state.ola_buf.size();
                for (std::size_t i = 0u; i < total_ola - hs_actual; ++i) {
                    budget.charge(1u);
                    state.ola_buf[i] = state.ola_buf[i + hs_actual];
                    state.ola_norm[i] = state.ola_norm[i + hs_actual];
                }
                for (std::size_t i = total_ola - hs_actual; i < total_ola; ++i) {
                    budget.charge(1u);
                    state.ola_buf[i] = 0.0;
                    state.ola_norm[i] = 0.0;
                }
            }

            state.prev_phase = sc.phase;
            state.prev_synth_phase = sc.synth_phase;
            state.prev_a_pos = a_curr;
            state.prev_s_pos = s_curr;

            if (warp_anchors != nullptr) {
                const double next_s = state.next_s_pos + static_cast<double>(base_hop);
                state.next_s_pos = next_s;
                state.next_a_pos = detail::warp_invert_out_to_in(*warp_anchors, next_s / pitch_factor);
            } else {
                state.next_a_pos += ha_f;
                state.next_s_pos += hs_f;
            }
            state.initialized = true;

            const std::uint64_t keep_from =
                static_cast<std::uint64_t>(detail::d_floor(detail::d_max(state.next_a_pos, 0.0)));
            if (keep_from > state.in_base) {
                const std::uint64_t diff = keep_from - state.in_base;
                const std::size_t drop = diff < static_cast<std::uint64_t>(state.in_buf.size())
                                             ? static_cast<std::size_t>(diff)
                                             : state.in_buf.size();
                if (drop > 0u) {
                    budget.charge(static_cast<std::uint64_t>(drop));
                    for (std::size_t i = 0u; i < drop; ++i) state.in_buf.pop_front();
                    state.in_base += static_cast<std::uint64_t>(drop);
                }
            }
        }
    }

private:
    // Moved-from objects are rebuilt from the retained (POD) config on demand.
    void revive() {
        const std::size_t fs = config_.frame_size;
        if (channels_state_.size() == config_.channels && !channels_state_.empty() &&
            window_.size() == fs && fft_.size() == fs && scratch_.fft_re.size() == fs) {
            return;
        }
        std::vector<double> win = detail::build_periodic_window(config_.window, fs);
        detail::FftPlan plan(fs);
        Scratch sc(fs);
        std::vector<ChannelState> states(config_.channels, ChannelState(fs));
        window_ = std::move(win);
        fft_ = std::move(plan);
        scratch_ = std::move(sc);
        channels_state_ = std::move(states);
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        target_pv_frames_f_ = 0.0;
    }

    void release_moved() noexcept {
        window_.clear();
        channels_state_.clear();
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        target_pv_frames_f_ = 0.0;
    }

    void wipe() noexcept {
        detail::secure_zero_vec(window_);
        // fft_, scratch_ and ChannelState destructors zero their own buffers.
    }

    friend class TimePitchProcessor;

    double pitch_factor() const noexcept {
        return detail::d_pow2(config_.pitch_semitones / 12.0);
    }

    void reprice_targets(double new_ratio, double new_semitones) noexcept {
        if (channels_state_.empty()) return;
        const auto& s0 = channels_state_[0];
        const double new_pf = detail::d_pow2(new_semitones / 12.0);
        const double new_pv_stretch = new_ratio * new_pf;
        const double unconsumed_in = static_cast<double>(total_in_frames_) - s0.next_a_pos;
        const double emitted_pv_end =
            static_cast<double>(s0.pv_out_base) + static_cast<double>(s0.pv_out_buf.size());
        const double staged_pv_end =
            s0.initialized ? detail::d_max(emitted_pv_end, s0.next_s_pos) : emitted_pv_end;
        const double unconsumed_pv = detail::d_max(staged_pv_end - s0.resample_pos, 0.0);
        target_pv_frames_f_ = staged_pv_end + unconsumed_in * new_pv_stretch;
        target_out_frames_f_ =
            static_cast<double>(total_out_frames_) + (unconsumed_pv / new_pf) + unconsumed_in * new_ratio;
    }

    PhaseVocoderConfig config_;
    std::vector<double> window_;
    detail::FftPlan fft_;
    Scratch scratch_;
    std::vector<ChannelState> channels_state_;
    std::uint64_t total_in_frames_ = 0u;
    std::uint64_t total_out_frames_ = 0u;
    double target_out_frames_f_ = 0.0;
    double target_pv_frames_f_ = 0.0;
};

// ============================================================================
// Unified TimePitchProcessor, Canonical WAV Export & Spectral Analysis
// ============================================================================

class TimePitchProcessor {
public:
    explicit TimePitchProcessor(const TimePitchConfig& config = TimePitchConfig())
        : mode_(config.validate().mode),
          wsola_(make_wsola_cfg(config.validate())),
          vocoder_(make_vocoder_cfg(config.validate())) {}

    TimePitchProcessor(const TimePitchProcessor&) = default;
    TimePitchProcessor& operator=(const TimePitchProcessor&) = default;

    TimePitchProcessor(TimePitchProcessor&& other) noexcept
        : mode_(other.mode_),
          wsola_(std::move(other.wsola_)),
          vocoder_(std::move(other.vocoder_)) {}

    TimePitchProcessor& operator=(TimePitchProcessor&& other) noexcept {
        if (this != &other) {
            mode_ = other.mode_;
            wsola_ = std::move(other.wsola_);
            vocoder_ = std::move(other.vocoder_);
        }
        return *this;
    }

    ~TimePitchProcessor() {
        wsola_.wipe();
        vocoder_.wipe();
    }

    TimePitchMode mode() const noexcept { return mode_; }

    std::uint64_t total_in_frames() const noexcept {
        return mode_ == TimePitchMode::Wsola ? wsola_.total_in_frames() : vocoder_.total_in_frames();
    }

    std::uint64_t total_out_frames() const noexcept {
        return mode_ == TimePitchMode::Wsola ? wsola_.total_out_frames() : vocoder_.total_out_frames();
    }

    void reset() noexcept {
        if (mode_ == TimePitchMode::Wsola) wsola_.reset();
        else vocoder_.reset();
    }

    std::vector<double> process(const std::vector<double>& input) {
        return mode_ == TimePitchMode::Wsola ? wsola_.process(input) : vocoder_.process(input);
    }

    std::vector<double> flush() {
        return mode_ == TimePitchMode::Wsola ? wsola_.flush() : vocoder_.flush();
    }

    static std::vector<double> render_offline(const TimePitchConfig& config,
                                              const std::vector<double>& input) {
        const TimePitchConfig v = config.validate();
        if (v.mode == TimePitchMode::Wsola) {
            return WsolaTimeStretcher::render_offline(make_wsola_cfg(v), input);
        }
        return PhaseVocoder::render_offline(make_vocoder_cfg(v), input);
    }

    static std::vector<std::uint8_t> render_offline_wav(const TimePitchConfig& config,
                                                        const std::vector<double>& input) {
        const TimePitchConfig v = config.validate();
        if (input.size() % v.channels != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / v.channels;
        if (input_frames == 0u) {
            detail::fail(Error::PcmExportError, "cannot export empty audio buffer to WAV", "");
        }
        if (v.channels > WAV_MAX_CHANNELS) {
            detail::fail(Error::PcmExportError, "channels exceed WAV_MAX_CHANNELS", "channels");
        }
        const double sr_round = detail::d_round(v.sample_rate_hz);
        if (detail::d_abs(v.sample_rate_hz - sr_round) > 1.0e-9 ||
            sr_round < 8000.0 || sr_round > WAV_MAX_SAMPLE_RATE_HZ) {
            detail::fail(Error::PcmExportError, "sample_rate_hz incompatible with PCM WAV", "sample_rate_hz");
        }
        const std::uint32_t sr_u32 = static_cast<std::uint32_t>(sr_round);
        const std::uint16_t ch_u16 = static_cast<std::uint16_t>(v.channels);

        const std::size_t est_out_frames = checked_output_frames(input_frames, v.time_ratio);
        const std::size_t est_total_samples = checked_interleaved_len(est_out_frames, v.channels);
        if (est_total_samples > WAV_MAX_SAMPLES) {
            detail::fail(Error::PcmExportError, "estimated sample count exceeds WAV_MAX_SAMPLES", "");
        }
        const double est_duration = static_cast<double>(est_total_samples) / v.sample_rate_hz;
        if (!detail::d_isfinite(est_duration) || est_duration > WAV_MAX_DURATION_SEC) {
            detail::fail(Error::PcmExportError, "estimated duration exceeds WAV_MAX_DURATION_SEC", "");
        }
        std::uint64_t est_data = 0u, est_wav = 0u;
        if (!detail::checked_mul_u64(static_cast<std::uint64_t>(est_total_samples), 2ULL, est_data) ||
            !detail::checked_add_u64(est_data, static_cast<std::uint64_t>(WAV_HEADER_BYTES), est_wav) ||
            est_wav > static_cast<std::uint64_t>(WAV_MAX_BYTES)) {
            detail::fail(Error::PcmExportError, "estimated WAV size exceeds WAV_MAX_BYTES", "");
        }

        const auto rendered = render_offline(v, input);
        std::uint64_t actual_data = 0u, actual_wav = 0u;
        if (rendered.size() > WAV_MAX_SAMPLES ||
            !detail::checked_mul_u64(static_cast<std::uint64_t>(rendered.size()), 2ULL, actual_data) ||
            !detail::checked_add_u64(actual_data, static_cast<std::uint64_t>(WAV_HEADER_BYTES), actual_wav) ||
            actual_wav > static_cast<std::uint64_t>(WAV_MAX_BYTES) ||
            actual_data > static_cast<std::uint64_t>((std::numeric_limits<std::uint32_t>::max)()) - 36ULL) {
            detail::fail(Error::PcmExportError, "WAV output exceeds limits", "");
        }

        std::vector<std::uint8_t> wav(static_cast<std::size_t>(actual_wav), 0u);
        const std::uint32_t block_align = static_cast<std::uint32_t>(ch_u16) * 2u;
        const std::uint32_t byte_rate = sr_u32 * block_align;

        wav[0] = 'R'; wav[1] = 'I'; wav[2] = 'F'; wav[3] = 'F';
        write_u32_le(wav, 4u, static_cast<std::uint32_t>(36ULL + actual_data));
        wav[8] = 'W'; wav[9] = 'A'; wav[10] = 'V'; wav[11] = 'E';
        wav[12] = 'f'; wav[13] = 'm'; wav[14] = 't'; wav[15] = ' ';
        write_u32_le(wav, 16u, 16u);
        write_u16_le(wav, 20u, 1u);
        write_u16_le(wav, 22u, ch_u16);
        write_u32_le(wav, 24u, sr_u32);
        write_u32_le(wav, 28u, byte_rate);
        write_u16_le(wav, 32u, static_cast<std::uint16_t>(block_align));
        write_u16_le(wav, 34u, 16u);
        wav[36] = 'd'; wav[37] = 'a'; wav[38] = 't'; wav[39] = 'a';
        write_u32_le(wav, 40u, static_cast<std::uint32_t>(actual_data));

        for (std::size_t i = 0u; i < rendered.size(); ++i) {
            const std::int16_t s = float_to_pcm16(rendered[i]);
            write_u16_le(wav, WAV_HEADER_BYTES + i * 2u, static_cast<std::uint16_t>(s));
        }
        return wav;
    }

private:
    static WsolaConfig make_wsola_cfg(const TimePitchConfig& v) noexcept {
        WsolaConfig wc;
        wc.sample_rate_hz = v.sample_rate_hz;
        wc.channels = v.channels;
        wc.time_ratio = v.time_ratio;
        wc.frame_size = v.frame_size;
        wc.search_window = v.search_window;
        return wc;
    }

    static PhaseVocoderConfig make_vocoder_cfg(const TimePitchConfig& v) noexcept {
        PhaseVocoderConfig vc;
        vc.sample_rate_hz = v.sample_rate_hz;
        vc.channels = v.channels;
        vc.time_ratio = v.time_ratio;
        vc.pitch_semitones = v.pitch_semitones;
        vc.frame_size = v.frame_size;
        vc.window = v.window;
        vc.phase_locking = v.phase_locking;
        vc.transient_reset = v.transient_reset;
        vc.transient_threshold = v.transient_threshold;
        vc.preserve_formants = v.preserve_formants;
        vc.formant_lifter_order = v.formant_lifter_order;
        return vc;
    }

    static void write_u16_le(std::vector<std::uint8_t>& buf, std::size_t off, std::uint16_t v) noexcept {
        buf[off] = static_cast<std::uint8_t>(v & 0xFFu);
        buf[off + 1u] = static_cast<std::uint8_t>((v >> 8u) & 0xFFu);
    }

    static void write_u32_le(std::vector<std::uint8_t>& buf, std::size_t off, std::uint32_t v) noexcept {
        buf[off] = static_cast<std::uint8_t>(v & 0xFFu);
        buf[off + 1u] = static_cast<std::uint8_t>((v >> 8u) & 0xFFu);
        buf[off + 2u] = static_cast<std::uint8_t>((v >> 16u) & 0xFFu);
        buf[off + 3u] = static_cast<std::uint8_t>((v >> 24u) & 0xFFu);
    }

    static std::int16_t float_to_pcm16(double x) noexcept {
        if (!detail::d_isfinite(x)) return 0;
        if (x >= 1.0) return 32767;
        if (x <= -1.0) return -32768;
        if (x >= 0.0) {
            const double r = detail::d_round(x * 32767.0);
            return r >= 32767.0 ? 32767 : static_cast<std::int16_t>(r);
        }
        const double r = detail::d_round(x * 32768.0);
        return r <= -32768.0 ? -32768 : static_cast<std::int16_t>(r);
    }

    TimePitchMode mode_;
    WsolaTimeStretcher wsola_;
    PhaseVocoder vocoder_;
};

inline double measure_peak_frequency_hz(const std::vector<double>& signal,
                                        double sample_rate_hz,
                                        std::size_t n_fft) {
    const double sr = validate_sample_rate(sample_rate_hz);
    const std::size_t nf = validate_frame_size(n_fft);
    if (signal.size() > MAX_INPUT_FRAMES) {
        detail::fail(Error::LimitExceeded, "signal exceeds MAX_INPUT_FRAMES", "MAX_INPUT_FRAMES");
    }
    if (signal.size() < nf) {
        detail::fail(Error::InvalidParameter, "signal length < n_fft", "signal");
    }

    WorkBudget budget = WorkBudget::default_budget();
    {
        // Deterministic work (canonicalize scan + STFT + FFT + spectrum scan) is checked BEFORE allocating.
        const std::size_t hop_pre = (nf / 2u) > 0u ? (nf / 2u) : 1u;
        const std::uint64_t n_frames_pre =
            static_cast<std::uint64_t>((signal.size() - nf) / hop_pre) + 1u;
        const std::uint64_t bins_pre = static_cast<std::uint64_t>(nf / 2u + 1u);
        const std::uint64_t per_frame = 1u + static_cast<std::uint64_t>(nf) +
                                        detail::fft_work_units(nf, false) + bins_pre;
        std::uint64_t total_pre = 0u;
        if (!detail::checked_mul_u64(n_frames_pre, per_frame, total_pre) ||
            !detail::checked_add_u64(total_pre, static_cast<std::uint64_t>(signal.size()) + bins_pre,
                                     total_pre)) {
            budget.ensure((std::numeric_limits<std::uint64_t>::max)());
        }
        budget.ensure(total_pre);
    }
    std::vector<double> canon;
    canon.reserve(signal.size());
    for (double s : signal) {
        budget.charge(1u);
        canon.push_back(canonicalize_input_sample(s));
    }

    const detail::FftPlan plan(nf);
    const auto win = detail::build_periodic_window(WindowType::Hann, nf);
    const std::size_t bins = nf / 2u + 1u;
    const std::size_t hop = (nf / 2u) > 0u ? (nf / 2u) : 1u;
    std::vector<double> re(nf, 0.0);
    std::vector<double> im(nf, 0.0);
    std::vector<double> avg_mag(bins, 0.0);
    std::size_t num_frames = 0u;

    for (std::size_t pos = 0u; pos + nf <= canon.size(); pos += hop) {
        budget.charge(1u);
        for (std::size_t i = 0u; i < nf; ++i) {
            budget.charge(1u);
            re[i] = canon[pos + i] * win[i];
            im[i] = 0.0;
        }
        plan.exec_inplace(re, im, false, budget);
        for (std::size_t k = 0u; k < bins; ++k) {
            budget.charge(1u);
            avg_mag[k] += detail::d_hypot(re[k], im[k]);
        }
        num_frames += 1u;
    }
    if (num_frames == 0u) {
        detail::fail(Error::InvalidParameter, "no STFT frames produced", "signal");
    }

    std::size_t peak_bin = 0u;
    double peak_val = -1.0;
    for (std::size_t k = 0u; k < bins; ++k) {
        budget.charge(1u);
        if (avg_mag[k] > peak_val) {
            peak_val = avg_mag[k];
            peak_bin = k;
        }
    }

    double refined_bin = static_cast<double>(peak_bin);
    if (peak_bin > 0u && peak_bin + 1u < bins) {
        const double alpha = avg_mag[peak_bin - 1u];
        const double beta = avg_mag[peak_bin];
        const double gamma = avg_mag[peak_bin + 1u];
        const double denom = alpha - 2.0 * beta + gamma;
        if (detail::d_abs(denom) > 1.0e-18) {
            const double delta = detail::d_clamp(0.5 * (alpha - gamma) / denom, -0.5, 0.5);
            refined_bin = static_cast<double>(peak_bin) + delta;
        }
    }
    return refined_bin * sr / static_cast<double>(nf);
}

// ============================================================================
// VarispeedResampler (Coupled Speed + Pitch Windowed-Sinc Resampler)
// ============================================================================

class VarispeedResampler {
public:
    explicit VarispeedResampler(const VarispeedConfig& config = VarispeedConfig())
        : config_(config.validate()), channels_state_(config_.channels) {}

    VarispeedResampler(const VarispeedResampler&) = default;
    VarispeedResampler& operator=(const VarispeedResampler&) = default;

    VarispeedResampler(VarispeedResampler&& other) noexcept
        : config_(other.config_),
          channels_state_(std::move(other.channels_state_)),
          total_in_frames_(other.total_in_frames_),
          total_out_frames_(other.total_out_frames_),
          target_out_frames_f_(other.target_out_frames_f_) {
        other.release_moved();
    }

    VarispeedResampler& operator=(VarispeedResampler&& other) noexcept {
        if (this != &other) {
            config_ = other.config_;
            channels_state_ = std::move(other.channels_state_);
            total_in_frames_ = other.total_in_frames_;
            total_out_frames_ = other.total_out_frames_;
            target_out_frames_f_ = other.target_out_frames_f_;
            other.release_moved();
        }
        return *this;
    }

    ~VarispeedResampler() = default;  // ChannelState destructors zero their buffers

    VarispeedConfig config() const noexcept { return config_; }
    std::uint64_t total_in_frames() const noexcept { return total_in_frames_; }
    std::uint64_t total_out_frames() const noexcept { return total_out_frames_; }

    void set_speed_ratio(double speed_ratio) {
        const double r = validate_time_ratio(speed_ratio);
        revive();
        const double unconsumed_in =
            detail::d_max(static_cast<double>(total_in_frames_) - channels_state_[0].pos, 0.0);
        target_out_frames_f_ = static_cast<double>(total_out_frames_) + (unconsumed_in / r);
        config_.speed_ratio = r;
    }

    void reset() noexcept {
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        try {
            revive();
        } catch (...) {
            return;  // allocation failure: stays safely in the moved-from state
        }
        for (auto& ch : channels_state_) {
            ch.buf.clear();
            ch.base = 0u;
            ch.pos = 0.0;
        }
    }

    std::vector<double> process(const std::vector<double>& input) {
        revive();
        const std::size_t ch_count = config_.channels;
        if (input.size() % ch_count != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / ch_count;
        (void)checked_output_frames(input_frames, 1.0 / config_.speed_ratio);
        if (input_frames == 0u) return {};

        const std::size_t buffered_before = channels_state_[0].buf.size();
        std::size_t projected_buf = 0u;
        if (!detail::checked_add_size(buffered_before, input_frames, projected_buf)) {
            detail::fail(Error::CheckedOverflow, "buffered_input_frames overflow", "buffered_input_frames");
        }
        if (projected_buf > MAX_BUFFERED_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "MAX_BUFFERED_INPUT_FRAMES exceeded", "MAX_BUFFERED_INPUT_FRAMES");
        }
        (void)detail::checked_projected_frames(
            projected_buf, 1.0 / config_.speed_ratio, MAX_TIME_RATIO, MAX_BUFFERED_INPUT_FRAMES, "MAX_BUFFERED_INPUT_FRAMES");

        WorkBudget budget = WorkBudget::default_budget();
        auto planar = detail::deinterleave_and_validate(input.data(), input.size(), ch_count, budget);

        auto next_states = channels_state_;
        std::vector<std::vector<double>> ch_outputs;
        ch_outputs.reserve(ch_count);

        for (std::size_t c = 0u; c < ch_count; ++c) {
            budget.charge(1u);
            next_states[c].buf.insert(next_states[c].buf.end(), planar[c].begin(), planar[c].end());
            ch_outputs.push_back(detail::resample_deque_sinc(
                next_states[c].buf, next_states[c].base, next_states[c].pos,
                config_.speed_ratio, false, false, 0u, budget));
        }

        const std::size_t out_frames = ch_outputs.empty() ? 0u : ch_outputs[0].size();
        for (const auto& ch_out : ch_outputs) {
            if (ch_out.size() != out_frames) {
                detail::fail(Error::ShapeMismatch, "channel output frame mismatch", "");
            }
        }
        auto out = detail::interleave_canonical_output(ch_outputs, out_frames, ch_count, budget);

        channels_state_ = std::move(next_states);
        total_in_frames_ += static_cast<std::uint64_t>(input_frames);
        target_out_frames_f_ += static_cast<double>(input_frames) / config_.speed_ratio;
        total_out_frames_ += static_cast<std::uint64_t>(out_frames);
        return out;
    }

    std::vector<double> flush() {
        revive();
        if (total_in_frames_ == 0u && channels_state_[0].buf.empty()) return {};

        const std::uint64_t target_total =
            static_cast<std::uint64_t>(detail::d_round(detail::d_max(target_out_frames_f_, 0.0)));
        const std::uint64_t remaining_u64 = target_total > total_out_frames_
                                                ? (target_total - total_out_frames_)
                                                : 0ULL;
        if (remaining_u64 > static_cast<std::uint64_t>(MAX_OUTPUT_FRAMES)) {
            detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
        }
        const std::size_t remaining_frames = static_cast<std::size_t>(remaining_u64);
        const std::size_t ch_count = config_.channels;

        WorkBudget budget = WorkBudget::default_budget();
        auto next_states = channels_state_;
        std::vector<std::vector<double>> ch_outputs;
        ch_outputs.reserve(ch_count);

        for (auto& state : next_states) {
            budget.charge(1u);
            auto out_ch = detail::resample_deque_sinc(
                state.buf, state.base, state.pos,
                config_.speed_ratio, true, true, remaining_frames, budget);
            if (out_ch.size() > remaining_frames) out_ch.resize(remaining_frames);
            ch_outputs.push_back(std::move(out_ch));
        }
        auto out = detail::interleave_canonical_output(ch_outputs, remaining_frames, ch_count, budget);

        for (auto& s : next_states) {
            s.buf.clear();
            s.base = 0u;
            s.pos = 0.0;
        }
        channels_state_ = std::move(next_states);
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
        return out;
    }

    static std::vector<double> render_offline(const VarispeedConfig& config,
                                              const std::vector<double>& input) {
        const VarispeedConfig v = config.validate();
        if (input.size() % v.channels != 0u) {
            detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
        }
        const std::size_t input_frames = input.size() / v.channels;
        (void)checked_output_frames(input_frames, 1.0 / v.speed_ratio);
        if (input_frames == 0u) return {};
        VarispeedResampler vs(v);
        auto out = vs.process(input);
        auto tail = vs.flush();
        out.insert(out.end(), tail.begin(), tail.end());
        return out;
    }

private:
    struct ChannelState {
        ChannelState() = default;
        ChannelState(const ChannelState&) = default;
        ChannelState& operator=(const ChannelState&) = default;

        ChannelState(ChannelState&& o) noexcept
            : buf(std::move(o.buf)), base(o.base), pos(o.pos) {
            o.buf.clear();
            o.base = 0u;
            o.pos = 0.0;
        }

        ChannelState& operator=(ChannelState&& o) noexcept {
            if (this != &o) {
                detail::secure_zero_deque(buf);
                buf = std::move(o.buf);
                base = o.base;
                pos = o.pos;
                o.buf.clear();
                o.base = 0u;
                o.pos = 0.0;
            }
            return *this;
        }

        ~ChannelState() { detail::secure_zero_deque(buf); }

        std::deque<double> buf;
        std::uint64_t base = 0u;
        double pos = 0.0;
    };

    void revive() {
        if (channels_state_.size() == config_.channels && !channels_state_.empty()) return;
        std::vector<ChannelState> states(config_.channels);
        channels_state_ = std::move(states);
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
    }

    void release_moved() noexcept {
        channels_state_.clear();
        total_in_frames_ = 0u;
        total_out_frames_ = 0u;
        target_out_frames_f_ = 0.0;
    }

    VarispeedConfig config_;
    std::vector<ChannelState> channels_state_;
    std::uint64_t total_in_frames_ = 0u;
    std::uint64_t total_out_frames_ = 0u;
    double target_out_frames_f_ = 0.0;
};

// ============================================================================
// Beat-Sync Warp & Tempo-Ramp API
// ============================================================================

inline std::vector<WarpAnchor> build_bpm_ramp_anchors(std::size_t input_frames,
                                                      double source_bpm,
                                                      double start_bpm,
                                                      double end_bpm,
                                                      std::size_t segments = 64u) {
    if (input_frames == 0u) {
        detail::fail(Error::ZeroDimension, "input_frames cannot be zero", "input_frames");
    }
    if (input_frames > MAX_INPUT_FRAMES) {
        detail::fail(Error::LimitExceeded, "input_frames exceeds MAX_INPUT_FRAMES", "MAX_INPUT_FRAMES");
    }
    const double sb = validate_finite_non_subnormal("source_bpm", source_bpm);
    const double b0 = validate_finite_non_subnormal("start_bpm", start_bpm);
    const double b1 = validate_finite_non_subnormal("end_bpm", end_bpm);
    if (sb == 0.0 || b0 == 0.0 || b1 == 0.0) {
        detail::fail(Error::ZeroDivision, "zero BPM rejected", "bpm");
    }
    if (sb < 0.0 || b0 < 0.0 || b1 < 0.0) {
        detail::fail(Error::OutOfRange, "negative BPM rejected", "bpm");
    }
    (void)validate_time_ratio(sb / b0);
    (void)validate_time_ratio(sb / b1);

    std::size_t segs = (std::min)((std::max)(segments, static_cast<std::size_t>(1u)),
                                  MAX_WARP_ANCHORS - 1u);
    segs = (std::min)(segs, input_frames);

    std::vector<WarpAnchor> anchors;
    anchors.reserve(segs + 1u);
    anchors.push_back(WarpAnchor{0.0, 0.0});
    double acc_out = 0.0;
    double prev_in = 0.0;
    for (std::size_t i = 1u; i <= segs; ++i) {
        const double frac_mid = (static_cast<double>(i) - 0.5) / static_cast<double>(segs);
        const double bpm_mid = b0 + (b1 - b0) * frac_mid;
        const double r_mid = sb / bpm_mid;
        const double in_pos = (i == segs)
                                  ? static_cast<double>(input_frames)
                                  : (static_cast<double>(input_frames) * static_cast<double>(i) / static_cast<double>(segs));
        const double din_seg = in_pos - prev_in;
        acc_out = detail::constrain_segment_end(acc_out, acc_out + din_seg * r_mid, din_seg);
        prev_in = in_pos;
        anchors.push_back(WarpAnchor{in_pos, acc_out});
    }
    return anchors;
}

inline std::vector<double> render_beat_sync(const TimePitchConfig& config,
                                            const std::vector<double>& input,
                                            const std::vector<WarpAnchor>& anchors) {
    const TimePitchConfig v = config.validate();
    if (input.size() % v.channels != 0u) {
        detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
    }
    const std::size_t input_frames = input.size() / v.channels;
    if (input_frames == 0u) {
        detail::fail(Error::ZeroDimension, "empty input rejected for beat-sync warp", "input");
    }
    const std::size_t target_out_frames = detail::validate_warp_anchors(anchors, input_frames);

    if (v.mode == TimePitchMode::PhaseVocoder) {
        // Upfront PV intermediate-length cap (same bound as run_pv_channel_hops), BEFORE any allocation.
        const double pf_pre = detail::d_pow2(v.pitch_semitones / 12.0);
        const double pv_pre = static_cast<double>(target_out_frames) * pf_pre;
        if (!detail::d_isfinite(pv_pre) || pv_pre > static_cast<double>(MAX_OUTPUT_FRAMES)) {
            detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
        }
    }

    WorkBudget budget = WorkBudget::default_budget();
    auto planar = detail::deinterleave_and_validate(input.data(), input.size(), v.channels, budget);
    std::vector<std::vector<double>> ch_outputs;
    ch_outputs.reserve(v.channels);

    if (v.mode == TimePitchMode::Wsola) {
        const auto window = detail::build_periodic_window(WindowType::Hann, v.frame_size);
        const std::size_t hs = v.frame_size / 2u;
        for (std::size_t c = 0u; c < v.channels; ++c) {
            budget.charge(1u);
            WsolaTimeStretcher::ChannelState st(v.frame_size);
            st.in_buf.insert(st.in_buf.end(), planar[c].begin(), planar[c].end());
            std::uint64_t out_cursor = 0u;
            auto out_ch = WsolaTimeStretcher::run_hops(
                st, window, v.frame_size, v.search_window, 1.0, false, &anchors, &out_cursor, budget);
            while (out_ch.size() < target_out_frames) {
                budget.charge(1u);
                const std::uint64_t a_nom_global =
                    static_cast<std::uint64_t>(detail::d_round(detail::d_max(st.next_a_pos, 0.0)));
                const std::size_t a_nom_local = a_nom_global > st.in_base
                                                    ? static_cast<std::size_t>(a_nom_global - st.in_base)
                                                    : 0u;
                const std::size_t needed = a_nom_local + v.search_window + v.frame_size;
                if (st.in_buf.size() < needed) {
                    const std::size_t pad = needed - st.in_buf.size();
                    budget.charge(static_cast<std::uint64_t>(pad));
                    st.in_buf.resize(needed, 0.0);
                }
                auto hop_out = WsolaTimeStretcher::run_hops(
                    st, window, v.frame_size, v.search_window, 1.0, true, &anchors, &out_cursor, budget);
                if (hop_out.empty()) {
                    const std::size_t need = target_out_frames - out_ch.size();
                    const std::size_t take = (std::min)(need, hs);
                    for (std::size_t i = 0u; i < take; ++i) {
                        budget.charge(1u);
                        const double sample = st.ola_norm[i] > 1.0e-12
                                                  ? (st.ola_buf[i] / st.ola_norm[i])
                                                  : st.ola_buf[i];
                        out_ch.push_back(canonicalize_output_sample(sample));
                    }
                    if (take < need) {
                        budget.charge(static_cast<std::uint64_t>(target_out_frames - out_ch.size()));
                        out_ch.resize(target_out_frames, 0.0);
                    }
                    break;
                }
                out_ch.insert(out_ch.end(), hop_out.begin(), hop_out.end());
            }
            if (out_ch.size() > target_out_frames) out_ch.resize(target_out_frames);
            ch_outputs.push_back(std::move(out_ch));
        }
    } else {
        PhaseVocoderConfig vc;
        vc.sample_rate_hz = v.sample_rate_hz;
        vc.channels = v.channels;
        vc.time_ratio = 1.0;
        vc.pitch_semitones = v.pitch_semitones;
        vc.frame_size = v.frame_size;
        vc.window = v.window;
        vc.phase_locking = v.phase_locking;
        vc.transient_reset = v.transient_reset;
        vc.transient_threshold = v.transient_threshold;
        vc.preserve_formants = v.preserve_formants;
        vc.formant_lifter_order = v.formant_lifter_order;

        const double pf = detail::d_pow2(vc.pitch_semitones / 12.0);
        const double pv_f = static_cast<double>(target_out_frames) * pf;
        if (!detail::d_isfinite(pv_f) || pv_f > static_cast<double>(MAX_OUTPUT_FRAMES)) {
            detail::fail(Error::LimitExceeded, "MAX_OUTPUT_FRAMES exceeded", "MAX_OUTPUT_FRAMES");
        }
        const std::uint64_t needed_pv_total =
            static_cast<std::uint64_t>(detail::d_round(detail::d_max(pv_f, 0.0))) +
            static_cast<std::uint64_t>(detail::SINC_HALF_TAPS) + 16ULL;

        const auto window = detail::build_periodic_window(vc.window, vc.frame_size);
        const detail::FftPlan fft(vc.frame_size);
        PhaseVocoder::Scratch sc(vc.frame_size);

        for (std::size_t c = 0u; c < v.channels; ++c) {
            budget.charge(1u);
            PhaseVocoder::ChannelState st(vc.frame_size);
            st.in_buf.insert(st.in_buf.end(), planar[c].begin(), planar[c].end());
            PhaseVocoder::run_hops(st, window, fft, sc, vc, 1.0, pf, &anchors, budget);

            while (st.pv_out_base + static_cast<std::uint64_t>(st.pv_out_buf.size()) < needed_pv_total) {
                budget.charge(1u);
                const std::uint64_t a_nom_global =
                    static_cast<std::uint64_t>(detail::d_round(detail::d_max(st.next_a_pos, 0.0)));
                const std::size_t a_nom_local = a_nom_global > st.in_base
                                                    ? static_cast<std::size_t>(a_nom_global - st.in_base)
                                                    : 0u;
                const std::size_t min_len = a_nom_local + vc.frame_size;
                if (st.in_buf.size() < min_len) {
                    const std::size_t pad = min_len - st.in_buf.size();
                    budget.charge(static_cast<std::uint64_t>(pad));
                    st.in_buf.resize(min_len, 0.0);
                }
                const std::size_t before = st.pv_out_buf.size();
                PhaseVocoder::run_hops(st, window, fft, sc, vc, 1.0, pf, &anchors, budget);
                if (st.pv_out_buf.size() == before) {
                    const std::uint64_t avail = st.pv_out_base + static_cast<std::uint64_t>(st.pv_out_buf.size());
                    const std::size_t missing = needed_pv_total > avail
                                                    ? static_cast<std::size_t>(needed_pv_total - avail)
                                                    : 0u;
                    const std::size_t take = (std::min)(missing, vc.frame_size);
                    for (std::size_t i = 0u; i < take; ++i) {
                        budget.charge(1u);
                        const double val = st.ola_norm[i] > detail::COLA_NORM_FLOOR
                                               ? (st.ola_buf[i] / st.ola_norm[i])
                                               : st.ola_buf[i];
                        st.pv_out_buf.push_back(detail::flush_denormal_unchecked(val));
                    }
                    if (take < missing) {
                        budget.charge(static_cast<std::uint64_t>(missing - take));
                        st.pv_out_buf.resize(st.pv_out_buf.size() + (missing - take), 0.0);
                    }
                    break;
                }
            }
            auto out_ch = detail::resample_deque_sinc(
                st.pv_out_buf, st.pv_out_base, st.resample_pos,
                pf, true, true, target_out_frames, budget);
            if (out_ch.size() > target_out_frames) out_ch.resize(target_out_frames);
            ch_outputs.push_back(std::move(out_ch));
        }
    }

    return detail::interleave_canonical_output(ch_outputs, target_out_frames, v.channels, budget);
}

inline std::vector<double> render_tempo_ramp(const TempoRampConfig& config,
                                             const std::vector<double>& input) {
    const double r0 = validate_time_ratio(config.start_time_ratio);
    const double r1 = validate_time_ratio(config.end_time_ratio);

    TimePitchConfig base;
    base.mode = config.mode;
    base.sample_rate_hz = config.sample_rate_hz;
    base.channels = config.channels;
    base.time_ratio = 1.0;
    base.pitch_semitones = config.pitch_semitones;
    base.frame_size = config.frame_size;
    base.search_window = config.search_window;
    base.window = config.window;
    base.phase_locking = config.phase_locking;
    base.transient_reset = config.transient_reset;
    base.transient_threshold = config.transient_threshold;
    base.preserve_formants = config.preserve_formants;
    base.formant_lifter_order = config.formant_lifter_order;
    base = base.validate();

    if (input.size() % base.channels != 0u) {
        detail::fail(Error::ShapeMismatch, "input length not divisible by channels", "input");
    }
    const std::size_t input_frames = input.size() / base.channels;
    if (input_frames > MAX_INPUT_FRAMES) {
        detail::fail(Error::LimitExceeded, "input_frames exceeds MAX_INPUT_FRAMES", "MAX_INPUT_FRAMES");
    }
    if (input_frames == 0u) return {};

    const std::size_t segs = (std::min)(static_cast<std::size_t>(64u), input_frames);
    std::vector<WarpAnchor> anchors;
    anchors.reserve(segs + 1u);
    anchors.push_back(WarpAnchor{0.0, 0.0});
    for (std::size_t i = 1u; i <= segs; ++i) {
        const double u = (i == segs)
                             ? static_cast<double>(input_frames)
                             : (static_cast<double>(input_frames) * static_cast<double>(i) / static_cast<double>(segs));
        const double out_raw = r0 * u + 0.5 * (r1 - r0) * (u * u / static_cast<double>(input_frames));
        const double out_u = detail::constrain_segment_end(
            anchors.back().output_frame, out_raw, u - anchors.back().input_frame);
        anchors.push_back(WarpAnchor{u, out_u});
    }
    return render_beat_sync(base, input, anchors);
}

} // namespace audio_time_pitch
} // namespace ca

#endif // CA_AUDIO_TIME_PITCH_HPP

// audio_restoration.hpp — AUD03 Audio Restoration Suite (header-only, pure ISO C++17).
// --------------------------------------------------------------------------------------
//
// Pure, deterministic, self-contained ISO C++17 implementation (zero <cmath> / -lm,
// zero runtime dependencies) in `namespace ca::audio_restoration`, matching
// `code/specs/AUD03-audio-restoration.md` and `audio-restoration.warrant`:
//
// 1. `SpectralDenoiser` — Self-contained iterative radix-2 FFT/IFFT STFT noise
//    profile capture, Ephraim-Malah decision-directed Wiener gain, triangular
//    frequency smoothing (<= 15 bins), and safe COLA synthesis (`COLA_NORM_FLOOR = 1e-3`).
// 2. `DeClicker` — O(N) circular sliding-window `med_slope` + MAD impulse detector
//    with overshoot-clamped cubic Hermite/linear repair (`<= 128`), plus De-Crackle
//    mode/suppression for dense micro-impulses.
// 3. `DeClipper` — Contiguous same-sign dome cubic Hermite reconstruction (`<= 128`)
//    + optional `gain_headroom_db`.
// 4. `DeHummer` — 50/60 Hz harmonic DFII-T RBJ notch cascade (`<= 10`) with Jury
//    stability triangle and exact pole-radius `< 1.0` verification.
// 5. `DeEsser` — Pole-checked LR4 crossover (`LP^2 + HP^2`) + RBJ bandpass sibilance
//    detector + EMA RMS envelope attenuation.
// 6. `DcRemover` — Passive 1-pole DC blocker (`R in [0.95, 0.9999]`) + Neumaier
//    `remove_dc_mean` / `remove_dc_mean_inplace`.
// 7. `PhaseRepair` — Per-channel polarity inversion, integer + Thiran fractional
//    delay alignment, pole-checked all-pass phase rotation, and bounded alignment estimator.
// 8. `RestorationChain` — Composable multi-channel pipeline (`<= 16` stages, `1..=16`
//    channels) with shared `WorkBudget`, atomic error rollback, and all 15 Warrant ops.
//
// Family-1 Memory-Safety & Zero-CVE Hardening:
// - Zero <cmath>, zero <regex>, zero POSIX/Win32 APIs.
// - Bounds, pointers, aliasing, and finite checks BEFORE scanning or allocating.
// - `|x| <= MAX_SAMPLE_AMPLITUDE`, FTZ `1.0e-30`, and `-0.0 -> +0.0` canonicalization.
// - Checked `std::size_t` / `std::uint64_t` math, zero recursion, heap-allocated buffers.
// - Volatile zero-on-clear for transient working buffers, Rule-of-5 nothrow-move types.
#ifndef CA_AUDIO_RESTORATION_HPP
#define CA_AUDIO_RESTORATION_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <type_traits>
#include <utility>
#include <vector>

namespace ca {
namespace audio_restoration {

// ============================================================================
// Bounded Domain Constants & Thresholds (AUD03 / Warrant)
// ============================================================================

inline constexpr std::size_t MIN_CHANNELS = 1u;
inline constexpr std::size_t MAX_CHANNELS = 16u;
inline constexpr double MIN_SAMPLE_RATE_HZ = 8000.0;
inline constexpr double MAX_SAMPLE_RATE_HZ = 384000.0;
inline constexpr std::size_t MAX_INPUT_FRAMES = 1048576u;
inline constexpr double MAX_SAMPLE_AMPLITUDE = 1.0e6;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;
inline constexpr double COLA_NORM_FLOOR = 1.0e-3;
inline constexpr std::size_t MIN_FFT_SIZE = 64u;
inline constexpr std::size_t MAX_FFT_SIZE = 8192u;
inline constexpr double MAX_REDUCTION_DB = 48.0;
inline constexpr std::size_t MAX_FREQ_SMOOTHING_BINS = 15u;
inline constexpr std::size_t MAX_NOISE_STAT_FRAMES = 512u;
inline constexpr std::size_t MAX_CLICK_RUN = 128u;
inline constexpr std::size_t MAX_CLICK_WINDOW = 65u;
inline constexpr std::size_t MAX_CLIP_RUN = 128u;
inline constexpr double MIN_CLIP_THRESHOLD = 0.1;
inline constexpr double MAX_CLIP_THRESHOLD = 1.0;
inline constexpr std::size_t MAX_HUM_HARMONICS = 10u;
inline constexpr double MIN_DEESS_FREQ_HZ = 2000.0;
inline constexpr double MAX_DEESS_FREQ_HZ = 12000.0;
inline constexpr double MIN_DEESS_RATIO = 1.0;
inline constexpr double MAX_DEESS_RATIO = 20.0;
inline constexpr double MIN_DC_POLE_R = 0.95;
inline constexpr double MAX_DC_POLE_R = 0.9999;
inline constexpr double MAX_PHASE_DELAY_SAMPLES = 4096.0;
inline constexpr std::size_t MAX_PHASE_ALLPASS_STAGES = 4u;
inline constexpr std::size_t MAX_PHASE_LAG = 512u;
inline constexpr std::size_t MAX_CHAIN_STAGES = 16u;
inline constexpr std::uint64_t MAX_WORK_BUDGET = UINT64_C(268435456);
inline constexpr double NYQUIST_GUARD_RATIO = 0.495;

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
    MissingNoiseProfile,
    NonFiniteOutput,
    NullPointer,
    Aliasing
};

class RestorationError : public std::exception {
public:
    explicit RestorationError(Error code,
                              const char* msg = "audio_restoration error",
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

inline constexpr double AR_PI = 3.14159265358979323846264338327950288;
inline constexpr double AR_TWO_PI = 6.28318530717958647692528676655900577;
inline constexpr double AR_HALF_PI = 1.57079632679489661923132169163975144;
inline constexpr double AR_FRAC_1_SQRT_2 = 0.70710678118654752440084436210484904;
inline constexpr double AR_SQRT_TWO = 1.41421356237309504880168872420969808;
inline constexpr double AR_INV_PIO2 = 0.63661977236758134307553505349005745;
inline constexpr double AR_PIO2_1 = 1.57079632673412561417;
inline constexpr double AR_PIO2_2 = 6.07710050650619224932e-11;
inline constexpr double AR_PIO2_3 = 2.02226624879595063154e-21;
inline constexpr double AR_LN2 = 0.69314718055994530941723212145817657;
inline constexpr double AR_LN2_HI = 0.69314718036912381649;
inline constexpr double AR_LN2_LO = 1.90821492927058770002e-10;
inline constexpr double AR_INV_LN2 = 1.44269504088896340736;
inline constexpr double AR_LN10 = 2.30258509299404568401799145468436421;
inline constexpr double AR_INV_LN10 = 0.43429448190325182765112891891660508;

[[noreturn]] inline void fail(Error e, const char* msg, const char* field = "") {
    throw RestorationError(e, msg, field);
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double d_abs(double x) noexcept {
    if (x == 0.0) return 0.0;
    return x < 0.0 ? -x : x;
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

inline bool checked_mul_u64(std::uint64_t a, std::uint64_t b, std::uint64_t& out) noexcept {
    if (a != UINT64_C(0) && b > UINT64_MAX / a) return false;
    out = a * b;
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
                  "secure_zero_vec requires trivially copyable type");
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
    const double kf = d_round(x * AR_INV_LN2);
    const int k = static_cast<int>(kf);
    const double r = (x - kf * AR_LN2_HI) - kf * AR_LN2_LO;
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
    // Direct 2^k * exp(r) reconstruction: no `1.0 + expm1(x)` cancellation, so
    // d_exp(x) stays accurate (and non-zero) for every x in [-745, 709.78].
    const double kf = d_round(x * AR_INV_LN2);
    const int k = static_cast<int>(kf);
    const double r = (x - kf * AR_LN2_HI) - kf * AR_LN2_LO;
    double term = 1.0;
    double sum = 1.0;
    for (int n = 1; n <= 18; ++n) {
        term *= r / static_cast<double>(n);
        sum += term;
    }
    return scale_pow2(sum, k);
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
    while (m < AR_FRAC_1_SQRT_2) {
        m *= 2.0;
        --k;
    }
    while (m >= AR_SQRT_TWO) {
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
    return 2.0 * sum + static_cast<double>(k) * AR_LN2;
}

inline double d_log10(double x) noexcept {
    return d_ln(x) * AR_INV_LN10;
}

inline double d_pow10(double x) noexcept {
    if (!d_isfinite(x)) return x;
    if (x == 0.0) return 1.0;
    if (x > 308.25) return DBL_MAX;
    if (x < -323.0) return 0.0;
    return d_exp(x * AR_LN10);
}

inline void d_sincos(double x, double& sin_out, double& cos_out) noexcept {
    if (!d_isfinite(x) || x > 9.0e15 || x < -9.0e15) {
        sin_out = 0.0;
        cos_out = 1.0;
        return;
    }
    if (d_abs(x) > 1.0e12) {
        const std::int64_t turns = static_cast<std::int64_t>(x / AR_TWO_PI);
        x -= static_cast<double>(turns) * AR_TWO_PI;
    }
    const double kf = d_round(x * AR_INV_PIO2);
    std::int64_t k = static_cast<std::int64_t>(kf);
    double r = ((x - kf * AR_PIO2_1) - kf * AR_PIO2_2) - kf * AR_PIO2_3;
    if (r > AR_HALF_PI) {
        r -= AR_HALF_PI;
        k += 1;
    } else if (r < -AR_HALF_PI) {
        r += AR_HALF_PI;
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
    switch (static_cast<int>(k & 3)) {
        case 0: sin_out = s_sum; cos_out = c_sum; break;
        case 1: sin_out = c_sum; cos_out = -s_sum; break;
        case 2: sin_out = -s_sum; cos_out = -c_sum; break;
        default: sin_out = -c_sum; cos_out = s_sum; break;
    }
}

inline bool is_power_of_two(std::size_t n) noexcept {
    return n != 0u && (n & (n - 1u)) == 0u;
}

} // namespace detail

// ============================================================================
// Public Numeric Hygiene & Shared WorkBudget
// ============================================================================

inline double flush_denormal_unchecked(double x) noexcept {
    if (!detail::d_isfinite(x) || x == 0.0 || detail::d_abs(x) < SUBNORMAL_THRESHOLD) {
        return 0.0;
    }
    return x;
}

inline double canonicalize_scalar(const char* field, double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "non-finite scalar input", field);
    }
    return flush_denormal_unchecked(x);
}

inline double canonicalize_sample(const char* field, double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteInput, "non-finite audio sample", field);
    }
    if (detail::d_abs(x) > MAX_SAMPLE_AMPLITUDE) {
        detail::fail(Error::OutOfRange, "sample amplitude exceeds MAX_SAMPLE_AMPLITUDE", field);
    }
    return flush_denormal_unchecked(x);
}

inline double validate_finite_range(const char* field, double value, double lo, double hi) {
    if (!detail::d_isfinite(lo) || !detail::d_isfinite(hi)) {
        detail::fail(Error::NonFiniteInput, "non-finite parameter bounds", field);
    }
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, "non-finite parameter", field);
    }
    if (!(lo <= hi) || !(value >= lo && value <= hi)) {
        detail::fail(Error::OutOfRange, "parameter out of allowed range", field);
    }
    return flush_denormal_unchecked(value);
}

inline double validate_positive_nonzero(const char* field, double value, double lo, double hi) {
    if (!detail::d_isfinite(lo) || !detail::d_isfinite(hi)) {
        detail::fail(Error::NonFiniteInput, "non-finite parameter bounds", field);
    }
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, "non-finite parameter", field);
    }
    if (value == 0.0) {
        detail::fail(Error::ZeroDivision, "zero divisor rejected", field);
    }
    if (!(value > 0.0)) {
        detail::fail(Error::OutOfRange, "parameter must be strictly positive", field);
    }
    if (!(lo <= hi) || !(value >= lo && value <= hi)) {
        detail::fail(Error::OutOfRange, "parameter out of allowed range", field);
    }
    const double flushed = flush_denormal_unchecked(value);
    if (flushed == 0.0) {
        detail::fail(Error::ZeroDivision, "divisor flushed to zero", field);
    }
    return flushed;
}

inline double validate_sample_rate(double sample_rate_hz) {
    const double sr = validate_positive_nonzero(
        "sample_rate_hz", sample_rate_hz, MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ);
    if (!detail::d_isfinite(1.0 / sr)) {
        detail::fail(Error::OutOfRange, "reciprocal sample rate non-finite", "sample_rate_hz");
    }
    return sr;
}

inline std::size_t validate_channels(std::size_t channels) {
    if (channels < MIN_CHANNELS) {
        detail::fail(Error::ZeroDimension, "channels must be >= 1", "channels");
    }
    if (channels > MAX_CHANNELS) {
        detail::fail(Error::LimitExceeded, "channels exceeds MAX_CHANNELS", "channels");
    }
    return channels;
}

class WorkBudget {
public:
    // A caller-supplied limit above MAX_WORK_BUDGET is capped, never honoured.
    explicit WorkBudget(std::uint64_t limit = MAX_WORK_BUDGET) noexcept
        : remaining_(limit > MAX_WORK_BUDGET ? MAX_WORK_BUDGET : limit),
          limit_(limit > MAX_WORK_BUDGET ? MAX_WORK_BUDGET : limit) {}

    std::uint64_t remaining() const noexcept { return remaining_; }
    std::uint64_t limit() const noexcept { return limit_; }

    // Exhaustion latches: once a charge fails, the budget is permanently empty.
    void charge(std::uint64_t units) {
        if (units > remaining_) {
            remaining_ = 0u;
            detail::fail(Error::LimitExceeded, "MAX_WORK_BUDGET exhausted", "MAX_WORK_BUDGET");
        }
        remaining_ -= units;
    }

    // Fail-fast check (no deduction) used to reject deterministic work BEFORE allocating.
    void require(std::uint64_t units) {
        if (units > remaining_) {
            remaining_ = 0u;
            detail::fail(Error::LimitExceeded, "MAX_WORK_BUDGET exhausted", "MAX_WORK_BUDGET");
        }
    }

private:
    std::uint64_t remaining_;
    std::uint64_t limit_;
};

// ============================================================================
// 15 Exact-Domain Warrant Operations (`audio-restoration.warrant`)
// ============================================================================

namespace warrant {

inline std::int64_t validate_sample_rate(std::int64_t rate_hz) {
    if (rate_hz == 0) detail::fail(Error::ZeroDivision, "zero sample rate", "rate_hz");
    if (rate_hz < 8000 || rate_hz > 384000) detail::fail(Error::OutOfRange, "rate_hz out of range", "rate_hz");
    return rate_hz;
}

inline std::int64_t validate_channels(std::int64_t channels) {
    if (channels == 0) detail::fail(Error::ZeroDimension, "zero channels", "channels");
    if (channels < 0) detail::fail(Error::OutOfRange, "negative channels", "channels");
    if (channels > 16) detail::fail(Error::LimitExceeded, "channels > 16", "channels");
    return channels;
}

inline std::int64_t validate_input_frames(std::int64_t frames) {
    if (frames < 0) detail::fail(Error::OutOfRange, "negative frames", "frames");
    if (frames > 1048576) detail::fail(Error::LimitExceeded, "frames > 1048576", "frames");
    return frames;
}

inline std::int64_t validate_fft_size(std::int64_t fft_size) {
    if (fft_size == 0) detail::fail(Error::ZeroDimension, "zero fft_size", "fft_size");
    if (fft_size < 64) detail::fail(Error::OutOfRange, "fft_size < 64", "fft_size");
    if (fft_size > 8192) detail::fail(Error::LimitExceeded, "fft_size > 8192", "fft_size");
    return fft_size;
}

inline std::int64_t validate_reduction_cdb(std::int64_t cdb) {
    if (cdb < 0 || cdb > 4800) detail::fail(Error::OutOfRange, "reduction cdb out of range", "cdb");
    return cdb;
}

inline std::int64_t validate_freq_smoothing(std::int64_t bins) {
    if (bins < 0) detail::fail(Error::OutOfRange, "negative bins", "bins");
    if (bins > 15) detail::fail(Error::LimitExceeded, "bins > 15", "bins");
    return bins;
}

inline std::int64_t validate_click_run(std::int64_t run_len) {
    if (run_len == 0) detail::fail(Error::ZeroDimension, "zero click run", "run_len");
    if (run_len < 0) detail::fail(Error::OutOfRange, "negative click run", "run_len");
    if (run_len > 128) detail::fail(Error::LimitExceeded, "click run > 128", "run_len");
    return run_len;
}

inline std::int64_t validate_clip_run(std::int64_t run_len) {
    if (run_len == 0) detail::fail(Error::ZeroDimension, "zero clip run", "run_len");
    if (run_len < 0) detail::fail(Error::OutOfRange, "negative clip run", "run_len");
    if (run_len > 128) detail::fail(Error::LimitExceeded, "clip run > 128", "run_len");
    return run_len;
}

inline std::int64_t validate_clip_threshold_milli(std::int64_t thresh_milli) {
    if (thresh_milli < 100 || thresh_milli > 1000) {
        detail::fail(Error::OutOfRange, "clip threshold milli out of range", "thresh_milli");
    }
    return thresh_milli;
}

inline std::int64_t validate_hum_harmonics(std::int64_t harmonics) {
    if (harmonics == 0) detail::fail(Error::ZeroDimension, "zero harmonics", "harmonics");
    if (harmonics < 0) detail::fail(Error::OutOfRange, "negative harmonics", "harmonics");
    if (harmonics > 10) detail::fail(Error::LimitExceeded, "harmonics > 10", "harmonics");
    return harmonics;
}

inline std::int64_t validate_deess_freq_hz(std::int64_t freq_hz, std::int64_t rate_hz) {
    if (rate_hz == 0) detail::fail(Error::ZeroDivision, "zero sample rate", "rate_hz");
    if (rate_hz < 8000 || rate_hz > 384000) detail::fail(Error::OutOfRange, "rate_hz out of range", "rate_hz");
    if (freq_hz < 2000 || freq_hz > 12000) detail::fail(Error::OutOfRange, "freq_hz out of range", "freq_hz");
    if (freq_hz * INT64_C(1000) >= INT64_C(495) * rate_hz) {
        detail::fail(Error::OutOfRange, "freq_hz exceeds Nyquist guard", "freq_hz");
    }
    return freq_hz;
}

inline std::int64_t validate_deess_ratio_centi(std::int64_t ratio_centi) {
    if (ratio_centi == 0) detail::fail(Error::ZeroDivision, "zero ratio", "ratio_centi");
    if (ratio_centi < 100 || ratio_centi > 2000) {
        detail::fail(Error::OutOfRange, "ratio_centi out of range", "ratio_centi");
    }
    return ratio_centi;
}

inline std::int64_t validate_dc_pole_bps(std::int64_t r_bps) {
    if (r_bps < 9500 || r_bps > 9999) detail::fail(Error::OutOfRange, "r_bps out of range", "r_bps");
    return r_bps;
}

inline std::uint64_t charge_work_budget(std::uint64_t remaining, std::uint64_t units) {
    if (units > remaining) detail::fail(Error::LimitExceeded, "budget exceeded", "remaining");
    return remaining - units;
}

inline std::uint64_t flush_subnormal_abs(std::uint64_t abs_scaled, std::uint64_t threshold) noexcept {
    return (abs_scaled < threshold) ? UINT64_C(0) : abs_scaled;
}

} // namespace warrant

// ============================================================================
// Internal Shared DSP & Biquad Helpers
// ============================================================================

namespace detail {

inline double finish_output_sample(double x) {
    if (!d_isfinite(x)) {
        fail(Error::NonFiniteOutput, "non-finite DSP output");
    }
    return flush_denormal_unchecked(d_clamp(x, -MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE));
}

inline double db_to_linear_clamped(double db) noexcept {
    return d_clamp(d_pow10(db / 20.0), 0.0, 1.0);
}

inline void validate_mono_samples_with_budget(const double* samples,
                                              std::size_t frames,
                                              WorkBudget& budget) {
    if (frames > MAX_INPUT_FRAMES) {
        fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
    }
    if (frames > 0u && samples == nullptr) {
        fail(Error::NullPointer, "null sample pointer", "samples");
    }
    budget.charge(static_cast<std::uint64_t>(frames));
    for (std::size_t i = 0u; i < frames; ++i) {
        (void)canonicalize_sample("sample", samples[i]);
    }
}

struct BiquadCoeffs {
    double b0{1.0};
    double b1{0.0};
    double b2{0.0};
    double a1{0.0};
    double a2{0.0};
    double max_pole_radius{0.0};
};

struct BiquadState {
    double z1{0.0};
    double z2{0.0};

    double process_sample(const BiquadCoeffs& c, double x) {
        const double out = c.b0 * x + z1;
        const double nz1 = c.b1 * x - c.a1 * out + z2;
        const double nz2 = c.b2 * x - c.a2 * out;
        if (!d_isfinite(out) || !d_isfinite(nz1) || !d_isfinite(nz2)) {
            fail(Error::NonFiniteOutput, "non-finite biquad state");
        }
        z1 = flush_denormal_unchecked(nz1);
        z2 = flush_denormal_unchecked(nz2);
        return flush_denormal_unchecked(out);
    }
};

inline double verify_biquad_poles(double a1, double a2) {
    if (!d_isfinite(a1) || !d_isfinite(a2)) {
        fail(Error::UnstableFilter, "non-finite denominator coefficients");
    }
    if (d_abs(a2) >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0) {
        fail(Error::UnstableFilter, "Jury stability triangle violated");
    }
    const double disc = a1 * a1 - 4.0 * a2;
    double max_r = 0.0;
    if (disc < 0.0) {
        if (a2 < 0.0) {
            fail(Error::UnstableFilter, "negative a2 with negative discriminant");
        }
        max_r = d_sqrt(a2);
    } else {
        max_r = (d_abs(a1) + d_sqrt(disc)) * 0.5;
    }
    if (!d_isfinite(max_r) || max_r >= 1.0) {
        fail(Error::UnstableFilter, "pole radius >= 1.0");
    }
    return max_r;
}

inline BiquadCoeffs finalize_biquad(double b0, double b1, double b2,
                                    double a0, double a1, double a2) {
    if (!d_isfinite(a0) || a0 == 0.0) {
        fail(Error::ZeroDivision, "zero biquad a0", "a0");
    }
    const double inv_a0 = 1.0 / a0;
    const double b0n = b0 * inv_a0;
    const double b1n = b1 * inv_a0;
    const double b2n = b2 * inv_a0;
    const double a1n = a1 * inv_a0;
    const double a2n = a2 * inv_a0;
    if (!d_isfinite(b0n) || !d_isfinite(b1n) || !d_isfinite(b2n)) {
        fail(Error::UnstableFilter, "non-finite numerator coefficients");
    }
    const double r = verify_biquad_poles(a1n, a2n);
    return BiquadCoeffs{b0n, b1n, b2n, a1n, a2n, r};
}

} // namespace detail

// ============================================================================
// 1. SpectralDenoiser
// ============================================================================

struct SpectralDenoiserConfig {
    double sample_rate_hz{48000.0};
    std::size_t fft_size{2048u};
    std::size_t hop_size{512u};
    double reduction_db{12.0};
    double sensitivity{1.0};
    std::size_t freq_smoothing_bins{3u};
    double time_smoothing{0.7};
};

class SpectralDenoiser {
public:
    explicit SpectralDenoiser(SpectralDenoiserConfig config = SpectralDenoiserConfig{}) {
        const double sr = validate_sample_rate(config.sample_rate_hz);
        if (config.fft_size == 0u) {
            detail::fail(Error::ZeroDimension, "fft_size must be > 0", "fft_size");
        }
        if (config.fft_size < MIN_FFT_SIZE) {
            detail::fail(Error::OutOfRange, "fft_size < MIN_FFT_SIZE", "fft_size");
        }
        if (config.fft_size > MAX_FFT_SIZE) {
            detail::fail(Error::LimitExceeded, "fft_size > MAX_FFT_SIZE", "fft_size");
        }
        if (!detail::is_power_of_two(config.fft_size)) {
            detail::fail(Error::OutOfRange, "fft_size must be power of two", "fft_size");
        }
        const std::size_t min_hop = std::max<std::size_t>(1u, config.fft_size / 8u);
        const std::size_t max_hop = config.fft_size / 2u;
        if (config.hop_size == 0u) {
            detail::fail(Error::ZeroDimension, "hop_size must be > 0", "hop_size");
        }
        if (config.hop_size < min_hop || config.hop_size > max_hop) {
            detail::fail(Error::OutOfRange, "hop_size out of valid range", "hop_size");
        }
        const double red_db = validate_finite_range("reduction_db", config.reduction_db, 0.0, MAX_REDUCTION_DB);
        const double sens = validate_finite_range("sensitivity", config.sensitivity, 0.1, 20.0);
        if (config.freq_smoothing_bins > MAX_FREQ_SMOOTHING_BINS) {
            detail::fail(Error::LimitExceeded, "freq_smoothing_bins > MAX_FREQ_SMOOTHING_BINS", "freq_smoothing_bins");
        }
        const double ts = validate_finite_range("time_smoothing", config.time_smoothing, 0.0, 0.99);

        config_ = SpectralDenoiserConfig{sr, config.fft_size, config.hop_size, red_db, sens, config.freq_smoothing_bins, ts};
        gain_floor_ = detail::db_to_linear_clamped(-red_db);
        const std::size_t nf = config_.fft_size;
        const std::size_t half = nf / 2u;
        const std::size_t bins = half + 1u;

        std::size_t log2n = 0u;
        for (std::size_t tmp = nf; tmp > 1u; tmp >>= 1u) {
            ++log2n;
        }

        window_.resize(nf);
        const double m = static_cast<double>(nf - 1u);
        for (std::size_t i = 0u; i < nf; ++i) {
            double s_v = 0.0, c_v = 1.0;
            detail::d_sincos(detail::AR_TWO_PI * static_cast<double>(i) / m, s_v, c_v);
            window_[i] = 0.5 * (1.0 - c_v);
        }

        cos_tw_.resize(half);
        sin_tw_.resize(half);
        for (std::size_t i = 0u; i < half; ++i) {
            detail::d_sincos(detail::AR_TWO_PI * static_cast<double>(i) / static_cast<double>(nf),
                             sin_tw_[i], cos_tw_[i]);
        }

        bitrev_.resize(nf);
        for (std::size_t i = 0u; i < nf; ++i) {
            std::size_t rev = 0u;
            std::size_t x = i;
            for (std::size_t b = 0u; b < log2n; ++b) {
                rev = (rev << 1u) | (x & 1u);
                x >>= 1u;
            }
            bitrev_[i] = rev;
        }

        prev_gain_.assign(bins, 1.0);
        prev_gamma_.assign(bins, 1.0);
    }

    ~SpectralDenoiser() {
        wipe_buffers();
    }
    SpectralDenoiser(const SpectralDenoiser&) = default;
    SpectralDenoiser& operator=(const SpectralDenoiser&) = default;

    // Moved-from denoisers are inert: no profile, empty tables; every entry point
    // rejects them instead of dereferencing empty vectors.
    SpectralDenoiser(SpectralDenoiser&& other) noexcept
        : config_(other.config_),
          gain_floor_(other.gain_floor_),
          has_profile_(other.has_profile_),
          window_(std::move(other.window_)),
          cos_tw_(std::move(other.cos_tw_)),
          sin_tw_(std::move(other.sin_tw_)),
          bitrev_(std::move(other.bitrev_)),
          noise_power_(std::move(other.noise_power_)),
          prev_gain_(std::move(other.prev_gain_)),
          prev_gamma_(std::move(other.prev_gamma_)) {
        other.invalidate_moved_from();
    }

    SpectralDenoiser& operator=(SpectralDenoiser&& other) noexcept {
        if (this != &other) {
            wipe_buffers();
            config_ = other.config_;
            gain_floor_ = other.gain_floor_;
            has_profile_ = other.has_profile_;
            window_ = std::move(other.window_);
            cos_tw_ = std::move(other.cos_tw_);
            sin_tw_ = std::move(other.sin_tw_);
            bitrev_ = std::move(other.bitrev_);
            noise_power_ = std::move(other.noise_power_);
            prev_gain_ = std::move(other.prev_gain_);
            prev_gamma_ = std::move(other.prev_gamma_);
            other.invalidate_moved_from();
        }
        return *this;
    }

    SpectralDenoiserConfig config() const noexcept { return config_; }
    bool has_noise_profile() const noexcept { return has_profile_; }
    const std::vector<double>& noise_profile() const noexcept { return noise_power_; }

    void reset_temporal_state() noexcept {
        std::fill(prev_gain_.begin(), prev_gain_.end(), 1.0);
        std::fill(prev_gamma_.begin(), prev_gamma_.end(), 1.0);
    }

    void capture_noise_profile(const std::vector<double>& noise_only) {
        if (noise_only.empty()) {
            detail::fail(Error::ZeroDimension, "noise_only cannot be empty", "noise_only");
        }
        capture_noise_profile(noise_only.data(), noise_only.size());
    }

    void capture_noise_profile(const double* noise_only, std::size_t frames) {
        if (frames == 0u) {
            detail::fail(Error::ZeroDimension, "noise_only cannot be empty", "noise_only");
        }
        if (noise_only == nullptr) {
            detail::fail(Error::NullPointer, "null noise_only pointer", "noise_only");
        }
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        require_live();

        const std::size_t nf = config_.fft_size;
        const std::size_t hop = config_.hop_size;
        const std::size_t bins = nf / 2u + 1u;

        // Deterministic STFT frame count + work, rejected BEFORE any allocation.
        const std::size_t total_stft_frames = (frames < nf) ? 1u : ((frames - nf) / hop + 1u);
        const std::size_t stat_denom = std::max<std::size_t>(1u, hop * MAX_NOISE_STAT_FRAMES);
        const std::size_t stat_stride = (frames < nf) ? 1u : std::max<std::size_t>(1u, frames / stat_denom);
        const std::size_t actual_stat_frames = std::min<std::size_t>(
            MAX_NOISE_STAT_FRAMES, (total_stft_frames + stat_stride - 1u) / stat_stride);
        std::uint64_t per_frame_work = 0u, stft_work = 0u, required_work = 0u;
        if (!detail::checked_mul_u64(static_cast<std::uint64_t>(nf + bins),
                                     static_cast<std::uint64_t>(total_stft_frames), stft_work)) {
            detail::fail(Error::CheckedOverflow, "noise profile work overflow");
        }
        per_frame_work = static_cast<std::uint64_t>(frames) + static_cast<std::uint64_t>(bins);
        required_work = stft_work + per_frame_work;
        WorkBudget budget;
        budget.require(required_work);
        detail::validate_mono_samples_with_budget(noise_only, frames, budget);

        std::vector<double> mean_acc(bins, 0.0);
        std::vector<std::vector<double>> sampled(bins);
        for (std::size_t k = 0u; k < bins; ++k) {
            sampled[k].reserve(actual_stat_frames);
        }
        std::vector<double> win_frame(nf, 0.0);
        std::vector<double> fft_re(nf, 0.0);
        std::vector<double> fft_im(nf, 0.0);
        std::vector<double> spec_re(bins, 0.0);
        std::vector<double> spec_im(bins, 0.0);
        std::size_t frame_count = 0u;

        if (frames < nf) {
            budget.charge(static_cast<std::uint64_t>(nf));
            for (std::size_t i = 0u; i < frames; ++i) {
                win_frame[i] = flush_denormal_unchecked(noise_only[i]) * window_[i];
            }
            rfft_forward(win_frame, fft_re, fft_im, spec_re, spec_im);
            for (std::size_t k = 0u; k < bins; ++k) {
                budget.charge(1u);
                const double p = spec_re[k] * spec_re[k] + spec_im[k] * spec_im[k];
                if (!detail::d_isfinite(p)) {
                    detail::fail(Error::NonFiniteOutput, "non-finite power bin");
                }
                mean_acc[k] = p;
                sampled[k].push_back(p);
            }
            frame_count = 1u;
        } else {
            const std::size_t denom = std::max<std::size_t>(1u, hop * MAX_NOISE_STAT_FRAMES);
            const std::size_t stride_step = std::max<std::size_t>(1u, frames / denom);
            std::size_t offset = 0u;
            while (offset + nf <= frames) {
                budget.charge(static_cast<std::uint64_t>(nf));
                for (std::size_t k = 0u; k < nf; ++k) {
                    win_frame[k] = flush_denormal_unchecked(noise_only[offset + k]) * window_[k];
                }
                rfft_forward(win_frame, fft_re, fft_im, spec_re, spec_im);
                const bool keep = ((frame_count % stride_step) == 0u) &&
                                  (sampled[0].size() < MAX_NOISE_STAT_FRAMES);
                for (std::size_t k = 0u; k < bins; ++k) {
                    budget.charge(1u);
                    const double p = spec_re[k] * spec_re[k] + spec_im[k] * spec_im[k];
                    if (!detail::d_isfinite(p)) {
                        detail::fail(Error::NonFiniteOutput, "non-finite power bin");
                    }
                    mean_acc[k] += p;
                    if (keep) {
                        sampled[k].push_back(p);
                    }
                }
                ++frame_count;
                offset += hop;
            }
        }

        if (frame_count == 0u) {
            detail::fail(Error::ZeroDimension, "zero STFT frames", "noise_only");
        }

        std::vector<double> profile(bins, 0.0);
        for (std::size_t k = 0u; k < bins; ++k) {
            budget.charge(1u);
            const double mean_p = mean_acc[k] / static_cast<double>(frame_count);
            double med_p = mean_p;
            if (!sampled[k].empty()) {
                auto& v = sampled[k];
                std::sort(v.begin(), v.end());
                const std::size_t m_sz = v.size();
                med_p = (m_sz % 2u == 1u) ? v[m_sz / 2u] : 0.5 * (v[m_sz / 2u - 1u] + v[m_sz / 2u]);
            }
            const double blended = flush_denormal_unchecked(0.5 * mean_p + 0.5 * med_p);
            if (!detail::d_isfinite(blended)) {
                detail::fail(Error::NonFiniteOutput, "non-finite noise profile");
            }
            profile[k] = blended;
        }

        detail::secure_zero_vec(noise_power_);
        noise_power_ = std::move(profile);
        has_profile_ = true;
        reset_temporal_state();
    }

    std::vector<double> process(const std::vector<double>& input) {
        if (!has_profile_) {
            detail::fail(Error::MissingNoiseProfile, "spectral denoiser has no captured noise profile");
        }
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        require_live();
        if (frames == 0u) {
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        const std::size_t padded_len = precheck_process_budget(frames, budget);
        std::vector<double> out(input);
        process_validated_with_budget(out.data(), frames, padded_len, budget);
        return out;
    }

    void process(const double* input, double* output, std::size_t frames) {
        // Same precedence as process_inplace / process_with_budget: profile first,
        // and BEFORE any multi-MiB staging allocation.
        if (!has_profile_) {
            detail::fail(Error::MissingNoiseProfile, "missing noise profile");
        }
        if (frames > 0u && (input == nullptr || output == nullptr)) {
            detail::fail(Error::NullPointer, "null input/output pointer");
        }
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping input and output buffers");
        }
        if (frames == 0u) {
            return;
        }
        require_live();
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_with_budget(work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::vector<double>& samples) {
        WorkBudget budget;
        process_with_budget(samples.data(), samples.size(), budget);
    }

    void process_inplace(double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) {
            detail::fail(Error::NullPointer, "null samples pointer", "samples");
        }
        WorkBudget budget;
        process_with_budget(samples, frames, budget);
    }

    void process_with_budget(double* samples, std::size_t frames, WorkBudget& budget) {
        if (!has_profile_) {
            detail::fail(Error::MissingNoiseProfile, "spectral denoiser has no captured noise profile");
        }
        detail::validate_mono_samples_with_budget(samples, frames, budget);
        if (frames == 0u) return;
        require_live();
        const std::size_t padded_len = precheck_process_budget(frames, budget);
        process_validated_with_budget(samples, frames, padded_len, budget);
    }

private:
    void wipe_buffers() noexcept {
        detail::secure_zero_vec(noise_power_);
        detail::secure_zero_vec(prev_gain_);
        detail::secure_zero_vec(prev_gamma_);
    }

    std::size_t precheck_process_budget(std::size_t frames, WorkBudget& budget) const {
        const std::size_t nf = config_.fft_size;
        const std::size_t hop = config_.hop_size;
        const std::size_t bins = nf / 2u + 1u;
        const std::size_t pad = nf - hop;
        std::size_t two_pad = 0u, min_padded = 0u, padded_len = 0u;
        if (!detail::checked_mul(2u, pad, two_pad) ||
            !detail::checked_add(frames, two_pad, min_padded)) {
            detail::fail(Error::CheckedOverflow, "denoiser_pad overflow");
        }
        const std::size_t rem = (min_padded >= nf) ? ((min_padded - nf) % hop) : 0u;
        const std::size_t extra_tail = (rem == 0u) ? 0u : (hop - rem);
        if (!detail::checked_add(min_padded, extra_tail, padded_len)) {
            detail::fail(Error::CheckedOverflow, "denoiser_tail overflow");
        }
        const std::size_t num_frames = 1u + (padded_len - nf) / hop;

        // Deterministic lower bound of all charges below, rejected BEFORE allocating.
        std::uint64_t per_frame = 0u, frame_work = 0u;
        if (!detail::checked_mul_u64(UINT64_C(2), static_cast<std::uint64_t>(nf), per_frame) ||
            !detail::checked_mul_u64(static_cast<std::uint64_t>(num_frames),
                                     per_frame + UINT64_C(3) * static_cast<std::uint64_t>(bins),
                                     frame_work)) {
            detail::fail(Error::CheckedOverflow, "denoiser work overflow");
        }
        budget.require(frame_work + UINT64_C(2) * static_cast<std::uint64_t>(padded_len));
        return padded_len;
    }

    void process_validated_with_budget(double* samples,
                                       std::size_t frames,
                                       std::size_t padded_len,
                                       WorkBudget& budget) {
        const std::size_t nf = config_.fft_size;
        const std::size_t hop = config_.hop_size;
        const std::size_t bins = nf / 2u + 1u;
        const std::size_t pad = nf - hop;
        const std::size_t num_frames = 1u + (padded_len - nf) / hop;
        budget.charge(static_cast<std::uint64_t>(padded_len));

        std::vector<double> padded(padded_len, 0.0);
        for (std::size_t i = 0u; i < frames; ++i) {
            padded[pad + i] = flush_denormal_unchecked(samples[i]);
        }
        std::vector<double> ola_buf(padded_len, 0.0);
        std::vector<double> ola_norm(padded_len, 0.0);
        std::vector<double> windowed(nf, 0.0);
        std::vector<double> fft_re(nf, 0.0);
        std::vector<double> fft_im(nf, 0.0);
        std::vector<double> full_re(nf, 0.0);
        std::vector<double> full_im(nf, 0.0);
        std::vector<double> spec_re(bins, 0.0);
        std::vector<double> spec_im(bins, 0.0);
        std::vector<double> time_frame(nf, 0.0);
        std::vector<double> raw_gain(bins, 1.0);
        std::vector<double> smoothed_gain(bins, 1.0);
        std::vector<double> staged_prev_gain(prev_gain_);
        std::vector<double> staged_prev_gamma(prev_gamma_);
        std::vector<double> staged_out;
        staged_out.reserve(frames);

        const double alpha_t = config_.time_smoothing;
        const std::size_t smooth_radius = config_.freq_smoothing_bins;
        const double g_min = gain_floor_;
        const double sens = config_.sensitivity;

        for (std::size_t m = 0u; m < num_frames; ++m) {
            const std::size_t start = m * hop;
            budget.charge(static_cast<std::uint64_t>(nf));
            for (std::size_t k = 0u; k < nf; ++k) {
                windowed[k] = padded[start + k] * window_[k];
            }
            rfft_forward(windowed, fft_re, fft_im, spec_re, spec_im);

            budget.charge(static_cast<std::uint64_t>(bins));
            for (std::size_t k = 0u; k < bins; ++k) {
                const double re = spec_re[k];
                const double im = spec_im[k];
                const double mag_sq = re * re + im * im;
                const double noise_k = detail::d_max(noise_power_[k] * sens, 1.0e-24);
                const double gamma = detail::d_min(mag_sq / noise_k, 1.0e12);
                const double prior_part = alpha_t * staged_prev_gain[k] * staged_prev_gain[k] * staged_prev_gamma[k];
                const double post_part = (1.0 - alpha_t) * detail::d_max(gamma - 1.0, 0.0);
                const double xi = prior_part + post_part;
                const double wiener = xi / (1.0 + xi);
                raw_gain[k] = detail::d_clamp(wiener, g_min, 1.0);
                staged_prev_gamma[k] = gamma;
            }

            if (smooth_radius == 0u) {
                budget.charge(static_cast<std::uint64_t>(bins));
                smoothed_gain = raw_gain;
            } else {
                for (std::size_t k = 0u; k < bins; ++k) {
                    const std::size_t lo = (k >= smooth_radius) ? (k - smooth_radius) : 0u;
                    const std::size_t hi = std::min(k + smooth_radius, bins - 1u);
                    budget.charge(static_cast<std::uint64_t>(hi - lo + 1u));
                    double w_sum = 0.0;
                    double g_sum = 0.0;
                    for (std::size_t j = lo; j <= hi; ++j) {
                        const std::size_t dist = (k >= j) ? (k - j) : (j - k);
                        const double w = static_cast<double>((smooth_radius + 1u) - dist);
                        w_sum += w;
                        g_sum += w * raw_gain[j];
                    }
                    smoothed_gain[k] = detail::d_clamp(g_sum / w_sum, g_min, 1.0);
                }
            }

            budget.charge(static_cast<std::uint64_t>(bins));
            for (std::size_t k = 0u; k < bins; ++k) {
                const double g = smoothed_gain[k];
                staged_prev_gain[k] = g;
                spec_re[k] *= g;
                spec_im[k] *= g;
            }

            irfft_backward(spec_re, spec_im, full_re, full_im, fft_re, fft_im, time_frame);
            budget.charge(static_cast<std::uint64_t>(nf));
            for (std::size_t j = 0u; j < nf; ++j) {
                const double w = window_[j];
                ola_buf[start + j] += time_frame[j] * w;
                ola_norm[start + j] += w * w;
            }
        }

        for (std::size_t i = 0u; i < padded_len; ++i) {
            budget.charge(1u);
            const double val = (ola_norm[i] > COLA_NORM_FLOOR) ? (ola_buf[i] / ola_norm[i]) : ola_buf[i];
            if (i >= pad && i < pad + frames) {
                staged_out.push_back(detail::finish_output_sample(val));
            } else if (!detail::d_isfinite(val)) {
                detail::fail(Error::NonFiniteOutput, "non-finite OLA padding");
            }
        }

        prev_gain_ = std::move(staged_prev_gain);
        prev_gamma_ = std::move(staged_prev_gamma);
        std::memcpy(samples, staged_out.data(), frames * sizeof(double));
        detail::secure_zero_vec(staged_out);
        detail::secure_zero_vec(padded);
        detail::secure_zero_vec(ola_buf);
    }

    void invalidate_moved_from() noexcept {
        has_profile_ = false;
        window_.clear();
        cos_tw_.clear();
        sin_tw_.clear();
        bitrev_.clear();
        noise_power_.clear();
        prev_gain_.clear();
        prev_gamma_.clear();
    }

    bool is_live() const noexcept {
        const std::size_t nf = config_.fft_size;
        const std::size_t bins = nf / 2u + 1u;
        return nf >= MIN_FFT_SIZE && window_.size() == nf && cos_tw_.size() == nf / 2u &&
               sin_tw_.size() == nf / 2u && bitrev_.size() == nf &&
               prev_gain_.size() == bins && prev_gamma_.size() == bins &&
               (!has_profile_ || noise_power_.size() == bins);
    }

    void require_live() const {
        if (!is_live()) {
            detail::fail(Error::ShapeMismatch, "spectral denoiser is in a moved-from state");
        }
    }

    void radix2_core(std::vector<double>& re, std::vector<double>& im, double sign) const noexcept {
        const std::size_t nf = config_.fft_size;
        std::size_t half = 1u;
        while (half < nf) {
            const std::size_t full = half * 2u;
            const std::size_t step = nf / full;
            for (std::size_t block = 0u; block < nf; block += full) {
                for (std::size_t j = 0u; j < half; ++j) {
                    const std::size_t tw_idx = j * step;
                    const double wr = cos_tw_[tw_idx];
                    const double wi = sign * sin_tw_[tw_idx];
                    const std::size_t idx_even = block + j;
                    const std::size_t idx_odd = idx_even + half;
                    const double or_v = re[idx_odd];
                    const double oi_v = im[idx_odd];
                    const double tr = wr * or_v - wi * oi_v;
                    const double ti = wr * oi_v + wi * or_v;
                    const double er = re[idx_even];
                    const double ei = im[idx_even];
                    re[idx_odd] = er - tr;
                    im[idx_odd] = ei - ti;
                    re[idx_even] = er + tr;
                    im[idx_even] = ei + ti;
                }
            }
            half = full;
        }
    }

    void rfft_forward(const std::vector<double>& time_in,
                      std::vector<double>& fft_re,
                      std::vector<double>& fft_im,
                      std::vector<double>& spec_re,
                      std::vector<double>& spec_im) const {
        const std::size_t nf = config_.fft_size;
        const std::size_t bins = nf / 2u + 1u;
        for (std::size_t i = 0u; i < nf; ++i) {
            fft_re[i] = time_in[bitrev_[i]];
            fft_im[i] = 0.0;
        }
        radix2_core(fft_re, fft_im, -1.0);
        for (std::size_t i = 0u; i < bins; ++i) {
            if (!detail::d_isfinite(fft_re[i]) || !detail::d_isfinite(fft_im[i])) {
                detail::fail(Error::NonFiniteOutput, "non-finite FFT output");
            }
            spec_re[i] = fft_re[i];
            spec_im[i] = fft_im[i];
        }
    }

    void irfft_backward(const std::vector<double>& spec_re,
                        const std::vector<double>& spec_im,
                        std::vector<double>& full_re,
                        std::vector<double>& full_im,
                        std::vector<double>& fft_re,
                        std::vector<double>& fft_im,
                        std::vector<double>& time_out) const {
        const std::size_t nf = config_.fft_size;
        const std::size_t half = nf / 2u;
        const double inv_n = 1.0 / static_cast<double>(nf);
        full_re[0u] = spec_re[0u];
        full_im[0u] = 0.0;
        full_re[half] = spec_re[half];
        full_im[half] = 0.0;
        for (std::size_t k = 1u; k < half; ++k) {
            full_re[k] = spec_re[k];
            full_im[k] = spec_im[k];
            full_re[nf - k] = spec_re[k];
            full_im[nf - k] = -spec_im[k];
        }
        for (std::size_t i = 0u; i < nf; ++i) {
            const std::size_t br = bitrev_[i];
            fft_re[i] = full_re[br];
            fft_im[i] = full_im[br];
        }
        radix2_core(fft_re, fft_im, 1.0);
        for (std::size_t i = 0u; i < nf; ++i) {
            const double v = fft_re[i] * inv_n;
            if (!detail::d_isfinite(v)) {
                detail::fail(Error::NonFiniteOutput, "non-finite IFFT output");
            }
            time_out[i] = v;
        }
    }

    SpectralDenoiserConfig config_{};
    double gain_floor_{1.0};
    bool has_profile_{false};
    std::vector<double> window_;
    std::vector<double> cos_tw_;
    std::vector<double> sin_tw_;
    std::vector<std::size_t> bitrev_;
    std::vector<double> noise_power_;
    std::vector<double> prev_gain_;
    std::vector<double> prev_gamma_;
};

// ============================================================================
// 2. DeClicker & De-Crackle
// ============================================================================

enum class DeClickMode {
    Standard = 0,
    DeCrackle = 1
};

struct DeClickerConfig {
    double threshold_sigma{6.0};
    double mad_floor{1.0e-4};
    std::size_t window_size{15u};
    std::size_t max_click_len{64u};
    DeClickMode mode{DeClickMode::Standard};
    double crackle_suppression{0.0};

    static DeClickerConfig decrackle_default() noexcept {
        return DeClickerConfig{4.5, 1.0e-4, 7u, 6u, DeClickMode::DeCrackle, 0.85};
    }
};

class DeClicker {
public:
    explicit DeClicker(DeClickerConfig config = DeClickerConfig{}) {
        const double sigma = validate_finite_range("threshold_sigma", config.threshold_sigma, 2.0, 30.0);
        const double mad_fl = validate_finite_range("mad_floor", config.mad_floor, 1.0e-7, 0.1);
        if (config.window_size == 0u) {
            detail::fail(Error::ZeroDimension, "window_size must be > 0", "window_size");
        }
        if (config.window_size < 5u) {
            detail::fail(Error::OutOfRange, "window_size must be >= 5", "window_size");
        }
        if (config.window_size > MAX_CLICK_WINDOW) {
            detail::fail(Error::LimitExceeded, "window_size > MAX_CLICK_WINDOW", "window_size");
        }
        if ((config.window_size % 2u) == 0u) {
            detail::fail(Error::OutOfRange, "window_size must be odd", "window_size");
        }
        if (config.max_click_len == 0u) {
            detail::fail(Error::ZeroDimension, "max_click_len must be > 0", "max_click_len");
        }
        if (config.max_click_len > MAX_CLICK_RUN) {
            detail::fail(Error::LimitExceeded, "max_click_len > MAX_CLICK_RUN", "max_click_len");
        }
        if (config.mode != DeClickMode::Standard && config.mode != DeClickMode::DeCrackle) {
            detail::fail(Error::OutOfRange, "invalid DeClickMode", "mode");
        }
        const double crackle = validate_finite_range("crackle_suppression", config.crackle_suppression, 0.0, 1.0);
        config_ = DeClickerConfig{sigma, mad_fl, config.window_size, config.max_click_len, config.mode, crackle};
    }

    DeClickerConfig config() const noexcept { return config_; }
    std::size_t last_repaired_samples() const noexcept { return last_repaired_samples_; }

    std::vector<double> process(const std::vector<double>& input) {
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (frames == 0u) {
            last_repaired_samples_ = 0u;
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        precheck_process_budget(frames, budget);
        std::vector<double> out(input);
        process_validated_with_budget(out.data(), frames, budget);
        return out;
    }

    void process(const double* input, double* output, std::size_t frames) {
        if (frames > 0u && (input == nullptr || output == nullptr)) {
            detail::fail(Error::NullPointer, "null input/output pointer");
        }
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping input and output buffers");
        }
        if (frames == 0u) {
            last_repaired_samples_ = 0u;
            return;
        }
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_with_budget(work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::vector<double>& samples) {
        WorkBudget budget;
        process_with_budget(samples.data(), samples.size(), budget);
    }

    void process_inplace(double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) {
            detail::fail(Error::NullPointer, "null samples pointer", "samples");
        }
        WorkBudget budget;
        process_with_budget(samples, frames, budget);
    }

    void process_with_budget(double* samples, std::size_t n, WorkBudget& budget) {
        detail::validate_mono_samples_with_budget(samples, n, budget);
        if (n == 0u) {
            last_repaired_samples_ = 0u;
            return;
        }
        precheck_process_budget(n, budget);
        process_validated_with_budget(samples, n, budget);
    }

private:
    void precheck_process_budget(std::size_t n, WorkBudget& budget) const {
        if (n < 5u) {
            budget.require(static_cast<std::uint64_t>(n));
            return;
        }
        const bool crackle_on =
            (config_.mode == DeClickMode::DeCrackle || config_.crackle_suppression > 0.0);
        const std::size_t w_micro = std::min<std::size_t>(config_.window_size, 7u);
        // Deterministic lower bound of declick_pass charges, rejected BEFORE allocating.
        std::uint64_t lb = pass_min_work(n, config_.window_size);
        if (crackle_on) lb += pass_min_work(n, w_micro);
        budget.require(lb);
    }

    void process_validated_with_budget(double* samples, std::size_t n, WorkBudget& budget) {
        if (n < 5u) {
            std::vector<double> staged(n, 0.0);
            budget.charge(static_cast<std::uint64_t>(n));
            for (std::size_t i = 0u; i < n; ++i) {
                staged[i] = flush_denormal_unchecked(samples[i]);
            }
            std::memcpy(samples, staged.data(), n * sizeof(double));
            detail::secure_zero_vec(staged);
            last_repaired_samples_ = 0u;
            return;
        }

        const bool crackle_on =
            (config_.mode == DeClickMode::DeCrackle || config_.crackle_suppression > 0.0);
        const double mix = (config_.crackle_suppression > 0.0) ? config_.crackle_suppression : 0.85;
        const std::size_t w_micro = std::min<std::size_t>(config_.window_size, 7u);
        const std::size_t max_micro_len = std::min<std::size_t>(config_.max_click_len, 4u);

        std::vector<double> staged(n, 0.0);
        for (std::size_t i = 0u; i < n; ++i) {
            staged[i] = flush_denormal_unchecked(samples[i]);
        }
        // One flag per sample so Pass-1 + Pass-2 never double-count a repaired index.
        std::vector<unsigned char> repaired_mask(n, 0u);

        std::size_t repaired = declick_pass(
            staged, config_.window_size, config_.threshold_sigma,
            config_.mad_floor, config_.max_click_len, 1.0, budget, repaired_mask);

        if (crackle_on) {
            const double sigma_micro = detail::d_min(config_.threshold_sigma, 3.5 + 1.5 * (1.0 - mix));
            repaired += declick_pass(
                staged, w_micro, sigma_micro, config_.mad_floor, max_micro_len, mix, budget,
                repaired_mask);
        }

        last_repaired_samples_ = repaired;
        std::memcpy(samples, staged.data(), n * sizeof(double));
        detail::secure_zero_vec(staged);
    }

    struct SlidingMedianMad {
        std::array<double, MAX_CLICK_WINDOW> ring{};
        std::array<double, MAX_CLICK_WINDOW> sorted{};
        std::size_t head{0u};
        std::size_t count{0u};
        std::size_t capacity{0u};

        explicit SlidingMedianMad(std::size_t cap) noexcept : capacity(cap) {}

        std::size_t lower_bound(double val) const noexcept {
            std::size_t lo = 0u;
            std::size_t hi = count;
            while (lo < hi) {
                const std::size_t mid = lo + (hi - lo) / 2u;
                if (sorted[mid] < val) lo = mid + 1u;
                else hi = mid;
            }
            return lo;
        }

        void push(double val) noexcept {
            if (capacity == 0u) return;
            if (count == capacity) {
                const double old = ring[head];
                const std::size_t rm = lower_bound(old);
                if (rm < count) {
                    const std::size_t tail = count - rm - 1u;
                    if (tail > 0u) {
                        std::memmove(&sorted[rm], &sorted[rm + 1u], tail * sizeof(double));
                    }
                    --count;
                }
                ring[head] = val;
                head = (head + 1u) % capacity;
            } else {
                const std::size_t tail_idx = (head + count) % capacity;
                ring[tail_idx] = val;
            }
            const std::size_t ins = lower_bound(val);
            if (count > ins) {
                std::memmove(&sorted[ins + 1u], &sorted[ins], (count - ins) * sizeof(double));
            }
            sorted[ins] = val;
            ++count;
        }

        double median() const noexcept {
            if (count == 0u) return 0.0;
            if ((count % 2u) == 1u) return sorted[count / 2u];
            return 0.5 * (sorted[count / 2u - 1u] + sorted[count / 2u]);
        }
    };

    // Lower bound of every budget charge made by one declick_pass over `n` samples.
    static std::uint64_t pass_min_work(std::size_t n, std::size_t w) noexcept {
        const std::uint64_t eff_w = static_cast<std::uint64_t>(std::min(w, n));
        const std::uint64_t nn = static_cast<std::uint64_t>(n);
        return eff_w + nn * eff_w + UINT64_C(2) * nn;
    }

    static std::size_t declick_pass(std::vector<double>& staged,
                                    std::size_t w,
                                    double threshold_sigma,
                                    double mad_floor,
                                    std::size_t max_click_len,
                                    double blend_mix,
                                    WorkBudget& budget,
                                    std::vector<unsigned char>& repaired_mask) {
        const std::size_t n = staged.size();
        const std::size_t half = w / 2u;
        const std::size_t eff_w = std::min(w, n);
        std::vector<double> src_copy(staged);
        std::vector<unsigned char> flagged(n, 0u);
        std::vector<SlidingMedianMad> win_holder(1u, SlidingMedianMad(eff_w));
        SlidingMedianMad& win_d = win_holder[0];
        std::vector<double> detrended(MAX_CLICK_WINDOW, 0.0);
        std::vector<double> devs(MAX_CLICK_WINDOW, 0.0);

        for (std::size_t j = 0u; j < eff_w; ++j) {
            budget.charge(1u);
            const double dv = (j == 0u) ? (src_copy[1u] - src_copy[0u]) : (src_copy[j] - src_copy[j - 1u]);
            win_d.push(dv);
        }

        budget.charge(static_cast<std::uint64_t>(n));
        for (std::size_t i = 0u; i < n; ++i) {
            std::size_t lo = 0u, hi = eff_w - 1u;
            if (n > w && i > half) {
                if (i + half < n) {
                    hi = i + half;
                    win_d.push(src_copy[hi] - src_copy[hi - 1u]);
                    lo = i - half;
                } else {
                    lo = n - eff_w;
                    hi = n - 1u;
                }
            }
            const double slope = win_d.median();
            const std::size_t m = hi - lo + 1u;
            budget.charge(static_cast<std::uint64_t>(m));

            for (std::size_t j = 0u; j < m; ++j) {
                const double offset = static_cast<double>(lo + j) - static_cast<double>(i);
                detrended[j] = src_copy[lo + j] - slope * offset;
            }
            std::sort(detrended.begin(), detrended.begin() + static_cast<std::ptrdiff_t>(m));
            const double med = (m % 2u == 1u)
                ? detrended[m / 2u]
                : 0.5 * (detrended[m / 2u - 1u] + detrended[m / 2u]);

            for (std::size_t j = 0u; j < m; ++j) {
                devs[j] = detail::d_abs((src_copy[lo + j] - slope * (static_cast<double>(lo + j) - static_cast<double>(i))) - med);
            }
            std::sort(devs.begin(), devs.begin() + static_cast<std::ptrdiff_t>(m));
            const double mad = (m % 2u == 1u)
                ? devs[m / 2u]
                : 0.5 * (devs[m / 2u - 1u] + devs[m / 2u]);
            const double scale = 1.4826 * mad + mad_floor;
            if (detail::d_abs(src_copy[i] - med) > threshold_sigma * scale) {
                flagged[i] = 1u;
            }
        }

        budget.charge(static_cast<std::uint64_t>(n));
        std::size_t repaired = 0u;
        std::size_t idx = 0u;
        while (idx < n) {
            budget.charge(1u);
            if (flagged[idx] == 0u) {
                ++idx;
                continue;
            }
            const std::size_t start = idx;
            while (idx < n && flagged[idx] != 0u) {
                budget.charge(1u);
                ++idx;
            }
            const std::size_t end = idx;
            const std::size_t run_len = end - start;
            if (run_len > max_click_len) continue;

            if (start > 0u && end < n) {
                const double y0 = src_copy[start - 1u];
                const double y1 = src_copy[end];
                const double m0 = (start >= 2u && flagged[start - 2u] == 0u) ? (y0 - src_copy[start - 2u]) : 0.0;
                const double m1 = (end + 1u < n && flagged[end + 1u] == 0u) ? (src_copy[end + 1u] - y1) : 0.0;
                const double l_span = static_cast<double>(run_len + 1u);
                const double margin = 0.5 * detail::d_abs(y1 - y0) + detail::d_max(detail::d_abs(m0), detail::d_abs(m1));
                const double lo_clamp = detail::d_min(y0, y1) - margin;
                const double hi_clamp = detail::d_max(y0, y1) + margin;
                for (std::size_t k = 0u; k < run_len; ++k) {
                    budget.charge(1u);
                    const double t = static_cast<double>(k + 1u) / l_span;
                    const double t2 = t * t;
                    const double t3 = t2 * t;
                    const double h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                    const double h10 = t3 - 2.0 * t2 + t;
                    const double h01 = -2.0 * t3 + 3.0 * t2;
                    const double h11 = t3 - t2;
                    const double val = detail::d_clamp(
                        h00 * y0 + h10 * (l_span * m0) + h01 * y1 + h11 * (l_span * m1),
                        lo_clamp, hi_clamp);
                    const double orig = staged[start + k];
                    staged[start + k] = detail::finish_output_sample(orig + blend_mix * (val - orig));
                    if (repaired_mask[start + k] == 0u) {
                        repaired_mask[start + k] = 1u;
                        ++repaired;
                    }
                }
            } else if (end < n) {
                const double anchor = src_copy[end];
                for (std::size_t k = start; k < end; ++k) {
                    budget.charge(1u);
                    const double orig = staged[k];
                    staged[k] = detail::finish_output_sample(orig + blend_mix * (anchor - orig));
                    if (repaired_mask[k] == 0u) {
                        repaired_mask[k] = 1u;
                        ++repaired;
                    }
                }
            } else if (start > 0u) {
                const double anchor = src_copy[start - 1u];
                for (std::size_t k = start; k < end; ++k) {
                    budget.charge(1u);
                    const double orig = staged[k];
                    staged[k] = detail::finish_output_sample(orig + blend_mix * (anchor - orig));
                    if (repaired_mask[k] == 0u) {
                        repaired_mask[k] = 1u;
                        ++repaired;
                    }
                }
            }
        }
        return repaired;
    }

    DeClickerConfig config_{};
    std::size_t last_repaired_samples_{0u};
};

// ============================================================================
// 3. DeClipper
// ============================================================================

struct DeClipperConfig {
    double threshold{0.98};
    std::size_t max_clip_run{MAX_CLIP_RUN};
    double gain_headroom_db{0.0};
};

class DeClipper {
public:
    explicit DeClipper(DeClipperConfig config = DeClipperConfig{}) {
        const double thresh = validate_finite_range(
            "threshold", config.threshold, MIN_CLIP_THRESHOLD, MAX_CLIP_THRESHOLD);
        if (config.max_clip_run == 0u) {
            detail::fail(Error::ZeroDimension, "max_clip_run must be > 0", "max_clip_run");
        }
        if (config.max_clip_run > MAX_CLIP_RUN) {
            detail::fail(Error::LimitExceeded, "max_clip_run > MAX_CLIP_RUN", "max_clip_run");
        }
        const double headroom = validate_finite_range(
            "gain_headroom_db", config.gain_headroom_db, -24.0, 0.0);
        config_ = DeClipperConfig{thresh, config.max_clip_run, headroom};
        post_gain_ = detail::db_to_linear_clamped(headroom);
    }

    DeClipperConfig config() const noexcept { return config_; }
    std::size_t last_repaired_samples() const noexcept { return last_repaired_samples_; }

    std::vector<double> process(const std::vector<double>& input) {
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (frames == 0u) {
            last_repaired_samples_ = 0u;
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        budget.require(UINT64_C(3) * static_cast<std::uint64_t>(frames));
        std::vector<double> out(input);
        process_validated_with_budget(out.data(), frames, budget);
        return out;
    }

    void process(const double* input, double* output, std::size_t frames) {
        if (frames > 0u && (input == nullptr || output == nullptr)) {
            detail::fail(Error::NullPointer, "null input/output pointer");
        }
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping input and output buffers");
        }
        if (frames == 0u) {
            last_repaired_samples_ = 0u;
            return;
        }
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_with_budget(work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::vector<double>& samples) {
        WorkBudget budget;
        process_with_budget(samples.data(), samples.size(), budget);
    }

    void process_inplace(double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) {
            detail::fail(Error::NullPointer, "null samples pointer", "samples");
        }
        WorkBudget budget;
        process_with_budget(samples, frames, budget);
    }

    void process_with_budget(double* samples, std::size_t n, WorkBudget& budget) {
        detail::validate_mono_samples_with_budget(samples, n, budget);
        if (n == 0u) {
            last_repaired_samples_ = 0u;
            return;
        }
        // Scan (>= n) + copy (n) + final gain loop (n) are deterministic lower bounds.
        budget.require(UINT64_C(3) * static_cast<std::uint64_t>(n));
        process_validated_with_budget(samples, n, budget);
    }

private:
    void process_validated_with_budget(double* samples, std::size_t n, WorkBudget& budget) {
        const double thresh = config_.threshold;
        budget.charge(static_cast<std::uint64_t>(n));
        std::vector<double> staged(n, 0.0);
        for (std::size_t i = 0u; i < n; ++i) {
            staged[i] = flush_denormal_unchecked(samples[i]);
        }

        std::size_t repaired = 0u;
        std::size_t idx = 0u;
        while (idx < n) {
            budget.charge(1u);
            const double s = staged[idx];
            if (detail::d_abs(s) < thresh) {
                ++idx;
                continue;
            }
            const bool sign_pos = (s >= 0.0);
            const std::size_t start = idx;
            while (idx < n && detail::d_abs(staged[idx]) >= thresh && (staged[idx] >= 0.0) == sign_pos) {
                budget.charge(1u);
                ++idx;
            }
            const std::size_t end = idx;
            const std::size_t run_len = end - start;
            if (run_len > config_.max_clip_run || start == 0u || end >= n) continue;

            const double y0 = flush_denormal_unchecked(samples[start - 1u]);
            const double y1 = flush_denormal_unchecked(samples[end]);
            const double m0 = (start >= 2u && detail::d_abs(samples[start - 2u]) < thresh)
                ? (y0 - flush_denormal_unchecked(samples[start - 2u])) : 0.0;
            const double m1 = (end + 1u < n && detail::d_abs(samples[end + 1u]) < thresh)
                ? (flush_denormal_unchecked(samples[end + 1u]) - y1) : 0.0;

            const double l_span = static_cast<double>(run_len + 1u);
            const double max_delta = 0.5 * l_span * (detail::d_abs(m0) + detail::d_abs(m1));
            double run_peak = thresh;
            for (std::size_t k = start; k < end; ++k) {
                run_peak = detail::d_max(run_peak, detail::d_abs(staged[k]));
            }
            const double base_hi = detail::d_max(detail::d_max(detail::d_abs(y0), detail::d_abs(y1)), run_peak) + max_delta;

            for (std::size_t k = 0u; k < run_len; ++k) {
                budget.charge(1u);
                const double t = static_cast<double>(k + 1u) / l_span;
                const double t2 = t * t;
                const double t3 = t2 * t;
                const double h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                const double h10 = t3 - 2.0 * t2 + t;
                const double h01 = -2.0 * t3 + 3.0 * t2;
                const double h11 = t3 - t2;
                const double raw = h00 * y0 + h10 * (l_span * m0) + h01 * y1 + h11 * (l_span * m1);
                const double orig = staged[start + k];
                if (sign_pos) {
                    const double fl = (m0 > 0.0 && m1 < 0.0) ? orig : -base_hi;
                    staged[start + k] = detail::d_clamp(raw, fl, base_hi);
                } else {
                    const double cl = (m0 < 0.0 && m1 > 0.0) ? orig : base_hi;
                    staged[start + k] = detail::d_clamp(raw, -base_hi, cl);
                }
                ++repaired;
            }
        }

        const bool apply_gain = (detail::d_abs(post_gain_ - 1.0) > 1.0e-15);
        for (std::size_t i = 0u; i < n; ++i) {
            budget.charge(1u);
            staged[i] = detail::finish_output_sample(apply_gain ? (staged[i] * post_gain_) : staged[i]);
        }

        last_repaired_samples_ = repaired;
        std::memcpy(samples, staged.data(), n * sizeof(double));
        detail::secure_zero_vec(staged);
    }

    DeClipperConfig config_{};
    double post_gain_{1.0};
    std::size_t last_repaired_samples_{0u};
};

// ============================================================================
// 4. DeHummer
// ============================================================================

enum class HumFrequency {
    Hz50 = 0,
    Hz60 = 1
};

struct DeHummerConfig {
    HumFrequency fundamental{HumFrequency::Hz60};
    std::size_t harmonics{5u};
    double q{30.0};
};

class DeHummer {
public:
    DeHummer(double sample_rate_hz, std::size_t channels, DeHummerConfig config = DeHummerConfig{}) {
        sample_rate_hz_ = validate_sample_rate(sample_rate_hz);
        channels_ = validate_channels(channels);
        if (config.fundamental != HumFrequency::Hz50 && config.fundamental != HumFrequency::Hz60) {
            detail::fail(Error::OutOfRange, "invalid HumFrequency", "fundamental");
        }
        if (config.harmonics == 0u) {
            detail::fail(Error::ZeroDimension, "harmonics must be > 0", "harmonics");
        }
        if (config.harmonics > MAX_HUM_HARMONICS) {
            detail::fail(Error::LimitExceeded, "harmonics > MAX_HUM_HARMONICS", "harmonics");
        }
        const double q = validate_positive_nonzero("q", config.q, 1.0, 100.0);
        config_ = DeHummerConfig{config.fundamental, config.harmonics, q};

        const double f0 = (config.fundamental == HumFrequency::Hz50) ? 50.0 : 60.0;
        const double nyquist = NYQUIST_GUARD_RATIO * sample_rate_hz_;
        for (std::size_t h = 1u; h <= config.harmonics; ++h) {
            const double freq_hz = f0 * static_cast<double>(h);
            if (freq_hz >= nyquist) break;
            const double w0 = (detail::AR_TWO_PI * freq_hz) / sample_rate_hz_;
            double sin_w0 = 0.0, cos_w0 = 1.0;
            detail::d_sincos(w0, sin_w0, cos_w0);
            const double alpha = sin_w0 / (2.0 * q);
            if (!detail::d_isfinite(alpha) || alpha <= 0.0) {
                detail::fail(Error::UnstableFilter, "invalid notch alpha");
            }
            const detail::BiquadCoeffs coeffs = detail::finalize_biquad(
                1.0, -2.0 * cos_w0, 1.0,
                1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha);
            NotchStage st;
            st.freq_hz = freq_hz;
            st.coeffs = coeffs;
            st.states.assign(channels_, detail::BiquadState{});
            stages_.push_back(std::move(st));
        }
    }

    ~DeHummer() = default;
    DeHummer(const DeHummer&) = default;
    DeHummer& operator=(const DeHummer&) = default;

    DeHummer(DeHummer&& other) noexcept
        : sample_rate_hz_(other.sample_rate_hz_),
          channels_(other.channels_),
          config_(other.config_),
          stages_(std::move(other.stages_)) {
        other.invalidate_moved_from();
    }

    DeHummer& operator=(DeHummer&& other) noexcept {
        if (this != &other) {
            sample_rate_hz_ = other.sample_rate_hz_;
            channels_ = other.channels_;
            config_ = other.config_;
            stages_ = std::move(other.stages_);
            other.invalidate_moved_from();
        }
        return *this;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    std::size_t stage_count() const noexcept { return stages_.size(); }
    DeHummerConfig config() const noexcept { return config_; }

    double stage_freq_hz(std::size_t idx) const {
        if (idx >= stages_.size()) detail::fail(Error::OutOfRange, "stage index out of range", "idx");
        return stages_[idx].freq_hz;
    }

    double stage_max_pole_radius(std::size_t idx) const {
        if (idx >= stages_.size()) detail::fail(Error::OutOfRange, "stage index out of range", "idx");
        return stages_[idx].coeffs.max_pole_radius;
    }

    void reset() noexcept {
        for (auto& st : stages_) {
            std::fill(st.states.begin(), st.states.end(), detail::BiquadState{});
        }
    }

    std::vector<double> process(std::size_t channel_idx, const std::vector<double>& input) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (frames == 0u) {
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        precheck_channel_budget(channel_idx, frames, budget);
        std::vector<double> out(input);
        process_validated_channel_with_budget(channel_idx, out.data(), frames, budget);
        return out;
    }

    void process(std::size_t channel_idx, const double* input, double* output, std::size_t frames) {
        if (frames > 0u && (input == nullptr || output == nullptr)) detail::fail(Error::NullPointer, "null input/output pointer");
        if (frames > MAX_INPUT_FRAMES) detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES", "frames");
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping buffers");
        }
        if (channel_idx >= channels_) detail::fail(Error::ShapeMismatch, "channel index out of range");
        if (frames == 0u) return;
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_channel_with_budget(channel_idx, work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::size_t channel_idx, std::vector<double>& samples) {
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples.data(), samples.size(), budget);
    }

    void process_inplace(std::size_t channel_idx, double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) detail::fail(Error::NullPointer, "null samples pointer", "samples");
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples, frames, budget);
    }

    void process_channel_with_budget(std::size_t channel_idx,
                                     double* samples,
                                     std::size_t frames,
                                     WorkBudget& budget) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        detail::validate_mono_samples_with_budget(samples, frames, budget);
        if (frames == 0u) return;
        precheck_channel_budget(channel_idx, frames, budget);
        process_validated_channel_with_budget(channel_idx, samples, frames, budget);
    }

private:
    void precheck_channel_budget(std::size_t channel_idx,
                                 std::size_t frames,
                                 WorkBudget& budget) const {
        for (const auto& st : stages_) {
            if (channel_idx >= st.states.size()) {
                detail::fail(Error::ShapeMismatch, "hummer stage state missing", "channel_idx");
            }
        }
        // Deterministic per-sample work (>= 1 per stage), rejected BEFORE allocating.
        budget.require(static_cast<std::uint64_t>(frames) *
                       static_cast<std::uint64_t>(stages_.empty() ? 1u : stages_.size()));
    }

    void process_validated_channel_with_budget(std::size_t channel_idx,
                                               double* samples,
                                               std::size_t frames,
                                               WorkBudget& budget) {
        std::vector<detail::BiquadState> staged_states;
        staged_states.reserve(stages_.size());
        for (const auto& st : stages_) {
            staged_states.push_back(st.states[channel_idx]);
        }

        std::vector<double> staged_out;
        staged_out.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            double x = flush_denormal_unchecked(samples[i]);
            if (stages_.empty()) {
                budget.charge(1u);
            } else {
                for (std::size_t s = 0u; s < stages_.size(); ++s) {
                    budget.charge(1u);
                    x = staged_states[s].process_sample(stages_[s].coeffs, x);
                }
            }
            staged_out.push_back(detail::finish_output_sample(x));
        }

        for (std::size_t s = 0u; s < stages_.size(); ++s) {
            stages_[s].states[channel_idx] = staged_states[s];
        }
        std::memcpy(samples, staged_out.data(), frames * sizeof(double));
        detail::secure_zero_vec(staged_out);
    }

    void invalidate_moved_from() noexcept {
        channels_ = 0u;
        stages_.clear();
    }

    struct NotchStage {
        double freq_hz{0.0};
        detail::BiquadCoeffs coeffs{};
        std::vector<detail::BiquadState> states;
    };

    double sample_rate_hz_{48000.0};
    std::size_t channels_{1u};
    DeHummerConfig config_{};
    std::vector<NotchStage> stages_;
};

// ============================================================================
// 5. DeEsser
// ============================================================================

struct DeEsserConfig {
    double sibilance_freq_hz{6000.0};
    double q{1.5};
    double threshold_db{-24.0};
    double ratio{4.0};
    double attack_ms{2.0};
    double release_ms{50.0};
    double max_reduction_db{12.0};
};

class DeEsser {
public:
    DeEsser(double sample_rate_hz, std::size_t channels, DeEsserConfig config = DeEsserConfig{}) {
        sample_rate_hz_ = validate_sample_rate(sample_rate_hz);
        channels_ = validate_channels(channels);
        const double sib_freq = validate_finite_range(
            "sibilance_freq_hz", config.sibilance_freq_hz, MIN_DEESS_FREQ_HZ, MAX_DEESS_FREQ_HZ);
        if (sib_freq >= NYQUIST_GUARD_RATIO * sample_rate_hz_) {
            detail::fail(Error::OutOfRange, "sibilance_freq_hz exceeds Nyquist guard", "sibilance_freq_hz");
        }
        const double q = validate_positive_nonzero("q", config.q, 0.5, 10.0);
        const double thresh_db = validate_finite_range("threshold_db", config.threshold_db, -60.0, 0.0);
        const double ratio = validate_positive_nonzero("ratio", config.ratio, MIN_DEESS_RATIO, MAX_DEESS_RATIO);
        const double att_ms = validate_positive_nonzero("attack_ms", config.attack_ms, 0.1, 100.0);
        const double rel_ms = validate_positive_nonzero("release_ms", config.release_ms, 5.0, 500.0);
        const double max_red = validate_finite_range("max_reduction_db", config.max_reduction_db, 0.0, 24.0);

        config_ = DeEsserConfig{sib_freq, q, thresh_db, ratio, att_ms, rel_ms, max_red};
        const double crossover_hz = detail::d_clamp(sib_freq * 0.65, 1000.0, 0.45 * sample_rate_hz_);
        {
            const double w0 = (detail::AR_TWO_PI * crossover_hz) / sample_rate_hz_;
            double s_w0 = 0.0, c_w0 = 1.0;
            detail::d_sincos(w0, s_w0, c_w0);
            const double alpha = s_w0 / (2.0 * detail::AR_FRAC_1_SQRT_2);
            if (!detail::d_isfinite(alpha) || alpha <= 0.0) {
                detail::fail(Error::UnstableFilter, "invalid Butterworth crossover alpha");
            }
            lp_coeffs_ = detail::finalize_biquad(
                (1.0 - c_w0) * 0.5, 1.0 - c_w0, (1.0 - c_w0) * 0.5,
                1.0 + alpha, -2.0 * c_w0, 1.0 - alpha);
            hp_coeffs_ = detail::finalize_biquad(
                (1.0 + c_w0) * 0.5, -(1.0 + c_w0), (1.0 + c_w0) * 0.5,
                1.0 + alpha, -2.0 * c_w0, 1.0 - alpha);
        }
        {
            const double w0 = (detail::AR_TWO_PI * sib_freq) / sample_rate_hz_;
            double s_w0 = 0.0, c_w0 = 1.0;
            detail::d_sincos(w0, s_w0, c_w0);
            const double alpha = s_w0 / (2.0 * q);
            if (!detail::d_isfinite(alpha) || alpha <= 0.0) {
                detail::fail(Error::UnstableFilter, "invalid bandpass alpha");
            }
            bp_coeffs_ = detail::finalize_biquad(
                alpha, 0.0, -alpha,
                1.0 + alpha, -2.0 * c_w0, 1.0 - alpha);
        }
        attack_coeff_ = time_coeff(att_ms, sample_rate_hz_);
        release_coeff_ = time_coeff(rel_ms, sample_rate_hz_);
        thresh_sq_lin_ = detail::d_pow10(thresh_db / 10.0);
        states_.assign(channels_, ChannelState{});
    }

    ~DeEsser() = default;
    DeEsser(const DeEsser&) = default;
    DeEsser& operator=(const DeEsser&) = default;

    DeEsser(DeEsser&& other) noexcept
        : sample_rate_hz_(other.sample_rate_hz_),
          channels_(other.channels_),
          config_(other.config_),
          lp_coeffs_(other.lp_coeffs_),
          hp_coeffs_(other.hp_coeffs_),
          bp_coeffs_(other.bp_coeffs_),
          attack_coeff_(other.attack_coeff_),
          release_coeff_(other.release_coeff_),
          thresh_sq_lin_(other.thresh_sq_lin_),
          states_(std::move(other.states_)) {
        other.invalidate_moved_from();
    }

    DeEsser& operator=(DeEsser&& other) noexcept {
        if (this != &other) {
            sample_rate_hz_ = other.sample_rate_hz_;
            channels_ = other.channels_;
            config_ = other.config_;
            lp_coeffs_ = other.lp_coeffs_;
            hp_coeffs_ = other.hp_coeffs_;
            bp_coeffs_ = other.bp_coeffs_;
            attack_coeff_ = other.attack_coeff_;
            release_coeff_ = other.release_coeff_;
            thresh_sq_lin_ = other.thresh_sq_lin_;
            states_ = std::move(other.states_);
            other.invalidate_moved_from();
        }
        return *this;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    DeEsserConfig config() const noexcept { return config_; }

    double max_pole_radius() const noexcept {
        return detail::d_max(lp_coeffs_.max_pole_radius,
                             detail::d_max(hp_coeffs_.max_pole_radius, bp_coeffs_.max_pole_radius));
    }

    void reset() noexcept {
        std::fill(states_.begin(), states_.end(), ChannelState{});
    }

    std::vector<double> process(std::size_t channel_idx, const std::vector<double>& input) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        if (channel_idx >= states_.size()) {
            detail::fail(Error::ShapeMismatch, "de-esser channel state missing", "channel_idx");
        }
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (frames == 0u) {
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        budget.require(static_cast<std::uint64_t>(frames));
        std::vector<double> out(input);
        process_validated_channel_with_budget(channel_idx, out.data(), frames, budget);
        return out;
    }

    void process(std::size_t channel_idx, const double* input, double* output, std::size_t frames) {
        if (frames > 0u && (input == nullptr || output == nullptr)) detail::fail(Error::NullPointer, "null pointer");
        if (frames > MAX_INPUT_FRAMES) detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES", "frames");
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping buffers");
        }
        if (channel_idx >= channels_) detail::fail(Error::ShapeMismatch, "channel index out of range");
        if (frames == 0u) return;
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_channel_with_budget(channel_idx, work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::size_t channel_idx, std::vector<double>& samples) {
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples.data(), samples.size(), budget);
    }

    void process_inplace(std::size_t channel_idx, double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) detail::fail(Error::NullPointer, "null samples pointer", "samples");
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples, frames, budget);
    }

    void process_channel_with_budget(std::size_t channel_idx,
                                     double* samples,
                                     std::size_t frames,
                                     WorkBudget& budget) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        detail::validate_mono_samples_with_budget(samples, frames, budget);
        if (frames == 0u) return;

        if (channel_idx >= states_.size()) {
            detail::fail(Error::ShapeMismatch, "de-esser channel state missing", "channel_idx");
        }
        budget.require(static_cast<std::uint64_t>(frames));
        process_validated_channel_with_budget(channel_idx, samples, frames, budget);
    }

private:
    void process_validated_channel_with_budget(std::size_t channel_idx,
                                               double* samples,
                                               std::size_t frames,
                                               WorkBudget& budget) {
        ChannelState st = states_[channel_idx];
        std::vector<double> staged;
        staged.reserve(frames);
        const double slope = 1.0 - (1.0 / config_.ratio);
        const double rms_alpha = detail::d_min(attack_coeff_, release_coeff_);

        for (std::size_t i = 0u; i < frames; ++i) {
            budget.charge(1u);
            const double x = flush_denormal_unchecked(samples[i]);
            const double lo1 = st.lp1.process_sample(lp_coeffs_, x);
            const double lo = st.lp2.process_sample(lp_coeffs_, lo1);
            const double hi1 = st.hp1.process_sample(hp_coeffs_, x);
            const double hi = st.hp2.process_sample(hp_coeffs_, hi1);
            const double det = st.bp.process_sample(bp_coeffs_, x);
            const double det_sq = det * det;
            if (!detail::d_isfinite(det_sq)) {
                detail::fail(Error::NonFiniteOutput, "non-finite detector energy");
            }
            const double next_rms_sq = flush_denormal_unchecked(
                rms_alpha * st.rms_sq + (1.0 - rms_alpha) * det_sq);
            st.rms_sq = next_rms_sq;

            double target_gain = 1.0;
            if (next_rms_sq > 1.0e-24 && next_rms_sq > thresh_sq_lin_) {
                const double rms_db = 10.0 * detail::d_log10(next_rms_sq);
                const double gr_db = detail::d_min(
                    (rms_db - config_.threshold_db) * slope, config_.max_reduction_db);
                target_gain = detail::db_to_linear_clamped(-gr_db);
            }
            const double env_coeff = (target_gain < st.gain_env) ? attack_coeff_ : release_coeff_;
            st.gain_env = detail::d_clamp(
                env_coeff * st.gain_env + (1.0 - env_coeff) * target_gain, 0.0, 1.0);
            staged.push_back(detail::finish_output_sample(lo + st.gain_env * hi));
        }

        states_[channel_idx] = st;
        std::memcpy(samples, staged.data(), frames * sizeof(double));
        detail::secure_zero_vec(staged);
    }

    void invalidate_moved_from() noexcept {
        channels_ = 0u;
        states_.clear();
    }

    struct ChannelState {
        detail::BiquadState lp1{};
        detail::BiquadState lp2{};
        detail::BiquadState hp1{};
        detail::BiquadState hp2{};
        detail::BiquadState bp{};
        double rms_sq{0.0};
        double gain_env{1.0};
    };

    static double time_coeff(double ms, double sr) noexcept {
        const double samples = (ms * 0.001) * sr;
        if (!detail::d_isfinite(samples) || samples <= 0.0) return 0.0;
        return detail::d_clamp(detail::d_exp(-1.0 / samples), 0.0, 1.0);
    }

    double sample_rate_hz_{48000.0};
    std::size_t channels_{1u};
    DeEsserConfig config_{};
    detail::BiquadCoeffs lp_coeffs_{};
    detail::BiquadCoeffs hp_coeffs_{};
    detail::BiquadCoeffs bp_coeffs_{};
    double attack_coeff_{0.0};
    double release_coeff_{0.0};
    double thresh_sq_lin_{1.0};
    std::vector<ChannelState> states_;
};

// ============================================================================
// 6. DcRemover & Neumaier Mean Subtraction
// ============================================================================

struct DcRemoverConfig {
    double pole_r{0.995};
};

class DcRemover {
public:
    explicit DcRemover(std::size_t channels, DcRemoverConfig config = DcRemoverConfig{}) {
        channels_ = validate_channels(channels);
        pole_r_ = validate_finite_range("pole_r", config.pole_r, MIN_DC_POLE_R, MAX_DC_POLE_R);
        const double one_minus_r = 1.0 - pole_r_;
        if (!detail::d_isfinite(one_minus_r) || one_minus_r <= 0.0) {
            detail::fail(Error::UnstableFilter, "1 - R must be strictly positive");
        }
        gain_ = 0.5 * (1.0 + pole_r_);
        states_.assign(channels_, ChannelState{});
    }

    ~DcRemover() = default;
    DcRemover(const DcRemover&) = default;
    DcRemover& operator=(const DcRemover&) = default;

    DcRemover(DcRemover&& other) noexcept
        : pole_r_(other.pole_r_),
          gain_(other.gain_),
          channels_(other.channels_),
          states_(std::move(other.states_)) {
        other.invalidate_moved_from();
    }

    DcRemover& operator=(DcRemover&& other) noexcept {
        if (this != &other) {
            pole_r_ = other.pole_r_;
            gain_ = other.gain_;
            channels_ = other.channels_;
            states_ = std::move(other.states_);
            other.invalidate_moved_from();
        }
        return *this;
    }

    double pole_r() const noexcept { return pole_r_; }
    std::size_t channels() const noexcept { return channels_; }

    void reset() noexcept {
        std::fill(states_.begin(), states_.end(), ChannelState{});
    }

    std::vector<double> process(std::size_t channel_idx, const std::vector<double>& input) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        if (channel_idx >= states_.size()) {
            detail::fail(Error::ShapeMismatch, "dc remover channel state missing", "channel_idx");
        }
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (frames == 0u) {
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        budget.require(static_cast<std::uint64_t>(frames));
        std::vector<double> out(input);
        process_validated_channel_with_budget(channel_idx, out.data(), frames, budget);
        return out;
    }

    void process(std::size_t channel_idx, const double* input, double* output, std::size_t frames) {
        if (frames > 0u && (input == nullptr || output == nullptr)) detail::fail(Error::NullPointer, "null pointer");
        if (frames > MAX_INPUT_FRAMES) detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES", "frames");
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping buffers");
        }
        if (channel_idx >= channels_) detail::fail(Error::ShapeMismatch, "channel index out of range");
        if (frames == 0u) return;
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_channel_with_budget(channel_idx, work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::size_t channel_idx, std::vector<double>& samples) {
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples.data(), samples.size(), budget);
    }

    void process_inplace(std::size_t channel_idx, double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) detail::fail(Error::NullPointer, "null samples pointer", "samples");
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples, frames, budget);
    }

    void process_channel_with_budget(std::size_t channel_idx,
                                     double* samples,
                                     std::size_t frames,
                                     WorkBudget& budget) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        detail::validate_mono_samples_with_budget(samples, frames, budget);
        if (frames == 0u) return;

        if (channel_idx >= states_.size()) {
            detail::fail(Error::ShapeMismatch, "dc remover channel state missing", "channel_idx");
        }
        budget.require(static_cast<std::uint64_t>(frames));
        process_validated_channel_with_budget(channel_idx, samples, frames, budget);
    }

private:
    void process_validated_channel_with_budget(std::size_t channel_idx,
                                               double* samples,
                                               std::size_t frames,
                                               WorkBudget& budget) {
        ChannelState st = states_[channel_idx];
        std::vector<double> staged;
        staged.reserve(frames);
        for (std::size_t i = 0u; i < frames; ++i) {
            budget.charge(1u);
            const double x = flush_denormal_unchecked(samples[i]);
            const double y = detail::finish_output_sample(
                gain_ * (x - st.x_prev) + pole_r_ * st.y_prev);
            st.x_prev = x;
            st.y_prev = y;
            staged.push_back(y);
        }

        states_[channel_idx] = st;
        std::memcpy(samples, staged.data(), frames * sizeof(double));
        detail::secure_zero_vec(staged);
    }

    void invalidate_moved_from() noexcept {
        channels_ = 0u;
        states_.clear();
    }

    struct ChannelState {
        double x_prev{0.0};
        double y_prev{0.0};
    };

    double pole_r_{0.995};
    double gain_{0.9975};
    std::size_t channels_{1u};
    std::vector<ChannelState> states_;
};

namespace detail {

inline double remove_dc_mean_validated_with_budget(double* samples,
                                                  std::size_t frames,
                                                  WorkBudget& budget) {
    double sum = 0.0;
    double c = 0.0;
    for (std::size_t i = 0u; i < frames; ++i) {
        budget.charge(1u);
        const double x = flush_denormal_unchecked(samples[i]);
        const double t = sum + x;
        if (d_abs(sum) >= d_abs(x)) {
            c += (sum - t) + x;
        } else {
            c += (x - t) + sum;
        }
        sum = t;
    }
    const double total = sum + c;
    if (!d_isfinite(total)) {
        fail(Error::NonFiniteOutput, "non-finite Neumaier sum");
    }
    const double mean = flush_denormal_unchecked(total / static_cast<double>(frames));
    if (!d_isfinite(mean)) {
        fail(Error::NonFiniteOutput, "non-finite DC mean");
    }

    std::vector<double> staged;
    staged.reserve(frames);
    for (std::size_t i = 0u; i < frames; ++i) {
        budget.charge(1u);
        const double x = flush_denormal_unchecked(samples[i]);
        staged.push_back(finish_output_sample(x - mean));
    }
    std::memcpy(samples, staged.data(), frames * sizeof(double));
    secure_zero_vec(staged);
    return mean;
}

} // namespace detail

inline double remove_dc_mean_with_budget(double* samples, std::size_t frames, WorkBudget& budget) {
    detail::validate_mono_samples_with_budget(samples, frames, budget);
    if (frames == 0u) return 0.0;
    // Deterministic remaining work (mean pass + subtraction pass), rejected BEFORE allocating.
    budget.require(UINT64_C(2) * static_cast<std::uint64_t>(frames));
    return detail::remove_dc_mean_validated_with_budget(samples, frames, budget);
}

inline double remove_dc_mean_inplace(std::vector<double>& samples) {
    WorkBudget budget;
    return remove_dc_mean_with_budget(samples.data(), samples.size(), budget);
}

inline double remove_dc_mean_inplace(double* samples, std::size_t frames) {
    if (frames > 0u && samples == nullptr) detail::fail(Error::NullPointer, "null samples pointer", "samples");
    WorkBudget budget;
    return remove_dc_mean_with_budget(samples, frames, budget);
}

inline std::vector<double> remove_dc_mean(const std::vector<double>& input) {
    const std::size_t frames = input.size();
    if (frames > MAX_INPUT_FRAMES) {
        detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
    }
    if (frames == 0u) {
        return {};
    }
    WorkBudget budget;
    detail::validate_mono_samples_with_budget(input.data(), frames, budget);
    budget.require(UINT64_C(2) * static_cast<std::uint64_t>(frames));
    std::vector<double> out(input);
    (void)detail::remove_dc_mean_validated_with_budget(out.data(), frames, budget);
    return out;
}

inline double remove_dc_mean(const double* input, double* output, std::size_t frames) {
    if (frames > 0u && (input == nullptr || output == nullptr)) detail::fail(Error::NullPointer, "null pointer");
    if (frames > MAX_INPUT_FRAMES) detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES", "frames");
    if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
        detail::fail(Error::Aliasing, "overlapping buffers");
    }
    if (frames == 0u) return 0.0;
    std::vector<double> work(input, input + frames);
    const double mean = remove_dc_mean_inplace(work);
    std::memcpy(output, work.data(), frames * sizeof(double));
    detail::secure_zero_vec(work);
    return mean;
}

// ============================================================================
// 7. PhaseRepair (Polarity, Fractional Delay & All-Pass Phase Rotation)
// ============================================================================

struct PhaseChannelConfig {
    bool invert_polarity{false};
    double delay_samples{0.0};
    double allpass_freq_hz{1000.0};
    double allpass_q{detail::AR_FRAC_1_SQRT_2};
    std::size_t allpass_stages{0u};
};

struct PhaseRepairConfig {
    std::array<PhaseChannelConfig, MAX_CHANNELS> per_channel{};
};

struct PhaseAlignment {
    bool invert_polarity{false};
    std::int64_t delay_frames{0};
    double correlation{0.0};
};

inline PhaseAlignment estimate_channel_phase_alignment(const double* reference,
                                                     const double* target,
                                                     std::size_t frames,
                                                     std::size_t max_lag) {
    if (frames == 0u) {
        detail::fail(Error::ZeroDimension, "empty buffers in phase alignment", "frames");
    }
    if (reference == nullptr || target == nullptr) {
        detail::fail(Error::NullPointer, "null pointer in phase alignment");
    }
    if (frames > MAX_INPUT_FRAMES) {
        detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
    }
    if (max_lag > MAX_PHASE_LAG) {
        detail::fail(Error::LimitExceeded, "max_lag > MAX_PHASE_LAG", "max_lag");
    }

    const std::size_t eff_lag = std::min(max_lag, frames - 1u);
    const std::int64_t lim = static_cast<std::int64_t>(eff_lag);

    // Deterministic validation + correlation work, rejected BEFORE scanning anything.
    WorkBudget budget;
    {
        const std::uint64_t f = static_cast<std::uint64_t>(frames);
        const std::uint64_t l = static_cast<std::uint64_t>(eff_lag);
        const std::uint64_t corr_work = (UINT64_C(2) * l + UINT64_C(1)) * f - l * (l + UINT64_C(1));
        budget.require(UINT64_C(2) * f + corr_work);
    }
    detail::validate_mono_samples_with_budget(reference, frames, budget);
    detail::validate_mono_samples_with_budget(target, frames, budget);

    std::int64_t best_lag = 0;
    double best_abs_corr = -1.0;
    double best_signed_corr = 0.0;

    for (std::int64_t lag = -lim; lag <= lim; ++lag) {
        const std::size_t start_i = (lag < 0) ? static_cast<std::size_t>(-lag) : 0u;
        const std::size_t end_i = (lag > 0) ? (frames - static_cast<std::size_t>(lag)) : frames;
        if (end_i <= start_i) continue;
        budget.charge(static_cast<std::uint64_t>(end_i - start_i));
        double dot = 0.0, e_ref = 0.0, e_tgt = 0.0;
        for (std::size_t i = start_i; i < end_i; ++i) {
            const std::size_t j = static_cast<std::size_t>(static_cast<std::int64_t>(i) + lag);
            const double r = flush_denormal_unchecked(reference[i]);
            const double t = flush_denormal_unchecked(target[j]);
            dot += r * t;
            e_ref += r * r;
            e_tgt += t * t;
        }
        const double denom = detail::d_sqrt(e_ref * e_tgt);
        const double corr = (denom > 1.0e-24) ? (dot / denom) : 0.0;
        if (detail::d_abs(corr) > best_abs_corr) {
            best_abs_corr = detail::d_abs(corr);
            best_signed_corr = corr;
            best_lag = lag;
        }
    }

    return PhaseAlignment{best_signed_corr < 0.0, best_lag, flush_denormal_unchecked(best_signed_corr)};
}

class PhaseRepair {
public:
    PhaseRepair(double sample_rate_hz,
                std::size_t channels,
                PhaseRepairConfig config = PhaseRepairConfig{}) {
        sample_rate_hz_ = validate_sample_rate(sample_rate_hz);
        channels_ = validate_channels(channels);
        config_ = config;
        runtime_.resize(channels_);

        for (std::size_t i = 0u; i < channels_; ++i) {
            const PhaseChannelConfig& cc = config.per_channel[i];
            ChannelRuntime& rt = runtime_[i];
            const double delay = validate_finite_range(
                "delay_samples", cc.delay_samples, 0.0, MAX_PHASE_DELAY_SAMPLES);
            if (cc.allpass_stages > MAX_PHASE_ALLPASS_STAGES) {
                detail::fail(Error::LimitExceeded, "allpass_stages > MAX_PHASE_ALLPASS_STAGES", "allpass_stages");
            }
            rt.invert_polarity = cc.invert_polarity;
            rt.allpass_stages = cc.allpass_stages;
            if (cc.allpass_stages > 0u) {
                const double ap_freq = validate_finite_range(
                    "allpass_freq_hz", cc.allpass_freq_hz, 20.0, NYQUIST_GUARD_RATIO * sample_rate_hz_ - 1.0e-6);
                const double ap_q = validate_positive_nonzero("allpass_q", cc.allpass_q, 0.5, 10.0);
                const double w0 = (detail::AR_TWO_PI * ap_freq) / sample_rate_hz_;
                double s_w0 = 0.0, c_w0 = 1.0;
                detail::d_sincos(w0, s_w0, c_w0);
                const double alpha = s_w0 / (2.0 * ap_q);
                if (!detail::d_isfinite(alpha) || alpha <= 0.0) {
                    detail::fail(Error::UnstableFilter, "invalid allpass alpha");
                }
                rt.ap_coeffs = detail::finalize_biquad(
                    1.0 - alpha, -2.0 * c_w0, 1.0 + alpha,
                    1.0 + alpha, -2.0 * c_w0, 1.0 - alpha);
                config_.per_channel[i].allpass_freq_hz = ap_freq;
                config_.per_channel[i].allpass_q = ap_q;
            }
            if (delay > 0.0) {
                std::size_t int_d = static_cast<std::size_t>(detail::d_floor(delay));
                double frac = delay - static_cast<double>(int_d);
                if (int_d >= 1u && frac < 0.5 && frac > 1.0e-9) {
                    --int_d;
                    frac += 1.0;
                    rt.use_thiran = true;
                    rt.thiran_a = (1.0 - frac) / (1.0 + frac);
                } else if (frac >= 0.5) {
                    rt.use_thiran = true;
                    rt.thiran_a = (1.0 - frac) / (1.0 + frac);
                }
                rt.int_delay = int_d;
                rt.frac_delay = frac;
                if (int_d > 0u) {
                    rt.ring.assign(int_d + 1u, 0.0);
                }
            }
            config_.per_channel[i].delay_samples = delay;
        }
    }

    ~PhaseRepair() {
        wipe_buffers();
    }
    PhaseRepair(const PhaseRepair&) = default;
    PhaseRepair& operator=(const PhaseRepair&) = default;

    PhaseRepair(PhaseRepair&& other) noexcept
        : sample_rate_hz_(other.sample_rate_hz_),
          channels_(other.channels_),
          config_(other.config_),
          runtime_(std::move(other.runtime_)) {
        other.invalidate_moved_from();
    }

    PhaseRepair& operator=(PhaseRepair&& other) noexcept {
        if (this != &other) {
            wipe_buffers();
            sample_rate_hz_ = other.sample_rate_hz_;
            channels_ = other.channels_;
            config_ = other.config_;
            runtime_ = std::move(other.runtime_);
            other.invalidate_moved_from();
        }
        return *this;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    PhaseRepairConfig config() const noexcept { return config_; }

    double max_pole_radius() const noexcept {
        double max_r = 0.0;
        for (const auto& rt : runtime_) {
            if (rt.allpass_stages > 0u) {
                max_r = detail::d_max(max_r, rt.ap_coeffs.max_pole_radius);
            }
            if (rt.use_thiran) {
                max_r = detail::d_max(max_r, detail::d_abs(rt.thiran_a));
            }
        }
        return max_r;
    }

    void reset() noexcept {
        for (auto& rt : runtime_) {
            rt.thiran_x_prev = 0.0;
            rt.thiran_y_prev = 0.0;
            rt.lin_x_prev = 0.0;
            rt.ring_pos = 0u;
            std::fill(rt.ring.begin(), rt.ring.end(), 0.0);
            rt.ap_states.fill(detail::BiquadState{});
        }
    }

    std::vector<double> process(std::size_t channel_idx, const std::vector<double>& input) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        if (channel_idx >= runtime_.size()) {
            detail::fail(Error::ShapeMismatch, "phase repair channel runtime missing", "channel_idx");
        }
        const std::size_t frames = input.size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames exceeds MAX_INPUT_FRAMES", "frames");
        }
        if (frames == 0u) {
            return {};
        }
        WorkBudget budget;
        detail::validate_mono_samples_with_budget(input.data(), frames, budget);
        budget.require(static_cast<std::uint64_t>(frames) *
                       (UINT64_C(1) + static_cast<std::uint64_t>(runtime_[channel_idx].allpass_stages)));
        std::vector<double> out(input);
        process_validated_channel_with_budget(channel_idx, out.data(), frames, budget);
        return out;
    }

    void process(std::size_t channel_idx, const double* input, double* output, std::size_t frames) {
        if (frames > 0u && (input == nullptr || output == nullptr)) detail::fail(Error::NullPointer, "null pointer");
        if (frames > MAX_INPUT_FRAMES) detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES", "frames");
        if (detail::slices_overlap(input, frames * sizeof(double), output, frames * sizeof(double))) {
            detail::fail(Error::Aliasing, "overlapping buffers");
        }
        if (channel_idx >= channels_) detail::fail(Error::ShapeMismatch, "channel index out of range");
        if (frames == 0u) return;
        std::vector<double> work(input, input + frames);
        WorkBudget budget;
        process_channel_with_budget(channel_idx, work.data(), frames, budget);
        std::memcpy(output, work.data(), frames * sizeof(double));
        detail::secure_zero_vec(work);
    }

    void process_inplace(std::size_t channel_idx, std::vector<double>& samples) {
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples.data(), samples.size(), budget);
    }

    void process_inplace(std::size_t channel_idx, double* samples, std::size_t frames) {
        if (frames > 0u && samples == nullptr) detail::fail(Error::NullPointer, "null samples pointer", "samples");
        WorkBudget budget;
        process_channel_with_budget(channel_idx, samples, frames, budget);
    }

    void process_channel_with_budget(std::size_t channel_idx,
                                     double* samples,
                                     std::size_t frames,
                                     WorkBudget& budget) {
        if (channel_idx >= channels_) {
            detail::fail(Error::ShapeMismatch, "channel index out of range", "channel_idx");
        }
        detail::validate_mono_samples_with_budget(samples, frames, budget);
        if (frames == 0u) return;

        if (channel_idx >= runtime_.size()) {
            detail::fail(Error::ShapeMismatch, "phase repair channel runtime missing", "channel_idx");
        }
        budget.require(static_cast<std::uint64_t>(frames) *
                       (UINT64_C(1) + static_cast<std::uint64_t>(runtime_[channel_idx].allpass_stages)));
        process_validated_channel_with_budget(channel_idx, samples, frames, budget);
    }

private:
    void wipe_buffers() noexcept {
        for (auto& rt : runtime_) {
            detail::secure_zero_vec(rt.ring);
        }
    }

    void process_validated_channel_with_budget(std::size_t channel_idx,
                                               double* samples,
                                               std::size_t frames,
                                               WorkBudget& budget) {
        ChannelRuntime st = runtime_[channel_idx];
        std::vector<double> staged;
        staged.reserve(frames);
        const std::size_t cap = st.ring.size();

        for (std::size_t i = 0u; i < frames; ++i) {
            budget.charge(1u);
            double x = flush_denormal_unchecked(samples[i]);
            if (st.invert_polarity) {
                x = (x == 0.0) ? 0.0 : -x;
            }
            double y = x;
            if (cap > 0u && st.int_delay > 0u) {
                const std::size_t read_idx = (st.ring_pos + cap - st.int_delay) % cap;
                y = st.ring[read_idx];
                st.ring[st.ring_pos] = x;
                st.ring_pos = (st.ring_pos + 1u) % cap;
            }
            if (st.use_thiran) {
                const double ty = st.thiran_a * y + st.thiran_x_prev - st.thiran_a * st.thiran_y_prev;
                if (!detail::d_isfinite(ty)) {
                    detail::fail(Error::NonFiniteOutput, "non-finite Thiran delay state");
                }
                st.thiran_x_prev = y;
                st.thiran_y_prev = flush_denormal_unchecked(ty);
                y = st.thiran_y_prev;
            } else if (st.frac_delay > 0.0) {
                const double ly = (1.0 - st.frac_delay) * y + st.frac_delay * st.lin_x_prev;
                st.lin_x_prev = y;
                y = ly;
            }
            for (std::size_t s = 0u; s < st.allpass_stages; ++s) {
                budget.charge(1u);
                y = st.ap_states[s].process_sample(st.ap_coeffs, y);
            }
            staged.push_back(detail::finish_output_sample(y));
        }

        detail::secure_zero_vec(runtime_[channel_idx].ring);
        runtime_[channel_idx] = std::move(st);
        std::memcpy(samples, staged.data(), frames * sizeof(double));
        detail::secure_zero_vec(staged);
    }

    void invalidate_moved_from() noexcept {
        channels_ = 0u;
        runtime_.clear();
    }

    struct ChannelRuntime {
        bool invert_polarity{false};
        std::size_t int_delay{0u};
        double frac_delay{0.0};
        bool use_thiran{false};
        double thiran_a{0.0};
        double thiran_x_prev{0.0};
        double thiran_y_prev{0.0};
        double lin_x_prev{0.0};
        std::size_t ring_pos{0u};
        std::vector<double> ring;
        std::size_t allpass_stages{0u};
        detail::BiquadCoeffs ap_coeffs{};
        std::array<detail::BiquadState, MAX_PHASE_ALLPASS_STAGES> ap_states{};
    };

    double sample_rate_hz_{48000.0};
    std::size_t channels_{1u};
    PhaseRepairConfig config_{};
    std::vector<ChannelRuntime> runtime_;
};

// ============================================================================
// 8. Unified RestorationChain
// ============================================================================

class RestorationChain {
public:
    RestorationChain(double sample_rate_hz, std::size_t channels)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          channels_(validate_channels(channels)) {}

    ~RestorationChain() = default;
    RestorationChain(const RestorationChain&) = default;
    RestorationChain& operator=(const RestorationChain&) = default;

    // Moved-from chains are inert (channels() == 0) and reject every operation.
    RestorationChain(RestorationChain&& other) noexcept
        : sample_rate_hz_(other.sample_rate_hz_),
          channels_(other.channels_),
          stages_(std::move(other.stages_)) {
        other.invalidate_moved_from();
    }

    RestorationChain& operator=(RestorationChain&& other) noexcept {
        if (this != &other) {
            sample_rate_hz_ = other.sample_rate_hz_;
            channels_ = other.channels_;
            stages_ = std::move(other.stages_);
            other.invalidate_moved_from();
        }
        return *this;
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    std::size_t channels() const noexcept { return channels_; }
    std::size_t stage_count() const noexcept { return stages_.size(); }

    void add_dc_remover(DcRemoverConfig config = DcRemoverConfig{}) {
        check_capacity();
        Stage st;
        st.kind = StageKind::DcRemove;
        st.dc.emplace_back(channels_, config);
        stages_.push_back(std::move(st));
    }

    void add_de_hummer(DeHummerConfig config = DeHummerConfig{}) {
        check_capacity();
        Stage st;
        st.kind = StageKind::DeHum;
        st.hum.emplace_back(sample_rate_hz_, channels_, config);
        stages_.push_back(std::move(st));
    }

    void add_de_clicker(DeClickerConfig config = DeClickerConfig{}) {
        check_capacity();
        DeClicker proto(config);
        Stage st;
        st.kind = StageKind::DeClick;
        st.clicks.assign(channels_, proto);
        stages_.push_back(std::move(st));
    }

    void add_de_clipper(DeClipperConfig config = DeClipperConfig{}) {
        check_capacity();
        DeClipper proto(config);
        Stage st;
        st.kind = StageKind::DeClip;
        st.clips.assign(channels_, proto);
        stages_.push_back(std::move(st));
    }

    void add_de_esser(DeEsserConfig config = DeEsserConfig{}) {
        check_capacity();
        Stage st;
        st.kind = StageKind::DeEss;
        st.deess.emplace_back(sample_rate_hz_, channels_, config);
        stages_.push_back(std::move(st));
    }

    void add_spectral_denoiser(const SpectralDenoiser& denoiser) {
        check_capacity();
        if (!denoiser.has_noise_profile()) {
            detail::fail(Error::MissingNoiseProfile, "denoiser has no captured noise profile");
        }
        if (detail::d_abs(denoiser.config().sample_rate_hz - sample_rate_hz_) > 1.0e-6) {
            detail::fail(Error::ShapeMismatch, "denoiser sample rate does not match chain");
        }
        SpectralDenoiser proto(denoiser);
        proto.reset_temporal_state();
        Stage st;
        st.kind = StageKind::Denoise;
        st.denoisers.assign(channels_, std::move(proto));
        stages_.push_back(std::move(st));
    }

    void add_phase_repair(PhaseRepairConfig config = PhaseRepairConfig{}) {
        check_capacity();
        Stage st;
        st.kind = StageKind::Phase;
        st.phase.emplace_back(sample_rate_hz_, channels_, config);
        stages_.push_back(std::move(st));
    }

    void reset() noexcept {
        for (auto& st : stages_) {
            switch (st.kind) {
                case StageKind::DcRemove: st.dc[0].reset(); break;
                case StageKind::DeHum: st.hum[0].reset(); break;
                case StageKind::DeClick:
                case StageKind::DeClip: break;
                case StageKind::DeEss: st.deess[0].reset(); break;
                case StageKind::Denoise:
                    for (auto& d : st.denoisers) d.reset_temporal_state();
                    break;
                case StageKind::Phase: st.phase[0].reset(); break;
            }
        }
    }

    void process_block(std::vector<std::vector<double>>& channels) {
        process_block_with_budget(channels, MAX_WORK_BUDGET);
    }

    void process_block_with_budget(std::vector<std::vector<double>>& channels,
                                   std::uint64_t budget_limit) {
        WorkBudget budget(budget_limit);
        const std::size_t frames = validate_block_inputs(channels, budget_limit, budget);
        std::vector<std::vector<double>> staged_bufs =
            execute_staged_block(channels, frames, budget);
        for (std::size_t c = 0u; c < channels_; ++c) {
            channels[c] = std::move(staged_bufs[c]);
        }
    }

    void process_block(double* const* channels, std::size_t num_channels, std::size_t frames,
                       std::uint64_t budget_limit = MAX_WORK_BUDGET) {
        if (channels == nullptr) detail::fail(Error::NullPointer, "null channels pointer");
        if (channels_ == 0u) {
            detail::fail(Error::ShapeMismatch, "restoration chain is in a moved-from state");
        }
        if (num_channels != channels_) detail::fail(Error::ShapeMismatch, "channel count mismatch");
        if (frames > MAX_INPUT_FRAMES) detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES");
        for (std::size_t c1 = 0u; c1 < num_channels; ++c1) {
            if (frames > 0u && channels[c1] == nullptr) detail::fail(Error::NullPointer, "null channel buffer");
        }
        for (std::size_t c1 = 0u; c1 < num_channels; ++c1) {
            for (std::size_t c2 = c1 + 1u; c2 < num_channels; ++c2) {
                if (detail::slices_overlap(channels[c1], frames * sizeof(double),
                                           channels[c2], frames * sizeof(double))) {
                    detail::fail(Error::Aliasing, "aliased channel pointers");
                }
            }
        }
        // Reject deterministic over-budget work BEFORE copying up to 128 MiB of audio.
        precheck_block_budget(frames, budget_limit);
        std::vector<std::vector<double>> bufs(num_channels);
        if (frames > 0u) {
            for (std::size_t c = 0u; c < num_channels; ++c) {
                bufs[c].assign(channels[c], channels[c] + frames);
            }
        }
        process_block_with_budget(bufs, budget_limit);
        for (std::size_t c = 0u; c < num_channels; ++c) {
            if (frames > 0u) {
                std::memcpy(channels[c], bufs[c].data(), frames * sizeof(double));
                detail::secure_zero_vec(bufs[c]);
            }
        }
    }

    std::vector<std::vector<double>> process(const std::vector<std::vector<double>>& inputs) {
        WorkBudget budget(MAX_WORK_BUDGET);
        const std::size_t frames = validate_block_inputs(inputs, MAX_WORK_BUDGET, budget);
        return execute_staged_block(inputs, frames, budget);
    }

private:
    std::size_t validate_block_inputs(const std::vector<std::vector<double>>& inputs,
                                      std::uint64_t budget_limit,
                                      WorkBudget& budget) const {
        if (channels_ == 0u) {
            detail::fail(Error::ShapeMismatch, "restoration chain is in a moved-from state");
        }
        if (inputs.size() != channels_) {
            detail::fail(Error::ShapeMismatch, "channel count mismatch", "channels");
        }
        const std::size_t frames = inputs.empty() ? 0u : inputs[0].size();
        if (frames > MAX_INPUT_FRAMES) {
            detail::fail(Error::LimitExceeded, "frames > MAX_INPUT_FRAMES", "frames");
        }
        for (std::size_t c = 0u; c < channels_; ++c) {
            if (inputs[c].size() != frames) {
                detail::fail(Error::ShapeMismatch, "non-uniform channel frame count");
            }
        }
        precheck_block_budget(frames, budget_limit);
        std::uint64_t total_samples = 0u;
        if (!detail::checked_mul_u64(static_cast<std::uint64_t>(channels_),
                                     static_cast<std::uint64_t>(frames),
                                     total_samples)) {
            detail::fail(Error::CheckedOverflow, "audio block sample count overflow");
        }
        budget.charge(total_samples);
        for (std::size_t c = 0u; c < channels_; ++c) {
            for (double s : inputs[c]) {
                (void)canonicalize_sample("sample", s);
            }
        }
        budget.charge(total_samples);
        return frames;
    }

    std::vector<std::vector<double>> execute_staged_block(
        const std::vector<std::vector<double>>& inputs,
        std::size_t frames,
        WorkBudget& budget) {
        std::vector<Stage> staged_stages = stages_;
        std::vector<std::vector<double>> staged_bufs(channels_);
        for (std::size_t c = 0u; c < channels_; ++c) {
            staged_bufs[c].resize(frames);
            for (std::size_t i = 0u; i < frames; ++i) {
                staged_bufs[c][i] = flush_denormal_unchecked(inputs[c][i]);
            }
        }

        for (auto& st : staged_stages) {
            for (std::size_t c = 0u; c < channels_; ++c) {
                budget.charge(1u);
                if (frames == 0u) continue;
                switch (st.kind) {
                    case StageKind::DcRemove:
                        st.dc[0].process_channel_with_budget(c, staged_bufs[c].data(), frames, budget);
                        break;
                    case StageKind::DeHum:
                        st.hum[0].process_channel_with_budget(c, staged_bufs[c].data(), frames, budget);
                        break;
                    case StageKind::DeClick:
                        st.clicks[c].process_with_budget(staged_bufs[c].data(), frames, budget);
                        break;
                    case StageKind::DeClip:
                        st.clips[c].process_with_budget(staged_bufs[c].data(), frames, budget);
                        break;
                    case StageKind::DeEss:
                        st.deess[0].process_channel_with_budget(c, staged_bufs[c].data(), frames, budget);
                        break;
                    case StageKind::Denoise:
                        st.denoisers[c].process_with_budget(staged_bufs[c].data(), frames, budget);
                        break;
                    case StageKind::Phase:
                        st.phase[0].process_channel_with_budget(c, staged_bufs[c].data(), frames, budget);
                        break;
                }
            }
        }

        stages_ = std::move(staged_stages);
        return staged_bufs;
    }

    enum class StageKind {
        DcRemove = 0,
        DeHum,
        DeClick,
        DeClip,
        DeEss,
        Denoise,
        Phase
    };

    struct Stage {
        StageKind kind{StageKind::DcRemove};
        std::vector<DcRemover> dc;
        std::vector<DeHummer> hum;
        std::vector<DeClicker> clicks;
        std::vector<DeClipper> clips;
        std::vector<DeEsser> deess;
        std::vector<SpectralDenoiser> denoisers;
        std::vector<PhaseRepair> phase;
    };

    void check_capacity() const {
        if (channels_ == 0u) {
            detail::fail(Error::ShapeMismatch, "restoration chain is in a moved-from state");
        }
        if (stages_.size() >= MAX_CHAIN_STAGES) {
            detail::fail(Error::LimitExceeded, "stages exceeds MAX_CHAIN_STAGES", "MAX_CHAIN_STAGES");
        }
    }

    void invalidate_moved_from() noexcept {
        channels_ = 0u;
        stages_.clear();
    }

    // Every stage charges >= `frames` per channel (sample validation) plus 1 per
    // stage/channel; the block itself charges 2 * channels * frames.
    void precheck_block_budget(std::size_t frames, std::uint64_t budget_limit) const {
        WorkBudget probe(budget_limit);
        std::uint64_t total = 0u;
        if (!detail::checked_mul_u64(static_cast<std::uint64_t>(channels_),
                                     static_cast<std::uint64_t>(frames), total)) {
            detail::fail(Error::CheckedOverflow, "audio block sample count overflow");
        }
        const std::uint64_t n_stages = static_cast<std::uint64_t>(stages_.size());
        const std::uint64_t stage_units = n_stages * static_cast<std::uint64_t>(channels_);
        const std::uint64_t stage_samples = (frames > 0u) ? (n_stages * total) : UINT64_C(0);
        probe.require(UINT64_C(2) * total + stage_units + stage_samples);
    }

    double sample_rate_hz_{48000.0};
    std::size_t channels_{1u};
    std::vector<Stage> stages_;
};

} // namespace audio_restoration
} // namespace ca

#endif // CA_AUDIO_RESTORATION_HPP

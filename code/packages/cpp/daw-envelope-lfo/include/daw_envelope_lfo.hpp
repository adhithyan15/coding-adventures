// daw_envelope_lfo.hpp — DAW01 Envelope, LFO & Acyclic Modulation Matrix
//                        (header-only, pure ISO C++17).
// ---------------------------------------------------------------------------
//
// Faithful pure ISO C++17 port of the Rust `daw-envelope-lfo` (`DAW01`) crate
// in namespace `ca::daw_envelope_lfo`:
// - DAHDSR Envelope (`DahdsrEnvelope`, `DahdsrConfig`, `DahdsrStage`, `TriggerMode`)
// - Multi-Stage Breakpoint Envelope (`MsegEnvelope`, `MsegConfig`, `MsegPoint`)
// - LFO Engine (`LfoEngine`, `LfoConfig`, `LfoWaveform`, `LfoRate`, `TempoDivision`,
//   `LfoPolarity`) with deterministic SplitMix64 `SampleAndHold`
// - Parameter Smoothers (`OnePoleSmoother`, `LinearRampSmoother`)
// - Acyclic Modulation Matrix (`ModulationMatrix`, `ModRoute`) with iterative Kahn
//   topological sorting and fail-closed cycle rejection
//
// Family-1 Memory-Safety & Zero-CVE Guarantees:
// - CWE-20: Finite validation, explicit enum domain validation, bounds checked
//   before FTZ (`1.0e-30`), and `-0.0` canonicalized to `+0.0`.
// - CWE-119/125/476/787: NULL-pointer and structural bounds validated before scanning.
// - CWE-190/369: Checked integer arithmetic and explicit zero-divisor guards.
// - CWE-400/674/835: Bounded allocations, strictly iterative execution, zero regex.
// - CWE-401/415/416: Volatile zeroing on destructors/reset, leak-free exception safety.
#ifndef CA_DAW_ENVELOPE_LFO_HPP
#define CA_DAW_ENVELOPE_LFO_HPP

#include <algorithm>
#include <array>
#include <cfloat>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <exception>
#include <limits>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace ca {
namespace daw_envelope_lfo {

inline constexpr std::size_t MAX_STAGES = 32u;
inline constexpr std::size_t MAX_MOD_ROUTES = 128u;
inline constexpr std::size_t MAX_MOD_NODES = 128u;
inline constexpr std::size_t MAX_BLOCK_FRAMES = 65536u;
inline constexpr double MAX_SAMPLE_RATE_HZ = 384000.0;
inline constexpr double MIN_SAMPLE_RATE_HZ = 1.0;
inline constexpr double MAX_STAGE_SECONDS = 3600.0;
inline constexpr double MIN_BPM = 1.0;
inline constexpr double MAX_BPM = 999.0;
inline constexpr double SUBNORMAL_THRESHOLD = 1.0e-30;

enum class Error {
    NonFiniteInput,
    OutOfRange,
    ZeroDivision,
    NonMonotonicTime,
    InvalidLoopOrSustain,
    LimitExceeded,
    CycleDetected,
    NonFiniteOutput,
    NullPointer,
    Aliasing
};

class EnvelopeLfoError : public std::exception {
public:
    explicit EnvelopeLfoError(Error code, std::string msg = "daw_envelope_lfo error")
        : code_(code), msg_(std::move(msg)) {}

    Error code() const noexcept { return code_; }
    const char* what() const noexcept override { return msg_.c_str(); }

private:
    Error code_;
    std::string msg_;
};

enum class CurveShape { Linear = 0, Exponential = 1, Logarithmic = 2 };
enum class DahdsrStage { Idle = 0, Delay = 1, Attack = 2, Hold = 3, Decay = 4, Sustain = 5, Release = 6 };
enum class TriggerMode { Retrigger = 0, Legato = 1, Steal = 2 };
enum class LfoWaveform { Sine = 0, Triangle = 1, SawUp = 2, SawDown = 3, Square = 4, SampleAndHold = 5 };
enum class TempoDivision {
    Whole = 0,
    Half = 1,
    Quarter = 2,
    Eighth = 3,
    Sixteenth = 4,
    ThirtySecond = 5,
    DottedHalf = 6,
    DottedQuarter = 7,
    DottedEighth = 8,
    TripletQuarter = 9,
    TripletEighth = 10
};
enum class LfoPolarity { Bipolar = 0, Unipolar = 1 };

struct LfoRate {
    enum class Kind { Hz = 0, TempoSync = 1 };
    Kind kind = Kind::Hz;
    double hz = 1.0;
    double bpm = 120.0;
    TempoDivision division = TempoDivision::Quarter;

    static LfoRate from_hz(double v) noexcept {
        LfoRate r;
        r.kind = Kind::Hz;
        r.hz = v;
        return r;
    }

    static LfoRate tempo_sync(double bpm_val, TempoDivision div) noexcept {
        LfoRate r;
        r.kind = Kind::TempoSync;
        r.bpm = bpm_val;
        r.division = div;
        return r;
    }
};

namespace detail {

inline constexpr double TWO_PI = 6.28318530717958647692528676655900577;
inline constexpr double CURVE_K = 4.0;
inline constexpr double SETTLE_EPSILON = 1.0e-12;

[[noreturn]] inline void fail(Error e, const char* msg) {
    throw EnvelopeLfoError(e, msg);
}

inline bool d_isfinite(double x) noexcept {
    return (x == x) && ((x - x) == 0.0) && (x <= DBL_MAX) && (x >= -DBL_MAX);
}

inline double d_abs(double x) noexcept {
    return x < 0.0 ? -x : x;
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

template <typename T>
inline void volatile_zero_vec(std::vector<T>& v) noexcept {
    if (v.empty()) return;
    volatile unsigned char* vp = reinterpret_cast<volatile unsigned char*>(v.data());
    std::size_t bytes = v.size() * sizeof(T);
    for (std::size_t i = 0u; i < bytes; ++i) {
        vp[i] = 0u;
    }
}

template <typename T>
inline void volatile_zero_obj(T& obj) noexcept {
    volatile unsigned char* vp = reinterpret_cast<volatile unsigned char*>(&obj);
    for (std::size_t i = 0u; i < sizeof(T); ++i) {
        vp[i] = 0u;
    }
}

inline bool is_valid_curve(CurveShape c) noexcept {
    return c == CurveShape::Linear || c == CurveShape::Exponential || c == CurveShape::Logarithmic;
}

inline bool is_valid_trigger_mode(TriggerMode m) noexcept {
    return m == TriggerMode::Retrigger || m == TriggerMode::Legato || m == TriggerMode::Steal;
}

inline bool is_valid_waveform(LfoWaveform w) noexcept {
    return w == LfoWaveform::Sine || w == LfoWaveform::Triangle || w == LfoWaveform::SawUp ||
           w == LfoWaveform::SawDown || w == LfoWaveform::Square || w == LfoWaveform::SampleAndHold;
}

inline bool is_valid_polarity(LfoPolarity p) noexcept {
    return p == LfoPolarity::Bipolar || p == LfoPolarity::Unipolar;
}

inline bool is_valid_division(TempoDivision d) noexcept {
    int v = static_cast<int>(d);
    return v >= static_cast<int>(TempoDivision::Whole) &&
           v <= static_cast<int>(TempoDivision::TripletEighth);
}

class SplitMix64 {
public:
    explicit SplitMix64(std::uint64_t seed = 0) noexcept : state_(seed) {}

    std::uint64_t next_u64() noexcept {
        state_ += UINT64_C(0x9e3779b97f4a7c15);
        std::uint64_t z = state_;
        z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
        return z ^ (z >> 31);
    }

    double next_bipolar_f64() noexcept {
        std::uint64_t bits = next_u64() >> 11;
        double unit = static_cast<double>(bits) / 9007199254740992.0;
        return flush_denormal_unchecked((unit * 2.0) - 1.0);
    }

private:
    std::uint64_t state_;
};

} // namespace detail

inline double flush_denormal(double x) {
    if (!detail::d_isfinite(x)) {
        detail::fail(Error::NonFiniteOutput, "non-finite output float");
    }
    return detail::flush_denormal_unchecked(x);
}

inline double validate_finite(const char* /*field*/, double value) {
    if (!detail::d_isfinite(value)) {
        detail::fail(Error::NonFiniteInput, "non-finite floating-point input");
    }
    return value;
}

inline double validate_sample_rate(double sample_rate_hz) {
    double rate = validate_finite("sample_rate_hz", sample_rate_hz);
    if (rate == 0.0) {
        detail::fail(Error::ZeroDivision, "sample_rate_hz must be non-zero");
    }
    if (rate < MIN_SAMPLE_RATE_HZ || rate > MAX_SAMPLE_RATE_HZ) {
        detail::fail(Error::OutOfRange, "sample_rate_hz out of range");
    }
    if (!detail::d_isfinite(1.0 / rate)) {
        detail::fail(Error::OutOfRange, "reciprocal sample rate non-finite");
    }
    return rate;
}

inline double validate_unit_interval(const char* field, double value) {
    double v = validate_finite(field, value);
    if (v < 0.0 || v > 1.0) {
        detail::fail(Error::OutOfRange, "value must be in [0.0, 1.0]");
    }
    return detail::flush_denormal_unchecked(v);
}

inline double validate_stage_duration(const char* field, double seconds) {
    double v = validate_finite(field, seconds);
    if (v < 0.0 || v > MAX_STAGE_SECONDS) {
        detail::fail(Error::OutOfRange, "stage duration out of [0.0, MAX_STAGE_SECONDS]");
    }
    return detail::flush_denormal_unchecked(v);
}

inline std::uint64_t duration_to_samples(const char* field, double seconds, double sample_rate_hz) {
    double secs = validate_stage_duration(field, seconds);
    double rate = validate_sample_rate(sample_rate_hz);
    if (secs == 0.0) {
        return 0u;
    }
    double raw = secs * rate;
    if (!detail::d_isfinite(raw) || raw < 0.0) {
        detail::fail(Error::OutOfRange, "duration * sample_rate overflowed");
    }
    double rounded = std::round(raw);
    double max_samples = std::round(MAX_STAGE_SECONDS * MAX_SAMPLE_RATE_HZ);
    if (rounded > max_samples || rounded > 18446744073709549568.0) {
        detail::fail(Error::OutOfRange, "discrete sample count exceeds maximum bound");
    }
    return static_cast<std::uint64_t>(rounded);
}

inline std::uint64_t checked_sum_samples(const std::uint64_t* counts, std::size_t len) {
    if (len > 0u && counts == nullptr) {
        detail::fail(Error::NullPointer, "counts pointer is null");
    }
    std::uint64_t total = 0u;
    for (std::size_t i = 0u; i < len; ++i) {
        if ((std::numeric_limits<std::uint64_t>::max)() - total < counts[i]) {
            detail::fail(Error::OutOfRange, "total sample count overflowed uint64_t");
        }
        total += counts[i];
    }
    return total;
}

inline std::uint64_t checked_sum_samples(const std::vector<std::uint64_t>& counts) {
    return checked_sum_samples(counts.data(), counts.size());
}

inline void validate_block_len(std::size_t len) {
    if (len > MAX_BLOCK_FRAMES) {
        detail::fail(Error::LimitExceeded, "MAX_BLOCK_FRAMES exceeded");
    }
}

inline double shape_unit(double u, CurveShape curve) {
    if (!detail::is_valid_curve(curve)) {
        detail::fail(Error::OutOfRange, "invalid CurveShape");
    }
    if (!detail::d_isfinite(u)) {
        return 0.0;
    }
    double t = detail::d_clamp(u, 0.0, 1.0);
    double raw = 0.0;
    if (curve == CurveShape::Linear) {
        raw = t;
    } else if (curve == CurveShape::Exponential) {
        double denom = std::expm1(detail::CURVE_K);
        raw = std::expm1(detail::CURVE_K * t) / denom;
    } else {
        double denom = 1.0 - std::exp(-detail::CURVE_K);
        raw = (1.0 - std::exp(-detail::CURVE_K * t)) / denom;
    }
    return detail::flush_denormal_unchecked(detail::d_clamp(raw, 0.0, 1.0));
}

inline double tempo_division_beats_per_cycle(TempoDivision division) {
    if (!detail::is_valid_division(division)) {
        detail::fail(Error::OutOfRange, "invalid TempoDivision");
    }
    switch (division) {
        case TempoDivision::Whole:          return 4.0;
        case TempoDivision::Half:           return 2.0;
        case TempoDivision::Quarter:        return 1.0;
        case TempoDivision::Eighth:         return 0.5;
        case TempoDivision::Sixteenth:      return 0.25;
        case TempoDivision::ThirtySecond:   return 0.125;
        case TempoDivision::DottedHalf:     return 3.0;
        case TempoDivision::DottedQuarter:  return 1.5;
        case TempoDivision::DottedEighth:   return 0.75;
        case TempoDivision::TripletQuarter: return 2.0 / 3.0;
        case TempoDivision::TripletEighth:  return 1.0 / 3.0;
    }
    return 1.0;
}

struct DahdsrConfig {
    double delay_seconds = 0.0;
    double attack_seconds = 0.01;
    double hold_seconds = 0.0;
    double decay_seconds = 0.1;
    double sustain_level = 0.7;
    double release_seconds = 0.2;
    CurveShape attack_curve = CurveShape::Linear;
    CurveShape decay_curve = CurveShape::Logarithmic;
    CurveShape release_curve = CurveShape::Logarithmic;
    TriggerMode trigger_mode = TriggerMode::Retrigger;
};

class DahdsrEnvelope {
public:
    static DahdsrEnvelope create(double sample_rate_hz, const DahdsrConfig& config = DahdsrConfig{}) {
        return DahdsrEnvelope(sample_rate_hz, config);
    }

    DahdsrEnvelope(double sample_rate_hz, const DahdsrConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(config) {
        std::array<std::uint64_t, 5> counts{};
        validate_config_into(sample_rate_hz_, config, config_, counts);
        delay_samples_ = counts[0];
        attack_samples_ = counts[1];
        hold_samples_ = counts[2];
        decay_samples_ = counts[3];
        release_samples_ = counts[4];
    }

    DahdsrEnvelope(const DahdsrEnvelope&) = default;
    DahdsrEnvelope& operator=(const DahdsrEnvelope&) = default;
    DahdsrEnvelope(DahdsrEnvelope&&) noexcept = default;
    DahdsrEnvelope& operator=(DahdsrEnvelope&&) noexcept = default;

    ~DahdsrEnvelope() noexcept {
        detail::volatile_zero_obj(sample_rate_hz_);
        detail::volatile_zero_obj(config_);
        detail::volatile_zero_obj(delay_samples_);
        detail::volatile_zero_obj(attack_samples_);
        detail::volatile_zero_obj(hold_samples_);
        detail::volatile_zero_obj(decay_samples_);
        detail::volatile_zero_obj(release_samples_);
        detail::volatile_zero_obj(stage_);
        detail::volatile_zero_obj(stage_sample_);
        detail::volatile_zero_obj(level_);
        detail::volatile_zero_obj(attack_start_level_);
        detail::volatile_zero_obj(release_start_level_);
    }

    void set_config(const DahdsrConfig& config) {
        DahdsrConfig clean{};
        std::array<std::uint64_t, 5> counts{};
        validate_config_into(sample_rate_hz_, config, clean, counts);
        config_ = clean;
        delay_samples_ = counts[0];
        attack_samples_ = counts[1];
        hold_samples_ = counts[2];
        decay_samples_ = counts[3];
        release_samples_ = counts[4];
    }

    void set_sample_rate(double sample_rate_hz) {
        double rate = validate_sample_rate(sample_rate_hz);
        DahdsrConfig clean{};
        std::array<std::uint64_t, 5> counts{};
        validate_config_into(rate, config_, clean, counts);
        sample_rate_hz_ = rate;
        delay_samples_ = counts[0];
        attack_samples_ = counts[1];
        hold_samples_ = counts[2];
        decay_samples_ = counts[3];
        release_samples_ = counts[4];
    }

    DahdsrStage stage() const noexcept { return stage_; }
    double level() const noexcept { return level_; }
    double sample_rate_hz() const noexcept { return sample_rate_hz_; }

    void reset() noexcept {
        stage_ = DahdsrStage::Idle;
        stage_sample_ = 0u;
        level_ = 0.0;
        attack_start_level_ = 0.0;
        release_start_level_ = 0.0;
    }

    void note_on() noexcept {
        switch (config_.trigger_mode) {
            case TriggerMode::Retrigger:
                level_ = 0.0;
                attack_start_level_ = 0.0;
                enter_stage(DahdsrStage::Delay);
                break;
            case TriggerMode::Legato:
                if (stage_ == DahdsrStage::Idle) {
                    level_ = 0.0;
                    attack_start_level_ = 0.0;
                    enter_stage(DahdsrStage::Delay);
                } else if (stage_ == DahdsrStage::Release) {
                    attack_start_level_ = level_;
                    enter_stage(DahdsrStage::Attack);
                }
                break;
            case TriggerMode::Steal:
                attack_start_level_ = level_;
                enter_stage(DahdsrStage::Delay);
                break;
        }
    }

    void note_off() noexcept {
        if (stage_ != DahdsrStage::Idle && stage_ != DahdsrStage::Release) {
            release_start_level_ = level_;
            enter_stage(DahdsrStage::Release);
        }
    }

    double next_sample() noexcept {
        switch (stage_) {
            case DahdsrStage::Idle:
                level_ = 0.0;
                return 0.0;
            case DahdsrStage::Delay: {
                double out = attack_start_level_;
                level_ = out;
                stage_sample_ += 1u;
                if (stage_sample_ >= delay_samples_) {
                    enter_stage(DahdsrStage::Attack);
                }
                return out;
            }
            case DahdsrStage::Attack: {
                std::uint64_t n = (std::max)(attack_samples_, std::uint64_t{1});
                std::uint64_t next_idx = stage_sample_ + 1u;
                double u = static_cast<double>(next_idx) / static_cast<double>(n);
                double shaped = shape_unit(u, config_.attack_curve);
                double val = attack_start_level_ + (1.0 - attack_start_level_) * shaped;
                double out = detail::flush_denormal_unchecked(detail::d_clamp(val, 0.0, 1.0));
                level_ = out;
                stage_sample_ = next_idx;
                if (stage_sample_ >= attack_samples_) {
                    level_ = 1.0;
                    enter_stage(DahdsrStage::Hold);
                }
                return out;
            }
            case DahdsrStage::Hold: {
                level_ = 1.0;
                stage_sample_ += 1u;
                if (stage_sample_ >= hold_samples_) {
                    enter_stage(DahdsrStage::Decay);
                }
                return 1.0;
            }
            case DahdsrStage::Decay: {
                std::uint64_t n = (std::max)(decay_samples_, std::uint64_t{1});
                std::uint64_t next_idx = stage_sample_ + 1u;
                double u = static_cast<double>(next_idx) / static_cast<double>(n);
                double shaped = shape_unit(u, config_.decay_curve);
                double val = 1.0 + (config_.sustain_level - 1.0) * shaped;
                double out = detail::flush_denormal_unchecked(detail::d_clamp(val, 0.0, 1.0));
                level_ = out;
                stage_sample_ = next_idx;
                if (stage_sample_ >= decay_samples_) {
                    level_ = config_.sustain_level;
                    enter_stage(DahdsrStage::Sustain);
                }
                return out;
            }
            case DahdsrStage::Sustain:
                level_ = config_.sustain_level;
                return level_;
            case DahdsrStage::Release: {
                std::uint64_t n = (std::max)(release_samples_, std::uint64_t{1});
                std::uint64_t next_idx = stage_sample_ + 1u;
                double u = static_cast<double>(next_idx) / static_cast<double>(n);
                double shaped = shape_unit(u, config_.release_curve);
                double val = release_start_level_ * (1.0 - shaped);
                double out = detail::flush_denormal_unchecked(detail::d_clamp(val, 0.0, 1.0));
                level_ = out;
                stage_sample_ = next_idx;
                if (stage_sample_ >= release_samples_) {
                    level_ = 0.0;
                    enter_stage(DahdsrStage::Idle);
                }
                return out;
            }
        }
        return 0.0;
    }

    void process_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output pointer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = next_sample();
        }
    }

    void process_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = next_sample();
        }
    }

private:
    static void validate_config_into(double rate,
                                     const DahdsrConfig& cfg,
                                     DahdsrConfig& clean,
                                     std::array<std::uint64_t, 5>& counts) {
        if (!detail::is_valid_curve(cfg.attack_curve) ||
            !detail::is_valid_curve(cfg.decay_curve) ||
            !detail::is_valid_curve(cfg.release_curve) ||
            !detail::is_valid_trigger_mode(cfg.trigger_mode)) {
            detail::fail(Error::OutOfRange, "invalid curve or trigger mode");
        }
        double sustain = validate_unit_interval("sustain_level", cfg.sustain_level);
        counts[0] = duration_to_samples("delay_seconds", cfg.delay_seconds, rate);
        counts[1] = duration_to_samples("attack_seconds", cfg.attack_seconds, rate);
        counts[2] = duration_to_samples("hold_seconds", cfg.hold_seconds, rate);
        counts[3] = duration_to_samples("decay_seconds", cfg.decay_seconds, rate);
        counts[4] = duration_to_samples("release_seconds", cfg.release_seconds, rate);
        (void)checked_sum_samples(counts.data(), counts.size());
        clean = cfg;
        clean.delay_seconds = detail::flush_denormal_unchecked(cfg.delay_seconds);
        clean.attack_seconds = detail::flush_denormal_unchecked(cfg.attack_seconds);
        clean.hold_seconds = detail::flush_denormal_unchecked(cfg.hold_seconds);
        clean.decay_seconds = detail::flush_denormal_unchecked(cfg.decay_seconds);
        clean.sustain_level = sustain;
        clean.release_seconds = detail::flush_denormal_unchecked(cfg.release_seconds);
    }

    void enter_stage(DahdsrStage target) noexcept {
        for (int step = 0; step < 6; ++step) {
            stage_sample_ = 0u;
            switch (target) {
                case DahdsrStage::Delay:
                    if (delay_samples_ > 0u) {
                        stage_ = DahdsrStage::Delay;
                        return;
                    }
                    target = DahdsrStage::Attack;
                    break;
                case DahdsrStage::Attack:
                    if (attack_samples_ > 0u) {
                        stage_ = DahdsrStage::Attack;
                        return;
                    }
                    level_ = 1.0;
                    target = DahdsrStage::Hold;
                    break;
                case DahdsrStage::Hold:
                    if (hold_samples_ > 0u) {
                        level_ = 1.0;
                        stage_ = DahdsrStage::Hold;
                        return;
                    }
                    target = DahdsrStage::Decay;
                    break;
                case DahdsrStage::Decay:
                    if (decay_samples_ > 0u) {
                        stage_ = DahdsrStage::Decay;
                        return;
                    }
                    level_ = config_.sustain_level;
                    target = DahdsrStage::Sustain;
                    break;
                case DahdsrStage::Sustain:
                    level_ = config_.sustain_level;
                    stage_ = DahdsrStage::Sustain;
                    return;
                case DahdsrStage::Release:
                    if (release_samples_ > 0u) {
                        stage_ = DahdsrStage::Release;
                        return;
                    }
                    level_ = 0.0;
                    target = DahdsrStage::Idle;
                    break;
                case DahdsrStage::Idle:
                    level_ = 0.0;
                    stage_ = DahdsrStage::Idle;
                    return;
            }
        }
    }

    double sample_rate_hz_ = 48000.0;
    DahdsrConfig config_{};
    std::uint64_t delay_samples_ = 0u;
    std::uint64_t attack_samples_ = 0u;
    std::uint64_t hold_samples_ = 0u;
    std::uint64_t decay_samples_ = 0u;
    std::uint64_t release_samples_ = 0u;
    DahdsrStage stage_ = DahdsrStage::Idle;
    std::uint64_t stage_sample_ = 0u;
    double level_ = 0.0;
    double attack_start_level_ = 0.0;
    double release_start_level_ = 0.0;
};

struct MsegPoint {
    double time_seconds = 0.0;
    double level = 0.0;
    CurveShape curve = CurveShape::Linear;
};

struct MsegConfig {
    std::vector<MsegPoint> points;
    std::optional<std::size_t> sustain_index;
    std::optional<std::pair<std::size_t, std::size_t>> loop_range;
};

class MsegEnvelope {
public:
    MsegEnvelope(double sample_rate_hz, const MsegConfig& config)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          sustain_index_(config.sustain_index),
          loop_range_(config.loop_range) {
        std::size_t n = config.points.size();
        if (n > MAX_STAGES) {
            detail::fail(Error::LimitExceeded, "MAX_STAGES exceeded");
        }
        if (n < 2u) {
            detail::fail(Error::OutOfRange, "MSEG requires at least 2 breakpoints");
        }

        points_.reserve(n);
        double prev_t = 0.0;
        for (std::size_t i = 0u; i < n; ++i) {
            const MsegPoint& pt = config.points[i];
            double t = validate_finite("time_seconds", pt.time_seconds);
            if (t < 0.0) {
                detail::fail(Error::OutOfRange, "negative MSEG breakpoint time");
            }
            if (i == 0u && t != 0.0) {
                detail::fail(Error::OutOfRange, "first MSEG breakpoint must have time 0.0");
            }
            if (i > 0u && t < prev_t) {
                detail::fail(Error::NonMonotonicTime, "non-monotonic MSEG breakpoint time");
            }
            if (!detail::is_valid_curve(pt.curve)) {
                detail::fail(Error::OutOfRange, "invalid CurveShape in MSEG breakpoint");
            }
            double lvl = validate_unit_interval("level", pt.level);
            points_.push_back(MsegPoint{detail::flush_denormal_unchecked(t), lvl, pt.curve});
            prev_t = t;
        }

        segment_samples_.reserve(n - 1u);
        for (std::size_t i = 0u; i < n - 1u; ++i) {
            double dt = points_[i + 1u].time_seconds - points_[i].time_seconds;
            segment_samples_.push_back(duration_to_samples("segment_duration", dt, sample_rate_hz_));
        }
        (void)checked_sum_samples(segment_samples_);

        if (sustain_index_.has_value() && *sustain_index_ >= n) {
            detail::fail(Error::InvalidLoopOrSustain, "sustain_index out of bounds");
        }
        if (loop_range_.has_value()) {
            std::size_t start = loop_range_->first;
            std::size_t end = loop_range_->second;
            if (start >= end || end >= n) {
                detail::fail(Error::InvalidLoopOrSustain, "invalid loop_range bounds");
            }
            if (sustain_index_.has_value() && end > *sustain_index_) {
                detail::fail(Error::InvalidLoopOrSustain, "loop_range end exceeds sustain_index");
            }
            std::uint64_t loop_len = checked_sum_samples(segment_samples_.data() + start, end - start);
            if (loop_len == 0u) {
                detail::fail(Error::InvalidLoopOrSustain, "loop_range must span >= 1 sample");
            }
        }
    }

    MsegEnvelope(const MsegEnvelope&) = default;
    MsegEnvelope& operator=(const MsegEnvelope&) = default;
    MsegEnvelope(MsegEnvelope&&) noexcept = default;
    MsegEnvelope& operator=(MsegEnvelope&&) noexcept = default;

    ~MsegEnvelope() noexcept {
        detail::volatile_zero_vec(points_);
        detail::volatile_zero_vec(segment_samples_);
        detail::volatile_zero_obj(level_);
    }

    double sample_rate_hz() const noexcept { return sample_rate_hz_; }
    double level() const noexcept { return level_; }
    bool is_active() const noexcept { return active_; }

    void reset() noexcept {
        segment_index_ = 0u;
        sample_in_segment_ = 0u;
        gate_on_ = false;
        holding_sustain_ = false;
        active_ = false;
        level_ = 0.0;
    }

    void note_on() noexcept {
        segment_index_ = 0u;
        sample_in_segment_ = 0u;
        gate_on_ = true;
        holding_sustain_ = false;
        active_ = true;
        level_ = points_[0].level;
        advance_zero_segments();
    }

    void note_off() noexcept {
        if (!active_ || !gate_on_) {
            return;
        }
        gate_on_ = false;
        if (holding_sustain_) {
            holding_sustain_ = false;
            if (sustain_index_.has_value()) {
                std::size_t s = *sustain_index_;
                if (s >= points_.size() - 1u) {
                    level_ = points_.back().level;
                    active_ = false;
                    return;
                }
                segment_index_ = s;
                sample_in_segment_ = 0u;
                advance_zero_segments();
            }
        }
    }

    double next_sample() noexcept {
        if (!active_ || holding_sustain_) {
            return level_;
        }
        if (segment_index_ >= segment_samples_.size()) {
            level_ = points_.back().level;
            active_ = false;
            return level_;
        }
        std::uint64_t seg_len = (std::max)(segment_samples_[segment_index_], std::uint64_t{1});
        std::uint64_t next_idx = sample_in_segment_ + 1u;
        double u = static_cast<double>(next_idx) / static_cast<double>(seg_len);
        const MsegPoint& p0 = points_[segment_index_];
        const MsegPoint& p1 = points_[segment_index_ + 1u];
        double shaped = shape_unit(u, p0.curve);
        double val = p0.level + (p1.level - p0.level) * shaped;
        double out = detail::flush_denormal_unchecked(detail::d_clamp(val, 0.0, 1.0));
        level_ = out;
        sample_in_segment_ = next_idx;
        if (sample_in_segment_ >= seg_len) {
            level_ = p1.level;
            segment_index_ += 1u;
            sample_in_segment_ = 0u;
            advance_zero_segments();
        }
        return out;
    }

    void process_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output pointer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = next_sample();
        }
    }

    void process_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = next_sample();
        }
    }

private:
    void advance_zero_segments() noexcept {
        std::size_t max_iters = points_.size() + 2u;
        for (std::size_t iter = 0u; iter < max_iters; ++iter) {
            if (!active_ || holding_sustain_) {
                return;
            }
            if (gate_on_) {
                if (loop_range_.has_value()) {
                    std::size_t start = loop_range_->first;
                    std::size_t end = loop_range_->second;
                    if (segment_index_ >= end) {
                        segment_index_ = start;
                        sample_in_segment_ = 0u;
                        if (segment_samples_[start] == 0u) {
                            level_ = points_[start].level;
                        }
                    }
                }
                if (sustain_index_.has_value() && *sustain_index_ == segment_index_) {
                    holding_sustain_ = true;
                    level_ = points_[segment_index_].level;
                    return;
                }
            }
            if (segment_index_ >= segment_samples_.size()) {
                level_ = points_.back().level;
                active_ = false;
                return;
            }
            if (segment_samples_[segment_index_] > 0u) {
                return;
            }
            std::size_t next_pt = segment_index_ + 1u;
            level_ = points_[next_pt].level;
            segment_index_ = next_pt;
            sample_in_segment_ = 0u;
        }
    }

    double sample_rate_hz_ = 48000.0;
    std::vector<MsegPoint> points_{};
    std::vector<std::uint64_t> segment_samples_{};
    std::optional<std::size_t> sustain_index_{};
    std::optional<std::pair<std::size_t, std::size_t>> loop_range_{};
    std::size_t segment_index_ = 0u;
    std::uint64_t sample_in_segment_ = 0u;
    bool gate_on_ = false;
    bool holding_sustain_ = false;
    bool active_ = false;
    double level_ = 0.0;
};

struct LfoConfig {
    LfoWaveform waveform = LfoWaveform::Sine;
    LfoRate rate = LfoRate::from_hz(1.0);
    double phase_offset = 0.0;
    LfoPolarity polarity = LfoPolarity::Bipolar;
    std::uint64_t seed = UINT64_C(0x44415730315F4C46);
};

class LfoEngine {
public:
    LfoEngine(double sample_rate_hz, const LfoConfig& config = LfoConfig{})
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          config_(config),
          rng_(config.seed) {
        if (!detail::is_valid_waveform(config.waveform) || !detail::is_valid_polarity(config.polarity)) {
            detail::fail(Error::OutOfRange, "invalid LFO waveform or polarity");
        }
        double phase_off = validate_unit_interval("phase_offset", config.phase_offset);
        double freq = resolve_frequency(sample_rate_hz_, config.rate);
        config_.phase_offset = phase_off;
        frequency_hz_ = freq;
        phase_inc_ = freq / sample_rate_hz_;
        phase_ = phase_off >= 1.0 ? 0.0 : phase_off;
        sh_value_ = rng_.next_bipolar_f64();
    }

    LfoEngine(const LfoEngine&) = default;
    LfoEngine& operator=(const LfoEngine&) = default;
    LfoEngine(LfoEngine&&) noexcept = default;
    LfoEngine& operator=(LfoEngine&&) noexcept = default;

    ~LfoEngine() noexcept {
        detail::volatile_zero_obj(sample_rate_hz_);
        detail::volatile_zero_obj(config_);
        detail::volatile_zero_obj(frequency_hz_);
        detail::volatile_zero_obj(phase_inc_);
        detail::volatile_zero_obj(phase_);
        detail::volatile_zero_obj(rng_);
        detail::volatile_zero_obj(sh_value_);
    }

    void set_rate(const LfoRate& rate) {
        double freq = resolve_frequency(sample_rate_hz_, rate);
        config_.rate = rate;
        frequency_hz_ = freq;
        phase_inc_ = freq / sample_rate_hz_;
    }

    void set_sample_rate(double sample_rate_hz) {
        double rate_hz = validate_sample_rate(sample_rate_hz);
        double freq = resolve_frequency(rate_hz, config_.rate);
        sample_rate_hz_ = rate_hz;
        frequency_hz_ = freq;
        phase_inc_ = freq / rate_hz;
    }

    void reset_phase() noexcept {
        phase_ = config_.phase_offset >= 1.0 ? 0.0 : config_.phase_offset;
        rng_ = detail::SplitMix64(config_.seed);
        sh_value_ = rng_.next_bipolar_f64();
    }

    double phase() const noexcept { return phase_; }
    double frequency_hz() const noexcept { return frequency_hz_; }

    double next_sample() noexcept {
        double p = phase_;
        double bipolar = 0.0;
        switch (config_.waveform) {
            case LfoWaveform::Sine:
                bipolar = std::sin(detail::TWO_PI * p);
                break;
            case LfoWaveform::Triangle:
                if (p < 0.25) bipolar = 4.0 * p;
                else if (p < 0.75) bipolar = 2.0 - 4.0 * p;
                else bipolar = 4.0 * p - 4.0;
                break;
            case LfoWaveform::SawUp:
                bipolar = 2.0 * p - 1.0;
                break;
            case LfoWaveform::SawDown:
                bipolar = 1.0 - 2.0 * p;
                break;
            case LfoWaveform::Square:
                bipolar = (p < 0.5) ? 1.0 : -1.0;
                break;
            case LfoWaveform::SampleAndHold:
                bipolar = sh_value_;
                break;
        }

        double out = (config_.polarity == LfoPolarity::Bipolar)
                         ? detail::d_clamp(bipolar, -1.0, 1.0)
                         : detail::d_clamp(0.5 * (bipolar + 1.0), 0.0, 1.0);

        double next_p = phase_ + phase_inc_;
        if (next_p >= 1.0) {
            phase_ = next_p - std::floor(next_p);
            if (config_.waveform == LfoWaveform::SampleAndHold) {
                sh_value_ = rng_.next_bipolar_f64();
            }
        } else {
            phase_ = next_p;
        }
        return detail::flush_denormal_unchecked(out);
    }

    void process_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output pointer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = next_sample();
        }
    }

    void process_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = next_sample();
        }
    }

private:
    static double resolve_frequency(double sample_rate_hz, const LfoRate& rate) {
        double nyquist = sample_rate_hz * 0.5;
        if (rate.kind == LfoRate::Kind::Hz) {
            double h = validate_finite("frequency_hz", rate.hz);
            if (h < 0.0 || h > nyquist) {
                detail::fail(Error::OutOfRange, "LFO frequency out of [0.0, Nyquist]");
            }
            return detail::flush_denormal_unchecked(h);
        } else if (rate.kind == LfoRate::Kind::TempoSync) {
            double b = validate_finite("bpm", rate.bpm);
            if (b == 0.0) {
                detail::fail(Error::ZeroDivision, "bpm must be non-zero");
            }
            if (b < MIN_BPM || b > MAX_BPM) {
                detail::fail(Error::OutOfRange, "bpm out of [MIN_BPM, MAX_BPM]");
            }
            double beats = tempo_division_beats_per_cycle(rate.division);
            double f = (b / 60.0) / beats;
            if (!detail::d_isfinite(f) || f > nyquist) {
                detail::fail(Error::OutOfRange, "derived LFO frequency exceeds Nyquist");
            }
            return f;
        }
        detail::fail(Error::OutOfRange, "invalid LfoRate::Kind");
    }

    double sample_rate_hz_ = 48000.0;
    LfoConfig config_{};
    double frequency_hz_ = 1.0;
    double phase_inc_ = 0.0;
    double phase_ = 0.0;
    detail::SplitMix64 rng_{};
    double sh_value_ = 0.0;
};

class OnePoleSmoother {
public:
    OnePoleSmoother(double sample_rate_hz, double time_seconds, double initial_value)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          time_seconds_(validate_stage_duration("time_seconds", time_seconds)),
          coeff_(compute_coeff(sample_rate_hz_, time_seconds_)),
          current_(detail::flush_denormal_unchecked(validate_finite("initial_value", initial_value))),
          target_(current_) {}

    OnePoleSmoother(const OnePoleSmoother&) = default;
    OnePoleSmoother& operator=(const OnePoleSmoother&) = default;
    OnePoleSmoother(OnePoleSmoother&&) noexcept = default;
    OnePoleSmoother& operator=(OnePoleSmoother&&) noexcept = default;

    ~OnePoleSmoother() noexcept {
        detail::volatile_zero_obj(sample_rate_hz_);
        detail::volatile_zero_obj(time_seconds_);
        detail::volatile_zero_obj(coeff_);
        detail::volatile_zero_obj(current_);
        detail::volatile_zero_obj(target_);
    }

    void set_target(double target) {
        double t = detail::flush_denormal_unchecked(validate_finite("target", target));
        target_ = t;
        if (coeff_ == 0.0) {
            current_ = t;
        }
    }

    void set_time(double time_seconds) {
        double t = validate_stage_duration("time_seconds", time_seconds);
        time_seconds_ = t;
        coeff_ = compute_coeff(sample_rate_hz_, t);
        if (coeff_ == 0.0) {
            current_ = target_;
        }
    }

    void reset(double value) {
        double v = detail::flush_denormal_unchecked(validate_finite("value", value));
        current_ = v;
        target_ = v;
    }

    double current() const noexcept { return current_; }
    double target() const noexcept { return target_; }
    bool is_settled() const noexcept { return detail::d_abs(current_ - target_) <= detail::SETTLE_EPSILON; }

    double next_sample() noexcept {
        if (coeff_ == 0.0 || detail::d_abs(current_ - target_) <= detail::SETTLE_EPSILON) {
            current_ = target_;
            return current_;
        }
        double raw_diff = current_ - target_;
        double next = detail::d_isfinite(raw_diff)
                          ? detail::flush_denormal_unchecked(target_ + coeff_ * detail::flush_denormal_unchecked(raw_diff))
                          : detail::flush_denormal_unchecked((1.0 - coeff_) * target_ + coeff_ * current_);
        current_ = next;
        return current_;
    }

    void process_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output pointer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = next_sample();
        }
    }

    void process_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = next_sample();
        }
    }

private:
    static double compute_coeff(double sample_rate_hz, double time_seconds) noexcept {
        if (time_seconds == 0.0) return 0.0;
        double samples = time_seconds * sample_rate_hz;
        if (samples <= 0.0 || !detail::d_isfinite(samples)) return 0.0;
        return detail::flush_denormal_unchecked(std::exp(-1.0 / samples));
    }

    double sample_rate_hz_;
    double time_seconds_;
    double coeff_;
    double current_;
    double target_;
};

class LinearRampSmoother {
public:
    LinearRampSmoother(double sample_rate_hz, double time_seconds, double initial_value)
        : sample_rate_hz_(validate_sample_rate(sample_rate_hz)),
          time_seconds_(validate_stage_duration("time_seconds", time_seconds)),
          ramp_samples_(duration_to_samples("time_seconds", time_seconds_, sample_rate_hz_)),
          current_(detail::flush_denormal_unchecked(validate_finite("initial_value", initial_value))),
          target_(current_) {}

    LinearRampSmoother(const LinearRampSmoother&) = default;
    LinearRampSmoother& operator=(const LinearRampSmoother&) = default;
    LinearRampSmoother(LinearRampSmoother&&) noexcept = default;
    LinearRampSmoother& operator=(LinearRampSmoother&&) noexcept = default;

    ~LinearRampSmoother() noexcept {
        detail::volatile_zero_obj(sample_rate_hz_);
        detail::volatile_zero_obj(time_seconds_);
        detail::volatile_zero_obj(ramp_samples_);
        detail::volatile_zero_obj(remaining_);
        detail::volatile_zero_obj(current_);
        detail::volatile_zero_obj(target_);
        detail::volatile_zero_obj(step_);
    }

    void set_target(double target) {
        double t = detail::flush_denormal_unchecked(validate_finite("target", target));
        if (ramp_samples_ == 0u) {
            target_ = t;
            current_ = t;
            remaining_ = 0u;
            step_ = 0.0;
            return;
        }
        double step = compute_step(current_, t, ramp_samples_);
        target_ = t;
        remaining_ = ramp_samples_;
        step_ = step;
    }

    void set_time(double time_seconds) {
        double time_s = validate_stage_duration("time_seconds", time_seconds);
        std::uint64_t ramp = duration_to_samples("time_seconds", time_s, sample_rate_hz_);
        if (ramp == 0u) {
            time_seconds_ = time_s;
            ramp_samples_ = 0u;
            current_ = target_;
            remaining_ = 0u;
            step_ = 0.0;
            return;
        }
        if (remaining_ > 0u) {
            double step = compute_step(current_, target_, ramp);
            remaining_ = ramp;
            step_ = step;
        }
        time_seconds_ = time_s;
        ramp_samples_ = ramp;
    }

    void reset(double value) {
        double v = detail::flush_denormal_unchecked(validate_finite("value", value));
        current_ = v;
        target_ = v;
        remaining_ = 0u;
        step_ = 0.0;
    }

    double current() const noexcept { return current_; }
    double target() const noexcept { return target_; }
    bool is_settled() const noexcept { return remaining_ == 0u; }

    double next_sample() noexcept {
        if (remaining_ == 0u) return current_;
        if (remaining_ == 1u) {
            remaining_ = 0u;
            step_ = 0.0;
            current_ = target_;
            return current_;
        }
        remaining_ -= 1u;
        current_ = detail::flush_denormal_unchecked(current_ + step_);
        return current_;
    }

    void process_block(double* output, std::size_t len) {
        if (output == nullptr) {
            detail::fail(Error::NullPointer, "output pointer is null");
        }
        validate_block_len(len);
        for (std::size_t i = 0u; i < len; ++i) {
            output[i] = next_sample();
        }
    }

    void process_block(std::vector<double>& output) {
        validate_block_len(output.size());
        for (double& slot : output) {
            slot = next_sample();
        }
    }

private:
    static double compute_step(double current, double target, std::uint64_t ramp_samples) {
        double n = static_cast<double>(ramp_samples);
        double diff = target - current;
        double step = detail::d_isfinite(diff)
                          ? (diff / n)
                          : (ramp_samples >= 2u ? ((target / n) - (current / n)) : 0.0);
        if (!detail::d_isfinite(step)) {
            detail::fail(Error::NonFiniteOutput, "linear ramp step non-finite");
        }
        return step;
    }

    double sample_rate_hz_;
    double time_seconds_;
    std::uint64_t ramp_samples_;
    std::uint64_t remaining_ = 0u;
    double current_;
    double target_;
    double step_ = 0.0;
};

struct ModRoute {
    std::uint16_t source = 0u;
    std::uint16_t target = 0u;
    double depth = 0.0;
    bool bipolar = true;
};

class ModulationMatrix {
public:
    explicit ModulationMatrix(std::size_t node_count)
        : node_count_(node_count) {
        if (node_count == 0u) {
            detail::fail(Error::OutOfRange, "node_count must be >= 1");
        }
        if (node_count > MAX_MOD_NODES) {
            detail::fail(Error::LimitExceeded, "MAX_MOD_NODES exceeded");
        }
        topo_order_.resize(node_count);
        for (std::size_t i = 0u; i < node_count; ++i) {
            topo_order_[i] = static_cast<std::uint16_t>(i);
        }
        outgoing_.assign(node_count, std::vector<std::size_t>{});
    }

    ModulationMatrix(const ModulationMatrix&) = default;
    ModulationMatrix& operator=(const ModulationMatrix&) = default;
    ModulationMatrix(ModulationMatrix&&) noexcept = default;
    ModulationMatrix& operator=(ModulationMatrix&&) noexcept = default;

    ~ModulationMatrix() noexcept {
        detail::volatile_zero_vec(routes_);
        detail::volatile_zero_vec(topo_order_);
        for (auto& vec : outgoing_) {
            detail::volatile_zero_vec(vec);
        }
    }

    std::size_t node_count() const noexcept { return node_count_; }
    const std::vector<ModRoute>& routes() const noexcept { return routes_; }
    const std::vector<std::uint16_t>& topological_order() const noexcept { return topo_order_; }

    void clear() {
        detail::volatile_zero_vec(routes_);
        routes_.clear();
        for (auto& list : outgoing_) {
            detail::volatile_zero_vec(list);
            list.clear();
        }
        for (std::size_t i = 0u; i < node_count_; ++i) {
            topo_order_[i] = static_cast<std::uint16_t>(i);
        }
    }

    void add_route(const ModRoute& route) {
        if (routes_.size() >= MAX_MOD_ROUTES) {
            detail::fail(Error::LimitExceeded, "MAX_MOD_ROUTES exceeded");
        }
        std::size_t src = static_cast<std::size_t>(route.source);
        std::size_t dst = static_cast<std::size_t>(route.target);
        if (src >= node_count_ || dst >= node_count_) {
            detail::fail(Error::OutOfRange, "route source/target out of range");
        }
        double d = validate_finite("depth", route.depth);
        double clamped_depth = detail::flush_denormal_unchecked(detail::d_clamp(d, -1.0, 1.0));
        if (src == dst) {
            detail::fail(Error::CycleDetected, "self-loop modulation cycle detected");
        }

        ModRoute clean{route.source, route.target, clamped_depth, route.bipolar};
        std::vector<ModRoute> candidate_routes = routes_;
        candidate_routes.push_back(clean);

        std::vector<std::uint16_t> order;
        std::vector<std::vector<std::size_t>> out_adj;
        if (!kahn_toposort(node_count_, candidate_routes, order, out_adj)) {
            detail::fail(Error::CycleDetected, "modulation cycle detected");
        }

        routes_ = std::move(candidate_routes);
        topo_order_ = std::move(order);
        outgoing_ = std::move(out_adj);
    }

    void evaluate(const double* base_values, std::size_t base_len,
                  double* out_values, std::size_t out_len) const {
        if (base_values == nullptr || out_values == nullptr) {
            detail::fail(Error::NullPointer, "base_values or out_values is null");
        }
        std::uintptr_t b_start = reinterpret_cast<std::uintptr_t>(base_values);
        std::uintptr_t o_start = reinterpret_cast<std::uintptr_t>(out_values);
        if (b_start == o_start) {
            detail::fail(Error::Aliasing, "aliased base_values and out_values buffers rejected");
        }
        if (base_len != node_count_ || out_len != node_count_) {
            detail::fail(Error::OutOfRange, "base_values/out_values length mismatch");
        }
        std::size_t bytes = node_count_ * sizeof(double);
        if (bytes > 0u &&
            (~std::uintptr_t{0} - b_start >= static_cast<std::uintptr_t>(bytes)) &&
            (~std::uintptr_t{0} - o_start >= static_cast<std::uintptr_t>(bytes))) {
            if (b_start < o_start + static_cast<std::uintptr_t>(bytes) &&
                o_start < b_start + static_cast<std::uintptr_t>(bytes)) {
                detail::fail(Error::Aliasing, "partially overlapping base_values and out_values buffers rejected");
            }
        }
        for (std::size_t i = 0u; i < node_count_; ++i) {
            (void)validate_finite("base_values", base_values[i]);
        }

        std::vector<double> staged(node_count_, 0.0);
        for (std::size_t i = 0u; i < node_count_; ++i) {
            staged[i] = detail::flush_denormal_unchecked(detail::d_clamp(base_values[i], -1.0, 1.0));
        }

        for (std::uint16_t u : topo_order_) {
            std::size_t src_idx = static_cast<std::size_t>(u);
            double clamped_node = detail::flush_denormal_unchecked(detail::d_clamp(staged[src_idx], -1.0, 1.0));
            staged[src_idx] = clamped_node;

            for (std::size_t ridx : outgoing_[src_idx]) {
                const ModRoute& route = routes_[ridx];
                double eff_src = route.bipolar ? clamped_node : detail::d_clamp(clamped_node, 0.0, 1.0);
                std::size_t dst_idx = static_cast<std::size_t>(route.target);
                double updated = staged[dst_idx] + eff_src * route.depth;
                if (!detail::d_isfinite(updated)) {
                    detail::volatile_zero_vec(staged);
                    detail::fail(Error::NonFiniteOutput, "non-finite output in modulation matrix");
                }
                staged[dst_idx] = detail::flush_denormal_unchecked(detail::d_clamp(updated, -1.0, 1.0));
            }
        }

        for (std::size_t i = 0u; i < node_count_; ++i) {
            out_values[i] = staged[i];
        }
        detail::volatile_zero_vec(staged);
    }

    void evaluate(const std::vector<double>& base_values, std::vector<double>& out_values) const {
        evaluate(base_values.data(), base_values.size(), out_values.data(), out_values.size());
    }

private:
    static bool kahn_toposort(std::size_t node_count,
                              const std::vector<ModRoute>& routes,
                              std::vector<std::uint16_t>& order,
                              std::vector<std::vector<std::size_t>>& outgoing) {
        std::vector<std::size_t> in_degree(node_count, 0u);
        outgoing.assign(node_count, std::vector<std::size_t>{});
        for (std::size_t idx = 0u; idx < routes.size(); ++idx) {
            std::size_t s = static_cast<std::size_t>(routes[idx].source);
            std::size_t t = static_cast<std::size_t>(routes[idx].target);
            outgoing[s].push_back(idx);
            in_degree[t] += 1u;
        }
        std::deque<std::uint16_t> q;
        for (std::size_t node = 0u; node < node_count; ++node) {
            if (in_degree[node] == 0u) {
                q.push_back(static_cast<std::uint16_t>(node));
            }
        }
        order.clear();
        order.reserve(node_count);
        while (!q.empty()) {
            std::uint16_t u = q.front();
            q.pop_front();
            order.push_back(u);
            for (std::size_t ridx : outgoing[static_cast<std::size_t>(u)]) {
                std::size_t v = static_cast<std::size_t>(routes[ridx].target);
                in_degree[v] -= 1u;
                if (in_degree[v] == 0u) {
                    q.push_back(static_cast<std::uint16_t>(v));
                }
            }
        }
        return order.size() == node_count;
    }

    std::size_t node_count_ = 0u;
    std::vector<ModRoute> routes_{};
    std::vector<std::uint16_t> topo_order_{};
    std::vector<std::vector<std::size_t>> outgoing_{};
};

} // namespace daw_envelope_lfo
} // namespace ca

#endif /* CA_DAW_ENVELOPE_LFO_HPP */
